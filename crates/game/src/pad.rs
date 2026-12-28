//! A controller. It has a mouse of its own, so that everything can be done
//! with it that can be done with a mouse, and a few buttons for what is
//! needed most.

use crate::camera::View;
use crate::files::Settings;
use crate::lay::Tool;
use crate::{Ask, Pointer, Step};
use bevy::ecs::system::SystemParam;
use bevy::input::ButtonState;
use bevy::input::mouse::{MouseButtonInput, MouseMotion, MouseScrollUnit, MouseWheel};
use bevy::input::touch::TouchPhase;
use bevy::prelude::*;
use bevy::window::{CursorMoved, CursorOptions, PrimaryWindow, WindowEvent};

pub fn plugin(app: &mut App) {
    // Before everybody who reads the mouse.
    app.init_resource::<Pad>().add_systems(First, drive.after(bevy::ecs::message::MessageUpdateSystems)).add_systems(Update, buttons.in_set(Step::Input));
}

#[derive(Resource, Default)]
pub struct Pad {
    /// It was used last, and not the mouse.
    pub on: bool,
    /// Where its mouse is.
    pub at: Vec2,
    /// How the view turns and moves, from -1 to 1.
    pub turn: Vec2,
    pub go: Vec2,
}

/// What its buttons do, for the player to read.
pub const HELP: [(&str, &str); 12] = [
    ("Left stick", "The pointer. At the edge, the view moves"),
    ("Right stick", "Turn and tilt, or look around in a seat"),
    ("Triggers", "Zoom, or scroll in a window"),
    ("A", "Click, and hold to drag"),
    ("Press the right stick", "The menu of what is chosen"),
    ("B", "Stop what you do, or get out"),
    ("X", "Lay the blue piece, or the next seat"),
    ("Y", "Ride, or get out"),
    ("LB, RB", "Turn a piece"),
    ("Left, right", "Undo and redo"),
    ("Up, down", "Close the gap, and remove"),
    ("View, Menu", "Put a train on the track, and settings"),
];

/// The same text for somebody with a controller.
pub fn words(text: &str, on: bool) -> String {
    if !on {
        return text.into();
    }
    [("Press Enter", "Press X"), ("press Enter", "press X"), ("press T", "press View"), ("press F", "press Y"), ("press V", "press X"), ("R: ", "LB, RB: "), ("Esc: ", "B: "), ("Right-click: ", "Press the right stick: "), ("right-click for", "press the right stick for"), ("Drag to look around", "Look around with the right stick")].iter().fold(text.into(), |t, (a, b)| t.replace(a, b))
}

/// Writes what a mouse would.
#[derive(SystemParam)]
pub struct Mouse<'w> {
    moved: MessageWriter<'w, CursorMoved>,
    button: MessageWriter<'w, MouseButtonInput>,
    wheel: MessageWriter<'w, MouseWheel>,
    /// The panels read everything here.
    pub all: MessageWriter<'w, WindowEvent>,
}

impl Mouse<'_> {
    pub fn point(&mut self, window: Entity, position: Vec2) {
        let m = CursorMoved { window, position, delta: None };
        self.all.write(m.clone().into());
        self.moved.write(m);
    }

    pub fn press(&mut self, window: Entity, button: MouseButton, down: bool) {
        let b = MouseButtonInput { button, state: if down { ButtonState::Pressed } else { ButtonState::Released }, window };
        self.all.write(b.into());
        self.button.write(b);
    }

    pub fn scroll(&mut self, window: Entity, y: f32) {
        let w = MouseWheel { unit: MouseScrollUnit::Line, x: 0.0, y, window, phase: TouchPhase::Moved };
        self.all.write(w.into());
        self.wheel.write(w);
    }
}

/// Slow near the middle of a stick, to aim, and fast at its end.
fn curve(v: Vec2) -> Vec2 {
    let l = v.length().min(1.0);
    if l < 0.12 { Vec2::ZERO } else { v.normalize() * ((l - 0.12) / 0.88).powf(1.8) }
}

