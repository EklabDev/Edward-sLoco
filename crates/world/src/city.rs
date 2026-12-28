//! What stands on the map. Everything that changes it is a command, so that
//! undo, saving and tests all have one place to look.

use crate::clip::{Blueprint, Clip, loosen};
use crate::deck::Decks;
use crate::ground::Ground;
use crate::land::{Chunk, Dab, HIGHEST, LOWEST, Land};
use crate::nets::Nets;
use crate::{Design, Map, SCALE, Splice, Thing, What, to_world};
use glam::{DVec3, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use track::{Attach, End, Fields, Go, Kind, Len, Note, Own, Piece, Port, Post, Solid, Solved, Sort, System, Track, between};
use track::cross::Level;
use track::skin::{Bore, Span};

/// Where a new piece begins.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum On {
    /// Free on the ground: a place, and a direction in degrees.
    Ground(DVec3, f64),
    /// At an open end.
    End(End),
    /// At the far end of the piece before it, in the same command.
    Last,
    /// At one of the ends of a piece in the same command.
    Of(usize, usize),
}

/// A piece that is to be laid.
#[derive(Clone, Debug, PartialEq)]
pub struct Laid {
    pub kind: Kind,
    /// Fields that differ from those of the whole track.
    pub own: Own,
    pub on: On,
    /// Which of its own ends goes there.
    pub mine: usize,
}

impl Laid {
    pub fn new(kind: Kind, own: Own, on: On) -> Self {
        Self { kind, own, on, mine: 0 }
    }
}

/// Where a part of a city goes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Put {
    /// Its middle to a place, and turned by so many degrees.
    Ground(DVec3, f64),
    /// One of its ends to an open end.
    Join { mine: End, to: End },
}

/// A train: where it starts, its vehicles, and its speed in millimetres per
/// second. Those of roller coasters are as fast as they roll.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stock {
    pub piece: u32,
    pub cars: usize,
    pub speed: f64,
    /// What its vehicles are. Those that are missing are the usual ones.
    #[serde(default)]
    pub made: Vec<Wagon>,
}

/// Where a train is: on this piece, or inside of this factory.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Berth {
    pub piece: u32,
    pub inside: bool,
}

/// How points are set: which of the ways from there is taken. Those that are
/// not listed take their first one.
pub type Switches = BTreeMap<End, usize>;

/// In a file, a list: names of things there can only be words.
pub(crate) mod pairs {
    use super::*;
    pub fn serialize<S: serde::Serializer>(all: &Switches, to: S) -> Result<S::Ok, S::Error> {
        to.collect_seq(all)
    }
    pub fn deserialize<'a, D: serde::Deserializer<'a>>(from: D) -> Result<Switches, D::Error> {
        Ok(Vec::<(End, usize)>::deserialize(from)?.into_iter().collect())
    }
}

/// Only those that are points of this track.
pub(crate) fn prune(all: &mut Switches, solved: &Solved) {
    all.retain(|e, w| {
        let n = solved.piece(e.0).filter(|p| p.points().contains(&e.1)).map_or(1, |p| p.from(e.1).len());
        *w %= n;
        *w > 0
    });
}

/// What a vehicle of a train is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Look {
    Steam,
    Diesel,
    Coach,
    Boxcar,
    Open,
    Tank,
}

impl Look {
    pub const ALL: [Self; 6] = [Self::Steam, Self::Diesel, Self::Coach, Self::Boxcar, Self::Open, Self::Tank];
    pub fn name(self) -> &'static str {
        match self {
            Self::Steam => "Steam engine",
            Self::Diesel => "Diesel engine",
            Self::Coach => "Coach",
            Self::Boxcar => "Boxcar",
            Self::Open => "Open wagon",
            Self::Tank => "Tank wagon",
        }
    }
    pub fn pulls(self) -> bool {
        matches!(self, Self::Steam | Self::Diesel)
    }
}

/// A vehicle, and its color by its number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wagon {
    pub look: Look,
    pub color: u8,
}

impl Wagon {
    /// The usual vehicle at this place of a train.
    pub fn usual(i: usize) -> Self {
        if i == 0 { Self { look: Look::Steam, color: 6 } } else { Self { look: Look::Coach, color: [11, 9, 7][(i - 1) % 3] } }
    }
}

impl Stock {
    pub fn wagon(&self, i: usize) -> Wagon {
        self.made.get(i).copied().unwrap_or_else(|| Wagon::usual(i))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    /// All of these pieces, or none.
    Lay(Vec<Laid>),
    /// The same, in the place of other pieces.
    Splice(Arc<Splice>),
    Remove(BTreeSet<u32>),
    /// Makes pieces into something else.
    Edit(Vec<(u32, Kind, Own)>),
    /// Puts down a copy.
    Place(Arc<Blueprint>, Put),
    Move(BTreeSet<u32>, Put),
    /// Sets a point of a junction to one of its ways. That is for the trains, like
    /// stop and go: undo is for what was built, and leaves it alone.
    Switch(End, usize),
    /// Whether a point goes to its next way by itself after every train.
    Auto(End, bool),
    /// Puts a train on the track, changes it, or takes it away. A number that
    /// is not there yet is a new one. No step to undo either.
    Train(u32, Option<Stock>),
    /// How many cars there should be on the roads.
    Cars(u32),
    /// A touch of a brush on the land.
    Dab(Dab),
    /// How high all water stands, in metres.
    Water(f32),
    /// Gives buildings another look.
    Rework(BTreeSet<u32>, Arc<Design>),
}

/// Everything that is saved, and that can be undone.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct State {
    pub track: Track,
    #[serde(with = "pairs")]
    pub switches: Switches,
    /// Points that go to their next way after every train.
    #[serde(default)]
    pub auto: BTreeSet<End>,
    /// By their numbers.
    #[serde(default)]
    pub trains: BTreeMap<u32, Stock>,
    #[serde(default = "some_cars")]
    pub cars: u32,
    /// Buildings, trees and the like. These two are saved in their own way.
    #[serde(skip)]
    pub things: Arc<BTreeMap<u32, Thing>>,
    #[serde(skip)]
    pub land: Option<Land>,
}

impl State {
    pub fn land(&self) -> &Land {
        self.land.as_ref().expect("a city has land")
    }
}

/// What follows from a whole city, and takes a moment to find out.
pub struct Survey {
    pub notes: Vec<Note>,
    pub posts: Vec<Post>,
    pub bores: Vec<Bore>,
    pub spans: Vec<Span>,
    /// Level crossings, and road ends that go nowhere.
    pub levels: Vec<Level>,
    pub caps: Vec<(Port, Fields)>,
}

/// How something was, and how it is now.
type Change<T> = (Option<T>, Option<T>);

/// One step back or forth: only what differs.
struct Step {
    pieces: Vec<Change<Piece>>,
    things: Vec<Change<Thing>>,
    /// Of junctions that came or went.
    switches: BTreeMap<End, [Option<usize>; 2]>,
    /// Points that went or came with them, and switch by themselves.
    auto: [Vec<End>; 2],
    cars: Option<[u32; 2]>,
    /// Chunks of land by their place, and the water.
    land: BTreeMap<usize, [Option<Arc<Chunk>>; 2]>,
    water: Option<[i32; 2]>,
    /// Steps of the same stroke are undone together.
    stroke: Option<u64>,
}

/// What an undo or a redo did, for the player.
pub struct Turned {
    /// The change that was undone or done again.
    pub text: String,
    /// Pieces that are gone, and pieces, buildings and trees that are there now.
    pub went: Vec<Piece>,
    pub came: Vec<u32>,
}

/// The hour that a new city begins with.
pub const NOON: f32 = 13.0;

/// How many steps can be undone.
const STEPS: usize = 500;
/// The most cars that there can be.
pub const MOST_CARS: u32 = 200;
/// And how many there are if nobody says anything.
fn some_cars() -> u32 {
    20
}
/// The most things that can stand on the land.
const MOST_THINGS: usize = 20_000;
/// Less room than usual: so many pieces of track, and buildings and trees.
static ROOM: std::sync::OnceLock<[usize; 2]> = std::sync::OnceLock::new();

/// For a demo. Counts for all cities, until the game ends. A city that has more
/// already can be opened and changed, but does not grow.
pub fn limit(pieces: usize, things: usize) {
    _ = ROOM.set([pieces, things]);
}
/// The same for chunks of land, which are larger: about 200 MB.
const CHUNKS: usize = 10_000;

pub struct City {
    map: Map,
    state: State,
    nets: Nets,
    /// Where roads are, for what stands on them.
    decks: Decks,
    ground: Ground,
    /// Goes up with every change.
    revision: u64,
    /// The time of day, from 0 to 24. No change of the city, and never undone.
    pub hour: f32,
    /// Where trains are. No change of the city either: they move all the time.
    pub berths: BTreeMap<u32, Berth>,
    /// Goes up whenever a point is set.
    thrown: u64,
    /// Goes up when another city takes its place.
    turn: u64,
    /// Goes up with every change that is not only of the land.
    laid: u64,
    /// Goes up when buildings and trees change.
    stood: u64,
    done: Vec<Step>,
    undone: Vec<Step>,
}

impl City {
    pub fn new(map: Map) -> Self {
        let mut track = Track::new(System::Model);
        // Colours of the game: bed, steel and wood.
        track.fields.colors = [0, 1, 2];
        Self::from_state(map, State { track, switches: BTreeMap::new(), auto: BTreeSet::new(), trains: BTreeMap::new(), cars: some_cars(), things: Arc::default(), land: Some(Land::new(&map)) })
    }

    /// Before anything is laid: how all track of this city looks.
    pub(crate) fn like(&mut self, change: impl FnOnce(&mut track::Fields)) {
        change(&mut self.state.track.fields);
        self.nets = Nets::new(&self.state.track);
    }
    /// As if it had always been like this: nothing to undo.
    pub(crate) fn settled(&mut self) {
        (self.done, self.undone) = (vec![], vec![]);
    }

