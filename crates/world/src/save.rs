//! Cities and blueprints as text. Every file has the number of its format, and
//! older ones are brought up to date when they are read.

use crate::city::State;
use crate::{Blueprint, City, Map};
use serde_json::{Value, json};
use std::collections::BTreeSet;

/// Goes up when a file from before could not be read anymore, together with a
/// new step in `update` and a file of the old format in `tests/saves`.
pub const VERSION: u64 = 1;
const GAME: &str = "TrackGame";

impl City {
    pub fn save(&self) -> String {
        let State { track, switches, train } = self.state();
        json!({ "game": GAME, "version": VERSION, "map": self.map().size(), "track": track, "switches": switches, "train": train }).to_string()
    }

    /// The city from a file. Nothing that is wrong with one may end the game.
    pub fn load(text: &str) -> Result<Self, String> {
        let mut all = read(text)?;
        let map = Map::new(all["map"].as_f64().ok_or("This city has no map.")? as f32)?;
        let mut state: State = serde_json::from_value(all.take()).map_err(|e| format!("This city cannot be read: {e}"))?;
        put_right(&mut state.track.pieces)?;
        state.track.next = state.track.pieces.iter().map(|p| p.id).max().unwrap_or(0).max(state.track.next);
        state.track.check()?;
        Ok(Self::from_state(map, state))
    }
}

impl Blueprint {
    pub fn save(&self) -> String {
        json!({ "game": GAME, "version": VERSION, "blueprint": self }).to_string()
    }

    pub fn load(text: &str) -> Result<Self, String> {
        let mut all = read(text)?;
        let mut b: Self = serde_json::from_value(all["blueprint"].take()).map_err(|e| format!("This blueprint cannot be read: {e}"))?;
        put_right(&mut b.pieces)?;
        let mut like = City::default().track().clone_empty();
        like.pieces = b.pieces.clone();
        like.check()?;
        Ok(b)
    }
}

fn read(text: &str) -> Result<Value, String> {
    let all: Value = serde_json::from_str(text).map_err(|_| "This file is damaged.")?;
    if all["game"] != GAME {
        return Err("This is not a file of TrackGame.".into());
    }
    let version = all["version"].as_u64().ok_or("This file does not say which version it is.")?;
    if version > VERSION {
        return Err("This file is from a newer version of the game.".into());
    }
    Ok(update(all, version))
}

/// Brings a file from an older version up to date, one version at a time.
fn update(all: Value, _version: u64) -> Value {
    all
}

fn put_right(pieces: &mut [track::Piece]) -> Result<(), String> {
    pieces.sort_by_key(|p| p.id);
    let ids: BTreeSet<u32> = pieces.iter().map(|p| p.id).collect();
    if ids.len() != pieces.len() {
        return Err("Two pieces in this file have the same number.".into());
    }
    if pieces.iter().any(|p| p.at.abs().max_element() > 1e6 || !p.at.is_finite() || !p.yaw.is_finite()) {
        return Err("A piece in this file is nowhere near the map.".into());
    }
    // Attached to something that is not there, a piece stands by itself.
    pieces.iter_mut().for_each(|p| p.on = p.on.filter(|a| ids.contains(&a.to.0)));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Command, Put, Stock};
    use std::sync::Arc;

    fn city() -> City {
        let mut c = City::new(Map::new(500.0).unwrap());
        let ids = c.apply(Command::Lay(City::example())).unwrap();
        c.apply(Command::Remove([ids[4]].into())).unwrap();
        c.apply(Command::Lay(c.close(None).unwrap())).unwrap();
        c.apply(Command::Switch(ids[0], 1)).unwrap();
        c.apply(Command::Train(Some(Stock { piece: ids[2], cars: 3, speed: 140.0 }))).unwrap();
        c
    }

    #[test]
    fn a_city_comes_back_as_it_was() {
        let c = city();
        let d = City::load(&c.save()).unwrap();
        assert!(c.state() == d.state() && c.map() == d.map());
        assert_eq!(c.solved().pieces, d.solved().pieces);
        assert!(!d.can_undo());
        assert_eq!(c.save(), d.save());
    }

    /// Files that players have must always open. This one is never changed.
    #[test]
    fn version_1_can_be_read() {
        let c = City::load(include_str!("../tests/saves/city-1.json")).unwrap();
        assert_eq!((c.track().pieces.len(), c.solved().open.len(), c.map().size()), (18, 0, 500.0));
        assert_eq!((c.switches().len(), c.train().unwrap().cars), (1, 3));
        let b = Blueprint::load(include_str!("../tests/saves/blueprint-1.json")).unwrap();
        let mut c = c;
        assert_eq!(c.apply(Command::Place(Arc::new(b), Put::Ground(glam::DVec3::Y * 1000.0, 0.0))).unwrap().len(), 5);
    }

    #[test]
    #[ignore = "writes the files for the test above when there is a new version"]
    fn write_files() {
        let c = city();
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/saves");
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(format!("{dir}/city-{VERSION}.json"), c.save()).unwrap();
        let some = c.track().pieces.iter().take(5).map(|p| p.id).collect();
        std::fs::write(format!("{dir}/blueprint-{VERSION}.json"), c.copy(&some).0.save()).unwrap();
    }

    #[test]
    fn bad_files_are_refused() {
        let good = city().save();
        for (from, to, why) in [
            ("\"version\":1", "\"version\":99", "newer"),
            ("\"version\":1", "\"version\":null", "which version"),
            ("TrackGame", "Other", "not a file"),
            ("\"map\":500.0", "\"map\":5.0", "between"),
            ("\"gauge\":16.5", "\"gauge\":-3", "gauge"),
            ("\"id\":2,", "\"id\":1,", "same number"),
        ] {
            assert!(good.contains(from), "{from}");
            let e = City::load(&good.replacen(from, to, 1)).err().unwrap();
            assert!(e.contains(why), "{e}");
        }
        for n in [0, 1, good.len() / 2, good.len() - 1] {
            assert!(City::load(&good[..n]).is_err());
        }
        assert!(Blueprint::load(&good).is_err());
    }
}
