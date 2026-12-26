//! The land, like a model landscape on a table with a wooden edge.

use crate::{Step, Town};
use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::VisibilityRange;
use bevy::light::{CascadeShadowConfigBuilder, NotShadowCaster};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::tasks::ComputeTaskPool;
use std::sync::Arc;
use world::Ground;
use world::Paint;
use world::land::CHUNK;

/// Sides of the small squares, to see the size of things up close, in metres.
/// The large ones are chunks.
const SMALL: usize = 8;
/// The wooden edge around the land.
const EDGE_WIDE: f32 = 14.0;
const EDGE_HIGH: f32 = 10.0;
/// From how far away land is drawn with fewer corners, and how many are left out.
const FAR: [(f32, usize); 4] = [(0.0, 1), (260.0, 2), (520.0, 4), (1100.0, 8)];
/// Where there is track, its cuttings would close too early.
const FAR_TRACK: [(f32, usize); 2] = [(0.0, 1), (650.0, 2)];

pub fn plugin(app: &mut App) {
    app.insert_resource(ClearColor(Color::srgb(0.66, 0.82, 0.93)))
        .insert_resource(GlobalAmbientLight { brightness: 350.0, ..default() })
        .init_resource::<Shown>()
        .add_systems(Startup, setup)
        .add_systems(Update, land.in_set(Step::Move));
}

#[derive(Resource)]
struct Looks {
    land: Handle<StandardMaterial>,
    water: Handle<StandardMaterial>,
    wood: Handle<StandardMaterial>,
    /// Flat grass, for all chunks that nobody touched.
    even: [Handle<Mesh>; 2],
}

fn setup(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>) {
    let matte = |color: Color| StandardMaterial { base_color: color, perceptual_roughness: 0.95, reflectance: 0.2, ..default() };
    let water = StandardMaterial { base_color: Color::srgba(0.16, 0.45, 0.66, 0.78), alpha_mode: AlphaMode::Blend, perceptual_roughness: 0.18, reflectance: 0.5, ..default() };
    commands.insert_resource(Looks {
        land: materials.add(matte(Color::WHITE)),
        water: materials.add(water),
        wood: materials.add(matte(Color::srgb(0.55, 0.36, 0.2))),
        even: [0, 1].map(|k| meshes.add(even(k, [CHUNK; 2]))),
    });
    commands.spawn((
        Name::new("Sun"),
        DirectionalLight { illuminance: 9000.0, shadow_maps_enabled: true, ..default() },
        CascadeShadowConfigBuilder { first_cascade_far_bound: 40.0, maximum_distance: 900.0, ..default() }.build(),
        Transform::from_xyz(0.6, 1.0, 0.4).looking_at(Vec3::ZERO, Vec3::Y),
    ));
}

/// What of paint is seen: a colour, and how much of the squares.
pub fn color(p: Paint) -> [f32; 3] {
    match p {
        Paint::Grass => [0.46, 0.7, 0.345],
        Paint::Meadow => [0.62, 0.76, 0.36],
        Paint::Wood => [0.27, 0.48, 0.25],
        Paint::Sand => [0.89, 0.8, 0.56],
        Paint::Earth => [0.55, 0.41, 0.28],
        Paint::Rock => [0.55, 0.54, 0.52],
        Paint::Snow => [0.94, 0.96, 0.98],
        Paint::Paving => [0.72, 0.7, 0.67],
    }
}

/// Darker and lighter squares.
fn shade(big: usize, i: usize, j: usize) -> f32 {
    (if big.is_multiple_of(2) { 0.97 } else { 1.03 }) * if (i / SMALL + j / SMALL).is_multiple_of(2) { 0.97 } else { 1.0 }
}

fn linear([r, g, b]: [f32; 3], by: f32) -> [f32; 4] {
    Color::srgb(r * by, g * by, b * by).to_linear().to_f32_array()
}

#[derive(Default)]
struct Surface {
    at: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    colors: Vec<[f32; 4]>,
    tris: Vec<u32>,
}

