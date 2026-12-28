//! Plays the game from a script, with the same mouse and keys that a person
//! uses. For tests and pictures. One order in a line:
//!
//!     over X Z          the mouse to a place on the ground, in metres
//!     at X Y            the mouse to a place in the window, in points
//!     train             the mouse to the first vehicle
//!     press / release   the left button
//!     click
//!     menu [down|up]    the right button
//!     key NAME          such as KeyF, Digit1, Enter
//!     cmd NAME          a key together with Cmd
//!     down NAME / up NAME
//!     hold NAME SECONDS
//!     pad NAME [down|up]       a button of a controller, such as A or RT
//!     stick left|right X Y SECONDS    to the right and up, from -1 to 1
//!     type WORDS
//!     on BUTTON         the mouse to a button with this name, scrolled into view. The
//!                       toolbox opens the section where it is
//!     inside X Y Z      the mouse to a place in the open building, in its metres
//!     window W H        another size for the window
//!     scroll NOTCHES
//!     wait SECONDS
//!     shot FILE.png
//!     expect land X Z METRES   how high it is, more or less
//!     expect things N | parts N | looks N    buildings and trees, parts of the open
//!                       building, and buildings that do not look the same
//!     expect pieces N | open N | mouths N | cars N | chosen N | way N | same | changed | riding | sky | moving
//!     expect auto N | inside N    points that switch by themselves, and trains in factories
//!     expect trains N | rounds N | lost N    trains on the track, how often a roller
//!                       coaster came back at least, and those that got stuck
//!     expect step N     where the first steps are
//!     expect said WORDS        part of the last news
//!     hour H            the time of day
//!     mark              remembers the city for `same` and `changed`
//!     open FILE.json    a city from anywhere
//!     drop FILE         a file onto the window, also one from the game's own folder
//!     clock             begins to measure frames, as fast as they can be
//!     clock WORDS       tells how long they took since then
//!     # a remark

use crate::Town;
use crate::camera::View;
use crate::train::Yard;
use bevy::ecs::system::SystemParam;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::input::ButtonState;
use bevy::input::gamepad::{GamepadConnection, GamepadConnectionEvent, GamepadInput, RawGamepadAxisChangedEvent, RawGamepadButtonChangedEvent, RawGamepadEvent};
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured};
use bevy::window::PrimaryWindow;
use std::collections::VecDeque;

#[derive(Clone, Debug, PartialEq)]
enum Order {
    Over(f32, f32),
    At(f32, f32),
    On(String),
    Inside(Vec3),
    Window(f32, f32),
    Type(String),
    Hour(f32),
    Mark,
    Open(String),
    Drop(String),
    Clock(Option<String>),
    Land(f32, f32, f32),
    Said(String),
    Train,
    /// The mouse to a car.
    Car,
    Button(MouseButton, bool),
    /// A button or a stick of a controller.
    Pad(GamepadInput, f32),
    Key(KeyCode, bool),
    /// What the system knows about a key.
    Finger(KeyCode, bool),
    Scroll(f32),
    Wait(f32),
    Shot(String),
    Expect(String, usize),
}

#[derive(Clone, Resource)]
pub struct Script {
    orders: VecDeque<(usize, Order)>,
    until: f32,
    /// A picture is on its way.
    shooting: bool,
    /// How often it looked for a button.
    tries: u32,
    mark: String,
    /// Where the camera was in the last frame, and how far it moved since.
    eye: Vec3,
    slide: f32,
    pad: Option<Entity>,
    /// How long each frame took, in milliseconds.
    frames: Option<Vec<f32>>,
}

const KEYS: [KeyCode; 42] = {
    use KeyCode::*;
    [AltLeft, KeyA, KeyB, KeyC, KeyD, KeyE, KeyF, KeyG, KeyJ, KeyL, KeyM, KeyN, KeyQ, KeyR, KeyS, KeyT, KeyV, KeyW, KeyX, KeyZ, Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, BracketLeft, BracketRight, ShiftLeft, SuperLeft, Enter, Escape, Space, Delete, Backspace, ArrowUp, ArrowDown, ArrowLeft, ArrowRight, Tab]
};

