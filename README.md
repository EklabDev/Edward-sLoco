# TrackGame

A 3D sandbox where you shape land, lay track and road, build a town, and ride through it. See [PLAN.md](PLAN.md) for the plan and its stages. Stages 1 to 6 are done, and stage 7 (Steam) is built but not yet tried with Steam: shape land and water, build track, roads and roller coasters with a toolbox and a track editor, put up houses and change them part by part, copy, paste, undo, save, and ride through it by day or night in a train, a car or a roller coaster.

The game shows the first steps when it opens on an empty map: how to build a roller coaster with a loop, and ride it. They are also in the window "Cities".

## Build and test

```bash
cargo run
cargo test --workspace
cargo run -- --picture map.png    # opens the game, saves a picture and quits
cargo run -- --play tests/play/circuit.txt
```

The last one plays the game by itself, with the mouse and keys of a script, and fails if something is not as expected. Its pictures go to `target/play`. The orders are listed at the top of `crates/game/src/play.rs`. A script never touches your own cities.

To measure changes of a city with 2,000 pieces, hills, rivers, 200 cars and 1,000 buildings without graphics, and then frames in it (the first one also makes the city):

```bash
cargo run --release -p world --example speed -- target/large.json
cargo run --release -- --play tests/speed.txt
```

`rust-toolchain.toml` chooses the Apple Silicon toolchain. On Windows, set `RUSTUP_TOOLCHAIN=stable` first.

GitHub checks macOS or Windows only when you start it, to save Actions minutes:

```bash
gh workflow run check.yml -f system=macOS    # or Windows
```

## To give to others

```bash
tools/pack.sh plain
```

makes `target/pack/plain-mac/TrackGame-mac.zip`, which needs no store. It is for the kind of Mac that Rust is set up for; `rustup target add x86_64-apple-darwin` adds Intel Macs. Without a certificate from Apple, another Mac refuses it at first: open it once, then System Settings, Privacy & Security, "Open Anyway".

To publish a version, set it in `Cargo.toml`, run `cargo check`, commit, push, and run `tools/release.sh`. It tests the game, builds it for Macs, Windows and Linux, signs and notarizes the one for Macs, makes the tag, and puts all on the GitHub releases, so other Macs open it without a warning. Versions before 1.0.0 become betas.

For Windows, `tools/pack.sh windows` makes `target/pack/plain-windows/TrackGame-windows.zip` on a Mac, not signed. It needs `brew install mingw-w64` and `rustup target add x86_64-pc-windows-gnu` once. To make it on GitHub instead, start `gh workflow run package.yml` and take `plain-windows` from the finished run, or add `-f release=beta-0.1.1` to put it on that release, if it has none yet. The top of [package.yml](.github/workflows/package.yml) says how signing is set up.

For Linux, `tools/pack.sh linux` makes `target/pack/plain-linux/TrackGame-linux.tar.gz` for PCs. It builds in Docker, so Docker has to run. `tools/linux/try.sh tests/linux.txt` starts that game in an Ubuntu without a screen and plays a script.

## For Steam

```bash
tools/pack.sh         # the full game as an app, in target/pack/mac
tools/pack.sh demo    # the demo, in target/pack/demo-mac
```

The same workflow makes the Windows folders for Steam. What has to be entered on Steam's site, and how to upload, is in [tools/steam/README.md](tools/steam/README.md). `cargo run` is without Steam, and `cargo run --features steam` with it. Everything but sharing works without Steam too.

## Controls

