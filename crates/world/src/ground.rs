//! What track does to the land: banks and cuttings, and where it leaves the
//! land alone and runs through a tunnel or over a bridge. All of it follows
//! from the land and the track, so it is worked out and never saved.

use crate::land::{CHUNK, Land, between};
use crate::{SCALE, to_track, to_world};
use glam::{DVec3, Vec2, Vec3};
use std::collections::HashMap;
use std::sync::Arc;
use track::skin::{BORE, Bore, Mouth, Span};
use track::{Kind, Note, Sides, Solid, Solved, Spot};

/// How high a bank gets before it is a bridge, in metres.
const BANK: f32 = 2.6;
/// How deep track has to lie for a tunnel: the tunnel, and some land over it.
const COVER: f32 = 7.0;
/// Even land beside the track.
const SHOULDER: f32 = 1.0;
/// Track does nothing to land that is further away.
const REACH: f32 = 22.0;
/// The room beside the track in a tunnel, in millimetres of track.
const BESIDE: f64 = 8.0;
/// Between two looks at the land along the track.
const STEP: f64 = 1.0;

/// What a piece does with the land: its field `land`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wish {
    /// Small differences are made even, for large ones there are bridges and tunnels.
    Usual,
    /// Always a bank or a cutting.
    Shape,
    /// The land stays as it is wherever that is possible.
    Leave,
}

impl Wish {
    pub fn of(p: &track::Piece) -> Self {
        match (p.own.get("land").and_then(|v| v.as_str()), &p.kind) {
            (Some("shape"), _) => Self::Shape,
            (Some("leave"), _) | (_, Kind::Bridge { .. }) => Self::Leave,
            _ => Self::Usual,
        }
    }
    /// What the field has to be. Nothing for the usual.
    pub fn field(self) -> Option<&'static str> {
        [None, Some("shape"), Some("leave")][self as usize]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Ground,
    Bridge,
    Tunnel,
    /// Upside down or steep: the land has nothing to do with it.
    Free,
}

/// A bit of track, in metres of the world.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Bit {
    a: Vec3,
    b: Vec3,
    /// Half of what has to be even.
    wide: f32,
    mode: Mode,
}

/// The mouth of a tunnel: where, and the way into it (x and z).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Gate {
    at: Vec3,
    into: Vec2,
    half: f32,
}

/// An end of a way through a piece.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Tip {
    gate: Gate,
    tunnel: bool,
}

/// A run of the same mode, from one place along a route to another.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Run {
    route: usize,
    from: f64,
    to: f64,
    mode: Mode,
    /// Whether it goes on to an end of the piece.
    tips: [bool; 2],
}

#[derive(Debug, PartialEq)]
struct Line {
    piece: Arc<Solid>,
    wish: Wish,
    bits: Vec<Bit>,
    runs: Vec<Run>,
    tips: Vec<Tip>,
    gates: Vec<Gate>,
    wet: bool,
    /// Around all of it, from above.
    low: Vec2,
    high: Vec2,
}

/// A chunk of land as it looks with the track on it.
#[derive(Clone, Debug, PartialEq)]
pub struct Top {
    high: Vec<f32>,
    /// Cells without land, where a tunnel begins.
    open: Vec<u16>,
}

impl Top {
    pub fn is_open(&self, cell: usize) -> bool {
        self.open.binary_search(&(cell as u16)).is_ok()
    }
}

#[derive(Clone)]
pub struct Ground {
    land: Land,
    lines: Vec<Arc<Line>>,
    gates: Vec<Gate>,
    tops: Vec<Option<Arc<Top>>>,
}

/// The slope of a bank and of a cutting: how far down or up, so far away.
fn bank(x: f32) -> f32 {
    x / 1.5 + x * x / 20.0
}
fn cut(x: f32) -> f32 {
    x + x * x / 15.0
}

fn flat(p: Vec3) -> Vec2 {
    Vec2::new(p.x, p.z)
}

/// How far a point is beside a line between two others, how far before or
/// after it, and how far along.
fn beside(p: Vec2, a: Vec2, b: Vec2) -> (f32, f32, f32) {
    let long = a.distance(b);
    let d = if long > 1e-5 { (b - a) / long } else { Vec2::X };
    let along = (p - a).dot(d);
    ((p - a).perp_dot(d).abs(), (-along).max(along - long).max(0.0), (along / long.max(1e-5)).clamp(0.0, 1.0))
}

