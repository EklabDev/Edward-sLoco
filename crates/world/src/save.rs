//! Cities and blueprints as text. Every file has the number of its format, and
//! older ones are brought up to date when they are read.

use crate::city::State;
use crate::{Blueprint, City, Design, Map, Prop, Thing, What};
use glam::DVec3;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashMap};

/// Goes up when a file from before could not be read anymore, together with a
/// new step in `update` and a file of the old format in `tests/saves`.
pub const VERSION: u64 = 6;
const GAME: &str = "TrackGame";

impl City {
    pub fn save(&self) -> String {
        self.saver()()
    }

    /// The same, to be done somewhere else: a large city takes a moment.
    pub fn saver(&self) -> impl FnOnce() -> String + Send + 'static {
        let (map, state, hour, berths) = (*self.map(), self.state().clone(), self.hour, self.berths.clone());
        move || {
            let State { track, switches, auto, trains, cars, things, land } = state;
            json!({ "game": GAME, "version": VERSION, "map": map.size(), "track": track, "switches": switches.iter().collect::<Vec<_>>(), "auto": auto, "trains": trains, "berths": berths, "hour": hour, "cars": cars, "stands": Stands::of(things.values()), "land": land.as_ref().map(crate::Land::save) }).to_string()
        }
    }

    /// The city from a file. Nothing that is wrong with one may end the game.
    pub fn load(text: &str) -> Result<Self, String> {
        let mut all = read(text)?;
        let map = Map::new(all["map"].as_f64().ok_or("This city has no map.")? as f32)?;
        let hour = all["hour"].as_f64().filter(|h| (0.0..24.0).contains(h)).map_or(crate::city::NOON, |h| h as f32);
        let berths = serde_json::from_value(all["berths"].take()).unwrap_or_default();
        let (land, stands) = (all["land"].take(), all["stands"].take());
        let mut state: State = serde_json::from_value(all.take()).map_err(|e| format!("This city cannot be read: {e}"))?;
        state.land = Some(crate::Land::load(&map, &land)?);
        put_right(&mut state.track.pieces)?;
        let things = Stands::read(stands)?;
        ids(state.track.pieces.iter().map(|p| p.id).chain(things.iter().map(|t| t.id)))?;
        state.things = Arc::new(things.into_iter().map(|t| (t.id, t)).collect());
        state.track.next = state.track.pieces.iter().map(|p| p.id).chain(state.things.keys().copied()).max().unwrap_or(0).max(state.track.next);
        state.track.check()?;
        let mut city = Self::from_state(map, state);
        (city.hour, city.berths) = (hour, berths);
        city.sound();
        Ok(city)
    }
}

impl Blueprint {
    pub fn save(&self) -> String {
        json!({ "game": GAME, "version": VERSION, "blueprint": self, "stands": Stands::of(&self.things) }).to_string()
    }

    pub fn load(text: &str) -> Result<Self, String> {
        let mut all = read(text)?;
        let mut b: Self = serde_json::from_value(all["blueprint"].take()).map_err(|e| format!("This blueprint cannot be read: {e}"))?;
        put_right(&mut b.pieces)?;
        b.things = Stands::read(all["stands"].take())?;
        let mut like = City::default().track().clone_empty();
        like.pieces = b.pieces.clone();
        like.check()?;
        crate::city::prune(&mut b.switches, &like.solve());
        Ok(b)
    }
}

/// Buildings, trees and the like in a file. A look that many buildings share
/// is only there once.
#[derive(Default, Serialize, Deserialize)]
struct Stands {
    looks: Vec<Arc<Design>>,
    /// Number, look, place and direction.
    houses: Vec<(u32, usize, f64, f64, f64)>,
    props: Vec<(u32, Prop, f64, f64, f64)>,
}

