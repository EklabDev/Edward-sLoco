//! The land as the player shaped it: heights and paint on a grid of metres.
//! What track does to it lies on top, in `ground`, and is never saved.

use crate::Map;
use glam::{Vec2, Vec3};
use serde_json::{Value, json};
use std::sync::Arc;

/// Cells along the side of a chunk. Only chunks that differ from flat grass
/// are there, and copies share those that are the same.
pub const CHUNK: usize = 64;
/// How low and how high the land can be, in metres.
pub const LOWEST: f32 = -30.0;
pub const HIGHEST: f32 = 150.0;
/// The water of a new city. A hole that is deeper fills up.
const WATER: i32 = -2500;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Paint {
    Grass,
    Meadow,
    Wood,
    Sand,
    Earth,
    Rock,
    Snow,
    Paving,
}

impl Paint {
    pub const ALL: [Self; 8] = [Self::Grass, Self::Meadow, Self::Wood, Self::Sand, Self::Earth, Self::Rock, Self::Snow, Self::Paving];
}

/// Corners of cells, 64 by 64. Heights are in millimetres of the world.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chunk {
    high: Vec<i32>,
    paint: Vec<u8>,
}

impl Default for Chunk {
    fn default() -> Self {
        Self { high: vec![0; CHUNK * CHUNK], paint: vec![0; CHUNK * CHUNK] }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Way {
    /// By so many metres in the middle of the brush.
    Raise(f32),
    /// Towards its surroundings, from 0 to 1.
    Smooth(f32),
    /// Towards a height, from 0 to 1.
    Flatten(f32, f32),
    Paint(Paint),
}

/// One touch of a brush: where (x and z), how wide, and what it does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dab {
    pub at: Vec2,
    pub radius: f32,
    pub way: Way,
}

/// Two copies are the same if their chunks are.
#[derive(Clone, Debug, PartialEq)]
pub struct Land {
    size: f32,
    /// Cells along the map, and chunks along it.
    cells: usize,
    side: usize,
    pub(crate) chunks: Vec<Option<Arc<Chunk>>>,
    pub(crate) water: i32,
}

/// Where in a list of corners.
fn inside(i: usize, j: usize) -> usize {
    (j % CHUNK) * CHUNK + i % CHUNK
}

/// A height between the corners of its cell. Cells are two triangles, split
/// from their first corner to the opposite one.
pub(crate) fn between(corner: impl Fn(usize, usize) -> f32, cells: usize, u: f32, v: f32) -> f32 {
    let (u, v) = (u.clamp(0.0, cells as f32 - 1e-3), v.clamp(0.0, cells as f32 - 1e-3));
    let (i, j) = (u as usize, v as usize);
    let (x, z) = (u - i as f32, v - j as f32);
    let (a, c) = (corner(i, j), corner(i + 1, j + 1));
    if z > x {
        let b = corner(i, j + 1);
        a + z * (b - a) + x * (c - b)
    } else {
        let d = corner(i + 1, j);
        a + x * (d - a) + z * (c - d)
    }
}

impl Land {
    pub fn new(map: &Map) -> Self {
        let cells = map.size().ceil() as usize;
        let side = cells / CHUNK + 1;
        Self { size: map.size(), cells, side, chunks: vec![None; side * side], water: WATER }
    }

    pub fn cells(&self) -> usize {
        self.cells
    }
    /// Chunks along each side.
    pub fn side(&self) -> usize {
        self.side
    }
    pub fn water(&self) -> f32 {
        self.water as f32 / 1000.0
    }
    pub fn chunk(&self, x: usize, z: usize) -> Option<&Arc<Chunk>> {
        self.chunks[z * self.side + x].as_ref()
    }

    /// Where a corner is on the map, along one side.
    pub fn place(&self, i: usize) -> f32 {
        (i as f32).min(self.size) - self.size / 2.0
    }
    /// The other way around, between the corners.
    pub(crate) fn grid(&self, x: f32) -> f32 {
        x + self.size / 2.0
    }