    pub(crate) fn from_state(map: Map, state: State) -> Self {
        let nets = Nets::new(&state.track);
        let ground = Ground::new(state.land(), &state.track, nets.solved());
        let decks = Decks::new(nets.solved());
        Self { map, state, nets, decks, ground, hour: NOON, berths: BTreeMap::new(), thrown: 0, turn: 0, revision: 0, laid: 0, stood: 0, done: vec![], undone: vec![] }
    }
    pub(crate) fn state(&self) -> &State {
        &self.state
    }

    pub fn map(&self) -> &Map {
        &self.map
    }
    pub fn track(&self) -> &Track {
        &self.state.track
    }
    /// Where all track is. Always up to date.
    pub fn solved(&self) -> &Solved {
        self.nets.solved()
    }
    pub fn switches(&self) -> &Switches {
        &self.state.switches
    }
    pub fn auto(&self) -> &BTreeSet<End> {
        &self.state.auto
    }
    /// Leaves out what is set at places without a choice.
    pub(crate) fn sound(&mut self) {
        prune(&mut self.state.switches, self.nets.solved());
        let solved = self.nets.solved();
        self.state.auto.retain(|e| solved.piece(e.0).is_some_and(|p| p.points().contains(&e.1)));
    }
    /// How a point is set, among the ways from there.
    pub fn switch(&self, at: End) -> usize {
        let n = self.solved().piece(at.0).map_or(1, |p| p.from(at.1).len()).max(1);
        self.state.switches.get(&at).copied().unwrap_or(0) % n
    }
    /// Trains that run set points too. Nobody changed the city.
    pub fn push(&mut self, switches: Switches) {
        self.state.switches = switches;
        self.thrown += 1;
    }
    pub fn turn(&self) -> u64 {
        self.turn
    }
    pub fn thrown(&self) -> u64 {
        self.thrown
    }
    pub fn trains(&self) -> &BTreeMap<u32, Stock> {
        &self.state.trains
    }
    /// A number for the next train.
    pub fn next_train(&self) -> u32 {
        self.state.trains.keys().next_back().map_or(1, |k| k + 1)
    }
    /// Which pieces are connected: the number of a network for each of them.
    pub fn networks(&self) -> std::collections::HashMap<u32, usize> {
        self.nets.numbers()
    }
    pub fn cars(&self) -> u32 {
        self.state.cars
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The same, but only for the track and the trains.
    pub fn laid(&self) -> u64 {
        self.laid
    }
    /// The same for buildings, trees and everything else that is not track.
    pub fn stood(&self) -> u64 {
        self.stood
    }
    pub fn things(&self) -> &BTreeMap<u32, Thing> {
        &self.state.things
    }
    /// Whether there is a piece of track or a thing with this number.
    pub fn has(&self, id: u32) -> bool {
        self.state.things.contains_key(&id) || self.nets.shared(id).is_some()
    }
    /// How high something stands, in the world: on the highest land under it,
    /// or on the road that it is on. Lamps and benches stand on bridges too,
    /// but a tree beside or under one stays on the land.
    pub fn foot(&self, t: &Thing) -> f32 {
        let land = self.on_land(t);
        let What::Prop(p) = t.what else { return land };
        let deck = self.decks.over(t.at).map(|z| to_world(DVec3::Z * z).y);
        deck.filter(|d| *d > land && (p.of_street() || d - land < 1.0)).unwrap_or(land)
    }
    fn on_land(&self, t: &Thing) -> f32 {
        t.ground().map(|p| { let w = to_world(p); self.ground.height(w.x, w.z) }).fold(f32::MIN, f32::max)
    }
    /// The land with the track on it.
    pub fn ground(&self) -> &Ground {
        &self.ground
    }
    /// The height of the land at a place of track, in millimetres of track, as
    /// it is without any track on it.
    fn bare(&self, p: DVec3) -> f64 {
        let w = to_world(p);
        crate::to_track(Vec3::Y * self.state.land().height(w.x, w.z)).z
    }
    /// A place of track, put onto the land.
    pub fn onto(&self, p: DVec3) -> DVec3 {
        p.with_z(self.bare(p))
    }

    /// Another city in the place of this one. For everyone who watches the
    /// revision, that is a change like any other.
    pub fn become_city(&mut self, new: Self) {
        let (revision, laid, stood, thrown) = (self.revision + 1, self.laid + 1, self.stood + 1, self.thrown + 1);
        *self = Self { revision, laid, stood, thrown, turn: self.turn + 1, ..new };
    }

    // ---- Changes ----

    /// Changes the city, or says why not and leaves it as it was. Returns the
    /// new pieces.
    pub fn apply(&mut self, command: Command) -> Result<Vec<u32>, String> {
        self.apply_in(command, None)
    }

    /// The same, as part of a stroke: a slider that is being dragged is one
    /// step to undo.
    pub fn apply_in(&mut self, command: Command, stroke: Option<u64>) -> Result<Vec<u32>, String> {
        let (throws, train) = (matches!(command, Command::Switch(..) | Command::Auto(..)), matches!(command, Command::Train(..)));
        let (state, new) = self.changed(command)?;
        if throws || train {
            if state != self.state {
                self.state = state;
                self.thrown += throws as u64;
                self.laid += train as u64;
                self.revision += 1;
            }
            return Ok(new);
        }
        let pieces = differences(self.state.track.pieces.iter(), state.track.pieces.iter(), |p| p.id);
        let things = if Arc::ptr_eq(&self.state.things, &state.things) { vec![] } else { differences(self.state.things.values(), state.things.values(), |t| t.id) };
        for t in things.iter().filter_map(|d| d.1.as_ref()) {
            t.corners().iter().try_for_each(|p| if self.map.holds(to_world(*p)) { Ok(()) } else { Err("That is over the edge of the map.".to_string()) })?;
        }
        if state.things.len() > MOST_THINGS.max(self.state.things.len()) {
            return Err("There is no room for more buildings and trees.".into());
        }
        if let Some([p, t]) = ROOM.get() {
            if state.track.pieces.len() > *p.max(&self.state.track.pieces.len()) {
                return Err(format!("The demo has room for {p} pieces of track. The full game has no such limit."));
            }
            if state.things.len() > *t.max(&self.state.things.len()) {
                return Err(format!("The demo has room for {t} buildings and trees. The full game has room for {MOST_THINGS}."));
            }
        }
        for p in pieces.iter().filter_map(|d| d.1.as_ref()) {
            mixes(&state.track, p)?;
            state.track.check_piece(p).map_err(|e| format!("{}: {e}", state.track.name(p)))?;
        }
        let nets = if pieces.is_empty() { None } else { Some(self.nets.after(&state.track, &pieces)) };
        for p in nets.iter().flat_map(|n| &n.solved().pieces) {
            // Those that did not change are the same ones as before.
            if self.nets.shared(p.id).is_none_or(|old| !Arc::ptr_eq(old, p)) {
                self.fits(p)?;
            }
        }
        if pieces.is_empty() && state == self.state {
            return Ok(new);
        }
        let step = Step {
            pieces,
            things,
            switches: self.state.switches.keys().chain(state.switches.keys()).map(|k| (*k, [&self.state, &state].map(|s| s.switches.get(k).copied()))).filter(|s| s.1[0] != s.1[1]).collect(),
            auto: [self.state.auto.difference(&state.auto).copied().collect(), state.auto.difference(&self.state.auto).copied().collect()],
            cars: (state.cars != self.state.cars).then_some([self.state.cars, state.cars]),
            land: differing(self.state.land(), state.land()),
            water: (state.land().water != self.state.land().water).then_some([self.state.land().water, state.land().water]),
            stroke,
        };
        self.laid += !step.pieces.is_empty() as u64;
        self.thrown += !step.switches.is_empty() as u64;
        self.stood += !step.things.is_empty() as u64;
        self.state = state;
        if let Some(n) = nets {
            self.nets = n;
            self.decks = Decks::new(self.nets.solved());
        }
        self.settle();
        self.revision += 1;
        self.undone.clear();
        match self.done.last_mut().filter(|s| stroke.is_some() && s.stroke == stroke) {
            Some(last) => last.join(step),
            None => self.done.push(step),
        }
        while self.done.len() > STEPS || self.done.len() > 1 && self.done.iter().map(|s| s.land.len()).sum::<usize>() > CHUNKS {
            self.done.remove(0);
        }
        Ok(new)
    }

    pub fn can_undo(&self) -> bool {
        !self.done.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.undone.is_empty()
    }
    /// Takes back the last change. False if there is none.
    pub fn undo(&mut self) -> bool {
        self.back().is_some()
    }
    pub fn redo(&mut self) -> bool {
        self.again().is_some()
    }
    /// Undo, and what it did.
    pub fn back(&mut self) -> Option<Turned> {
        let step = self.done.pop()?;
        let turned = step.turned(&self.state.track, false);
        self.go(&step, false);
        self.undone.push(step);
        Some(turned)
    }
    /// The same for redo.
    pub fn again(&mut self) -> Option<Turned> {
        let step = self.undone.pop()?;
        let turned = step.turned(&self.state.track, true);
        self.go(&step, true);
        self.done.push(step);
        Some(turned)
    }

    fn go(&mut self, step: &Step, on: bool) {
        let changes: Vec<_> = step.pieces.iter().map(|(a, b)| if on { (a.clone(), b.clone()) } else { (b.clone(), a.clone()) }).collect();
        let mut all: BTreeMap<u32, Piece> = std::mem::take(&mut self.state.track.pieces).into_iter().map(|p| (p.id, p)).collect();
        for (old, new) in &changes {
            old.iter().for_each(|p| _ = all.remove(&p.id));
            new.iter().for_each(|p| _ = all.insert(p.id, p.clone()));
        }
        self.state.track.pieces = all.into_values().collect();
        if !step.things.is_empty() {
            let all = Arc::make_mut(&mut self.state.things);
            for (a, b) in &step.things {
                let (old, new) = if on { (a, b) } else { (b, a) };
                old.iter().for_each(|t| _ = all.remove(&t.id));
                new.iter().for_each(|t| _ = all.insert(t.id, t.clone()));
            }
            self.stood += 1;
        }
        for (id, s) in &step.switches {
            match s[on as usize] {
                Some(w) => _ = self.state.switches.insert(*id, w),
                None => _ = self.state.switches.remove(id),
            }
        }
        let [went, came] = if on { [&step.auto[0], &step.auto[1]] } else { [&step.auto[1], &step.auto[0]] };
        went.iter().for_each(|e| _ = self.state.auto.remove(e));
        self.state.auto.extend(came);
        // One that was set after it was laid.
        for id in changes.iter().filter(|c| c.1.is_none()).filter_map(|c| Some(c.0.as_ref()?.id)) {
            self.state.switches.retain(|e, _| e.0 != id);
            self.state.auto.retain(|e| e.0 != id);
        }
        if let Some(n) = step.cars {
            self.state.cars = n[on as usize];
        }
        if let Some(land) = &mut self.state.land {
            step.land.iter().for_each(|(k, c)| land.chunks[*k] = c[on as usize].clone());
            if let Some(w) = step.water {
                land.water = w[on as usize];
            }
        }
        if !changes.is_empty() {
            self.nets = self.nets.after(&self.state.track, &changes);
            self.decks = Decks::new(self.nets.solved());
        }
        self.settle();
        self.laid += !changes.is_empty() as u64;
        self.thrown += !step.switches.is_empty() as u64;
        self.revision += 1;
    }

    /// Track and land shape each other.
    fn settle(&mut self) {
        self.ground = self.ground.after(self.state.land(), &self.state.track, self.nets.solved());
    }

    fn changed(&self, command: Command) -> Result<(State, Vec<u32>), String> {
        let mut s = self.state.clone();
        let mut new = vec![];
        match command {
            Command::Lay(pieces) => {
                for l in &pieces {
                    let ends = [if let On::End(e) = l.on { Some(e) } else { None }, if let Kind::Link { to } = l.kind { Some(to) } else { None }];
                    if ends.into_iter().flatten().any(|e| !self.solved().open.contains(&e)) {
                        return Err("There is track at this end already.".into());
                    }
                }
                new = lay(&mut s.track, self.solved(), pieces)?;
            }
            Command::Splice(what) => {
                let open = self.open_without(&what.gone);
                let ends = what.laid.iter().flat_map(|l| [if let On::End(e) = l.on { Some(e) } else { None }, if let Kind::Link { to } = l.kind { Some(to) } else { None }]);
                if ends.flatten().any(|e| !open.contains(&e)) || what.gone.iter().any(|id| s.track.piece(*id).is_none()) {
                    return Err("The track there is not as it was.".into());
                }
                self.take(&mut s, &what.gone);
                new = lay(&mut s.track, self.solved(), what.laid.clone())?;
                // What hung on the old track hangs on the new one.
                let now = |e: End| what.keep.iter().find(|k| k.0 == e).map(|k| End(new[k.1], k.2));
                for old in &self.state.track.pieces {
                    let on = old.on.and_then(|a| Some(Attach { to: now(a.to)?, ..a }));
                    let to = if let Kind::Link { to } = old.kind { now(to) } else { None };
                    if (on.is_some() || to.is_some()) && let Some(p) = s.track.piece_mut(old.id) {
                        // The other end of a link may be gone for good.
                        if old.on.is_some_and(|a| on.is_none() && what.gone.contains(&a.to.0)) || matches!(old.kind, Kind::Link { to: e } if to.is_none() && what.gone.contains(&e.0)) {
                            continue;
                        }
                        *p = Piece { on: on.or(old.on), kind: to.map_or(old.kind.clone(), |to| Kind::Link { to }), ..old.clone() };
                    }
                }
            }
            Command::Remove(ids) => self.take(&mut s, &ids),
            Command::Edit(list) => {
                for (id, kind, own) in list {
                    s.track.reshape(id, |p| {
                        (p.kind, p.own) = (kind, own);
                        Ok(())
                    })?;
                }
            }
            Command::Place(what, put) => {
                self.is_free(put, &BTreeSet::new())?;
                new = self.put(&mut s, &what, put, false)?;
            }
            Command::Move(ids, put) => {
                self.is_free(put, &ids)?;
                let (what, _) = self.copy(&ids);
                self.take(&mut s, &ids);
                new = self.put(&mut s, &what, put, true)?;
            }
            Command::Switch(at, way) => {
                let p = self.solved().piece(at.0).ok_or("This piece is gone.")?;
                if !p.points().contains(&at.1) || way >= p.from(at.1).len() {
                    return Err("There is nothing to switch there.".into());
                }
                if way == 0 { s.switches.remove(&at) } else { s.switches.insert(at, way) };
            }
            Command::Auto(at, on) => {
                if !self.solved().piece(at.0).is_some_and(|p| p.points().contains(&at.1)) {
                    return Err("There is nothing to switch there.".into());
                }
                if on { s.auto.insert(at) } else { s.auto.remove(&at) };
            }
            Command::Train(_, Some(t)) if self.solved().is_road(t.piece) => return Err("Trains need rails.".into()),
            Command::Train(id, Some(t)) => _ = s.trains.insert(id, t),
            Command::Train(id, None) => _ = s.trains.remove(&id),
            Command::Cars(n) => s.cars = n.min(MOST_CARS),
            Command::Dab(d) => s.land.as_mut().ok_or("There is no land.")?.dab(&d)?,
            Command::Rework(ids, look) => {
                if look.parts().is_empty() {
                    return Err("Something of the building has to stay. Remove it as a whole instead.".into());
                }
                let all = Arc::make_mut(&mut s.things);
                for id in ids {
                    let Some(What::House(d)) = all.get_mut(&id).map(|t| &mut t.what) else { return Err("This building is gone.".into()) };
                    *d = look.clone();
                }
            }
            Command::Water(to) => s.land.as_mut().ok_or("There is no land.")?.set_water(to)?,
        }
        Ok((s, new))
    }

    /// Whether an end can be joined to, once these pieces are out of the way.
    fn is_free(&self, put: Put, without: &BTreeSet<u32>) -> Result<(), String> {
        match put {
            Put::Join { to, .. } if !self.open_without(without).contains(&to) => Err("There is track at this end already.".into()),
            _ => Ok(()),
        }
    }

    /// Takes pieces away. What was attached to them stays where it is.
    fn take(&self, s: &mut State, ids: &BTreeSet<u32>) {
        if ids.iter().any(|id| s.things.contains_key(id)) {
            Arc::make_mut(&mut s.things).retain(|id, _| !ids.contains(id));
        }
        s.track.pieces.retain(|p| !ids.contains(&p.id));
        s.switches.retain(|e, _| !ids.contains(&e.0));
        s.auto.retain(|e| !ids.contains(&e.0));
        s.track.pieces.retain_mut(|p| {
            let lost = p.on.is_some_and(|a| ids.contains(&a.to.0)) || matches!(p.kind, Kind::Link { to } if ids.contains(&to.0));
            !lost || loosen(p, self.solved())
        });
    }

    /// Adds a part, with new ids or its own ones.
    fn put(&self, s: &mut State, what: &Blueprint, put: Put, same: bool) -> Result<Vec<u32>, String> {
        let clip = Clip::new(what.clone(), &s.track);
        let (at, yaw) = self.place_of(&clip, put).ok_or("That end is gone.")?;
        let mut pieces = what.pieces.clone();
        let mut attached = None;
        if let Put::Join { mine, to } = put && let Some(turned) = clip.hung_on(mine.0, &s.track) {
            pieces = turned;
            attached = Some((mine, to));
        }
        let ids: BTreeMap<u32, u32> = pieces.iter().map(|p| if same { (p.id, p.id) } else { s.track.next += 1; (p.id, s.track.next) }).collect();
        for p in &mut pieces {
            let old = p.id;
            p.id = ids[&old];
            if let Some(a) = &mut p.on {
                a.to.0 = ids[&a.to.0];
            } else {
                (p.at, p.yaw) = (at + track::turn(p.at, yaw), (p.yaw + yaw).rem_euclid(360.0));
            }
            if let Kind::Link { to } = &mut p.kind {
                to.0 = ids[&to.0];
            }
            if let Some((mine, to)) = attached.filter(|a| a.0.0 == old) {
                p.on = Some(Attach { to, mine: mine.1 });
            }
        }
        s.switches.extend(what.switches.iter().filter_map(|(e, w)| Some((End(*ids.get(&e.0)?, e.1), *w))));
        s.auto.extend(what.auto.iter().filter_map(|e| Some(End(*ids.get(&e.0)?, e.1))));
        s.track.pieces.extend(pieces);
        s.track.pieces.sort_by_key(|p| p.id);
        let mut new: Vec<u32> = ids.into_values().collect();
        if !what.things.is_empty() {
            let all = Arc::make_mut(&mut s.things);
            for t in &what.things {
                let id = if same { t.id } else { s.track.next += 1; s.track.next };
                all.insert(id, Thing { id, at: (at + track::turn(t.at, yaw)).with_z(0.0), yaw: (t.yaw + yaw).rem_euclid(360.0), what: t.what.clone() });
                new.push(id);
            }
        }
        Ok(new)
    }

    /// Where the middle of a part comes to, and how far it is turned.
    pub fn place_of(&self, clip: &Clip, put: Put) -> Option<(DVec3, f64)> {
        match put {
            Put::Ground(at, yaw) => Some((at, yaw)),
            Put::Join { mine, to } => {
                let (p, q) = (clip.solved.port(mine)?, self.solved().port(to)?);
                let yaw = (q.yaw + 180.0 - p.yaw).rem_euclid(360.0);
                Some((q.pos - track::turn(p.pos, yaw), yaw))
            }
        }
    }

    // ---- Looking ahead ----

    /// What pieces would look like, and why they cannot be laid, if so. Takes
    /// as long as the new pieces need, however large the city is.
    pub fn preview(&self, pieces: &[Laid], gone: &BTreeSet<u32>) -> (Vec<Arc<Solid>>, Result<(), String>) {
        let without = (!gone.is_empty()).then(|| self.open_without(gone));
        let open = without.as_ref().unwrap_or(&self.solved().open);
        // Only the ends that they touch, as short pieces of their own.
        let mut track = Track { pieces: vec![], next: 0, ..self.track().clone_empty() };
        let mut known: BTreeMap<End, End> = BTreeMap::new();
        let mut stand_in = |e: End| -> Option<End> {
            if let Some(k) = known.get(&e) {
                return Some(*k);
            }
            let s = self.solved().piece(e.0)?;
            let q: Port = *s.centers.get(s.end(e.1))?;
            let long = 20.0;
            let kind = Kind::Ride { go: Go::Straight, length: Len::Mm(long), slope: [q.pitch; 2] };
            let back = track::Port { pitch: q.pitch, yaw: q.yaw, pos: q.pos }.dir() * long;
            let id = track.add(kind, None, q.pos - back, q.yaw);
            let f = &s.fields;
            track.piece_mut(id)?.own = Own::from_iter([("lanes".into(), f.lanes.into()), ("spacing".into(), f.spacing.into()), ("width".into(), f.width.into()), ("gauge".into(), f.gauge.into())]);
            if f.is_road() {
                track.piece_mut(id)?.own.insert("cars".into(), f.cars.into());
            }
            if f.is_coaster() {
                track.piece_mut(id)?.own.insert("coaster".into(), self.track().piece(e.0)?.own.get("coaster")?.clone());
            }
            // Lanes are counted from the left of the way ahead, which may be the other way there.
            let lane = if s.first(e.1) { s.lanes - 1 - s.lane(e.1) } else { s.lane(e.1) };
            known.insert(e, End(id, lane * 2 + 1));
            Some(End(id, lane * 2 + 1))
        };
        let mut moved = pieces.to_vec();
        for l in &mut moved {
            let gone = || (vec![], Err("There is track at this end already.".into()));
            if let On::End(e) = &mut l.on {
                match stand_in(*e).filter(|_| open.contains(e)) {
                    Some(k) => *e = k,
                    None => return gone(),
                }
            }
            if let Kind::Link { to } = &mut l.kind {
                match stand_in(*to).filter(|_| open.contains(to)) {
                    Some(k) => *to = k,
                    None => return gone(),
                }
            }
        }
        let before = track.solve();
        let new = match lay(&mut track, &before, moved) {
            Ok(n) => n,
            Err(e) => return (vec![], Err(e)),
        };
        for p in track.pieces.iter().filter(|p| new.contains(&p.id)) {
            if let Err(e) = mixes(&track, p) {
                return (vec![], Err(e));
            }
            if let Err(e) = track.check_piece(p) {
                return (vec![], Err(format!("{}: {e}", track.name(p))));
            }
        }
        let mut solved = track.solve();
        solved.pieces.retain(|p| new.contains(&p.id));
        let fine = solved.pieces.iter().try_for_each(|p| self.fits(p));
        (solved.pieces, fine)
    }

    /// Whether a part can be put down at a place.
    pub fn takes(&self, clip: &Clip, at: DVec3, yaw: f64) -> Result<(), String> {
        clip.edge.iter().try_for_each(|p| self.is_inside(at + track::turn(*p, yaw)))
    }

    /// The ends that a part fits on if it is let go near them.
    pub fn snap(&self, clip: &Clip, at: DVec3, yaw: f64, without: &BTreeSet<u32>, reach: f64) -> Option<Put> {
        let open = self.open_without(without);
        let ends: Vec<(End, Port)> = open.iter().filter_map(|e| Some((*e, self.solved().port(*e)?))).collect();
        let mut best: Option<(f64, Put)> = None;
        for mine in &clip.solved.open {
            let Some(p) = clip.solved.port(*mine) else { continue };
            let pos = at + track::turn(p.pos, yaw);
            for (to, q) in &ends {
                let far = pos.truncate().distance(q.pos.truncate());
                if far < reach && clip.solved.sort(mine.0) == self.solved().sort(to.0) && between(p.yaw + yaw + 180.0, q.yaw).abs() < 50.0 && best.is_none_or(|b| far < b.0) {
                    best = Some((far, Put::Join { mine: *mine, to: *to }));
                }
            }
        }
        best.map(|b| b.1)
    }

    /// Where a part without track goes when it is let go near a road: houses
    /// stand beside it and look at it, in a row with their neighbours, and
    /// lamps and benches are on the pavement.
    pub fn beside(&self, clip: &Clip, at: DVec3, without: &BTreeSet<u32>) -> Option<(DVec3, f64)> {
        let things = &clip.part.things;
        if !clip.part.pieces.is_empty() || things.is_empty() {
            return None;
        }
        let house = things.iter().any(|t| matches!(t.what, What::House(_)));
        if !house && !things.iter().all(|t| matches!(t.what, What::Prop(p) if p.of_street())) {
            return None;
        }
        // The front of the first one looks at the road, however it was copied.
        let own = things.iter().find(|t| !house || matches!(t.what, What::House(_))).map_or(0.0, |t| t.yaw);
        let (mut low, mut high) = (DVec3::MAX, DVec3::MIN);
        things.iter().flat_map(|t| t.corners()).map(|p| track::turn(p, -own)).for_each(|p| (low, high) = (low.min(p), high.max(p)));
        let deep = if house { high.y - low.y } else { 0.0 };
        let mut best: Option<(f64, DVec3, DVec3, f64)> = None;
        for p in self.solved().pieces.iter().filter(|p| p.fields.is_road() && !matches!(p.kind, Kind::Meet { .. })) {
            let reach = p.fields.half() + deep + millimetres(8.0);
            for r in &p.routes {
                let l = r.length();
                if (r.spot(l / 2.0).p - at).truncate().length() > reach + l {
                    continue;
                }
                let n = (l / 8.0).ceil().max(1.0) as usize;
                for s in (0..=n).map(|i| r.spot(l * i as f64 / n as f64)) {
                    let d = (s.p - at).truncate().length();
                    if d < reach && best.is_none_or(|b| d < b.0) {
                        best = Some((d, s.p, s.left().with_z(0.0).normalize_or(DVec3::Y), p.fields.half()));
                    }
                }
            }
        }
        let (_, p, left, half) = best?;
        let out = if (at - p).dot(left) >= 0.0 { left } else { -left };
        let yaw = (out.y.atan2(out.x).to_degrees() - 90.0).rem_euclid(360.0);
        let along = track::turn(DVec3::X, yaw);
        // Houses begin behind the pavement, and everything else ends with it.
        let from = if house { half + millimetres(1.0) } else { half - millimetres(0.02) - (high.y - low.y) };
        // On from where it was let go, which is between two spots.
        let mut place = p + along * (at - p).dot(along) + out * (from - low.y) - along * (low.x + high.x) / 2.0;
        if house {
            // In a row, walls touch instead of standing in each other.
            let mut by: Option<f64> = None;
            for t in self.state.things.values().filter(|t| matches!(t.what, What::House(_)) && !without.contains(&t.id) && t.at.distance(place) < millimetres(60.0) && between(t.yaw, yaw).abs() < 4.0) {
                let c = t.corners().map(|c| c - place);
                let edge = |k: DVec3| (c.iter().map(|c| c.dot(k)).fold(f64::MAX, f64::min), c.iter().map(|c| c.dot(k)).fold(f64::MIN, f64::max));
                let ((a, b), (front, back)) = (edge(along), edge(out));
                if back < low.y || front > high.y {
                    continue;
                }
                for d in [b - low.x, a - high.x] {
                    if d.abs() < millimetres(4.0) && by.is_none_or(|b| d.abs() < b.abs()) {
                        by = Some(d);
                    }
                }
            }
            place += along * by.unwrap_or(0.0);
        }
        Some((place.with_z(0.0), (yaw - own).rem_euclid(360.0)))
    }

    /// Buildings that stand on track or on a road.
    fn blocked(track: &Track, solved: &Solved, things: &BTreeMap<u32, Thing>) -> Vec<Note> {
        const WIDE: f64 = 400.0;
        let key = |p: DVec3| ((p.x / WIDE).floor() as i32, (p.y / WIDE).floor() as i32);
        let mut near: BTreeMap<(i32, i32), Vec<&Thing>> = BTreeMap::new();
        for t in things.values().filter(|t| matches!(t.what, What::House(_))) {
            let c = t.corners();
            let (a, b) = (key(c.iter().copied().reduce(DVec3::min).unwrap()), key(c.iter().copied().reduce(DVec3::max).unwrap()));
            (a.0..=b.0).flat_map(|x| (a.1..=b.1).map(move |y| (x, y))).for_each(|k| near.entry(k).or_default().push(t));
        }
        let mut found: BTreeMap<u32, u32> = BTreeMap::new();
        for p in &solved.pieces {
            let half = p.fields.half() * 0.8;
            for s in p.routes.iter().flat_map(|r| &r.spots) {
                for q in [-half, 0.0, half].map(|x| s.at(x, 0.0)) {
                    for t in near.get(&key(q)).into_iter().flatten() {
                        // Bridges and tunnels are somewhere else.
                        let [a, b] = t.around();
                        let d = track::turn(q - t.at, -t.yaw) * SCALE;
                        if a.x < d.x && d.x < b.x && a.y < d.y && d.y < b.y && s.p.z.abs() < 40.0 {
                            found.entry(t.id).or_insert(p.id);
                        }
                    }
                }
            }
        }
        found.into_iter().filter_map(|(t, p)| Some(Note { piece: Some(t), text: format!("It stands on {}.", track.name(track.piece(p)?)) })).collect()
    }

    /// The ends that would be open if these pieces were gone.
    fn open_without(&self, ids: &BTreeSet<u32>) -> Vec<End> {
        let s = self.solved();
        let left = s.joints.iter().flat_map(|(a, b)| [(*a, *b), (*b, *a)]).filter(|(a, b)| ids.contains(&a.0) && !ids.contains(&b.0)).map(|j| j.1);
        s.open.iter().copied().filter(|e| !ids.contains(&e.0)).chain(left).collect()
    }

    /// A copy of some pieces, and where its middle is.
    pub fn copy(&self, ids: &BTreeSet<u32>) -> (Blueprint, DVec3) {
        Blueprint::of(&self.state, self.solved(), ids, |p| self.onto(p))
    }

    /// All pieces that are connected with any of these.
    pub fn connected(&self, ids: &BTreeSet<u32>) -> BTreeSet<u32> {
        let mut all = self.nets.connected(ids);
        // Buildings are connected to nothing, but they stay chosen.
        all.extend(ids.iter().filter(|id| self.state.things.contains_key(id)));
        all
    }

    /// Whether a piece is on the map, and not too deep or too high.
    fn fits(&self, p: &Solid) -> Result<(), String> {
        let half = p.fields.half();
        p.routes.iter().flat_map(|r| &r.spots).try_for_each(|s| [-half, half].iter().try_for_each(|x| self.is_inside(DVec3 { z: s.p.z, ..s.at(*x, 0.0) })))
    }

    fn is_inside(&self, p: DVec3) -> Result<(), String> {
        if !self.map.holds(to_world(p)) {
            return Err("That is over the edge of the map.".into());
        }
        let y = p.z * SCALE;
        if y < LOWEST as f64 + 1.0 {
            return Err("That is too deep below the ground.".into());
        }
        if y > HIGHEST as f64 + 50.0 {
            return Err("That is too high.".into());
        }
        Ok(())
    }

    /// What is wrong with the track, and where its pillars are. Takes longer
    /// in a large city, so the answer can be worked out somewhere else.
    pub fn survey(&self) -> impl FnOnce() -> Survey + Send + 'static {
        let (track, solved, ground, things) = (self.track().clone(), self.solved().clone(), self.ground.clone(), self.state.things.clone());
        move || {
            let mut notes = track.advice(&solved);
            notes.extend(ground.notes());
            notes.extend(Self::blocked(&track, &solved, &things));
            let (bores, spans) = ground.built();
            let caps = solved.open.iter().filter_map(|e| Some((solved.port(*e)?, solved.piece(e.0)?.fields.clone()))).filter(|c| c.1.is_road()).collect();
            Survey { levels: track::cross::levels(&solved).0, caps, notes, posts: track.posts_on(&solved, |p| ground.under(p)).0, bores, spans }
        }
    }
    pub fn advice(&self) -> Vec<Note> {
        self.survey()().notes
    }
    pub fn posts(&self) -> Vec<Post> {
        self.survey()().posts
    }

