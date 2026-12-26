//! Where track runs: it is smooth, closes, and says what is wrong with it.
//! Taken from EKCAD's tests, without those of printed parts.

use glam::DVec3;
use serde_json::json;
use track::*;

fn straight(u: f64) -> Kind {
    Kind::Straight { length: Len::Units(u), rise: 0.0 }
}
fn left() -> Kind {
    Kind::Curve { left: true, rise: 0.0 }
}
fn right() -> Kind {
    Kind::Curve { left: false, rise: 0.0 }
}
fn ride(go: Go, slope: [f64; 2]) -> Kind {
    Kind::Ride { go, length: Len::Units(1.0), slope }
}
fn form(form: Form, length: f64, gap: f64) -> Kind {
    Kind::Form { form, left: true, length: Len::Mm(length), gap, count: 3, stops: false }
}
fn station(sides: Sides) -> Kind {
    Kind::Station { length: Len::Units(1.0), sides, platform: 25.0 }
}

/// Adds pieces one after the other.
fn chain(t: &mut Track, kinds: impl IntoIterator<Item = Kind>) {
    for k in kinds {
        let on = t.pieces.last().map(|p| Attach { to: End(p.id, 1), mine: 0 });
        t.add(k, on, DVec3::ZERO, 0.0);
    }
}
fn with(s: System, kinds: impl IntoIterator<Item = Kind>) -> Track {
    let mut t = Track::new(s);
    chain(&mut t, kinds);
    t
}
fn says(t: &Track, what: &str) -> bool {
    t.advice(&t.solve()).iter().any(|n| n.text.contains(what))
}

/// A small closed coaster.
fn coaster() -> Track {
    let points = [[0.0, 0.0, 20.0], [150.0, 0.0, 90.0], [270.0, 110.0, 110.0], [150.0, 230.0, 60.0], [0.0, 230.0, 30.0], [-110.0, 115.0, 20.0]];
    let points = points.map(|p| Point { at: DVec3::from(p), tilt: None }).into();
    with(System::Coaster, [Kind::Path { points, closed: true }])
}

/// Checks that the track has no kinks, within pieces and where they meet.
fn smooth(t: &Track, what: &str) {
    t.check().unwrap_or_else(|e| panic!("{what}: {e}"));
    let s = t.solve();
    for p in &s.pieces {
        for w in p.routes.iter().flat_map(|r| r.spots.windows(2)) {
            assert!(w[0].p.is_finite() && w[1].s > w[0].s, "{what}: stands still in {}", p.id);
            assert!(w[0].t.angle_between(w[1].t) < 0.14, "{what}: a kink in {}", p.id);
            assert!(w[0].u.angle_between(w[1].u) < 0.14, "{what}: a twist in {}", p.id);
        }
    }
    for (a, b) in &s.joints {
        let (p, q) = (s.port(*a).unwrap(), s.port(*b).unwrap());
        assert!(p.pos.distance(q.pos) < 0.3 && p.dir().dot(q.dir()) < -0.999, "{what}: a step between {a:?} and {b:?}");
    }
}

#[test]
fn all_systems_run_smoothly() {
    for s in System::ALL {
        let t = with(s, [straight(1.0), left(), right(), station(Sides::Both), Kind::Bridge { length: Len::Units(4.0), height: 60.0 }, straight(0.5), Kind::Buffer { length: Len::Units(0.5) }]);
        smooth(&t, s.name());
        let solved = t.solve();
        assert_eq!((solved.joints.len(), solved.open.len()), (6, 1), "{}", s.name());
    }
}

#[test]
fn circles_close_and_gaps_are_filled() {
    let mut t = with(System::Train, (0..8).map(|_| left()));
    let s = t.solve();
    assert!(s.open.is_empty() && s.joints.len() == 8, "{:?}", s.open);
    // Without the last piece, the search finds it.
    t.remove(&[t.pieces[7].id]);
    let s = t.solve();
    let (a, b) = t.nearest_gap(&s).unwrap();
    assert_eq!(s.open.len(), 2);
    let way = t.close_with(&track::Own::new(), s.port(End(7, 1)).unwrap(), s.port(End(1, 0)).unwrap()).unwrap();
    assert!(way.kinds.len() == 1 && way.kinds[0].0 == left() && way.gap < 1e-6);
    // Anything else is closed by a bent piece.
    t.pieces[3].own.insert("angle".into(), 30.0.into());
    t.add(Kind::Link { to: a }, Some(Attach { to: b, mine: 0 }), DVec3::ZERO, 0.0);
    assert!(t.solve().open.is_empty());
    smooth(&t, "closed with a link");
}

