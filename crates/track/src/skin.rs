//! What track looks like: triangles for a piece and for the pillars under it.
//! Light enough for a whole city, and not meant to be printed.

use crate::{Drive, Fields, Kind, LANE, Port, Post, Section, Sides, Solid, Spot, cross::Level, size};
use glam::{DVec2, DVec3, Vec3};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Part {
    Bed,
    Rail,
    Tie,
    Pillar,
    Platform,
    /// The edge of a platform, and the posts of its roof.
    Trim,
    Roof,
    /// What a buffer stop is painted with.
    Stop,
    /// The walls at the mouth of a tunnel.
    Stone,
    /// The inside of a tunnel.
    Lining,
    /// The sides of a bridge.
    Girder,
    /// The boards of a level crossing.
    Deck,
}

/// Triangles in millimetres, as seen from `from`.
#[derive(Clone, Debug, Default)]
pub struct Skin {
    pub from: DVec3,
    pub at: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    pub parts: Vec<Part>,
    pub tris: Vec<[u32; 3]>,
}

fn rect(x: [f64; 2], y: [f64; 2]) -> Vec<DVec2> {
    vec![DVec2::new(x[0], y[0]), DVec2::new(x[1], y[0]), DVec2::new(x[1], y[1]), DVec2::new(x[0], y[1])]
}

impl Skin {
    fn new(from: DVec3) -> Self {
        Self { from, ..Default::default() }
    }

    fn push(&mut self, p: DVec3, n: DVec3, part: Part) -> u32 {
        self.at.push((p - self.from).as_vec3());
        self.normals.push(n.as_vec3());
        self.parts.push(part);
        self.at.len() as u32 - 1
    }

    /// Draws an outline along the track. It goes counterclockwise, with x to
    /// the left and y up.
    fn sweep(&mut self, spots: &[Spot], outline: &[DVec2], part: Part) {
        let place = |s: &Spot, q: DVec2| s.at(q.x, q.y);
        for (i, a) in outline.iter().enumerate() {
            let b = outline[(i + 1) % outline.len()];
            let d = (b - a).normalize();
            let mut last: Option<[u32; 2]> = None;
            for s in spots {
                let n = s.left() * d.y - s.u * d.x;
                let now = [self.push(place(s, *a), n, part), self.push(place(s, b), n, part)];
                if let Some([p, q]) = last {
                    self.tris.extend([[p, q, now[0]], [q, now[1], now[0]]]);
                }
                last = Some(now);
            }
        }
        for (s, out) in [(&spots[0], -1.0), (&spots[spots.len() - 1], 1.0)] {
            let k: Vec<u32> = outline.iter().map(|q| self.push(place(s, *q), s.t * out, part)).collect();
            for w in k[1..].windows(2) {
                self.tris.push(if out > 0.0 { [k[0], w[0], w[1]] } else { [k[0], w[1], w[0]] });
            }
        }
    }

    /// A straight block along the track, so long to both sides of a spot.
    fn block(&mut self, s: &Spot, long: f64, outline: &[DVec2], part: Part) {
        let ends = [-long, long].map(|x| Spot { p: s.p + s.t * x, ..*s });
        self.sweep(&ends, outline, part);
    }
}

/// How wide the head of a rail is.
fn head(f: &Fields) -> f64 {
    (f.rail * 0.45).max(0.9)
}

