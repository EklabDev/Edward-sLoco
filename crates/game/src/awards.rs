//! Achievements. The game keeps them itself, and tells Steam if it is there. The
//! demo does not tell it: the full game finds them, and does.

use crate::camera::View;
use crate::files::Settings;
use crate::shop::Shop;
use crate::sky::Clock;
use crate::streets::Streets;
use crate::train::Yard;
use crate::{Ask, Step, Town};
use bevy::prelude::*;
use track::{Kind, Sort};

pub fn plugin(app: &mut App) {
    app.add_systems(Update, watch.in_set(Step::Look));
}

/// The name in Steam's list, and what the player reads. Names never change
/// once the game is out. `tools/steam/README.md` has the same list.
pub const ALL: [(&str, &str, &str); 11] = [
    ("RIDE", "All aboard", "Ride in a train"),
    ("LOOP", "Upside down", "Ride a roller coaster through a loop, and back to the station"),
    ("FAST", "Hold on to your hat", "Ride a roller coaster at 100 km/h"),
    ("NIGHT", "Night train", "Ride in a train at night"),
    ("DRIVE", "Sunday drive", "Ride in a car"),
    ("ARCHITECT", "Architect", "Change a building"),
    ("TOWN", "A small town", "Have 25 buildings in a city"),
    ("CITY", "A real city", "Have 250 buildings in a city"),
    ("LONG", "The long way around", "Have 5 km of rails in a city"),
    ("TRAINS", "Rush hour", "Have 5 trains running at the same time"),
    ("SHARE", "Come and see", "Share a city or a blueprint"),
];

/// What achievements depend on.
#[derive(Default)]
struct Facts {
    /// In a train or a roller coaster that moves, and in a car.
    rides: bool,
    drives: bool,
    night: bool,
    /// How fast the roller coaster is that the player is in, in km/h.
    coaster: f64,
    looped: bool,
    changed: bool,
    houses: usize,
    /// Metres of rails.
    rails: f64,
    trains: usize,
    shared: bool,
}

fn earned(f: &Facts) -> impl Iterator<Item = &'static str> {
    [
        (f.rides, "RIDE"),
        (f.looped, "LOOP"),
        (f.coaster >= 100.0, "FAST"),
        (f.rides && f.night, "NIGHT"),
        (f.drives, "DRIVE"),
        (f.changed, "ARCHITECT"),
        (f.houses >= 25, "TOWN"),
        (f.houses >= 250, "CITY"),
        (f.rails >= 5000.0, "LONG"),
        (f.trains >= 5, "TRAINS"),
        (f.shared, "SHARE"),
    ].into_iter().filter(|a| a.0).map(|a| a.1)
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn watch(mut town: ResMut<Town>, yard: Res<Yard>, streets: Res<Streets>, view: Res<View>, clock: Res<Clock>, shop: Res<Shop>, mut settings: ResMut<Settings>, mut asked: MessageReader<Ask>, mut sound: MessageWriter<crate::sound::Done>, mut last: Local<(f32, bool, Option<(u32, u32)>, bool)>, mut tell: Local<Vec<&str>>, time: Res<Time<Real>>) {
    let (since, changed, boarded, told) = &mut *last;
    *changed |= asked.read().any(|a| matches!(a, Ask::Rework(..)));
    let now = time.elapsed_secs();
    if now - *since < 0.5 {
        return;
    }
    *since = now;
    // What the game says already is read first.
    if !tell.is_empty() && town.news.as_ref().is_none_or(|n| now - n.since > crate::ui::NEWS) {
        town.say(&time, format!("Achievement: {}", tell.join(", ")), false);
        sound.write(crate::sound::Done);
        tell.clear();
    }
    // Steam may not know yet what was done without it.
    if !std::mem::replace(told, true) && !crate::DEMO && let Some(s) = &shop.steam && s.is_real() {
        let known: Vec<&str> = settings.won.iter().map(String::as_str).collect();
        s.unlock(&known);
    }
    let city = &town.city;
    let kmh = |v: f64| v * world::SCALE * 3.6;
    let mut f = Facts { night: clock.night > 0.8, changed: std::mem::take(changed), shared: shop.shared, ..default() };
    match *view {
        View::Seat { .. } => if let Some((r, t)) = yard.run().zip(yard.train()) {
            f.rides = t.speed() > 10.0;
            if let Some(c) = &t.coast {
                f.coaster = kmh(t.speed());
                let was = boarded.filter(|b| b.0 == r.id).map_or(c.rounds, |b| b.1);
                *boarded = Some((r.id, was));
                let nets = city.networks();
                let home = nets.get(&t.piece());
                f.looped = c.rounds > was && city.solved().pieces.iter().any(|p| matches!(p.kind, Kind::Loop { .. }) && nets.get(&p.id) == home);
            }
        },
        View::Auto { id, .. } => f.drives = streets.traffic.autos.iter().any(|a| a.id == id && a.speed > 10.0),
        View::Sky => {}
    }
    if *view == View::Sky {
        *boarded = None;
    }
    f.houses = city.things().values().filter(|t| matches!(t.what, world::What::House(_))).count();
    f.rails = city.solved().pieces.iter().filter(|p| p.fields.sort() == Sort::Rails).filter_map(|p| p.routes.first()).map(|r| r.length()).sum::<f64>() * world::SCALE;
    f.trains = yard.trains().filter(|t| t.1.speed() > 10.0).count();
    let new: Vec<&str> = earned(&f).filter(|n| !settings.won.contains(*n)).collect();
    if new.is_empty() {
        return;
    }
    settings.won.extend(new.iter().map(|n| n.to_string()));
    if !crate::DEMO && let Some(s) = &shop.steam {
        s.unlock(&new);
    }
    // Steam shows them itself.
    if crate::DEMO || shop.steam.as_ref().is_none_or(|s| !s.is_real()) {
        tell.extend(ALL.iter().filter(|a| new.contains(&a.0)).map(|a| a.1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_one_can_be_earned() {
        let all = Facts { rides: true, drives: true, night: true, coaster: 100.0, looped: true, changed: true, houses: 250, rails: 5000.0, trains: 5, shared: true };
        assert_eq!(earned(&all).collect::<Vec<_>>(), ALL.map(|a| a.0));
        assert_eq!(earned(&Facts::default()).count(), 0);
        // The list for Steam is the same one.
        let list = include_str!("../../../tools/steam/README.md");
        for (name, title, text) in ALL {
            assert!(list.contains(&format!("| `{name}` | {title} | {text} |")), "{name}");
        }
    }
}
