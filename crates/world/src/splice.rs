//! Junctions that find their place: in the middle of track that is there, and
//! with their free ends joined to track that ends near them.

use crate::city::looks;
use crate::{City, Command, Laid, On};
use glam::DVec3;
use std::collections::BTreeSet;
use std::sync::Arc;
use track::{End, Kind, Len, Own, Piece, Port, Solid, Sort, between, turn};

/// Track in the place of other track.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Splice {
    pub gone: BTreeSet<u32>,
    pub laid: Vec<Laid>,
    /// What was attached to this end of something that goes is attached to that
    /// end of one of the new pieces.
    pub(crate) keep: Vec<(End, usize, usize)>,
}

impl Splice {
    pub fn command(self) -> Command {
        if self.gone.is_empty() { Command::Lay(self.laid) } else { Command::Splice(Arc::new(self)) }
    }
}

/// Ends this near to each other, in millimetres, were meant to be one.
const NEAR: f64 = 60.0;
/// The same for a single piece, which can also go somewhere else.
const TOUCH: f64 = 25.0;

/// What joins the free ends of a junction.
#[derive(Default)]
struct Rejoin {
    laid: Vec<Laid>,
    gone: BTreeSet<u32>,
    cost: f64,
    count: usize,
}

impl City {
    /// How a piece goes on from an open end. With `by`, one after the other of
    /// the ways it can: first those that join more than this end.
    pub fn fit(&self, kind: &Kind, own: &Own, end: End, by: usize) -> Splice {
        let plain = |mine| Splice { laid: vec![Laid { mine, ..Laid::new(kind.clone(), own.clone(), On::End(end)) }], ..Default::default() };
        let (Some(s), Some(q)) = (self.alone(kind, own), self.solved().port(end)) else { return plain(by) };
        if s.lanes != 1 || s.fields.sort() != self.solved().sort(end.0) || q.pitch.abs() > 0.5 {
            return plain(by);
        }
        let n = s.centers.len();
        let opens: Vec<End> = self.solved().open.iter().copied().filter(|e| *e != end).collect();
        let mut all: Vec<(f64, Splice)> = vec![];
        for mine in 0..n {
            let ends = placed(&s, mine, q.pos, q.yaw);
            if n == 2 {
                // A piece that all but reaches another end bends a little.
                let p = ends[1 - mine];
                let near = |e: &&End| self.solved().port(**e).is_some_and(|o| p.pos.distance(o.pos) < TOUCH && !p.meets(&o) && facing(&p, &o) < 15.0 && widest(&q, &o) > s.fields.radius * 0.5);
                if matches!(kind, Kind::Straight { .. } | Kind::Curve { .. }) && let Some(to) = opens.iter().filter(|e| self.solved().sort(e.0) == s.fields.sort()).find(near) {
                    all.push((0.0, Splice { laid: vec![Laid::new(Kind::Link { to: *to }, looks(own), On::End(end))], ..Default::default() }));
                }
            } else if n > 2 {
                let free: Vec<(usize, Port)> = ends.iter().copied().enumerate().filter(|e| e.0 != mine).collect();
                let r = self.rejoin(&free, &s, 0, &opens, &BTreeSet::new(), false);
                if r.count > 0 {
                    let mut one = plain(mine);
                    one.laid.extend(r.laid);
                    one.gone = r.gone;
                    all.push((r.cost, one));
                }
            }
        }
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        let k = by % (all.len() + n.max(1));
        if k < all.len() { all.swap_remove(k).1 } else { plain(k - all.len()) }
    }

    /// A junction or a station in the middle of track that is there, `s` along
    /// one of its pieces. Only one that joins that end, if there is one.
    pub fn into_track(&self, kind: &Kind, own: &Own, id: u32, s: f64, by: usize, only: Option<End>) -> Option<Splice> {
        let mut all = self.places(kind, own, id, s, only);
        let n = all.len().max(1);
        (!all.is_empty()).then(|| all.swap_remove(by % n).1)
    }

