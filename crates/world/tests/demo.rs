//! In a file of its own, because the limit counts for the whole program.

use world::{City, Command};

#[test]
fn a_demo_has_less_room() {
    let mut large = City::default();
    for _ in 0..2 {
        large.apply(Command::Lay(City::example())).unwrap();
    }
    world::limit(20, 1);
    let mut c = City::default();
    c.apply(Command::Lay(City::example())).unwrap();
    assert!(c.apply(Command::Lay(City::example())).unwrap_err().contains("demo has room for 20"));
    assert_eq!(c.track().pieces.len(), 18);
    // One from the full game can be opened and changed, and gets no larger.
    let mut c = City::load(&large.save()).unwrap();
    let first = c.track().pieces[0].id;
    c.apply(Command::Remove([first].into())).unwrap();
    assert!(c.apply(Command::Lay(City::example())).is_err());
    assert!(c.undo());
}
