//! What moves on the track. Lengths are in millimetres of track and times in
//! seconds. Knows nothing about graphics.

use glam::DVec3;
use std::collections::{HashMap, VecDeque};
use track::{End, INSIDE, Route, Solved, Spot};

/// One way through one piece: the piece, and which of its ways.
type Key = (u32, usize);

/// Track as trains see it: ways, and what they lead to.
#[derive(Default)]
pub struct Rails {
    ways: HashMap<Key, Route>,
    joined: HashMap<End, End>,
}

/// A way that a train is on. Forward is from its first to its second end.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Leg {
    way: Key,
    forward: bool,
    long: f64,
}

impl Leg {
    fn back(self) -> Self {
        Self { forward: !self.forward, ..self }
    }
}

impl Rails {
    pub fn new(solved: &Solved) -> Self {
        let ways = solved.pieces.iter().flat_map(|p| p.routes.iter().enumerate().map(|(i, r)| ((p.id, i), r.clone()))).filter(|w| w.1.length() > 0.0).collect();
        let joined = solved.joints.iter().flat_map(|(a, b)| [(*a, *b), (*b, *a)]).collect();
        Self { ways, joined }
    }

    fn leg(&self, way: Key, forward: bool) -> Option<Leg> {
        Some(Leg { way, forward, long: self.ways.get(&way)?.length() })
    }

    /// Where a train gets to after a leg, if the track goes on.
    fn next(&self, leg: Leg) -> Option<Leg> {
        // A closed path leads to itself.
        let Some(ends) = self.ways.get(&leg.way)?.ends else { return Some(leg) };
        let out = ends[leg.forward as usize];
        if out == INSIDE {
            return None;
        }
        let to = self.joined.get(&End(leg.way.0, out))?;
        // The first way there is. Switches will choose here.
        (0..).map_while(|i| self.ways.get(&(to.0, i)).map(|r| (i, r))).find_map(|(i, r)| {
            let k = r.ends?.iter().position(|e| *e == to.1)?;
            self.leg((to.0, i), k == 0)
        })
    }

    fn spot(&self, leg: Leg, s: f64) -> Spot {
        let r = &self.ways[&leg.way];
        if leg.forward {
            r.spot(s)
        } else {
            let q = r.spot(leg.long - s);
            Spot { t: -q.t, s, ..q }
        }
    }
}

/// The sizes of a vehicle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Car {
    pub long: f64,
    /// Between its axles.
    pub base: f64,
}

/// Where a vehicle is: above the middle of its axles, on the underside of the
/// track. It looks along `ahead`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub at: DVec3,
    pub ahead: DVec3,
    pub up: DVec3,
}

/// Between two vehicles.
const COUPLING: f64 = 4.0;
/// How long a train waits before it goes back.
const TURN: f64 = 2.0;

/// A train that runs by itself. At the end of the line it goes back.
#[derive(Clone, Debug)]
pub struct Train {
    cars: Vec<Car>,
    /// The track under it, and some around it, in the direction it looks.
    legs: VecDeque<Leg>,
    /// How far its front is along the legs.
    front: f64,
    backwards: bool,
    speed: f64,
    waits: f64,
    /// As fast as it would like to go.
    pub cruise: f64,
    /// How quickly it gets faster and slower.
    pub pull: f64,
    pub running: bool,
}

impl Train {
    /// Puts a train on a piece, reaching back over the pieces before it.
    pub fn new(rails: &Rails, piece: u32, cars: Vec<Car>) -> Result<Self, String> {
        let leg = rails.leg((piece, 0), true).ok_or("There is no track there.")?;
        let mut t = Self { cars, legs: [leg].into(), front: leg.long, backwards: false, speed: 0.0, waits: 0.0, cruise: 140.0, pull: 25.0, running: true };
        t.settle(rails)?;
        Ok(t)
    }

    /// Makes room for the whole train on the track around it.
    fn settle(&mut self, rails: &Rails) -> Result<(), String> {
        let short = "The track is too short for this train.";
        let long = self.long();
        while self.front < long && self.more_behind(rails) {}
        if self.front < long {
            self.front = long;
            while self.total() < long {
                if !self.more_ahead(rails) {
                    return Err(short.into());
                }
            }
        }
        // It must not bite its own tail.
        let under: Vec<Key> = self.under().map(|l| l.way).collect();
        let around = (1..under.len()).any(|i| under[..i].contains(&under[i]));
        if around || rails.next(self.legs[0]) == Some(self.legs[0]) && self.legs[0].long < long {
            return Err(short.into());
        }
        Ok(())
    }

    /// The legs that the train stands on.
    fn under(&self) -> impl Iterator<Item = &Leg> {
        let (from, to) = (self.front - self.long(), self.front);
        let mut s = 0.0;
        self.legs.iter().filter(move |l| {
            let start = s;
            s += l.long;
            start < to - 1e-6 && s > from + 1e-6
        })
    }

