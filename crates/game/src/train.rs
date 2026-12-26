//! The train: how it looks, where it is, and its seats.

use crate::camera::View;
use crate::rails::Paint;
use crate::toy::{Toy, direction};
use crate::{Ask, Step, Town};
use bevy::math::DVec3;
use bevy::prelude::*;
use sim::{Car, Pose, Rails, Train};
use track::{Vehicle, size};
use world::{Command, Stock};

pub const MOST: usize = 8;

pub fn plugin(app: &mut App) {
    app.init_resource::<Yard>().add_systems(Startup, |mut commands: Commands| _ = commands.spawn(SpotLight { intensity: 0.0, range: 120.0, outer_angle: 0.7, inner_angle: 0.3, color: Color::srgb(1.0, 0.93, 0.78), ..default() })).add_systems(Update, (ask.in_set(Step::Change), run.in_set(Step::Move)));
}

/// The rails as trains see them, and the train on them.
#[derive(Resource, Default)]
pub struct Yard {
    rails: Rails,
    revision: u64,
    pub train: Option<Train>,
    /// What the city says about it.
    stock: Option<Stock>,
    /// Where its vehicles are now.
    pub poses: Vec<Pose>,
    shown: Vec<Entity>,
}

impl Yard {
    pub fn cars(&self) -> usize {
        self.train.as_ref().map_or(0, |t| t.cars().len())
    }
}

/// Which seat somebody looks out of, in millimetres from the vehicle's place.
pub fn seats(car: usize, town: &Town) -> Vec<DVec3> {
    let r = size::running(&town.city.track().fields);
    if car == 0 { vec![DVec3::new(-19.0, 6.5, r + 25.5)] } else { [(16.0, 6.5), (16.0, -6.5), (-12.0, 6.5), (-12.0, -6.5)].map(|(x, y)| DVec3::new(x, y, r + 22.5)).into() }
}

pub fn place(p: &Pose) -> Transform {
    let (x, y) = (direction(p.ahead), direction(p.up));
    Transform { translation: world::to_world(p.at), rotation: Quat::from_mat3(&Mat3::from_cols(x, y, x.cross(y))), ..default() }
}

fn ask(mut asked: MessageReader<Ask>, mut yard: ResMut<Yard>, mut town: ResMut<Town>, lay: Res<crate::lay::Lay>, time: Res<Time<Real>>) {
    for a in asked.read() {
        match *a {
            Ask::Train(0) => _ = town.city.apply(Command::Train(None)),
            Ask::Train(n) => {
                let speed = town.city.train().map_or(140.0, |t| t.speed);
                let under = yard.train.as_ref().map(|t| t.piece());
                // Where the player points, or where it is, or wherever there is room.
                let ids = lay.chosen.iter().copied().filter(|id| !town.city.solved().is_road(*id)).chain(under).chain(town.city.solved().pieces.iter().filter(|p| !p.fields.is_road()).map(|p| p.id));
                catch_up(&mut yard, &town);
                let made = ids.map(|id| (id, yard.make(&town, id, n.min(MOST)))).reduce(|a, b| if a.1.is_ok() { a } else { b });
                match made {
                    Some((piece, Ok(_))) => _ = town.city.apply(Command::Train(Some(Stock { piece, cars: n.min(MOST), speed }))),
                    Some((_, Err(e))) => town.say(&time, e, true),
                    None => town.say(&time, "Lay some track first.", true),
                }
            }
            Ask::Speed(v) => {
                if let Some(t) = town.city.train() {
                    // One slider, one step to undo.
                    _ = town.city.apply_in(Command::Train(Some(Stock { speed: v, ..t })), Some(u64::MAX));
                }
            }
            Ask::Go => {
                if let Some(t) = &mut yard.train {
                    t.running = !t.running;
                }
            }
            _ => {}
        }
    }
}

impl Yard {
    fn make(&self, town: &Town, piece: u32, cars: usize) -> Result<Train, String> {
        let v = town.city.track().vehicle;
        Train::new(&self.rails, piece, vec![Car { long: v.length, base: v.base }; cars])
    }

    /// The next junction ahead of the train.
    pub fn junction(&self) -> Option<u32> {
        self.train.as_ref()?.junction(&self.rails)
    }

    /// In how many seconds the train can be at one of these places.
    pub fn arrives(&self, places: &[(u32, usize, f64)]) -> f64 {
        self.train.as_ref().map_or(f64::INFINITY, |t| t.arrives(&self.rails, places).into_iter().fold(f64::INFINITY, f64::min))
    }

    /// How a junction is set, as lines from each end that has a choice.
    pub fn choices(&self, piece: u32) -> Vec<Vec<DVec3>> {
        self.rails.choices(piece)
    }
}

/// Learns about changes of the track. False if the train has to move.
fn catch_up(yard: &mut Yard, town: &Town) -> bool {
    if yard.revision == town.city.laid() {
        return true;
    }
    yard.revision = town.city.laid();
    yard.rails = Rails::new(town.city.solved(), town.city.switches());
    let Yard { rails, train, .. } = yard;
    train.as_mut().is_none_or(|t| t.stay(rails).is_ok())
}

