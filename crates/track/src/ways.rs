//! Pieces of track where ways meet: ready-made forms, and those that are put
//! together by hand. A way runs through a few stops, each a place and a
//! direction. Between two stops it takes one or two arcs, so every end is
//! where an ordinary piece can go on.

use crate::{Port, Route, Spot};
use glam::{DVec2, DVec3};
use serde::{Deserialize, Serialize};

/// A place that a way runs through, and its direction there in degrees.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stop {
    pub at: DVec2,
    pub yaw: f64,
}

pub fn stop(x: f64, y: f64, yaw: f64) -> Stop {
    Stop { at: DVec2::new(x, y), yaw }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Course {
    pub stops: Vec<Stop>,
    /// Ends at a buffer stop instead of a connector.
    #[serde(default)]
    pub buffer: bool,
}

fn course(stops: impl Into<Vec<Stop>>) -> Course {
    Course { stops: stops.into(), buffer: false }
}

/// Ready-made ways. Their sizes follow from a length and a gap.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Form {
    /// Straight on, left and right.
    ThreeWay,
    /// From one track to two, the first one straight on.
    Siding,
    /// From one track to several side by side.
    Fan,
    /// Two tracks, and a way from one to the other.
    Crossover,
    /// The same, both ways.
    Scissors,
    /// A crossing with curves to all sides.
    CrossCurves,
    /// Three ends that are all connected, a third of a turn apart.
    Triangle,
    /// Straight track with curves both ways to a branch at right angles.
    Delta,
    /// Turns a train around, back onto the same track.
    TurningLoop,
    /// One track that moves over to the side.
    Shift,
}

impl Form {
    pub const ALL: [Self; 10] =
        [Self::ThreeWay, Self::Siding, Self::Fan, Self::Crossover, Self::Scissors, Self::CrossCurves, Self::Triangle, Self::Delta, Self::TurningLoop, Self::Shift];

    pub fn name(self) -> &'static str {
        match self {
            Self::ThreeWay => "Three-way junction",
            Self::Siding => "Single to double",
            Self::Fan => "Fan",
            Self::Crossover => "Crossover",
            Self::Scissors => "Double crossover",
            Self::CrossCurves => "Crossing with curves",
            Self::Triangle => "Triangle",
            Self::Delta => "Triangle junction",
            Self::TurningLoop => "Turning loop",
            Self::Shift => "S-curve",
        }
    }
    pub fn has_gap(self) -> bool {
        matches!(self, Self::Siding | Self::Fan | Self::Crossover | Self::Scissors | Self::Shift)
    }
    pub fn has_side(self) -> bool {
        matches!(self, Self::Siding | Self::Crossover | Self::Delta | Self::Shift | Self::Scissors | Self::TurningLoop)
    }

    /// `l` is the length, `r` and `a` the usual curve.
    pub fn courses(self, l: f64, gap: f64, count: u32, left: bool, (r, a): (f64, f64)) -> Vec<Course> {
        let k = if left { 1.0 } else { -1.0 };
        let h = l / 2.0;
        let line = |y: f64| course([stop(0.0, y, 0.0), stop(l, y, 0.0)]);
        let arc = |k: f64| {
            let t = a.to_radians();
            course([stop(0.0, 0.0, 0.0), stop(r * t.sin(), k * r * (1.0 - t.cos()), k * a)])
        };
        let over = |from: f64, to: f64| course([stop(0.0, from, 0.0), stop(l, to, 0.0)]);
        match self {
            Self::ThreeWay => vec![line(0.0), arc(1.0), arc(-1.0)],
            Self::Siding => vec![line(0.0), over(0.0, k * gap)],
            Self::Fan => (0..count).map(|i| over(0.0, ((count - 1) as f64 / 2.0 - i as f64) * gap)).collect(),
            Self::Crossover => vec![line(0.0), line(k * gap), over(0.0, k * gap)],
            Self::Scissors => vec![line(0.0), line(k * gap), over(0.0, k * gap), over(k * gap, 0.0)],
            Self::CrossCurves => {
                let (w, e) = (stop(0.0, 0.0, 0.0), stop(l, 0.0, 0.0));
                vec![
                    course([w, e]),
                    course([stop(h, -h, 90.0), stop(h, h, 90.0)]),
                    course([w, stop(h, h, 90.0)]),
                    course([w, stop(h, -h, -90.0)]),
                    course([stop(h, -h, 90.0), e]),
                    course([stop(h, h, -90.0), e]),
                ]
            }
            Self::Triangle => {
                let at = |yaw: f64| DVec2::new(h, 0.0) + DVec2::from_angle(yaw.to_radians()) * h;
                let w = stop(0.0, 0.0, 0.0);
                vec![
                    course([w, Stop { at: at(60.0), yaw: 60.0 }]),
                    course([w, Stop { at: at(-60.0), yaw: -60.0 }]),
                    course([Stop { at: at(60.0), yaw: 240.0 }, Stop { at: at(-60.0), yaw: -60.0 }]),
                ]
            }
            Self::Delta => vec![line(0.0), course([stop(0.0, 0.0, 0.0), stop(h, k * h, k * 90.0)]), course([stop(h, k * h, k * -90.0), stop(l, 0.0, 0.0)])],
            Self::TurningLoop => {
                // Swings out first, and then around in a circle of the same size.
                let r = l / (1.0 + 3f64.sqrt());
                let c = r * 3f64.sqrt();
                vec![course([
                    stop(0.0, 0.0, 0.0),
                    stop(c / 2.0, -k * r / 2.0, -k * 60.0),
                    stop(c + r, 0.0, k * 90.0),
                    stop(c / 2.0, k * r / 2.0, k * 240.0),
                    stop(0.0, 0.0, 180.0),
                ])]
            }
            Self::Shift => vec![over(0.0, k * gap)],
        }
    }
}

