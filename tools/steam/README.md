# Setting the game up in Steamworks

What has to be entered at <https://partner.steamgames.com>, once there is an account and an app number. Checked against [Steam's documentation](https://partner.steamgames.com/doc/home) in December 2026, but nothing here has been tried with a real app number yet. Every change there counts only after "Publish".

## Achievements

Stats & Achievements, then Achievements. The names must be exactly these. Each one also needs two pictures of 256 × 256, one in colour and one in grey.

| Name | Title | Description |
|---|---|---|
| `RIDE` | All aboard | Ride in a train |
| `LOOP` | Upside down | Ride a roller coaster through a loop, and back to the station |
| `FAST` | Hold on to your hat | Ride a roller coaster at 100 km/h |
| `NIGHT` | Night train | Ride in a train at night |
| `DRIVE` | Sunday drive | Ride in a car |
| `ARCHITECT` | Architect | Change a building |
| `TOWN` | A small town | Have 25 buildings in a city |
| `CITY` | A real city | Have 250 buildings in a city |
| `LONG` | The long way around | Have 5 km of rails in a city |
| `TRAINS` | Rush hour | Have 5 trains running at the same time |
| `SHARE` | Come and see | Share something in the Workshop |

## Cloud

Steam copies the files itself (Auto-Cloud), so the game has no code for it. Steam Cloud, then a quota of 200 MB and 1000 files for each player (the Workshop needs a quota too, for its pictures), and these paths:

| Root | Subdirectory | Pattern | OS |
|---|---|---|---|
| `WinAppDataRoaming` | `TrackGame/cities` | `*.json` | [Cross-Platform] |
| `WinAppDataRoaming` | `TrackGame/blueprints` | `*.json` | [Cross-Platform] |

Then one root override, so that the same cities are on a Mac: original root `WinAppDataRoaming`, OS macOS, new root `MacAppSupport`, nothing to add or replace. `settings.json` stays out: the picture and the size of the panels belong to one computer.

## Workshop

- Steam Workshop Configuration, Additional Configuration Options: "Enable ISteamUGC for file transfer".
- Tags: `City` and `Blueprint`.
- Workshop, General, Visibility State: begins with "Developers Only". "Everyone" only when the game is out.

## Controller

In the Steam Input settings, choose the template for a usual gamepad. The game reads controllers itself and has no actions of Steam Input. The documentation does not name the exact choice, so look for it there. The text field for names needs a keyboard: without a name, the game makes one up.

## Demo

The demo is an app of its own, with its own number, made from the main app's page ("Add Demo"). `tools/pack.sh demo` builds it. It has room for 120 pieces of track and 40 buildings and trees, only the small map, and no Workshop. Its cities and achievements are in the same folder, so the full game on the same computer finds them, and only the full game tells Steam about achievements. To carry cities to another computer too, there is "Share cloud storage with the full app", which works once the full game is released.

## Uploading

1. Put the two numbers into `app.vdf` and `depot-mac.vdf` / `depot-windows.vdf`.
2. Build with `tools/pack.sh` on a Mac, with `SIGN` and `NOTARY`: Steam wants every new Mac game to be notarized by Apple. In Steamworks, tick "64 Bit Binaries Included" and "App Bundles Are Notarized". For Intel Macs, run `rustup target add x86_64-apple-darwin` first. The Windows folder comes from the workflow "Package" on GitHub.
3. `steamcmd +login NAME +run_app_build "$PWD/tools/steam/app.vdf" +quit`

It goes to nobody until the build is set live in Steamworks.

To try the game with Steam before it is uploaded, put the app number into a file `steam_appid.txt` beside the program, and start it while Steam runs.
