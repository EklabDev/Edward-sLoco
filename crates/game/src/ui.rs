//! The panels.

use crate::camera::View;
use crate::files::{Folder, Shelf, proper};
use crate::kit::{self, Kit, Lines};
use crate::pad::{Pad, words};
use crate::lay::{Lay, RADIUS, Stroke, Tool};
use crate::site::{self, Site, Work};
use crate::rails::Survey;
use crate::steps::{self, Steps};
use crate::streets::{Streets, seats};
use crate::bars::{self, Bars};
use crate::train::{self, Yard};
use crate::{Ask, Pointer, Town};
use bevy::ecs::system::SystemParam;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy_egui::{EguiContexts, EguiPrimaryContextPass, egui};
use egui::{Align2, Color32, RichText};
use std::sync::Arc;
use track::{Drive, Fields, Kind, Len, Own, Piece, Shed, Sort};
use world::build::{HIGH, PAINTS, Piece as Bit};
use world::city::{Look, Wagon};
use world::{Thing, What};

pub fn plugin(app: &mut App) {
    app.init_resource::<Marks>().add_systems(EguiPrimaryContextPass, panels);
}

/// How long news is shown, in seconds.
pub const NEWS: f32 = 5.0;

/// Where buttons are, for scripts that play the game.
#[derive(Resource, Default)]
pub struct Marks {
    pub at: HashMap<String, Vec2>,
    /// What a script looks for. It is scrolled into view.
    pub wanted: Option<String>,
    /// What the first steps point at, and whether it was scrolled into view.
    hint: Option<(&'static str, bool)>,
}

/// What the panels remember between frames.
#[derive(Default)]
struct Memory {
    /// What the keys were for in the last frame.
    focus: Option<egui::Id>,
    search: String,
    /// Only in the section that is open.
    local: bool,
    /// The section of the toolbox that is open, and the shelf in it.
    open: [Option<&'static str>; 2],
    /// What the first steps pointed at in the last frame.
    hinted: Option<&'static str>,
    /// The window with the cities.
    cities: bool,
    list: Vec<String>,
    prints: Vec<String>,
    /// When they were read.
    listed: f64,
    name: String,
    print: String,
    /// Something that would lose or replace a city, until it is confirmed.
    sure: Option<(String, Ask)>,
    /// Counts how often the mouse was let go. Changes in between are one step.
    stroke: u64,
}

#[derive(SystemParam)]
struct Seen<'w> {
    town: Res<'w, Town>,
    survey: Res<'w, Survey>,
    streets: Res<'w, Streets>,
    kit: Res<'w, Kit>,
    folder: Res<'w, Folder>,
    view: Res<'w, View>,
    clock: Res<'w, crate::sky::Clock>,
    settings: Res<'w, crate::files::Settings>,
    steps: Res<'w, Steps>,
    shop: Res<'w, crate::shop::Shop>,
    pointer: Res<'w, Pointer>,
    pad: Res<'w, Pad>,
    bars: ResMut<'w, Bars>,
    time: Res<'w, Time<Real>>,
}

struct Hand<'a> {
    asked: Vec<Ask>,
    marks: &'a mut Marks,
}

impl Hand<'_> {
    fn mark(&mut self, name: &str, r: &egui::Response) {
        if let Some((_, seen)) = self.marks.hint.as_mut().filter(|h| h.0 == name) {
            if r.interact_rect.contains(r.rect.center()) {
                *seen = true;
                let k = (r.ctx.input(|i| i.time) * 4.0).sin() as f32 * 0.5 + 0.5;
                let p = r.ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("hint")));
                p.rect_stroke(r.rect.expand(2.0 + 2.0 * k), 6.0, egui::Stroke::new(3.0, Color32::from_rgb(255, 205, 60)), egui::StrokeKind::Outside);
            } else if !*seen {
                // Only once, so that the player can still scroll.
                *seen = true;
                r.scroll_to_me_animation(Some(egui::Align::Center), egui::style::ScrollAnimation::none());
            }
        }
        // What is scrolled out of sight cannot be clicked.
        let c = r.rect.center();
        if !r.interact_rect.contains(c) {
            if self.marks.wanted.as_deref() == Some(name) {
                r.scroll_to_me_animation(Some(egui::Align::Center), egui::style::ScrollAnimation::none());
            }
            return;
        }
        self.marks.at.insert(name.into(), Vec2::new(c.x, c.y));
    }

    fn button(&mut self, ui: &mut egui::Ui, on: bool, text: &str, tip: &str) -> bool {
        let r = ui.add_enabled(on, egui::Button::new(text));
        self.mark(text, &r);
        let r = if tip.is_empty() { r } else { r.on_hover_text(tip) };
        r.clicked()
    }

    fn ask(&mut self, ui: &mut egui::Ui, on: bool, text: &str, tip: &str, ask: Ask) {
        if self.button(ui, on, text, tip) {
            self.asked.push(ask);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn panels(mut contexts: EguiContexts, mut seen: Seen, mut lay: ResMut<Lay>, mut yard: ResMut<Yard>, mut site: ResMut<Site>, mut ask: MessageWriter<Ask>, mut memory: Local<Memory>, mut marks: ResMut<Marks>) -> Result {
    let ctx = contexts.ctx_mut()?;
    marks.at.clear();
    // Told again in this frame, if the mouse is still there.
    let hint = ctx.data_mut(|d| d.remove_temp::<Option<track::End>>(egui::Id::new("point"))).flatten();
    if seen.bars.hint != hint {
        seen.bars.hint = hint;
    }
    let seen = seen;
    if seen.shop.hides() {
        return Ok(());
    }
    let wanted = marks.wanted.clone().unwrap_or_default();
    ctx.data_mut(|d| d.insert_temp(egui::Id::new("wanted"), wanted));
    let hint = seen.steps.on.then(|| seen.steps.text(&lay).2).flatten();
    if marks.hint.map(|h| h.0) != hint {
        marks.hint = hint.map(|h| (h, false));
    }
    let mut hand = Hand { asked: vec![], marks: &mut marks };
    let memory = &mut *memory;
    let town = &seen.town;
    if ctx.input(|i| i.pointer.any_released()) {
        memory.stroke += 1;
    }
    lay.carried &= ctx.input(|i| i.pointer.any_down());
    if let View::Seat { car, seat, .. } = *seen.view {
        ride(ctx, car, seat, &mut yard, town, &mut hand);
    } else if let View::Auto { id, seat, .. } = *seen.view {
        drives(ctx, id, seat, &seen.streets, &mut hand);
    } else {
        points(ctx, &seen, &mut hand);
        menu(ctx, town, &mut lay, &mut hand);
        toolbox(ctx, memory, &seen, &mut lay, &mut yard, &mut hand);
        editor(ctx, memory, town, &seen.kit, &mut lay, &mut yard, &mut hand);
        things(ctx, memory, town, &seen.kit, &lay, &mut hand);
        depot(ctx, town, &lay, &mut yard, &mut hand);
        building(ctx, memory, town, &seen.kit, &lay, &mut site, &mut hand);
        if lay.tool == Tool::Land {
            land(ctx, memory, town, &mut lay, &mut hand);
        }
        if memory.cities {
            cities(ctx, memory, &seen, &mut hand);
        }
        help(ctx, &lay, town, seen.pad.on);
        let notes = &seen.survey.notes;
        if !notes.is_empty() {
            egui::Window::new("Good to know").anchor(Align2::RIGHT_BOTTOM, [-12.0, -12.0]).resizable(false).default_width(260.0).show(ctx, |ui| {
                for n in notes.iter().take(4) {
                    let name = n.piece.and_then(|id| town.city.track().piece(id).map(|p| town.city.track().name(p)).or_else(|| Some(town.city.things().get(&id)?.name().into()))).map(|n| format!("{n}: "));
                    if ui.add(egui::Label::new(format!("{}{}", name.unwrap_or_default(), n.text)).sense(egui::Sense::click())).on_hover_text("Click to choose it").clicked() {
                        hand.asked.push(Ask::Tool(Tool::Select));
                        lay.chosen = n.piece.into_iter().collect();
                    }
                }
                if notes.len() > 4 {
                    ui.label(format!("and {} more", notes.len() - 4));
                }
            });
        }
        if let Some(r) = lay.frame(&seen.pointer) {
            let r = egui::Rect::from_min_max([r.min.x / ctx.zoom_factor(), r.min.y / ctx.zoom_factor()].into(), [r.max.x / ctx.zoom_factor(), r.max.y / ctx.zoom_factor()].into());
            let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Background, egui::Id::new("frame")));
            p.rect(r, 2.0, Color32::from_rgba_unmultiplied(255, 205, 60, 30), egui::Stroke::new(1.5, Color32::from_rgb(255, 205, 60)), egui::StrokeKind::Middle);
        }
    }
    if seen.settings.open {
        settings(ctx, &seen, &mut hand);
    }
    if seen.steps.on {
        first(ctx, &seen, &lay, &mut hand);
    }
    sure(ctx, memory, &mut hand);
    if let Some(n) = town.news.as_ref().filter(|n| seen.time.elapsed_secs() - n.since < NEWS) {
        egui::Window::new("News").anchor(Align2::CENTER_TOP, [0.0, 14.0]).title_bar(false).resizable(false).interactable(false).show(ctx, |ui| {
            ui.label(RichText::new(&n.text).size(16.0).color(if n.bad { Color32::from_rgb(255, 140, 120) } else { Color32::from_rgb(150, 230, 160) }));
        });
    }
    for (name, at) in ctx.data_mut(|d| d.remove_temp::<Vec<(String, egui::Pos2)>>(egui::Id::new("marks"))).unwrap_or_default() {
        hand.marks.at.insert(name, Vec2::new(at.x, at.y));
    }
    // The panels count in their own points, and scripts in those of the window.
    let k = ctx.zoom_factor();
    hand.marks.at.values_mut().for_each(|p| *p *= k);
    ctx.set_zoom_factor(seen.settings.scale);
    if seen.pad.on {
        // Its pointer: the one of the mouse stays where the mouse is.
        let at = egui::pos2(seen.pad.at.x / k, seen.pad.at.y / k);
        let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Debug, egui::Id::new("pointer")));
        p.circle(at, 9.0, Color32::from_rgba_unmultiplied(255, 255, 255, 40), egui::Stroke::new(4.0, Color32::from_black_alpha(150)));
        p.circle_stroke(at, 9.0, egui::Stroke::new(2.0, Color32::WHITE));
        p.circle_filled(at, 2.0, Color32::WHITE);
    }
    // Keys are for the game, and only for a panel while something is written
    // there. Tab would otherwise choose a button, and the view would stand.
    // A number that is clicked is written in from the next frame on.
    let focus = ctx.memory(|m| m.focused()).filter(|_| !ctx.text_edit_focused());
    if let Some(id) = focus.filter(|_| memory.focus == focus) {
        ctx.memory_mut(|m| m.surrender_focus(id));
    }
    memory.focus = focus;
    ask.write_batch(hand.asked);
    Ok(())
}

