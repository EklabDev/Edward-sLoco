//! How long changes take in a large city. The goal is 2000 pieces.
//!
//!     cargo run --release -p world --example speed
//!
//! With a file name, it writes the test city there instead.

use glam::{DVec3, Vec2};
use std::sync::Arc;
use std::time::Instant;
use track::{Kind, Len, Own};
use world::build::ready;
use world::{Blueprint, Prop, Thing, What, City, Command, Laid, Dab, Map, On, Put, Stock, Way};

fn time<T>(what: &str, mut f: impl FnMut() -> T) -> T {
    let mut all = vec![];
    let mut last = None;
    for _ in 0..7 {
        let t = Instant::now();
        last = Some(f());
        all.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    all.sort_by(f64::total_cmp);
    println!("  {what:<34} {:8.2} ms", all[3]);
    last.unwrap()
}

fn main() {
    // Many circuits that do not touch each other.
    let mut many = City::new(Map::new(2000.0).unwrap());
    let ids = many.apply(Command::Lay(City::example())).unwrap();
    let (part, _) = many.copy(&ids.iter().copied().collect());
    let part = Arc::new(part);
    for i in 1..112 {
        let at = DVec3::new((i % 6) as f64 * 2700.0 - 7000.0, (i / 6) as f64 * 1000.0 - 9000.0, 0.0);
        many.apply(Command::Place(part.clone(), Put::Ground(at, 0.0))).unwrap();
    }
    // Hills and rivers under all of them.
    let mut seed = 3u64;
    let mut dice = |low: f32, high: f32| {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        low + (seed >> 40) as f32 / (1u64 << 24) as f32 * (high - low)
    };
    let dab = |c: &mut City, x: f32, z: f32, radius: f32, by: f32| c.apply_in(Command::Dab(Dab { at: Vec2::new(x, z), radius, way: Way::Raise(by) }), Some(1)).unwrap();
    for _ in 0..90 {
        let (x, z, r, by) = (dice(-950.0, 950.0), dice(-950.0, 950.0), dice(60.0, 180.0), dice(6.0, 26.0));
        dab(&mut many, x, z, r, by);
    }
    for river in 0..3 {
        let mut z = -500.0 + 500.0 * river as f32;
        for i in 0..100 {
            z += dice(-9.0, 9.0);
            dab(&mut many, i as f32 * 20.0 - 990.0, z, 30.0, -7.0);
        }
    }
    // A town at the edge, for cars.
    let own = || Own::from_iter([("cars".to_string(), 1.into())]);
    let block = |x: i32, y: i32| {
        let mid = DVec3::new(8500.0 + x as f64 * 640.0, y as f64 * 640.0 - 6400.0, 0.0);
        let line = || Kind::Straight { length: Len::Units(3.0), rise: 0.0 };
        [(Kind::Meet { length: Len::Units(1.0), arms: 4 }, mid - DVec3::X * 80.0, 0.0), (line(), mid + DVec3::X * 80.0, 0.0), (line(), mid + DVec3::Y * 80.0, 90.0)].map(|(k, at, yaw)| Laid::new(k, own(), On::Ground(at, yaw)))
    };
    many.apply(Command::Lay((0..4).flat_map(|x| (0..20).flat_map(move |y| block(x, y))).collect())).unwrap();
    many.apply(Command::Cars(200)).unwrap();
    // A thousand buildings between its roads, and trees everywhere.
    let small: Vec<Arc<_>> = ready().into_iter().flatten().filter(|d| d.around()[1].x - d.around()[0].x < 9.0).map(Arc::new).collect();
    let mut things = vec![];
    let mut put = |what, at, yaw| things.push(Thing { id: 0, what, at, yaw });
    for i in 0..1000 {
        let (block, k) = (i / 13, i % 13);
        let mid = DVec3::new(8820.0 + (block % 4) as f64 * 640.0, (block / 4) as f64 * 640.0 - 6080.0, 0.0);
        put(What::House(small[i * 7 % small.len()].clone()), mid + DVec3::new((k % 4) as f64 * 115.0 - 172.0, (k / 4) as f64 * 125.0 - 185.0, 0.0), if k < 4 { 0.0 } else { 180.0 });
    }
    for i in 0..1000 {
        put(What::Prop(Prop::ALL[i % 4]), DVec3::new(dice(-11000.0, 11000.0) as f64, dice(-11000.0, 11000.0) as f64, 0.0), 0.0);
    }
    many.apply(Command::Place(Arc::new(Blueprint { things, ..Default::default() }), Put::Ground(DVec3::ZERO, 0.0))).unwrap();
    if let Some(file) = std::env::args().nth(1) {
        let piece = many.track().pieces[0].id;
        many.apply(Command::Train(1, Some(Stock { piece, cars: 6, speed: 140.0, made: vec![] }))).unwrap();
        std::fs::write(file, many.save()).unwrap();
        return;
    }
    // One line through everything, up and down between the edges.
    let mut one = City::new(Map::new(2000.0).unwrap());
    let long = |left: bool| (0..60).map(|_| Kind::Straight { length: Len::Units(1.0), rise: 0.0 }).chain((0..6).map(move |_| Kind::Curve { left, rise: 0.0 }));
    let kinds = (0..31).flat_map(|i| long(i % 2 == 0)).take(2000);
    let first = On::Ground(DVec3::new(-5000.0, -11000.0, 0.0), 0.0);
    one.apply(Command::Lay(kinds.enumerate().map(|(i, k)| Laid::new(k, Own::new(), if i == 0 { first } else { On::Last })).collect())).unwrap();

    for (name, mut c) in [("Many networks", many), ("One network", one)] {
        println!("{name}: {} pieces, {} buildings and trees", c.track().pieces.len(), c.things().len());
        let id = c.track().pieces[c.track().pieces.len() / 2 + 10].id;
        let end = c.solved().open.last().copied();
        let mut n = 1.0;
        time("change a piece", || {
            n += 0.01;
            let kind = Kind::Straight { length: Len::Units(n), rise: 0.0 };
            c.apply(Command::Edit(vec![(id, kind, Own::new())])).unwrap()
        });
        time("undo", || c.undo());
        let mut k = 0.0;
        time("a touch of a brush, 25 m", || {
            k += 7.0;
            c.apply(Command::Dab(Dab { at: Vec2::new(k, k), radius: 25.0, way: Way::Raise(0.2) })).unwrap()
        });
        time("a touch of a brush, 120 m", || {
            k += 7.0;
            c.apply(Command::Dab(Dab { at: Vec2::new(k, k), radius: 120.0, way: Way::Raise(0.2) })).unwrap()
        });
        time("how high everything stands", || c.things().values().map(|t| c.foot(t)).sum::<f32>());
        let to = end.map_or(On::Ground(DVec3::ZERO, 0.0), On::End);
        time("look at a new piece", || c.preview(&[Laid::new(Kind::Curve { left: true, rise: 0.0 }, Own::new(), to)], &Default::default()).0.len());
        let level = c.track().pieces.iter().filter(|p| matches!(p.kind, Kind::Straight { rise: 0.0, .. })).map(|p| p.id).nth(20).unwrap();
        let fork = Kind::Junction { fork: track::Fork::Left, length: Len::Units(1.0) };
        time("look at a junction in the track", || c.into_track(&fork, &Own::new(), level, 100.0, 0, None).map_or(0, |s| s.laid.len()));
        time("warnings and pillars (aside)", || c.survey()());
        time("level crossings (aside)", || track::cross::levels(c.solved()).0.len());
        time("advice alone", || c.track().advice(c.solved()).len());
        let text = time("save", || c.save());
        time("load", || City::load(&text).unwrap());
        println!("  the file has {} KB", text.len() / 1024);
    }
}
