# CS2 Counter-Strafe

English · [简体中文](README.md)

A counter-strafe tool for CS2 on Windows 10/11 x64, written in Rust with Win32. No third-party crates, static CRT, purely user-mode input simulation.

> [!WARNING]
> This is input automation, not a Valve-approved way to play. Official Valve servers can detect it and may kick you from a match, and third-party competitive platforms may classify macros as cheating. Use it for offline practice or at your own risk. It does not read game memory, inject DLLs, or use the network.

## Features

- **Direction correction on release:** releasing the last held W/A/S/D key injects the full opposite set, such as `W → S` or `W+D → S+A`. There is no fixed click duration.
- **15 held-speed groups:** weapons and item/scope/charge states with the same speed share one group and one baseline.
- **Three presets per group:** Steady, Balanced, and Agile are derived from that group's speed using a ground-movement model. **There is no manual tuning, no PgUp/PgDn timing control, and no command-line tap override.**
- **Default: AK-47 group on Balanced:** 215 u/s with a 123 ms full-speed baseline. Every other group defaults to its own Balanced value too. These defaults apply to fresh or reset configurations only.
- Tray: English/Chinese switching (**English by default**), system notifications toggle, and reset to defaults. Generated config comments are always bilingual English + Chinese.

## Quick Start

1. Download and extract the latest release from [GitHub Releases](https://github.com/sooforeve/cs2-counter-strafe/releases) or [Gitee Releases](https://gitee.com/soforeve/cs2-counter-strafe/releases). If an older version is running, exit it from its tray icon first.
2. Start this tool, then start CS2. Input is injected only while `cs2.exe` is in the foreground.
3. Right-click the tray icon → **Held-speed group** and choose the group matching your current held state. The tool does not read game state, so **the group is selected manually**.
4. To change the feel, use **Force presets** for the current group and choose Steady, Balanced, or Agile.
5. `RShift` (or double-clicking the tray icon) pauses/resumes injection. Exit from the tray menu.

Common groups: AK-47/Galil/XM1014 and similar **215**; M4A4/M4A1-S **225**; AWP unscoped **200**, scoped **100**; R8 normal **220**, primary-attack charge **180**; knife/C4/Healthshot **250**. See [weapon speeds](docs/weapon_speeds.csv) and the [research notes](docs/movement-speed-research.md) for all groups and sources (currently in Chinese).

The tray also has: fire-only triggering, notification-hint toggle, English / 中文, reload config, **Reset config to defaults**, open logs, About, and Exit.

Reset restores everything: AK-47 215 u/s Balanced, all groups on Balanced, English, notifications on, macro enabled, RShift. Upgrading preserves groups and per-group baselines from your old config; reset explicitly if you want the new defaults.

## How It Works

### 1. Inject only when a direction key is released

A low-level keyboard hook observes physical keys only. Injected events carry an injected flag and are ignored by the tool itself, so they cannot recursively trigger it. The hook only observes; it never blocks the original keypress.

When the last physical direction key is released, the movement vector held just before release is inverted and pressed together: `W+D` produces `S+A`. An in-place diagonal-to-straight release such as `W+D → W` still moves and does not inject. If both keys are released within the merge window, they count as one stop. All opposite keys are held for the calculated duration and released together.

### 2. Estimate current speed with a ground model

The estimator uses the classic acceleration/friction model (`sv_accelerate=5.5`, `sv_friction=5.2`, `sv_stopspeed=80`). Starting from rest, it integrates velocity along the intended direction in 1/128-second steps, including Shift walk, Ctrl crouch, and any opposite-direction injection still being held.

For a held-speed group with full speed `V`, the effective speed cap (wishspeed) is:

| State | wishspeed |
|---|---|
| Standing | `V` |
| Shift walk | `0.52V` |
| Ctrl crouch | `0.34V` |
| Crouch + walk | lower value, `0.34V` |

For example, the AK group has `V=215`: standing 215, walking 111.8, crouching 73.1 u/s. The estimator's cap and forward/reverse acceleration all follow the selected group and movement modifiers.

### 3. Derive each group's preset timings from speed

At standing full speed `V`, the continuous-time model for braking from `V` to zero under reverse acceleration is:

```text
k = 5.5V / 5.2
T(V) = ln((V+k)/(80+k)) / 5.2 + 80/(416+5.5V)    seconds
```

The three presets add a calibration margin to that group's theoretical time, then round:

```text
Steady   = round(T(V)×1000 + 23) ms
Balanced = round(T(V)×1000 +  3) ms
Agile    = round(T(V)×1000 − 17) ms
```

So the 250 group gives **145/125/105 ms**, AK's 215 group **143/123/103 ms**, and the scoped AWP's 100 group **125/105/85 ms**. Full values for all 15 groups are in the [research notes](docs/movement-speed-research.md). These are theoretical starting points, not optimally tuned measurements from the game.

### 4. Runtime scaling follows estimated speed

A preset stores that group's **full-speed baseline**. On each trigger, a discrete simulation finds how long reverse input takes to brake from the current estimated velocity to zero with the current walk/crouch cap, then scales the baseline:

```text
actual tap = current group baseline × brake(estimated speed, current modifier cap)
                               ÷ brake(group full speed V, V)
```

The result is clamped to `[10 ms, baseline×1.5]`. At the same movement state, a lower estimated speed usually means less braking time, so the tap shortens to avoid pushing the player backward. Walking or crouching also weakens reverse acceleration, however, so shorter is not guaranteed; the discrete simulation decides. Around full standing speed the result is close to the baseline.

Each group therefore exposes only three selectable baselines, while the actual hold in milliseconds still depends continuously on the estimated speed. This is a model, not Valve's published CS2 server source, and the feel has not been tuned against every group in live matches.

## Configuration and CLI

The config lives beside the executable at `cs2-counter-strafe.ini`; if that location is read-only it falls back to `%APPDATA%\cs2-counter-strafe\config.ini`. See [config.example.ini](config.example.ini). Comments always contain both languages; switching the UI does not remove either one.

| Key | Default | Purpose |
|---|---|---|
| `active_speed` | `215` | Selected group; written back when changed in the tray |
| `tap_<speed>` | Balanced value | Full-speed baseline for that group; changed only through presets |
| `min_hold_ms` | `20` | Minimum physical hold of a direction key before a release can trigger |
| `fire_only` | `false` | Respond to releases only while left mouse is held |
| `log_to_file` | `false` | Also write a local log |
| `notifications` | `true` | Tray/system notification bubbles |
| `language` | `en` | `en` English / `zh` Simplified Chinese |
| `hotkey_toggle` | `RShift` | The only hotkey: enable/pause |

Removed tuning keys such as `tap_step_ms`, `hotkey_scope`, `hotkey_increase`, and `hotkey_decrease` are silently ignored. Legacy `mode` and `tap_ms` have compatibility migration. See [CHANGELOG.md](CHANGELOG.md) for details.

CLI: `cs2-counter-strafe.exe [any] [console] [--no-tray]`. `any` removes the foreground process restriction, which is useful for testing in Notepad. Numeric tap/hold overrides were removed.

## Build and Compatibility

Requires Windows 10/11 x64 and the Rust MSVC toolchain. Resource files and a CI workflow are included.

```powershell
cargo fmt --all -- --check
cargo clippy --all-targets --release -- -D warnings
cargo test --release
cargo build --release
```

Windows desktop sessions only. No 32-bit, Linux, macOS, mobile, or console support. Run at normal privilege; if CS2 runs as administrator, this tool needs the same elevation.

Performance and memory: [v0.5.1 memory benchmark](docs/benchmarks/v0.5.1/report.md) (report in Chinese).

MIT licensed, see [LICENSE](LICENSE). Not affiliated with Valve, Counter-Strike, or Perfect World.
