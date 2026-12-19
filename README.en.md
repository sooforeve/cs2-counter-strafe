# CS2 Counter-Strafe

English · [简体中文](README.md)

CS2 Counter-Strafe is a counter-strafe utility for CS2 on Windows 10/11 x64, implemented natively in Rust and Win32. When the last physical movement key is released, it simulates a short reverse input based on the movement direction, the active held-speed group and estimated velocity. It does not read game memory or inject DLLs.

> [!WARNING]
> This is input automation. Valve's official servers may detect it and kick you from a match, and third-party competitive platforms may treat it as cheating. Assess the risk yourself and test offline first. The program only listens on the loopback GSI address `127.0.0.1:36521` and makes no external connections.

## Quick Start

1. Download and extract the latest package from [GitHub Releases](https://github.com/sooforeve/cs2-counter-strafe/releases) or [Gitee Releases](https://gitee.com/soforeve/cs2-counter-strafe/releases). If an older version is running, exit it from the tray first.
2. Start `cs2-counter-strafe.exe`, then start CS2. The program acts only while `cs2.exe` is in the foreground. Press `RShift` or double-click the tray icon to pause or resume injection.
3. For automatic group selection, copy the bundled `gsi\gamestate_integration_cs2_counter_strafe.cfg` into CS2's `game\csgo\cfg\` and restart the game. Manual groups remain available without this step.

## Held-Speed Groups

Weapons, items and movement states have different ground speeds. The program divides them into **15 held-speed groups**, ordered from highest to lowest full speed. Objects with the same speed share one group and one set of timing presets. States that change movement speed, such as scoping or charging the R8, are separate groups.

| Held speed (u/s) | Weapons, items or states in the group | Balanced baseline (ms) |
|---:|---|---:|
| 250 | All knives / C4 / Healthshot | 125 |
| 245 | Six grenade types | 125 |
| 240 | Most pistols / MAC-10 / MP9 / PP-Bizon | 124 |
| 235 | MP5-SD | 124 |
| 230 | Desert Eagle / P90 / UMP-45 / SSG 08 / Zeus x27 | 124 |
| 225 | M4A4 / M4A1-S / MAG-7 | 124 |
| 220 | AUG / FAMAS / MP7 / Nova / R8 normal | 123 |
| 215 | AK-47 / Galil AR / XM1014 / G3SG1, SCAR-20 unscoped | 123 |
| 210 | SG 553 unscoped / Sawed-Off | 123 |
| 200 | AWP unscoped | 122 |
| 195 | M249 | 122 |
| 180 | R8 charge (hold primary attack) | 120 |
| 150 | Negev / AUG, SG 553 scoped | 117 |
| 120 | G3SG1, SCAR-20 scoped | 111 |
| 100 | AWP scoped | 105 |

Fresh and reset configurations select the **215 u/s group (AK-47) with the Balanced preset and a 123 ms baseline**. Per-weapon data and sources are in [weapon_speeds.csv](docs/weapon_speeds.csv) and the [speed research notes](docs/movement-speed-research.md).

In the tray, right-click → **Held-speed group** and select any numeric group to save it and use it immediately. **Switching weapons, respawning or going offline does not change a manual selection.** Choosing any numeric group also turns GSI Auto detect off.

## How Tap Duration Is Calculated

**1. Estimate velocity.** A classic ground acceleration/friction model integrates from rest in 1/128-second steps, using physical key timings, the active held-speed group and any reverse injection still being held. For a group with full speed `V`, the effective speed cap is `V` standing, `0.52V` while walking with Left Shift, `0.34V` while crouching with Ctrl, and `0.34V` when crouch and walk are combined.

**2. Derive each group's full-speed baseline.** At standing full speed `V` in u/s, using acceleration 5.5, friction 5.2 and stop speed 80 u/s, the continuous-time model for braking from `V` to rest under reverse acceleration is:

```text
k = 5.5 × V / 5.2
T(V) = ln((V + k) / (80 + k)) / 5.2 + 80 / (416 + 5.5 × V)
```

Each preset adds a calibration margin to `T(V)` and rounds to milliseconds:

```text
Steady   = round(1000 × T(V) + 23)
Balanced = round(1000 × T(V) + 3)
Agile    = round(1000 × T(V) − 17)
```

For example, the 215 group gives **143 / 123 / 103 ms**. The table above lists the Balanced baseline. A preset stores a baseline for that group at **standing full speed**; it is not a fixed hold duration for every trigger.

**3. Scale by estimated velocity at runtime.** The same discrete movement model simulates reverse braking: `B(v, cap)` is the time needed to bring velocity `v` close to zero under reverse input with the current stance cap. The actual hold duration is:

```text
actual tap = selected group baseline × B(estimated velocity, current stance cap) ÷ B(group full speed V, V)
```

The result is clamped to `[10 ms, 1.5 × baseline]`. At a fixed stance, lower estimated speed usually means less time to stop, so the reverse tap becomes shorter and is less likely to push the player backward. Walking or crouching also weakens reverse acceleration, so shorter is not guaranteed; the discrete simulation decides.

This is a theoretical starting point, not Valve's server source, and the presets have not been tuned against every group in live play.

## GSI Auto Selection and Pause

With the bundled cfg installed, the program only reads state that CS2 sends to the local loopback address. It does not read memory or inject through GSI. **Auto detect & switch** (`gsi_auto_group`, on by default) at the top of **Held-speed group** controls automatic selection: while the local player is explicitly alive, it selects the ordinary group for the held weapon. Turning it off uses the manual group; death, spectating and non-first-person views also fall back to it.

GSI reports weapon names only, not scope state or whether R8 is charging, so those states need a manual group. Runtime groups chosen automatically are never saved.

The GSI receiver and death/spectator pause are always enabled, regardless of Auto. Pausing the local player immediately releases injected keys and clears estimated velocity; respawning never overrides a manual pause. The manual fallback applies without the cfg, after 3500 ms without a valid snapshot, with no current weapon or with an unknown weapon. See [CHANGELOG.md](CHANGELOG.md) for details (Chinese).

## Semi-auto hold-click

Enable **Hold-click semi-auto weapons (hold left mouse button)** in the tray (`autofire_enabled`, OFF by default). While the local player is alive and GSI identifies one of these weapons, holding physical left emits clicks at the nominal fire cycle:

- Pistols: Glock-18 (150 ms), P2000 / USP-S (170 ms), Dual Berettas (120 ms), P250 / Five-SeveN (150 ms), Tec-9 (120 ms), Desert Eagle (225 ms).
- Pump shotguns: Nova (880 ms), Sawed-Off / MAG-7 (850 ms).

Intervals are nominal press-to-press cycles with no extra margin; each injected press lasts 15 ms. R8, CZ75-Auto, XM1014, Zeus, automatic weapons and unknown or offline weapons keep native input. The bundled GSI cfg is required, but Auto detect & switch may be off.

Output requires the master switch, real CS2 foreground focus, a hidden system cursor and a fresh GSI snapshot; clicks pass through in cursor-visible screens such as buy menus. Releasing left, pausing, dying/spectating, switching to a non-whitelisted weapon or losing focus stops output immediately, and a revoked hold never resumes by itself. Every pulse is a separate press/release, so effects bound to `mouse1` (such as `+sens_fire`) fire once per pulse. This feature does not rewrite game cfg files, and its per-weapon timing has not yet been tuned against live CS2 measurements.

## Configuration and Build

The config lives next to the executable as `cs2-counter-strafe.ini`; if that directory is read-only it falls back to `%APPDATA%\cs2-counter-strafe\config.ini`. All options with bilingual comments are shown in [config.example.ini](config.example.ini). The tray also provides fire-only triggering, semi-auto hold-click, notification hints, interface language, config reload, logs, About and reset. Reset restores AK-47 Balanced, English, notifications on, Auto detect on and hold-click off.

Windows 10/11 x64 and the Rust MSVC toolchain are required. Normal privileges are sufficient; if CS2 runs as administrator, run this program at the same level. CLI: `cs2-counter-strafe.exe [any] [console] [--no-tray]`.

```powershell
cargo fmt --all -- --check
cargo clippy --all-targets --release -- -D warnings
cargo test --release
cargo build --release
```

Further reading: [changelog](CHANGELOG.md) · [speed research notes](docs/movement-speed-research.md) · [performance records](docs/benchmarks/v0.6.1/report.md).

MIT licensed, see [LICENSE](LICENSE). Not affiliated with Valve, Counter-Strike, or Perfect World.
