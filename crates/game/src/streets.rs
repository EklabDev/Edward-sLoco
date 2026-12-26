//! The cars: how they look, where they are, and the barriers that they wait at.

use crate::camera::View;
use crate::rails::Paint;
use crate::toy::Toy;
use crate::train::{self, Yard};
use crate::{Ask, Step, Town, sky};
use bevy::math::DVec3;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::tasks::{AsyncComputeTaskPool, Task, block_on, poll_once};
use sim::Pose;
use sim::cars::{CLOSES, Roads, SORTS, Traffic};
use track::{Spot, cross, skin};
use world::Command;

pub fn plugin(app: &mut App) {
    app.init_resource::<Streets>().add_systems(Startup, setup).add_systems(Update, (ask.in_set(Step::Change), (learn, drive, bars).chain().after(train::run).in_set(Step::Move)));
}

/// The roads as cars see them, and the cars on them.
#[derive(Resource, Default)]
pub struct Streets {
    pub roads: Roads,
    pub traffic: Traffic,
    revision: u64,
    task: Option<Task<Roads>>,
    /// Where each car is now, by its number.
    pub poses: Vec<(u64, usize, Pose)>,
    shown: HashMap<u64, Entity>,
    /// Whether each level crossing is closing, and how far it is closed.
    gates: Vec<(bool, f64)>,
    bars: Vec<Bar>,
}

/// A barrier, and the lamp on its post.
struct Bar {
    level: usize,
    at: Spot,
    entity: Entity,
    lamp: Entity,
}

impl Streets {
    /// The places on the rails where cars are, or will be in a moment.
    pub fn used(&self) -> Vec<(u32, usize, f64)> {
        self.roads.levels().iter().enumerate().filter(|l| self.traffic.uses(l.0)).flat_map(|l| l.1.rails.iter().copied()).collect()
    }
    pub fn pose(&self, id: u64) -> Option<(usize, &Pose)> {
        self.poses.iter().find(|p| p.0 == id).map(|p| (p.1, &p.2))
    }
    /// The car after this one.
    pub fn next(&self, id: u64) -> Option<u64> {
        let i = self.poses.iter().position(|p| p.0 == id).map_or(0, |i| i + 1);
        self.poses.get(i).or(self.poses.first()).map(|p| p.0)
    }
    pub fn speed(&self, id: u64) -> f64 {
        self.traffic.find(id).map_or(0.0, |a| a.speed)
    }
    /// How many level crossings are closed.
    /// Where bells ring, because a train comes.
    pub fn bells(&self) -> impl Iterator<Item = DVec3> {
        self.bars.iter().filter(|b| self.gates[b.level].0).map(|b| b.at.p)
    }
    pub fn closed(&self) -> usize {
        self.gates.iter().filter(|g| g.1 > 0.9).count()
    }
}

/// Where the seats of a car are, in millimetres from its place.
pub fn seats(sort: usize) -> Vec<DVec3> {
    match sort {
        0 => [(-1.0, 4.5), (-1.0, -4.5)].map(|(x, y)| DVec3::new(x, y, 13.5)).into(),
        1 => [(-2.0, 4.5), (-2.0, -4.5)].map(|(x, y)| DVec3::new(x, y, 14.0)).into(),
        2 => [(14.0, 5.0), (14.0, -5.0)].map(|(x, y)| DVec3::new(x, y, 18.5)).into(),
        _ => [(41.0, 6.0), (20.0, -7.0), (-25.0, 7.0)].map(|(x, y)| DVec3::new(x, y, 21.0)).into(),
    }
}

/// Where somebody in a car looks from.
pub fn seat(streets: &Streets, id: u64, seat: usize) -> Option<Transform> {
    let (sort, pose) = streets.pose(id)?;
    let (p, all) = (train::place(pose), seats(sort));
    Some(Transform { translation: p.transform_point(world::to_world(all[seat % all.len()])), ..p })
}

/// The car that a ray hits first, and how far away.
pub fn hit(streets: &Streets, ray: Ray3d) -> Option<(u64, f32)> {
    let size = |sort: usize| DVec3::new(SORTS[sort][0], if sort == 3 { 26.0 } else { 21.0 }, if sort < 2 { 18.0 } else { 30.0 });
    streets.poses.iter().filter_map(|(id, sort, p)| Some((*id, train::meets(p, size(*sort), 0.0, ray)?))).min_by(|a, b| a.1.total_cmp(&b.1))
}

fn ask(mut asked: MessageReader<Ask>, mut town: ResMut<Town>, time: Res<Time<Real>>) {
    for a in asked.read() {
        if let Ask::Cars(n, stroke) = a && let Err(e) = town.city.apply_in(Command::Cars(*n), Some(1 << 42 | stroke)) {
            town.say(&time, e, true);
        }
    }
}