impl Script {
    pub fn read(text: &str) -> Result<Self, String> {
        let mut orders = VecDeque::new();
        for (i, line) in text.lines().enumerate().map(|(i, l)| (i + 1, l.trim())) {
            let words: Vec<&str> = line.split_whitespace().collect();
            let bad = || format!("Line {i} of the script is not understood: {line}");
            let n = |s: &str| s.parse::<f32>().map_err(|_| bad());
            let key = |s: &str| KEYS.into_iter().find(|k| format!("{k:?}") == s).ok_or_else(bad);
            let new = match words[..] {
                [] => vec![],
                [w, ..] if w.starts_with('#') => vec![],
                ["over", x, z] => vec![Order::Over(n(x)?, n(z)?)],
                ["at", x, y] => vec![Order::At(n(x)?, n(y)?)],
                ["train"] => vec![Order::Train],
                ["car"] => vec![Order::Car],
                ["menu", "down"] => vec![Order::Button(MouseButton::Right, true)],
                ["menu", "up"] => vec![Order::Button(MouseButton::Right, false)],
                ["press"] => vec![Order::Button(MouseButton::Left, true)],
                ["release"] => vec![Order::Button(MouseButton::Left, false)],
                ["click"] => vec![Order::Button(MouseButton::Left, true), Order::Button(MouseButton::Left, false)],
                ["menu"] => vec![Order::Button(MouseButton::Right, true), Order::Button(MouseButton::Right, false)],
                ["pad", b] => {
                    let b = pad(b).ok_or_else(bad)?;
                    vec![Order::Pad(b, 1.0), Order::Pad(b, 0.0)]
                }
                ["pad", b, "down"] => vec![Order::Pad(pad(b).ok_or_else(bad)?, 1.0)],
                ["pad", b, "up"] => vec![Order::Pad(pad(b).ok_or_else(bad)?, 0.0)],
                ["stick", side @ ("left" | "right"), x, y, s] => {
                    let [a, b] = if side == "left" { [GamepadAxis::LeftStickX, GamepadAxis::LeftStickY] } else { [GamepadAxis::RightStickX, GamepadAxis::RightStickY] };
                    vec![Order::Pad(a.into(), n(x)?), Order::Pad(b.into(), n(y)?), Order::Wait(n(s)?), Order::Pad(a.into(), 0.0), Order::Pad(b.into(), 0.0)]
                }
                ["key", k] => vec![Order::Key(key(k)?, true), Order::Key(key(k)?, false)],
                ["cmd", k] => vec![Order::Key(KeyCode::SuperLeft, true), Order::Key(key(k)?, true), Order::Key(key(k)?, false), Order::Key(KeyCode::SuperLeft, false)],
                ["down", k] => vec![Order::Key(key(k)?, true)],
                ["up", k] => vec![Order::Key(key(k)?, false)],
                // As a finger does it, and whether the game is told or not.
                ["finger", k, "down"] => vec![Order::Finger(key(k)?, true)],
                ["finger", k, "up"] => vec![Order::Finger(key(k)?, false)],
                ["type", ..] => vec![Order::Type(line[5..].into())],
                ["on", ..] => vec![Order::On(line[3..].into())],
                ["drop", ..] => vec![Order::Drop(line[5..].into())],
                ["open", file] => vec![Order::Open(file.into())],
                ["inside", x, y, z] => vec![Order::Inside(Vec3::new(n(x)?, n(y)?, n(z)?))],
                ["window", w, h] => vec![Order::Window(n(w)?, n(h)?)],
                ["clock"] => vec![Order::Clock(None)],
                ["clock", ..] => vec![Order::Clock(Some(line[6..].into()))],
                ["hour", h] => vec![Order::Hour(n(h)?)],
                ["mark"] => vec![Order::Mark],
                ["hold", k, s] => vec![Order::Key(key(k)?, true), Order::Wait(n(s)?), Order::Key(key(k)?, false)],
                ["scroll", s] => vec![Order::Scroll(n(s)?)],
                ["wait", s] => vec![Order::Wait(n(s)?)],
                ["shot", file] => vec![Order::Shot(file.into())],
                ["expect", "said", ..] => vec![Order::Said(line[12..].into())],
                ["expect", "land", x, z, h] => vec![Order::Land(n(x)?, n(z)?, n(h)?)],
                ["expect", what @ ("riding" | "driving" | "sky" | "still" | "sliding" | "moving" | "same" | "changed")] => vec![Order::Expect(what.into(), 0)],
                ["expect", what @ ("pieces" | "mouths" | "open" | "cars" | "autos" | "going" | "closed" | "chosen" | "way" | "auto" | "inside" | "things" | "parts" | "looks" | "step" | "trains" | "rounds" | "lost"), k] => vec![Order::Expect(what.into(), k.parse().map_err(|_| bad())?)],
                _ => return Err(bad()),
            };
            orders.extend(new.into_iter().map(|o| (i, o)));
        }
        Ok(Self { orders, until: 0.0, shooting: false, tries: 0, mark: String::new(), eye: Vec3::ZERO, slide: 0.0, pad: None, frames: None })
    }
}