impl Surface {
    fn push(&mut self, at: [f32; 3], normal: [f32; 3], color: [f32; 4]) -> u32 {
        self.at.push(at);
        self.normals.push(normal);
        self.colors.push(color);
        self.at.len() as u32 - 1
    }
    /// Corners against the clock, as seen from the front.
    fn quad(&mut self, [a, b, c, d]: [u32; 4]) {
        self.tris.extend([a, b, c, a, c, d]);
    }
    fn mesh(self) -> Mesh {
        Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.at)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals)
            .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.colors)
            .with_inserted_indices(Indices::U32(self.tris))
    }
}

/// Flat grass, so many cells large, around the middle of a whole chunk.
fn even(big: usize, size: [usize; 2]) -> Mesh {
    let mut s = Surface::default();
    let half = CHUNK as f32 / 2.0;
    for (j, i) in (0..size[1]).step_by(SMALL).flat_map(|j| (0..size[0]).step_by(SMALL).map(move |i| (j, i))) {
        let (x, z) = ([i, (i + SMALL).min(size[0])].map(|x| x as f32 - half), [j, (j + SMALL).min(size[1])].map(|z| z as f32 - half));
        let c = linear(color(Paint::Grass), shade(big, i, j));
        let k = [[x[0], z[0]], [x[0], z[1]], [x[1], z[1]], [x[1], z[0]]].map(|[x, z]| s.push([x, 0.0, z], [0.0, 1.0, 0.0], c));
        s.quad(k);
    }
    s.mesh()
}

/// The corners of a chunk, with one more all around it.
struct Patch<'a> {
    ground: &'a Ground,
    x: usize,
    z: usize,
    /// Cells, fewer at the edge of the map.
    size: [usize; 2],
    high: Vec<f32>,
}

const WIDE: usize = CHUNK + 3;

impl<'a> Patch<'a> {
    fn new(ground: &'a Ground, x: usize, z: usize) -> Self {
        let cells = ground.land().cells();
        let size = [x, z].map(|k| CHUNK.min(cells - (k * CHUNK).min(cells)));
        let high = (0..WIDE * WIDE).map(|n| ground.corner((x * CHUNK + n % WIDE).saturating_sub(1), (z * CHUNK + n / WIDE).saturating_sub(1))).collect();
        Self { ground, x, z, size, high }
    }
    /// The height of a corner, from -1 on.
    fn at(&self, i: isize, j: isize) -> f32 {
        self.high[(j + 1) as usize * WIDE + (i + 1) as usize]
    }
    fn is_even(&self) -> bool {
        self.ground.top(self.x, self.z).is_none() && self.high.iter().all(|h| *h == 0.0) && {
            let land = self.ground.land();
            let edge = (0..=CHUNK).all(|k| land.paint(self.x * CHUNK + CHUNK, self.z * CHUNK + k) == Paint::Grass && land.paint(self.x * CHUNK + k, self.z * CHUNK + CHUNK) == Paint::Grass);
            edge && (land.chunk(self.x, self.z).is_none() || (0..CHUNK * CHUNK).all(|n| land.paint(self.x * CHUNK + n % CHUNK, self.z * CHUNK + n / CHUNK) == Paint::Grass))
        }
    }

