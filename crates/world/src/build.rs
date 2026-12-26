//! What stands on the land besides track: buildings, trees and street
//! furniture. A building is made of parts on a grid. Its front is towards -y.

use glam::DVec3;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

use crate::SCALE;

/// How wide a cell of the grid and how high a storey is, in metres.
pub const CELL: f64 = 2.0;
pub const STOREY: f64 = 3.0;
/// Cells go from -WIDE to WIDE, and storeys from 0.
pub const WIDE: i8 = 10;
pub const HIGH: i8 = 15;

/// Colours for buildings.
pub const PAINTS: [(&str, [f32; 3]); 16] = [
    ("White", [0.95, 0.94, 0.9]),
    ("Cream", [0.95, 0.87, 0.7]),
    ("Sand", [0.84, 0.72, 0.53]),
    ("Yellow", [0.96, 0.78, 0.32]),
    ("Orange", [0.93, 0.54, 0.25]),
    ("Brick", [0.7, 0.33, 0.24]),
    ("Red", [0.8, 0.2, 0.17]),
    ("Pink", [0.94, 0.66, 0.68]),
    ("Lilac", [0.64, 0.56, 0.78]),
    ("Blue", [0.24, 0.42, 0.68]),
    ("Sky", [0.6, 0.79, 0.9]),
    ("Teal", [0.2, 0.55, 0.54]),
    ("Green", [0.42, 0.62, 0.38]),
    ("Brown", [0.42, 0.28, 0.19]),
    ("Grey", [0.62, 0.63, 0.64]),
    ("Dark", [0.24, 0.26, 0.3]),
];

/// A colour by its name, for what is made here.
const fn paint(name: &str) -> u8 {
    let mut i = 0;
    while i < PAINTS.len() {
        let (a, b) = (PAINTS[i].0.as_bytes(), name.as_bytes());
        let mut k = 0;
        while k < a.len() && k < b.len() && a[k] == b[k] {
            k += 1;
        }
        if k == a.len() && k == b.len() {
            return i as u8;
        }
        i += 1;
    }
    panic!("there is no such colour")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Piece {
    Wall,
    Window,
    Shop,
    Door,
    Gate,
    Arch,
    Fence,
    Block,
    Pillar,
    Stairs,
    Chimney,
    Floor,
    Hip,
    Gable,
    Flat,
}

/// Where in a cell a part belongs. There is one of each at most.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Place {
    Floor,
    /// On a line of the grid.
    Edge,
    Inside,
    /// On top of the storey.
    Roof,
}

impl Piece {
    pub const ALL: [Self; 15] = [Self::Wall, Self::Window, Self::Shop, Self::Door, Self::Gate, Self::Arch, Self::Fence, Self::Floor, Self::Block, Self::Pillar, Self::Stairs, Self::Chimney, Self::Hip, Self::Gable, Self::Flat];

    pub fn name(self) -> &'static str {
        match self {
            Self::Wall => "Wall",
            Self::Window => "Window",
            Self::Shop => "Shop window",
            Self::Door => "Door",
            Self::Gate => "Garage door",
            Self::Arch => "Arch",
            Self::Fence => "Fence",
            Self::Block => "Block",
            Self::Pillar => "Pillar",
            Self::Stairs => "Stairs",
            Self::Chimney => "Chimney",
            Self::Floor => "Floor",
            Self::Hip => "Roof",
            Self::Gable => "Gable roof",
            Self::Flat => "Flat roof",
        }
    }
    pub fn place(self) -> Place {
        match self {
            Self::Wall | Self::Window | Self::Shop | Self::Door | Self::Gate | Self::Arch | Self::Fence => Place::Edge,
            Self::Block | Self::Pillar | Self::Stairs | Self::Chimney => Place::Inside,
            Self::Floor => Place::Floor,
            Self::Hip | Self::Gable | Self::Flat => Place::Roof,
        }
    }
}

/// How a part is saved: short, because a building has many.
type Raw = (Piece, i8, i8, i8, u8, u8, u8);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(from = "Raw", into = "Raw")]
pub struct Part {
    pub piece: Piece,
    /// Its cell, and its storey.
    pub at: [i8; 3],
    /// In quarters. On a line of the grid, 0 is along x and 1 along y.
    pub turn: u8,
    pub color: u8,
    /// The colour of window frames, doors and the walls under a gable.
    pub trim: u8,
}

