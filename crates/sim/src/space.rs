//! Room between trains on the same track. Each keeps its distance from the one
//! before it, and a junction is only for one at a time: whoever is near enough
//! first has it until it is through. Two that meet head on both go back.

use crate::{Key, Leg, Rails, Switches, Train};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use track::End;

/// Between two trains.
const GAP: f64 = 40.0;
/// After so many seconds, a train goes back: from one that waits for it too,
/// from one that rests, and from anything else that does not move.
const MEETS: f64 = 2.5;
const RESTS: f64 = 6.0;
const STANDS: f64 = 20.0;
/// How long it then goes on before it looks for its own way again.
const ASIDE: f64 = 9.0;

/// A place on a piece: the piece and which of its tracks.
type Spot = (u32, usize);

/// Where all trains are.
#[derive(Default)]
pub struct Space {
    on: HashMap<Spot, Vec<(u32, f64, f64)>>,
    /// Who has a junction, and who still wants it in this step.
    claims: HashMap<u32, u32>,
    fresh: HashSet<u32>,
    /// What each does: whom it waits for, whether it rests, and whether it will
    /// go on by itself.
    does: HashMap<u32, (Option<u32>, bool, bool)>,
    /// The points that trains stand on, and which train it is.
    over: BTreeMap<End, u32>,
}

/// The part of a leg that is covered, along its piece.
fn part(t: &Train) -> impl Iterator<Item = (&Leg, f64, f64)> {
    let (from, to) = (t.front - t.long(), t.front);
    let mut s = 0.0;
    t.legs.iter().filter_map(move |l| {
        let (a, b) = ((from - s).max(0.0), (to - s).min(l.long));
        s += l.long;
        (b > a + 1e-6).then_some(if l.forward { (l, a, b) } else { (l, l.long - b, l.long - a) })
    })
}

impl Space {
    /// Looks where trains are now. For each step.
    pub fn look<'a>(&mut self, trains: impl Iterator<Item = (u32, &'a Train)>) {
        self.on.clear();
        self.does.clear();
        for (id, t) in trains {
            for (l, a, b) in part(t) {
                self.on.entry((l.way.0, l.way.2)).or_default().push((id, a, b));
            }
            self.does.insert(id, (t.blocked, !t.running, t.boards > 0.0 || t.waits > 0.0 || t.speed > 1.0));
        }
        let fresh = std::mem::take(&mut self.fresh);
        self.claims.retain(|p, id| fresh.contains(p) && self.does.contains_key(id));
    }

    fn others<'a>(&'a self, rails: &Rails, way: Key, id: u32) -> impl Iterator<Item = (u32, f64, f64)> + 'a {
        // Ways through a junction cross each other, whichever track they are.
        let lanes = if rails.forks(way.0) { 0..rails.pieces[&way.0].lanes } else { way.2..way.2 + 1 };
        lanes.filter_map(move |l| self.on.get(&(way.0, l))).flatten().filter(move |o| o.0 != id).copied()
    }

    /// Whether a train would touch no other one where it is.
    pub fn is_free(&self, rails: &Rails, t: &Train, id: u32) -> bool {
        part(t).all(|(l, a, b)| self.others(rails, l.way, id).all(|o| !rails.forks(l.way.0) && (o.2 + GAP < a || o.1 > b + GAP)))
    }
    /// Pieces that others rest on.
    fn taken(&self, id: u32) -> HashSet<u32> {
        self.on.iter().filter(|o| o.1.iter().any(|t| t.0 != id && self.does.get(&t.0).is_some_and(|d| d.1))).map(|o| o.0.0).collect()
    }
    /// Whether a train stands on a point, so that nobody can set it now.
    pub fn is_held(&self, at: End) -> bool {
        self.over.contains_key(&at)
    }

    /// One step of all trains together, and of the points: a train sets those that
    /// it stands on, and one that finds its way those in front of it. Those that
    /// are automatic go to their next way when a train is through. True if any
    /// point is set in another way now.
    pub fn step(&mut self, rails: &mut Rails, trains: &mut [(u32, &mut Train)], switches: &mut Switches, auto: &BTreeSet<End>, dt: f64) -> bool {
        let mut changed = false;
        let mut set = |rails: &Rails, at: End, to: Option<usize>| {
            let n = rails.ways(at).len().max(1);
            let was = switches.get(&at).copied().unwrap_or(0) % n;
            let way = to.unwrap_or(was + 1) % n;
            if way != was {
                if way == 0 { switches.remove(&at) } else { switches.insert(at, way) };
                changed = true;
            }
        };
        self.look(trains.iter().map(|t| (t.0, &*t.1)));
        for (id, t) in trains.iter_mut() {
            if t.coast.is_none() {
                if t.thinks(dt) {
                    let taken = self.taken(*id);
                    for (at, way) in t.plan(rails, &taken) {
                        // Not in front of somebody else who has the junction.
                        if !self.over.contains_key(&at) && self.claims.get(&at.0).is_none_or(|c| c == id) {
                            set(rails, at, Some(way));
                        }
                    }
                }
                t.mind(rails, self, *id, dt);
            }
            t.step(rails, dt);
        }
        let mut over = BTreeMap::new();
        for (id, t) in trains.iter() {
            for (at, way) in t.pushes(rails) {
                over.insert(at, *id);
                set(rails, at, Some(way));
            }
        }
        for at in self.over.keys().filter(|at| !over.contains_key(at) && auto.contains(at)) {
            set(rails, *at, None);
        }
        self.over = over;
        if changed {
            rails.throw(switches);
            for (_, t) in trains.iter_mut() {
                // The same track, so it is still there.
                _ = t.stay(rails);
            }
        }
        changed
    }
}

