//! Track: pieces that join at their ends, free paths, and everything in
//! between. This crate knows where the track runs, not what it looks like.
//!
//! Every end of a piece stands level along the track, so any two ends fit
//! together. Only their tilt has to agree, which is worked out here.
//!
//! Lengths are in millimetres of a 1:87 model, with z up.
//!
//! Started as a copy of EKCAD's `track.rs`, `ways.rs` and the sizes in
//! `rails.rs`, at commit 9b4a4b4. What only printing needs was left out. The two
//! go their own ways from there.

pub mod cross;
pub mod size;
pub mod skin;
pub mod ways;

use glam::{DVec2, DVec3};
use serde::{Deserialize, Serialize};
/// Fields of a single piece, by name.
pub type Own = Map<String, Value>;
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};
use std::f64::consts::{PI, TAU};
use std::sync::Arc;

pub use ways::{Course, Form, INSIDE, Stop};

// ---- What a track is made of ----

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Section {
    /// Two tubes over a spine.
    Tube,
    /// Two flat rails over a box.
    Box,
    /// Two wooden beams with a steel strip.
    Wooden,
    /// Flat-bottom rails on sleepers.
    Flat,
    /// A slab with two grooves.
    Grooved,
    /// A slab with walls.
    Road,
    /// A channel for a marble.
    Marble,
}

/// How wide a lane for cars is.
pub const LANE: f64 = 36.0;
/// How wide a pavement usually is.
pub const PAVEMENT: f64 = 18.0;

/// Whether fields of a piece make it a road.
pub fn is_road(own: &Own) -> bool {
    own.get("cars").and_then(Value::as_u64).is_some_and(|n| n > 0)
}

/// Whether fields of a piece make it a roller coaster.
pub fn is_coaster(own: &Own) -> bool {
    !is_road(own) && own.contains_key("coaster")
}

/// What runs on it. Track of one sort never goes on in another one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Sort {
    #[default]
    Rails,
    Road,
    Coaster,
}

impl Sort {
    pub fn of(own: &Own) -> Self {
        if is_road(own) { Self::Road } else if is_coaster(own) { Self::Coaster } else { Self::Rails }
    }
}

/// What a piece of a roller coaster does to its train.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Drive {
    /// It rolls by itself.
    #[default]
    None,
    /// A chain pulls it up.
    Lift,
    Brakes,
    /// Pushes it forward, hard.
    Launch,
}

impl Drive {
    /// How fast it likes trains to be if nothing else is asked for, in metres
    /// of the world per second.
    pub fn usual(self) -> f64 {
        match self {
            Self::None => 0.0,
            Self::Lift => 6.5,
            Self::Brakes => 6.0,
            Self::Launch => 24.0,
        }
    }
}

/// What a station is for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Shed {
    /// People get in and out, so trains wait for them.
    #[default]
    None,
    /// Trains are built in it and start from it.
    Factory,
    /// Trains stay in it until they are sent out.
    Storage,
}

/// Everything that can be set for the whole track, or for one piece.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Fields {
    pub section: Section,
    /// Between the rails, the grooves, or the sides of the channel.
    pub gauge: f64,
    pub width: f64,
    /// How thick the bed or spine is.
    pub height: f64,
    /// The size of a rail or groove, or the height of the walls.
    pub rail: f64,
    pub lanes: u32,
    pub spacing: f64,
    /// How deep grooves are. Zero leaves it to their width.
    pub groove: f64,
    pub radius: f64,
    pub angle: f64,
    /// Leans into curves by itself, this far in a curve of the usual radius.
    pub auto_bank: bool,
    pub bank: f64,
    /// Between sleepers. Zero leaves them out.
    pub ties: f64,
    pub tie_width: f64,
    pub ballast: bool,
    /// Of the bed, the rails and the sleepers. For roads, of the road, the
    /// pavement and the lines.
    pub colors: [u8; 3],
    /// Lanes for cars in each direction. None for rails.
    pub cars: u32,
    /// For roller coasters: what it does to trains, and how fast it likes them
    /// to be. Zero is the usual speed.
    pub drive: Drive,
    pub pace: f64,
    pub shed: Shed,
    /// How many seconds a train waits here for people.
    pub wait: f64,
}

impl Default for Fields {
    fn default() -> Self {
        System::Train.fields()
    }
}

impl Fields {
    /// With the fields that a piece has of its own.
    pub fn with(&self, own: &Map<String, Value>) -> Self {
        if own.is_empty() {
            return self.clone();
        }
        // Roads begin with everything that roads have.
        let base = if is_road(own) {
            Self::road(own["cars"].as_u64().unwrap_or(1).min(9) as u32)
        } else if let Some(name) = own.get("coaster") {
            Self::coaster(name.as_str().unwrap_or(""))
        } else {
            self.clone()
        };
        let Ok(Value::Object(mut all)) = serde_json::to_value(base) else { return self.clone() };
        for (k, v) in own.iter().filter(|(k, _)| *k != "tilt") {
            all.insert(k.clone(), v.clone());
        }
        serde_json::from_value(Value::Object(all)).unwrap_or_else(|_| self.clone())
    }

    /// A road for cars, with a pavement on both sides.
    pub fn road(cars: u32) -> Self {
        Self { cars, width: Self::road_width(cars, PAVEMENT), height: 4.0, rail: 1.4, radius: 180.0, angle: 90.0, colors: [14, 4, 3], ..System::Road.fields() }
    }
    /// A roller coaster: "tube", "box" or "wooden".
    pub fn coaster(name: &str) -> Self {
        let (system, colors) = match name {
            "wooden" => (System::WoodenCoaster, [2, 1, 2]),
            "box" => (System::BoxCoaster, [11, 8, 11]),
            _ => (System::Coaster, [6, 3, 6]),
        };
        Self { radius: 160.0, colors, wait: 6.0, ..system.fields() }
    }
    pub fn sort(&self) -> Sort {
        if self.is_road() { Sort::Road } else if self.is_coaster() { Sort::Coaster } else { Sort::Rails }
    }
    pub fn is_coaster(&self) -> bool {
        matches!(self.section, Section::Tube | Section::Box | Section::Wooden)
    }
    /// How fast it likes trains to be, in metres of the world per second.
    pub fn pace(&self) -> f64 {
        if self.pace > 0.0 { self.pace } else { self.drive.usual() }
    }
    pub fn road_width(cars: u32, pavement: f64) -> f64 {
        2.0 * (cars as f64 * LANE + pavement)
    }
    pub fn is_road(&self) -> bool {
        self.cars > 0
    }
    /// From the middle of a road to its kerb.
    pub fn kerb(&self) -> f64 {
        self.cars as f64 * LANE
    }

    /// Half of the whole width, over all lanes.
    pub fn half(&self) -> f64 {
        self.width / 2.0 + self.spacing * (self.lanes.max(1) - 1) as f64 / 2.0
    }

    /// Where the middle of each lane is, from left to right.
    pub fn lanes_at(&self) -> Vec<f64> {
        let n = self.lanes.max(1);
        (0..n).map(|i| ((n - 1) as f64 / 2.0 - i as f64) * self.spacing).collect()
    }

    /// Lies on the ground, so it leans by lifting one side.
    pub fn grounded(&self) -> bool {
        !matches!(self.section, Section::Tube | Section::Box)
    }

    pub fn check(&self) -> Result<(), String> {
        let range = |name: &str, v: f64, low: f64, high: f64| {
            if v.is_finite() && v >= low && v <= high { Ok(()) } else { Err(format!("{name} must be between {low} and {high}.")) }
        };
        if self.is_road() {
            range("The number of lanes each way", self.cars as f64, 1.0, 2.0)?;
            range("The width", self.width, Self::road_width(self.cars, 0.0) + 3.0, Self::road_width(self.cars, 60.0))?;
            if self.lanes != 1 || self.section != Section::Road {
                return Err("A road cannot be rails too.".into());
            }
        }
        range("The gauge", self.gauge, 3.0, 200.0)?;
        range("The width", self.width, 4.0, 250.0)?;
        range("The thickness of the bed", self.height, 1.6, 60.0)?;
        range("The size of the rails", self.rail, 0.8, 60.0)?;
        range("The number of lanes", self.lanes as f64, 1.0, 6.0)?;
        range("The lane spacing", self.spacing, 3.0, 300.0)?;
        if self.groove != 0.0 {
            range("The depth of the grooves", self.groove, 0.4, self.height - 0.8)?;
        }
        range("The curve radius", self.radius, 5.0, 5000.0)?;
        range("The curve angle", self.angle, 1.0, 360.0)?;
        range("The banking", self.bank, 0.0, 85.0)?;
        range("The distance between sleepers", self.ties, 0.0, 500.0)?;
        range("The width of a sleeper", self.tie_width, 0.8, 60.0)?;
        range("The speed", self.pace, 0.0, 60.0)?;
        range("The wait", self.wait, 0.0, 600.0)?;
        if self.lanes > 1 && self.spacing < self.width * 0.6 && !matches!(self.section, Section::Grooved | Section::Road | Section::Flat | Section::Marble) {
            return Err("The lanes are too close together for this width.".into());
        }
        let inner = match self.section {
            Section::Grooved => self.gauge + self.rail,
            Section::Marble => self.gauge,
            Section::Flat => self.gauge + self.rail * 0.9,
            Section::Road => 0.0,
            _ => self.gauge,
        };
        if inner + 1.6 > self.width {
            return Err(format!("The track must be wider than {:.1} mm for this gauge.", inner + 1.6));
        }
        if self.lanes > 1 && self.spacing < inner + 0.8 {
            return Err(format!("The lanes must be at least {:.1} mm apart for this gauge.", inner + 0.8));
        }
        Ok(())
    }
}

/// Ready-made sets of fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum System {
    Coaster,
    BoxCoaster,
    WoodenCoaster,
    Train,
    Road,
    Model,
    Marble,
}

impl System {
    pub const ALL: [Self; 7] = [Self::Coaster, Self::BoxCoaster, Self::WoodenCoaster, Self::Train, Self::Road, Self::Model, Self::Marble];

    pub fn name(self) -> &'static str {
        match self {
            Self::Coaster => "Tube coaster",
            Self::BoxCoaster => "Box rail coaster",
            Self::WoodenCoaster => "Wooden coaster",
            Self::Train => "Toy train",
            Self::Road => "Toy road",
            Self::Model => "Model train",
            Self::Marble => "Marble run",
        }
    }

    /// The length that a full piece has.
    pub fn unit(self) -> f64 {
        match self {
            Self::Train => 200.0,
            Self::Marble => 120.0,
            _ => 160.0,
        }
    }

    pub fn fields(self) -> Fields {
        let base = Fields {
            section: Section::Grooved,
            gauge: 20.0,
            width: 40.0,
            height: 12.0,
            rail: 6.0,
            lanes: 1,
            spacing: 50.0,
            groove: 0.0,
            radius: 180.0,
            angle: 45.0,
            auto_bank: false,
            bank: 0.0,
            ties: 0.0,
            tie_width: 3.0,
            ballast: false,
            colors: [3, 0, 3],
            cars: 0,
            drive: Drive::None,
            pace: 0.0,
            shed: Shed::None,
            wait: 5.0,
        };
        let coaster = Fields {
            section: Section::Tube,
            gauge: 16.0,
            width: 18.0,
            height: 6.0,
            rail: 3.0,
            spacing: 32.0,
            radius: 100.0,
            auto_bank: true,
            bank: 40.0,
            ties: 14.0,
            colors: [3, 1, 3],
            ..base.clone()
        };
        match self {
            Self::Coaster => coaster,
            Self::BoxCoaster => Fields { section: Section::Box, height: 7.0, ..coaster },
            Self::WoodenCoaster => Fields { section: Section::Wooden, height: 8.0, width: 24.0, spacing: 36.0, bank: 20.0, ties: 12.0, colors: [2, 0, 2], ..coaster },
            Self::Train => base,
            Self::Road => Fields { section: Section::Road, gauge: 30.0, width: 50.0, height: 5.0, rail: 5.0, spacing: 50.0, radius: 160.0, angle: 60.0, colors: [0, 1, 0], ..base },
            Self::Model => Fields {
                section: Section::Flat,
                gauge: 16.5,
                width: 36.0,
                height: 4.0,
                rail: 2.5,
                spacing: 50.0,
                radius: 360.0,
                angle: 30.0,
                ties: 8.0,
                tie_width: 2.8,
                ballast: true,
                colors: [0, 0, 7],
                ..base
            },
            Self::Marble => Fields { section: Section::Marble, gauge: 18.0, width: 24.0, height: 5.0, rail: 11.0, spacing: 24.0, radius: 80.0, colors: [5, 5, 5], ..base },
        }
    }
}

/// How long a piece is: so many units, or an exact length in millimetres.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Len {
    Units(f64),
    Mm(f64),
}

impl Len {
    pub fn mm(self, unit: f64) -> f64 {
        match self {
            Self::Units(u) => u * unit,
            Self::Mm(m) => m,
        }
    }
    fn name(self) -> String {
        match self {
            Self::Units(u) => match (u * 8.0).round() as i64 {
                1 => "1/8".into(),
                2 => "1/4".into(),
                4 => "1/2".into(),
                8 => "full".into(),
                _ => format!("x{}", tidy(u)),
            },
            Self::Mm(m) => format!("{} mm", tidy(m)),
        }
    }
}