impl Stands {
    fn of<'a>(things: impl IntoIterator<Item = &'a Thing>) -> Self {
        let mut out = Self::default();
        let mut known: HashMap<Arc<Design>, usize> = HashMap::new();
        for t in things {
            match &t.what {
                What::Prop(p) => out.props.push((t.id, *p, t.at.x, t.at.y, t.yaw)),
                What::House(d) => {
                    let k = *known.entry(d.clone()).or_insert_with(|| { out.looks.push(d.clone()); out.looks.len() - 1 });
                    out.houses.push((t.id, k, t.at.x, t.at.y, t.yaw));
                }
            }
        }
        out
    }

    fn read(from: Value) -> Result<Vec<Thing>, String> {
        if from.is_null() {
            return Ok(vec![]);
        }
        let mut s: Self = serde_json::from_value(from).map_err(|e| format!("The buildings in this file cannot be read: {e}"))?;
        s.looks.iter_mut().try_for_each(|d| Arc::make_mut(d).check())?;
        let mut out = vec![];
        for (id, k, x, y, yaw) in s.houses {
            let look = s.looks.get(k).ok_or("A building in this file has no look.")?;
            out.push(Thing { id, what: What::House(look.clone()), at: DVec3::new(x, y, 0.0), yaw });
        }
        out.extend(s.props.into_iter().map(|(id, p, x, y, yaw)| Thing { id, what: What::Prop(p), at: DVec3::new(x, y, 0.0), yaw }));
        if out.iter().any(|t| t.at.abs().max_element() > 1e6 || !t.at.is_finite() || !t.yaw.is_finite()) {
            return Err("A building in this file is nowhere near the map.".into());
        }
        out.sort_by_key(|t| t.id);
        Ok(out)
    }
}

