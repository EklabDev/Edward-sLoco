//! Buildings, trees and street furniture: how they look and where they stand.
//! All of a building is one mesh, and buildings that look the same share it.
//! Sizes here are in metres: x along the front, y to the back, z up.

use crate::lay::{Lay, Tool};
use crate::rails::Paint;
use crate::site::Site;
use crate::toy::Toy;
use crate::{Step, Town, sky};
use bevy::camera::visibility::VisibilityRange;
use bevy::math::DVec3;
use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use world::build::{CELL, PAINTS, Part, Piece, Place, STOREY};
use world::{City, Design, Prop, SCALE, Thing, What, to_track, to_world};

pub fn plugin(app: &mut App) {
    app.init_resource::<Looks>().init_resource::<Shown>().add_systems(Update, (show.in_set(Step::Move), boxes.in_set(Step::Look)));
}

/// From here on, buildings are drawn without their small parts.
const FAR: f32 = 170.0;
/// How deep they reach into the land, for slopes.
const DEEP: f64 = 6.0;
/// How far roofs reach over the walls.
const EAVES: f64 = 0.3;
/// How much roofs climb.
const STEEP: f64 = 0.75;

const GLASS: Color = Color::srgb(0.38, 0.55, 0.66);
const WARM: Color = Color::srgb(1.0, 0.8, 0.45);
const STONE: Color = Color::srgb(0.6, 0.57, 0.52);
const IRON: Color = Color::srgb(0.22, 0.25, 0.28);
const WOOD: Color = Color::srgb(0.5, 0.34, 0.21);
const LEAF: Color = Color::srgb(0.33, 0.55, 0.25);

pub fn paint(i: u8) -> Color {
    let [r, g, b] = PAINTS[i as usize % PAINTS.len()].1;
    Color::srgb(r, g, b)
}

/// Every mesh that is in use, made once.
#[derive(Resource, Default)]
pub struct Looks {
    houses: HashMap<Arc<Design>, Look>,
    props: HashMap<Prop, Look>,
}

/// The meshes of something, from near and from far, and what shines of them.
#[derive(Clone)]
pub struct Look {
    pub near: Handle<Mesh>,
    far: Option<Handle<Mesh>>,
    glow: [Option<Handle<Mesh>>; 2],
}

impl Looks {
    pub fn of(&mut self, what: &What, meshes: &mut Assets<Mesh>) -> Look {
        let mut add = |mut t: Toy| (t.glow().map(|g| meshes.add(g)), meshes.add(t.mesh()));
        match what {
            What::House(d) => self.houses.entry(d.clone()).or_insert_with(|| {
                let [(a, near), (b, far)] = [true, false].map(|n| add(house(d, n)));
                Look { near, far: Some(far), glow: [a, b] }
            }).clone(),
            What::Prop(p) => self.props.entry(*p).or_insert_with(|| {
                let (glow, near) = add(prop(*p));
                Look { near, far: None, glow: [glow, None] }
            }).clone(),
        }
    }
}

/// Where something stands in the world.
pub fn stand(city: &City, t: &Thing) -> Transform {
    let mut at = Transform::from_translation(to_world(t.at).with_y(city.foot(t))).with_rotation(Quat::from_rotation_y((t.yaw as f32).to_radians()));
    if let What::Prop(p) = t.what && p.grows() {
        // By its number, so it stays the same.
        at.scale = Vec3::splat(0.8 + (t.id.wrapping_mul(2654435761) >> 24) as f32 / 255.0 * 0.45);
    }
    at
}

/// What is shown of something: all of it, or up to a storey while it is open.
type View = (Thing, Option<(i8, bool)>);

#[derive(Resource, Default)]
struct Shown {
    stood: u64,
    revision: u64,
    open: Option<(u32, i8, bool)>,
    things: HashMap<u32, (View, Vec<Entity>)>,
}