| | |
|---|---|
| Move the view | WASD or arrows, or drag with the middle button. With Select, also the left one on empty land |
| Turn and tilt | Hold the right button and drag, or Q and E |
| Zoom | Scroll or pinch |
| Choose | Click a piece. Shift and click for one more or less, Shift and drag for a frame, Cmd and click or L for everything connected, Cmd+A for all |
| Choose several | Tick "Choose several" in the toolbox: every click chooses one more, and a drag draws a frame. Drag any of them, and all move together |
| Change what is chosen | Drag to move, R to turn, Delete to remove, or use the track editor. G takes it into the hand without holding a button |
| Menu | Click with the right button, without moving the mouse. It has everything for what is chosen |
| Bridge a gap | Choose two tracks, right-click, and "Bridge the gap", or J. It fits exactly: with ordinary pieces, one that bends, or curves. Where there is too little room, the last straight is made shorter |
| Copy | Cmd+C, Cmd+X, Cmd+V, and Cmd+D for a copy at once. Click as often as you like, Esc when done |
| Undo and redo | Cmd+Z, Shift+Cmd+Z. The game says what it undid, and building goes on from there. Junction settings and trains are not undone |
| Toolbox | It is a tree: click a section to open it, and the one before closes. Search looks everywhere, or only in the section that is open. Click a picture, or drag it into the world. Keys: 1 straight, 2 curve left, 3 curve right, 4 slope up, 5 slope down, 6 draw freely, 7 join two ends, 8 shape the land. While you build roads or roller coasters, 1 to 5 are the same for those |
| Shape the land | Land in the toolbox: raise, lower, smooth, flatten, paint, and how high the water is. Hold the mouse button, [ and ] change the size of the brush |
| Track and land | Track makes its own banks, cuttings, bridges and tunnels, and gives the land back when it is removed. In the track editor a piece can be told to always shape the land, or to stand on a bridge instead of a bank |
| Lay the blue piece | Click or Enter. R turns it, or attaches it by its next end |
| Roads | Roads in the toolbox, or Draw and then "a road". In the track editor: one or two lanes each way, the pavement and the colours. Cars turn back where a road ends |
| Level crossings | They appear by themselves where a road crosses rails at the same height. Trains and roads never join |
| Cars | The slider at the bottom of the toolbox. They find their own way, drive on the right, and wait for each other and for trains |
| Roller coasters | Roller coaster in the toolbox. A train rolls by its own weight, so it needs a chain lift or a launch, and a hill that is higher than what comes after it. In the track editor: tubes, box or wood, and whether trains roll, are lifted, braked or launched. If a train does not make it, the game says where and why |
| Buildings, trees, lamps | In the toolbox, below the track. Beside a road, houses turn to it and stand wall to wall, and lamps and benches go onto the pavement. Hold Alt to put them exactly where the mouse is |
| Change a building | Choose it and press B, or click "Change this building". Pick a part and click or drag on the grid. [ and ] change the storey, R turns stairs and gable roofs, Esc when done. "Empty floor" in the toolbox is a building to start from nothing |
| Blueprints | Choose anything, give it a name and click Keep. Also in the building editor |
| Junctions | Click track with a junction in the hand to put it into the track. R tries the other ways it fits, and an end that is near is joined by itself. Join makes one too: click an end, and then the middle of other track. Every point of a junction has a bar that shows where trains go: click it for the next way, or click a blue bar for that way. Right-click a bar for its two modes. Yellow is manual and stays as you set it. Green is automatic and goes to the next way after every train. A train that comes from the other side sets the point for itself. X switches the one under the mouse, or the next one ahead while you ride. Blue bars can be turned off in the settings |
| Save and open | Cities, in the toolbox. The game also saves by itself, as Autosave |
| Go on somewhere else | Click a green arrow, or N for new track |
| Close the gap | C |
| Train | T sends a train out of the factory on this track, and there can be many. They keep apart by themselves. In the toolbox: stop, speed, ride, To the factory and To the storage. A train finds the way by itself, and it only leaves the map in a factory |
| Train factory | Rails, then Stations and trains. Click straight track to put it in there. Click the factory for its window: build trains from engines, coaches and wagons in any color, change those that are inside, send them out, and call them back. T brings a factory if there is none |
| Stations and storage | Trains wait in a station, for as long as you set there. The time left is shown, and Leave now sends them on at once. In a storage they stay until you press Send it out |
| Time of day | The slider in the toolbox. With "Passes", time goes on by itself |
| Model cities | Cities, then Model cities: Round the yard, Two loops, Bridge and tunnel. Toy train sets in blue, ready to play with |
| Settings | In the toolbox: full screen, shadows, size of the panels, sound, music, mouse, and your achievements. M turns the sound off and on |
| Give to somebody | Cities, then File beside a saved city or a blueprint, and send the file that is shown. To add one that you got, drop it onto the game |
| Share | With Steam: Cities, then Share beside a saved city or a blueprint. What you subscribed to in the Workshop is in the same list, and in the toolbox |
| Delete | Cities, then Delete. The file goes into the folder `deleted`, so it is not lost |
| Ride | Click the train or a car, or F. Drag to look around, V for the next seat or car, Esc to get out |

On Windows and Linux, use Ctrl instead of Cmd.

With a controller, the left stick moves a pointer over the screen, the right one turns the view, and A clicks. All buttons are listed in the settings. Names need a keyboard, but without one the game makes them up.

Cities, blueprints and settings are in `~/Library/Application Support/TrackGame` on a Mac, in `%APPDATA%\TrackGame` on Windows, and in `~/.local/share/TrackGame` on Linux.

## Layout

| Folder | What it holds |
|---|---|
| `crates/track` | Where track runs: pieces of rails and roads, junctions, level crossings, free paths, warnings, supports. Started as a copy of EKCAD's |
| `crates/sim` | Trains that move along the track, roller coasters that roll by their weight, and cars that find their way on the roads |
| `crates/world` | The land, what stands on it, how track shapes it and every change of it, and the scale between track (mm, z up) and world (m, y up) |
| `crates/game` | The Bevy app. All sounds are made in `sound.rs`, there are no sound files |
| `crates/steam` | Achievements and the Workshop. Only built with the feature `steam`; a folder stands in for it in scripts |

Only `game` knows about graphics.
