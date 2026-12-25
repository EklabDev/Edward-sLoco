//! The game: what is seen, heard and clicked.

mod map;
mod picture;

use bevy::prelude::*;
use std::path::PathBuf;

fn main() -> AppExit {
    let mut args = std::env::args_os().skip(1);
    let picture = match (args.next(), args.next(), args.next()) {
        (None, ..) => None,
        (Some(flag), Some(file), None) if flag == "--picture" => Some(PathBuf::from(file)),
        _ => {
            eprintln!("Usage: trackgame [--picture FILE.png]");
            return AppExit::error();
        }
    };

    let window = Window { title: "TrackGame".into(), ..default() };
    let mut app = App::new();
    app.add_plugins(DefaultPlugins.set(WindowPlugin { primary_window: Some(window), ..default() }));
    app.add_plugins(map::plugin);
    if let Some(file) = picture {
        app.add_plugins(picture::Picture(file));
    }
    app.run()
}
