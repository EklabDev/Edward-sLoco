//! Cars that drive around by themselves, on the right.
//!
//! What keeps them from getting stuck: a car may only stop where it is in
//! nobody's way. Junctions and level crossings are not such places, so before
//! one, a car asks for its whole way through, together with the room it needs
//! behind it, and gets all of that or nothing.

use glam::DVec3;
use std::collections::{HashMap, HashSet, VecDeque};
use track::cross::Level;
use track::{End, Kind, LANE, Port, Solid, Solved};

use crate::Pose;

/// Usual and braking changes of speed, in millimetres of track.
const PULL: f64 = 24.0;
const BRAKE: f64 = 46.0;
/// How much cars may be pushed to the side in curves.
const SIDE: f64 = 30.0;
/// Between two cars that stand.
const GAP: f64 = 22.0;
/// How far before a place where they must not stand cars wait.
const LINE: f64 = 13.0;
/// Lanes in a junction that are nearer to each other than this are in each
/// other's way.
const APART: f64 = 32.0;
/// How far cars plan ahead.
const PLAN: f64 = 900.0;
/// After so many seconds, a car looks for another way, or goes away.
const OTHER: f64 = 12.0;
const LOST: f64 = 90.0;
/// A car that waits longer than this at a crossing goes when a train can still
/// brake for it.
const PATIENT: f64 = 15.0;
/// Barriers close so many seconds before a train.
pub const CLOSES: f64 = 7.0;
/// About 50 km/h.
pub const CRUISE: f64 = 160.0;

/// Which lane it is: piece, way through it, whether it goes along with it, and
/// the lanes at its beginning and end, counted from the middle of the road.
type Key = (u32, usize, bool, u32, u32);

struct Lane {
    key: Key,
    line: Vec<(DVec3, DVec3, f64)>,
    long: f64,
    /// Which part of the way it is, in its own direction.
    part: [f64; 2],
    next: Vec<usize>,
    /// Lanes that must be free of others while somebody is here.
    others: Vec<usize>,
    /// Level crossings: which one, and from where to where.
    levels: Vec<(usize, f64, f64)>,
    fast: f64,
}

/// All roads, as cars see them.
#[derive(Default)]
pub struct Roads {
    lanes: Vec<Lane>,
    index: HashMap<Key, usize>,
    levels: Vec<Level>,
}

/// The way back at the end of a road has numbers from here on.
const BACK: usize = 1000;
/// And the second part of a lane that others come into.
const REST: usize = 500;
/// How far they take to do so.
const MERGE: f64 = 170.0;