#[test]
fn junctions_and_crossings_go_on_at_every_end() {
    for s in System::ALL {
        let one = Len::Units(1.0);
        let forks = [Fork::Left, Fork::Right, Fork::Y].map(|fork| (Kind::Junction { fork, length: one }, 3));
        for (k, ends) in forks.into_iter().chain([(Kind::Crossing { length: one, angle: 90.0 }, 4)]) {
            let what = format!("{} {k:?}", s.name());
            let mut t = with(s, [straight(0.5), k]);
            for e in 1..ends {
                t.add(straight(0.5), Some(Attach { to: End(2, e), mine: 0 }), DVec3::ZERO, 0.0);
            }
            smooth(&t, &what);
            let solved = t.solve();
            assert_eq!((solved.joints.len(), solved.open.len()), (ends, ends), "{what}");
        }
    }
}

#[test]
fn a_merge_joins_two_ways() {
    let mut t = with(System::Train, [straight(1.0)]);
    // Entered from behind, through one of its ways out.
    t.add(Kind::Junction { fork: Fork::Left, length: Len::Units(1.0) }, Some(Attach { to: End(1, 1), mine: 1 }), DVec3::ZERO, 0.0);
    t.add(straight(1.0), Some(Attach { to: End(2, 0), mine: 0 }), DVec3::ZERO, 0.0);
    assert_eq!(t.solve().joints.len(), 2);
    smooth(&t, "merge");
}

#[test]
fn the_outer_lane_is_longer() {
    for s in System::ALL {
        let mut t = Track::new(s);
        t.fields.lanes = 2;
        t.fields.auto_bank = false;
        chain(&mut t, [straight(0.5), left(), straight(0.5)]);
        let r = &t.solve().pieces[1].routes[0];
        let long = |k: f64| r.spots.windows(2).map(|w| w[0].at(k, 0.0).distance(w[1].at(k, 0.0))).sum::<f64>();
        // By the angle times the distance.
        let d = t.fields.spacing;
        assert!((long(-d / 2.0) - long(d / 2.0) - d * t.fields.angle.to_radians()).abs() < 0.1, "{}", s.name());
    }
}

#[test]
fn every_lane_goes_on() {
    for s in System::ALL {
        let mut t = Track::new(s);
        t.fields.lanes = 2;
        chain(&mut t, [straight(1.0), left()]);
        let solved = t.solve();
        let p = &solved.pieces[0];
        assert_eq!((p.centers.len(), p.ports.len()), (2, 4));
        // Both lanes are joined, and four ends are left.
        assert_eq!((solved.joints.len(), solved.open.len()), (2, 4), "{}", s.name());
        // Single track on each lane of the wide one.
        for e in solved.open.into_iter().filter(|e| e.0 == 2) {
            let id = t.add(straight(0.5), Some(Attach { to: e, mine: 0 }), DVec3::ZERO, 0.0);
            t.piece_mut(id).unwrap().own.insert("lanes".into(), 1.into());
        }
        let solved = t.solve();
        let (a, b) = (solved.piece(3).unwrap(), solved.piece(4).unwrap());
        assert!((a.at.distance(b.at) - t.fields.spacing).abs() < 1e-6, "{}", s.name());
        assert_eq!(solved.joints.len(), 4);
    }
}

#[test]
fn wide_track_goes_back_to_wide_track() {
    let mut t = Track::new(System::Train);
    t.fields.lanes = 3;
    chain(&mut t, [straight(1.0)]);
    // Attached to where the first one begins.
    let solved = t.solve();
    for lane in 0..3 {
        let to = End(1, lane * 2);
        let mine = Track::lane_for(&solved, to, 3, 2);
        let mut u = t.clone();
        u.add(straight(1.0), Some(Attach { to, mine }), DVec3::ZERO, 0.0);
        assert_eq!(u.solve().joints.len(), 3, "lane {lane}");
    }
}

#[test]
fn a_closed_coaster_leans_into_its_curves() {
    let t = coaster();
    smooth(&t, "coaster");
    assert!(t.advice(&t.solve()).is_empty(), "{:?}", t.advice(&t.solve()));
    assert!(t.posts(&t.solve()).0.len() >= 8);
    let s = t.solve();
    let q = &s.pieces[0].routes[0].spots;
    let most = q.iter().map(|q| q.left().z.abs()).fold(0.0, f64::max);
    assert!(most > 0.35, "{most}");
    // Also where the end meets the beginning.
    let (a, b) = (q[q.len() - 1], q[0]);
    assert!(a.p.distance(b.p) < 0.01 && a.t.angle_between(b.t) < 0.12 && a.u.angle_between(b.u) < 0.15);
}

