//! Where cities and blueprints are kept.

use crate::kit::Kit;
use crate::lay::Lay;
use crate::{Ask, Step, Town};
use bevy::prelude::*;
use bevy::window::FileDragAndDrop;
use bevy::tasks::{AsyncComputeTaskPool, Task, block_on};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use world::{Blueprint, City, Map};

/// Written by itself, and the one from before that.
pub const AUTO: &str = "Autosave";
const BEFORE: &str = "Autosave before";
/// Seconds between two of them.
const EVERY: f32 = 5.0;

pub fn plugin(app: &mut App) {
    app.init_resource::<Settings>().add_systems(Startup, start).add_systems(PreUpdate, dropped).add_systems(Last, keep.before(crate::leave)).add_systems(Update, ask.in_set(Step::Change)).add_systems(Last, auto.before(crate::leave));
}

/// The folder for everything the game keeps. A script gets one of its own, so
/// that it never touches the cities of the player.
#[derive(Resource, Clone)]
pub struct Folder(pub PathBuf);

impl Default for Folder {
    fn default() -> Self {
        let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
        let home = || var("HOME").unwrap_or_else(std::env::temp_dir);
        let base = if cfg!(target_os = "macos") {
            home().join("Library/Application Support")
        } else if cfg!(windows) {
            var("APPDATA").unwrap_or_else(home)
        } else {
            var("XDG_DATA_HOME").unwrap_or_else(|| home().join(".local/share"))
        };
        Self(base.join("TrackGame"))
    }
}

/// How small and how large the panels can be.
pub const SCALES: [f32; 2] = [0.8, 1.6];

/// What the player likes, in every city.
#[derive(Resource, Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub volume: f32,
    pub mute: bool,
    /// How loud the music is, as a part of that.
    pub music: f32,
    /// The whole screen, and in step with it.
    pub full: bool,
    pub vsync: bool,
    /// How many shadows there are, from 0 to 2, and whether edges are smooth.
    pub shadows: usize,
    pub smooth: bool,
    /// How large the panels are.
    pub scale: f32,
    /// How fast the view turns, and whether up and down are the other way.
    pub turn: f32,
    pub flip: bool,
    /// Whether the other ways of junctions are shown.
    pub blue: bool,
    /// The player knows the first steps, or does not want to see them.
    pub learnt: bool,
    /// The achievements that were earned.
    pub won: std::collections::BTreeSet<String>,
    /// What was shared, and its number in the Workshop.
    pub shared: std::collections::BTreeMap<String, u64>,
    /// Scripts play without a sound.
    #[serde(skip)]
    pub silent: bool,
    /// The window with the settings is open.
    #[serde(skip)]
    pub open: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { volume: 0.7, mute: false, music: 0.7, full: false, vsync: true, shadows: 2, smooth: true, scale: 1.0, turn: 1.0, flip: false, blue: true, learnt: false, won: default(), shared: default(), silent: false, open: false }
    }
}

impl Settings {
    /// The same, without anything that makes no sense. The file can be changed
    /// by hand, or be from another version.
    fn sound(mut self) -> Self {
        let within = |v: f32, low, high, usual| if v.is_finite() { v.clamp(low, high) } else { usual };
        self.volume = within(self.volume, 0.0, 1.0, 0.7);
        self.music = within(self.music, 0.0, 1.0, 0.7);
        self.scale = within(self.scale, SCALES[0], SCALES[1], 1.0);
        self.turn = within(self.turn, 0.2, 3.0, 1.0);
        self.shadows = self.shadows.min(2);
        self
    }

    /// How loud everything is.
    pub fn loud(&self) -> f32 {
        if self.mute || self.silent { 0.0 } else { self.volume.clamp(0.0, 1.0) }
    }
}

