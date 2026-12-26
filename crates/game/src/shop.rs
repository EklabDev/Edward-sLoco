//! Sharing cities and blueprints through the Steam Workshop, and using those
//! of others.

use crate::files::{Folder, Settings, Shelf, proper};
use crate::kit::Kit;
use crate::{Ask, Step, Town};
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use steam::{News, Parcel, Steam};

pub fn plugin(app: &mut App) {
    app.init_resource::<Shop>().add_systems(PreStartup, start).add_systems(Update, (share, look).chain().in_set(Step::Change));
}

/// Files of others that are larger are not even read.
const LARGEST: u64 = 100_000_000;
/// What cities are called in the Workshop, to search for.
const CITY: &str = "City";
/// Seconds between two looks for what has arrived.
const EVERY: f32 = 3.0;

#[derive(Resource, Default)]
pub struct Shop {
    pub steam: Option<Steam>,
    /// Cities of others: their names, and where they are.
    pub cities: Vec<(String, PathBuf)>,
    known: HashSet<PathBuf>,
    looked: Option<f32>,
    /// What waits for its picture, and for how many frames it has waited.
    waits: Option<(Shelf, String, u32)>,
    /// Something was shared.
    pub shared: bool,
}

impl Shop {
    /// No panels now: a picture is being taken.
    pub fn hides(&self) -> bool {
        self.waits.is_some()
    }
}

fn start(mut shop: ResMut<Shop>, settings: Res<Settings>, folder: Res<Folder>) {
    // Nobody shall see what a script does.
    shop.steam = if settings.silent {
        Some(Steam::pretend(folder.0.join("workshop")))
    } else {
        Steam::start().inspect_err(|e| info!("Without Steam: {e}")).ok()
    };
}

fn share(mut commands: Commands, mut asked: MessageReader<Ask>, mut shop: ResMut<Shop>, mut town: ResMut<Town>, folder: Res<Folder>, time: Res<Time<Real>>) {
    if let Some((shelf, name, n)) = &mut shop.waits {
        *n += 1;
        // The panels are gone after a frame or two.
        if *n == 3 {
            let (shelf, name, folder) = (*shelf, name.clone(), folder.clone());
            commands.spawn(Screenshot::primary_window()).observe(move |shot: On<ScreenshotCaptured>, mut shop: ResMut<Shop>, settings: Res<Settings>, mut town: ResMut<Town>, time: Res<Time<Real>>| {
                shop.waits = None;
                let done = pack(&folder, shelf, &name, &shot).map(|p| Parcel { id: settings.shared.get(&key(shelf, &name)).copied(), ..p });
                match (done, &shop.steam) {
                    (Ok(p), Some(s)) => s.share(p),
                    (Err(e), _) => town.say(&time, e, true),
                    _ => {}
                }
            });
        } else if *n > 600 {
            shop.waits = None;
            town.say(&time, "No picture could be taken, so it was not shared.", true);
        }
    }
    for a in asked.read() {
        if let Ask::Share(shelf, name) = a && shop.steam.is_some() && shop.waits.is_none() && proper(name).is_ok() {
            shop.waits = Some((*shelf, name.clone(), 0));
        }
    }
}

fn key(shelf: Shelf, name: &str) -> String {
    format!("{}/{name}", shelf.name())
}

/// Puts a file and its picture where Steam takes them from.
fn pack(folder: &Folder, shelf: Shelf, name: &str, shot: &ScreenshotCaptured) -> Result<Parcel, String> {
    let to = folder.0.join("sharing");
    let bad = |e: std::io::Error| format!("\"{name}\" could not be shared: {e}");
    if to.exists() {
        std::fs::remove_dir_all(&to).map_err(bad)?;
    }
    let inside = to.join("parcel").join(shelf.name());
    std::fs::create_dir_all(&inside).map_err(bad)?;
    std::fs::copy(folder.path(shelf, name), inside.join(format!("{name}.json"))).map_err(bad)?;
    let picture = to.join("picture.png");
    // Steam takes at most 1 MB.
    let small = shot.image.clone().try_into_dynamic().map_err(|e| e.to_string())?.thumbnail(640, 400).into_rgb8();
    small.save(&picture).map_err(|e| e.to_string())?;
    Ok(Parcel { id: None, title: name.into(), tag: if shelf == Shelf::Cities { CITY } else { "Blueprint" }.into(), folder: to.join("parcel"), picture: Some(picture) })
}

fn look(mut shop: ResMut<Shop>, mut town: ResMut<Town>, mut kit: ResMut<Kit>, mut settings: ResMut<Settings>, time: Res<Time<Real>>) {
    let shop = &mut *shop;
    let Some(s) = &shop.steam else { return };
    for n in s.tick() {
        match n {
            News::Shared { title, tag, id, terms } => {
                shop.shared = true;
                let shelf = if tag == CITY { Shelf::Cities } else { Shelf::Blueprints };
                settings.shared.insert(key(shelf, &title), id);
                if terms {
                    s.show(id);
                    town.say(&time, format!("\"{title}\" is shared. Others see it when you have agreed to Steam's terms."), false);
                } else {
                    town.say(&time, format!("\"{title}\" is shared in the Workshop."), false);
                }
            }
            News::Failed { title, why } => town.say(&time, format!("\"{title}\" could not be shared: {why}"), true),
        }
    }
    let now = time.elapsed_secs();
    if shop.looked.is_some_and(|t| now - t < EVERY) {
        return;
    }
    shop.looked = Some(now);
    let all: HashSet<PathBuf> = s.parcels().iter().flat_map(|p| [Shelf::Cities, Shelf::Blueprints].into_iter().flat_map(|s| files(&p.join(s.name())))).collect();
    if all == shop.known {
        return;
    }
    let is = |p: &Path, s: Shelf| p.parent().and_then(|p| p.file_name()).is_some_and(|n| n == s.name());
    for p in all.difference(&shop.known).filter(|p| is(p, Shelf::Blueprints)) {
        match read(p).and_then(|t| world::Blueprint::load(&t)) {
            // Never instead of one of the player's own.
            Ok(b) => kit.keep(&format!("{} (Workshop)", name(p)), b, town.city.track()),
            Err(e) => warn!("{}: {e}", p.display()),
        }
    }
    for p in shop.known.difference(&all).filter(|p| is(p, Shelf::Blueprints)) {
        kit.forget(&format!("{} (Workshop)", name(p)));
    }
    shop.cities = all.iter().filter(|p| is(p, Shelf::Cities)).map(|p| (name(p), p.clone())).collect();
    shop.cities.sort();
    shop.known = all;
}

fn files(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "json")).collect()
}

/// The names come from others too.
pub fn name(p: &Path) -> String {
    p.file_stem().and_then(|n| proper(&n.to_string_lossy()).ok()).unwrap_or_else(|| "No name".into())
}

pub fn read(p: &Path) -> Result<String, String> {
    if std::fs::metadata(p).map_err(|e| e.to_string())?.len() > LARGEST {
        return Err("This file is too large.".into());
    }
    std::fs::read_to_string(p).map_err(|e| format!("It could not be opened: {e}"))
}
