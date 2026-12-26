# TrackGame

A 3D sandbox where you shape land, lay track and road, build a town, and ride through it. See [PLAN.md](PLAN.md) for the plan and its stages. Stages 1 and 2 are done: build with a toolbox and a track editor, copy, paste, undo, save, and ride a train through it.

## Build and test

```bash
cargo run
cargo test --workspace
cargo run -- --picture map.png    # opens the game, saves a picture and quits
cargo run -- --play tests/play/circuit.txt
```

The last one plays the game by itself, with the mouse and keys of a script, and fails if something is not as expected. Its pictures go to `target/play`. The orders are listed at the top of `crates/game/src/play.rs`. A script never touches your own cities.

To measure frames in a city with 2,000 pieces, and changes of it without graphics:

```bash
cargo run --release -- --play tests/speed.txt
cargo run --release -p world --example speed
```

`rust-toolchain.toml` chooses the Apple Silicon toolchain. On Windows, set `RUSTUP_TOOLCHAIN=stable` first.

GitHub checks macOS on every push. The Windows check is slow and only runs when you start it:

```bash
gh workflow run check.yml
```

## Controls

| | |
|---|---|
| Move the view | WASD or arrows, or drag with the middle button. With Select, also the left one on empty land |
| Turn and tilt | Drag with the right button, or Q and E |
| Zoom | Scroll or pinch |
| Choose | Click a piece. Shift and click for one more or less, Shift and drag for a frame, Cmd and click or L for everything connected, Cmd+A for all |
| Change what is chosen | Drag to move, R to turn, Delete to remove, or use the track editor |
| Copy | Cmd+C, Cmd+X, Cmd+V, and Cmd+D for a copy at once. Click as often as you like, Esc when done |
| Undo and redo | Cmd+Z, Shift+Cmd+Z |
| Toolbox | Click a picture, or drag it into the world. Keys: 1 straight, 2 curve left, 3 curve right, 4 slope up, 5 slope down, 6 draw freely, 7 join two ends |
| Lay the blue piece | Click or Enter. R turns it, or attaches it by its next end |
| Blueprints | Choose pieces, give them a name in the track editor and click Keep |
| Junctions | X sets the chosen one, and while riding the next one ahead |
| Save and open | Cities, in the toolbox. The game also saves by itself, as Autosave |
| Go on somewhere else | Click a green arrow, or N for new track |
| Close the gap | C |
| Train | T puts it on the track or away, Space stops it |
| Ride | Click the train, or F. Drag to look around, V for the next seat, Esc to get out |

On Windows and Linux, use Ctrl instead of Cmd.

Cities and blueprints are in `~/Library/Application Support/TrackGame` on a Mac, in `%APPDATA%\TrackGame` on Windows, and in `~/.local/share/TrackGame` on Linux.

## Layout

| Folder | What it holds |
|---|---|
| `crates/track` | Where track runs: pieces, junctions, free paths, warnings, supports. Started as a copy of EKCAD's |
| `crates/sim` | Trains that move along the track |
| `crates/world` | The map, what stands on it and every change of it, and the scale between track (mm, z up) and world (m, y up) |
| `crates/game` | The Bevy app |

Only `game` knows about graphics. `steam` from the plan is added when there is something to put in it.
