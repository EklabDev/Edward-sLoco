//! Small cities that are ready to play with, like the train sets that come in a
//! box: blue track, a few points to throw, and trains on it.

use crate::city::{Berth, Look, Wagon};
use crate::{Blueprint, City, Command, Dab, Laid, Map, On, Prop, Put, Stock, Thing, Way, What, to_world};
use glam::{DVec3, Vec2};
use std::sync::Arc;
use track::ways::Form;
use track::{End, Fork, Kind, Len, Own, Section, Sides};

/// Where to look at them from: the middle in metres, and how far away.
pub const VIEWS: [[f32; 3]; 3] = [[-14.0, -4.0, 200.0], [-14.0, -4.0, 205.0], [0.0, 4.0, 330.0]];

pub const ALL: [(&str, &str); 3] = [
    ("Round the yard", "A ring with a yard inside, where three trains wait"),
    ("Two loops", "A loop in a loop, with a tunnel and a station between them"),
    ("Bridge and tunnel", "A long line over the water, with a station, a factory and a tunnel"),
];

/// The curves of these sets, and how far a branch goes to the side in one.
const RADIUS: f64 = 280.0;
const ANGLE: f64 = 45.0;
const FORK: f64 = 200.0;

pub fn model(i: usize) -> Result<City, String> {
    let mut m = Maker::new()?;
    match i {
        0 => m.yard()?,
        1 => m.loops()?,
        _ => m.bridge()?,
    }
    m.0.settled();
    Ok(m.0)
}

struct Maker(City);

fn line(mm: f64) -> Kind {
    slope(mm, 0.0)
}
fn slope(mm: f64, rise: f64) -> Kind {
    Kind::Straight { length: Len::Mm(mm), rise }
}
fn curve(left: bool) -> Kind {
    Kind::Curve { left, rise: 0.0 }
}
fn fork(fork: Fork) -> Kind {
    Kind::Junction { fork, length: Len::Mm(FORK) }
}
fn shed(what: &str, mm: f64) -> (Kind, Own) {
    (Kind::Station { length: Len::Mm(mm), sides: Sides::Both, platform: 15.0 }, Own::from_iter([("shed".to_string(), what.into())]))
}
fn halt(mm: f64, sides: Sides) -> Kind {
    Kind::Station { length: Len::Mm(mm), sides, platform: 45.0 }
}
/// How much further along and to the side a branch or a curve gets.
fn step() -> (f64, f64) {
    let (s, c) = ANGLE.to_radians().sin_cos();
    (RADIUS * s, RADIUS * (1.0 - c))
}
/// Between two curves, so that a loop inside meets the one around it.
fn side() -> f64 {
    4.0 * step().1
}

impl Maker {
    fn new() -> Result<Self, String> {
        let mut c = City::new(Map::new(500.0)?);
        c.like(|f| {
            // Plastic track in one color, with grooves for the wheels.
            (f.section, f.ballast, f.ties) = (Section::Grooved, false, 0.0);
            (f.width, f.height, f.rail) = (34.0, 9.0, 5.0);
            (f.radius, f.angle, f.colors) = (RADIUS, ANGLE, [11, 11, 11]);
        });
        Ok(Self(c))
    }

    /// Pieces one after the other, from an end or from a place.
    fn lay(&mut self, on: On, all: impl IntoIterator<Item = (Kind, Own)>) -> Result<Vec<u32>, String> {
        let list = all.into_iter().enumerate().map(|(i, (kind, own))| Laid::new(kind, own, if i == 0 { on } else { On::Last })).collect();
        self.0.apply(Command::Lay(list))
    }
    fn plain(&mut self, on: On, all: impl IntoIterator<Item = Kind>) -> Result<Vec<u32>, String> {
        self.lay(on, all.into_iter().map(|k| (k, Own::new())))
    }
    /// A junction that the track comes into from one of its far ends.
    fn into(&mut self, on: End, kind: Fork) -> Result<u32, String> {
        Ok(self.0.apply(Command::Lay(vec![Laid { mine: 1, ..Laid::new(fork(kind), Own::new(), On::End(on)) }]))?[0])
    }
    fn join(&mut self, from: End, to: End) -> Result<(), String> {
        if self.0.solved().open.contains(&from) {
            self.plain(On::End(from), [Kind::Link { to }])?;
        }
        Ok(())
    }

