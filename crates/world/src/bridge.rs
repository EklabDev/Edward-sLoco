//! Fills the room between two pieces of track exactly, wherever they are.

use crate::city::{around, looks};
use crate::splice::widest;
use crate::{City, Command, Laid, On, Splice};
use std::collections::BTreeSet;
use track::{End, Kind, Len, Own, Port, Sort};

/// One side of a bridge: where it begins, and what has to make room for it.
#[derive(Clone)]
struct Side {
    /// None for the new end of a piece that is shorter now.
    end: Option<End>,
    port: Port,
    gone: Option<u32>,
    /// The shorter piece, and which end of the old one it still has.
    short: Option<(Laid, End)>,
    /// How much of the track is changed for it.
    cost: f64,
}

impl City {
    /// What joins two pieces that were chosen, from the ends that belong together
    /// best. Ends that are too near or a little askew get room: a straight is
    /// made shorter, or the last piece is replaced.
    pub fn bridge(&self, ids: &BTreeSet<u32>) -> Result<Command, String> {
        let s = self.solved();
        let ids: Vec<u32> = ids.iter().copied().filter(|id| s.piece(*id).is_some()).collect();
        if ids.len() < 2 {
            return Err("Choose two pieces of track first.".into());
        }
        if ids.iter().any(|id| s.sort(*id) != s.sort(ids[0])) {
            return Err("Rails, roads and roller coasters do not join each other.".into());
        }
        let own = |id: u32| s.open.iter().copied().filter(|e| e.0 == id && s.piece(id).is_some_and(|p| p.lane(e.1) == 0)).collect::<Vec<End>>();
        let mut ends: Vec<Vec<End>> = ids.iter().map(|id| own(*id)).collect();
        if let [a, b] = ids[..] {
            if s.joints.iter().any(|(x, y)| (x.0, y.0) == (a, b) || (y.0, x.0) == (a, b)) {
                return Err("These two are joined already.".into());
            }
            // One that has track on both sides gets a junction.
            for (from, to) in [(0, 1), (1, 0)] {
                if ends[to].is_empty() && let Some(l) = s.piece(ids[to]).and_then(|p| p.routes.first()).map(|r| r.length()) {
                    let made = [0.5, 0.25, 0.75, 0.0, 1.0].iter().find_map(|k| ends[from].iter().find_map(|e| self.branch(*e, ids[to], l * k)));
                    if let Some(m) = made {
                        return Ok(m.command());
                    }
                }
            }
            // Or the track that it belongs to goes on from where it ends.
            for i in 0..2 {
                if ends[i].is_empty() {
                    ends[i] = self.connected(&[ids[i]].into()).into_iter().flat_map(own).collect();
                }
            }
        }
        let mut pairs: Vec<(f64, End, End)> = vec![];
        for (i, a) in ends.iter().enumerate() {
            for (a, b) in a.iter().flat_map(|a| ends[i + 1..].iter().flatten().map(move |b| (*a, *b))).filter(|(a, b)| a.0 != b.0) {
                let (Some(p), Some(q)) = (self.center(a), self.center(b)) else { continue };
                let v = (q.pos - p.pos).normalize_or_zero();
                pairs.push((p.pos.distance(q.pos) * (3.0 - p.dir().dot(v) + q.dir().dot(v)).max(0.5), a, b));
            }
        }
        pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut why = "Neither of them has an open end to go on from.".to_string();
        for (i, (_, a, b)) in pairs.into_iter().take(6).enumerate() {
            match self.between(a, b) {
                Ok(c) => return Ok(c),
                Err(e) if i == 0 => why = e,
                Err(_) => {}
            }
        }
        Err(why)
    }

    /// The middle of all lanes at an end.
    fn center(&self, e: End) -> Option<Port> {
        let s = self.solved().piece(e.0)?;
        s.centers.get(s.end(e.1)).copied()
    }

