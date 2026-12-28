//! Calm music that comes and goes: a soft piano over long chords, with much
//! silence. Every piece is new, made here from a number, so there are no files
//! and nobody else's tunes.

use crate::Step;
use crate::camera::View;
use crate::files::Settings;
use crate::sky::Clock;
use crate::sound::{Noise, even, file};
use bevy::audio::{PlaybackSettings, Volume};
use bevy::prelude::*;
use bevy::tasks::{AsyncComputeTaskPool, Task, block_on, poll_once};
use std::f32::consts::{PI, TAU};

pub fn plugin(app: &mut App) {
    app.init_resource::<Player>().add_systems(Update, play.in_set(Step::Look));
}

/// Samples in a second, on both sides.
const RATE: usize = 32000;
/// How long it is quiet between two pieces, in seconds.
const REST: [f32; 2] = [15.0, 40.0];

/// One note: when, how high in half tones (60 is the middle C), how long it is
/// held, how hard it is played, and how far to the right.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Note {
    at: f32,
    pitch: i32,
    long: f32,
    hard: f32,
    side: f32,
}

struct Dice(Noise);

impl Dice {
    fn new(seed: u32) -> Self {
        let mut n = Noise(seed.wrapping_mul(2654435761) | 1);
        (0..8).for_each(|_| _ = n.next());
        Self(n)
    }
    /// From 0 to 1.
    fn part(&mut self) -> f32 {
        self.0.next() * 0.5 + 0.5
    }
    fn between(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.part()
    }
    fn pick<T: Copy>(&mut self, all: &[T]) -> T {
        all[((self.part() * all.len() as f32) as usize).min(all.len() - 1)]
    }
}

/// The piano, the long chords, and how long it all is.
struct Score {
    piano: Vec<Note>,
    pad: Vec<Note>,
    long: f32,
}

/// Steps of a scale over its first note, by their number from there.
fn step(scale: &[i32; 7], n: i32) -> i32 {
    scale[n.rem_euclid(7) as usize] + 12 * n.div_euclid(7)
}