    // ---- Closing gaps ----

    /// Pieces that join two open ends that belong together: ordinary ones if
    /// they fit, or one that bends. From one end, or from wherever it is best.
    pub fn close(&self, from: Option<End>) -> Result<Vec<Laid>, String> {
        let (a, b) = self.pair(from)?;
        self.join(a, b)
    }
    /// The same, as what to do about it.
    pub fn closing(&self, from: Option<End>) -> Result<Command, String> {
        let (a, b) = self.pair(from)?;
        self.joined(a, b)
    }

    fn pair(&self, from: Option<End>) -> Result<(End, End), String> {
        let s = self.solved();
        let near = |a: End| {
            let p = s.port(a)?;
            let far = |b: End| s.port(b).map_or(f64::MAX, |q| p.pos.distance(q.pos) + between(p.yaw + 180.0, q.yaw).abs());
            s.open.iter().copied().filter(|b| b.0 != a.0 && s.sort(b.0) == s.sort(a.0)).min_by(|x, y| far(*x).total_cmp(&far(*y))).map(|b| (a, b))
        };
        from.filter(|e| s.open.contains(e)).and_then(near).or_else(|| self.track().nearest_gap(s)).ok_or("There are no two open ends to join.".into())
    }

    pub fn join(&self, a: End, b: End) -> Result<Vec<Laid>, String> {
        let s = self.solved();
        let (Some(p), Some(q)) = (s.port(a), s.port(b)) else { return Err("That end is gone.".into()) };
        // Like the track that it goes on from.
        let own = self.track().piece(a.0).map(|p| looks(&p.own)).unwrap_or_default();
        if let Some(way) = self.track().close_with(&own, p, q) {
            let on = |i: usize| if i == 0 { On::End(a) } else { On::Last };
            return Ok(way.kinds.into_iter().enumerate().map(|(i, (kind, more))| Laid::new(kind, own.clone().into_iter().chain(more).collect(), on(i))).collect());
        }
        if s.sort(a.0) == Sort::Coaster && let Some(way) = around(p, q, 200.0) {
            let on = |i: usize| if i == 0 { On::End(a) } else { On::Last };
            return Ok(way.into_iter().enumerate().map(|(i, (kind, more))| Laid::new(kind, own.clone().into_iter().chain(more).collect(), on(i))).collect());
        }
        Ok(vec![Laid::new(Kind::Link { to: b }, own, On::End(a))])
    }