/// Writes them down a moment after they changed, and before the game ends.
fn keep(settings: Res<Settings>, folder: Res<Folder>, time: Res<Time<Real>>, mut last: Local<Option<(Settings, f32)>>, exit: MessageReader<AppExit>) {
    let now = time.elapsed_secs();
    let (was, since) = last.get_or_insert_with(|| (settings.clone(), now));
    if *was == *settings || now - *since < 1.0 && exit.is_empty() {
        return;
    }
    (*was, *since) = (settings.clone(), now);
    let path = folder.0.join("settings.json");
    let text = serde_json::to_string_pretty(&*settings).unwrap_or_default();
    if let Err(e) = std::fs::create_dir_all(&folder.0).and_then(|_| std::fs::write(path, text)) {
        warn!("The settings could not be saved: {e}");
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shelf {
    Cities,
    Blueprints,
}

impl Shelf {
    /// Its folder.
    pub fn name(self) -> &'static str {
        if self == Self::Cities { "cities" } else { "blueprints" }
    }
}

impl Folder {
    /// Out of sight, but not gone: it stays in a folder of its own.
    fn discard(&self, shelf: Shelf, name: &str) -> Result<(), String> {
        let to = self.0.join("deleted").join(shelf.name());
        let free = (1..).map(|n| to.join(if n == 1 { format!("{name}.json") } else { format!("{name} ({n}).json") })).find(|p| !p.exists()).unwrap();
        std::fs::create_dir_all(&to).and_then(|_| std::fs::rename(self.path(shelf, name), free)).map_err(|e| format!("\"{name}\" could not be deleted: {e}"))
    }

    /// Makes a file to give to somebody.
    fn export(&self, shelf: Shelf, name: &str) -> Result<PathBuf, String> {
        let to = self.0.join("files");
        let file = to.join(format!("{name}.json"));
        std::fs::create_dir_all(&to).and_then(|_| std::fs::copy(self.path(shelf, name), &file)).map_err(|e| format!("No file could be made of \"{name}\": {e}"))?;
        Ok(file)
    }

    /// This name, or one like it that is not taken yet.
    fn free(&self, shelf: Shelf, name: &str) -> String {
        // With the number, it is still short enough.
        let short: String = name.chars().take(34).collect();
        (1..).map(|n| if n == 1 { name.to_string() } else { format!("{} {n}", short.trim_end()) }).find(|n| !self.has(shelf, n)).unwrap()
    }

    pub fn path(&self, shelf: Shelf, name: &str) -> PathBuf {
        self.0.join(shelf.name()).join(format!("{name}.json"))
    }

    pub fn has(&self, shelf: Shelf, name: &str) -> bool {
        self.path(shelf, name).exists()
    }

    /// Whole or not at all: a crash while writing leaves the old file.
    pub fn write(&self, shelf: Shelf, name: &str, text: &str) -> Result<(), String> {
        let path = self.path(shelf, name);
        let part = path.with_extension("part");
        let done = std::fs::create_dir_all(path.parent().unwrap()).and_then(|_| std::fs::write(&part, text)).and_then(|_| std::fs::rename(&part, &path));
        done.map_err(|e| format!("\"{name}\" could not be saved: {e}"))
    }

    fn read(&self, shelf: Shelf, name: &str) -> Result<String, String> {
        std::fs::read_to_string(self.path(shelf, name)).map_err(|e| format!("\"{name}\" could not be opened: {e}"))
    }

    /// The names on a shelf, the newest first.
    pub fn list(&self, shelf: Shelf) -> Vec<String> {
        let path = self.path(shelf, "x");
        let Ok(dir) = std::fs::read_dir(path.parent().unwrap()) else { return vec![] };
        let mut all: Vec<_> = dir
            .flatten()
            .filter(|f| f.path().extension().is_some_and(|e| e == "json"))
            .filter_map(|f| Some((f.metadata().and_then(|m| m.modified()).ok()?, f.path().file_stem()?.to_str()?.to_string())))
            .collect();
        all.sort_by(|a, b| b.cmp(a));
        all.into_iter().map(|f| f.1).collect()
    }
}

/// A name that can be a file on every system.
pub fn proper(name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("It needs a name.".into());
    }
    if name.chars().count() > 40 || !name.chars().all(|c| c.is_alphanumeric() || " -_()'".contains(c)) {
        return Err("A name can have up to 40 letters, numbers, spaces and dashes.".into());
    }
    // Windows keeps these for itself.
    let low = name.to_lowercase();
    if ["con", "prn", "aux", "nul"].contains(&low.as_str()) || low.len() == 4 && (low.starts_with("com") || low.starts_with("lpt")) && low.ends_with(|c: char| c.is_ascii_digit()) {
        return Err("This name is not possible on every computer.".into());
    }
    if [AUTO, BEFORE].iter().any(|a| a.eq_ignore_ascii_case(name)) {
        return Err("The game uses this name itself.".into());
    }
    Ok(name.into())
}

/// A file that lands on the window.
fn dropped(mut files: MessageReader<FileDragAndDrop>, mut ask: MessageWriter<Ask>) {
    ask.write_batch(files.read().filter_map(|f| if let FileDragAndDrop::DroppedFile { path_buf, .. } = f { Some(Ask::Add(path_buf.clone())) } else { None }));
}

