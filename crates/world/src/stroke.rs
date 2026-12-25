//! Turns a line drawn by hand into track.

use crate::{City, Laid, On};
use glam::DVec3;
use track::{End, Kind, Own, Point};

/// Between two points of the path that is made. Closer ones would keep every
/// shake of the hand, and make curves that no train gets around.
const APART: f64 = 130.0;

/// Pieces that follow a line on the ground, if it is long enough. It can begin
/// and finish at open ends, or run back to its own beginning.
pub fn stroke(city: &City, line: &[DVec3], from: Option<End>, to: Option<End>, round: bool) -> Option<Vec<Laid>> {
    let start = from.and_then(|e| city.solved().port(e));
    let goal = to.and_then(|e| city.solved().port(e));
    let first = start.map_or(*line.first()?, |p| p.pos);
    let mut all = vec![first];
    all.extend(line.iter().map(|p| DVec3::new(p.x, p.y, first.z)));
    let mut all = smooth(even(&all, 20.0));
    if let Some(p) = start {
        // It leaves straight on, so nothing may be right beside or behind the end.
        let ahead = p.dir();
        let skip = all.iter().skip(1).position(|q| q.distance(first) > APART * 0.8 && (*q - first).dot(ahead) > 0.0).unwrap_or(all.len() - 1);
        all.drain(1..=skip);
    }
    if let Some(g) = goal {
        while all.len() > 1 && all[all.len() - 1].distance(g.pos) < APART * 1.5 {
            all.pop();
        }
    }
    let mut points = even(&all, APART);
    if round {
        while points.len() > 3 && points[points.len() - 1].distance(first) < APART * 0.8 {
            points.pop();
        }
    }
    let link = |on| Laid { kind: Kind::Link { to: to.unwrap() }, own: Own::new(), on };
    if points.len() < if round { 4 } else { 2 } {
        return (goal.is_some() && from.is_some()).then(|| vec![link(On::End(from.unwrap()))]);
    }
    let along = points[1] - first;
    let yaw = start.map_or(along.y.atan2(along.x).to_degrees(), |p| p.yaw);
    let (s, c) = yaw.to_radians().sin_cos();
    let seen = |p: &DVec3| {
        let d = *p - first;
        Point { at: DVec3::new(d.x * c + d.y * s, d.y * c - d.x * s, 0.0), tilt: None }
    };
    let on = from.filter(|_| start.is_some()).map_or(On::Ground(first, yaw), On::End);
    let mut out = vec![Laid { kind: Kind::Path { points: points.iter().map(seen).collect(), closed: round }, own: Own::new(), on }];
    if goal.is_some() && !round {
        out.push(link(On::Last));
    }
    Some(out)
}

/// The same line with points that are evenly far apart, and its last one.
fn even(line: &[DVec3], apart: f64) -> Vec<DVec3> {
    let long: f64 = line.windows(2).map(|w| w[0].distance(w[1])).sum();
    let n = (long / apart).round().max(1.0) as usize;
    if long < apart * 0.5 {
        return vec![line[0]];
    }
    let step = long / n as f64;
    let (mut out, mut s) = (vec![line[0]], 0.0);
    for w in line.windows(2) {
        let l = w[0].distance(w[1]);
        while out.len() < n && s + l >= step * out.len() as f64 {
            out.push(w[0].lerp(w[1], (step * out.len() as f64 - s) / l.max(1e-9)));
        }
        s += l;
    }
    out.push(line[line.len() - 1]);
    out
}

/// Takes out the shaking. Both ends stay where they are.
fn smooth(mut line: Vec<DVec3>) -> Vec<DVec3> {
    for _ in 0..3 {
        let n = line.len();
        line = (0..n)
            .map(|i| {
                let k = 3.min(i).min(n - 1 - i);
                line[i - k..=i + k].iter().sum::<DVec3>() / (2 * k + 1) as f64
            })
            .collect();
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Command;
    use std::f64::consts::TAU;
    use track::Len;

    /// A line with a shaking hand.
    fn drawn(at: impl Fn(f64) -> DVec3) -> Vec<DVec3> {
        (0..=200).map(|i| at(i as f64 / 200.0) + DVec3::new((i * 7 % 5) as f64 - 2.0, (i * 3 % 5) as f64 - 2.0, 0.0) * 2.0).collect()
    }
    fn lay(c: &mut City, l: Vec<Laid>) -> Vec<u32> {
        c.apply(Command::Lay(l)).unwrap()
    }

    #[test]
    fn a_ring_closes_and_a_train_gets_around() {
        let mut c = City::default();
        let ring = drawn(|t| DVec3::new((TAU * t).cos() * 900.0, (TAU * t).sin() * 600.0, 0.0));
        let made = stroke(&c, &ring, None, None, true).unwrap();
        lay(&mut c, made);
        assert!(c.solved().open.is_empty());
        assert!(c.advice().is_empty(), "{:?}", c.advice());
    }

    #[test]
    fn a_line_joins_two_ends() {
        let mut c = City::default();
        let piece = |x: f64, y: f64| Laid { kind: Kind::Straight { length: Len::Units(4.0), rise: 0.0 }, own: Own::new(), on: On::Ground(DVec3::new(x, y, 0.0), 0.0) };
        let ids = lay(&mut c, vec![piece(-700.0, 0.0), piece(1300.0, 500.0)]);
        let line = drawn(|t| DVec3::new(-60.0 + 1360.0 * t, 500.0 * t * t * (3.0 - 2.0 * t), 0.0));
        let made = stroke(&c, &line, Some(End(ids[0], 1)), Some(End(ids[1], 0)), false).unwrap();
        assert_eq!(made.len(), 2);
        lay(&mut c, made);
        assert_eq!(c.solved().open.len(), 2);
        assert!(c.advice().is_empty(), "{:?}", c.advice());
    }

    #[test]
    fn a_click_is_no_line() {
        assert!(stroke(&City::default(), &[DVec3::ZERO, DVec3::X], None, None, false).is_none());
        assert!(stroke(&City::default(), &[], None, None, false).is_none());
    }
}
