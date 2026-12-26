//! What the toolbox holds, its pictures, and the colours that track can have.

use bevy::prelude::*;
use bevy::math::DVec3;
use std::sync::Arc;
use track::ways::Form;
use track::{Fields, Fork, Kind, Len, Own, Piece, Sides, Solved, Track};
use world::{Blueprint, Clip};

/// The first three are what track is made of if nothing else is chosen.
pub const PALETTE: [(&str, [f32; 3]); 15] = [
    ("Gravel", [0.68, 0.63, 0.56]),
    ("Steel", [0.42, 0.44, 0.48]),
    ("Wood", [0.42, 0.28, 0.18]),
    ("White", [0.93, 0.93, 0.9]),
    ("Grey", [0.55, 0.56, 0.58]),
    ("Black", [0.13, 0.14, 0.16]),
    ("Red", [0.82, 0.16, 0.13]),
    ("Orange", [0.95, 0.5, 0.12]),
    ("Yellow", [0.96, 0.78, 0.18]),
    ("Green", [0.2, 0.58, 0.3]),
    ("Turquoise", [0.12, 0.62, 0.64]),
    ("Blue", [0.16, 0.42, 0.78]),
    ("Purple", [0.5, 0.28, 0.66]),
    ("Pink", [0.94, 0.52, 0.66]),
    ("Asphalt", [0.27, 0.28, 0.31]),
];

pub fn color(i: u8) -> Color {
    let [r, g, b] = PALETTE[i as usize % PALETTE.len()].1;
    Color::srgb(r, g, b)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Track,
    Roads,
    Junctions,
    Special,
}

impl Group {
    pub const ALL: [Self; 4] = [Self::Track, Self::Roads, Self::Junctions, Self::Special];
    pub fn name(self) -> &'static str {
        match self {
            Self::Track => "Track",
            Self::Roads => "Roads",
            Self::Junctions => "Junctions",
            Self::Special => "Stations and more",
        }
    }
}

/// Lines from -1 to 1, with y down.
pub type Lines = Vec<Vec<[f32; 2]>>;

pub struct Item {
    pub name: String,
    pub group: Group,
    pub kind: Kind,
    /// What makes it a road, if it is one.
    pub own: Own,
    pub lines: Lines,
}

/// A blueprint of the player.
pub struct Print {
    pub name: String,
    pub clip: Arc<Clip>,
    pub lines: Lines,
}

#[derive(Resource)]
pub struct Kit {
    pub items: Vec<Item>,
    pub prints: Vec<Print>,
}

impl FromWorld for Kit {
    fn from_world(world: &mut World) -> Self {
        Self::new(world.resource::<crate::Town>().city.track())
    }
}

impl Kit {
    pub fn new(track: &Track) -> Self {
        let straight = |length: f64, rise: f64| Kind::Straight { length: Len::Units(length), rise };
        let curve = |left: bool| Kind::Curve { left, rise: 0.0 };
        let junction = |fork| Kind::Junction { fork, length: Len::Units(1.0) };
        let station = |sides| Kind::Station { length: Len::Units(4.0), sides, platform: 40.0 };
        let mut items = vec![
            ("Straight", Group::Track, straight(2.0, 0.0)),
            ("Curve left", Group::Track, curve(true)),
            ("Curve right", Group::Track, curve(false)),
            ("Slope up", Group::Track, straight(2.0, 30.0)),
            ("Slope down", Group::Track, straight(2.0, -30.0)),
            ("Helix", Group::Track, Kind::Helix { left: true, turns: 1.0, rise: 60.0 }),
            ("Bridge", Group::Track, Kind::Bridge { length: Len::Units(8.0), height: 60.0 }),
            ("Junction left", Group::Junctions, junction(Fork::Left)),
            ("Junction right", Group::Junctions, junction(Fork::Right)),
            ("Junction Y", Group::Junctions, junction(Fork::Y)),
            ("Crossing", Group::Junctions, Kind::Crossing { length: Len::Units(1.0), angle: 45.0 }),
            ("Station right", Group::Special, station(Sides::Right)),
            ("Station left", Group::Special, station(Sides::Left)),
            ("Station both sides", Group::Special, station(Sides::Both)),
            ("Buffer stop", Group::Special, Kind::Buffer { length: Len::Units(0.5) }),
        ];
        for kind in track.usual() {
            if let Kind::Form { form, .. } = kind {
                let name = if form == Form::Shift { "S-curve" } else { form.name() };
                items.push((name, if form == Form::Shift { Group::Track } else { Group::Junctions }, kind));
            }
        }
        let road = |arms| Kind::Meet { length: Len::Units(1.0), arms };
        items.extend([
            ("Road", straight(2.0, 0.0)),
            ("Road left", curve(true)),
            ("Road right", curve(false)),
            ("T-junction", road(3)),
            ("Crossroads", road(4)),
            ("Road up", straight(2.0, 30.0)),
            ("Road down", straight(2.0, -30.0)),
            ("Road bridge", Kind::Bridge { length: Len::Units(8.0), height: 70.0 }),
            ("Road S-curve", Kind::Form { form: Form::Shift, left: true, length: Len::Units(3.0), gap: 160.0, count: 3, stops: false }),
        ].map(|(name, kind)| (name, Group::Roads, kind)));
        let one = |(name, group, kind): (&str, Group, Kind)| {
            let mut t = track.clone_empty();
            let own = if group == Group::Roads { road_own() } else { Own::new() };
            let high = matches!(kind, Kind::Straight { .. } | Kind::Bridge { .. });
            t.pieces.push(Piece { id: 1, kind: kind.clone(), on: None, at: DVec3::ZERO, yaw: 0.0, own: own.clone() });
            Item { name: name.into(), group, kind, own, lines: lines(&t.solve(), high) }
        };
        Self { items: items.into_iter().map(one).collect(), prints: vec![] }
    }