#[test]
fn loops_corkscrews_and_helixes_are_smooth() {
    for (kind, turns) in [
        (Kind::Loop { radius: 45.0, shift: 34.0 }, true),
        (Kind::Corkscrew { length: Len::Units(2.0), radius: 25.0, left: true }, true),
        (Kind::Helix { left: true, turns: 1.5, rise: 60.0 }, false),
    ] {
        let mut t = with(System::Coaster, [straight(0.5), kind.clone(), straight(0.5)]);
        t.pieces[0].at.z = 20.0;
        smooth(&t, &format!("{kind:?}"));
        let s = t.solve();
        assert_eq!(s.pieces.iter().flat_map(|p| &p.routes[0].spots).any(|q| q.u.z < -0.9), turns);
        assert!(s.pieces[2].routes[0].spots[0].u.z > 0.99);
    }
}

#[test]
fn rides_follow_the_slope() {
    let t = with(System::Coaster, [straight(1.0), ride(Go::Straight, [0.0, 40.0]), ride(Go::Straight, [0.0, 40.0]), ride(Go::Left, [0.0, 0.0]), ride(Go::Straight, [0.0, -30.0]), ride(Go::Right, [0.0, 0.0]), straight(1.0)]);
    smooth(&t, "ride");
    let solved = t.solve();
    assert!(solved.notes.is_empty(), "{:?}", solved.notes);
    assert!(solved.pieces[3].at.z > 40.0);
    for w in solved.pieces.iter().flat_map(|p| p.routes[0].spots.windows(2)) {
        let step = w[1].p - w[0].p;
        assert!(step.normalize().dot(w[0].t) > 0.999);
        assert!((w[1].s - w[0].s - step.length()).abs() < 0.02);
    }
    // A level piece on a slope is noticed.
    let t = with(System::Coaster, [ride(Go::Straight, [0.0, 40.0]), station(Sides::Left)]);
    assert!(t.solve().notes.iter().any(|n| n.text.contains("level")));
    // Taken off, it keeps its slope.
    let mut t = with(System::Coaster, [ride(Go::Straight, [0.0, 40.0]), ride(Go::Straight, [0.0, 10.0])]);
    t.detach(2);
    assert!(matches!(t.pieces[1].kind, Kind::Ride { slope, .. } if (slope[0] - 40.0).abs() < 1e-6), "{:?}", t.pieces[1].kind);
}

#[test]
fn supports_leave_the_lower_track_free() {
    let mut t = with(System::Train, [Kind::Bridge { length: Len::Units(4.0), height: 70.0 }]);
    // Right under the bridge.
    let low = t.add(straight(2.0), None, DVec3::new(400.0, -200.0, 0.0), 90.0);
    t.supports.every = 100.0;
    let (posts, _) = t.posts(&t.solve());
    assert!(posts.iter().any(|p| p.piece == 1) && !posts.iter().any(|p| p.piece == low));
    assert!(!says(&t, "runs into"));
    // Tracks on the same level are reported.
    t.pieces[0].kind = straight(4.0);
    assert!(says(&t, "runs into"));
}

#[test]
fn a_steep_hill_stands_on_single_columns() {
    let mut t = coaster();
    if let Kind::Path { points, .. } = &mut t.pieces[0].kind {
        points[1].at = DVec3::new(191.0, -39.0, 128.0);
    }
    assert!(t.posts(&t.solve()).0.iter().all(|p| p.apart == 0.0));
    // So does a slope made of pieces, while a helix still needs two legs.
    let up = Kind::Straight { length: Len::Units(1.0), rise: 90.0 };
    let t = with(System::Coaster, [up.clone(), up]);
    let (posts, notes) = t.posts(&t.solve());
    assert!(posts.len() >= 3 && notes.is_empty() && posts.iter().all(|p| p.apart == 0.0));
    let t = with(System::Coaster, [Kind::Helix { left: true, turns: 2.0, rise: 140.0 }]);
    assert!(t.posts(&t.solve()).0.iter().any(|p| p.apart > 0.0));
}

#[test]
fn tight_curves_are_noticed() {
    let mut t = with(System::Model, [left()]);
    assert!(!says(&t, "too tight"));
    t.fields.radius = 60.0;
    assert!(says(&t, "too tight"));
}

#[test]
fn quick_leans_are_noticed() {
    let mut t = with(System::Coaster, [straight(0.5), left(), left(), straight(0.5)]);
    assert!(!says(&t, "leans over"));
    t.pieces[1].own.insert("tilt".into(), json!([null, 80.0]));
    t.pieces[2].own.insert("tilt".into(), json!([-80.0, null]));
    assert!(says(&t, "leans over"));
}

