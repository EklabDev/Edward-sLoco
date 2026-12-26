//! Where the surface of roads is, for what stands on them.

use glam::DVec3;
use std::collections::HashMap;
use std::sync::Arc;
use track::{Solid, Solved};

/// Roads by the squares of the map that they are in.
#[derive(Default)]
pub struct Decks(HashMap<(i32, i32), Vec<Arc<Solid>>>);

const WIDE: f64 = 400.0;

fn key(p: DVec3) -> (i32, i32) {
    ((p.x / WIDE).floor() as i32, (p.y / WIDE).floor() as i32)
}

impl Decks {
    pub fn new(solved: &Solved) -> Self {
        let mut all: HashMap<_, Vec<Arc<Solid>>> = HashMap::new();
        for p in solved.pieces.iter().filter(|p| p.fields.is_road()) {
            let half = DVec3::splat(p.fields.half());
            let spots = || p.routes.iter().flat_map(|r| &r.spots).map(|s| s.p);
            let (Some(low), Some(high)) = (spots().reduce(DVec3::min), spots().reduce(DVec3::max)) else { continue };
            let (a, b) = (key(low - half), key(high + half));
            (a.0..=b.0).flat_map(|x| (a.1..=b.1).map(move |y| (x, y))).for_each(|k| all.entry(k).or_default().push(p.clone()));
        }
        Self(all)
    }

    /// The highest road surface over or under a place, in millimetres of track.
    /// The pavement is a little higher than the lanes.
    pub fn over(&self, at: DVec3) -> Option<f64> {
        let on = |p: &Arc<Solid>| {
            let (f, half) = (&p.fields, p.fields.half());
            let mut best: Option<(f64, f64)> = None;
            for r in &p.routes {
                for w in r.spots.windows(2) {
                    let along = (w[1].p - w[0].p).with_z(0.0);
                    let k = ((at - w[0].p).dot(along) / along.length_squared().max(1e-9)).clamp(0.0, 1.0);
                    let q = w[0].p.lerp(w[1].p, k);
                    let far = (at - q).truncate().length();
                    if far <= half && best.is_none_or(|b| far < b.0) {
                        best = Some((far, q.z));
                    }
                }
            }
            best.map(|(far, z)| z + f.height + if far > f.kerb() { f.rail } else { 0.0 })
        };
        self.0.get(&key(at))?.iter().filter_map(on).max_by(f64::total_cmp)
    }
}
