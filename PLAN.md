# TrackGame plan

Decisions made 2026-12-25 (section 9). Stages 0 to 6 are built and run on macOS. Stage 7 is built, and waits for a Steam account to be tried. Windows is set aside for now: its check is started by hand, and the game has not run there yet. "TrackGame" is a working title.

## 1. The game

A 3D sandbox on a bounded map. You shape the land, lay track and road, put up buildings from pieces, and then ride through what you made in a train, car or coaster.

| From | What we take |
|---|---|
| Roller Coaster Tycoon | Building track piece by piece, looking down on the map, riding your own ride |
| LEGO LOCO | A toy-like town, simple pieces that click together, trains that just run |
| Garry's Mod | Freedom: no goals, move and copy anything, share creations |

**Not in version 1:** money, missions, guests with needs, multiplayer, free physics (ropes, welds, explosions), walking on foot. Each would be a large system of its own.

## 2. What the player can do

| ID | Requirement | Stage |
|---|---|---|
| CAM-1 | Sky view: pan, turn, zoom from street level to the whole map | 1 |
| CAM-2 | Seat view: click a vehicle and ride in it, look around, change seat or vehicle | 1 |
| TRK-1 | Lay rail track piece by piece, or drag a free path | 1 |
| TRK-2 | Pop-up track editor: a floating window with pieces, junctions, slope, lean, gauge and lanes | 2 |
| TRK-3 | Junctions where every point can be set alone, by hand or automatic, and help to close a circuit | 2 |
| TRN-1 | Train factories: build a train from engines and wagons, and it starts from there | After 7 |
| TRN-2 | Trains stop at stations, and stay in storages until they are sent out | After 7 |
| TRN-3 | Many trains on one track. They find the way to a factory or a storage, and leave the map only in a factory | After 7 |
| CITY-1 | Three model cities like toy train sets | After 7 |
| TOOL-1 | Toolbox as a tree of sections that begins closed, with pictures and a search in one section or in all. Drag a piece into the world and drop it | 2 |
| TOOL-2 | Select by click, one after the other, box or whole connected track. Move together, bridge the gap between two exactly, a menu on the right button, turn, recolor, delete | 2 |
| TOOL-3 | Copy, cut, paste and duplicate any selection, with a preview before placing. Place it many times in a row | 2 |
| TOOL-4 | Undo and redo for everything | 2 |
| TOOL-5 | Save a selection as a blueprint in your own toolbox | 2 |
| TER-1 | Raise, lower, smooth, flatten and paint land. Water level | 3 |
| TER-2 | Track and road shape the land under them: embankments, cuttings, tunnels, bridges | 3 |
| ROAD-1 | Roads with lanes, kerbs, crossings and junctions, built with the same editor | 4 |
| ROAD-2 | Cars that drive around by themselves and stop for each other and for trains | 4 |
| BLD-1 | Ready-made buildings to drop in | 5 |
| BLD-2 | Building editor: walls, windows, doors, roofs and blocks on a grid. Open any building and change it | 5 |
| RIDE-1 | Coasters with real speed: chain lift, brakes, launch, loops | 6 |
| SHARE-1 | Share cities and blueprints through Steam Workshop | 7 |

## 3. Using EKCAD's track system

I read EKCAD's track code, and compiled `track.rs` and `ways.rs` on their own outside EKCAD. That worked, with 13 small size functions copied from `rails.rs` and three stand-ins for things only EKCAD needs. EKCAD itself was not changed.

### What carries over

| EKCAD has | Use in the game |
|---|---|
| `Track`, `Piece`, `Kind`: straight, curve, ride, helix, junction, turntable, crossing, bridge, station, loop, corkscrew, free path | The pieces in the track editor |
| `Track::solve()` and `Route::spot(s)`: position, direction and "up" anywhere along the track | Moving vehicles and the seat camera |
| `Route.ends` and `Solved.joints`: what connects to what | The network that trains and cars find their way through |
| `close_with`, `nearest_gap` | The "close the gap" button |
| `advice` | Warnings for tight curves and low bridges |
| `posts` | Pillars under raised track |
| Track systems: coaster (3 kinds), train, road, model train, marble | The starting presets |

