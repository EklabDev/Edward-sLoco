//! What moves on the track. Lengths are in millimetres of track and times in
//! seconds. Knows nothing about graphics.

pub mod cars;
mod coast;
mod space;

pub use coast::{Coast, Lost};
pub use space::Space;

use glam::DVec3;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap, HashMap, HashSet, VecDeque};
use std::sync::Arc;
use track::{End, INSIDE, Kind, Shed, Solid, Solved, Spot};

/// How the points of junctions are set: which of the ways from an end is taken.
/// Those that are not listed take their first one.
pub type Switches = BTreeMap<End, usize>;

/// One way through one piece: the piece, which of its ways, and which of the
/// tracks that lie side by side in it.
type Key = (u32, usize, usize);

/// Track as trains see it: ways, and what they lead to.
#[derive(Default)]
pub struct Rails {
    pieces: HashMap<u32, Arc<Solid>>,
    joined: HashMap<End, End>,
    switches: Switches,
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
    pub fn new(solved: &Solved, switches: &Switches) -> Self {
        let pieces = solved.pieces.iter().filter(|p| !p.fields.is_road()).map(|p| (p.id, p.clone())).collect();
        let joined = solved.joints.iter().flat_map(|(a, b)| [(*a, *b), (*b, *a)]).collect();
        Self { pieces, joined, switches: switches.clone() }
    }

    /// Other points, on the same track.
    pub fn throw(&mut self, switches: &Switches) {
        self.switches.clone_from(switches);
    }

    fn shed(&self, piece: u32) -> Option<Shed> {
        self.pieces.get(&piece).filter(|p| matches!(p.kind, Kind::Station { .. })).map(|p| p.fields.shed)
    }
    fn wait(&self, piece: u32) -> f64 {
        self.pieces.get(&piece).map_or(0.0, |p| p.fields.wait)
    }
    fn forks(&self, piece: u32) -> bool {
        self.pieces.get(&piece).is_some_and(|p| p.routes.len() > 1)
    }

    fn leg(&self, way: Key, forward: bool) -> Option<Leg> {
        let p = self.pieces.get(&way.0)?;
        let long = p.routes.get(way.1).filter(|_| way.2 < p.lanes)?.length();
        (long > 0.0).then_some(Leg { way, forward, long })
    }

    /// The ways on from an end of a piece.
    fn ways(&self, from: End) -> Vec<Leg> {
        let Some(p) = self.pieces.get(&from.0) else { return vec![] };
        let lane = p.lane(from.1);
        p.from(from.1).into_iter().filter_map(|(i, forward)| self.leg((from.0, i, lane), forward)).collect()
    }

    /// Where a train gets to after a leg, if the track goes on.
    fn next(&self, leg: Leg) -> Option<Leg> {
        let to = match self.after(leg) {
            After::Itself => return Some(leg),
            After::Nothing => return None,
            After::Track(e) => e,
        };
        let ways = self.ways(to);
        let set = self.switches.get(&to).copied().unwrap_or(0);
        ways.get(set % ways.len().max(1)).copied()
    }

    /// Whether one leg can follow another, however the switches are set.
    fn leads(&self, a: Leg, b: Leg) -> bool {
        match self.after(a) {
            After::Itself => a == b,
            After::Nothing => false,
            After::Track(e) => self.ways(e).contains(&b),
        }
    }

    fn after(&self, leg: Leg) -> After {
        let Some(p) = self.pieces.get(&leg.way.0) else { return After::Nothing };
        // A closed path leads to itself.
        let Some(ends) = p.routes[leg.way.1].ends else { return After::Itself };
        let out = ends[leg.forward as usize];
        if out == INSIDE {
            return After::Nothing;
        }
        self.joined.get(&End(p.id, leg.way.2 * p.centers.len() + out)).map_or(After::Nothing, |e| After::Track(*e))
    }

    /// The first part of each way from a point, as long as it belongs to this
    /// point more than to the one at its other end.
    pub fn bars(&self, at: End) -> Vec<Vec<Spot>> {
        let part = |leg: &Leg| {
            let far = (leg.long * 0.45).min(130.0);
            (0..=14).map(|i| self.spot(*leg, far * (0.06 + 0.94 * i as f64 / 14.0))).collect()
        };
        self.ways(at).iter().map(part).collect()
    }