    /// The best way from one open end exactly to another.
    fn between(&self, a: End, b: End) -> Result<Command, String> {
        let (Some(p), Some(q)) = (self.center(a), self.center(b)) else { return Err("That end is gone.".into()) };
        let s = self.solved();
        if s.piece(a.0).map(|p| p.lanes) != s.piece(b.0).map(|p| p.lanes) {
            return Err("One of them has more lanes than the other.".into());
        }
        let own = self.track().piece(a.0).map(|p| looks(&p.own)).unwrap_or_default();
        let radius = self.track().fields.with(&own).radius;
        let fine = |x: &Splice| self.preview(&x.laid, &x.gone).1.is_ok();
        let row = |kinds: Vec<(Kind, Own)>| {
            let on = |i: usize| if i == 0 { On::End(a) } else { On::Last };
            Splice { laid: kinds.into_iter().enumerate().map(|(i, (kind, more))| Laid::new(kind, own.clone().into_iter().chain(more).collect(), on(i))).collect(), ..Default::default() }
        };
        // Ordinary pieces, if they fit.
        if let Some(x) = self.track().close_with(&own, p, q).map(|w| row(w.kinds)).filter(fine) {
            return Ok(x.command());
        }
        // One that bends, and more room for it if it would be too tight.
        let mut all: Vec<(f64, f64, Splice)> = vec![];
        for x in self.room(a, b) {
            for y in self.room(b, a) {
                // It can only begin at a new end, and not lead to one.
                let (x, y) = if y.end.is_none() { (&y, &x) } else { (&x, &y) };
                let Some(to) = y.end else { continue };
                if x.end == Some(to) || x.gone.is_some() && x.gone == y.gone || [x.gone, y.gone].contains(&Some(to.0)) || x.end.is_some_and(|e| y.gone == Some(e.0)) {
                    continue;
                }
                let mut one = Splice { gone: x.gone.into_iter().chain(y.gone).collect(), ..Default::default() };
                let on = match (&x.short, x.end) {
                    (Some((l, old)), _) => {
                        one.laid.push(l.clone());
                        if matches!(l.on, On::Ground(..)) {
                            one.keep.push((*old, 0, 0));
                        }
                        On::Of(0, 1)
                    }
                    (None, Some(e)) => On::End(e),
                    _ => continue,
                };
                one.laid.push(Laid::new(Kind::Link { to }, own.clone(), on));
                all.push((x.cost + y.cost, widest(&x.port, &y.port), one));
            }
        }
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        let bends = |least: f64| all.iter().find(|x| x.1 >= radius * least && fine(&x.2)).map(|x| x.2.clone());
        if all.first().is_some_and(|x| x.0 == 0.0 && x.1 >= radius * 0.6) && let Some(x) = bends(0.6) {
            return Ok(x.command());
        }
        // Curves as wide as others, with a straight between them.
        let curves = |k: f64, most: f64| around(p, q, radius * k).map(row).filter(|x| self.length_of(x) < most && fine(x));
        let far = p.pos.distance(q.pos);
        let way = curves(1.0, far * 2.0).or_else(|| bends(0.5)).or_else(|| [1.0, 0.75, 0.5].into_iter().find_map(|k| curves(k, f64::MAX))).or_else(|| bends(0.25));
        way.map(Splice::command).ok_or_else(|| "There is not enough room for a curve between them. Move one of them a little away.".into())
    }

    fn length_of(&self, x: &Splice) -> f64 {
        self.preview(&x.laid, &x.gone).0.iter().flat_map(|p| p.routes.first()).map(|r| r.length()).sum()
    }