    /// With only every so manyth corner.
    fn mesh(&self, step: usize) -> Mesh {
        let mut s = Surface::default();
        let land = self.ground.land();
        let list = |n: usize| -> Vec<usize> { (0..n).step_by(step).chain([n]).collect() };
        let (xs, zs) = (list(self.size[0]), list(self.size[1]));
        let half = CHUNK as f32 / 2.0;
        // The last corner of a map can be less than a metre away.
        let place = |k: usize, i: usize| land.place(k * CHUNK + i) - land.place(k * CHUNK) - half;
        let top = self.ground.top(self.x, self.z);
        for (j, i) in zs.iter().flat_map(|j| xs.iter().map(move |i| (*j, *i))) {
            let (a, b) = (i as isize, j as isize);
            let normal = Vec3::new(self.at(a - 1, b) - self.at(a + 1, b), 2.0, self.at(a, b - 1) - self.at(a, b + 1)).normalize();
            let paint = land.paint(self.x * CHUNK + i, self.z * CHUNK + j);
            // Grass does not hold on steep land.
            let bare = if matches!(paint, Paint::Rock | Paint::Snow | Paint::Paving) { 0.0 } else { ((0.8 - normal.y) * 5.0).clamp(0.0, 1.0) };
            let (own, earth) = (color(paint), [0.56, 0.47, 0.37]);
            let mixed = [0, 1, 2].map(|k| own[k] + (earth[k] - own[k]) * bare);
            // Slopes are a little darker, to see the shape of the land from above.
            let square = (1.0 - (1.0 - normal.y) * 1.1) * if paint == Paint::Grass { shade(self.x + self.z, i, j) } else { 1.0 };
            s.push([place(self.x, i), self.at(a, b), place(self.z, j)], normal.to_array(), linear(mixed, square));
        }
        let w = xs.len();
        for (b, a) in (0..zs.len() - 1).flat_map(|b| (0..w - 1).map(move |a| (b, a))) {
            if step == 1 && top.is_some_and(|t| t.is_open(zs[b] * CHUNK + xs[a])) {
                continue;
            }
            let k = b * w + a;
            s.quad([k, k + w, k + w + 1, k + 1].map(|k| k as u32));
        }
        // Around it, a little down, so that nothing shows between two chunks
        // with different numbers of corners. At the end of the map, all the way.
        let (last, cells) = (zs.len() - 1, land.cells());
        let sides = [
            ((0..w).rev().collect::<Vec<_>>(), self.z == 0),
            ((0..w).map(|a| last * w + a).collect(), self.z * CHUNK + self.size[1] == cells),
            ((0..zs.len()).map(|b| b * w).collect(), self.x == 0),
            ((0..zs.len()).rev().map(|b| b * w + w - 1).collect(), self.x * CHUNK + self.size[0] == cells),
        ];
        for (ring, end) in sides {
            let mut before: Option<[u32; 2]> = None;
            for k in ring {
                let ([x, y, z], n, mut c) = (s.at[k], s.normals[k], s.colors[k]);
                let low = if end { y.min(0.0) } else { y } - 0.4 - step as f32;
                if end {
                    c = linear([0.5, 0.4, 0.3], 1.0);
                }
                let now = [s.push([x, y, z], n, c), s.push([x, low, z], n, c)];
                if let Some(b) = before {
                    s.quad([b[0], b[1], now[1], now[0]]);
                }
                before = Some(now);
            }
        }
        s.mesh()
    }

    /// Water over everything that is lower, in long strips.
    fn water(&self) -> Option<Mesh> {
        let land = self.ground.land();
        let level = land.water();
        if level <= 0.0 && land.chunk(self.x, self.z).is_none() && land.corner(self.x * CHUNK + CHUNK, self.z * CHUNK + CHUNK) == 0.0 && self.high.iter().all(|h| *h > level) {
            return None;
        }
        let low = |i: usize, j: usize| land.corner(self.x * CHUNK + i, self.z * CHUNK + j) < level;
        let wet = |i: usize, j: usize| low(i, j) || low(i + 1, j) || low(i, j + 1) || low(i + 1, j + 1);
        let mut s = Surface::default();
        let half = CHUNK as f32 / 2.0;
        for j in 0..self.size[1] {
            let mut i = 0;
            while i < self.size[0] {
                let from = i;
                while i < self.size[0] && wet(i, j) {
                    i += 1;
                }
                if i > from {
                    let (x, z) = ([from, i].map(|x| x as f32 - half), [j, j + 1].map(|z| z as f32 - half));
                    let k = [[x[0], z[0]], [x[0], z[1]], [x[1], z[1]], [x[1], z[0]]].map(|[x, z]| s.push([x, level, z], [0.0, 1.0, 0.0], [1.0; 4]));
                    s.quad(k);
                }
                i += 1;
            }
        }
        (!s.at.is_empty()).then(|| s.mesh())
    }
}

#[derive(Resource, Default)]
struct Shown {
    revision: Option<u64>,
    size: f32,
    /// What is on the screen now, to see what differs.
    ground: Option<Ground>,
    chunks: Vec<Vec<Entity>>,
    edge: Vec<Entity>,
    deep: f32,
}

enum New {
    Even(usize),
    Own(Vec<(Mesh, VisibilityRange)>),
}

