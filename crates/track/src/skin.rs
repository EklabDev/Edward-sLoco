//! What track looks like: triangles for a piece and for the pillars under it.
//! Light enough for a whole city, and not meant to be printed.

use crate::{Fields, Kind, Post, Section, Sides, Solid, Spot, size};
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
    /// the left and y up. Low track gets sides that reach the ground.
    fn sweep(&mut self, spots: &[Spot], outline: &[DVec2], part: Part) {
        let place = |s: &Spot, q: DVec2| {
            let mut p = s.at(q.x, q.y);
            if q.y <= 0.0 && s.p.z < size::LOWEST {
                p.z = p.z.min(0.0);
            }
            p
        };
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
    let (half, h) = (f.half(), f.height);
    let [low, high] = size::sleepers(f);
    let slope = (h * 0.6).min(f.width * 0.12);
    let bed = [DVec2::new(-half, 0.0), DVec2::new(half, 0.0), DVec2::new(half - slope, h), DVec2::new(slope - half, h)];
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

/// Pillars from the ground up to the track, so wide.
pub fn pillars(posts: &[Post], wide: f64) -> Skin {
    let mut out = Skin::new(DVec3::ZERO);
    for p in posts {
        let s = &p.spot;
        // They stand upright, however the track leans.
        let ahead = DVec3::new(s.t.x, s.t.y, 0.0).normalize_or(DVec3::X);
        let up = Spot { p: DVec3::new(s.p.x, s.p.y, 0.0), t: ahead, u: DVec3::Z, s: 0.0 };
        let top = s.p.z + 0.3;
        if p.apart > 0.0 {
            for x in [-p.apart, p.apart] {
                out.block(&up, wide / 2.0, &rect([x - wide / 2.0, x + wide / 2.0], [0.0, top]), Part::Pillar);
            }
            out.block(&up, wide / 2.0, &rect([-p.apart, p.apart], [top - wide * 0.8, top]), Part::Pillar);
        } else {
            out.block(&up, wide / 2.0, &rect([-wide * 0.8, wide * 0.8], [0.0, top]), Part::Pillar);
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
    fn nothing_hangs_in_the_air() {
        let t = track();
        let solved = t.solve();
        // Where it is too low for pillars, the bed reaches down.
        let s = piece(&solved.pieces[0]);
        assert!(s.at.iter().any(|p| p.z == 0.0) && s.at.iter().all(|p| p.z >= 0.0));
        let (posts, _) = t.posts(&solved);
        assert!(posts.len() > 4);
        let p = pillars(&posts, t.supports.size);
        assert!(volume(&p) > 0.0 && p.at.iter().any(|q| q.z == 0.0));
    }
}
