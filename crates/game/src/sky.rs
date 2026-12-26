//! The time of day: sun, moon and stars, and everything that shines at night.

use crate::streets::Streets;
use crate::train::{self, Yard};
use crate::{Ask, Step, Town};
use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::{NoFrustumCulling, RenderLayers};
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use std::f32::consts::{FRAC_PI_2, PI, TAU};
use world::{Prop, What};

pub fn plugin(app: &mut App) {
    app.init_resource::<Clock>()
        .init_resource::<Lamps>()
        .add_systems(Startup, setup)
        .add_systems(Update, (ask.in_set(Step::Change), (tell, lamps, heads, follow).chain().in_set(Step::Look).after(crate::camera::sit)));
}

/// So many hours go by in a second while time passes.
const FAST: f32 = 24.0 / 720.0;
/// Things that shine are on a layer of their own, which is only seen at night.
const SHINE: RenderLayers = RenderLayers::layer(1);
/// Street lamps and vehicles that really light what is around them: those
/// that are nearest.
const LAMPS: usize = 56;
const HEADS: usize = 12;
/// How far away the sky is, in metres.
const FAR: f32 = 6000.0;

/// Whether time passes, and how dark it is, from 0 to 1.
#[derive(Resource, Default)]
pub struct Clock {
    pub runs: bool,
    pub night: f32,
    /// The hour that is seen now.
    shown: Option<f32>,
}

/// The material of everything that shines.
#[derive(Resource)]
pub struct Glow(Handle<StandardMaterial>);

/// Lets something shine at night, with a mesh of its own.
pub fn shine(commands: &mut Commands, glow: &Glow, on: Entity, mesh: Handle<Mesh>) -> Entity {
    let new = commands.spawn((Mesh3d(mesh), MeshMaterial3d(glow.0.clone()), SHINE, NotShadowCaster, NotShadowReceiver)).id();
    commands.entity(on).add_child(new);
    new
}

#[derive(Component)]
struct Dome;
#[derive(Component)]
struct Disc(bool);
#[derive(Component)]
struct Head;
#[derive(Component)]
struct Lamp;

/// The street lamps of the city.
#[derive(Resource, Default)]
struct Lamps {
    revision: Option<u64>,
    at: Vec<Vec3>,
    /// Where the camera was when they were chosen.
    from: Option<Vec3>,
}

fn mix(a: [f32; 3], b: [f32; 3], k: f32) -> [f32; 3] {
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * k)
}

fn soft(from: f32, to: f32, v: f32) -> f32 {
    let k = ((v - from) / (to - from)).clamp(0.0, 1.0);
    k * k * (3.0 - 2.0 * k)
}

/// Where the sun is, and the moon is across from it.
fn sun(hour: f32) -> Vec3 {
    let a = (hour - 6.0) / 12.0 * PI;
    Vec3::new(-a.cos() * 0.85, a.sin(), 0.55 * a.sin().abs().max(0.3)).normalize()
}

fn moon(hour: f32) -> Vec3 {
    let s = sun(hour);
    Vec3::new(-s.x, -s.y, s.z)
}

/// How dark it is, from 0 to 1.
pub fn dark(hour: f32) -> f32 {
    1.0 - soft(-0.12, 0.16, sun(hour).y)
}

/// The colour of the sky in a direction.
fn color(hour: f32, to: Vec3) -> [f32; 3] {
    let s = sun(hour);
    let up = to.y.clamp(0.0, 1.0).sqrt();
    let day = mix([0.72, 0.86, 0.95], [0.4, 0.65, 0.92], up);
    let night = mix([0.07, 0.1, 0.2], [0.02, 0.03, 0.085], up);
    // Red, where the sun goes down.
    let near = to.xz().normalize_or_zero().dot(s.xz().normalize_or_zero()) * 0.5 + 0.5;
    let low = (1.0 - (s.y.abs() / 0.33).min(1.0)) * (1.0 - up * 0.85);
    let red = mix([0.62, 0.47, 0.56], [1.0, 0.56, 0.28], near * near);
    mix(mix(day, night, dark(hour)), red, low * (0.35 + 0.6 * near))
}

