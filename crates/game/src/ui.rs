//! The panels.

use crate::camera::View;
use crate::lay::{Lay, Tool};
use crate::train::{self, Yard};
use crate::{Ask, Town};
use bevy::prelude::*;
use bevy_egui::{EguiContexts, EguiPrimaryContextPass, egui};
use egui::{Align2, Color32, RichText};

pub fn plugin(app: &mut App) {
    app.add_systems(EguiPrimaryContextPass, panels);
}

/// How long news is shown, in seconds.
const NEWS: f32 = 5.0;

#[allow(clippy::too_many_arguments)]
fn panels(mut contexts: EguiContexts, mut lay: ResMut<Lay>, town: Res<Town>, mut yard: ResMut<Yard>, view: Res<View>, time: Res<Time<Real>>, mut ask: MessageWriter<Ask>, mut advice: Local<(u64, Vec<String>)>) -> Result {
    let ctx = contexts.ctx_mut()?;
    let mut asked = vec![];
    if advice.0 != town.city.revision() {
        let text = |n: track::Note| n.piece.and_then(|id| town.city.track().piece(id)).map_or(n.text.clone(), |p| format!("{}: {}", town.city.track().name(p), n.text));
        *advice = (town.city.revision(), town.city.advice().into_iter().map(text).collect());
    }
    if let View::Seat { car, seat, .. } = *view {
        egui::Window::new("Ride").anchor(Align2::CENTER_BOTTOM, [0.0, -16.0]).title_bar(false).resizable(false).show(ctx, |ui| {
            ui.horizontal(|ui| {
                let place = if car == 0 { "Driver".into() } else { format!("Coach {car}, seat {}", seat + 1) };
                ui.label(RichText::new(place).strong());
                if ui.button("Next seat (V)").clicked() {
                    asked.push(Ask::NextSeat);
                }
                drive(ui, &mut yard, &mut asked);
                if ui.button("Get out (Esc)").clicked() {
                    asked.push(Ask::Leave);
                }
            });
            ui.label("Drag to look around.");
        });
    } else {
        egui::Window::new("Track").anchor(Align2::LEFT_TOP, [12.0, 12.0]).collapsible(false).resizable(false).default_width(230.0).show(ctx, |ui| {
            tools(ui, &mut lay, &town, &mut asked);
            ui.separator();
            trains(ui, &mut yard, &town, &mut asked);
        });
        egui::Window::new("Help").anchor(Align2::LEFT_BOTTOM, [12.0, -12.0]).title_bar(false).resizable(false).show(ctx, |ui| {
            ui.label(match lay.tool {
                Tool::Look => "Click a piece to choose it, or a train to ride in it. Drag to move the view.",
                Tool::Draw => "Hold the mouse button and draw. Begin or finish at an arrow to join track there.",
                _ if lay.end.is_some() => "Click or press Enter to lay the blue piece. Click another arrow to go on there. N: begin somewhere else.",
                _ => "Click where the track should begin. R: turn it.",
            });
            ui.label(RichText::new("Move: WASD   Turn: right button or Q, E   Zoom: scroll").weak());
        });
        if !advice.1.is_empty() {
            egui::Window::new("Good to know").anchor(Align2::RIGHT_TOP, [-12.0, 12.0]).resizable(false).default_width(260.0).show(ctx, |ui| {
                for a in advice.1.iter().take(5) {
                    ui.label(a);
                }
                if advice.1.len() > 5 {
                    ui.label(format!("and {} more", advice.1.len() - 5));
                }
            });
        }
    }
    if let Some(n) = town.news.as_ref().filter(|n| time.elapsed_secs() - n.since < NEWS) {
        egui::Window::new("News").anchor(Align2::CENTER_TOP, [0.0, 14.0]).title_bar(false).resizable(false).interactable(false).show(ctx, |ui| {
            ui.label(RichText::new(&n.text).size(16.0).color(if n.bad { Color32::from_rgb(255, 140, 120) } else { Color32::from_rgb(150, 230, 160) }));
        });
    }
    ask.write_batch(asked);
    Ok(())
}

fn chips(ui: &mut egui::Ui, label: &str, now: &mut f64, list: &[(&str, f64)]) {
    ui.horizontal(|ui| {
        ui.label(label);
        for (name, v) in list {
            ui.selectable_value(now, *v, *name);
        }
    });
}