    /// The best way to such a piece, out of a leg: how far, and all legs. To turn
    /// around on the way costs so much more, and so does a train that stands there.
    fn search(&self, from: Leg, goal: &dyn Fn(u32) -> bool, taken: &HashSet<u32>) -> Option<(f64, Vec<Leg>)> {
        type Node = (Key, bool);
        let mut best: HashMap<Node, (u64, Option<Node>)> = HashMap::from([((from.way, from.forward), (0, None))]);
        let mut next = BinaryHeap::from([Reverse((0u64, (from.way, from.forward)))]);
        while let Some(Reverse((far, node))) = next.pop() {
            if best[&node].0 < far {
                continue;
            }
            let leg = self.leg(node.0, node.1)?;
            if goal(node.0.0) && node != (from.way, from.forward) {
                let mut all = vec![leg];
                let mut at = best[&node].1;
                while let Some(n) = at {
                    all.push(self.leg(n.0, n.1)?);
                    at = best[&n].1;
                }
                all.reverse();
                return Some((far as f64, all));
            }
            let on = if let After::Track(e) = self.after(leg) { self.ways(e) } else { vec![] };
            for (l, more) in on.into_iter().map(|l| (l, l.long + if taken.contains(&l.way.0) { 6000.0 } else { 0.0 })).chain([(leg.back(), BACK)]) {
                let (n, d) = ((l.way, l.forward), far + more.max(1.0) as u64);
                if best.get(&n).is_none_or(|b| d < b.0) {
                    best.insert(n, (d, Some(node)));
                    next.push(Reverse((d, n)));
                }
            }
        }
        None
    }

    fn spot(&self, leg: Leg, s: f64) -> Spot {
        let p = &self.pieces[&leg.way.0];
        let r = &p.routes[leg.way.1];
        let mut q = r.spot(if leg.forward { s } else { leg.long - s });
        if p.lanes > 1 {
            // Beside the middle, as far as its two ends are.
            let off = |last: bool| {
                let middle = if last { r.spots[r.spots.len() - 1] } else { r.spots[0] };
                let port = r.ends.and_then(|e| p.ports.get(leg.way.2 * p.centers.len() + e[last as usize]));
                port.map_or(p.fields.lanes_at()[leg.way.2], |q| (q.pos - middle.p).dot(middle.left()))
            };
            let (a, b) = (off(false), off(true));
            q.p = q.at(a + (b - a) * (q.s / leg.long), 0.0);
        }
        if !leg.forward {
            (q.t, q.s) = (-q.t, s);
        }
        q
    }
}

/// The ways that a train can take from a point of a junction, by their sides, in
/// the order of the switch.
pub fn sides(piece: &Solid, port: usize) -> Vec<String> {
    let ways: Vec<(DVec3, DVec3)> = piece.from(port).into_iter().filter_map(|(i, forward)| {
        let r = &piece.routes[i];
        let (a, b) = (r.spots.first()?, r.spots.last()?);
        Some(if forward { (a.t, b.p - a.p) } else { (-b.t, a.p - b.p) })
    }).collect();
    let side = |(t, v): &(DVec3, DVec3)| {
        let turn = (t.x * v.y - t.y * v.x).atan2(t.x * v.x + t.y * v.y).to_degrees();
        if turn > 2.0 { "Left" } else if turn < -2.0 { "Right" } else { "Straight" }
    };
    let all: Vec<&str> = ways.iter().map(side).collect();
    let count = |s: &str, n: usize| all[..n].iter().filter(|a| **a == s).count();
    all.iter().enumerate().map(|(i, s)| if count(s, all.len()) > 1 { format!("{s} {}", count(s, i) + 1) } else { s.to_string() }).collect()
}

enum After {
    /// Around and around.
    Itself,
    Nothing,
    /// In at this end.
    Track(End),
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
/// What it costs to turn around on the way somewhere, in millimetres of track.
const BACK: f64 = 1500.0;
/// How often it turns around on the way before it gives up.
const TRIES: u32 = 12;
/// How far from a level crossing a train is out of the way of cars.
const CLEAR: f64 = 100.0;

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
    /// Seconds until it leaves the station where it stands.
    boards: f64,
    /// The station that it is done with. It counts again when the train was away.
    done: Option<u32>,
    /// The storage that it came to just now, for whoever wants to tell. Taken
    /// from here.
    pub stored: Option<u32>,
    /// Where it was sent to, and pieces that are no good for that.
    goal: Option<Shed>,
    avoid: HashSet<u32>,
    /// The same for the factory that it was sent to, and for not getting there.
    pub home: Option<u32>,
    pub gave_up: Option<Shed>,
    /// It slows down to turn around, and how often it did so on its way.
    turning: bool,
    tries: u32,
    /// How far it may go because of other trains, which one is in its way, how
    /// long it has been standing for that, and how long it now just goes on.
    room: f64,
    blocked: Option<u32>,
    stuck: f64,
    aside: f64,
    /// Seconds until it looks for its way again.
    rests: f64,
    /// How far it may go because of cars on a level crossing.
    held: f64,
    /// As fast as it would like to go.
    pub cruise: f64,
    /// How quickly it gets faster and slower.
    pub pull: f64,
    pub running: bool,
    /// Rolls by itself, as on a roller coaster.
    pub coast: Option<Coast>,
}

