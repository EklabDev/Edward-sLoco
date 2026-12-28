//! The train: how it looks, where it is, and its seats.

use crate::camera::View;
use crate::rails::Paint;
use crate::toy::{Toy, direction};
use crate::{Ask, Step, Town, sky};
use bevy::math::DVec3;
use bevy::prelude::*;
use sim::{Car, Lost, Pose, Rails, Space, Train};
use std::collections::HashSet;
use track::{End, Kind, Shed, Solid, Sort, Vehicle, size};
use world::city::{Look, Wagon};
use world::{Berth, Command, Stock};

pub const MOST: usize = 8;

pub fn plugin(app: &mut App) {
    app.init_resource::<Yard>().add_systems(Startup, steamer).add_systems(Update, (ask.in_set(Step::Change), (pick, run, steam).chain().in_set(Step::Move)));
}

/// A train, and what is seen of it.
pub struct Run {
    /// Its number in the city, and what the city says about it.
    pub id: u32,
    stock: Stock,
    pub sort: Sort,
    /// None while there is no room for it.
    pub train: Option<Train>,
    /// Where its vehicles are now, what they are like, and how high over the
    /// middle of the track their wheels stand.
    pub poses: Vec<Pose>,
    pub vehicle: Vehicle,
    up: f64,
    shown: Vec<Entity>,
    /// Why it could not go on, as the player was told.
    pub told: Option<Lost>,
}

/// The rails as trains see them, and the trains on them.
#[derive(Resource, Default)]
pub struct Yard {
    rails: Rails,
    space: Space,
    revision: u64,
    thrown: u64,
    turn: u64,
    pub runs: Vec<Run>,
    /// The one that the player drives or rides in, by its number.
    pub now: u32,
    /// The train on the drawing board of the factories.
    pub draft: Draft,
}

pub struct Draft {
    pub made: Vec<Wagon>,
    /// The vehicle that is being changed.
    pub at: usize,
    /// The train that it is about, if it is not a new one.
    pub of: Option<u32>,
}

impl Default for Draft {
    fn default() -> Self {
        Self { made: (0..3).map(Wagon::usual).collect(), at: 0, of: None }
    }
}

/// Whether trains are built in this piece.
pub fn factory(p: &Solid) -> bool {
    matches!(p.kind, Kind::Station { .. }) && p.fields.shed == Shed::Factory && !p.fields.is_coaster()
}

impl Yard {
    /// The train that the player drives or rides in.
    pub fn run(&self) -> Option<&Run> {
        self.runs.iter().find(|r| r.id == self.now && r.train.is_some()).or_else(|| self.runs.iter().find(|r| r.train.is_some()))
    }
    pub fn train(&self) -> Option<&Train> {
        self.run()?.train.as_ref()
    }
    pub fn cars(&self) -> usize {
        self.train().map_or(0, |t| t.cars().len())
    }
    /// The trains that are on the track.
    pub fn trains(&self) -> impl Iterator<Item = (&Run, &Train)> {
        self.runs.iter().filter_map(|r| Some((r, r.train.as_ref()?)))
    }
    /// The next one after the one of now.
    pub fn next(&self) -> Option<u32> {
        let ids: Vec<u32> = self.trains().map(|t| t.0.id).collect();
        let at = ids.iter().position(|i| Some(*i) == self.run().map(|r| r.id))?;
        Some(ids[(at + 1) % ids.len()])
    }

    /// The network that the player works on, by one of its pieces: of what is
    /// chosen, where the next piece goes, or what was laid last.
    pub fn site(town: &Town, lay: &crate::lay::Lay) -> Option<u32> {
        let solved = town.city.solved();
        let runs = |id: &u32| solved.piece(*id).is_some_and(|p| !p.fields.is_road());
        let last = || solved.pieces.iter().filter(|p| !p.fields.is_road()).map(|p| p.id).max();
        lay.chosen.iter().copied().find(runs).or(lay.end.map(|e| e.0).filter(runs)).or_else(last)
    }
    /// The train on the network of this piece.
    pub fn on(&self, town: &Town, piece: u32) -> Option<u32> {
        let nets = town.city.networks();
        let net = nets.get(&piece)?;
        let here = || self.trains().filter(|(_, t)| nets.get(&t.piece()) == Some(net)).map(|t| t.0.id);
        here().find(|id| *id == self.now).or_else(|| here().next())
    }
    /// The train on this very piece.
    pub fn at(&self, piece: u32) -> Option<u32> {
        self.trains().find(|t| t.1.pieces().contains(&piece)).map(|t| t.0.id)
    }

    /// Whether a train stands on a point.
    pub fn is_held(&self, at: End) -> bool {
        self.space.is_held(at)
    }
    /// The lines of the ways from a point.
    pub fn bars(&self, at: End) -> Vec<Vec<track::Spot>> {
        self.rails.bars(at)
    }

