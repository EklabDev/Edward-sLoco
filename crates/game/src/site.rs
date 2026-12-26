//! The building editor: one building is open where it stands, and the mouse
//! puts parts on its grid. The city changes with every click, so undo works as
//! everywhere else.

use crate::camera::View;
use crate::house::{around, inside, meets, stand};
use crate::lay::{Lay, Tool};
use crate::{Ask, Pointer, Step, Town};
use bevy::math::DVec3;
use bevy::prelude::*;
use std::sync::Arc;
use world::build::{CELL, HIGH, Part, Piece, Place, STOREY};
use world::{Design, Thing, What};

pub fn plugin(app: &mut App) {
    app.init_resource::<Site>().add_systems(Update, (mouse.in_set(Step::Input), ask.in_set(Step::Change), grid.in_set(Step::Look)));
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Work {
    Put(Piece),
    /// A floor with walls around it.
    Room,
    Take,
    Paint,
}

#[derive(Resource)]
pub struct Site {
    pub work: Work,
    /// The storey that is worked on. What is above is not shown.
    pub level: i8,
    /// Whether the roof of this storey is shown.
    pub roofs: bool,
    pub color: u8,
    pub trim: u8,
    /// For stairs and roofs, in quarters.
    pub turn: u8,
    /// Every building that looks the same changes too.
    pub all: bool,
    /// Where the mouse went down.
    from: Option<Part>,
    /// The parts that a click would change.
    touched: Vec<Part>,
}

impl Default for Site {
    fn default() -> Self {
        Self { work: Work::Put(Piece::Window), level: 0, roofs: true, color: 0, trim: 9, turn: 0, all: false, from: None, touched: vec![] }
    }
}

/// The building that is open, and how it looks.
pub fn open<'a>(town: &'a Town, lay: &Lay) -> Option<(&'a Thing, &'a Arc<Design>)> {
    let t = town.city.things().get(&lay.house()?)?;
    if let What::House(d) = &t.what { Some((t, d)) } else { None }
}

/// How many storeys it has.
pub fn storeys(d: &Design) -> i8 {
    d.parts().iter().filter(|p| p.piece != Piece::Chimney).map(|p| p.at[2] + 1).max().unwrap_or(1)
}

/// The buildings that look like this one, with itself.
pub fn alike(town: &Town, d: &Arc<Design>) -> Vec<u32> {
    town.city.things().values().filter(|t| matches!(&t.what, What::House(o) if o == d)).map(|t| t.id).collect()
}

fn ask(mut asked: MessageReader<Ask>, mut site: ResMut<Site>, town: Res<Town>, lay: Res<Lay>) {
    for a in asked.read() {
        match a {
            Ask::Open(id) => {
                if let Some(What::House(d)) = town.city.things().get(id).map(|t| &t.what) {
                    // From the top, so nothing of it is missing.
                    let top = d.parts().iter().filter(|p| p.piece != Piece::Chimney).map(|p| p.at[2]).max().unwrap_or(0);
                    let like = d.parts().iter().find(|p| p.piece.place() == Place::Edge);
                    *site = Site { work: site.work, level: top, color: like.map_or(0, |p| p.color), trim: like.map_or(9, |p| p.trim), ..default() };
                }
            }
            Ask::Turn(by) if lay.tool == Tool::House => site.turn = (site.turn + if *by > 0.0 { 1 } else { 3 }) % 4,
            Ask::Size(by) if lay.tool == Tool::House => site.level = (site.level + if *by > 1.0 { 1 } else { -1 }).clamp(0, HIGH - 1),
            _ => {}
        }
    }
}

/// Where a ray meets a flat place across one of the axes.
fn across(from: DVec3, along: DVec3, axis: usize, at: f64) -> Option<DVec3> {
    let far = (at - from[axis]) / along[axis];
    (far.is_finite() && far > 0.0).then(|| from + along * far)
}

fn cell(p: DVec3) -> [i8; 2] {
    [p.x, p.y].map(|v| (v / CELL).floor().clamp(-100.0, 100.0) as i8)
}

impl Site {
    fn part(&self, piece: Piece, at: [i8; 3], turn: u8) -> Part {
        Part { piece, at, turn, color: self.color, trim: self.trim }
    }