impl Roads {
    pub fn new(solved: &Solved, levels: Vec<Level>) -> Self {
        let mut out = Self { levels, ..Default::default() };
        let pieces: HashMap<u32, &Solid> = solved.pieces.iter().filter(|p| p.fields.is_road()).map(|p| (p.id, &**p)).collect();
        let joined: HashMap<End, End> = solved.joints.iter().filter(|j| pieces.contains_key(&j.0.0)).flat_map(|(a, b)| [(*a, *b), (*b, *a)]).collect();
        let mut into: HashMap<End, Vec<usize>> = HashMap::new();
        let mut known: HashMap<(u64, u32, u32), Vec<Vec<usize>>> = HashMap::new();
        for p in solved.pieces.iter().filter(|p| p.fields.is_road()) {
            let first = out.lanes.len();
            for (i, r) in p.routes.iter().enumerate().filter(|r| r.1.length() > 1.0) {
                for (forward, k) in [true, false].into_iter().flat_map(|f| (0..p.fields.cars).map(move |k| (f, k))) {
                    // Where a wider road comes in, only the first part is shared.
                    let wider = r.ends.and_then(|e| joined.get(&End(p.id, e[!forward as usize]))).is_some_and(|e| pieces[&e.0].fields.cars > p.fields.cars);
                    let cut = MERGE / r.length();
                    let split = wider && k + 1 == p.fields.cars && r.length() > MERGE + 100.0 && !matches!(p.kind, Kind::Meet { .. });
                    let lane = out.lane(p, (p.id, i, forward, k, k), if split { [0.0, cut] } else { [0.0, 1.0] });
                    if split {
                        let rest = out.lane(p, (p.id, i + REST, forward, k, k), [cut, 1.0]);
                        out.lanes[lane].next = vec![rest];
                    }
                    if let Some(e) = r.ends {
                        into.entry(End(p.id, e[!forward as usize])).or_default().push(lane);
                    }
                }
            }
            if let Kind::Meet { arms, .. } = p.kind {
                // The same for all junctions of one shape.
                let shape = (p.routes[0].length().to_bits(), arms, p.fields.cars);
                let others = known.entry(shape).or_insert_with(|| out.near(first));
                for (lane, o) in out.lanes[first..].iter_mut().zip(others) {
                    lane.others = o.iter().map(|k| k + first).collect();
                }
            }
        }
        for lane in 0..out.lanes.len() {
            let (id, i, forward, _, k) = out.lanes[lane].key;
            if !out.lanes[lane].next.is_empty() {
                continue;
            }
            let i = i % REST;
            let Some(ends) = pieces[&id].routes[i].ends else {
                // Around and around.
                out.lanes[lane].next = vec![lane];
                continue;
            };
            let end = End(id, ends[forward as usize]);
            let Some(to) = joined.get(&end) else {
                let back = out.turn(pieces[&id].centers[end.1], end, k);
                out.lanes[lane].next = vec![back];
                // In a junction there are several ways on.
                out.lanes[back].next = into[&end].iter().copied().filter(|l| out.lanes[*l].key.3 == k).collect();
                continue;
            };
            let q = pieces[&to.0];
            let there = into.get(to).cloned().unwrap_or_default();
            if k < q.fields.cars {
                out.lanes[lane].next = there.into_iter().filter(|l| out.lanes[*l].key.3 == k).collect();
            } else {
                // The road gets narrower. This lane bends into the next one.
                let last = q.fields.cars - 1;
                let into: Vec<usize> = there.into_iter().filter(|l| out.lanes[*l].key.3 == last).collect();
                out.lanes[lane].next = into.into_iter().map(|l| out.merge(q, l, k)).collect();
            }
        }
        // Beside each other, there is no room to stand while turning back.
        let turns: Vec<usize> = (0..out.lanes.len()).filter(|l| out.lanes[*l].key.1 >= BACK).collect();
        for a in &turns {
            let of = |l: usize| (out.lanes[l].key.0, out.lanes[l].key.1);
            out.lanes[*a].others = turns.iter().copied().filter(|b| b != a && of(*b) == of(*a)).collect();
        }
        for (n, l) in out.levels.iter().enumerate() {
            for lane in out.lanes.iter_mut().filter(|a| a.key.0 == l.road.id && a.key.1 < BACK && a.key.1 % REST == l.route) {
                let whole = l.road.routes[l.route].length();
                let (a, b) = if lane.key.2 { (l.from, l.to) } else { (whole - l.to, whole - l.from) };
                let k = lane.long / (whole * (lane.part[1] - lane.part[0]));
                let start = lane.part[0] * whole;
                if b > start && a < lane.part[1] * whole {
                    lane.levels.push((n, (a - start) * k, (b - start) * k));
                }
                // Over the ramps.
                for (p, up, s) in &mut lane.line {
                    let along = if lane.key.2 { *s / k + start } else { whole - *s / k - start };
                    *p += *up * l.lift(along);
                }
            }
        }
        for lane in &mut out.lanes {
            lane.levels.sort_by(|a, b| a.1.total_cmp(&b.1));
        }
        out
    }

    pub fn levels(&self) -> &[Level] {
        &self.levels
    }

    fn add(&mut self, key: Key, points: Vec<(DVec3, DVec3)>) -> usize {
        let mut line: Vec<(DVec3, DVec3, f64)> = vec![];
        let mut s = 0.0;
        for (p, up) in points {
            s += line.last().map_or(0.0, |l| l.0.distance(p));
            line.push((p, up, s));
        }
        // How tight it gets.
        let turn = |w: &[(DVec3, DVec3, f64)]| (w[1].0 - w[0].0).angle_between(w[2].0 - w[1].0) / ((w[2].2 - w[0].2) / 2.0).max(1e-6);
        let bend = line.windows(3).map(turn).filter(|b| b.is_finite()).fold(0.0, f64::max);
        let fast = (SIDE / bend.max(1e-9)).sqrt().clamp(25.0, CRUISE * 1.3);
        self.index.insert(key, self.lanes.len());
        self.lanes.push(Lane { key, line, long: s, part: [0.0, 1.0], next: vec![], others: vec![], levels: vec![], fast });
        self.lanes.len() - 1
    }

