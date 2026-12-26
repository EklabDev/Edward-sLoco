//! What is heard. Every sound is made here from noise and tones, so there are
//! no files to load.

use crate::camera::View;
use crate::files::Settings;
use crate::sky::Clock;
use crate::streets::Streets;
use crate::train::Yard;
use crate::{Ask, Step, Town};
use bevy::audio::{PlaybackSettings, Volume};
use bevy::prelude::*;
use std::collections::HashMap;
use std::f32::consts::{PI, TAU};
use track::{Drive, Sort};

pub fn plugin(app: &mut App) {
    app.init_resource::<Levels>().add_systems(Startup, setup).add_systems(Update, ((listen, once).in_set(Step::Look), blend.in_set(Step::Look).after(listen)));
}

/// Samples in a second.
const RATE: usize = 22050;

/// Sounds that go on and on. How loud and how fast changes all the time.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Loop {
    /// Wheels on rails, with their beat.
    Rails,
    /// The roar of a roller coaster.
    Roar,
    Chain,
    Wind,
    Cars,
    Birds,
    Crickets,
    Bell,
}

const LOOPS: [Loop; 8] = [Loop::Rails, Loop::Roar, Loop::Chain, Loop::Wind, Loop::Cars, Loop::Birds, Loop::Crickets, Loop::Bell];

/// Sounds that are heard once.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Once {
    Click,
    Lay,
    Take,
    Whistle,
    Well,
}

const ONCES: [Once; 5] = [Once::Click, Once::Lay, Once::Take, Once::Whistle, Once::Well];

/// Something to hear that no button asks for.
#[derive(Message)]
pub struct Done;

#[derive(Resource)]
struct Sounds(HashMap<Once, Handle<AudioSource>>);

/// How loud and how fast each loop should be.
#[derive(Resource, Default)]
struct Levels(HashMap<Loop, (f32, f32)>);

// ---- Making them ----

/// Noise that is always the same.
struct Noise(u32);

impl Noise {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as f32 / u32::MAX as f32 * 2.0 - 1.0
    }
}

/// Noise between two pitches. Its end goes over into its beginning.
fn band(seconds: f32, low: f32, high: f32, seed: u32) -> Vec<f32> {
    let n = (seconds * RATE as f32) as usize;
    let fade = RATE / 5;
    let mut noise = Noise(seed);
    let k = |f: f32| 1.0 - (-TAU * f / RATE as f32).exp();
    let (a, b, c) = (k(high), k(high), k(low));
    let (mut x, mut y, mut z) = (0.0, 0.0, 0.0);
    let long: Vec<f32> = (0..n + fade + RATE / 2).map(|_| {
        x += (noise.next() - x) * a;
        y += (x - y) * b;
        z += (y - z) * c;
        y - z
    }).skip(RATE / 2).collect();
    let mut out = long[..n].to_vec();
    for i in 0..fade {
        let k = i as f32 / fade as f32;
        out[i] = long[i] * k.sqrt() + long[n + i] * (1.0 - k).sqrt();
    }
    even(out, 0.5)
}

/// Makes the loudest place so loud.
fn even(mut all: Vec<f32>, to: f32) -> Vec<f32> {
    let most = all.iter().fold(1e-6f32, |a, b| a.max(b.abs()));
    all.iter_mut().for_each(|s| *s *= to / most);
    all
}

/// Adds a short sound that begins at a time. What is too long goes on at the
/// beginning, for loops.
fn add(all: &mut [f32], at: f32, seconds: f32, sound: impl Fn(f32) -> f32) {
    let (from, n) = ((at * RATE as f32) as usize, all.len());
    for i in 0..(seconds * RATE as f32) as usize {
        all[(from + i) % n] += sound(i as f32 / RATE as f32);
    }
}

fn silence(seconds: f32) -> Vec<f32> {
    vec![0.0; (seconds * RATE as f32) as usize]
}

/// A tone that is struck: loud at once, and then softer.
fn struck(t: f32, pitch: f32, fall: f32) -> f32 {
    (t * pitch * TAU).sin() * (-t * fall).exp() * (t * 400.0).min(1.0)
}