    /// Joins an open end to the middle of other track, with a junction there.
    pub fn branch(&self, from: End, id: u32, s: f64) -> Option<Splice> {
        if self.solved().sort(from.0) != Sort::Rails || self.solved().sort(id) != Sort::Rails {
            return None;
        }
        let own = looks(&self.track().piece(id)?.own);
        let forks = [track::Fork::Left, track::Fork::Right].map(|fork| Kind::Junction { fork, length: Len::Units(1.0) });
        forks.iter().flat_map(|k| self.places(k, &own, id, s, Some(from))).min_by(|a, b| a.0.total_cmp(&b.0)).map(|b| b.1)
    }

    /// A piece as if nothing else were there.
    fn alone(&self, kind: &Kind, own: &Own) -> Option<Arc<Solid>> {
        let mut t = self.track().clone_empty();
        let p = Piece { id: 1, kind: kind.clone(), on: None, at: DVec3::ZERO, yaw: 0.0, own: own.clone() };
        if matches!(kind, Kind::Link { .. }) || t.check_piece(&p).is_err() {
            return None;
        }
        t.pieces.push(p);
        t.solve().pieces.pop()
    }

    /// The end that is joined to this one.
    pub(crate) fn partner(&self, e: End) -> Option<End> {
        self.solved().joints.iter().find_map(|(a, b)| if *a == e { Some(*b) } else if *b == e { Some(*a) } else { None })
    }

    /// Where a piece that ends here comes from, if one that bends can take its
    /// place.
    pub(crate) fn before(&self, e: End) -> Option<End> {
        let s = self.solved().piece(e.0)?;
        let simple = matches!(s.kind, Kind::Straight { .. } | Kind::Curve { .. } | Kind::Link { .. } | Kind::Path { closed: false, .. });
        if simple && s.lanes == 1 && s.centers.len() == 2 { self.partner(End(e.0, 1 - e.1)) } else { None }
    }

    /// Joins free ends of the new piece number `at` to open ends near them.
    fn rejoin(&self, free: &[(usize, Port)], s: &Solid, at: usize, opens: &[End], gone: &BTreeSet<u32>, far: bool) -> Rejoin {
        let solved = self.solved();
        let mut out = Rejoin::default();
        let mut used: Vec<End> = vec![];
        for (k, p) in free {
            let reach = if far { f64::MAX } else { s.fields.radius * 1.5 };
            let mut near: Vec<(f64, End, Port)> = opens.iter().filter(|e| !used.contains(e) && !gone.contains(&e.0) && !out.gone.contains(&e.0) && solved.sort(e.0) == s.fields.sort() && solved.piece(e.0).is_some_and(|q| q.lanes == 1)).filter_map(|e| Some((*e, solved.port(*e)?))).map(|(e, q)| (p.pos.distance(q.pos), e, q)).filter(|n| n.0 < reach).collect();
            near.sort_by(|a, b| a.0.total_cmp(&b.0));
            for (d, e, q) in near {
                let link = |to| Laid::new(Kind::Link { to }, self.track().piece(e.0).map(|p| looks(&p.own)).unwrap_or_default(), On::Of(at, *k));
                if !p.meets(&q) {
                    let v = (q.pos - p.pos).normalize_or_zero();
                    let least = s.fields.radius * 0.4;
                    if d < NEAR && facing(p, &q) < 50.0 {
                        // They all but touch, or are a little past each other. The last
                        // piece there makes room for one that fits.
                        let Some((n, o)) = self.before(e).filter(|n| !gone.contains(&n.0) && !out.gone.contains(&n.0) && !out.laid.iter().any(|l| matches!(l.kind, Kind::Link { to } if to == *n))).and_then(|n| Some((n, solved.port(n)?))) else { continue };
                        if widest(p, &o) < least {
                            continue;
                        }
                        out.gone.insert(e.0);
                        out.laid.push(link(n));
                    } else if d >= NEAR && p.dir().dot(v) > 0.5 && q.dir().dot(-v) > 0.5 && widest(p, &q) > least {
                        out.laid.push(link(e));
                    } else {
                        continue;
                    }
                    // Short and straight ones are better.
                    out.cost += d * (3.0 - p.dir().dot(v) - q.dir().dot(-v)).max(1.0);
                }
                out.count += 1;
                used.push(e);
                break;
            }
        }
        // More ends joined come first.
        out.cost -= 1e6 * out.count as f64;
        out
    }