    /// A small circuit over a hill, to try things on.
    pub fn example() -> Vec<Laid> {
        let straight = |length: f64, rise: f64| Kind::Straight { length: Len::Units(length), rise };
        let curve = || Kind::Curve { left: true, rise: 0.0 };
        let half: Vec<Kind> = [straight(4.0, 50.0), straight(2.0, 0.0), straight(4.0, -50.0)].into_iter().chain((0..6).map(|_| curve())).collect();
        let back: Vec<Kind> = [straight(2.0, 0.0), straight(4.0, 0.0), straight(4.0, 0.0)].into_iter().chain((0..6).map(|_| curve())).collect();
        let start = On::Ground(DVec3::new(-800.0, -360.0, 0.0), 0.0);
        let mut all: Vec<Laid> = half.into_iter().chain(back).enumerate().map(|(i, kind)| Laid::new(kind, Own::new(), if i == 0 { start } else { On::Last })).collect();
        // A factory for the train, and a station where it stops.
        let hall = |length: f64, platform: f64, sides| Kind::Station { length: Len::Units(length), sides, platform };
        (all[9].kind, all[9].own) = (hall(2.0, 15.0, track::Sides::Both), Own::from_iter([("shed".to_string(), "factory".into())]));
        all[11].kind = hall(4.0, 40.0, track::Sides::Right);
        all
    }
}

