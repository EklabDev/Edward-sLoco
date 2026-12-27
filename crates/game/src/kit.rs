//! What the toolbox holds, its pictures, and the colours that track can have.

use bevy::prelude::*;
use bevy::math::DVec3;
use std::sync::Arc;
use track::ways::Form;
use track::{Fields, Fork, Kind, Len, Own, Piece, Sides, Solved, Track};
use world::build::{Part, Piece as Bit, Place, ready};
use world::{Blueprint, Clip, Design, Prop, Thing, What};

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
    Coaster,
    Roads,
    Junctions,
    Special,
}

impl Group {
    pub fn name(self) -> &'static str {
        match self {
            Self::Track => "Track",
            Self::Coaster => "Roller coaster",
            Self::Roads => "Roads",
            Self::Junctions => "Junctions",
            Self::Special => "Stations and trains",
        }
    }
}

/// Lines from -1 to 1, with y down.
pub type Lines = Vec<Vec<[f32; 2]>>;

pub struct Item {
    pub name: String,
    pub group: Group,
    pub kind: Kind,
    /// What makes it a road or a roller coaster, if it is one.
    pub own: Own,
    pub lines: Lines,
}

/// A blueprint of the player.
pub struct Print {
    pub name: String,
    pub clip: Arc<Clip>,
    pub lines: Lines,
}

/// Something ready to be put on the land.
pub struct Stand {
    pub name: String,
    pub shelf: &'static str,
    pub clip: Arc<Clip>,
    pub lines: Lines,
}

/// The sections of the toolbox, and the shelves in them.
pub const TREE: [(&str, &[&str]); 5] = [
    ("Rails", &["Track", "Junctions", "Stations and trains"]),
    ("Roller coaster", &[]),
    ("Roads", &[]),
    ("Buildings and plants", &SHELVES),
    ("My blueprints", &[]),
];

/// The shelves for those.
pub const SHELVES: [&str; 4] = ["Homes", "More buildings", "Trees and plants", "Street"];