    /// What a train does now, in a few words.
    pub fn status(&self, town: &Town, id: u32) -> String {
        let city = &town.city;
        if city.berths.get(&id).is_some_and(|b| b.inside) {
            return "In the factory".into();
        }
        let Some(t) = self.runs.iter().find(|r| r.id == id).and_then(|r| r.train.as_ref()) else { return "Waits for a track with room".into() };
        let left = t.coast.as_ref().map_or(t.boards().then_some(t.left()), |c| c.left());
        match (t.goal(), left) {
            (Some(Shed::Factory), _) => "On its way to the factory".into(),
            (Some(_), _) => "On its way to the storage".into(),
            (_, Some(s)) if t.running => format!("In the station, leaves in {:.0} s", s.ceil()),
            _ if !t.running && self.stored(town, id) => "In the storage".into(),
            _ if !t.running => "Stopped".into(),
            _ if t.speed() < 1.0 => "Waits".into(),
            _ => "On its way".into(),
        }
    }
    /// Whether it rests in a storage.
    pub fn stored(&self, town: &Town, id: u32) -> bool {
        let shed = |p: &u32| town.city.solved().piece(*p).is_some_and(|p| matches!(p.kind, Kind::Station { .. }) && p.fields.shed == Shed::Storage);
        self.trains().find(|t| t.0.id == id).is_some_and(|(_, t)| !t.running && t.pieces().iter().any(shed))
    }
    /// Whether a train can wait for people now, or rests, and so can be sent on.
    pub fn stands(&self, town: &Town, id: u32) -> bool {
        self.trains().find(|t| t.0.id == id).is_some_and(|(_, t)| t.boards() && t.running || t.coast.as_ref().is_some_and(|c| c.left().is_some())) || self.stored(town, id)
    }
    /// Whether there is a factory or a storage on the network of a train.
    pub fn has(&self, town: &Town, id: u32, shed: Shed) -> bool {
        let nets = town.city.networks();
        let Some(net) = self.trains().find(|t| t.0.id == id).and_then(|t| nets.get(&t.1.piece())) else { return false };
        town.city.solved().pieces.iter().any(|p| matches!(p.kind, Kind::Station { .. }) && p.fields.shed == shed && nets.get(&p.id) == Some(net))
    }
    /// The trains inside of a factory. Those whose factory is gone are in all.
    pub fn inside(&self, town: &Town, piece: u32) -> Vec<u32> {
        let there = |p: u32| town.city.solved().piece(p).is_some_and(factory);
        town.city.berths.iter().filter(|(id, b)| b.inside && (b.piece == piece || !there(b.piece)) && town.city.trains().contains_key(id)).map(|b| *b.0).collect()
    }
}

/// Which seat somebody looks out of, in millimetres from the vehicle's place.
pub fn seats(run: &Run, car: usize) -> Vec<DVec3> {
    let r = run.up;
    if run.sort == Sort::Coaster {
        let l = run.vehicle.length;
        // In the first car, nobody is in front.
        return [(0.2, 5.2), (0.2, -5.2), (-0.26, 5.2), (-0.26, -5.2)].map(|(x, y)| DVec3::new(x * l, y, r + 18.5)).into();
    }
    let look = run.stock.wagon(car).look;
    if look.pulls() {
        return vec![if look == Look::Steam { DVec3::new(-19.0, 6.5, r + 25.5) } else { DVec3::new(run.vehicle.length * 0.36, 5.0, r + 27.0) }];
    }
    // On top of the freight.
    if look != Look::Coach {
        return vec![DVec3::new(0.0, 0.0, r + if look == Look::Open { 24.0 } else { run.vehicle.height + 11.0 })];
    }
    [(16.0, 6.5), (16.0, -6.5), (-12.0, 6.5), (-12.0, -6.5)].map(|(x, y)| DVec3::new(x, y, r + 22.5)).into()
}

pub fn place(p: &Pose) -> Transform {
    let (x, y) = (direction(p.ahead), direction(p.up));
    Transform { translation: world::to_world(p.at), rotation: Quat::from_mat3(&Mat3::from_cols(x, y, x.cross(y))), ..default() }
}

fn ask(mut asked: ParamSet<(MessageReader<Ask>, MessageWriter<Ask>)>, mut yard: ResMut<Yard>, mut town: ResMut<Town>, lay: Res<crate::lay::Lay>, time: Res<Time<Real>>) {
    let mut more = vec![];
    for a in asked.p0().read().cloned().collect::<Vec<_>>() {
        let id = yard.run().map(|r| r.id);
        match a {
            Ask::Train(0) => {
                if let Some(id) = id {
                    _ = town.city.apply(Command::Train(id, None));
                }
            }
            Ask::Train(n) => {
                let Some(r) = yard.run() else { continue };
                let under = r.train.as_ref().map(|t| t.piece());
                // Where it is, or wherever there is room on its track.
                match yard.room(&town, r.sort, under.into_iter().chain([r.stock.piece]).collect(), Some(r.id), n.min(MOST)) {
                    Ok(piece) => _ = town.city.apply(Command::Train(r.id, Some(Stock { piece, cars: n.min(MOST), ..r.stock.clone() }))),
                    Err(e) => town.say(&time, e, true),
                }
            }
            Ask::NewTrain => {
                catch_up(&mut yard, &town);
                let Some(piece) = Yard::site(&town, &lay) else {
                    town.say(&time, "Lay some track first.", true);
                    continue;
                };
                let sort = town.city.solved().sort(piece);
                if sort != Sort::Coaster {
                    // Out of the factory that is chosen, or one on this track, or
                    // any other that has no train yet.
                    let nets = town.city.networks();
                    let mut all: Vec<u32> = town.city.solved().pieces.iter().filter(|p| factory(p)).map(|p| p.id).collect();
                    all.retain(|p| nets.get(p) == nets.get(&piece) || yard.on(&town, *p).is_none());
                    all.sort_by_key(|p| (!lay.chosen.contains(p), nets.get(p) != nets.get(&piece)));
                    match all.first() {
                        // One that is ready goes first.
                        Some(p) => match yard.inside(&town, *p).first() {
                            Some(id) => yard.dispatch(&mut town, &time, *id, Some(*p)),
                            None => yard.build(&mut town, &time, *p, true),
                        },
                        // A ring that was drawn by hand, for example, has no place
                        // for a factory. Its trains start on the track.
                        None if !yard.place(&town, piece) => match yard.room(&town, sort, vec![piece], None, yard.draft.made.len()) {
                            Ok(p) => {
                                yard.build(&mut town, &time, p, true);
                                town.say(&time, "This track has no straight and level place for a factory, so the train starts right on the track.", false);
                            }
                            Err(e) => town.say(&time, e, true),
                        },
                        None => {
                            town.say(&time, "Trains come out of a train factory. Click the track where it should stand.", false);
                            more.push(Ask::Factory);
                        }
                    }
                    continue;
                }
                let cars = 4;
                // A roller coaster begins in its station.
                let stations = town.city.solved().pieces.iter().filter(|p| sort == Sort::Coaster && matches!(p.kind, Kind::Station { .. })).map(|p| p.id);
                let chosen = lay.chosen.contains(&piece).then_some(piece);
                match yard.room(&town, sort, stations.chain(chosen).chain([piece]).collect(), None, cars) {
                    Ok(piece) => {
                        let id = town.city.next_train();
                        if town.city.apply(Command::Train(id, Some(Stock { piece, cars, speed: 140.0, made: vec![] }))).is_ok() {
                            yard.now = id;
                        }
                    }
                    Err(e) => town.say(&time, e, true),
                }
            }
            Ask::Make(piece, go) => {
                catch_up(&mut yard, &town);
                yard.build(&mut town, &time, piece, go);
            }
            Ask::Change(id) => {
                let made = yard.draft.made.clone();
                if let Some(s) = town.city.trains().get(&id).cloned().filter(|_| town.city.berths.get(&id).is_some_and(|b| b.inside)) {
                    _ = town.city.apply(Command::Train(id, Some(Stock { cars: made.len(), made, ..s })));
                    town.say(&time, format!("Train {id} is as you made it now."), false);
                }
                yard.draft.of = None;
            }
            Ask::Scrap(id) if town.city.berths.get(&id).is_some_and(|b| b.inside) => {
                _ = town.city.apply(Command::Train(id, None));
                town.city.berths.remove(&id);
                yard.draft.of = yard.draft.of.filter(|o| *o != id);
            }
            Ask::Lift(id) if !yard.has(&town, id, Shed::Factory) => _ = town.city.apply(Command::Train(id, None)),
            Ask::Pick(id) => yard.now = id,
            Ask::Depart(id) => {
                if town.city.berths.get(&id).is_some_and(|b| b.inside) {
                    catch_up(&mut yard, &town);
                    yard.dispatch(&mut town, &time, id, None);
                } else if let Some(t) = yard.driven(id) {
                    t.leave();
                }
            }
            Ask::Send(id, goal) => {
                if goal.is_some_and(|g| !yard.has(&town, id, g)) {
                    town.say(&time, if goal == Some(Shed::Factory) { "There is no train factory on this track. Put one into it first." } else { "There is no train storage on this track. Put one into it first." }, true);
                } else if let Some(t) = yard.driven(id) {
                    t.send(goal);
                }
            }
            Ask::NextTrain => yard.now = yard.next().unwrap_or(yard.now),
            Ask::Speed(v) => {
                if let Some(t) = id.and_then(|id| town.city.trains().get(&id).cloned()) {
                    // One slider, one step to undo.
                    _ = town.city.apply_in(Command::Train(id.unwrap(), Some(Stock { speed: v, ..t })), Some(u64::MAX));
                }
            }
            Ask::Go => {
                if let Some(t) = id.and_then(|id| yard.driven(id)) {
                    if t.running { t.running = false } else { t.leave() }
                }
            }
            _ => {}
        }
    }
    more.into_iter().for_each(|a| _ = asked.p1().write(a));
}