/// The shortest way between two level ends with a curve, a straight and another
/// curve. One that just bends would be far too tight for fast trains.
pub(crate) fn around(from: Port, to: Port, radius: f64) -> Option<Vec<(Kind, Own)>> {
    if from.pitch.abs() > 0.01 || to.pitch.abs() > 0.01 {
        return None;
    }
    let dir = |yaw: f64| glam::DVec2::from_angle(yaw.to_radians());
    let (p, q, end) = (from.pos.truncate(), to.pos.truncate(), to.yaw + 180.0);
    let mut best: Option<(f64, Vec<(Kind, Own)>)> = None;
    for (a, b) in [(1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)] {
        // The middles of the two circles, and the straight that touches both.
        let (c, d) = (p + dir(from.yaw).perp() * a * radius, q + dir(end).perp() * b * radius);
        let line = d - c;
        let across = (b - a) * radius;
        let long = (line.length_squared() - across * across).max(0.0).sqrt();
        if line.length() < across.abs() + 1.0 {
            continue;
        }
        let yaw = (line.to_angle() - across.atan2(long)).to_degrees();
        let angles = [(a * (yaw - from.yaw)).rem_euclid(360.0), (b * (end - yaw)).rem_euclid(360.0)].map(|v| if v > 359.99 { 0.0 } else { v });
        let rise = to.pos.z - from.pos.z;
        if long < 3.0 || long > 5000.0 || rise.abs() > long * 0.6 || angles.iter().any(|v| *v > 0.01 && *v < 1.0) {
            continue;
        }
        let curve = |side: f64, angle: f64| (angle >= 1.0).then(|| (Kind::Curve { left: side > 0.0, rise: 0.0 }, Own::from_iter([("radius".to_string(), radius.into()), ("angle".to_string(), angle.into())])));
        let all = [curve(a, angles[0]), Some((Kind::Straight { length: Len::Mm(long), rise }, Own::new())), curve(b, angles[1])];
        let far = long + radius * (angles[0] + angles[1]).to_radians();
        if best.as_ref().is_none_or(|b| far < b.0) {
            best = Some((far, all.into_iter().flatten().collect()));
        }
    }
    best.map(|b| b.1)
}

/// Roads do not go on in rails, nor either of them in a roller coaster.
fn mixes(track: &Track, p: &Piece) -> Result<(), String> {
    let to = [p.on.map(|a| a.to), if let Kind::Link { to } = p.kind { Some(to) } else { None }];
    let other = |e: End| track.piece(e.0).is_some_and(|q| Sort::of(&q.own) != Sort::of(&p.own));
    if to.into_iter().flatten().any(other) { Err("Rails, roads and roller coasters do not go on in each other.".into()) } else { Ok(()) }
}

/// The fields that make track look the way it does, without its shape and
/// without what it does to trains.
pub fn looks(own: &Own) -> Own {
    own.iter().filter(|(k, _)| !matches!(k.as_str(), "radius" | "angle" | "tilt" | "drive" | "pace" | "shed" | "wait")).map(|(k, v)| (k.clone(), v.clone())).collect()
}

fn lay(track: &mut Track, solved: &Solved, pieces: Vec<Laid>) -> Result<Vec<u32>, String> {
    let mut new: Vec<u32> = vec![];
    for l in pieces {
        let (on, at, yaw) = match l.on {
            On::Ground(at, yaw) => (None, at, yaw),
            On::End(e) => {
                let f: Fields = track.fields.with(&l.own);
                let p = Piece { id: 0, kind: l.kind.clone(), on: None, at: DVec3::ZERO, yaw: 0.0, own: l.own.clone() };
                let ends = track.ends(&p).max(1);
                let (lanes, mine) = (f.lanes.max(1) as usize, l.mine % ends);
                let mut lane = Track::lane_for(solved, e, lanes, ends) / ends;
                // Where it arrives instead of begins, its lanes are the other way around.
                if lanes > 1 && !(Track { pieces: vec![p], ..track.clone_empty() }).solve().pieces[0].first(mine) {
                    lane = lanes - 1 - lane;
                }
                (Some(Attach { to: e, mine: lane * ends + mine }), DVec3::ZERO, 0.0)
            }
            On::Of(i, end) => (Some(Attach { to: End(*new.get(i).ok_or("There is no piece before it.")?, end), mine: l.mine }), DVec3::ZERO, 0.0),
            On::Last => (Some(Attach { to: End(*new.last().ok_or("There is no piece before it.")?, 1), mine: 0 }), DVec3::ZERO, 0.0),
        };
        let id = track.add(l.kind, on, at, yaw);
        track.piece_mut(id).unwrap().own = l.own;
        new.push(id);
    }
    Ok(new)
}