/// An end that is inside the piece, or at a buffer stop.
pub const INSIDE: usize = usize::MAX;

fn same(a: f64, b: f64) -> bool {
    crate::between(a, b).abs() < 0.05
}

/// The ends that others can be attached to, and all ways between them.
pub fn lay(ways: &[Course]) -> (Vec<Port>, Vec<Route>) {
    // All ends, looking outwards.
    let outs: Vec<[Option<(DVec2, f64)>; 2]> = ways
        .iter()
        .map(|w| {
            let (a, b) = (w.stops[0], w.stops[w.stops.len() - 1]);
            [Some((a.at, a.yaw + 180.0)), (!w.buffer).then_some((b.at, b.yaw))]
        })
        .collect();
    let all: Vec<(DVec2, f64)> = outs.iter().flatten().flatten().copied().collect();
    let mut ports: Vec<Port> = Vec::new();
    let mut port = |o: Option<(DVec2, f64)>| {
        let Some((at, yaw)) = o else { return INSIDE };
        if all.iter().any(|(p, y)| p.distance(at) < 0.05 && same(*y, yaw + 180.0)) {
            // Another way goes on from here.
            return INSIDE;
        }
        if let Some(i) = ports.iter().position(|p| p.pos.truncate().distance(at) < 0.05 && same(p.yaw, yaw)) {
            return i;
        }
        ports.push(Port { pos: at.extend(0.0), yaw: yaw.rem_euclid(360.0), pitch: 0.0 });
        ports.len() - 1
    };
    let ends: Vec<[usize; 2]> = outs.iter().map(|o| [port(o[0]), port(o[1])]).collect();
    let routes = ways.iter().zip(ends).map(|(w, e)| Route { ends: Some(e), spots: trace(&w.stops) }).collect();
    (ports, routes)
}