#[allow(clippy::too_many_arguments)]
pub fn run(mut commands: Commands, time: Res<Time>, real: Res<Time<Real>>, mut yard: ResMut<Yard>, mut town: ResMut<Town>, mut view: ResMut<View>, paint: Res<Paint>, streets: Res<crate::streets::Streets>, mut meshes: ResMut<Assets<Mesh>>, lamp: Option<Single<(&mut SpotLight, &mut Transform)>>, mut places: Query<&mut Transform, Without<SpotLight>>) {
    let news = yard.revision != town.city.laid();
    let stays = catch_up(&mut yard, &town);
    let want = town.city.train();
    if news {
        // The train of the city, as far as it is not on the track yet.
        let stock = yard.stock;
        let same = |s: &Stock| stock.is_some_and(|o| (o.piece, o.cars) == (s.piece, s.cars));
        let keep = stays && yard.train.is_some() && want.as_ref().is_some_and(same);
        if !keep {
            let had = yard.train.take();
            let near = yard.poses.first().map(|p| p.at).filter(|_| want.as_ref().is_some_and(same));
            if let Some(s) = want {
                let solved = town.city.solved();
                let mut ids: Vec<(f64, u32)> = solved.pieces.iter().map(|p| (near.map_or(0.0, |n| n.distance(p.at)), p.id)).collect();
                ids.sort_by(|a, b| a.0.total_cmp(&b.0));
                let first = near.is_none().then_some(s.piece);
                yard.train = first.into_iter().chain(ids.into_iter().map(|i| i.1)).find_map(|id| yard.make(&town, id, s.cars).ok());
                if let (Some(t), Some(h)) = (&mut yard.train, &had) {
                    t.running = h.running;
                }
                match &yard.train {
                    None if had.is_some() => town.say(&real, "The track under the train is gone. It comes back when there is room.", false),
                    Some(_) if near.is_some() => town.say(&real, "The track under the train is gone, so the train moved.", false),
                    _ => {}
                }
            }
        }
        yard.stock = want;
        if let (Some(t), Some(s)) = (&mut yard.train, want) {
            t.cruise = s.speed;
        }
    }
    let Yard { rails, train, poses, shown, .. } = &mut *yard;
    poses.clear();
    if let Some(t) = train {
        t.hold(rails, &streets.used());
        // After a long pause, it does not try to catch up.
        t.step(rails, time.delta_secs_f64().min(0.05));
        *poses = t.poses(rails);
    } else if matches!(*view, View::Seat { .. }) {
        *view = View::Sky;
    }
    // Lamps for tunnels, in front of the engine.
    let dark = poses.first().filter(|p| {
        let at = world::to_world(p.at);
        town.city.ground().height(at.x, at.z) > at.y + 3.0
    });
    if let Some(lamp) = lamp {
        let (mut l, mut t) = lamp.into_inner();
        l.intensity = if dark.is_some() { 6.0e6 } else { 0.0 };
        if let Some(p) = dark {
            let at = place(p);
            *t = Transform::from_translation(at.translation + at.rotation * Vec3::new(3.6, 2.4, 0.0)).with_rotation(at.rotation * Quat::from_rotation_y(-std::f32::consts::FRAC_PI_2));
        }
    }
    if shown.len() != poses.len() {
        shown.drain(..).for_each(|e| commands.entity(e).despawn());
        let t = town.city.track();
        for (i, p) in poses.iter().enumerate() {
            let mesh = if i == 0 { engine(&t.vehicle, size::running(&t.fields)) } else { coach(&t.vehicle, size::running(&t.fields), i) };
            shown.push(commands.spawn((Mesh3d(meshes.add(mesh)), MeshMaterial3d(paint.0.clone()), place(p))).id());
        }
        return;
    }
    for (e, p) in shown.iter().zip(poses.iter()) {
        if let Ok(mut t) = places.get_mut(*e) {
            *t = place(p);
        }
    }
}

/// The vehicle that a ray hits first, and how far away.
pub fn hit(yard: &Yard, ray: Ray3d, town: &Town) -> Option<(usize, f32)> {
    let v = town.city.track().vehicle;
    let up = size::running(&town.city.track().fields);
    let hits = yard.poses.iter().enumerate().filter_map(|(i, p)| Some((i, meets(p, DVec3::new(v.length, v.width, v.height), up, ray)?)));
    hits.min_by(|a, b| a.1.total_cmp(&b.1))
}

/// How far away a ray meets a box of this size, so high over a place.
pub fn meets(p: &Pose, size: DVec3, up: f64, ray: Ray3d) -> Option<f32> {
    let half = world::to_world(size * DVec3::new(1.0, -1.0, 1.0) / 2.0);
    let back = place(p).compute_affine().inverse();
    let from = back.transform_point3(ray.origin) - Vec3::Y * ((up * world::SCALE) as f32 + half.y);
    let to = back.transform_vector3(*ray.direction);
    let (a, b) = ((-half - from) / to, (half - from) / to);
    let (near, far) = (a.min(b).max_element(), a.max(b).min_element());
    (near <= far && far > 0.0).then_some(near.max(0.0))
}

