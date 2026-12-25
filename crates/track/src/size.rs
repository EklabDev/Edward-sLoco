//! The heights and widths that follow from the fields of a track.

use crate::{Fields, Section};

/// Track lower than this needs no support.
pub const LOWEST: f64 = 6.0;
/// Room around the disc of a turntable.
pub const DISC_GAP: f64 = 0.4;

/// The middle of round rails.
pub fn rail_middle(f: &Fields) -> f64 {
    f.height + f.rail.max(f.gauge * 0.22)
}

/// The underside of flat-bottom rails, and of the sleepers.
pub fn sleepers(f: &Fields) -> [f64; 2] {
    if f.ballast { [f.height - 0.3, f.height + (f.height * 0.35).max(1.0)] } else { [0.0, f.height] }
}

/// Where wheels run.
pub fn running(f: &Fields) -> f64 {
    match f.section {
        Section::Tube => rail_middle(f) + f.rail / 2.0,
        Section::Box => rail_middle(f) + f.rail * 0.4,
        Section::Wooden => f.height + 0.8,
        Section::Flat => sleepers(f)[1] - 0.2 + f.rail,
        Section::Road => f.height,
        Section::Grooved | Section::Marble => floor(f),
    }
}

/// The bottom of the grooves or of the channel.
pub fn floor(f: &Fields) -> f64 {
    match f.section {
        Section::Grooved if f.groove > 0.0 => (f.height - f.groove).max(0.8),
        Section::Grooved => f.height - (f.rail * 0.55).min(f.height * 0.5),
        Section::Marble => f.height * 0.6,
        _ => f.height,
    }
}

/// The highest point of the track.
pub fn top(f: &Fields) -> f64 {
    match f.section {
        Section::Grooved => f.height,
        Section::Road | Section::Marble => f.height + f.rail,
        _ => running(f),
    }
}

/// The room between the rims of the wheels and the rails, on each side.
pub fn rim_room(f: &Fields) -> f64 {
    // Track that leans needs more, since the car is stiff and the track is not.
    if f.section == Section::Flat { 0.7 } else { 1.4f64.min(f.gauge * 0.1) }
}

/// How large the disc of a turntable is, from half the length of the piece.
pub fn disc(half: f64) -> f64 {
    half - 2.0 - DISC_GAP
}