/// The chunks that differ between two lands of the same size.
fn differing(old: &Land, new: &Land) -> BTreeMap<usize, [Option<Arc<Chunk>>; 2]> {
    let same = |a: &Option<Arc<Chunk>>, b: &Option<Arc<Chunk>>| match (a, b) {
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        (a, b) => a.is_none() && b.is_none(),
    };
    old.chunks.iter().zip(&new.chunks).enumerate().filter(|(_, (a, b))| !same(a, b)).map(|(k, (a, b))| (k, [a.clone(), b.clone()])).collect()
}

/// What differs between two lists that are in the order of their ids.
fn differences<'a, T: Clone + PartialEq + 'a>(old: impl Iterator<Item = &'a T>, new: impl Iterator<Item = &'a T>, id: impl Fn(&T) -> u32) -> Vec<Change<T>> {
    let (mut a, mut b) = (old.peekable(), new.peekable());
    let mut out = vec![];
    loop {
        match (a.peek(), b.peek()) {
            (None, None) => return out,
            (Some(p), Some(q)) if id(p) == id(q) => {
                if p != q {
                    out.push((Some((*p).clone()), Some((*q).clone())));
                }
                a.next();
                b.next();
            }
            (Some(p), q) if q.is_none_or(|q| id(p) < id(q)) => out.push((a.next().cloned(), None)),
            _ => out.push((None, b.next().cloned())),
        }
    }
}

impl Step {
    fn turned(&self, track: &Track, on: bool) -> Turned {
        // All of it as it was done, from the first to the second.
        let new: Vec<&Piece> = self.pieces.iter().filter(|c| c.0.is_none()).filter_map(|c| c.1.as_ref()).collect();
        let old: Vec<&Piece> = self.pieces.iter().filter(|c| c.1.is_none()).filter_map(|c| c.0.as_ref()).collect();
        let other: Vec<&Piece> = self.pieces.iter().filter(|c| c.0.is_some()).filter_map(|c| c.1.as_ref()).collect();
        let stood: Vec<&Thing> = self.things.iter().filter(|c| c.0.is_none()).filter_map(|c| c.1.as_ref()).collect();
        let fell: Vec<&Thing> = self.things.iter().filter(|c| c.1.is_none()).filter_map(|c| c.0.as_ref()).collect();
        let reworked: Vec<&Thing> = self.things.iter().filter(|c| c.0.is_some()).filter_map(|c| c.1.as_ref()).collect();
        let names = |p: &[&Piece], t: &[&Thing]| match (p, t) {
            ([p], []) => track.name(p),
            ([], [t]) => t.name().to_string(),
            _ => format!("{} pieces", p.len() + t.len()),
        };
        // Of what goes into track that was there, the piece that is new.
        let fork: Vec<&Piece> = new.iter().copied().filter(|p| track.ends(p) > 2).collect();
        let text = if !new.is_empty() || !stood.is_empty() {
            format!("laying {}", if !old.is_empty() && fork.len() == 1 { track.name(fork[0]) } else { names(&new, &stood) })
        } else if !old.is_empty() || !fell.is_empty() {
            format!("removing {}", names(&old, &fell))
        } else if !other.is_empty() || !reworked.is_empty() {
            format!("a change of {}", names(&other, &reworked))
        } else if self.cars.is_some() {
            "the number of cars".to_string()
        } else if self.water.is_some() {
            "the height of the water".to_string()
        } else {
            "a change of the land".to_string()
        };
        let (came, went) = if on { (&new, &old) } else { (&old, &new) };
        let things = if on { &stood } else { &fell };
        Turned { text, went: went.iter().map(|p| (*p).clone()).collect(), came: came.iter().map(|p| p.id).chain(things.iter().map(|t| t.id)).collect() }
    }

    /// Goes on with a step that came right after it.
    fn join(&mut self, next: Step) {
        fn join<T>(all: &mut Vec<Change<T>>, next: Vec<Change<T>>, id: impl Fn(&T) -> u32) {
            let of = |d: &Change<T>| d.0.as_ref().or(d.1.as_ref()).map(&id);
            for n in next {
                match all.iter_mut().find(|d| of(d) == of(&n)) {
                    Some(d) => d.1 = n.1,
                    None => all.push(n),
                }
            }
        }
        join(&mut self.pieces, next.pieces, |p| p.id);
        join(&mut self.things, next.things, |t| t.id);
        for (all, more) in self.auto.iter_mut().zip(next.auto) {
            all.extend(more);
        }
        for (id, [a, b]) in next.switches {
            self.switches.entry(id).and_modify(|s| s[1] = b).or_insert([a, b]);
        }
        if let Some([a, b]) = next.cars {
            self.cars = Some([self.cars.map_or(a, |t| t[0]), b]);
        }
        for (k, [a, b]) in next.land {
            self.land.entry(k).and_modify(|l| l[1] = b.clone()).or_insert([a, b]);
        }
        if let Some([a, b]) = next.water {
            self.water = Some([self.water.map_or(a, |w| w[0]), b]);
        }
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
    use crate::{Paint, Way};
    use track::{Fork, Sides};

    fn one(kind: Kind, on: On) -> Command {
        Command::Lay(vec![Laid::new(kind, Own::new(), on)])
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
        assert!(c.apply(one(straight(-400.0), MIDDLE)).is_err());
        let deep = On::Ground(DVec3::Z * millimetres(-29.5), 0.0);
        assert!(c.apply(one(straight(0.0), deep)).unwrap_err().contains("deep"));
        assert_eq!((c.revision(), c.track().pieces.len()), (0, 0));
        // It can still be looked at.
        let (seen, why) = c.preview(&[Laid::new(straight(0.0), Own::new(), edge)], &BTreeSet::new());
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
        c.apply(Command::Remove([new[4]].into())).unwrap();
        assert_eq!(c.solved().open.len(), 2);
        let fill = c.close(None).unwrap();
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

    fn set(ids: &[u32]) -> BTreeSet<u32> {
        ids.iter().copied().collect()
    }
    /// The city as if it had just been loaded.
    fn afresh(c: &City) {
        let new = c.track().solve();
        assert_eq!(new.pieces, c.solved().pieces);
        let sorted = |v: &[End]| v.iter().copied().collect::<BTreeSet<End>>();
        assert_eq!(sorted(&new.open), sorted(&c.solved().open));
        let pairs = |s: &Solved| s.joints.iter().map(|(a, b)| (*a.min(b), *a.max(b))).collect::<BTreeSet<_>>();
        assert_eq!(pairs(&new), pairs(c.solved()));
    }

    /// Many changes of all kinds, all undone, and all done again. After each
    /// one, solving only a part has to give the same as solving everything.
    #[test]
    fn everything_can_be_undone() {
        let mut c = City::default();
        let mut seed = 7u64;
        let mut dice = |n: usize| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) as usize % n
        };
        let mut saw = vec![c.state.clone()];
        let houses: Vec<Arc<Design>> = crate::build::ready().into_iter().flatten().map(Arc::new).collect();
        let mut kinds = [0; 14];
        for turn in 0..600 {
            let ids: Vec<u32> = c.track().pieces.iter().map(|p| p.id).chain(c.things().keys().copied()).collect();
            let mut some = |n: usize| -> BTreeSet<u32> { if ids.is_empty() { BTreeSet::new() } else { (0..n).map(|_| ids[dice(ids.len())]).collect() } };
            let (few, one) = (some(4), some(1).pop_first());
            let spot = DVec3::new(dice(8000) as f64 - 4000.0, dice(8000) as f64 - 4000.0, 0.0);
            let yaw = dice(24) as f64 * 15.0;
            let end = (!c.solved().open.is_empty()).then(|| c.solved().open[dice(c.solved().open.len())]);
            let kind = [straight(0.0), Kind::Curve { left: true, rise: 0.0 }, Kind::Curve { left: false, rise: 20.0 }, Kind::Junction { fork: Fork::Left, length: Len::Units(1.0) }][dice(4)].clone();
            let which = dice(14);
            let command = match (which, one, end) {
                (0, ..) => one_of(kind, On::Ground(spot, yaw)),
                (1, _, Some(e)) => one_of(kind, On::End(e)),
                (2, Some(_), _) => Command::Remove(few),
                (3, Some(i), _) => Command::Edit(vec![(i, kind, Own::from_iter([("angle".to_string(), 45.0.into())]))]),
                (4, Some(_), Some(to)) => {
                    let part = Arc::new(c.copy(&few).0);
                    let clip = Clip::new((*part).clone(), c.track());
                    let mine = clip.solved.open.first().copied();
                    Command::Place(part, mine.filter(|_| turn % 2 == 0).map_or(Put::Ground(spot, yaw), |mine| Put::Join { mine, to }))
                }
                (5, Some(_), _) => Command::Move(few, Put::Ground(spot, yaw)),
                (6, ..) => {
                    let all: Vec<End> = c.solved().pieces.iter().flat_map(|p| p.points().into_iter().map(|k| End(p.id, k))).collect();
                    if all.is_empty() { continue }
                    Command::Switch(all[dice(all.len())], dice(2))
                }
                (7, ..) => Command::Dab(Dab { at: glam::Vec2::new(dice(700) as f32 - 350.0, dice(700) as f32 - 350.0), radius: 5.0 + dice(60) as f32, way: [Way::Raise(dice(30) as f32 - 12.0), Way::Smooth(0.5), Way::Paint(Paint::Sand)][dice(3)] }),
                (9, ..) => Command::Lay(vec![Laid::new([straight(0.0), Kind::Meet { length: Len::Units(1.0), arms: 4 }][dice(2)].clone(), road(1), end.filter(|_| dice(2) == 0).map_or(On::Ground(spot, yaw), On::End))]),
                (11, ..) => Command::Place(Arc::new(Blueprint { things: vec![thing(What::House(houses[dice(houses.len())].clone())), thing(What::Prop(crate::Prop::ALL[dice(12)]))], ..Default::default() }), Put::Ground(spot, yaw)),
                (12, ..) => {
                    let some: BTreeSet<u32> = c.things().values().filter(|t| matches!(t.what, What::House(_))).map(|t| t.id).take(1 + dice(3)).collect();
                    if some.is_empty() { continue }
                    Command::Rework(some, houses[dice(houses.len())].clone())
                }
                (10, ..) => Command::Cars(dice(50) as u32),
                (13, Some(i), _) => {
                    let fork = Kind::Junction { fork: [Fork::Left, Fork::Right][dice(2)], length: Len::Units(1.0) };
                    let at = end.filter(|_| dice(3) == 0).map(|e| c.fit(&fork, &Own::new(), e, dice(4)));
                    let Some(s) = at.or_else(|| c.into_track(&fork, &Own::new(), i, dice(600) as f64, dice(4), None)) else { continue };
                    s.command()
                }
                (8, ..) => Command::Water(dice(20) as f32 - 10.0),
                _ => continue,
            };
            let command = if turn % 50 == 49 { c.close(None).map(Command::Lay).unwrap_or(command) } else { command };
            let (before, throws) = (c.state.clone(), matches!(command, Command::Switch(..)));
            if c.apply(command).is_err() {
                assert!(c.state == before);
                continue;
            }
            if c.state != before {
                // Switches are for the trains, and no step to undo.
                if throws { saw.pop(); }
                saw.push(c.state.clone());
                kinds[which] += 1;
            }
            assert!(c.switches().keys().all(|k| c.track().piece(k.0).is_some()));
            afresh(&c);
        }
        assert!(kinds.iter().all(|n| *n > 5), "{kinds:?}");
        let same = |a: &State, b: &State| a.track.pieces == b.track.pieces && a.trains == b.trains && a.cars == b.cars && a.things == b.things && a.land == b.land;
        for s in saw.iter().rev().skip(1) {
            assert!(c.undo());
            assert!(same(&c.state, s) && c.switches().keys().all(|k| c.track().piece(k.0).is_some()));
        }
        assert!(!c.undo() && c.track().pieces.is_empty() && c.things().is_empty());
        for s in saw.iter().skip(1) {
            assert!(c.redo());
            assert!(same(&c.state, s));
        }
        assert!(!c.redo());
        afresh(&c);
    }
    fn one_of(kind: Kind, on: On) -> Command {
        one(kind, on)
    }

