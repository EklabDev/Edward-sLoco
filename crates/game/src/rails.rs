//! Shows the track of the city. Only what changed is made again.

use crate::{Step, Town, toy};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use std::hash::{DefaultHasher, Hash, Hasher};
use track::{Solid, skin};

pub fn plugin(app: &mut App) {
    app.init_resource::<Shown>().add_systems(Startup, paint).add_systems(Update, show.in_set(Step::Move));
}

/// For everything that has its colours in the mesh.
#[derive(Resource)]
pub struct Paint(pub Handle<StandardMaterial>);

fn paint(mut commands: Commands, mut materials: ResMut<Assets<StandardMaterial>>) {
    commands.insert_resource(Paint(materials.add(StandardMaterial { perceptual_roughness: 0.75, reflectance: 0.3, ..default() })));
}

#[derive(Resource, Default)]
struct Shown {
    revision: u64,
    pieces: HashMap<u32, (u64, Entity)>,
    pillars: Option<Entity>,
}

/// The same number for pieces that look the same in the same place.
fn sum(p: &Solid) -> u64 {
    let mut h = DefaultHasher::new();
    for s in p.routes.iter().flat_map(|r| &r.spots) {
        [s.p, s.t, s.u].iter().flat_map(|v| v.to_array()).for_each(|v| v.to_bits().hash(&mut h));
    }
    h.finish()
}

fn show(mut commands: Commands, town: Res<Town>, paint: Res<Paint>, mut shown: ResMut<Shown>, mut meshes: ResMut<Assets<Mesh>>) {
    if shown.revision == town.city.revision() {
        return;
    }
    shown.revision = town.city.revision();
    let solved = town.city.solved();
    shown.pieces.retain(|id, (_, e)| {
        let stays = solved.piece(*id).is_some();
        if !stays {
            commands.entity(*e).despawn();
        }
        stays
    });
    let mut spawn = |skin: &skin::Skin| commands.spawn((Mesh3d(meshes.add(toy::track(skin, true))), MeshMaterial3d(paint.0.clone()), Transform::from_translation(world::to_world(skin.from)))).id();
    let mut old = vec![];
    for p in &solved.pieces {
        let sum = sum(p);
        if shown.pieces.get(&p.id).is_none_or(|s| s.0 != sum) {
            let new = spawn(&skin::piece(p));
            old.extend(shown.pieces.insert(p.id, (sum, new)).map(|s| s.1));
        }
    }
    old.extend(shown.pillars.take());
    let posts = town.city.posts();
    if !posts.is_empty() {
        shown.pillars = Some(spawn(&skin::pillars(&posts, town.city.track().supports.size)));
    }
    for e in old {
        commands.entity(e).despawn();
    }
}
