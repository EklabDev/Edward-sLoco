//! Where roads cross railways. Nobody lays these: they are wherever a road and
//! rails cross at the same height.

use crate::{Kind, Note, Solid, Solved, Spot, size};
use glam::{DVec2, DVec3};
use std::sync::Arc;

/// How much further than the rails a car has to stay away.
const ROOM: f64 = 10.0;
/// Crossings nearer to each other than this are one.
const NEAR: f64 = 100.0;
/// How long the ramps up to the rails are.
pub const RAMP: f64 = 34.0;
/// Rails and road can differ this much in height.
const STEP: f64 = 3.0;

/// A level crossing: a part of a road that has to be free for trains.
#[derive(Clone, Debug, PartialEq)]
pub struct Level {
    pub road: Arc<Solid>,
    pub route: usize,
    /// Along the road.
    pub from: f64,
    pub to: f64,
    /// Where the rails are: piece, route, and how far along it.
    pub rails: Vec<(u32, usize, f64)>,
    /// How much higher than the road the rails are.
    pub rise: f64,
}

impl Level {
    /// How much higher than its road a place on the crossing is.
    pub fn lift(&self, s: f64) -> f64 {
        let k = (1.0 - (self.from - s).max(s - self.to) / RAMP).clamp(0.0, 1.0);
        self.rise * k * k * (3.0 - 2.0 * k)
    }
    /// The road from one ramp to the other.
    pub fn deck(&self) -> Vec<Spot> {
        let r = &self.road.routes[self.route];
        let (a, b) = ((self.from - RAMP).max(0.0), (self.to + RAMP).min(r.length()));
        let n = ((b - a) / 5.0).ceil().max(1.0) as usize;
        (0..=n).map(|i| a + (b - a) * i as f64 / n as f64).map(|s| { let q = r.spot(s); Spot { p: q.p + q.u * self.lift(s), ..q } }).collect()
    }
}

/// All level crossings, and what is wrong with others.
pub fn levels(solved: &Solved) -> (Vec<Level>, Vec<Note>) {
    let (mut out, mut notes): (Vec<Level>, Vec<Note>) = (vec![], vec![]);
    let around = |p: &Solid| p.routes.iter().flat_map(|r| &r.spots).fold((DVec3::MAX, DVec3::MIN), |(a, b), s| (a.min(s.p), b.max(s.p)));
    // The train of a roller coaster cannot stop for cars, nor cars see it.
    let (roads, rails): (Vec<_>, Vec<_>) = solved.pieces.iter().filter(|p| !p.fields.is_coaster()).partition(|p| p.fields.is_road());
    if roads.is_empty() || rails.is_empty() {
        return (out, notes);
    }
    let rails: Vec<_> = rails.into_iter().map(|p| (p, around(p))).collect();
    let mut say = |p: &Solid, text: &str| {
        if !notes.iter().any(|n: &Note| n.piece == Some(p.id) && n.text == text) {
            notes.push(Note { piece: Some(p.id), text: text.into() });
        }
    };
    for road in roads {
        let (low, high) = around(road);
        let near: Vec<_> = rails.iter().filter(|(_, (a, b))| a.cmple(high + size::LOWEST).all() && b.cmpge(low - size::LOWEST).all()).map(|r| r.0).collect();
        for (i, r) in road.routes.iter().enumerate() {
            let mut found: Vec<Level> = vec![];
            for rail in &near {
                for (j, q) in rail.routes.iter().enumerate() {
                    for (a, b) in meet(&r.spots, &q.spots) {
                        let (a, b) = (r.spot(a), q.spot(b));
                        let step = (a.p.z - b.p.z).abs();
                        if step > size::LOWEST * 2.0 {
                            continue;
                        }
                        let sine = a.t.truncate().normalize_or(DVec2::X).perp_dot(b.t.truncate().normalize_or(DVec2::Y)).abs();
                        if step > STEP {
                            say(road, "It crosses rails that are a little higher or lower. Bring both to the same height for a level crossing.");
                        } else if sine < 0.5 {
                            say(road, "It crosses rails at too flat an angle for a level crossing.");
                        } else if matches!(road.kind, Kind::Meet { .. }) {
                            say(road, "Rails run through this junction. A level crossing needs a road without one.");
                        }
                        // The corners of a wide road get to the rails first.
                        let lean = (1.0 - sine * sine).sqrt() / sine;
                        let wide = rail.fields.half() / sine.max(0.3) + road.fields.half() * lean.min(2.0) + ROOM;
                        found.push(Level { road: road.clone(), route: i, from: a.s - wide, to: a.s + wide, rails: vec![(rail.id, j, b.s)], rise: size::running(&rail.fields) + b.p.z - a.p.z - road.fields.height });
                    }
                }
            }
            found.sort_by(|a, b| a.from.total_cmp(&b.from));
            for f in found {
                match out.last_mut().filter(|l| Arc::ptr_eq(&l.road, road) && l.route == i && f.from - l.to < NEAR) {
                    Some(l) => {
                        (l.to, l.rise) = (l.to.max(f.to), l.rise.max(f.rise));
                        l.rails.extend(f.rails);
                    }
                    None => out.push(f),
                }
            }
        }
    }
    (out, notes)
}

