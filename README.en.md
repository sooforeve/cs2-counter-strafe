# CS2 Counter-Strafe

English · [简体中文](README.md)

A counter-strafe tool for CS2 on Windows 10/11 x64, written in Rust with Win32. No third-party crates, static CRT, purely user-mode input simulation.

> [!WARNING]
> This is input automation, not a Valve-approved way to play. Official Valve servers can detect it and may kick you from a match, and third-party competitive platforms may classify macros as cheating. Use it for offline practice or at your own risk. It does not read game memory or inject DLLs. Its only network activity is the loopback GSI receiver on `127.0.0.1:36521`; it makes no external connections.

## Features

- **Direction correction on release:** releasing the last held W/A/S/D key injects the full opposite set, such as `W → S` or `W+D → S+A`. There is no fixed click duration.
- **15 held-speed groups:** weapons and item/scope/charge states with the same speed share one group and one baseline.
- **Three presets per group:** Steady, Balanced, and Agile are derived from that group's speed using a ground-movement model. **There is no manual tuning, no PgUp/PgDn timing control, and no command-line tap override.**
- **Default: AK-47 group on Balanced:** 215 u/s with a 123 ms full-speed baseline. Every other group defaults to its own Balanced value too. These defaults apply to fresh or reset configurations only.
- **GSI Auto detect & switch and death pause:** with the bundled game cfg installed, enable **Auto detect & switch** at the top of the tray's Held-speed group submenu (ON by default) to follow the alive local player's ordinary held weapon; choosing any numeric group turns auto OFF and pins that manual group. The GSI receiver and local death/spectator pause are always ON: death pauses and releases macro-injected keys, and respawn resumes unless you manually paused. No game-memory reads.
- Tray: English/Chinese switching (**English by default**), system notifications toggle, and reset to defaults. Generated config comments are always bilingual English + Chinese.

## Quick Start