#[allow(clippy::too_many_arguments)]
fn show(mut commands: Commands, town: Res<Town>, lay: Res<Lay>, site: Res<Site>, paint: Res<Paint>, glow: Res<sky::Glow>, mut shown: ResMut<Shown>, mut looks: ResMut<Looks>, mut meshes: ResMut<Assets<Mesh>>, mut places: Query<&mut Transform>) {
    let city = &town.city;
    let open = lay.house().map(|id| (id, site.level, site.roofs));
    let moved = shown.revision != city.revision();
    if shown.stood == city.stood() && shown.open == open && !moved {
        return;
    }
    let same = shown.stood == city.stood() && shown.open == open;
    (shown.stood, shown.open, shown.revision) = (city.stood(), open, city.revision());
    if !same {
        shown.things.retain(|id, (_, all)| {
            let stays = city.things().contains_key(id);
            if !stays {
                all.iter().for_each(|e| commands.entity(*e).despawn());
            }
            stays
        });
    }
    for t in city.things().values() {
        let cut = open.filter(|o| o.0 == t.id).map(|o| (o.1, o.2));
        if let Some((v, all)) = shown.things.get(&t.id) && v.1 == cut && v.0 == *t {
            // The land under it may have changed.
            let at = stand(city, t);
            for e in all {
                if let Ok(mut old) = places.get_mut(*e) && old.translation != at.translation {
                    *old = at;
                }
            }
            continue;
        }
        let what = match (&t.what, cut) {
            (What::House(d), Some((level, roofs))) => What::House(Arc::new(d.below(level, roofs))),
            _ => t.what.clone(),
        };
        let Look { near, far, glow: lit } = looks.of(&what, &mut meshes);
        let look = (MeshMaterial3d(paint.0.clone()), stand(city, t));
        let range = |a, b| VisibilityRange::abrupt(a, b);
        let new = match far.filter(|_| cut.is_none()) {
            None => vec![commands.spawn((Mesh3d(near), look)).id()],
            Some(far) => vec![commands.spawn((Mesh3d(near), look.clone(), range(0.0, FAR))).id(), commands.spawn((Mesh3d(far), look, range(FAR, f32::MAX))).id()],
        };
        for ((e, m), r) in new.iter().zip(lit).zip([range(0.0, FAR), range(FAR, f32::MAX)]) {
            if let Some(m) = m {
                let lit = sky::shine(&mut commands, &glow, *e, m);
                if new.len() > 1 {
                    commands.entity(lit).insert(r);
                }
            }
        }
        if let Some((_, old)) = shown.things.insert(t.id, ((t.clone(), cut), new)) {
            old.iter().for_each(|e| commands.entity(*e).despawn());
        }
    }
    if !same {
        // Looks that nothing has any more. The newest ones may be on the
        // mouse, and are cheap to make again.
        let used: HashSet<&Arc<Design>> = city.things().values().filter_map(|t| if let What::House(d) = &t.what { Some(d) } else { None }).collect();
        if looks.houses.len() > used.len() + 60 {
            looks.houses.retain(|d, _| used.contains(d));
        }
    }
}

/// A box around everything that is chosen.
fn boxes(mut gizmos: Gizmos, lay: Res<Lay>, town: Res<Town>) {
    if lay.tool != Tool::Select {
        return;
    }
    // Many of them would hide what they are around.
    for t in lay.chosen.iter().filter_map(|id| town.city.things().get(id)).take(300) {
        let at = Transform { scale: Vec3::ONE, ..stand(&town.city, t) };
        gizmos.cube(at * around(t.around()), Color::srgb(1.0, 0.8, 0.2));
    }
}

/// A cube of one metre as a box between two corners.
pub fn around([a, b]: [DVec3; 2]) -> Transform {
    let size = b - a;
    Transform::from_translation(to_world((a + b) / 2.0 / SCALE)).with_scale(Vec3::new(size.x as f32, size.z as f32, size.y as f32))
}

/// A ray as something sees it that stands in the world: from where, and in
/// which direction, in metres.
pub fn inside(city: &City, t: &Thing, ray: Ray3d) -> (DVec3, DVec3) {
    let from = to_track(ray.origin - Vec3::Y * city.foot(t)) - t.at;
    let along = to_track(*ray.direction);
    (track::turn(from, -t.yaw) * SCALE, (track::turn(along, -t.yaw)).normalize())
}

/// How far away a ray meets a box.
pub fn meets([low, high]: [DVec3; 2], from: DVec3, along: DVec3) -> Option<f64> {
    let (a, b) = ((low - from) / along, (high - from) / along);
    let (near, far) = (a.min(b).max_element(), a.max(b).min_element());
    (near <= far && far > 0.0).then_some(near.max(0.0))
}

/// The building, tree or lamp under a ray, and how far away it is.
pub fn thing_at(town: &Town, ray: Ray3d) -> Option<(u32, f32)> {
    let hit = |t: &Thing| {
        // Most are nowhere near.
        let size = t.around().map(|p| p.length()).into_iter().fold(0.0, f64::max) as f32 + 1.0;
        let to = to_world(t.at) - ray.origin;
        let flat = Vec2::new(ray.direction.x, ray.direction.z).normalize_or_zero();
        if Vec2::new(to.x, to.z).perp_dot(flat).abs() > size {
            return None;
        }
        let (from, along) = inside(&town.city, t, ray);
        let far = meets(t.around(), from, along)?;
        match &t.what {
            What::Prop(_) => Some(far),
            What::House(d) => d.parts().iter().filter_map(|p| meets(p.around(), from, along)).min_by(f64::total_cmp),
        }
    };
    town.city.things().values().filter_map(|t| Some((t.id, hit(t)? as f32))).min_by(|a, b| a.1.total_cmp(&b.1))
}

// ---- Meshes ----

struct Maker {
    toy: Toy,
}