/// Learns about new roads, beside the game.
fn learn(mut commands: Commands, town: Res<Town>, mut streets: ResMut<Streets>, looks: Res<Looks>) {
    if let Some(roads) = streets.task.as_mut().and_then(|t| block_on(poll_once(t))) {
        streets.task = None;
        let Streets { roads: old, traffic, bars, gates, .. } = &mut *streets;
        traffic.stay(old, &roads);
        *old = roads;
        for b in bars.drain(..) {
            commands.entity(b.entity).despawn();
            commands.entity(b.lamp).despawn();
        }
        gates.clear();
        gates.resize(old.levels().len(), (false, 0.0));
        for (level, l) in old.levels().iter().enumerate() {
            let wide = (l.road.fields.cars as usize).clamp(1, 2);
            for at in skin::barriers(l) {
                let entity = commands.spawn((Mesh3d(looks.bars[wide - 1].clone()), MeshMaterial3d(looks.paint.clone()), Transform::default())).id();
                let top = train::place(&Pose { at: at.at(0.0, 21.5), ahead: at.t, up: at.u });
                let lamp = commands.spawn((Mesh3d(looks.lamp.clone()), MeshMaterial3d(looks.red.clone()), top, Visibility::Hidden)).id();
                bars.push(Bar { level, at, entity, lamp });
            }
        }
    }
    if streets.task.is_none() && streets.revision != town.city.laid() {
        streets.revision = town.city.laid();
        let solved = town.city.solved().clone();
        streets.task = Some(AsyncComputeTaskPool::get().spawn(async move {
            let levels = cross::levels(&solved).0;
            Roads::new(&solved, levels)
        }));
    }
}

#[allow(clippy::too_many_arguments)]
fn drive(mut commands: Commands, time: Res<Time>, real: Res<Time<Real>>, mut streets: ResMut<Streets>, yard: Res<Yard>, mut town: ResMut<Town>, mut view: ResMut<View>, looks: Res<Looks>, glow: Res<sky::Glow>, mut places: Query<&mut Transform>) {
    let dt = time.delta_secs_f64().min(0.05);
    let Streets { roads, traffic, poses, shown, gates, .. } = &mut *streets;
    let trains: Vec<f64> = roads.levels().iter().map(|l| yard.arrives(&l.rails)).collect();
    let riding = if let View::Auto { id, .. } = *view { Some(id) } else { None };
    traffic.fill(roads, town.city.cars() as usize, riding);
    traffic.step(roads, dt, &trains);
    poses.clear();
    poses.extend(traffic.autos.iter().map(|a| (a.id, a.sort, traffic.pose(roads, a))));
    for (i, (closing, far)) in gates.iter_mut().enumerate() {
        *closing = trains[i] < CLOSES;
        // Nobody is locked in.
        let down = *closing && !traffic.uses(i);
        *far = (*far + dt / 1.5 * if down { 1.0 } else { -1.0 }).clamp(0.0, 1.0);
    }
    if riding.is_some_and(|id| traffic.find(id).is_none()) {
        *view = View::Sky;
        town.say(&real, "The road under this car is gone.", false);
    }
    shown.retain(|id, e| {
        let stays = traffic.find(*id).is_some();
        if !stays {
            commands.entity(*e).despawn();
        }
        stays
    });
    for (a, (id, sort, pose)) in traffic.autos.iter().zip(poses.iter()) {
        let at = train::place(pose);
        match shown.get(id) {
            Some(e) => if let Ok(mut t) = places.get_mut(*e) { *t = at },
            None => {
                let new = commands.spawn((Mesh3d(looks.cars[*sort][a.color % COLORS.len()].clone()), MeshMaterial3d(looks.paint.clone()), at)).id();
                sky::shine(&mut commands, &glow, new, looks.lights[*sort].clone());
                shown.insert(*id, new);
            }
        }
    }
}

/// Moves the barriers, and lets their lamps blink.
fn bars(streets: Res<Streets>, time: Res<Time<Real>>, mut places: Query<&mut Transform>, mut seen: Query<&mut Visibility>) {
    let on = time.elapsed_secs() % 0.9 < 0.45;
    for b in &streets.bars {
        let (closing, far) = streets.gates[b.level];
        let (s, c) = ((1.0 - far) * 1.4).sin_cos();
        let (left, up) = (b.at.left(), b.at.u);
        if let Ok(mut t) = places.get_mut(b.entity) {
            *t = train::place(&Pose { at: b.at.at(0.0, 13.0), ahead: b.at.t, up: up * c - left * s });
        }
        if let Ok(mut v) = seen.get_mut(b.lamp) {
            v.set_if_neq(if closing && on { Visibility::Visible } else { Visibility::Hidden });
        }
    }
}

const DARK: Color = Color::srgb(0.13, 0.14, 0.16);
const GLASS: Color = Color::srgb(0.25, 0.36, 0.45);
const LIGHT: Color = Color::srgb(0.98, 0.95, 0.8);
const RED: Color = Color::srgb(0.85, 0.15, 0.12);
const WHITE: Color = Color::srgb(0.95, 0.94, 0.9);
const COLORS: [Color; 7] = [
    Color::srgb(0.84, 0.2, 0.16),
    Color::srgb(0.18, 0.44, 0.78),
    Color::srgb(0.96, 0.78, 0.2),
    Color::srgb(0.24, 0.6, 0.36),
    Color::srgb(0.93, 0.92, 0.88),
    Color::srgb(0.95, 0.52, 0.15),
    Color::srgb(0.12, 0.6, 0.62),
];