    #[test]
    fn a_stroke_is_one_step() {
        let mut c = City::default();
        let id = c.apply(one(straight(0.0), MIDDLE)).unwrap()[0];
        for i in 1..=5 {
            c.apply_in(Command::Edit(vec![(id, straight(i as f64), Own::new())]), Some(1)).unwrap();
        }
        c.apply_in(Command::Edit(vec![(id, straight(9.0), Own::new())]), Some(2)).unwrap();
        c.undo();
        assert_eq!(c.track().pieces[0].kind, straight(5.0));
        c.undo();
        assert_eq!(c.track().pieces[0].kind, straight(0.0));
        c.redo();
        assert_eq!(c.track().pieces[0].kind, straight(5.0));
        // Something new ends what could be done again.
        c.apply(one(straight(0.0), On::End(End(id, 1)))).unwrap();
        assert!(!c.can_redo());
    }

    /// A station with a junction before it.
    fn station(c: &mut City) -> BTreeSet<u32> {
        let j = c.apply(one(Kind::Junction { fork: Fork::Left, length: Len::Units(1.0) }, MIDDLE)).unwrap()[0];
        let hall = Kind::Station { length: Len::Units(4.0), sides: Sides::Right, platform: 40.0 };
        let a = c.apply(one(hall, On::End(End(j, 1)))).unwrap()[0];
        let b = c.apply(one(Kind::Curve { left: false, rise: 0.0 }, On::End(End(j, 2)))).unwrap()[0];
        let l = c.apply(one(straight(0.0), On::End(End(b, 1)))).unwrap()[0];
        c.apply(Command::Switch(End(j, 0), 1)).unwrap();
        set(&[j, a, b, l])
    }

    #[test]
    fn a_station_is_copied_three_times_and_connected() {
        let mut c = City::default();
        let ids = station(&mut c);
        let (part, middle) = c.copy(&ids);
        let part = Arc::new(part);
        assert_eq!(part.pieces.len(), 4);
        for i in 1..=3 {
            let at = middle + DVec3::Y * 700.0 * i as f64;
            let new = c.apply(Command::Place(part.clone(), Put::Ground(at, 0.0))).unwrap();
            assert_eq!(new.len(), 4);
            // The same shape, a little further, and set the same way.
            for (old, new) in ids.iter().zip(&new) {
                let (a, b) = (c.solved().piece(*old).unwrap(), c.solved().piece(*new).unwrap());
                assert!((b.at - a.at).distance(DVec3::Y * 700.0 * i as f64) < 1e-6 && a.kind == b.kind);
            }
            assert_eq!(c.switches().len(), i + 1);
        }
        assert_eq!((c.track().pieces.len(), c.solved().open.len()), (16, 12));
        // All of them together.
        for _ in 0..5 {
            c.apply(Command::Lay(c.close(None).unwrap())).unwrap();
        }
        assert_eq!(c.solved().open.len(), 2);
        assert!(c.connected(&ids).len() > 4);
        afresh(&c);
    }

    #[test]
    fn a_part_snaps_to_an_end_and_hangs_on_it() {
        let mut c = City::default();
        let a = c.apply(one(straight(0.0), On::Ground(DVec3::ZERO, 30.0))).unwrap()[0];
        let b = c.apply(one(straight(0.0), On::Ground(DVec3::new(0.0, 2000.0, 0.0), 0.0))).unwrap()[0];
        let d = c.apply(one(Kind::Curve { left: true, rise: 0.0 }, On::End(End(b, 1)))).unwrap()[0];
        let ids = set(&[b, d]);
        let (part, _) = c.copy(&ids);
        let clip = Clip::new(part, c.track());
        // The far end of the curve comes to the end of the first piece.
        let to = c.solved().port(End(a, 1)).unwrap();
        let mine = clip.solved.port(End(d, 1)).unwrap();
        let yaw = to.yaw + 180.0 - mine.yaw + 20.0;
        let at = to.pos - track::turn(mine.pos, yaw) + DVec3::X * 40.0;
        let put = c.snap(&clip, at, yaw, &ids, 100.0).unwrap();
        assert_eq!(put, Put::Join { mine: End(d, 1), to: End(a, 1) });
        assert!(c.snap(&clip, at + DVec3::X * 100.0, yaw, &ids, 100.0).is_none());
        c.apply(Command::Move(ids, put)).unwrap();
        assert_eq!((c.track().pieces.len(), c.solved().open.len()), (3, 2));
        assert_eq!(c.track().piece(d).unwrap().on, Some(Attach { to: End(a, 1), mine: 1 }));
        afresh(&c);
        // So it comes along when that piece gets longer.
        let before = c.solved().piece(b).unwrap().at;
        c.apply(Command::Edit(vec![(a, Kind::Straight { length: Len::Units(5.0), rise: 0.0 }, Own::new())])).unwrap();
        assert!((c.solved().piece(b).unwrap().at.distance(before) - 160.0).abs() < 1.0);
        assert_eq!(c.solved().open.len(), 2);
    }

    #[test]
    fn a_closing_piece_keeps_its_shape_without_its_ends() {
        let mut c = City::default();
        let a = c.apply(one(straight(0.0), MIDDLE)).unwrap()[0];
        let b = c.apply(one(straight(0.0), On::Ground(DVec3::new(1400.0, 323.0, 0.0), 17.0))).unwrap()[0];
        let l = c.apply(Command::Lay(c.join(End(a, 1), End(b, 0)).unwrap())).unwrap()[0];
        let shape = |c: &City| c.solved().piece(l).unwrap().routes[0].clone();
        let before = shape(&c);
        c.apply(Command::Remove(set(&[b]))).unwrap();
        let after = shape(&c);
        assert!(matches!(c.track().piece(l).unwrap().kind, Kind::Path { .. }));
        for i in 0..=20 {
            let (p, q) = (before.spot(before.length() * i as f64 / 20.0).p, after.spot(after.length() * i as f64 / 20.0).p);
            assert!(p.distance(q) < 3.0, "{p} {q}");
        }
    }

    fn road(n: u32) -> Own {
        Own::from_iter([("cars".to_string(), n.into())])
    }

    fn thing(what: What) -> Thing {
        Thing { id: 0, what, at: DVec3::ZERO, yaw: 0.0 }
    }
    fn only(what: What) -> Arc<Blueprint> {
        Arc::new(Blueprint { things: vec![thing(what)], ..Default::default() })
    }