impl Train {
    /// Puts a train on a piece, reaching back over the pieces before it.
    pub fn new(rails: &Rails, piece: u32, cars: Vec<Car>) -> Result<Self, String> {
        let leg = rails.leg((piece, 0, 0), true).ok_or("There is no track there.")?;
        let mut t = Self { cars, legs: [leg].into(), front: leg.long, backwards: false, speed: 0.0, waits: 0.0, boards: 0.0, done: None, stored: None, goal: None, avoid: HashSet::new(), home: None, gave_up: None, turning: false, tries: 0, room: f64::INFINITY, blocked: None, stuck: 0.0, aside: 0.0, rests: 0.0, held: f64::INFINITY, cruise: 140.0, pull: 25.0, running: true, coast: None };
        t.settle(rails)?;
        // It leaves the station that it begins in.
        let done = t.under().map(|l| l.way.0).find(|p| t.stops(rails, *p));
        t.done = done;
        // In a storage, it stays until it is sent out.
        t.running = done.is_none_or(|p| rails.shed(p) != Some(Shed::Storage));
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
        if self.coast.is_some() {
            return self.roll(rails, dt);
        }
        if self.waits > 0.0 {
            self.waits -= dt;
            if self.waits <= 0.0 {
                self.turn();
            }
            return;
        }
        if self.boards > 0.0 {
            self.boards -= dt;
            return;
        }
        self.aside -= dt;
        if self.turning && self.running && self.speed < 1.0 {
            self.turn();
        }
        let want = if self.running && !self.turning { self.cruise } else { 0.0 };
        self.speed += (want - self.speed).clamp(-self.pull * dt * 1.5, self.pull * dt);
        // Slow enough to stop where the track does.
        let brake = self.pull * 1.5;
        let free = self.free(rails, self.speed * self.speed / (2.0 * brake) + self.speed * dt + 1.0);
        if self.done.is_some_and(|d| !self.under().any(|l| l.way.0 == d)) {
            self.done = None;
        }
        let stop = self.halt(rails).map(|(id, far)| (id, far.min(free)));
        let may = free.min(self.held).min(self.room).min(stop.map_or(f64::INFINITY, |s| s.1));
        self.speed = self.speed.min((2.0 * brake * may).sqrt());
        let by = (self.speed * dt).min(may);
        self.front += if self.backwards { -by } else { by };
        if let Some((id, _)) = stop.filter(|s| self.running && s.1 < 0.5) {
            (self.speed, self.done, self.goal, self.turning) = (0.0, Some(id), None, false);
            match rails.shed(id) {
                Some(Shed::Storage) => (self.running, self.stored) = (false, Some(id)),
                Some(Shed::Factory) => (self.running, self.home) = (false, Some(id)),
                _ => self.boards = rails.wait(id),
            }
        } else if self.running && free < 0.5 {
            (self.speed, self.waits) = (0.0, TURN);
        }
        self.forget();
    }

    /// The next station on the track that is known, and how far it is until the
    /// middle of the train is in the middle of it.
    fn halt(&self, rails: &Rails) -> Option<(u32, f64)> {
        let mut s = 0.0;
        let mut best: Option<(u32, f64)> = None;
        for l in &self.legs {
            let far = (s + l.long / 2.0 - (self.front - self.long() / 2.0)) * if self.backwards { -1.0 } else { 1.0 };
            s += l.long;
            if far > -1.0 && (self.goal.is_some() || self.done != Some(l.way.0)) && self.stops(rails, l.way.0) && best.is_none_or(|b| far < b.1) {
                best = Some((l.way.0, far.max(0.0)));
            }
        }
        best
    }
    /// It stands in a station and people get in.
    pub fn boards(&self) -> bool {
        self.boards > 0.0
    }
    /// How many seconds it still stands there.
    pub fn left(&self) -> f64 {
        self.boards.max(0.0)
    }
    /// Out of a station or a storage, now.
    pub fn leave(&mut self) {
        (self.boards, self.running) = (0.0, true);
        if let Some(c) = &mut self.coast {
            c.leave();
        }
    }

