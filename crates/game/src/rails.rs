//! Shows the track of the city. Only what changed is made again.

use crate::{Step, Town, toy};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::tasks::{AsyncComputeTaskPool, Task, block_on, poll_once};
use std::collections::BTreeMap;
use std::sync::Arc;
use track::{Note, Solid, skin};
use world::Survey as Found;

pub fn plugin(app: &mut App) {
    app.init_resource::<Shown>().init_resource::<Survey>().add_systems(Startup, paint).add_systems(Update, (show, survey).in_set(Step::Move));
}

/// For everything that has its colours in the mesh. The second one is also
/// seen from behind.
#[derive(Resource)]
pub struct Paint(pub Handle<StandardMaterial>, Handle<StandardMaterial>);

fn paint(mut commands: Commands, mut materials: ResMut<Assets<StandardMaterial>>) {
    let look = StandardMaterial { perceptual_roughness: 0.75, reflectance: 0.3, ..default() };
    commands.insert_resource(Paint(materials.add(look.clone()), materials.add(StandardMaterial { double_sided: true, cull_mode: None, ..look })));
}

#[derive(Resource, Default)]
struct Shown {
    revision: u64,
    pieces: HashMap<u32, (Arc<Solid>, Entity)>,
}

fn show(mut commands: Commands, town: Res<Town>, paint: Res<Paint>, mut shown: ResMut<Shown>, mut meshes: ResMut<Assets<Mesh>>) {
    if shown.revision == town.city.laid() {
        return;
    }
    shown.revision = town.city.laid();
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

/// Pillars, bridges, tunnels and what belongs to roads, and whether each is
/// also seen from behind.
type Built = Vec<(Mesh, bool)>;

/// What is wrong with the track, its pillars, tunnels and bridges. Worked out
/// beside the game, so that a large city does not stop it for a moment.
#[derive(Resource, Default)]
pub struct Survey {
    pub notes: Vec<Note>,
    asked: u64,
    task: Option<Task<(Vec<Note>, Built)>>,
    built: Vec<Entity>,
    /// When the last look began, in seconds.
    began: f32,
}

fn survey(mut commands: Commands, town: Res<Town>, paint: Res<Paint>, time: Res<Time<Real>>, mut survey: ResMut<Survey>, mut meshes: ResMut<Assets<Mesh>>) {
    if let Some((notes, built)) = survey.task.as_mut().and_then(|t| block_on(poll_once(t))) {
        survey.task = None;
        survey.notes = notes;
        survey.built.drain(..).for_each(|e| commands.entity(e).despawn());
        for (mesh, both) in built {
            survey.built.push(commands.spawn((Mesh3d(meshes.add(mesh)), MeshMaterial3d(if both { &paint.1 } else { &paint.0 }.clone()))).id());
        }
    }
    // One after the other, and always the newest. A brush changes the city in
    // every frame, so not all the time.
    let now = time.elapsed_secs();
    if survey.task.is_none() && survey.asked != town.city.revision() && now - survey.began > 0.15 {
        (survey.asked, survey.began) = (town.city.revision(), now);
        let (find, size, fields) = (town.city.survey(), town.city.track().supports.size, town.city.track().fields.clone());
        let work = move || {
            let Found { notes, posts, bores, spans, levels, caps } = find();
            let mut built = vec![(skin::pillars(&posts, size), fields.clone(), false), (skin::spans(&spans), fields.clone(), false), (skin::tunnels(&bores), fields.clone(), true), (skin::decks(&levels), fields, false)];
            // Road ends in the colours of their roads.
            let mut ends: BTreeMap<[u8; 3], Vec<_>> = BTreeMap::new();
            caps.into_iter().for_each(|c| ends.entry(c.1.colors).or_default().push(c));
            built.extend(ends.into_values().map(|e| (skin::caps(&e), e[0].1.clone(), false)));
            (notes, built.into_iter().filter(|b| !b.0.tris.is_empty()).map(|(s, f, both)| (toy::track(&s, Some(&f)), both)).collect())
        };
        survey.task = Some(AsyncComputeTaskPool::get().spawn(move_it(work)));
    }
}

async fn move_it<T>(work: impl FnOnce() -> T + Send) -> T {
    work()
}
