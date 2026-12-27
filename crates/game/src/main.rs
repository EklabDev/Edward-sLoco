//! The game: what is seen, heard and clicked.

// Without this, Windows would open a black window beside the game.
#![cfg_attr(feature = "packed", windows_subsystem = "windows")]

mod awards;
mod camera;
mod display;
mod files;
mod fingers;
mod house;
mod kit;
mod lay;
mod map;
mod pad;
mod play;
mod rails;
mod shop;
mod site;
mod sky;
mod sound;
mod steps;
mod streets;
mod toy;
mod train;
mod ui;

use bevy::input::mouse::AccumulatedMouseScroll;
use bevy::prelude::*;
use bevy::window::{CursorLeft, CursorMoved, ExitCondition, WindowCloseRequested, WindowResolution};
use bevy_egui::EguiPlugin;
use bevy_egui::input::EguiWantsInput;

/// Everything that a button or a key can ask for.
#[derive(Message, Clone, Debug, PartialEq)]
pub enum Ask {
    Tool(lay::Tool),
    /// Something from the toolbox, by its number.
    Item(usize),
    /// A blueprint, by its number.
    Print(usize),
    /// A building, a tree or a lamp from the toolbox, by its number.
    Stand(usize),
    /// Opens a building to change it.
    Open(u32),
    /// Gives buildings another look. Those of the same stroke are undone together.
    Rework(Vec<u32>, std::sync::Arc<world::Design>, Option<u64>),
    /// More pieces like this one.
    Like(u32),
    /// Do what is shown.
    Build,
    /// Take away what is chosen, or the last piece.
    Remove,
    /// Begin somewhere else.
    Elsewhere,
    /// Turn what is chosen, or what is about to be laid.
    Turn(f64),
    Close,
    Example,
    /// Pieces as they should be. Those of the same stroke are undone together.
    Edit(Vec<(u32, track::Kind, track::Own)>, u64),
    /// A touch of the brush, here on the land (x and z).
    Dab(Vec2),
    /// A larger or smaller brush, by a factor.
    Size(f32),
    /// How high all water stands. Those of the same stroke are undone together.
    Water(f32, u64),
    /// Sets a junction to its next way.
    Switch(Option<u32>),
    All,
    Connected,
    Copy,
    Cut,
    Paste,
    Duplicate,
    /// Sets a junction to this one of its ways.
    Throw(u32, usize),
    Undo,
    Redo,
    /// So many vehicles for the train of now, or none.
    Train(usize),
    /// A train for the track that the player works on.
    NewTrain,
    NextTrain,
    /// The train of the drawing board, out of this factory.
    Make(u32),
    /// Takes a factory into the hand.
    Factory,
    /// The time of day, from 0 to 24, and whether it goes on by itself.
    Hour(f32),
    Clock,
    /// No sound at all, or some again.
    Mute,
    /// Other settings.
    Set(files::Settings),
    /// Shows the first steps, or puts them away for good.
    Steps(bool),
    /// Its speed, in millimetres of track per second.
    Speed(f64),
    Go,
    /// So many cars on the roads. Those of the same stroke are undone together.
    Cars(u32, u64),
    /// Into the train, or into a car.
    Ride,
    Drive,
    NextSeat,
    Leave,
    Save(String),
    Load(String),
    /// The city of somebody else.
    Visit(std::path::PathBuf),
    /// Puts a file where it is out of the way.
    Discard(files::Shelf, String),
    /// Makes a file of it to give to somebody, and takes one from somebody.
    Export(files::Shelf, String),
    Add(std::path::PathBuf),
    /// Into the Workshop, for everybody.
    Share(files::Shelf, String),
    /// An empty city, so many metres wide.
    New(f32),
    /// What is chosen, as a blueprint.
    Keep(String),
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
    /// What it was saved as, and how it was then.
    pub name: String,
    pub saved: u64,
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
    /// Where it was last, also over a panel.
    pub last: Option<Vec2>,
    pub at: Option<Vec2>,
    pub by: Vec2,
    pub scroll: f32,
    /// Whether keys are for the game.
    pub keys: bool,
}

fn point(mut p: ResMut<Pointer>, lay: Res<lay::Lay>, mut moved: MessageReader<CursorMoved>, mut left: MessageReader<CursorLeft>, scroll: Res<AccumulatedMouseScroll>, panel: Res<EguiWantsInput>) {
    let before = p.last;
    if left.read().count() > 0 {
        p.last = None;
    }
    if let Some(m) = moved.read().last() {
        p.last = Some(m.position);
    }
    p.by = p.last.zip(before).map_or(Vec2::ZERO, |(a, b)| a - b);
    // What comes out of the toolbox still belongs to it until it is let go.
    let over = if lay.carried { panel.is_pointer_over_area() } else { panel.wants_any_pointer_input() };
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
pub fn leave(mut asked: MessageReader<AppExit>) {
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

/// Less room, for trying the game. `tools/steam/README.md` tells the same numbers.
pub const DEMO: bool = cfg!(feature = "demo");
pub const DEMO_MAP: f32 = 500.0;
const DEMO_ROOM: [usize; 2] = [120, 40];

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

    // Scripts click at places that a narrow second screen has no room for.
    let position = if script.is_some() { WindowPosition::Centered(MonitorSelection::Primary) } else { WindowPosition::Automatic };
    let window = Window { title: "TrackGame".into(), resolution: WindowResolution::new(1280, 800), position, ..default() };
    let mut app = App::new();
    app.insert_resource(Door)
        .add_plugins(DefaultPlugins.set(WindowPlugin { primary_window: Some(window), exit_condition: ExitCondition::DontExit, close_when_requested: false, ..default() }))
        .add_plugins(EguiPlugin::default())
        .init_resource::<Town>()
        .init_resource::<Pointer>()
        .add_message::<Ask>()
        .add_message::<sound::Done>()
        .configure_sets(Update, (Step::Input, Step::Change, Step::Move, Step::Look).chain())
        .add_systems(Update, point.before(Step::Input))
        .add_systems(Last, (close, leave).chain())
        .init_resource::<files::Folder>()
        .init_resource::<kit::Kit>()
        .add_plugins((files::plugin, map::plugin, rails::plugin, train::plugin, streets::plugin, house::plugin, site::plugin, sky::plugin, sound::plugin, camera::plugin, lay::plugin, (steps::plugin, fingers::plugin, display::plugin, pad::plugin, shop::plugin, awards::plugin, ui::plugin)));
    if DEMO {
        world::limit(DEMO_ROOM[0], DEMO_ROOM[1]);
        app.world_mut().resource_mut::<Town>().city = world::City::new(world::Map::new(DEMO_MAP).unwrap());
    }
    if let Some(s) = script {
        app.add_plugins(play::Play(s));
    }
    app.run()
}