impl Line {
    fn new(piece: &Arc<Solid>, wish: Wish, land: &Land) -> Self {
        let platform = if let Kind::Station { platform, sides, .. } = piece.kind { (platform + 16.0, sides) } else { (0.0, Sides::Both) };
        let half = piece.fields.half().max(piece.fields.half() - piece.fields.width / 2.0 + platform.0);
        let wide = (half * SCALE) as f32 + SHOULDER;
        let room = ((half + BESIDE) * SCALE) as f32;
        let mut out = Self { piece: piece.clone(), wish, bits: vec![], runs: vec![], tips: vec![], gates: vec![], wet: false, low: Vec2::INFINITY, high: Vec2::NEG_INFINITY };
        for (route, r) in piece.routes.iter().enumerate().filter(|r| r.1.spots.len() > 1) {
            let long = r.length();
            let n = (long * SCALE / STEP).ceil().max(1.0) as usize;
            let at = |i: f64| r.spot(long * i / n as f64);
            let modes: Vec<Mode> = (0..=n).map(|i| mode(&at(i as f64), wish, piece.fields.is_coaster(), room, land)).collect();
            let gate = |s: &Spot, on: f32| Gate { at: to_world(s.p), into: flat(to_world(s.t)).normalize_or(Vec2::X) * on, half: room };
            let closed = piece.ports.is_empty();
            let mut from = 0.0;
            for i in 0..n {
                let (a, mid, b) = (at(i as f64), at(i as f64 + 0.5), at(i as f64 + 1.0));
                let mut bit = |a: &Spot, b: &Spot, mode: Mode| out.bits.push(Bit { a: to_world(a.p), b: to_world(b.p), wide, mode });
                bit(&a, &mid, modes[i]);
                bit(&mid, &b, modes[i + 1]);
                if modes[i] != modes[i + 1] {
                    let s = long * (i as f64 + 0.5) / n as f64;
                    out.runs.push(Run { route, from, to: s, mode: modes[i], tips: [from == 0.0 && !closed, false] });
                    from = s;
                    if modes[i] == Mode::Tunnel || modes[i + 1] == Mode::Tunnel {
                        out.gates.push(gate(&mid, if modes[i] == Mode::Tunnel { -1.0 } else { 1.0 }));
                    }
                }
            }
            out.runs.push(Run { route, from, to: long, mode: modes[n], tips: [from == 0.0 && !closed, !closed] });
            if !closed {
                // The way into a tunnel at the end of a piece is back into the piece.
                out.tips.push(Tip { gate: gate(&at(0.0), 1.0), tunnel: modes[0] == Mode::Tunnel });
                out.tips.push(Tip { gate: gate(&at(n as f64), -1.0), tunnel: modes[n] == Mode::Tunnel });
            }
        }
        for b in &out.bits {
            (out.low, out.high) = (out.low.min(flat(b.a)).min(flat(b.b)), out.high.max(flat(b.a)).max(flat(b.b)));
            let mid = (b.a + b.b) / 2.0;
            out.wet |= b.mode != Mode::Tunnel && mid.y < land.water() - 0.05 && land.height(mid.x, mid.z) < land.water();
        }
        out
    }

    fn near(&self, low: Vec2, high: Vec2, room: f32) -> bool {
        self.low.cmple(high + room).all() && self.high.cmpge(low - room).all()
    }
}

/// What happens at a place follows from the place alone, so that two pieces
/// agree where they meet.
fn mode(s: &Spot, wish: Wish, coaster: bool, room: f32, land: &Land) -> Mode {
    if s.u.z < 0.5 || s.t.z.abs() > 0.75 {
        return Mode::Free;
    }
    let p = to_world(s.p);
    let along = flat(to_world(s.t)).normalize_or(Vec2::X);
    let height = |q: Vec2| land.height(q.x, q.y);
    let here = height(flat(p));
    let over = p.y - here;
    let water = here < land.water() - 0.3 && p.y > land.water() - 0.5;
    // Roller coasters stand on their own legs, and only go through hills.
    if coaster && over > 0.4 {
        return Mode::Free;
    }
    let bridge = match wish {
        Wish::Usual => over > if water { 0.3 } else { BANK },
        Wish::Shape => over > 30.0,
        Wish::Leave => over > 0.5,
    };
    if bridge {
        return Mode::Bridge;
    }
    let deep = match wish {
        Wish::Shape => 30.0,
        _ => COVER,
    };
    // Enough land all around, also a little before and after.
    let covered = || [-3.0, 0.0, 3.0].iter().all(|a| [-room, 0.0, room].iter().all(|b| height(flat(p) + along * *a + along.perp() * *b) - p.y > deep));
    if covered() { Mode::Tunnel } else { Mode::Ground }
}