    /// All ways of a junction to sit in a piece of track, the best ones first.
    fn places(&self, kind: &Kind, own: &Own, id: u32, s: f64, only: Option<End>) -> Vec<(f64, Splice)> {
        let (solved, track) = (self.solved(), self.track());
        let (Some(new), Some(here), Some(piece)) = (self.alone(kind, own), solved.piece(id), track.piece(id)) else { return vec![] };
        let level = |s: &Solid| s.centers.len() == 2 && s.lanes == 1 && s.centers.iter().all(|p| p.pitch.abs() < 0.1) && (s.centers[0].pos.z - s.centers[1].pos.z).abs() < 0.05;
        if new.centers.len() < 3 && !matches!(kind, Kind::Station { .. }) || new.lanes != 1 || matches!(kind, Kind::Turntable { .. }) || new.fields.sort() != here.fields.sort() || !level(here) || only.is_some_and(|e| e.0 == id) {
            return vec![];
        }
        let long = |id: u32| solved.piece(id).and_then(|p| p.routes.first()).map_or(0.0, |r| r.length());
        let straight = |id: u32| track.piece(id).is_some_and(|p| matches!(p.kind, Kind::Straight { rise: 0.0, .. }) && p.own == piece.own);
        // Straight pieces in a row are as good as one long piece.
        let mut row = vec![(id, true)];
        let mut t = s;
        if straight(id) {
            for ahead in [true, false] {
                let mut more = 0.0;
                while more < 1000.0 && row.len() < 40 {
                    let (last, forward) = if ahead { row[row.len() - 1] } else { row[0] };
                    let Some(n) = self.partner(End(last, (forward == ahead) as usize)).filter(|n| straight(n.0) && row.iter().all(|r| r.0 != n.0)) else { break };
                    let next = (n.0, (n.1 == 0) == ahead);
                    more += long(n.0);
                    if ahead {
                        row.push(next);
                    } else {
                        row.insert(0, next);
                        t += long(n.0);
                    }
                }
            }
        }
        let total: f64 = row.iter().map(|r| long(r.0)).sum();
        let shape = |a: &Port, b: &Port| (turn(b.pos - a.pos, -a.yaw - 180.0), between(a.yaw + 180.0, b.yaw));
        let mut all = vec![];
        for (i, j) in new.routes.iter().filter_map(|r| r.ends).flat_map(|[a, b]| [(a, b), (b, a)]) {
            let (Some(a), Some(b)) = (new.centers.get(i), new.centers.get(j)) else { continue };
            let (way, bend) = shape(a, b);
            let (from, under) = if straight(id) {
                if way.y.abs() > 0.05 || bend.abs() > 0.1 || way.x > total + 0.01 {
                    continue;
                }
                let last = (total - way.x).max(0.0);
                let mut from = (((t - way.x / 2.0) / 20.0).round() * 20.0).clamp(0.0, last);
                // No slivers.
                from = if from < 4.0 { 0.0 } else if last - from < 4.0 { last } else { from };
                (from, way.x)
            } else {
                let (w, b) = shape(&here.centers[0], &here.centers[1]);
                if way.distance(w) > 0.1 || between(bend, b).abs() > 0.1 {
                    continue;
                }
                (0.0, total)
            };
            // Only the pieces that it needs, and what is left of them.
            let (mut o, mut low, mut high) = (0.0, f64::MAX, 0.0f64);
            let mut part = vec![];
            for r in &row {
                let l = long(r.0);
                if o + l > from + 0.02 && o < from + under - 0.02 {
                    part.push(*r);
                    (low, high) = (low.min(o), high.max(o + l));
                }
                o += l;
            }
            let ([Some(first), Some(last)], gone) = ([part.first(), part.last()], part.iter().map(|r| r.0).collect::<BTreeSet<u32>>()) else { continue };
            let mut sides = [(End(first.0, !first.1 as usize), i, from - low), (End(last.0, last.1 as usize), j, high - from - under)];
            // It hangs on what its first piece hung on.
            let hangs = |e: End| track.piece(e.0).and_then(|p| p.on).filter(|a| a.mine == e.1 && !gone.contains(&a.to.0)).map(|a| a.to);
            if hangs(sides[1].0).is_some() {
                sides.reverse();
            }
            let [(start, i, before), (end, j, after)] = sides;
            let Some(q) = solved.port(start) else { continue };
            let fill = |l: f64, on| Laid::new(Kind::Straight { length: Len::Mm(l), rise: 0.0 }, piece.own.clone(), on);
            let mut laid = vec![];
            let ahead = q.yaw + 180.0;
            let on = |yaw: f64, at: DVec3| hangs(start).map_or(On::Ground(at, yaw.rem_euclid(360.0)), On::End);
            let place = q.pos + turn(DVec3::X * before.max(0.0), ahead);
            let ends = placed(&new, i, place, ahead);
            if before > 0.05 {
                laid.push(fill(before, on(ahead, q.pos)));
            }
            let at = laid.len();
            let yaw = ahead - (new.centers[i].yaw + 180.0);
            let on = if at > 0 { On::Of(0, 1) } else { on(yaw, place - turn(new.centers[i].pos, yaw)) };
            laid.push(Laid { mine: i, ..Laid::new(kind.clone(), own.clone(), on) });
            if after > 0.05 {
                laid.push(fill(after, On::Of(at, j)));
            }
            let keep = vec![(start, 0, if at > 0 { 0 } else { i }), (end, laid.len() - 1, if after > 0.05 { 1 } else { j })];
            let free: Vec<(usize, Port)> = ends.into_iter().enumerate().filter(|e| e.0 != i && e.0 != j).collect();
            let opens: Vec<End> = only.map_or_else(|| solved.open.clone(), |e| vec![e]);
            let r = self.rejoin(&free, &new, at, &opens, &gone, only.is_some());
            if only.is_some() && r.count == 0 {
                continue;
            }
            laid.extend(r.laid);
            let one = Splice { gone: gone.into_iter().chain(r.gone).collect(), laid, keep };
            if self.preview(&one.laid, &one.gone).1.is_ok() {
                all.push((r.cost, one));
            }
        }
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        all
    }

