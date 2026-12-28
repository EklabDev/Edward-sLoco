//! A part of a city on its own: for copies, for moving, and to keep.

use crate::Thing;
use crate::city::State;
use glam::DVec3;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use track::{Kind, Piece, Point, Solid, Solved, Track};

/// Pieces around their own middle. Copies, blueprints and what is shared with
/// others are all this.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Blueprint {
    pub pieces: Vec<Piece>,
    #[serde(default, with = "crate::city::pairs")]
    pub switches: crate::Switches,
    #[serde(default)]
    pub auto: BTreeSet<track::End>,
    /// Buildings, trees and the like. Saved in their own way.
    #[serde(skip)]
    pub things: Vec<Thing>,
}

impl Blueprint {
    /// A copy of some pieces, and where its middle was, on the land. So it is
    /// as high over the land wherever it goes. What they were
    /// attached to outside is let go.
    pub(crate) fn of(state: &State, solved: &Solved, ids: &BTreeSet<u32>, onto: impl Fn(DVec3) -> DVec3) -> (Self, DVec3) {
        let (mut low, mut high) = (DVec3::MAX, DVec3::MIN);
        for s in solved.pieces.iter().filter(|p| ids.contains(&p.id)).flat_map(|p| &p.routes).flat_map(|r| &r.spots) {
            (low, high) = (low.min(s.p), high.max(s.p));
        }
        let mut things: Vec<Thing> = state.things.values().filter(|t| ids.contains(&t.id)).cloned().collect();
        for t in &things {
            // Alone, the middle of a building is its own.
            (low, high) = (low.min(t.at), high.max(t.at));
        }
        let middle = if low.x <= high.x { onto((low + high) / 2.0) } else { DVec3::ZERO };
        let mut pieces: Vec<Piece> = state.track.pieces.iter().filter(|p| ids.contains(&p.id)).cloned().collect();
        pieces.retain_mut(|p| {
            let lost = p.on.is_some_and(|a| !ids.contains(&a.to.0)) || matches!(p.kind, Kind::Link { to } if !ids.contains(&to.0));
            !lost || loosen(p, solved)
        });
        pieces.iter_mut().filter(|p| p.on.is_none()).for_each(|p| p.at -= middle);
        things.iter_mut().for_each(|t| t.at = (t.at - middle).with_z(0.0));
        (Self { pieces, things, switches: state.switches.iter().filter(|s| ids.contains(&s.0.0)).map(|(a, b)| (*a, *b)).collect(), auto: state.auto.iter().filter(|e| ids.contains(&e.0)).copied().collect() }, middle)
    }
}

/// Lets go of a piece where it is. False if nothing is left of it.
pub(crate) fn loosen(p: &mut Piece, solved: &Solved) -> bool {
    if matches!(p.kind, Kind::Link { .. }) {
        let Some((s, path)) = solved.piece(p.id).and_then(|s| Some((s, path(s)?))) else { return false };
        (p.kind, p.at, p.yaw, p.on) = (path, s.at, s.yaw, None);
    } else {
        p.free(solved);
    }
    true
}

/// A closing piece needs both of its ends. Without them, a free path of the
/// same shape takes its place.
fn path(s: &Solid) -> Option<Kind> {
    let r = s.routes.first()?;
    let n = (r.length() / 100.0).ceil().clamp(2.0, 60.0) as usize;
    let seen = |i: usize| Point { at: track::turn(r.spot(r.length() * i as f64 / n as f64).p - s.at, -s.yaw), tilt: None };
    Some(Kind::Path { points: (0..=n).map(seen).collect(), closed: false })
}

/// A part that is ready to be put down: solved, and with what it takes to see
/// whether it fits.
pub struct Clip {
    pub part: Blueprint,
    pub solved: Solved,
    /// Places along both sides of its track.
    pub(crate) edge: Vec<DVec3>,
}

impl Clip {
    pub fn new(part: Blueprint, like: &Track) -> Self {
        let track = Track { pieces: part.pieces.clone(), ..like.clone_empty() };
        let solved = track.solve();
        let sides = |p: &Solid| {
            let half = p.fields.half();
            p.routes.iter().flat_map(|r| &r.spots).flat_map(|s| [-half, half].map(|x| DVec3 { z: s.p.z, ..s.at(x, 0.0) })).collect::<Vec<_>>()
        };
        let edge = solved.pieces.iter().flat_map(|p| sides(p)).chain(part.things.iter().flat_map(|t| t.corners())).collect();
        Self { part, solved, edge }
    }

    /// Its pieces, with one of them as the one that the others of its group
    /// hang on. Not possible past a closing piece.
    pub(crate) fn hung_on(&self, id: u32, like: &Track) -> Option<Vec<Piece>> {
        let mut track = Track { pieces: self.part.pieces.clone(), ..like.clone_empty() };
        let mut at = id;
        for _ in 0..=track.pieces.len() {
            let p = track.piece(at)?;
            if matches!(p.kind, Kind::Link { .. }) {
                return None;
            }
            match p.on {
                Some(a) => at = a.to.0,
                None => break,
            }
        }
        track.reroot(id);
        Some(track.pieces)
    }
}
