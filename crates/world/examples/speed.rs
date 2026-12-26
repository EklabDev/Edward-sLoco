//! How long changes take in a large city. The goal is 2000 pieces.
//!
//!     cargo run --release -p world --example speed
//!
//! With a file name, it writes the test city there instead.

use glam::DVec3;
use std::sync::Arc;
use std::time::Instant;
use track::{Kind, Len, Own};
use world::{City, Command, Laid, Map, On, Put, Stock};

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
    if let Some(file) = std::env::args().nth(1) {
        let piece = many.track().pieces[0].id;
        many.apply(Command::Train(Some(Stock { piece, cars: 6, speed: 140.0 }))).unwrap();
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
        println!("{name}: {} pieces", c.track().pieces.len());
        let id = c.track().pieces[c.track().pieces.len() / 2 + 10].id;
        let end = c.solved().open.last().copied();
        let mut n = 1.0;
        time("change a piece", || {
            n += 0.01;
            let kind = Kind::Straight { length: Len::Units(n), rise: 0.0 };
            c.apply(Command::Edit(vec![(id, kind, Own::new())])).unwrap()
        });
        time("undo", || c.undo());
        let to = end.map_or(On::Ground(DVec3::ZERO, 0.0), On::End);
        time("look at a new piece", || c.preview(&[Laid::new(Kind::Curve { left: true, rise: 0.0 }, Own::new(), to)]).0.len());
        time("warnings and pillars (aside)", || c.survey()());
        let text = time("save", || c.save());
        time("load", || City::load(&text).unwrap());
        println!("  the file has {} KB", text.len() / 1024);
    }
}