/// Makes the land, and makes again what changed.
fn land(mut commands: Commands, town: Res<Town>, looks: Res<Looks>, mut shown: ResMut<Shown>, mut meshes: ResMut<Assets<Mesh>>) {
    if shown.revision == Some(town.city.revision()) {
        return;
    }
    shown.revision = Some(town.city.revision());
    let ground = town.city.ground();
    let (size, side) = (town.city.map().size(), ground.land().side());
    let shown = &mut *shown;
    if shown.size != size {
        shown.chunks.drain(..).flatten().chain(shown.edge.drain(..)).for_each(|e| commands.entity(e).despawn());
        (shown.size, shown.ground, shown.deep) = (size, None, 0.0);
        shown.chunks.resize_with(side * side, Vec::new);
    }
    let todo = differing(shown.ground.as_ref(), ground);
    if todo.is_empty() {
        return;
    }
    shown.ground = Some(ground.clone());

    // All at once, on as many cores as there are.
    let made = ComputeTaskPool::get().scope(|s| {
        for (x, z) in &todo {
            s.spawn(async move {
                let p = Patch::new(ground, *x, *z);
                if p.size[0] == 0 || p.size[1] == 0 {
                    return None;
                }
                let water = p.water();
                if p.is_even() {
                    return Some((if p.size == [CHUNK; 2] { New::Even((x + z) % 2) } else { New::Own(vec![(even(x + z, p.size), range(0.0, None))]) }, water));
                }
                let far = if ground.top(*x, *z).is_some() { &FAR_TRACK[..] } else { &FAR[..] };
                Some((New::Own(far.iter().enumerate().map(|(i, (from, step))| (p.mesh(*step), range(*from, far.get(i + 1).map(|f| f.0)))).collect()), water))
            });
        }
    });
    for ((x, z), new) in todo.into_iter().zip(made) {
        let all = &mut shown.chunks[z * side + x];
        all.drain(..).for_each(|e| commands.entity(e).despawn());
        let Some((new, water)) = new else { continue };
        let half = CHUNK as f32 / 2.0;
        let at = Transform::from_xyz(ground.land().place(x * CHUNK) + half, 0.0, ground.land().place(z * CHUNK) + half);
        match new {
            New::Even(k) => all.push(commands.spawn((Name::new("Land"), Mesh3d(looks.even[k].clone()), MeshMaterial3d(looks.land.clone()), at)).id()),
            New::Own(list) => {
                for (mesh, range) in list {
                    all.push(commands.spawn((Name::new("Land"), Mesh3d(meshes.add(mesh)), MeshMaterial3d(looks.land.clone()), at, range)).id());
                }
            }
        }
        if let Some(w) = water {
            all.push(commands.spawn((Name::new("Water"), Mesh3d(meshes.add(w)), MeshMaterial3d(looks.water.clone()), at, NotShadowCaster)).id());
        }
    }

    // The wood goes down to the lowest land beside it.
    let cells = ground.land().cells();
    let low = (0..=cells).flat_map(|i| [(i, 0), (i, cells), (0, i), (cells, i)]).map(|(i, j)| ground.corner(i, j)).fold(0.0, f32::min);
    let high = EDGE_HIGH.max(5.0 - low);
    if high != shown.deep {
        shown.deep = high;
        shown.edge.drain(..).for_each(|e| commands.entity(e).despawn());
        let beam = meshes.add(Cuboid::new(size + 2.0 * EDGE_WIDE, high, EDGE_WIDE));
        let short = meshes.add(Cuboid::new(EDGE_WIDE, high, size));
        let off = (size + EDGE_WIDE) / 2.0;
        // A little higher than the land.
        let y = 2.0 - high / 2.0;
        for (mesh, at) in [(&beam, Vec3::new(0.0, y, off)), (&beam, Vec3::new(0.0, y, -off)), (&short, Vec3::new(off, y, 0.0)), (&short, Vec3::new(-off, y, 0.0))] {
            shown.edge.push(commands.spawn((Name::new("Edge"), Mesh3d(mesh.clone()), MeshMaterial3d(looks.wood.clone()), Transform::from_translation(at))).id());
        }
    }
}