#[derive(Resource)]
pub struct Kit {
    pub items: Vec<Item>,
    pub stands: Vec<Stand>,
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
        let ride = |drive: &str| coaster_own().into_iter().chain((!drive.is_empty()).then(|| ("drive".to_string(), drive.into()))).collect::<Own>();
        let bend = || ride("").into_iter().chain([("radius".to_string(), 200.0.into()), ("angle".to_string(), 90.0.into())]).collect::<Own>();
        let coaster = [
            ("Coaster station", Kind::Station { length: Len::Units(3.0), sides: Sides::Left, platform: 40.0 }, ride("")),
            ("Chain lift", straight(5.0, 300.0), ride("lift")),
            ("Drop", straight(4.0, -300.0), ride("")),
            ("Loop", Kind::Loop { radius: 70.0, shift: 50.0 }, ride("")),
            ("Coaster left", curve(true), bend()),
            ("Coaster right", curve(false), bend()),
            ("Coaster track", straight(2.0, 0.0), ride("")),
            ("Hill", Kind::Bridge { length: Len::Units(6.0), height: 120.0 }, ride("")),
            ("Climb", straight(4.0, 150.0), ride("")),
            ("Corkscrew", Kind::Corkscrew { length: Len::Units(4.0), radius: 45.0, left: true }, ride("")),
            ("Launch", straight(3.0, 0.0), ride("launch")),
            ("Brakes", straight(2.0, 0.0), ride("brakes")),
        ];
        let shed = |what: &str, length: f64| (Kind::Station { length: Len::Units(length), sides: Sides::Both, platform: 15.0 }, Own::from_iter([("shed".to_string(), what.into())]));
        let sheds = [("Train factory", shed("factory", 2.0)), ("Train storage", shed("storage", 3.0))];
        let one = |(name, group, kind, own): (&str, Group, Kind, Own)| {
            let mut t = track.clone_empty();
            let high = matches!(kind, Kind::Straight { .. } | Kind::Bridge { .. } | Kind::Loop { .. });
            t.pieces.push(Piece { id: 1, kind: kind.clone(), on: None, at: DVec3::ZERO, yaw: 0.0, own: own.clone() });
            Item { name: name.into(), group, kind, own, lines: lines(&t.solve(), high) }
        };
        let stand = |shelf: &'static str, what: What| {
            let t = Thing { id: 1, what, at: DVec3::ZERO, yaw: 0.0 };
            let lines = match &t.what { What::House(d) => front(d), What::Prop(p) => sketch(*p) };
            Stand { name: t.name().into(), shelf, lines, clip: Arc::new(Clip::new(Blueprint { things: vec![t], ..default() }, track)) }
        };
        let [homes, others] = ready();
        // Something to begin with.
        let mut empty = Design::default();
        empty.name = "Empty floor".into();
        for (x, y) in (-2..2).flat_map(|x| (-2..2).map(move |y| (x, y))) {
            empty.put(Part { piece: Bit::Floor, at: [x, y, 0], turn: 0, color: 2, trim: 0 });
        }
        let mut stands: Vec<Stand> = homes.into_iter().map(|d| (SHELVES[0], d)).chain(others.into_iter().chain([empty]).map(|d| (SHELVES[1], d))).map(|(s, d)| stand(s, What::House(Arc::new(d)))).collect();
        stands.extend(Prop::ALL.map(|p| stand(SHELVES[if p.of_street() || p == Prop::Fountain { 3 } else { 2 }], What::Prop(p))));
        let items = items.into_iter().map(|(n, g, k)| (n, g, k, if g == Group::Roads { road_own() } else { Own::new() }));
        let coaster = coaster.into_iter().map(|(n, k, o)| (n, Group::Coaster, k, o));
        let sheds = sheds.into_iter().map(|(n, (k, o))| (n, Group::Special, k, o));
        Self { items: items.chain(sheds).chain(coaster).map(one).collect(), stands, prints: vec![] }
    }

    pub fn find(&self, name: &str) -> Option<usize> {
        self.items.iter().position(|i| i.name == name)
    }

    /// Everything on a shelf: its name, its picture, and what takes it.
    pub fn shelf(&self, shelf: &str) -> Vec<(&str, &Lines, crate::Ask)> {
        let items = self.items.iter().enumerate().filter(|(_, i)| i.group.name() == shelf).map(|(k, i)| (i.name.as_str(), &i.lines, crate::Ask::Item(k)));
        let stands = self.stands.iter().enumerate().filter(|(_, s)| s.shelf == shelf).map(|(k, s)| (s.name.as_str(), &s.lines, crate::Ask::Stand(k)));
        let prints = self.prints.iter().enumerate().filter(|_| shelf == "My blueprints").map(|(k, p)| (p.name.as_str(), &p.lines, crate::Ask::Print(k)));
        items.chain(stands).chain(prints).collect()
    }

    /// Adds a blueprint, or puts it in the place of one with the same name.
    pub fn forget(&mut self, name: &str) {
        self.prints.retain(|p| p.name != name);
    }

    pub fn keep(&mut self, name: &str, part: Blueprint, like: &Track) {
        let clip = Clip::new(part, like);
        let print = Print { name: name.into(), lines: look(&clip), clip: Arc::new(clip) };
        self.prints.retain(|p| p.name != name);
        self.prints.push(print);
        self.prints.sort_by_key(|p| p.name.to_lowercase());
    }
}

/// The fields of a usual road.
pub fn road_own() -> Own {
    Own::from_iter([("cars".to_string(), 1.into())])
}