fn help(ctx: &egui::Context, lay: &Lay, town: &Town, pad: bool) {
    egui::Window::new("Help").anchor(Align2::CENTER_BOTTOM, [0.0, -12.0]).title_bar(false).resizable(false).show(ctx, |ui| {
        ui.label(words(match lay.tool {
            Tool::Select if lay.carries() => "Click to put it down. R: turn. Esc: leave it where it was.",
            Tool::Select if lay.several => "Click everything that you want, or draw a frame around it. Then drag it, or right-click for more.",
            Tool::Select if lay.chosen.len() > 1 => "Drag to move them together. Right-click: bridge the gap between two, and more. R: turn. Shift and click: one more or less.",
            Tool::Select if lay.chosen.is_empty() => "Click something to choose it, or a train or a car to ride in it. Shift and drag draws a frame.",
            Tool::Select => "Drag to move it. R: turn. Right-click: more. Shift and click: one more or less.",
            Tool::Draw if lay.is_road() => "Hold the mouse button and draw a road. Begin or finish at an arrow to join one there.",
            Tool::Draw => "Hold the mouse button and draw. Begin or finish at an arrow to join track there.",
            Tool::Join => "Click one arrow, and then another one or the middle of other track. There, it makes a junction.",
            Tool::Paste => "Click to put it down, as often as you like. R: turn, or use its next end. Alt: exactly here. Esc: done.",
            Tool::House => "Click or drag on the grid, or on parts of the building. [ and ]: other storey. R: turn. Esc: done.",
            Tool::Land => "Hold the mouse button to shape the land. [ and ]: smaller and larger brush. Esc: done.",
            Tool::Piece if matches!(lay.kind, Kind::Junction { .. }) => "Click track to put the junction into it, or lay it at the orange arrow with Enter. R: the other ways it fits.",
            Tool::Piece if matches!(lay.kind, Kind::Station { .. }) && lay.end.is_none() && town.city.solved().pieces.iter().any(|p| p.fields.sort() == lay.sort()) => "Click straight and level track to put it in there, or the grass to begin a new track. R: turn it.",
            Tool::Piece if lay.end.is_some() => "Click or press Enter to lay the blue piece. R: use its next end. N: begin somewhere else.",
            Tool::Piece => "Click where the track should begin. R: turn it.",
        }, pad));
        ui.label(RichText::new(if pad { "Move: edge of the window   Turn: right stick   Zoom: triggers   All buttons: Menu" } else { "Move: WASD   Turn: right button or Q, E   Zoom: scroll" }).weak());
    });
}

/// The window with the first steps.
fn first(ctx: &egui::Context, seen: &Seen, lay: &Lay, hand: &mut Hand) {
    let steps = &*seen.steps;
    let (title, text, _) = steps.text(lay);
    egui::Window::new("First steps").default_pos([(ctx.content_rect().right() - 330.0).min(300.0), 64.0]).collapsible(false).resizable(false).default_width(300.0).show(ctx, |ui| {
        let done = steps.at >= steps::COUNT;
        ui.horizontal(|ui| {
            ui.label(RichText::new(title).size(17.0).strong().color(Color32::from_rgb(255, 205, 60)));
            if !done {
                ui.label(RichText::new(format!("{} of {}", steps.at + 1, steps::COUNT)).weak());
            }
        });
        ui.label(RichText::new(words(text, seen.pad.on)).size(14.0));
        ui.add(egui::ProgressBar::new(steps.at as f32 / steps::COUNT as f32).desired_height(6.0));
        hand.ask(ui, true, if done { "Go on by myself" } else { "I know this already" }, "They are still in the window with the cities", Ask::Steps(false));
    });
}

/// Asks once more before something is lost.
fn sure(ctx: &egui::Context, memory: &mut Memory, hand: &mut Hand) {
    let Some((text, ask)) = memory.sure.clone() else { return };
    egui::Window::new("Are you sure?").anchor(Align2::CENTER_CENTER, [0.0, 0.0]).collapsible(false).resizable(false).show(ctx, |ui| {
        ui.label(text);
        ui.horizontal(|ui| {
            if hand.button(ui, true, "Yes", "") {
                hand.asked.push(ask);
                memory.sure = None;
                memory.cities = false;
            }
            if hand.button(ui, true, "No", "") {
                memory.sure = None;
            }
        });
    });
}