    /// Whether it stops on this piece: in every station and storage, or only
    /// where it was sent to.
    fn stops(&self, rails: &Rails, piece: u32) -> bool {
        match (self.goal, rails.shed(piece)) {
            (_, None) => false,
            (Some(g), Some(s)) => g == s && !self.avoid.contains(&piece),
            (None, Some(s)) => s != Shed::Factory,
        }
    }

    fn turn(&mut self) {
        (self.backwards, self.turning, self.stuck) = (!self.backwards, false, 0.0);
        self.tries += self.goal.is_some() as u32;
    }

    /// Whether it is time to look for the way.
    fn thinks(&mut self, dt: f64) -> bool {
        self.rests -= dt;
        let now = self.goal.is_some() && self.rests <= 0.0;
        if now {
            self.rests = 0.2;
        }
        now
    }

    pub fn goal(&self) -> Option<Shed> {
        self.goal
    }
    /// Sends it to a factory or a storage, or nowhere special anymore.
    pub fn send(&mut self, goal: Option<Shed>) {
        (self.goal, self.tries, self.turning, self.aside, self.rests) = (goal, 0, false, 0.0, 0.0);
        if goal.is_some() {
            self.leave();
        }
    }

    /// Finds the way to where it was sent. Returns how points in front of it have
    /// to be set for that. Places in `taken` are no goal, because somebody is there.
    pub fn plan(&mut self, rails: &Rails, taken: &HashSet<u32>) -> Vec<(End, usize)> {
        let Some(goal) = self.goal.filter(|_| self.aside <= 0.0 && self.waits <= 0.0) else { return vec![] };
        self.avoid.clone_from(taken);
        let fits = |id: u32| rails.shed(id) == Some(goal) && !taken.contains(&id);
        // Its middle may still get to one that it is in, one way or the other.
        let mut s = 0.0;
        let mut near = [f64::INFINITY; 2];
        for l in &self.legs {
            let far = (s + l.long / 2.0 - (self.front - self.long() / 2.0)) * if self.backwards { -1.0 } else { 1.0 };
            if s < self.front && s + l.long > self.front - self.long() && fits(l.way.0) {
                let k = (far <= -1.0) as usize;
                near[k] = near[k].min(far.abs());
            }
            s += l.long;
        }
        let ends = { let mut u = self.under(); let a = *u.next().unwrap(); (a, *u.last().unwrap_or(&a)) };
        let (first, last) = if self.backwards { (ends.0.back(), ends.1) } else { (ends.1, ends.0.back()) };
        let (on, back) = (rails.search(first, &fits, taken), rails.search(last, &fits, taken));
        let far = |near: f64, way: &Option<(f64, Vec<Leg>)>| near.min(way.as_ref().map_or(f64::INFINITY, |w| w.0));
        let (a, b) = (far(near[0], &on), far(near[1], &back) + BACK);
        if a.min(b) == f64::INFINITY || self.tries > TRIES {
            (self.gave_up, self.goal, self.turning) = (Some(goal), None, false);
            return vec![];
        }
        self.turning = b + 50.0 < a;
        let mut out = vec![];
        // The points in front of it, as far as the way does not turn around.
        let mut s = -if self.backwards { self.front - self.long() } else { self.total() - self.front }.min(first.long);
        for w in on.filter(|_| !self.turning && near[0] == f64::INFINITY).iter().flat_map(|o| o.1.windows(2)) {
            s += w[0].long;
            let After::Track(e) = rails.after(w[0]) else { break };
            let ways = rails.ways(e);
            let Some(k) = ways.iter().position(|l| *l == w[1]) else { break };
            if s > 700.0 + self.speed * self.speed / self.pull {
                break;
            }
            if ways.len() > 1 {
                out.push((e, k));
            }
        }
        out
    }