fn turning(what: Loop) -> Vec<f32> {
    match what {
        Loop::Rails => {
            let mut all = even(band(1.6, 60.0, 420.0, 11), 0.35);
            // Two axles over every joint.
            for at in [0.0, 0.14, 0.8, 0.94] {
                add(&mut all, at, 0.12, |t| 0.45 * struck(t, 170.0, 45.0) + 0.16 * struck(t, 620.0, 70.0));
            }
            even(all, 0.8)
        }
        Loop::Roar => {
            let (low, high) = (band(2.3, 90.0, 300.0, 5), band(2.3, 700.0, 1500.0, 9));
            even(low.iter().zip(&high).enumerate().map(|(i, (a, b))| a + b * (0.35 + 0.12 * (i as f32 / low.len() as f32 * TAU * 21.0).sin())).collect(), 0.8)
        }
        Loop::Chain => {
            let mut all = silence(0.96);
            for i in 0..8 {
                let pitch = if i % 2 == 0 { 900.0 } else { 1080.0 };
                add(&mut all, i as f32 * 0.12, 0.09, |t| struck(t, pitch, 85.0) + 0.6 * struck(t, pitch * 2.7, 130.0) + 0.7 * struck(t, 210.0, 60.0));
            }
            even(all, 0.7)
        }
        Loop::Wind => {
            let all = band(4.0, 250.0, 900.0, 21);
            let n = all.len() as f32;
            even(all.into_iter().enumerate().map(|(i, s)| s * (0.75 + 0.25 * (i as f32 / n * TAU * 3.0).sin())).collect(), 0.7)
        }
        Loop::Cars => even(band(3.0, 50.0, 260.0, 31), 0.7),
        Loop::Birds => {
            let mut all = silence(9.0);
            let mut noise = Noise(99);
            for at in [0.3, 1.9, 2.4, 4.6, 5.1, 7.2, 8.1] {
                let (pitch, n) = (2700.0 + noise.next() * 700.0, 2 + ((noise.next() + 1.0) * 2.0) as usize);
                let loud = 0.5 + 0.4 * noise.next();
                for i in 0..n {
                    // Each one slides up and down.
                    add(&mut all, at + i as f32 * 0.13, 0.1, |t| {
                        let k = t / 0.1;
                        loud * (TAU * (pitch * t + 420.0 * (k * 3.1).sin() * 0.1 / 3.1)).sin() * (k * PI).sin().max(0.0)
                    });
                }
            }
            even(all, 0.5)
        }
        Loop::Crickets => {
            let mut all = silence(4.0);
            for (from, pitch, loud) in [(0.0, 4300.0, 1.0), (0.37, 4650.0, 0.6)] {
                for i in 0..5 {
                    for k in 0..3 {
                        add(&mut all, from + i as f32 * 0.8 + k as f32 * 0.05, 0.035, |t| loud * (t * pitch * TAU).sin() * (t / 0.035 * PI).sin().max(0.0));
                    }
                }
            }
            even(all, 0.35)
        }
        Loop::Bell => {
            let mut all = silence(0.9);
            for at in [0.0, 0.45] {
                add(&mut all, at, 0.8, |t| struck(t, 1050.0, 7.0) + 0.5 * struck(t, 2110.0, 10.0) + 0.3 * struck(t, 3480.0, 16.0));
            }
            even(all, 0.7)
        }
    }
}

fn short(what: Once) -> Vec<f32> {
    match what {
        Once::Click => {
            let mut all = silence(0.05);
            add(&mut all, 0.0, 0.045, |t| struck(t, 1300.0, 130.0));
            even(all, 0.25)
        }
        Once::Lay => {
            let mut all = silence(0.2);
            add(&mut all, 0.0, 0.1, |t| struck(t, 240.0, 40.0) + 0.4 * struck(t, 760.0, 80.0));
            add(&mut all, 0.06, 0.12, |t| 0.8 * struck(t, 330.0, 45.0));
            even(all, 0.6)
        }
        Once::Take => {
            let mut all = silence(0.2);
            add(&mut all, 0.0, 0.19, |t| (TAU * (420.0 * t - 700.0 * t * t)).sin() * (-t * 22.0).exp() * (t * 400.0).min(1.0));
            even(all, 0.45)
        }
        Once::Whistle => {
            let mut all = silence(1.3);
            let mut noise = Noise(7);
            for (at, long) in [(0.0, 0.35), (0.5, 0.75)] {
                let hiss: Vec<f32> = (0..(long * RATE as f32) as usize + 1).map(|_| noise.next()).collect();
                add(&mut all, at, long, |t| {
                    let loud = (t * 25.0).min(1.0) * ((long - t) * 18.0).clamp(0.0, 1.0);
                    let wave = 1.0 + 0.004 * (t * 6.0 * TAU).sin();
                    loud * ([523.0, 659.0, 784.0].iter().map(|p| (t * p * wave * TAU).sin()).sum::<f32>() / 3.0 + 0.06 * hiss[(t * RATE as f32) as usize])
                });
            }
            even(all, 0.6)
        }
        Once::Well => {
            let mut all = silence(0.9);
            for (i, p) in [523.0, 659.0, 784.0, 1046.0].into_iter().enumerate() {
                add(&mut all, i as f32 * 0.09, 0.55, |t| struck(t, p, 7.0) + 0.25 * struck(t, p * 2.0, 11.0));
            }
            even(all, 0.5)
        }
    }
}