    /// A lane through a piece, which can go over to the side on the way.
    fn lane(&mut self, p: &Solid, key: Key, part: [f64; 2]) -> usize {
        let r = &p.routes[key.1 % REST];
        let n = (r.length() * (part[1] - part[0]) / 9.0).ceil().max(2.0) as usize;
        let on = if key.2 { 1.0 } else { -1.0 };
        let at = |i: usize| {
            let k = i as f64 / n as f64;
            let far = part[0] + (part[1] - part[0]) * k;
            let s = r.spot(r.length() * if key.2 { far } else { 1.0 - far });
            let ease = k * k * (3.0 - 2.0 * k);
            let off = (key.3 as f64 + (key.4 as f64 - key.3 as f64) * ease + 0.5) * LANE;
            (s.at(-off * on, p.fields.height), s.u)
        };
        let new = self.add(key, (0..=n).map(at).collect());
        self.lanes[new].part = part;
        new
    }

    /// Half around the end of a road.
    fn turn(&mut self, p: Port, end: End, k: u32) -> usize {
        // One for all the ways that end here.
        let key = (end.0, BACK + end.1, true, k, k);
        if let Some(l) = self.index.get(&key) {
            return *l;
        }
        let (t, left) = (p.dir().with_z(0.0).normalize_or(DVec3::X), DVec3::Z.cross(p.dir()).normalize_or(DVec3::Y));
        let r = (k as f64 + 0.5) * LANE;
        let at = |i: usize| {
            let (s, c) = (std::f64::consts::PI * (i as f64 / 12.0 - 0.5)).sin_cos();
            (p.pos + (t * c + left * s) * r + DVec3::Z * 4.0, DVec3::Z)
        };
        self.add(key, (0..=12).map(at).collect())
    }

    /// The same way as a lane, but from one further out.
    fn merge(&mut self, p: &Solid, lane: usize, from: u32) -> usize {
        let key = Key::from((self.lanes[lane].key.0, self.lanes[lane].key.1, self.lanes[lane].key.2, from, self.lanes[lane].key.4));
        if let Some(k) = self.index.get(&key) {
            return *k;
        }
        let new = self.lane(p, key, self.lanes[lane].part);
        let mut others = self.lanes[lane].others.clone();
        others.push(lane);
        for o in &others {
            self.lanes[*o].others.push(new);
        }
        self.lanes[new].others = others;
        // It goes on where the other one does, which may not be known yet.
        self.lanes[new].next = vec![];
        new
    }

    /// Which lanes from here on are in each other's way.
    fn near(&self, first: usize) -> Vec<Vec<usize>> {
        let all = &self.lanes[first..];
        let close = |a: &Lane, b: &Lane| a.line.iter().any(|p| b.line.iter().any(|q| p.0.distance_squared(q.0) < APART * APART));
        (0..all.len()).map(|i| (0..all.len()).filter(|j| *j != i && close(&all[i], &all[*j])).collect()).collect()
    }

    fn at(&self, lane: usize, s: f64) -> (DVec3, DVec3) {
        let l = &self.lanes[lane].line;
        let i = l.partition_point(|p| p.2 < s).clamp(1, l.len() - 1);
        let (a, b) = (l[i - 1], l[i]);
        let k = ((s - a.2) / (b.2 - a.2).max(1e-9)).clamp(0.0, 1.0);
        (a.0.lerp(b.0, k), a.1.lerp(b.1, k))
    }

    /// How many cars there is room for.
    pub fn room(&self) -> usize {
        (self.lanes.iter().filter(|l| l.others.is_empty()).map(|l| l.long).sum::<f64>() / 170.0) as usize
    }
    pub fn is_empty(&self) -> bool {
        self.lanes.is_empty()
    }
}

/// What a car looks like, with its length and the distance between its axles.
pub const SORTS: [[f64; 2]; 4] = [[46.0, 29.0], [42.0, 27.0], [58.0, 36.0], [98.0, 56.0]];

