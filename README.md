# TrackGame

A 3D sandbox where you shape land, lay track and road, build a town, and ride through it. See [PLAN.md](PLAN.md) for the plan and its stages. Stage 0 is an empty map.

## Build and test

```bash
cargo run
cargo test --workspace
cargo run -- --picture map.png    # opens the game, saves a picture and quits
```

`rust-toolchain.toml` chooses the Apple Silicon toolchain. On Windows, set `RUSTUP_TOOLCHAIN=stable` first.

GitHub checks macOS on every push. The Windows check is slow and only runs when you start it:

```bash
gh workflow run check.yml
```

## Layout

| Folder | What it holds |
|---|---|
| `crates/track` | Where track runs: pieces, junctions, free paths, warnings, supports. Started as a copy of EKCAD's |
| `crates/world` | The map, and the scale between track (mm, z up) and world (m, y up) |
| `crates/game` | The Bevy app |

`track` and `world` know nothing about graphics. `sim` and `steam` from the plan are added when there is something to put in them.