    /// Joins two open ends. Ends that are a little past each other cannot be
    /// joined by one more piece, so the last one there is replaced.
    pub fn joined(&self, a: End, b: End) -> Result<Command, String> {
        let laid = self.join(a, b)?;
        if let [Laid { kind: Kind::Link { .. }, .. }] = laid[..] && let (Some(p), Some(q)) = (self.solved().port(a), self.solved().port(b)) && p.pos.distance(q.pos) < NEAR && facing(&p, &q) < 50.0 {
            for (x, y, p) in [(a, b, p), (b, a, q)] {
                let Some((n, o)) = self.before(y).filter(|n| *n != x).and_then(|n| Some((n, self.solved().port(n)?))) else { continue };
                if widest(&p, &o) > self.track().fields.radius * 0.3 {
                    let link = Laid::new(Kind::Link { to: n }, laid[0].own.clone(), On::End(x));
                    return Ok(Splice { gone: [y.0].into(), laid: vec![link], keep: vec![] }.command());
                }
            }
        }
        Ok(Command::Lay(laid))
    }
}

/// Where the ends of a piece are when one of them is at a place, and the way
/// from there into the piece goes in this direction.
fn placed(s: &Solid, mine: usize, at: DVec3, ahead: f64) -> Vec<Port> {
    let yaw = ahead - (s.centers[mine].yaw + 180.0);
    s.centers.iter().map(|p| Port { pos: at + turn(p.pos - s.centers[mine].pos, yaw), yaw: (p.yaw + yaw).rem_euclid(360.0), pitch: p.pitch }).collect()
}

/// How far two ends are from looking right at each other, in degrees.
fn facing(a: &Port, b: &Port) -> f64 {
    between(a.yaw + 180.0, b.yaw).abs()
}