    /// Where a bridge could begin at this end: right there, in the middle of the
    /// last straight, or where the last piece begins.
    fn room(&self, e: End, other: End) -> Vec<Side> {
        let Some(port) = self.center(e) else { return vec![] };
        let mut all = vec![Side { end: Some(e), port, gone: None, short: None, cost: 0.0 }];
        let (s, track) = (self.solved(), self.track());
        let (Some(solid), Some(piece)) = (s.piece(e.0), track.piece(e.0)) else { return all };
        if solid.lanes != 1 || solid.centers.len() != 2 || e.0 == other.0 {
            return all;
        }
        let old = End(e.0, 1 - e.1);
        let long = solid.routes[0].length();
        if let Kind::Straight { length, rise: 0.0 } = piece.kind && s.sort(e.0) != Sort::Coaster && let Some(far) = self.center(old).filter(|p| p.pitch.abs() < 0.01) {
            let whole = length.mm(track.unit);
            let next = self.partner(old);
            // What hangs on the old piece goes on hanging, and cannot carry it.
            let hangs = next.is_none_or(|n| track.piece(n.0).is_some_and(|p| p.on.is_some_and(|a| a.to == old) || matches!(p.kind, Kind::Link { to } if to == old)));
            for k in [0.75, 0.5, 0.25] {
                let on = if let Some(n) = next.filter(|_| !hangs) { On::End(n) } else { On::Ground(far.pos, far.yaw + 180.0) };
                let laid = Laid::new(Kind::Straight { length: Len::Mm(whole * k), rise: 0.0 }, piece.own.clone(), on);
                if whole * k >= 10.0 {
                    all.push(Side { end: None, port: Port { pos: far.pos + port.dir() * whole * k, ..port }, gone: Some(e.0), short: Some((laid, old)), cost: long * (1.0 - k) });
                }
            }
        }
        if let Some((n, port)) = self.before(e).filter(|n| n.0 != other.0).and_then(|n| Some((n, self.center(n)?))) {
            all.push(Side { end: Some(n), port, gone: Some(e.0), short: None, cost: long });
        }
        all
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::DVec3;

    fn put(c: &mut City, kind: Kind, own: &Own, at: DVec3, yaw: f64) -> u32 {
        c.apply(Command::Lay(vec![Laid::new(kind, own.clone(), On::Ground(at, yaw))])).unwrap()[0]
    }
    fn straight(mm: f64) -> Kind {
        Kind::Straight { length: Len::Mm(mm), rise: 0.0 }
    }

    #[test]
    fn two_pieces_are_bridged_wherever_they_are() {
        let road = Own::from_iter([("cars".to_string(), 2.into())]);
        let double = Own::from_iter([("lanes".to_string(), 2.into())]);
        let mut bad = vec![];
        for (name, own) in [("rails", Own::new()), ("road", road), ("double", double)] {
            for (x, y, z, yaw) in [(320.0, 0.0, 0.0, 0.0), (323.7, 0.0, 0.0, 0.0), (330.0, 6.0, 0.0, 2.0), (315.0, 0.0, 0.0, 0.0), (500.0, 40.0, 0.0, 10.0), (900.0, 300.0, 0.0, 70.0), (1000.0, -333.0, 40.0, -20.0), (0.0, 800.0, 0.0, 0.0), (900.0, 700.0, 0.0, 180.0), (700.0, 150.0, 0.0, 130.0), (-900.0, 500.0, 0.0, 45.0), (320.0, 0.0, 0.0, 25.0)] {
                let mut c = City::default();
                let a = put(&mut c, straight(320.0), &own, DVec3::ZERO, 0.0);
                let b = put(&mut c, straight(320.0), &own, DVec3::new(x, y, z), yaw);
                if !c.solved().joints.is_empty() {
                    continue; // They met by themselves.
                }
                let lanes = c.solved().piece(a).unwrap().lanes;
                let before = c.track().pieces.clone();
                match c.bridge(&[a, b].into()).and_then(|x| c.apply(x)) {
                    Ok(new) => {
                        // One track with two ends, and no gap in it.
                        let all = c.connected(&[new[0]].into()).len();
                        if all != c.track().pieces.len() || c.solved().open.len() != 2 * lanes {
                            bad.push(format!("{name} {x} {y} {z} {yaw}: {all} of {}, {:?}", c.track().pieces.len(), c.solved().open));
                        }
                        for (p, q) in &c.solved().joints {
                            assert!(c.solved().port(*p).unwrap().meets(&c.solved().port(*q).unwrap()));
                        }
                        assert!(c.undo());
                        assert_eq!(c.track().pieces, before);
                    }
                    Err(e) => bad.push(format!("{name} {x} {y} {z} {yaw}: {e}")),
                }
            }
        }
        assert!(bad.is_empty(), "{bad:#?}");
    }

    #[test]
    fn what_hangs_on_a_shorter_piece_stays_there() {
        let mut c = City::default();
        let a = put(&mut c, straight(320.0), &Own::new(), DVec3::ZERO, 0.0);
        // Attached to the beginning of the one that has to make room.
        let d = c.apply(Command::Lay(vec![Laid::new(straight(320.0), Own::new(), On::End(End(a, 0)))])).unwrap()[0];
        let b = put(&mut c, straight(320.0), &Own::new(), DVec3::new(326.0, 5.0, 0.0), 3.0);
        c.apply(c.bridge(&[a, b].into()).unwrap()).unwrap();
        assert_eq!(c.solved().open.len(), 2);
        assert!(c.connected(&[d].into()).len() == c.track().pieces.len());
    }

    #[test]
    fn a_bridge_to_the_middle_is_a_junction() {
        let mut c = City::default();
        let line = c.apply(Command::Lay((0..5).map(|i| Laid::new(straight(320.0), Own::new(), if i == 0 { On::Ground(DVec3::ZERO, 0.0) } else { On::Last })).collect())).unwrap();
        let side = put(&mut c, straight(320.0), &Own::new(), DVec3::new(-100.0, 400.0, 0.0), -10.0);
        c.apply(c.bridge(&[line[3], side].into()).unwrap()).unwrap();
        assert_eq!(c.solved().open.len(), 3);
        assert_eq!(c.connected(&[side].into()).len(), c.track().pieces.len());
        // Not twice, not alone, and not with a road.
        assert!(c.bridge(&[line[0], line[1]].into()).unwrap_err().contains("already"));
        assert!(c.bridge(&[side].into()).is_err());
        let road = put(&mut c, straight(320.0), &Own::from_iter([("cars".to_string(), 2.into())]), DVec3::Y * 2000.0, 0.0);
        assert!(c.bridge(&[side, road].into()).unwrap_err().contains("do not join"));
    }
}