/// One or two arcs from each stop to the next.
fn trace(stops: &[Stop]) -> Vec<Spot> {
    let first = &stops[0];
    let flat = |p: DVec2, t: DVec2, s: f64| Spot { p: p.extend(0.0), t: t.extend(0.0), u: DVec3::Z, s };
    let dir = |yaw: f64| DVec2::from_angle(yaw.to_radians());
    let mut out = vec![flat(first.at, dir(first.yaw), 0.0)];
    for w in stops.windows(2) {
        let (a, b) = (dir(w[0].yaw), dir(w[1].yaw));
        let mid = middle(w[0].at, a, w[1].at, b);
        let (mut p, mut t) = (w[0].at, a);
        for q in [mid, w[1].at] {
            let c = q - p;
            if c.length() < 1e-9 {
                continue;
            }
            let turn = 2.0 * t.perp_dot(c).atan2(t.dot(c));
            let r = if turn.abs() < 1e-9 { f64::INFINITY } else { c.length() / (2.0 * (turn / 2.0).sin()) };
            let long = if r.is_finite() { (r * turn).abs() } else { c.length() };
            let n = ((turn.abs() / 0.03).ceil() as usize).max((long / 12.0).ceil() as usize).max(1);
            let start = out[out.len() - 1].s;
            for i in 1..=n {
                let k = i as f64 / n as f64;
                let at = if r.is_finite() { p + t.perp() * r - t.perp().rotate(DVec2::from_angle(turn * k)) * r } else { p + c * k };
                out.push(flat(at, t.rotate(DVec2::from_angle(turn * k)), start + long * k));
            }
            t = t.rotate(DVec2::from_angle(turn));
            p = q;
        }
        // Exactly where and as it should be.
        let n = out.len() - 1;
        (out[n].p, out[n].t) = (w[1].at.extend(0.0), b.extend(0.0));
    }
    out
}

/// Where the first of two arcs passes into the second.
fn middle(p: DVec2, a: DVec2, q: DVec2, b: DVec2) -> DVec2 {
    let v = q - p;
    let t = a + b;
    let less = 2.0 * (1.0 - a.dot(b));
    // Both handles are equally long, and the arcs meet halfway between their tips.
    let d = if less > 1e-9 {
        (-v.dot(t) + (v.dot(t).powi(2) + less * v.length_squared()).max(0.0).sqrt()) / less
    } else if v.dot(b).abs() > 1e-9 {
        v.length_squared() / (4.0 * v.dot(b))
    } else {
        return (p + q) / 2.0;
    };
    (p + q + (a - b) * d) / 2.0
}

/// Places of a piece that can be dragged. Stops at the same place are one.
pub fn knots(ways: &[Course]) -> Vec<(Stop, Vec<(usize, usize)>)> {
    let mut out: Vec<(Stop, Vec<(usize, usize)>)> = Vec::new();
    for (i, w) in ways.iter().enumerate() {
        for (j, s) in w.stops.iter().enumerate() {
            let there = out.iter_mut().find(|k| k.0.at.distance(s.at) < 0.05 && (same(k.0.yaw, s.yaw) || same(k.0.yaw, s.yaw + 180.0)));
            match there {
                Some(k) => k.1.push((i, j)),
                None => out.push((*s, vec![(i, j)])),
            }
        }
    }
    out
}

/// Moves one of those places, with everything that meets there.
pub fn move_knot(ways: &mut [Course], index: usize, to: Stop) -> bool {
    let all = knots(ways);
    let Some((was, list)) = all.get(index) else { return false };
    for (i, j) in list {
        let s = &mut ways[*i].stops[*j];
        let back = if same(s.yaw, was.yaw) { 0.0 } else { 180.0 };
        *s = Stop { at: to.at, yaw: (to.yaw + back + 180.0).rem_euclid(360.0) - 180.0 };
    }
    true
}

/// The direction out of the junction at a place, if it is one of its ends.
fn outward(ways: &[Course], list: &[(usize, usize)]) -> Option<f64> {
    let outs: Vec<Option<f64>> = list
        .iter()
        .map(|(i, j)| {
            let s = &ways[*i].stops;
            if *j == 0 { Some(s[0].yaw + 180.0) } else if *j + 1 == s.len() { Some(s[*j].yaw) } else { None }
        })
        .collect();
    let first = (*outs.first()?)?;
    outs.iter().all(|o| o.is_some_and(|o| same(o, first))).then_some(first)
}

