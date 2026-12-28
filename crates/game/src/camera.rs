//! Two ways to look at the world: from the sky, and from a seat.

use crate::files::Settings;
use crate::pad::Pad;
use crate::streets::{self, Streets};
use crate::train::{self, Yard};
use crate::{Ask, Pointer, Step, Town};
use bevy::input::gestures::PinchGesture;
use bevy::prelude::*;
use std::f32::consts::{FRAC_PI_2, PI};

pub fn plugin(app: &mut App) {
    app.init_resource::<View>().init_resource::<Sky>().add_systems(Startup, setup).add_systems(Update, (ask.in_set(Step::Change), (along, sky, sit).chain().in_set(Step::Look)));
}

#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub enum View {
    #[default]
    Sky,
    /// In a vehicle, turned so far to the left and up.
    Seat { car: usize, seat: usize, yaw: f32, pitch: f32 },
    /// The same in a car on the road.
    Auto { id: u64, seat: usize, yaw: f32, pitch: f32 },
}

/// A view from above: what it looks at, from which side, how steeply, and from
/// how far.
#[derive(Clone, Copy)]
struct Aim {
    focus: Vec3,
    yaw: f32,
    pitch: f32,
    far: f32,
}

impl Aim {
    fn place(&self) -> Transform {
        let turn = Quat::from_euler(EulerRot::YXZ, self.yaw, -self.pitch, 0.0);
        Transform::from_translation(self.focus + turn * Vec3::Z * self.far).with_rotation(turn)
    }
}

#[derive(Resource)]
struct Sky {
    /// Where it should be. The camera follows softly.
    aim: Aim,
    now: Aim,
}

impl Default for Sky {
    fn default() -> Self {
        let aim = Aim { focus: Vec3::ZERO, yaw: 0.45, pitch: 0.75, far: 230.0 };
        Self { aim, now: aim }
    }
}

const LOWEST: f32 = 0.1;
const NEAREST: f32 = 6.0;

fn setup(mut commands: Commands, sky: Res<Sky>) {
    commands.spawn((
        Name::new("Camera"),
        Camera3d::default(),
        // Near enough for a seat, and far enough to see all of the largest map.
        Projection::Perspective(PerspectiveProjection { near: 0.05, far: 8000.0, fov: 0.8, ..default() }),
        sky.now.place(),
    ));
}

fn ask(mut asked: MessageReader<Ask>, mut view: ResMut<View>, mut sky: ResMut<Sky>, yard: Res<Yard>, cars: Res<Streets>, mut town: ResMut<Town>, time: Res<Time<Real>>) {
    for a in asked.read() {
        match a {
            Ask::Ride if yard.cars() > 0 => *view = View::Seat { car: 0, seat: 0, yaw: 0.0, pitch: 0.0 },
            Ask::Ride | Ask::Drive => match cars.poses.first() {
                Some((id, ..)) => *view = View::Auto { id: *id, seat: 0, yaw: 0.0, pitch: 0.0 },
                None => town.say(&time, "Put a train on the track first, or build a road for cars.", true),
            },
            Ask::NextSeat => {
                if let View::Auto { id, seat, yaw, pitch } = &mut *view {
                    *seat += 1;
                    if cars.pose(*id).is_none_or(|c| *seat >= streets::seats(c.0).len()) {
                        (*id, *seat) = (cars.next(*id).unwrap_or(*id), 0);
                    }
                    (*yaw, *pitch) = (0.0, 0.0);
                }
                if let View::Seat { car, seat, yaw, pitch } = &mut *view {
                    *seat += 1;
                    if *seat >= yard.run().map_or(1, |r| train::seats(r, *car).len()) {
                        (*car, *seat) = ((*car + 1) % yard.cars().max(1), 0);
                    }
                    (*yaw, *pitch) = (0.0, 0.0);
                }
            }
            // Near enough to work on it.
            Ask::Open(id) => if let Some(t) = town.city.things().get(id) {
                let [a, b] = t.around();
                sky.aim.focus = world::to_world(t.place((a + b).with_z(0.0) / 2.0));
                sky.aim.far = (a.distance(b) as f32 * 2.6).clamp(22.0, 140.0);
            },
            Ask::Model(i) => {
                let [x, z, far] = world::models::VIEWS[*i];
                (*view, sky.aim) = (View::Sky, Aim { focus: Vec3::new(x, 0.0, z), far, ..Sky::default().aim });
            }
            Ask::Leave if *view != View::Sky => {
                let car = if let View::Auto { id, .. } = *view { cars.pose(id).map(|c| world::to_world(c.1.at)) } else { train::middle(&yard) };
                *view = View::Sky;
                // Up from where the vehicle is.
                if let Some(at) = car {
                    sky.aim.focus = at.with_y(0.0);
                    sky.aim.far = sky.aim.far.clamp(40.0, 160.0);
                    sky.now = Aim { far: 15.0, ..sky.aim };
                }
            }
            _ => {}
        }
    }
}