/// A piece of track with its bed, sleepers and rails. Other sections than
/// flat-bottom rails get their own looks in a later stage.
pub fn piece(solid: &Solid) -> Skin {
    let mut out = Skin::new(solid.at);
    let f = &solid.fields;
    if f.is_road() {
        out.road(solid);
        return out;
    }
    if f.is_coaster() {
        out.coaster(solid);
        return out;
    }
    let (half, h) = (f.half(), f.height);
    let [low, high] = size::sleepers(f);
    let slope = (h * 0.6).min(f.width * 0.12);
    // A little into the ground, which only follows it from metre to metre.
    let bed = [DVec2::new(-half, -1.2), DVec2::new(half, -1.2), DVec2::new(half - slope, h), DVec2::new(slope - half, h)];
    let foot = if f.section == Section::Flat { high - 0.2 } else { h };
    let top = size::running(f).max(foot + 0.5);
    let side = (f.gauge + head(f)) / 2.0;
    let rail = rect([-head(f) / 2.0, head(f) / 2.0], [foot, top]);
    let tie = rect([f.width * 0.1 - half, half - f.width * 0.1], [low, high]);
    for r in solid.routes.iter().filter(|r| r.spots.len() > 1) {
        out.sweep(&r.spots, &bed, Part::Bed);
        for x in f.lanes_at().into_iter().flat_map(|x| [x - side, x + side]) {
            let moved: Vec<DVec2> = rail.iter().map(|p| *p + DVec2::X * x).collect();
            out.sweep(&r.spots, &moved, Part::Rail);
        }
        if f.ties > 0.0 {
            let l = r.length();
            let n = (l / f.ties).round().max(1.0) as usize;
            for i in 0..n {
                out.block(&r.spot(l * (i as f64 + 0.5) / n as f64), f.tie_width / 2.0, &tie, Part::Tie);
            }
        }
    }
    let Some(r) = solid.routes.first().filter(|r| r.spots.len() > 1) else { return out };
    match &solid.kind {
        Kind::Station { .. } if f.shed != crate::Shed::None => out.shed(r, f),
        Kind::Station { sides, platform, .. } => {
            for k in [(*sides != Sides::Right).then_some(1.0), (*sides != Sides::Left).then_some(-1.0)].into_iter().flatten() {
                out.platform(r, f, k, *platform);
            }
        }
        Kind::Buffer { .. } => {
            for x in f.lanes_at() {
                let s = r.spot(r.length() - 5.0);
                for y in [x - side, x + side] {
                    out.block(&s, 1.5, &rect([y - 1.5, y + 1.5], [foot, top + 9.0]), Part::Trim);
                }
                let front = Spot { p: s.p - s.t * 2.5, ..s };
                out.block(&front, 1.2, &rect([x - side - 5.0, x + side + 5.0], [top + 5.0, top + 10.0]), Part::Stop);
            }
        }
        _ => {}
    }
    out
}

impl Skin {
    /// Two tubes over a spine, flat rails over a box, or beams of wood.
    fn coaster(&mut self, solid: &Solid) {
        let f = &solid.fields;
        let (side, mid, h, thick) = (f.gauge / 2.0, size::rail_middle(f), f.height, f.rail / 2.0);
        let round = |x: f64, y: f64, r: f64, n: usize| (0..n).map(|i| DVec2::new(x, y) + DVec2::from_angle(std::f64::consts::TAU * (i as f64 + 0.5) / n as f64) * r).collect::<Vec<_>>();
        for r in solid.routes.iter().filter(|r| r.spots.len() > 1) {
            let l = r.length();
            let places = |every: f64| {
                let n = (l / every).round().max(1.0) as usize;
                (0..n).map(move |i| r.spot(l * (i as f64 + 0.5) / n as f64))
            };
            for x in f.lanes_at() {
                match f.section {
                    Section::Wooden => {
                        for k in [x - side, x + side] {
                            self.sweep(&r.spots, &rect([k - 1.8, k + 1.8], [0.0, h]), Part::Bed);
                            self.sweep(&r.spots, &rect([k - 1.3, k + 1.3], [h - 0.1, h + 0.8]), Part::Rail);
                        }
                    }
                    Section::Box => {
                        self.sweep(&r.spots, &rect([x - 3.5, x + 3.5], [0.0, h]), Part::Bed);
                        for k in [x - side, x + side] {
                            self.sweep(&r.spots, &rect([k - 1.5, k + 1.5], [mid - f.rail * 0.4, mid + f.rail * 0.4]), Part::Rail);
                        }
                    }
                    _ => {
                        self.sweep(&r.spots, &round(x, h / 2.0, h / 2.0, 8), Part::Bed);
                        for k in [x - side, x + side] {
                            self.sweep(&r.spots, &round(k, mid, thick, 6), Part::Rail);
                        }
                    }
                }
                let tie = if f.section == Section::Wooden {
                    rect([x - side - 4.0, x + side + 4.0], [h * 0.25, h * 0.6])
                } else {
                    vec![DVec2::new(x - 1.6, h * 0.6), DVec2::new(x + 1.6, h * 0.6), DVec2::new(x + side, mid - 0.6), DVec2::new(x + side, mid + 0.4), DVec2::new(x - side, mid + 0.4), DVec2::new(x - side, mid - 0.6)]
                };
                if f.ties > 0.0 {
                    places(f.ties).for_each(|s| self.block(&s, 0.7, &tie, Part::Tie));
                }
                let top = if f.section == Section::Wooden { h } else { mid };
                match f.drive {
                    Drive::None => {}
                    Drive::Lift => self.sweep(&r.spots, &rect([x - 1.0, x + 1.0], [top - 0.4, top + 1.2]), Part::Girder),
                    Drive::Brakes => places(14.0).for_each(|s| [-3.0, 3.0].iter().for_each(|k| self.block(&s, 5.0, &rect([x + k - 0.6, x + k + 0.6], [top - 0.6, top + 2.6]), Part::Stop))),
                    Drive::Launch => places(9.0).for_each(|s| self.block(&s, 3.2, &rect([x - 2.6, x + 2.6], [top - 0.4, top + 1.4]), Part::Roof)),
                }
            }
            if f.drive == Drive::Lift {
                // Steps beside the chain, with something to hold on to.
                let a = f.half() + 3.0;
                self.sweep(&r.spots, &rect([-a - 8.0, -a], [h * 0.4, h * 0.4 + 1.0]), Part::Deck);
                self.sweep(&r.spots, &rect([-a - 8.0, -a - 7.2], [h + 9.5, h + 10.5]), Part::Trim);
                places(24.0).for_each(|s| self.block(&s, 0.5, &rect([-a - 8.0, -a - 7.2], [h * 0.4, h + 10.0]), Part::Trim));
            }
        }
        if let (Kind::Station { sides, platform, .. }, Some(r)) = (&solid.kind, solid.routes.first().filter(|r| r.spots.len() > 1)) {
            for k in [(*sides != Sides::Right).then_some(1.0), (*sides != Sides::Left).then_some(-1.0)].into_iter().flatten() {
                self.platform(r, f, k, *platform);
            }
        }
    }
}