impl From<Raw> for Part {
    fn from((piece, x, y, z, turn, color, trim): Raw) -> Self {
        Self { piece, at: [x, y, z], turn, color, trim }
    }
}
impl From<Part> for Raw {
    fn from(p: Part) -> Self {
        (p.piece, p.at[0], p.at[1], p.at[2], p.turn, p.color, p.trim)
    }
}

/// What tells two places for a part apart.
pub type Slot = (i8, Place, i8, i8, u8);

impl Part {
    pub fn slot(&self) -> Slot {
        let place = self.piece.place();
        (self.at[2], place, self.at[0], self.at[1], if place == Place::Edge { self.turn % 2 } else { 0 })
    }
    /// The box around it, in metres.
    pub fn around(&self) -> [DVec3; 2] {
        let low = DVec3::new(self.at[0] as f64 * CELL, self.at[1] as f64 * CELL, self.at[2] as f64 * STOREY);
        let cell = |z: [f64; 2]| [low + DVec3::Z * z[0], low + DVec3::new(CELL, CELL, z[1])];
        let high = if self.piece == Piece::Fence { 1.1 } else { STOREY };
        match self.piece.place() {
            Place::Edge if self.turn.is_multiple_of(2) => [low - DVec3::Y * 0.15, low + DVec3::new(CELL, 0.15, high)],
            Place::Edge => [low - DVec3::X * 0.15, low + DVec3::new(0.15, CELL, high)],
            Place::Floor => cell([-0.1, 0.1]),
            Place::Inside if self.piece == Piece::Chimney => [low + DVec3::new(0.6, 0.6, 0.0), low + DVec3::new(1.4, 1.4, STOREY)],
            Place::Inside => cell([0.0, STOREY]),
            Place::Roof => cell([STOREY, STOREY + 0.6]),
        }
    }
}

/// How a building looks. Many can share one.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Design {
    pub name: String,
    /// In the order of their slots, one for each.
    parts: Vec<Part>,
}

impl Design {
    pub fn parts(&self) -> &[Part] {
        &self.parts
    }
    pub fn get(&self, slot: Slot) -> Option<&Part> {
        self.parts.binary_search_by_key(&slot, Part::slot).ok().map(|i| &self.parts[i])
    }
    /// Puts a part where it belongs, in the place of what was there. Off the
    /// grid, nothing happens.
    pub fn put(&mut self, p: Part) {
        if !inside(&p) {
            return;
        }
        match self.parts.binary_search_by_key(&p.slot(), Part::slot) {
            Ok(i) => self.parts[i] = p,
            Err(i) => self.parts.insert(i, p),
        }
    }
    pub fn take(&mut self, slot: Slot) {
        if let Ok(i) = self.parts.binary_search_by_key(&slot, Part::slot) {
            self.parts.remove(i);
        }
    }

    /// Without what is above a storey, and with or without the roof on it.
    pub fn below(&self, level: i8, roofs: bool) -> Self {
        let shown = |p: &&Part| p.at[2] < level || p.at[2] == level && (roofs || p.piece.place() != Place::Roof);
        Self { name: self.name.clone(), parts: self.parts.iter().filter(shown).copied().collect() }
    }

    /// Files can hold anything.
    pub fn check(&mut self) -> Result<(), String> {
        if self.parts.iter().any(|p| !inside(p) || p.turn > 3 || p.color as usize >= PAINTS.len() || p.trim as usize >= PAINTS.len()) {
            return Err(format!("The building \"{}\" has parts that do not belong into one.", self.name));
        }
        self.parts.sort_by_key(Part::slot);
        self.parts.dedup_by_key(|p| p.slot());
        if self.parts.is_empty() { Err("There is a building without any parts.".into()) } else { Ok(()) }
    }

    /// The box around everything, in metres.
    pub fn around(&self) -> [DVec3; 2] {
        let all = self.parts.iter().map(Part::around).reduce(|a, b| [a[0].min(b[0]), a[1].max(b[1])]);
        all.unwrap_or([DVec3::ZERO; 2])
    }