impl Maker {
    fn block(&mut self, x: [f64; 2], y: [f64; 2], z: [f64; 2], color: Color) {
        let mm = |v: [f64; 2]| v.map(|v| v / SCALE);
        self.toy.block(mm(x), mm(y), mm(z), color);
    }
    /// On a line of the grid: so far along it, and so far to both sides.
    fn on(&mut self, p: &Part, along: [f64; 2], thick: f64, z: [f64; 2], color: Color) {
        let [x, y, l] = [p.at[0] as f64 * CELL, p.at[1] as f64 * CELL, p.at[2] as f64 * STOREY];
        let z = z.map(|z| z + l);
        if p.turn.is_multiple_of(2) {
            self.block(along.map(|a| a + x), [y - thick, y + thick], z, color);
        } else {
            self.block([x - thick, x + thick], along.map(|a| a + y), z, color);
        }
    }
    /// The same with light behind it at night.
    fn lit(&mut self, p: &Part, along: [f64; 2], thick: f64, z: [f64; 2]) {
        // Not everybody is at home, and always the same ones.
        let seed = (p.at[0] as u32 & 255) | (p.at[1] as u32 & 255) << 8 | (p.at[2] as u32) << 16 | (p.turn as u32) << 24;
        let n = (seed ^ seed >> 7).wrapping_mul(2654435761) >> 24;
        if p.piece != Piece::Shop && n % 9 < 4 {
            return self.on(p, along, thick, z, GLASS);
        }
        let light = [WARM, Color::srgb(1.0, 0.72, 0.36), Color::srgb(0.98, 0.86, 0.6)][n as usize % 3];
        let [x, y, l] = [p.at[0] as f64 * CELL, p.at[1] as f64 * CELL, p.at[2] as f64 * STOREY];
        let mm = |v: [f64; 2]| v.map(|v| v / SCALE);
        let z = mm(z.map(|z| z + l));
        if p.turn.is_multiple_of(2) {
            self.toy.lamp(mm(along.map(|a| a + x)), mm([y - thick, y + thick]), z, GLASS, light);
        } else {
            self.toy.lamp(mm([x - thick, x + thick]), mm(along.map(|a| a + y)), z, GLASS, light);
        }
    }
    fn rod(&mut self, from: [f64; 3], to: [f64; 3], r: f64, color: Color) {
        self.toy.rod(DVec3::from(from) / SCALE, DVec3::from(to) / SCALE, r / SCALE, color);
    }
    fn cone(&mut self, z: [f64; 2], r: f64, color: Color) {
        self.toy.cone(DVec3::Z * z[0] / SCALE, r / SCALE, (z[1] - z[0]) / SCALE, color);
    }
    fn ball(&mut self, at: [f64; 3], size: [f64; 3], color: Color) {
        self.toy.ball(DVec3::from(at) / SCALE, DVec3::from(size) / SCALE, color);
    }
    /// A flat shape, seen from the side where `out` points.
    fn flat(&mut self, corners: &[DVec3], out: DVec3, color: Color) {
        self.toy.flat(&corners.iter().map(|c| *c / SCALE).collect::<Vec<_>>(), out, color);
    }
}

/// Numbers that follow each other, as pairs of the first and the last.
fn runs(all: impl IntoIterator<Item = i8>) -> Vec<[i8; 2]> {
    let mut out: Vec<[i8; 2]> = vec![];
    for n in all {
        match out.last_mut() {
            Some(r) if r[1] + 1 == n => r[1] = n,
            _ => out.push([n, n]),
        }
    }
    out
}

const HALF: f64 = 0.15;