/// How far a platform stays away from the middle of the track, and how high it
/// is over the rails.
const PLATFORM: [f64; 2] = [16.0, 6.5];

impl Skin {
    /// A platform on one side, with a roof over the middle of it.
    fn platform(&mut self, r: &crate::Route, f: &Fields, k: f64, wide: f64) {
        let near = (f.half() - f.width / 2.0 + PLATFORM[0]).max(f.half() - 2.0);
        let y = size::running(f) + PLATFORM[1];
        let l = r.length();
        let across = |a: f64, b: f64, low: f64, high: f64| {
            let (a, b) = (k * (near + a), k * (near + b));
            rect([a.min(b), a.max(b)], [low, high])
        };
        let long = |s: &mut Self, from: f64, to: f64, outline: &[DVec2], part: Part| s.sweep(&r.part(from, to), outline, part);
        long(self, 0.0, l, &across(1.5, wide, 0.0, y), Part::Platform);
        long(self, 0.0, l, &across(0.0, 1.5, 0.0, y + 0.3), Part::Trim);
        if wide < 14.0 || l < 60.0 {
            return;
        }
        let (from, to) = (l * 0.2, l * 0.8);
        long(self, from, to, &across(3.0, wide - 1.0, y + 34.0, y + 36.5), Part::Roof);
        let n = ((to - from) / 60.0).round().max(1.0) as usize;
        for i in 0..=n {
            let s = r.spot(from + 4.0 + (to - from - 8.0) * i as f64 / n as f64);
            self.block(&s, 1.2, &across(wide * 0.6, wide * 0.6 + 2.4, y, y + 34.0), Part::Trim);
        }
    }
}