impl Ground {
    pub(crate) fn new(land: &Land, track: &track::Track, solved: &Solved) -> Self {
        let empty = Self { land: Land::new(&crate::Map::default()), lines: vec![], gates: vec![], tops: vec![] };
        empty.after(land, track, solved)
    }

    /// The same for other land and track. Only what is near a change is done again.
    pub(crate) fn after(&self, land: &Land, track: &track::Track, solved: &Solved) -> Self {
        let side = land.side();
        let same = self.tops.len() == land.chunks.len() && self.land.water == land.water;
        let changed: Vec<bool> = (0..land.chunks.len())
            .map(|k| {
                !same || match (&self.land.chunks[k], &land.chunks[k]) {
                    (Some(a), Some(b)) => !Arc::ptr_eq(a, b),
                    (a, b) => a.is_some() || b.is_some(),
                }
            })
            .collect();
        let any = changed.iter().any(|c| *c);
        let chunks = |low: Vec2, high: Vec2, room: f32| {
            let range = |a: f32, b: f32| {
                let k = |x: f32| (x.max(0.0) as usize / CHUNK).min(side - 1);
                k(land.grid(a) - room)..=k(land.grid(b) + room)
            };
            let (xs, zs) = (range(low.x, high.x), range(low.y, high.y));
            zs.flat_map(move |z| xs.clone().map(move |x| z * side + x))
        };
        let mut dirty = changed.clone();
        let mut old = self.lines.iter().peekable();
        let mut lines: Vec<Arc<Line>> = Vec::with_capacity(solved.pieces.len());
        let mut gone = |l: &Line| chunks(l.low, l.high, REACH).for_each(|k| dirty[k] = true);
        for p in &solved.pieces {
            while let Some(l) = old.next_if(|l| l.piece.id < p.id) {
                gone(l);
            }
            let wish = track.piece(p.id).map_or(Wish::Usual, Wish::of);
            let before = old.next_if(|l| l.piece.id == p.id);
            // The land up to a few metres beside it says what it does.
            if let Some(l) = before.filter(|l| l.wish == wish && Arc::ptr_eq(&l.piece, p) && !(any && chunks(l.low, l.high, 12.0).any(|k| changed[k]))) {
                lines.push(l.clone());
                continue;
            }
            let new = Arc::new(Line::new(p, wish, land));
            if before.is_none_or(|l| **l != *new) {
                before.into_iter().for_each(|l| gone(l));
                gone(&new);
            }
            lines.push(new);
        }
        old.for_each(|l| gone(l));

        let gates = gates(&lines);
        // A tunnel can begin at the end of a piece because of its neighbour.
        for g in gates.iter().filter(|g| !self.gates.contains(g)).chain(self.gates.iter().filter(|g| !gates.contains(g))) {
            chunks(flat(g.at), flat(g.at), REACH).for_each(|k| dirty[k] = true);
        }
        let mut out = Self { land: land.clone(), lines, gates, tops: vec![] };
        out.tops = (0..land.chunks.len())
            .map(|k| {
                let old = self.tops.get(k).cloned().flatten();
                if !dirty[k] {
                    return old;
                }
                let new = out.stamp(k % side, k / side);
                if new.as_ref() == old.as_deref() { old } else { new.map(Arc::new) }
            })
            .collect();
        out
    }

