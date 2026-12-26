//! Shows the track of the city. Only what changed is made again.

use crate::{Step, Town, toy};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::tasks::{AsyncComputeTaskPool, Task, block_on, poll_once};
use std::sync::Arc;
use track::{Note, Post, Solid, skin};

pub fn plugin(app: &mut App) {
    app.init_resource::<Shown>().init_resource::<Survey>().add_systems(Startup, paint).add_systems(Update, (show, survey).in_set(Step::Move));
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
    pieces: HashMap<u32, (Arc<Solid>, Entity)>,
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
    for p in &solved.pieces {
        // Pieces that did not change are the same ones as before.
        if shown.pieces.get(&p.id).is_some_and(|s| Arc::ptr_eq(&s.0, p)) {
            continue;
        }
        let skin = skin::piece(p);
        let new = commands.spawn((Mesh3d(meshes.add(toy::track(&skin, Some(&p.fields)))), MeshMaterial3d(paint.0.clone()), Transform::from_translation(world::to_world(skin.from)))).id();
        if let Some((_, old)) = shown.pieces.insert(p.id, (p.clone(), new)) {
            commands.entity(old).despawn();
        }
    }
}

type Found = (Vec<Note>, Vec<Post>);

/// What is wrong with the track, and its pillars. Worked out beside the game,
/// so that a large city does not stop it for a moment.
#[derive(Resource, Default)]
pub struct Survey {
    pub notes: Vec<Note>,
    asked: u64,
    task: Option<Task<Found>>,
    pillars: Option<Entity>,
}

fn survey(mut commands: Commands, town: Res<Town>, paint: Res<Paint>, mut survey: ResMut<Survey>, mut meshes: ResMut<Assets<Mesh>>) {
    if let Some((notes, posts)) = survey.task.as_mut().and_then(|t| block_on(poll_once(t))) {
        survey.task = None;
        survey.notes = notes;
        if let Some(e) = survey.pillars.take() {
            commands.entity(e).despawn();
        }
        if !posts.is_empty() {
            let skin = skin::pillars(&posts, town.city.track().supports.size);
            survey.pillars = Some(commands.spawn((Mesh3d(meshes.add(toy::track(&skin, Some(&town.city.track().fields)))), MeshMaterial3d(paint.0.clone()))).id());
        }
    }
    // One after the other, and always the newest.
    if survey.task.is_none() && survey.asked != town.city.revision() {
        survey.asked = town.city.revision();
        survey.task = Some(AsyncComputeTaskPool::get().spawn(move_it(town.city.survey())));
    }
}

async fn move_it(work: impl FnOnce() -> Found + Send) -> Found {
    work()
}