impl Skin {
    /// A long building that trains go through. Its sides are open in the middle,
    /// so that the train in it can be seen.
    fn shed(&mut self, r: &crate::Route, f: &Fields) {
        let factory = f.shed == crate::Shed::Factory;
        let (y, l) = (size::running(f), r.length());
        let near = (f.half() - f.width / 2.0 + PLATFORM[0]).max(f.half()) + 3.0;
        let wall = if factory { Part::Stone } else { Part::Tie };
        let (low, high) = if factory { (y + 13.0, y + 50.0) } else { (y + 9.0, y + 44.0) };
        let inner = r.part(l * 0.02, l * 0.98);
        for k in [-1.0, 1.0] {
            let side = |a: f64, b: f64, from: f64, to: f64| { let (a, b) = (k * (near + a), k * (near + b)); rect([a.min(b), a.max(b)], [from, to]) };
            self.sweep(&inner, &side(0.0, 3.0, 0.0, low), wall);
            self.sweep(&inner, &side(-0.5, 3.5, low, low + 1.5), Part::Trim);
            self.sweep(&inner, &side(0.0, 3.0, high - 8.0, high), wall);
            let n = (l / 55.0).round().max(1.0) as usize;
            for i in 0..=n {
                self.block(&r.spot(l * 0.02 + 2.0 + (l * 0.96 - 4.0) * i as f64 / n as f64), 2.0, &side(-0.4, 3.4, low, high - 8.0), Part::Trim);
            }
        }
        let wide = near + 6.0;
        if factory {
            // A flat roof with windows on top, and two chimneys beside it.
            self.sweep(&r.part(0.0, l), &rect([-wide, wide], [high, high + 3.0]), Part::Roof);
            let n = (l / 80.0).round().max(1.0) as usize;
            for i in 0..n {
                self.block(&r.spot(l * (i as f64 + 0.5) / n as f64), 13.0, &[DVec2::new(-near * 0.8, high + 3.0), DVec2::new(near * 0.8, high + 3.0), DVec2::new(0.0, high + 14.0)], Part::Trim);
            }
            for at in [0.2, 0.36] {
                let s = r.spot(l * at);
                self.block(&s, 4.5, &rect([near + 4.0, near + 13.0], [0.0, high + 34.0]), Part::Stone);
                self.block(&s, 5.2, &rect([near + 3.3, near + 13.7], [high + 34.0, high + 38.0]), Part::Stop);
            }
        } else {
            self.sweep(&r.part(0.0, l), &[DVec2::new(-wide, high), DVec2::new(wide, high), DVec2::new(0.0, high + 15.0)], Part::Roof);
        }
    }
}

/// How far a road goes into the ground.
const DEEP: f64 = -1.2;
/// How thick lines on a road are.
const LINE: f64 = 0.4;

impl Skin {
    fn road(&mut self, solid: &Solid) {
        let f = &solid.fields;
        if let Kind::Meet { .. } = solid.kind {
            return self.meet(solid);
        }
        let (kerb, half, h) = (f.kerb(), f.half(), f.height);
        for r in solid.routes.iter().filter(|r| r.spots.len() > 1) {
            self.sweep(&r.spots, &rect([-kerb, kerb], [DEEP, h]), Part::Bed);
            for k in [-1.0, 1.0] {
                self.sweep(&r.spots, &rect([(k * kerb).min(k * half), (k * kerb).max(k * half)], [DEEP, h + f.rail]), Part::Rail);
            }
            let l = r.length();
            let mut dashes = |x: f64| {
                let n = (l / 48.0).round().max(1.0);
                for i in 0..n as usize {
                    let at = l / n * (i as f64 + 0.5);
                    self.sweep(&r.part((at - 11.0).max(0.0), (at + 11.0).min(l)), &rect([x - 0.9, x + 0.9], [h - LINE, h + LINE]), Part::Tie);
                }
            };
            if f.cars == 1 {
                dashes(0.0);
            } else {
                for i in 1..f.cars {
                    dashes(LANE * i as f64);
                    dashes(-LANE * i as f64);
                }
                for x in [-2.0, 2.0] {
                    self.sweep(&r.spots, &rect([x - 0.8, x + 0.8], [h - LINE, h + LINE]), Part::Tie);
                }
            }
        }
    }

    /// A flat top with corners against the clock, all of them seen from `mid`.
    fn fan(&mut self, mid: DVec3, around: &[DVec3], part: Part) {
        let m = self.push(mid, DVec3::Z, part);
        let k: Vec<u32> = around.iter().map(|p| self.push(*p, DVec3::Z, part)).collect();
        self.tris.extend(k.windows(2).map(|w| [m, w[0], w[1]]));
    }

