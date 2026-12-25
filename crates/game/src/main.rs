//! The game: what is seen, heard and clicked.

mod camera;
mod lay;
mod map;
mod play;
mod rails;
mod toy;
mod train;
mod ui;

use bevy::input::mouse::AccumulatedMouseScroll;
use bevy::prelude::*;
use bevy::window::{CursorLeft, CursorMoved, ExitCondition, WindowCloseRequested, WindowResolution};
use bevy_egui::EguiPlugin;
use bevy_egui::input::EguiWantsInput;

/// Everything that a button or a key can ask for.
#[derive(Message, Clone, Copy, Debug, PartialEq)]
pub enum Ask {
    Tool(lay::Tool),
    /// Lay what is shown.
    Build,
    /// Take away what is chosen, or the last piece.
    Remove,
    /// Begin somewhere else.
    Elsewhere,
    /// Turn a piece that is not attached.
    Turn(f64),
    Close,
    Example,
    /// A train with so many vehicles, or none.
    Train(usize),
    Go,
    Ride,
    NextSeat,
    Leave,
}

/// The order in which everything happens in a frame.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Step {
    Input,
    Change,
    Move,
    Look,
}

/// The city, and the last thing to tell the player about it.
#[derive(Resource, Default)]
pub struct Town {
    pub city: world::City,
    pub news: Option<News>,
}

pub struct News {
    pub text: String,
    pub bad: bool,
    pub since: f32,
}

impl Town {
    pub fn say(&mut self, now: &Time<Real>, text: impl Into<String>, bad: bool) {
        self.news = Some(News { text: text.into(), bad, since: now.elapsed_secs() });
    }
}

/// The mouse over the world. Nowhere while it is over a panel.
#[derive(Resource, Default)]
pub struct Pointer {
    last: Option<Vec2>,
    pub at: Option<Vec2>,
    pub by: Vec2,
    pub scroll: f32,
    /// Whether keys are for the game.
    pub keys: bool,
}

fn point(mut p: ResMut<Pointer>, mut moved: MessageReader<CursorMoved>, mut left: MessageReader<CursorLeft>, scroll: Res<AccumulatedMouseScroll>, panel: Res<EguiWantsInput>) {
    let before = p.last;
    if left.read().count() > 0 {
        p.last = None;
    }
    if let Some(m) = moved.read().last() {
        p.last = Some(m.position);
    }
    p.by = p.last.zip(before).map_or(Vec2::ZERO, |(a, b)| a - b);
    let over = panel.wants_any_pointer_input();
    p.at = p.last.filter(|_| !over);
    p.keys = !panel.wants_any_keyboard_input();
    // Trackpads count in pixels, and mice in notches.
    let notch = match scroll.unit {
        bevy::input::mouse::MouseScrollUnit::Line => 1.0,
        bevy::input::mouse::MouseScrollUnit::Pixel => 1.0 / 60.0,
    };
    p.scroll = if over { 0.0 } else { scroll.delta.y * notch };
}

fn close(mut asked: MessageReader<WindowCloseRequested>, mut exit: MessageWriter<AppExit>) {
    if asked.read().count() > 0 {
        exit.write(AppExit::Success);
    }
}

/// Leaves at once, after everything else in the frame. Bevy would take its
/// world apart first, and on a Mac that now and then waits forever: the main
/// thread for the render thread, which has the window's last handle, and the
/// render thread for the main one to close it.
fn leave(mut asked: MessageReader<AppExit>) {
    let all: Vec<&AppExit> = asked.read().collect();
    if !all.is_empty() {
        let code = all.iter().find_map(|e| if let AppExit::Error(n) = e { Some(n.get()) } else { None });
        std::process::exit(code.unwrap_or(0).into());
    }
}

/// The same for Cmd+Q, where macOS has Bevy take its world apart without
/// asking first. This has to be the first thing in the world, because it is
/// taken apart in order.
#[derive(Resource)]
struct Door;

impl Drop for Door {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            info!("Quit by the system");
            std::process::exit(0);
        }
    }
}

fn main() -> AppExit {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let script = match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [] => Ok(None),
        ["--picture", file] => play::Script::read(&format!("wait 5\nshot {file}")).map(Some),
        ["--play", file] => std::fs::read_to_string(file).map_err(|e| e.to_string()).and_then(|s| play::Script::read(&s)).map(Some),
        _ => Err("Usage: trackgame [--picture FILE.png | --play SCRIPT.txt]".into()),
    };
    let script = match script {
        Ok(s) => s,
        Err(e) => {
            eprintln!("{e}");
            return AppExit::error();
        }
    };

    let window = Window { title: "TrackGame".into(), resolution: WindowResolution::new(1280, 800), ..default() };
    let mut app = App::new();
    app.insert_resource(Door)
        .add_plugins(DefaultPlugins.set(WindowPlugin { primary_window: Some(window), exit_condition: ExitCondition::DontExit, close_when_requested: false, ..default() }))
        .add_plugins(EguiPlugin::default())
        .init_resource::<Town>()
        .init_resource::<Pointer>()
        .add_message::<Ask>()
        .configure_sets(Update, (Step::Input, Step::Change, Step::Move, Step::Look).chain())
        .add_systems(Update, point.before(Step::Input))
        .add_systems(Last, (close, leave).chain())
        .add_plugins((map::plugin, rails::plugin, train::plugin, camera::plugin, lay::plugin, ui::plugin));
    if let Some(s) = script {
        app.add_plugins(play::Play(s));
    }
    app.run()
}
