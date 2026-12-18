# CS2 Counter-Strafe

[English](README.en.md) · 简体中文

Windows 10/11 x64 的 CS2 急停工具。Rust + Win32，零第三方 crate，静态 CRT，纯用户态输入模拟。

> [!WARNING]
> 这属于输入自动化，不是官方认可的玩法。Valve 官方服务器会检测并可能踢出对局；第三方竞技平台也可能将鼠标宏列为作弊。仅建议离线练习或自担风险使用。程序不读游戏内存、不注入 DLL；唯一网络行为是本机回环 `127.0.0.1:36521` 上的 GSI 状态接收，不连接外网。

## 功能

- **方向纠正**：松开最后一根 W/A/S/D 时自动补反向整组，例如 `W → S`、`W+D → S+A`；不含固定点击时长。
- **15 个手持速度组**：同速的武器、道具、开镜或蓄力状态共用一组和一个基准。
- **每组三档**：稳健 / 均衡 / 灵敏，根据该组速度代入地面移动模型推导；**没有手动微调、PgUp/PgDn 调力度或命令行 tap 覆盖**。
- **默认 AK-47 档均衡**：215 u/s，满速基准 123 ms；其他组默认也为各自均衡档。仅新配置或重置后采用。
- **GSI 自动选组与死亡暂停（默认开启）**：装好随包 cfg 后，按本地玩家当前的普通手持武器自动选组；本人死亡或观战立即暂停并释放已注入按键，复活后按手动开关恢复。不读取游戏内存。
- 托盘支持中英文切换（**默认英文**）、系统通知开关、重置配置。配置说明始终同时包含英文和中文。

## 快速使用