fn cities(ctx: &egui::Context, memory: &mut Memory, seen: &Seen, hand: &mut Hand) {
    // One may have been added or deleted since.
    let now = ctx.input(|i| i.time);
    if now - memory.listed > 0.5 {
        memory.listed = now;
        memory.list = seen.folder.list(Shelf::Cities);
        memory.prints = seen.folder.list(Shelf::Blueprints);
    }
    let town = &seen.town;
    let changed = town.city.revision() != town.saved;
    let mut open = true;
    egui::Window::new("Cities").open(&mut open).collapsible(false).resizable(false).default_pos([300.0, 60.0]).default_width(280.0).show(ctx, |ui| {
        ui.horizontal(|ui| {
            // Without a keyboard, it still gets a name.
            let free = free("City", |n| memory.list.iter().any(|l| l == n));
            let r = ui.add(egui::TextEdit::singleline(&mut memory.name).hint_text(&free).desired_width(170.0));
            hand.mark("Name", &r);
            if hand.button(ui, true, "Save", "") {
                if memory.name.trim().is_empty() {
                    memory.name = free;
                }
                let ask = Ask::Save(memory.name.clone());
                // Another city with this name is not replaced without a question.
                let other = proper(&memory.name).is_ok_and(|n| n != town.name && seen.folder.has(Shelf::Cities, &n));
                if other {
                    memory.sure = Some((format!("There is a city \"{}\" already. Replace it?", memory.name.trim()), ask));
                } else {
                    hand.asked.push(ask);
                    memory.cities = false;
                }
            }
        });
        let mut leave = |hand: &mut Hand, ask: Ask, cities: &mut bool| {
            if changed && !(town.city.track().pieces.is_empty() && town.city.things().is_empty()) {
                memory.sure = Some(("This city has changes that are not saved. Leave it?".into(), ask));
            } else {
                hand.asked.push(ask);
                *cities = false;
            }
        };
        ui.separator();
        ui.horizontal(|ui| {
            ui.label("New city:");
            for (name, size) in [("Small", 500.0), ("Usual", 1000.0), ("Large", 2000.0)] {
                if hand.button(ui, !crate::DEMO || size <= crate::DEMO_MAP, name, &format!("{size} m wide")) {
                    leave(hand, Ask::New(size), &mut memory.cities);
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("Model cities:");
            for (i, (name, about)) in world::models::ALL.iter().enumerate() {
                if hand.button(ui, true, name, about) {
                    leave(hand, Ask::Model(i), &mut memory.cities);
                }
            }
        });
        ui.separator();
        hand.ask(ui, !seen.steps.on, "Show the first steps", "How to build a roller coaster with a loop", Ask::Steps(true));
        ui.separator();
        if memory.list.is_empty() {
            ui.label("No cities were saved yet.");
        }
        let mut sure = None;
        let shares = !crate::DEMO && seen.shop.steam.is_some();
        egui::ScrollArea::vertical().max_height((ctx.content_rect().height() - 330.0).clamp(120.0, 320.0)).show(ui, |ui| {
            for name in &memory.list {
                ui.horizontal(|ui| {
                    let r = ui.add_sized([if shares { 130.0 } else { 170.0 }, 22.0], egui::Button::new(name).truncate());
                    hand.mark(&format!("Open {name}"), &r);
                    if r.clicked() {
                        leave(hand, Ask::Load(name.clone()), &mut memory.cities);
                    }
                    if proper(name).is_ok() && file(ui, name, *name != town.name || !changed, hand) {
                        hand.asked.push(Ask::Export(Shelf::Cities, name.clone()));
                    }
                    if shares && proper(name).is_ok() {
                        let r = ui.add_enabled(*name == town.name && !changed, egui::Button::new("Share")).on_hover_text("Into the Steam Workshop").on_disabled_hover_text("Open it first, and save what you changed: its picture is what you see now");
                        hand.mark(&format!("Share {name}"), &r);
                        if r.clicked() {
                            sure = Some(share(Shelf::Cities, name));
                        }
                    }
                    if discard(ui, name, hand) {
                        sure = Some((format!("Delete the city \"{name}\"?"), Ask::Discard(Shelf::Cities, name.clone())));
                    }
                });
            }
            for (name, path) in &seen.shop.cities {
                let r = ui.add_sized([260.0, 22.0], egui::Button::new(format!("{name} (Workshop)")).truncate());
                hand.mark(&format!("Visit {name}"), &r);
                if r.clicked() {
                    leave(hand, Ask::Visit(path.clone()), &mut memory.cities);
                }
            }
            let prints = &memory.prints;
            if !prints.is_empty() {
                egui::CollapsingHeader::new("My blueprints").show(ui, |ui| {
                    for name in prints {
                        ui.horizontal(|ui| {
                            ui.add_sized([if shares { 115.0 } else { 155.0 }, 22.0], egui::Label::new(name).truncate());
                            if file(ui, name, true, hand) {
                                hand.asked.push(Ask::Export(Shelf::Blueprints, name.clone()));
                            }
                            if shares && ui.button("Share").on_hover_text("Into the Steam Workshop").clicked() {
                                sure = Some(share(Shelf::Blueprints, name));
                            }
                            if discard(ui, name, hand) {
                                sure = Some((format!("Delete the blueprint \"{name}\"?"), Ask::Discard(Shelf::Blueprints, name.clone())));
                            }
                        });
                    }
                });
            }
        });
        ui.label(RichText::new("To add a city or a blueprint from somebody, drop its file onto the game.").weak());
        if sure.is_some() {
            memory.sure = sure;
        }
    });
    memory.cities &= open;
}

/// The first name with a number that is not taken.
fn free(what: &str, taken: impl Fn(&str) -> bool) -> String {
    (1..).map(|n| format!("{what} {n}")).find(|n| !taken(n)).unwrap()
}

fn share(shelf: Shelf, name: &str) -> (String, Ask) {
    (format!("Share \"{name}\" in the Steam Workshop? Everybody can see it there. Its picture is what you see now, without the panels."), Ask::Share(shelf, name.into()))
}

fn file(ui: &mut egui::Ui, name: &str, can: bool, hand: &mut Hand) -> bool {
    let r = ui.add_enabled(can, egui::Button::new("File")).on_hover_text("Makes a file that you can send to somebody").on_disabled_hover_text("Save it first");
    hand.mark(&format!("File {name}"), &r);
    r.clicked()
}

fn discard(ui: &mut egui::Ui, name: &str, hand: &mut Hand) -> bool {
    let r = ui.button("Delete");
    hand.mark(&format!("Delete {name}"), &r);
    r.clicked()
}

/// What the player likes, in every city.
fn settings(ctx: &egui::Context, seen: &Seen, hand: &mut Hand) {
    let mut now = seen.settings.clone();
    let mut open = true;
    let high = ctx.content_rect().height();
    egui::Window::new("Settings").open(&mut open).collapsible(false).resizable(false).default_pos([300.0, 60.0]).default_width(330.0).show(ctx, |ui| {
        egui::ScrollArea::vertical().max_height((high - 150.0).max(200.0)).show(ui, |ui| {
            let mut tick = |ui: &mut egui::Ui, on: &mut bool, name: &str| {
                let r = ui.checkbox(on, name);
                hand.mark(name, &r);
            };
            ui.strong("Picture");
            ui.horizontal(|ui| {
                tick(ui, &mut now.full, "Full screen");
                tick(ui, &mut now.vsync, "In step with the screen");
            });
            tick(ui, &mut now.smooth, "Smooth edges");
            ui.horizontal(|ui| {
                ui.label("Shadows");
                for (i, name) in crate::display::SHADOWS.iter().enumerate() {
                    let r = ui.selectable_value(&mut now.shadows, i, *name);
                    mark(ui, format!("Shadows {name}"), &r);
                }
            });
            ui.horizontal(|ui| {
                ui.label("Size of the panels");
                // Not while it is dragged: the slider would run away from the mouse.
                for k in [0.8, 1.0, 1.2, 1.4, 1.6] {
                    let name = format!("{:.0} %", k * 100.0);
                    let r = ui.selectable_value(&mut now.scale, k, &name);
                    mark(ui, name, &r);
                }
            });
            ui.separator();
            ui.strong("Sound");
            ui.horizontal(|ui| {
                ui.label("Loudness");
                let mut loud = now.volume * 100.0;
                let r = ui.add(egui::Slider::new(&mut loud, 0.0..=100.0).step_by(5.0).suffix(" %"));
                mark(ui, "Loudness".into(), &r);
                if r.changed() {
                    (now.volume, now.mute) = (loud / 100.0, false);
                }
                tick(ui, &mut now.mute, "Mute");
            });
            ui.horizontal(|ui| {
                ui.label("Music");
                let mut loud = now.music * 100.0;
                let r = ui.add(egui::Slider::new(&mut loud, 0.0..=100.0).step_by(5.0).suffix(" %"));
                mark(ui, "Music".into(), &r);
                if r.changed() {
                    now.music = loud / 100.0;
                }
            });
            ui.separator();
            ui.strong("Mouse and controller");
            ui.horizontal(|ui| {
                ui.label("Turning");
                let mut k = now.turn * 100.0;
                if ui.add(egui::Slider::new(&mut k, 20.0..=300.0).step_by(10.0).suffix(" %")).changed() {
                    now.turn = k / 100.0;
                }
            });
            tick(ui, &mut now.flip, "Up and down the other way");
            tick(ui, &mut now.blue, "Blue bars for the other ways of junctions");
            let r = egui::CollapsingHeader::new(format!("Achievements: {} of {}", now.won.len(), crate::awards::ALL.len())).id_salt("won").show(ui, |ui| {
                for (id, title, text) in crate::awards::ALL {
                    let won = now.won.contains(id);
                    ui.label(if won { RichText::new(title).strong().color(Color32::from_rgb(255, 205, 60)) } else { RichText::new(title) });
                    ui.label(RichText::new(text).weak());
                }
            });
            mark(ui, "Achievements".into(), &r.header_response);
            egui::CollapsingHeader::new("Buttons of a controller").default_open(seen.pad.on).show(ui, |ui| {
                egui::Grid::new("pad").num_columns(2).show(ui, |ui| {
                    for (a, b) in crate::pad::HELP {
                        ui.label(a);
                        ui.label(RichText::new(b).weak());
                        ui.end_row();
                    }
                });
            });
        });
    });
    // It is closed with the cross too.
    now.open &= open;
    if now != *seen.settings {
        hand.asked.push(Ask::Set(now));
    }
}

/// The brushes, and the water.
fn land(ctx: &egui::Context, memory: &Memory, town: &Town, lay: &mut Lay, hand: &mut Hand) {
    egui::Window::new("Land").default_pos([ctx.content_rect().right() - 312.0, 12.0]).default_width(290.0).resizable(false).show(ctx, |ui| {
        ui.spacing_mut().slider_width = 130.0;
        let b = &mut lay.brush;
        ui.horizontal(|ui| {
            for (s, name) in [(Stroke::Raise, "Raise"), (Stroke::Lower, "Lower"), (Stroke::Smooth, "Smooth"), (Stroke::Flatten, "Flatten"), (Stroke::Paint, "Paint")] {
                let r = ui.selectable_value(&mut b.stroke, s, name);
                hand.mark(name, &r);
            }
        });
        ui.horizontal(|ui| {
            ui.label("Size");
            ui.add(egui::Slider::new(&mut b.radius, RADIUS[0]..=RADIUS[1]).logarithmic(true).fixed_decimals(0).suffix(" m"));
        });
        if b.stroke == Stroke::Paint {
            ui.horizontal_wrapped(|ui| {
                for p in world::Paint::ALL {
                    let [r, g, bl] = crate::map::color(p).map(|c| (c * 255.0) as u8);
                    let (rect, c) = ui.allocate_exact_size(egui::vec2(30.0, 26.0), egui::Sense::click());
                    ui.painter().rect_filled(rect, 3.0, Color32::from_rgb(r, g, bl));
                    if b.paint == p {
                        ui.painter().rect_stroke(rect, 3.0, egui::Stroke::new(2.0, Color32::WHITE), egui::StrokeKind::Outside);
                    }
                    let name = format!("{p:?}");
                    hand.mark(&name, &c);
                    if c.on_hover_text(name).clicked() {
                        b.paint = p;
                    }
                }
            });
        } else {
            ui.horizontal(|ui| {
                ui.label("Force");
                ui.add(egui::Slider::new(&mut b.force, 1.0..=10.0).fixed_decimals(0));
            });
        }
        ui.label(RichText::new(match b.stroke {
            Stroke::Raise | Stroke::Lower => "Track stays where it is. It gets banks, cuttings, bridges or tunnels by itself.",
            Stroke::Smooth => "Takes away bumps and steps.",
            Stroke::Flatten => "Makes everything as high as the place where you begin.",
            Stroke::Paint => "Steep land shows its earth, except for rock, snow and paving.",
        }).weak());
        ui.separator();
        ui.horizontal(|ui| {
            ui.label("Water at");
            let was = town.city.ground().land().water();
            let mut now = was;
            let r = ui.add(egui::Slider::new(&mut now, world::land::LOWEST..=60.0).step_by(0.5).suffix(" m").clamping(egui::SliderClamping::Edits));
            hand.mark("Water at", &r);
            if (now - was).abs() > 0.2501 {
                hand.asked.push(Ask::Water(now, memory.stroke));
            }
        });
        ui.label(RichText::new("Land that is lower fills with water.").weak());
    });
}

/// A button with a picture. It can be dragged into the world too.
fn picture(ui: &mut egui::Ui, name: &str, lines: &Lines, on: bool) -> egui::Response {
    let size = egui::vec2(60.0, 60.0);
    let (rect, r) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
    if ui.is_rect_visible(rect) {
        let look = if on { &ui.visuals().widgets.active } else { ui.style().interact(&r) };
        let fill = if on { ui.visuals().selection.bg_fill } else { look.bg_fill };
        let p = ui.painter();
        p.rect_filled(rect, 5.0, fill);
        let mid = rect.center() - egui::vec2(0.0, 10.0);
        for l in lines {
            let points: Vec<egui::Pos2> = l.iter().map(|[x, y]| mid + egui::vec2(*x, *y) * 16.0).collect();
            p.line(points, egui::Stroke::new(2.5, Color32::from_rgb(235, 225, 200)));
        }
        let text = egui::WidgetText::from(RichText::new(name).size(10.0)).into_galley(ui, Some(egui::TextWrapMode::Wrap), 57.0, egui::TextStyle::Small);
        let at = egui::pos2(rect.center().x - text.size().x / 2.0, rect.bottom() - 2.0 - text.size().y.min(26.0));
        ui.painter().galley(at, text, ui.visuals().text_color());
    }
    r.on_hover_text(name)
}

fn toolbox(ctx: &egui::Context, memory: &mut Memory, seen: &Seen, lay: &mut Lay, yard: &mut Yard, hand: &mut Hand) {
    let town = &seen.town;
    let high = ctx.content_rect().height();
    egui::Window::new(if crate::DEMO { "Toolbox of the demo" } else { "Toolbox" }).anchor(Align2::LEFT_TOP, [12.0, 12.0]).collapsible(false).resizable(false).default_width(236.0).show(ctx, |ui| {
        ui.horizontal(|ui| {
            if hand.button(ui, true, "Cities", "Save, open, or begin a new one") {
                memory.cities = !memory.cities;
                memory.listed = f64::MIN;
                memory.name.clone_from(&town.name);
            }
            if hand.button(ui, true, "Settings", "Picture, sound and controls") {
                hand.asked.push(Ask::Set(crate::files::Settings { open: !seen.settings.open, ..seen.settings.clone() }));
            }
        });
        ui.horizontal(|ui| {
            hand.ask(ui, town.city.can_undo(), "Undo", "Cmd Z", Ask::Undo);
            hand.ask(ui, town.city.can_redo(), "Redo", "Shift Cmd Z", Ask::Redo);
            hand.ask(ui, lay.clip.is_some(), "Paste", "Cmd V", Ask::Paste);
        });
        ui.horizontal(|ui| {
            for (tool, name, tip) in [(Tool::Select, "Select", "Esc"), (Tool::Draw, "Draw", "Draw track by hand. Key 6"), (Tool::Join, "Join", "Connect two ends. Key 7"), (Tool::Land, "Land", "Shape and paint the land. Key 8")] {
                let r = ui.selectable_label(lay.tool == tool, name).on_hover_text(tip);
                hand.mark(name, &r);
                if r.clicked() {
                    hand.asked.push(Ask::Tool(tool));
                }
            }
        });
        if lay.tool == Tool::Select {
            let mut on = lay.several;
            let r = ui.checkbox(&mut on, "Choose several").on_hover_text("Every click chooses one more, and a drag draws a frame. The same as holding Shift");
            hand.mark("Choose several", &r);
            if r.clicked() {
                hand.asked.push(Ask::Several(on));
            }
        }
        if lay.tool == Tool::Draw {
            ui.horizontal(|ui| {
                ui.label("Draw");
                for (own, name) in [(Own::new(), "rails"), (kit::road_own(), "a road"), (kit::coaster_own(), "a coaster")] {
                    let r = ui.selectable_label(lay.sort() == Sort::of(&own), name);
                    hand.mark(&format!("Draw {name}"), &r);
                    if r.clicked() {
                        lay.change_to(&own);
                    }
                }
            });
        }
        hand.ask(ui, town.city.solved().open.len() > 1, "Close gap", "Joins the two ends that belong together best. Key C", Ask::Close);
        shelves(ui, memory, seen, lay, hand, (high - 380.0).max(150.0));
        if town.city.track().pieces.is_empty() {
            ui.horizontal(|ui| {
                hand.ask(ui, true, "Lay an example circuit", "", Ask::Example);
            });
        }
        ui.separator();
        ui.horizontal(|ui| {
            ui.label("Time");
            ui.spacing_mut().slider_width = 80.0;
            let mut hour = town.city.hour;
            let r = ui.add(egui::Slider::new(&mut hour, 0.0..=23.9).step_by(0.25).custom_formatter(|h, _| format!("{:02}:{:02}", h as u32, (h.fract() * 60.0) as u32)).clamping(egui::SliderClamping::Never));
            hand.mark("Time", &r);
            // Rounded without being touched, it would never go on.
            if r.changed() {
                hand.asked.push(Ask::Hour(hour));
            }
            let r = ui.selectable_label(seen.clock.runs, "Passes").on_hover_text("Day and night come and go by themselves");
            hand.mark("Passes", &r);
            if r.clicked() {
                hand.asked.push(Ask::Clock);
            }
        });
        trains(ui, yard, town, lay, hand);
        cars(ui, memory, &seen.streets, town, hand);
    });
}

/// The shelves of a section. One without its own is a shelf itself.
fn inside(section: &(&'static str, &'static [&'static str])) -> Vec<&'static str> {
    if section.1.is_empty() { vec![section.0] } else { section.1.to_vec() }
}

/// What can be built, as a tree. One branch of it is open at a time.
fn shelves(ui: &mut egui::Ui, memory: &mut Memory, seen: &Seen, lay: &mut Lay, hand: &mut Hand, high: f32) {
    let kit = &*seen.kit;
    let place = |name: &str| kit::TREE.iter().find_map(|t| inside(t).into_iter().find(|s| kit.shelf(s).iter().any(|i| i.0 == name)).map(|s| [Some(t.0), Some(s)]));
    // The first steps point at something new, or a script looks for it.
    let hint = hand.marks.hint.map(|h| h.0);
    let shown = if hint != memory.hinted { hint } else { None };
    memory.hinted = hint;
    if let Some(p) = shown.or(hand.marks.wanted.as_deref()).and_then(place) {
        memory.open = p;
    }
    // Where the player is in the tree, to search only there.
    let here = memory.open[1].or(memory.open[0]);
    ui.horizontal(|ui| {
        let r = ui.add(egui::TextEdit::singleline(&mut memory.search).hint_text(match here { Some(h) if memory.local => format!("Search in {h}"), _ => "Search everything".into() }).desired_width(188.0));
        hand.mark("Search", &r);
        let r = ui.add_enabled(!memory.search.is_empty(), egui::Button::new("×")).on_hover_text("Back to the sections");
        hand.mark("Clear the search", &r);
        if r.clicked() {
            memory.search.clear();
        }
    });
    if let Some(here) = here {
        ui.horizontal(|ui| {
            for (local, name, text) in [(false, "Search everywhere", "Everywhere".to_string()), (true, "Search only here", format!("In {here}"))] {
                let r = ui.selectable_label(memory.local == local, RichText::new(text).size(12.0)).on_hover_text(name);
                hand.mark(name, &r);
                if r.clicked() {
                    memory.local = local;
                }
            }
        });
    }
    let find = memory.search.trim().to_lowercase();
    egui::ScrollArea::vertical().max_height(high).auto_shrink([false, true]).show(ui, |ui| {
        ui.set_width(222.0);
        ui.spacing_mut().item_spacing = egui::vec2(5.0, 5.0);
        if !find.is_empty() {
            let mut any = false;
            for section in &kit::TREE {
                for s in inside(section) {
                    if memory.local && here.is_some_and(|h| h != s && h != section.0) {
                        continue;
                    }
                    // A shelf is found by its own name too.
                    let whole = s.to_lowercase().split(" ").any(|w| w.starts_with(&find));
                    let found: Vec<_> = kit.shelf(s).into_iter().filter(|i| whole || i.0.to_lowercase().contains(&find)).collect();
                    if !found.is_empty() {
                        any = true;
                        ui.label(RichText::new(if s == section.0 { s.to_string() } else { format!("{} › {s}", section.0) }).weak());
                        ui.horizontal_wrapped(|ui| wares(ui, seen, found, lay, hand));
                    }
                }
            }
            if !any {
                ui.label(match here { Some(h) if memory.local => format!("Nothing in {h} has that name."), _ => "Nothing here has that name.".into() });
            }
            return;
        }
        for section in &kit::TREE {
            let count: usize = inside(section).iter().map(|s| kit.shelf(s).len()).sum();
            if count == 0 {
                continue;
            }
            let open = memory.open[0] == Some(section.0);
            if branch(ui, section.0, count, open, 0.0, hand) {
                memory.open = [(!open).then_some(section.0), None];
            }
            if !open {
                continue;
            }
            if section.1.is_empty() {
                ui.horizontal_wrapped(|ui| wares(ui, seen, kit.shelf(section.0), lay, hand));
            }
            for s in section.1 {
                let open = memory.open[1] == Some(*s);
                if branch(ui, s, kit.shelf(s).len(), open, 14.0, hand) {
                    memory.open[1] = (!open).then_some(*s);
                }
                if open {
                    ui.horizontal_wrapped(|ui| wares(ui, seen, kit.shelf(s), lay, hand));
                }
            }
        }
    });
}

/// One line of the tree. Says whether it was clicked.
fn branch(ui: &mut egui::Ui, name: &str, count: usize, open: bool, indent: f32, hand: &mut Hand) -> bool {
    let (rect, r) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 26.0), egui::Sense::click());
    hand.mark(name, &r);
    if ui.is_rect_visible(rect) {
        let rect = rect.with_min_x(rect.left() + indent);
        let v = ui.visuals();
        let p = ui.painter();
        p.rect_filled(rect, 4.0, if r.hovered() { v.widgets.hovered.bg_fill } else if open { v.widgets.active.bg_fill.gamma_multiply(0.7) } else { v.widgets.inactive.bg_fill });
        let c = egui::pos2(rect.left() + 12.0, rect.center().y);
        let arrow = if open { [(-4.0, -2.0), (4.0, -2.0), (0.0, 3.0)] } else { [(-2.0, -4.0), (3.0, 0.0), (-2.0, 4.0)] };
        p.add(egui::Shape::convex_polygon(arrow.map(|(x, y)| c + egui::vec2(x, y)).to_vec(), v.text_color(), egui::Stroke::NONE));
        p.text(egui::pos2(rect.left() + 24.0, rect.center().y), Align2::LEFT_CENTER, name, egui::FontId::proportional(14.0), if open { v.strong_text_color() } else { v.text_color() });
        p.text(egui::pos2(rect.right() - 8.0, rect.center().y), Align2::RIGHT_CENTER, count, egui::FontId::proportional(11.0), v.weak_text_color());
    }
    r.clicked()
}

/// The pictures of what is on a shelf.
fn wares(ui: &mut egui::Ui, seen: &Seen, all: Vec<(&str, &Lines, Ask)>, lay: &mut Lay, hand: &mut Hand) {
    let kit = &*seen.kit;
    for (name, lines, ask) in all {
        let on = match &ask {
            Ask::Item(i) => { let i = &kit.items[*i]; lay.tool == Tool::Piece && lay.kind == i.kind && lay.sort() == Sort::of(&i.own) && ["drive", "shed"].iter().all(|k| lay.own.get(*k) == i.own.get(*k)) }
            Ask::Stand(i) => lay.holds(&kit.stands[*i].clip),
            Ask::Print(i) => lay.holds(&kit.prints[*i].clip),
            _ => false,
        };
        let r = picture(ui, name, lines, on);
        hand.mark(name, &r);
        choose(&r, lay, hand, ask);
    }
}

fn choose(r: &egui::Response, lay: &mut Lay, hand: &mut Hand, ask: Ask) {
    if r.drag_started() {
        lay.carried = true;
        hand.asked.push(ask);
    } else if r.clicked() {
        hand.asked.push(ask);
    }
}

/// What the bar under the mouse is, and what a click does.
fn points(ctx: &egui::Context, seen: &Seen, hand: &mut Hand) {
    let city = &seen.town.city;
    let k = ctx.zoom_factor();
    for b in &seen.bars.all {
        let now = city.switch(b.at);
        for (i, at) in b.seen.iter().enumerate().filter_map(|(i, p)| Some((i, (*p)?))) {
            // Panels are in front of the world.
            let at = egui::pos2(at.x / k, at.y / k);
            if ctx.layer_id_at(at).is_none_or(|l| l.order == egui::Order::Background) {
                hand.marks.at.insert(if i == now { format!("Bar {} {}", b.at.0, b.at.1) } else { format!("Blue bar {} {}", b.at.0, b.at.1) }, Vec2::new(at.x, at.y));
            }
        }
    }
    let Some(((at, way), mouse)) = seen.bars.over.zip(seen.pointer.at) else { return };
    let Some(p) = city.solved().piece(at.0) else { return };
    let (sides, now) = (sim::sides(p, at.1), city.switch(at));
    let name = |i: usize| sides.get(i).map_or("the next way".into(), |s| s.to_lowercase());
    let to = if way == now { (way + 1) % sides.len().max(1) } else { way };
    let mode = if city.auto().contains(&at) { "automatic" } else { "manual" };
    let text = format!("Now {}, {mode}. Click: {}. Right-click: more.", name(now), name(to));
    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
    let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("point tip")));
    let words = p.layout_no_wrap(text, egui::FontId::proportional(14.0), Color32::WHITE);
    let size = words.size() + egui::vec2(14.0, 8.0);
    let screen = ctx.content_rect();
    let corner = egui::pos2((mouse.x / k + 14.0).min(screen.right() - size.x - 4.0), (mouse.y / k + 18.0).min(screen.bottom() - size.y - 4.0));
    p.rect_filled(egui::Rect::from_min_size(corner, size), 4.0, Color32::from_black_alpha(215));
    p.galley(corner + egui::vec2(7.0, 4.0), words, Color32::WHITE);
}

/// The two ways that a point can work.
fn modes(ui: &mut egui::Ui, town: &Town, at: track::End, hand: &mut Hand) {
    let auto = town.city.auto().contains(&at);
    let dot = |c: [f32; 3]| Color32::from_rgb((c[0] * 255.0) as u8, (c[1] * 255.0) as u8, (c[2] * 255.0) as u8);
    for (on, name, color, tip) in [(false, "Manual", bars::YELLOW, "Stays as you set it. A yellow bar"), (true, "Automatic", bars::GREEN, "Goes to its next way after every train. A green bar")] {
        let r = ui.add(egui::Button::new(RichText::new(name).color(if auto == on { dot(color) } else { ui.visuals().text_color() })).selected(auto == on));
        hand.mark(name, &r);
        if r.on_hover_text(tip).clicked() && auto != on {
            hand.asked.push(Ask::Auto(at, on));
        }
    }
}

/// What the right button opens: everything that can be done with what is chosen.
fn menu(ctx: &egui::Context, town: &Town, lay: &mut Lay, hand: &mut Hand) {
    let Some(m) = &mut lay.menu else { return };
    let (k, fresh) = (ctx.zoom_factor(), std::mem::take(&mut m.fresh));
    let (at, bridge) = (egui::pos2(m.at.x / k, m.at.y / k), m.bridge.clone());
    let n = lay.chosen.len();
    let one = lay.chosen.iter().next().copied().filter(|_| n == 1);
    let piece = one.and_then(|id| town.city.track().piece(id));
    let thing = one.and_then(|id| town.city.things().get(&id));
    let point = m.point;
    if let Some(p) = point {
        let before = hand.asked.len();
        let shown = egui::Area::new(egui::Id::new("menu")).order(egui::Order::Foreground).fixed_pos(at).constrain(true).show(ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.label(RichText::new("This point of the junction").strong());
                ui.horizontal(|ui| sides(ui, town, p, false, hand));
                ui.horizontal(|ui| modes(ui, town, p, hand));
            });
        });
        if hand.asked.len() > before || !fresh && ctx.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !shown.response.rect.contains(p))) {
            lay.menu = None;
        }
        return;
    }
    let shown = egui::Area::new(egui::Id::new("menu")).order(egui::Order::Foreground).fixed_pos(at).constrain(true).show(ctx, |ui| {
        egui::Frame::popup(ui.style()).show(ui, |ui| {
            ui.set_width(210.0);
            let title = match (piece, thing) {
                (Some(p), _) => town.city.track().name(p),
                (_, Some(t)) => t.name().into(),
                _ if n > 0 => format!("{n} pieces"),
                _ => "Nothing is chosen".into(),
            };
            ui.label(RichText::new(title).strong());
            let mut row = |ui: &mut egui::Ui, on: bool, text: &str, key: &str, ask: Ask| {
                let r = ui.add_enabled(on, egui::Button::new(if ask == Ask::Bridge && on { RichText::new(text).strong().color(Color32::from_rgb(255, 205, 60)) } else { text.into() }).shortcut_text(key).frame(false).min_size(egui::vec2(210.0, 24.0)));
                // Others have the same names in their panels.
                hand.mark(&format!("Menu {text}"), &r);
                if r.clicked() {
                    hand.asked.push(ask);
                }
            };
            if let Some(b) = &bridge {
                row(ui, b.is_ok(), "Bridge the gap", "J", Ask::Bridge);
                if let Err(e) = b {
                    ui.label(RichText::new(e).weak());
                }
                ui.separator();
            } else if piece.is_some() {
                ui.label(RichText::new("Shift and click another track, then right-click to bridge the two.").weak());
                ui.separator();
            }
            if let Some(Thing { id, what: What::House(_), .. }) = thing {
                row(ui, true, "Change this building", "B", Ask::Open(*id));
            }
            if let Some(p) = piece {
                if town.city.solved().piece(p.id).is_some_and(|p| p.points().len() == 1) {
                    row(ui, true, "Switch the junction", "X", Ask::Switch);
                }
                row(ui, true, "Lay more like it", "", Ask::Like(p.id));
            }
            if n > 0 {
                row(ui, true, if n > 1 { "Move together" } else { "Move" }, "G", Ask::Carry);
                row(ui, true, "Turn", "R", Ask::Turn(-15.0));
                row(ui, true, "Duplicate", "Cmd D", Ask::Duplicate);
                row(ui, true, "Copy", "Cmd C", Ask::Copy);
                row(ui, true, "Cut", "Cmd X", Ask::Cut);
            }
            row(ui, lay.clip.is_some(), "Paste", "Cmd V", Ask::Paste);
            if n > 0 {
                row(ui, true, "Remove", "Delete", Ask::Remove);
                ui.separator();
                row(ui, true, "Choose all connected", "L", Ask::Connected);
            }
            row(ui, true, if lay.several { "Choose only one" } else { "Choose several" }, "", Ask::Several(!lay.several));
        });
    });
    // A click on another panel closes it too.
    if !fresh && ctx.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !shown.response.rect.contains(p))) {
        lay.menu = None;
    }
}

