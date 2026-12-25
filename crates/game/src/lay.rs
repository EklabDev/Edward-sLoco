//! Laying track with the mouse and the keyboard.

use crate::camera::{View, ground};
use crate::train::{self, Yard};
use crate::{Ask, Pointer, Step, Town, toy};
use bevy::math::DVec3;
use bevy::prelude::*;
use track::{End, Kind, Len, Own, skin};
use world::{Command, Laid, On, to_track, to_world};

pub fn plugin(app: &mut App) {
    app.init_resource::<Lay>().init_resource::<Ghost>().add_systems(Startup, setup).add_systems(Update, ((keys, mouse).chain().in_set(Step::Input), (change, plan, haunt).chain().in_set(Step::Change), arrows.in_set(Step::Look)));
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tool {
    /// Look around and choose things.
    #[default]
    Look,
    Straight,
    Left,
    Right,
    Up,
    Down,
    /// Draw track by hand.
    Draw,
}

impl Tool {
    pub fn lays_pieces(self) -> bool {
        !matches!(self, Self::Look | Self::Draw)
    }
}

/// How track is laid at the moment.
#[derive(Resource)]
pub struct Lay {
    pub tool: Tool,
    /// In full pieces.
    pub length: f64,
    pub radius: f64,
    pub angle: f64,
    /// How much a slope climbs, in millimetres.
    pub rise: f64,
    /// The end where the next piece goes. None for a new track.
    pub end: Option<End>,
    /// The direction of a piece that is not attached.
    yaw: f64,
    /// A piece that was clicked.
    pub chosen: Option<u32>,
    /// What a click would lay.
    plan: Vec<Laid>,
    line: Option<Line>,
    /// Where the mouse went down, if it is still there.
    down: Option<Vec2>,
}

/// Track that is being drawn.
struct Line {
    from: Option<End>,
    to: Option<End>,
    round: bool,
    points: Vec<DVec3>,
}

impl Default for Lay {
    fn default() -> Self {
        Self { tool: Tool::Look, length: 2.0, radius: 360.0, angle: 30.0, rise: 30.0, end: None, yaw: 0.0, chosen: None, plan: vec![], line: None, down: None }
    }
}

impl Lay {
    /// Whether the left button moves the view.
    pub fn grabs(&self) -> bool {
        self.tool == Tool::Look
    }

    fn piece(&self) -> (Kind, Own) {
        let slope = |rise: f64| Kind::Straight { length: Len::Units(self.length.max(2.0)), rise };
        let bend = || Own::from_iter([("radius".to_string(), self.radius.into()), ("angle".to_string(), self.angle.into())]);
        match self.tool {
            Tool::Left => (Kind::Curve { left: true, rise: 0.0 }, bend()),
            Tool::Right => (Kind::Curve { left: false, rise: 0.0 }, bend()),
            Tool::Up => (slope(self.rise), Own::new()),
            Tool::Down => (slope(-self.rise), Own::new()),
            _ => (Kind::Straight { length: Len::Units(self.length), rise: 0.0 }, Own::new()),
        }
    }
}

fn keys(keys: Res<ButtonInput<KeyCode>>, pointer: Res<Pointer>, view: Res<View>, yard: Res<Yard>, mut ask: MessageWriter<Ask>) {
    if !pointer.keys || keys.any_pressed([KeyCode::SuperLeft, KeyCode::SuperRight, KeyCode::ControlLeft, KeyCode::ControlRight]) {
        return;
    }
    let sky = *view == View::Sky;
    let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    for k in keys.get_just_pressed() {
        let a = match k {
            KeyCode::Space => Ask::Go,
            KeyCode::KeyF => if sky { Ask::Ride } else { Ask::Leave },
            KeyCode::KeyV => Ask::NextSeat,
            KeyCode::Escape if !sky => Ask::Leave,
            _ if !sky => continue,
            KeyCode::Escape => Ask::Tool(Tool::Look),
            KeyCode::Digit1 => Ask::Tool(Tool::Straight),
            KeyCode::Digit2 => Ask::Tool(Tool::Left),
            KeyCode::Digit3 => Ask::Tool(Tool::Right),
            KeyCode::Digit4 => Ask::Tool(Tool::Up),
            KeyCode::Digit5 => Ask::Tool(Tool::Down),
            KeyCode::Digit6 => Ask::Tool(Tool::Draw),
            KeyCode::Enter | KeyCode::NumpadEnter => Ask::Build,
            KeyCode::Backspace | KeyCode::Delete => Ask::Remove,
            KeyCode::KeyN => Ask::Elsewhere,
            KeyCode::KeyR => Ask::Turn(if shift { 15.0 } else { -15.0 }),
            KeyCode::KeyC => Ask::Close,
            KeyCode::KeyT => Ask::Train(if yard.cars() > 0 { 0 } else { 3 }),
            _ => continue,
        };
        ask.write(a);
    }
}

/// How near the mouse has to be to an end, in pixels.
const NEAR: f32 = 34.0;

/// The open end under the mouse.
fn end_at(town: &Town, camera: &Camera, eye: &GlobalTransform, at: Vec2, but: Option<End>) -> Option<End> {
    let solved = town.city.solved();
    let far = |e: &End| Some(camera.world_to_viewport(eye, to_world(solved.port(*e)?.pos)).ok()?.distance(at));
    solved.open.iter().filter(|e| Some(**e) != but).filter_map(|e| Some((far(e)?, *e))).filter(|f| f.0 < NEAR).min_by(|a, b| a.0.total_cmp(&b.0)).map(|f| f.1)
}

/// The piece under a ray, and how far away it is.
fn piece_at(town: &Town, ray: Ray3d) -> Option<(u32, f32)> {
    let mut best: Option<(u32, f32)> = None;
    for p in &town.city.solved().pieces {
        let half = (p.fields.half() * world::SCALE) as f32;
        for r in &p.routes {
            let n = (r.length() / 20.0).ceil() as usize;
            for s in (0..=n).map(|i| r.spot(r.length() * i as f64 / n.max(1) as f64)) {
                let to = to_world(s.p) - ray.origin;
                let along = to.dot(*ray.direction);
                if along > 0.0 && (to - *ray.direction * along).length() < half && best.is_none_or(|b| along < b.1) {
                    best = Some((p.id, along));
                }
            }
        }
    }
    best
}

#[allow(clippy::too_many_arguments)]
fn mouse(buttons: Res<ButtonInput<MouseButton>>, pointer: Res<Pointer>, mut view: ResMut<View>, town: Res<Town>, yard: Res<Yard>, mut lay: ResMut<Lay>, camera: Single<(&Camera, &GlobalTransform), With<Camera3d>>, mut ask: MessageWriter<Ask>) {
    if *view != View::Sky {
        return;
    }
    let (camera, eye) = *camera;
    let ray = pointer.at.and_then(|at| Some((at, camera.viewport_to_world(eye, at).ok()?)));
    if buttons.just_released(MouseButton::Left) {
        let still = lay.down.take().zip(pointer.at).is_some_and(|(a, b)| a.distance(b) < 5.0);
        if lay.tool == Tool::Draw && lay.line.is_some() {
            ask.write(Ask::Build);
        } else if let Some((at, ray)) = ray.filter(|_| still) {
            let car = train::hit(&yard, ray, &town);
            let piece = piece_at(&town, ray);
            match car {
                Some((car, far)) if lay.tool == Tool::Look && piece.is_none_or(|p| far < p.1) => *view = View::Seat { car, seat: 0, yaw: 0.0, pitch: 0.0 },
                _ if lay.tool == Tool::Look => lay.chosen = piece.map(|p| p.0),
                _ => match lay.end.and_then(|now| end_at(&town, camera, eye, at, Some(now))) {
                    // On from there, instead of from where it was.
                    Some(other) => lay.end = Some(other),
                    None => _ = ask.write(Ask::Build),
                },
            }
        }
        return;
    }
    let Some((at, ray)) = ray else { return };
    let Some(place) = ground(ray).map(to_track) else { return };
    if buttons.just_pressed(MouseButton::Left) {
        lay.down = Some(at);
        if lay.tool == Tool::Draw {
            lay.line = Some(Line { from: end_at(&town, camera, eye, at, None), to: None, round: false, points: vec![place] });
        }
    }
    if let Some(line) = &mut lay.line {
        if line.points.last().is_none_or(|p| p.distance(place) > 12.0) {
            line.points.push(place);
        }
        line.to = end_at(&town, camera, eye, at, line.from);
        let long: f64 = line.points.windows(2).map(|w| w[0].distance(w[1])).sum();
        line.round = line.from.is_none() && line.to.is_none() && long > 1000.0 && place.distance(line.points[0]) < 150.0;
    }
}

/// Works out what a click would lay.
fn plan(mut lay: ResMut<Lay>, town: Res<Town>, pointer: Res<Pointer>, view: Res<View>, camera: Single<(&Camera, &GlobalTransform), With<Camera3d>>) {
    let lay = &mut *lay;
    let (camera, eye) = *camera;
    let solved = town.city.solved();
    lay.end = lay.end.filter(|e| solved.open.contains(e));
    lay.chosen = lay.chosen.filter(|id| solved.piece(*id).is_some());
    lay.plan = match lay.tool {
        _ if *view != View::Sky => vec![],
        Tool::Look => vec![],
        Tool::Draw => lay.line.as_ref().and_then(|l| world::stroke(&town.city, &l.points, l.from, l.to, l.round)).unwrap_or_default(),
        _ => {
            // A new track can also begin at an end under the mouse.
            let near = || pointer.at.and_then(|at| end_at(&town, camera, eye, at, None));
            let place = || Some(On::Ground(to_track(ground(camera.viewport_to_world(eye, pointer.at?).ok()?)?).with_z(0.0), lay.yaw));
            let on = lay.end.or_else(near).map(On::End).or_else(place);
            let (kind, own) = lay.piece();
            on.map(|on| Laid { kind, own, on }).into_iter().collect()
        }
    };
}

fn change(mut asked: MessageReader<Ask>, mut lay: ResMut<Lay>, mut town: ResMut<Town>, time: Res<Time<Real>>) {
    for a in asked.read() {
        let command = match *a {
            Ask::Tool(t) => {
                (lay.tool, lay.line) = (t, None);
                if t != Tool::Look {
                    lay.chosen = None;
                }
                continue;
            }
            Ask::Turn(by) => {
                lay.yaw = (lay.yaw + by).rem_euclid(360.0);
                continue;
            }
            Ask::Elsewhere => {
                lay.end = None;
                if !lay.tool.lays_pieces() {
                    lay.tool = Tool::Straight;
                }
                continue;
            }
            Ask::Build => {
                lay.line = None;
                Ok(Command::Lay(std::mem::take(&mut lay.plan)))
            }
            Ask::Close => town.city.close().map(Command::Lay),
            Ask::Example => Ok(Command::Lay(world::City::example())),
            Ask::Remove => {
                // What is chosen, or the piece that was laid last.
                let Some(id) = lay.chosen.or(lay.end.map(|e| e.0)) else { continue };
                let before = town.city.solved().piece(id).and_then(|_| town.city.track().piece(id)?.on).map(|a| a.to);
                if lay.chosen.take().is_none() {
                    lay.end = before;
                }
                Ok(Command::Remove(vec![id]))
            }
            _ => continue,
        };
        let adds = matches!(&command, Ok(Command::Lay(_)));
        if matches!(&command, Ok(Command::Lay(l)) if l.is_empty()) {
            continue;
        }
        match command.and_then(|c| town.city.apply(c)) {
            Ok(new) if adds => {
                // On from the far end of what was laid.
                lay.end = new.last().map(|id| End(*id, 1)).filter(|e| town.city.solved().open.contains(e));
                if town.city.solved().open.is_empty() {
                    lay.tool = Tool::Look;
                    town.say(&time, "The circuit is closed.", false);
                }
            }
            Ok(_) => {}
            Err(e) => town.say(&time, e, true),
        }
    }
}

/// Track that is not there yet, or that is chosen.
#[derive(Resource, Default)]
struct Ghost {
    /// What is shown, to notice when it changes.
    plan: Vec<Laid>,
    chosen: Option<u32>,
    revision: u64,
    shown: Vec<Entity>,
    /// Why it cannot be laid.
    pub why: Option<String>,
}

#[derive(Resource)]
struct Tints {
    good: Handle<StandardMaterial>,
    bad: Handle<StandardMaterial>,
    chosen: Handle<StandardMaterial>,
}

fn setup(mut commands: Commands, mut materials: ResMut<Assets<StandardMaterial>>, mut gizmos: ResMut<GizmoConfigStore>) {
    let mut tint = |r, g, b| materials.add(StandardMaterial { base_color: Color::srgba(r, g, b, 0.55), alpha_mode: AlphaMode::Blend, unlit: true, depth_bias: 50.0, ..default() });
    commands.insert_resource(Tints { good: tint(0.25, 0.6, 1.0), bad: tint(1.0, 0.25, 0.2), chosen: tint(1.0, 0.8, 0.2) });
    let (config, _) = gizmos.config_mut::<DefaultGizmoConfigGroup>();
    config.line.width = 5.0;
    config.depth_bias = -1.0;
}

fn haunt(mut commands: Commands, lay: Res<Lay>, mut town: ResMut<Town>, mut ghost: ResMut<Ghost>, tints: Res<Tints>, time: Res<Time<Real>>, mut meshes: ResMut<Assets<Mesh>>) {
    if ghost.plan == lay.plan && ghost.chosen == lay.chosen && ghost.revision == town.city.revision() {
        return;
    }
    ghost.shown.drain(..).for_each(|e| commands.entity(e).despawn());
    (ghost.plan, ghost.chosen, ghost.revision) = (lay.plan.clone(), lay.chosen, town.city.revision());
    let mut show = |p: &track::Solid, tint: &Handle<StandardMaterial>| {
        let skin = skin::piece(p);
        // A little higher, to be seen on top of track that is there.
        let at = Transform::from_translation(to_world(skin.from) + Vec3::Y * 0.04);
        ghost.shown.push(commands.spawn((Mesh3d(meshes.add(toy::track(&skin, false))), MeshMaterial3d(tint.clone()), at, bevy::light::NotShadowCaster)).id());
    };
    if let Some(p) = lay.chosen.and_then(|id| town.city.solved().piece(id)) {
        show(p, &tints.chosen);
    }
    if !lay.plan.is_empty() {
        let (pieces, fine) = town.city.preview(lay.plan.clone());
        pieces.iter().for_each(|p| show(p, if fine.is_ok() { &tints.good } else { &tints.bad }));
        let why = fine.err();
        if let Some(e) = why.clone().filter(|_| why != ghost.why) {
            town.say(&time, e, true);
        }
        ghost.why = why;
    }
}

/// Shows the open ends, and where the next piece goes.
fn arrows(mut gizmos: Gizmos, lay: Res<Lay>, town: Res<Town>, view: Res<View>, eye: Single<&GlobalTransform, With<Camera3d>>) {
    if *view != View::Sky || lay.tool == Tool::Look {
        return;
    }
    let solved = town.city.solved();
    for e in &solved.open {
        let Some(p) = solved.port(*e) else { continue };
        let at = to_world(p.pos + DVec3::Z * 12.0);
        // As large on the screen from far away.
        let long = (eye.translation().distance(at) * 0.045).max(2.0);
        let color = if lay.end == Some(*e) && lay.tool.lays_pieces() { Color::srgb(1.0, 0.55, 0.1) } else { Color::srgb(0.1, 0.75, 0.3) };
        gizmos.arrow(at, at + toy::direction(p.dir()) * long, color).with_tip_length(long * 0.4);
    }
}
