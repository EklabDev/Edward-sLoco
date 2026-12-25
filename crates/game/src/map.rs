//! The land, lying like a model railway on a table with a wooden edge.

use bevy::asset::RenderAssetUsages;
use bevy::light::CascadeShadowConfigBuilder;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

/// The sides of the squares that show how large everything is, in metres.
const SQUARE: f32 = 50.0;
/// The wooden edge around the land.
const EDGE_WIDE: f32 = 14.0;
const EDGE_HIGH: f32 = 10.0;

#[derive(Resource, Default)]
pub struct Land(pub world::Map);

pub fn plugin(app: &mut App) {
    app.init_resource::<Land>()
        .insert_resource(ClearColor(Color::srgb(0.66, 0.82, 0.93)))
        .insert_resource(GlobalAmbientLight { brightness: 350.0, ..default() })
        .add_systems(Startup, setup);
}

fn setup(mut commands: Commands, land: Res<Land>, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>) {
    let size = land.0.size();
    let matte = |color: Color| StandardMaterial { base_color: color, perceptual_roughness: 0.95, reflectance: 0.2, ..default() };

    commands.spawn((Name::new("Ground"), Mesh3d(meshes.add(ground(size))), MeshMaterial3d(materials.add(matte(Color::WHITE)))));

    let wood = materials.add(matte(Color::srgb(0.55, 0.36, 0.2)));
    let beam = meshes.add(Cuboid::new(size + 2.0 * EDGE_WIDE, EDGE_HIGH, EDGE_WIDE));
    let short = meshes.add(Cuboid::new(EDGE_WIDE, EDGE_HIGH, size));
    let off = (size + EDGE_WIDE) / 2.0;
    // A little higher than the land.
    let y = 2.0 - EDGE_HIGH / 2.0;
    for (mesh, at) in [(&beam, Vec3::new(0.0, y, off)), (&beam, Vec3::new(0.0, y, -off)), (&short, Vec3::new(off, y, 0.0)), (&short, Vec3::new(-off, y, 0.0))] {
        commands.spawn((Name::new("Edge"), Mesh3d(mesh.clone()), MeshMaterial3d(wood.clone()), Transform::from_translation(at)));
    }

    commands.spawn((
        Name::new("Sun"),
        DirectionalLight { illuminance: 9000.0, shadow_maps_enabled: true, ..default() },
        CascadeShadowConfigBuilder { first_cascade_far_bound: 60.0, maximum_distance: 1500.0, ..default() }.build(),
        Transform::from_xyz(0.6, 1.0, 0.4).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.spawn((
        Name::new("Sky view"),
        Camera3d::default(),
        // Far enough to see all of the largest map.
        Projection::Perspective(PerspectiveProjection { near: 0.5, far: 8000.0, ..default() }),
        Transform::from_xyz(size * 0.5, size * 0.95, size * 1.25).looking_at(Vec3::ZERO, Vec3::Y),
    ));
}

/// Flat land in squares of two greens.
fn ground(size: f32) -> Mesh {
    let n = (size / SQUARE).ceil() as u32;
    let greens = [Color::srgb(0.44, 0.68, 0.33), Color::srgb(0.48, 0.72, 0.36)].map(|c| c.to_linear().to_f32_array());
    let (mut at, mut colors, mut tris) = (vec![], vec![], vec![]);
    let side = |i: u32| (i as f32 * SQUARE).min(size) - size / 2.0;
    for (i, j) in (0..n).flat_map(|i| (0..n).map(move |j| (i, j))) {
        let k = at.len() as u32;
        let ([a, b], [c, d]) = ([side(i), side(i + 1)], [side(j), side(j + 1)]);
        at.extend([[a, 0.0, c], [a, 0.0, d], [b, 0.0, d], [b, 0.0, c]]);
        colors.extend([greens[((i + j) % 2) as usize]; 4]);
        tris.extend([k, k + 1, k + 2, k, k + 2, k + 3]);
    }
    let up = vec![[0.0, 1.0, 0.0]; at.len()];
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, at)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, up)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
        .with_inserted_indices(Indices::U32(tris))
}