fn range(from: f32, to: Option<f32>) -> VisibilityRange {
    VisibilityRange { use_aabb: false, ..VisibilityRange::abrupt(from, to.unwrap_or(1e9)) }
}

/// Chunks that look different. Those beside a changed one only if what they
/// share did change.
fn differing(old: Option<&Ground>, new: &Ground) -> Vec<(usize, usize)> {
    let side = new.land().side();
    let Some(old) = old else { return (0..side * side).map(|k| (k % side, k / side)).collect() };
    let water = old.land().water() != new.land().water();
    let mut todo = vec![water; side * side];
    fn same<T>(a: Option<&Arc<T>>, b: Option<&Arc<T>>) -> bool {
        match (a, b) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (a, b) => a.is_none() && b.is_none(),
        }
    }
    for (z, x) in (0..side).flat_map(|z| (0..side).map(move |x| (z, x))) {
        if same(old.land().chunk(x, z), new.land().chunk(x, z)) && same(old.top(x, z), new.top(x, z)) {
            continue;
        }
        todo[z * side + x] = true;
        // The one before needs my first two rows, and the one after my last one.
        let rows = [vec![0, 1], (0..CHUNK).collect(), vec![CHUNK - 1]];
        for (a, b) in (0..3).flat_map(|a| (0..3).map(move |b| (a, b))) {
            let (Some(i), Some(j)) = ((x + a).checked_sub(1).filter(|i| *i < side), (z + b).checked_sub(1).filter(|j| *j < side)) else { continue };
            let differs = |i: usize, j: usize| {
                let (i, j) = (x * CHUNK + i, z * CHUNK + j);
                old.corner(i, j) != new.corner(i, j) || old.land().paint(i, j) != new.land().paint(i, j) || old.land().corner(i, j) != new.land().corner(i, j)
            };
            if !todo[j * side + i] && rows[a].iter().any(|i| rows[b].iter().any(|j| differs(*i, *j))) {
                todo[j * side + i] = true;
            }
        }
    }
    (0..side * side).filter(|k| todo[*k]).map(|k| (k % side, k / side)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use world::{City, Command, Dab, Map, Way};

    #[test]
    fn only_what_changed_is_made_again() {
        let mut c = City::new(Map::new(500.0).unwrap());
        let before = c.ground().clone();
        assert_eq!(differing(None, &before).len(), 64);
        assert!(differing(Some(&before), &before).is_empty());
        let mut dab = |x: f32, z: f32| {
            let old = c.ground().clone();
            c.apply(Command::Dab(Dab { at: Vec2::new(x, z), radius: 10.0, way: Way::Raise(4.0) })).unwrap();
            differing(Some(&old), c.ground())
        };
        // In the middle of a chunk, and where four of them meet.
        assert_eq!(dab(-250.0 + 96.0, -250.0 + 96.0), [(1, 1)]);
        assert_eq!(dab(-250.0 + 128.0, -250.0 + 128.0).len(), 4);
    }

    #[test]
    fn land_looks_up() {
        let mut c = City::new(Map::new(300.0).unwrap());
        c.apply(Command::Dab(Dab { at: Vec2::new(140.0, 140.0), radius: 40.0, way: Way::Raise(14.0) })).unwrap();
        for step in [1, 2, 8] {
            let (m, n) = (Patch::new(c.ground(), 4, 4).mesh(step), Patch::new(c.ground(), 4, 4).size);
            assert_eq!(n, [44, 44]);
            let Some(bevy::mesh::VertexAttributeValues::Float32x3(at)) = m.attribute(Mesh::ATTRIBUTE_POSITION) else { panic!() };
            let Some(Indices::U32(tris)) = m.indices() else { panic!() };
            let top = tris.chunks(3).take(2 * (44usize.div_ceil(step)).pow(2));
            for t in top {
                let [a, b, c] = [t[0], t[1], t[2]].map(|i| Vec3::from(at[i as usize]));
                assert!((b - a).cross(c - a).y > 0.0);
            }
        }
        assert!(Patch::new(c.ground(), 1, 1).is_even() && Patch::new(c.ground(), 1, 1).water().is_none());
    }
}