/// The train on the track that is chosen is the one to drive.
fn pick(mut yard: ResMut<Yard>, town: Res<Town>, lay: Res<crate::lay::Lay>, mut last: Local<Option<u32>>) {
    let first = lay.chosen.iter().next().copied();
    if first != *last {
        *last = first;
        if let Some(id) = first.and_then(|p| yard.at(p).or_else(|| yard.on(&town, p))) {
            yard.now = id;
        }
    }
}

impl Yard {
    /// Whether a factory fits somewhere on the network of this piece.
    fn place(&self, town: &Town, piece: u32) -> bool {
        let (city, nets) = (&town.city, town.city.networks());
        let here = |id: u32| nets.get(&id) == nets.get(&piece);
        let kind = Kind::Station { length: track::Len::Units(2.0), sides: track::Sides::Both, platform: 15.0 };
        let straight = |p: &&std::sync::Arc<Solid>| here(p.id) && matches!(p.kind, Kind::Straight { rise: 0.0, .. });
        city.solved().open.iter().any(|e| here(e.0)) || city.solved().pieces.iter().filter(straight).any(|p| city.into_track(&kind, &default(), p.id, p.routes.first().map_or(0.0, |r| r.length() / 2.0), 0, None).is_some())
    }

    fn driven(&mut self, id: u32) -> Option<&mut Train> {
        self.runs.iter_mut().find(|r| r.id == id)?.train.as_mut()
    }

    /// The train of the drawing board, built in this factory.
    fn build(&mut self, town: &mut Town, time: &Time<Real>, piece: u32, go: bool) {
        let made = self.draft.made.clone();
        if let Err(e) = self.make(town, piece, made.len()) {
            return town.say(time, e, true);
        }
        let id = town.city.next_train().max(town.city.berths.keys().next_back().map_or(1, |k| k + 1));
        if let Err(e) = town.city.apply(Command::Train(id, Some(Stock { piece, cars: made.len(), speed: 140.0, made }))) {
            return town.say(time, e, true);
        }
        self.draft.of = None;
        // Without a factory, it can only stand on the track.
        let inside = town.city.solved().piece(piece).is_some_and(factory);
        town.city.berths.insert(id, Berth { piece, inside });
        if go && inside {
            self.dispatch(town, time, id, Some(piece));
        } else {
            self.now = id;
            town.say(time, format!("Train {id} is ready."), false);
        }
    }

    /// Out of the factory and onto the track.
    fn dispatch(&mut self, town: &mut Town, time: &Time<Real>, id: u32, from: Option<u32>) {
        let Some(stock) = town.city.trains().get(&id).cloned() else { return };
        let is = |p: &u32| town.city.solved().piece(*p).is_some_and(factory);
        let Some(piece) = from.or(town.city.berths.get(&id).map(|b| b.piece)).filter(is).or_else(|| town.city.solved().pieces.iter().find(|p| factory(p)).map(|p| p.id)) else {
            return town.say(time, "Its factory is gone. Put a new one into the track.", true);
        };
        self.space.look(self.runs.iter().filter_map(|r| Some((r.id, r.train.as_ref()?))));
        match self.make(town, piece, stock.cars) {
            Ok(t) if !self.space.is_free(&self.rails, &t, id) => return town.say(time, format!("Train {id} waits in the factory, because another train is in front of it. Send it out again in a moment."), true),
            Ok(_) => {}
            Err(e) => return town.say(time, e, true),
        }
        town.city.berths.insert(id, Berth { piece, inside: false });
        // It is put onto the track with the others.
        (self.now, self.revision) = (id, u64::MAX);
        if let Some(r) = self.runs.iter_mut().find(|r| r.id == id) {
            r.poses.clear();
        }
        town.say(time, format!("Train {id} leaves the factory."), false);
    }

