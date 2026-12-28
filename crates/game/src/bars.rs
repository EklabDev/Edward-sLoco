//! The points of junctions: a bar on each shows where trains go from there. It is
//! yellow if the player sets it, and green if it goes to the next way by itself
//! after every train. Blue bars show the other ways. A click on a bar sets it.

use crate::camera::View;
use crate::files::Settings;
use crate::lay::{Lay, Tool};
use crate::train::Yard;
use crate::{Pointer, Step, Town};
use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use track::{End, Spot, size};
use world::to_world;

pub fn plugin(app: &mut App) {
    app.init_resource::<Bars>().add_systems(Startup, setup).add_systems(Update, (over.after(crate::point).before(Step::Input), (learn, draw).chain().in_set(Step::Look)));
}

pub const YELLOW: [f32; 3] = [1.0, 0.95, 0.0];
pub const GREEN: [f32; 3] = [0.15, 0.85, 0.25];
const BLUE: [f32; 3] = [0.35, 0.75, 1.0];
const DARK: [f32; 3] = [0.06, 0.07, 0.1];
/// Half as wide as a bar, and its arrow, in metres.
const HALF: f32 = 0.5;
const TIP: f32 = 1.15;

/// One point, with a line along each of its ways: places, and what is left of
/// each and above it.
pub struct Bar {
    pub at: End,
    ways: Vec<Vec<[Vec3; 3]>>,
    /// Where the middle of each bar is in the window.
    pub seen: Vec<Option<Vec2>>,
}

#[derive(Resource, Default)]
pub struct Bars {
    pub all: Vec<Bar>,
    laid: Option<u64>,
    /// The bar under the mouse: which point, and which of its ways.
    pub over: Option<(End, usize)>,
    /// The point that a panel talks about.
    pub hint: Option<End>,
    drawn: Option<Drawn>,
    mesh: Option<Entity>,
}

/// What the picture of the bars depends on.
type Drawn = (u64, u64, Option<(End, usize)>, Option<End>, Option<End>, bool);

#[derive(Resource)]
struct Look(Handle<StandardMaterial>);

fn setup(mut commands: Commands, mut materials: ResMut<Assets<StandardMaterial>>) {
    commands.insert_resource(Look(materials.add(StandardMaterial { unlit: true, cull_mode: None, ..default() })));
}

/// Finds the bar under the mouse, before anybody asks what a click is for.
fn over(mut bars: ResMut<Bars>, pointer: Res<Pointer>, view: Res<View>, lay: Res<Lay>, settings: Res<Settings>, town: Res<Town>, camera: Single<(&Camera, &GlobalTransform), With<Camera3d>>) {
    let bars = &mut *bars;
    bars.over = None;
    bars.all.iter_mut().for_each(|b| b.seen.clear());
    if *view != View::Sky || lay.tool != Tool::Select || lay.carries() || lay.is_busy() {
        return;
    }
    let (camera, eye) = *camera;
    let size = camera.logical_viewport_size().unwrap_or_default();
    let mut best: Option<(f32, (End, usize))> = None;
    for b in &mut bars.all {
        let now = town.city.switch(b.at);
        for (i, way) in b.ways.iter().enumerate() {
            let line: Vec<Vec2> = way.iter().filter_map(|w| camera.world_to_viewport(eye, w[0]).ok()).collect();
            let long: f32 = line.windows(2).map(|w| w[0].distance(w[1])).sum();
            // From far away, clicks are for the track.
            if line.len() < way.len() || long < 14.0 || i != now && !settings.blue {
                b.seen.push(None);
                continue;
            }
            // Near its arrow, where the ways are apart.
            let at = line[line.len() * 3 / 4];
            b.seen.push(Some(at).filter(|p| p.cmpgt(Vec2::ZERO).all() && p.cmplt(size).all()));
            let Some(mouse) = pointer.at else { continue };
            let near = line.windows(2).map(|w| {
                let d = w[1] - w[0];
                (w[0] + d * ((mouse - w[0]).dot(d) / d.length_squared().max(1e-6)).clamp(0.0, 1.0)).distance(mouse)
            }).fold(f32::MAX, f32::min);
            // The one that is set lies on top of the others.
            let far = near - if i == now { 2.0 } else { 0.0 };
            if near < (long * 0.07).clamp(7.0, 16.0) && best.is_none_or(|b| far < b.0) {
                best = Some((far, (b.at, i)));
            }
        }
    }
    bars.over = best.map(|b| b.1);
}

fn learn(mut bars: ResMut<Bars>, town: Res<Town>, yard: Res<Yard>) {
    if bars.laid == Some(town.city.laid()) {
        return;
    }
    bars.laid = Some(town.city.laid());
    bars.all.clear();
    for p in &town.city.solved().pieces {
        let up = size::top(&p.fields) + 2.5;
        let line = |s: Vec<Spot>| s.iter().map(|s| [to_world(s.at(0.0, up)), crate::toy::direction(s.left()), crate::toy::direction(s.u)]).collect();
        for k in p.points() {
            let at = End(p.id, k);
            bars.all.push(Bar { at, ways: yard.bars(at).into_iter().map(line).collect(), seen: vec![] });
        }
    }
}

