//! Whole towns with cars, for a long time.

use glam::DVec3;
use sim::cars::{Roads, SORTS, Traffic};
use sim::{Car, Rails, Train};
use track::{Attach, End, Kind, Len, Own, Solved, System, Track, cross};

fn road(n: u32) -> Own {
    Own::from_iter([("cars".to_string(), n.into())])
}
fn straight(units: f64) -> Kind {
    Kind::Straight { length: Len::Units(units), rise: 0.0 }
}
fn put(t: &mut Track, kind: Kind, own: Own, on: Option<Attach>, at: DVec3, yaw: f64) -> u32 {
    let id = t.add(kind, on, at, yaw);
    t.piece_mut(id).unwrap().own = own;
    id
}

/// Streets around blocks, so many each way. The outer ones stick out.
fn town(n: usize, long: f64, wide: u32) -> Track {
    let mut t = Track::new(System::Model);
    let size = if wide > 1 { 1.75 } else { 1.0 };
    let step = (size + long) * t.unit;
    let half = size * t.unit / 2.0;
    for (x, y) in (0..n).flat_map(|x| (0..n).map(move |y| (x, y))) {
        let mid = DVec3::new(x as f64, y as f64, 0.0) * step;
        put(&mut t, Kind::Meet { length: Len::Units(size), arms: 4 }, road(wide), None, mid - DVec3::X * half, 0.0);
        put(&mut t, straight(long), road(1 + (x as u32 + y as u32) % wide), None, mid + DVec3::X * half, 0.0);
        put(&mut t, straight(long), road(wide), None, mid + DVec3::Y * half, 90.0);
    }
    t.check().unwrap();
    t
}

fn boxes(traffic: &Traffic, roads: &Roads) -> Vec<(DVec3, DVec3, f64, u64)> {
    traffic.autos.iter().map(|a| { let p = traffic.pose(roads, a); (p.at, p.ahead, SORTS[a.sort][0] / 2.0, a.id) }).collect()
}

/// Whether two cars are in the same place: five round spots along each.
fn crash(a: &(DVec3, DVec3, f64, u64), b: &(DVec3, DVec3, f64, u64)) -> bool {
    a.0.distance(b.0) < a.2 + b.2 && {
        let on = |c: &(DVec3, DVec3, f64, u64)| [-0.8, -0.4, 0.0, 0.4, 0.8].map(|k| c.0 + c.1 * c.2 * k);
        on(a).iter().any(|p| on(b).iter().any(|q| p.distance(*q) < 15.0))
    }
}

struct Seen {
    lost: usize,
    crashes: usize,
    /// The least that all cars together drove in a minute, in millimetres.
    least: f64,
    /// The longest that a car stood.
    longest: f64,
}

fn drive(solved: &Solved, cars: usize, minutes: usize) -> Seen {
    let roads = Roads::new(solved, cross::levels(solved).0);
    assert!(roads.room() >= cars, "only {} cars fit", roads.room());
    let mut t = Traffic::default();
    let (dt, mut out) = (0.05, Seen { lost: 0, crashes: 0, least: f64::MAX, longest: 0.0 });
    let mut still: std::collections::HashMap<u64, f64> = Default::default();
    for minute in 0..minutes {
        let mut far = 0.0;
        for k in 0..(60.0 / dt) as usize {
            t.fill(&roads, cars, None);
            t.step(&roads, dt, &[]);
            far += t.autos.iter().map(|a| a.speed * dt).sum::<f64>();
            if k % 10 == 0 {
                let all = boxes(&t, &roads);
                for (i, j) in (0..all.len()).flat_map(|i| (0..i).map(move |j| (i, j))).filter(|(i, j)| crash(&all[*i], &all[*j])) { if out.crashes < 4 { println!("  {minute}:{k} {} | {}", t.tell(&roads, i), t.tell(&roads, j)); } }
                out.crashes += (0..all.len()).map(|i| (0..i).filter(|j| crash(&all[i], &all[*j])).count()).sum::<usize>();
                for a in &t.autos {
                    let s = still.entry(a.id).or_default();
                    *s = if a.speed < 1.0 { *s + 10.0 * dt } else { 0.0 };
                    out.longest = out.longest.max(*s);
                }
            }
        }
        if minute > 0 {
            out.least = out.least.min(far);
        }
    }
    assert_eq!(t.autos.len(), cars);
    out.lost = t.lost;
    out
}