    /// What the mouse is at, as a part that would go there.
    fn at(&self, d: &Design, from: DVec3, along: DVec3) -> Option<Part> {
        let seen = d.below(self.level, self.roofs);
        let hit = seen.parts().iter().filter_map(|p| Some((p, meets(p.around(), from, along)?))).min_by(|a, b| a.1.total_cmp(&b.1)).map(|h| *h.0);
        let piece = match self.work {
            Work::Take | Work::Paint => return hit,
            Work::Room => Piece::Floor,
            Work::Put(p) => p,
        };
        let up = if piece.place() == Place::Roof { 1.0 } else { 0.0 };
        let p = across(from, along, 2, (self.level as f64 + up) * STOREY)?;
        let [x, y] = cell(p);
        if piece.place() != Place::Edge {
            return Some(self.part(piece, [x, y, self.level], self.turn));
        }
        // What is there already is easier to point at than the line under it.
        if let Some(h) = hit.filter(|h| h.piece.place() == Place::Edge) {
            return Some(self.part(piece, h.at, h.turn % 2));
        }
        let [u, v] = [p.x / CELL - x as f64, p.y / CELL - y as f64];
        let sides = [(v, [x, y], 0), (1.0 - v, [x, y + 1], 0), (u, [x, y], 1), (1.0 - u, [x + 1, y], 1)];
        let (_, [x, y], turn) = sides.into_iter().min_by(|a, b| a.0.total_cmp(&b.0))?;
        Some(self.part(piece, [x, y, self.level], turn))
    }

    /// Everything from where the mouse went down to where it is now.
    fn range(&self, first: Part, from: DVec3, along: DVec3) -> Vec<Part> {
        let place = first.piece.place();
        let axis = (first.turn % 2) as usize;
        // Looking along the wall, the ground says more than the wall does.
        let to = if place == Place::Edge && along[1 - axis].abs() > 0.2 { across(from, along, 1 - axis, first.at[1 - axis] as f64 * CELL) } else { across(from, along, 2, (first.at[2] as f64 + if place == Place::Roof { 1.0 } else { 0.0 }) * STOREY) };
        let to = to.map_or([first.at[0], first.at[1]], cell);
        let mut span = [0, 1].map(|k| [first.at[k].min(to[k]), first.at[k].max(to[k])]);
        if place == Place::Edge {
            span[1 - axis] = [first.at[1 - axis]; 2];
        }
        // Not further than the grid goes, however far the mouse is.
        let [xs, ys] = span.map(|[a, b]| a.max(-world::build::WIDE)..=b.min(world::build::WIDE));
        xs.flat_map(|x| ys.clone().map(move |y| Part { at: [x, y, first.at[2]], ..first })).collect()
    }

    /// The building with what was done to the parts.
    fn done(&self, d: &Design, parts: &[Part]) -> Design {
        let mut new = d.clone();
        // What is built on top of a roof takes its place.
        if matches!(self.work, Work::Room | Work::Put(Piece::Floor)) {
            for [x, y, z] in parts.iter().map(|p| p.at) {
                new.take((z - 1, Place::Roof, x, y, 0));
                if new.get((z, Place::Inside, x, y, 0)).is_some_and(|p| p.piece == Piece::Chimney) {
                    new.take((z, Place::Inside, x, y, 0));
                }
            }
        }
        match self.work {
            Work::Put(_) => parts.iter().for_each(|p| new.put(*p)),
            Work::Take => parts.iter().for_each(|p| new.take(p.slot())),
            Work::Paint => {
                for p in parts.iter().filter_map(|p| d.get(p.slot())) {
                    new.put(Part { color: self.color, trim: self.trim, ..*p });
                }
            }
            Work::Room => if let [a, .., b] | [a @ b] = parts {
                new.room([a.at[0], a.at[1]], [b.at[0], b.at[1]], a.at[2], self.color, self.trim);
            },
        }
        new
    }
}

#[allow(clippy::too_many_arguments)]
fn mouse(buttons: Res<ButtonInput<MouseButton>>, pointer: Res<Pointer>, view: Res<View>, town: Res<Town>, lay: Res<Lay>, mut site: ResMut<Site>, camera: Single<(&Camera, &GlobalTransform), With<Camera3d>>, mut ask: MessageWriter<Ask>) {
    let site = &mut *site;
    site.touched.clear();
    let Some((t, d)) = open(&town, &lay).filter(|_| *view == View::Sky) else {
        site.from = None;
        return;
    };
    // Over a panel, nothing is built, and what was begun is let go.
    let Some(ray) = pointer.at.and_then(|at| camera.0.viewport_to_world(camera.1, at).ok()) else {
        if !buttons.pressed(MouseButton::Left) {
            site.from = None;
        }
        return;
    };
    let (from, along) = inside(&town.city, t, ray);
    if buttons.just_pressed(MouseButton::Left) || !buttons.pressed(MouseButton::Left) && !buttons.just_released(MouseButton::Left) {
        site.from = site.at(d, from, along);
    }
    let Some(first) = site.from else { return };
    site.touched = site.range(first, from, along);
    if buttons.just_released(MouseButton::Left) {
        let new = site.done(d, &site.touched);
        site.from = None;
        if new != **d {
            let ids = if site.all { alike(&town, d) } else { vec![t.id] };
            ask.write(Ask::Rework(ids, Arc::new(new), None));
        }
    }
}