    fn make(&self, town: &Town, piece: u32, cars: usize) -> Result<Train, String> {
        let f = &town.city.solved().piece(piece).ok_or("That track is gone.")?.fields;
        let v = town.city.track().vehicle_on(f);
        let cars = vec![Car { long: v.length, base: v.base }; cars];
        if f.is_coaster() { Train::coaster(&self.rails, piece, cars) } else { Train::new(&self.rails, piece, cars) }
    }

    /// A piece for a train to stand on: the first of these, or another one where
    /// no train is in its way. The network of the first one counts most.
    fn room(&self, town: &Town, sort: Sort, first: Vec<u32>, but: Option<u32>, cars: usize) -> Result<u32, String> {
        let nets = town.city.networks();
        // One roller coaster runs on each track.
        let taken: HashSet<usize> = self.trains().filter(|t| Some(t.0.id) != but && sort == Sort::Coaster).filter_map(|t| nets.get(&t.1.piece()).copied()).collect();
        let mut space = Space::default();
        space.look(self.trains().map(|(r, t)| (r.id, t)));
        let solved = town.city.solved();
        let home = first.last().and_then(|p| nets.get(p)).copied();
        let all = || first.iter().copied().chain(solved.pieces.iter().map(|p| p.id)).filter(|id| solved.piece(*id).is_some_and(|p| p.fields.sort() == sort) && nets.get(id).is_some_and(|n| !taken.contains(n)));
        let mut why = None;
        for id in all().filter(|id| nets.get(id).copied() == home).chain(all().filter(|id| nets.get(id).copied() != home)) {
            match self.make(town, id, cars) {
                Ok(t) if space.is_free(&self.rails, &t, but.unwrap_or(0)) => return Ok(id),
                Ok(_) => {}
                Err(e) => why = why.or(Some(e)),
            }
        }
        Err(why.unwrap_or("There is no room for another train on this track.".into()))
    }

    /// The next point ahead of the train.
    pub fn ahead(&self) -> Option<End> {
        self.train()?.junction(&self.rails)
    }

    /// In how many seconds a train can be at one of these places.
    pub fn arrives(&self, places: &[(u32, usize, f64)]) -> f64 {
        self.trains().flat_map(|t| t.1.arrives(&self.rails, places)).fold(f64::INFINITY, f64::min)
    }

    /// How heavy somebody in the train feels.
    pub fn weight(&self) -> f64 {
        self.train().map_or(1.0, |t| t.weight(&self.rails))
    }
}

/// Learns about changes of the track. Trains that have to move are taken off it.
fn catch_up(yard: &mut Yard, town: &Town) -> bool {
    if yard.revision == town.city.laid() {
        if yard.thrown != town.city.thrown() {
            // The way ahead is another one now, on the same track.
            yard.thrown = town.city.thrown();
            yard.rails.throw(town.city.switches());
            let Yard { rails, runs, .. } = yard;
            runs.iter_mut().filter_map(|r| r.train.as_mut()).for_each(|t| _ = t.stay(rails));
        }
        return false;
    }
    if yard.turn != town.city.turn() {
        // Another city. Trains with the same number are others there.
        (yard.turn, yard.now) = (town.city.turn(), 0);
        for r in &mut yard.runs {
            (r.train, r.stock.piece) = (None, u32::MAX);
            r.poses.clear();
        }
    }
    yard.thrown = town.city.thrown();
    yard.revision = town.city.laid();
    yard.rails = Rails::new(town.city.solved(), town.city.switches());
    let Yard { rails, runs, .. } = yard;
    for r in runs.iter_mut() {
        if r.train.as_mut().is_some_and(|t| t.stay(rails).is_err()) {
            r.train = None;
        }
    }
    true
}

