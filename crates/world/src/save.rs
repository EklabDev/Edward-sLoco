//! Cities and blueprints as text. Every file has the number of its format, and
//! older ones are brought up to date when they are read.

use crate::city::State;
use crate::{Blueprint, City, Map};
use serde_json::{Value, json};
use std::collections::BTreeSet;

/// Goes up when a file from before could not be read anymore, together with a
/// new step in `update` and a file of the old format in `tests/saves`.
pub const VERSION: u64 = 3;
const GAME: &str = "TrackGame";

impl City {
    pub fn save(&self) -> String {
        self.saver()()
    }

    /// The same, to be done somewhere else: a large city takes a moment.
    pub fn saver(&self) -> impl FnOnce() -> String + Send + 'static {
        let (map, state) = (*self.map(), self.state().clone());
        move || {
            let State { track, switches, train, cars, land } = state;
            json!({ "game": GAME, "version": VERSION, "map": map.size(), "track": track, "switches": switches, "train": train, "cars": cars, "land": land.as_ref().map(crate::Land::save) }).to_string()
        }
    }

    /// The city from a file. Nothing that is wrong with one may end the game.
    pub fn load(text: &str) -> Result<Self, String> {
        let mut all = read(text)?;
        let map = Map::new(all["map"].as_f64().ok_or("This city has no map.")? as f32)?;
        let land = all["land"].take();
        let mut state: State = serde_json::from_value(all.take()).map_err(|e| format!("This city cannot be read: {e}"))?;
        state.land = Some(crate::Land::load(&map, &land)?);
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
    // Version 1 had no land. Without any, it is flat. Version 2 had no roads,
    // and so no cars.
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
    use crate::{Command, Dab, Laid, On, Paint, Put, Stock, Way};
    use track::{Kind, Len, Own};
    use glam::Vec2;
    use std::sync::Arc;

    fn city() -> City {
        let mut c = City::new(Map::new(500.0).unwrap());
        let ids = c.apply(Command::Lay(City::example())).unwrap();
        c.apply(Command::Remove([ids[4]].into())).unwrap();
        c.apply(Command::Lay(c.close(None).unwrap())).unwrap();
        c.apply(Command::Switch(ids[0], 1)).unwrap();
        c.apply(Command::Train(Some(Stock { piece: ids[2], cars: 3, speed: 140.0 }))).unwrap();
        for (x, by) in [(0.0, 12.0), (150.0, -9.0)] {
            c.apply(Command::Dab(Dab { at: Vec2::new(x, 40.0), radius: 45.0, way: Way::Raise(by) })).unwrap();
        }
        c.apply(Command::Dab(Dab { at: Vec2::new(10.0, 40.0), radius: 20.0, way: Way::Paint(Paint::Rock) })).unwrap();
        c.apply(Command::Water(-3.5)).unwrap();
        // A road over the rails, with a junction.
        let road = |kind, on| Laid::new(kind, Own::from_iter([("cars".to_string(), 1.into())]), on);
        let line = |n: f64| Kind::Straight { length: Len::Units(n), rise: 0.0 };
        let start = On::Ground(glam::DVec3::new(-80.0, -1000.0, 0.0), 90.0);
        c.apply(Command::Lay(vec![road(line(6.0), start), road(Kind::Meet { length: Len::Units(1.0), arms: 4 }, On::Last), road(line(3.0), On::Last)])).unwrap();
        c.apply(Command::Cars(12)).unwrap();
        c
    }

    #[test]
    fn a_city_comes_back_as_it_was() {
        let mut c = city();
        // With numbers that have many digits, as a hand draws them.
        let points = (0..40).map(|i| track::Point { at: glam::DVec3::new(i as f64 * 61.7 / 1.1, (i as f64 * 0.37).sin() * 77.7, 0.0), tilt: None }).collect();
        c.apply(Command::Lay(vec![Laid::new(Kind::Path { points, closed: false }, Own::new(), On::Ground(glam::DVec3::new(-2000.0 / 3.0, 1900.0, 0.0), 1.0 / 3.0))])).unwrap();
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
        assert!(c.ground().land() == &crate::Land::new(c.map()));
        let b = Blueprint::load(include_str!("../tests/saves/blueprint-1.json")).unwrap();
        let mut c = c;
        assert_eq!(c.apply(Command::Place(Arc::new(b), Put::Ground(glam::DVec3::Y * 1000.0, 0.0))).unwrap().len(), 5);
    }

    /// Neither is this one: land came with it.
    #[test]
    fn version_2_can_be_read() {
        let c = City::load(include_str!("../tests/saves/city-2.json")).unwrap();
        assert_eq!((c.track().pieces.len(), c.solved().open.len(), c.map().size()), (18, 0, 500.0));
        let land = c.ground().land();
        assert!((land.height(0.0, 40.0) - 12.0).abs() < 0.01 && land.height(150.0, 40.0) < -8.9 && land.water() == -3.5);
        assert_eq!(land.paint(260, 290), Paint::Rock);
        assert_eq!(Blueprint::load(include_str!("../tests/saves/blueprint-2.json")).unwrap().pieces.len(), 5);
    }

    /// And roads with cars came with this one.
    #[test]
    fn version_3_can_be_read() {
        let c = City::load(include_str!("../tests/saves/city-3.json")).unwrap();
        assert_eq!((c.track().pieces.len(), c.solved().open.len(), c.cars()), (21, 4, 12));
        assert_eq!(c.survey()().levels.len(), 1);
        assert_eq!(Blueprint::load(include_str!("../tests/saves/blueprint-3.json")).unwrap().pieces.len(), 8);
    }

    #[test]
    #[ignore = "writes the files for the test above when there is a new version"]
    fn write_files() {
        let c = city();
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/saves");
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(format!("{dir}/city-{VERSION}.json"), c.save()).unwrap();
        let some = c.track().pieces.iter().take(5).chain(c.track().pieces.iter().rev().take(3)).map(|p| p.id).collect();
        std::fs::write(format!("{dir}/blueprint-{VERSION}.json"), c.copy(&some).0.save()).unwrap();
    }

    #[test]
    fn bad_files_are_refused() {
        let good = city().save();
        for (from, to, why) in [
            ("\"version\":3", "\"version\":99", "newer"),
            ("\"version\":3", "\"version\":null", "which version"),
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