    fn meet(&mut self, solid: &Solid) {
        let f = &solid.fields;
        let (kerb, half, h) = (f.kerb(), f.half(), f.height);
        let across = solid.routes[0].spot(solid.routes[0].length() / 2.0);
        let (mid, long) = (across.p, solid.routes[0].length() / 2.0);
        let (x, y) = (across.t, across.left());
        let place = |p: DVec2| mid + x * p.x + y * p.y;
        // Around it against the clock, from the arm ahead: a round corner
        // between two arms, and a straight side where there is none.
        let arm = |k: usize| k % 4 != 1 || solid.centers.len() > 3;
        let turned = |v: DVec2, k: usize| DVec2::from_angle(std::f64::consts::FRAC_PI_2 * k as f64).rotate(v);
        let mut edge: Vec<DVec3> = vec![];
        for k in 0..4 {
            if arm(k) && arm(k + 1) {
                // Around the corner of the square, with the clock.
                let r = long - kerb;
                let spots: Vec<Spot> = (0..=10)
                    .map(|i| {
                        let v = DVec2::from_angle(-std::f64::consts::FRAC_PI_2 * (1.0 + i as f64 / 10.0));
                        let (at, t) = (turned(DVec2::splat(long) + v * r, k), turned(v.perp(), k) * -1.0);
                        Spot { p: place(at), t: x * t.x + y * t.y, u: DVec3::Z, s: 0.0 }
                    })
                    .collect();
                // Its pavement is to the right, on the side of the corner.
                edge.extend(spots.iter().map(|s| s.p + DVec3::Z * h));
                self.sweep(&spots, &rect([kerb - half, 0.0], [DEEP, h + f.rail]), Part::Rail);
            } else if arm(k) {
                // Along the side that has no arm. That arm would be next.
                let ends = [DVec2::new(long, kerb), DVec2::new(-long, kerb)].map(|p| turned(p, k));
                let t = turned(-DVec2::X, k);
                let spots = ends.map(|p| Spot { p: place(p), t: x * t.x + y * t.y, u: DVec3::Z, s: 0.0 });
                edge.extend(spots.iter().map(|s| s.p + DVec3::Z * h));
                self.sweep(&spots, &rect([kerb - half, 0.0], [DEEP, h + f.rail]), Part::Rail);
            }
        }
        edge.push(edge[0]);
        self.fan(mid + DVec3::Z * h, &edge, Part::Bed);
        // Where people walk over the road.
        for p in &solid.centers {
            let s = Spot { p: p.pos - p.dir() * 9.0, t: p.dir(), u: DVec3::Z, s: 0.0 };
            let n = (kerb * 2.0 / 9.0).floor() as usize;
            for i in 0..n {
                let at = (i as f64 + 0.5 - n as f64 / 2.0) * 9.0;
                self.block(&s, 6.5, &rect([at - 2.3, at + 2.3], [h - LINE, h + LINE]), Part::Tie);
            }
        }
    }
}

/// Round ends for roads that go nowhere, to turn back.
pub fn caps(all: &[(Port, Fields)]) -> Skin {
    let mut out = Skin::new(DVec3::ZERO);
    for (p, f) in all {
        let (t, left) = (p.dir().with_z(0.0).normalize_or(DVec3::X), DVec3::Z.cross(p.dir()).normalize_or(DVec3::Y));
        // From its right side around to its left one.
        let spots: Vec<Spot> = (0..=20)
            .map(|i| {
                let (s, c) = (std::f64::consts::PI * (i as f64 / 20.0 - 0.5)).sin_cos();
                Spot { p: p.pos + (t * c + left * s) * f.kerb(), t: left * c - t * s, u: DVec3::Z, s: 0.0 }
            })
            .collect();
        out.sweep(&spots, &rect([f.kerb() - f.half(), 0.0], [-12.0, f.height + f.rail]), Part::Rail);
        let edge: Vec<DVec3> = spots.iter().map(|s| s.p + DVec3::Z * f.height).collect();
        out.fan(p.pos + DVec3::Z * f.height, &edge, Part::Bed);
    }
    out
}

/// The boards that take a road over rails, and the posts of its barriers.
pub fn decks(all: &[Level]) -> Skin {
    let mut out = Skin::new(DVec3::ZERO);
    for l in all.iter().filter(|l| !matches!(l.road.kind, Kind::Meet { .. })) {
        let f = &l.road.fields;
        out.sweep(&l.deck(), &rect([-f.half() + 0.4, f.half() - 0.4], [DEEP, f.height - 0.3]), Part::Deck);
        for s in barriers(l) {
            out.block(&s, 1.6, &rect([-1.6, 1.6], [0.0, 20.0]), Part::Trim);
        }
    }
    out
}

