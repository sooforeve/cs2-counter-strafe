# CS2 Counter-Strafe

[English](README.en.md) · 简体中文

Windows 10/11 x64 的 CS2 急停工具。Rust + Win32，零第三方 crate，静态 CRT，纯用户态输入模拟。

> [!WARNING]
> 这属于输入自动化，不是官方认可的玩法。Valve 官方服务器会检测并可能踢出对局；第三方竞技平台也可能将鼠标宏列为作弊。仅建议离线练习或自担风险使用。程序不读游戏内存、不注入 DLL、不联网。

## 功能

- **方向纠正**：松开最后一根 W/A/S/D 时自动补反向整组，例如 `W → S`、`W+D → S+A`；不含固定点击时长。
- **15 个手持速度组**：同速的武器、道具、开镜或蓄力状态共用一组和一个基准。
- **每组三档**：稳健 / 均衡 / 灵敏，根据该组速度代入地面移动模型推导；**没有手动微调、PgUp/PgDn 调力度或命令行 tap 覆盖**。
- **默认 AK-47 档均衡**：215 u/s，满速基准 123 ms；其他组默认也为各自均衡档。仅新配置或重置后采用。
- 托盘支持中英文切换（**默认英文**）、系统通知开关、重置配置。配置说明始终同时包含英文和中文。

## 快速使用