    /// A train that stands or runs on a piece.
    fn train(&mut self, piece: u32, inside: bool, made: &[(Look, u8)]) -> Result<(), String> {
        let made: Vec<Wagon> = made.iter().map(|(look, color)| Wagon { look: *look, color: *color }).collect();
        let id = self.0.next_train();
        self.0.apply(Command::Train(id, Some(Stock { piece, cars: made.len(), speed: 130.0, made })))?;
        self.0.berths.insert(id, Berth { piece, inside });
        Ok(())
    }
    fn trees(&mut self, prop: Prop, at: &[(f64, f64)]) -> Result<(), String> {
        // One by one: together, they would stand around their own middle.
        at.iter().enumerate().try_for_each(|(i, (x, y))| self.put(What::Prop(prop), *x, *y, i as f64 * 47.0))
    }
    fn put(&mut self, what: What, x: f64, y: f64, yaw: f64) -> Result<(), String> {
        let part = Blueprint { things: vec![Thing { id: 0, what, at: DVec3::ZERO, yaw }], ..Default::default() };
        self.0.apply(Command::Place(Arc::new(part), Put::Ground(DVec3::new(x, y, 0.0), 0.0))).map(|_| ())
    }
    fn dab(&mut self, x: f64, y: f64, radius: f32, by: f32) -> Result<(), String> {
        let w = to_world(DVec3::new(x, y, 0.0));
        self.0.apply(Command::Dab(Dab { at: Vec2::new(w.x, w.z), radius, way: Way::Raise(by) })).map(|_| ())
    }
    fn house(&self, name: &str) -> What {
        What::House(Arc::new(crate::build::ready().into_iter().flatten().find(|d| d.name == name).expect("a building with this name")))
    }

    fn yard(&mut self) -> Result<(), String> {
        let (x, y, long) = (-600.0, -440.0, 1280.0);
        // Along the bottom, with the way into the yard.
        let a = self.plain(On::Ground(DVec3::new(x, y, 0.0), 0.0), [line(240.0), fork(Fork::Left)])?;
        let b = self.plain(On::End(End(a[1], 1)), [line(long - 240.0 - FORK)].into_iter().chain([curve(true), curve(true), line(side()), curve(true), curve(true), line(320.0)]))?;
        let c = self.lay(On::End(End(b[6], 1)), [(line(200.0), Own::new()), shed("factory", 320.0), (line(long - 840.0), Own::new())])?;
        let d = self.plain(On::End(End(c[2], 1)), [curve(true), curve(true), halt(side(), Sides::Right), curve(true), curve(true)])?;
        self.join(End(d[4], 1), End(a[0], 0))?;
        // Three tracks across the middle, each with a place for a train.
        let fan = self.plain(On::End(End(a[1], 2)), [Kind::Form { form: Form::Fan, left: true, length: Len::Mm(280.0), gap: 95.0, count: 3, stops: false }])?[0];
        let goods = [
            [(Look::Diesel, 9), (Look::Tank, 6), (Look::Boxcar, 6)],
            [(Look::Steam, 5), (Look::Open, 7), (Look::Boxcar, 2)],
            [(Look::Diesel, 6), (Look::Coach, 3), (Look::Coach, 6)],
        ];
        self.train(b[6], false, &[(Look::Steam, 11), (Look::Open, 5), (Look::Open, 5)])?;
        for (i, made) in goods.iter().enumerate() {
            let s = self.lay(On::End(End(fan, i + 1)), [shed("storage", 330.0), (Kind::Buffer { length: Len::Mm(60.0) }, Own::new())])?;
            self.train(s[0], false, made)?;
        }
        self.trees(Prop::Pine, &[(-380.0, 120.0), (-300.0, 200.0), (-440.0, 230.0), (820.0, -640.0), (-900.0, 620.0)])?;
        self.trees(Prop::Bush, &[(-330.0, 60.0), (560.0, 250.0), (-120.0, 260.0)])
    }