/// Brings the trains of the city onto the track, and those off it that are gone.
fn settle(yard: &mut Yard, town: &mut Town, commands: &mut Commands, real: &Time<Real>) {
    let city = &town.city;
    let (solved, nets) = (city.solved(), city.networks());
    let mut gone = vec![];
    yard.runs.retain_mut(|r| {
        let stays = city.trains().contains_key(&r.id);
        if !stays {
            gone.append(&mut r.shown);
        }
        stays
    });
    for (id, s) in city.trains() {
        if !yard.runs.iter().any(|r| r.id == *id) {
            let sort = if solved.sort(s.piece) == Sort::Coaster { Sort::Coaster } else { Sort::Rails };
            yard.runs.push(Run { id: *id, stock: s.clone(), sort, train: None, poses: vec![], vehicle: city.track().vehicle, up: 0.0, shown: vec![], told: None });
        }
    }
    yard.runs.sort_by_key(|r| r.id);
    let mut news: Option<String> = None;
    // One roller coaster on each track. Those that are on their way already come
    // first.
    let mut taken: HashSet<usize> = HashSet::new();
    for r in &mut yard.runs {
        let s = city.trains()[&r.id].clone();
        if (s.piece, s.cars) != (r.stock.piece, r.stock.cars) {
            (r.train, r.poses) = (None, vec![]);
            // Another end of the city, perhaps with another sort of track.
            r.sort = match solved.sort(s.piece) { Sort::Road => r.sort, sort => sort };
        }
        if s.made != r.stock.made {
            gone.append(&mut r.shown);
        }
        r.stock = s;
        r.told = None;
        if let Some(t) = &r.train && r.sort == Sort::Coaster && !nets.get(&t.piece()).is_some_and(|n| taken.insert(*n)) {
            r.train = None;
            news = Some("Two roller coaster trains cannot be on the same track, so one of them waits until it has its own again.".into());
        }
    }
    let mut back = vec![];
    for i in 0..yard.runs.len() {
        let r = &yard.runs[i];
        let berth = city.berths.get(&r.id).copied();
        if r.train.is_some() || berth.is_some_and(|b| b.inside) {
            continue;
        }
        // Near where it was, or where the city says.
        let near = r.poses.first().map(|p| p.at);
        let mut ids: Vec<(f64, u32)> = solved.pieces.iter().filter(|p| p.fields.sort() == r.sort).map(|p| (near.map_or(0.0, |n| n.distance(p.at)), p.id)).collect();
        ids.sort_by(|a, b| a.0.total_cmp(&b.0));
        let first = berth.map(|b| b.piece).into_iter().chain([r.stock.piece]).filter(|p| near.is_none() && solved.sort(*p) == r.sort);
        yard.space.look(yard.runs.iter().filter_map(|r| Some((r.id, r.train.as_ref()?))));
        let mut train = None;
        for id in first.chain(ids.into_iter().map(|i| i.1)) {
            let Some(net) = nets.get(&id).filter(|n| r.sort != Sort::Coaster || !taken.contains(*n)) else { continue };
            if let Ok(t) = yard.make(town, id, r.stock.cars) && yard.space.is_free(&yard.rails, &t, r.id) {
                taken.insert(*net);
                train = Some(t);
                break;
            }
        }
        // It is never just gone: without any room, it goes into a factory.
        let home = solved.pieces.iter().find(|p| factory(p)).map(|p| p.id).filter(|_| train.is_none() && r.sort == Sort::Rails && near.is_some());
        news = news.or(match (&train, near, home) {
            (None, Some(_), Some(p)) => {
                back.push((r.id, p));
                Some(format!("The track under train {} is gone, so it is back in the factory.", r.id))
            }
            (None, Some(_), None) => Some("The track under the train is gone. It comes back when there is room.".into()),
            (Some(_), Some(_), _) => Some("The track under the train is gone, so the train moved.".into()),
            _ => None,
        });
        let r = &mut yard.runs[i];
        if train.is_none() {
            r.poses.clear();
        }
        r.train = train;
    }
    for r in &mut yard.runs {
        if let Some(t) = &mut r.train {
            t.cruise = r.stock.speed;
            let f = &solved.piece(t.piece()).map_or_else(|| city.track().fields.clone(), |p| p.fields.clone());
            (r.vehicle, r.up) = (city.track().vehicle_on(f), size::running(f));
        }
    }
    gone.into_iter().for_each(|e| commands.entity(e).despawn());
    for (id, piece) in back {
        town.city.berths.insert(id, Berth { piece, inside: true });
    }
    let here: HashSet<u32> = town.city.trains().keys().copied().collect();
    town.city.berths.retain(|id, _| here.contains(id));
    if let Some(n) = news {
        town.say(real, n, false);
    }
}

#[allow(clippy::too_many_arguments)]
pub fn run(mut commands: Commands, time: Res<Time>, real: Res<Time<Real>>, mut yard: ResMut<Yard>, mut town: ResMut<Town>, mut view: ResMut<View>, paint: Res<Paint>, streets: Res<crate::streets::Streets>, mut meshes: ResMut<Assets<Mesh>>, glow: Res<sky::Glow>, mut places: Query<&mut Transform>, mut ridden: Local<Option<u32>>) {
    if catch_up(&mut yard, &town) {
        settle(&mut yard, &mut town, &mut commands, &real);
    }
    let used = streets.used();
    let Yard { rails, runs, space, thrown, .. } = &mut *yard;
    // After a long pause, it does not try to catch up.
    let dt = time.delta_secs_f64().min(0.05);
    let mut all: Vec<(u32, &mut Train)> = runs.iter_mut().filter_map(|r| Some((r.id, r.train.as_mut()?))).collect();
    all.iter_mut().for_each(|t| t.1.hold(rails, &used));
    let mut switches = town.city.switches().clone();
    if dt > 0.0 && space.step(rails, &mut all, &mut switches, town.city.auto(), dt) {
        town.city.push(switches);
        *thrown = town.city.thrown();
    }
    for r in runs.iter_mut() {
        if let Some(t) = &mut r.train {
            r.poses = t.poses(rails);
            let berth = Berth { piece: t.piece(), inside: false };
            if town.city.berths.get(&r.id) != Some(&berth) {
                town.city.berths.insert(r.id, berth);
            }
            if t.stored.take().is_some() {
                town.say(&real, format!("Train {} is in the storage. It stays there until you send it out.", r.id), false);
            }
            if let Some(goal) = t.gave_up.take() {
                town.say(&real, format!("Train {} finds no way to a {}.", r.id, if goal == Shed::Factory { "factory" } else { "free storage" }), true);
            }
            if let Some(piece) = t.home.take() {
                town.city.berths.insert(r.id, Berth { piece, inside: true });
                town.say(&real, format!("Train {} is back in the factory.", r.id), false);
                (r.train, r.poses) = (None, vec![]);
                r.shown.drain(..).for_each(|e| commands.entity(e).despawn());
                continue;
            }
            if let Some(lost) = t.coast.as_mut().and_then(|c| c.lost.take()) && r.told != Some(lost) {
                r.told = Some(lost);
                let text = why(&town, lost);
                town.say(&real, text, true);
            }
        }
        let n = if r.train.is_some() { r.poses.len() } else { 0 };
        if r.shown.len() != n {
            r.shown.drain(..).for_each(|e| commands.entity(e).despawn());
            for (i, p) in r.poses.iter().take(n).enumerate() {
                let mut toy = match (r.sort, i) {
                    (Sort::Coaster, _) => wagon(&r.vehicle, r.up, i, r.id),
                    _ => vehicle(&r.vehicle, r.up, r.stock.wagon(i)),
                };
                let lit = toy.glow().map(|g| meshes.add(g));
                let new = commands.spawn((Mesh3d(meshes.add(toy.mesh())), MeshMaterial3d(paint.0.clone()), place(p))).id();
                if let Some(g) = lit {
                    sky::shine(&mut commands, &glow, new, g);
                }
                r.shown.push(new);
            }
            continue;
        }
        for (e, p) in r.shown.iter().zip(r.poses.iter()) {
            if let Ok(mut t) = places.get_mut(*e) {
                *t = place(p);
            }
        }
    }
    // Whoever rides into the factory gets out there, and not into another train.
    let lost = |id: u32| yard.now == id && !yard.trains().any(|t| t.0.id == id);
    if matches!(*view, View::Seat { .. }) && (ridden.is_some_and(lost) || yard.run().is_none()) {
        *view = View::Sky;
    }
    *ridden = yard.run().map(|r| r.id).filter(|_| matches!(*view, View::Seat { .. }));
    if let Some(id) = *ridden && yard.now != id {
        yard.now = id;
    }
}