fn fine(name: &str, s: Seen, cars: usize) {
    println!("{name}: lost {}, crashes {}, least {:.0} m a minute each, longest stand {:.0} s", s.lost, s.crashes, s.least * 0.087 / cars as f64, s.longest);
    assert_eq!((s.lost, s.crashes), (0, 0));
    // Every car gets on, and all of them all the time.
    assert!(s.least * 0.087 / cars as f64 > 60.0 && s.longest < 60.0);
}

/// What the plan asks for: 100 cars, 30 minutes, and no permanent jam.
#[test]
fn a_hundred_cars_drive_for_half_an_hour() {
    fine("Town", drive(&town(6, 3.0, 1).solve(), 100, 30), 100);
}

#[test]
fn wide_and_narrow_roads_go_together() {
    fine("Wide", drive(&town(4, 4.0, 2).solve(), 60, 10), 60);
}

#[test]
fn a_full_town_does_not_get_stuck() {
    let solved = town(4, 2.0, 1).solve();
    let n = Roads::new(&solved, vec![]).room();
    let s = drive(&solved, n * 3 / 4, 10);
    println!("Full: {n} fit. Lost {}, crashes {}, least {:.0} m, longest {:.0} s", s.lost, s.crashes, s.least * 0.087 / n as f64, s.longest);
    assert!(s.crashes == 0 && s.lost < 5 && s.least > 0.0);
}

#[test]
fn a_road_that_ends_leads_back() {
    let mut t = Track::new(System::Model);
    put(&mut t, straight(4.0), road(1), None, DVec3::ZERO, 0.0);
    fine("Dead end", drive(&t.solve(), 4, 3), 4);
}

/// Rails in the middle between two junctions, and right behind one.
fn many(seeds: std::ops::Range<u64>) {
    for seed in seeds {
        rails_through(seed, [0.5, 0.32, 0.2, 0.42][seed as usize % 4], [280.0, 140.0, 287.0][seed as usize % 3], true);
    }
}

#[test]
fn trains_and_cars_never_meet() {
    many(0..6);
}
#[test]
fn trains_and_cars_never_meet_2() {
    many(6..11);
}
#[test]
fn trains_and_cars_never_meet_3() {
    many(11..16);
}

/// Faster than any train in the game, so that there is hardly ever a gap. Cars
/// may give up then, but none may be hit.
#[test]
fn no_car_is_hit_by_a_very_fast_train() {
    for seed in [2, 14, 15] {
        rails_through(seed, [0.42, 0.32, 0.2][seed as usize % 3], 400.0, false);
    }
}