/// The ways from a point of a junction, to choose one.
fn sides(ui: &mut egui::Ui, town: &Town, at: track::End, large: bool, hand: &mut Hand) {
    let Some(p) = town.city.solved().piece(at.0) else { return };
    let mut all: Vec<(usize, String)> = sim::sides(p, at.1).into_iter().enumerate().collect();
    let now = town.city.switch(at);
    // From left to right, as they are seen.
    all.sort_by_key(|(i, s)| if s.starts_with("Left") { -(*i as i32) - 100 } else if s.starts_with("Right") { *i as i32 + 100 } else { 0 });
    for (i, name) in all {
        let text = if large { RichText::new(&name).size(17.0).strong() } else { RichText::new(&name) };
        let mut b = egui::Button::new(text).selected(i == now);
        if large {
            b = b.min_size(egui::vec2(84.0, 32.0));
        }
        let r = ui.add(b);
        hand.mark(&name, &r);
        if r.hovered() {
            ui.data_mut(|d| d.insert_temp(egui::Id::new("point"), Some(at)));
        }
        if r.clicked() {
            hand.asked.push(Ask::Throw(at, i));
        }
    }
}

fn ride(ctx: &egui::Context, car: usize, seat: usize, yard: &mut Yard, town: &Town, hand: &mut Hand) {
    egui::Window::new("Ride").anchor(Align2::CENTER_BOTTOM, [0.0, -16.0]).title_bar(false).resizable(false).show(ctx, |ui| {
        if let Some(e) = yard.ahead() {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Next junction").size(17.0).strong());
                sides(ui, town, e, true, hand);
                ui.label(RichText::new("Key X").weak());
            });
            ui.separator();
        }
        ui.horizontal(|ui| {
            let coaster = yard.run().is_some_and(|r| r.sort == Sort::Coaster);
            let place = if coaster { format!("Car {}, seat {}", car + 1, seat + 1) } else if car == 0 { "Driver".into() } else { format!("Coach {car}, seat {}", seat + 1) };
            ui.label(RichText::new(place).strong());
            hand.ask(ui, true, "Next seat", "Key V", Ask::NextSeat);
            drive(ui, yard, town, hand);
            hand.ask(ui, true, "Get out", "Esc", Ask::Leave);
        });
        if let Some(id) = yard.run().map(|r| r.id) {
            ui.horizontal(|ui| orders(ui, yard, town, id, hand));
        }
        if let Some((t, at)) = yard.train().filter(|t| t.coast.is_some()).zip(train::middle(yard)) {
            let under = town.city.ground().height(at.x, at.z);
            ui.label(format!("{:.0} m high   {:.1} G   Fastest: {:.0} km/h", (at.y - under).max(0.0), yard.weight(), t.coast.as_ref().unwrap().fastest * world::SCALE * 3.6));
        }
        ui.label("Drag to look around.");
    });
}

