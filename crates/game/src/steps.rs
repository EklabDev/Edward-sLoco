//! The first steps: how to build a roller coaster with a loop, and ride it.
//! What comes next is read from the city itself, so nothing goes wrong if a
//! player does things in another order, or takes something back.

use crate::camera::View;
use crate::files::Settings;
use crate::lay::{Lay, Tool};
use crate::train::Yard;
use crate::{Ask, Step, Town};
use bevy::prelude::*;
use track::{Drive, Kind, Sort};

pub fn plugin(app: &mut App) {
    app.init_resource::<Steps>().add_systems(PostStartup, |town: Res<Town>, settings: Res<Settings>, mut steps: ResMut<Steps>| steps.on = !settings.learnt && !settings.silent && town.city.track().pieces.is_empty()).add_systems(Update, (ask.in_set(Step::Change), watch.in_set(Step::Look)));
}

pub const COUNT: usize = 9;

#[derive(Resource, Default)]
pub struct Steps {
    pub on: bool,
    /// How many are done.
    pub at: usize,
    /// It went around while the player was in it.
    ridden: bool,
}

impl Steps {
    /// What to do now, and the button for it.
    pub fn text(&self, lay: &Lay) -> (&'static str, &'static str, Option<&'static str>) {
        let holds = |kind: fn(&Kind) -> bool, drive: Option<&str>| lay.tool == Tool::Piece && lay.sort() == Sort::Coaster && kind(&lay.kind) && lay.own.get("drive").and_then(|d| d.as_str()) == drive;
        let lays = |yes: bool, name: &'static str| if yes { None } else { Some(name) };
        match self.at {
            0 => {
                let has = holds(|k| matches!(k, Kind::Station { .. }), None);
                ("A station", if has { "Now click on the grass, where the station should be. The track goes on to the right, so leave some room there." } else { "Every roller coaster begins at a station. Click \"Coaster station\" in the toolbox." }, lays(has, "Coaster station"))
            }
            1 => {
                let has = holds(|k| matches!(k, Kind::Straight { .. }), Some("lift"));
                ("A chain lift", if has { "The blue piece shows where it goes. Press Enter to lay it, or click." } else { "A chain pulls the train up the first hill. Click \"Chain lift\"." }, lays(has, "Chain lift"))
            }
            2 => {
                let has = holds(|k| matches!(k, Kind::Straight { rise, .. } if *rise < 0.0), None);
                ("Down again", if has { "Press Enter to lay it." } else { "What goes up comes down, and fast. Click \"Drop\"." }, lays(has, "Drop"))
            }
            3 => {
                let has = holds(|k| matches!(k, Kind::Loop { .. }), None);
                ("The loop", if has { "Press Enter to lay it." } else { "Now the train is fast enough to go over its own head. Click \"Loop\"." }, lays(has, "Loop"))
            }
            4 => {
                let has = holds(|k| matches!(k, Kind::Curve { .. }), None);
                ("Turn around", if has { "Press Enter twice. Two curves turn the track around." } else { "The track has to come back. Click \"Coaster right\"." }, lays(has, "Coaster right"))
            }
            5 => ("The way back", "Click \"Close gap\". The game builds the rest of the way to the station by itself.", Some("Close gap")),
            6 => ("A train", "The circuit is closed. Click \"Put a train on the track\" or press T.", Some("Put a train on the track")),
            7 => ("All aboard", "The train waits at the station. Click \"Ride in it\" or press F.", Some("Ride in it")),
            8 => ("Hold tight", "Up the hill, down and through the loop. Drag to look around, and press V for the next seat. Stay until the train is back at the station.", None),
            _ => ("You did it!", "This is your first roller coaster. Click a piece to change it, or add a corkscrew. Build a town around it, or see it at night with the slider for the time.", None),
        }
    }
}

fn ask(mut asked: MessageReader<Ask>, mut steps: ResMut<Steps>, mut settings: ResMut<Settings>) {
    for a in asked.read() {
        if let Ask::Steps(on) = a {
            *steps = Steps { on: *on, ..default() };
            if !on {
                settings.learnt = true;
            }
        }
    }
}

/// The first thing that is still missing.
fn watch(mut steps: ResMut<Steps>, town: Res<Town>, yard: Res<Yard>, view: Res<View>, mut done: MessageWriter<crate::sound::Done>, mut rounds: Local<Option<u32>>) {
    if !steps.on || steps.at >= COUNT {
        return;
    }
    let city = &town.city;
    let coaster = || city.solved().pieces.iter().filter(|p| p.fields.is_coaster());
    let ridden = || yard.run().filter(|r| r.sort == Sort::Coaster && matches!(*view, View::Seat { .. })).and_then(|r| r.train.as_ref()?.coast.as_ref()).map(|c| c.rounds);
    let missing = [
        coaster().any(|p| matches!(p.kind, Kind::Station { .. })),
        coaster().any(|p| matches!(p.fields.drive, Drive::Lift | Drive::Launch)),
        coaster().any(|p| p.ports.len() == 2 && p.ports[1].pos.z < p.ports[0].pos.z - 100.0),
        coaster().any(|p| matches!(p.kind, Kind::Loop { .. } | Kind::Corkscrew { .. })),
        coaster().filter(|p| matches!(p.kind, Kind::Curve { .. })).map(|p| p.fields.angle).sum::<f64>() >= 179.0,
        !city.solved().open.iter().any(|e| city.solved().sort(e.0) == Sort::Coaster),
        yard.trains().any(|t| t.0.sort == Sort::Coaster),
        steps.at == 8 || ridden().is_some(),
        steps.ridden,
    ].iter().position(|yes| !yes);
    // One round, from when the player got in.
    match (ridden(), *rounds) {
        (Some(n), Some(was)) if n > was => steps.ridden = true,
        (Some(n), None) => *rounds = Some(n),
        (None, _) => *rounds = None,
        _ => {}
    }
    // Got out too early.
    let at = if steps.at == 8 && !steps.ridden && ridden().is_none() { missing.unwrap_or(COUNT).min(7) } else { missing.unwrap_or(COUNT) };
    if at > steps.at {
        done.write(crate::sound::Done);
    }
    if at != steps.at {
        steps.at = at;
    }
}