pub struct Play(pub Script);

impl Plugin for Play {
    fn build(&self, app: &mut App) {
        // Its own folder, away from the cities of the player.
        let folder = std::env::temp_dir().join(format!("trackgame-play-{}", std::process::id()));
        app.insert_resource(crate::files::Folder(folder)).insert_resource(self.0.clone()).insert_resource(crate::files::Settings { silent: true, ..default() }).add_systems(First, play);
    }
}

#[derive(SystemParam)]
struct Hands<'w> {
    lay: Res<'w, crate::lay::Lay>,
    steps: Res<'w, crate::steps::Steps>,
    marks: ResMut<'w, crate::ui::Marks>,
    mouse: crate::pad::Mouse<'w>,
    pads: MessageWriter<'w, RawGamepadEvent>,
    plug: MessageWriter<'w, GamepadConnectionEvent>,
    key: MessageWriter<'w, KeyboardInput>,
    files: MessageWriter<'w, bevy::window::FileDragAndDrop>,
    folder: Res<'w, crate::files::Folder>,
    fingers: ResMut<'w, crate::fingers::Fingers>,
}

#[allow(clippy::too_many_arguments)]
fn play(mut commands: Commands, mut script: ResMut<Script>, time: Res<Time<Real>>, frame: Res<bevy::diagnostic::FrameCount>, mut window: Single<(Entity, &mut Window), With<PrimaryWindow>>, camera: Single<(&Camera, &GlobalTransform), With<Camera3d>>, mut hands: Hands, mut town: ResMut<Town>, yard: Res<Yard>, streets: Res<crate::streets::Streets>, view: Res<View>, mut exit: MessageWriter<AppExit>) {
    let now = time.elapsed_secs();
    if let Some(f) = &mut script.frames {
        f.push(time.delta_secs() * 1000.0);
    }
    let eye = camera.1.translation();
    (script.slide, script.eye) = (eye.distance(script.eye), eye);
    // A few frames for each order, as for a person.
    if script.shooting || now < script.until || frame.0 < 10 || !frame.0.is_multiple_of(3) {
        return;
    }
    let (window, look) = &mut *window;
    let window = *window;
    let Some((line, order)) = script.orders.pop_front() else {
        exit.write(AppExit::Success);
        return;
    };
    if !matches!(order, Order::On(_)) {
        (script.tries, hands.marks.wanted) = (0, None);
    }
    let mut fail = |why: String| {
        error!("Line {line} of the script: {why}");
        exit.write(AppExit::error());
    };
    match order {
        Order::Over(..) | Order::Train | Order::Car => {
            let place = match order {
                Order::Over(x, z) => Some(Vec3::new(x, town.city.ground().height(x, z), z)),
                Order::Car => streets.poses.first().map(|p| world::to_world(p.2.at) + Vec3::Y * 0.6),
                _ => crate::train::middle(&yard).map(|p| p + Vec3::Y),
            };
            match place.and_then(|p| camera.0.world_to_viewport(camera.1, p).ok()) {
                Some(p) if p.cmpge(Vec2::ZERO).all() && p.cmplt(look.size()).all() => hands.mouse.point(window, p),
                _ => fail("that place is not in view".into()),
            }
        }
        Order::At(x, y) => hands.mouse.point(window, Vec2::new(x, y)),
        Order::On(name) => match hands.marks.at.get(&name).copied() {
            Some(p) => hands.mouse.point(window, p),
            // It may be scrolled out of sight, or not be there yet.
            None if script.tries < 30 => {
                script.tries += 1;
                hands.marks.wanted = Some(name.clone());
                script.orders.push_front((line, Order::On(name)));
            }
            None => fail(format!("there is no button \"{name}\"")),
        },
        Order::Inside(p) => {
            let at = crate::site::open(&town, &hands.lay).map(|(t, _)| crate::house::stand(&town.city, t).transform_point(world::to_world(p.as_dvec3() / world::SCALE)));
            match at.and_then(|p| camera.0.world_to_viewport(camera.1, p).ok()) {
                Some(position) => hands.mouse.point(window, position),
                None => fail("no building is open, or that place is not in view".into()),
            }
        }
        Order::Window(w, h) => look.resolution.set(w, h),
        Order::Type(words) => {
            for c in words.chars() {
                let text: String = c.into();
                for down in [true, false] {
                    let k = KeyboardInput { key_code: KeyCode::KeyB, logical_key: Key::Character(text.as_str().into()), state: state(down), text: down.then(|| text.as_str().into()), repeat: false, window };
                    hands.mouse.all.write(k.clone().into());
                    hands.key.write(k);
                }
            }
        }
        Order::Drop(file) => {
            let own = hands.folder.0.join(&file);
            hands.files.write(bevy::window::FileDragAndDrop::DroppedFile { window, path_buf: if own.exists() { own } else { file.into() } });
        }
        Order::Open(file) => match std::fs::read_to_string(&file).map_err(|e| e.to_string()).and_then(|t| world::City::load(&t)) {
            Ok(c) => town.city.become_city(c),
            Err(e) => fail(e),
        },
        Order::Clock(None) => {
            // Also behind other windows.
            commands.insert_resource(bevy::winit::WinitSettings::continuous());
            look.present_mode = bevy::window::PresentMode::AutoNoVsync;
            script.frames = Some(vec![]);
        }
        Order::Clock(Some(what)) => match script.frames.take() {
            Some(mut f) if !f.is_empty() => {
                f.sort_by(f32::total_cmp);
                let at = |k: f32| f[((f.len() - 1) as f32 * k) as usize];
                info!("{what}: {} frames, usually {:.1} ms, 19 of 20 within {:.1} ms, slowest {:.1} ms", f.len(), at(0.5), at(0.95), at(1.0));
            }
            _ => fail("the clock was not started".into()),
        },
        Order::Land(x, z, h) => {
            let is = town.city.ground().height(x, z);
            if (is - h).abs() > 0.5 {
                fail(format!("expected the land to be {h} m high, and it is {is:.2}"));
            }
        }
        Order::Said(words) => {
            let is = town.news.as_ref().map_or("nothing", |n| &n.text);
            if !is.contains(&words) {
                fail(format!("expected the game to say \"{words}\", and it said \"{is}\""));
            }
        }
        Order::Hour(h) => town.city.hour = h,
        Order::Mark => script.mark = seen(&town),
        Order::Button(b, down) => hands.mouse.press(window, b, down),
        Order::Pad(input, value) => {
            let Some(pad) = script.pad else {
                // It is plugged in first, and the button comes after that.
                let pad = commands.spawn_empty().id();
                let c = GamepadConnection::Connected { name: "A script".into(), vendor_id: None, product_id: None };
                hands.plug.write(GamepadConnectionEvent::new(pad, c));
                script.pad = Some(pad);
                script.orders.push_front((line, Order::Pad(input, value)));
                return;
            };
            hands.pads.write(match input {
                GamepadInput::Button(b) => RawGamepadEvent::Button(RawGamepadButtonChangedEvent::new(pad, b, value)),
                GamepadInput::Axis(a) => RawGamepadEvent::Axis(RawGamepadAxisChangedEvent::new(pad, a, value)),
            });
        }
        Order::Finger(key, down) => {
            let held = hands.fingers.script.get_or_insert_default();
            if down { held.insert(key); } else { held.remove(&key); }
        }
        Order::Key(key_code, down) => _ = hands.key.write(KeyboardInput { key_code, logical_key: Key::Dead(None), state: state(down), text: None, repeat: false, window }),
        Order::Scroll(y) => hands.mouse.scroll(window, y),
        Order::Wait(s) => script.until = now + s,
        Order::Shot(file) => {
            script.shooting = true;
            commands.spawn(Screenshot::primary_window()).observe(move |shot: On<ScreenshotCaptured>, mut script: ResMut<Script>, mut exit: MessageWriter<AppExit>| {
                script.shooting = false;
                match save(&shot, &file) {
                    Ok(()) => info!("Saved {file}"),
                    Err(e) => {
                        error!("No picture: {e}.");
                        exit.write(AppExit::error());
                    }
                }
            });
        }
        Order::Expect(what, n) => {
            let solved = town.city.solved();
            let is = match what.as_str() {
                "pieces" => solved.pieces.len(),
                "things" => town.city.things().len(),
                "parts" => crate::site::open(&town, &hands.lay).map_or(0, |o| o.1.parts().len()),
                "looks" => town.city.things().values().filter_map(|t| if let world::What::House(d) = &t.what { Some(d) } else { None }).collect::<std::collections::HashSet<_>>().len(),
                "open" => solved.open.len(),
                "mouths" => town.city.ground().mouths(),
                "cars" => yard.cars(),
                "step" => hands.steps.at + 1,
                "trains" => yard.trains().count(),
                // At least so many times.
                "rounds" => n.min(yard.train().and_then(|t| t.coast.as_ref()).map_or(0, |c| c.rounds as usize)),
                "lost" => yard.runs.iter().filter(|r| r.told.is_some()).count(),
                "autos" => streets.poses.len(),
                // At least so many of them drive.
                "going" => n.min(streets.traffic.autos.iter().filter(|a| a.speed > 1.0).count()),
                "closed" => streets.closed(),
                "driving" => !matches!(*view, View::Auto { .. }) as usize,
                "chosen" => hands.lay.chosen.len(),
                "way" => town.city.switches().values().next().copied().unwrap_or(0),
                "auto" => town.city.auto().len(),
                "inside" => town.city.berths.values().filter(|b| b.inside).count(),
                "changed" => (seen(&town) == script.mark) as usize,
                "same" => (seen(&town) != script.mark) as usize,
                "still" => (script.slide > 0.01) as usize,
                "sliding" => (script.slide <= 0.01) as usize,
                "riding" => (*view == View::Sky) as usize,
                "sky" => (*view != View::Sky) as usize,
                _ => yard.train().is_none_or(|t| t.speed() < 1.0) as usize,
            };
            if is != n {
                fail(format!("expected {what} {n}, and it is {is}. News: {:?}", town.news.as_ref().map(|n| &n.text)));
            }
        }
    }
}

