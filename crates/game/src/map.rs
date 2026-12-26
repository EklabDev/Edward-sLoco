//! The land, lying like a model railway on a table with a wooden edge.

use bevy::asset::RenderAssetUsages;
use bevy::light::CascadeShadowConfigBuilder;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use crate::{Step, Town};

/// Sides of the small squares, to see the size of things up close.
const SMALL: f32 = 10.0;
/// The sides of the squares that show how large everything is, in metres.
const SQUARE: f32 = 50.0;
/// The wooden edge around the land.
const EDGE_WIDE: f32 = 14.0;
const EDGE_HIGH: f32 = 10.0;

pub fn plugin(app: &mut App) {
    app.insert_resource(ClearColor(Color::srgb(0.66, 0.82, 0.93)))
        .insert_resource(GlobalAmbientLight { brightness: 350.0, ..default() })
        .add_systems(Startup, sun)
        .add_systems(Update, land.in_set(Step::Move));
}

/// Makes the land, and makes it again when another city has another size.
fn land(mut commands: Commands, town: Res<Town>, mut now: Local<(f32, Vec<Entity>)>, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>) {
    let size = town.city.map().size();
    if now.0 == size {
        return;
    }
    now.1.drain(..).for_each(|e| commands.entity(e).despawn());
    now.0 = size;
    let matte = |color: Color| StandardMaterial { base_color: color, perceptual_roughness: 0.95, reflectance: 0.2, ..default() };

    now.1.push(commands.spawn((Name::new("Ground"), Mesh3d(meshes.add(ground(size))), MeshMaterial3d(materials.add(matte(Color::WHITE))))).id());

    let wood = materials.add(matte(Color::srgb(0.55, 0.36, 0.2)));
    let beam = meshes.add(Cuboid::new(size + 2.0 * EDGE_WIDE, EDGE_HIGH, EDGE_WIDE));
    let short = meshes.add(Cuboid::new(EDGE_WIDE, EDGE_HIGH, size));
    let off = (size + EDGE_WIDE) / 2.0;
    // A little higher than the land.
    let y = 2.0 - EDGE_HIGH / 2.0;
    for (mesh, at) in [(&beam, Vec3::new(0.0, y, off)), (&beam, Vec3::new(0.0, y, -off)), (&short, Vec3::new(off, y, 0.0)), (&short, Vec3::new(-off, y, 0.0))] {
        now.1.push(commands.spawn((Name::new("Edge"), Mesh3d(mesh.clone()), MeshMaterial3d(wood.clone()), Transform::from_translation(at))).id());
    }
}

fn sun(mut commands: Commands) {
    commands.spawn((
        Name::new("Sun"),
        DirectionalLight { illuminance: 9000.0, shadow_maps_enabled: true, ..default() },
        CascadeShadowConfigBuilder { first_cascade_far_bound: 40.0, maximum_distance: 900.0, ..default() }.build(),
        Transform::from_xyz(0.6, 1.0, 0.4).looking_at(Vec3::ZERO, Vec3::Y),
    ));
}

/// Flat land in squares of two greens.
fn ground(size: f32) -> Mesh {
    let n = (size / SMALL).ceil() as u32;
    let many = (SQUARE / SMALL) as u32;
    let greens = [Color::srgb(0.44, 0.68, 0.33), Color::srgb(0.48, 0.72, 0.36)].map(|c| c.to_linear().to_f32_array());
    let (mut at, mut colors, mut tris) = (vec![], vec![], vec![]);
    let side = |i: u32| (i as f32 * SMALL).min(size) - size / 2.0;
    for (i, j) in (0..n).flat_map(|i| (0..n).map(move |j| (i, j))) {
        let k = at.len() as u32;
        let ([a, b], [c, d]) = ([side(i), side(i + 1)], [side(j), side(j + 1)]);
        at.extend([[a, 0.0, c], [a, 0.0, d], [b, 0.0, d], [b, 0.0, c]]);
        let mut c = greens[((i / many + j / many) % 2) as usize];
        if (i + j) % 2 == 0 {
            c[..3].iter_mut().for_each(|v| *v *= 0.96);
        }
        colors.extend([c; 4]);
        tris.extend([k, k + 1, k + 2, k, k + 2, k + 3]);
    }
    let up = vec![[0.0, 1.0, 0.0]; at.len()];
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, at)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, up)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
        .with_inserted_indices(Indices::U32(tris))
}