/// Where the barriers of a level crossing stand: one on the right of each way
/// up to it, looking ahead.
pub fn barriers(l: &Level) -> [Spot; 2] {
    let r = &l.road.routes[l.route];
    let side = l.road.fields.kerb() + 4.0;
    let (a, b) = (r.spot((l.from - 2.0).max(0.0)), r.spot((l.to + 2.0).min(r.length())));
    let up = |s: Spot, k: f64| Spot { p: s.at(-side * k, l.road.fields.height), t: (s.t * k).with_z(0.0).normalize_or(DVec3::X), u: DVec3::Z, s: s.s };
    [up(a, 1.0), up(b, -1.0)]
}

/// Pillars go a little into the ground, because it is not even.
const FOOT: f64 = -8.0;

/// Pillars from the ground up to the track, so wide.
pub fn pillars(posts: &[Post], wide: f64) -> Skin {
    let mut out = Skin::new(DVec3::ZERO);
    for p in posts {
        let s = &p.spot;
        // They stand upright, however the track leans.
        let ahead = DVec3::new(s.t.x, s.t.y, 0.0).normalize_or(DVec3::X);
        let up = Spot { p: DVec3::new(s.p.x, s.p.y, p.ground), t: ahead, u: DVec3::Z, s: 0.0 };
        let top = s.p.z - p.ground + 0.3;
        if p.apart > 0.0 {
            for x in [-p.apart, p.apart] {
                out.block(&up, wide / 2.0, &rect([x - wide / 2.0, x + wide / 2.0], [FOOT, top]), Part::Pillar);
            }
            out.block(&up, wide / 2.0, &rect([-p.apart, p.apart], [top - wide * 0.8, top]), Part::Pillar);
        } else {
            out.block(&up, wide / 2.0, &rect([-wide * 0.8, wide * 0.8], [FOOT, top]), Part::Pillar);
        }
    }
    out
}

/// Along a bridge, below and beside its bed.
pub struct Span {
    pub spots: Vec<Spot>,
    pub half: f64,
    pub height: f64,
    /// Where ways meet, its sides would stand in the middle of others.
    pub sides: bool,
}

pub fn spans(all: &[Span]) -> Skin {
    let mut out = Skin::new(DVec3::ZERO);
    for s in all {
        out.sweep(&s.spots, &rect([0.6 - s.half, s.half - 0.6], [-5.0, -0.2]), Part::Girder);
        for k in [1.0, -1.0].into_iter().filter(|_| s.sides) {
            let (a, b) = (k * (s.half - 0.4), k * (s.half + 1.4));
            out.sweep(&s.spots, &rect([a.min(b), a.max(b)], [-7.0, s.height + 5.0]), Part::Girder);
        }
    }
    out
}

/// How high tunnels are inside.
pub const BORE: f64 = 62.0;
/// The upper corners of a tunnel.
const CORNER: f64 = 14.0;
/// Half of how thick the wall at a mouth is. It hides where the land is cut.
const WALL: f64 = 18.0;

/// A tunnel along some track.
pub struct Bore {
    pub spots: Vec<Spot>,
    pub half: f64,
    pub ends: [Mouth; 2],
}

pub enum Mouth {
    /// It goes on in the next piece.
    Open,
    /// The track ends inside.
    Closed,
    /// The next piece has a tunnel that is only half this wide.
    Narrower(f64),
    /// A wall around it, so tall, and on both sides so far from the middle and
    /// so tall there. The first one is where the right hand is on the way in.
    Portal { tall: f64, plus: [f64; 2], minus: [f64; 2] },
}