const ROUND: usize = 32;
const HIGH: usize = 14;

fn dome(hour: f32) -> Mesh {
    let (mut at, mut colors, mut tris) = (vec![], vec![], vec![]);
    for j in 0..=HIGH {
        // Closer together near the horizon.
        let k = j as f32 / HIGH as f32 * 2.0 - 1.0;
        let up = k.abs().powf(1.6) * k.signum() * FRAC_PI_2;
        for i in 0..=ROUND {
            let a = i as f32 / ROUND as f32 * TAU;
            let to = Vec3::new(a.cos() * up.cos(), up.sin(), a.sin() * up.cos());
            at.push((to * FAR).to_array());
            let [r, g, b] = color(hour, to);
            colors.push(Color::srgb(r, g, b).to_linear().to_f32_array());
            if j < HIGH && i < ROUND {
                let n = (j * (ROUND + 1) + i) as u32;
                let m = n + ROUND as u32 + 1;
                tris.extend([n, n + 1, m, m, n + 1, m + 1]);
            }
        }
    }
    let up = vec![[0.0, 1.0, 0.0]; at.len()];
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD).with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, at).with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, up).with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors).with_inserted_indices(Indices::U32(tris))
}

/// Many small squares that look at the middle.
fn stars() -> Mesh {
    let (mut at, mut colors, mut tris) = (vec![], vec![], vec![]);
    let mut seed = 77u32;
    let mut next = || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (seed >> 8) as f32 / (1 << 24) as f32
    };
    for _ in 0..700 {
        let (a, y) = (next() * TAU, next() * 0.97 + 0.03);
        let to = Vec3::new(a.cos() * (1.0 - y * y).sqrt(), y, a.sin() * (1.0 - y * y).sqrt());
        let (x, z) = to.any_orthonormal_pair();
        let (size, light) = (2.5 + 5.0 * next().powi(4), 0.25 + 0.75 * next());
        let n = at.len() as u32;
        for (i, k) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            at.push(((to * 0.96 * FAR) + (x * i + z * k) * size).to_array());
            colors.push([light, light, light * 1.1, 1.0]);
        }
        tris.extend([n, n + 1, n + 2, n, n + 2, n + 3]);
    }
    let up = vec![[0.0, 1.0, 0.0]; at.len()];
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD).with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, at).with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, up).with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors).with_inserted_indices(Indices::U32(tris))
}

fn setup(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>) {
    let plain = || StandardMaterial { unlit: true, cull_mode: None, ..default() };
    let quiet = || (NoFrustumCulling, NotShadowCaster, NotShadowReceiver);
    let sky = materials.add(plain());
    commands.spawn((Name::new("Sky"), Dome, Mesh3d(meshes.add(dome(12.0))), MeshMaterial3d(sky.clone()), Transform::default(), quiet())).with_children(|c| {
        c.spawn((Mesh3d(meshes.add(stars())), MeshMaterial3d(sky), SHINE, quiet()));
        let ball = meshes.add(Sphere::new(1.0));
        for (is_sun, color, size) in [(true, Color::srgb(1.0, 0.95, 0.75), 170.0), (false, Color::srgb(0.92, 0.94, 1.0), 120.0)] {
            c.spawn((Disc(is_sun), Mesh3d(ball.clone()), MeshMaterial3d(materials.add(StandardMaterial { base_color: color, ..plain() })), Transform::from_scale(Vec3::splat(size)), quiet()));
        }
    });
    commands.insert_resource(Glow(materials.add(StandardMaterial { depth_bias: 4.0, ..plain() })));
    // Those that are not needed are hidden: even a dark light costs time in
    // every pixel around it.
    for _ in 0..LAMPS {
        commands.spawn((Lamp, Visibility::Hidden, PointLight { intensity: 0.0, range: 24.0, color: Color::srgb(1.0, 0.82, 0.55), ..default() }));
    }
    for _ in 0..HEADS {
        commands.spawn((Head, Visibility::Hidden, SpotLight { intensity: 0.0, range: 90.0, outer_angle: 0.6, inner_angle: 0.2, color: Color::srgb(1.0, 0.94, 0.8), ..default() }));
    }
}