fn drives(ctx: &egui::Context, id: u64, seat: usize, streets: &Streets, hand: &mut Hand) {
    let Some((sort, _)) = streets.pose(id) else { return };
    egui::Window::new("Ride").anchor(Align2::CENTER_BOTTOM, [0.0, -16.0]).title_bar(false).resizable(false).show(ctx, |ui| {
        ui.horizontal(|ui| {
            let what = ["Car", "Small car", "Van", "Bus"][sort];
            ui.label(RichText::new(format!("{what}, seat {} of {}", seat + 1, seats(sort).len())).strong());
            ui.add_sized([60.0, 18.0], egui::Label::new(format!("{:.0} km/h", streets.speed(id) * world::SCALE * 3.6)));
            hand.ask(ui, true, "Next seat", "Then the next car. Key V", Ask::NextSeat);
            hand.ask(ui, true, "Get out", "Esc", Ask::Leave);
        });
        ui.label("Drag to look around.");
    });
}

fn cars(ui: &mut egui::Ui, memory: &Memory, streets: &Streets, town: &Town, hand: &mut Hand) {
    if streets.roads.is_empty() {
        return;
    }
    ui.separator();
    ui.horizontal(|ui| {
        ui.label("Cars");
        ui.spacing_mut().slider_width = 90.0;
        let was = town.city.cars();
        let mut now = was;
        let r = ui.add(egui::Slider::new(&mut now, 0..=world::MOST_CARS).clamping(egui::SliderClamping::Edits));
        hand.mark("Cars", &r);
        if now != was {
            hand.asked.push(Ask::Cars(now, memory.stroke));
        }
        hand.ask(ui, !streets.poses.is_empty(), "Ride in one", "", Ask::Drive);
    });
    let room = streets.roads.room();
    if room < town.city.cars() as usize {
        ui.label(RichText::new(format!("These roads have room for {room}.")).weak());
    }
}

fn trains(ui: &mut egui::Ui, yard: &mut Yard, town: &Town, lay: &Lay, hand: &mut Hand) {
    let n = yard.cars();
    // For the track that the player works on now.
    let site = Yard::site(town, lay);
    let coaster = yard.run().is_some_and(|r| r.sort == Sort::Coaster);
    if n == 0 || site.is_some_and(|p| yard.on(town, p).is_none()) {
        hand.ask(ui, site.is_some(), "Put a train on the track", "Key T", Ask::NewTrain);
    } else if !coaster {
        hand.ask(ui, true, "Send out another train", "Out of the factory. Key T", Ask::NewTrain);
    }
    let Some(id) = yard.run().map(|r| r.id) else { return };
    ui.horizontal(|ui| {
        ui.label(RichText::new(format!("{} {id}", if coaster { "Coaster train" } else { "Train" })).strong());
        let all = yard.trains().count();
        if all > 1 {
            hand.ask(ui, true, "Next train", &format!("There are {all}"), Ask::NextTrain);
        }
        ui.label(RichText::new(yard.status(town, id)).weak());
    });
    if coaster {
        ui.horizontal(|ui| {
            ui.label("Cars");
            hand.ask(ui, n > 1, "−", "", Ask::Train(n - 1));
            ui.label(n.to_string());
            hand.ask(ui, n < train::MOST, "+", "", Ask::Train(n + 1));
            hand.ask(ui, true, "Put away", "Key T", Ask::Train(0));
        });
    }
    ui.horizontal(|ui| drive(ui, yard, town, hand));
    ui.horizontal_wrapped(|ui| {
        orders(ui, yard, town, id, hand);
        hand.ask(ui, true, "Ride in it", "Key F", Ask::Ride);
    });
}

/// Where a train can be sent.
fn orders(ui: &mut egui::Ui, yard: &Yard, town: &Town, id: u32, hand: &mut Hand) {
    let Some((r, t)) = yard.trains().find(|t| t.0.id == id) else { return };
    if yard.stored(town, id) {
        hand.ask(ui, true, "Send it out", "Out of the storage", Ask::Depart(id));
    } else if yard.stands(town, id) {
        let left = t.coast.as_ref().and_then(|c| c.left()).unwrap_or(t.left());
        let b = ui.button(format!("Leave now ({:.0} s)", left.ceil()));
        hand.mark("Leave now", &b);
        if b.clicked() {
            hand.asked.push(Ask::Depart(id));
        }
    }
    if r.sort == Sort::Coaster {
        return;
    }
    if t.goal().is_some() {
        hand.ask(ui, true, "Do not go there", yard.status(town, id).as_str(), Ask::Send(id, None));
        return;
    }
    let (home, store) = (yard.has(town, id, Shed::Factory), yard.has(town, id, Shed::Storage));
    let mut send = |ui: &mut egui::Ui, on: bool, text: &str, tip: &str, why: &str, shed: Shed| {
        let b = ui.add_enabled(on, egui::Button::new(text));
        hand.mark(text, &b);
        if b.on_hover_text(tip).on_disabled_hover_text(why).clicked() {
            hand.asked.push(Ask::Send(id, Some(shed)));
        }
    };
    send(ui, home, "To the factory", "It finds the way by itself, and sets the junctions for it", "There is no train factory on this track", Shed::Factory);
    if !yard.stored(town, id) {
        send(ui, store, "To the storage", "It finds the way by itself, and stays there until you send it out", "There is no train storage on this track", Shed::Storage);
    }
    if !home {
        hand.ask(ui, true, "Take it off", "There is no factory on this track where it could go", Ask::Lift(id));
    }
}

/// Starts and stops the train, and sets its speed.
fn drive(ui: &mut egui::Ui, yard: &Yard, town: &Town, hand: &mut Hand) {
    let (Some(t), Some(s)) = (yard.train(), yard.run().and_then(|r| town.city.trains().get(&r.id))) else { return };
    hand.ask(ui, true, if t.running { "Stop" } else { "Go" }, "Space", Ask::Go);
    let k = world::SCALE * 3.6;
    if t.coast.is_some() {
        // Nobody drives it. It is as fast as it rolls.
        ui.add_sized([60.0, 18.0], egui::Label::new(format!("{:.0} km/h", t.speed() * k)));
        return;
    }
    let mut fast = s.speed * k;
    ui.spacing_mut().slider_width = 80.0;
    ui.add(egui::Slider::new(&mut fast, 10.0..=90.0).step_by(5.0).fixed_decimals(0).suffix(" km/h").clamping(egui::SliderClamping::Edits));
    // Rounded without being touched, it would be a change in every frame.
    if moved(s.speed * k, fast, 5.0) {
        hand.asked.push(Ask::Speed(fast / k));
    }
}

// ---- The track editor ----

/// Remembers where something is, for scripts. Used where no hand is around.
fn mark(ui: &egui::Ui, name: String, r: &egui::Response) {
    if r.interact_rect.contains(r.rect.center()) {
        ui.data_mut(|d| d.get_temp_mut_or_default::<Vec<(String, egui::Pos2)>>(egui::Id::new("marks")).push((name, r.rect.center())));
    } else if ui.data(|d| d.get_temp::<String>(egui::Id::new("wanted"))).is_some_and(|w| w == name) {
        r.scroll_to_me_animation(Some(egui::Align::Center), egui::style::ScrollAnimation::none());
    }
}

fn chips<T: PartialEq + Copy>(ui: &mut egui::Ui, label: &str, now: &mut T, list: &[(&str, T)]) {
    ui.horizontal(|ui| {
        ui.label(label);
        for (name, v) in list {
            let r = ui.selectable_value(now, *v, *name);
            mark(ui, format!("{label} {name}"), &r);
        }
    });
}

/// A slider rounds what it shows, also when nobody touches it. That alone must
/// not change a piece.
fn moved(was: f64, now: f64, step: f64) -> bool {
    (now - was).abs() > step * 0.5 + 1e-9
}