pub fn house(d: &Design, near: bool) -> Toy {
    let mut m = Maker { toy: Toy::default() };
    let parts = d.parts();
    // The same part again and again is one box.
    let mut walls: BTreeMap<(i8, u8, i8, u8), BTreeSet<i8>> = BTreeMap::new();
    let mut floors: BTreeMap<(i8, i8, u8), BTreeSet<i8>> = BTreeMap::new();
    let mut base: BTreeMap<(u8, i8), BTreeSet<i8>> = BTreeMap::new();
    let mut roofs: BTreeMap<(i8, Piece, u8, u8, u8), Cells> = BTreeMap::new();
    let line = |p: &Part| if p.turn.is_multiple_of(2) { (p.at[1], p.at[0]) } else { (p.at[0], p.at[1]) };
    // Walls that end at a corner reach around it.
    let full = |p: &Part, by: i8| {
        let mut at = p.at;
        at[(p.turn % 2) as usize] += by;
        d.get((at[2], Place::Edge, at[0], at[1], p.turn % 2)).is_some_and(|q| q.piece != Piece::Fence)
    };
    let ends = |p: &Part| [if full(p, -1) { 0.0 } else { 0.001 - HALF }, if full(p, 1) { CELL } else { CELL + HALF - 0.001 }];
    for p in parts {
        let (color, trim) = (paint(p.color), paint(p.trim));
        let (across, along) = line(p);
        if p.piece.place() == Place::Edge && p.piece != Piece::Fence && p.at[2] == 0 {
            base.entry((p.turn % 2, across)).or_default().insert(along);
        }
        match p.piece {
            Piece::Wall => _ = walls.entry((p.at[2], p.turn % 2, across, p.color)).or_default().insert(along),
            Piece::Window | Piece::Shop | Piece::Door | Piece::Gate | Piece::Arch => {
                // The opening: from, to, from below, to above.
                let [a, b, low, top] = match p.piece {
                    Piece::Window => [0.45, 1.55, 0.95, 2.4],
                    Piece::Shop => [0.15, 1.85, 0.4, 2.55],
                    Piece::Door => [0.42, 1.58, 0.0, 2.3],
                    Piece::Gate => [0.12, 1.88, 0.0, 2.55],
                    _ => [0.3, 1.7, 0.0, 2.35],
                };
                let filled = if p.piece == Piece::Door || p.piece == Piece::Gate { trim } else { GLASS };
                if !near && p.piece != Piece::Arch {
                    walls.entry((p.at[2], p.turn % 2, across, p.color)).or_default().insert(along);
                    if filled == GLASS { m.lit(p, [a, b], HALF + 0.03, [low, top]) } else { m.on(p, [a, b], HALF + 0.03, [low, top], filled) }
                    continue;
                }
                let [from, to] = ends(p);
                m.on(p, [from, a], HALF, [0.0, STOREY], color);
                m.on(p, [b, to], HALF, [0.0, STOREY], color);
                m.on(p, [a, b], HALF, [top, STOREY], color);
                if low > 0.0 {
                    m.on(p, [a, b], HALF, [0.0, low], color);
                    m.on(p, [a - 0.1, b + 0.1], 0.24, [low - 0.09, low + 0.02], trim);
                }
                match p.piece {
                    Piece::Window | Piece::Shop => {
                        m.lit(p, [a, b], 0.03, [low, top]);
                        m.on(p, [a, a + 0.09], 0.18, [low, top], trim);
                        m.on(p, [b - 0.09, b], 0.18, [low, top], trim);
                        m.on(p, [a, b], 0.18, [top - 0.09, top], trim);
                        let mid = (a + b) / 2.0;
                        m.on(p, [mid - 0.035, mid + 0.035], 0.07, [low, top], trim);
                        if p.piece == Piece::Window {
                            m.on(p, [a, b], 0.065, [1.75, 1.82], trim);
                        }
                    }
                    Piece::Door => {
                        m.on(p, [a, b], 0.06, [0.1, top], trim);
                        m.lit(p, [a + 0.25, b - 0.25], 0.08, [1.35, 2.0]);
                        m.on(p, [b - 0.2, b - 0.1], 0.13, [1.05, 1.15], IRON);
                        m.on(p, [a - 0.1, b + 0.1], 0.5, [-0.2, 0.12], STONE);
                    }
                    Piece::Gate => {
                        for i in 0..6 {
                            let z = top * i as f64 / 6.0;
                            m.on(p, [a, b], if i % 2 == 0 { 0.05 } else { 0.08 }, [z, z + top / 6.0], trim);
                        }
                    }
                    _ => {}
                }
            }
            Piece::Fence => {
                [0.3, 0.75].into_iter().for_each(|z| m.on(p, [0.0, CELL], 0.03, [z, z + 0.1], color));
                m.on(p, [-0.06, 0.06], 0.06, [-1.0, 1.1], color);
                if near {
                    (1..6).for_each(|i| m.on(p, [i as f64 / 3.0 - 0.07, i as f64 / 3.0 + 0.07], 0.045, [0.12, 1.0], color));
                }
            }
            Piece::Floor => {
                floors.entry((p.at[2], p.at[1], p.color)).or_default().insert(p.at[0]);
            }
            Piece::Hip | Piece::Gable | Piece::Flat => {
                let turn = if p.piece == Piece::Gable { p.turn % 2 } else { 0 };
                roofs.entry((p.at[2], p.piece, turn, p.color, p.trim)).or_default().insert([p.at[0], p.at[1]]);
            }
            Piece::Block | Piece::Pillar | Piece::Stairs | Piece::Chimney => {
                let [x, y, z] = [p.at[0] as f64 * CELL, p.at[1] as f64 * CELL, p.at[2] as f64 * STOREY];
                let low = if p.at[2] == 0 { z - DEEP } else { z };
                let (cx, cy) = (x + CELL / 2.0, y + CELL / 2.0);
                let square = |r: f64| ([cx - r, cx + r], [cy - r, cy + r]);
                match p.piece {
                    Piece::Block => m.block([x, x + CELL], [y, y + CELL], [low, z + STOREY], color),
                    Piece::Pillar => {
                        m.rod([cx, cy, low], [cx, cy, z + STOREY], 0.22, color);
                        for at in [[z, z + 0.25], [z + STOREY - 0.25, z + STOREY]] {
                            let (x, y) = square(0.36);
                            m.block(x, y, at, trim);
                        }
                    }
                    Piece::Chimney => {
                        let (x, y) = square(0.4);
                        m.block(x, y, [z, z + STOREY - 0.2], color);
                        let (x, y) = square(0.5);
                        m.block(x, y, [z + STOREY - 0.2, z + STOREY], trim);
                    }
                    _ => {
                        const N: usize = 10;
                        for i in 0..N {
                            let (a, b) = (CELL * i as f64 / N as f64, CELL * (i + 1) as f64 / N as f64);
                            let top = z + STOREY * (i + 1) as f64 / N as f64;
                            let wide = [0.1, CELL - 0.1];
                            let (xs, ys) = match p.turn % 4 {
                                0 => (wide, [a, b]),
                                1 => ([CELL - b, CELL - a], wide),
                                2 => (wide, [CELL - b, CELL - a]),
                                _ => ([a, b], wide),
                            };
                            m.block(xs.map(|v| v + x), ys.map(|v| v + y), [(top - 0.7).max(z), top], color);
                        }
                    }
                }
            }
        }
    }
    for ((level, turn, across, color), all) in walls {
        let part = |along: i8| Part { piece: Piece::Wall, at: if turn == 0 { [along, across, level] } else { [across, along, level] }, turn, color, trim: 0 };
        for [a, b] in runs(all) {
            let to = (b - a) as f64 * CELL + ends(&part(b))[1];
            m.on(&part(a), [ends(&part(a))[0], to], HALF, [0.0, STOREY], paint(color));
        }
    }
    for ((turn, across), all) in base {
        for [a, b] in runs(all) {
            let p = Part { piece: Piece::Wall, at: if turn == 0 { [a, across, 0] } else { [across, a, 0] }, turn, color: 0, trim: 0 };
            m.on(&p, [-HALF, (b - a + 1) as f64 * CELL + HALF], HALF - 0.002, [-DEEP, 0.0], STONE);
        }
    }
    for ((level, y, color), all) in floors {
        let (y, z) = (y as f64 * CELL, level as f64 * STOREY);
        for [a, b] in runs(all) {
            let x = [a as f64 * CELL, (b + 1) as f64 * CELL];
            m.block(x, [y, y + CELL], [z - 0.1, z + 0.1], paint(color));
            if level == 0 {
                m.block(x, [y, y + CELL], [-DEEP, -0.1], STONE);
            }
        }
    }
    for ((level, piece, turn, color, trim), cells) in roofs {
        let z = (level + 1) as f64 * STOREY;
        match piece {
            Piece::Flat => flat(&mut m, &cells, z, paint(color), paint(trim)),
            Piece::Hip => hip(&mut m, &cells, z, paint(color)),
            _ => gable(&mut m, &cells, turn == 1, z, paint(color), paint(trim)),
        }
    }
    m.toy
}