fn ids(all: impl Iterator<Item = u32>) -> Result<BTreeSet<u32>, String> {
    let mut seen = BTreeSet::new();
    let twice = all.into_iter().any(|id| !seen.insert(id));
    if twice { Err("Two pieces in this file have the same number.".into()) } else { Ok(seen) }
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
fn update(mut all: Value, version: u64) -> Value {
    // Version 1 had no land. Without any, it is flat. Version 2 had no roads,
    // and so no cars. Version 3 had no buildings. Version 4 had one train, and
    // it was always noon.
    if version < 5 && let Some(t) = all.get_mut("train").map(Value::take).filter(|t| !t.is_null()) {
        all["trains"] = json!({ "1": t });
    }
    // Version 5 set a junction as a whole. That counted for all of its points.
    if version < 6 {
        for path in ["/switches", "/blueprint/switches"] {
            if let Some(v) = all.pointer_mut(path) && let Value::Object(old) = v.take() {
                *v = old.iter().filter_map(|(id, way)| Some((id.parse::<u32>().ok()?, way))).flat_map(|(id, way)| (0..12).map(move |k| json!([[id, k], way]))).collect();
            }
        }
    }
    all
}

fn put_right(pieces: &mut [track::Piece]) -> Result<(), String> {
    pieces.sort_by_key(|p| p.id);
    let ids = ids(pieces.iter().map(|p| p.id))?;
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

    fn city() -> City {
        let mut c = City::new(Map::new(500.0).unwrap());
        let ids = c.apply(Command::Lay(City::example())).unwrap();
        c.apply(Command::Remove([ids[4]].into())).unwrap();
        c.apply(Command::Lay(c.close(None).unwrap())).unwrap();
        c.apply(Command::Train(1, Some(Stock { piece: ids[2], cars: 3, speed: 140.0, made: vec![] }))).unwrap();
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
        // The beginning of a roller coaster, with its own train.
        let ride = |kind, more: &[(&str, Value)]| Laid::new(kind, more.iter().map(|(k, v)| (k.to_string(), v.clone())).chain([("coaster".to_string(), "tube".into())]).collect(), On::Last);
        let first = Laid { on: On::Ground(glam::DVec3::new(-1500.0, 1800.0, 0.0), 0.0), ..ride(Kind::Station { length: Len::Units(3.0), sides: track::Sides::Left, platform: 40.0 }, &[]) };
        let ids = c.apply(Command::Lay(vec![first, ride(Kind::Loop { radius: 70.0, shift: 40.0 }, &[]), ride(Kind::Straight { length: Len::Units(3.0), rise: 100.0 }, &[("drive", "lift".into()), ("pace", 7.0.into())])])).unwrap();
        c.apply(Command::Train(2, Some(Stock { piece: ids[0], cars: 4, speed: 140.0, made: vec![] }))).unwrap();
        // A junction with a point that is set.
        let fork = Kind::Junction { fork: track::Fork::Left, length: Len::Units(1.0) };
        let ids = c.apply(Command::Lay(vec![Laid::new(fork, Own::new(), On::Ground(glam::DVec3::new(1200.0, 1500.0, 0.0), 0.0))])).unwrap();
        c.apply(Command::Switch(track::End(ids[0], 0), 1)).unwrap();
        c.apply(Command::Auto(track::End(ids[0], 0), true)).unwrap();
        c.berths.insert(1, crate::Berth { piece: 5, inside: false });
        c.hour = 21.5;
        // Two houses that look the same, and a tree.
        let at = |what, x: f64| Thing { id: 0, what, at: glam::DVec3::X * x, yaw: 30.0 };
        let look = Arc::new(crate::build::ready()[0][1].clone());
        let things = vec![at(What::House(look.clone()), 0.0), at(What::House(look), 200.0), at(What::Prop(Prop::Oak), 333.3)];
        c.apply(Command::Place(Arc::new(Blueprint { things, ..Default::default() }), Put::Ground(glam::DVec3::Y * 1500.0, 0.0))).unwrap();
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
        // It was a straight, so there is nothing to set.
        assert_eq!((c.switches().len(), c.trains()[&1].cars), (0, 3));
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

    /// Buildings and trees came with this one.
    #[test]
    fn version_4_can_be_read() {
        let c = City::load(include_str!("../tests/saves/city-4.json")).unwrap();
        assert_eq!((c.track().pieces.len(), c.things().len()), (21, 3));
        let looks: Vec<_> = c.things().values().filter_map(|t| if let What::House(d) = &t.what { Some(d) } else { None }).collect();
        assert!(looks.len() == 2 && Arc::ptr_eq(looks[0], looks[1]) && looks[0].parts().len() > 40);
        let b = Blueprint::load(include_str!("../tests/saves/blueprint-4.json")).unwrap();
        assert_eq!((b.pieces.len(), b.things.len()), (8, 3));
    }

    /// Several trains, roller coasters and the time of day came with this one.
    #[test]
    fn version_5_can_be_read() {
        // Before, there was one train.
        let old = City::load(include_str!("../tests/saves/city-4.json")).unwrap();
        assert_eq!((old.trains().len(), old.trains()[&1].cars, old.hour), (1, 3, crate::city::NOON));
        let c = City::load(include_str!("../tests/saves/city-5.json")).unwrap();
        assert_eq!((c.track().pieces.len(), c.trains().len(), c.hour), (24, 2, 21.5));
        let last = c.solved().pieces.last().unwrap();
        assert!(last.fields.is_coaster() && last.fields.drive == track::Drive::Lift && last.fields.pace() == 7.0);
        assert_eq!(Blueprint::load(include_str!("../tests/saves/blueprint-5.json")).unwrap().pieces.len(), 8);
    }

    /// Every point of a junction by itself, and where trains are.
    #[test]
    fn version_6_can_be_read() {
        let c = City::load(include_str!("../tests/saves/city-6.json")).unwrap();
        assert_eq!((c.track().pieces.len(), c.switches().len(), c.auto().len(), c.berths[&1].piece), (25, 1, 1, 5));
        Blueprint::load(include_str!("../tests/saves/blueprint-6.json")).unwrap();
        // The older way to say it, about a junction and about what is none.
        let (id, port) = c.switches().keys().map(|e| (e.0, e.1)).next().unwrap();
        let old = update(json!({ "switches": { id.to_string(): 1, "1": 1 } }), 5);
        let mut all: crate::Switches = serde_json::from_value::<Vec<(track::End, usize)>>(old["switches"].clone()).unwrap().into_iter().collect();
        crate::city::prune(&mut all, c.solved());
        assert_eq!(all, crate::Switches::from([(track::End(id, port), 1)]));
    }

    #[test]
    #[ignore = "writes the files for the test above when there is a new version"]
    fn write_files() {
        let c = city();
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/saves");
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(format!("{dir}/city-{VERSION}.json"), c.save()).unwrap();
        let some = c.track().pieces.iter().take(5).chain(c.track().pieces.iter().rev().take(3)).map(|p| p.id).chain(c.things().keys().copied()).collect();
        std::fs::write(format!("{dir}/blueprint-{VERSION}.json"), c.copy(&some).0.save()).unwrap();
    }

    #[test]
    fn bad_files_are_refused() {
        let good = city().save();
        for (from, to, why) in [
            ("\"version\":6", "\"version\":99", "newer"),
            ("\"version\":6", "\"version\":null", "which version"),
            ("TrackGame", "Other", "not a file"),
            ("\"map\":500.0", "\"map\":5.0", "between"),
            ("\"gauge\":16.5", "\"gauge\":-3", "gauge"),
            ("[\"Door\",-1,-2,", "[\"Door\",-1,-99,", "do not belong"),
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