### What must be new

| Part | Why |
|---|---|
| Track meshes | `rails.rs` makes watertight solids to print, with pegs and clearances. The game needs light meshes with textures and several levels of detail |
| Road surface | EKCAD's road is a toy slab with walls. The city needs kerbs, pavements and lane markings |
| Pillars and terrain | `posts` takes no terrain, so it knows only flat ground |
| Vehicles moving | EKCAD deliberately has no moving vehicle on track |
| The editor window | EKCAD's is React in a web view. We keep its layout and commands, and rebuild it in the game |

### The game has its own copy

EKCAD is the reference, not a dependency. The track code is copied once into the game and changed there as the game needs. EKCAD stays as it is, and neither project can break the other.

- The copy leaves out what only printing needs: connectors, bed size, split parts and print slots.
- A fix in one project does not reach the other by itself. The copy notes the EKCAD commit it came from, so later changes can be compared.
- EKCAD's track tests are copied too, where they apply.

### Speed, measured on this Mac

One connected chain of straights and curves, release build, one run each:

| Pieces | `solve` | `advice` |
|---|---|---|
| 250 | 4 ms | 4 ms |
| 1000 | 16 ms | 16 ms |
| 3000 | 79 ms | not measured |

A frame at 60 fps is 16.7 ms. So each separate network is its own `Track`, only the changed one is solved again, and this happens off the main thread. EKCAD's 250-part limit applies only to printing. If single networks above about 1000 pieces are common, we make `solve` update only what changed.

### Scale

EKCAD works in millimetres with Z up. Bevy uses metres with Y up. The game treats EKCAD sizes as a **1:87 model**, so 1 mm is 0.087 m. This fits well: 16.5 mm model track becomes 1.44 m (real standard gauge), and a 50 mm road lane becomes 4.35 m. The existing presets and limits then work as they are. The conversion lives in one place.

## 4. Technology

| Part | Choice | Reason |
|---|---|---|
| Engine | Bevy 0.20 | Written in Rust and used from Rust, runs on Windows, macOS and Linux, MIT/Apache license |
| Editor interface | `bevy_egui` 0.43 with our own theme | Already supports Bevy 0.20, and has floating windows and drag and drop |
| Steam | `steamworks` 0.13 behind our own small wrapper | `bevy-steamworks` still targets Bevy 0.19 |
| Move and turn handles | Our own | `transform-gizmo-bevy` also still targets 0.19, and we need snapping to track ends anyway |
| Vehicle movement | Our own, along the track | Vehicles follow a line. A physics engine adds cost and derailments. `avian3d` 0.8 supports 0.20 if we want loose objects later |
| Sound | Bevy's own, with sounds made by our code | Loops whose loudness and speed change are all we need, so `bevy_kira_audio` was left out. No files, so no licenses to track. The music is written by code too, a new piece every time |

**Bevy or Godot with Rust?** Godot has a finished visual editor and a stronger interface toolkit. But our main work is a custom in-game editor and generated meshes, where Godot's editor helps less, and all code would cross between two systems. I recommend Bevy. Its cost is a breaking release every few months, so we pin the version and upgrade only between stages.

## 5. Structure

```
TrackGame/
  crates/
    track/      track model, started from a copy of EKCAD's (no graphics)
    world/      map, terrain, buildings, networks, commands, saving (no graphics)
    sim/        trains, cars, signals, coaster speed (no graphics), from stage 1
    game/       Bevy app: drawing, cameras, toolbox, editors, sound
    steam/      Steam wrapper, can be switched off, from stage 7
  assets/
```

The first three crates have no graphics, so they can be tested without opening a window.

Four rules that are expensive to add later:

1. **Every change is a command.** Tools never edit the world directly. This gives undo, autosave and tests from one mechanism.
2. **Copy, paste, blueprints and Workshop items are one format:** a piece of world with its own origin. On paste, everything gets new ids, links inside the selection stay, and links to outside become open ends that can snap.
3. **Saves have a version number** and old versions are upgraded on load.
4. **Meshes are never saved.** They are made again from the pieces.