fn tools(ui: &mut egui::Ui, lay: &mut Lay, town: &Town, asked: &mut Vec<Ask>) {
    let all = [(Tool::Straight, "Straight", 1), (Tool::Left, "Curve left", 2), (Tool::Right, "Curve right", 3), (Tool::Up, "Slope up", 4), (Tool::Down, "Slope down", 5), (Tool::Draw, "Draw freely", 6)];
    egui::Grid::new("tools").show(ui, |ui| {
        for (i, (tool, name, key)) in all.into_iter().enumerate() {
            let button = egui::Button::selectable(lay.tool == tool, name).min_size([106.0, 28.0].into());
            if ui.add(button).on_hover_text(format!("Key {key}")).clicked() {
                asked.push(Ask::Tool(if lay.tool == tool { Tool::Look } else { tool }));
            }
            if i % 2 == 1 {
                ui.end_row();
            }
        }
    });
    let metres = |mm: f64| format!("{:.1} m", mm * world::SCALE);
    match lay.tool {
        Tool::Straight => chips(ui, "Length", &mut lay.length, &[("¼", 0.25), ("½", 0.5), ("1", 1.0), ("2", 2.0), ("4", 4.0)]),
        Tool::Left | Tool::Right => {
            chips(ui, "Curve", &mut lay.radius, &[("Tight", 240.0), ("Usual", 360.0), ("Wide", 600.0)]);
            chips(ui, "Angle", &mut lay.angle, &[("15°", 15.0), ("30°", 30.0), ("45°", 45.0), ("90°", 90.0)]);
        }
        Tool::Up | Tool::Down => {
            chips(ui, "Length", &mut lay.length, &[("2", 2.0), ("4", 4.0), ("8", 8.0)]);
            let names = [15.0, 30.0, 60.0].map(|v| (metres(v), v));
            chips(ui, "Height", &mut lay.rise, &names.each_ref().map(|(n, v)| (n.as_str(), *v)));
        }
        _ => {}
    }
    ui.horizontal(|ui| {
        let open = town.city.solved().open.len();
        if ui.add_enabled(open > 1, egui::Button::new("Close the gap")).on_hover_text("Joins the two ends that belong together best. Key C").clicked() {
            asked.push(Ask::Close);
        }
        let last = lay.chosen.is_some() || lay.end.is_some();
        if ui.add_enabled(last, egui::Button::new(if lay.chosen.is_some() { "Remove" } else { "Take back" })).on_hover_text("Key Delete").clicked() {
            asked.push(Ask::Remove);
        }
    });
    if town.city.track().pieces.is_empty() && ui.button("Lay an example circuit").clicked() {
        asked.push(Ask::Example);
    }
    if let Some(p) = lay.chosen.and_then(|id| town.city.track().piece(id)) {
        ui.label(town.city.track().name(p));
    }
}

fn trains(ui: &mut egui::Ui, yard: &mut Yard, town: &Town, asked: &mut Vec<Ask>) {
    let n = yard.cars();
    if n == 0 {
        if ui.add_enabled(!town.city.track().pieces.is_empty(), egui::Button::new("Put a train on the track")).on_hover_text("Key T").clicked() {
            asked.push(Ask::Train(3));
        }
        return;
    }
    ui.horizontal(|ui| {
        ui.label("Coaches");
        if ui.add_enabled(n > 1, egui::Button::new("−")).clicked() {
            asked.push(Ask::Train(n - 1));
        }
        ui.label((n - 1).to_string());
        if ui.add_enabled(n < train::MOST, egui::Button::new("+")).clicked() {
            asked.push(Ask::Train(n + 1));
        }
        if ui.button("Put away").clicked() {
            asked.push(Ask::Train(0));
        }
    });
    ui.horizontal(|ui| drive(ui, yard, asked));
    if ui.button("Ride in it (F)").clicked() {
        asked.push(Ask::Ride);
    }
}

/// Starts and stops the train, and sets its speed.
fn drive(ui: &mut egui::Ui, yard: &mut Yard, asked: &mut Vec<Ask>) {
    let Some(t) = &mut yard.train else { return };
    if ui.button(if t.running { "Stop" } else { "Go" }).on_hover_text("Space").clicked() {
        asked.push(Ask::Go);
    }
    let k = world::SCALE * 3.6;
    let mut fast = t.cruise * k;
    if ui.add(egui::Slider::new(&mut fast, 10.0..=90.0).step_by(5.0).suffix(" km/h")).changed() {
        t.cruise = fast / k;
    }
}