    pub fn long(&self) -> f64 {
        self.cars.iter().map(|c| c.long).sum::<f64>() + COUPLING * (self.cars.len().max(1) - 1) as f64
    }
    pub fn cars(&self) -> &[Car] {
        &self.cars
    }
    pub fn speed(&self) -> f64 {
        self.speed
    }
    fn total(&self) -> f64 {
        self.legs.iter().map(|l| l.long).sum()
    }

    fn more_ahead(&mut self, rails: &Rails) -> bool {
        let next = self.legs.back().and_then(|l| rails.next(*l));
        self.legs.extend(next);
        next.is_some()
    }
    fn more_behind(&mut self, rails: &Rails) -> bool {
        let Some(l) = self.legs.front().and_then(|l| rails.next(l.back())) else { return false };
        self.legs.push_front(l.back());
        self.front += l.long;
        true
    }

    /// How much track is free in the direction it runs, up to a limit.
    fn free(&mut self, rails: &Rails, limit: f64) -> f64 {
        loop {
            let free = if self.backwards { self.front - self.long() } else { self.total() - self.front };
            if free >= limit || !(if self.backwards { self.more_behind(rails) } else { self.more_ahead(rails) }) {
                return free.max(0.0);
            }
        }
    }

    pub fn step(&mut self, rails: &Rails, dt: f64) {
        if self.waits > 0.0 {
            self.waits -= dt;
            if self.waits <= 0.0 {
                self.backwards = !self.backwards;
            }
            return;
        }
        let want = if self.running { self.cruise } else { 0.0 };
        self.speed += (want - self.speed).clamp(-self.pull * dt * 1.5, self.pull * dt);
        // Slow enough to stop where the track does.
        let brake = self.pull * 1.5;
        let free = self.free(rails, self.speed * self.speed / (2.0 * brake) + self.speed * dt + 1.0);
        self.speed = self.speed.min((2.0 * brake * free).sqrt());
        let by = (self.speed * dt).min(free);
        self.front += if self.backwards { -by } else { by };
        if self.running && free < 0.5 {
            (self.speed, self.waits) = (0.0, TURN);
        }
        // Forget the track that is far away.
        let tail = self.front - self.long();
        if self.legs.len() > 1 && !self.backwards && tail > self.legs[0].long + 1.0 {
            self.front -= self.legs.pop_front().unwrap().long;
        }
        if self.legs.len() > 1 && self.backwards && self.total() - self.legs[self.legs.len() - 1].long > self.front + 1.0 {
            self.legs.pop_back();
        }
    }

    /// Goes on after the track was changed. Fails if the track under it is gone.
    pub fn stay(&mut self, rails: &Rails) -> Result<(), String> {
        let gone = "The track under the train is gone.";
        let under: Vec<Leg> = self.under().copied().collect();
        let same = |l: &Leg| rails.leg(l.way, l.forward).is_some_and(|n| (n.long - l.long).abs() < 1e-6);
        let whole = under.iter().all(same) && under.windows(2).all(|w| rails.next(w[0]) == Some(w[1]) || rails.next(w[1].back()) == Some(w[0].back()));
        if under.is_empty() || !whole {
            return Err(gone.into());
        }
        // Only what it stands on is sure. The rest is found again.
        let mut before = 0.0;
        for l in &self.legs {
            if before + l.long > self.front - self.long() + 1e-6 {
                break;
            }
            before += l.long;
        }
        self.front -= before;
        self.legs = under.into();
        Ok(())
    }

    fn spot(&self, rails: &Rails, s: f64) -> Spot {
        let mut s = s;
        for (i, l) in self.legs.iter().enumerate() {
            if s <= l.long || i == self.legs.len() - 1 {
                return rails.spot(*l, s.clamp(0.0, l.long));
            }
            s -= l.long;
        }
        unreachable!("a train always has a leg")
    }