/// The inside of tunnels, and the walls around their mouths.
pub fn tunnels(all: &[Bore]) -> Skin {
    let mut out = Skin::new(DVec3::ZERO);
    // Tunnels stand upright, however the track leans.
    let upright = |s: &Spot| {
        let t = s.t.normalize_or(DVec3::X);
        Spot { u: (DVec3::Z - t * t.z).normalize_or(DVec3::Z), t, ..*s }
    };
    let spots: Vec<Vec<Spot>> = all.iter().map(|b| b.spots.iter().map(upright).collect()).collect();
    let box_of = |s: &[Spot], room: f64| s.iter().fold((DVec3::MAX, DVec3::MIN), |(a, b), s| (a.min(s.p - room), b.max(s.p + room)));
    let boxes: Vec<(DVec3, DVec3)> = all.iter().zip(&spots).map(|(b, s)| box_of(s, b.half + 5.0)).collect();
    for (i, b) in all.iter().enumerate() {
        let h = b.half;
        let outline = [DVec2::new(-h, -0.3), DVec2::new(-h, BORE - CORNER), DVec2::new(CORNER - h, BORE), DVec2::new(h - CORNER, BORE), DVec2::new(h, BORE - CORNER), DVec2::new(h, -0.3)];
        // Where another tunnel branches off, there is no wall between them.
        let near: Vec<usize> = (0..all.len()).filter(|j| *j != i && boxes[*j].0.cmple(boxes[i].1).all() && boxes[*j].1.cmpge(boxes[i].0).all()).collect();
        let clear = |p: DVec3| {
            near.iter().any(|j| {
                spots[*j].windows(2).any(|w| {
                    let d = (w[1].p - w[0].p).truncate();
                    let k = ((p - w[0].p).truncate().dot(d) / d.length_squared().max(1e-9)).clamp(0.0, 1.0);
                    let at = w[0].p.lerp(w[1].p, k);
                    let end = (k == 0.0 || k == 1.0) && (p - at).truncate().dot(d).abs() > 1e-6 * d.length();
                    !end && p.truncate().distance(at.truncate()) < all[*j].half - 1.5 && p.z > at.z - 1.0 && p.z < at.z + BORE - 1.0
                })
            })
        };
        for k in 0..outline.len() {
            let (a, c) = (outline[k], outline[(k + 1) % outline.len()]);
            let d = (c - a).normalize();
            for w in spots[i].windows(2) {
                let corners = [w[0].at(a.x, a.y), w[0].at(c.x, c.y), w[1].at(a.x, a.y), w[1].at(c.x, c.y)];
                if clear(corners.iter().sum::<DVec3>() / 4.0) {
                    continue;
                }
                let n = |s: &Spot| s.left() * d.y - s.u * d.x;
                let v = [out.push(corners[0], n(&w[0]), Part::Lining), out.push(corners[1], n(&w[0]), Part::Lining), out.push(corners[2], n(&w[1]), Part::Lining), out.push(corners[3], n(&w[1]), Part::Lining)];
                out.tris.extend([[v[0], v[1], v[2]], [v[1], v[3], v[2]]]);
            }
        }
        for (end, s, into) in [(&b.ends[0], spots[i][0], 1.0), (&b.ends[1], spots[i][spots[i].len() - 1], -1.0)] {
            match *end {
                Mouth::Open => {}
                Mouth::Closed => out.block(&Spot { p: s.p - s.t * into, ..s }, 1.0, &rect([-h - 1.0, h + 1.0], [-1.0, BORE + 1.0]), Part::Stone),
                Mouth::Narrower(to) => {
                    for k in [1.0, -1.0] {
                        let (a, b) = (k * (to - 0.2), k * (h + 1.0));
                        out.block(&s, 1.0, &rect([a.min(b), a.max(b)], [-1.0, BORE + 1.0]), Part::Stone);
                    }
                }
                Mouth::Portal { tall, plus, minus } => {
                    // The wall stands upright too.
                    let t = DVec3::new(s.t.x, s.t.y, 0.0).normalize_or(DVec3::X);
                    let s = Spot { t, u: DVec3::Z, ..s };
                    // Left of the track is x here.
                    let (left, right) = if into > 0.0 { (minus, plus) } else { (plus, minus) };
                    for (k, [wide, end]) in [(1.0, left), (-1.0, right)] {
                        if wide > h + 1.0 {
                            let foot = (h + 22.0).min(wide);
                            let mut side = vec![DVec2::new(k * h, -WALL), DVec2::new(k * foot, -WALL), DVec2::new(k * wide, end.min(tall)), DVec2::new(k * h, tall)];
                            if k < 0.0 {
                                side.reverse();
                            }
                            out.block(&s, WALL, &side, Part::Stone);
                        }
                        let mut corner = vec![DVec2::new(k * h, BORE - CORNER), DVec2::new(k * h, BORE), DVec2::new(k * (h - CORNER), BORE)];
                        if k < 0.0 {
                            corner.reverse();
                        }
                        out.block(&s, WALL, &corner, Part::Stone);
                    }
                    out.block(&s, WALL, &rect([-h, h], [BORE, tall]), Part::Stone);
                    out.block(&s, WALL, &rect([-h, h], [-WALL, -0.2]), Part::Stone);
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Attach, End, Kind, Len, System, Track};

    /// The volume inside the triangles. Only right if all of them face outwards.
    fn volume(s: &Skin) -> f64 {
        s.tris.iter().map(|t| t.map(|i| s.at[i as usize].as_dvec3())).map(|[a, b, c]| a.dot(b.cross(c)) / 6.0).sum()
    }

    fn track() -> Track {
        let mut t = Track::new(System::Model);
        let a = t.add(Kind::Straight { length: Len::Units(4.0), rise: 60.0 }, None, DVec3::new(500.0, -200.0, 0.0), 30.0);
        t.add(Kind::Curve { left: true, rise: 0.0 }, Some(Attach { to: End(a, 1), mine: 0 }), DVec3::ZERO, 0.0);
        t
    }

    #[test]
    fn all_sides_face_outwards() {
        let t = track();
        for p in &t.solve().pieces {
            let s = piece(p);
            assert!(s.at.len() == s.normals.len() && s.at.len() == s.parts.len());
            assert!(volume(&s) > p.routes[0].length() * p.fields.width * p.fields.height * 0.7);
            for [a, b, c] in s.tris.iter().map(|t| t.map(|i| i as usize)) {
                let n = (s.at[b] - s.at[a]).cross(s.at[c] - s.at[a]);
                // Slivers have no direction worth checking.
                assert!(n.length() < 1e-2 || n.normalize().dot(s.normals[a]) > 0.5, "{:?}: {n} {}", s.parts[a], s.normals[a]);
            }
        }
    }

    #[test]
    fn stations_and_buffers_are_solid() {
        let mut t = Track::new(System::Model);
        let a = t.add(Kind::Station { length: Len::Units(2.0), sides: Sides::Both, platform: 40.0 }, None, DVec3::ZERO, 20.0);
        t.add(Kind::Buffer { length: Len::Units(0.25) }, Some(Attach { to: End(a, 1), mine: 0 }), DVec3::ZERO, 0.0);
        let solved = t.solve();
        for (p, part) in solved.pieces.iter().zip([Part::Roof, Part::Stop]) {
            let s = piece(p);
            assert!(s.parts.contains(&part));
            for [a, b, c] in s.tris.iter().map(|t| t.map(|i| i as usize)) {
                let n = (s.at[b] - s.at[a]).cross(s.at[c] - s.at[a]);
                assert!(n.length() < 1e-2 || n.normalize().dot(s.normals[a]) > 0.5);
            }
        }
    }

    #[test]
    fn roads_face_outwards() {
        let own = |n: u32| crate::Own::from_iter([("cars".to_string(), n.into())]);
        for (n, units) in [(1, 1.0), (2, 1.75)] {
            let mut t = Track::new(System::Model);
            let kinds = [Kind::Straight { length: Len::Units(2.0), rise: 20.0 }, Kind::Meet { length: Len::Units(units), arms: 3 }, Kind::Meet { length: Len::Units(units), arms: 4 }];
            let ids: Vec<u32> = kinds.into_iter().enumerate().map(|(i, k)| t.add(k, None, DVec3::Y * 900.0 * i as f64, 25.0)).collect();
            ids.iter().for_each(|id| t.piece_mut(*id).unwrap().own = own(n));
            t.check().unwrap();
            let solved = t.solve();
            assert_eq!(solved.open.len(), 2 + 3 + 4);
            let ends: Vec<_> = solved.open.iter().map(|e| (solved.port(*e).unwrap(), Fields::road(n))).collect();
            let skins: Vec<Skin> = solved.pieces.iter().map(|p| piece(p)).chain([caps(&ends)]).collect();
            for s in &skins {
                for [a, b, c] in s.tris.iter().map(|t| t.map(|i| i as usize)) {
                    let n = (s.at[b] - s.at[a]).cross(s.at[c] - s.at[a]);
                    assert!(n.length() < 1e-2 || n.normalize().dot(s.normals[a]) > 0.4, "{:?}: {n} {}", s.parts[a], s.normals[a]);
                }
            }
        }
    }

    #[test]
    fn nothing_hangs_in_the_air() {
        let t = track();
        let solved = t.solve();
        let (posts, _) = t.posts(&solved);
        assert!(posts.len() > 4);
        let p = pillars(&posts, t.supports.size);
        assert!(volume(&p) > 0.0 && p.at.iter().any(|q| q.z < 0.0));
    }
}