/// A length of track, in metres of the world.
fn metres(ui: &mut egui::Ui, label: &str, mm: &mut f64, range: [f64; 2]) {
    let was = *mm * world::SCALE;
    let mut m = was;
    let r = egui::Slider::new(&mut m, range[0] * world::SCALE..=range[1] * world::SCALE).fixed_decimals(1).suffix(" m");
    ui.horizontal(|ui| {
        ui.label(label);
        ui.add(r.clamping(egui::SliderClamping::Edits));
    });
    if moved(was, m, 0.1) {
        *mm = m / world::SCALE;
    }
}

fn slide(ui: &mut egui::Ui, label: &str, v: &mut f64, range: [f64; 2], step: f64, unit: &str) {
    let mut now = *v;
    ui.horizontal(|ui| {
        ui.label(label);
        ui.add(egui::Slider::new(&mut now, range[0]..=range[1]).step_by(step).suffix(unit).clamping(egui::SliderClamping::Edits));
    });
    if moved(*v, now, step) {
        *v = now;
    }
}

fn long(ui: &mut egui::Ui, l: &mut Len, unit: f64) {
    let was = l.mm(unit) / unit;
    let mut now = was;
    chips(ui, "Length", &mut now, &[("¼", 0.25), ("½", 0.5), ("1", 1.0), ("2", 2.0), ("4", 4.0), ("8", 8.0)]);
    if now != was {
        *l = Len::Units(now);
    }
    let mut mm = l.mm(unit);
    metres(ui, "", &mut mm, [20.0, 2400.0]);
    if (mm - l.mm(unit)).abs() > 1e-6 {
        *l = Len::Mm(mm.round());
    }
}

fn set(own: &mut Own, name: &str, was: f64, now: f64) {
    if was != now {
        own.insert(name.into(), now.into());
    }
}

/// What a piece is: its size and its way.
fn shape(ui: &mut egui::Ui, kind: &mut Kind, own: &mut Own, base: &Fields, unit: f64) {
    let f = base.with(own);
    let (mut radius, mut angle) = (f.radius, f.angle);
    let round = |ui: &mut egui::Ui, radius: &mut f64| {
        if f.is_road() {
            chips(ui, "Curve", radius, &[("Tight", 120.0), ("Usual", 180.0), ("Wide", 360.0)]);
        } else if f.is_coaster() {
            chips(ui, "Curve", radius, &[("Tight", 140.0), ("Usual", 200.0), ("Wide", 320.0)]);
        } else {
            chips(ui, "Curve", radius, &[("Tight", 240.0), ("Usual", 360.0), ("Wide", 600.0)]);
        }
        metres(ui, "Radius", radius, [if f.sort() == Sort::Rails { 150.0 } else { 100.0 }, 2000.0]);
    };
    let climb = if f.is_coaster() { [-700.0, 700.0] } else { [-200.0, 200.0] };
    let turn = |ui: &mut egui::Ui, angle: &mut f64, most: f64| {
        chips(ui, "Angle", angle, &[("15°", 15.0), ("30°", 30.0), ("45°", 45.0), ("90°", 90.0)]);
        slide(ui, "", angle, [5.0, most], 1.0, "°");
    };
    let side = |ui: &mut egui::Ui, left: &mut bool| {
        ui.horizontal(|ui| {
            ui.label("To the");
            ui.selectable_value(left, true, "left");
            ui.selectable_value(left, false, "right");
        });
    };
    match kind {
        Kind::Straight { length, rise } => {
            long(ui, length, unit);
            metres(ui, "Climbs", rise, climb);
        }
        Kind::Curve { left, rise } => {
            side(ui, left);
            round(ui, &mut radius);
            turn(ui, &mut angle, 180.0);
            metres(ui, "Climbs", rise, climb);
        }
        Kind::Helix { left, turns, rise } => {
            side(ui, left);
            round(ui, &mut radius);
            slide(ui, "Turns", turns, [0.5, 6.0], 0.25, "");
            metres(ui, "Climbs each turn", rise, [-150.0, 150.0]);
        }
        Kind::Bridge { length, height } => {
            long(ui, length, unit);
            metres(ui, "Height", height, [10.0, 300.0]);
        }
        Kind::Junction { fork, length } => {
            ui.horizontal(|ui| {
                ui.label("Branch");
                for (k, n) in [(track::Fork::Left, "left"), (track::Fork::Right, "right"), (track::Fork::Y, "both")] {
                    ui.selectable_value(fork, k, n);
                }
            });
            if *fork != track::Fork::Y {
                long(ui, length, unit);
            }
            round(ui, &mut radius);
            turn(ui, &mut angle, 90.0);
        }
        Kind::Form { form, left, length, gap, count, stops } => {
            if form.has_side() {
                side(ui, left);
            }
            long(ui, length, unit);
            if form.has_gap() {
                metres(ui, "Apart", gap, [38.0, 200.0]);
            }
            if *form == track::Form::Fan {
                ui.horizontal(|ui| {
                    ui.label("Tracks");
                    ui.add(egui::Slider::new(count, 2..=8));
                    ui.checkbox(stops, "buffer stops");
                });
            }
            if *form == track::Form::ThreeWay {
                round(ui, &mut radius);
                turn(ui, &mut angle, 90.0);
            }
        }
        Kind::Meet { arms, .. } => chips(ui, "Roads", arms, &[("Three", 3), ("Four", 4)]),
        Kind::Crossing { length, angle } => {
            long(ui, length, unit);
            slide(ui, "Angle", angle, [15.0, 165.0], 1.0, "°");
        }
        Kind::Station { length, .. } if f.shed != Shed::None => {
            long(ui, length, unit);
            ui.label(RichText::new(if f.shed == Shed::Factory { "Trains are built here, and start from here." } else { "Trains stop here and stay, until you send them out." }).weak());
        }
        Kind::Station { length, sides, platform } => {
            long(ui, length, unit);
            ui.horizontal(|ui| {
                ui.label("Platform");
                for (k, n) in [(track::Sides::Left, "left"), (track::Sides::Right, "right"), (track::Sides::Both, "both")] {
                    ui.selectable_value(sides, k, n);
                }
            });
            metres(ui, "Width", platform, [15.0, 120.0]);
            let mut wait = f.wait;
            slide(ui, "Trains wait", &mut wait, [0.0, 120.0], 1.0, " s");
            if (wait - f.wait).abs() > 0.4 {
                own.insert("wait".into(), wait.round().into());
            }
        }
        Kind::Loop { radius, shift } => {
            chips(ui, "Size", radius, &[("Small", 50.0), ("Usual", 70.0), ("Large", 100.0)]);
            metres(ui, "Radius", radius, [40.0, 200.0]);
            let (mut left, mut by) = (*shift > 0.0, shift.abs());
            side(ui, &mut left);
            metres(ui, "Comes out beside", &mut by, [35.0, 120.0]);
            let new = if left { by } else { -by };
            if new != *shift {
                *shift = new;
            }
            ui.label(RichText::new(format!("It is about {:.0} m high. The lift before it has to be higher.", *radius * 2.9 * world::SCALE)).weak());
        }
        Kind::Corkscrew { length, radius, left } => {
            side(ui, left);
            long(ui, length, unit);
            metres(ui, "Radius", radius, [25.0, 120.0]);
        }
        Kind::Buffer { length } => long(ui, length, unit),
        Kind::Path { .. } => _ = ui.label("Drawn by hand."),
        Kind::Link { .. } => _ = ui.label("Bends from one end to another."),
        _ => {}
    }
    set(own, "radius", f.radius, radius);
    set(own, "angle", f.angle, angle);
}

/// How track looks, for any number of pieces.
fn looks(ui: &mut egui::Ui, own: &mut Own, base: &Fields, leans: bool) {
    let f = base.with(own);
    if f.is_road() {
        let (mut cars, mut pavement) = (f.cars, f.half() - f.kerb());
        chips(ui, "Lanes each way", &mut cars, &[("One", 1), ("Two", 2)]);
        metres(ui, "Pavement", &mut pavement, [3.0, 60.0]);
        if (cars, pavement) != (f.cars, f.half() - f.kerb()) {
            own.insert("cars".into(), cars.into());
            own.insert("width".into(), Fields::road_width(cars, pavement).into());
        }
        wishes(ui, own);
        colors(ui, own, &f, ["Road", "Pavement", "Lines"]);
        return;
    }
    if f.is_coaster() {
        let style = own.get("coaster").and_then(|v| v.as_str()).unwrap_or("tube").to_string();
        let mut now = style.as_str();
        chips(ui, "Made of", &mut now, &[("Tubes", "tube"), ("Box", "box"), ("Wood", "wooden")]);
        if now != style {
            own.insert("coaster".into(), now.into());
            own.remove("colors");
        }
        let mut drive = f.drive;
        chips(ui, "Trains", &mut drive, &[("Roll", Drive::None), ("Lift", Drive::Lift), ("Brake", Drive::Brakes), ("Launch", Drive::Launch)]);
        if drive != f.drive {
            own.remove("pace");
            if drive == Drive::None { _ = own.remove("drive") } else { _ = own.insert("drive".into(), format!("{drive:?}").to_lowercase().into()) }
        }
        if drive != Drive::None {
            let k = 3.6;
            let was = base.with(own).pace() * k;
            let mut fast = was;
            let range = match drive { Drive::Launch => [30.0, 180.0], Drive::Brakes => [5.0, 80.0], _ => [5.0, 60.0] };
            slide(ui, "Speed", &mut fast, range, 1.0, " km/h");
            if fast != was {
                own.insert("pace".into(), (fast / k).into());
            }
        }
        lean(ui, own, leans);
        colors(ui, own, &base.with(own), ["Spine", "Rails", "Ties"]);
        return;
    }
    let (mut gauge, mut lanes, mut spacing, mut ties, mut ballast) = (f.gauge, f.lanes, f.spacing, f.ties, f.ballast);
    chips(ui, "Gauge", &mut gauge, &[("Narrow", 12.0), ("Usual", 16.5), ("Broad", 21.0)]);
    if gauge != f.gauge {
        own.insert("gauge".into(), gauge.into());
        // The bed is as much wider as the rails are.
        own.insert("width".into(), (base.width + gauge - base.gauge).into());
    }
    ui.horizontal(|ui| {
        ui.label("Tracks side by side");
        for n in 1..=4 {
            ui.selectable_value(&mut lanes, n, n.to_string());
        }
    });
    if lanes != f.lanes {
        own.insert("lanes".into(), lanes.into());
    }
    if lanes > 1 {
        metres(ui, "Apart", &mut spacing, [40.0, 120.0]);
        set(own, "spacing", f.spacing, spacing);
    }
    slide(ui, "Sleepers every", &mut ties, [5.0, 20.0], 1.0, " mm");
    set(own, "ties", f.ties, ties);
    ui.checkbox(&mut ballast, "Gravel bed");
    if ballast != f.ballast {
        own.insert("ballast".into(), ballast.into());
    }
    wishes(ui, own);
    lean(ui, own, leans);
    colors(ui, own, &f, ["Bed", "Rails", "Sleepers"]);
}

fn lean(ui: &mut egui::Ui, own: &mut Own, leans: bool) {
    if leans {
        let was = own.get("tilt").and_then(|t| t.get(0)).and_then(|v| v.as_f64()).unwrap_or(0.0);
        let mut lean = was;
        slide(ui, "Leans to the left", &mut lean, [-60.0, 60.0], 1.0, "°");
        if lean == 0.0 && was != 0.0 {
            own.remove("tilt");
        } else if lean != was {
            own.insert("tilt".into(), vec![lean, lean].into());
        }
    }
}

/// What happens where the land is higher or lower than the track.
fn wishes(ui: &mut egui::Ui, own: &mut Own) {
    let wish = own.get("land").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let mut now = wish.as_str();
    chips(ui, "Land", &mut now, &[("Usual", ""), ("Shape it", "shape"), ("Bridge it", "leave")]);
    if now != wish {
        if now.is_empty() { _ = own.remove("land") } else { _ = own.insert("land".into(), now.into()) }
    }
}