    /// The land of a chunk with the track on it. None if nothing is different.
    fn stamp(&self, cx: usize, cz: usize) -> Option<Top> {
        let land = &self.land;
        let low = Vec2::new(land.place(cx * CHUNK), land.place(cz * CHUNK));
        let high = low + (CHUNK - 1) as f32;
        let lines: Vec<&Arc<Line>> = self.lines.iter().filter(|l| l.near(low, high, REACH + 1.0)).collect();
        if lines.is_empty() {
            return None;
        }
        let range = land.chunk(cx, cz).map_or([0.0; 2], |c| c.range());
        let gates: Vec<&Gate> = self.gates.iter().filter(|g| flat(g.at).clamp(low, high).distance(flat(g.at)) < REACH * 2.0).collect();
        let (mut up, mut down) = (vec![f32::NEG_INFINITY; CHUNK * CHUNK], vec![f32::INFINITY; CHUNK * CHUNK]);
        let mut any = false;
        for b in lines.iter().flat_map(|l| &l.bits).filter(|b| matches!(b.mode, Mode::Ground | Mode::Bridge)) {
            let (a, c) = (flat(b.a), flat(b.b));
            // How far its slopes can go here.
            let deep = if b.mode == Mode::Ground { b.a.y.max(b.b.y) - range[0] } else { 0.0 };
            let tall = range[1] - b.a.y.min(b.b.y);
            if deep < 0.01 && tall < 0.01 {
                continue;
            }
            let room = (b.wide + (deep.max(tall).max(0.0) * 1.5).min(REACH - b.wide)).min(REACH);
            let (from, to) = (a.min(c) - room, a.max(c) + room);
            if from.cmpgt(high).any() || to.cmplt(low).any() {
                continue;
            }
            let of = |from: f32, to: f32, low: f32| (from - low).ceil().max(0.0) as usize..((to - low).floor() + 1.0).clamp(0.0, CHUNK as f32) as usize;
            // Land over a tunnel is not cut away from in front of its mouth.
            let mid = (a + c) / 2.0;
            let front = |g: &&&Gate| {
                let (d, y) = (mid - flat(g.at), (b.a.y + b.b.y) / 2.0 - g.at.y);
                let along = d.dot(g.into);
                along <= 0.05 && along > -REACH * 1.2 && d.perp_dot(g.into).abs() < 2.0 + along * along / 40.0 && y.abs() < 5.0
            };
            let mouths: Vec<&&Gate> = gates.iter().filter(front).collect();
            for (j, i) in of(from.y, to.y, low.y).flat_map(|j| of(from.x, to.x, low.x).map(move |i| (j, i))) {
                let p = low + Vec2::new(i as f32, j as f32);
                let (far, past, k) = beside(p, a, c);
                if far.max(past) > room || mouths.iter().any(|g| (p - flat(g.at)).dot(g.into) > 0.0) {
                    continue;
                }
                any = true;
                let (y, x, n) = (b.a.y + (b.b.y - b.a.y) * k, (far - b.wide).max(0.0) + past, j * CHUNK + i);
                if b.mode == Mode::Ground {
                    up[n] = up[n].max(y - bank(x));
                }
                down[n] = down[n].min(y + cut(x));
            }
        }
        let mut open: Vec<u16> = vec![];
        for g in &gates {
            let side = g.into.perp();
            let corner = |i: usize, j: usize| low + Vec2::new(i as f32, j as f32) - flat(g.at);
            for (j, i) in (0..CHUNK).flat_map(|j| (0..CHUNK).map(move |i| (j, i))) {
                if corner(i, j).length() > g.half + 4.0 {
                    continue;
                }
                let all = [corner(i, j), corner(i + 1, j), corner(i, j + 1), corner(i + 1, j + 1)];
                let along = all.map(|p| p.dot(g.into));
                let near = all.map(|p| p.dot(side).abs()).into_iter().fold(f32::MAX, f32::min);
                if along.iter().any(|a| *a > 0.0) && along.iter().any(|a| *a <= 0.0) && near < g.half + 0.2 {
                    open.push((j * CHUNK + i) as u16);
                }
            }
        }
        if !any && open.is_empty() {
            return None;
        }
        open.sort_unstable();
        open.dedup();
        let mut differs = false;
        let heights = (0..CHUNK * CHUNK)
            .map(|n| {
                let old = land.corner(cx * CHUNK + n % CHUNK, cz * CHUNK + n / CHUNK);
                // A little more than up to the track, so that no light shines through.
                let new = if old < up[n] - 0.02 { up[n] + 0.03 } else { old };
                let new = if new > down[n] + 0.1 { down[n] + 0.03 } else { new };
                differs |= new != old;
                new
            })
            .collect();
        (differs || !open.is_empty()).then_some(Top { high: heights, open })
    }