    /// The height of a corner.
    pub fn corner(&self, i: usize, j: usize) -> f32 {
        let (i, j) = (i.min(self.cells), j.min(self.cells));
        self.chunk(i / CHUNK, j / CHUNK).map_or(0.0, |c| c.high[inside(i, j)] as f32 / 1000.0)
    }
    pub fn paint(&self, i: usize, j: usize) -> Paint {
        let (i, j) = (i.min(self.cells), j.min(self.cells));
        self.chunk(i / CHUNK, j / CHUNK).map_or(Paint::Grass, |c| Paint::ALL[c.paint[inside(i, j)] as usize])
    }

    /// The height at a place, in metres.
    pub fn height(&self, x: f32, z: f32) -> f32 {
        between(|i, j| self.corner(i, j), self.cells, self.grid(x), self.grid(z))
    }

    pub(crate) fn dab(&mut self, d: &Dab) -> Result<(), String> {
        if !(d.at.is_finite() && (0.5..=200.0).contains(&d.radius)) {
            return Err("This brush does not work.".into());
        }
        let before = self.clone();
        let range = |x: f32| {
            let g = before.grid(x);
            (g - d.radius).ceil().max(0.0) as usize..((g + d.radius).floor().min(before.cells as f32) + 1.0).max(0.0) as usize
        };
        for (z, x) in range(d.at.y).flat_map(|z| range(d.at.x).map(move |x| (z, x))) {
            let far = Vec2::new(self.place(x), self.place(z)).distance(d.at) / d.radius;
            if far >= 1.0 {
                continue;
            }
            let soft = (1.0 - far * far).powi(2);
            let old = before.corner(x, z);
            let new = match d.way {
                Way::Raise(by) => old + by * soft,
                Way::Smooth(k) => {
                    let near = [(0, 1), (2, 1), (1, 0), (1, 2), (0, 0), (2, 2), (0, 2), (2, 0)];
                    let sum: f32 = near.iter().map(|(a, b)| before.corner((x + 2 * a).saturating_sub(2), (z + 2 * b).saturating_sub(2))).sum();
                    old + (sum / 8.0 - old) * (k * soft).clamp(0.0, 1.0)
                }
                // Even up to near its edge.
                Way::Flatten(to, k) => old + (to - old) * (k * ((1.0 - far) * 4.0).min(1.0)).clamp(0.0, 1.0),
                Way::Paint(p) => {
                    if self.paint(x, z) != p {
                        self.touch(x, z).paint[inside(x, z)] = p as u8;
                    }
                    continue;
                }
            };
            let new = (new.clamp(LOWEST, HIGHEST) * 1000.0).round() as i32;
            if new != (old * 1000.0).round() as i32 {
                self.touch(x, z).high[inside(x, z)] = new;
            }
        }
        Ok(())
    }

    fn touch(&mut self, x: usize, z: usize) -> &mut Chunk {
        let k = z / CHUNK * self.side + x / CHUNK;
        Arc::make_mut(self.chunks[k].get_or_insert_default())
    }

    /// The first place where a ray meets heights like these.
    pub(crate) fn meet(from: Vec3, along: Vec3, high: impl Fn(f32, f32) -> f32) -> Option<Vec3> {
        let along = along.normalize_or_zero();
        let mut t = 0.0;
        if from.y > HIGHEST + 60.0 {
            if along.y >= 0.0 {
                return None;
            }
            t = (HIGHEST + 60.0 - from.y) / along.y;
        }
        let over = |t: f32| {
            let p = from + along * t;
            p.y - high(p.x, p.z)
        };
        let mut last = t;
        while t < 6000.0 {
            let up = over(t);
            if up <= 0.0 {
                let (mut a, mut b) = (last, t);
                for _ in 0..16 {
                    let mid = (a + b) / 2.0;
                    if over(mid) > 0.0 { a = mid } else { b = mid }
                }
                return Some(from + along * b);
            }
            if along.y >= 0.0 && from.y + along.y * t > HIGHEST + 60.0 {
                return None;
            }
            last = t;
            t += (up * 0.5).clamp(0.4, 20.0);
        }
        None
    }