fn tidy(v: f64) -> f64 {
    (v * 10.0).round() / 10.0 + 0.0
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Fork {
    Left,
    Right,
    Y,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Sides {
    Left,
    Right,
    Both,
}

/// Which way a piece of a ride goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Go {
    Straight,
    Left,
    Right,
}

/// A point of a free path, as seen from the start of the path.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub at: DVec3,
    /// How far the track leans to the left there. None leaves it to the curve.
    #[serde(default)]
    pub tilt: Option<f64>,
}

/// One end of one piece.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct End(pub u32, pub usize);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Kind {
    Straight { length: Len, rise: f64 },
    /// Its radius and angle are fields.
    Curve { left: bool, rise: f64 },
    /// A piece of a ride: climbs from one slope to another, in degrees. Its
    /// first slope is that of the track before it, if there is any.
    Ride { go: Go, length: Len, slope: [f64; 2] },
    Helix { left: bool, turns: f64, rise: f64 },
    Junction { fork: Fork, length: Len },
    /// A ready-made junction with more ways.
    Form { form: Form, left: bool, length: Len, gap: f64, count: u32, stops: bool },
    /// A junction put together by hand.
    Ways { name: String, ways: Vec<Course> },
    /// A disc that turns the track to one of several ends.
    Turntable { length: Len, ways: Vec<f64>, facing: usize },
    Crossing { length: Len, angle: f64 },
    /// Where three or four roads meet, with ways from each to all others.
    Meet { length: Len, arms: u32 },
    /// Goes up, across and down again.
    Bridge { length: Len, height: f64 },
    Station { length: Len, sides: Sides, platform: f64 },
    /// The end of the line.
    Buffer { length: Len },
    Loop { radius: f64, shift: f64 },
    Corkscrew { length: Len, radius: f64, left: bool },
    Path { points: Vec<Point>, closed: bool },
    /// Runs from the end this piece is on to another end, wherever that is.
    Link { to: End },
}

/// What a piece is attached to.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Attach {
    pub to: End,
    /// Which of its own ends is there.
    pub mine: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Piece {
    pub id: u32,
    pub kind: Kind,
    pub on: Option<Attach>,
    /// Where its first end is if it is not attached: a place and a direction.
    pub at: DVec3,
    pub yaw: f64,
    /// Fields that differ from those of the whole track. "tilt" holds the
    /// lean at both ends.
    #[serde(default)]
    pub own: Map<String, Value>,
}

impl Piece {
    pub fn tilt(&self) -> [Option<f64>; 2] {
        let get = |i: usize| self.own.get("tilt").and_then(|t| t.get(i)).and_then(|v| v.as_f64()).map(|v| v.clamp(-180.0, 180.0));
        [get(0), get(1)]
    }
}

/// An end as others see it: looking outwards.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Port {
    pub pos: DVec3,
    /// In degrees.
    pub yaw: f64,
    /// How steeply it looks up, in degrees.
    #[serde(default)]
    pub pitch: f64,
}

impl Port {
    pub fn dir(&self) -> DVec3 {
        let (s, c) = self.pitch.to_radians().sin_cos();
        DVec3::new(self.yaw.to_radians().cos() * c, self.yaw.to_radians().sin() * c, s)
    }
    /// Whether another end fits on this one.
    pub fn meets(&self, o: &Port) -> bool {
        self.pos.distance(o.pos) < 0.3 && between(self.yaw + 180.0, o.yaw).abs() < 0.5 && (self.pitch + o.pitch).abs() < 0.5
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Supports {
    pub on: bool,
    pub every: f64,
    /// The width of a column.
    pub size: f64,
    pub color: u8,
}

impl Default for Supports {
    fn default() -> Self {
        Self { on: true, every: 90.0, size: 7.0, color: 0 }
    }
}

/// A support that the user moved or took away.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Moved {
    pub piece: u32,
    pub index: usize,
    /// Along the track.
    pub shift: f64,
    pub off: bool,
}

/// The size of what runs on the track, to keep room for it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Vehicle {
    pub length: f64,
    pub width: f64,
    pub height: f64,
    /// Between the axles.
    pub base: f64,
    pub color: u8,
}

impl Default for Vehicle {
    fn default() -> Self {
        Self::fitting(&Fields::default())
    }
}

impl Vehicle {
    /// One of a size that suits the track.
    pub fn fitting(f: &Fields) -> Self {
        let r = |v: f64| (v * 2.0).round() / 2.0;
        let (length, width, height) = match f.section {
            Section::Road => (f.gauge * 1.7, f.gauge * 0.8, f.gauge * 0.7),
            Section::Marble => (f.gauge - 2.0, f.gauge - 2.0, f.gauge - 2.0),
            Section::Flat => (f.gauge * 4.5, f.gauge * 1.7, f.gauge * 1.9),
            _ => (f.gauge * 2.6, f.gauge * 1.5, f.gauge * 1.5),
        };
        Self { length: r(length), width: r(width), height: r(height), base: r(length * 0.45), color: 1 }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Track {
    /// The name of the system it started from.
    pub system: String,
    pub fields: Fields,
    /// How long a full piece is.
    pub unit: f64,
    pub pieces: Vec<Piece>,
    pub next: u32,
    pub supports: Supports,
    pub moved: Vec<Moved>,
    pub vehicle: Vehicle,
}

impl Default for Track {
    fn default() -> Self {
        Self::new(System::Train)
    }
}

/// Where a piece is in a list. Lists are nearly always in the order of their
/// ids, and otherwise it takes a little longer.
fn place<T>(list: &[T], id: u32, of: impl Fn(&T) -> u32) -> Option<usize> {
    list.binary_search_by_key(&id, &of).ok().or_else(|| if list.is_sorted_by_key(&of) { None } else { list.iter().position(|p| of(p) == id) })
}

impl Track {
    pub fn new(system: System) -> Self {
        let fields = system.fields();
        Self {
            system: system.name().into(),
            unit: system.unit(),
            vehicle: Vehicle::fitting(&fields),
            fields,
            pieces: vec![],
            next: 0,
            supports: Supports::default(),
            moved: vec![],
        }
    }

    /// The same settings, without any pieces.
    pub fn clone_empty(&self) -> Self {
        Self { pieces: vec![], moved: self.moved.clone(), system: self.system.clone(), fields: self.fields.clone(), ..*self }
    }

    pub fn piece(&self, id: u32) -> Option<&Piece> {
        self.pieces.get(place(&self.pieces, id, |p| p.id)?)
    }
    pub fn piece_mut(&mut self, id: u32) -> Option<&mut Piece> {
        let i = place(&self.pieces, id, |p| p.id)?;
        self.pieces.get_mut(i)
    }
    pub fn fields_of(&self, p: &Piece) -> Fields {
        self.fields.with(&p.own)
    }

    pub fn add(&mut self, kind: Kind, on: Option<Attach>, at: DVec3, yaw: f64) -> u32 {
        self.next += 1;
        self.pieces.push(Piece { id: self.next, kind, on, at, yaw, own: Map::new() });
        self.next
    }

    /// Takes pieces away. What was attached to them stays where it is.
    pub fn remove(&mut self, ids: &[u32]) {
        let solved = self.solve();
        self.pieces.retain(|p| !ids.contains(&p.id));
        self.pieces.retain(|p| !matches!(p.kind, Kind::Link { to } if ids.contains(&to.0)));
        let left: HashSet<u32> = self.pieces.iter().map(|p| p.id).collect();
        for p in &mut self.pieces {
            if p.on.is_some_and(|a| !left.contains(&a.to.0)) {
                p.free(&solved);
            }
        }
        // A link without its first end has nowhere to start.
        let lost: Vec<u32> = self.pieces.iter().filter(|p| matches!(p.kind, Kind::Link { .. }) && p.on.is_none()).map(|p| p.id).collect();
        self.pieces.retain(|p| !lost.contains(&p.id));
        self.moved.retain(|m| left.contains(&m.piece));
    }

    /// The pieces that hang on this one, itself included.
    pub fn branch(&self, id: u32) -> Vec<u32> {
        let mut out = vec![id];
        loop {
            let more: Vec<u32> = self.pieces.iter().filter(|p| !out.contains(&p.id) && p.on.is_some_and(|a| out.contains(&a.to.0))).map(|p| p.id).collect();
            if more.is_empty() {
                return out;
            }
            out.extend(more);
        }
    }

    /// Makes a piece the one that all others of its group hang on.
    pub fn reroot(&mut self, id: u32) {
        let solved = self.solve();
        let mut path = vec![id];
        while let Some(a) = self.piece(path[path.len() - 1]).and_then(|p| p.on).filter(|a| self.piece(a.to.0).is_some() && !path.contains(&a.to.0)) {
            path.push(a.to.0);
        }
        for w in path.windows(2).rev() {
            let Some(a) = self.piece(w[0]).and_then(|p| p.on) else { continue };
            if let Some(q) = self.piece_mut(w[1]) {
                q.on = Some(Attach { to: End(w[0], a.mine), mine: a.to.1 });
            }
        }
        if let Some(p) = self.piece_mut(id) {
            p.free(&solved);
        }
    }

    /// Lets go of a piece, with all that hangs on it.
    pub fn detach(&mut self, id: u32) {
        let solved = self.solve();
        if let Some(p) = self.piece_mut(id) {
            p.free(&solved);
        }
    }

    pub fn check(&self) -> Result<(), String> {
        self.fields.check()?;
        if !(self.unit >= 10.0 && self.unit <= 2000.0) {
            return Err("The unit length must be between 10 and 2000 mm.".into());
        }
        let s = &self.supports;
        if !(s.every >= 15.0 && s.every <= 2000.0 && s.size >= 3.0 && s.size <= 60.0) {
            return Err("Supports need at least 15 mm between them, and columns from 3 to 60 mm wide.".into());
        }
        let v = &self.vehicle;
        if ![v.length, v.width, v.height, v.base].iter().all(|v| (2.0..=500.0).contains(v)) || v.base > v.length {
            return Err("The sizes of the car must be between 2 and 500 mm, and its axles within its length.".into());
        }
        for p in &self.pieces {
            self.check_piece(p).map_err(|e| format!("{}: {e}", self.name(p)))?;
        }
        Ok(())
    }

    pub fn check_piece(&self, p: &Piece) -> Result<(), String> {
        let f = self.fields_of(p);
        f.check()?;
        let long = |l: Len| {
            let mm = l.mm(self.unit);
            if (3.0..=5000.0).contains(&mm) { Ok(()) } else { Err("The length must be between 3 and 5000 mm.".to_string()) }
        };
        let tight = |r: f64| if r > f.half() + 1.0 { Ok(()) } else { Err(format!("The radius must be more than {:.0} mm, or the inside of the curve folds up.", f.half() + 1.0)) };
        if f.is_road() != matches!(p.kind, Kind::Meet { .. }) && !(f.is_road() && matches!(p.kind, Kind::Straight { .. } | Kind::Curve { .. } | Kind::Ride { .. } | Kind::Helix { .. } | Kind::Bridge { .. } | Kind::Path { .. } | Kind::Link { .. } | Kind::Form { form: Form::Shift, .. })) && (f.is_road() || matches!(p.kind, Kind::Meet { .. })) {
            return Err(if f.is_road() { "There is no road piece like this." } else { "Only roads meet like this." }.into());
        }
        let rises = |v: f64| if v.abs() <= 2000.0 { Ok(()) } else { Err("The height change is too large.".to_string()) };
        match &p.kind {
            Kind::Straight { length, rise } => long(*length).and(rises(*rise)),
            Kind::Curve { rise, .. } => tight(f.radius).and(rises(*rise)),
            Kind::Helix { turns, rise, .. } => {
                if !(0.25..=20.0).contains(turns) {
                    return Err("A helix has between 0.25 and 20 turns.".into());
                }
                tight(f.radius).and(rises(*rise))
            }
            Kind::Junction { length, .. } => {
                if f.angle > 120.0 {
                    return Err("The angle of a junction can be up to 120 degrees.".into());
                }
                long(*length).and(tight(f.radius))
            }
            Kind::Ride { go, length, slope } => {
                let most = if *go == Go::Straight { 80.0 } else { 60.0 };
                if slope.iter().any(|s| !s.is_finite() || s.abs() > most) {
                    return Err(format!("The slope can be up to {most} degrees."));
                }
                if *go == Go::Straight { long(*length) } else { tight(f.radius) }
            }
            Kind::Form { form, length, gap, count, .. } => {
                long(*length)?;
                if !(2..=8).contains(count) || form.has_gap() && !(gap.abs() >= 1.0 && gap.abs() <= 1000.0) {
                    return Err("A fan has 2 to 8 ways, with 1 to 1000 mm between them.".into());
                }
                if f.angle > 120.0 {
                    return Err("The angle of a junction can be up to 120 degrees.".into());
                }
                tight(f.radius)?;
                ways::check(&self.courses(p, &f).unwrap())
            }
            Kind::Ways { ways, .. } => ways::check(ways),
            Kind::Turntable { length, ways, .. } => {
                long(*length)?;
                if ways.len() > 23 || ways.iter().any(|w| !w.is_finite()) {
                    return Err("A turntable has up to 24 ends.".into());
                }
                let d = length.mm(self.unit) / 2.0;
                let mut all: Vec<f64> = ways.iter().map(|w| w.rem_euclid(360.0)).chain([180.0]).collect();
                all.sort_by(f64::total_cmp);
                let next = all.iter().skip(1).copied().chain([all[0] + 360.0]);
                let least = all.iter().zip(next).map(|(a, b)| b - a).fold(360.0, f64::min);
                if least < 179.9 && 2.0 * d * (least.to_radians() / 2.0).sin() < f.half() * 2.0 + 0.5 {
                    return Err("Two of its ends are too close together. Move them apart, or make it longer.".into());
                }
                let r = size::disc(d);
                if r < f.half() + 2.0 {
                    return Err(format!("It must be at least {:.0} mm long to turn this track.", 2.0 * (f.half() + 2.0 + d - r)));
                }
                Ok(())
            }
            Kind::Crossing { length, angle } => {
                if !(15.0..=165.0).contains(angle) {
                    return Err("The angle of a crossing must be between 15 and 165 degrees.".into());
                }
                long(*length)
            }
            Kind::Meet { length, arms } => {
                if !(3..=4).contains(arms) {
                    return Err("Three or four roads can meet.".into());
                }
                let least = f.half() * 2.8;
                if length.mm(self.unit) < least {
                    return Err(format!("This junction must be at least {:.1} m long for roads as wide as these.", least * 0.087));
                }
                long(*length)
            }
            Kind::Bridge { length, height } => long(*length).and(rises(*height)),
            Kind::Station { length, platform, .. } => {
                if !(5.0..=300.0).contains(platform) {
                    return Err("The platform must be between 5 and 300 mm wide.".into());
                }
                long(*length)
            }
            Kind::Buffer { length } => long(*length),
            Kind::Loop { radius, shift } => {
                if shift.abs() > 1000.0 || !(5.0..=1000.0).contains(radius) {
                    return Err("The radius of a loop must be between 5 and 1000 mm.".into());
                }
                Ok(())
            }
            Kind::Corkscrew { length, radius, .. } => {
                if !(2.0..=1000.0).contains(radius) {
                    return Err("The radius of a corkscrew must be between 2 and 1000 mm.".into());
                }
                long(*length)
            }
            Kind::Path { points, closed } => {
                let far = points.iter().any(|p| !p.at.is_finite() || p.at.length() > 5000.0);
                if points.len() < if *closed { 3 } else { 2 } || points.len() > 200 || far {
                    return Err("A free path needs at least 2 points, or 3 if it is closed, within 5 meters.".into());
                }
                let n = points.len();
                if (0..if *closed { n } else { n - 1 }).any(|i| points[i].at.distance(points[(i + 1) % n].at) < 2.0) {
                    return Err("Two points next to each other must be at least 2 mm apart.".into());
                }
                Ok(())
            }
            Kind::Link { .. } => Ok(()),
        }
    }

    /// What a piece is called in lists. Pieces that are alike have the same name.
    pub fn name(&self, p: &Piece) -> String {
        let f = self.fields_of(p);
        let turn = |left: bool| if left { "left" } else { "right" };
        let up = |rise: f64| if rise == 0.0 { String::new() } else { format!(", {} {} mm", if rise > 0.0 { "up" } else { "down" }, tidy(rise.abs())) };
        let hill = |rise: f64| if rise == 0.0 { String::new() } else { format!(", {} {:.0} m", if rise > 0.0 { "up" } else { "down" }, rise.abs() * 0.087) };
        match (f.drive, &p.kind) {
            (Drive::Lift, Kind::Straight { rise, .. }) => return format!("Chain lift{}", hill(*rise)),
            (Drive::Lift, _) => return "Chain lift".into(),
            (Drive::Brakes, _) => return "Brakes".into(),
            (Drive::Launch, _) => return "Launch".into(),
            (_, Kind::Straight { rise, .. }) if f.is_coaster() => return format!("Coaster track{}", hill(*rise)),
            (_, Kind::Bridge { height, .. }) if f.is_coaster() => return format!("Hill, {:.0} m high", height * 0.087),
            (_, Kind::Station { .. }) if f.is_coaster() => return "Coaster station".into(),
            (_, Kind::Station { .. }) if f.shed == Shed::Factory => return "Train factory".into(),
            (_, Kind::Station { .. }) if f.shed == Shed::Storage => return "Train storage".into(),
            _ => {}
        }
        match &p.kind {
            Kind::Meet { arms, .. } => if *arms == 3 { "T-junction".into() } else { "Crossroads".into() },
            Kind::Straight { length, rise } if f.is_road() => format!("Road {}{}", length.name(), up(*rise)),
            Kind::Curve { left, rise } if f.is_road() => format!("Road {} {}°, radius {}{}", turn(*left), tidy(f.angle), tidy(f.radius), up(*rise)),
            Kind::Path { .. } if f.is_road() => "Free road".into(),
            Kind::Bridge { length, .. } if f.is_road() => format!("Road bridge {}", length.name()),
            Kind::Straight { length, rise } if *rise != 0.0 => format!("Slope {}{}", length.name(), up(*rise)),
            Kind::Straight { length, .. } => format!("Straight {}", length.name()),
            Kind::Curve { left, rise } => format!("Curve {} {}°, radius {}{}", turn(*left), tidy(f.angle), tidy(f.radius), up(*rise)),
            Kind::Ride { go, length, slope } => {
                let way = match go {
                    Go::Straight => length.name(),
                    _ => format!("{} {}°, radius {}", turn(*go == Go::Left), tidy(f.angle), tidy(f.radius)),
                };
                if *slope == [0.0; 2] { format!("Ride {way}") } else { format!("Ride {way}, slope {}° to {}°", tidy(slope[0]), tidy(slope[1])) }
            }
            Kind::Form { form: Form::Fan, count, .. } => format!("Fan of {count}"),
            Kind::Form { form, left, .. } if form.has_side() && *form != Form::Scissors => format!("{} {}", form.name(), turn(*left)),
            Kind::Form { form, .. } => form.name().into(),
            Kind::Ways { name, .. } => if name.trim().is_empty() { "Own junction".into() } else { name.clone() },
            Kind::Turntable { .. } => "Turntable".into(),
            Kind::Helix { left, turns, rise } => format!("Helix {} x{}{}", turn(*left), tidy(*turns), up(*rise)),
            Kind::Junction { fork, .. } => match fork {
                Fork::Left => "Junction left".into(),
                Fork::Right => "Junction right".into(),
                Fork::Y => "Junction Y".into(),
            },
            Kind::Crossing { angle, .. } => format!("Crossing {}°", tidy(*angle)),
            Kind::Bridge { length, .. } => format!("Bridge {}", length.name()),
            Kind::Station { length, .. } => format!("Station {}", length.name()),
            Kind::Buffer { .. } => "Buffer stop".into(),
            Kind::Loop { .. } => "Loop".into(),
            Kind::Corkscrew { .. } => "Corkscrew".into(),
            Kind::Path { closed: true, .. } => "Closed path".into(),
            Kind::Path { .. } => "Free path".into(),
            Kind::Link { .. } => "Closing piece".into(),
        }
    }

}

impl Piece {
    pub fn free(&mut self, solved: &Solved) {
        if let Some(s) = solved.piece(self.id) {
            (self.at, self.yaw) = (s.at, s.yaw);
            // It keeps the slope it had there.
            if let (Kind::Ride { slope, .. }, [a, b, ..]) = (&mut self.kind, &s.centers[..]) {
                *slope = [-a.pitch, b.pitch];
            }
        }
        self.on = None;
    }
}

// ---- Where the track runs ----

/// A place along the track: the middle of its underside, where it goes, and
/// which way is up for the track.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Spot {
    pub p: DVec3,
    pub t: DVec3,
    pub u: DVec3,
    /// How far along the piece.
    pub s: f64,
}

impl Spot {
    pub fn left(&self) -> DVec3 {
        self.u.cross(self.t)
    }
    /// A point beside and above it.
    pub fn at(&self, left: f64, up: f64) -> DVec3 {
        self.p + self.left() * left + self.u * up
    }
    pub fn lean(self, degrees: f64) -> Self {
        let (s, c) = degrees.to_radians().sin_cos();
        Self { u: (self.u * c + self.left() * s).normalize(), ..self }
    }
}

/// One way through a piece.
#[derive(Clone, Debug, PartialEq)]
pub struct Route {
    /// The ends it runs between, no matter which lane. A closed path has none,
    /// and an end that nothing can be attached to is INSIDE.
    pub ends: Option<[usize; 2]>,
    pub spots: Vec<Spot>,
}

impl Route {
    pub fn length(&self) -> f64 {
        self.spots.last().map_or(0.0, |s| s.s)
    }