#[allow(clippy::too_many_arguments)]
fn drive(pads: Query<&Gamepad>, mut pad: ResMut<Pad>, view: Res<View>, pointer: Res<Pointer>, mut window: Single<(Entity, &Window, &mut CursorOptions), With<PrimaryWindow>>, mut real: MessageReader<MouseMotion>, mut seen: Local<Option<Vec2>>, mut held: Local<[bool; 2]>, mut mouse: Mouse, time: Res<Time<Real>>) {
    let dt = time.delta_secs().min(0.05);
    let (id, look, options) = &mut *window;
    let size = look.size();
    let (mut left, mut right, mut zoom, mut down, mut any) = (Vec2::ZERO, Vec2::ZERO, 0.0, [false; 2], false);
    for p in &pads {
        left += p.left_stick() * Vec2::new(1.0, -1.0);
        right += p.right_stick() * Vec2::new(1.0, -1.0);
        zoom += p.get(GamepadButton::RightTrigger2).unwrap_or(0.0) - p.get(GamepadButton::LeftTrigger2).unwrap_or(0.0);
        down[0] |= p.pressed(GamepadButton::South);
        down[1] |= p.pressed(GamepadButton::RightThumb);
        any |= p.get_pressed().next().is_some();
    }
    let (left, right) = (curve(left), curve(right));
    any |= left != Vec2::ZERO || right != Vec2::ZERO || zoom.abs() > 0.1;
    // A mouse that is only bumped does not count.
    let moved: f32 = real.read().map(|m| m.delta.length()).sum();
    let on = any || pad.on && moved < 3.0;
    if on != pad.on {
        pad.on = on;
        options.visible = !on;
    }
    // It goes on from where the mouse is.
    if let Some(p) = pointer.last.filter(|p| *seen != Some(*p)) {
        pad.at = p;
    } else if seen.is_none() {
        pad.at = size / 2.0;
    }
    for (i, b) in [MouseButton::Left, MouseButton::Right].into_iter().enumerate() {
        if held[i] != down[i] {
            held[i] = down[i];
            mouse.point(*id, pad.at);
            mouse.press(*id, b, down[i]);
        }
    }
    (pad.turn, pad.go) = (Vec2::ZERO, Vec2::ZERO);
    if !on {
        *seen = None;
        return;
    }
    if *view == View::Sky {
        let to = pad.at + left * size.y * 0.95 * dt;
        // What it wants to go beyond the edge, the view goes.
        let inside = to.clamp(Vec2::splat(2.0), size - 2.0);
        pad.go = ((to - inside) / (size.y * 0.95 * dt).max(1e-3)).clamp(Vec2::NEG_ONE, Vec2::ONE);
        pad.at = inside;
        pad.turn = right;
    } else {
        // In a seat, both look around. The pointer is moved with the left one
        // while the button for it is held.
        pad.turn = right;
        pad.at = (pad.at + left * size.y * 0.95 * dt).clamp(Vec2::splat(2.0), size - 2.0);
    }
    if *seen != Some(pad.at) {
        *seen = Some(pad.at);
        mouse.point(*id, pad.at);
    }
    if zoom.abs() > 0.1 {
        mouse.scroll(*id, zoom * 14.0 * dt);
    }
}

fn buttons(pads: Query<&Gamepad>, view: Res<View>, mut settings: ResMut<Settings>, mut ask: MessageWriter<Ask>) {
    let sky = *view == View::Sky;
    for b in pads.iter().flat_map(|p| p.get_just_pressed()) {
        ask.write(match b {
            GamepadButton::East => if sky { Ask::Tool(Tool::Select) } else { Ask::Leave },
            GamepadButton::North => if sky { Ask::Ride } else { Ask::Leave },
            GamepadButton::West => if sky { Ask::Build } else { Ask::NextSeat },
            GamepadButton::Start => {
                settings.open = !settings.open;
                continue;
            }
            _ if !sky => continue,
            GamepadButton::LeftTrigger => Ask::Turn(15.0),
            GamepadButton::RightTrigger => Ask::Turn(-15.0),
            GamepadButton::DPadLeft => Ask::Undo,
            GamepadButton::DPadRight => Ask::Redo,
            GamepadButton::DPadUp => Ask::Close,
            GamepadButton::DPadDown => Ask::Remove,
            GamepadButton::Select => Ask::NewTrain,
            _ => continue,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sticks_rest_in_the_middle() {
        assert_eq!(curve(Vec2::new(0.08, -0.05)), Vec2::ZERO);
        assert!((curve(Vec2::X).x - 1.0).abs() < 1e-5 && curve(Vec2::X * 0.5).x < 0.3);
        assert_eq!(words("Press Enter to lay it.", true), "Press X to lay it.");
        assert_eq!(words("Press Enter to lay it.", false), "Press Enter to lay it.");
    }
}