type Cells = BTreeSet<[i8; 2]>;

const SIDES: [[i8; 2]; 4] = [[1, 0], [0, 1], [-1, 0], [0, -1]];

/// A box along each side of a cell where nothing of the same roof is.
fn rim(m: &mut Maker, cells: &Cells, [near, far]: [f64; 2], z: [f64; 2], color: Color) {
    for [x, y] in cells {
        for [dx, dy] in SIDES {
            if cells.contains(&[x + dx, y + dy]) {
                continue;
            }
            // Around the corner, if there is one.
            let more = |s: i8| if cells.contains(&[x + dy * s, y + dx * s]) { 0.0 } else { far };
            let [low, high] = [-more(-1), CELL + more(1)];
            let side = |v: i8, d: i8| {
                let v = v as f64 * CELL;
                match d {
                    0 => [v + low, v + high],
                    1 => [v + CELL + near, v + CELL + far],
                    _ => [v - far, v - near],
                }
            };
            m.block(side(*x, dx), side(*y, dy), z, color);
        }
    }
}

fn flat(m: &mut Maker, cells: &Cells, z: f64, color: Color, trim: Color) {
    let mut rows: BTreeMap<i8, BTreeSet<i8>> = BTreeMap::new();
    cells.iter().for_each(|[x, y]| _ = rows.entry(*y).or_default().insert(*x));
    for (y, all) in rows {
        for [a, b] in runs(all) {
            m.block([a as f64 * CELL, (b + 1) as f64 * CELL], [y as f64 * CELL, (y + 1) as f64 * CELL], [z - 0.05, z + 0.15], color);
        }
    }
    rim(m, cells, [-0.18, 0.18], [z - 0.12, z + 0.55], trim);
}

