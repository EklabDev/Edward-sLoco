//! Starts the game, saves a picture of its window and quits. It fails if
//! nothing is drawn, so it also shows whether the game runs on a computer.

use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured};
use std::path::PathBuf;

/// Until then, shaders are still being prepared.
const READY: f32 = 5.0;
const TOO_LONG: f32 = 60.0;

#[derive(Resource)]
struct File(PathBuf);

pub struct Picture(pub PathBuf);

impl Plugin for Picture {
    fn build(&self, app: &mut App) {
        app.insert_resource(File(self.0.clone())).add_systems(Update, take);
    }
}

fn take(mut commands: Commands, time: Res<Time<Real>>, mut taken: Local<bool>, mut exit: MessageWriter<AppExit>) {
    let now = time.elapsed_secs();
    if now > TOO_LONG {
        error!("The picture was not ready in time.");
        exit.write(AppExit::error());
    } else if now > READY && !*taken {
        *taken = true;
        commands.spawn(Screenshot::primary_window()).observe(save);
    }
}

fn save(shot: On<ScreenshotCaptured>, file: Res<File>, mut exit: MessageWriter<AppExit>) {
    let done = shot.image.clone().try_into_dynamic().map_err(|e| e.to_string()).and_then(|picture| {
        let picture = picture.into_rgb8();
        let first = picture.get_pixel(0, 0);
        if picture.pixels().all(|p| p == first) {
            return Err("the window is empty".into());
        }
        picture.save(&file.0).map_err(|e| e.to_string())
    });
    exit.write(match done {
        Ok(()) => {
            info!("Saved {}", file.0.display());
            AppExit::Success
        }
        Err(e) => {
            error!("No picture: {e}.");
            AppExit::error()
        }
    });
}