/// The fields of a usual roller coaster.
pub fn coaster_own() -> Own {
    Own::from_iter([("coaster".to_string(), "tube".into())])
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

/// A picture of a blueprint: a single building from its front, and everything
/// else from above.
fn look(clip: &Clip) -> Lines {
    if let ([], [t]) = (&clip.part.pieces[..], &clip.part.things[..]) {
        return match &t.what { What::House(d) => front(d), What::Prop(p) => sketch(*p) };
    }
    let around = |t: &Thing| {
        let c = t.corners();
        [0, 1, 2, 3, 0].map(|i| [c[i].x, -c[i].y]).to_vec()
    };
    let mut all = drawn(&clip.solved, false);
    all.extend(clip.part.things.iter().map(around));
    fit(all)
}

/// A building from its front: its walls, what is in them, and its roof.
fn front(d: &Design) -> Lines {
    let [low, high] = d.around();
    let edge = |p: &&Part| p.piece.place() == Place::Edge && p.turn.is_multiple_of(2);
    let first = d.parts().iter().filter(edge).map(|p| p.at[1]).min().unwrap_or(0);
    let square = |x: [f64; 2], z: [f64; 2]| vec![[x[0], -z[0]], [x[0], -z[1]], [x[1], -z[1]], [x[1], -z[0]], [x[0], -z[0]]];
    let top = d.parts().iter().filter(|p| p.piece.place() == Place::Edge).map(|p| p.around()[1].z).fold(0.3, f64::max);
    let mut out = vec![square([low.x, high.x], [0.0, top])];
    for p in d.parts().iter().filter(edge).filter(|p| p.at[1] <= first + 2) {
        let [a, b] = p.around();
        let z = match p.piece {
            Bit::Window | Bit::Shop => [0.9, 2.2],
            Bit::Door | Bit::Gate => [0.0, 2.2],
            _ => continue,
        };
        let by = if p.piece == Bit::Gate || p.piece == Bit::Shop { 0.2 } else { 0.55 };
        out.push(square([a.x + by, b.x - by], z.map(|z| z + a.z)));
    }
    let roof = d.parts().iter().filter(|p| matches!(p.piece, Bit::Hip | Bit::Gable) && p.around()[0].z >= top - 0.1).max_by_key(|p| p.at[2]);
    if let Some(r) = roof {
        let (mid, up) = ((low.x + high.x) / 2.0, (high.x - low.x).min(high.y - low.y) * 0.36);
        let ridge = match (r.piece, r.turn % 2) {
            (Bit::Gable, 0) => [low.x, high.x],
            (Bit::Gable, _) => [mid, mid],
            _ => [(low.x + up).min(mid), (high.x - up).max(mid)],
        };
        out.push(vec![[low.x - 0.4, -top], [ridge[0], -top - up], [ridge[1], -top - up], [high.x + 0.4, -top]]);
    }
    fit(out)
}

/// A small drawing of something along the street.
fn sketch(p: Prop) -> Lines {
    let ring = |x: f64, y: f64, a: f64, b: f64| (0..=16).map(|i| (i as f64 / 16.0 * std::f64::consts::TAU).sin_cos()).map(|(s, c)| [x + a * c, y + b * s]).collect::<Vec<_>>();
    fit(match p {
        Prop::Oak => vec![vec![[0.0, 8.0], [0.0, 4.5]], ring(0.0, 2.5, 2.6, 2.4)],
        Prop::Birch => vec![vec![[0.0, 9.0], [0.0, 5.0]], ring(0.0, 3.0, 1.6, 3.0)],
        Prop::Pine => vec![vec![[0.0, 9.0], [0.0, 7.5]], vec![[-2.0, 7.5], [0.0, 3.0], [2.0, 7.5], [-2.0, 7.5]], vec![[-1.5, 4.2], [0.0, 0.0], [1.5, 4.2]]],
        Prop::Bush => vec![ring(0.0, 0.0, 1.2, 0.9), vec![[-1.6, 0.9], [1.6, 0.9]]],
        Prop::Flowers => vec![ring(-1.0, 0.0, 0.4, 0.4), ring(1.0, 0.0, 0.4, 0.4), vec![[-1.0, 0.4], [-1.0, 1.6]], vec![[1.0, 0.4], [1.0, 1.6]], vec![[-2.0, 1.6], [2.0, 1.6]]],
        Prop::Rock => vec![vec![[-1.5, 1.0], [-1.1, 0.0], [0.0, -0.4], [1.2, 0.2], [1.6, 1.0], [-1.5, 1.0]]],
        Prop::Lamp => vec![vec![[0.0, 5.0], [0.0, 0.0], [1.6, -0.2]], vec![[1.1, 0.0], [2.1, 0.0]]],
        Prop::Bench => vec![vec![[-2.0, 0.0], [2.0, 0.0]], vec![[-2.0, -1.0], [2.0, -1.0]], vec![[-1.6, -1.0], [-1.6, 1.0]], vec![[1.6, -1.0], [1.6, 1.0]]],
        Prop::Bin => vec![vec![[-0.8, 0.0], [-0.6, 2.0], [0.6, 2.0], [0.8, 0.0]], vec![[-1.0, 0.0], [1.0, 0.0]]],
        Prop::Sign => vec![ring(0.0, 0.0, 0.9, 0.9), vec![[0.0, 0.9], [0.0, 4.0]]],
        Prop::Shelter => vec![vec![[-2.4, 0.0], [2.4, 0.0]], vec![[-2.0, 0.0], [-2.0, 2.6]], vec![[2.0, 0.0], [2.0, 2.6]], vec![[-1.4, 1.9], [1.4, 1.9]]],
        Prop::Fountain => vec![vec![[-2.4, 1.0], [-2.0, 2.0], [2.0, 2.0], [2.4, 1.0], [-2.4, 1.0]], vec![[0.0, 1.0], [0.0, -1.0]], vec![[-1.4, 0.3], [-0.9, -0.9], [0.0, -1.0], [0.9, -0.9], [1.4, 0.3]]],
    })
}

/// A picture of track: from above, or from the side. Platforms are short
/// lines of their own.
fn lines(solved: &Solved, side: bool) -> Lines {
    fit(drawn(solved, side))
}

fn drawn(solved: &Solved, side: bool) -> Vec<Vec<[f64; 2]>> {
    let mut out: Vec<Vec<[f64; 2]>> = vec![];
    let steep = if solved.pieces.iter().any(|p| p.fields.is_coaster()) { 1.0 } else { 4.0 };
    let see = |p: DVec3| if side { [p.x, -p.z * steep] } else { [p.x, -p.y] };
    for p in &solved.pieces {
        for r in p.routes.iter().filter(|r| r.spots.len() > 1) {
            let l = r.length();
            let n = 24;
            out.push((0..=n).map(|i| see(r.spot(l * i as f64 / n as f64).p)).collect());
            if let Kind::Station { .. } = p.kind && p.fields.shed != track::Shed::None {
                // A house over the track.
                let l = r.length() / 2.0;
                let (low, high) = if p.fields.shed == track::Shed::Factory { (-70.0, 90.0) } else { (-50.0, 60.0) };
                let at = |x: f64, y: f64| see(r.spot(l + x * l * 0.8).at(y, 0.0));
                let mut roof = vec![at(-1.0, low), at(-1.0, high)];
                if p.fields.shed == track::Shed::Factory {
                    roof.extend([at(-0.7, high + 90.0), at(-0.45, high + 90.0), at(-0.3, high), at(0.3, high + 45.0), at(0.3, high), at(1.0, high + 45.0)]);
                } else {
                    roof.push(at(0.0, high + 60.0));
                }
                roof.extend([at(1.0, high), at(1.0, low), at(-1.0, low)]);
                out.push(roof);
            } else if let Kind::Station { sides, .. } = p.kind {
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
    out
}

/// As large as a picture can be.
fn fit(out: Vec<Vec<[f64; 2]>>) -> Lines {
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
            let high = DVec3::Z * if i.name == "Slope down" || i.name == "Road down" || i.name == "Drop" { 400.0 } else { 0.0 };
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
        for s in &kit.stands {
            assert!(SHELVES.contains(&s.shelf) && !s.lines.is_empty() && s.lines.iter().flatten().flatten().all(|v| v.abs() <= 1.0001), "{}", s.name);
            City::default().apply(Command::Place(Arc::new(s.clip.part.clone()), world::Put::Ground(DVec3::ZERO, 45.0))).unwrap();
            assert_eq!(kit.stands.iter().filter(|j| j.name == s.name).count() + kit.items.iter().filter(|i| i.name == s.name).count(), 1);
        }
    }
}