fn colors(ui: &mut egui::Ui, own: &mut Own, f: &Fields, parts: [&str; 3]) {
    for (k, part) in parts.into_iter().enumerate() {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            ui.add_sized([46.0, 16.0], egui::Label::new(part));
            for (i, (name, [r, g, b])) in kit::PALETTE.iter().enumerate() {
                let (rect, c) = ui.allocate_exact_size(egui::vec2(12.0, 16.0), egui::Sense::click());
                ui.painter().rect_filled(rect, 2.0, Color32::from_rgb((r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8));
                if f.colors[k] as usize == i {
                    ui.painter().rect_stroke(rect, 2.0, egui::Stroke::new(2.0, Color32::WHITE), egui::StrokeKind::Outside);
                }
                mark(ui, format!("{part} {name}"), &c);
                if c.on_hover_text(*name).clicked() {
                    let mut all = f.colors;
                    all[k] = i as u8;
                    own.insert("colors".into(), all.to_vec().into());
                }
            }
        });
    }
}

/// Who stands in a station or a storage.
fn visitors(ui: &mut egui::Ui, yard: &Yard, town: &Town, piece: u32, hand: &mut Hand) {
    let here: Vec<u32> = yard.trains().filter(|t| t.1.pieces().contains(&piece) && yard.stands(town, t.0.id)).map(|t| t.0.id).collect();
    for id in here {
        ui.horizontal(|ui| {
            ui.label(format!("Train {id}: {}", yard.status(town, id).to_lowercase()));
            let r = ui.button(if yard.stored(town, id) { "Send it out" } else { "Leave now" });
            hand.mark("Let it go", &r);
            if r.clicked() {
                hand.asked.push(Ask::Depart(id));
            }
        });
        ui.separator();
    }
}

/// The window of a factory that is chosen: its trains, and the drawing board.
fn depot(ctx: &egui::Context, town: &Town, lay: &Lay, yard: &mut Yard, hand: &mut Hand) {
    let Some(piece) = lay.chosen.iter().next().copied().filter(|_| lay.chosen.len() == 1 && lay.tool == Tool::Select).filter(|id| town.city.solved().piece(*id).is_some_and(train::factory)) else { return };
    let high = ctx.content_rect().height();
    egui::Window::new("Train factory").default_pos([ctx.content_rect().right() - 630.0, 62.0]).default_width(290.0).resizable(false).show(ctx, |ui| {
        let nets = town.city.networks();
        let inside = yard.inside(town, piece);
        let out: Vec<u32> = yard.trains().filter(|t| t.0.sort != Sort::Coaster && nets.get(&t.1.piece()) == nets.get(&piece)).map(|t| t.0.id).collect();
        let picture = |ui: &mut egui::Ui, id: u32| {
            ui.spacing_mut().item_spacing.x = 1.0;
            let Some(s) = town.city.trains().get(&id) else { return };
            for i in (0..s.cars).rev() {
                let (rect, _) = ui.allocate_exact_size(egui::vec2(31.0, 28.0), egui::Sense::hover());
                toy(ui, rect, s.wagon(i), false);
            }
        };
        egui::ScrollArea::vertical().id_salt("fleet").max_height((high - 420.0).clamp(90.0, 260.0)).show(ui, |ui| {
            ui.label(RichText::new("Ready in the factory").strong());
            if inside.is_empty() {
                ui.label(RichText::new("None. Build one below, or call one back.").weak());
            }
            for id in inside {
                ui.horizontal(|ui| picture(ui, id));
                ui.horizontal(|ui| {
                    ui.label(format!("Train {id}"));
                    let b = ui.add(egui::Button::new(RichText::new("Send out").strong()).fill(Color32::from_rgb(40, 120, 60)));
                    hand.mark(&format!("Send out {id}"), &b);
                    if b.clicked() {
                        hand.asked.push(Ask::Depart(id));
                    }
                    let b = ui.selectable_label(yard.draft.of == Some(id), "Change");
                    hand.mark(&format!("Change {id}"), &b);
                    if b.clicked() {
                        let s = &town.city.trains()[&id];
                        yard.draft = train::Draft { made: (0..s.cars).map(|i| s.wagon(i)).collect(), at: 0, of: Some(id) };
                    }
                    let b = ui.button("Scrap").on_hover_text("Takes it apart, for good");
                    hand.mark(&format!("Scrap {id}"), &b);
                    if b.clicked() {
                        hand.asked.push(Ask::Scrap(id));
                    }
                });
            }
            if !out.is_empty() {
                ui.label(RichText::new("Out on the track").strong());
            }
            for id in out {
                ui.horizontal(|ui| {
                    ui.label(format!("Train {id}: {}", yard.status(town, id).to_lowercase()));
                    if yard.trains().any(|t| t.0.id == id && t.1.goal().is_none()) {
                        let b = ui.button("Call back");
                        hand.mark(&format!("Call back {id}"), &b);
                        if b.clicked() {
                            hand.asked.push(Ask::Send(id, Some(Shed::Factory)));
                        }
                    }
                });
            }
        });
        ui.separator();
        // One that was sent out or taken apart is no longer on the board.
        yard.draft.of = yard.draft.of.filter(|id| town.city.berths.get(id).is_some_and(|b| b.inside));
        board(ui, yard, piece, hand);
    });
}

/// The drawing board of a factory: the train, vehicle by vehicle.
fn board(ui: &mut egui::Ui, yard: &mut Yard, factory: u32, hand: &mut Hand) {
    let d = &mut yard.draft;
    d.at = d.at.min(d.made.len() - 1);
    ui.label(RichText::new(d.of.map_or("Build a train".into(), |id| format!("Change train {id}"))).strong());
    ui.label("Click a vehicle to change it.");
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        // The engine goes to the right, like on the track.
        for i in (0..d.made.len()).rev() {
            let (rect, r) = ui.allocate_exact_size(egui::vec2(31.0, 34.0), egui::Sense::click());
            hand.mark(&format!("Vehicle {}", i + 1), &r);
            toy(ui, rect, d.made[i], d.at == i);
            if r.on_hover_text(d.made[i].look.name()).clicked() {
                d.at = i;
            }
        }
    });
    let one = &mut d.made[d.at];
    ui.horizontal_wrapped(|ui| {
        for look in Look::ALL.into_iter().filter(|l| d.at > 0 || l.pulls()) {
            let r = ui.selectable_label(one.look == look, look.name());
            hand.mark(look.name(), &r);
            if r.clicked() {
                one.look = look;
            }
        }
    });
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        ui.add_sized([46.0, 16.0], egui::Label::new("Color"));
        for (i, (name, [r, g, b])) in kit::PALETTE.iter().enumerate() {
            let (rect, c) = ui.allocate_exact_size(egui::vec2(12.0, 16.0), egui::Sense::click());
            ui.painter().rect_filled(rect, 2.0, Color32::from_rgb((r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8));
            if one.color as usize == i {
                ui.painter().rect_stroke(rect, 2.0, egui::Stroke::new(2.0, Color32::WHITE), egui::StrokeKind::Outside);
            }
            hand.mark(&format!("Vehicle {name}"), &c);
            if c.on_hover_text(*name).clicked() {
                one.color = i as u8;
            }
        }
    });
    ui.horizontal(|ui| {
        if hand.button(ui, d.made.len() < train::MOST, "Add a vehicle", "Behind the one that is chosen") {
            // Another one like it, and after an engine a coach.
            let new = if d.made[d.at].look.pulls() { Wagon::usual(d.at + 1) } else { d.made[d.at] };
            d.at += 1;
            d.made.insert(d.at, new);
        }
        if hand.button(ui, d.at > 0, "Take it out", "The train always begins with an engine") {
            d.made.remove(d.at);
            d.at -= 1;
        }
    });
    ui.horizontal(|ui| {
        let green = |text: &str| egui::Button::new(RichText::new(text).strong()).fill(Color32::from_rgb(40, 120, 60));
        if let Some(id) = d.of {
            let r = ui.add(green("Keep the changes"));
            hand.mark("Keep the changes", &r);
            if r.clicked() {
                hand.asked.push(Ask::Change(id));
            }
            if hand.button(ui, true, "Leave it as it was", "") {
                d.of = None;
            }
            return;
        }
        let r = ui.add(green("Build and send out"));
        hand.mark("Build this train", &r);
        if r.on_hover_text("It starts from here. Key T").clicked() {
            hand.asked.push(Ask::Make(factory, true));
        }
        hand.ask(ui, true, "Build only", "It stays in the factory until you send it out", Ask::Make(factory, false));
    });
}