1. 从 [GitHub Releases](https://github.com/sooforeve/cs2-counter-strafe/releases) 或 [Gitee 发行版](https://gitee.com/soforeve/cs2-counter-strafe/releases) 下载解压；旧版正在运行时先从旧托盘退出。
2. 启动程序，再启动 CS2。只有 `cs2.exe` 在前台时才注入。
3. 想用 GSI：把发行包的 `gsi\gamestate_integration_cs2_counter_strafe.cfg` 复制到 CS2 的 `game\csgo\cfg\`，重启 CS2。托盘右键 → **CS2 GSI 自动选组 / 死亡暂停** 可看状态或开关。未安装 cfg、关闭 GSI、报文超时或遇到未识别武器时，继续使用手动组。
4. 右击托盘 → **Held-speed group / 手持速度分组** 可手动选组。手动点选会关闭 GSI 自动选组并保存该组为回退；同速对象共用一组。
5. 需要调整手感时，只在 **Force presets / 急停力度预设** 中为当前组选择稳健、均衡或灵敏。
6. `RShift`（或双击托盘图标）暂停/恢复注入；托盘菜单退出。

常用分组：AK-47/Galil/XM1014 等 **215**；M4A4/M4A1-S **225**；AWP 未开镜 **200**、开镜 **100**；R8 常态 **220**、按住主攻击蓄力 **180**；刀/C4/Healthshot **250**。完整分组与来源见 [docs/weapon_speeds.csv](docs/weapon_speeds.csv) 和 [调研说明](docs/movement-speed-research.md)。

托盘还提供：仅开火时触发、系统通知提示开关、English / 中文、重新加载配置、**重置配置文件为默认值**、查看日志、关于、退出。

重置会把所有设置恢复默认：AK-47 215 u/s 均衡、所有组均衡、English、通知开启、宏启用、GSI 三项功能开启、RShift。升级旧版会保留旧配置里的组和力度，缺少的新 GSI 键默认开启；想恢复默认组请执行重置。

## GSI 自动选组与死亡门控

```text
CS2 --HTTP POST JSON--> 127.0.0.1:36521（本程序） ── 选组 / 输入门控
物理键盘 ── WH_KEYBOARD_LL ──> 估速与急停 ── SendInput ──> CS2
```

GSI 只提供游戏状态，不提供物理按键或内存速度，因此不替代现有低级键盘钩子、不用于注入，也不参与估速。程序不通过 GSI 发送任何指令；HTTP 接收器仅监听回环地址，限制请求头/正文大小，异常请求返回 400，解析失败不影响宏。

| 快照中的本地视角 | 判定 | 选组 | 输入门控 |
|---|---|---|---|
| `activity = playing` 且 `health > 0` | 本人存活、第一人称 | 按当前 `active`（切换瞬间可回退 `reloading`）本地武器映射普通档 | 正常；还须总开关 `enabled` 与前台条件通过 |
| `activity = spectating`，无论 `player.state.health` 或观战对象武器为何 | 本地死亡/观战中 | 恢复手动回退组，不采用观战目标武器 | 立即 GSI 暂停；清空估速、半截松键组合与当前按住计时 |
| `activity = playing` 且 `health = 0` | 本地死亡 | 同上 | 同上 |
| 菜单/文本输入、缺失 `playing` 或有效 `health`、其它未知状态 | 非游戏第一人称 | 手动回退组 | 解除 GSI 层暂停并清空估速；仍受手动开关控制 |
| 超过 3500 ms 无有效快照（心跳约定 1 s） | 离线 | 手动回退组 | 解除 GSI 层暂停，不把你永久锁在死亡状态 |

- **两种暂停分层**：GSI 死亡只置 `GSI_PAUSED`，不修改 `ENABLED` 或配置。若你事先用 RShift 手动暂停，复活只解除 GSI 层，宏仍保持暂停；若原本启用，复活后自动恢复。手动暂停优先。
- **释放与不继承**：进入 GSI 暂停时只抬起宏自己仍拥有且用户未物理按住的注入键，并在同一状态锁下清空动量；旧保持计时器只释放仍属于本次注入的键。死亡期间仍跟踪物理键和修饰键，但贯穿死亡一直按住的键需在复活后重新按下，不继承死亡前动量或组合。
- **自动组不存盘**：`active_speed` 始终保存手动/回退组。GSI 自动选中的组只影响运行时估速与力度，不写入 INI；在托盘手动点选会关闭 `gsi_auto_group` 并保存你的选择。
- **基础档映射**：覆盖全部刀、C4/Healthshot、投掷物、手枪、冲锋枪、步枪、霰弹枪、机枪和 Zeus 等 GSI 武器名；`weapon_m4a1` 是 M4A4（225），M4A1-S 为 `weapon_m4a1_silencer`。未知名或缺少当前武器时回退，不沿用可能过期的上一把枪。
- **GSI 表达不了的状态**：AWP 开镜 100、G3SG1/SCAR-20 开镜 120、AUG/SG 553 开镜 150、R8 按住主攻击蓄力 180 与普通档使用同一个武器名，快照不提供开镜/蓄力标志。自动仅映到普通档（AWP 200、G3SG1/SCAR-20 215、AUG 220、SG 553 210、R8 220）；这些状态仍需手动选组。SSG 08 两档均为 230，无需区分。
- **配置与验证边界**：`gsi_enabled`、`gsi_auto_group`、`gsi_pause_on_death` 默认均 `true`，托盘可即时开关并保存。已在仓库单元测试与本机真实 HTTP 请求下验证分类/状态迁移；未在带真实 CS2 对局环境抓包，实际游戏字段应以上表快照为准。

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
| `active_speed` | `215` | 保存的手动/回退组；托盘手动选择后写回，自动组不覆盖 |
| `tap_<速度>` | 各组均衡值 | 该组满速基准，仅由三档预设修改 |
| `min_hold_ms` | `20` | 原方向键最短物理按住时间，防误触 |
| `fire_only` | `false` | 仅在按住鼠标左键时响应松键 |
| `log_to_file` | `false` | 同时写入本地日志 |
| `notifications` | `true` | 托盘/系统通知气泡开关 |
| `language` | `en` | `en` English / `zh` 简体中文 |
| `gsi_enabled` | `true` | 使用本机 GSI 快照；无报文时安全回退手动 |
| `gsi_auto_group` | `true` | 按本地存活手持武器自动选普通档；手动点组会置 `false` |
| `gsi_pause_on_death` | `true` | 本地死亡/观战期间自动暂停并释放注入，不覆盖手动暂停 |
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

性能与内存：[v0.6.0 运行时空闲/GSI 采样](docs/benchmarks/v0.6.0/report.md)；[v0.5.1 急停负载内存基准](docs/benchmarks/v0.5.1/report.md)。Raw Input 独立镜像的开销与取舍见 [评估报告](docs/raw-input-evaluation.md)：原型空闲多占约 1.7–1.8 MiB 工作集，收益仅是重复诊断，未并入发布版。

MIT 许可，见 [LICENSE](LICENSE)。与 Valve、Counter-Strike、完美世界均无关联。