    // ---- Looking ----

    pub fn land(&self) -> &Land {
        &self.land
    }
    pub fn top(&self, x: usize, z: usize) -> Option<&Arc<Top>> {
        self.tops[z * self.land.side() + x].as_ref()
    }
    /// The height of a corner, with the track.
    pub fn corner(&self, i: usize, j: usize) -> f32 {
        let (i, j) = (i.min(self.land.cells()), j.min(self.land.cells()));
        match self.top(i / CHUNK, j / CHUNK) {
            Some(t) => t.high[(j % CHUNK) * CHUNK + i % CHUNK],
            None => self.land.corner(i, j),
        }
    }
    /// The height at a place, with the track.
    pub fn height(&self, x: f32, z: f32) -> f32 {
        between(|i, j| self.corner(i, j), self.land.cells(), self.land.grid(x), self.land.grid(z))
    }
    /// Where a ray meets the land.
    pub fn hit(&self, from: Vec3, along: Vec3) -> Option<Vec3> {
        Land::meet(from, along, |x, z| self.height(x, z))
    }

    /// How many tunnel mouths there are.
    pub fn mouths(&self) -> usize {
        self.gates.len()
    }

    // ---- What is built ----

    /// Tunnels, and what bridges look like, for drawing.
    pub fn built(&self) -> (Vec<Bore>, Vec<Span>) {
        let (mut bores, mut spans) = (vec![], vec![]);
        let tips = Tips::new(&self.lines);
        for l in &self.lines {
            let f = &l.piece.fields;
            for r in &l.runs {
                let route = &l.piece.routes[r.route];
                let spots = || route.part(r.from, r.to);
                if r.mode == Mode::Bridge && r.to - r.from > 12.0 {
                    spans.push(Span { spots: spots(), half: f.half(), height: f.height, sides: l.piece.routes.len() == 1 });
                }
                if r.mode != Mode::Tunnel || r.to - r.from < 1.0 {
                    continue;
                }
                let half = l.tips.first().or(None).map_or(l.gates.first().map_or(0.0, |g| g.half), |t| t.gate.half);
                let ends = [(r.from, 1.0, 0), (r.to, -1.0, 1)].map(|(s, on, k)| {
                    let s = route.spot(s);
                    let gate = Gate { at: to_world(s.p), into: flat(to_world(s.t)).normalize_or(Vec2::X) * on, half };
                    if r.tips[k] {
                        match tips.next(&gate, l) {
                            None => return Mouth::Closed,
                            Some(t) if t.tunnel && t.gate.half < half - 0.01 => return Mouth::Narrower(t.gate.half as f64 / SCALE),
                            Some(t) if t.tunnel => return Mouth::Open,
                            _ => {}
                        }
                    } else if l.piece.ports.is_empty() && (r.from == 0.0 && k == 0 || r.to >= route.length() && k == 1) && l.runs[0].mode == l.runs[l.runs.len() - 1].mode {
                        // Around a ring, the last run goes on in the first one.
                        return Mouth::Open;
                    }
                    self.portal(&gate)
                });
                bores.push(Bore { spots: spots(), half: half as f64 / SCALE, ends });
            }
        }
        (bores, spans)
    }

    /// A wall around a mouth: as high as the land behind it, and no further to
    /// the sides than the next track.
    fn portal(&self, g: &Gate) -> Mouth {
        let side = g.into.perp();
        let place = |x: f32, a: f32| flat(g.at) + side * x + g.into * a;
        let behind = [-1.0, 0.0, 1.0].iter().flat_map(|x| [0.0, 1.5].map(|a| place(x * g.half, a))).map(|p| self.land.height(p.x, p.y) - g.at.y).fold(COVER, f32::max);
        let tall = (behind + 0.7).min(16.0);
        let mut sides = [f32::MAX; 2];
        for l in self.lines.iter().filter(|l| l.near(flat(g.at), flat(g.at), 25.0)) {
            for b in &l.bits {
                let d = flat((b.a + b.b) / 2.0) - flat(g.at);
                let (along, across) = (d.dot(g.into), d.dot(side));
                if along.abs() < 2.0 && across.abs() > 0.8 && (b.a.y - g.at.y).abs() < 6.0 {
                    let k = (across < 0.0) as usize;
                    sides[k] = sides[k].min(across.abs() - g.half);
                }
            }
        }
        // It ends where the cutting before it does.
        let to = |most: f32, on: f32| {
            let high = |x: f32| {
                let p = place(x * on, 0.0);
                self.land.height(p.x, p.y) - g.at.y
            };
            let mut x = g.half + 0.5;
            while x < most && x < g.half + 14.0 && cut((x - g.half - 0.3).max(0.0)) < high(x) {
                x += 0.25;
            }
            let x = (x + 0.5).min(most).max(0.0);
            [x as f64 / SCALE, (high(x) + 0.7).clamp(0.5, tall) as f64 / SCALE]
        };
        Mouth::Portal { tall: tall as f64 / SCALE, plus: to(sides[0], 1.0), minus: to(sides[1], -1.0) }
    }