#[derive(Default)]
struct Paper {
    at: Vec<Vec3>,
    color: Vec<[f32; 4]>,
    index: Vec<u32>,
}

impl Paper {
    /// A flat bar with an arrow at its end, from one of its places on.
    fn bar(&mut self, line: &[[Vec3; 3]], from: usize, wide: f32, high: f32, color: [f32; 3]) {
        let line = &line[from.min(line.len() - 2)..];
        let long: f32 = line.windows(2).map(|w| w[0][0].distance(w[1][0])).sum();
        let tip = (TIP * 1.7).min(long * 0.5);
        let [r, g, b] = Color::srgb(color[0], color[1], color[2]).to_linear().to_f32_array_no_alpha();
        let mut put = |p: &[Vec3; 3], side: f32| {
            self.at.push(p[0] + p[1] * side + p[2] * high);
            self.color.push([r, g, b, 1.0]);
            self.at.len() as u32 - 1
        };
        let (mut left, mut last): (f32, Option<[u32; 2]>) = (long, None);
        let end = line[line.len() - 1];
        let mut index = vec![];
        for (i, p) in line.iter().enumerate() {
            if i > 0 { left -= line[i - 1][0].distance(p[0]); }
            // The arrow begins between two places.
            let (q, stop) = if left <= tip && i > 0 {
                let d = line[i - 1][0].distance(p[0]).max(1e-6);
                ([p[0].lerp(line[i - 1][0], ((tip - left) / d).clamp(0.0, 1.0)), p[1], p[2]], true)
            } else { (*p, false) };
            let now = [put(&q, wide), put(&q, -wide)];
            if let Some(l) = last { index.extend([l[0], l[1], now[0], now[0], l[1], now[1]]); }
            last = Some(now);
            if stop {
                let more = wide - HALF;
                let a = [put(&q, TIP + more * 1.8), put(&q, -TIP - more * 1.8)];
                let ahead = (end[0] - q[0]).normalize_or_zero();
                let peak = put(&[end[0] + ahead * more * 2.0, end[1], end[2]], 0.0);
                index.extend([a[0], a[1], peak]);
                break;
            }
        }
        self.index.extend(index);
    }
}

/// All bars in one mesh. It is made again when a point is set, not while trains
/// only run.
#[allow(clippy::too_many_arguments)]
fn draw(mut commands: Commands, mut bars: ResMut<Bars>, town: Res<Town>, yard: Res<Yard>, view: Res<View>, settings: Res<Settings>, look: Res<Look>, mut meshes: ResMut<Assets<Mesh>>) {
    let ahead = if *view == View::Sky { None } else { yard.ahead() };
    let new: Drawn = (town.city.laid(), town.city.thrown(), bars.over, bars.hint, ahead, settings.blue);
    if bars.drawn == Some(new) {
        return;
    }
    let bars = &mut *bars;
    bars.drawn = Some(new);
    if let Some(old) = bars.mesh.take() {
        commands.entity(old).despawn();
    }
    let mut paper = Paper::default();
    for b in &bars.all {
        let now = town.city.switch(b.at);
        let Some(main) = b.ways.get(now) else { continue };
        let bright = |c: [f32; 3], on: bool| if on { c.map(|v| v + (1.0 - v) * 0.6) } else { c };
        if settings.blue {
            for (i, way) in b.ways.iter().enumerate().filter(|w| w.0 != now) {
                // From where it is beside the other one.
                let from = way.iter().zip(main).position(|(a, b)| a[0].distance(b[0]) > HALF * 2.4).unwrap_or(way.len() * 2 / 3);
                paper.bar(way, from, HALF + 0.14, 0.0, DARK);
                paper.bar(way, from, HALF, 0.05, bright(BLUE, bars.over == Some((b.at, i))));
            }
        }
        let color = if town.city.auto().contains(&b.at) { GREEN } else { YELLOW };
        let on = bars.over == Some((b.at, now)) || bars.hint == Some(b.at) || ahead == Some(b.at);
        paper.bar(main, 0, HALF + if on { 0.3 } else { 0.14 }, 0.1, if on { [1.0; 3] } else { DARK });
        paper.bar(main, 0, HALF, 0.15, color);
    }
    if paper.index.is_empty() {
        return;
    }
    let normals = vec![Vec3::Y; paper.at.len()];
    let mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, paper.at)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, paper.color)
        .with_inserted_indices(Indices::U32(paper.index));
    bars.mesh = Some(commands.spawn((Mesh3d(meshes.add(mesh)), MeshMaterial3d(look.0.clone()), bevy::light::NotShadowCaster, bevy::light::NotShadowReceiver, bevy::camera::visibility::NoFrustumCulling)).id());
}