/// Shows the grid of the storey, and what a click would change.
fn grid(mut gizmos: Gizmos, site: Res<Site>, town: Res<Town>, lay: Res<Lay>, view: Res<View>) {
    let Some((t, d)) = open(&town, &lay).filter(|_| *view == View::Sky) else { return };
    let at = stand(&town.city, t);
    let [low, high] = d.around().map(|p| p / CELL);
    let wide = world::build::WIDE as f64;
    let (a, b) = ((low.floor() - DVec3::ONE).max(DVec3::splat(-wide)), (high.ceil() + DVec3::ONE).min(DVec3::splat(wide)));
    let up = if matches!(site.work, Work::Put(p) if p.place() == Place::Roof) { 1.0 } else { 0.0 };
    let z = (site.level as f64 + up) * STOREY + 0.12;
    let see = |x: f64, y: f64| at.transform_point(world::to_world(DVec3::new(x * CELL, y * CELL, z) / world::SCALE));
    let color = Color::srgba(1.0, 1.0, 1.0, 0.22);
    for x in a.x as i32..=b.x as i32 {
        gizmos.line(see(x as f64, a.y), see(x as f64, b.y), color);
    }
    for y in a.y as i32..=b.y as i32 {
        gizmos.line(see(a.x, y as f64), see(b.x, y as f64), color);
    }
    let color = match site.work {
        Work::Take => Color::srgb(1.0, 0.3, 0.2),
        Work::Paint => Color::srgb(1.0, 0.8, 0.2),
        _ => Color::srgb(0.2, 0.6, 1.0),
    };
    for p in &site.touched {
        gizmos.cube(at * around(p.around()), color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// From high above a place on the ground.
    fn above(x: f64, y: f64) -> (DVec3, DVec3) {
        (DVec3::new(x, y, 50.0), DVec3::new(0.0, 0.001, -1.0).normalize())
    }

    #[test]
    fn a_house_from_nothing() {
        let mut d = Design::default();
        let mut s = Site { work: Work::Room, color: 5, ..default() };
        let drag = |s: &Site, d: &Design, a: (f64, f64), b: (f64, f64)| {
            let (f, l) = above(a.0, a.1);
            let first = s.at(d, f, l).unwrap();
            let (f, l) = above(b.0, b.1);
            s.done(d, &s.range(first, f, l))
        };
        d = drag(&s, &d, (-3.0, 3.0), (3.0, -1.0));
        assert_eq!(d.parts().len(), 4 * 3 + 2 * (4 + 3));
        // A window goes into the wall that is under the mouse.
        s.work = Work::Put(Piece::Window);
        d = drag(&s, &d, (-2.9, -2.05), (-0.5, -2.0));
        assert_eq!(d.parts().iter().filter(|p| p.piece == Piece::Window).count(), 2);
        s.work = Work::Put(Piece::Gable);
        d = drag(&s, &d, (-3.0, -1.0), (3.0, 3.0));
        assert_eq!(d.parts().iter().filter(|p| p.piece == Piece::Gable).count(), 12);
        // Another storey takes the place of the roof.
        let up = drag(&Site { work: Work::Room, level: 1, ..default() }, &d, (-3.0, -1.0), (3.0, 3.0));
        assert!(!up.parts().iter().any(|p| p.piece == Piece::Gable) && storeys(&up) == 2);
        // The roof is hit first, and without it the floor.
        (s.work, s.color) = (Work::Paint, 2);
        d = drag(&s, &d, (1.0, 1.0), (1.0, 1.0));
        assert_eq!(d.parts().iter().filter(|p| p.piece == Piece::Gable && p.color == 2).count(), 1);
        (s.work, s.roofs) = (Work::Take, false);
        let n = d.parts().len();
        d = drag(&s, &d, (1.0, 1.0), (1.0, 1.0));
        assert!(d.parts().len() == n - 1 && d.get((0, Place::Floor, 0, 0, 0)).is_none());
    }
}