    /// What is wrong where track and land meet.
    pub fn notes(&self) -> Vec<Note> {
        let mut out = vec![];
        for l in &self.lines {
            let mut say = |text: &str| out.push(Note { piece: Some(l.piece.id), text: text.into() });
            if l.wet {
                say("It is under water.");
            }
            let bare = |b: &&Bit| {
                let p = (b.a + b.b) / 2.0;
                b.mode == Mode::Tunnel && self.height(p.x, p.z) < p.y + (BORE * SCALE) as f32
            };
            // The first bits at a mouth are never covered by much.
            if l.bits.iter().filter(bare).filter(|b| self.gates.iter().all(|g| g.at.distance(b.a) > 6.0)).count() > 1 {
                say("Other track cuts into the tunnel that it runs through.");
            }
        }
        out
    }

    /// The height under a place, both in millimetres of track.
    pub(crate) fn under(&self, p: DVec3) -> f64 {
        let w = to_world(p);
        to_track(Vec3::new(w.x, self.height(w.x, w.z), w.z)).z
    }
}

/// Ends of track by where they are, to find the one that goes on.
struct Tips(HashMap<(i32, i32), Vec<(u32, Tip)>>);

impl Tips {
    fn new(lines: &[Arc<Line>]) -> Self {
        let mut all: HashMap<(i32, i32), Vec<(u32, Tip)>> = HashMap::new();
        for l in lines {
            for t in &l.tips {
                all.entry(Self::key(t.gate.at)).or_default().push((l.piece.id, *t));
            }
        }
        Self(all)
    }
    fn key(p: Vec3) -> (i32, i32) {
        (p.x.floor() as i32, p.z.floor() as i32)
    }
    /// The end of another piece that meets this one. One with a tunnel if there is any.
    fn next(&self, g: &Gate, l: &Line) -> Option<Tip> {
        let (x, z) = Self::key(g.at);
        let near = (-1..=1).flat_map(|i| (-1..=1).map(move |j| (x + i, z + j))).filter_map(|k| self.0.get(&k)).flatten();
        let meets = |t: &&(u32, Tip)| t.0 != l.piece.id && t.1.gate.at.distance(g.at) < 0.2 && t.1.gate.into.dot(g.into) < -0.9;
        near.filter(meets).map(|t| t.1).max_by_key(|t| t.tunnel)
    }
}

