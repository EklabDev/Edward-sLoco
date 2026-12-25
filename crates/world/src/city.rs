//! What stands on the map. Everything that changes it is a command, so that
//! undo, saving and tests all have one place to look.

use crate::{Map, SCALE, to_world};
use glam::DVec3;
use track::Own;
use track::{Attach, End, Kind, Len, Note, Post, Solid, Solved, System, Track};

/// Where a new piece begins.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum On {
    /// Free on the ground: a place, and a direction in degrees.
    Ground(DVec3, f64),
    /// At an open end.
    End(End),
    /// At the far end of the piece before it, in the same command.
    Last,
}

/// A piece that is to be laid.
#[derive(Clone, Debug, PartialEq)]
pub struct Laid {
    pub kind: Kind,
    /// Fields that differ from those of the whole track.
    pub own: Own,
    pub on: On,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    /// All of these pieces, or none.
    Lay(Vec<Laid>),
    Remove(Vec<u32>),
}

pub struct City {
    map: Map,
    track: Track,
    solved: Solved,
    /// Goes up with every change.
    revision: u64,
}

impl City {
    pub fn new(map: Map) -> Self {
        let track = Track::new(System::Model);
        Self { map, solved: track.solve(), track, revision: 0 }
    }

    pub fn map(&self) -> &Map {
        &self.map
    }
    pub fn track(&self) -> &Track {
        &self.track
    }
    /// Where all track is. Always up to date.
    pub fn solved(&self) -> &Solved {
        &self.solved
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Changes the city, or says why not and leaves it as it was. Returns the
    /// new pieces.
    pub fn apply(&mut self, command: Command) -> Result<Vec<u32>, String> {
        let (track, solved, new) = match command {
            Command::Lay(pieces) => self.lay(pieces)?,
            Command::Remove(ids) => {
                let mut track = self.track.clone();
                track.remove(&ids);
                let solved = track.solve();
                (track, solved, vec![])
            }
        };
        (self.track, self.solved) = (track, solved);
        self.revision += 1;
        Ok(new)
    }

    /// What pieces would look like, and why they cannot be laid, if so.
    pub fn preview(&self, pieces: Vec<Laid>) -> (Vec<Solid>, Result<(), String>) {
        match self.try_lay(pieces) {
            Ok((_, mut solved, new)) => {
                let fine = self.fits(&solved, &new);
                solved.pieces.retain(|p| new.contains(&p.id));
                (solved.pieces, fine)
            }
            Err(e) => (vec![], Err(e)),
        }
    }

    fn lay(&self, pieces: Vec<Laid>) -> Result<(Track, Solved, Vec<u32>), String> {
        let done = self.try_lay(pieces)?;
        self.fits(&done.1, &done.2)?;
        Ok(done)
    }

    fn try_lay(&self, pieces: Vec<Laid>) -> Result<(Track, Solved, Vec<u32>), String> {
        let mut track = self.track.clone();
        let mut new: Vec<u32> = vec![];
        for l in pieces {
            let (on, at, yaw) = match l.on {
                On::Ground(at, yaw) => (None, at, yaw),
                On::End(e) if self.solved.open.contains(&e) => (Some(Attach { to: e, mine: 0 }), DVec3::ZERO, 0.0),
                On::End(_) => return Err("There is track at this end already.".into()),
                On::Last => (Some(Attach { to: End(*new.last().ok_or("There is no piece before it.")?, 1), mine: 0 }), DVec3::ZERO, 0.0),
            };
            let id = track.add(l.kind, on, at, yaw);
            track.piece_mut(id).unwrap().own = l.own;
            new.push(id);
        }
        track.check()?;
        let solved = track.solve();
        Ok((track, solved, new))
    }

    /// Whether new pieces are on the map and above the ground.
    fn fits(&self, solved: &Solved, new: &[u32]) -> Result<(), String> {
        for p in solved.pieces.iter().filter(|p| new.contains(&p.id)) {
            let half = p.fields.half();
            for s in p.routes.iter().flat_map(|r| &r.spots) {
                if [-half, half].iter().any(|x| !self.map.holds(to_world(s.at(*x, 0.0)))) {
                    return Err("That is over the edge of the map.".into());
                }
                if s.p.z < -0.5 {
                    return Err("That is below the ground.".into());
                }
            }
        }
        Ok(())
    }

    /// Pieces that join the two open ends that belong together best: ordinary
    /// ones if they fit, or one that bends.
    pub fn close(&self) -> Result<Vec<Laid>, String> {
        let (a, b) = self.track.nearest_gap(&self.solved).ok_or("There are no two open ends to join.")?;
        self.join(a, b)
    }

    pub fn join(&self, a: End, b: End) -> Result<Vec<Laid>, String> {
        let (Some(p), Some(q)) = (self.solved.port(a), self.solved.port(b)) else { return Err("That end is gone.".into()) };
        if let Some(way) = self.track.close_with(p, q) {
            let on = |i: usize| if i == 0 { On::End(a) } else { On::Last };
            return Ok(way.kinds.into_iter().enumerate().map(|(i, (kind, own))| Laid { kind, own, on: on(i) }).collect());
        }
        Ok(vec![Laid { kind: Kind::Link { to: b }, own: Own::new(), on: On::End(a) }])
    }

    /// What is wrong with the track.
    pub fn advice(&self) -> Vec<Note> {
        self.track.advice(&self.solved)
    }

    pub fn posts(&self) -> Vec<Post> {
        self.track.posts(&self.solved).0
    }

    /// A small circuit over a hill, to try things on.
    pub fn example() -> Vec<Laid> {
        let straight = |length: f64, rise: f64| Kind::Straight { length: Len::Units(length), rise };
        let curve = || Kind::Curve { left: true, rise: 0.0 };
        let half: Vec<Kind> = [straight(4.0, 50.0), straight(2.0, 0.0), straight(4.0, -50.0)].into_iter().chain((0..6).map(|_| curve())).collect();
        let back: Vec<Kind> = [straight(2.0, 0.0), straight(4.0, 0.0), straight(4.0, 0.0)].into_iter().chain((0..6).map(|_| curve())).collect();
        let start = On::Ground(DVec3::new(-800.0, -360.0, 0.0), 0.0);
        half.into_iter().chain(back).enumerate().map(|(i, kind)| Laid { kind, own: Own::new(), on: if i == 0 { start } else { On::Last } }).collect()
    }
}

impl Default for City {
    fn default() -> Self {
        Self::new(Map::default())
    }
}

/// Metres in the world as millimetres of track.
pub fn millimetres(metres: f64) -> f64 {
    metres / SCALE
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(kind: Kind, on: On) -> Command {
        Command::Lay(vec![Laid { kind, own: Own::new(), on }])
    }
    fn straight(rise: f64) -> Kind {
        Kind::Straight { length: Len::Units(4.0), rise }
    }
    const MIDDLE: On = On::Ground(DVec3::ZERO, 0.0);

    #[test]
    fn the_example_is_a_circuit() {
        let mut c = City::default();
        let new = c.apply(Command::Lay(City::example())).unwrap();
        assert_eq!((new.len(), c.solved().joints.len(), c.solved().open.len()), (18, 18, 0));
        assert!(c.advice().is_empty(), "{:?}", c.advice());
        assert!(c.posts().len() > 5);
    }

    #[test]
    fn what_does_not_fit_changes_nothing() {
        let mut c = City::default();
        let edge = On::Ground(DVec3::new(millimetres(490.0), 0.0, 0.0), 0.0);
        assert!(c.apply(one(straight(0.0), edge)).unwrap_err().contains("edge"));
        assert!(c.apply(one(straight(-30.0), MIDDLE)).unwrap_err().contains("below"));
        assert_eq!((c.revision(), c.track().pieces.len()), (0, 0));
        // It can still be looked at.
        let (seen, why) = c.preview(vec![Laid { kind: straight(0.0), own: Own::new(), on: edge }]);
        assert!(seen.len() == 1 && why.is_err());
        // An end only holds one piece.
        let id = c.apply(one(straight(0.0), MIDDLE)).unwrap()[0];
        c.apply(one(straight(0.0), On::End(End(id, 1)))).unwrap();
        assert!(c.apply(one(straight(0.0), On::End(End(id, 1)))).is_err());
        assert_eq!(c.revision(), 2);
    }

    #[test]
    fn a_removed_piece_can_be_filled_in_again() {
        let mut c = City::default();
        let new = c.apply(Command::Lay(City::example())).unwrap();
        c.apply(Command::Remove(vec![new[4]])).unwrap();
        assert_eq!(c.solved().open.len(), 2);
        let fill = c.close().unwrap();
        assert!(matches!(fill[..], [Laid { kind: Kind::Curve { .. }, .. }]));
        c.apply(Command::Lay(fill)).unwrap();
        assert!(c.solved().open.is_empty());
    }

    #[test]
    fn odd_gaps_get_a_piece_that_bends() {
        let mut c = City::default();
        let a = c.apply(one(straight(0.0), MIDDLE)).unwrap()[0];
        let b = c.apply(one(straight(0.0), On::Ground(DVec3::new(1100.0, 123.0, 0.0), 17.0))).unwrap()[0];
        c.apply(Command::Lay(c.join(End(a, 1), End(b, 0)).unwrap())).unwrap();
        assert_eq!((c.solved().joints.len(), c.solved().open.len()), (2, 2));
    }
}