fn ask(mut asked: MessageReader<Ask>, mut clock: ResMut<Clock>, mut town: ResMut<Town>, time: Res<Time<Real>>) {
    for a in asked.read() {
        match a {
            Ask::Hour(h) => town.city.hour = h.rem_euclid(24.0),
            Ask::Clock => clock.runs = !clock.runs,
            _ => {}
        }
    }
    if clock.runs {
        town.city.hour = (town.city.hour + time.delta_secs().min(0.1) * FAST).rem_euclid(24.0);
    }
}

/// Everything that depends on the hour.
#[allow(clippy::too_many_arguments)]
fn tell(mut commands: Commands, mut clock: ResMut<Clock>, town: Res<Town>, glow: Res<Glow>, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>, mut around: ResMut<GlobalAmbientLight>, mut clear: ResMut<ClearColor>, mut light: Single<(&mut DirectionalLight, &mut Transform), Without<Disc>>, dome_: Single<&Mesh3d, With<Dome>>, mut discs: Query<(&Disc, &mut Transform)>, camera: Single<Entity, With<Camera3d>>) {
    let hour = town.city.hour;
    if clock.shown.is_some_and(|h| (h - hour).abs() < 0.004) {
        return;
    }
    let night = dark(hour);
    let was = clock.shown.map(|_| clock.night);
    (clock.shown, clock.night) = (Some(hour), night);
    let (s, m) = (sun(hour), moon(hour));
    let (day, by_moon) = (soft(0.0, 0.3, s.y), soft(0.0, 0.3, m.y));
    let (sunlight, to) = &mut *light;
    if s.y > 0.0 {
        let warm = 1.0 - soft(0.05, 0.5, s.y);
        (sunlight.illuminance, sunlight.color) = (9000.0 * day, Color::srgb(1.0, 1.0 - 0.3 * warm, 1.0 - 0.6 * warm));
        **to = Transform::from_translation(s).looking_at(Vec3::ZERO, Vec3::Y);
    } else {
        (sunlight.illuminance, sunlight.color) = (750.0 * by_moon, Color::srgb(0.6, 0.73, 1.0));
        **to = Transform::from_translation(m).looking_at(Vec3::ZERO, Vec3::Y);
    }
    let [r, g, b] = mix([1.0, 1.0, 1.0], [0.5, 0.63, 1.0], night);
    (around.brightness, around.color) = (350.0 - 210.0 * night, Color::srgb(r, g, b));
    let [r, g, b] = color(hour, Vec3::X);
    clear.0 = Color::srgb(r, g, b);
    if let Some(mut old) = meshes.get_mut(&dome_.0) {
        *old = dome(hour);
    }
    for (d, mut t) in &mut discs {
        t.translation = if d.0 { s } else { m } * FAR * 0.93;
    }
    // Lamps go on when it gets dark.
    if was != Some(night) {
        if let Some(mut g) = materials.get_mut(&glow.0) {
            let k = soft(0.3, 0.8, night);
            g.base_color = Color::linear_rgb(k, k, k);
        }
        let on = if night > 0.35 { RenderLayers::from_layers(&[0, 1]) } else { RenderLayers::layer(0) };
        commands.entity(*camera).insert(on);
    }
}