/// Small clouds from the chimneys of engines.
#[derive(Resource)]
struct Steam {
    clouds: Vec<Entity>,
    next: usize,
    /// How far each engine went since its last cloud, in metres.
    since: f32,
}

/// A cloud, and how old it is in seconds.
#[derive(Component)]
struct Cloud(f32);

const CLOUDS: usize = 36;
/// How long one is seen.
const FADES: f32 = 2.2;

fn steamer(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>) {
    let ball = meshes.add(Sphere::new(1.0).mesh().ico(2).unwrap());
    let look = materials.add(StandardMaterial { base_color: Color::srgba(0.97, 0.97, 0.98, 0.5), alpha_mode: AlphaMode::Blend, perceptual_roughness: 1.0, reflectance: 0.0, ..default() });
    let clouds = (0..CLOUDS).map(|_| commands.spawn((Cloud(FADES), Mesh3d(ball.clone()), MeshMaterial3d(look.clone()), Visibility::Hidden, bevy::light::NotShadowCaster)).id()).collect();
    commands.insert_resource(Steam { clouds, next: 0, since: 0.0 });
}

fn steam(time: Res<Time>, yard: Res<Yard>, mut steam: ResMut<Steam>, mut clouds: Query<(&mut Cloud, &mut Transform, &mut Visibility)>) {
    let dt = time.delta_secs().min(0.05);
    steam.since += dt;
    if steam.since > 0.16 {
        steam.since = 0.0;
        for (r, _) in yard.trains().filter(|(r, t)| r.sort == Sort::Rails && t.speed() > 10.0) {
            for (_, p) in r.poses.iter().enumerate().filter(|(i, _)| r.stock.wagon(*i).look == Look::Steam) {
                let Steam { clouds: all, next, .. } = &mut *steam;
                *next = (*next + 1) % all.len();
                if let Ok((mut c, mut t, mut v)) = clouds.get_mut(all[*next]) {
                    // Out of the top of the chimney.
                    let up = DVec3::new(r.vehicle.length / 2.0 - 6.0, 0.0, r.up + 32.0);
                    (c.0, *v) = (0.0, Visibility::Visible);
                    *t = Transform::from_translation(place(p).transform_point(world::to_world(up)));
                }
            }
        }
    }
    for (mut c, mut t, mut v) in &mut clouds {
        if c.0 >= FADES {
            continue;
        }
        c.0 += dt;
        if c.0 >= FADES {
            *v = Visibility::Hidden;
            continue;
        }
        let k = c.0 / FADES;
        t.translation += Vec3::new(0.5, 2.6 * (1.0 - k * 0.6), 0.2) * dt;
        // They grow, and are gone in the end.
        t.scale = Vec3::splat((0.22 + 0.75 * k) * (1.0 - k.powi(3)));
    }
}

/// What happened to a roller coaster, and what to do about it.
fn why(town: &Town, lost: Lost) -> String {
    let name = |id: u32| town.city.track().piece(id).map_or("the track".into(), |p| town.city.track().name(p));
    match lost {
        Lost::End(id) => format!("The track ends after \"{}\", so the train begins again. Close gap joins the ends.", name(id)),
        Lost::Slow(id) => format!("The train got stuck on \"{}\", so it begins again. A higher chain lift, or a launch, makes it faster.", name(id)),
        Lost::Still => "Nothing moves this train. A roller coaster needs a station, and then a chain lift or a launch.".into(),
    }
}

/// The train and its vehicle that a ray hits first, and how far away.
pub fn hit(yard: &Yard, ray: Ray3d) -> Option<(u32, usize, f32)> {
    let hits = yard.trains().flat_map(|(r, _)| r.poses.iter().enumerate().filter_map(move |(i, p)| Some((r.id, i, meets(p, DVec3::new(r.vehicle.length, r.vehicle.width, r.vehicle.height), r.up, ray)?))));
    hits.min_by(|a, b| a.2.total_cmp(&b.2))
}

/// How far away a ray meets a box of this size, so high over a place.
pub fn meets(p: &Pose, size: DVec3, up: f64, ray: Ray3d) -> Option<f32> {
    let half = world::to_world(size * DVec3::new(1.0, -1.0, 1.0) / 2.0);
    let back = place(p).compute_affine().inverse();
    let from = back.transform_point3(ray.origin) - Vec3::Y * ((up * world::SCALE) as f32 + half.y);
    let to = back.transform_vector3(*ray.direction);
    let (a, b) = ((-half - from) / to, (half - from) / to);
    let (near, far) = (a.min(b).max_element(), a.max(b).min_element());
    (near <= far && far > 0.0).then_some(near.max(0.0))
}

const DARK: Color = Color::srgb(0.17, 0.18, 0.2);
const RED: Color = Color::srgb(0.82, 0.16, 0.13);
const CREAM: Color = Color::srgb(0.96, 0.9, 0.76);
const GOLD: Color = Color::srgb(0.93, 0.68, 0.18);
const WOOD: Color = Color::srgb(0.62, 0.42, 0.25);

fn vehicle(v: &Vehicle, r: f64, w: Wagon) -> Toy {
    let color = crate::kit::color(w.color);
    match w.look {
        Look::Steam => engine(v, r, color),
        Look::Diesel => diesel(v, r, color),
        Look::Coach => coach(v, r, color),
        Look::Boxcar => boxcar(v, r, color),
        Look::Open => open(v, r, color),
        Look::Tank => tank(v, r, color),
    }
}