    /// What this stage is for: a changed house, kept and placed along a street.
    #[test]
    fn a_street_of_changed_houses() {
        let mut c = City::default();
        let row = |k| Laid::new(k, road(1), On::Last);
        let first = Laid { on: On::Ground(DVec3::new(-600.0, 0.0, 0.0), 0.0), ..row(straight(0.0)) };
        c.apply(Command::Lay(vec![first, row(straight(0.0))])).unwrap();
        let cottage = Arc::new(crate::build::ready()[0][0].clone());
        let id = c.apply(Command::Place(only(What::House(cottage.clone())), Put::Ground(DVec3::new(0.0, 2000.0, 0.0), 30.0))).unwrap()[0];
        let mut new = (*cottage).clone();
        new.name = "Mine".into();
        new.put(crate::build::Part { piece: crate::build::Piece::Gate, at: [0, -1, 0], turn: 0, color: 6, trim: 1 });
        c.apply(Command::Rework(set(&[id]), Arc::new(new))).unwrap();
        // Kept, and read again as a file.
        let part = Blueprint::load(&c.copy(&set(&[id])).0.save()).unwrap();
        let clip = Clip::new(part.clone(), c.track());
        let part = Arc::new(part);
        let deep = clip.part.things[0].around();
        for i in 0..5 {
            // Not very exact, as with a mouse, on both sides.
            let at = DVec3::new(-450.0 + i as f64 * 105.0, if i == 4 { -160.0 } else { 130.0 + 15.0 * i as f64 }, 0.0);
            let (at, yaw) = c.beside(&clip, at, &set(&[])).unwrap();
            // It was copied while it stood askew.
            assert!(between(yaw + 30.0, if i == 4 { 180.0 } else { 0.0 }).abs() < 0.01, "{yaw}");
            c.apply(Command::Place(part.clone(), Put::Ground(at, yaw))).unwrap();
        }
        assert_eq!(c.things().len(), 6);
        let row: Vec<&Thing> = c.things().values().skip(1).take(4).collect();
        for w in row.windows(2) {
            // Wall to wall, and in a line.
            assert!(((w[1].at.x - w[0].at.x) * SCALE - (deep[1].x - deep[0].x)).abs() < 0.01, "{} {}", w[0].at, w[1].at);
            assert!((w[1].at.y - w[0].at.y).abs() < 0.01);
        }
        assert!(c.advice().is_empty(), "{:?}", c.advice());
        // On the road, that is said.
        let bad = c.apply(Command::Place(part, Put::Ground(DVec3::ZERO, 0.0))).unwrap()[0];
        let notes = c.advice();
        assert!(notes.len() == 1 && notes[0].piece == Some(bad) && notes[0].text.contains("stands on"), "{notes:?}");
        // Lamps go onto the pavement, and trees wherever they are put.
        let near = DVec3::new(100.0, 90.0, 0.0);
        let lamp = Clip::new((*only(What::Prop(crate::Prop::Lamp))).clone(), c.track());
        let (at, _) = c.beside(&lamp, near, &set(&[])).unwrap();
        assert!((36.0..54.0).contains(&at.y));
        assert!(c.beside(&Clip::new((*only(What::Prop(crate::Prop::Oak))).clone(), c.track()), near, &set(&[])).is_none());
        // Things go along with the land, and not over the edge.
        let t = c.things()[&id].clone();
        let w = to_world(t.at);
        c.apply(Command::Dab(Dab { at: glam::Vec2::new(w.x, w.z), radius: 30.0, way: Way::Raise(8.0) })).unwrap();
        assert!(c.foot(&t) > 7.5);
        let edge = Put::Ground(DVec3::X * millimetres(499.0), 0.0);
        assert!(c.apply(Command::Move(set(&[id]), edge)).unwrap_err().contains("edge"));
        assert!(c.apply(Command::Rework(set(&[id]), Arc::new(Design::default()))).is_err());
    }

    #[test]
    fn lamps_stand_on_pavements_and_bridges() {
        let mut c = City::default();
        let bridge = Kind::Bridge { length: Len::Units(8.0), height: 70.0 };
        let id = c.apply(Command::Lay(vec![Laid::new(bridge, road(1), On::Ground(DVec3::ZERO, 0.0))])).unwrap()[0];
        let (long, top) = { let s = c.solved().piece(id).unwrap(); (s.routes[0].length(), s.routes[0].spot(s.routes[0].length() / 2.0).p) };
        let mut put = |p: crate::Prop, at: DVec3| {
            let part = only(What::Prop(p));
            let (at, yaw) = c.beside(&Clip::new((*part).clone(), c.track()), at, &set(&[])).unwrap_or((at, 0.0));
            let id = c.apply(Command::Place(part, Put::Ground(at, yaw))).unwrap()[0];
            let t = c.things()[&id].clone();
            (c.foot(&t) as f64, t)
        };
        // On the pavement at its beginning, on its middle, and beside it.
        let high = 5.4 * SCALE;
        let near = put(crate::Prop::Bench, DVec3::new(long * 0.01, 50.0, 0.0));
        assert!((near.0 - high).abs() < 0.15, "{}", near.0);
        assert!(top.z > 60.0);
        for p in [crate::Prop::Lamp, crate::Prop::Shelter] {
            let on = put(p, top.with_z(0.0) + DVec3::Y * 48.0);
            assert!((on.0 - high - top.z * SCALE).abs() < 0.05, "{}", on.0);
            // Nothing of it reaches over the edge or the lanes.
            let ys = on.1.corners().map(|q| q.y);
            assert!(ys.iter().all(|y| (36.0..54.0).contains(y)), "{ys:?}");
        }
        assert!(put(crate::Prop::Oak, top.with_z(0.0) + DVec3::Y * 40.0).0.abs() < 0.01);
        assert!(put(crate::Prop::Lamp, DVec3::Y * 600.0).0.abs() < 0.01);
        // Without the bridge, they are on the land.
        c.apply(Command::Remove(set(&[id]))).unwrap();
        assert!(c.things().values().all(|t| c.foot(t).abs() < 0.01));
        c.undo();
        assert_eq!(c.things().values().filter(|t| c.foot(t) > 5.0).count(), 2);
    }

    /// What the first steps in the game ask for, and what a player may do instead.
    #[test]
    fn a_first_roller_coaster_goes_around() {
        let own = |more: &[(&str, serde_json::Value)]| more.iter().map(|(k, v)| (k.to_string(), v.clone())).chain([("coaster".to_string(), "tube".into())]).collect::<Own>();
        let line = |n: f64, rise: f64, more: &[(&str, serde_json::Value)]| Laid::new(Kind::Straight { length: Len::Units(n), rise }, own(more), On::Last);
        let curve = |left: bool, angle: f64| Laid::new(Kind::Curve { left, rise: 0.0 }, own(&[("radius", 200.0.into()), ("angle", angle.into())]), On::Last);
        for (left, back) in [(true, 0.0), (false, 0.0), (false, 7.0), (true, 12.0)] {
            let mut c = City::default();
            let station = Laid::new(Kind::Station { length: Len::Units(3.0), sides: track::Sides::Left, platform: 40.0 }, own(&[]), On::Ground(DVec3::ZERO, 30.0));
            let mut all = vec![station, line(5.0, 300.0, &[("drive", "lift".into())]), line(4.0, -300.0, &[]), Laid::new(Kind::Loop { radius: 70.0, shift: 50.0 }, own(&[]), On::Last), curve(left, 90.0), curve(left, 90.0)];
            all.extend((back > 0.0).then(|| line(back, 0.0, &[])));
            let ids = c.apply(Command::Lay(all)).unwrap();
            c.apply(Command::Lay(c.close(None).unwrap())).unwrap();
            assert_eq!(c.solved().open.len(), 0, "{left} {back}");
            assert_eq!(c.advice(), vec![], "{left} {back}");
            let rails = sim::Rails::new(c.solved(), c.switches());
            let v = track::Vehicle::fitting(&c.solved().pieces[0].fields);
            let mut t = sim::Train::coaster(&rails, ids[0], vec![sim::Car { long: v.length, base: v.base }; 4]).unwrap();
            for _ in 0..60 * 150 {
                t.step(&rails, 1.0 / 60.0);
                assert_eq!(t.coast.as_ref().unwrap().lost, None, "{left} {back}");
            }
            assert!(t.coast.as_ref().unwrap().rounds >= 2);
        }
    }

    #[test]
    fn roads_and_rails_only_cross() {
        let mut c = City::default();
        let rail = c.apply(one(straight(0.0), MIDDLE)).unwrap()[0];
        let new = |kind, on| Laid::new(kind, road(1), on);
        // Neither attached, nor by coming near.
        let l = new(straight(0.0), On::End(End(rail, 1)));
        assert!(c.preview(std::slice::from_ref(&l), &BTreeSet::new()).1.unwrap_err().contains("do not go on in each other"));
        assert!(c.apply(Command::Lay(vec![l])).is_err());
        let near = c.apply(Command::Lay(vec![new(straight(0.0), On::Ground(DVec3::X * 640.0, 0.0))])).unwrap()[0];
        assert_eq!((c.solved().joints.len(), c.solved().open.len()), (0, 4));
        assert!(c.close(None).is_err() && c.apply(Command::Train(1, Some(Stock { piece: near, cars: 1, speed: 100.0, made: vec![] }))).is_err());
        let clip = Clip::new(c.copy(&set(&[near])).0, c.track());
        assert!(c.snap(&clip, DVec3::X * 960.0, 0.0, &set(&[near]), 200.0).is_none());
        // A street all around closes like track does, and nothing is wrong with it.
        c.apply(Command::Remove(set(&[near]))).unwrap();
        let curve = || Kind::Curve { left: true, rise: 0.0 };
        let mut kinds = vec![new(Kind::Meet { length: Len::Units(1.0), arms: 3 }, On::Ground(DVec3::new(240.0, 500.0, 0.0), 0.0))];
        kinds.extend([curve(), straight(0.0), curve(), Kind::Straight { length: Len::Units(1.0), rise: 0.0 }, curve(), straight(0.0)].map(|k| new(k, On::Last)));
        c.apply(Command::Lay(kinds)).unwrap();
        let fill = c.close(None).unwrap();
        assert!(matches!(fill[..], [Laid { kind: Kind::Curve { .. }, .. }]), "{fill:?}");
        c.apply(Command::Lay(fill)).unwrap();
        assert_eq!(c.solved().open.len(), 3);
        assert!(c.advice().is_empty(), "{:?}", c.advice());
        // Over the rails, there is a level crossing.
        c.apply(Command::Lay(vec![new(straight(0.0), On::Ground(DVec3::new(320.0, -460.0, 0.0), 90.0))])).unwrap();
        let s = c.survey()();
        assert!(s.levels.len() == 1 && s.caps.len() == 3 && s.notes.is_empty(), "{:?}", s.notes);
    }

    #[test]
    fn previews_tell_the_truth() {
        let mut c = City::default();
        let two = |kind| Laid::new(kind, Own::from_iter([("lanes".to_string(), 2.into())]), MIDDLE);
        let a = c.apply(Command::Lay(vec![two(straight(40.0))])).unwrap()[0];
        for e in c.solved().open.clone() {
            for mine in 0..2 {
                let l = Laid { on: On::End(e), mine, ..two(Kind::Curve { left: true, rise: 0.0 }) };
                let (seen, fine) = c.preview(std::slice::from_ref(&l), &BTreeSet::new());
                fine.unwrap();
                let id = c.apply(Command::Lay(vec![l])).unwrap()[0];
                let real = c.solved().piece(id).unwrap();
                for (p, q) in seen[0].ports.iter().zip(&real.ports) {
                    assert!(p.pos.distance(q.pos) < 0.01, "{e:?} {mine}: {} {}", p.pos, q.pos);
                }
                // Both tracks go on.
                assert_eq!(c.solved().joints.len(), 2);
                c.undo();
            }
        }
        assert_eq!(c.solved().pieces[0].id, a);
    }
}