/// Where two lines cross, as seen from above: how far along each of them.
fn meet(a: &[Spot], b: &[Spot]) -> Vec<(f64, f64)> {
    let mut out: Vec<(f64, f64)> = vec![];
    for p in a.windows(2) {
        let (o, d) = (p[0].p.truncate(), (p[1].p - p[0].p).truncate());
        let (low, high) = (o.min(o + d), o.max(o + d));
        for q in b.windows(2) {
            let (e, f) = (q[0].p.truncate(), q[1].p.truncate());
            if e.min(f).cmpgt(high).any() || e.max(f).cmplt(low).any() {
                continue;
            }
            let (g, w) = (f - e, d.perp_dot(f - e));
            if w.abs() < 1e-9 {
                continue;
            }
            let (s, t) = ((e - o).perp_dot(g) / w, (e - o).perp_dot(d) / w);
            if (0.0..=1.0).contains(&s) && (0.0..=1.0).contains(&t) {
                let new = (p[0].s + (p[1].s - p[0].s) * s, q[0].s + (q[1].s - q[0].s) * t);
                // A crossing right at a corner is found twice.
                if out.iter().all(|o| (o.0 - new.0).abs() > 0.5) {
                    out.push(new);
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Len, Own, System, Track};

    fn track(yaw: f64, z: f64, second: bool) -> Solved {
        let mut t = Track::new(System::Model);
        let line = Kind::Straight { length: Len::Mm(800.0), rise: 0.0 };
        t.add(line.clone(), None, DVec3::new(-400.0, 0.0, 0.0), 0.0);
        if second {
            t.add(line.clone(), None, DVec3::new(-400.0, 50.0, 0.0), 0.0);
        }
        let d = crate::turn(DVec3::X * 400.0, yaw);
        let id = t.add(line, None, DVec3::Z * z - d, yaw);
        t.piece_mut(id).unwrap().own = Own::from_iter([("cars".to_string(), 1.into())]);
        t.solve()
    }

    #[test]
    fn roads_cross_rails() {
        let (l, n) = levels(&track(90.0, 0.0, false));
        assert!(l.len() == 1 && n.is_empty());
        assert!((l[0].from + l[0].to - 800.0).abs() < 0.1 && l[0].to - l[0].from < 60.0 && (l[0].rails[0].2 - 400.0).abs() < 0.1);
        assert!(l[0].lift(400.0) > 1.0 && l[0].lift(200.0) == 0.0);
        // Two tracks beside each other are one crossing.
        let (l, _) = levels(&track(70.0, 0.0, true));
        assert!(l.len() == 1 && l[0].rails.len() == 2);
        // Over a bridge there is none.
        assert!(levels(&track(90.0, 60.0, false)).0.is_empty());
        for (yaw, z) in [(15.0, 0.0), (90.0, 5.0)] {
            assert_eq!(levels(&track(yaw, z, false)).1.len(), 1);
        }
    }
}
