//! Meshes put together from simple coloured shapes, in millimetres of track:
//! x ahead, y to the left, z up.

use bevy::asset::RenderAssetUsages;
use bevy::math::{DVec2, DVec3};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use std::f64::consts::TAU;
use crate::kit::color;
use track::Fields;
use track::skin::{Part, Skin};

/// A direction of track, in the world.
pub fn direction(d: DVec3) -> Vec3 {
    world::to_world(d).normalize_or(Vec3::Y)
}

fn mesh(at: Vec<Vec3>, normals: Vec<Vec3>, colors: Vec<[f32; 4]>, tris: Vec<u32>) -> Mesh {
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, at)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
        .with_inserted_indices(Indices::U32(tris))
}

fn linear(c: Color) -> [f32; 4] {
    c.to_linear().to_f32_array()
}

/// The mesh of a piece of track, standing where `skin.from` is. Without
/// fields, it is white and takes the colour of its material.
pub fn track(skin: &Skin, fields: Option<&Fields>) -> Mesh {
    let of = |i: usize| fields.map_or(Color::WHITE, |f| color(f.colors[i]));
    let color = |p: &Part| {
        linear(match p {
            Part::Bed => of(0),
            Part::Rail => of(1),
            Part::Tie => of(2),
            _ if fields.is_none() => Color::WHITE,
            Part::Pillar => Color::srgb(0.8, 0.78, 0.73),
            Part::Platform => Color::srgb(0.78, 0.74, 0.7),
            Part::Trim => Color::srgb(0.95, 0.93, 0.86),
            Part::Roof => Color::srgb(0.2, 0.5, 0.42),
            Part::Stone => Color::srgb(0.66, 0.62, 0.56),
            Part::Lining => Color::srgb(0.5, 0.48, 0.45),
            Part::Girder => Color::srgb(0.36, 0.46, 0.44),
            Part::Deck => Color::srgb(0.5, 0.36, 0.24),
            Part::Stop => Color::srgb(0.85, 0.2, 0.15),
        })
    };
    mesh(
        skin.at.iter().map(|p| world::to_world(p.as_dvec3())).collect(),
        skin.normals.iter().map(|n| direction(n.as_dvec3())).collect(),
        skin.parts.iter().map(color).collect(),
        skin.tris.iter().flatten().copied().collect(),
    )
}

#[derive(Default)]
pub struct Toy {
    at: Vec<Vec3>,
    normals: Vec<Vec3>,
    colors: Vec<[f32; 4]>,
    tris: Vec<u32>,
    /// What shines at night.
    glow: Option<Box<Toy>>,
}

impl Toy {
    /// A box that shines at night, in this light.
    pub fn lamp(&mut self, x: [f64; 2], y: [f64; 2], z: [f64; 2], color: Color, light: Color) -> &mut Self {
        const BY: f64 = 0.12;
        let more = |v: [f64; 2]| [v[0] - BY, v[1] + BY];
        self.glow.get_or_insert_default().block(more(x), more(y), more(z), light);
        self.block(x, y, z, color)
    }
    /// The mesh of what shines.
    pub fn glow(&mut self) -> Option<Mesh> {
        self.glow.take().map(|g| g.mesh())
    }

    fn face(&mut self, corners: &[DVec3], normal: impl Fn(usize) -> DVec3, color: Color) {
        let k = self.at.len() as u32;
        for (i, p) in corners.iter().enumerate() {
            self.at.push(world::to_world(*p));
            self.normals.push(direction(normal(i)));
            self.colors.push(linear(color));
        }
        self.tris.extend((1..corners.len() as u32 - 1).flat_map(|i| [k, k + i, k + i + 1]));
    }