/// As a sound file, the simplest kind there is.
fn file(all: &[f32]) -> AudioSource {
    let bytes = all.len() as u32 * 2;
    let mut out = Vec::with_capacity(44 + bytes as usize);
    out.extend(b"RIFF");
    out.extend((36 + bytes).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    // Whole numbers, one channel, 16 bits each.
    out.extend(1u16.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend((RATE as u32).to_le_bytes());
    out.extend((RATE as u32 * 2).to_le_bytes());
    out.extend(2u16.to_le_bytes());
    out.extend(16u16.to_le_bytes());
    out.extend(b"data");
    out.extend(bytes.to_le_bytes());
    all.iter().for_each(|s| out.extend(((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes()));
    AudioSource { bytes: out.into() }
}

// ---- Playing them ----

fn setup(mut commands: Commands, mut sources: ResMut<Assets<AudioSource>>) {
    for l in LOOPS {
        commands.spawn((l, AudioPlayer(sources.add(file(&turning(l)))), PlaybackSettings { volume: Volume::Linear(0.0), paused: true, ..PlaybackSettings::LOOP }));
    }
    commands.insert_resource(Sounds(ONCES.into_iter().map(|o| (o, sources.add(file(&short(o))))).collect()));
}

/// How loud something is from so far away, if it is heard well up to `near` metres.
fn from(far: f32, near: f32) -> f32 {
    1.0 / (1.0 + (far / near).powi(2))
}

/// What there is to hear from here.
#[allow(clippy::too_many_arguments)]
fn listen(mut levels: ResMut<Levels>, town: Res<Town>, yard: Res<Yard>, streets: Res<Streets>, clock: Res<Clock>, view: Res<View>, camera: Single<&Transform, With<Camera3d>>) {
    let eye = camera.translation;
    let mut new: HashMap<Loop, (f32, f32)> = HashMap::new();
    let mut loud = |l: Loop, volume: f32, speed: f32| {
        // The loudest one of each sort is heard.
        let old = new.entry(l).or_insert((0.0, 1.0));
        if volume > old.0 {
            *old = (volume, speed);
        }
    };
    let seated = *view != View::Sky;
    for (r, t) in yard.trains() {
        let Some(far) = r.poses.iter().map(|p| world::to_world(p.at).distance(eye)).reduce(f32::min) else { continue };
        let v = (t.speed() * world::SCALE) as f32;
        let near = from(far, 35.0);
        let moves = (v / 3.0).min(1.0);
        if r.sort == Sort::Coaster {
            loud(Loop::Roar, near * (v / 16.0).min(1.0).powf(1.3), 0.7 + v / 40.0);
            let on = town.city.solved().piece(t.piece()).is_some_and(|p| p.fields.drive == Drive::Lift);
            if on {
                loud(Loop::Chain, near * moves * 0.7, 0.6 + v / 12.0);
            }
        } else {
            loud(Loop::Rails, near * moves * 0.8, (0.45 + v / 22.0).min(2.0));
        }
        if seated && far < 6.0 {
            loud(Loop::Wind, ((v - 4.0) / 20.0).clamp(0.0, 1.0), 0.8 + v / 60.0);
        }
    }
    let cars: f32 = streets.traffic.autos.iter().zip(&streets.poses).map(|(a, p)| from(world::to_world(p.2.at).distance(eye), 14.0) * (a.speed as f32 / 80.0).min(1.0)).sum();
    loud(Loop::Cars, (cars * 0.5).min(0.6), 1.0);
    let bell = streets.bells().map(|p| from(world::to_world(p).distance(eye), 25.0)).fold(0.0, f32::max);
    loud(Loop::Bell, bell * 0.6, 1.0);
    // Birds and crickets are down in the grass.
    let land = town.city.ground().height(eye.x, eye.z);
    let low = from((eye.y - land).max(0.0), 70.0);
    loud(Loop::Birds, 0.3 * low * (1.0 - clock.night * 1.6).max(0.0), 1.0);
    loud(Loop::Crickets, 0.25 * low * (clock.night * 1.6 - 0.6).max(0.0), 1.0);
    levels.0 = new;
}

/// Brings every loop to where it should be, softly.
fn blend(levels: Res<Levels>, settings: Res<Settings>, time: Res<Time<Real>>, mut loops: Query<(&Loop, &mut AudioSink)>, mut now: Local<HashMap<Loop, f32>>) {
    let k = 1.0 - (-6.0 * time.delta_secs().min(0.1)).exp();
    for (l, mut sink) in &mut loops {
        let (want, speed) = levels.0.get(l).copied().unwrap_or((0.0, 1.0));
        let is = now.entry(*l).or_default();
        *is += (want - *is) * k;
        // What nobody hears costs nothing.
        if *is < 0.003 && want < 0.003 {
            if !sink.is_paused() {
                sink.pause();
            }
            continue;
        }
        if sink.is_paused() {
            sink.play();
        }
        sink.set_volume(Volume::Linear(*is * settings.loud()));
        sink.set_speed(speed);
    }
}

/// Sounds for what the player does.
#[allow(clippy::too_many_arguments)]
fn once(mut commands: Commands, mut asked: MessageReader<Ask>, mut done: MessageReader<Done>, sounds: Res<Sounds>, settings: Res<Settings>, town: Res<Town>, yard: Res<Yard>, mut last: Local<(u64, usize, f32, bool)>, time: Res<Time<Real>>) {
    let mut play = |o: Once| {
        if settings.loud() > 0.0 {
            commands.spawn((AudioPlayer(sounds.0[&o].clone()), PlaybackSettings { volume: Volume::Linear(settings.loud() * 0.7), ..PlaybackSettings::DESPAWN }));
        }
    };
    let all: Vec<&Ask> = asked.read().collect();
    let (revision, count) = (town.city.revision(), town.city.track().pieces.len() + town.city.things().len());
    let now = time.elapsed_secs();
    if done.read().count() > 0 {
        play(Once::Well);
    }
    // Shaping the land changes the city in every frame.
    let shaping = all.iter().any(|a| matches!(a, Ask::Dab(_) | Ask::Water(..) | Ask::Edit(..) | Ask::Speed(_) | Ask::Cars(..) | Ask::Hour(_)));
    if last.3 && revision != last.0 && !shaping && now - last.2 > 0.05 {
        play(if count < last.1 { Once::Take } else { Once::Lay });
        last.2 = now;
    } else if all.iter().any(|a| matches!(a, Ask::Tool(_) | Ask::Item(_) | Ask::Print(_) | Ask::Stand(_) | Ask::Open(_) | Ask::NextSeat | Ask::NextTrain | Ask::Leave | Ask::Ride | Ask::Drive | Ask::Clock)) {
        play(Once::Click);
    }
    // An engine tells that it goes.
    if all.contains(&&Ask::Go) && yard.run().is_some_and(|r| r.sort == Sort::Rails) && yard.train().is_some_and(|t| t.running) {
        play(Once::Whistle);
    }
    (last.0, last.1, last.3) = (revision, count, true);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sounds_are_heard_and_do_not_crack() {
        for l in LOOPS {
            let all = turning(l);
            let most = all.iter().fold(0.0f32, |a, b| a.max(b.abs()));
            assert!((0.2..=0.95).contains(&most), "{l:?} {most}");
            // From its end to its beginning, it jumps no more than elsewhere.
            let steps = all.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
            assert!((all[0] - all[all.len() - 1]).abs() <= steps * 1.01, "{l:?}");
        }
        for o in ONCES {
            let all = short(o);
            let most = all.iter().fold(0.0f32, |a, b| a.max(b.abs()));
            assert!((0.2..=0.95).contains(&most) && all[0].abs() < 0.02 && all[all.len() - 1].abs() < 0.03, "{o:?} {most} {}", all[all.len() - 1]);
        }
        let f = file(&[0.0, 0.5, -1.0]);
        assert_eq!((f.bytes.len(), &f.bytes[..4], &f.bytes[8..12]), (50, &b"RIFF"[..], &b"WAVE"[..]));
    }
}