/// Opens the folder of a file, with the file chosen.
fn reveal(file: &Path) {
    #[cfg(target_os = "macos")]
    let done = std::process::Command::new("open").arg("-R").arg(file).spawn();
    #[cfg(windows)]
    let done = {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("explorer").raw_arg(format!("/select,\"{}\"", file.display())).spawn()
    };
    #[cfg(not(any(target_os = "macos", windows)))]
    let done = std::process::Command::new("xdg-open").args(file.parent()).spawn();
    if let Err(e) = done {
        warn!("The folder could not be shown: {e}");
    }
}

fn start(folder: Res<Folder>, mut kit: ResMut<Kit>, town: Res<Town>, mut settings: ResMut<Settings>) {
    let silent = settings.silent;
    *settings = std::fs::read_to_string(folder.0.join("settings.json")).ok().and_then(|t| serde_json::from_str::<Settings>(&t).ok()).unwrap_or_default().sound();
    settings.silent = silent;
    for name in folder.list(Shelf::Blueprints) {
        match folder.read(Shelf::Blueprints, &name).and_then(|t| Blueprint::load(&t)) {
            Ok(b) => kit.keep(&name, b, town.city.track()),
            Err(e) => warn!("{name}: {e}"),
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn ask(mut asked: MessageReader<Ask>, mut town: ResMut<Town>, folder: Res<Folder>, mut kit: ResMut<Kit>, mut lay: ResMut<Lay>, mut settings: ResMut<Settings>, mut shop: ResMut<crate::shop::Shop>, time: Res<Time<Real>>) {
    for a in asked.read() {
        match a {
            Ask::Set(s) => *settings = s.clone(),
            Ask::Mute => settings.mute = !settings.mute,
            _ => {}
        }
        let done: Result<String, String> = match a {
            Ask::Save(name) => proper(name).and_then(|name| {
                folder.write(Shelf::Cities, &name, &town.city.save())?;
                town.name = name.clone();
                town.saved = town.city.revision();
                Ok(format!("Saved \"{name}\"."))
            }),
            Ask::Load(name) => folder.read(Shelf::Cities, name).and_then(|t| City::load(&t)).map(|city| {
                open(&mut town, &mut lay, city);
                // Its own name is not for the player's cities.
                town.name = proper(name).unwrap_or_default();
                format!("Opened \"{name}\".")
            }),
            // Of somebody else. It has no name until it is saved.
            Ask::Visit(path) => crate::shop::read(path).and_then(|t| City::load(&t)).map(|city| {
                open(&mut town, &mut lay, city);
                "Opened. Save it to make it your own.".into()
            }),
            Ask::Export(shelf, name) => folder.export(*shelf, name).map(|file| {
                shop.shared = true;
                if !settings.silent {
                    reveal(&file);
                }
                format!("The file \"{name}.json\" is ready to send.")
            }),
            // Never instead of one of the player's own.
            Ask::Add(path) => crate::shop::read(path).and_then(|text| {
                let name = crate::shop::name(path);
                if let Ok(b) = Blueprint::load(&text) {
                    let name = folder.free(Shelf::Blueprints, &name);
                    folder.write(Shelf::Blueprints, &name, &text)?;
                    kit.keep(&name, b, town.city.track());
                    return Ok(format!("\"{name}\" is in your toolbox."));
                }
                City::load(&text)?;
                let name = folder.free(Shelf::Cities, &name);
                folder.write(Shelf::Cities, &name, &text)?;
                Ok(format!("\"{name}\" is in your cities now."))
            }),
            Ask::Discard(shelf, name) => folder.discard(*shelf, name).map(|_| {
                if *shelf == Shelf::Blueprints {
                    kit.forget(name);
                } else if town.name == *name {
                    town.name.clear();
                    town.saved = u64::MAX;
                }
                settings.shared.remove(&format!("{}/{name}", shelf.name()));
                format!("Deleted \"{name}\".")
            }),
            Ask::New(size) if crate::DEMO && *size > crate::DEMO_MAP => Err("The demo has only the small map.".into()),
            Ask::New(size) => Map::new(*size).map(|m| {
                open(&mut town, &mut lay, City::new(m));
                "A new city.".into()
            }),
            Ask::Model(i) => world::models::model(*i).map(|c| {
                open(&mut town, &mut lay, c);
                format!("{}. Save it to make it your own.", world::models::ALL[*i].0)
            }),
            Ask::Keep(name) => proper(name).and_then(|name| {
                // The building that is open, or what is chosen.
                let ids = lay.house().map_or_else(|| lay.chosen.clone(), |id| [id].into());
                if ids.is_empty() {
                    return Err("Choose some pieces first.".into());
                }
                let (mut part, _) = town.city.copy(&ids);
                if let ([], [t]) = (&part.pieces[..], &mut part.things[..]) {
                    t.yaw = 0.0;
                    // It has the name that it has in the toolbox.
                    if let world::What::House(d) = &mut t.what {
                        std::sync::Arc::make_mut(d).name = name.clone();
                    }
                }
                folder.write(Shelf::Blueprints, &name, &part.save())?;
                kit.keep(&name, part, town.city.track());
                Ok(format!("\"{name}\" is in your toolbox."))
            }),
            _ => continue,
        };
        match done {
            Ok(t) => town.say(&time, t, false),
            Err(e) => town.say(&time, e, true),
        }
    }
}

fn open(town: &mut Town, lay: &mut Lay, city: City) {
    town.city.become_city(city);
    town.name.clear();
    town.saved = town.city.revision();
    lay.begin_again();
}

/// Saves by itself a little after a change, and before the game ends.
fn auto(mut last: Local<(u64, f32, bool)>, mut task: Local<Option<Task<()>>>, town: Res<Town>, folder: Res<Folder>, time: Res<Time<Real>>, exit: MessageReader<AppExit>) {
    let (revision, since, moved) = &mut *last;
    let now = town.city.revision();
    if !exit.is_empty() && let Some(t) = task.take() {
        block_on(t);
    }
    if now == *revision || time.elapsed_secs() - *since < EVERY && exit.is_empty() {
        return;
    }
    (*revision, *since) = (now, time.elapsed_secs());
    // What is on the disk already needs no copy.
    if now == town.saved {
        return;
    }
    // What the last game left stays, one step back.
    if !std::mem::replace(moved, true) && folder.has(Shelf::Cities, AUTO) {
        _ = std::fs::rename(folder.path(Shelf::Cities, AUTO), folder.path(Shelf::Cities, BEFORE));
    }
    // Beside the game, because a large city takes a moment. Not two at once,
    // and not when the game is about to end.
    if let Some(t) = task.take() {
        block_on(t);
    }
    let (text, folder) = (town.city.saver(), folder.clone());
    let work = move || {
        if let Err(e) = folder.write(Shelf::Cities, AUTO, &text()) {
            warn!("{e}");
        }
    };
    if exit.is_empty() {
        *task = Some(AsyncComputeTaskPool::get().spawn(async move { work() }));
    } else {
        work();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_from_anywhere_make_sense() {
        let read = |t: &str| serde_json::from_str::<Settings>(t).unwrap().sound();
        assert_eq!(read("{}"), Settings::default());
        let s = read(r#"{"volume": 7, "scale": 0.0, "shadows": 99, "turn": -3, "new": 1}"#);
        assert_eq!((s.volume, s.scale, s.shadows, s.turn), (1.0, SCALES[0], 2, 0.2));
        assert!(!read(r#"{"open": true}"#).open);
    }

    #[test]
    fn a_file_goes_out_and_comes_back_beside_the_first() {
        let f = Folder(std::env::temp_dir().join(format!("trackgame-files-{}", std::process::id())));
        let long = "x".repeat(40);
        for name in ["Town", &long] {
            f.write(Shelf::Cities, name, "a").unwrap();
            let file = f.export(Shelf::Cities, name).unwrap();
            assert_eq!(std::fs::read_to_string(file).unwrap(), "a");
            let next = f.free(Shelf::Cities, name);
            assert!(next.ends_with(" 2") && proper(&next).is_ok(), "{next}");
        }
        assert_eq!(f.free(Shelf::Blueprints, "Town"), "Town");
        assert!(f.export(Shelf::Cities, "Nothing").is_err());
        std::fs::remove_dir_all(&f.0).unwrap();
    }

    #[test]
    fn names_are_safe() {
        assert_eq!(proper("  My town 2 ").unwrap(), "My town 2");
        for bad in ["", "  ", "../x", "a/b", "a\\b", "a:b", "nul", "COM1", "autosave", ".hidden", &"x".repeat(41)] {
            assert!(proper(bad).is_err(), "{bad}");
        }
    }
}