    pub fn spot(&self, s: f64) -> Spot {
        let i = self.spots.partition_point(|q| q.s < s).clamp(1, self.spots.len() - 1);
        let (a, b) = (self.spots[i - 1], self.spots[i]);
        let k = ((s - a.s) / (b.s - a.s).max(1e-12)).clamp(0.0, 1.0);
        let t = a.t.lerp(b.t, k).normalize();
        let u = a.u.lerp(b.u, k);
        // Follows the bend between the two, instead of cutting the corner.
        let (h, k2, k3) = (b.s - a.s, k * k, k * k * k);
        let p = a.p * (2.0 * k3 - 3.0 * k2 + 1.0) + a.t * (h * (k3 - 2.0 * k2 + k)) + b.p * (3.0 * k2 - 2.0 * k3) + b.t * (h * (k3 - k2));
        Spot { p, t, u: (u - t * u.dot(t)).normalize(), s: a.s + h * k }
    }

    /// The spots from one place to another, both included.
    pub fn part(&self, from: f64, to: f64) -> Vec<Spot> {
        let inside = self.spots.iter().filter(|q| q.s > from + 0.02 && q.s < to - 0.02).copied();
        [self.spot(from)].into_iter().chain(inside).chain([self.spot(to)]).collect()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Solid {
    pub id: u32,
    pub kind: Kind,
    pub fields: Fields,
    /// Where its first end is.
    pub at: DVec3,
    pub yaw: f64,
    /// Its ends, in the middle of all lanes.
    pub centers: Vec<Port>,
    /// What others are attached to: every end once for each lane. All ends of
    /// the first lane come first.
    pub ports: Vec<Port>,
    pub lanes: usize,
    /// Whether the track begins at an end, or arrives there.
    pub begins: Vec<bool>,
    /// How far each end leans, looking outwards.
    pub tilts: Vec<f64>,
    pub routes: Vec<Route>,
}

impl Solid {
    /// Which end this is one of the lanes of.
    pub fn end(&self, port: usize) -> usize {
        if self.centers.is_empty() { port } else { port % self.centers.len() }
    }
    pub fn lane(&self, port: usize) -> usize {
        if self.centers.is_empty() { 0 } else { port / self.centers.len() }
    }
    /// The ways that begin at a port, and whether each runs forward from there.
    pub fn from(&self, port: usize) -> Vec<(usize, bool)> {
        let end = self.end(port);
        let one = |(i, r): (usize, &Route)| Some((i, r.ends?.iter().position(|e| *e == end)? == 0));
        self.routes.iter().enumerate().filter(|r| r.1.length() > 0.0).filter_map(one).collect()
    }
    /// The ports where a train has a choice. Each is a point that is set by
    /// itself. Cars on roads find their own way.
    pub fn points(&self) -> Vec<usize> {
        if self.fields.is_road() || self.routes.len() < 2 {
            return vec![];
        }
        (0..self.ports.len()).filter(|p| self.from(*p).len() > 1).collect()
    }
    pub fn first(&self, port: usize) -> bool {
        self.begins.get(self.end(port)).copied().unwrap_or(false)
    }
    /// How far to the left of the middle a lane is, in the direction of the track.
    pub fn off(&self, port: usize) -> f64 {
        if self.lanes < 2 { 0.0 } else { self.fields.lanes_at()[self.lane(port)] }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Note {
    pub piece: Option<u32>,
    pub text: String,
}

#[derive(Clone, Default)]
pub struct Solved {
    /// Shared, so that a city can keep those that did not change.
    pub pieces: Vec<Arc<Solid>>,
    pub joints: Vec<(End, End)>,
    pub open: Vec<End>,
    pub notes: Vec<Note>,
}

impl Solved {
    pub fn piece(&self, id: u32) -> Option<&Solid> {
        self.pieces.get(place(&self.pieces, id, |p| p.id)?).map(|p| &**p)
    }
    pub fn is_road(&self, id: u32) -> bool {
        self.sort(id) == Sort::Road
    }
    pub fn sort(&self, id: u32) -> Sort {
        self.piece(id).map_or(Sort::Rails, |p| p.fields.sort())
    }
    pub fn port(&self, e: End) -> Option<Port> {
        self.piece(e.0)?.ports.get(e.1).copied()
    }
    /// All of the track, one way through every piece.
    pub fn length(&self) -> f64 {
        self.pieces.iter().flat_map(|p| &p.routes).map(|r| r.length()).sum()
    }
}

pub fn turn(v: DVec3, degrees: f64) -> DVec3 {
    let (s, c) = degrees.to_radians().sin_cos();
    DVec3::new(v.x * c - v.y * s, v.x * s + v.y * c, v.z)
}

/// The smallest angle between two directions, in degrees, with its sign.
pub fn between(a: f64, b: f64) -> f64 {
    (b - a + 180.0).rem_euclid(360.0) - 180.0
}

/// From 0 to 1, starting and ending level.
fn ease(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// From 0 to 1 at an even pace, except for a soft start and end of this share.
fn ramp(t: f64, e: f64) -> f64 {
    let e = e.clamp(1e-6, 0.5);
    let v = 1.0 / (1.0 - e);
    if t < e {
        v * t * t / (2.0 * e)
    } else if t > 1.0 - e {
        1.0 - v * (1.0 - t) * (1.0 - t) / (2.0 * e)
    } else {
        v * (t - e / 2.0)
    }
}

/// Turns a curve into spots that are as far apart as they can be.
fn trace(n: usize, at: impl Fn(f64) -> DVec3, up: impl Fn(f64, DVec3) -> DVec3) -> Vec<Spot> {
    let h = 1e-5;
    let mut all: Vec<Spot> = Vec::with_capacity(n + 1);
    let mut s = 0.0;
    for i in 0..=n {
        let k = i as f64 / n as f64;
        let p = at(k);
        let t = if i == 0 || i == n {
            // One-sided, but just as exact as in between.
            let h = if i == 0 { h } else { -h };
            (at(k + h) * 4.0 - p * 3.0 - at(k + 2.0 * h)) * h.signum()
        } else {
            at(k + h) - at(k - h)
        };
        let t = t.normalize_or(DVec3::X);
        let u = up(k, t);
        let u = (u - t * u.dot(t)).normalize_or(DVec3::Z);
        if let Some(l) = all.last() {
            // The arc between two spots is a little longer than the straight line.
            let a = l.t.angle_between(t);
            s += l.p.distance(p) * (1.0 + a * a / 24.0);
        }
        all.push(Spot { p, t, u, s });
    }
    all
}

/// Leaves out spots between which the track hardly turns.
fn thin(all: &[Spot]) -> Vec<Spot> {
    let mut out: Vec<Spot> = vec![all[0]];
    for i in 1..all.len() - 1 {
        let (l, n) = (out[out.len() - 1], all[i + 1]);
        let turn = l.t.angle_between(n.t);
        // Nor may it cut a corner by more than 0.02 mm.
        if turn > 0.05 || l.u.angle_between(n.u) > 0.05 || turn * l.p.distance(n.p) > 0.16 {
            out.push(all[i]);
        }
    }
    out.push(all[all.len() - 1]);
    out
}

fn upright(_: f64, _: DVec3) -> DVec3 {
    DVec3::Z
}

/// A smooth curve through points, bending evenly. At an open end the
/// direction can be given.
struct Spline {
    knots: Vec<f64>,
    p: Vec<DVec3>,
    /// The direction and speed at each point.
    d: Vec<DVec3>,
}

impl Spline {
    fn open(p: Vec<DVec3>, first: Option<DVec3>, last: Option<DVec3>) -> Self {
        let n = p.len();
        let knots = Self::knots(&p);
        let h: Vec<f64> = knots.windows(2).map(|w| w[1] - w[0]).collect();
        let (mut a, mut b, mut c, mut r) = (vec![0.0; n], vec![1.0; n], vec![0.0; n], vec![DVec3::ZERO; n]);
        let slope = |i: usize| (p[i + 1] - p[i]) / h[i];
        match first {
            Some(d) => r[0] = d,
            None => (b[0], c[0], r[0]) = (2.0, 1.0, slope(0) * 3.0),
        }
        match last {
            Some(d) => r[n - 1] = d,
            None => (a[n - 1], b[n - 1], r[n - 1]) = (1.0, 2.0, slope(n - 2) * 3.0),
        }
        for i in 1..n - 1 {
            (a[i], b[i], c[i]) = (h[i], 2.0 * (h[i] + h[i - 1]), h[i - 1]);
            r[i] = (slope(i - 1) * h[i] + slope(i) * h[i - 1]) * 3.0;
        }
        for i in 1..n {
            let m = a[i] / b[i - 1];
            b[i] -= m * c[i - 1];
            let before = r[i - 1];
            r[i] -= before * m;
        }
        let mut d = vec![DVec3::ZERO; n];
        for i in (0..n).rev() {
            let next = if i + 1 < n { d[i + 1] * c[i] } else { DVec3::ZERO };
            d[i] = (r[i] - next) / b[i];
        }
        Self { knots, p, d }
    }

    /// Repeats the points on both sides, far enough for the ends not to matter.
    fn closed(p: &[DVec3]) -> Self {
        let n = p.len() as isize;
        let pad = 8isize;
        let all: Vec<DVec3> = (-pad..=n + pad).map(|i| p[i.rem_euclid(n) as usize]).collect();
        let s = Self::open(all, None, None);
        let (from, to) = (pad as usize, (pad + n) as usize);
        let mut d = s.d[from..=to].to_vec();
        let last = d.len() - 1;
        d[last] = d[0];
        let start = s.knots[from];
        Self { knots: s.knots[from..=to].iter().map(|k| k - start).collect(), p: s.p[from..=to].to_vec(), d }
    }

    fn knots(p: &[DVec3]) -> Vec<f64> {
        let mut at = 0.0;
        [0.0].into_iter().chain(p.windows(2).map(|w| w[0].distance(w[1]).max(1e-3))).map(|h| { at += h; at }).collect()
    }

    fn at(&self, k: f64) -> DVec3 {
        let x = k * self.knots[self.knots.len() - 1];
        let i = self.knots.partition_point(|q| *q <= x).clamp(1, self.knots.len() - 1) - 1;
        let h = self.knots[i + 1] - self.knots[i];
        let t = (x - self.knots[i]) / h;
        let (t2, t3) = (t * t, t * t * t);
        self.p[i] * (2.0 * t3 - 3.0 * t2 + 1.0) + self.d[i] * (h * (t3 - 2.0 * t2 + t)) + self.p[i + 1] * (3.0 * t2 - 2.0 * t3) + self.d[i + 1] * (h * (t3 - t2))
    }
}

/// A free path from the origin along x. Its other end is level too.
fn path_spline(points: &[DVec3], slope: f64) -> Spline {
    let (s, c) = slope.to_radians().sin_cos();
    let first = Some(DVec3::new(c, 0.0, s));
    let last = {
        let s = Spline::open(points.to_vec(), first, None);
        let d = s.d[s.d.len() - 1];
        DVec3::new(d.x, d.y, 0.0).try_normalize().unwrap_or(DVec3::X)
    };
    Spline::open(points.to_vec(), first, Some(last))
}

/// Which way is up along a free path: as upright as the track can be, without
/// a sudden twist where it runs straight up or over the top.
fn stand(all: &mut [Spot], closed: bool) {
    let n = all.len();
    // Carried along without any twist of its own.
    let mut u = DVec3::Z.reject_from(all[0].t).normalize_or(all[0].t.any_orthonormal_vector());
    let mut carried = Vec::with_capacity(n);
    for i in 0..n {
        if i > 0 {
            u = glam::DQuat::from_rotation_arc(all[i - 1].t, all[i].t) * u;
            u = u.reject_from(all[i].t).normalize();
        }
        carried.push(u);
    }
    // How far that is from upright, where upright means anything.
    let mut known: Vec<(usize, f64)> = Vec::new();
    for i in 0..n {
        let t = all[i].t;
        let ends = !closed && (i == 0 || i == n - 1);
        if t.z.abs() > 0.8 && !ends {
            continue;
        }
        let up = DVec3::Z.reject_from(t).normalize_or(carried[i]);
        let c = carried[i];
        let a = t.dot(c.cross(up)).atan2(c.dot(up));
        let last = known.last().map_or(0.0, |k| k.1);
        // Upside down is fine on the way through a loop.
        let half = ((a - last) / PI).round() * PI;
        known.push((i, a - half));
    }
    // The end has to be upright, or meet the start.
    if let Some(&(i, a)) = known.last() {
        let c = carried[i];
        let up = DVec3::Z.reject_from(all[i].t).normalize_or(c);
        let turned = glam::DQuat::from_axis_angle(all[i].t, a) * c;
        if turned.dot(up) < 0.0 {
            let k = known.len();
            let from = k.saturating_sub((k / 3).max(2));
            for (j, q) in known[from..].iter_mut().enumerate() {
                q.1 += PI * ease((j + 1) as f64 / (k - from) as f64);
            }
        }
    }
    let mut k = 0;
    for i in 0..n {
        while k + 1 < known.len() && known[k + 1].0 <= i {
            k += 1;
        }
        let a = match (known.get(k), known.get(k + 1)) {
            (Some(a), Some(b)) if i > a.0 => a.1 + (b.1 - a.1) * ease((i - a.0) as f64 / (b.0 - a.0) as f64),
            (Some(a), _) => a.1,
            _ => 0.0,
        };
        all[i].u = glam::DQuat::from_axis_angle(all[i].t, a) * carried[i];
    }
}

/// How sharply the track turns to the left at each spot, seen from above.
fn bends(all: &[Spot], closed: bool) -> Vec<f64> {
    let n = all.len();
    (0..n)
        .map(|i| {
            let (a, b) = if closed && (i == 0 || i == n - 1) { (n - 2, 1) } else { (i.saturating_sub(1), (i + 1).min(n - 1)) };
            let (p, q) = (all[a].t.truncate(), all[b].t.truncate());
            let ds = if closed && (i == 0 || i == n - 1) { all[1].s + all[n - 1].s - all[n - 2].s } else { all[b].s - all[a].s };
            if p.length() < 0.2 || q.length() < 0.2 { 0.0 } else { p.angle_to(q) / ds.max(1e-9) }
        })
        .collect()
}

/// Takes the average over so much track on both sides.
fn soften(v: &[f64], all: &[Spot], reach: f64, closed: bool) -> Vec<f64> {
    let n = v.len();
    let step = (all[n - 1].s / (n - 1) as f64).max(1e-6);
    let mut v = v.to_vec();
    let r = ((reach / step / 2.0).round() as isize).min(n as isize / 3);
    // Twice is smoother than once.
    for _ in 0..2 {
        let at = |i: isize| if closed { v[i.rem_euclid(n as isize - 1) as usize] } else { v[i.clamp(0, n as isize - 1) as usize] };
        v = (0..n as isize).map(|i| (-r..=r).map(|k| at(i + k)).sum::<f64>() / (2 * r + 1) as f64).collect();
    }
    v
}

struct Local {
    ports: Vec<Port>,
    routes: Vec<Route>,
}

impl Local {
    fn begins(&self) -> Vec<bool> {
        (0..self.ports.len())
            .map(|k| {
                let known = self.routes.iter().filter_map(|r| r.ends).find_map(|e| if e[0] == k { Some(true) } else if e[1] == k { Some(false) } else { None });
                known.unwrap_or(k == 0)
            })
            .collect()
    }

    /// Its ends, once for each lane.
    fn lanes(&self, f: &Fields, n: usize) -> Vec<Port> {
        if n < 2 {
            return self.ports.clone();
        }
        let begins = self.begins();
        let one = |x: f64| self.ports.iter().zip(&begins).map(move |(p, first)| Port { pos: p.pos + turn(DVec3::Y * if *first { -x } else { x }, p.yaw), ..*p }).collect::<Vec<_>>();
        f.lanes_at().into_iter().flat_map(one).collect()
    }
}

/// How the slope of a ride changes over its length, from 0 to 1.
fn slope_at(slope: [f64; 2], k: f64) -> f64 {
    (slope[0] + (slope[1] - slope[0]) * ease(k)).to_radians()
}

/// A straight piece of a ride, or a curve to one side.
fn ride(bend: Option<(f64, f64)>, l: f64, slope: [f64; 2]) -> Vec<Spot> {
    // Along the track if it is straight, and along the ground if it bends.
    let l = bend.map_or(l, |(r, a)| r * a.to_radians().abs());
    let n = ((l / 2.0).ceil() as usize).max(bend.map_or(0, |b| (b.1.abs() / 0.8).ceil() as usize)).clamp(60, 1200);
    let h = l / n as f64;
    let (mut p, mut s) = (DVec3::ZERO, 0.0);
    let mut out = Vec::with_capacity(n + 1);
    // How far it goes, up, and along itself for each step on.
    let step = |k: f64| {
        let a = slope_at(slope, k);
        if bend.is_some() { DVec3::new(1.0, a.tan(), 1.0 / a.cos()) } else { DVec3::new(a.cos(), a.sin(), 1.0) }
    };
    for i in 0..=n {
        let k = i as f64 / n as f64;
        if i > 0 {
            let d = (step(k - 1.0 / n as f64) + step(k - 0.5 / n as f64) * 4.0 + step(k)) * (h / 6.0);
            p += DVec3::new(d.x, 0.0, d.y);
            s += d.z;
        }
        let a = slope_at(slope, k);
        let mut q = Spot { p, t: DVec3::new(a.cos(), 0.0, a.sin()), u: DVec3::new(-a.sin(), 0.0, a.cos()), s };
        if let Some((r, turned)) = bend {
            let (b, side) = (turned.abs() * k, turned.signum());
            let (y, x) = b.to_radians().sin_cos();
            q.p = DVec3::new(r * y, side * r * (1.0 - x), p.z);
            (q.t, q.u) = (turn(q.t, side * b), turn(q.u, side * b));
        }
        out.push(q);
    }
    out
}

impl Track {
    /// A piece on its own: its first end at the origin, running along x. The
    /// lean is not in it yet, except for free paths.
    /// `given` is the slope of what it is attached to, and at which end.
    fn local(&self, p: &Piece, f: &Fields, given: Option<(usize, f64)>) -> Local {
        let back = Port { pos: DVec3::ZERO, yaw: 180.0, pitch: 0.0 };
        let through = |spots: Vec<Spot>| {
            let last = spots[spots.len() - 1];
            let up = |t: DVec3| if t.z.abs() < 1e-9 { 0.0 } else { t.z.clamp(-1.0, 1.0).asin().to_degrees() };
            let out = Port { pos: last.p, yaw: last.t.y.atan2(last.t.x).to_degrees(), pitch: up(last.t) };
            Local { ports: vec![Port { pitch: -up(spots[0].t), ..back }, out], routes: vec![Route { ends: Some([0, 1]), spots }] }
        };
        let straight = |l: f64, high: &dyn Fn(f64) -> f64, n: usize| trace(n, |t| DVec3::new(l * t, 0.0, high(t)), upright);
        let arc = |r: f64, degrees: f64, left: bool, high: &dyn Fn(f64) -> f64, n: usize| {
            let (a, side) = (degrees.to_radians(), if left { 1.0 } else { -1.0 });
            trace(n, |t| DVec3::new(r * (a * t).sin(), side * r * (1.0 - (a * t).cos()), high(t)), upright)
        };
        // Spots about every two degrees, and enough to follow a lean.
        let fine = |degrees: f64| ((degrees / 0.8).ceil() as usize).max(60);
        match &p.kind {
            Kind::Straight { length, rise } => through(straight(length.mm(self.unit), &|t| rise * ease(t), 120)),
            Kind::Curve { left, rise } => through(arc(f.radius, f.angle, *left, &|t| rise * ease(t), fine(f.angle))),
            Kind::Ride { go, length, slope } => {
                let mut slope = *slope;
                if let Some((end, v)) = given {
                    slope[end.min(1)] = v;
                }
                let bend = match go {
                    Go::Straight => None,
                    Go::Left => Some((f.radius, f.angle)),
                    Go::Right => Some((f.radius, -f.angle)),
                };
                through(ride(bend, length.mm(self.unit), slope))
            }
            Kind::Form { .. } | Kind::Ways { .. } => {
                let (ports, routes) = ways::lay(&self.courses(p, f).unwrap());
                Local { ports, routes }
            }
            Kind::Turntable { length, ways, .. } => {
                let d = length.mm(self.unit) / 2.0;
                let r = size::disc(d) + size::DISC_GAP;
                let (mut ports, mut routes) = (vec![], vec![]);
                for (i, yaw) in [180.0].into_iter().chain(ways.iter().copied()).enumerate() {
                    let out = turn(DVec3::X, yaw);
                    let at = DVec3::X * d + out * d;
                    // From the outside in.
                    ports.push(Port { pos: if i == 0 { DVec3::ZERO } else { at }, yaw, pitch: 0.0 });
                    routes.push(Route { ends: Some([i, INSIDE]), spots: trace(2, |t| at - out * (d - r) * t, upright) });
                }
                Local { ports, routes }
            }
            Kind::Helix { left, turns, rise } => {
                let a = turns * 360.0;
                through(arc(f.radius, a, *left, &|t| rise * turns * ramp(t, 60.0 / a), fine(a)))
            }
            Kind::Bridge { length, height } => {
                let up = |t: f64| height * if t < 0.5 { ease(t / 0.38) } else { ease((1.0 - t) / 0.38) };
                through(straight(length.mm(self.unit), &up, 200))
            }
            Kind::Station { length, .. } => through(straight(length.mm(self.unit), &|_| 0.0, 16)),
            Kind::Buffer { length } => {
                let mut l = through(straight(length.mm(self.unit), &|_| 0.0, 16));
                l.ports.pop();
                l
            }
            Kind::Junction { fork, length, .. } => {
                let curve = |left: bool| arc(f.radius, f.angle, left, &|_| 0.0, fine(f.angle));
                let (a, b) = match fork {
                    Fork::Left => (straight(length.mm(self.unit), &|_| 0.0, 16), curve(true)),
                    Fork::Right => (straight(length.mm(self.unit), &|_| 0.0, 16), curve(false)),
                    Fork::Y => (curve(true), curve(false)),
                };
                let (a, b) = (through(a), through(b));
                let far = |mut l: Local, k: usize| {
                    l.routes[0].ends = Some([0, k]);
                    (l.ports[1], l.routes.remove(0))
                };
                let ((pa, ra), (pb, rb)) = (far(a, 1), far(b, 2));
                Local { ports: vec![back, pa, pb], routes: vec![ra, rb] }
            }
            Kind::Crossing { length, angle } => {
                let l = length.mm(self.unit);
                let a = through(straight(l, &|_| 0.0, 16));
                let mid = DVec3::X * l / 2.0;
                let turned = |v: DVec3| turn(v - mid, *angle) + mid;
                let spots: Vec<Spot> = a.routes[0].spots.iter().map(|s| Spot { p: turned(s.p), t: turn(s.t, *angle), ..*s }).collect();
                let ports = vec![back, a.ports[1], Port { pos: spots[0].p, yaw: 180.0 + angle, pitch: 0.0 }, Port { pos: spots[spots.len() - 1].p, yaw: *angle, pitch: 0.0 }];
                Local { ports, routes: vec![a.routes[0].clone(), Route { ends: Some([2, 3]), spots }] }
            }
            Kind::Meet { length, arms } => {
                let h = length.mm(self.unit) / 2.0;
                let mid = DVec3::X * h;
                let out = [180.0, 0.0, -90.0, 90.0];
                let ports: Vec<Port> = out[..(*arms as usize).clamp(3, 4)].iter().map(|yaw| Port { pos: mid + turn(DVec3::X * h, *yaw), yaw: *yaw, pitch: 0.0 }).map(|p| if p.yaw == 180.0 { back } else { p }).collect();
                let mut routes = vec![];
                for (i, j) in (0..ports.len()).flat_map(|i| (i + 1..ports.len()).map(move |j| (i, j))) {
                    let (a, b) = (ports[i], ports[j]);
                    let go = between(a.yaw + 180.0, b.yaw);
                    let one = if go.abs() < 1.0 { straight(h * 2.0, &|_| 0.0, 16) } else { arc(h, 90.0, go > 0.0, &|_| 0.0, 60) };
                    let place = |s: &Spot| Spot { p: a.pos + turn(s.p, a.yaw + 180.0), t: turn(s.t, a.yaw + 180.0), ..*s };
                    routes.push(Route { ends: Some([i, j]), spots: one.iter().map(place).collect() });
                }
                Local { ports, routes }
            }
            Kind::Loop { radius, shift } => {
                // Wider at the bottom than at the top, like real ones.
                const N: usize = 240;
                let mut at = vec![DVec3::ZERO];
                let wide = |a: f64| radius * (1.0 + 0.45 * (1.0 + a.cos()));
                for i in 0..N {
                    let (a, b) = (TAU * i as f64 / N as f64, TAU * (i + 1) as f64 / N as f64);
                    let m = (a + b) / 2.0;
                    let last = at[i];
                    at.push(last + DVec3::new(m.cos(), 0.0, m.sin()) * wide(m) * (b - a));
                }
                let spots = trace(
                    N,
                    |t| {
                        let x = t * N as f64;
                        let i = (x as usize).min(N - 1);
                        at[i].lerp(at[i + 1], x - i as f64) + DVec3::Y * shift * ease(t)
                    },
                    |t, _| DVec3::new(-(TAU * t).sin(), 0.0, (TAU * t).cos()),
                );
                let mut spots = spots;
                // Small steps in the sum above must not tilt the ends.
                let n = spots.len() - 1;
                (spots[0].t, spots[n].t) = (DVec3::X, DVec3::X);
                (spots[0].u, spots[n].u) = (DVec3::Z, DVec3::Z);
                spots[n].p.z = 0.0;
                through(spots)
            }
            Kind::Corkscrew { length, radius, left } => {
                let (l, side) = (length.mm(self.unit), if *left { 1.0 } else { -1.0 });
                through(trace(
                    160,
                    |t| {
                        let a = TAU * ease(t);
                        DVec3::new(l * t, side * radius * a.sin(), radius * (1.0 - a.cos()))
                    },
                    |t, _| {
                        let a = TAU * ease(t);
                        DVec3::new(0.0, -side * a.sin(), a.cos())
                    },
                ))
            }
            Kind::Path { points, closed } => {
                let p: Vec<DVec3> = points.iter().map(|p| p.at).collect();
                let spline = if *closed { Spline::closed(&p) } else { path_spline(&p, given.filter(|g| g.0 == 0).map_or(0.0, |g| g.1)) };
                let lean: Vec<Option<f64>> = points.iter().map(|p| p.tilt).collect();
                let spots = self.free_spots(&spline, &lean, *closed, f);
                if *closed {
                    return Local { ports: vec![], routes: vec![Route { ends: None, spots }] };
                }
                through(spots)
            }
            // Placed once both of its ends are known.
            Kind::Link { .. } => Local { ports: vec![back, back], routes: vec![] },
        }
    }

    fn free_spots(&self, spline: &Spline, lean: &[Option<f64>], closed: bool, f: &Fields) -> Vec<Spot> {
        let total = spline.knots[spline.knots.len() - 1];
        let n = ((total / 2.0) as usize).clamp(48, 2400);
        let mut all = trace(n, |k| spline.at(k), upright);
        stand(&mut all, closed);
        let full = if f.auto_bank { f.bank } else { 0.0 };
        let turns = bends(&all, closed);
        let auto: Vec<f64> = turns.iter().map(|b| full * (b * f.radius).clamp(-1.0, 1.0)).collect();
        let mut auto = soften(&auto, &all, f.radius * 0.35, closed);
        // Joints lean only as far as someone asked for.
        if !closed {
            let end = all[n].s;
            let fade = (end * 0.25).min(f.radius * 0.6).max(1e-6);
            for (a, s) in auto.iter_mut().zip(&all) {
                *a *= ease(s.s / fade) * ease((end - s.s) / fade);
            }
        }
        // What the points ask for is added on top, softly in between.
        let at: Vec<usize> = spline.knots.iter().map(|k| ((k / total * n as f64).round() as usize).min(n)).collect();
        let more: Vec<f64> = at.iter().enumerate().map(|(i, k)| lean[i % lean.len()].map_or(0.0, |v| v - auto[*k])).collect();
        for w in 0..at.len() - 1 {
            #[allow(clippy::needless_range_loop)] // The place matters as much as the value.
            for i in at[w]..=at[w + 1] {
                if i == at[w] && w > 0 {
                    continue;
                }
                let t = (i - at[w]) as f64 / (at[w + 1] - at[w]).max(1) as f64;
                auto[i] += more[w] + (more[w + 1] - more[w]) * ease(t);
            }
        }
        all.iter().zip(auto).map(|(s, a)| s.lean(a)).collect()
    }

    /// The ways of a junction that has them.
    pub fn courses(&self, p: &Piece, f: &Fields) -> Option<Vec<Course>> {
        match &p.kind {
            Kind::Form { form, left, length, gap, count, stops } => {
                let mut all = form.courses(length.mm(self.unit), *gap, *count, *left, (f.radius, f.angle));
                if *form == Form::Fan {
                    all.iter_mut().for_each(|c| c.buffer = *stops);
                }
                Some(all)
            }
            Kind::Ways { ways, .. } => Some(ways.clone()),
            _ => None,
        }
    }

    /// Changes what a piece is. What is attached to it stays at the same end,
    /// and is let go if that end is gone.
    pub fn reshape(&mut self, id: u32, change: impl FnOnce(&mut Piece) -> Result<(), String>) -> Result<(), String> {
        let gone = "This piece is gone.";
        let old = self.piece(id).ok_or(gone)?.clone();
        let mut new = old.clone();
        change(&mut new)?;
        self.check_piece(&new)?;
        let ends = |p: &Piece| self.local(p, &self.fields_of(p), None).ports;
        let (a, b) = (ends(&old), ends(&new));
        let find = |k: usize| {
            if a.is_empty() || a.len() == b.len() {
                return Some(k);
            }
            let was = &a[k % a.len()];
            let there = |q: &Port| q.pos.distance(was.pos) < 0.05 && between(q.yaw, was.yaw).abs() < 0.05;
            b.iter().position(there).map(|e| e + k / a.len() * b.len())
        };
        let on: Vec<(u32, Option<usize>)> = self.pieces.iter().filter_map(|p| Some((p.id, find(p.on.filter(|o| o.to.0 == id)?.to.1)))).collect();
        let links: Vec<(u32, Option<usize>)> = self.pieces.iter().filter_map(|p| if let Kind::Link { to } = p.kind && to.0 == id { Some((p.id, find(to.1))) } else { None }).collect();
        if let Some(o) = &mut new.on {
            o.mine = find(o.mine).unwrap_or(0);
        }
        for (p, end) in on {
            match end {
                Some(e) => self.piece_mut(p).unwrap().on.as_mut().unwrap().to.1 = e,
                None => self.detach(p),
            }
        }
        for (p, end) in links {
            match (end, self.piece_mut(p)) {
                (Some(e), Some(p)) => p.kind = Kind::Link { to: End(id, e) },
                (None, _) => self.remove(&[p]),
                _ => {}
            }
        }
        *self.piece_mut(id).ok_or(gone)? = new;
        Ok(())
    }

    /// Junctions of a size that suits the track, to begin with.
    pub fn usual(&self) -> Vec<Kind> {
        let f = &self.fields;
        let len = |mm: f64| Len::Units(((mm / self.unit * 8.0).ceil() / 8.0).max(0.125));
        let wide = f.half() * 2.0;
        let mut out: Vec<Kind> = Form::ALL
            .into_iter()
            .map(|form| {
                let gap = f.spacing.max(wide + 2.0);
                let length = match form {
                    Form::TurningLoop => Len::Mm((f.radius * (1.0 + 3f64.sqrt())).round()),
                    // Curves as wide as the usual one.
                    Form::CrossCurves | Form::Delta => len((f.radius * 2.0).max(wide * 3.0)),
                    Form::Triangle => len((f.radius * 1.2).max(wide * 3.0)),
                    _ => len((gap * 3.5).max(self.unit)),
                };
                Kind::Form { form, left: true, length, gap, count: 3, stops: false }
            })
            .collect();
        let long = (self.vehicle.length + 8.0).max(wide * 3.0);
        out.push(Kind::Turntable { length: len(long), ways: vec![0.0, 45.0, -45.0], facing: 0 });
        out
    }

    /// The same junction as one that can be changed by hand. Its ends keep
    /// their order, so what is attached to them stays there.
    pub fn by_hand(&self, p: &Piece) -> Option<Kind> {
        let f = self.fields_of(p);
        let stop = |s: &Spot| Stop { at: s.p.truncate(), yaw: s.t.y.atan2(s.t.x).to_degrees() };
        let ways = match &p.kind {
            Kind::Form { .. } => self.courses(p, &f)?,
            Kind::Junction { .. } | Kind::Crossing { .. } | Kind::Straight { rise: 0.0, .. } | Kind::Curve { rise: 0.0, .. } => vec![],
            _ => return None,
        };
        let ways = if ways.is_empty() {
            let l = self.local(p, &f, None);
            l.routes.iter().map(|r| Course { stops: vec![stop(&r.spots[0]), stop(&r.spots[r.spots.len() - 1])], buffer: false }).collect()
        } else {
            ways
        };
        Some(Kind::Ways { name: self.name(p), ways })
    }

    /// Which of its ends a new piece is attached by, so that the lanes go on
    /// where they are. It has `lanes` lanes itself, and as many `ends`.
    pub fn lane_for(solved: &Solved, to: End, lanes: usize, ends: usize) -> usize {
        let Some(s) = solved.piece(to.0) else { return 0 };
        let i = s.lane(to.1);
        let mine = if s.lanes != lanes { i.min(lanes - 1) } else if s.first(to.1) { lanes - 1 - i } else { i };
        mine * ends
    }

    /// How many ends a piece has, not counting lanes.
    pub fn ends(&self, p: &Piece) -> usize {
        self.local(p, &self.fields_of(p), None).ports.len()
    }

    /// What runs on track with these fields.
    pub fn vehicle_on(&self, f: &Fields) -> Vehicle {
        if f.is_coaster() && !self.fields.is_coaster() { Vehicle::fitting(f) } else { self.vehicle }
    }

    /// How far a piece likes to lean between its ends, to the left of its way.
    fn natural(&self, p: &Piece, f: &Fields) -> f64 {
        let full = if f.auto_bank { f.bank } else { 0.0 };
        match p.kind {
            Kind::Curve { .. } | Kind::Helix { .. } | Kind::Ride { go: Go::Left | Go::Right, .. } => {
                let left = matches!(p.kind, Kind::Curve { left: true, .. } | Kind::Helix { left: true, .. } | Kind::Ride { go: Go::Left, .. });
                let usual = self.fields.radius;
                let long = if let Kind::Helix { turns, .. } = p.kind { turns * 360.0 } else { f.angle }.to_radians() * f.radius;
                // No quicker than a stiff car can follow.
                let twist = 2.0 * (size::rim_room(f) / size::top(f).max(2.0)).min(1.0).asin().to_degrees() / self.vehicle_on(f).base.max(1.0);
                let most = 0.9 * twist * (long * 0.5).min(usual * 0.6) / 1.5;
                (full * (usual / f.radius).min(1.0)).min(most) * if left { 1.0 } else { -1.0 }
            }
            _ => 0.0,
        }
    }

    /// Whether the ends of a piece can lean.
    fn leans(p: &Piece) -> bool {
        matches!(p.kind, Kind::Straight { .. } | Kind::Curve { .. } | Kind::Ride { .. } | Kind::Helix { .. } | Kind::Bridge { .. } | Kind::Path { closed: false, .. } | Kind::Link { .. })
    }

    /// The lean a piece asks for at an end, looking outwards. None if any will do.
    fn wish(&self, p: &Piece, port: usize) -> Option<f64> {
        let out = |v: f64| if port == 0 { -v } else { v };
        if !Self::leans(p) {
            return Some(0.0);
        }
        if let Kind::Path { points, .. } = &p.kind {
            let end = if port == 0 { points.first() } else { points.last() };
            if let Some(t) = end.and_then(|e| e.tilt) {
                return Some(out(t));
            }
        }
        p.tilt()[port.min(1)].map(out)
    }

    /// Works out where everything is.
    pub fn solve(&self) -> Solved {
        let mut out = Solved::default();
        let ids: HashSet<u32> = self.pieces.iter().map(|p| p.id).collect();
        let fields: Vec<Fields> = self.pieces.iter().map(|p| self.fields_of(p)).collect();
        let count = |i: usize| fields[i].lanes.max(1) as usize;
        let index: HashMap<u32, usize> = self.pieces.iter().enumerate().map(|(i, p)| (p.id, i)).collect();
        // One after the other, each on the one it is attached to.
        type Known = (Local, Vec<Port>, DVec3, f64);
        let mut placed: Vec<Option<Known>> = (0..self.pieces.len()).map(|_| None).collect();
        let put = |i: usize, given: Option<(usize, f64)>| {
            let l = self.local(&self.pieces[i], &fields[i], given);
            let ports = l.lanes(&fields[i], count(i));
            (l, ports)
        };
        // With fewer lanes than before, what was on the others moves over.
        let real = |ends: usize, ports: usize, k: usize| if k < ports || ends == 0 { k } else { k % ends };
        let mut waiting: Vec<usize> = (0..self.pieces.len()).filter(|i| !matches!(self.pieces[*i].kind, Kind::Link { .. })).collect();
        loop {
            let before = waiting.len();
            waiting.retain(|&i| {
                let p = &self.pieces[i];
                let Some(a) = p.on.filter(|a| ids.contains(&a.to.0) && a.to.0 != p.id) else {
                    let (l, ports) = put(i, None);
                    placed[i] = Some((l, ports, p.at, p.yaw));
                    return false;
                };
                let Some((other, ports, at, yaw)) = &placed[index[&a.to.0]] else { return true };
                let there = ports.get(real(other.ports.len(), ports.len(), a.to.1)).map(|q| Port { pos: *at + turn(q.pos, *yaw), yaw: q.yaw + yaw, pitch: q.pitch });
                let ends = self.ends(p).max(1);
                let given = there.map(|t| (a.mine % ends, if a.mine % ends == 0 { t.pitch } else { -t.pitch }));
                let (l, mine) = put(i, given);
                let spot = match (there, mine.get(real(l.ports.len(), mine.len(), a.mine))) {
                    (Some(there), Some(mine)) => {
                        let yaw = there.yaw + 180.0 - mine.yaw;
                        if (there.pitch + mine.pitch).abs() > 0.5 {
                            out.notes.push(Note { piece: Some(p.id), text: format!("It starts level where the track before it slopes by {:.0}°. Level that out first, or use a piece of a ride.", there.pitch) });
                        }
                        (there.pos - turn(mine.pos, yaw), yaw.rem_euclid(360.0))
                    }
                    _ => (p.at, p.yaw),
                };
                placed[i] = Some((l, mine, spot.0, spot.1));
                false
            });
            if waiting.is_empty() {
                break;
            }
            if waiting.len() == before {
                // Attached to each other in a ring, or to a link. Let go of one.
                let i = waiting.remove(0);
                let (l, ports) = put(i, None);
                placed[i] = Some((l, ports, self.pieces[i].at, self.pieces[i].yaw));
            }
        }
        let mut open: Vec<End> = Vec::new();
        let mut taken: HashSet<End> = HashSet::new();
        for (i, (p, known)) in self.pieces.iter().zip(placed).enumerate() {
            let (l, ports, at, yaw) = known.unwrap_or_else(|| {
                let (l, ports) = put(i, None);
                (l, ports, p.at, p.yaw)
            });
            let moved = |l: &[Port]| -> Vec<Port> { l.iter().map(|q| Port { pos: at + turn(q.pos, yaw), yaw: (q.yaw + yaw).rem_euclid(360.0), pitch: q.pitch }).collect() };
            let place = |s: &Spot| Spot { p: at + turn(s.p, yaw), t: turn(s.t, yaw), u: turn(s.u, yaw), s: s.s };
            let routes = l.routes.iter().map(|r| Route { ends: r.ends, spots: r.spots.iter().map(place).collect() }).collect();
            let n = ports.len();
            out.pieces.push(Arc::new(Solid {
                id: p.id,
                kind: p.kind.clone(),
                fields: fields[i].clone(),
                at,
                yaw,
                centers: moved(&l.ports),
                ports: moved(&ports),
                lanes: count(i),
                begins: l.begins(),
                tilts: vec![0.0; n],
                routes,
            }));
        }
        // Links run between ends that are known by now.
        for (i, p) in self.pieces.iter().enumerate() {
            let Kind::Link { to } = p.kind else { continue };
            let lanes = out.pieces[i].lanes;
            // All lanes of both ends, or one of each.
            let end = |e: End| {
                let q = out.piece(e.0)?;
                if lanes > 1 && q.lanes == lanes { q.centers.get(q.end(e.1)).copied() } else { q.ports.get(e.1).copied() }
            };
            let ends = p.on.and_then(|a| Some((end(a.to)?, end(to)?)));
            let Some((a, b)) = ends else {
                out.notes.push(Note { piece: Some(p.id), text: "This closing piece has lost one of its ends.".into() });
                let s = Arc::make_mut(&mut out.pieces[i]);
                s.ports.clear();
                s.centers.clear();
                continue;
            };
            let gap = turn(b.pos - a.pos, -a.yaw);
            let leave = turn(a.dir(), -a.yaw);
            let come = turn(-b.dir(), -a.yaw);
            let back = |p: Port| Port { pos: p.pos, yaw: (p.yaw + 180.0).rem_euclid(360.0), pitch: -p.pitch };
            let s = Arc::make_mut(&mut out.pieces[i]);
            (s.at, s.yaw) = (a.pos, a.yaw);
            let l = Local { ports: vec![back(a), back(b)], routes: vec![] };
            (s.ports, s.centers) = (l.lanes(&s.fields, lanes), l.ports);
            if gap.length() < 1.0 {
                out.notes.push(Note { piece: Some(p.id), text: "The two ends touch already, so this piece has no length.".into() });
                continue;
            }
            // Longer handles make rounder curves when it has to turn a lot.
            let bend = leave.angle_between(gap.normalize()).max(come.angle_between(gap.normalize()));
            let hold = gap.length() * (1.0 + 0.35 * bend);
            let spline = Spline { knots: vec![0.0, 1.0], p: vec![DVec3::ZERO, gap], d: vec![leave * hold, come * hold] };
            let f = s.fields.clone();
            let spots = self.free_spots(&spline, &[None, None], false, &f);
            let place = |s: &Spot| Spot { p: a.pos + turn(s.p, a.yaw), t: turn(s.t, a.yaw), u: turn(s.u, a.yaw), s: s.s };
            s.routes = vec![Route { ends: Some([0, 1]), spots: spots.iter().map(place).collect() }];
            if lanes == 1 {
                out.joints.push((End(p.id, 1), to));
            }
        }
        for p in &self.pieces {
            let Some(a) = p.on else { continue };
            let (Some(s), Some(q)) = (out.piece(p.id), out.piece(a.to.0)) else { continue };
            // The lanes of a wide link find each other by themselves.
            if s.lanes > 1 && matches!(p.kind, Kind::Link { .. }) {
                continue;
            }
            let to = End(a.to.0, real(q.centers.len(), q.ports.len(), a.to.1));
            let mine = End(p.id, real(s.centers.len(), s.ports.len(), a.mine));
            if out.port(to).is_some() && out.port(mine).is_some() {
                out.joints.push((to, mine));
            }
        }
        // An end can only hold one other. Roads do not go on in rails.
        let road: HashMap<u32, Sort> = out.pieces.iter().map(|p| (p.id, p.fields.sort())).collect();
        out.joints.retain(|(a, b)| {
            let free = road[&a.0] == road[&b.0] && !taken.contains(a) && !taken.contains(b);
            if free {
                taken.extend([*a, *b]);
            }
            free
        });
        for p in &out.pieces {
            open.extend((0..p.ports.len()).map(|k| End(p.id, k)).filter(|e| !taken.contains(e)));
        }
        // Ends that meet by themselves are joined too.
        let mut k = 0;
        while k < open.len() {
            let a = out.port(open[k]).unwrap();
            let fits = (k + 1..open.len()).find(|&j| {
                // Never two ends of one piece, such as those of a loop.
                open[j].0 != open[k].0 && road[&open[j].0] == road[&open[k].0] && a.meets(&out.port(open[j]).unwrap())
            });
            match fits {
                Some(j) => {
                    let b = open.remove(j);
                    out.joints.push((open.remove(k), b));
                }
                None => k += 1,
            }
        }
        out.open = open;
        self.lean(&mut out);
        out
    }

    /// Decides how far every joint leans, and leans the pieces in between.
    fn lean(&self, out: &mut Solved) {
        // By end, for all of its lanes.
        let mut tilt: HashMap<End, f64> = HashMap::new();
        let mut fixed: HashSet<End> = HashSet::new();
        let mut done: HashSet<(End, End)> = HashSet::new();
        for (a, b) in &out.joints {
            let (Some(p), Some(q)) = (self.piece(a.0), self.piece(b.0)) else { continue };
            let (s, r) = (out.piece(a.0).unwrap(), out.piece(b.0).unwrap());
            let (i, j) = (End(a.0, s.end(a.1)), End(b.0, r.end(b.1)));
            // Track that leans only goes on in track that is just as wide.
            let (x, y) = (s.lane(a.1), r.lane(b.1));
            let alike = s.lanes == r.lanes && if s.first(a.1) == r.first(b.1) { x + y + 1 == s.lanes } else { x == y };
            if !alike {
                for (e, p) in [(i, p), (j, q)] {
                    if self.wish(p, e.1).is_some_and(|w| w.abs() > 0.5) {
                        out.notes.push(Note { piece: Some(e.0), text: "It cannot lean where the number of tracks side by side changes.".into() });
                    }
                    tilt.insert(e, 0.0);
                    fixed.insert(e);
                }
                continue;
            }
            if !done.insert((i, j)) || fixed.contains(&i) || fixed.contains(&j) {
                continue;
            }
            let nat = |p: &Piece, first: bool| {
                let n = self.natural(p, &self.fields_of(p));
                if first { -n } else { n }
            };
            // Both as seen from the first piece, looking outwards.
            let (wa, wb) = (self.wish(p, i.1), self.wish(q, j.1).map(|v| -v));
            let (na, nb) = (nat(p, s.first(a.1)), -nat(q, r.first(b.1)));
            let t = match (wa, wb) {
                (Some(x), Some(y)) => {
                    if (x - y).abs() > 0.5 {
                        out.notes.push(Note { piece: Some(b.0), text: format!("It leans {:.0}° where the next piece leans {:.0}°, so there is a step.", y, x) });
                    }
                    x
                }
                (Some(x), None) | (None, Some(x)) => x,
                (None, None) if na * nb > 0.0 => na.signum() * na.abs().min(nb.abs()),
                _ => 0.0,
            };
            tilt.insert(i, t);
            tilt.insert(j, wb.filter(|_| wa.is_some()).map_or(-t, |y| -y));
        }
        for e in &out.open {
            let Some(p) = self.piece(e.0) else { continue };
            let end = out.piece(e.0).unwrap().end(e.1);
            tilt.entry(End(e.0, end)).or_insert_with(|| self.wish(p, end).unwrap_or(0.0));
        }
        for (p, s) in self.pieces.iter().zip(&mut out.pieces) {
            let s = Arc::make_mut(s);
            for k in 0..s.ports.len() {
                s.tilts[k] = tilt.get(&End(p.id, s.end(k))).copied().unwrap_or(0.0);
            }
            if !Self::leans(p) || s.ports.len() < 2 {
                continue;
            }
            let (a, b) = (-s.tilts[0], s.tilts[1]);
            let own = p.tilt().iter().any(|t| t.is_some());
            let mid = if own { None } else { Some(self.natural(p, &s.fields)) };
            let free = matches!(p.kind, Kind::Path { .. });
            let first = if let Kind::Path { points, .. } = &p.kind { [points[0].tilt.unwrap_or(0.0), points[points.len() - 1].tilt.unwrap_or(0.0)] } else { [0.0; 2] };
            for r in &mut s.routes {
                let l = r.length();
                let soft = (l * 0.5).min(self.fields.radius * 0.6);
                for q in &mut r.spots {
                    let t = match mid {
                        // Adds to the lean it has already.
                        _ if free || matches!(p.kind, Kind::Link { .. }) => (a - first[0]) * (1.0 - ease(q.s / soft)) + (b - first[1]) * (1.0 - ease((l - q.s) / soft)),
                        None => a + (b - a) * ease(q.s / l),
                        Some(m) => m + (a - m) * (1.0 - ease(q.s / soft)) + (b - m) * (1.0 - ease((l - q.s) / soft)),
                    };
                    *q = q.lean(t);
                }
            }
        }
        for s in &mut out.pieces {
            let s = Arc::make_mut(s);
            // Leans by lifting the outer side, so that nothing goes below ground.
            let half = if s.fields.grounded() { s.fields.half() } else { 0.0 };
            for q in s.routes.iter_mut().flat_map(|r| &mut r.spots) {
                let left = q.left();
                q.p.z += left.z.abs() * half * if q.u.z > 0.0 { 1.0 } else { 0.0 };
            }
            for r in &mut s.routes {
                r.spots = thin(&r.spots);
            }
        }
    }

}

// ---- Closing a circuit ----

/// Pieces that lead from one end to another.
pub struct Way {
    pub kinds: Vec<(Kind, Map<String, Value>)>,
    /// How far off the last one is.
    pub gap: f64,
}

impl Track {
    /// Looks for a few ordinary pieces that fill the gap between two ends.
    pub fn close_with(&self, own: &Own, from: Port, to: Port) -> Option<Way> {
        let f = self.fields.with(own);
        let mut set: Vec<(Kind, Map<String, Value>, Port)> = Vec::new();
        for u in [0.125, 0.25, 0.5, 1.0, 2.0] {
            set.push((Kind::Straight { length: Len::Units(u), rise: 0.0 }, Map::new(), Port { pos: DVec3::X * u * self.unit, ..Default::default() }));
        }
        let mut angles = vec![f.angle];
        if f.angle >= 30.0 {
            angles.push(f.angle / 2.0);
        }
        for a in angles {
            for left in [true, false] {
                let (r, side) = (f.radius, if left { 1.0 } else { -1.0 });
                let k = a.to_radians();
                let own = if a == f.angle { Map::new() } else { Map::from_iter([("angle".to_string(), a.into())]) };
                set.push((Kind::Curve { left, rise: 0.0 }, own, Port { pos: DVec3::new(r * k.sin(), side * r * (1.0 - k.cos()), 0.0), yaw: side * a, pitch: 0.0 }));
            }
        }
        if (from.pos.z - to.pos.z).abs() > 0.1 || from.pitch.abs() > 0.5 || to.pitch.abs() > 0.5 {
            return None;
        }
        let steps: Vec<Port> = set.iter().map(|s| s.2).collect();
        let reach = steps.iter().map(|s| s.pos.length()).fold(0.0, f64::max);
        let mut best: Option<(f64, Vec<usize>)> = None;
        let mut run = vec![];
        // Shorter answers first, so that they win.
        for deep in 1..=5 {
            Self::search(&steps, reach, from, to, deep, &mut run, &mut best);
            if best.as_ref().is_some_and(|b| b.0 < 0.3) {
                break;
            }
        }
        let (gap, list) = best?;
        (gap < 0.3).then(|| Way { kinds: list.into_iter().map(|i| (set[i].0.clone(), set[i].1.clone())).collect(), gap })
    }

    fn search(steps: &[Port], reach: f64, at: Port, to: Port, left: usize, run: &mut Vec<usize>, best: &mut Option<(f64, Vec<usize>)>) {
        let gap = at.pos.distance(to.pos);
        if !run.is_empty() && between(at.yaw + 180.0, to.yaw).abs() < 0.3 && best.as_ref().is_none_or(|b| gap < b.0) {
            *best = Some((gap, run.clone()));
        }
        if left == 0 || gap > reach * left as f64 + 1.0 {
            return;
        }
        for (i, s) in steps.iter().enumerate() {
            run.push(i);
            Self::search(steps, reach, Port { pos: at.pos + turn(s.pos, at.yaw), yaw: at.yaw + s.yaw, pitch: 0.0 }, to, left - 1, run, best);
            run.pop();
        }
    }

    /// The two open ends that belong together best, if any.
    pub fn nearest_gap(&self, solved: &Solved) -> Option<(End, End)> {
        let mut best: Option<(f64, End, End)> = None;
        for (i, a) in solved.open.iter().enumerate() {
            // Never the ends of one piece, such as both ways out of a junction.
            for b in solved.open[i + 1..].iter().filter(|b| b.0 != a.0 && solved.sort(b.0) == solved.sort(a.0)) {
                let (p, q) = (solved.port(*a)?, solved.port(*b)?);
                let d = p.pos.distance(q.pos) + between(p.yaw + 180.0, q.yaw).abs() + (p.pitch + q.pitch).abs();
                if best.is_none_or(|b| d < b.0) {
                    best = Some((d, *a, *b));
                }
            }
        }
        best.map(|b| (b.1, b.2))
    }
}

// ---- Advice ----

/// A piece of track as others see it: where it is and which part it belongs to.
struct Mark {
    piece: usize,
    route: usize,
    s: f64,
    at: DVec3,
    up: DVec3,
    half: f64,
}

/// Places all along the track, close enough to notice what is near them.
fn marks(solved: &Solved) -> Vec<Mark> {
    let mut out = Vec::new();
    for (i, p) in solved.pieces.iter().enumerate() {
        for (k, r) in p.routes.iter().enumerate().filter(|r| r.1.spots.len() > 1) {
            let l = r.length();
            let n = (l / 8.0).ceil().max(1.0) as usize;
            out.extend((0..=n).map(|j| {
                let q = r.spot(l * j as f64 / n as f64);
                Mark { piece: i, route: k, s: q.s, at: q.p, up: q.u, half: p.fields.half() }
            }));
        }
    }
    out
}

/// Sorts places into squares, to find those that are near.
struct Squares {
    size: f64,
    map: HashMap<(i32, i32), Vec<usize>>,
}

impl Squares {
    fn key(size: f64, p: DVec2) -> (i32, i32) {
        ((p.x / size).floor() as i32, (p.y / size).floor() as i32)
    }
    fn new(marks: &[Mark], size: f64) -> Self {
        let mut map: HashMap<_, Vec<usize>> = HashMap::new();
        for (i, m) in marks.iter().enumerate() {
            map.entry(Self::key(size, m.at.truncate())).or_default().push(i);
        }
        Self { size, map }
    }
    fn near(&self, p: DVec2) -> impl Iterator<Item = usize> + '_ {
        let (x, y) = Self::key(self.size, p);
        (-1..=1).flat_map(move |i| (-1..=1).map(move |j| (x + i, y + j))).filter_map(|k| self.map.get(&k)).flatten().copied()
    }
}

/// Where a support stands: a column, and which way the track runs over it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Post {
    pub piece: u32,
    pub index: usize,
    /// The track it carries.
    pub spot: Spot,
    /// How far its legs are to the side. Zero for a single column.
    pub apart: f64,
    /// How high the ground is that it stands on.
    pub ground: f64,
}

impl Track {
    /// What to know about the track: too tight, too steep, too close.
    pub fn advice(&self, solved: &Solved) -> Vec<Note> {
        let mut out: Vec<Note> = solved.notes.clone();
        let mut say = |piece: usize, text: String| {
            let piece = Some(solved.pieces[piece].id);
            if !out.iter().any(|n| n.piece == piece && n.text == text) {
                out.push(Note { piece, text });
            }
        };
        let v = &self.vehicle;
        for (i, s) in solved.pieces.iter().enumerate() {
            let f = &s.fields;
            let v = &self.vehicle_on(f);
            for r in s.routes.iter().filter(|r| r.spots.len() > 1) {
                let l = r.length();
                // How tight it bends, sideways and up or down.
                let (mut side, mut up) = (f64::MAX, f64::MAX);
                let mut low = f64::MAX;
                let steps = (l / 3.0).ceil().max(2.0) as usize;
                let q: Vec<Spot> = (0..=steps).map(|k| r.spot(l * k as f64 / steps as f64)).collect();
                for w in q.windows(2) {
                    let d = (w[1].t - w[0].t) / (w[1].s - w[0].s).max(1e-6);
                    side = side.min(1.0 / d.dot(w[0].left()).abs().max(1e-9));
                    up = up.min(1.0 / d.dot(w[0].u).abs().max(1e-9));
                    low = low.min(w[1].p.z);
                }
                // A stiff car only follows so much of a twist.
                if matches!(f.section, Section::Tube | Section::Box | Section::Wooden) {
                    let twist = q.iter().filter(|a| a.s + v.base <= l).map(|a| {
                        let b = r.spot(a.s + v.base);
                        let flat = (b.u - a.t * b.u.dot(a.t)).normalize_or(a.u);
                        a.u.angle_between(flat)
                    });
                    let twist = twist.fold(0.0, f64::max);
                    if size::top(f) * (twist / 2.0).sin() > size::rim_room(f) + 0.6 {
                        say(i, format!("It leans over by {:.0}° within the length of the car, so the wheels rub. Lean less, or make it longer.", twist.to_degrees()));
                    }
                }
                if side < f.half() + 1.0 {
                    say(i, format!("It turns so tightly (radius {side:.0} mm) that the inside folds up."));
                } else {
                    self.fits(f, side, up, &mut |t| say(i, t));
                }
            }
        }
        for (i, s) in solved.pieces.iter().enumerate().filter(|p| p.1.routes.len() > 1 && !p.1.fields.is_road()) {
            let close = |a: &Port, b: &Port| a.pos.distance(b.pos) < s.fields.half() * 2.0 - 0.5;
            if (0..s.centers.len()).any(|a| (0..a).any(|b| close(&s.centers[a], &s.centers[b]))) {
                say(i, "Its ends are too close together for the next pieces. Make it longer, or its angle larger.".into());
            }
        }
        for (i, s) in solved.pieces.iter().enumerate() {
            let Some(Kind::Turntable { length, .. }) = self.piece(s.id).map(|p| &p.kind) else { continue };
            let wide = 2.0 * size::disc(length.mm(self.unit) / 2.0);
            if wide < v.length + 2.0 {
                say(i, format!("The disc is {wide:.0} mm wide, and the car is {} mm long. Make the turntable longer.", tidy(v.length)));
            }
        }
        // Tracks that run into each other, or leave no room for the car.
        let all = marks(solved);
        let widest = all.iter().map(|m| m.half).fold(10.0, f64::max) * 2.0 + v.width;
        let squares = Squares::new(&all, widest.max(20.0));
        let mut joined: HashSet<(u32, u32)> = solved.joints.iter().flat_map(|(a, b)| [(a.0, b.0), (b.0, a.0)]).collect();
        // The next but one is as near, if the piece between them is very short.
        for s in solved.pieces.iter().filter(|s| s.routes.len() == 1 && s.routes[0].length() < 70.0) {
            let by: Vec<u32> = solved.joints.iter().filter_map(|(a, b)| if a.0 == s.id { Some(b.0) } else if b.0 == s.id { Some(a.0) } else { None }).collect();
            if let [a, b] = by[..] {
                joined.extend([(a, b), (b, a)]);
            }
        }
        // Level crossings are where they should be.
        let (levels, bad) = cross::levels(solved);
        let crossed: HashSet<(u32, u32)> = levels.iter().flat_map(|l| l.rails.iter().flat_map(|r| [(l.road.id, r.0), (r.0, l.road.id)])).collect();
        let mut seen: HashSet<(usize, usize)> = HashSet::new();
        for (i, a) in all.iter().enumerate() {
            for j in squares.near(a.at.truncate()).filter(|j| *j > i) {
                let b = &all[j];
                if seen.contains(&(a.piece, b.piece)) {
                    continue;
                }
                let (p, q) = (&solved.pieces[a.piece], &solved.pieces[b.piece]);
                let flat = a.at.truncate().distance(b.at.truncate());
                let tall = size::top(&p.fields).max(size::top(&q.fields));
                let reach = a.half + b.half;
                if a.piece == b.piece {
                    let l = p.routes[a.route].length();
                    let along = (a.s - b.s).abs();
                    let along = if p.ports.is_empty() { along.min(l - along) } else { along };
                    // The two ends of a turning loop are one.
                    let back = p.routes[a.route].ends.is_some_and(|e| e[0] == e[1]) && (l - a.s - b.s).abs() < reach && a.s.min(b.s) < l / 4.0;
                    if a.route != b.route || back || along < reach * 2.5 + tall * 2.0 {
                        continue;
                    }
                } else if crossed.contains(&(p.id, q.id)) {
                    continue;
                } else if joined.contains(&(p.id, q.id)) && a.at.distance(b.at) < reach * 1.6 + 16.0 {
                    // Neighbours are close where they meet.
                    continue;
                }
                let gap = (a.at.z - b.at.z).abs();
                let level = a.up.z > 0.4 && b.up.z > 0.4;
                let touch = if level { flat < reach * 0.95 && gap < tall } else { a.at.distance(b.at) < reach.min(tall * 2.0) * 0.8 };
                let names = |k: usize| self.piece(solved.pieces[k].id).map_or(String::new(), |p| format!("{} ({})", self.name(p), p.id));
                if touch {
                    say(a.piece, if a.piece == b.piece { "It runs into itself.".into() } else { format!("It runs into {}.{}", names(b.piece), if p.fields.is_road() && q.fields.is_road() { " Roads that cross need a junction." } else { "" }) });
                } else if level && gap >= tall && gap < tall + v.height + 1.0 && flat < (reach + v.width) / 2.0 {
                    let room = gap - tall;
                    say(a.piece, format!("Only {room:.0} mm are free where {}. The car is {} mm high.", if a.piece == b.piece { "it crosses over itself".to_string() } else { format!("it crosses {}", names(b.piece)) }, tidy(v.height)));
                } else {
                    continue;
                }
                seen.insert((a.piece, b.piece));
            }
        }
        // Platforms reach out to the side, where another way may pass.
        for (i, s) in solved.pieces.iter().enumerate() {
            let Some(Kind::Station { sides, platform, .. }) = self.piece(s.id).map(|p| &p.kind) else { continue };
            let Some(r) = s.routes.first() else { continue };
            let (a, l) = (r.spots[0], r.length());
            let near = s.fields.half().max(s.fields.lanes_at()[0] + v.width / 2.0 + 1.2);
            let tall = size::top(&s.fields) + v.height;
            let hit = all.iter().find(|m| {
                let off = m.at - a.p;
                let (along, side, wide) = (off.dot(a.t), off.dot(a.left()), m.half.max(v.width / 2.0));
                let there = [1.0, -1.0].iter().any(|k| {
                    let on = *sides == Sides::Both || (*sides == Sides::Left) == (*k > 0.0);
                    on && k * side + wide > near && k * side - wide < near + platform
                });
                m.piece != i && along > 1.0 && along < l - 1.0 && there && off.dot(a.u).abs() < tall
            });
            if let Some(m) = hit {
                let id = solved.pieces[m.piece].id;
                let name = self.piece(id).map_or(String::new(), |p| self.name(p));
                say(i, format!("Its platform is in the way of {name} ({id}). Put a piece between them, or the platform on the other side."));
            }
        }
        out.extend(bad);
        out
    }

    /// Whether the car gets around bends of these radii.
    fn fits(&self, f: &Fields, side: f64, up: f64, say: &mut dyn FnMut(String)) {
        let v = &self.vehicle_on(f);
        if f.section == Section::Marble || f.is_road() {
            return;
        }
        // The middle of a stiff car cuts the corner by this much.
        let cut = |l: f64, r: f64| l * l / (8.0 * r);
        if f.section == Section::Road {
            let free = f.width - 4.0;
            if v.width + cut(v.length, side) > free + 0.01 {
                say(format!("The car needs {:.0} mm between the walls in this curve, and there are {free:.0} mm.", v.width + cut(v.length, side)));
            }
        } else if cut(v.base, side) > (f.gauge * 0.06).max(0.6) {
            let least = v.base * v.base / (8.0 * (f.gauge * 0.06).max(0.6));
            say(format!("This curve (radius {side:.0} mm) is too tight for a car with axles {} mm apart. It needs {least:.0} mm.", tidy(v.base)));
        }
        if f.lanes > 1 && v.width + 2.0 * cut(v.length, side - f.half() + f.width / 2.0).abs() > f.spacing {
            say("Cars on both lanes touch in this curve. Move the lanes apart.".into());
        }
        if cut(v.base, up) > (v.height * 0.12).max(0.8) {
            say(format!("The slope changes too quickly (radius {up:.0} mm), so the car touches the track."));
        }
    }

    /// Where supports go: evenly along the track, and clear of what is below.
    pub fn posts(&self, solved: &Solved) -> (Vec<Post>, Vec<Note>) {
        self.posts_on(solved, |_| 0.0)
    }

    /// The same on land that is not flat: how high it is under a place.
    pub fn posts_on(&self, solved: &Solved, ground: impl Fn(DVec3) -> f64) -> (Vec<Post>, Vec<Note>) {
        let (mut out, mut notes): (Vec<Post>, Vec<Note>) = (vec![], vec![]);
        if !self.supports.on {
            return (out, notes);
        }
        let all = marks(solved);
        let widest = all.iter().map(|m| m.half).fold(10.0, f64::max) + self.supports.size + 8.0;
        let squares = Squares::new(&all, widest);
        let r = self.supports.size / 2.0;
        for p in &solved.pieces {
            let (half, low) = (p.fields.half(), size::LOWEST);
            // The same track a little further down a slope is not below, but beside.
            let beside = |m: &Mark, q: &Spot, route: usize| {
                let other = &solved.pieces[m.piece];
                if other.id != p.id {
                    let fall = (q.p.z - m.at.z).abs() < 6.0 + 1.5 * m.at.truncate().distance(q.p.truncate());
                    return fall && solved.joints.iter().any(|(a, b)| (a.0, b.0) == (p.id, other.id) || (b.0, a.0) == (p.id, other.id));
                }
                let along = (m.s - q.s).abs();
                let along = if p.ports.is_empty() { along.min(p.routes[route].length() - along) } else { along };
                m.route == route && along < 2.5 * (half + r + self.vehicle.width / 2.0) || m.at.z > q.p.z - 6.0
            };
            // Whether something stands in the way of a column under this place.
            let free = |at: DVec2, q: &Spot, route: usize, top: f64, wide: f64| {
                squares.near(at).all(|j| {
                    let m = &all[j];
                    beside(m, q, route) || m.at.z > top - 1.0 || m.at.truncate().distance(at) > m.half.max(self.vehicle.width / 2.0) + wide + 1.5
                })
            };
            let holds = |s: &Spot| s.u.z > 0.55 && s.p.z - ground(s.p) > low;
            // A loop hangs from its top, with a leg on each side.
            if let (Kind::Loop { shift, .. }, Some(r_)) = (&p.kind, p.routes.first()) {
                let s = r_.spot(r_.length() / 2.0);
                let spot = Spot { p: s.p + DVec3::Z * 3.0, t: DVec3::new(-s.t.x, -s.t.y, 0.0).normalize_or(DVec3::X), u: DVec3::Z, s: s.s };
                out.push(Post { piece: p.id, index: usize::MAX, spot, apart: shift.abs() / 2.0 + half + self.vehicle_on(&p.fields).width / 2.0 + r + 4.0, ground: ground(s.p) });
            }
            let mut count = 0;
            for (route, r_) in p.routes.iter().enumerate() {
                let l = r_.length();
                if r_.spots.len() < 2 {
                    continue;
                }
                let n = (l / self.supports.every).round().max(1.0) as usize;
                let gap = l / n as f64;
                for k in 0..n {
                    let index = count;
                    count += 1;
                    let moved = self.moved.iter().find(|m| m.piece == p.id && m.index == index);
                    if moved.is_some_and(|m| m.off) {
                        continue;
                    }
                    let mid = (gap * (k as f64 + 0.5) + moved.map_or(0.0, |m| m.shift)).clamp(4.0f64.min(l / 2.0), (l - 4.0).max(l / 2.0));
                    if !holds(&r_.spot(mid)) {
                        continue;
                    }
                    // One is enough where two ways are still close together.
                    let at = r_.spot(mid).p.truncate();
                    if route > 0 && out.iter().any(|o: &Post| o.piece == p.id && o.spot.p.truncate().distance(at) < self.supports.size * 1.8 + 7.0) {
                        continue;
                    }
                    // Straight down if possible, or a little further along.
                    let tries = [0.0, 0.1, -0.1, 0.2, -0.2, 0.3, -0.3, 0.4, -0.4];
                    let tries = if moved.is_some_and(|m| m.shift != 0.0) { &tries[..1] } else { &tries[..] };
                    let spots: Vec<Spot> = tries.iter().map(|t| r_.spot((mid + t * gap).clamp(0.0, l))).filter(holds).collect();
                    let single = spots.iter().find(|s| free(s.p.truncate(), s, route, s.p.z, r + 2.0));
                    // Otherwise two legs, one on each side of the track below.
                    let sides = [1.0, 1.35, 1.8, 2.4].map(|k| half * k + r + 4.0);
                    let two = || {
                        spots.iter().find_map(|s| {
                            let side = s.left().truncate().normalize_or(DVec2::Y);
                            let at = s.p.truncate();
                            sides.iter().find(|a| [1.0, -1.0].iter().all(|k| free(at + side * *k * **a, s, route, s.p.z - 4.0, r + 2.0))).filter(|_| s.p.z - ground(s.p) > 14.0).filter(|a| {
                                // The beam between the legs has to pass over the car below.
                                let beam = s.p.z - 9.0 - s.left().z.abs() * half;
                                squares.near(at).all(|j| {
                                    let m = &all[j];
                                    let q = &solved.pieces[m.piece];
                                    let off = m.at.truncate() - at;
                                    let under = off.dot(side).abs() < **a + r + m.half && off.perp_dot(side).abs() < r + m.half;
                                    m.at.z > s.p.z - 6.0 || beside(m, s, route) || !under || m.at.z + size::top(&q.fields) + self.vehicle.height + 1.0 < beam
                                })
                            }).map(|a| (*s, *a))
                        })
                    };
                    // A road is too wide for one column.
                    let legs = |s: &Spot| {
                        let side = s.left().truncate().normalize_or(DVec2::Y) * half * 0.6;
                        let room = p.fields.is_road() && [side, -side].iter().all(|x| free(s.p.truncate() + *x, s, route, s.p.z, r + 2.0));
                        if room { half * 0.6 } else { 0.0 }
                    };
                    match single.map(|s| (*s, legs(s))).or_else(two) {
                        Some((spot, apart)) => out.push(Post { piece: p.id, index, spot, apart, ground: ground(spot.p) }),
                        None => notes.push(Note { piece: Some(p.id), text: "There is no room for one of its supports, because of the track below.".into() }),
                    }
                }
            }
        }
        (out, notes)
    }
}