fn rails_through(seed: u64, side: f64, fast: f64, fair: bool) {
    let mut t = town(3, 4.0, 1);
    // Rails across all streets that go up, and the train goes back and forth.
    let step = 5.0 * t.unit;
    let first = put(&mut t, straight(6.0), Own::new(), None, DVec3::new(-700.0, step * side, 0.0), 0.0);
    let mut last = first;
    for _ in 0..3 {
        last = put(&mut t, straight(6.0), Own::new(), Some(Attach { to: End(last, 1), mine: 0 }), DVec3::ZERO, 0.0);
    }
    let solved = t.solve();
    let levels = cross::levels(&solved).0;
    assert_eq!(levels.len(), 3);
    let (rails, roads) = (Rails::new(&solved, &Default::default()), Roads::new(&solved, levels));
    let mut train = Train::new(&rails, first, vec![Car { long: 75.0, base: 34.0 }; 3]).unwrap();
    train.cruise = fast;
    let mut cars = Traffic::new(seed);
    let (mut shut, mut over, mut waited) = (0, 0, 0);
    let mut log: std::collections::VecDeque<String> = Default::default();
    for tick in 0..12_000 {
        // Somebody plays with the speed.
        if seed % 2 == 1 && tick % 700 == 0 {
            train.cruise = if train.cruise > 200.0 { 60.0 } else { fast.max(287.0) };
        }
        let closed: Vec<f64> = roads.levels().iter().map(|l| train.arrives(&rails, &l.rails).into_iter().fold(f64::INFINITY, f64::min)).collect();
        shut += closed.iter().filter(|c| **c < 7.0).count();
        let used: Vec<_> = roads.levels().iter().enumerate().filter(|l| cars.uses(l.0)).flat_map(|l| l.1.rails.clone()).collect();
        train.hold(&rails, &used);
        waited += (train.speed() == 0.0) as usize;
        train.step(&rails, 0.05);
        cars.fill(&roads, 40, None);
        cars.step(&roads, 0.05, &closed);
        if tick % 10 == 0 { for (i, a) in cars.autos.iter().enumerate() { log.push_back(format!("{tick} #{} closed {closed:?} train {:.0} {}", a.id, train.poses(&rails)[0].at.x, cars.tell(&roads, i))); } while log.len() > 1200 { log.pop_front(); } }
        let all = boxes(&cars, &roads);
        for p in train.poses(&rails) {
            for (i, a) in all.iter().enumerate() {
                let ok = [-1.0, 0.0, 1.0].iter().all(|k| { let d = a.0 + a.1 * a.2 * *k - p.at; d.dot(p.ahead).abs() > 42.0 || (d - p.ahead * d.dot(p.ahead)).length() > 24.0 });
                if !ok { for l in log.iter().filter(|l| l.contains(&format!(" #{} ", a.3))) { println!("{l}"); } panic!("a car is hit {}", cars.tell(&roads, i)); }
            }
        }
        for l in roads.levels() {
            let mid = l.road.routes[l.route].spot((l.from + l.to) / 2.0).p;
            over += all.iter().any(|a| a.0.distance(mid) < 25.0) as usize;
        }
    }
    println!("{seed}: closed {shut} times, crossed {over}, lost {}, train stood {waited}", cars.lost);
    assert!(shut > 500 && over > 200 && (cars.lost == 0 || !fair));
}

#[test]
fn cars_stay_when_the_town_grows() {
    let mut t = town(3, 3.0, 1);
    let roads = Roads::new(&t.solve(), vec![]);
    let mut cars = Traffic::default();
    for _ in 0..600 {
        cars.fill(&roads, 25, None);
        cars.step(&roads, 0.05, &[]);
    }
    let ids: Vec<u64> = cars.autos.iter().map(|a| a.id).collect();
    put(&mut t, straight(2.0), road(1), None, DVec3::new(-3000.0, 0.0, 0.0), 0.0);
    let more = Roads::new(&t.solve(), vec![]);
    cars.stay(&roads, &more);
    assert_eq!(ids, cars.autos.iter().map(|a| a.id).collect::<Vec<_>>());
    // A road goes away, and the cars on it with it.
    let gone = t.pieces[1].id;
    t.remove(&[gone]);
    let fewer = Roads::new(&t.solve(), vec![]);
    cars.stay(&more, &fewer);
    for _ in 0..2000 {
        cars.fill(&fewer, 25, None);
        cars.step(&fewer, 0.05, &[]);
        let all = boxes(&cars, &fewer);
        assert!((0..all.len()).all(|i| (0..i).all(|j| !crash(&all[i], &all[j]))));
    }
    assert_eq!((cars.autos.len(), cars.lost), (25, 0));
}
