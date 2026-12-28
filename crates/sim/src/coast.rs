//! Trains of roller coasters. They have no engine: the slope, chains, brakes and
//! launches make them fast and slow.

use super::{COUPLING, Car, Rails, Train};
use track::{Drive, Kind, Solid};

/// Millimetres of track in a metre of the world.
const METRE: f64 = 1.0 / 0.087;
const GRAVITY: f64 = 9.81 * METRE;
/// What the wheels take, as a part of the weight.
const WHEELS: f64 = 0.012;
/// What the wind takes at one millimetre per second.
const WIND: f64 = 0.0006 / METRE;
/// How hard chains, brakes and launches work.
const CHAIN: f64 = 3.0 * METRE;
const BRAKE: f64 = 10.0 * METRE;
const PUSH: f64 = 11.0 * METRE;
/// How fast a train leaves the station, and creeps into it.
const LEAVE: f64 = 3.5 * METRE;
const CREEP: f64 = 1.5 * METRE;
/// After so many seconds without moving, it is stuck. The same after so many
/// changes of direction without anything that pushes it.
const STUCK: f64 = 2.0;
const SWINGS: u32 = 5;

/// Why a train could not go on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Lost {
    /// The track ends on this piece.
    End(u32),
    /// It was too slow for what comes after this piece.
    Slow(u32),
    /// Nothing sets it in motion.
    Still,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Coast {
    /// Where it begins again.
    home: u32,
    /// Seconds until it leaves a station. None while it is on its way.
    boards: Option<f64>,
    /// It is on its way out of a station.
    leaves: bool,
    /// Seconds without moving, and how often it turned around.
    still: f64,
    swings: u32,
    /// Whether anything ever pushed it, and whether it hit the end.
    pushed: bool,
    ended: bool,
    /// Why it went back, for whoever wants to tell. Taken from here.
    pub lost: Option<Lost>,
    /// How often it came back to a station by itself, and its highest speed
    /// since the last time, in millimetres per second.
    pub rounds: u32,
    pub fastest: f64,
}

impl Coast {
    /// Out of the station now, if it stands there.
    pub(super) fn leave(&mut self) {
        self.boards = self.boards.map(|_| 0.0);
    }
    /// How many seconds it still stands there.
    pub fn left(&self) -> Option<f64> {
        self.boards.filter(|b| *b < 1e6)
    }
}

/// What acts on a train now.
struct Force<'a> {
    drive: Drive,
    pace: f64,
    station: Option<&'a Solid>,
}

impl Train {
    /// A train for a roller coaster. It begins in the station, if there is one
    /// on the same track, and otherwise on this piece.
    pub fn coaster(rails: &Rails, piece: u32, cars: Vec<Car>) -> Result<Self, String> {
        let mut t = Self::new(rails, piece, cars)?;
        let station = rails.pieces.get(&piece).filter(|p| matches!(p.kind, Kind::Station { .. }));
        t.coast = Some(Coast { home: piece, boards: station.map(|p| p.fields.wait), leaves: false, still: 0.0, swings: 0, pushed: false, ended: false, lost: None, rounds: 0, fastest: 0.0 });
        if station.is_some() && let Some(at) = t.stop(rails) {
            let back = t.front - at;
            // Not over the end of the track behind it.
            if back > 0.0 && (t.front - t.long() >= back || { while t.front - t.long() < back && t.more_behind(rails) {} t.front - t.long() >= back }) {
                t.front -= back;
            }
        }
        Ok(t)
    }

    /// Where its front has to be, to be in the middle of the station that it is
    /// in or that it came to first.
    fn stop(&self, rails: &Rails) -> Option<f64> {
        let mut s = 0.0;
        for l in &self.legs {
            let here = s + l.long > self.front - self.long() + 1e-6 && s < self.front - 1e-6;
            if here && matches!(rails.pieces.get(&l.way.0)?.kind, Kind::Station { .. }) {
                return Some(s + l.long / 2.0 + self.long() / 2.0);
            }
            s += l.long;
        }
        None
    }