/// Adds a way between two places, or takes away the one there is.
pub fn link(ways: &mut Vec<Course>, a: usize, b: usize) -> Result<(), String> {
    let all = knots(ways);
    let (Some(p), Some(q)) = (all.get(a), all.get(b)) else { return Err("That place is gone.".into()) };
    if a == b {
        return Err("Choose two different places.".into());
    }
    let between = |i: usize, w: &Course| {
        let has = |k: &Vec<(usize, usize)>, j: usize| k.contains(&(i, j));
        let n = w.stops.len() - 1;
        has(&p.1, 0) && has(&q.1, n) || has(&q.1, 0) && has(&p.1, n)
    };
    if let Some(i) = ways.iter().enumerate().position(|(i, w)| between(i, w)) {
        if ways.len() < 2 {
            return Err("This is the only way there is.".into());
        }
        ways.remove(i);
        return Ok(());
    }
    // Into the junction at one, and out of it at the other.
    let there = q.0.at - p.0.at;
    let toward = |yaw: f64| if DVec2::from_angle(yaw.to_radians()).dot(there) >= 0.0 { yaw } else { yaw + 180.0 };
    let from = outward(ways, &p.1).map_or(toward(p.0.yaw), |o| o + 180.0);
    let to = outward(ways, &q.1).unwrap_or(toward(q.0.yaw));
    ways.push(course([Stop { at: p.0.at, yaw: from }, Stop { at: q.0.at, yaw: to }]));
    Ok(())
}

/// Adds a way from a place to a new end, where there is room for it.
pub fn branch_off(ways: &mut Vec<Course>, a: usize, long: f64, wide: f64) -> Result<(), String> {
    let all = knots(ways);
    let Some(p) = all.get(a) else { return Err("That place is gone.".into()) };
    let yaw = outward(ways, &p.1).map_or(p.0.yaw, |o| o + 180.0);
    let place = |turn: f64| {
        let t = turn.to_radians();
        // The end of an arc of this length.
        let r = long / t.abs().max(0.01);
        let end = DVec2::new(r * t.abs().sin(), t.signum() * r * (1.0 - t.cos()));
        Stop { at: p.0.at + DVec2::from_angle(yaw.to_radians()).rotate(end), yaw: yaw + turn }
    };
    let free = |s: &Stop| all.iter().all(|k| k.0.at.distance(s.at) > wide);
    let turns = [30.0, -30.0, 45.0, -45.0, 60.0, -60.0, 90.0, -90.0, 120.0, -120.0];
    let to = turns.iter().map(|t| place(*t)).find(free).ok_or("There is no room for another end. Move one of the others first.")?;
    ways.push(course([Stop { at: p.0.at, yaw }, to]));
    Ok(())
}

/// Another stop on a way, halfway to the next one.
pub fn insert(ways: &mut [Course], way: usize, index: usize) -> Option<Stop> {
    let w = ways.get_mut(way)?;
    let part = trace(w.stops.get(index..index + 2)?);
    let long = part[part.len() - 1].s;
    let q = Route { ends: None, spots: part }.spot(long / 2.0);
    let s = Stop { at: q.p.truncate(), yaw: q.t.y.atan2(q.t.x).to_degrees() };
    w.stops.insert(index + 1, s);
    Some(s)
}

/// Takes a place away, with the ways that cannot do without it.
pub fn remove_knot(ways: &mut Vec<Course>, index: usize) -> Result<(), String> {
    let list = knots(ways).get(index).ok_or("That place is gone.")?.1.clone();
    let mut new = ways.clone();
    for (i, w) in new.iter_mut().enumerate() {
        let last = w.stops.len() - 1;
        let ends = list.iter().any(|(k, j)| *k == i && (*j == 0 || *j == last));
        let mut j = 0;
        w.stops.retain(|_| (!list.contains(&(i, j)), j += 1).0);
        if ends {
            w.stops.clear();
        }
    }
    new.retain(|w| w.stops.len() > 1);
    if new.is_empty() {
        return Err("A junction needs at least one way. Remove the whole piece instead.".into());
    }
    *ways = new;
    Ok(())
}