/// Wheels and what stands on them.
fn chassis(v: &Vehicle, r: f64) -> Toy {
    let mut t = Toy::default();
    let l = v.length / 2.0;
    for a in [-v.base / 2.0, v.base / 2.0] {
        for y in [-1.0, 1.0] {
            t.rod(DVec3::new(a, y * 7.6, r + 4.0), DVec3::new(a, y * 9.6, r + 4.0), 4.0, DARK);
            t.rod(DVec3::new(a, y * 9.6, r + 4.0), DVec3::new(a, y * 10.2, r + 4.0), 1.6, GOLD);
        }
    }
    t.block([-l, l], [-6.5, 6.5], [r + 3.5, r + 7.0], DARK);
    // To hold on to the next one.
    t.block([-l - 2.5, l + 2.5], [-1.0, 1.0], [r + 4.5, r + 6.0], DARK);
    t
}

/// A floor on wheels, with corner posts and a roof from `x[0]` to `x[1]`.
fn body(v: &Vehicle, r: f64, x: [f64; 2], color: Color, roof: Color) -> Toy {
    let mut t = chassis(v, r);
    let w = v.width / 2.0;
    t.block([x[0], x[1]], [-w, w], [r + 7.0, r + 8.5], DARK);
    let (wall, top) = (r + 17.0, r + v.height - 2.0);
    for y in [-w, w - 1.2] {
        t.block([x[0], x[1]], [y, y + 1.2], [r + 8.5, wall], color);
        t.block([x[0], x[1]], [y - 0.2, y + 1.4], [wall, wall + 0.8], GOLD);
        for a in [x[0], x[1] - 1.2] {
            t.block([a, a + 1.2], [y, y + 1.2], [wall, top], CREAM);
        }
    }
    t.block([x[0] - 1.5, x[1] + 1.5], [-w - 1.0, w + 1.0], [top, top + 2.0], roof);
    t
}

/// A long box with a cab at its front, and lamps at both ends.
fn diesel(v: &Vehicle, r: f64, color: Color) -> Toy {
    let (l, w) = (v.length / 2.0, v.width / 2.0);
    let mut t = chassis(v, r);
    let top = r + v.height - 2.0;
    t.block([-l, l], [-w, w], [r + 7.0, r + 8.5], DARK);
    // The engine room, and a cab that somebody can look out of.
    let cab = l * 0.42;
    t.block([-l + 1.0, cab], [-w + 1.0, w - 1.0], [r + 8.5, top - 2.0], color);
    t.block([-l + 1.0, cab], [-w + 0.7, w - 0.7], [r + 12.0, r + 14.5], CREAM);
    for i in 0..3 {
        t.rod(DVec3::new(-l * 0.65 + i as f64 * l * 0.35, 0.0, top - 2.0), DVec3::new(-l * 0.65 + i as f64 * l * 0.35, 0.0, top - 0.4), 3.2, DARK);
    }
    for y in [[-w, -w + 1.2], [w - 1.2, w]] {
        t.block([cab, l], y, [r + 8.5, r + 18.0], color);
        for x in [cab, l - 1.2] {
            t.block([x, x + 1.2], y, [r + 18.0, top], color);
        }
    }
    t.block([l - 1.2, l], [-w, w], [r + 8.5, r + 18.0], color);
    t.block([cab - 1.0, l + 1.0], [-w - 0.6, w + 0.6], [top, top + 2.0], DARK);
    for y in [-w + 1.5, w - 4.0] {
        t.lamp([l, l + 0.7], [y, y + 2.5], [r + 10.0, r + 12.6], CREAM, CREAM);
    }
    t
}

/// A closed wagon with a sliding door on each side.
fn boxcar(v: &Vehicle, r: f64, color: Color) -> Toy {
    let (l, w) = (v.length / 2.0, v.width / 2.0);
    let mut t = chassis(v, r);
    let top = r + v.height - 3.0;
    t.block([-l + 0.5, l - 0.5], [-w + 0.6, w - 0.6], [r + 7.0, top], color);
    t.block([-l, l], [-w, w], [top, top + 1.8], DARK);
    for y in [[-w, -w + 0.8], [w - 0.8, w]] {
        t.block([-7.0, 7.0], y, [r + 8.5, top - 2.0], CREAM);
        t.block([-9.0, 9.0], y, [top - 2.0, top - 1.0], DARK);
        for x in [-l + 0.5, l - 2.0] {
            t.block([x, x + 1.5], y, [r + 7.0, top], DARK);
        }
    }
    t
}

/// A wagon without a roof, full of logs.
fn open(v: &Vehicle, r: f64, color: Color) -> Toy {
    let (l, w) = (v.length / 2.0, v.width / 2.0);
    let mut t = chassis(v, r);
    t.block([-l, l], [-w, w], [r + 7.0, r + 8.5], DARK);
    for y in [[-w, -w + 1.3], [w - 1.3, w]] {
        t.block([-l, l], y, [r + 8.5, r + 14.0], color);
    }
    for x in [[-l, -l + 1.3], [l - 1.3, l]] {
        t.block(x, [-w, w], [r + 8.5, r + 14.0], color);
    }
    let a = (w - 1.5) / 3.0;
    for (y, z) in [(-2.0 * a, a), (0.0, a), (2.0 * a, a), (-a, a * 2.7), (a, a * 2.7)] {
        t.rod(DVec3::new(-l + 3.0, y, r + 8.5 + z), DVec3::new(l - 3.0, y, r + 8.5 + z), a, WOOD);
    }
    t
}

/// A round tank for milk or oil.
fn tank(v: &Vehicle, r: f64, color: Color) -> Toy {
    let (l, w) = (v.length / 2.0, v.width / 2.0);
    let mut t = chassis(v, r);
    let high = (w - 1.0).min((v.height - 11.0) / 2.0);
    let mid = |x: f64| DVec3::new(x, 0.0, r + 7.5 + high);
    t.block([-l, l], [-w + 2.0, w - 2.0], [r + 7.0, r + 8.5], DARK);
    t.rod(mid(-l + 1.5), mid(l - 1.5), high, color);
    for x in [-l * 0.6, l * 0.6] {
        t.rod(mid(x - 0.8), mid(x + 0.8), high + 0.4, DARK);
    }
    t.rod(mid(0.0) + DVec3::Z * (high - 0.5), mid(0.0) + DVec3::Z * (high + 2.5), 3.0, GOLD);
    t
}

