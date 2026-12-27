//! Which keys are really held. Now and then the system keeps it to itself that
//! a key was let go: while it takes a picture of the screen, or while Chinese
//! is written. The view would then move on and on.

use bevy::input::InputSystems;
use bevy::platform::collections::HashSet;
use bevy::prelude::*;
use bevy::window::WindowFocused;

pub fn plugin(app: &mut App) {
    app.init_resource::<Fingers>().add_systems(PreUpdate, check.after(InputSystems));
}

/// The keys that do something for as long as they are held, with their numbers
/// on a Mac.
const HELD: [(KeyCode, u16); 10] = [(KeyCode::KeyW, 13), (KeyCode::KeyA, 0), (KeyCode::KeyS, 1), (KeyCode::KeyD, 2), (KeyCode::KeyQ, 12), (KeyCode::KeyE, 14), (KeyCode::ArrowLeft, 123), (KeyCode::ArrowRight, 124), (KeyCode::ArrowDown, 125), (KeyCode::ArrowUp, 126)];

#[derive(Resource, Default)]
pub struct Fingers {
    /// The keys that the system called held, since they were pressed.
    seen: HashSet<KeyCode>,
    /// What a script says about them, in place of the system.
    pub script: Option<HashSet<KeyCode>>,
}

impl Fingers {
    /// Whether a key that seems held was let go. Only a key that the system
    /// once called held: where it tells nothing, the keys have to work too.
    fn gone(&mut self, key: KeyCode, held: bool, real: bool) -> bool {
        if held && real {
            self.seen.insert(key);
            return false;
        }
        self.seen.remove(&key) && held
    }
}

fn check(mut fingers: ResMut<Fingers>, mut keys: ResMut<ButtonInput<KeyCode>>, mut focus: MessageReader<WindowFocused>) {
    // Bevy misses this when the window is back within the same frame.
    if focus.read().filter(|f| !f.focused).count() > 0 {
        keys.release_all();
    }
    for (key, number) in HELD {
        let held = keys.pressed(key);
        let real = held && fingers.script.as_ref().map_or_else(|| system(number), |s| s.contains(&key));
        if fingers.gone(key, held, real) {
            keys.release(key);
        }
    }
}

#[cfg(target_os = "macos")]
fn system(number: u16) -> bool {
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventSourceKeyState(source: i32, key: u16) -> bool;
    }
    // 0 is everything that this user types, on any keyboard.
    unsafe { CGEventSourceKeyState(0, number) }
}

/// Elsewhere, no such trouble is known.
#[cfg(not(target_os = "macos"))]
fn system(_: u16) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_let_go_when_the_system_says_so() {
        let (mut f, w) = (Fingers::default(), KeyCode::KeyW);
        // Held, and then let go without a word about it.
        assert!(!f.gone(w, true, true) && !f.gone(w, true, true) && f.gone(w, true, false));
        assert!(!f.gone(w, false, false));
        // The system tells nothing at all: the key works as it is.
        assert!(!f.gone(w, true, false) && !f.gone(w, true, false));
        // Let go as usual, and what was seen before does not count for the next time.
        assert!(!f.gone(w, true, true) && !f.gone(w, false, false) && !f.gone(w, true, false));
    }
}