/// Writes a piece. At night it is darker and slower.
fn compose(seed: u32, night: bool) -> Score {
    let mut d = Dice::new(seed);
    let scale = if night { d.pick(&[[0, 2, 3, 5, 7, 9, 10], [0, 2, 3, 5, 7, 8, 10]]) } else { d.pick(&[[0, 2, 4, 5, 7, 9, 11], [0, 2, 4, 6, 7, 9, 11]]) };
    let key = d.pick(&[-5, -3, -2, 0, 2, 3]) + 60;
    let beat = if night { d.between(0.98, 1.15) } else { d.between(0.82, 0.98) };
    let bar = beat * 4.0;
    // Chords by the step that they stand on. None of them wants to go anywhere.
    let roads: [[i32; 4]; 6] = [[0, 3, 0, 4], [0, 5, 3, 4], [3, 0, 3, 5], [0, 2, 3, 3], [5, 3, 0, 4], [0, 4, 5, 3]];
    let (first, second) = (d.pick(&roads), d.pick(&roads));
    // Steps of the scale without the two that rub against the others.
    let soft: Vec<i32> = (0..15).filter(|n| ![3, 6].contains(&(n % 7))).collect();
    // A short thought of a few notes that comes back again and again.
    let thought = |d: &mut Dice| {
        let rhythm = d.pick(&[&[0.0, 1.5, 2.0][..], &[0.0, 1.0, 2.5], &[0.5, 1.0, 2.0, 3.0], &[0.0, 2.0], &[0.0, 0.5, 1.0, 2.5]]);
        let mut now = d.between(3.0, 7.0) as i32;
        rhythm.iter().map(|r| {
            let was = now;
            now = (now + d.pick(&[-2, -1, -1, 1, 1, 2])).clamp(1, soft.len() as i32 - 1);
            (*r, was)
        }).collect::<Vec<(f32, i32)>>()
    };
    let (one, two) = (thought(&mut d), thought(&mut d));
    let (mut piano, mut pad) = (vec![], vec![]);
    let bars = 24;
    for i in 0..bars {
        let at = 0.5 + i as f32 * bar;
        // Four lines: alone, with the tune, another one, and home again.
        let part = [0, 1, 1, 2, 1, 3][i / 4];
        let root = if part == 2 { second } else { first }[i % 4];
        let last = i + 1 == bars;
        let root = if last { 0 } else { root };
        // The left hand: a low note, and the chord opened slowly over it.
        let late = d.between(0.0, 0.03);
        piano.push(Note { at: at + late, pitch: key - 24 + step(&scale, root), long: bar * 1.2, hard: d.between(0.42, 0.55), side: -0.25 });
        let open: &[(f32, i32)] = if last { &[(0.5, 4), (1.0, 7), (1.6, 9), (2.4, 11)] } else { d.pick(&[&[(1.0, 4), (2.0, 7), (3.0, 9)][..], &[(1.0, 4), (1.5, 8), (3.0, 7)], &[(1.0, 2), (2.0, 4)], &[(0.5, 4), (1.0, 6), (2.5, 8)]]) };
        for (b, n) in open {
            // Now and then one is left out.
            if last || d.part() < 0.86 {
                piano.push(Note { at: at + b * beat + d.between(-0.02, 0.035), pitch: key - 12 + step(&scale, root + n - 2 * (*n >= 9) as i32), long: beat * 2.5, hard: d.between(0.2, 0.34), side: -0.1 });
            }
        }
        // The right hand, with a rest after every line.
        let sings = matches!(part, 1 | 2) && (i % 4 != 3 || d.part() < 0.35) || part == 3 && i % 4 == 0;
        if sings {
            let lift = if part == 2 { 1 } else { 0 };
            for (b, n) in if part == 2 { &two } else { &one } {
                let n = if d.part() < 0.2 { n + d.pick(&[-1, 1]) } else { *n } + lift;
                let pitch = key + step(&scale, soft[n.clamp(0, soft.len() as i32 - 1) as usize]);
                piano.push(Note { at: at + b * beat + d.between(-0.02, 0.05), pitch, long: beat * 2.0, hard: d.between(0.42, 0.68), side: 0.25 });
                // Seldom the same note above, like an echo.
                if d.part() < 0.08 && pitch <= 79 {
                    piano.push(Note { at: at + (b + 0.5) * beat, pitch: pitch + 12, long: beat, hard: 0.22, side: 0.45 });
                }
            }
        }
        if i >= 4 && !last {
            for (k, n) in [0, 4, 9].into_iter().enumerate() {
                pad.push(Note { at, pitch: key - 12 + step(&scale, root + n), long: bar, hard: [0.5, 0.4, 0.26][k], side: [0.0, -0.6, 0.6][k] });
            }
        }
    }
    let fits = |n: &mut Note| n.at = n.at.max(0.0);
    piano.iter_mut().for_each(fits);
    Score { piano, pad, long: 0.5 + bars as f32 * bar + 6.0 }
}

fn hertz(pitch: f32) -> f32 {
    440.0 * ((pitch - 69.0) / 12.0).exp2()
}

/// A tone that costs little: it is turned on a little for every sample.
struct Tone {
    now: Vec2,
    turn: Vec2,
}

impl Tone {
    fn new(hertz: f32) -> Self {
        Self { now: Vec2::X, turn: Vec2::from_angle(TAU * hertz / RATE as f32) }
    }
    fn next(&mut self) -> f32 {
        self.now = self.turn.rotate(self.now);
        self.now.y
    }
}

/// How loud a note is on the left and on the right.
fn sides(side: f32) -> [f32; 2] {
    let a = (side + 1.0) * PI / 4.0;
    [a.cos(), a.sin()]
}

/// A piano with felt before its strings.
fn strike(out: &mut [Vec<f32>; 2], n: &Note) {
    let base = hertz(n.pitch as f32);
    let from = (n.at * RATE as f32) as usize;
    // High strings are heard for a shorter time.
    let hold = (4.2 * (220.0 / base).powf(0.55)).clamp(0.9, 6.5);
    let many = ((hold * 1.6 + n.long * 0.3).min(8.0) * RATE as f32) as usize;
    let [l, r] = sides(n.side);
    for k in 1..=9 {
        let k = k as f32;
        // Strings are a little stiff, so that their overtones are too high.
        let high = base * k * (1.0 + 0.0004 * k * k).sqrt();
        if high > 7000.0 {
            break;
        }
        // Played softly, there are fewer overtones.
        let loud = n.hard * (-(k - 1.0) * (1.25 - 0.7 * n.hard)).exp() * (1.0 + 0.25 * (k * 2.3).sin());
        let fall = (-(0.9 + 0.55 * k) / (hold * RATE as f32)).exp();
        // Two strings that are not quite alike.
        let mut pair = [Tone::new(high * 0.9997), Tone::new(high * 1.0004)];
        let mut now = loud * 0.5;
        for i in 0..many {
            let Some(at) = (from + i < out[0].len()).then_some(from + i) else { break };
            let t = i as f32 / RATE as f32;
            let end = ((many - i) as f32 / (0.4 * RATE as f32)).min(1.0);
            let v = now * end * (1.0 - (-t * 260.0).exp());
            let [a, b] = [pair[0].next(), pair[1].next()];
            out[0][at] += v * l * (a * 1.1 + b * 0.9);
            out[1][at] += v * r * (a * 0.9 + b * 1.1);
            now *= fall;
        }
    }
}