/// The city as text, without the number that the next piece will have: that is
/// not given back by undo. Trains are not either.
fn seen(town: &Town) -> String {
    let Ok(mut all) = serde_json::from_str::<serde_json::Value>(&town.city.save()) else { return String::new() };
    all["track"]["next"].take();
    all["berths"].take();
    all["trains"].take();
    all.to_string()
}

/// The buttons of a controller, by the names that players know.
fn pad(name: &str) -> Option<GamepadInput> {
    use GamepadButton::*;
    let all = [("A", South), ("B", East), ("X", West), ("Y", North), ("LB", LeftTrigger), ("RB", RightTrigger), ("LT", LeftTrigger2), ("RT", RightTrigger2), ("View", Select), ("Menu", Start), ("Up", DPadUp), ("Down", DPadDown), ("Left", DPadLeft), ("Right", DPadRight)];
    all.iter().find(|b| b.0 == name).map(|b| b.1.into())
}

fn state(down: bool) -> ButtonState {
    if down { ButtonState::Pressed } else { ButtonState::Released }
}

fn save(shot: &ScreenshotCaptured, file: &str) -> Result<(), String> {
    let picture = shot.image.clone().try_into_dynamic().map_err(|e| e.to_string())?.into_rgb8();
    let first = picture.get_pixel(0, 0);
    if picture.pixels().all(|p| p == first) {
        return Err("the window is empty".into());
    }
    if let Some(dir) = std::path::Path::new(file).parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    picture.save(file).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scripts_are_read() {
        let s = Script::read("# hello\n\nover 1 -2.5\nclick\nhold KeyW 0.5\nexpect open 0").unwrap();
        assert_eq!(s.orders.len(), 7);
        assert_eq!(s.orders[0], (3, Order::Over(1.0, -2.5)));
        assert!(Script::read("wait 1\njump").err().unwrap().contains("Line 2"));
        assert!(Script::read("key Nothing").is_err());
    }
}