#[derive(Clone, Debug)]
pub struct Auto {
    /// Stays the same as long as it drives.
    pub id: u64,
    pub sort: usize,
    pub color: usize,
    /// Its lane and the ones after it.
    path: VecDeque<usize>,
    /// Lanes that its end is still on, the nearest first.
    behind: VecDeque<usize>,
    /// How far its front is on its lane.
    s: f64,
    pub speed: f64,
    /// What it may drive through, and how far it is from its front to the end
    /// of that. It may come by the same place again, and has to ask again.
    lanes: Vec<(usize, f64)>,
    levels: Vec<(usize, f64)>,
    /// How long it has been asking, and how long it has been standing there for
    /// no other reason than that others are in its way.
    asks: f64,
    stands: f64,
}

impl Auto {
    fn long(&self) -> f64 {
        SORTS[self.sort][0]
    }
    fn may(&self, s: &Stop, to: f64) -> bool {
        let (list, i) = match s { Stop::Lane(l) => (&self.lanes, l), Stop::Level(l) => (&self.levels, l) };
        list.iter().any(|(k, d)| k == i && (d - to).abs() < 1.0)
    }
}

/// A place where cars must not stand.
enum Stop {
    Lane(usize),
    Level(usize),
}

/// What a car sees ahead.
#[derive(Clone, Copy)]
struct Sight {
    /// The next car, and how far it is until there.
    leader: Option<(usize, f64)>,
    /// How far it may go before it has to ask.
    hold: f64,
}

#[derive(Default)]
pub struct Traffic {
    pub autos: Vec<Auto>,
    next: u64,
    seed: u64,
    /// How many were taken away because they could not get on.
    pub lost: usize,
}

impl Traffic {
    /// Every seed makes cars choose differently.
    pub fn new(seed: u64) -> Self {
        Self { seed, ..Default::default() }
    }