/// A long and soft chord that swells and goes.
fn swell(out: &mut [Vec<f32>; 2], n: &Note) {
    let (from, long) = ((n.at * RATE as f32) as usize, n.long + 2.4);
    let [l, r] = sides(n.side);
    for (k, loud) in [(1.0, 1.0), (2.0, 0.22), (3.0, 0.07)] {
        for (off, side) in [(-0.07, [1.0, 0.5]), (0.06, [0.5, 1.0])] {
            let mut tone = Tone::new(hertz(n.pitch as f32 + off) * k);
            for i in 0..(long * RATE as f32) as usize {
                let Some(at) = (from + i < out[0].len()).then_some(from + i) else { break };
                let t = i as f32 / RATE as f32;
                let shape = (t / 2.2).min(1.0).min((long - t) / 2.4).max(0.0);
                let v = tone.next() * n.hard * loud * shape * shape * (3.0 - 2.0 * shape) * 0.17;
                out[0][at] += v * l * side[0];
                out[1][at] += v * r * side[1];
            }
        }
    }
}

/// A large room around it.
fn room(dry: &[f32], seed: usize) -> Vec<f32> {
    let mut wet = vec![0.0; dry.len()];
    for ms in [43.7, 53.3, 61.9, 71.1, 79.3, 89.9] {
        let mut line = vec![0.0f32; (ms * RATE as f32 / 1000.0) as usize + seed];
        let back = 0.001f32.powf(ms / 1000.0 / 3.6);
        let (mut at, mut dull) = (0, 0.0);
        for (x, y) in dry.iter().zip(&mut wet) {
            let old = line[at];
            // Walls take the high tones first.
            dull += (old - dull) * 0.32;
            line[at] = x + dull * back;
            at = (at + 1) % line.len();
            *y += old / 6.0;
        }
    }
    for ms in [5.3, 12.7] {
        let mut line = vec![0.0f32; (ms * RATE as f32 / 1000.0) as usize + seed / 2];
        let mut at = 0;
        for y in &mut wet {
            let old = line[at];
            let new = *y + old * 0.6;
            line[at] = new;
            *y = old - new * 0.6;
            at = (at + 1) % line.len();
        }
    }
    wet
}

/// Both sides of a whole piece, one after the other sample by sample.
fn perform(seed: u32, night: bool) -> Vec<f32> {
    let score = compose(seed, night);
    let n = (score.long * RATE as f32) as usize;
    let mut out = [vec![0.0; n], vec![0.0; n]];
    score.piano.iter().for_each(|s| strike(&mut out, s));
    score.pad.iter().for_each(|s| swell(&mut out, s));
    let wet = [room(&out[0], 0), room(&out[1], 37)];
    let mut all = Vec::with_capacity(n * 2);
    for i in 0..n {
        let end = ((n - i) as f32 / (4.0 * RATE as f32)).min(1.0);
        all.extend([0, 1].map(|s| (out[s][i] * 0.72 + wet[s][i] * 0.6) * end));
    }
    even(all, 0.85)
}

/// Which piece is next, and when.
#[derive(Resource)]
struct Player {
    seed: u32,
    /// Seconds until the next one.
    rest: f32,
    made: Option<Task<AudioSource>>,
    /// It is heard now.
    on: Option<Entity>,
    loud: f32,
}

impl Default for Player {
    fn default() -> Self {
        let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_secs() as u32);
        Self { seed, rest: 2.0, made: None, on: None, loud: 0.0 }
    }
}