#[test]
fn platforms_in_the_way_are_noticed() {
    for s in System::ALL {
        let blocks = |between: Option<Kind>, sides: Sides| {
            let fork = Kind::Junction { fork: Fork::Right, length: Len::Units(1.0) };
            says(&with(s, [straight(0.5), fork].into_iter().chain(between).chain([station(sides), left()])), "platform")
        };
        // With these sizes, only the branch of the model train reaches that far.
        assert_eq!(blocks(None, Sides::Both), s == System::Model, "{}", s.name());
        assert!(!blocks(None, Sides::Left), "{}", s.name());
        assert!(!blocks(Some(straight(2.0)), Sides::Both), "{}", s.name());
    }
}

/// What the buttons of an editor add, on every system.
#[test]
fn usual_sizes_are_fine() {
    for s in System::ALL {
        for k in Track::new(s).usual() {
            let t = with(s, [straight(1.0), k]);
            let what = format!("{} {}", s.name(), t.name(&t.pieces[1]));
            smooth(&t, &what);
            let notes = t.advice(&t.solve());
            assert!(notes.is_empty(), "{what}: {notes:?}");
        }
    }
}

#[test]
fn by_hand_is_the_same_junction() {
    let length = Len::Units(1.5);
    let kinds = [
        Kind::Junction { fork: Fork::Left, length },
        Kind::Junction { fork: Fork::Y, length },
        Kind::Crossing { length, angle: 60.0 },
        form(Form::Scissors, 200.0, 60.0),
        form(Form::Triangle, 220.0, 60.0),
    ];
    for k in kinds {
        let mut t = with(System::Train, [straight(0.5), k.clone()]);
        for e in 1..t.solve().pieces[1].ports.len() {
            t.add(straight(0.25), Some(Attach { to: End(2, e), mine: 0 }), DVec3::ZERO, 0.0);
        }
        let before = t.solve();
        t.pieces[1].kind = t.by_hand(&t.pieces[1]).unwrap();
        smooth(&t, "by hand");
        for (a, b) in before.pieces.iter().zip(&t.solve().pieces) {
            assert_eq!(a.ports.len(), b.ports.len(), "{k:?}");
            assert!(a.ports.iter().zip(&b.ports).all(|(p, q)| p.pos.distance(q.pos) < 0.01), "{k:?}");
        }
    }
}

#[test]
fn yards_have_buffers() {
    let t = with(System::Model, [straight(0.5), Kind::Form { form: Form::Fan, left: true, length: Len::Mm(350.0), gap: 58.0, count: 3, stops: true }]);
    let solved = t.solve();
    assert_eq!((solved.pieces[1].ports.len(), solved.open.len()), (1, 1));
}

#[test]
fn turntables_need_room_between_their_ends() {
    let table = |ways| with(System::Train, [Kind::Turntable { length: Len::Mm(220.0), ways, facing: 0 }]);
    table(vec![0.0, 60.0, -60.0]).check().unwrap();
    assert!(table(vec![0.0, 10.0]).check().is_err());
}

#[test]
fn what_is_attached_stays_at_its_end() {
    let mut t = with(System::Train, [Kind::Turntable { length: Len::Mm(220.0), ways: vec![0.0, 60.0, -60.0], facing: 0 }]);
    for e in 1..4 {
        t.add(straight(0.5), Some(Attach { to: End(1, e), mine: 0 }), DVec3::ZERO, 0.0);
    }
    let before = t.solve();
    // The first way out goes away, and with it the numbers of the others change.
    t.reshape(1, |p| {
        if let Kind::Turntable { ways, .. } = &mut p.kind {
            ways.remove(0);
        }
        Ok(())
    })
    .unwrap();
    t.check().unwrap();
    assert!(before.pieces.iter().zip(&t.solve().pieces).all(|(a, b)| a.at.distance(b.at) < 1e-6));
    assert!(t.pieces[1].on.is_none() && t.pieces[2].on.is_some() && t.pieces[3].on.is_some());
}

#[test]
fn track_survives_a_file() {
    let mut t = with(System::Train, [form(Form::Fan, 200.0, 50.0), ride(Go::Left, [0.0, 5.0]), Kind::Turntable { length: Len::Mm(200.0), ways: vec![0.0], facing: 1 }]);
    t.pieces[1].own.insert("tilt".into(), json!([null, 15.0]));
    t.pieces.push(Piece { id: 9, kind: t.by_hand(&t.pieces[0]).unwrap(), ..t.pieces[0].clone() });
    let text = serde_json::to_string(&t).unwrap();
    assert_eq!(serde_json::from_str::<Track>(&text).unwrap(), t);
}