    /// Everything in a colour that fits, all cells between two: a floor with
    /// walls around it.
    pub fn room(&mut self, a: [i8; 2], b: [i8; 2], level: i8, color: u8, trim: u8) {
        let ([x0, y0], [x1, y1]) = ([a[0].min(b[0]), a[1].min(b[1])], [a[0].max(b[0]), a[1].max(b[1])]);
        let mut put = |piece, x, y, turn, color| self.put(Part { piece, at: [x, y, level], turn, color, trim });
        for x in x0..=x1 {
            (y0..=y1).for_each(|y| put(Piece::Floor, x, y, 0, paint("Sand")));
            [y0, y1 + 1].into_iter().for_each(|y| put(Piece::Wall, x, y, 0, color));
        }
        for y in y0..=y1 {
            [x0, x1 + 1].into_iter().for_each(|x| put(Piece::Wall, x, y, 1, color));
        }
    }
}

fn inside(p: &Part) -> bool {
    // Lines of the grid go one further than its cells.
    let [x, y] = if p.piece.place() == Place::Edge { [(p.turn % 2) as i8, 1 - (p.turn % 2) as i8] } else { [0, 0] };
    (-WIDE..WIDE + x).contains(&p.at[0]) && (-WIDE..WIDE + y).contains(&p.at[1]) && (0..HIGH).contains(&p.at[2])
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Prop {
    Oak,
    Birch,
    Pine,
    Bush,
    Flowers,
    Rock,
    Lamp,
    Bench,
    Bin,
    Sign,
    Shelter,
    Fountain,
}

impl Prop {
    pub const ALL: [Self; 12] = [Self::Oak, Self::Birch, Self::Pine, Self::Bush, Self::Flowers, Self::Rock, Self::Lamp, Self::Bench, Self::Bin, Self::Sign, Self::Shelter, Self::Fountain];

    pub fn name(self) -> &'static str {
        match self {
            Self::Oak => "Oak",
            Self::Birch => "Birch",
            Self::Pine => "Pine",
            Self::Bush => "Bush",
            Self::Flowers => "Flowers",
            Self::Rock => "Rock",
            Self::Lamp => "Street lamp",
            Self::Bench => "Bench",
            Self::Bin => "Bin",
            Self::Sign => "Road sign",
            Self::Shelter => "Bus shelter",
            Self::Fountain => "Fountain",
        }
    }
    /// Half its size along x and y, and its height, in metres.
    pub fn size(self) -> DVec3 {
        let [x, y, z] = match self {
            Self::Oak => [2.6, 2.6, 8.0],
            Self::Birch => [1.7, 1.7, 8.5],
            Self::Pine => [1.8, 1.8, 9.5],
            Self::Bush => [0.8, 0.8, 1.2],
            Self::Flowers => [1.0, 0.5, 0.5],
            Self::Rock => [0.9, 0.7, 0.9],
            Self::Lamp => [0.3, 0.3, 5.6],
            Self::Bench => [0.9, 0.35, 0.9],
            Self::Bin => [0.3, 0.3, 1.0],
            Self::Sign => [0.35, 0.1, 2.6],
            Self::Shelter => [1.9, 0.7, 2.6],
            Self::Fountain => [2.4, 2.4, 2.2],
        };
        DVec3::new(x, y, z)
    }
    /// Grows, so no two look the same.
    pub fn grows(self) -> bool {
        matches!(self, Self::Oak | Self::Birch | Self::Pine | Self::Bush | Self::Rock)
    }
    /// Belongs on a pavement.
    pub fn of_street(self) -> bool {
        matches!(self, Self::Lamp | Self::Bench | Self::Bin | Self::Sign | Self::Shelter)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum What {
    Prop(Prop),
    House(Arc<Design>),
}

/// Something that stands on the land. It is always as high as the land is.
#[derive(Clone, Debug, PartialEq)]
pub struct Thing {
    /// Counted together with the pieces of track.
    pub id: u32,
    pub what: What,
    /// In millimetres of track, like everything on the map.
    pub at: DVec3,
    /// In degrees, against the clock.
    pub yaw: f64,
}

impl Thing {
    pub fn name(&self) -> &str {
        match &self.what {
            What::Prop(p) => p.name(),
            What::House(d) => &d.name,
        }
    }
    /// The box around it as if it stood at the origin, in metres.
    pub fn around(&self) -> [DVec3; 2] {
        match &self.what {
            What::House(d) => d.around(),
            What::Prop(p) => {
                let s = p.size();
                [DVec3::new(-s.x, -s.y, 0.0), s]
            }
        }
    }
    /// A place of its own, in metres, as a place of track.
    pub fn place(&self, p: DVec3) -> DVec3 {
        self.at + track::turn(p / SCALE, self.yaw)
    }
    /// The corners of the ground that it covers.
    pub fn corners(&self) -> [DVec3; 4] {
        let [a, b] = self.around();
        [(a.x, a.y), (b.x, a.y), (b.x, b.y), (a.x, b.y)].map(|(x, y)| self.place(DVec3::new(x, y, 0.0)))
    }
    /// Places all over the ground that it covers. Things that are small have one.
    pub fn ground(&self) -> impl Iterator<Item = DVec3> + '_ {
        let [a, b] = if let What::House(_) = self.what { self.around() } else { [DVec3::ZERO; 2] };
        let n = |l: f64| (l / 4.0).ceil().max(0.0) as usize;
        let (nx, ny) = (n(b.x - a.x), n(b.y - a.y));
        let at = move |i: usize, n: usize, a: f64, b: f64| a + (b - a) * i as f64 / n.max(1) as f64;
        (0..=nx).flat_map(move |i| (0..=ny).map(move |k| (i, k))).map(move |(i, k)| self.place(DVec3::new(at(i, nx, a.x, b.x), at(k, ny, a.y, b.y), 0.0)))
    }
}

// ---- Ready-made buildings ----

/// What the toolbox has, by shelf: homes first, then the others.
pub fn ready() -> [Vec<Design>; 2] {
    let c = paint;
    let homes = vec![
        house("Cottage", [4, 3, 1], c("Cream"), c("Green"), Piece::Hip, c("Brick")),
        house("House", [4, 4, 2], c("White"), c("Blue"), Piece::Gable, c("Red")),
        house("Row house", [3, 4, 2], c("Brick"), c("White"), Piece::Gable, c("Dark")),
        house("Town house", [4, 4, 3], c("Yellow"), c("White"), Piece::Hip, c("Teal")),
        villa(),
        blocks("Flats", [8, 5, 4], c("Sky"), c("White"), Piece::Window),
    ];
    let others = vec![
        shop("Bakery", c("Pink"), c("Brown")),
        shop("Corner shop", c("Cream"), c("Teal")),
        blocks("Office tower", [6, 6, 10], c("Grey"), c("Dark"), Piece::Shop),
        blocks("School", [10, 5, 2], c("Orange"), c("White"), Piece::Window),
        garage(),
        barn(),
        church(),
        factory(),
    ];
    [homes, others]
}

struct Maker(Design);

impl Maker {
    fn new(name: &str) -> Self {
        Self(Design { name: name.into(), parts: vec![] })
    }
    fn put(&mut self, piece: Piece, at: [i8; 3], turn: u8, color: u8, trim: u8) {
        self.0.put(Part { piece, at, turn, color, trim });
    }
    #[allow(clippy::too_many_arguments)]
    fn roof(&mut self, a: [i8; 2], b: [i8; 2], level: i8, piece: Piece, turn: u8, color: u8, trim: u8) {
        for (x, y) in (a[0]..=b[0]).flat_map(|x| (a[1]..=b[1]).map(move |y| (x, y))) {
            self.put(piece, [x, y, level], turn, color, trim);
        }
    }
    /// Windows in the walls around some cells, except for corners that would be crowded.
    #[allow(clippy::too_many_arguments)]
    fn windows(&mut self, a: [i8; 2], b: [i8; 2], level: i8, piece: Piece, all: bool, color: u8, trim: u8) {
        for x in a[0]..=b[0] {
            if all || (x - a[0]) % 2 == (b[0] - a[0]) % 2 || x == a[0] {
                [a[1], b[1] + 1].into_iter().for_each(|y| self.put(piece, [x, y, level], 0, color, trim));
            }
        }
        for y in a[1]..=b[1] {
            if all || (y - a[1]) % 2 == 1 {
                [a[0], b[0] + 1].into_iter().for_each(|x| self.put(piece, [x, y, level], 1, color, trim));
            }
        }
    }
}

/// So many cells wide and deep, around the middle.
fn span(w: i8, d: i8) -> ([i8; 2], [i8; 2]) {
    ([-(w / 2), -(d / 2)], [w - w / 2 - 1, d - d / 2 - 1])
}

fn house(name: &str, [w, d, high]: [i8; 3], color: u8, trim: u8, roof: Piece, tiles: u8) -> Design {
    let mut m = Maker::new(name);
    let (a, b) = span(w, d);
    for l in 0..high {
        m.0.room(a, b, l, color, trim);
        m.windows(a, b, l, Piece::Window, false, color, trim);
    }
    m.put(Piece::Door, [a[0] + 1, a[1], 0], 0, color, trim);
    m.roof(a, b, high - 1, roof, 0, tiles, color);
    m.put(Piece::Chimney, [b[0], b[1], high], 0, paint("Brick"), paint("Dark"));
    m.0
}

fn villa() -> Design {
    let (color, trim, tiles) = (paint("White"), paint("Teal"), paint("Brown"));
    let mut m = Maker::new("Villa");
    for (a, b) in [([-4, -1], [2, 2]), ([0, -3], [2, 2])] {
        m.0.room(a, b, 0, color, trim);
        m.roof(a, b, 0, Piece::Hip, 0, tiles, color);
    }
    // Where the two parts meet there is no wall.
    (-1..=2).for_each(|y| m.0.take((0, Place::Edge, 0, y, 1)));
    (0..=2).for_each(|x| m.0.take((0, Place::Edge, x, -1, 0)));
    for (x, y, t) in [(-4, 0, 1), (3, -2, 1), (3, 1, 1), (-3, 3, 0), (-1, 3, 0), (1, 3, 0), (-1, -1, 0)] {
        m.put(Piece::Window, [x, y, 0], t, color, trim);
    }
    m.put(Piece::Shop, [1, -3, 0], 0, color, trim);
    m.put(Piece::Door, [-3, -1, 0], 0, color, trim);
    m.put(Piece::Chimney, [-3, 1, 1], 0, paint("Brick"), paint("Dark"));
    m.0
}

/// Storeys that are all the same, with a flat roof.
fn blocks(name: &str, [w, d, high]: [i8; 3], color: u8, trim: u8, window: Piece) -> Design {
    let mut m = Maker::new(name);
    let (a, b) = span(w, d);
    for l in 0..high {
        m.0.room(a, b, l, color, trim);
        m.windows(a, b, l, window, true, color, trim);
    }
    m.put(Piece::Door, [-1, a[1], 0], 0, color, trim);
    m.put(Piece::Door, [0, a[1], 0], 0, color, trim);
    m.roof(a, b, high - 1, Piece::Flat, 0, paint("Grey"), color);
    m.0
}

fn shop(name: &str, color: u8, trim: u8) -> Design {
    let mut m = Maker::new(name);
    let (a, b) = span(4, 4);
    for l in 0..2 {
        m.0.room(a, b, l, color, trim);
        m.windows(a, b, l, Piece::Window, false, color, trim);
    }
    (a[0]..=b[0]).for_each(|x| m.put(Piece::Shop, [x, a[1], 0], 0, color, trim));
    m.put(Piece::Door, [0, a[1], 0], 0, color, trim);
    m.roof(a, b, 1, Piece::Flat, 0, trim, color);
    m.0
}

fn garage() -> Design {
    let (color, trim) = (paint("Grey"), paint("Red"));
    let mut m = Maker::new("Garage");
    let (a, b) = span(4, 3);
    m.0.room(a, b, 0, color, trim);
    [-2, -1, 1].into_iter().for_each(|x| m.put(Piece::Gate, [x, a[1], 0], 0, color, trim));
    m.put(Piece::Door, [0, a[1], 0], 0, color, trim);
    m.roof(a, b, 0, Piece::Flat, 0, paint("Dark"), color);
    m.0
}

fn barn() -> Design {
    let (color, trim) = (paint("Red"), paint("White"));
    let mut m = Maker::new("Barn");
    let (a, b) = span(4, 7);
    m.0.room(a, b, 0, color, trim);
    [-1, 0].into_iter().for_each(|x| m.put(Piece::Gate, [x, a[1], 0], 0, color, trim));
    [-2, 0, 2].into_iter().for_each(|y| [a[0], b[0] + 1].into_iter().for_each(|x| m.put(Piece::Window, [x, y, 0], 1, color, trim)));
    m.roof(a, b, 0, Piece::Gable, 1, paint("Dark"), color);
    m.0
}

fn church() -> Design {
    let (color, trim, tiles) = (paint("White"), paint("Brown"), paint("Teal"));
    let mut m = Maker::new("Church");
    let (a, b) = ([-2, -2], [1, 5]);
    for l in 0..2 {
        m.0.room(a, b, l, color, trim);
        [-1, 1, 3, 5].into_iter().for_each(|y| [a[0], b[0] + 1].into_iter().for_each(|x| m.put(Piece::Window, [x, y, l], 1, color, trim)));
    }
    m.roof(a, b, 1, Piece::Gable, 1, tiles, color);
    // The tower.
    let (a, b) = ([-1, -4], [0, -3]);
    for l in 0..5 {
        m.0.room(a, b, l, color, trim);
    }
    m.put(Piece::Door, [-1, -4, 0], 0, color, trim);
    m.put(Piece::Door, [0, -4, 0], 0, color, trim);
    for (x, y, t) in [(-1, -4, 0), (0, -4, 0), (-1, -2, 0), (0, -2, 0), (-1, -4, 1), (-1, -3, 1), (1, -4, 1), (1, -3, 1)] {
        m.put(Piece::Arch, [x, y, 4], t, color, trim);
    }
    m.roof(a, b, 4, Piece::Hip, 0, tiles, color);
    m.0
}

fn factory() -> Design {
    let (color, trim) = (paint("Brick"), paint("Dark"));
    let mut m = Maker::new("Factory");
    let (a, b) = span(10, 6);
    for l in 0..2 {
        m.0.room(a, b, l, color, trim);
        m.windows(a, b, l, Piece::Window, l == 1, color, trim);
    }
    [-3, -2, 1, 2].into_iter().for_each(|x| m.put(Piece::Gate, [x, a[1], 0], 0, color, trim));
    m.put(Piece::Door, [0, a[1], 0], 0, color, trim);
    // Three roofs in a row, and flat between them.
    m.roof(a, b, 1, Piece::Flat, 0, paint("Grey"), color);
    for x in [-5, -1, 3] {
        m.roof([x, a[1]], [x + 1, b[1]], 1, Piece::Gable, 1, paint("Grey"), color);
    }
    (2..5).for_each(|l| m.put(Piece::Chimney, [-2, b[1], l], 0, color, trim));
    m.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ready_made_buildings_are_sound() {
        let all: Vec<Design> = ready().into_iter().flatten().collect();
        assert!(all.len() >= 12);
        for d in &all {
            let mut e = d.clone();
            e.check().unwrap();
            assert_eq!(*d, e, "{}", d.name);
            let doors = d.parts.iter().filter(|p| matches!(p.piece, Piece::Door | Piece::Gate)).count();
            assert!(doors > 0 && d.parts.iter().any(|p| p.piece.place() == Place::Roof), "{}", d.name);
            // The door is on the front.
            let front = d.parts.iter().filter(|p| p.piece.place() == Place::Edge && p.turn == 0).map(|p| p.at[1]).min();
            assert!(d.parts.iter().any(|p| p.piece == Piece::Door && Some(p.at[1]) <= front.map(|f| f + 3)) || d.name == "Barn", "{}", d.name);
            assert_eq!(all.iter().filter(|o| o.name == d.name).count(), 1);
        }
    }

    #[test]
    fn a_place_holds_one_part() {
        let mut d = Design::default();
        let wall = Part { piece: Piece::Wall, at: [1, 2, 0], turn: 0, color: 1, trim: 0 };
        d.put(wall);
        d.put(Part { piece: Piece::Window, turn: 2, ..wall });
        assert_eq!((d.parts.len(), d.parts[0].piece), (1, Piece::Window));
        // The other line of the same cell, its floor, and off the grid.
        d.put(Part { turn: 1, ..wall });
        d.put(Part { piece: Piece::Floor, ..wall });
        d.put(Part { at: [WIDE + 1, 0, 0], ..wall });
        assert_eq!(d.parts.len(), 3);
        d.take(wall.slot());
        assert!(d.get(wall.slot()).is_none() && d.parts.len() == 2);
        let text = serde_json::to_string(&d).unwrap();
        assert_eq!(serde_json::from_str::<Design>(&text).unwrap(), d);
        assert!(serde_json::from_str::<Design>(&text.replace("[\"Wall\",1", "[\"Wall\",99")).unwrap().check().is_err());
    }
}
