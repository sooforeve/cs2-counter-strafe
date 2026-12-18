# CS2 Counter-Strafe

English · [简体中文](README.md)

Let go of the last movement key. This little tool handles the rest.

A native Windows counter-strafe sidekick for CS2, built with Rust + Win32: no third-party crates, static CRT, and only user-mode keyboard simulation. It does not read game memory or inject DLLs.

> [!WARNING]
> This is input automation, not a Valve-approved way to play. Official servers may detect it and kick you; third-party competitive platforms may treat it as cheating. Try it offline or in a workshop map first, and use it at your own risk. Its only network activity is the local GSI listener on `127.0.0.1:36521`.

## What it does

- **Release a key, get the opposite input:** let go of the last held W/A/S/D and it presses the full opposite set for a moment, so `W+D` becomes `S+A`. Letting go of just one key while still turning (`W+D → W`) does not fire it.
- **15 held-speed groups, three presets each:** weapons, items, scoped and charged states with the same speed share a group. Pick Steady, Balanced, or Agile. No millisecond math and no PgUp/PgDn fiddling.
- **GSI picks the group for you:** with the bundled cfg installed, it follows your ordinary held weapon and switches groups automatically. Scoped/charged states that GSI cannot see are yours to pick by hand.
- **It knows when to stop:** local death or spectating pauses counter-strafing and releases macro-injected keys. Respawn resumes, but never cancels a manual pause set with RShift.

Fresh configs start on the AK-47 group (215 u/s) with the Balanced preset, a 123 ms full-speed baseline. Actual hold time also scales with estimated speed, so it is not one fixed number for every situation.

## Quick start

1. Grab the latest zip from [GitHub Releases](https://github.com/sooforeve/cs2-counter-strafe/releases) or [Gitee Releases](https://gitee.com/soforeve/cs2-counter-strafe/releases) and extract it. If an older copy is running, exit it from its tray icon first.
2. Start `cs2-counter-strafe.exe`, then start CS2. It only acts while `cs2.exe` is in the foreground. Press `RShift` (or double-click the tray icon) to pause or resume.
3. Want automatic group selection? Copy `gsi\gamestate_integration_cs2_counter_strafe.cfg` into CS2's `game\csgo\cfg\` and restart the game. It only listens for game state there; the game does not press keys for it.
4. Right-click the tray → **Held-speed group**. **Auto detect & switch** at the top is on by default. In automatic mode the tray tooltip simply reads **Auto** where it used to show a speed (Chinese UI: **自动**).
5. Prefer one fixed speed? Click any numeric group. Auto detect turns off and that group takes over immediately; weapon switches and respawns will not take it back. Click **Auto detect & switch** again to resume: it switches right away if it already knows your alive held weapon, otherwise it waits for the next game snapshot.
6. Too snappy or too floaty? Open **Force presets** in the tray and pick Steady, Balanced, or Agile for the current group.

The GSI receiver and death/spectator pause are always on; there is no separate GSI switch. Without the cfg, after a snapshot timeout, or for an unknown weapon, it quietly uses your saved manual group. While automatic mode is still on, the tray still says **Auto**.

Common speeds: AK-47/Galil/XM1014 types are **215**, M4A4/M4A1-S are **225**, AWP is **200** unscoped and **100** scoped, knife/C4/Healthshot are **250**. Full list: [weapon_speeds.csv](docs/weapon_speeds.csv).

## Config, if you are curious

The config sits next to the exe as `cs2-counter-strafe.ini`; if that folder is read-only it falls back to `%APPDATA%\cs2-counter-strafe\config.ini`. See [config.example.ini](config.example.ini) for every knob. Comments are always bilingual, and changing the UI language does not remove either one.

The two you will actually touch: `gsi_auto_group` is the Auto detect switch (default `true`), and `active_speed` is your manually chosen group. Temporarily auto-selected groups are not written to the file. Old `gsi_enabled` and `gsi_pause_on_death` keys have retired and are ignored if left in an old config.

The tray also handles fire-only triggering, notification hints, English / 中文, config reload, and logs. **Reset config to defaults** brings back AK-47 Balanced, English, notifications on, and Auto detect on.

## How it works, minus the math

- **It just watches physical key-ups.** The low-level keyboard hook never blocks your original key; it also ignores the tool's own injected input, so there is no feedback loop. When the last direction key goes up, it briefly presses the opposite direction.
- **Estimate first, then choose the hold time.** A classic ground acceleration/friction model accounts for standing, walking, crouching, and any opposite input still held. The three presets are full-speed starting points for each group; real hold time scales with current estimated speed so it does not shove you backward at low speed.
- **GSI is read-only.** It only receives the public state CS2 voluntarily POSTs to loopback. The model is a theoretical starting point, not Valve's server source or per-weapon live tuning.

## Build it yourself

Windows 10/11 x64 and the Rust MSVC toolchain are all you need. Normal privileges work; if CS2 runs as administrator, run this at the same level.

```powershell
cargo fmt --all -- --check
cargo clippy --all-targets --release -- -D warnings
cargo test --release
cargo build --release
```

CLI: `cs2-counter-strafe.exe [any] [console] [--no-tray]`. `any` drops the foreground-process restriction, which is handy for testing in Notepad.

More reading: [changelog](CHANGELOG.md) · [speed groups and research notes](docs/movement-speed-research.md) · [performance logs](docs/benchmarks/v0.6.1/report.md).

MIT licensed, see [LICENSE](LICENSE). Not affiliated with Valve, Counter-Strike, or Perfect World.