impl Train {
    /// Looks for other trains ahead, and goes back if one stays in the way.
    pub fn mind(&mut self, rails: &Rails, space: &mut Space, id: u32, dt: f64) {
        (self.room, self.blocked) = (f64::INFINITY, None);
        let limit = self.speed * self.speed / (2.0 * self.pull * 1.5) + self.speed * 0.1 + 160.0;
        self.free(rails, limit);
        // The legs from its first wheel on, with how far each is.
        let mut ahead: Vec<(Leg, f64)> = vec![];
        let mut s = 0.0;
        for l in &self.legs {
            if self.backwards {
                let tail = self.front - self.long();
                if s < tail - 1e-6 { ahead.push((l.back(), tail - s - l.long)); }
            } else if s + l.long > self.front + 1e-6 {
                ahead.push((*l, s - self.front));
            }
            s += l.long;
        }
        if self.backwards {
            ahead.reverse();
        }
        let goes = self.speed > 0.0 || self.running && self.boards <= 0.0 && self.waits <= 0.0;
        for (l, start) in ahead.into_iter().take_while(|a| a.1 < limit) {
            let piece = l.way.0;
            if rails.forks(piece) {
                let other = space.others(rails, l.way, id).map(|o| o.0).next().or(space.claims.get(&piece).copied().filter(|c| *c != id));
                if let Some(o) = other.filter(|_| start > -1.0) {
                    (self.room, self.blocked) = ((start - GAP).max(0.0), Some(o));
                    break;
                }
                if goes {
                    space.claims.insert(piece, id);
                    space.fresh.insert(piece);
                }
                continue;
            }
            let near = |(o, a, b): (u32, f64, f64)| (start + if l.forward { a } else { l.long - b }, o);
            if let Some((far, o)) = space.others(rails, l.way, id).map(near).filter(|n| n.0 > -1.0).min_by(|a, b| a.0.total_cmp(&b.0)) {
                (self.room, self.blocked) = ((far - GAP).max(0.0), Some(o));
                break;
            }
        }
        // What it is in already stays its own.
        for (l, ..) in part(self).filter(|p| rails.forks(p.0.way.0)) {
            space.claims.insert(l.way.0, id);
            space.fresh.insert(l.way.0);
        }
        if !goes || self.room > 1.0 || self.speed > 1.0 {
            self.stuck = 0.0;
            return;
        }
        self.stuck += dt;
        let patience = match self.blocked.and_then(|b| space.does.get(&b)) {
            Some((Some(by), ..)) if *by == id => MEETS,
            Some((_, true, _)) => RESTS,
            Some((_, _, true)) => f64::INFINITY,
            _ => STANDS,
        };
        if self.stuck > patience {
            self.turn();
            // Not straight back into the same one.
            self.aside = ASIDE;
        }
    }
}