    fn force<'a>(&self, rails: &'a Rails) -> Force<'a> {
        let mut out = Force { drive: Drive::None, pace: 0.0, station: None };
        for l in self.under() {
            let Some(p) = rails.pieces.get(&l.way.0) else { continue };
            if matches!(p.kind, Kind::Station { .. }) {
                out.station = Some(p);
            } else if p.fields.drive != Drive::None {
                // The last one is the one under its front.
                (out.drive, out.pace) = (p.fields.drive, p.fields.pace() * METRE);
            }
        }
        out
    }

    /// How steeply it stands, over all of its vehicles: 1 is straight up.
    fn slope(&self, rails: &Rails) -> f64 {
        let mut at = self.front;
        let all = self.cars.iter().map(|c| { let s = self.spot(rails, at - c.long / 2.0); at -= c.long + COUPLING; s.t.z * c.long }).sum::<f64>();
        all / self.cars.iter().map(|c| c.long).sum::<f64>().max(1e-9)
    }

    pub(super) fn roll(&mut self, rails: &Rails, dt: f64) {
        let Some(mut c) = self.coast.take() else { return };
        // Small steps, because it can be fast.
        for _ in 0..2 {
            self.roll_on(rails, &mut c, dt / 2.0);
        }
        self.coast = Some(c);
        let c = self.coast.as_ref().unwrap();
        if c.still > STUCK || c.swings >= SWINGS {
            let under = self.piece();
            let lost = if !c.pushed && self.running { Some(Lost::Still) } else if c.ended { Some(Lost::End(under)) } else { Some(Lost::Slow(under)) };
            self.go_home(rails, lost);
        }
    }

    /// Back to where it began, with a reason.
    fn go_home(&mut self, rails: &Rails, lost: Option<Lost>) {
        let Some(c) = self.coast.take() else { return };
        let new = Self::coaster(rails, c.home, self.cars.clone()).or_else(|_| Self::coaster(rails, self.piece(), self.cars.clone()));
        match new {
            Ok(mut n) => {
                n.running = self.running;
                if let Some(k) = &mut n.coast {
                    (k.lost, k.home) = (lost, c.home);
                    // Without anything that pushes it, it would do this forever.
                    k.boards = k.boards.or(Some(if lost == Some(Lost::Still) { 1e9 } else { rails.wait(c.home) }));
                }
                *self = n;
            }
            Err(_) => self.coast = Some(Coast { still: 0.0, swings: 0, ..c }),
        }
    }

    fn roll_on(&mut self, rails: &Rails, c: &mut Coast, dt: f64) {
        // It stands and waits.
        if let Some(left) = &mut c.boards {
            self.speed = 0.0;
            if self.running {
                *left -= dt;
            }
            if *left > 0.0 {
                return;
            }
            (c.boards, c.leaves, c.fastest) = (None, true, 0.0);
        }
        let mut v = if self.backwards { -self.speed } else { self.speed };
        let was = v;
        let f = self.force(rails);
        v -= GRAVITY * self.slope(rails) * dt;
        let slows = (GRAVITY * WHEELS + WIND * v * v) * dt;
        v -= v.clamp(-slows, slows);

        let to = |v: f64, goal: f64, by: f64| v + (goal - v).clamp(-by * dt, by * dt);
        let mut helped = false;
        match f.drive {
            Drive::None => {}
            Drive::Lift => {
                // The chain never lets it roll back.
                let goal = if self.running { f.pace } else { 0.0 };
                if v < goal {
                    v = to(was.max(0.0), goal, CHAIN);
                }
                helped = true;
            }
            Drive::Brakes => {
                let goal = if self.running { f.pace } else { 0.0 };
                if v.abs() > goal || v >= 0.0 {
                    v = to(was, if v < 0.0 { -goal } else { goal }, BRAKE);
                }
                helped = true;
            }
            Drive::Launch => {
                let on = if was < -CREEP { -1.0 } else { 1.0 };
                if self.running && v * on < f.pace {
                    v = to(was, f.pace * on, PUSH);
                    helped = true;
                }
            }
        }
        match f.station {
            None => c.leaves = false,
            Some(_) if c.leaves => {
                if v < LEAVE {
                    v = to(was.max(0.0), LEAVE, CHAIN);
                }
                helped = true;
            }
            Some(_) => {
                // Slower and slower, up to the middle of the platform.
                let on = if was < 0.0 { -1.0 } else { 1.0 };
                let left = self.stop(rails).map_or(0.0, |s| (s - self.front) * on);
                if left.abs() < 0.6 || left < 0.0 {
                    (self.speed, self.backwards) = (0.0, false);
                    c.rounds += c.pushed as u32;
                    (c.boards, c.still, c.swings) = (f.station.map(|p| p.fields.wait), 0.0, 0);
                    return;
                }
                let most = (2.0 * BRAKE * left).sqrt().min(LEAVE.max((2.0 * BRAKE * left).sqrt()));
                v = to(was, on * most.clamp(CREEP, was.abs().max(LEAVE)), BRAKE * 1.5);
                helped = true;
            }
        }
        if helped {
            (c.pushed, c.swings) = (true, 0);
        } else if was * v < 0.0 {
            c.swings += 1;
        }
        c.fastest = c.fastest.max(v.abs());
        (self.backwards, self.speed) = (v < 0.0, v.abs());
        let by = self.speed * dt;
        let free = self.free(rails, by + 1.0);
        self.front += if self.backwards { -by.min(free) } else { by.min(free) };
        c.ended = false;
        if free <= by {
            (self.speed, c.ended) = (0.0, true);
        }
        let rests = self.speed < 2.0 && (!helped || c.ended) && (self.slope(rails).abs() < WHEELS * 1.5 || c.ended);
        // Stopped by hand on a lift, it may stand there for as long as it likes.
        c.still = if rests { c.still + dt } else { 0.0 };
        self.forget();
    }

    /// How heavy somebody in its middle feels: 1 is as usual, and less than 0
    /// lifts them out of the seat.
    pub fn weight(&self, rails: &Rails) -> f64 {
        const BY: f64 = 6.0;
        let mid = self.front - self.long() / 2.0;
        let (a, m, b) = (self.spot(rails, mid - BY), self.spot(rails, mid), self.spot(rails, mid + BY));
        let bend = (b.t - a.t) / (2.0 * BY) * self.speed * self.speed;
        (bend + glam::DVec3::Z * GRAVITY).dot(m.u) / GRAVITY
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Switches;
    use glam::DVec3;
    use track::{Attach, End, Len, Sides, System, Track};

    const CAR: Car = Car { long: 41.5, base: 18.5 };

    fn track(kinds: &[(Kind, Drive)]) -> Track {
        let mut t = Track::new(System::Model);
        for (k, d) in kinds {
            let on = t.pieces.last().map(|p| Attach { to: End(p.id, 1), mine: 0 });
            let id = t.add(k.clone(), on, DVec3::ZERO, 0.0);
            let own = &mut t.piece_mut(id).unwrap().own;
            own.insert("coaster".into(), "tube".into());
            own.insert("drive".into(), format!("{d:?}").to_lowercase().into());
        }
        t
    }
    fn line(n: f64, rise: f64, drive: Drive) -> (Kind, Drive) {
        (Kind::Straight { length: Len::Units(n), rise }, drive)
    }
    fn station() -> (Kind, Drive) {
        (Kind::Station { length: Len::Units(3.0), sides: Sides::Left, platform: 40.0 }, Drive::None)
    }
    fn curve(n: usize) -> Vec<(Kind, Drive)> {
        vec![(Kind::Curve { left: true, rise: 0.0 }, Drive::None); n]
    }
    fn train(t: &Track) -> (Rails, Train) {
        let rails = Rails::new(&t.solve(), &Switches::new());
        let train = Train::coaster(&rails, 1, vec![CAR; 4]).unwrap();
        (rails, train)
    }
    /// Lets it run, and returns why it was lost, if it was.
    fn run(train: &mut Train, rails: &Rails, seconds: f64) -> Option<Lost> {
        let mut last = train.poses(rails);
        for _ in 0..(seconds * 60.0) as usize {
            train.step(rails, 1.0 / 60.0);
            if let Some(l) = train.coast.as_mut().unwrap().lost.take() {
                return Some(l);
            }
            let now = train.poses(rails);
            for (a, b) in last.iter().zip(&now) {
                assert!(a.at.distance(b.at) < 50.0 * METRE / 60.0 && a.up.dot(b.up) > 0.8, "it jumped");
            }
            last = now;
        }
        None
    }
    /// A circuit with a loop, `high` millimetres high.
    fn circuit(high: f64) -> Track {
        let mut all = vec![station(), line(4.0, high, Drive::Lift), line(3.0, -high, Drive::None), (Kind::Loop { radius: 70.0, shift: 40.0 }, Drive::None)];
        all.extend(curve(4));
        all.extend([line(12.0, 0.0, Drive::None)]);
        let mut t = track(&all);
        let s = t.solve();
        let (a, b) = (s.open[1], s.open[0]);
        let id = t.add(Kind::Link { to: b }, Some(Attach { to: a, mine: 0 }), DVec3::ZERO, 0.0);
        t.piece_mut(id).unwrap().own.insert("coaster".into(), "tube".into());
        t
    }

    #[test]
    fn it_goes_around_a_loop_again_and_again() {
        let t = circuit(260.0);
        assert!(t.solve().open.is_empty());
        let (rails, mut train) = train(&t);
        assert_eq!(run(&mut train, &rails, 5.0), None);
        assert_eq!(train.speed(), 0.0);
        assert_eq!(run(&mut train, &rails, 200.0), None);
        let c = train.coast.as_ref().unwrap();
        assert!(c.rounds >= 3, "{}", c.rounds);
        // As fast as it can be after such a fall, and never faster.
        let fall = (2.0 * GRAVITY * 260.0).sqrt();
        let (rails, mut train) = super::tests::train(&t);
        run(&mut train, &rails, 45.0);
        let c = train.coast.as_ref().unwrap();
        assert!((fall * 0.8..fall).contains(&c.fastest), "{} of {fall}", c.fastest);
    }

    #[test]
    fn too_low_a_lift_is_noticed() {
        let t = circuit(90.0);
        let (rails, mut train) = train(&t);
        // It says where, and tries again from the station.
        assert!(matches!(run(&mut train, &rails, 200.0), Some(Lost::Slow(_))));
        assert!(train.coast.as_ref().unwrap().boards.is_some() && train.piece() == 1);
    }

    #[test]
    fn it_does_not_fall_off_the_end() {
        let (rails, mut train) = train(&track(&[station(), line(4.0, 200.0, Drive::Lift), line(3.0, -200.0, Drive::None), line(1.0, 0.0, Drive::None)]));
        assert_eq!(run(&mut train, &rails, 120.0), Some(Lost::End(4)));
        assert_eq!(run(&mut train, &rails, 1.0), None);
    }

    #[test]
    fn without_a_station_or_a_chain_nothing_moves() {
        let (rails, mut train) = train(&track(&[line(4.0, 0.0, Drive::None)]));
        assert_eq!(run(&mut train, &rails, 10.0), Some(Lost::Still));
        // It says so once.
        assert_eq!(run(&mut train, &rails, 60.0), None);
    }

    #[test]
    fn a_launch_goes_there_and_back() {
        // Up a tower, back through the launch, and up behind the station.
        let mut all = vec![station(), line(4.0, 0.0, Drive::Launch), line(6.0, 600.0, Drive::None)];
        all.insert(0, line(6.0, -600.0, Drive::None));
        let t = track(&all);
        let rails = Rails::new(&t.solve(), &Switches::new());
        let mut train = Train::coaster(&rails, 2, vec![CAR; 4]).unwrap();
        assert_eq!(run(&mut train, &rails, 120.0), None);
        let c = train.coast.as_ref().unwrap();
        assert!(c.rounds >= 2 && c.fastest > 0.0, "{c:?}");
    }

    #[test]
    fn brakes_make_it_slow_but_never_stop_it() {
        let mut all = vec![station(), line(4.0, 200.0, Drive::Lift), line(3.0, -200.0, Drive::None), line(3.0, 0.0, Drive::Brakes), line(8.0, 0.0, Drive::None)];
        all[3].1 = Drive::Brakes;
        let (rails, mut train) = train(&track(&all));
        let mut slow = f64::MAX;
        for _ in 0..60 * 90 {
            train.step(&rails, 1.0 / 60.0);
            if train.under().all(|l| l.way.0 == 4) {
                slow = slow.min(train.speed());
            }
            if train.coast.as_ref().unwrap().lost.is_some() {
                break;
            }
        }
        assert!((5.5 * METRE..6.5 * METRE).contains(&slow), "{}", slow / METRE);
    }

    #[test]
    fn a_stop_on_the_lift_holds_it() {
        let (rails, mut train) = train(&circuit(260.0));
        run(&mut train, &rails, 14.0);
        train.running = false;
        assert_eq!(run(&mut train, &rails, 20.0), None);
        assert_eq!(train.speed(), 0.0);
        train.running = true;
        run(&mut train, &rails, 3.0);
        assert!(train.speed() > 3.0 * METRE);
    }
}