/// Climbs from every side towards the middle.
fn hip(m: &mut Maker, cells: &Cells, z: f64, color: Color) {
    // In halves of a cell, so that the ridge can be in the middle of one. Very
    // wide roofs are flat on top.
    const MOST: i32 = 6;
    let near = |i: i32, j: i32| {
        let mut far = MOST;
        for x in (i - MOST).div_euclid(2) - 1..=(i + MOST).div_euclid(2) {
            for y in (j - MOST).div_euclid(2) - 1..=(j + MOST).div_euclid(2) {
                if !cells.contains(&[x as i8, y as i8]) {
                    let to = |v: i32, c: i32| (2 * c - v).max(v - 2 * c - 2).max(0);
                    far = far.min(to(i, x).max(to(j, y)));
                }
            }
        }
        far
    };
    let at = |i: i32, j: i32| DVec3::new(i as f64 * CELL / 2.0, j as f64 * CELL / 2.0, z + 0.1 + near(i, j) as f64 * CELL / 2.0 * STEEP);
    for [x, y] in cells {
        for (i, j) in [(0, 0), (1, 0), (1, 1), (0, 1)].map(|(a, b)| (*x as i32 * 2 + a, *y as i32 * 2 + b)) {
            let c = [at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)];
            let k = if (c[0].z - c[2].z).abs() >= (c[1].z - c[3].z).abs() { 0 } else { 1 };
            m.flat(&[c[k], c[k + 1], c[k + 2]], DVec3::Z, color);
            m.flat(&[c[k], c[k + 2], c[(k + 3) % 4]], DVec3::Z, color);
        }
    }
    rim(m, cells, [-0.2, EAVES], [z - 0.05, z + 0.1], color);
}

/// Climbs from two sides, with walls at the others. The ridge is along x, or
/// along y.
fn gable(m: &mut Maker, cells: &Cells, turned: bool, z: f64, color: Color, wall: Color) {
    let has = |u: i8, v: i8| cells.contains(&if turned { [v, u] } else { [u, v] });
    let at = |u: f64, v: f64, z: f64| if turned { DVec3::new(v, u, z) } else { DVec3::new(u, v, z) };
    let run = |u: i8, v: i8| {
        let (mut a, mut b) = (v, v);
        while has(u, a - 1) { a -= 1 }
        while has(u, b + 1) { b += 1 }
        has(u, v).then_some((a, b))
    };
    let base = z + 0.1;
    for [x, y] in cells {
        let (u, v) = if turned { (*y, *x) } else { (*x, *y) };
        let Some((a, b)) = run(u, v) else { continue };
        let high = |j: i32| (j - 2 * a as i32).min(2 * (b as i32 + 1) - j) as f64 * CELL / 2.0 * STEEP;
        let open = [-1, 1].map(|s| run(u + s, v) != Some((a, b)));
        let ends = [u as f64 * CELL, (u + 1) as f64 * CELL];
        let over = [ends[0] - if open[0] { EAVES } else { 0.0 }, ends[1] + if open[1] { EAVES } else { 0.0 }];
        for j in [2 * v as i32, 2 * v as i32 + 1] {
            let (p, q) = (j as f64 * CELL / 2.0, (j + 1) as f64 * CELL / 2.0);
            let (h, k) = (high(j), high(j + 1));
            let sheet = |us: [f64; 2]| [at(us[0], p, base + h), at(us[1], p, base + h), at(us[1], q, base + k), at(us[0], q, base + k)];
            m.flat(&sheet(over), DVec3::Z, color);
            for s in [0, 1].into_iter().filter(|s| open[*s]) {
                let out = at([-1.0, 1.0][s], 0.0, 0.0);
                m.flat(&[at(ends[s], p, z - 0.05), at(ends[s], q, z - 0.05), at(ends[s], q, base + k), at(ends[s], p, base + h)], out, wall);
                // From below, where it reaches over the wall, and its edge.
                m.flat(&sheet([ends[s], over[s]]).map(|c| c - DVec3::Z * 0.12), -DVec3::Z, color);
                m.flat(&[at(over[s], p, base + h - 0.12), at(over[s], q, base + k - 0.12), at(over[s], q, base + k), at(over[s], p, base + h)], out, color);
            }
        }
        for (side, edge) in [(v == a, [v as f64 * CELL - EAVES, v as f64 * CELL + 0.2]), (v == b, [(v + 1) as f64 * CELL - 0.2, (v + 1) as f64 * CELL + EAVES])] {
            if side {
                let (x, y) = if turned { (edge, over) } else { (over, edge) };
                m.block(x, y, [z - 0.05, base], color);
            }
        }
    }
}