fn gates(lines: &[Arc<Line>]) -> Vec<Gate> {
    let mut out: Vec<Gate> = lines.iter().flat_map(|l| &l.gates).copied().collect();
    if lines.iter().any(|l| l.tips.iter().any(|t| t.tunnel)) {
        let tips = Tips::new(lines);
        for l in lines {
            // Where the next piece is not in a tunnel, this is a mouth.
            out.extend(l.tips.iter().filter(|t| t.tunnel && tips.next(&t.gate, l).is_some_and(|n| !n.tunnel)).map(|t| t.gate));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{City, Command, Dab, Laid, On, Way};
    use track::{End, Len, Own};

    fn dab(c: &mut City, x: f32, z: f32, radius: f32, by: f32) {
        c.apply_in(Command::Dab(Dab { at: Vec2::new(x, z), radius, way: Way::Raise(by) }), Some(9)).unwrap();
    }
    fn straight(units: f64) -> Kind {
        Kind::Straight { length: Len::Units(units), rise: 0.0 }
    }
    fn lay(c: &mut City, x: f64, z: f64, pieces: usize, wish: Wish) -> Vec<u32> {
        let own: Own = wish.field().map(|f| ("land".to_string(), f.into())).into_iter().collect();
        let start = On::Ground(to_track(Vec3::new(x as f32, 0.0, z as f32)), 0.0);
        c.apply(Command::Lay((0..pieces).map(|i| Laid::new(straight(4.0), own.clone(), if i == 0 { start } else { On::Last })).collect())).unwrap()
    }
    fn runs(c: &City) -> Vec<Mode> {
        let mut all: Vec<Mode> = c.ground().lines.iter().flat_map(|l| &l.runs).map(|r| r.mode).collect();
        all.dedup();
        all
    }
    /// The bed lies on the land wherever it is on the ground, land is over all
    /// tunnels, and none is in the way of a train.
    fn no_gaps(c: &City) {
        let g = c.ground();
        for b in g.lines.iter().flat_map(|l| &l.bits) {
            let side = flat(b.b - b.a).normalize_or(Vec2::X).perp();
            for x in [-1.0, 0.0, 1.0f32] {
                let p = b.a.lerp(b.b, 0.5);
                let q = flat(p) + side * x;
                let over = g.height(q.x, q.y) - p.y;
                // Right at a mouth, there is a hole with a wall around it.
                if g.gates.iter().any(|m| m.at.distance(p) < 3.0) {
                    continue;
                }
                match b.mode {
                    Mode::Ground => assert!((-0.06..0.14).contains(&over), "{over} at {p}"),
                    Mode::Bridge => assert!(over < 0.14, "{over} at {p}"),
                    Mode::Tunnel => assert!(over > (BORE * SCALE) as f32, "{over} at {p}"),
                    Mode::Free => {}
                }
            }
        }
    }

    #[test]
    fn a_railway_crosses_a_hill_and_a_river() {
        let mut c = City::default();
        dab(&mut c, 60.0, 0.0, 80.0, 25.0);
        for z in -10..=10 {
            dab(&mut c, -110.0, z as f32 * 12.0, 22.0, -4.0);
        }
        let bare = c.ground().clone();
        lay(&mut c, -210.0, 3.0, 7, Wish::Usual);
        assert_eq!(runs(&c), [Mode::Ground, Mode::Bridge, Mode::Ground, Mode::Tunnel, Mode::Ground]);
        no_gaps(&c);
        assert_eq!(c.ground().gates.len(), 2);
        let s = c.survey()();
        assert!(s.notes.is_empty(), "{:?}", s.notes);
        let portals = s.bores.iter().flat_map(|b| &b.ends).filter(|e| matches!(e, Mouth::Portal { .. })).count();
        assert!(portals == 2 && s.bores.iter().flat_map(|b| &b.ends).all(|e| matches!(e, Mouth::Portal { .. } | Mouth::Open)));
        // Pillars stand in the river, and nowhere else.
        assert!(!s.posts.is_empty() && s.posts.iter().all(|p| p.ground < -10.0), "{:?}", s.posts.iter().map(|p| (to_world(p.spot.p), p.ground)).collect::<Vec<_>>());
        // Without the track, the land is as it was.
        assert!(c.undo());
        assert!(c.ground().tops.iter().all(|t| t.is_none()) && c.ground().land == bare.land);
        c.redo();
        no_gaps(&c);
    }

    #[test]
    fn what_a_piece_wishes_is_done() {
        for (wish, modes) in [(Wish::Shape, vec![Mode::Ground]), (Wish::Leave, vec![Mode::Ground, Mode::Tunnel, Mode::Ground])] {
            let mut c = City::default();
            dab(&mut c, 0.0, 0.0, 70.0, 20.0);
            lay(&mut c, -110.0, 0.0, 4, wish);
            assert_eq!(runs(&c), modes);
            no_gaps(&c);
        }
    }

    #[test]
    fn slopes_go_below_flat_land() {
        let mut c = City::default();
        let down = Kind::Straight { length: Len::Units(8.0), rise: -60.0 };
        let kinds = [down.clone(), down, straight(4.0)];
        let ids = c.apply(Command::Lay(kinds.into_iter().enumerate().map(|(i, k)| Laid::new(k, Own::new(), if i == 0 { On::Ground(DVec3::ZERO, 20.0) } else { On::Last })).collect())).unwrap();
        assert_eq!(runs(&c), [Mode::Ground, Mode::Tunnel]);
        no_gaps(&c);
        // Its end inside is closed, until it goes on.
        let closed = |c: &City| c.ground().built().0.iter().flat_map(|b| &b.ends).filter(|e| matches!(e, Mouth::Closed)).count();
        assert_eq!(closed(&c), 1);
        c.apply(Command::Lay(vec![Laid::new(straight(1.0), Own::from_iter([("land".to_string(), "shape".into())]), On::End(End(ids[2], 1)))])).unwrap();
        assert_eq!((closed(&c), c.ground().gates.len()), (0, 2));
        no_gaps(&c);
    }

    #[test]
    fn a_part_of_the_work_gives_the_same_as_all_of_it() {
        let mut c = City::default();
        let mut seed = 5u64;
        let mut dice = |n: i32| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((seed >> 33) % n as u64) as i32
        };
        for turn in 0..90 {
            let spot = Vec2::new((dice(300) - 150) as f32, (dice(300) - 150) as f32);
            if turn % 10 == 9 {
                c.undo();
            } else if turn % 3 == 0 {
                let on = c.solved().open.first().filter(|_| dice(3) > 0).map_or(On::Ground(c.onto(to_track(Vec3::new(spot.x, 0.0, spot.y))), dice(360) as f64), |e| On::End(*e));
                let kind = [straight(6.0), Kind::Curve { left: true, rise: 15.0 }, Kind::Station { length: Len::Units(4.0), sides: Sides::Left, platform: 40.0 }][dice(3) as usize].clone();
                _ = c.apply(Command::Lay(vec![Laid::new(kind, Own::new(), on)]));
            } else if turn % 7 == 0 {
                let id = c.track().pieces.first().map(|p| p.id);
                _ = c.apply(Command::Remove(id.into_iter().collect()));
            } else {
                dab(&mut c, spot.x, spot.y, 20.0 + dice(40) as f32, (dice(40) - 15) as f32);
            }
            let (part, all) = (c.ground(), Ground::new(c.ground().land(), c.track(), c.solved()));
            assert!(part.lines == all.lines && part.gates == all.gates, "{turn}");
            assert!(part.tops == all.tops, "{turn}");
            no_gaps_but_crossings(c.ground());
        }
        assert!(c.ground().tops.iter().flatten().count() > 3);
    }
    /// Heights stay sensible, whatever is built.
    fn no_gaps_but_crossings(g: &Ground) {
        assert!(g.tops.iter().flatten().all(|t| t.high.iter().all(|h| (-60.0..260.0).contains(h))));
    }

    /// Tunnels, walls and bridges are solid, and seen from the right side.
    #[test]
    fn what_is_built_faces_the_right_way() {
        let mut c = City::default();
        dab(&mut c, 60.0, 0.0, 80.0, 25.0);
        dab(&mut c, -80.0, 0.0, 30.0, -12.0);
        lay(&mut c, -150.0, 0.0, 6, Wish::Usual);
        let s = c.survey()();
        for skin in [track::skin::tunnels(&s.bores), track::skin::spans(&s.spans)] {
            assert!(skin.tris.len() > 20);
            for [a, b, c] in skin.tris.iter().map(|t| t.map(|i| i as usize)) {
                let n = (skin.at[b] - skin.at[a]).cross(skin.at[c] - skin.at[a]);
                assert!(n.length() < 1e-2 || n.normalize().dot(skin.normals[a]) > 0.5, "{:?}", skin.parts[a]);
            }
        }
        // Inside a tunnel, its walls look at the track.
        let skin = track::skin::tunnels(&s.bores);
        let inwards = |i: usize| {
            let p = skin.at[i].as_dvec3();
            let middle = s.bores.iter().flat_map(|b| &b.spots).map(|s| s.p + DVec3::Z * 30.0).min_by(|a, b| a.distance(p).total_cmp(&b.distance(p))).unwrap();
            (middle - p).dot(skin.normals[i].as_dvec3()) > 0.0
        };
        assert!((0..skin.at.len()).filter(|i| skin.parts[*i] == track::skin::Part::Lining).all(inwards));
    }
}