1. Download and extract the latest release from [GitHub Releases](https://github.com/sooforeve/cs2-counter-strafe/releases) or [Gitee Releases](https://gitee.com/soforeve/cs2-counter-strafe/releases). If an older version is running, exit it from its tray icon first.
2. Start this tool, then start CS2. Input is injected only while `cs2.exe` is in the foreground.
3. For GSI, copy `gsi\gamestate_integration_cs2_counter_strafe.cfg` to CS2's `game\csgo\cfg\` and restart CS2. The GSI receiver and death guard are always ON and have no separate menu row. Their only switch is **Auto detect & switch** at the top of right-click tray → **Held-speed group**, checked by default. Without the cfg, after a snapshot timeout, or for an unknown weapon the manual fallback stays active; while the switch is ON, the tray speed still reads **Auto**.
4. In automatic mode the tray tooltip reads **Auto** (Chinese: **自动**) in place of the leading numeric u/s speed; it does not show the currently detected number. Choosing any numeric group **turns Auto detect & switch OFF** and immediately pins that group (same-speed states share one group); it is saved as the manual fallback. In manual mode weapon switches, death/spectating, respawn and going offline never steal your chosen numeric group, while the death/spectator pause guard still works. To resume automatic selection, click Auto detect & switch again: it immediately uses the known alive held weapon if available, otherwise it waits for the next alive snapshot.
5. To change the feel, use **Force presets** for the current group and choose Steady, Balanced, or Agile.
6. `RShift` (or double-clicking the tray icon) pauses/resumes injection. Exit from the tray menu.

Common groups: AK-47/Galil/XM1014 and similar **215**; M4A4/M4A1-S **225**; AWP unscoped **200**, scoped **100**; R8 normal **220**, primary-attack charge **180**; knife/C4/Healthshot **250**. See [weapon speeds](docs/weapon_speeds.csv) and the [research notes](docs/movement-speed-research.md) for all groups and sources (currently in Chinese).

The tray also has: fire-only triggering, notification-hint toggle, English / 中文, reload config, **Reset config to defaults**, open logs, About, and Exit.

Reset restores AK-47 215 u/s Balanced, all groups on Balanced, English, notifications on, macro enabled, RShift and Auto detect & switch ON (automatic by default). The GSI receiver and death/spectator pause stay always ON regardless of that switch. Legacy `gsi_enabled` and `gsi_pause_on_death` entries are silently ignored and no longer written; `gsi_auto_group = true/false` is the only persisted GSI switch.

## GSI auto-group and death gate

```text
CS2 --HTTP POST JSON--> 127.0.0.1:36521 (this app) -- group selection / input gate
physical keyboard -- WH_KEYBOARD_LL --> estimator and tap -- SendInput --> CS2
```

GSI supplies game state, not physical keys or in-memory velocity. It neither replaces the low-level hook nor feeds the estimator nor injects anything. The HTTP receiver is loopback-only, bounds header/body size, rejects malformed requests with 400, and never lets parse errors affect the macro.

| Local view in the snapshot | Classification | Group | Input gate |
|---|---|---|---|
| `activity = playing` and `health > 0` | Local player alive, first person | With auto ON, the local `active` weapon (or `reloading` during a switch) maps to its ordinary group; with auto OFF the chosen manual group stays active | Normal, still subject to `enabled` and foreground checks |
| `activity = spectating`, regardless of `player.state.health` or the target's weapon | Local player dead/spectating | Saved manual fallback; spectated weapon never used | GSI pause immediately; discard estimated momentum, partial-release combo and held-key start times |
| `activity = playing` and `health = 0` | Local player dead | Same as above | Same as above |
| Menu/text input, missing `playing` or usable `health`, other unknown state | Not local gameplay view | Manual fallback | Clear GSI-layer pause and estimator; manual switch still applies |
| No valid snapshot for more than 3500 ms (heartbeat configured at 1 s) | Offline | Manual fallback | Clear GSI-layer pause so a closed game cannot leave you permanently dead-paused |

- **Two pause layers:** GSI death only changes `GSI_PAUSED`, never `ENABLED` or your saved config. If you paused manually with RShift, respawn clears only the GSI layer and the macro stays paused. If it was enabled, injection resumes automatically after respawn. Manual pause takes precedence.
- **Release and no inheritance:** entering GSI pause releases only macro-injected keys still owned by the macro and not physically held by you; momentum is discarded under the same state lock. An old hold timer can release only the bits it still owns. Physical keys and modifiers remain tracked while dead, but a direction key held continuously through death must be pressed again after respawn and cannot reuse pre-death momentum or release history.
- **The mode switch is persisted; the auto-selected runtime group is not:** `gsi_auto_group` stores the mode (default `true`) and `active_speed` always stores the manual fallback. A GSI-selected group affects only runtime estimation and timing, never the INI. Manual mode still tracks the real local held weapon through GSI but does not change the active group. Turning auto ON again can immediately select from that known alive weapon, otherwise it waits for the next explicit alive snapshot. Turning auto OFF restores the saved manual group; numeric choices do not overwrite each other, and Reset restores the defaults.
- **Mapping scope:** GSI names for all knives, C4/Healthshot, grenades, pistols, SMGs, rifles, shotguns, machine guns and Zeus are mapped. `weapon_m4a1` is M4A4 (225); M4A1-S is `weapon_m4a1_silencer` (225). Unknown names or a live packet with no current weapon fall back rather than retaining a possibly stale gun.
- **States GSI cannot express:** scoped AWP 100, scoped G3SG1/SCAR-20 120, scoped AUG/SG 553 150 and R8 primary-attack charge 180 share ordinary weapon names but have no scope/charge flag in the snapshot. Auto uses only the ordinary group (AWP 200, G3SG1/SCAR-20 215, AUG 220, SG 553 210, R8 220); those slowed states require choosing the matching numeric group from Held-speed group, which turns Auto detect & switch OFF. SSG 08 is 230 in both scope slots, so it needs no distinction.
- **Configuration and verification boundary:** the INI emits `gsi_auto_group = true/false`; `false` is a valid manual mode. It no longer emits `gsi_enabled` or `gsi_pause_on_death`; those legacy keys are silently ignored. v0.6.1 is released. These automated checks ran on a local build of the final single-switch UI; the CI-distributed executable is rebuilt separately from the same tag and may not be byte-identical. They cover mode switching, persistence, manual choice surviving alive/death/respawn snapshots, the death guard still working in manual mode, and the Chinese 自动 / English Auto tooltip label. The real CS2 workshop-map logs for real weapon auto-selection, 8 death/spectator pauses and respawns, and timeout fallback offline came from earlier intermediate builds before this switch was added. That session's AWP temporary override has been replaced by single-switch manual mode; actual clicking of the final menu, feel across all weapons, and scoped/charged behavior still need live confirmation. See [CHANGELOG](CHANGELOG.md) (Chinese).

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
| `active_speed` | `215` | Saved manual/fallback group; written when choosing a numeric group, never overwritten by auto-group, restored when auto is turned OFF |
| `gsi_auto_group` | `true` | Auto detect & switch: `true` automatically selects the ordinary group of the alive held weapon, `false` keeps the manual group; the GSI receiver and death pause stay always ON |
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

Performance and memory: [v0.6.1 runtime versus the original no-GSI v0.5.1](docs/benchmarks/v0.6.1/report.md) (measured on the earlier 610,816-byte intermediate build before the single switch was added: about +0.55 MiB working set and +0.16 MiB private commit; the final released build was not re-measured), [v0.6.0 runtime idle/GSI samples](docs/benchmarks/v0.6.0/report.md) and [v0.5.1 tap-load memory benchmark](docs/benchmarks/v0.5.1/report.md). Raw Input mirror evaluation: [report](docs/raw-input-evaluation.md) — the prototype added roughly 1.7–1.8 MiB idle working set for diagnostic-only duplication, so it was not merged (reports in Chinese).

MIT licensed, see [LICENSE](LICENSE). Not affiliated with Valve, Counter-Strike, or Perfect World.
