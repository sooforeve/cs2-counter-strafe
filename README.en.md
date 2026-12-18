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

With the bundled cfg installed, the program receives game state that CS2 sends voluntarily to the local loopback address. It does not read memory or inject through GSI. **Auto detect & switch** (`gsi_auto_group`, enabled by default) at the top of the tray's **Held-speed group** menu is the only GSI switch:

- Only when a snapshot explicitly reports the local player as `playing` with `health > 0` does automatic mode map the currently held weapon to its **ordinary** group. On local death, spectating, or a non-first-person state such as a menu, automatic selection stops and the saved manual fallback is restored.
- While automatic mode is on, the tray tooltip shows **Auto** (Chinese UI: **自动**) in the u/s position instead of the automatically detected numeric speed. The mode label remains even when paused or offline.
- In manual mode GSI still tracks the real local held weapon but does not change the active group. Turning Auto back on selects a group immediately if an alive local weapon is already known; otherwise it waits for the next alive snapshot. Runtime groups chosen automatically are not saved to the INI; `active_speed` always stores the manual fallback.
- GSI reports weapon names, not scope state or whether the R8 is charging. Automatic mapping therefore uses only ordinary groups: AWP 200, G3SG1/SCAR-20 215, AUG 220, SG 553 210 and R8 220. For scoped groups or an R8 charge, choose the matching numeric group manually. SSG 08 is 230 both scoped and unscoped and needs no distinction.

The GSI receiver and local death/spectator pause protection are always enabled, independently of the Auto switch. Death or spectating immediately closes the input gate, releases macro-owned injected keys not physically held by the user, and clears estimated velocity and partial release history. A manual pause takes precedence: respawn clears only the GSI pause layer and never changes the main enable switch or saved config. Going more than 3500 ms without a valid snapshot is treated as offline. Without the cfg, after a timeout, with no current weapon or with an unknown weapon, the manual fallback applies. A direction key held physically throughout death must be pressed again after respawn; pre-death momentum is not inherited.

Legacy `gsi_enabled` and `gsi_pause_on_death` keys are ignored and no longer written; `gsi_auto_group = false` is a valid manual mode. See [CHANGELOG.md](CHANGELOG.md) for detailed behavior and validation limits (Chinese).

## Configuration and Build

The config lives next to the executable as `cs2-counter-strafe.ini`; if that directory is read-only it falls back to `%APPDATA%\cs2-counter-strafe\config.ini`. All options with bilingual comments are shown in [config.example.ini](config.example.ini). The tray also provides fire-only triggering, notification hints, interface language, config reload, logs, About and reset. Reset restores AK-47 Balanced, English, notifications on and Auto detect on.

Windows 10/11 x64 and the Rust MSVC toolchain are required. Normal privileges are sufficient; if CS2 runs as administrator, run this program at the same level. CLI: `cs2-counter-strafe.exe [any] [console] [--no-tray]`.

```powershell
cargo fmt --all -- --check
cargo clippy --all-targets --release -- -D warnings
cargo test --release
cargo build --release
```

Further reading: [changelog](CHANGELOG.md) · [speed research notes](docs/movement-speed-research.md) · [performance records](docs/benchmarks/v0.6.1/report.md).

MIT licensed, see [LICENSE](LICENSE). Not affiliated with Valve, Counter-Strike, or Perfect World.