/// Trees and street furniture, a little into the ground.
pub fn prop(p: Prop) -> Toy {
    let mut m = Maker { toy: Toy::default() };
    let light = |k: f32| Color::srgb(0.33 * k, 0.55 * k, 0.25 * k);
    match p {
        Prop::Oak => {
            m.rod([0.0, 0.0, -0.6], [0.0, 0.0, 3.4], 0.32, WOOD);
            m.ball([0.0, 0.0, 5.1], [2.4, 2.4, 2.1], LEAF);
            m.ball([1.0, 0.7, 4.3], [1.5, 1.5, 1.3], light(0.9));
            m.ball([-0.9, -0.8, 4.5], [1.6, 1.6, 1.4], light(1.1));
            m.ball([-0.1, 0.3, 6.7], [1.4, 1.4, 1.2], light(1.15));
        }
        Prop::Birch => {
            m.rod([0.0, 0.0, -0.6], [0.0, 0.0, 4.5], 0.16, Color::srgb(0.9, 0.89, 0.84));
            m.ball([0.0, 0.0, 5.4], [1.5, 1.5, 2.8], Color::srgb(0.55, 0.7, 0.32));
            m.ball([0.5, 0.3, 4.2], [1.0, 1.0, 1.3], Color::srgb(0.49, 0.65, 0.29));
        }
        Prop::Pine => {
            m.rod([0.0, 0.0, -0.6], [0.0, 0.0, 2.0], 0.25, WOOD);
            for (z, r, k) in [([1.4, 5.0], 1.8, 0.85), ([3.4, 7.2], 1.45, 0.95), ([5.6, 9.5], 1.05, 1.05)] {
                m.cone(z, r, Color::srgb(0.17 * k, 0.42 * k, 0.3 * k));
            }
        }
        Prop::Bush => {
            m.ball([0.0, 0.0, 0.5], [0.8, 0.8, 0.7], LEAF);
            m.ball([0.45, 0.2, 0.35], [0.5, 0.5, 0.45], light(1.15));
        }
        Prop::Flowers => {
            m.block([-1.0, 1.0], [-0.5, 0.5], [-0.3, 0.14], WOOD);
            m.block([-0.92, 0.92], [-0.42, 0.42], [0.0, 0.2], light(0.8));
            let colors = [Color::srgb(0.9, 0.25, 0.3), Color::srgb(0.98, 0.8, 0.25), Color::srgb(0.93, 0.6, 0.8), Color::srgb(0.95, 0.95, 0.92)];
            for i in 0..10 {
                let (x, y) = ((i % 5) as f64 * 0.38 - 0.76, (i / 5) as f64 * 0.4 - 0.2);
                m.ball([x, y, 0.33], [0.14, 0.14, 0.13], colors[(i * 7 / 3) % 4]);
            }
        }
        Prop::Rock => {
            m.ball([0.0, 0.0, 0.2], [0.9, 0.7, 0.65], Color::srgb(0.56, 0.55, 0.53));
            m.ball([0.5, -0.3, 0.1], [0.45, 0.4, 0.35], Color::srgb(0.63, 0.62, 0.59));
        }
        // It leans over the road.
        Prop::Lamp => {
            m.rod([0.0, 0.0, -0.6], [0.0, 0.0, 0.7], 0.12, IRON);
            m.rod([0.0, 0.0, 0.7], [0.0, 0.0, 5.4], 0.065, IRON);
            m.rod([0.0, 0.0, 5.35], [0.0, -1.3, 5.5], 0.05, IRON);
            m.block([-0.16, 0.16], [-1.7, -1.0], [5.46, 5.6], IRON);
            let mm = |v: [f64; 2]| v.map(|v| v / SCALE);
            m.toy.lamp(mm([-0.12, 0.12]), mm([-1.64, -1.06]), mm([5.4, 5.46]), Color::srgb(1.0, 0.95, 0.75), Color::srgb(1.0, 0.9, 0.66));
        }
        Prop::Bench => {
            [-0.7, 0.7].into_iter().for_each(|x| m.block([x - 0.05, x + 0.05], [-0.25, 0.3], [-0.4, 0.45], IRON));
            [-0.24, -0.04, 0.16].into_iter().for_each(|y| m.block([-0.9, 0.9], [y, y + 0.16], [0.45, 0.51], WOOD));
            [0.6, 0.8].into_iter().for_each(|z| m.block([-0.9, 0.9], [0.3, 0.35], [z, z + 0.14], WOOD));
            [-0.7, 0.7].into_iter().for_each(|x| m.block([x - 0.04, x + 0.04], [0.26, 0.32], [0.45, 0.92], IRON));
        }
        Prop::Bin => {
            m.rod([0.0, 0.0, -0.4], [0.0, 0.0, 0.85], 0.27, Color::srgb(0.2, 0.45, 0.33));
            m.rod([0.0, 0.0, 0.85], [0.0, 0.0, 0.95], 0.31, IRON);
        }
        Prop::Sign => {
            m.rod([0.0, 0.0, -0.5], [0.0, 0.0, 2.5], 0.04, Color::srgb(0.7, 0.71, 0.72));
            m.rod([0.0, -0.05, 2.25], [0.0, -0.09, 2.25], 0.36, Color::srgb(0.82, 0.17, 0.15));
            m.rod([0.0, -0.09, 2.25], [0.0, -0.1, 2.25], 0.27, Color::srgb(0.96, 0.95, 0.92));
        }
        Prop::Shelter => {
            for (x, y) in [(-1.8, 0.58), (1.8, 0.58), (-1.8, -0.5), (1.8, -0.5)] {
                m.block([x - 0.05, x + 0.05], [y - 0.05, y + 0.05], [-0.5, 2.4], IRON);
            }
            m.block([-1.8, 1.8], [0.56, 0.6], [0.35, 2.2], GLASS);
            [-1.8, 1.8].into_iter().for_each(|x| m.block([x - 0.02, x + 0.02], [-0.1, 0.58], [0.35, 2.2], GLASS));
            m.block([-1.9, 1.9], [-0.68, 0.68], [2.4, 2.55], Color::srgb(0.2, 0.5, 0.48));
            m.block([-1.3, 1.3], [0.15, 0.5], [0.42, 0.5], WOOD);
        }
        Prop::Fountain => {
            m.rod([0.0, 0.0, -1.0], [0.0, 0.0, 0.55], 2.4, STONE);
            m.rod([0.0, 0.0, 0.5], [0.0, 0.0, 0.58], 2.1, Color::srgb(0.35, 0.65, 0.8));
            m.rod([0.0, 0.0, 0.5], [0.0, 0.0, 1.5], 0.25, STONE);
            m.rod([0.0, 0.0, 1.5], [0.0, 0.0, 1.7], 0.9, STONE);
            m.rod([0.0, 0.0, 1.68], [0.0, 0.0, 1.73], 0.75, Color::srgb(0.35, 0.65, 0.8));
            m.ball([0.0, 0.0, 1.95], [0.22, 0.22, 0.3], Color::srgb(0.75, 0.9, 0.96));
        }
    }
    m.toy
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buildings_have_meshes_that_fit() {
        for d in world::build::ready().iter().flatten() {
            let (near, far) = (house(d, true), house(d, false));
            // From far away, most of them are a lot simpler.
            assert!(far.size() * 3 < near.size() * 2 && near.size() < 35_000, "{}: {} and {}", d.name, near.size(), far.size());
            let [low, high] = d.around();
            for t in [near, far] {
                let [a, b] = t.around();
                assert!((a.x - low.x as f32).abs() < 0.6 && (b.x - high.x as f32).abs() < 0.6 && b.y < high.z as f32 + 8.0 && a.y > -6.1, "{} {a} {b}", d.name);
            }
        }
        for p in Prop::ALL {
            let ([a, b], size) = (prop(p).around(), p.size());
            assert!(b.y <= size.z as f32 + 0.3 && b.y > size.z as f32 * 0.7 && a.y < 0.0, "{} {a} {b}", p.name());
        }
    }

    #[test]
    fn roofs_climb_to_the_middle() {
        for (piece, high) in [(Piece::Hip, 3.0 * STEEP), (Piece::Gable, 3.0 * STEEP), (Piece::Flat, 0.0)] {
            let mut d = Design::default();
            for (x, y) in (0..5).flat_map(|x| (0..3).map(move |y| (x, y))) {
                d.put(Part { piece, at: [x, y, 0], turn: 0, color: 0, trim: 0 });
            }
            let top = house(&d, true).around()[1].y as f64 - STOREY;
            assert!((high..high + 0.6).contains(&top), "{piece:?} {top}");
        }
    }

    /// Every building can be clicked, wherever it stands and looks.
    #[test]
    fn buildings_are_found_under_the_mouse() {
        let look = Arc::new(world::build::ready()[0][1].clone());
        for yaw in [0.0, 30.0, 180.0, 270.0] {
            for at in [DVec3::ZERO, DVec3::new(-360.0, -160.0, 0.0), DVec3::new(300.0, 520.0, 0.0)] {
                let mut town = Town::default();
                let thing = Thing { id: 0, what: What::House(look.clone()), at: DVec3::ZERO, yaw: 0.0 };
                let part = world::Blueprint { things: vec![thing], ..default() };
                let id = town.city.apply(world::Command::Place(Arc::new(part), world::Put::Ground(at, yaw))).unwrap()[0];
                for from in [Vec3::new(40.0, 60.0, 80.0), Vec3::new(-90.0, 30.0, 5.0)] {
                    let to = to_world(at) + Vec3::Y * 2.0;
                    let ray = Ray3d::new(from, Dir3::new(to - from).unwrap());
                    let hit = thing_at(&town, ray);
                    assert!(hit.is_some_and(|h| h.0 == id && (h.1 - from.distance(to)).abs() < 14.0), "{yaw} {at} {from} {hit:?}");
                }
            }
        }
    }

    #[test]
    fn rays_find_the_nearest_box() {
        let b = [DVec3::ZERO, DVec3::ONE];
        assert_eq!(meets(b, DVec3::new(0.5, 0.5, 3.0), -DVec3::Z), Some(2.0));
        assert_eq!(meets(b, DVec3::new(1.5, 0.5, 3.0), -DVec3::Z), None);
        assert_eq!(meets(b, DVec3::new(0.5, 0.5, 3.0), DVec3::Z), None);
    }
}
