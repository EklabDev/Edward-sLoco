# TrackGame

A 3D sandbox where you shape land, lay track and road, build a town, and ride through it. See [PLAN.md](PLAN.md) for the plan and its stages. Stage 1 is done: lay track on a flat map, put a train on it, and ride.

## Build and test

```bash
cargo run
cargo test --workspace
cargo run -- --picture map.png    # opens the game, saves a picture and quits
cargo run -- --play tests/play/circuit.txt
```

The last one plays the game by itself, with the mouse and keys of a script, and fails if something is not as expected. Its pictures go to `target/play`. The orders are listed at the top of `crates/game/src/play.rs`.

`rust-toolchain.toml` chooses the Apple Silicon toolchain. On Windows, set `RUSTUP_TOOLCHAIN=stable` first.

GitHub checks macOS on every push. The Windows check is slow and only runs when you start it:

```bash
gh workflow run check.yml
```

## Controls

| | |
|---|---|
| Move the view | WASD or arrows, or drag with the middle button. With no tool chosen, also the left one |
| Turn and tilt | Drag with the right button, or Q and E |
| Zoom | Scroll or pinch |
| Tools | 1 straight, 2 curve left, 3 curve right, 4 slope up, 5 slope down, 6 draw freely |
| Lay the blue piece | Click or Enter. R turns a piece that is not attached |
| Go on somewhere else | Click a green arrow, or N for new track |
| Close the gap | C |
| Take back, or remove the chosen piece | Delete |
| Train | T puts it on the track or away, Space stops it |
| Ride | Click the train, or F. Drag to look around, V for the next seat, Esc to get out |

## Layout

| Folder | What it holds |
|---|---|
| `crates/track` | Where track runs: pieces, junctions, free paths, warnings, supports. Started as a copy of EKCAD's |
| `crates/sim` | Trains that move along the track |
| `crates/world` | The map, what stands on it and every change of it, and the scale between track (mm, z up) and world (m, y up) |
| `crates/game` | The Bevy app |

Only `game` knows about graphics. `steam` from the plan is added when there is something to put in it.