pub fn check(ways: &[Course]) -> Result<(), String> {
    if ways.is_empty() || ways.len() > 24 {
        return Err("A junction has between 1 and 24 ways.".into());
    }
    for w in ways {
        if w.stops.len() < 2 || w.stops.len() > 20 {
            return Err("A way needs a beginning and an end.".into());
        }
        if w.stops.iter().any(|s| !s.at.is_finite() || !s.yaw.is_finite() || s.at.length() > 3000.0) {
            return Err("A way must stay within 3 meters.".into());
        }
        if w.stops.windows(2).any(|p| p[0].at.distance(p[1].at) < 3.0) {
            return Err("Two stops of a way must be at least 3 mm apart.".into());
        }
        let long = trace(&w.stops);
        if long[long.len() - 1].s > 5000.0 || !long.iter().all(|s| s.p.is_finite() && s.t.is_finite()) {
            return Err("There is no sensible way between these places.".into());
        }
    }
    if lay(ways).0.is_empty() {
        return Err("A junction needs at least one end.".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;

    #[test]
    fn ways_are_smooth_and_end_where_they_should() {
        for f in Form::ALL {
            for left in [true, false] {
                let ways = f.courses(200.0, 50.0, 3, left, (180.0, 45.0));
                check(&ways).unwrap();
                let (ports, routes) = lay(&ways);
                let want = [4, 3, 4, 4, 4, 4, 3, 3, 1, 2][Form::ALL.iter().position(|g| *g == f).unwrap()];
                assert_eq!(ports.len(), want, "{f:?}");
                assert!(ports[0].pos == DVec3::ZERO && ports[0].yaw == 180.0);
                for r in &routes {
                    for w in r.spots.windows(2) {
                        assert!(w[0].t.angle_between(w[1].t) < 0.04, "{f:?}: a kink of {}", w[0].t.angle_between(w[1].t));
                        let far = w[0].p.distance(w[1].p);
                        assert!((w[1].s - w[0].s - far).abs() < 0.01, "{f:?}");
                        assert!((w[1].p - w[0].p).normalize().dot(w[0].t) > 0.999, "{f:?} goes sideways");
                    }
                }
            }
        }
    }

    #[test]
    fn one_arc_is_enough_for_an_ordinary_curve() {
        let r = trace(&[stop(0.0, 0.0, 0.0), stop(100.0, 100.0, 90.0)]);
        assert!(r.iter().all(|s| (s.p.distance(DVec3::new(0.0, 100.0, 0.0)) - 100.0).abs() < 1e-6));
        assert!((r[r.len() - 1].s - 50.0 * PI).abs() < 1e-6);
        // Half a turn, too.
        let r = trace(&[stop(0.0, 0.0, 0.0), stop(0.0, 80.0, 180.0)]);
        assert!(r.iter().all(|s| (s.p.distance(DVec3::new(0.0, 40.0, 0.0)) - 40.0).abs() < 1e-6));
    }

    #[test]
    fn ways_can_be_added_and_taken_away() {
        let mut ways = vec![course([stop(0.0, 0.0, 0.0), stop(200.0, 0.0, 0.0)])];
        branch_off(&mut ways, 0, 180.0, 40.0).unwrap();
        assert_eq!(lay(&ways).0.len(), 3);
        // From the far end to the new one.
        link(&mut ways, 1, 2).unwrap();
        assert_eq!((ways.len(), lay(&ways).0.len()), (3, 3));
        link(&mut ways, 2, 1).unwrap();
        assert_eq!(ways.len(), 2);
        let s = insert(&mut ways, 0, 0).unwrap();
        assert!(s.at.distance(DVec2::new(100.0, 0.0)) < 1e-6 && ways[0].stops.len() == 3);
        let k = knots(&ways).iter().position(|k| k.0.at.distance(s.at) < 0.01).unwrap();
        remove_knot(&mut ways, k).unwrap();
        assert_eq!((ways.len(), ways[0].stops.len()), (2, 2));
        let k = knots(&ways).iter().position(|k| k.0.at.x == 200.0).unwrap();
        remove_knot(&mut ways, k).unwrap();
        assert_eq!(ways.len(), 1);
        assert!(remove_knot(&mut ways, 0).is_err());
        check(&ways).unwrap();
    }

    #[test]
    fn a_knot_moves_all_that_meets_there() {
        let mut ways = Form::Triangle.courses(200.0, 0.0, 0, true, (0.0, 0.0));
        assert_eq!(knots(&ways).len(), 3);
        assert!(move_knot(&mut ways, 1, stop(180.0, 120.0, 70.0)));
        assert_eq!(knots(&ways).len(), 3);
        assert_eq!(lay(&ways).0.len(), 3);
    }
}