fn engine(v: &Vehicle, r: f64, color: Color) -> Toy {
    let (l, w) = (v.length / 2.0, v.width / 2.0);
    let mut t = body(v, r, [-l, -8.0], color, DARK);
    let mid = |x: f64| DVec3::new(x, 0.0, r + 15.0);
    t.block([-8.0, l], [-w + 3.0, w - 3.0], [r + 6.5, r + 8.0], color);
    t.rod(mid(-9.0), mid(l - 7.0), 7.5, color);
    t.rod(mid(l - 7.0), mid(l - 1.0), 7.9, DARK);
    for x in [2.0, 14.0] {
        t.rod(mid(x), mid(x + 1.2), 7.8, GOLD);
    }
    let up = |x: f64, z: f64| DVec3::new(x, 0.0, r + z);
    t.rod(up(l - 6.0, 21.0), up(l - 6.0, 29.0), 2.4, DARK);
    t.rod(up(l - 6.0, 29.0), up(l - 6.0, 31.0), 3.4, GOLD);
    t.rod(up(8.0, 21.0), up(8.0, 25.0), 3.0, GOLD);
    t.rod(mid(l - 1.0) + DVec3::Z * 3.0, mid(l + 0.8) + DVec3::Z * 3.0, 2.2, CREAM);
    t.block([l - 1.0, l + 1.0], [-w + 1.0, w - 1.0], [r + 4.0, r + 7.5], color);
    for y in [-w + 1.5, w - 4.0] {
        t.lamp([l + 0.8, l + 1.4], [y, y + 2.5], [r + 4.4, r + 7.0], CREAM, CREAM);
    }
    t
}

fn coach(v: &Vehicle, r: f64, color: Color) -> Toy {
    let l = v.length / 2.0;
    let mut t = body(v, r, [-l, l], color, CREAM);
    let w = v.width / 2.0;
    for x in [-l, l - 1.2] {
        t.block([x, x + 1.2], [-w, w], [r + 8.5, r + 17.0], color);
    }
    // A lamp under the roof.
    let top = r + v.height - 2.0;
    t.lamp([-6.0, 6.0], [-1.5, 1.5], [top - 1.4, top], CREAM, Color::srgb(1.0, 0.86, 0.55));
    for x in [10.0, -18.0] {
        t.block([x, x + 9.0], [-w + 1.2, w - 1.2], [r + 8.5, r + 12.5], WOOD);
        t.block([x - 1.5, x], [-w + 1.2, w - 1.2], [r + 8.5, r + 18.5], WOOD);
    }
    t
}

/// A car of a roller coaster: open, with two rows of seats. The first one has a nose.
fn wagon(v: &Vehicle, r: f64, i: usize, id: u32) -> Toy {
    let mut t = Toy::default();
    let (l, w) = (v.length / 2.0, v.width / 2.0);
    let color = [RED, Color::srgb(0.16, 0.42, 0.78), Color::srgb(0.95, 0.62, 0.14), Color::srgb(0.5, 0.28, 0.66), Color::srgb(0.12, 0.62, 0.64)][id as usize % 5];
    for a in [-v.base / 2.0, v.base / 2.0] {
        for y in [-1.0, 1.0] {
            // Wheels on the rails, and others under them that hold it in a loop.
            t.rod(DVec3::new(a, y * 7.0, r + 2.0), DVec3::new(a, y * 9.4, r + 2.0), 2.0, DARK);
            t.rod(DVec3::new(a, y * 7.4, r - 4.4), DVec3::new(a, y * 8.8, r - 4.4), 1.2, DARK);
            t.block([a - 1.2, a + 1.2], if y > 0.0 { [9.4, 10.4] } else { [-10.4, -9.4] }, [r - 5.0, r + 5.0], GOLD);
        }
    }
    let (floor, side) = (r + 5.0, r + 11.0);
    t.block([-l + 1.0, l - 1.0], [-w, w], [r + 3.0, floor], DARK);
    for y in [[-w, -w + 1.4], [w - 1.4, w]] {
        t.block([-l + 1.0, l - 1.0], y, [floor, side], color);
        t.block([-l + 1.0, l - 1.0], y, [side, side + 0.8], GOLD);
    }
    t.block([-l + 1.0, -l + 2.4], [-w, w], [floor, side + 1.0], color);
    let nose = l - 1.0;
    if i == 0 {
        for (k, high) in [(0.0, 7.0), (2.5, 5.6), (5.0, 4.0)] {
            t.block([nose + k, nose + k + 2.5], [-w + k * 0.6, w - k * 0.6], [r + 3.0, floor + high], color);
        }
        for y in [-5.5, 5.5] {
            t.lamp([nose + 7.4, nose + 7.9], [y - 1.4, y + 1.4], [floor, floor + 2.6], CREAM, CREAM);
        }
    }
    t.block([nose - 1.4, nose], [-w, w], [floor, side + 0.6], color);
    for x in [0.08, -0.38] {
        for y in [-5.2, 5.2] {
            let x = x * v.length;
            t.block([x, x + 7.0], [y - 4.0, y + 4.0], [floor, floor + 3.4], DARK);
            t.block([x - 1.6, x], [y - 4.0, y + 4.0], [floor, floor + 13.5], DARK);
            t.block([x - 1.7, x + 0.3], [y - 2.2, y + 2.2], [floor + 13.5, floor + 16.5], color);
        }
        // The bar over the knees.
        let bar = x * v.length + 6.0;
        t.rod(DVec3::new(bar, -w + 1.0, side + 0.6), DVec3::new(bar, w - 1.0, side + 0.6), 0.6, GOLD);
    }
    t.block([-l - 3.0, l + 1.0], [-0.9, 0.9], [r + 3.2, r + 4.6], DARK);
    t
}

/// Where somebody in a seat looks from, and the vehicle's own directions.
pub fn seat(yard: &Yard, car: usize, seat: usize) -> Option<Transform> {
    let r = yard.run()?;
    let p = place(r.poses.get(car)?);
    let all = seats(r, car);
    Some(Transform { translation: p.transform_point(world::to_world(all[seat % all.len()])), ..p })
}

/// Where the train is, for the camera to look at.
pub fn middle(yard: &Yard) -> Option<Vec3> {
    yard.run()?.poses.first().map(|p| world::to_world(p.at))
}