    /// The points that it stands on, and how they are because of that. Whichever
    /// side it comes from, they go along with it.
    pub fn pushes(&self, rails: &Rails) -> Vec<(End, usize)> {
        let mut out = vec![];
        for l in self.under().filter(|l| rails.forks(l.way.0)) {
            let p = &rails.pieces[&l.way.0];
            let Some(ends) = p.routes[l.way.1].ends else { continue };
            for (end, forward) in ends.into_iter().zip([true, false]).filter(|e| e.0 != INSIDE) {
                let at = End(p.id, l.way.2 * p.centers.len() + end);
                let ways = rails.ways(at);
                if let Some(k) = ways.iter().position(|w| (w.way, w.forward) == (l.way, forward)).filter(|_| ways.len() > 1) {
                    out.push((at, k));
                }
            }
        }
        out
    }

    /// All pieces under it.
    pub fn pieces(&self) -> Vec<u32> {
        self.under().map(|l| l.way.0).collect()
    }

    /// Forgets the track that is far away.
    fn forget(&mut self) {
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
        let whole = under.iter().all(same) && under.windows(2).all(|w| rails.leads(w[0], w[1]));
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

    /// How far it is to each of these places, ahead and behind, and to the end
    /// of the track ahead. Nothing further away than `far` is found.
    fn away(&self, rails: &Rails, far: f64, places: &[(u32, usize, f64)]) -> (Vec<[f64; 2]>, f64) {
        let mut legs = self.legs.clone();
        let (mut low, mut high) = (self.front - self.long(), self.front);
        let mut total: f64 = legs.iter().map(|l| l.long).sum();
        while low < far && legs.len() < 400 && let Some(l) = rails.next(legs[0].back()) {
            legs.push_front(l.back());
            (low, high, total) = (low + l.long, high + l.long, total + l.long);
        }
        while total - high < far && legs.len() < 400 && let Some(l) = rails.next(legs[legs.len() - 1]) {
            legs.push_back(l);
            total += l.long;
        }
        let mut out = vec![[f64::INFINITY; 2]; places.len()];
        let mut s = 0.0;
        for l in &legs {
            for (k, p) in places.iter().enumerate().filter(|p| (p.1.0, p.1.1) == (l.way.0, l.way.1)) {
                let at = s + if l.forward { p.2 } else { l.long - p.2 };
                let (up, down) = if at > high { (at - high, f64::INFINITY) } else if at < low { (f64::INFINITY, low - at) } else { (0.0, 0.0) };
                let (up, down) = if self.backwards { (down, up) } else { (up, down) };
                out[k] = [out[k][0].min(up), out[k][1].min(down)];
            }
            s += l.long;
        }
        let end = if self.backwards { low } else { total - high };
        (out, if end < far { end } else { f64::INFINITY })
    }

    /// In how many seconds it can be at each of these places, at the earliest.
    pub fn arrives(&self, rails: &Rails, places: &[(u32, usize, f64)]) -> Vec<f64> {
        // Roads go over or under roller coasters.
        if self.coast.is_some() {
            return vec![f64::INFINITY; places.len()];
        }
        const SOON: f64 = 40.0;
        let fast = self.cruise.max(self.speed).max(1.0);
        // One that waits for another train does not come before that is gone.
        let goes = (self.running && self.stuck < 1.0) || self.speed > 0.0;
        let (away, end) = self.away(rails, if goes { fast * SOON + CLEAR } else { CLEAR }, places);
        let time = |d: f64| if d <= CLEAR { 0.0 } else if goes { (d - CLEAR) / fast } else { f64::INFINITY };
        away.into_iter()
            .map(|[ahead, behind]| {
                // It may come back from the end of the track.
                let back = if behind <= CLEAR { 0.0 } else if self.waits > 0.0 { self.waits + time(behind) } else { end / fast + TURN + time(behind) };
                time(ahead).min(back)
            })
            .collect()
    }

    /// Makes it stop before the first of these places, as long as it is told so.
    pub fn hold(&mut self, rails: &Rails, places: &[(u32, usize, f64)]) {
        self.held = if places.is_empty() { f64::INFINITY } else {
            let far = self.speed * self.speed / self.pull + 2.0 * CLEAR + 50.0;
            self.away(rails, far, places).0.iter().map(|d| (d[0] - CLEAR).max(0.0)).fold(f64::INFINITY, f64::min)
        };
    }

    /// The piece under its middle.
    pub fn piece(&self) -> u32 {
        let under: Vec<&Leg> = self.under().collect();
        under.get(under.len() / 2).map_or(self.legs[0].way.0, |l| l.way.0)
    }

    /// The next junction in the way it runs, where it has a choice.
    pub fn junction(&self, rails: &Rails) -> Option<End> {
        let mut leg = if self.backwards { self.under().next()?.back() } else { *self.under().last()? };
        for _ in 0..60 {
            if let After::Track(e) = rails.after(leg) && rails.ways(e).len() > 1 {
                return Some(e);
            }
            leg = rails.next(leg)?;
        }
        None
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
    use std::collections::BTreeSet;
    use track::{Attach, Fork, Kind, Len, Point, System, Track};

    const CAR: Car = Car { long: 74.0, base: 33.0 };

    fn chain(kinds: impl IntoIterator<Item = Kind>) -> Track {
        let mut t = Track::new(System::Model);
        for k in kinds {
            let on = t.pieces.last().map(|p| Attach { to: End(p.id, 1), mine: 0 });
            t.add(k, on, DVec3::ZERO, 0.0);
        }
        t
    }
    fn lay(t: &Track) -> Rails {
        Rails::new(&t.solve(), &Switches::new())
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
        let rails = lay(&t);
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
        let rails = lay(&t);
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
        let rails = lay(&chain([Kind::Path { points, closed: true }]));
        let mut train = Train::new(&rails, 1, vec![CAR; 3]).unwrap();
        assert!(run(&mut train, &rails, 60.0) > 6000.0);
    }

    #[test]
    fn it_stops_at_stations_and_stays_in_storage() {
        let hall = || Kind::Station { length: Len::Units(2.0), sides: track::Sides::Both, platform: 40.0 };
        let mut t = chain([straight(4.0), hall(), straight(4.0), hall(), straight(4.0), hall(), straight(4.0)]);
        let ids: Vec<u32> = t.pieces.iter().map(|p| p.id).collect();
        for (k, shed) in [(1, "factory"), (5, "storage")] {
            t.piece_mut(ids[k]).unwrap().own.insert("shed".into(), shed.into());
        }
        let rails = lay(&t);
        let mut train = Train::new(&rails, ids[1], vec![Car { long: 60.0, base: 40.0 }; 2]).unwrap();
        // Out of the factory without a stop, and into the middle of the station.
        let mut at = 0.0;
        while !train.boards() && at < 60.0 {
            train.step(&rails, 0.02);
            at += 0.02;
        }
        assert_eq!((train.piece(), train.speed()), (ids[3], 0.0));
        let poses = train.poses(&rails);
        let middle = (poses[0].at.x + poses[1].at.x) / 2.0;
        let spot = rails.pieces[&ids[3]].routes[0].spot(160.0).p.x;
        assert!((middle - spot).abs() < 2.0, "{middle} {spot}");
        // It goes on by itself, and stays in the storage until it is sent out.
        for _ in 0..3000 {
            train.step(&rails, 0.02);
        }
        assert_eq!((train.piece(), train.running, train.stored), (ids[5], false, Some(ids[5])));
        train.running = true;
        for _ in 0..200 {
            train.step(&rails, 0.02);
        }
        assert!(train.speed() > 50.0 && train.piece() != ids[3]);
        // On the way back it stops at each of them again.
        let mut stops = vec![];
        for _ in 0..6000 {
            train.step(&rails, 0.02);
            if train.boards() || !train.running {
                if stops.last() != Some(&train.piece()) {
                    stops.push(train.piece());
                }
                train.running = true;
            }
        }
        assert_eq!(stops[..2], [ids[5], ids[3]], "{stops:?}");
    }

    #[test]
    fn switches_choose_the_way() {
        let mut t = chain([straight(4.0), Kind::Junction { fork: Fork::Left, length: Len::Units(1.0) }, straight(4.0)]);
        t.add(straight(4.0), Some(Attach { to: End(2, 2), mine: 0 }), DVec3::ZERO, 0.0);
        let solved = t.solve();
        assert_eq!((solved.pieces[0].points(), solved.pieces[1].points()), (vec![], vec![0]));
        for (set, goal) in [(0, 3), (1, 4)] {
            let rails = Rails::new(&solved, &Switches::from([(End(2, 0), set)]));
            assert_eq!(rails.bars(End(2, 0)).len(), 2);
            let mut train = Train::new(&rails, 1, vec![CAR; 2]).unwrap();
            assert_eq!(train.junction(&rails).map(|e| e.0), Some(2));
            run(&mut train, &rails, 7.0);
            assert_eq!(train.piece(), goal);
            // Thrown under the train, or behind it, a switch does not lose it.
            train.stay(&Rails::new(&solved, &Switches::from([(End(2, 0), 1 - set)]))).unwrap();
        }
    }

    /// All of them for some seconds, with a look at every step.
    fn play(rails: &mut Rails, trains: &mut [Train], switches: &mut Switches, auto: &BTreeSet<End>, seconds: f64, mut see: impl FnMut(&[Train], &Switches)) {
        let mut space = Space::default();
        for _ in 0..(seconds / 0.02) as usize {
            let mut all: Vec<(u32, &mut Train)> = trains.iter_mut().enumerate().map(|(i, t)| (i as u32 + 1, t)).collect();
            space.step(rails, &mut all, switches, auto, 0.02);
            // Never into each other.
            for (i, a) in trains.iter().enumerate() {
                for b in &trains[..i] {
                    let near = a.poses(rails).iter().flat_map(|p| b.poses(rails).into_iter().map(|q| p.at.distance(q.at))).fold(f64::MAX, f64::min);
                    assert!(near > CAR.long, "two trains are {near} apart");
                }
            }
            see(trains, switches);
        }
    }

    fn hall(shed: &str) -> (Kind, Option<&str>) {
        (Kind::Station { length: Len::Units(2.0), sides: track::Sides::Both, platform: 15.0 }, Some(shed))
    }

    /// A line with a branch: a factory, a junction, a station straight on, and a
    /// storage at the end of the branch.
    fn yard() -> Track {
        let mut t = Track::new(System::Model);
        let mut put = |(kind, shed): (Kind, Option<&str>), on: Option<(u32, usize)>| {
            let id = t.add(kind, on.map(|(p, e)| Attach { to: End(p, e), mine: 0 }), DVec3::ZERO, 0.0);
            if let Some(s) = shed { t.piece_mut(id).unwrap().own.insert("shed".into(), s.into()); }
            id
        };
        let line = |u: f64| (straight(u), None);
        let mut at = put(line(4.0), None);
        at = put(hall("factory"), Some((at, 1)));
        at = put(line(4.0), Some((at, 1)));
        let fork = put((Kind::Junction { fork: Fork::Left, length: Len::Units(1.0) }, None), Some((at, 1)));
        at = put(line(3.0), Some((fork, 1)));
        at = put(hall("none"), Some((at, 1)));
        put(line(4.0), Some((at, 1)));
        at = put(line(3.0), Some((fork, 2)));
        at = put(hall("storage"), Some((at, 1)));
        put(line(2.0), Some((at, 1)));
        t
    }

    #[test]
    fn a_train_that_comes_the_other_way_sets_the_point() {
        let t = yard();
        let fork = End(4, 0);
        for auto in [false, true] {
            let mut rails = lay(&t);
            let mut switches = Switches::new();
            let all = if auto { BTreeSet::from([fork]) } else { BTreeSet::new() };
            // Out of the branch, though the point is set straight on.
            let mut train = Train::new(&rails, 8, vec![CAR; 2]).unwrap();
            train.backwards = true;
            let mut seen = vec![0];
            play(&mut rails, std::slice::from_mut(&mut train), &mut switches, &all, 14.0, |_, s| {
                let now = s.get(&fork).copied().unwrap_or(0);
                if seen.last() != Some(&now) { seen.push(now); }
            });
            // It stays like that, or goes on to the next way behind the train.
            assert_eq!(seen, if auto { vec![0, 1, 0] } else { vec![0, 1] });
            assert!(train.piece() < 4);
        }
    }

    #[test]
    fn an_automatic_point_sends_trains_everywhere() {
        let mut t = yard();
        t.pieces.iter_mut().for_each(|p| _ = p.own.remove("shed"));
        for (auto, both) in [(false, false), (true, true)] {
            let mut rails = lay(&t);
            let all = if auto { BTreeSet::from([End(4, 0)]) } else { BTreeSet::new() };
            let mut train = Train::new(&rails, 1, vec![CAR; 2]).unwrap();
            let mut seen = HashSet::new();
            play(&mut rails, std::slice::from_mut(&mut train), &mut Switches::new(), &all, 150.0, |t, _| _ = seen.insert(t[0].piece()));
            assert!(seen.contains(&6) && seen.contains(&9) == both, "{seen:?}");
        }
    }

    #[test]
    fn it_finds_the_way_home() {
        let t = yard();
        let mut rails = lay(&t);
        let mut switches = Switches::new();
        // From each piece to the factory and to the storage, wherever points are.
        for from in t.pieces.iter().map(|p| p.id).filter(|id| *id != 4) {
            for (goal, at) in [(Shed::Factory, 2), (Shed::Storage, 9)] {
                let Ok(mut train) = Train::new(&rails, from, vec![CAR; 2]) else { continue };
                train.send(Some(goal));
                let mut gets = None;
                play(&mut rails, std::slice::from_mut(&mut train), &mut switches, &BTreeSet::new(), 60.0, |t, _| gets = gets.or(t[0].home).or(t[0].stored));
                assert_eq!((gets, train.piece(), train.running), (Some(at), at, false), "from {from} to {goal:?}");
            }
        }
        // Without one, it says so and goes on.
        let mut rails = lay(&circle());
        let mut train = Train::new(&rails, 1, vec![CAR; 2]).unwrap();
        train.send(Some(Shed::Factory));
        play(&mut rails, std::slice::from_mut(&mut train), &mut switches, &BTreeSet::new(), 5.0, |_, _| {});
        assert!(train.gave_up == Some(Shed::Factory) && train.goal().is_none() && train.speed() > 50.0);
    }

    #[test]
    fn trains_keep_out_of_each_others_way() {
        // Three around a circle, one of them slow.
        let mut rails = lay(&circle());
        let mut all: Vec<Train> = [1, 5, 9].map(|p| Train::new(&rails, p, vec![CAR; 2]).unwrap()).into();
        all[1].cruise = 60.0;
        play(&mut rails, &mut all, &mut Switches::new(), &BTreeSet::new(), 120.0, |_, _| {});
        assert!(all.iter().all(|t| t.speed() > 20.0));
        // Head on, on a line with a junction, with a storage where one rests.
        let t = yard();
        for auto in [BTreeSet::new(), BTreeSet::from([End(4, 0)])] {
            let mut rails = lay(&t);
            let mut all: Vec<Train> = [1, 7].map(|p| Train::new(&rails, p, vec![CAR; 2]).unwrap()).into();
            all[1].backwards = true;
            let mut far = [0.0; 2];
            play(&mut rails, &mut all, &mut Switches::new(), &auto, 400.0, |t, _| {
                for (f, t) in far.iter_mut().zip(t) { *f += t.speed() * 0.02; }
            });
            assert!(far.iter().sum::<f64>() > 9000.0, "{far:?}");
        }
    }

    #[test]
    fn it_keeps_to_its_track_where_there_are_two() {
        let mut t = circle();
        t.pieces.iter_mut().for_each(|p| _ = p.own.insert("lanes".into(), 2.into()));
        let rails = lay(&t);
        let mut train = Train::new(&rails, 1, vec![CAR; 3]).unwrap();
        run(&mut train, &rails, 30.0);
        // The left one, which is on the inside.
        for p in train.poses(&rails) {
            let r = p.at.distance(DVec3::Y * 360.0);
            assert!((332.0..=335.5).contains(&r), "{r}");
        }
    }

    #[test]
    fn it_needs_room() {
        let rails = lay(&chain([straight(1.0)]));
        assert!(Train::new(&rails, 1, vec![CAR; 2]).is_ok());
        assert!(Train::new(&rails, 1, vec![CAR; 3]).is_err());
        assert!(Train::new(&rails, 7, vec![CAR]).is_err());
        let rails = lay(&circle());
        assert!(Train::new(&rails, 1, vec![CAR; 40]).is_err());
    }

    #[test]
    fn it_stays_when_the_track_changes_elsewhere() {
        let mut t = circle();
        let rails = lay(&t);
        let mut train = Train::new(&rails, 4, vec![CAR; 2]).unwrap();
        run(&mut train, &rails, 3.0);
        let before = train.poses(&rails);
        let under: Vec<u32> = train.under().map(|l| l.way.0).collect();
        let far = (1..=12).find(|i| !under.contains(i)).unwrap();
        t.remove(&[far]);
        let rails = lay(&t);
        train.stay(&rails).unwrap();
        assert!(before.iter().zip(train.poses(&rails)).all(|(a, b)| a.at.distance(b.at) < 1e-6));
        // It now finds an end on both sides.
        run(&mut train, &rails, 60.0);
        let under: Vec<u32> = train.under().map(|l| l.way.0).collect();
        t.remove(&under);
        assert!(train.stay(&lay(&t)).is_err());
    }
}