    // ---- Files ----

    pub(crate) fn save(&self) -> Value {
        let chunks: serde_json::Map<String, Value> = self.chunks.iter().enumerate().filter_map(|(k, c)| Some((format!("{},{}", k % self.side, k / self.side), Value::from(c.as_ref()?.pack())))).collect();
        json!({ "water": self.water(), "chunks": chunks })
    }

    pub(crate) fn load(map: &Map, from: &Value) -> Result<Self, String> {
        let mut land = Self::new(map);
        if from.is_null() {
            return Ok(land);
        }
        let bad = "The land in this file cannot be read.";
        land.set_water(from["water"].as_f64().ok_or(bad)? as f32)?;
        for (at, c) in from["chunks"].as_object().ok_or(bad)? {
            let (x, z) = at.split_once(',').and_then(|(x, z)| Some((x.parse::<usize>().ok()?, z.parse::<usize>().ok()?))).ok_or(bad)?;
            if x >= land.side || z >= land.side {
                return Err(bad.into());
            }
            land.chunks[z * land.side + x] = Some(Arc::new(c.as_str().and_then(Chunk::unpack).ok_or(bad)?));
        }
        Ok(land)
    }

    pub(crate) fn set_water(&mut self, to: f32) -> Result<(), String> {
        if !(LOWEST..=HIGHEST).contains(&to) {
            return Err(format!("Water can be between {LOWEST} and {HIGHEST} m."));
        }
        self.water = (to * 1000.0).round() as i32;
        Ok(())
    }
}

const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

impl Chunk {
    /// As text: how much each corner differs from the one before it. Even land
    /// takes nearly nothing.
    fn pack(&self) -> String {
        let mut bytes: Vec<u8> = vec![];
        let mut number = |mut n: u32| loop {
            bytes.push((n & 127) as u8 | if n > 127 { 128 } else { 0 });
            n >>= 7;
            if n == 0 {
                break;
            }
        };
        let mut list = |all: &mut dyn Iterator<Item = i32>| {
            let (mut last, mut same) = (0, 0u32);
            for h in all {
                let d = h - last;
                last = h;
                if d == 0 {
                    same += 1;
                    continue;
                }
                if same > 0 {
                    number(0);
                    number(same);
                    same = 0;
                }
                number(((d << 1) ^ (d >> 31)) as u32);
            }
            if same > 0 {
                number(0);
                number(same);
            }
        };
        list(&mut self.high.iter().copied());
        list(&mut self.paint.iter().map(|p| *p as i32));
        let mut out = String::new();
        for c in bytes.chunks(3) {
            let n = (0..3).fold(0u32, |n, i| n << 8 | c.get(i).copied().unwrap_or(0) as u32);
            (0..=c.len()).for_each(|i| out.push(LETTERS[(n >> (18 - 6 * i)) as usize & 63] as char));
        }
        out
    }

    fn unpack(text: &str) -> Option<Self> {
        let mut bytes = vec![];
        for c in text.as_bytes().chunks(4) {
            let mut n = 0u32;
            for i in 0..4 {
                n = n << 6 | c.get(i).map_or(Some(0), |l| LETTERS.iter().position(|k| k == l))? as u32;
            }
            bytes.extend((0..c.len().saturating_sub(1)).map(|i| (n >> (16 - 8 * i)) as u8));
        }
        let mut bytes = bytes.into_iter();
        let mut number = || {
            let (mut n, mut by) = (0u32, 0);
            loop {
                let b = bytes.next()?;
                n |= ((b & 127) as u32).checked_shl(by)?;
                by += 7;
                if b < 128 {
                    return Some(n);
                }
            }
        };
        let mut list = |low: i32, high: i32| {
            let (mut out, mut last) = (vec![], 0i32);
            while out.len() < CHUNK * CHUNK {
                match number()? {
                    0 => {
                        let n = number()? as usize;
                        if n == 0 || out.len() + n > CHUNK * CHUNK {
                            return None;
                        }
                        out.extend(std::iter::repeat_n(last, n));
                    }
                    d => {
                        last = last.checked_add((d >> 1) as i32 ^ -((d & 1) as i32))?;
                        if !(low..=high).contains(&last) {
                            return None;
                        }
                        out.push(last);
                    }
                }
            }
            Some(out)
        };
        let high = list(LOWEST as i32 * 1000, HIGHEST as i32 * 1000)?;
        let paint = list(0, Paint::ALL.len() as i32 - 1)?.into_iter().map(|p| p as u8).collect();
        Some(Self { high, paint })
    }