const DARK: Color = Color::srgb(0.17, 0.18, 0.2);
const RED: Color = Color::srgb(0.82, 0.16, 0.13);
const CREAM: Color = Color::srgb(0.96, 0.9, 0.76);
const GOLD: Color = Color::srgb(0.93, 0.68, 0.18);
const WOOD: Color = Color::srgb(0.62, 0.42, 0.25);

/// Wheels and the floor, with corner posts and a roof from `x[0]` to `x[1]`.
fn body(v: &Vehicle, r: f64, x: [f64; 2], color: Color, roof: Color) -> Toy {
    let mut t = Toy::default();
    let (l, w) = (v.length / 2.0, v.width / 2.0);
    for a in [-v.base / 2.0, v.base / 2.0] {
        for y in [-1.0, 1.0] {
            t.rod(DVec3::new(a, y * 7.6, r + 4.0), DVec3::new(a, y * 9.6, r + 4.0), 4.0, DARK);
            t.rod(DVec3::new(a, y * 9.6, r + 4.0), DVec3::new(a, y * 10.2, r + 4.0), 1.6, GOLD);
        }
    }
    t.block([-l, l], [-6.5, 6.5], [r + 3.5, r + 7.0], DARK);
    t.block([x[0], x[1]], [-w, w], [r + 7.0, r + 8.5], DARK);
    let (wall, top) = (r + 17.0, r + v.height - 2.0);
    for y in [-w, w - 1.2] {
        t.block([x[0], x[1]], [y, y + 1.2], [r + 8.5, wall], color);
        t.block([x[0], x[1]], [y - 0.2, y + 1.4], [wall, wall + 0.8], GOLD);
        for a in [x[0], x[1] - 1.2] {
            t.block([a, a + 1.2], [y, y + 1.2], [wall, top], CREAM);
        }
    }
    t.block([x[0] - 1.5, x[1] + 1.5], [-w - 1.0, w + 1.0], [top, top + 2.0], roof);
    // To hold on to the next one.
    t.block([-l - 2.5, l + 2.5], [-1.0, 1.0], [r + 4.5, r + 6.0], DARK);
    t
}

fn engine(v: &Vehicle, r: f64) -> Mesh {
    let (l, w) = (v.length / 2.0, v.width / 2.0);
    let mut t = body(v, r, [-l, -8.0], RED, DARK);
    let mid = |x: f64| DVec3::new(x, 0.0, r + 15.0);
    t.block([-8.0, l], [-w + 3.0, w - 3.0], [r + 6.5, r + 8.0], RED);
    t.rod(mid(-9.0), mid(l - 7.0), 7.5, RED);
    t.rod(mid(l - 7.0), mid(l - 1.0), 7.9, DARK);
    for x in [2.0, 14.0] {
        t.rod(mid(x), mid(x + 1.2), 7.8, GOLD);
    }
    let up = |x: f64, z: f64| DVec3::new(x, 0.0, r + z);
    t.rod(up(l - 6.0, 21.0), up(l - 6.0, 29.0), 2.4, DARK);
    t.rod(up(l - 6.0, 29.0), up(l - 6.0, 31.0), 3.4, GOLD);
    t.rod(up(8.0, 21.0), up(8.0, 25.0), 3.0, GOLD);
    t.rod(mid(l - 1.0) + DVec3::Z * 3.0, mid(l + 0.8) + DVec3::Z * 3.0, 2.2, CREAM);
    t.block([l - 1.0, l + 1.0], [-w + 1.0, w - 1.0], [r + 4.0, r + 7.5], RED);
    t.mesh()
}

fn coach(v: &Vehicle, r: f64, i: usize) -> Mesh {
    let l = v.length / 2.0;
    let color = [Color::srgb(0.16, 0.42, 0.74), Color::srgb(0.2, 0.58, 0.36), Color::srgb(0.95, 0.62, 0.14)][(i - 1) % 3];
    let mut t = body(v, r, [-l, l], color, CREAM);
    let w = v.width / 2.0;
    for x in [-l, l - 1.2] {
        t.block([x, x + 1.2], [-w, w], [r + 8.5, r + 17.0], color);
    }
    for x in [10.0, -18.0] {
        t.block([x, x + 9.0], [-w + 1.2, w - 1.2], [r + 8.5, r + 12.5], WOOD);
        t.block([x - 1.5, x], [-w + 1.2, w - 1.2], [r + 8.5, r + 18.5], WOOD);
    }
    t.mesh()
}

/// Where somebody in a seat looks from, and the vehicle's own directions.
pub fn seat(yard: &Yard, town: &Town, car: usize, seat: usize) -> Option<Transform> {
    let p = place(yard.poses.get(car)?);
    let all = seats(car, town);
    Some(Transform { translation: p.transform_point(world::to_world(all[seat % all.len()])), ..p })
}

/// Where the train is, for the camera to look at.
pub fn middle(yard: &Yard) -> Option<Vec3> {
    yard.poses.first().map(|p| world::to_world(p.at))
}
