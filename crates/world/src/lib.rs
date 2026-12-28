//! The world that the player builds: the map, its scale, and the city on it.
//! Knows nothing about windows or graphics.

mod bridge;
pub mod build;
pub mod city;
mod clip;
mod deck;
pub mod ground;
pub mod land;
pub mod models;
mod nets;
pub mod save;
pub mod splice;
mod stroke;

pub use build::{Design, Prop, Thing, What};
pub use city::{limit, Berth, City, MOST_CARS, Command, Laid, On, Put, Stock, Survey, Switches, Turned};
pub use clip::{Blueprint, Clip};
pub use ground::{Ground, Wish};
pub use land::{Dab, Land, Paint, Way};
pub use splice::Splice;
pub use stroke::stroke;
use glam::{DVec3, Vec3};

/// Metres in the world for one millimetre of track. Track is a 1:87 model with
/// z up, and the world is in metres with y up. Nothing else may convert.
pub const SCALE: f64 = 0.087;

/// A place or a direction of track, in the world.
pub fn to_world(p: DVec3) -> Vec3 {
    (DVec3::new(p.x, p.z, -p.y) * SCALE).as_vec3()
}

/// A place in the world, as track sees it.
pub fn to_track(p: Vec3) -> DVec3 {
    let p = p.as_dvec3() / SCALE;
    DVec3::new(p.x, -p.z, p.y)
}

/// The land that can be built on: a square around the origin.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Map {
    size: f32,
}

impl Map {
    pub const SMALLEST: f32 = 250.0;
    pub const LARGEST: f32 = 2000.0;

    /// With sides of so many metres.
    pub fn new(size: f32) -> Result<Self, String> {
        if (Self::SMALLEST..=Self::LARGEST).contains(&size) {
            Ok(Self { size })
        } else {
            Err(format!("A map must be between {} and {} m wide.", Self::SMALLEST, Self::LARGEST))
        }
    }

    pub fn size(&self) -> f32 {
        self.size
    }

    /// Whether a place is on the map, no matter how high.
    pub fn holds(&self, p: Vec3) -> bool {
        p.x.abs() <= self.size / 2.0 && p.z.abs() <= self.size / 2.0
    }
}

impl Default for Map {
    fn default() -> Self {
        Self { size: 1000.0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn track_and_world_agree() {
        // Model track is as wide as real track.
        assert!((to_world(DVec3::X * 16.5).x - 1.4355).abs() < 1e-6);
        // Up is up, and left of the way ahead stays left.
        assert!(to_world(DVec3::Z).y > 0.0);
        let (ahead, left, up) = (to_world(DVec3::X), to_world(DVec3::Y), to_world(DVec3::Z));
        assert!(ahead.cross(left).normalize().dot(up.normalize()) > 0.999);
        let p = DVec3::new(1200.0, -340.0, 56.0);
        assert!(to_track(to_world(p)).distance(p) < 0.01);
    }

    #[test]
    fn the_map_has_an_edge() {
        let m = Map::default();
        assert!(m.holds(Vec3::new(500.0, 80.0, -500.0)) && !m.holds(Vec3::new(500.1, 0.0, 0.0)));
        assert!(Map::new(2000.0).is_ok() && Map::new(2001.0).is_err() && Map::new(f32::NAN).is_err());
    }
}