    fn dice(&mut self, n: usize) -> usize {
        self.seed = self.seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.seed >> 33) as usize % n.max(1)
    }

    /// Goes on after the roads were changed. Cars whose road is gone go away.
    pub fn stay(&mut self, old: &Roads, new: &Roads) {
        self.autos.retain_mut(|a| {
            let find = |l: &usize| {
                let was = &old.lanes[*l];
                new.index.get(&was.key).copied().filter(|n| (new.lanes[*n].long - was.long).abs() < 1.0)
            };
            let (Some(at), Some(behind)) = (find(&a.path[0]), a.behind.iter().map(find).collect::<Option<VecDeque<_>>>()) else { return false };
            (a.path, a.behind) = ([at].into(), behind);
            // It still has the places that it stands on, and asks again for others.
            let mut d = new.lanes[at].long - a.s;
            a.lanes.clear();
            for l in a.path.iter().chain(&a.behind) {
                if !new.lanes[*l].others.is_empty() {
                    a.lanes.push((*l, d));
                }
                d -= if *l == at { new.lanes[at].long } else { new.lanes[*l].long };
            }
            a.levels.clear();
            for (n, from, to) in &new.lanes[at].levels {
                if a.s > *from && a.s - a.long() < *to {
                    a.levels.push((*n, *to - a.s));
                }
            }
            true
        });
    }

    /// Brings the number of cars nearer to what it should be. The one with
    /// this number stays.
    pub fn fill(&mut self, roads: &Roads, want: usize, keep: Option<u64>) {
        let want = want.min(roads.room());
        while self.autos.len() > want {
            let Some(i) = self.autos.iter().rposition(|a| Some(a.id) != keep) else { return };
            self.autos.remove(i);
        }
        // A few at a time, wherever there is room.
        for _ in 0..12 {
            if self.autos.len() >= want {
                return;
            }
            let lane = self.dice(roads.lanes.len());
            let l = &roads.lanes[lane];
            let sort = [0, 0, 0, 1, 1, 2, 2, 3][self.dice(8)];
            let long = SORTS[sort][0];
            if !l.others.is_empty() || l.key.1 >= BACK || l.long < long + 12.0 {
                continue;
            }
            let s = long + 6.0 + (l.long - long - 12.0) * self.dice(1000) as f64 / 1000.0;
            let free = self.autos.iter().all(|a| {
                let (from, to) = (s - long - GAP, s + GAP);
                let on = |s: f64| s - a.long() < to && s > from;
                !(a.path[0] == lane && on(a.s) || a.behind.contains(&lane))
            });
            if free && l.levels.iter().all(|(_, a, b)| s < a - LINE || s - long > *b) {
                self.next += 1;
                let color = self.dice(1 << 20);
                self.autos.push(Auto { id: self.next, sort, color, path: [lane].into(), behind: VecDeque::new(), s, speed: 0.0, lanes: vec![], levels: vec![], asks: 0.0, stands: 0.0 });
            }
        }
    }

    /// Chooses the way on, as far as a car has to know it.
    fn plan(&mut self, roads: &Roads, i: usize) {
        loop {
            let a = &self.autos[i];
            let far = a.path.iter().map(|l| roads.lanes[*l].long).sum::<f64>() - a.s;
            let last = &roads.lanes[a.path[a.path.len() - 1]];
            if far > PLAN || a.path.len() > 30 {
                return;
            }
            // A lane that goes over to another one goes on where that one does.
            let (p, r, f, k, to) = last.key;
            let next = if k == to { &last.next } else { &roads.lanes[roads.index[&(p, r, f, to, to)]].next };
            if next.is_empty() {
                return;
            }
            // Not into a way that only leads back, if there is another one.
            let ends = |l: &&usize| roads.lanes[**l].next.iter().all(|m| roads.lanes[*m].key.1 >= BACK);
            let good: Vec<usize> = next.iter().filter(|l| !ends(l)).copied().collect();
            let next = if good.is_empty() { next } else { &good };
            let n = next.len();
            let new = next[self.dice(n)];
            self.autos[i].path.push_back(new);
        }
    }

    /// Everywhere ahead where it must not stand: from where to where.
    fn stops(roads: &Roads, a: &Auto) -> Vec<(f64, f64, Stop)> {
        let mut out = vec![];
        let mut d = -a.s;
        for lane in &a.path {
            let l = &roads.lanes[*lane];
            if !l.others.is_empty() {
                out.push((d, d + l.long, Stop::Lane(*lane)));
            }
            out.extend(l.levels.iter().filter(|v| d + v.2 > 0.0).map(|(n, from, to)| (d + from, d + to, Stop::Level(*n))));
            d += l.long;
        }
        out
    }

    fn sight(&self, roads: &Roads, on: &[Vec<(f64, f64, usize)>], i: usize) -> Sight {
        let a = &self.autos[i];
        let hold = Self::stops(roads, a).iter().find(|s| !a.may(&s.2, s.1)).map_or(1e6, |s| (s.0 - LINE).max(0.0));
        let mut d = -a.s;
        let mut leader: Option<(usize, f64)> = None;
        for lane in &a.path {
            let ahead = on[*lane].iter().filter(|(_, front, j)| *j != i && d + front > 1e-6);
            if let Some((rear, _, j)) = ahead.min_by(|x, y| x.0.total_cmp(&y.0)) {
                leader = Some((*j, d + rear));
                break;
            }
            d += roads.lanes[*lane].long;
        }
        Sight { leader, hold }
    }

    /// How far a car surely gets, whatever others do.
    fn reach(sights: &[Sight], i: usize, deep: usize) -> f64 {
        let s = &sights[i];
        let behind = match s.leader {
            None => 1e6,
            Some((_, d)) if deep == 0 => d - GAP,
            Some((j, d)) => d - GAP + Self::reach(sights, j, deep - 1),
        };
        s.hold.min(behind).max(0.0)
    }

    /// How long a car takes at most until its front has gone this far.
    fn time(roads: &Roads, a: &Auto, far: f64) -> f64 {
        let (mut v, mut t, mut d) = (a.speed, 0.0, -a.s);
        for l in &a.path {
            let l = &roads.lanes[*l];
            let (mut from, to) = (d.max(0.0), (d + l.long).min(far));
            while from < to {
                let by = (to - from).min(20.0);
                v = (v * v + 2.0 * PULL * by).sqrt().min(l.fast).min(CRUISE * 0.85);
                t += by / v;
                from += by;
            }
            d += l.long;
        }
        t * 1.3 + 1.5
    }

    /// Whether a car is on a level crossing, or on its way over.
    pub fn uses(&self, level: usize) -> bool {
        self.autos.iter().any(|a| a.levels.iter().any(|l| l.0 == level))
    }

    /// Goes on in time. Takes in how many seconds a train can be at each level
    /// crossing. A car only goes over when it is away long before that.
    pub fn step(&mut self, roads: &Roads, dt: f64, trains: &[f64]) {
        let n = self.autos.len();
        let until = |l: usize| trains.get(l).copied().unwrap_or(f64::INFINITY);
        // Who is where, and who may go where.
        let mut on: Vec<Vec<(f64, f64, usize)>> = vec![vec![]; roads.lanes.len()];
        let mut has: Vec<Vec<usize>> = vec![vec![]; roads.lanes.len()];
        for i in 0..n {
            self.plan(roads, i);
            let a = &self.autos[i];
            on[a.path[0]].push(((a.s - a.long()).max(0.0), a.s, i));
            let mut left = a.long() - a.s;
            for l in &a.behind {
                let long = roads.lanes[*l].long;
                on[*l].push(((long - left).max(0.0), long, i));
                left -= long;
            }
            for l in a.lanes.iter().map(|l| &l.0).chain(&a.behind).chain([&a.path[0]]) {
                if !has[*l].contains(&i) {
                    has[*l].push(i);
                }
            }
        }
        let mut sights: Vec<Sight> = (0..n).map(|i| self.sight(roads, &on, i)).collect();

        // Those who have to ask soon, the most patient first.
        let mut asking: Vec<usize> = (0..n).filter(|i| { let v = self.autos[*i].speed; sights[*i].hold < v * v / (2.0 * BRAKE) + v * 0.7 + 30.0 }).collect();
        asking.sort_by(|a, b| self.autos[*b].asks.total_cmp(&self.autos[*a].asks).then(self.autos[*a].id.cmp(&self.autos[*b].id)));
        let mut kept: HashSet<usize> = HashSet::new();
        for i in asking {
            let a = &self.autos[i];
            let first = a.asks == 0.0;
            let need = a.long() + GAP;
            // Its way through, up to the next place where it can stand.
            let mut lanes: Vec<(usize, f64)> = vec![];
            let mut levels: Vec<(usize, f64)> = vec![];
            let mut end: Option<f64> = None;
            for (from, to, s) in Self::stops(roads, a) {
                if end.is_none() && a.may(&s, to) {
                    continue;
                }
                if end.is_some_and(|e| from - LINE > e + need) || lanes.len() > 6 {
                    break;
                }
                end = Some(end.unwrap_or(0.0).max(to));
                match s { Stop::Lane(l) => lanes.push((l, to)), Stop::Level(l) => levels.push((l, to)) }
            }
            let end = end.unwrap_or(0.0);
            let soon = levels.iter().map(|l| until(l.0)).fold(f64::INFINITY, f64::min);
            let open = soon == f64::INFINITY || soon > Self::time(roads, a, end + a.long()) || (a.asks > PATIENT && soon > CLOSES);
            let shut = soon < CLOSES;
            let room = sights[i].leader.map_or(1e6, |(j, d)| d - GAP + Self::reach(&sights, j, 40)) >= end + a.long() + 1.0;
            // Nobody waits on the rails for others to move on.
            let room = room && (levels.is_empty() || sights[i].leader.is_none_or(|(j, d)| self.autos[j].speed > 60.0 || d - GAP >= end + a.long()));
            let clear = lanes.iter().all(|l| roads.lanes[l.0].others.iter().all(|o| has[*o].iter().all(|j| *j == i)));
            let polite = lanes.iter().all(|l| roads.lanes[l.0].others.iter().all(|o| !kept.contains(o)));
            let a = &mut self.autos[i];
            a.asks += dt;
            if open && room && clear && polite {
                for l in &lanes {
                    has[l.0].push(i);
                }
                a.lanes.extend(lanes);
                a.levels.extend(levels);
                (a.asks, a.stands) = (0.0, 0.0);
                sights[i] = self.sight(roads, &on, i);
                continue;
            }
            if open && room && !first {
                // It is next.
                kept.extend(lanes.iter().map(|l| l.0));
            }
            a.stands = if !shut && a.speed < 1.0 { a.stands + dt } else { 0.0 };
            // Perhaps there is more room somewhere else.
            if !(room && open) && a.stands > OTHER && (a.stands / OTHER).floor() != ((a.stands - dt) / OTHER).floor() {
                let own = a.lanes.iter().map(|l| l.1).fold(0.0, f64::max);
                let mut d = -a.s;
                let stays = a.path.iter().filter(|l| { d += roads.lanes[**l].long; d < own + 1.0 }).count();
                a.path.truncate(stays.max(1));
            }
        }

        for (i, sight) in sights.iter().enumerate() {
            let a = &mut self.autos[i];
            let slow = |d: f64, to: f64| (to * to + 2.0 * BRAKE * 0.8 * d.max(0.0)).sqrt();
            let mut most = CRUISE * (0.85 + 0.3 * (a.color % 97) as f64 / 97.0);
            let ahead = sight.leader.map_or(1e6, |l| l.1 - GAP).min(sight.hold);
            most = most.min(slow(ahead, 0.0));
            let mut d = -a.s;
            for l in &a.path {
                most = most.min(slow(d, roads.lanes[*l].fast));
                d += roads.lanes[*l].long;
                if d > 400.0 {
                    break;
                }
            }
            a.speed = (a.speed + PULL * dt).min(most).max(0.0);
            // Creeping up to somebody takes forever.
            if ahead < 0.3 {
                a.speed = 0.0;
            }
            let by = (a.speed * dt).min(ahead.max(0.0));
            a.s += by;
            while a.s > roads.lanes[a.path[0]].long && a.path.len() > 1 {
                a.s -= roads.lanes[a.path[0]].long;
                let was = a.path.pop_front().unwrap();
                a.behind.push_front(was);
            }
            a.s = a.s.min(roads.lanes[a.path[0]].long);
            // What its end has left is free again.
            let mut left = a.long() - a.s;
            let mut stays = 0;
            for l in &a.behind {
                if left <= 0.0 {
                    break;
                }
                left -= roads.lanes[*l].long;
                stays += 1;
            }
            a.behind.truncate(stays);
            let long = a.long();
            for list in [&mut a.lanes, &mut a.levels] {
                list.iter_mut().for_each(|l| l.1 -= by);
                list.retain(|l| l.1 > -long);
            }
        }
        let before = self.autos.len();
        self.autos.retain(|a| a.stands < LOST);
        self.lost += before - self.autos.len();
    }

    /// Where a car is, between its axles.
    pub fn pose(&self, roads: &Roads, a: &Auto) -> Pose {
        let base = SORTS[a.sort][1];
        let place = |back: f64| {
            let mut s = a.s - back;
            let mut lane = a.path[0];
            for l in &a.behind {
                if s >= 0.0 {
                    break;
                }
                s += roads.lanes[*l].long;
                lane = *l;
            }
            roads.at(lane, s.max(0.0))
        };
        let nose = (a.long() - base) / 2.0;
        let (f, b) = (place(nose), place(nose + base));
        let ahead = (f.0 - b.0).normalize_or(DVec3::X);
        let up = (f.1 + b.1).normalize_or(DVec3::Z);
        Pose { at: (f.0 + b.0) / 2.0, ahead, up: (up - ahead * up.dot(ahead)).normalize_or(DVec3::Z) }
    }

    /// What a car is doing, for tests.
    pub fn tell(&self, roads: &Roads, i: usize) -> String {
        let a = &self.autos[i];
        let name = |l: &usize| format!("{:?}/{:.0}", roads.lanes[*l].key, roads.lanes[*l].long);
        format!("{} long {} s {:.0} v {:.0} on {:?} behind {:?} may {:?}", a.id, a.long(), a.s, a.speed, a.path.iter().take(4).map(name).collect::<Vec<_>>(), a.behind.iter().map(name).collect::<Vec<_>>(), a.lanes.iter().map(|l| name(&l.0)).collect::<Vec<_>>())
    }

    pub fn find(&self, id: u64) -> Option<&Auto> {
        self.autos.iter().find(|a| a.id == id)
    }
}