    fn loops(&mut self) -> Result<(), String> {
        let (x, y, long) = (-640.0, -440.0, 1440.0);
        let (far, wide) = step();
        let a = self.plain(On::Ground(DVec3::new(x, y, 0.0), 0.0), [line(120.0), fork(Fork::Left), line(long - 120.0 - FORK), curve(true), curve(true), line(side()), curve(true), curve(true)])?;
        // Back along the top, where the inner loop comes in again.
        let top = self.lay(On::End(End(a[7], 1)), [(line(300.0), Own::new()), shed("factory", 320.0), (line(long - 620.0 - FORK - 300.0), Own::new())])?;
        let back = self.into(End(top[2], 1), Fork::Right)?;
        let b = self.plain(On::End(End(back, 0)), [line(300.0), curve(true), curve(true), line(side()), curve(true), curve(true)])?;
        self.join(End(b[5], 1), End(a[0], 0))?;
        // The inner loop, with the station.
        let start = 120.0 + 2.0 * far;
        let inner = self.plain(On::End(End(a[1], 2)), [curve(false), line(60.0), halt(400.0, Sides::Left), line(60.0), curve(true), curve(true), curve(true), curve(true)])?;
        let c = self.plain(On::End(End(back, 2)), [curve(true)])?[0];
        self.join(End(inner[7], 1), End(c, 1))?;
        // A hill over the outer loop.
        self.dab(x + 150.0, y + side() + 2.0 * RADIUS, 15.0, 16.0)?;
        self.train(inner[1], false, &[(Look::Steam, 11), (Look::Coach, 6), (Look::Coach, 6)])?;
        self.train(top[1], true, &[(Look::Diesel, 9), (Look::Boxcar, 7), (Look::Tank, 3)])?;
        let mid = y + 2.0 * wide;
        self.put(self.house("Row house"), x + start + 210.0, mid + 160.0, 0.0)?;
        self.put(self.house("Cottage"), x + start + 330.0, mid + 160.0, 0.0)?;
        self.trees(Prop::Pine, &[(x - 60.0, y + 300.0), (x + 60.0, y + 430.0), (x + start + 40.0, mid + 330.0), (x + start + 420.0, mid + 330.0), (x + long + 90.0, y + 450.0), (x + long - 40.0, y + 250.0)])
    }