/// Puts the lights to the street lamps that are nearest.
fn lamps(clock: Res<Clock>, town: Res<Town>, mut lamps: ResMut<Lamps>, camera: Single<&Transform, (With<Camera3d>, Without<Lamp>)>, mut lights: Query<(&mut PointLight, &mut Transform, &mut Visibility), With<Lamp>>, mut on: Local<f32>) {
    let k = soft(0.3, 0.8, clock.night);
    let news = lamps.revision != Some(town.city.revision());
    if news {
        lamps.revision = Some(town.city.revision());
        // Under the lamp itself, which hangs over the road.
        lamps.at = town.city.things().values().filter(|t| t.what == What::Prop(Prop::Lamp)).map(|t| crate::house::stand(&town.city, t).transform_point(Vec3::new(0.0, 4.9, 1.35))).collect();
    }
    // Where the camera looks, more or less.
    let eye = camera.translation + *camera.forward() * camera.translation.y.clamp(0.0, 150.0) * 0.7;
    if !news && *on == k && lamps.from.is_some_and(|f| f.distance(eye) < 6.0) {
        return;
    }
    (*on, lamps.from) = (k, Some(eye));
    let mut near: Vec<(f32, Vec3)> = if k > 0.0 { lamps.at.iter().map(|p| (p.distance_squared(eye), *p)).collect() } else { vec![] };
    if near.len() > LAMPS {
        near.select_nth_unstable_by(LAMPS, |a, b| a.0.total_cmp(&b.0));
    }
    for (i, (mut l, mut t, mut v)) in lights.iter_mut().enumerate() {
        *v = Visibility::Hidden;
        if let Some(n) = near.get(i) {
            (l.intensity, t.translation, *v) = (3.2e5 * k, n.1, Visibility::Visible);
        }
    }
}

/// Lights in front of the vehicles that are nearest, at night and in tunnels.
fn heads(clock: Res<Clock>, town: Res<Town>, yard: Res<Yard>, streets: Res<Streets>, camera: Single<&Transform, (With<Camera3d>, Without<Head>)>, mut lights: Query<(&mut SpotLight, &mut Transform, &mut Visibility), With<Head>>) {
    let k = soft(0.3, 0.8, clock.night);
    let eye = camera.translation;
    let under = |p: Vec3| p.distance_squared(eye) < 250.0 * 250.0 && town.city.ground().height(p.x, p.z) > p.y + 3.0;
    let trains = yard.trains().filter_map(|(r, _)| Some((train::place(r.poses.first()?), Vec3::new(3.6, 2.4, 0.0), 5.0e6)));
    let cars = streets.poses.iter().map(|p| (train::place(&p.2), Vec3::new(2.4, 0.9, 0.0), 1.6e6));
    let mut near: Vec<_> = trains.chain(cars).filter_map(|(at, by, light)| {
        let k = if under(at.translation) { 1.0 } else { k };
        (k > 0.0).then(|| (at.translation.distance_squared(eye), at, by, light * k))
    }).collect();
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (i, (mut l, mut t, mut v)) in lights.iter_mut().enumerate() {
        v.set_if_neq(if i < near.len() { Visibility::Visible } else { Visibility::Hidden });
        if let Some((_, at, by, light)) = near.get(i) {
            l.intensity = *light;
            // Along the way, and a little down.
            *t = Transform::from_translation(at.transform_point(*by)).with_rotation(at.rotation * Quat::from_rotation_y(-FRAC_PI_2) * Quat::from_rotation_x(-0.1));
        }
    }
}

/// The sky is as far away from everywhere.
fn follow(camera: Single<&Transform, (With<Camera3d>, Without<Dome>)>, mut dome: Single<&mut Transform, With<Dome>>) {
    dome.translation = camera.translation;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_dark_at_night_only() {
        for h in [8.0, 10.0, 13.0, 16.0] {
            assert!(dark(h) < 0.01 && sun(h).y > 0.4, "{h}");
        }
        for h in [0.0, 2.0, 4.0, 20.0, 22.0] {
            assert!(dark(h) > 0.99 && moon(h).y > 0.4, "{h}");
        }
        // Nothing jumps, also not at midnight.
        for i in 0..2400 {
            let (a, b) = (i as f32 / 100.0, (i + 1) as f32 / 100.0 % 24.0);
            assert!((dark(a) - dark(b)).abs() < 0.03 && sun(a).distance(sun(b)) < 0.02);
            for to in [Vec3::X, Vec3::Y, Vec3::NEG_X, Vec3::Z] {
                let (p, q) = (color(a, to), color(b, to));
                assert!((0..3).all(|k| (p[k] - q[k]).abs() < 0.03 && (0.0..=1.0).contains(&p[k])), "{a}");
            }
        }
    }
}
