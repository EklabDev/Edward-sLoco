//! Track that is connected is solved together, and everything else is left as
//! it was. So a change takes as long as its own network needs, however large
//! the rest of the city is.

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;
use track::{Kind, Piece, Solid, Solved, Track};

/// Networks, and all of them together.
#[derive(Default)]
pub struct Nets {
    nets: Vec<Arc<Solved>>,
    all: Solved,
}

fn find(up: &mut HashMap<u32, u32>, id: u32) -> u32 {
    let mut at = id;
    while up[&at] != at {
        let next = up[&up[&at]];
        up.insert(at, next);
        at = next;
    }
    at
}

impl Nets {
    pub fn new(track: &Track) -> Self {
        let nets = split(track, track.solve());
        let all = together(&nets);
        Self { nets, all }
    }

    pub fn solved(&self) -> &Solved {
        &self.all
    }
    pub fn shared(&self, id: u32) -> Option<&Arc<Solid>> {
        self.all.pieces.binary_search_by_key(&id, |p| p.id).ok().map(|i| &self.all.pieces[i])
    }

    pub fn connected(&self, ids: &BTreeSet<u32>) -> BTreeSet<u32> {
        self.nets.iter().filter(|n| n.pieces.iter().any(|p| ids.contains(&p.id))).flat_map(|n| n.pieces.iter().map(|p| p.id)).collect()
    }

    /// The network that each piece is in, as a number.
    pub fn numbers(&self) -> HashMap<u32, usize> {
        self.nets.iter().enumerate().flat_map(|(i, n)| n.pieces.iter().map(move |p| (p.id, i))).collect()
    }

    /// The networks of a track that differs from this one in some pieces.
    pub fn after(&self, track: &Track, changes: &[(Option<Piece>, Option<Piece>)]) -> Self {
        // Everything that changed, and everything that it hangs on.
        let mut dirty: BTreeSet<u32> = BTreeSet::new();
        for p in changes.iter().flat_map(|c| [&c.0, &c.1]).flatten() {
            dirty.insert(p.id);
            dirty.extend(p.on.map(|a| a.to.0));
            if let Kind::Link { to } = p.kind {
                dirty.insert(to.0);
            }
        }
        let (mut hit, mut rest): (Vec<_>, Vec<_>) = self.nets.iter().cloned().partition(|n| n.pieces.iter().any(|p| dirty.contains(&p.id)));
        let solved = loop {
            dirty.extend(hit.iter().flat_map(|n| &n.pieces).map(|p| p.id));
            let part = Track { pieces: track.pieces.iter().filter(|p| dirty.contains(&p.id)).cloned().collect(), ..track.clone_empty() };
            let solved = part.solve();
            // Ends that meet by themselves bring in what they belong to.
            let ends: Vec<_> = solved.open.iter().filter_map(|e| solved.port(*e)).collect();
            let meets = |n: &Arc<Solved>| n.open.iter().filter_map(|e| n.port(*e)).any(|p| ends.iter().any(|q| p.meets(q)));
            let (more, left): (Vec<_>, Vec<_>) = rest.into_iter().partition(meets);
            rest = left;
            if more.is_empty() {
                break solved;
            }
            hit.extend(more);
        };
        let mut solved = solved;
        for p in &mut solved.pieces {
            if let Some(old) = self.shared(p.id).filter(|old| **old == *p) {
                *p = old.clone();
            }
        }
        rest.extend(split(track, solved));
        let all = together(&rest);
        Self { nets: rest, all }
    }
}

/// Each network on its own.
fn split(track: &Track, solved: Solved) -> Vec<Arc<Solved>> {
    let mut up: HashMap<u32, u32> = solved.pieces.iter().map(|p| (p.id, p.id)).collect();
    let mut pairs: Vec<(u32, u32)> = solved.joints.iter().map(|(a, b)| (a.0, b.0)).collect();
    for p in &solved.pieces {
        pairs.extend(track.piece(p.id).and_then(|q| q.on).map(|a| (p.id, a.to.0)));
        if let Kind::Link { to } = p.kind {
            pairs.push((p.id, to.0));
        }
    }
    for (a, b) in pairs {
        if up.contains_key(&a) && up.contains_key(&b) {
            let (a, b) = (find(&mut up, a), find(&mut up, b));
            up.insert(a, b);
        }
    }
    let mut nets: HashMap<u32, Solved> = HashMap::new();
    let mut of = |id: u32| find(&mut up, id);
    for p in solved.pieces {
        nets.entry(of(p.id)).or_default().pieces.push(p);
    }
    for j in solved.joints {
        nets.entry(of(j.0.0)).or_default().joints.push(j);
    }
    for e in solved.open {
        nets.entry(of(e.0)).or_default().open.push(e);
    }
    for n in solved.notes {
        if let Some(id) = n.piece {
            nets.entry(of(id)).or_default().notes.push(n);
        }
    }
    nets.into_values().map(Arc::new).collect()
}

fn together(nets: &[Arc<Solved>]) -> Solved {
    let mut all = Solved {
        pieces: nets.iter().flat_map(|n| &n.pieces).cloned().collect(),
        joints: nets.iter().flat_map(|n| &n.joints).copied().collect(),
        open: nets.iter().flat_map(|n| &n.open).copied().collect(),
        notes: nets.iter().flat_map(|n| &n.notes).cloned().collect(),
    };
    all.pieces.sort_by_key(|p| p.id);
    all.open.sort();
    all
}