1. 从 [GitHub Releases](https://github.com/sooforeve/cs2-counter-strafe/releases) 或 [Gitee 发行版](https://gitee.com/soforeve/cs2-counter-strafe/releases) 下载解压；旧版正在运行时先从旧托盘退出。
2. 启动程序，再启动 CS2。只有 `cs2.exe` 在前台时才会注入。
3. 右击托盘 → **Held-speed group / 手持速度分组**，选择与手中状态一致的一组。程序不读游戏状态，**分组需手动选择**。
4. 需要调整手感时，只在 **Force presets / 急停力度预设** 中为当前组选择稳健、均衡或灵敏。
5. `RShift`（或双击托盘图标）暂停/恢复注入；托盘菜单退出。

常用分组：AK-47/Galil/XM1014 等 **215**；M4A4/M4A1-S **225**；AWP 未开镜 **200**、开镜 **100**；R8 常态 **220**、按住主攻击蓄力 **180**；刀/C4/Healthshot **250**。完整分组与来源见 [docs/weapon_speeds.csv](docs/weapon_speeds.csv) 和 [调研说明](docs/movement-speed-research.md)。

托盘还提供：仅开火时触发、系统通知提示开关、English / 中文、重新加载配置、**重置配置文件为默认值**、查看日志、关于、退出。

重置会把所有设置恢复默认：AK-47 215 u/s 均衡、所有组均衡、English、通知开启、宏启用、RShift。升级旧版会保留旧配置里的组和力度，想采用新默认请执行重置。

## 原理

### 1. 只在松键时补反向

低级键盘钩子只监听物理按键；本程序注入的事件带注入标志，会被自己忽略，不会递归触发。钩子只观察，不拦截原按键。

最后一个物理方向键松开时，把松键前的移动向量整体取反并同时按下，例如 `W+D` 补 `S+A`。斜向松开一键但仍在移动（`W+D → W`）不注入；两键在合并窗口内先后松开，视为同一次停下。反向键保持计算出的时长后同时抬起。

### 2. 用地面模型估算当前速度

角色移动使用经典加速/摩擦模型（`sv_accelerate=5.5`、`sv_friction=5.2`、`sv_stopspeed=80`）。程序从零速度开始，按 1/128 秒步长积分前进方向的速度，也把静步、下蹲和尚未抬起的反向注入计入估速。

当前组满速为 `V` 时，有效速度上限为：

| 状态 | wishspeed |
|---|---|
| 站立 | `V` |
| 左 Shift 静步 | `0.52V` |
| Ctrl 下蹲 | `0.34V` |
| 下蹲 + 静步 | 取更低值 `0.34V` |

例如 AK 组 `V=215`：站立 215、静步 111.8、下蹲 73.1 u/s。估速上限、正向加速和反向加速都随当前组和姿态变化。

### 3. 从速度推导每组标准力度

站立满速 `V` 时，从 `V` 反向加速到停下的连续时间模型为：

```text
k = 5.5V / 5.2
T(V) = ln((V+k)/(80+k)) / 5.2 + 80/(416+5.5V)    秒
```

三档预设是该组理论时间加上标定余量再取整：

```text
稳健 = round(T(V)×1000 + 23) ms
均衡 = round(T(V)×1000 +  3) ms
灵敏 = round(T(V)×1000 − 17) ms
```

所以 250 组为 **145/125/105 ms**，AK 的 215 组为 **143/123/103 ms**，开镜 AWP 的 100 组为 **125/105/85 ms**。15 组的完整数值见 [docs/movement-speed-research.md](docs/movement-speed-research.md)；这是理论起点，不是实机测得的最优值。

### 4. 实际保持时长还会随估速缩放

预设保存的是该组**满速基准**。每次触发时，用离散模型算出“从当前估速和当前静步/下蹲状态反向刹到零”所需时间，再按比例缩放：

```text
实际 tap = 当前组基准 × brake(当前估速, 当前姿态上限)
                       ÷ brake(该组满速 V, V)
```

结果限制在 `[10 ms, 基准×1.5]`。同一姿态下估速越低，通常越早停住，反向时间更短，避免把角色推回去；但静步或下蹲也会削弱反向加速度，所以并非一律更短，最终以离散模拟为准。

因此每组只有三个可选基准，但真正每次按住多少毫秒仍由估速连续决定；模型不是 Valve 公布的 CS2 服务端源码，实际手感未逐档实机验收。

## 配置与命令行

配置默认在 exe 旁的 `cs2-counter-strafe.ini`，只读时回退 `%APPDATA%\cs2-counter-strafe\config.ini`。样例见 [config.example.ini](config.example.ini)；所有说明固定双语，切换界面不会删掉任一语言。

| 键 | 默认 | 作用 |
|---|---|---|
| `active_speed` | `215` | 当前组；托盘选择后写回 |
| `tap_<速度>` | 各组均衡值 | 该组满速基准，仅由三档预设修改 |
| `min_hold_ms` | `20` | 原方向键最短物理按住时间，防误触 |
| `fire_only` | `false` | 仅在按住鼠标左键时响应松键 |
| `log_to_file` | `false` | 同时写入本地日志 |
| `notifications` | `true` | 托盘/系统通知气泡开关 |
| `language` | `en` | `en` English / `zh` 简体中文 |
| `hotkey_toggle` | `RShift` | 唯一热键：启用/暂停 |

旧配置中的 `tap_step_ms`、`hotkey_scope`、`hotkey_increase`、`hotkey_decrease` 会被静默忽略；旧 `mode`、旧 `tap_ms` 有兼容迁移。详细迁移见 [CHANGELOG.md](CHANGELOG.md)。

命令行：`cs2-counter-strafe.exe [any] [console] [--no-tray]`。`any` 不限制前台进程，适合记事本测试；数值 tap/按住覆盖已移除。

## 构建与兼容范围

需要 Windows 10/11 x64、Rust MSVC；仓库包含资源文件和 CI 工作流。

```powershell
cargo fmt --all -- --check
cargo clippy --all-targets --release -- -D warnings
cargo test --release
cargo build --release
```

仅支持 Windows 桌面会话，不支持 32 位、Linux、macOS、手机或主机；普通权限运行，如果 CS2 以管理员启动则本程序也需同权限。

性能与内存：[v0.5.1 内存基准测试](docs/benchmarks/v0.5.1/report.md)。

MIT 许可，见 [LICENSE](LICENSE)。与 Valve、Counter-Strike、完美世界均无关联。