/// A small picture of a vehicle that looks to the right.
fn toy(ui: &egui::Ui, rect: egui::Rect, w: Wagon, on: bool) {
    let p = ui.painter();
    p.rect_filled(rect, 3.0, if on { ui.visuals().selection.bg_fill } else { ui.visuals().widgets.inactive.bg_fill });
    let [r, g, b] = kit::PALETTE[w.color as usize % kit::PALETTE.len()].1;
    let color = Color32::from_rgb((r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8);
    let (dark, light) = (Color32::from_rgb(20, 20, 24), Color32::from_rgb(235, 225, 200));
    let at = |x: f32, y: f32| rect.left_bottom() + egui::vec2(x, -y);
    let bar = |x: [f32; 2], y: [f32; 2], c: Color32| p.rect_filled(egui::Rect::from_two_pos(at(x[0], y[0]), at(x[1], y[1])), 1.0, c);
    for x in [8.0, 23.0] {
        p.circle_filled(at(x, 7.0), 3.5, dark);
    }
    bar([1.0, 30.0], [9.0, 11.0], dark);
    match w.look {
        Look::Steam => {
            bar([3.0, 12.0], [11.0, 25.0], color);
            bar([5.0, 10.0], [18.0, 23.0], light);
            bar([12.0, 28.0], [11.0, 19.0], color);
            bar([23.0, 26.0], [19.0, 26.0], dark);
        }
        Look::Diesel => {
            bar([2.0, 29.0], [11.0, 23.0], color);
            bar([2.0, 29.0], [14.0, 16.0], light);
            bar([22.0, 27.0], [17.0, 22.0], light);
        }
        Look::Coach => {
            bar([2.0, 29.0], [11.0, 24.0], color);
            for x in [5.0, 13.0, 21.0] {
                bar([x, x + 5.0], [17.0, 22.0], light);
            }
        }
        Look::Boxcar => {
            bar([2.0, 29.0], [11.0, 24.0], color);
            bar([11.0, 20.0], [11.0, 22.0], light);
        }
        Look::Open => {
            bar([4.0, 27.0], [15.0, 21.0], Color32::from_rgb(158, 107, 64));
            bar([2.0, 29.0], [11.0, 16.0], color);
        }
        Look::Tank => {
            p.rect_filled(egui::Rect::from_two_pos(at(2.0, 11.0), at(29.0, 22.0)), 5.0, color);
            bar([13.0, 18.0], [22.0, 24.0], dark);
        }
    }
}

/// The window for what is chosen, or for what is about to be laid.
fn editor(ctx: &egui::Context, memory: &mut Memory, town: &Town, kit: &Kit, lay: &mut Lay, yard: &mut Yard, hand: &mut Hand) {
    let track = town.city.track();
    let (base, unit) = (&track.fields, track.unit);
    let leans = |k: &Kind| matches!(k, Kind::Straight { .. } | Kind::Curve { .. } | Kind::Helix { .. } | Kind::Bridge { .. } | Kind::Path { closed: false, .. } | Kind::Link { .. });
    let chosen: Vec<&Piece> = lay.chosen.iter().filter_map(|id| track.piece(*id)).collect();
    if chosen.is_empty() && lay.tool != Tool::Piece {
        return;
    }
    let high = ctx.content_rect().height() - 90.0;
    egui::Window::new("Track editor").default_pos([ctx.content_rect().right() - 312.0, 12.0]).default_width(290.0).resizable(false).max_height(high).show(ctx, |ui| {
        ui.spacing_mut().slider_width = 110.0;
        egui::ScrollArea::vertical().max_height(high - 40.0).min_scrolled_height(high - 40.0).show(ui, |ui| match chosen[..] {
            [] => {
                let piece = Piece { id: 0, kind: lay.kind.clone(), on: None, at: default(), yaw: 0.0, own: lay.own.clone() };
                ui.label(RichText::new(format!("Next: {}", track.name(&piece))).strong());
                let can = leans(&lay.kind) && !lay.is_road();
                let Lay { kind, own, .. } = lay;
                shape(ui, kind, own, base, unit);
                ui.separator();
                looks(ui, own, base, can);
                kit::grow(kind, own, base, unit);
                let usual = match Sort::of(own) { Sort::Road => kit::road_own(), Sort::Coaster => own.iter().filter(|(k, _)| matches!(k.as_str(), "drive" | "radius" | "angle")).map(|(k, v)| (k.clone(), v.clone())).chain(kit::coaster_own()).collect(), Sort::Rails => Own::new() };
                if *own != usual && ui.button("Back to usual").clicked() {
                    *own = usual;
                }
            }
            [first, ..] => {
                let title = if let [p] = chosen[..] { track.name(p) } else { format!("{} pieces", chosen.len()) };
                ui.label(RichText::new(title).strong());
                let (mut kind, mut own) = (first.kind.clone(), first.own.clone());
                if let [p] = chosen[..] {
                    let points = town.city.solved().piece(p.id).map(|p| p.points()).unwrap_or_default();
                    // The first one is the last to be marked, for scripts.
                    for (i, k) in points.iter().enumerate().rev() {
                        let at = track::End(p.id, *k);
                        let row = ui.horizontal_wrapped(|ui| {
                            ui.label(if points.len() > 1 { format!("Bar {}", points.len() - i) } else { "Trains go".into() });
                            sides(ui, town, at, false, hand);
                            modes(ui, town, at, hand);
                        });
                        if row.response.contains_pointer() {
                            ui.data_mut(|d| d.insert_temp(egui::Id::new("point"), Some(at)));
                        }
                    }
                    if !points.is_empty() {
                        ui.separator();
                    }
                    if matches!(p.kind, Kind::Station { .. }) {
                        visitors(ui, yard, town, p.id, hand);
                    }
                    shape(ui, &mut kind, &mut own, base, unit);
                    ui.separator();
                }
                let road = |p: &&Piece| track::is_road(&p.own);
                if chosen.iter().all(|p| Sort::of(&p.own) == Sort::of(&first.own)) {
                    looks(ui, &mut own, base, chosen.iter().all(|p| leans(&p.kind) && !road(p)));
                    kit::grow(&mut kind, &own, base, unit);
                } else {
                    ui.label("Choose only rails, only roads or only roller coasters to change how they look.");
                }
                if kind != first.kind || own != first.own {
                    // For many pieces, only what was changed just now.
                    let edit = |p: &&Piece| {
                        let mut new = p.own.clone();
                        for (k, v) in own.iter().filter(|(k, v)| first.own.get(*k) != Some(v)) {
                            new.insert(k.clone(), v.clone());
                        }
                        first.own.keys().filter(|k| !own.contains_key(*k)).for_each(|k| _ = new.remove(k));
                        let mut shape = if p.id == first.id { kind.clone() } else { p.kind.clone() };
                        kit::grow(&mut shape, &new, base, unit);
                        (p.id, shape, new)
                    };
                    hand.asked.push(Ask::Edit(chosen.iter().map(edit).collect(), memory.stroke));
                }
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    copies(ui, hand);
                    hand.ask(ui, true, "All connected", "Key L", Ask::Connected);
                    if chosen.len() == 1 {
                        hand.ask(ui, true, "Lay more like it", "", Ask::Like(first.id));
                    }
                });
                keep(ui, memory, kit, hand);
            }
        });
    });
}

fn copies(ui: &mut egui::Ui, hand: &mut Hand) {
    hand.ask(ui, true, "Copy", "Cmd C", Ask::Copy);
    hand.ask(ui, true, "Cut", "Cmd X", Ask::Cut);
    hand.ask(ui, true, "Duplicate", "Cmd D", Ask::Duplicate);
    hand.ask(ui, true, "Turn", "Key R", Ask::Turn(-15.0));
    hand.ask(ui, true, "Remove", "Delete", Ask::Remove);
}

fn keep(ui: &mut egui::Ui, memory: &mut Memory, kit: &Kit, hand: &mut Hand) {
    ui.horizontal(|ui| {
        let r = ui.add(egui::TextEdit::singleline(&mut memory.print).hint_text("Name of a blueprint").desired_width(150.0));
        hand.mark("Blueprint", &r);
        if hand.button(ui, true, "Keep", "Puts a copy into your toolbox") {
            if memory.print.trim().is_empty() {
                memory.print = free("Blueprint", |n| kit.prints.iter().any(|p| p.name == n));
            }
            hand.asked.push(Ask::Keep(std::mem::take(&mut memory.print)));
        }
    });
}

/// The window for buildings, trees and the like that are chosen. With track
/// among them, the track editor has the same buttons.
fn things(ctx: &egui::Context, memory: &mut Memory, town: &Town, kit: &Kit, lay: &Lay, hand: &mut Hand) {
    let chosen: Vec<&Thing> = lay.chosen.iter().filter_map(|id| town.city.things().get(id)).collect();
    if chosen.is_empty() || chosen.len() < lay.chosen.len() {
        return;
    }
    egui::Window::new("Chosen").default_pos([ctx.content_rect().right() - 312.0, 12.0]).default_width(290.0).resizable(false).show(ctx, |ui| {
        ui.label(RichText::new(if let [t] = chosen[..] { t.name().to_string() } else { format!("{} things", chosen.len()) }).strong());
        if let [Thing { id, what: What::House(d), .. }] = chosen[..] {
            ui.label(format!("{} storeys, {} parts", site::storeys(d), d.parts().len()));
            hand.ask(ui, true, "Change this building", "Opens the building editor. Key B", Ask::Open(*id));
        }
        ui.separator();
        ui.horizontal_wrapped(|ui| copies(ui, hand));
        keep(ui, memory, kit, hand);
    });
}

/// A row of colours for buildings.
fn paints(ui: &mut egui::Ui, label: &str, now: &mut u8) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(3.0, 3.0);
        ui.add_sized([48.0, 16.0], egui::Label::new(label));
        for (i, (name, [r, g, b])) in PAINTS.iter().enumerate() {
            let (rect, c) = ui.allocate_exact_size(egui::vec2(24.0, 18.0), egui::Sense::click());
            ui.painter().rect_filled(rect, 2.0, Color32::from_rgb((r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8));
            if *now as usize == i {
                ui.painter().rect_stroke(rect, 2.0, egui::Stroke::new(2.0, Color32::WHITE), egui::StrokeKind::Outside);
            }
            mark(ui, format!("{label} {name}"), &c);
            if c.on_hover_text(*name).clicked() {
                *now = i as u8;
            }
        }
    });
}

/// The building editor.
fn building(ctx: &egui::Context, memory: &mut Memory, town: &Town, kit: &Kit, lay: &Lay, site: &mut Site, hand: &mut Hand) {
    let Some((t, d)) = site::open(town, lay) else { return };
    egui::Window::new("Building editor").default_pos([ctx.content_rect().right() - 312.0, 12.0]).default_width(290.0).resizable(false).show(ctx, |ui| {
        let mut name = d.name.clone();
        ui.horizontal(|ui| {
            ui.label("Name");
            let r = ui.add(egui::TextEdit::singleline(&mut name).desired_width(200.0).char_limit(40));
            hand.mark("Building name", &r);
        });
        let same = site::alike(town, d);
        if name != d.name {
            let mut new = (**d).clone();
            new.name = name;
            hand.asked.push(Ask::Rework(if site.all { same.clone() } else { vec![t.id] }, Arc::new(new), Some(memory.stroke)));
        }
        ui.horizontal(|ui| {
            ui.label("Storey");
            hand.ask(ui, site.level > 0, "Down", "Key [", Ask::Size(0.8));
            ui.label(RichText::new(format!("{} of {}", site.level + 1, site::storeys(d).max(site.level + 1))).strong());
            hand.ask(ui, site.level + 1 < HIGH, "Up", "Key ]", Ask::Size(1.25));
            let r = ui.checkbox(&mut site.roofs, "Show its roof");
            hand.mark("Show its roof", &r);
        });
        ui.label(RichText::new("What is above this storey is hidden while you work.").weak());
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            for (w, name, tip) in [(Work::Room, "Room", "Drag from one corner to the other: a floor with walls around it"), (Work::Take, "Take away", "Click or drag over parts"), (Work::Paint, "Paint", "Gives parts the two colours below")] {
                let r = ui.selectable_value(&mut site.work, w, RichText::new(name).strong()).on_hover_text(tip);
                hand.mark(name, &r);
            }
        });
        ui.horizontal_wrapped(|ui| {
            for p in Bit::ALL {
                let r = ui.selectable_value(&mut site.work, Work::Put(p), p.name());
                hand.mark(&format!("Part {}", p.name()), &r);
            }
        });
        if matches!(site.work, Work::Put(Bit::Stairs | Bit::Gable)) {
            ui.horizontal(|ui| {
                hand.ask(ui, true, "Turn", "Key R", Ask::Turn(-15.0));
                ui.label(match (site.work, site.turn) {
                    (Work::Put(Bit::Gable), t) => if t % 2 == 0 { "The ridge goes along the front." } else { "The ridge goes from front to back." },
                    (_, 0) => "Up to the back.",
                    (_, 1) => "Up to the left.",
                    (_, 2) => "Up to the front.",
                    _ => "Up to the right.",
                });
            });
        }
        ui.separator();
        paints(ui, "Colour", &mut site.color);
        paints(ui, "Trim", &mut site.trim);
        ui.label(RichText::new("Trim is for frames, doors, and walls under a gable roof.").weak());
        ui.separator();
        if same.len() > 1 {
            let r = ui.checkbox(&mut site.all, format!("Change all {} that look the same", same.len()));
            hand.mark("Change all", &r);
        }
        keep(ui, memory, kit, hand);
        hand.ask(ui, true, "Done", "Esc", Ask::Tool(Tool::Select));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looking_at_a_piece_does_not_change_it() {
        let city = world::City::default();
        let mut base = city.track().fields.clone();
        // Values between the steps of the sliders, and outside of them.
        for (radius, angle) in [(base.radius, base.angle), (333.3, 22.5), (2600.0, 179.7)] {
            (base.radius, base.angle, base.spacing, base.lanes, base.ties) = (radius, angle, 47.77, 2, 8.3);
            for item in &Kit::new(city.track()).items {
                let (mut kind, mut own) = (item.kind.clone(), item.own.clone());
                own.insert("tilt".into(), vec![7.3, 7.3].into());
                let was = own.clone();
                let ctx = egui::Context::default();
                for _ in 0..3 {
                    let mut out = ctx.run_ui(default(), |ui| {
                        shape(ui, &mut kind, &mut own, &base, city.track().unit);
                        looks(ui, &mut own, &base, true);
                        kit::grow(&mut kind, &own, &base, city.track().unit);
                    });
                    out.textures_delta.clear();
                }
                assert_eq!((kind, own), (item.kind.clone(), was), "{}", item.name);
            }
        }
    }
}