### Main systems

- **Map:** square and bounded, 1 km by default and 2 km at most. The edge looks like the edge of a model table.
- **Terrain:** a height grid with 1 m cells, in chunks of 64 × 64, so a brush rebuilds only the chunks it touches. Track and road add a separate layer on top of your sculpting, so removing a track brings the old land back. A tunnel is a hole in the terrain plus a tunnel mesh. No caves or overhangs.
- **Trains:** follow the solved route, each bogie separately. Trains keep a distance, and one at a time may be on a junction.
- **Cars:** follow lanes, keep their distance and give way at junctions. Simple on purpose.
- **Coasters:** speed comes from height, friction, lifts and brakes, calculated along the track.
- **Buildings:** a group of pieces on a grid. When you close the editor, the pieces are merged into one mesh so a large city stays fast.

## 6. Stages

Each stage ends with something playable.

| Stage | Contents | Done when |
|---|---|---|
| 0. Foundation | Project, track code copied and trimmed, tests and builds for Windows and macOS | The copied track tests pass, and an empty map opens on both systems |
| 1. **First ride** | Flat map, sky view, straight, curve and slope, one train, seat view | You lay a closed circuit and ride around it |
| 2. **Building tools** | Toolbox, pop-up track editor, junctions, selection, copy and paste, undo, saving, blueprints | You copy a station with its tracks, place it three times, connect them, save and load |
| 3. Terrain | Brushes, paint, water, embankments, tunnels, bridges | A railway crosses a hill and a river without gaps, and undo restores the land |
| 4. Roads | Road pieces, junctions, level crossings, cars | 100 cars drive for 30 minutes without a permanent jam |
| 5. Buildings | Ready-made set, building editor, trees and street furniture | You change a ready-made house, save it and place a street of them |
| 6. Life and rides | Coasters, day and night, lights, sound, art pass, tutorial | A new player builds and rides a loop without help |
| 7. Steam | Workshop, Cloud, achievements, controller, settings, demo | A build from Steam installs and runs on a clean Windows PC and a Mac |

Decide after stage 1 whether laying track and riding it is fun. It is the heart of the game and the cheapest point to change direction.

**Speed goal, tested from stage 2 on:** 60 fps at 1080p on a mid-range gaming PC with 2,000 track pieces, 1,000 buildings, 200 cars and 20 trains. One test city, made the same way every time by `crates/world/examples/speed.rs`, is measured at every stage with `tests/speed.txt`. Stages 2 and 3: 60 fps with 2,016 track pieces, from stage 3 on with hills, rivers and while shaping the land, on the Mac used for development; not yet measured on a gaming PC. Stage 4: 200 cars take about 1 ms of each frame (10.2 ms with them, 9.3 ms without, 2,256 pieces), measured on the Mac while another program used most of it. Stage 5: with 1,000 buildings and 1,000 trees added, frames usually take 5 to 6 ms on the same busy Mac, in the town and with everything in view. In a test without graphics, 100 cars drive for 30 minutes in a town without one that gets stuck. Stage 6, on the same Mac when it was less busy: 5 ms in the town and with everything in view, 6 ms at night with lamps, windows and headlights, 10 ms while shaping the land. Not measured yet: 20 trains at once, and a gaming PC.

**How stage 6 was checked:** `tests/play/first.txt` does only what the window with the first steps says, and ends with a ride through a loop. No real beginner has tried it yet, and nobody has judged the sounds by ear.

**Stage 7:** settings, controller, achievements, sharing, deleting and the demo are played by `tests/play/settings.txt`, `pad.txt` and `share.txt`, with a folder in place of Steam and controller buttons that the script presses. The packed Mac app plays them too. The demo has room for 120 pieces of track and 40 buildings and trees, on the small map. Cloud needs no code, only settings on Steam's site.