    /// The lowest and the highest corner, in metres.
    pub(crate) fn range(&self) -> [f32; 2] {
        let (low, high) = self.high.iter().fold((i32::MAX, i32::MIN), |(a, b), h| (a.min(*h), b.max(*h)));
        [low as f32 / 1000.0, high as f32 / 1000.0]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn land() -> Land {
        let mut l = Land::new(&Map::new(300.0).unwrap());
        for (x, z, r, way) in [(10.0, -20.0, 40.0, Way::Raise(17.3)), (-149.0, 150.0, 30.0, Way::Raise(-50.0)), (15.0, -20.0, 25.0, Way::Paint(Paint::Rock)), (0.0, 0.0, 20.0, Way::Smooth(0.7))] {
            l.dab(&Dab { at: Vec2::new(x, z), radius: r, way }).unwrap();
        }
        l
    }

    #[test]
    fn brushes_do_what_they_say() {
        let mut l = land();
        assert!((l.height(10.0, -20.0) - 17.0).abs() < 0.6 && l.height(100.0, 100.0) == 0.0);
        assert_eq!(l.height(-150.0, 150.0), LOWEST);
        assert_eq!((l.paint(165, 130), l.paint(0, 0)), (Paint::Rock, Paint::Grass));
        l.dab(&Dab { at: Vec2::new(10.0, -20.0), radius: 20.0, way: Way::Flatten(5.0, 1.0) }).unwrap();
        assert!((l.height(14.0, -14.0) - 5.0).abs() < 1e-3);
        assert!(l.dab(&Dab { at: Vec2::NAN, radius: 20.0, way: Way::Raise(1.0) }).is_err());
        // Far outside is fine, and changes nothing.
        let same = l.clone();
        l.dab(&Dab { at: Vec2::splat(900.0), radius: 20.0, way: Way::Raise(1.0) }).unwrap();
        assert!(l == same);
    }

    #[test]
    fn land_comes_back_from_a_file() {
        let l = land();
        let map = Map::new(300.0).unwrap();
        let text = l.save().to_string();
        assert!(Land::load(&map, &serde_json::from_str(&text).unwrap()).unwrap() == l);
        assert!(Land::load(&map, &Value::Null).unwrap() == Land::new(&map));
        // Damaged files are refused, and never more than that.
        let c = l.chunk(2, 2).unwrap().pack();
        assert!(Chunk::unpack(&c[..c.len() / 2]).is_none() && Chunk::unpack("").is_none() && Chunk::unpack("%%%%").is_none());
        for i in (0..c.len()).step_by(7) {
            let mut bad = c.clone().into_bytes();
            bad[i] = b'/';
            _ = Chunk::unpack(std::str::from_utf8(&bad).unwrap());
        }
    }

    #[test]
    fn rays_meet_the_land() {
        let l = land();
        let hit = Land::meet(Vec3::new(10.0, 300.0, -20.0), Vec3::NEG_Y, |x, z| l.height(x, z)).unwrap();
        assert!((hit.y - l.height(10.0, -20.0)).abs() < 0.01);
        // Against the side of the hill.
        let hit = Land::meet(Vec3::new(-100.0, 8.0, -20.0), Vec3::X, |x, z| l.height(x, z)).unwrap();
        assert!((l.height(hit.x, hit.z) - 8.0).abs() < 0.05 && hit.x < 10.0);
        assert!(Land::meet(Vec3::Y * 10.0, Vec3::Y, |_, _| 0.0).is_none());
    }
}
