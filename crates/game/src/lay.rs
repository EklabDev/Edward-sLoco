//! The hand of the player: laying, choosing, moving and copying track with the
//! mouse and the keyboard.

use crate::camera::View;
use crate::house::{Looks, stand, thing_at};
use crate::kit::{self, Kit};
use crate::streets::{self, Streets};
use crate::bars::Bars;
use crate::train::{self, Yard};
use crate::{Ask, Pointer, Step, Town, toy};
use bevy::math::DVec3;
use bevy::prelude::*;
use std::collections::BTreeSet;
use std::sync::Arc;
use track::{End, Kind, Len, Own, Solid, Sort, skin};
use world::{Clip, Command, Dab, Laid, On, Put, Thing, Way, to_track, to_world};

pub fn plugin(app: &mut App) {
    app.init_resource::<Lay>()
        .init_resource::<Ghost>()
        .add_systems(Startup, setup)
        .add_systems(Update, ((keys, mouse).chain().in_set(Step::Input), (change, plan, haunt).chain().in_set(Step::Change), (arrows, ring).in_set(Step::Look)));
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tool {
    /// Look around, choose things and move them.
    #[default]
    Select,
    /// Lay the piece from the toolbox.
    Piece,
    /// Draw track by hand.
    Draw,
    /// Join two ends.
    Join,
    /// Put down copies.
    Paste,
    /// Shape and paint the land.
    Land,
    /// Change a building.
    House,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Stroke {
    Raise,
    Lower,
    Smooth,
    Flatten,
    Paint,
}

/// How the land is shaped.
pub struct Brush {
    pub stroke: Stroke,
    /// In metres.
    pub radius: f32,
    /// From 1 to 10.
    pub force: f32,
    pub paint: world::Paint,
    /// How high the land was where a stroke began.
    level: f32,
    count: u64,
}

pub const RADIUS: [f32; 2] = [3.0, 120.0];

#[derive(Resource)]
pub struct Lay {
    pub tool: Tool,
    /// What the toolbox gave, with everything that was set for it.
    pub kind: Kind,
    pub own: Own,
    /// The end where the next piece goes. None for a new track.
    pub end: Option<End>,
    /// Which of its own ends goes there.
    mine: usize,
    /// The direction of what is not attached.
    yaw: f64,
    pub chosen: BTreeSet<u32>,
    /// Every click chooses one more, and a drag draws a frame, without a key.
    pub several: bool,
    /// What the right button opened.
    pub menu: Option<Menu>,
    /// How far the mouse went since the right button went down.
    turned: Option<f32>,
    /// What was copied.
    pub clip: Option<Arc<Clip>>,
    /// What is being put down.
    hold: Option<Arc<Clip>>,
    /// Something is on its way from the toolbox, with the button held.
    pub carried: bool,
    pub brush: Brush,
    /// The building that is open.
    house: Option<u32>,
    /// Things go exactly where the mouse is, and not beside a road.
    free: bool,
    /// What a click would do.
    plan: Option<Command>,
    line: Option<Line>,
    drag: Option<Drag>,
    /// One corner of a frame around things to choose.
    frame: Option<Vec2>,
    /// Where the mouse went down, if it is still there.
    down: Option<Vec2>,
    /// All ends were joined just now, so the hand is empty.
    closed: bool,
    /// Joining takes a search, so its answer is kept.
    found: Option<Joint>,
}

/// Two ends, the revision of the city, and what joins them there.
type Joint = (End, End, u64, Result<Command, String>);

/// Track that is being drawn.
struct Line {
    from: Option<End>,
    to: Option<End>,
    round: bool,
    points: Vec<DVec3>,
}

/// Pieces that are being moved.
struct Drag {
    clip: Arc<Clip>,
    middle: DVec3,
    from: DVec3,
    moved: bool,
    /// How far it was turned on the way.
    yaw: f64,
    /// It hangs on the mouse without a button, until the next click.
    held: bool,
}

/// The menu of the right button.
pub struct Menu {
    /// The point of a junction that was clicked.
    pub point: Option<End>,
    /// In the window, and on the land.
    pub at: Vec2,
    place: Option<DVec3>,
    /// What would join the pieces that are chosen, or why nothing does. None
    /// if there are not two of them.
    pub bridge: Option<Result<(), String>>,
    /// It is new, and the click that opened it is not one beside it.
    pub fresh: bool,
}

impl Default for Lay {
    fn default() -> Self {
        Self {
            tool: Tool::Select,
            kind: Kind::Straight { length: Len::Units(2.0), rise: 0.0 },
            own: Own::new(),
            end: None,
            mine: 0,
            yaw: 0.0,
            chosen: BTreeSet::new(),
            several: false,
            menu: None,
            turned: None,
            clip: None,
            hold: None,
            carried: false,
            brush: Brush { stroke: Stroke::Raise, radius: 25.0, force: 5.0, paint: world::Paint::Sand, level: 0.0, count: 0 },
            house: None,
            free: false,
            plan: None,
            line: None,
            drag: None,
            frame: None,
            down: None,
            closed: false,
            found: None,
        }
    }
}

impl Lay {
    /// Whether the left button moves the view.
    pub fn pans(&self) -> bool {
        self.tool == Tool::Select && self.drag.is_none() && self.frame.is_none() && self.down.is_some()
    }

    /// For another city. What was copied can go there.
    pub fn begin_again(&mut self) {
        let mut new = Self { clip: self.clip.take(), ..default() };
        // Strokes are counted on, because every one has its own number.
        std::mem::swap(&mut new.brush, &mut self.brush);
        *self = new;
    }

    fn take(&mut self, tool: Tool) {
        (self.tool, self.line, self.drag, self.frame, self.mine, self.closed) = (tool, None, None, None, 0, false);
        self.menu = None;
        if tool != Tool::Select {
            self.chosen.clear();
            self.several = false;
        }
    }

    /// Takes what is chosen off the land, with the mouse at a place.
    fn lift(&mut self, town: &Town, from: DVec3, held: bool) {
        let (part, middle) = town.city.copy(&self.chosen);
        self.drag = Some(Drag { clip: Arc::new(Clip::new(part, town.city.track())), middle, from, moved: held, yaw: 0.0, held });
    }

    /// Whether something hangs on the mouse until the next click.
    pub fn carries(&self) -> bool {
        self.drag.as_ref().is_some_and(|d| d.held)
    }

    /// After undo or redo, the hand is where it was then: building goes on from
    /// the end that is free again, and what was removed and came back is chosen.
    fn follow(&mut self, city: &world::City, t: &world::Turned, undo: bool) {
        if self.closed && self.tool == Tool::Select && self.chosen.is_empty() && !t.went.is_empty() {
            self.take(Tool::Piece);
        }
        let far = |id: u32| city.solved().open.iter().filter(|e| e.0 == id).max_by_key(|e| e.1 == 1).copied();
        match self.tool {
            Tool::Piece => {
                let free = |p: &track::Piece| p.on.map(|a| a.to).filter(|e| city.solved().open.contains(e));
                if let Some(e) = t.came.iter().rev().find_map(|id| far(*id)).or_else(|| t.went.iter().find_map(free)) {
                    self.end = Some(e);
                } else if !t.went.is_empty() {
                    self.end = self.end.filter(|e| city.solved().open.contains(e));
                }
                self.mine = 0;
            }
            Tool::Select if undo && !t.came.is_empty() => self.chosen = t.came.iter().copied().collect(),
            _ => {}
        }
    }

    /// Whether this is what a click puts down.
    pub fn holds(&self, clip: &Arc<Clip>) -> bool {
        self.tool == Tool::Paste && self.hold.as_ref().is_some_and(|h| Arc::ptr_eq(h, clip))
    }

    /// The building that is open to be changed.
    pub fn house(&self) -> Option<u32> {
        self.house.filter(|_| self.tool == Tool::House)
    }

    /// Whether what is laid next is a road.
    pub fn is_road(&self) -> bool {
        track::is_road(&self.own)
    }
    pub fn sort(&self) -> Sort {
        Sort::of(&self.own)
    }
    /// From rails to roads, to roller coasters or back. Nothing of the one makes
    /// sense for the other.
    pub fn change_to(&mut self, own: &Own) {
        if Sort::of(own) != self.sort() {
            (self.own, self.end) = (own.clone(), None);
        } else if self.sort() == Sort::Coaster {
            // Pieces of a roller coaster differ in more than their shape.
            let mut new = own.clone();
            new.extend(world::city::looks(&self.own));
            self.own = new;
        }
        // Only stations that are factories or storages say so.
        self.own.remove("shed");
        self.own.extend(own.get("shed").map(|s| ("shed".to_string(), s.clone())));
    }

    /// Something is going on with the mouse, or a menu is open.
    pub fn is_busy(&self) -> bool {
        self.frame.is_some() || self.menu.is_some() || self.drag.as_ref().is_some_and(|d| d.moved)
    }

    /// The frame from where it began to the mouse, also over a panel.
    pub fn frame(&self, pointer: &Pointer) -> Option<Rect> {
        Some(Rect::from_corners(self.frame?, pointer.last?))
    }
}

#[allow(clippy::too_many_arguments)]
fn keys(keys: Res<ButtonInput<KeyCode>>, town: Res<Town>, pointer: Res<Pointer>, view: Res<View>, yard: Res<Yard>, kit: Res<Kit>, lay: Res<Lay>, mut ask: MessageWriter<Ask>) {
    if !pointer.keys {
        return;
    }
    let sky = *view == View::Sky;
    let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    let command = keys.any_pressed([KeyCode::SuperLeft, KeyCode::SuperRight, KeyCode::ControlLeft, KeyCode::ControlRight]);
    // For roads, the same keys lay roads.
    let item = |rail: &str, road: &str, coaster: &str| kit.find(match lay.sort() { Sort::Rails => rail, Sort::Road => road, Sort::Coaster => coaster }).map_or(Ask::Tool(Tool::Select), Ask::Item);
    for k in keys.get_just_pressed() {
        let a = match k {
            _ if command && !sky => continue,
            KeyCode::KeyZ if command && shift => Ask::Redo,
            KeyCode::KeyZ if command => Ask::Undo,
            KeyCode::KeyY if command => Ask::Redo,
            KeyCode::KeyC if command => Ask::Copy,
            KeyCode::KeyX if command => Ask::Cut,
            KeyCode::KeyV if command => Ask::Paste,
            KeyCode::KeyD if command => Ask::Duplicate,
            KeyCode::KeyA if command => Ask::All,
            _ if command => continue,
            KeyCode::Space => Ask::Go,
            KeyCode::KeyX => Ask::Switch,
            KeyCode::KeyF => if sky { Ask::Ride } else { Ask::Leave },
            KeyCode::KeyV => Ask::NextSeat,
            KeyCode::KeyM => Ask::Mute,
            KeyCode::Escape if !sky => Ask::Leave,
            _ if !sky => continue,
            KeyCode::Escape => Ask::Tool(Tool::Select),
            KeyCode::Digit1 => item("Straight", "Road", "Coaster track"),
            KeyCode::Digit2 => item("Curve left", "Road left", "Coaster left"),
            KeyCode::Digit3 => item("Curve right", "Road right", "Coaster right"),
            KeyCode::Digit4 => item("Slope up", "Road up", "Chain lift"),
            KeyCode::Digit5 => item("Slope down", "Road down", "Drop"),
            KeyCode::Digit6 => Ask::Tool(Tool::Draw),
            KeyCode::Digit7 => Ask::Tool(Tool::Join),
            KeyCode::Digit8 => Ask::Tool(Tool::Land),
            KeyCode::BracketLeft => Ask::Size(1.0 / 1.25),
            KeyCode::BracketRight => Ask::Size(1.25),
            KeyCode::Enter | KeyCode::NumpadEnter => Ask::Build,
            KeyCode::Backspace | KeyCode::Delete => Ask::Remove,
            KeyCode::KeyN => Ask::Elsewhere,
            KeyCode::KeyR => Ask::Turn(if shift { 15.0 } else { -15.0 }),
            KeyCode::KeyC => Ask::Close,
            KeyCode::KeyL => Ask::Connected,
            KeyCode::KeyG if lay.chosen.is_empty() => continue,
            KeyCode::KeyG => Ask::Carry,
            KeyCode::KeyJ => Ask::Bridge,
            KeyCode::KeyB => match lay.chosen.iter().next() {
                Some(id) if lay.chosen.len() == 1 => Ask::Open(*id),
                _ => continue,
            },
            // The train of a roller coaster comes and goes. Others go home by themselves.
            KeyCode::KeyT => match Yard::site(&town, &lay).and_then(|p| yard.on(&town, p)) {
                Some(id) if yard.run().is_some_and(|r| r.id == id && r.sort == Sort::Coaster) => Ask::Train(0),
                _ => Ask::NewTrain,
            },
            _ => continue,
        };
        ask.write(a);
    }
}

/// How near the mouse has to be to an end, in pixels.
const NEAR: f32 = 34.0;
/// How near an end has to be to another one to jump there, in millimetres.
const SNAP: f64 = 90.0;

/// The open end under the mouse, of a road, of rails, or of any of them.
fn end_at(town: &Town, camera: &Camera, eye: &GlobalTransform, at: Vec2, but: Option<End>, sort: Option<Sort>) -> Option<End> {
    let solved = town.city.solved();
    let far = |e: &End| Some(camera.world_to_viewport(eye, to_world(solved.port(*e)?.pos)).ok()?.distance(at));
    solved.open.iter().filter(|e| Some(**e) != but && sort.is_none_or(|r| solved.sort(e.0) == r)).filter_map(|e| Some((far(e)?, *e))).filter(|f| f.0 < NEAR).min_by(|a, b| a.0.total_cmp(&b.0)).map(|f| f.1)
}

/// The piece under a ray, and how far away it is.
fn piece_at(town: &Town, ray: Ray3d) -> Option<(u32, f32)> {
    let mut best: Option<(u32, f32)> = None;
    for p in &town.city.solved().pieces {
        // The hall over it belongs to it.
        let hall = matches!(p.kind, Kind::Station { .. }) && p.fields.shed != track::Shed::None;
        let half = ((p.fields.half() + if hall { 26.0 } else { 0.0 }) * world::SCALE) as f32;
        let up = Vec3::Y * if hall { half * 0.5 } else { 0.0 };
        for r in &p.routes {
            // Nothing of it can be nearer than this.
            let l = r.length();
            let mid = to_world(r.spot(l / 2.0).p) - ray.origin;
            if mid.reject_from_normalized(*ray.direction).length() > half + (l * world::SCALE) as f32 {
                continue;
            }
            let n = (l / 20.0).ceil() as usize;
            for s in (0..=n).map(|i| r.spot(l * i as f64 / n.max(1) as f64)) {
                let to = to_world(s.p) + up - ray.origin;
                let along = to.dot(*ray.direction);
                if along > 0.0 && (to - *ray.direction * along).length() < half && best.is_none_or(|b| along < b.1) {
                    best = Some((p.id, along));
                }
            }
        }
    }
    best
}

/// The track under a ray, and how far along it.
fn along_at(town: &Town, ray: Ray3d) -> Option<(u32, f64)> {
    let (id, along) = piece_at(town, ray)?;
    let p = to_track(ray.origin + *ray.direction * along);
    let spots = &town.city.solved().piece(id)?.routes.first()?.spots;
    // Between two spots, because a straight has only a few.
    let near = |w: &[track::Spot]| {
        let (d, l) = (w[1].p - w[0].p, w[1].s - w[0].s);
        let k = ((p - w[0].p).dot(d) / d.length_squared().max(1e-9)).clamp(0.0, 1.0);
        ((w[0].p + d * k).distance(p), w[0].s + l * k)
    };
    spots.windows(2).map(near).min_by(|a, b| a.0.total_cmp(&b.0)).map(|n| (id, n.1))
}

/// Where a ray meets the surface of a road, for what stands on it. A bridge is
/// nearer than the land under it.
fn deck_at(town: &Town, ray: Ray3d) -> Option<DVec3> {
    let (id, along) = piece_at(town, ray)?;
    let solid = town.city.solved().piece(id).filter(|p| p.fields.is_road())?;
    let near = to_track(ray.origin + *ray.direction * along);
    let far = |p: &DVec3| p.distance_squared(near);
    let high = solid.routes.iter().flat_map(|r| &r.spots).map(|s| s.p).min_by(|a, b| far(a).total_cmp(&far(b)))?.z + solid.fields.height;
    let k = ((high * world::SCALE) as f32 - ray.origin.y) / ray.direction.y;
    (k > 0.0).then(|| to_track(ray.origin + *ray.direction * k))
}

/// The piece of track or the thing under a ray, whichever is nearer.
fn under(town: &Town, ray: Ray3d) -> Option<(u32, f32)> {
    let (a, b) = (piece_at(town, ray), thing_at(town, ray));
    a.into_iter().chain(b).min_by(|a, b| a.1.total_cmp(&b.1))
}

#[allow(clippy::too_many_arguments)]
fn mouse(buttons: Res<ButtonInput<MouseButton>>, keys: Res<ButtonInput<KeyCode>>, pointer: Res<Pointer>, mut view: ResMut<View>, town: Res<Town>, mut yard: ResMut<Yard>, cars: Res<Streets>, mut lay: ResMut<Lay>, bars: Res<Bars>, camera: Single<(&Camera, &GlobalTransform), With<Camera3d>>, mut ask: MessageWriter<Ask>) {
    // Nothing stays from a button that is not held anymore.
    if !buttons.pressed(MouseButton::Left) && !buttons.just_released(MouseButton::Left) {
        (lay.down, lay.frame) = (None, None);
    }
    if *view != View::Sky {
        return;
    }
    let (camera, eye) = *camera;
    let lay = &mut *lay;
    let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    let command = keys.any_pressed([KeyCode::SuperLeft, KeyCode::SuperRight, KeyCode::ControlLeft, KeyCode::ControlRight]);
    lay.free = keys.any_pressed([KeyCode::AltLeft, KeyCode::AltRight]);
    if lay.tool == Tool::House {
        return;
    }
    let ray = pointer.at.and_then(|at| Some((at, camera.viewport_to_world(eye, at).ok()?)));
    // The right button turns the view. A click without moving opens the menu.
    if buttons.just_pressed(MouseButton::Right) {
        (lay.menu, lay.turned) = (None, pointer.at.map(|_| 0.0));
    }
    if let Some(t) = &mut lay.turned {
        *t += pointer.by.length();
    }
    if buttons.just_released(MouseButton::Right) && lay.turned.take().is_some_and(|t| t < 8.0) && let Some((at, ray)) = ray.filter(|_| lay.tool != Tool::Land && lay.drag.is_none() && !lay.carried) {
        if lay.tool != Tool::Select {
            lay.take(Tool::Select);
        }
        if let Some((point, _)) = bars.over {
            lay.menu = Some(Menu { point: Some(point), at, place: None, bridge: None, fresh: true });
            return;
        }
        // What is under the mouse, unless it is one of many already.
        if let Some((id, _)) = under(&town, ray).filter(|p| !lay.chosen.contains(&p.0)) {
            if !shift && !command && !lay.several {
                lay.chosen.clear();
            }
            lay.chosen.insert(id);
        }
        let tracks = lay.chosen.iter().filter(|id| town.city.track().piece(**id).is_some()).count();
        let bridge = (tracks > 1).then(|| town.city.bridge(&lay.chosen).map(|_| ()));
        lay.menu = Some(Menu { point: None, at, place: town.city.ground().hit(ray.origin, *ray.direction).map(to_track), bridge, fresh: true });
        return;
    }
    // A click beside the menu only closes it.
    if buttons.just_pressed(MouseButton::Left) && pointer.at.is_some() && lay.menu.take().is_some() {
        return;
    }
    let shift = shift || lay.several && lay.tool == Tool::Select;
    if buttons.just_released(MouseButton::Left) {
        // A tap on a trackpad can begin and end in the same picture.
        if buttons.just_pressed(MouseButton::Left) && !lay.carried {
            lay.down = pointer.at;
        }
        let still = lay.down.take().zip(pointer.at).is_some_and(|(a, b)| a.distance(b) < 5.0);
        let frame = lay.frame(&pointer);
        lay.frame = None;
        if lay.carried || lay.line.is_some() {
            // Let go over the world. Over a panel, there is nothing to build.
            if pointer.at.is_some() {
                ask.write(Ask::Build);
            }
            return;
        }
        if lay.drag.as_ref().is_some_and(|d| d.moved) {
            ask.write(Ask::Build);
            return;
        }
        lay.drag = None;
        if let Some(f) = frame.filter(|_| !still) {
            let inside = |p: &Arc<Solid>| {
                let mut spots = p.routes.iter().flat_map(|r| [0.25, 0.5, 0.75].map(|k| r.spot(r.length() * k).p));
                spots.any(|s| camera.world_to_viewport(eye, to_world(s)).is_ok_and(|v| f.contains(v)))
            };
            lay.chosen.extend(town.city.solved().pieces.iter().filter(|p| inside(p)).map(|p| p.id));
            let inside = |t: &&Thing| camera.world_to_viewport(eye, stand(&town.city, t).translation).is_ok_and(|v| f.contains(v));
            lay.chosen.extend(town.city.things().values().filter(inside).map(|t| t.id));
        } else if let Some((at, ray)) = ray.filter(|_| still) {
            match lay.tool {
                Tool::Select if bars.over.is_some() && !shift && !command => {
                    let (at, way) = bars.over.unwrap();
                    let n = town.city.solved().piece(at.0).map_or(1, |p| p.from(at.1).len());
                    // The one that is set goes on to the next, and another one is what is clicked.
                    ask.write(Ask::Throw(at, if way == town.city.switch(at) { (way + 1) % n } else { way }));
                }
                Tool::Select => {
                    let car = train::hit(&yard, ray);
                    let piece = under(&town, ray);
                    let auto = streets::hit(&cars, ray).filter(|a| car.is_none_or(|c| a.1 < c.2) && piece.is_none_or(|p| a.1 < p.1 + 1.0));
                    if let Some((id, _)) = auto.filter(|_| !shift && !command) {
                        *view = View::Auto { id, seat: 0, yaw: 0.0, pitch: 0.0 };
                        return;
                    }
                    match (car, piece.map(|p| p.0)) {
                        (Some((id, car, far)), _) if !shift && !command && piece.is_none_or(|p| far < p.1) => {
                            yard.now = id;
                            *view = View::Seat { car, seat: 0, yaw: 0.0, pitch: 0.0 };
                        }
                        (_, Some(id)) if command => lay.chosen.extend(town.city.connected(&[id].into())),
                        (_, Some(id)) if shift => {
                            if !lay.chosen.remove(&id) {
                                lay.chosen.insert(id);
                            }
                        }
                        (_, id) if !shift && !command => lay.chosen = id.into_iter().collect(),
                        _ => {}
                    }
                }
                Tool::Join => match (lay.end, end_at(&town, camera, eye, at, lay.end, lay.end.map(|e| town.city.solved().sort(e.0)))) {
                    (None, Some(e)) => lay.end = Some(e),
                    (Some(_), Some(_)) => _ = ask.write(Ask::Build),
                    // To the middle of other track, or why not.
                    (Some(_), None) if lay.plan.is_some() || matches!(lay.found, Some((_, End(_, usize::MAX), _, Err(_)))) => _ = ask.write(Ask::Build),
                    _ => lay.end = None,
                },
                Tool::Piece => match lay.end.and_then(|now| end_at(&town, camera, eye, at, Some(now), Some(lay.sort()))) {
                    // On from there, instead of from where it was.
                    Some(other) => (lay.end, lay.mine) = (Some(other), 0),
                    None => _ = ask.write(Ask::Build),
                },
                Tool::Paste => _ = ask.write(Ask::Build),
                Tool::Draw | Tool::Land | Tool::House => {}
            }
        }
        return;
    }
    let Some((at, ray)) = ray else { return };
    let place = town.city.ground().hit(ray.origin, *ray.direction).map(to_track);
    if lay.tool == Tool::Land {
        if let Some(p) = place.filter(|_| !lay.carried) {
            let p = to_world(p);
            if buttons.just_pressed(MouseButton::Left) {
                (lay.brush.level, lay.brush.count) = (p.y, lay.brush.count + 1);
                lay.down = Some(at);
            }
            if buttons.pressed(MouseButton::Left) && lay.down.is_some() {
                ask.write(Ask::Dab(Vec2::new(p.x, p.z)));
            }
        }
        return;
    }
    if buttons.just_pressed(MouseButton::Left) && !lay.carried {
        lay.down = Some(at);
        match lay.tool {
            Tool::Draw => lay.line = place.map(|p| Line { from: end_at(&town, camera, eye, at, None, Some(lay.sort())), to: None, round: false, points: vec![p] }),
            Tool::Select if lay.carries() => {}
            Tool::Select => {
                let hit = under(&town, ray).filter(|p| lay.chosen.contains(&p.0) && (!shift || lay.several));
                if let (Some(_), Some(from)) = (hit, place) {
                    lay.lift(&town, from, false);
                } else if shift {
                    lay.frame = Some(at);
                }
            }
            _ => {}
        }
    }
    if let Some(d) = &mut lay.drag {
        d.moved |= lay.down.is_some_and(|b| b.distance(at) > 5.0);
    }
    if let (Some(line), Some(place)) = (&mut lay.line, place) {
        if line.points.last().is_none_or(|p| p.distance(place) > 12.0) {
            line.points.push(place);
        }
        line.to = end_at(&town, camera, eye, at, line.from, Some(Sort::of(&lay.own)));
        let long: f64 = line.points.windows(2).map(|w| w[0].distance(w[1])).sum();
        line.round = line.from.is_none() && line.to.is_none() && long > 1000.0 && place.distance(line.points[0]) < 150.0;
    }
}

/// Works out what a click would do.
fn plan(mut lay: ResMut<Lay>, town: Res<Town>, pointer: Res<Pointer>, view: Res<View>, camera: Single<(&Camera, &GlobalTransform), With<Camera3d>>) {
    let lay = &mut *lay;
    let (camera, eye) = *camera;
    let city = &town.city;
    let solved = city.solved();
    lay.end = lay.end.filter(|e| solved.open.contains(e));
    lay.chosen.retain(|id| city.has(*id));
    if lay.house().is_some_and(|id| !city.has(id)) {
        lay.take(Tool::Select);
    }
    let place = || {
        let ray = camera.viewport_to_world(eye, pointer.at?).ok()?;
        city.ground().hit(ray.origin, *ray.direction).map(to_track)
    };
    let over = || {
        let ray = camera.viewport_to_world(eye, pointer.at?).ok()?;
        along_at(&town, ray)
    };
    let near = |but, road| pointer.at.and_then(|at| end_at(&town, camera, eye, at, but, road));
    lay.plan = match lay.tool {
        _ if *view != View::Sky => None,
        Tool::Land | Tool::House => None,
        Tool::Select => lay.drag.as_ref().filter(|d| d.moved).and_then(|d| {
            let at = city.onto(d.middle + place()? - d.from);
            let beside = || city.beside(&d.clip, at, &lay.chosen).filter(|_| !lay.free && d.yaw == 0.0).map(|(at, yaw)| Put::Ground(at, yaw));
            let put = city.snap(&d.clip, at, d.yaw, &lay.chosen, SNAP).or_else(beside).unwrap_or(Put::Ground(at, d.yaw));
            Some(Command::Move(lay.chosen.clone(), put))
        }),
        Tool::Draw => lay.line.as_ref().and_then(|l| {
            let mut made = world::stroke(city, &l.points, l.from, l.to, l.round)?;
            // It looks like the track that it goes on from.
            let own = l.from.or(l.to).and_then(|e| city.track().piece(e.0)).map(|p| &p.own).or((lay.sort() != Sort::Rails).then_some(&lay.own)).map(world::city::looks).unwrap_or_default();
            made.iter_mut().for_each(|m| m.own.extend(own.clone()));
            Some(Command::Lay(made))
        }),
        Tool::Join => lay.end.and_then(|a| {
            let Some(b) = near(Some(a), Some(solved.sort(a.0))).filter(|b| b.0 != a.0) else {
                lay.found = None;
                let (id, s) = over().filter(|o| o.0 != a.0)?;
                let made = city.branch(a, id, s);
                if made.is_none() {
                    lay.found = Some((a, End(id, usize::MAX), city.laid(), Err("A junction does not fit there. It needs level track with some room, and an end that can bend to it.".into())));
                }
                return made.map(world::Splice::command);
            };
            if lay.found.as_ref().is_none_or(|f| (f.0, f.1, f.2) != (a, b, city.laid())) {
                lay.found = Some((a, b, city.laid(), city.joined(a, b)));
            }
            lay.found.as_ref()?.3.clone().ok()
        }),
        Tool::Piece => {
            // Straight from the toolbox, it goes where the mouse is.
            let end = lay.end.filter(|_| !lay.carried).or_else(|| near(None, Some(lay.sort())));
            // A junction goes into the track under the mouse. The piece that is
            // built on right now is left alone: there, it goes to the end.
            let forks = matches!(lay.kind, Kind::Junction { .. } | Kind::Form { .. } | Kind::Ways { .. } | Kind::Crossing { .. } | Kind::Meet { .. } | Kind::Station { .. });
            let into = || {
                let (id, s) = over().filter(|o| lay.end.is_none_or(|e| lay.carried || e.0 != o.0))?;
                city.into_track(&lay.kind, &lay.own, id, s, lay.mine, None)
            };
            if forks && near(None, Some(lay.sort())).is_none() && let Some(s) = into() {
                Some(s.command())
            } else {
                match end {
                    Some(e) => Some(city.fit(&lay.kind, &lay.own, e, lay.mine).command()),
                    // Not on top of track that it does not fit into.
                    None if matches!(lay.kind, Kind::Station { .. }) && over().is_some_and(|o| solved.sort(o.0) == lay.sort()) => None,
                    None => place().map(|p| Command::Lay(vec![Laid::new(lay.kind.clone(), lay.own.clone(), On::Ground(p, lay.yaw))])),
                }
            }
        }
        Tool::Paste => lay.hold.as_ref().and_then(|clip| {
            let open = &clip.solved.open;
            // One of its ends that can go there.
            let fits = |to: &End| open.iter().filter(|e| clip.solved.sort(e.0) == solved.sort(to.0)).count();
            let put = match near(None, None).filter(|to| fits(to) > 0) {
                Some(to) => Put::Join { mine: *open.iter().filter(|e| clip.solved.sort(e.0) == solved.sort(to.0)).nth(lay.mine % fits(&to))?, to },
                None => {
                    let deck = || {
                        let ray = camera.viewport_to_world(eye, pointer.at?).ok()?;
                        let to = place().map_or(f32::MAX, |p| ray.origin.distance(to_world(p)));
                        deck_at(&town, ray).filter(|p| ray.origin.distance(to_world(*p)) < to)
                    };
                    let stands = clip.part.pieces.is_empty();
                    let at = city.onto(if stands { deck().or_else(place)? } else { place()? });
                    {
                        // Turned by hand, it stays like that.
                        let beside = || city.beside(clip, at, &BTreeSet::new()).filter(|_| !lay.free && lay.yaw == 0.0).map(|(at, yaw)| Put::Ground(at, yaw));
                        city.snap(clip, at, lay.yaw, &BTreeSet::new(), SNAP).or_else(beside)
                    }.unwrap_or(Put::Ground(at, lay.yaw))
                }
            };
            Some(Command::Place(Arc::new(clip.part.clone()), put))
        }),
    };
}

#[allow(clippy::too_many_arguments)]
fn change(mut asked: MessageReader<Ask>, mut lay: ResMut<Lay>, mut town: ResMut<Town>, kit: Res<Kit>, yard: Res<Yard>, bars: Res<Bars>, view: Res<View>, time: Res<Time<Real>>, pointer: Res<Pointer>, camera: Single<(&Camera, &GlobalTransform), With<Camera3d>>) {
    let lay = &mut *lay;
    for a in asked.read() {
        let menu = lay.menu.take();
        let empty = || Err("Choose some pieces first.".to_string());
        let command = match a {
            Ask::Tool(t) => {
                let house = lay.house();
                // Once more, when there is nothing else to stop: nothing is chosen.
                if *t == Tool::Select && lay.tool == Tool::Select && !lay.several && !lay.is_busy() {
                    lay.chosen.clear();
                }
                lay.take(*t);
                if *t == Tool::Select {
                    lay.several = false;
                    lay.chosen.extend(house);
                }
                if *t == Tool::Join {
                    lay.end = None;
                }
                continue;
            }
            Ask::Item(i) => {
                let Some(item) = kit.items.get(*i) else { continue };
                if lay.tool != Tool::Piece || lay.kind != item.kind {
                    lay.kind = item.kind.clone();
                }
                lay.change_to(&item.own);
                kit::grow(&mut lay.kind, &lay.own, &town.city.track().fields, town.city.track().unit);
                lay.take(Tool::Piece);
                continue;
            }
            Ask::Factory => {
                let Some(item) = kit.find("Train factory").and_then(|i| kit.items.get(i)) else { continue };
                lay.kind = item.kind.clone();
                lay.change_to(&item.own);
                lay.take(Tool::Piece);
                // Into the track, and not to the end of it.
                lay.end = None;
                continue;
            }
            Ask::Print(i) => {
                let Some(p) = kit.prints.get(*i) else { continue };
                lay.take(Tool::Paste);
                lay.hold = Some(p.clip.clone());
                // Beside a road, houses turn by themselves.
                if p.clip.part.pieces.is_empty() {
                    lay.yaw = 0.0;
                }
                continue;
            }
            Ask::Stand(i) => {
                let Some(s) = kit.stands.get(*i) else { continue };
                lay.take(Tool::Paste);
                (lay.hold, lay.yaw) = (Some(s.clip.clone()), 0.0);
                continue;
            }
            Ask::Open(id) => {
                if matches!(town.city.things().get(id), Some(Thing { what: world::What::House(_), .. })) {
                    lay.take(Tool::House);
                    (lay.house, lay.end) = (Some(*id), None);
                } else {
                    town.say(&time, "Only buildings can be opened.", true);
                }
                continue;
            }
            Ask::Rework(ids, look, stroke) => {
                if let Err(e) = town.city.apply_in(Command::Rework(ids.iter().copied().collect(), look.clone()), stroke.map(|s| 1 << 43 | s)) {
                    town.say(&time, e, true);
                }
                continue;
            }
            Ask::Turn(_) | Ask::Size(_) if lay.tool == Tool::House => continue,
            Ask::Like(id) => {
                let Some(p) = town.city.track().piece(*id) else { continue };
                // Shapes that belong to one place cannot be laid again.
                if !matches!(p.kind, Kind::Link { .. } | Kind::Path { .. }) {
                    lay.kind = p.kind.clone();
                }
                lay.change_to(&p.own);
                lay.own = p.own.clone();
                lay.take(Tool::Piece);
                continue;
            }
            Ask::Turn(by) => {
                if let Some(d) = lay.drag.as_mut().filter(|d| d.moved) {
                    d.yaw = (d.yaw + by).rem_euclid(360.0);
                    continue;
                }
                if lay.tool == Tool::Select && !lay.chosen.is_empty() {
                    let (_, middle) = town.city.copy(&lay.chosen);
                    Ok(Command::Move(lay.chosen.clone(), Put::Ground(middle, *by)))
                } else {
                    let joined = match &lay.plan {
                        Some(Command::Lay(l)) => matches!(l[..], [Laid { on: On::End(_), .. }, ..]),
                        Some(Command::Splice(_)) => true,
                        Some(Command::Place(_, put)) => matches!(put, Put::Join { .. }),
                        _ => false,
                    };
                    if joined { lay.mine += 1 } else { lay.yaw = (lay.yaw + by).rem_euclid(360.0) }
                    continue;
                }
            }
            Ask::Elsewhere => {
                lay.end = None;
                if lay.tool != Tool::Join {
                    lay.take(Tool::Piece);
                }
                continue;
            }
            Ask::Dab(at) => {
                let (b, dt) = (&lay.brush, time.delta_secs().min(0.05));
                let way = match b.stroke {
                    Stroke::Raise => Way::Raise(b.force * 1.6 * dt),
                    Stroke::Lower => Way::Raise(b.force * -1.6 * dt),
                    Stroke::Smooth => Way::Smooth((b.force * 5.0 * dt).min(1.0)),
                    Stroke::Flatten => Way::Flatten(b.level, (b.force * 1.6 * dt).min(1.0)),
                    Stroke::Paint => Way::Paint(b.paint),
                };
                // Far from the numbers that the panels use for their strokes.
                if let Err(e) = town.city.apply_in(Command::Dab(Dab { at: *at, radius: b.radius, way }), Some(1 << 40 | b.count)) {
                    town.say(&time, e, true);
                }
                continue;
            }
            Ask::Size(by) => {
                lay.brush.radius = (lay.brush.radius * by).clamp(RADIUS[0], RADIUS[1]);
                continue;
            }
            Ask::Water(to, stroke) => {
                if let Err(e) = town.city.apply_in(Command::Water(*to), Some(1 << 41 | stroke)) {
                    town.say(&time, e, true);
                }
                continue;
            }
            Ask::Undo | Ask::Redo => {
                let undo = *a == Ask::Undo;
                match if undo { town.city.back() } else { town.city.again() } {
                    Some(t) => {
                        town.say(&time, format!("{}: {}.", if undo { "Undone" } else { "Done again" }, t.text), false);
                        lay.follow(&town.city, &t, undo);
                    }
                    None => town.say(&time, if undo { "There is nothing to undo." } else { "There is nothing to do again." }, false),
                }
                continue;
            }
            Ask::All => {
                lay.take(Tool::Select);
                lay.chosen = town.city.track().pieces.iter().map(|p| p.id).chain(town.city.things().keys().copied()).collect();
                continue;
            }
            Ask::Connected => {
                lay.chosen = town.city.connected(&lay.chosen);
                continue;
            }
            Ask::Copy | Ask::Cut | Ask::Duplicate if lay.chosen.is_empty() => empty(),
            Ask::Copy | Ask::Cut | Ask::Duplicate => {
                let clip = Arc::new(Clip::new(town.city.copy(&lay.chosen).0, town.city.track()));
                let n = clip.part.pieces.len() + clip.part.things.len();
                if *a == Ask::Duplicate {
                    lay.take(Tool::Paste);
                    (lay.hold, lay.yaw) = (Some(clip), 0.0);
                    continue;
                }
                lay.clip = Some(clip);
                if *a == Ask::Copy {
                    town.say(&time, format!("Copied {n} {}.", if n == 1 { "piece" } else { "pieces" }), false);
                    continue;
                }
                Ok(Command::Remove(std::mem::take(&mut lay.chosen)))
            }
            Ask::Paste => {
                match lay.clip.clone() {
                    Some(c) => {
                        lay.take(Tool::Paste);
                        (lay.hold, lay.yaw) = (Some(c), 0.0);
                    }
                    None => town.say(&time, "Nothing was copied yet.", true),
                }
                continue;
            }
            Ask::Build => {
                lay.line = None;
                lay.drag = None;
                match lay.plan.take() {
                    Some(c) => Ok(c),
                    // Why two ends cannot be joined.
                    None => match &lay.found {
                        Some((.., Err(e))) if lay.tool == Tool::Join => Err(e.clone()),
                        _ => continue,
                    },
                }
            }
            Ask::Close => town.city.closing(lay.end),
            Ask::Bridge => town.city.bridge(&lay.chosen),
            Ask::Several(on) => {
                lay.take(Tool::Select);
                lay.several = *on;
                continue;
            }
            Ask::Carry => {
                if lay.chosen.is_empty() {
                    town.say(&time, "Choose some pieces first.", true);
                    continue;
                }
                // From where the menu was opened, or from the mouse.
                let hit = || {
                    let ray = camera.0.viewport_to_world(camera.1, pointer.at?).ok()?;
                    town.city.ground().hit(ray.origin, *ray.direction).map(to_track)
                };
                let from = menu.and_then(|m| m.place).or_else(hit).unwrap_or_else(|| town.city.copy(&lay.chosen).1);
                lay.take(Tool::Select);
                lay.lift(&town, from, true);
                continue;
            }
            Ask::Example => Ok(Command::Lay(world::City::example())),
            Ask::Edit(list, stroke) => {
                if let Err(e) = town.city.apply_in(Command::Edit(list.clone()), Some(*stroke)) {
                    town.say(&time, e, true);
                }
                continue;
            }
            Ask::Throw(at, _) | Ask::Auto(at, _) if yard.is_held(*at) && !matches!(a, Ask::Auto(..)) => Err("A train is on this junction. Wait until it is through.".into()),
            Ask::Throw(at, way) => Ok(Command::Switch(*at, *way)),
            Ask::Auto(at, on) => {
                town.say(&time, if *on { "Automatic: it goes to the next way after every train." } else { "Manual: it stays as you set it." }, false);
                Ok(Command::Auto(*at, *on))
            }
            Ask::Switch => {
                // The one under the mouse, the only one of what is chosen, or the
                // next one ahead of the train.
                let one = || -> Result<End, &str> {
                    if *view != View::Sky {
                        return yard.ahead().ok_or("There is no junction ahead.");
                    }
                    if let Some(o) = bars.over {
                        return Ok(o.0);
                    }
                    let all: Vec<End> = lay.chosen.iter().filter_map(|id| town.city.solved().piece(*id)).flat_map(|p| p.points().into_iter().map(|k| End(p.id, k))).collect();
                    match all[..] {
                        [] => Err("Choose a junction first, or click its yellow bar."),
                        [e] => Ok(e),
                        _ => Err("This junction has several bars. Click the one that you want to set."),
                    }
                };
                match one() {
                    Ok(at) if yard.is_held(at) => Err("A train is on this junction. Wait until it is through.".into()),
                    Ok(at) => Ok(Command::Switch(at, (town.city.switch(at) + 1) % town.city.solved().piece(at.0).map_or(1, |p| p.from(at.1).len()).max(1))),
                    Err(e) => Err(e.into()),
                }
            }
            Ask::Remove => {
                // What is chosen, or the piece that was laid last.
                if lay.chosen.is_empty() {
                    let Some(id) = lay.end.map(|e| e.0) else { continue };
                    lay.end = town.city.track().piece(id).and_then(|p| p.on).map(|a| a.to);
                    Ok(Command::Remove([id].into()))
                } else {
                    Ok(Command::Remove(std::mem::take(&mut lay.chosen)))
                }
            }
            _ => continue,
        };
        let command = match command {
            Ok(Command::Lay(l)) if l.is_empty() => continue,
            Ok(c) => c,
            Err(e) => {
                town.say(&time, e, true);
                continue;
            }
        };
        let (lays, places, throws) = (matches!(command, Command::Lay(_) | Command::Splice(_)), matches!(command, Command::Place(..)), if let Command::Switch(at, w) = command { Some((at, w)) } else { None });
        let into = matches!(command, Command::Splice(_));
        let was_open = !town.city.solved().open.is_empty();
        match town.city.apply(command) {
            Ok(new) => {
                if let Some((at, w)) = throws {
                    let sides = town.city.solved().piece(at.0).map(|p| sim::sides(p, at.1)).unwrap_or_default();
                    if let Some(s) = sides.get(w % sides.len().max(1)) {
                        town.say(&time, format!("The junction is set: {}.", s.to_lowercase()), false);
                    }
                }
                if lays && lay.tool != Tool::Join {
                    // On from the far end of what was laid.
                    let next = new.last().and_then(|id| {
                        let s = town.city.solved().piece(*id)?;
                        // Both ends of the first piece are open. It goes on from the
                        // far one, not from where it was begun.
                        let free = town.city.track().piece(*id).is_some_and(|p| p.on.is_none());
                        let far = |e: &&End| e.0 == *id && s.lane(e.1) == 0 && !(free && e.1 == 0);
                        town.city.solved().open.iter().find(far).copied()
                    });
                    // A junction whose far end is joined may have another one.
                    let other = || town.city.solved().open.iter().filter(|_| new.len() > 1).rfind(|e| new.contains(&e.0)).copied();
                    lay.end = next.or_else(other);
                    lay.mine = 0;
                }
                if *a == Ask::Bridge {
                    lay.chosen = new.iter().copied().collect();
                    town.say(&time, "The two are joined.", false);
                }
                // A new factory is there to build a train in.
                if let Some(id) = new.iter().copied().find(|id| lays && town.city.solved().piece(*id).is_some_and(crate::train::factory)) {
                    if into {
                        lay.take(Tool::Select);
                        lay.chosen = [id].into();
                    }
                    town.say(&time, if into { "Build your train in the window of the factory. Key T sends it out." } else { "Key T sends a train out of the factory. Click the factory to build your own train." }, false);
                }
                if (lays || places) && was_open && !new.is_empty() && town.city.solved().open.is_empty() {
                    if lay.tool != Tool::Paste {
                        lay.take(Tool::Select);
                        lay.closed = true;
                    }
                    let roads = new.iter().any(|id| town.city.solved().is_road(*id));
                    town.say(&time, if roads { "All ends are joined." } else { "The circuit is closed." }, false);
                }
            }
            Err(e) => town.say(&time, e, true),
        }
    }
}

/// So near to the eye that hills do not hide it: track in a tunnel can be seen.
const THROUGH: f32 = 1.0e8;

/// Track that is not there yet, or that is chosen.
#[derive(Resource, Default)]
struct Ghost {
    /// What is shown, to notice when it changes.
    laid: Vec<Laid>,
    chosen: BTreeSet<u32>,
    revision: u64,
    pieces: Vec<Entity>,
    marks: Vec<Entity>,
    /// A part that is moved as a whole.
    part: Option<(Arc<Clip>, Entity, Vec<Entity>)>,
    /// The buildings and trees of that part.
    stands: Vec<Entity>,
    fine: Option<bool>,
    /// Why it cannot be laid.
    why: Option<String>,
}

#[derive(Resource)]
struct Tints {
    good: Handle<StandardMaterial>,
    bad: Handle<StandardMaterial>,
    chosen: Handle<StandardMaterial>,
    /// For things that show their own colours.
    house: [Handle<StandardMaterial>; 2],
}

fn setup(mut commands: Commands, mut materials: ResMut<Assets<StandardMaterial>>, mut gizmos: ResMut<GizmoConfigStore>) {
    let tint = |materials: &mut Assets<StandardMaterial>, r, g, b| materials.add(StandardMaterial { base_color: Color::srgba(r, g, b, 0.55), alpha_mode: AlphaMode::Blend, unlit: true, depth_bias: THROUGH, ..default() });
    commands.insert_resource(Tints { good: tint(&mut materials, 0.25, 0.6, 1.0), bad: tint(&mut materials, 1.0, 0.25, 0.2), chosen: tint(&mut materials, 1.0, 0.8, 0.2), house: [Color::srgb(0.72, 0.87, 1.0), Color::srgb(1.0, 0.35, 0.3)].map(|c| materials.add(StandardMaterial { base_color: c, perceptual_roughness: 0.75, reflectance: 0.3, ..default() })) });
    let (config, _) = gizmos.config_mut::<DefaultGizmoConfigGroup>();
    config.line.width = 5.0;
    config.depth_bias = -1.0;
}

#[allow(clippy::too_many_arguments)]
fn haunt(mut commands: Commands, (lay, view): (Res<Lay>, Res<View>), mut town: ResMut<Town>, mut ghost: ResMut<Ghost>, tints: Res<Tints>, time: Res<Time<Real>>, mut meshes: ResMut<Assets<Mesh>>, mut models: ResMut<Looks>, mut places: Query<&mut Transform>, mut looks: Query<&mut MeshMaterial3d<StandardMaterial>>) {
    let ghost = &mut *ghost;
    let changed = ghost.revision != town.city.laid();
    ghost.revision = town.city.laid();
    // A little higher, to be seen on top of track that is there.
    let up = Vec3::Y * 0.04;
    let mut show = |p: &Solid, tint: &Handle<StandardMaterial>| {
        let skin = skin::piece(p);
        (Mesh3d(meshes.add(toy::track(&skin, None))), MeshMaterial3d(tint.clone()), Transform::from_translation(to_world(skin.from) + up), bevy::light::NotShadowCaster)
    };
    // From a seat, nothing is painted over what is chosen.
    let chosen = if *view == View::Sky { lay.chosen.clone() } else { default() };
    if changed || ghost.chosen != chosen {
        ghost.marks.drain(..).for_each(|e| commands.entity(e).despawn());
        ghost.marks.extend(chosen.iter().filter_map(|id| town.city.solved().piece(*id)).map(|p| commands.spawn(show(p, &tints.chosen)).id()));
        ghost.chosen = chosen;
    }

    let mut why = ghost.why.clone();
    let none = BTreeSet::new();
    let (laid, gone): (&[Laid], _) = match &lay.plan {
        Some(Command::Lay(l)) => (l, &none),
        Some(Command::Splice(s)) => (&s.laid, &s.gone),
        _ => (&[], &none),
    };
    if changed || ghost.laid != laid {
        ghost.pieces.drain(..).for_each(|e| commands.entity(e).despawn());
        ghost.laid = laid.to_vec();
        if !laid.is_empty() {
            let (pieces, fine) = town.city.preview(laid, gone);
            ghost.pieces.extend(pieces.iter().map(|p| commands.spawn(show(p, if fine.is_ok() { &tints.good } else { &tints.bad })).id()));
            why = fine.err();
        }
    }

    let part = match &lay.plan {
        Some(Command::Place(_, put)) => lay.hold.as_ref().map(|c| (c, *put)),
        Some(Command::Move(_, put)) => lay.drag.as_ref().map(|d| (&d.clip, *put)),
        _ => None,
    };
    if ghost.part.as_ref().is_some_and(|g| part.is_none_or(|p| !Arc::ptr_eq(p.0, &g.0))) && let Some((_, e, _)) = ghost.part.take() {
        commands.entity(e).despawn();
        ghost.stands.drain(..).for_each(|e| commands.entity(e).despawn());
    }
    if let Some((clip, put)) = part && let Some((at, yaw)) = town.city.place_of(clip, put) {
        let place = Transform::from_translation(to_world(at)).with_rotation(Quat::from_rotation_y((yaw as f32).to_radians()));
        let fine = town.city.takes(clip, at, yaw);
        let there = |t: &Thing| stand(&town.city, &placed(t, at, yaw));
        match &ghost.part {
            Some((_, e, _)) => if let Ok(mut t) = places.get_mut(*e) { *t = place },
            None => {
                let children: Vec<Entity> = clip.solved.pieces.iter().map(|p| commands.spawn(show(p, &tints.good)).id()).collect();
                let e = commands.spawn((place, Visibility::default())).add_children(&children).id();
                ghost.stands = clip.part.things.iter().map(|t| commands.spawn((Mesh3d(models.of(&t.what, &mut meshes).near), MeshMaterial3d(tints.house[0].clone()), there(t))).id()).collect();
                ghost.part = Some((clip.clone(), e, children));
                ghost.fine = None;
            }
        }
        for (t, e) in clip.part.things.iter().zip(&ghost.stands) {
            if let Ok(mut now) = places.get_mut(*e) {
                *now = there(t);
            }
        }
        if ghost.fine != Some(fine.is_ok()) && let Some((_, _, children)) = &ghost.part {
            let tint = if fine.is_ok() { &tints.good } else { &tints.bad };
            let mut all = true;
            for c in children {
                match looks.get_mut(*c) {
                    Ok(mut m) => m.0 = tint.clone(),
                    // They only exist from the next frame on.
                    Err(_) => all = false,
                }
            }
            for e in &ghost.stands {
                match looks.get_mut(*e) {
                    Ok(mut m) => m.0 = tints.house[fine.is_err() as usize].clone(),
                    Err(_) => all = false,
                }
            }
            ghost.fine = all.then_some(fine.is_ok());
        }
        why = fine.err();
    } else if laid.is_empty() {
        why = None;
    }
    if why != ghost.why {
        if let Some(e) = &why {
            town.say(&time, e.clone(), true);
        }
        ghost.why = why;
    }
}

/// Something of a part where it would stand.
fn placed(t: &Thing, at: DVec3, yaw: f64) -> Thing {
    Thing { at: (at + track::turn(t.at, yaw)).with_z(0.0), yaw: t.yaw + yaw, ..t.clone() }
}

/// Shows the open ends, and where the next piece goes.
fn arrows(mut gizmos: Gizmos, lay: Res<Lay>, town: Res<Town>, view: Res<View>, eye: Single<&GlobalTransform, With<Camera3d>>) {
    let eye = eye.translation();
    if *view != View::Sky || lay.tool == Tool::Select && lay.drag.is_none() {
        return;
    }
    let solved = town.city.solved();
    // Only those that something can go on from.
    let sort = matches!(lay.tool, Tool::Piece | Tool::Draw).then_some(lay.sort()).or(if lay.tool == Tool::Join { lay.end.map(|e| solved.sort(e.0)) } else { None });
    for e in solved.open.iter().filter(|e| sort.is_none_or(|r| solved.sort(e.0) == r)) {
        let Some(p) = solved.port(*e) else { continue };
        let at = to_world(p.pos + DVec3::Z * 12.0);
        // As large on the screen from far away.
        let long = (eye.distance(at) * 0.045).max(2.0);
        let color = if lay.end == Some(*e) && matches!(lay.tool, Tool::Piece | Tool::Join) { Color::srgb(1.0, 0.55, 0.1) } else { Color::srgb(0.1, 0.75, 0.3) };
        gizmos.arrow(at, at + toy::direction(p.dir()) * long, color).with_tip_length(long * 0.4);
    }
}

/// Shows what the brush touches.
fn ring(mut gizmos: Gizmos, lay: Res<Lay>, town: Res<Town>, view: Res<View>, pointer: Res<Pointer>, camera: Single<(&Camera, &GlobalTransform), With<Camera3d>>) {
    if *view != View::Sky || lay.tool != Tool::Land {
        return;
    }
    let ground = town.city.ground();
    let ray = pointer.at.and_then(|at| camera.0.viewport_to_world(camera.1, at).ok());
    let Some(at) = ray.and_then(|r| ground.hit(r.origin, *r.direction)) else { return };
    for (k, light) in [(1.0, 1.0), (0.5, 0.5)] {
        let points = (0..=72).map(|i| {
            let p = Vec2::new(at.x, at.z) + Vec2::from_angle(i as f32 / 72.0 * std::f32::consts::TAU) * lay.brush.radius * k;
            Vec3::new(p.x, ground.height(p.x, p.y) + 0.3, p.y)
        });
        gizmos.linestrip(points, Color::srgba(1.0, 1.0, 1.0, light));
    }
}