**Store-free version, decided 2026-12-26:** publishing on Steam waits. First the game goes to a few people as a plain download, made by `tools/pack.sh plain`, for example through itch.io. Cities and blueprints are passed on as files (`tests/play/files.txt`). Epic can come later as a second store: it would need its own achievements, and the files already replace the Workshop there.

What is left for Steam needs you:

| What | Why |
|---|---|
| Steam partner account and the fee | Gives the app numbers. Until then nothing has spoken to the real Steam |
| Enter what `tools/steam/README.md` lists | Achievements, Cloud, Workshop, demo |
| Apple Developer certificate and notarization | Steam asks for it, and other Macs refuse the app without it |
| A Windows PC | The game has never run on Windows |
| A real controller, and a Steam Deck | Only tried with pretended buttons |

## 7. Publishing on Steam

| Item | Fact or plan |
|---|---|
| Fee | $100 per game, returned after $1,000 adjusted gross revenue |
| Waiting | 21 days between paying the fee and release, per Valve's onboarding page |
| Store page | Must be public as "coming soon" for at least two weeks. Better to open it after stage 3 or 4, to collect wishlists |
| Review | An older Valve page says 1 to 5 days. Identity, bank and tax checks come before that |
| macOS | Must be 64-bit and notarized, which needs a paid Apple Developer account. EKCAD is not notarized today, so this is new work |
| Windows | The main market. You develop on a Mac, so a real Windows PC is needed for testing from stage 1 |
| Linux and Steam Deck | Start with the Windows build through Proton. Test it in stage 7 |
| Release type | Early Access after stage 6 suits a sandbox game |

**Names:** LEGO, LEGO LOCO and Roller Coaster Tycoon are other companies' brands. They can inspire the game, but keep them out of its name, store text and tags, and do not copy studs or minifigures.

**Models and textures:** keep a list with the source and license of each one. Steam asks you to declare AI-generated content that players see.

## 8. Risks

| Risk | What to do |
|---|---|
| Too much for one game | Stages 1 to 3 are already a small complete game: a railway sandbox. Everything after that can be cut or postponed |
| Terrain and track do not meet cleanly | Prototype one tunnel and one embankment at the start of stage 3, before the brushes are polished |
| Large cities are slow | Test city from stage 2, merged buildings, simpler meshes far away |
| Art takes longer than code | One simple toy style with flat colors and few textures. Track and roads are generated |
| Traffic jams | Simple rules, and remove a car that is stuck for long |

## 9. Decisions

| # | Question | Decision |
|---|---|---|
| Q1 | Real-looking city or toy world? | Toy world |
| Q2 | How much of Garry's Mod? | Free building only, no physics |
| Q3 | Is the player ever on foot? | No, sky view and seats only |
| Q4 | Multiplayer? | No |
| Q5 | How is EKCAD's track code used? | As a reference. Each project has its own copy, with no shared library |
| Q6 | Export for 3D printing? | Not a goal. If export is added, it is 3MF |

### If export is added

It is in no stage. EKCAD's 3MF writer can be copied: it needs only triangle meshes and colors, not the CAD kernel. The harder part is the models. Game models are made to look at, and a printer needs closed solids with walls thick enough to print. So export would cover a selection, not the city: at 1:87 a 1 km map is 11.5 m wide.

To keep this possible at no extra cost, sizes stay in EKCAD's millimetres and pieces keep their exact inputs.

## 10. Sources

- EKCAD: `crates/ekcad-core/src/track.rs`, `ways.rs`, `rails.rs`, `ui/src/Track.tsx`, `REQUIREMENTS.md`
- Crate versions and the Bevy versions they support: crates.io, checked 2026-12-25
- Bevy 0.20: <https://bevy.org/news/bevy-0-20/>
- Steam fee: <https://partner.steamgames.com/doc/gettingstarted/appfee>
- Steam waiting periods: <https://partner.steamgames.com/doc/gettingstarted/onboarding>
- Steam review times (older page): <https://partner.steamgames.com/steamdirect>
- Steam on macOS: <https://partner.steamgames.com/doc/store/application/platforms>