/// Every kind of car in every colour, made once.
#[derive(Resource)]
struct Looks {
    cars: Vec<Vec<Handle<Mesh>>>,
    /// Their lamps.
    lights: Vec<Handle<Mesh>>,
    /// Barriers over one lane and over two.
    bars: [Handle<Mesh>; 2],
    lamp: Handle<Mesh>,
    paint: Handle<StandardMaterial>,
    red: Handle<StandardMaterial>,
}

fn setup(mut commands: Commands, paint: Option<Res<Paint>>, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>) {
    let paint = paint.map_or_else(|| materials.add(StandardMaterial { perceptual_roughness: 0.75, reflectance: 0.3, ..default() }), |p| p.0.clone());
    commands.insert_resource(Looks {
        cars: (0..SORTS.len()).map(|s| COLORS.iter().map(|c| meshes.add(car(s, *c).mesh())).collect()).collect(),
        lights: (0..SORTS.len()).filter_map(|s| car(s, RED).glow()).map(|g| meshes.add(g)).collect(),
        bars: [1.0, 2.0].map(|n| meshes.add(bar(n * track::LANE))),
        lamp: meshes.add(Sphere::new(0.22)),
        paint,
        red: materials.add(StandardMaterial { base_color: Color::srgb(1.0, 0.15, 0.1), emissive: LinearRgba::rgb(1.6, 0.05, 0.03), ..default() }),
    });
}

/// A striped bar to the left.
fn bar(long: f64) -> Mesh {
    let mut t = Toy::default();
    let n = 6;
    for i in 0..n {
        let y = [i, i + 1].map(|k| long * k as f64 / n as f64);
        t.block([-0.7, 0.7], y, [-1.0, 1.0], if i % 2 == 0 { RED } else { WHITE });
    }
    t.block([-1.2, 1.2], [-6.0, 0.0], [-1.6, 1.6], DARK);
    t.mesh()
}

fn car(sort: usize, color: Color) -> Toy {
    let [long, base] = SORTS[sort];
    let l = long / 2.0;
    let mut t = Toy::default();
    let (w, r) = if sort == 3 { (12.5, 5.0) } else { (10.0, 3.8) };
    for x in [-base / 2.0, base / 2.0] {
        for y in [-1.0, 1.0] {
            t.rod(DVec3::new(x, y * (w - 3.0), r), DVec3::new(x, y * (w + 0.2), r), r, DARK);
            t.rod(DVec3::new(x, y * (w + 0.2), r), DVec3::new(x, y * (w + 0.5), r), r * 0.5, WHITE);
        }
    }
    t.block([-l, l], [-w + 0.6, w - 0.6], [2.6, 4.6], DARK);
    // Glass between the lower part and the roof, with posts at its corners.
    let mut cabin = |x: [f64; 2], z: [f64; 2], roof: Color| {
        let v = w - 1.4;
        let (x_, y_) = ([x[0] + 0.5, x[1] - 0.5], [-v + 0.4, v - 0.4]);
        // It is bright in a bus.
        if sort == 3 { t.lamp(x_, y_, z, GLASS, Color::srgb(0.85, 0.72, 0.5)) } else { t.block(x_, y_, z, GLASS) };
        t.block(x, [-v, v], [z[1], z[1] + 1.5], roof);
        for a in [x[0], x[1] - 1.1] {
            for y in [-v, v - 1.1] {
                t.block([a, a + 1.1], [y, y + 1.1], z, roof);
            }
        }
    };
    match sort {
        0 => cabin([-15.0, 7.0], [10.0, 16.0], color),
        1 => cabin([-19.0, 6.0], [10.5, 17.0], WHITE),
        2 => cabin([8.0, 24.0], [14.0, 22.0], color),
        _ => cabin([-l + 1.0, l - 0.6], [15.0, 26.0], WHITE),
    }
    let top = [10.0, 10.5, 14.0, 15.0][sort];
    t.block([-l, l], [-w, w], [4.6, top], color);
    if sort == 2 {
        // What it carries.
        t.block([-l, 6.5], [-w - 0.3, w + 0.3], [6.0, 27.0], WHITE);
        t.block([-l - 0.1, 6.6], [-w - 0.5, w + 0.5], [15.0, 18.0], color);
    }
    for y in [-w + 1.2, w - 4.4] {
        t.lamp([l - 0.2, l + 0.5], [y, y + 3.2], [6.4, 8.8], LIGHT, LIGHT);
        t.lamp([-l - 0.5, -l + 0.2], [y, y + 3.2], [6.4, 8.8], RED, RED);
    }
    for x in [[l - 0.4, l + 0.9], [-l - 0.9, -l + 0.4]] {
        t.block(x, [-w + 0.3, w - 0.3], [3.4, 5.2], WHITE);
    }
    t
}