    fn bridge(&mut self) -> Result<(), String> {
        let (x, y, long) = (-1080.0, -520.0, 2400.0);
        let (far, _) = step();
        // Up at the right, around over the water, and down again.
        let a = self.plain(On::Ground(DVec3::new(x, y, 0.0), 0.0), [line(320.0), fork(Fork::Left), line(long - 1160.0 - FORK), slope(640.0, 110.0), line(200.0), curve(true), curve(true), line(side()), curve(true), curve(true), line(160.0), slope(640.0, -110.0)])?;
        let one = self.into(End(a[11], 1), Fork::Right)?;
        // A track beside it, with the factory.
        let two = self.plain(On::End(End(one, 0)), [fork(Fork::Right)])?[0];
        let main = 4.0 * far + 330.0 - 2.0 * FORK;
        let m = self.plain(On::End(End(two, 1)), [line(main)])?[0];
        let three = self.into(End(m, 1), Fork::Left)?;
        let s = self.lay(On::End(End(two, 2)), [(curve(true), Own::new()), shed("factory", 330.0), (curve(true), Own::new())])?;
        self.join(End(s[2], 1), End(three, 2))?;
        let rest = long - 800.0 - 3.0 * FORK - main;
        let b = self.plain(On::End(End(three, 0)), [line(rest), curve(true), curve(true), line(side()), curve(true), curve(true)])?;
        self.join(End(b[5], 1), End(a[0], 0))?;
        // The inner loop, with the station.
        let inner = self.plain(On::End(End(a[1], 2)), [curve(false), line(60.0), halt(480.0, Sides::Left), line(620.0), curve(true), curve(true), curve(true), curve(true)])?;
        let c = self.plain(On::End(End(one, 2)), [curve(true)])?[0];
        self.join(End(inner[7], 1), End(c, 1))?;
        // A lake under the bridges, and a hill over the line on the other side.
        let mid = y + side() / 2.0 + RADIUS;
        for (dx, dy) in [(520.0, 0.0), (430.0, -330.0), (430.0, 330.0), (620.0, -170.0), (620.0, 170.0)] {
            self.dab(x + long + dx - 160.0, mid + dy, 21.0, -5.0)?;
        }
        self.0.apply(Command::Water(-2.0))?;
        self.dab(x - RADIUS, mid, 13.0, 16.0)?;
        // The points at both ends of the inner loop take turns.
        self.0.apply(Command::Auto(End(a[1], 0), true))?;
        self.train(inner[1], false, &[(Look::Steam, 11), (Look::Open, 5)])?;
        self.train(s[1], true, &[(Look::Steam, 9), (Look::Coach, 8), (Look::Coach, 8)])?;
        self.train(s[1], true, &[(Look::Diesel, 7), (Look::Tank, 3), (Look::Tank, 3), (Look::Boxcar, 6)])?;
        self.trees(Prop::Pine, &[(x + 330.0, mid - 40.0), (x + 400.0, mid + 20.0), (x + 470.0, mid - 50.0), (x + 270.0, mid + 30.0), (x + 540.0, mid + 30.0)])?;
        self.trees(Prop::Oak, &[(x + 900.0, mid + 40.0), (x + 990.0, mid - 20.0), (x + 1080.0, mid + 50.0)])?;
        self.trees(Prop::Fountain, &[(x + 1500.0, mid)])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeSet, HashSet};

    #[test]
    fn models_are_sound_and_trains_get_everywhere() {
        for (i, (name, _)) in ALL.iter().enumerate() {
            let c = model(i).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert!(c.solved().open.is_empty(), "{name}: {:?}", c.solved().open);
            let found = c.survey()();
            assert!(found.notes.is_empty(), "{name}: {:?}", found.notes);
            assert_eq!(c.ground().mouths(), [0, 2, 2][i], "{name}");
            assert!(!c.can_undo() && City::load(&c.save()).unwrap().state() == c.state());
            // One train, with all points automatic, sees every piece.
            let mut rails = sim::Rails::new(c.solved(), c.switches());
            let all: BTreeSet<End> = c.solved().pieces.iter().flat_map(|p| p.points().into_iter().map(|k| End(p.id, k))).collect();
            let v = c.track().vehicle;
            let car = sim::Car { long: v.length, base: v.base };
            for (id, t) in c.trains() {
                assert!(sim::Train::new(&rails, t.piece, vec![car; t.cars]).is_ok(), "{name}: train {id}");
            }
            // Each train that is out runs for itself, and then finds its way home.
            let mut seen = HashSet::new();
            for (id, t) in c.trains().iter().filter(|t| !c.berths[t.0].inside) {
                let mut train = sim::Train::new(&rails, t.piece, vec![car; t.cars]).unwrap();
                let (mut space, mut switches) = (sim::Space::default(), c.switches().clone());
                let mut run = |train: &mut sim::Train, steps: usize, stop: bool| {
                    (0..steps).any(|_| {
                        space.step(&mut rails, &mut [(*id, &mut *train)], &mut switches, &all, 0.03);
                        seen.insert(train.piece());
                        if !stop && (!train.running || train.boards()) { train.leave(); }
                        stop && train.home.is_some()
                    })
                };
                run(&mut train, 20_000, false);
                train.send(Some(track::Shed::Factory));
                assert!(run(&mut train, 20_000, true), "{name}: train {id} does not find the factory");
            }
            let missed: Vec<_> = c.solved().pieces.iter().filter(|p| !seen.contains(&p.id) && !matches!(p.kind, Kind::Buffer { .. })).map(|p| (p.id, c.track().name(c.track().piece(p.id).unwrap()))).collect();
            assert!(missed.is_empty(), "{name}: {missed:?}");
        }
    }
}