    /// Where its vehicles are, the first one first.
    pub fn poses(&self, rails: &Rails) -> Vec<Pose> {
        let mut at = self.front;
        self.cars
            .iter()
            .map(|c| {
                let mid = at - c.long / 2.0;
                at -= c.long + COUPLING;
                let (a, b) = (self.spot(rails, mid + c.base / 2.0), self.spot(rails, mid - c.base / 2.0));
                let ahead = (a.p - b.p).normalize_or(a.t);
                let up = (a.u + b.u).reject_from(ahead).normalize_or(DVec3::Z);
                Pose { at: (a.p + b.p) / 2.0, ahead, up }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use track::{Attach, Kind, Len, Point, System, Track};

    const CAR: Car = Car { long: 74.0, base: 33.0 };

    fn chain(kinds: impl IntoIterator<Item = Kind>) -> Track {
        let mut t = Track::new(System::Model);
        for k in kinds {
            let on = t.pieces.last().map(|p| Attach { to: End(p.id, 1), mine: 0 });
            t.add(k, on, DVec3::ZERO, 0.0);
        }
        t
    }
    fn straight(u: f64) -> Kind {
        Kind::Straight { length: Len::Units(u), rise: 0.0 }
    }
    fn circle() -> Track {
        chain((0..12).map(|_| Kind::Curve { left: true, rise: 0.0 }))
    }

    /// Runs a train, and checks that it neither jumps nor comes apart.
    fn run(train: &mut Train, rails: &Rails, seconds: f64) -> f64 {
        let dt = 1.0 / 60.0;
        let mut way = 0.0;
        let mut last = train.poses(rails);
        for _ in 0..(seconds / dt) as usize {
            train.step(rails, dt);
            let now = train.poses(rails);
            for (a, b) in last.iter().zip(&now) {
                let by = a.at.distance(b.at);
                assert!(by <= train.cruise * dt * 1.02 + 1e-6, "it jumped by {by}");
                assert!(a.ahead.dot(b.ahead) > 0.99 && a.up.dot(b.up) > 0.99, "it was thrown around");
            }
            for w in now.windows(2) {
                let apart = w[0].at.distance(w[1].at);
                assert!((CAR.long * 0.9..=CAR.long + COUPLING + 0.01).contains(&apart), "vehicles are {apart} apart");
            }
            way += last[0].at.distance(now[0].at);
            last = now;
        }
        way
    }

    #[test]
    fn it_runs_around_a_circuit() {
        let t = circle();
        let rails = Rails::new(&t.solve());
        let mut train = Train::new(&rails, 1, vec![CAR; 4]).unwrap();
        // More than three times around, and it remembers little of it.
        let way = run(&mut train, &rails, 60.0);
        assert!(way > 3.0 * 2262.0, "{way}");
        assert!(train.legs.len() < 8, "{}", train.legs.len());
        assert!((train.speed() - train.cruise).abs() < 1e-6);
        train.running = false;
        run(&mut train, &rails, 10.0);
        assert_eq!(train.speed(), 0.0);
    }

    #[test]
    fn it_goes_back_and_forth_on_a_line() {
        // The second half runs the other way through its pieces.
        let mut t = chain([straight(4.0), straight(2.0)]);
        t.add(straight(4.0), Some(Attach { to: End(2, 1), mine: 1 }), DVec3::ZERO, 0.0);
        let rails = Rails::new(&t.solve());
        let mut train = Train::new(&rails, 1, vec![CAR; 3]).unwrap();
        let (mut low, mut high) = (f64::MAX, f64::MIN);
        for _ in 0..8 {
            run(&mut train, &rails, 5.0);
            for p in train.poses(&rails) {
                (low, high) = (low.min(p.at.x), high.max(p.at.x));
                assert!(p.ahead.x > 0.99);
            }
        }
        for _ in 0..4000 {
            train.step(&rails, 1.0 / 60.0);
            for p in train.poses(&rails) {
                (low, high) = (low.min(p.at.x), high.max(p.at.x));
            }
        }
        // Up to both ends, and not over them.
        assert!((37.0 - 1e-6..38.0).contains(&low) && (1562.0..=1563.0 + 1e-6).contains(&high), "{low} {high}");
    }

    #[test]
    fn it_runs_on_a_closed_path() {
        let points = [[0.0, 0.0], [600.0, 0.0], [900.0, 500.0], [300.0, 900.0], [-300.0, 500.0]].map(|[x, y]| Point { at: DVec3::new(x, y, 0.0), tilt: None }).into();
        let rails = Rails::new(&chain([Kind::Path { points, closed: true }]).solve());
        let mut train = Train::new(&rails, 1, vec![CAR; 3]).unwrap();
        assert!(run(&mut train, &rails, 60.0) > 6000.0);
    }

    #[test]
    fn it_needs_room() {
        let rails = Rails::new(&chain([straight(1.0)]).solve());
        assert!(Train::new(&rails, 1, vec![CAR; 2]).is_ok());
        assert!(Train::new(&rails, 1, vec![CAR; 3]).is_err());
        assert!(Train::new(&rails, 7, vec![CAR]).is_err());
        let rails = Rails::new(&circle().solve());
        assert!(Train::new(&rails, 1, vec![CAR; 40]).is_err());
    }

    #[test]
    fn it_stays_when_the_track_changes_elsewhere() {
        let mut t = circle();
        let rails = Rails::new(&t.solve());
        let mut train = Train::new(&rails, 4, vec![CAR; 2]).unwrap();
        run(&mut train, &rails, 3.0);
        let before = train.poses(&rails);
        let under: Vec<u32> = train.under().map(|l| l.way.0).collect();
        let far = (1..=12).find(|i| !under.contains(i)).unwrap();
        t.remove(&[far]);
        let rails = Rails::new(&t.solve());
        train.stay(&rails).unwrap();
        assert!(before.iter().zip(train.poses(&rails)).all(|(a, b)| a.at.distance(b.at) < 1e-6));
        // It now finds an end on both sides.
        run(&mut train, &rails, 60.0);
        let under: Vec<u32> = train.under().map(|l| l.way.0).collect();
        t.remove(&under);
        assert!(train.stay(&Rails::new(&t.solve())).is_err());
    }
}