    pub fn find(&self, name: &str) -> Option<usize> {
        self.items.iter().position(|i| i.name == name)
    }

    /// Adds a blueprint, or puts it in the place of one with the same name.
    pub fn keep(&mut self, name: &str, part: Blueprint, like: &Track) {
        let clip = Clip::new(part, like);
        let print = Print { name: name.into(), lines: lines(&clip.solved, false), clip: Arc::new(clip) };
        self.prints.retain(|p| p.name != name);
        self.prints.push(print);
        self.prints.sort_by_key(|p| p.name.to_lowercase());
    }
}

/// The fields of a usual road.
pub fn road_own() -> Own {
    Own::from_iter([("cars".to_string(), 1.into())])
}

/// Makes a road junction as large as its roads need.
pub fn grow(kind: &mut Kind, own: &Own, base: &Fields, unit: f64) {
    if let Kind::Meet { length, .. } = kind {
        let need = base.with(own).half() * 2.8;
        if length.mm(unit) < need || length.mm(unit) > need + unit {
            *length = Len::Units((need / unit * 4.0).ceil() / 4.0);
        }
    }
}

/// A picture of track: from above, or from the side. Platforms are short
/// lines of their own.
fn lines(solved: &Solved, side: bool) -> Lines {
    let mut out: Vec<Vec<[f64; 2]>> = vec![];
    let see = |p: DVec3| if side { [p.x, -p.z * 4.0] } else { [p.x, -p.y] };
    for p in &solved.pieces {
        for r in p.routes.iter().filter(|r| r.spots.len() > 1) {
            let l = r.length();
            let n = 24;
            out.push((0..=n).map(|i| see(r.spot(l * i as f64 / n as f64).p)).collect());
            if let Kind::Station { sides, .. } = p.kind {
                for (k, not) in [(1.0, Sides::Right), (-1.0, Sides::Left)] {
                    if sides != not {
                        out.push((0..=1).map(|i| see(r.spot(l * (0.1 + 0.8 * i as f64)).at(k * 60.0, 0.0))).collect());
                    }
                }
            }
            if let Kind::Buffer { .. } = p.kind {
                let s = r.spot(l);
                out.push([-14.0, 14.0].map(|x| see(s.at(x, 0.0))).into());
            }
        }
    }
    let all = || out.iter().flatten();
    let (mut low, mut high) = ([f64::MAX; 2], [f64::MIN; 2]);
    for p in all() {
        for k in 0..2 {
            (low[k], high[k]) = (low[k].min(p[k]), high[k].max(p[k]));
        }
    }
    let size = (high[0] - low[0]).max(high[1] - low[1]).max(1e-6) / 2.0;
    out.iter().map(|l| l.iter().map(|p| [0, 1].map(|k| ((p[k] - (low[k] + high[k]) / 2.0) / size) as f32)).collect()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use world::{City, Command, Laid, On};

    #[test]
    fn everything_in_the_toolbox_can_be_laid() {
        let city = City::default();
        let kit = Kit::new(city.track());
        assert!(kit.items.len() > 20);
        for i in &kit.items {
            assert!(!i.lines.is_empty() && i.lines.iter().flatten().flatten().all(|v| v.abs() <= 1.0001), "{}", i.name);
            // Slopes go down from somewhere.
            let mut c = City::default();
            let high = DVec3::Z * if i.name == "Slope down" || i.name == "Road down" { 100.0 } else { 0.0 };
            c.apply(Command::Lay(vec![Laid::new(i.kind.clone(), i.own.clone(), On::Ground(high, 0.0))])).unwrap_or_else(|e| panic!("{}: {e}", i.name));
            // A road stays one that can be laid with more lanes and a wide pavement.
            if track::is_road(&i.own) {
                let mut own = i.own.clone();
                own.extend([("cars".to_string(), 2.into()), ("width".to_string(), Fields::road_width(2, 40.0).into())]);
                let mut kind = i.kind.clone();
                grow(&mut kind, &own, &city.track().fields, city.track().unit);
                let mut c = City::default();
                c.apply(Command::Lay(vec![Laid::new(kind, own, On::Ground(high, 0.0))])).unwrap_or_else(|e| panic!("wide {}: {e}", i.name));
            }
            assert_eq!(kit.items.iter().filter(|j| j.name == i.name).count(), 1);
        }
    }
}