/// How tight the curve of a link between two ends is at its tightest: the same
/// curve that the track makes of it.
pub(crate) fn widest(a: &Port, b: &Port) -> f64 {
    let gap = b.pos - a.pos;
    if gap.length() < 1.0 {
        return 0.0;
    }
    let (leave, come, dir) = (a.dir(), -b.dir(), gap.normalize());
    let hold = gap.length() * (1.0 + 0.35 * leave.angle_between(dir).max(come.angle_between(dir)));
    let (d, e) = (leave * hold, come * hold);
    let radius = |i: i32| {
        let t = i as f64 / 24.0;
        let v = gap * (6.0 * t - 6.0 * t * t) + d * (3.0 * t * t - 4.0 * t + 1.0) + e * (3.0 * t * t - 2.0 * t);
        let w = gap * (6.0 - 12.0 * t) + d * (6.0 * t - 4.0) + e * (6.0 * t - 2.0);
        v.length().powi(3) / v.cross(w).length().max(1e-9)
    };
    (0..=24).map(radius).fold(f64::MAX, f64::min)
}

#[cfg(test)]
mod tests {
    use super::*;
    use track::Fork;

    fn straight(mm: f64) -> Kind {
        Kind::Straight { length: Len::Mm(mm), rise: 0.0 }
    }
    fn one(kind: Kind, on: On) -> Command {
        Command::Lay(vec![Laid::new(kind, Own::new(), on)])
    }
    fn fork(fork: Fork) -> Kind {
        Kind::Junction { fork, length: Len::Units(1.0) }
    }
    /// A long line of straights to the right, and where they end.
    fn line(c: &mut City) -> Vec<u32> {
        c.apply(Command::Lay((0..6).map(|i| Laid::new(straight(320.0), Own::new(), if i == 0 { On::Ground(DVec3::X * -960.0, 0.0) } else { On::Last })).collect())).unwrap()
    }
    fn length(c: &City) -> f64 {
        c.solved().length()
    }

    #[test]
    fn a_junction_goes_into_track() {
        let mut c = City::default();
        let ids = line(&mut c);
        let before = c.track().clone();
        // In all four ways, in the middle of a piece, over a joint, and at the end.
        for (id, s) in [(ids[2], 160.0), (ids[3], 2.0), (ids[5], 320.0), (ids[0], 0.0)] {
            for (f, by) in [(Fork::Left, 0), (Fork::Left, 1), (Fork::Right, 0), (Fork::Right, 1)] {
                let was = length(&c);
                let new = c.apply(c.into_track(&fork(f), &Own::new(), id, s, by, None).unwrap().command()).unwrap();
                // The line is as long as before, and has one more open end.
                assert_eq!(c.solved().open.len(), 3, "{f:?} {by} {s}");
                let curve = 360.0 * 30f64.to_radians();
                assert!((length(&c) - was - curve).abs() < 0.1);
                assert_eq!(c.connected(&[new[0]].into()).len(), c.track().pieces.len());
                // It is still one track: what comes after it moves with it.
                assert_eq!(c.track().pieces.iter().filter(|p| p.on.is_none()).count(), 1);
                assert!(c.undo());
                assert_eq!(c.track().pieces, before.pieces);
            }
        }
        // Not where it is too short, or in a slope.
        let mut c = City::default();
        let a = c.apply(one(straight(100.0), On::Ground(DVec3::ZERO, 0.0))).unwrap()[0];
        assert!(c.into_track(&fork(Fork::Left), &Own::new(), a, 50.0, 0, None).is_none());
        let b = c.apply(one(Kind::Straight { length: Len::Mm(500.0), rise: 30.0 }, On::Ground(DVec3::Y * 500.0, 0.0))).unwrap()[0];
        assert!(c.into_track(&fork(Fork::Left), &Own::new(), b, 250.0, 0, None).is_none());
        // A curve is one of the ways of a junction.
        let d = c.apply(one(Kind::Curve { left: true, rise: 0.0 }, On::Ground(DVec3::Y * 900.0, 0.0))).unwrap()[0];
        c.apply(c.into_track(&fork(Fork::Left), &Own::new(), d, 50.0, 0, None).unwrap().command()).unwrap();
        assert!(c.track().piece(d).is_none());
    }