/// During the first steps, the place where the next piece goes stays in view.
fn along(steps: Res<crate::steps::Steps>, lay: Res<crate::lay::Lay>, town: Res<Town>, mut sky: ResMut<Sky>, mut last: Local<Option<track::End>>) {
    if !steps.on || lay.end == *last {
        return;
    }
    *last = lay.end;
    if let Some(p) = lay.end.and_then(|e| town.city.solved().port(e)) {
        let to = world::to_world(p.pos) + crate::toy::direction(p.dir()) * 25.0;
        if to.distance(sky.aim.focus) > sky.aim.far * 0.18 {
            sky.aim.focus = to;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn sky(view: Res<View>, mut sky: ResMut<Sky>, town: Res<Town>, pointer: Res<Pointer>, pad: Res<Pad>, settings: Res<Settings>, lay: Res<crate::lay::Lay>, keys: Res<ButtonInput<KeyCode>>, mouse: Res<ButtonInput<MouseButton>>, mut pinch: MessageReader<PinchGesture>, time: Res<Time<Real>>, mut camera: Single<(&Camera, &mut Transform), With<Camera3d>>) {
    let pinched: f32 = pinch.read().map(|p| p.0).sum();
    if *view != View::Sky {
        return;
    }
    let dt = time.delta_secs().min(0.1);
    let size = town.city.map().size();
    let aim = &mut sky.aim;
    // Cmd+D and Cmd+A are for what is chosen, and not to move.
    let command = keys.any_pressed([KeyCode::SuperLeft, KeyCode::SuperRight, KeyCode::ControlLeft, KeyCode::ControlRight]);
    let held = |a, b| pointer.keys && !command && (keys.pressed(a) || keys.pressed(b));
    let axis = |a: bool, b: bool| a as i32 as f32 - b as i32 as f32;
    let go = Vec2::new(axis(held(KeyCode::KeyD, KeyCode::ArrowRight), held(KeyCode::KeyA, KeyCode::ArrowLeft)), axis(held(KeyCode::KeyS, KeyCode::ArrowDown), held(KeyCode::KeyW, KeyCode::ArrowUp)));
    let mut by = (go.normalize_or_zero() + pad.go) * aim.far * 0.9 * dt;
    let turn = settings.turn * Vec2::new(1.0, if settings.flip { -1.0 } else { 1.0 });
    aim.yaw -= pad.turn.x * turn.x * 2.2 * dt;
    aim.pitch += pad.turn.y * turn.y * 1.4 * dt;
    if pointer.grip {
        if mouse.pressed(MouseButton::Right) {
            aim.yaw -= pointer.by.x * turn.x * 0.006;
            aim.pitch += pointer.by.y * turn.y * 0.005;
        } else if mouse.pressed(MouseButton::Middle) || lay.pans() && mouse.pressed(MouseButton::Left) {
            // The ground stays under the mouse, more or less.
            by -= pointer.by * aim.far * 0.0011 * Vec2::new(1.0, 1.0 / aim.pitch.sin().max(0.35));
        }
    }
    aim.yaw += axis(held(KeyCode::KeyQ, KeyCode::KeyQ), held(KeyCode::KeyE, KeyCode::KeyE)) * 1.8 * dt;
    let turn = Quat::from_rotation_y(aim.yaw);
    aim.focus += turn * Vec3::new(by.x, 0.0, by.y);

    let zoom = (-pointer.scroll * 0.12 - pinched).exp();
    if zoom != 1.0 {
        let far = (aim.far * zoom).clamp(NEAREST, size * 1.7);
        // Towards the place under the mouse.
        let ray = pointer.at.and_then(|at| camera.0.viewport_to_world(&GlobalTransform::from(*camera.1), at).ok());
        if let Some(p) = ray.and_then(|r| town.city.ground().hit(r.origin, *r.direction)) {
            let k = 1.0 - far / aim.far;
            aim.focus += (p - aim.focus).clamp_length_max(aim.far * 1.5) * k;
        }
        aim.far = far;
    }
    aim.pitch = aim.pitch.clamp(LOWEST, FRAC_PI_2 - 0.02);
    let edge = size / 2.0;
    aim.focus = aim.focus.clamp(Vec3::new(-edge, f32::MIN, -edge), Vec3::new(edge, f32::MAX, edge));
    // It looks at the land, or at the water over it.
    let high = |p: Vec3| town.city.ground().height(p.x, p.z).max(town.city.ground().land().water());
    aim.focus.y = high(aim.focus);

    let k = 1.0 - (-14.0 * dt).exp();
    let Sky { aim, now } = &mut *sky;
    now.focus = now.focus.lerp(aim.focus, k);
    now.yaw += (aim.yaw - now.yaw) * k;
    now.pitch += (aim.pitch - now.pitch) * k;
    now.far += (aim.far - now.far) * k;
    let mut place = now.place();
    // Never inside a hill.
    if place.translation.xz().abs().max_element() < edge {
        place.translation.y = place.translation.y.max(high(place.translation) + 1.5);
    }
    *camera.1 = place;
}

#[allow(clippy::too_many_arguments)]
pub fn sit(mut view: ResMut<View>, yard: Res<Yard>, cars: Res<Streets>, pointer: Res<Pointer>, pad: Res<Pad>, settings: Res<Settings>, time: Res<Time<Real>>, mouse: Res<ButtonInput<MouseButton>>, mut camera: Single<&mut Transform, With<Camera3d>>) {
    let (View::Seat { mut yaw, mut pitch, .. } | View::Auto { mut yaw, mut pitch, .. }) = *view else { return };
    let mut by = -pad.turn * Vec2::new(2.4, 1.6) * time.delta_secs().min(0.05);
    if pointer.grip && !pad.on && (mouse.pressed(MouseButton::Left) || mouse.pressed(MouseButton::Right)) {
        by += pointer.by * Vec2::new(0.005, 0.004);
    }
    by *= settings.turn * Vec2::new(1.0, if settings.flip { -1.0 } else { 1.0 });
    if by != Vec2::ZERO {
        yaw = (yaw + by.x + PI).rem_euclid(2.0 * PI) - PI;
        pitch = (pitch + by.y).clamp(-1.2, 1.2);
    }
    let new = match *view {
        // The train may be shorter now.
        View::Seat { car, seat, .. } => View::Seat { car: car.min(yard.cars().max(1) - 1), seat, yaw, pitch },
        View::Auto { id, seat, .. } => View::Auto { id, seat, yaw, pitch },
        View::Sky => return,
    };
    if *view != new {
        *view = new;
    }
    let at = match new {
        View::Seat { car, seat, .. } => train::seat(&yard, car, seat),
        View::Auto { id, seat, .. } => streets::seat(&cars, id, seat),
        View::Sky => None,
    };
    if let Some(at) = at {
        // Vehicles look along x, and cameras against z.
        camera.translation = at.translation;
        camera.rotation = at.rotation * Quat::from_euler(EulerRot::YXZ, yaw - FRAC_PI_2, pitch - 0.06, 0.0);
    }
}