#[allow(clippy::too_many_arguments)]
fn play(mut commands: Commands, mut p: ResMut<Player>, settings: Res<Settings>, clock: Res<Clock>, view: Res<View>, time: Res<Time<Real>>, mut sources: ResMut<Assets<AudioSource>>, mut sinks: Query<&mut AudioSink>) {
    let p = &mut *p;
    let dt = time.delta_secs().min(0.1);
    // Softer on a ride, where there is more to hear.
    let want = settings.loud() * settings.music * if *view == View::Sky { 0.8 } else { 0.55 };
    p.loud += (want - p.loud) * (1.0 - (-3.0 * dt).exp());
    if let Some(e) = p.on {
        if let Ok(mut sink) = sinks.get_mut(e) {
            // Off, it waits where it is.
            if want == 0.0 && p.loud < 0.004 {
                sink.pause();
            } else {
                sink.play();
                sink.set_volume(Volume::Linear(p.loud));
            }
        } else if commands.get_entity(e).is_err() {
            // It ended, and took itself away.
            p.on = None;
            p.rest = Dice::new(p.seed ^ 0x5bd1).between(REST[0], REST[1]);
        }
        return;
    }
    if want == 0.0 {
        return;
    }
    p.rest -= dt;
    match &mut p.made {
        None => {
            // While it is quiet, the next one is made beside the game.
            p.seed = p.seed.wrapping_add(1);
            let (seed, night) = (p.seed, clock.night > 0.5);
            p.made = Some(AsyncComputeTaskPool::get().spawn(async move { file(&perform(seed, night), RATE, 2) }));
        }
        Some(task) if p.rest <= 0.0 => if let Some(source) = block_on(poll_once(task)) {
            p.made = None;
            p.on = Some(commands.spawn((AudioPlayer(sources.add(source)), PlaybackSettings { volume: Volume::Linear(p.loud), ..PlaybackSettings::DESPAWN })).id());
        },
        Some(_) => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_piece_is_calm() {
        for seed in 0..300 {
            for night in [false, true] {
                let s = compose(seed, night);
                assert!((75.0..125.0).contains(&s.long), "{}", s.long);
                assert!(s.piano.iter().all(|n| (28..=96).contains(&n.pitch) && n.at + 1.0 < s.long && n.hard < 0.7), "{seed} {:?}", s.piano);
                // About one note in a second, and never a run of them.
                let thick = s.piano.len() as f32 / s.long;
                assert!((0.6..1.8).contains(&thick), "{seed} {thick}");
                // Every note belongs to one scale of seven.
                let used: std::collections::BTreeSet<i32> = s.piano.iter().chain(&s.pad).map(|n| n.pitch.rem_euclid(12)).collect();
                assert!(used.len() <= 7, "{seed} {used:?}");
            }
        }
        // Another number is another piece, and the same one is the same.
        assert_ne!(compose(1, false).piano, compose(2, false).piano);
        assert_eq!(compose(1, false).piano, compose(1, false).piano);
    }

    #[test]
    fn it_is_soft_and_ends_in_silence() {
        let all = perform(3, false);
        let most = all.iter().fold(0.0f32, |a, b| a.max(b.abs()));
        assert!(all.iter().all(|s| s.is_finite()) && (0.8..0.9).contains(&most));
        let level = |part: &[f32]| (part.iter().map(|s| s * s).sum::<f32>() / part.len() as f32).sqrt();
        assert!(level(&all[all.len() - RATE..]) < 0.01);
        // Nothing cracks: no sample is far from the one before it on its side.
        let jump = all.windows(3).map(|w| (w[2] - w[0]).abs()).fold(0.0, f32::max);
        assert!(jump < 0.35, "{jump}");
        assert!((0.03..0.3).contains(&level(&all)), "{}", level(&all));
    }

    /// To listen to some: `cargo test --release -p trackgame samples -- --ignored`.
    #[test]
    #[ignore = "writes files to listen to"]
    fn samples() {
        std::fs::create_dir_all("../../target/music").unwrap();
        for (seed, night) in [(3, false), (8, false), (5, true)] {
            let now = std::time::Instant::now();
            let f = file(&perform(seed, night), RATE, 2);
            println!("{seed}: made in {:?}", now.elapsed());
            std::fs::write(format!("../../target/music/{}-{seed}.wav", if night { "night" } else { "day" }), &f.bytes).unwrap();
        }
    }
}