    #[test]
    fn a_branch_comes_back_to_its_line() {
        let mut c = City::default();
        let ids = line(&mut c);
        let j = c.into_track(&fork(Fork::Left), &Own::new(), ids[0], 100.0, 0, None).unwrap();
        let new = c.apply(j.command()).unwrap();
        let out = *c.solved().open.iter().find(|e| new.contains(&e.0) && e.1 == 2).unwrap();
        let bend = c.apply(one(Kind::Curve { left: false, rise: 0.0 }, On::End(out))).unwrap()[0];
        let side = c.apply(one(straight(320.0), On::End(End(bend, 1)))).unwrap()[0];
        // The other end of the branch goes to the middle of the line.
        let back = c.branch(End(side, 1), ids[3], 200.0).unwrap();
        c.apply(back.command()).unwrap();
        assert_eq!(c.solved().open.len(), 2, "{:?}", c.solved().open);
        assert_eq!(c.connected(&[side].into()).len(), c.track().pieces.len());
        assert!(!c.advice().iter().any(|n| n.text.contains("runs into")), "{:?}", c.advice());
        // A junction from the toolbox finds the branch by itself.
        assert!(c.undo());
        let own = c.into_track(&fork(Fork::Right), &Own::new(), ids[3], 200.0, 0, None).unwrap();
        c.apply(own.command()).unwrap();
        assert_eq!(c.solved().open.len(), 2, "{:?}", c.solved().open);
    }

    #[test]
    fn ends_that_nearly_meet_are_joined() {
        // The line ends, and a branch ends two millimetres beside where the
        // junction has its other end.
        for off in [DVec3::X * -2.0, DVec3::X * 2.0, DVec3::new(3.0, -9.0, 0.0)] {
            let mut c = City::default();
            let a = c.apply(one(straight(320.0), On::Ground(DVec3::ZERO, 0.0))).unwrap()[0];
            let kind = fork(Fork::Left);
            let s = c.alone(&kind, &Own::new()).unwrap();
            let p = placed(&s, 1, DVec3::X * 320.0, 0.0)[2];
            // A straight and a curve, which ends there.
            let b = c.apply(one(straight(320.0), On::Ground(p.pos + off, p.yaw))).unwrap()[0];
            let d = c.apply(one(straight(320.0), On::End(End(b, 1)))).unwrap()[0];
            let fit = c.fit(&kind, &Own::new(), End(a, 1), 0);
            assert!(fit.gone.contains(&b), "{fit:?}");
            c.apply(fit.command()).unwrap();
            assert_eq!(c.solved().open.len(), 3, "{:?}", c.solved().open);
            assert!(c.connected(&[a].into()).contains(&d));
            assert!(c.undo());
            // Laid without looking, and joined afterwards.
            c.apply(Command::Lay(vec![Laid { mine: 1, ..Laid::new(kind, Own::new(), On::End(End(a, 1))) }])).unwrap();
            assert!(!c.connected(&[a].into()).contains(&d));
            c.apply(c.closing(None).unwrap()).unwrap();
            assert!(c.connected(&[a].into()).contains(&d), "{:?}", c.solved().open);
        }
    }

    #[test]
    fn turning_still_gives_every_end() {
        let mut c = City::default();
        let a = c.apply(one(straight(320.0), On::Ground(DVec3::ZERO, 0.0))).unwrap()[0];
        let mine: Vec<usize> = (0..4).map(|by| c.fit(&fork(Fork::Y), &Own::new(), End(a, 1), by).laid[0].mine).collect();
        assert_eq!(mine, [0, 1, 2, 0]);
    }

    #[test]
    fn a_road_gets_a_side_road() {
        let own = Own::from_iter([("cars".to_string(), 2.into())]);
        let mut c = City::default();
        let road = |k, on| Laid::new(k, own.clone(), on);
        let ids = c.apply(Command::Lay(vec![road(straight(900.0), On::Ground(DVec3::ZERO, 0.0)), road(straight(900.0), On::Last)])).unwrap();
        let s = c.into_track(&Kind::Meet { length: Len::Units(3.0), arms: 3 }, &own, ids[0], 500.0, 0, None).unwrap();
        c.apply(s.command()).unwrap();
        assert_eq!(c.solved().open.len(), 3);
    }
}