    /// A box between two places along each axis.
    pub fn block(&mut self, x: [f64; 2], y: [f64; 2], z: [f64; 2], color: Color) -> &mut Self {
        let mid = DVec3::new(x[0] + x[1], y[0] + y[1], z[0] + z[1]) / 2.0;
        let half = DVec3::new(x[1] - x[0], y[1] - y[0], z[1] - z[0]) / 2.0;
        for n in [DVec3::X, DVec3::Y, DVec3::Z].into_iter().flat_map(|n| [n, -n]) {
            // Two directions that turn into the third one.
            let a = if n.x != 0.0 { DVec3::Y } else { DVec3::X };
            let b = n.cross(a);
            let corners = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(i, j)| mid + half * (n + a * i + b * j));
            self.face(&corners, |_| n, color);
        }
        self
    }

    /// A rod from one place to another.
    pub fn rod(&mut self, from: DVec3, to: DVec3, r: f64, color: Color) -> &mut Self {
        const N: usize = 20;
        let along = (to - from).normalize();
        let a = along.any_orthonormal_vector();
        let b = along.cross(a);
        let out = |i: usize| {
            let v = DVec2::from_angle(TAU * i as f64 / N as f64);
            a * v.x + b * v.y
        };
        for i in 0..N {
            let (p, q) = (out(i), out(i + 1));
            self.face(&[from + p * r, from + q * r, to + q * r, to + p * r], |k| if k == 0 || k == 3 { p } else { q }, color);
        }
        let ring = |at: DVec3| (0..N).map(|i| at + out(i) * r).collect::<Vec<_>>();
        self.face(&ring(to), |_| along, color);
        self.face(&ring(from).into_iter().rev().collect::<Vec<_>>(), |_| -along, color);
        self
    }

    /// A flat shape with any corners, seen from the side where `out` points.
    pub fn flat(&mut self, corners: &[DVec3], out: DVec3, color: Color) -> &mut Self {
        let n = (corners[1] - corners[0]).cross(corners[2] - corners[0]).normalize_or_zero();
        if n.dot(out) >= 0.0 {
            self.face(corners, |_| n, color);
        } else {
            self.face(&corners.iter().rev().copied().collect::<Vec<_>>(), |_| -n, color);
        }
        self
    }

    /// A round shape with a radius along each axis.
    pub fn ball(&mut self, at: DVec3, size: DVec3, color: Color) -> &mut Self {
        const N: usize = 10;
        const M: usize = 6;
        let out = |i: usize, k: usize| {
            let (a, b) = (TAU * i as f64 / N as f64, TAU / 2.0 * k as f64 / M as f64);
            DVec3::new(a.cos() * b.sin(), a.sin() * b.sin(), -b.cos())
        };
        for (i, k) in (0..N).flat_map(|i| (0..M).map(move |k| (i, k))) {
            let mut c = vec![out(i, k), out(i + 1, k), out(i + 1, k + 1), out(i, k + 1)];
            // At the poles, two corners are one.
            if k == 0 { _ = c.remove(1) } else if k == M - 1 { _ = c.remove(2) }
            self.face(&c.iter().map(|c| at + *c * size).collect::<Vec<_>>(), |j| (c[j] / size).normalize(), color);
        }
        self
    }

    /// A pointed shape, standing on a place.
    pub fn cone(&mut self, at: DVec3, r: f64, high: f64, color: Color) -> &mut Self {
        const N: usize = 12;
        let out = |i: f64| DVec2::from_angle(TAU * i / N as f64).extend(0.0);
        let lean = |i: f64| (out(i) * high + DVec3::Z * r).normalize();
        for i in (0..N).map(|i| i as f64) {
            self.face(&[at + out(i) * r, at + out(i + 1.0) * r, at + DVec3::Z * high], |k| lean([i, i + 1.0, i + 0.5][k]), color);
            self.face(&[at, at + out(i + 1.0) * r, at + out(i) * r], |_| -DVec3::Z, color);
        }
        self
    }

    /// How many triangles it has, and the box around it in the world.
    #[cfg(test)]
    pub fn size(&self) -> usize {
        self.tris.len() / 3
    }
    #[cfg(test)]
    pub fn around(&self) -> [Vec3; 2] {
        [self.at.iter().copied().reduce(Vec3::min).unwrap(), self.at.iter().copied().reduce(Vec3::max).unwrap()]
    }

    pub fn mesh(self) -> Mesh {
        mesh(self.at, self.normals, self.colors, self.tris)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shapes_face_outwards() {
        let mut t = Toy::default();
        t.block([10.0, 30.0], [-5.0, 5.0], [0.0, 8.0], Color::WHITE).rod(DVec3::new(0.0, -9.0, 4.0), DVec3::new(0.0, 9.0, 4.0), 4.0, Color::WHITE);
        t.ball(DVec3::ONE, DVec3::new(3.0, 4.0, 5.0), Color::WHITE).cone(DVec3::ONE, 3.0, 8.0, Color::WHITE);
        t.flat(&[DVec3::ZERO, DVec3::Y, DVec3::X], DVec3::Z, Color::WHITE);
        for k in t.tris.chunks(3) {
            let [a, b, c] = [k[0], k[1], k[2]].map(|i| t.at[i as usize]);
            assert!((b - a).cross(c - a).normalize().dot(t.normals[k[0] as usize]) > 0.75);
        }
    }
}
