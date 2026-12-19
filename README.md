# CS2 Counter-Strafe

[English](README.en.md) · 简体中文

CS2 Counter-Strafe 是面向 Windows 10/11 x64 的 CS2 急停工具，以 Rust + Win32 原生实现。当最后一个物理方向键松开时，程序按移动方向、当前手持速度组和估速，模拟一小段反向按键输入。它不读取游戏内存，也不注入 DLL。

> [!WARNING]
> 本程序属于输入自动化。Valve 官方服务器可能检测并踢出对局，第三方竞技平台也可能将其视为作弊；请自行评估风险，建议先在离线环境测试。程序仅监听本机 GSI 回环地址 `127.0.0.1:36521`，不连接外网。

## 快速开始

1. 从 [GitHub Releases](https://github.com/sooforeve/cs2-counter-strafe/releases) 或 [Gitee Releases](https://gitee.com/soforeve/cs2-counter-strafe/releases) 下载最新压缩包并解压。若旧版本仍在运行，先从托盘退出。
2. 启动 `cs2-counter-strafe.exe`，再启动 CS2。程序只在 `cs2.exe` 位于前台时生效；按 `RShift` 或双击托盘图标可随时暂停或恢复注入。
3. 如需自动选组，将随包的 `gsi\gamestate_integration_cs2_counter_strafe.cfg` 复制到 CS2 的 `game\csgo\cfg\`，然后重启游戏。不安装也可使用手动分组。

## 手持速度分组

不同武器、道具和状态在地面上的满速不同。程序按满速从高到低划分为 **15 个手持速度组**；同速对象共用一个组和同一套力度设置。开镜、R8 蓄力等会改变移速的状态单独归组。

| 手持速度 (u/s) | 归入该组的武器、道具或状态 | 均衡基准 (ms) |
|---:|---|---:|
| 250 | 全部刀 / C4 / Healthshot | 125 |
| 245 | 六种投掷物 | 125 |
| 240 | 多数手枪 / MAC-10 / MP9 / PP-Bizon | 124 |
| 235 | MP5-SD | 124 |
| 230 | Desert Eagle / P90 / UMP-45 / SSG 08 / Zeus x27 | 124 |
| 225 | M4A4 / M4A1-S / MAG-7 | 124 |
| 220 | AUG / FAMAS / MP7 / Nova / R8 常态 | 123 |
| 215 | AK-47 / Galil AR / XM1014 / G3SG1、SCAR-20 未开镜 | 123 |
| 210 | SG 553 未开镜 / Sawed-Off | 123 |
| 200 | AWP 未开镜 | 122 |
| 195 | M249 | 122 |
| 180 | R8 蓄力（按住主攻击） | 120 |
| 150 | Negev / AUG、SG 553 开镜 | 117 |
| 120 | G3SG1、SCAR-20 开镜 | 111 |
| 100 | AWP 开镜 | 105 |

首次运行和重置后默认选中 **215 u/s（AK-47 组）的均衡档，基准 123 ms**。完整来源与逐武器数据见 [weapon_speeds.csv](docs/weapon_speeds.csv) 和 [速度调研](docs/movement-speed-research.md)。

在托盘右键 → **手持速度分组** 中点选任意数字组，即保存并立即使用该组；**切枪、复活或离线都不会改变手动选择**。选择任意数字组会同时关闭 GSI 自动检测。

## 急停力度怎么算

**1. 先估速。** 程序用经典地面加速/摩擦模型，从零速按 1/128 秒步长积分，结合物理按键时机、当前手持组及尚未释放的反向注入估算速度。组满速为 `V` 时，姿态上限为：站立 `V`，左 Shift 静步 `0.52V`，Ctrl 下蹲 `0.34V`，同时下蹲和静步取 `0.34V`。

**2. 由速度推导每组的满速基准。** 设站立满速为 `V` u/s，模型采用加速 5.5、摩擦 5.2、停速阈值 80 u/s。从 `V` 反向加速到停下的连续时间（秒）为：

```text
k = 5.5 × V / 5.2
T(V) = ln((V + k) / (80 + k)) / 5.2 + 80 / (416 + 5.5 × V)
```

三档预设是在 `T(V)` 上加入标定余量后四舍五入，单位为毫秒：

```text
稳健 = round(1000 × T(V) + 23)
均衡 = round(1000 × T(V) + 3)
灵敏 = round(1000 × T(V) − 17)
```

例如 215 组三档为 **143 / 123 / 103 ms**；上表列出的是各组均衡基准。档位保存的是该组**站立满速**下的基准时长，并非每次固定按住这么久。

**3. 触发时按当前估速缩放。** 程序用同一离散移动模型模拟反向刹停：`B(v, cap)` 表示从当前估速 `v`、在姿态上限 `cap` 下反向输入至接近停止所需的时间。实际按住时长为：

```text
实际 tap = 当前组所选基准 × B(当前估速, 当前姿态上限) ÷ B(组满速 V, V)
```

结果限制在 `[10 ms, 1.5 × 基准]`。同一姿态下估速越低，通常越早停住，反向按住时间越短，以免把角色推回去；静步或下蹲也会削弱反向加速度，最终以离散模拟为准。

上述模型是理论起点，并非 Valve 服务端源码，也未逐档按实机手感标定为最优值。

## GSI 自动选组与暂停

安装随包 cfg 后，程序只通过本机回环读取 CS2 主动发送的状态，不读内存，也不通过 GSI 注入。托盘 **手持速度分组** 顶部的 **自动检测并切换**（`gsi_auto_group`，默认开启）控制自动选组：本人明确存活时按当前手持武器选择普通档；关闭后使用手动组，死亡、观战或离开第一人称视角时也回退到手动组。

GSI 只报告武器名，不报告开镜或 R8 蓄力，因此这些状态需手动选组；自动选中的运行时组不写入配置。

GSI 接收与死亡/观战暂停始终启用，不受自动开关影响：暂停时立即释放注入键并清空估速，复活不覆盖手动暂停。未装 cfg、超过 3500 ms 无有效快照、缺少当前武器或遇到未知武器时，使用手动回退组。详细行为见 [更新日志](CHANGELOG.md)。

## 半自动武器按住连发

托盘勾选 **半自动武器按住连发（按住鼠标左键）**（`autofire_enabled`，默认关闭）后，本人存活且 GSI 识别到以下武器时，按住物理左键会按标称开火周期自动点击：

- 手枪：Glock-18（150 ms）、P2000 / USP-S（170 ms）、Dual Berettas（120 ms）、P250 / Five-SeveN（150 ms）、Tec-9（120 ms）、Desert Eagle（225 ms）。
- 泵动霰弹枪：Nova（880 ms）、Sawed-Off / MAG-7（850 ms）。

周期是按下到下次按下的标称开火间隔，不另加余量；每次注入 15 ms 按下脉冲。R8、CZ75-Auto、XM1014、Zeus、全自动武器以及未知或离线武器保持原始输入。需要安装随包 GSI cfg，但不要求开启自动选组。

仅当总开关启用、CS2 真实位于前台、系统光标隐藏且 GSI 快照有效时生效，购买界面等光标可见的场景正常点击。松开、暂停、死亡/观战、切到非白名单武器或失焦都会立即停止，旧按住不会自动续发。每发独立的按下/抬起会逐发触发绑定到 `mouse1` 的效果（如 `+sens_fire`）；本功能不改写游戏 cfg，节奏也尚未逐把实机标定。

## 配置与构建

配置默认位于 exe 旁，文件名为 `cs2-counter-strafe.ini`；目录只读时回退到 `%APPDATA%\cs2-counter-strafe\config.ini`。所有选项及双语注释见 [config.example.ini](config.example.ini)。托盘另提供仅开火时触发、半自动按住连发、通知提示、界面语言、重载配置、日志、关于与重置；重置恢复 AK-47 档均衡、English、通知开启、自动检测开启及连发关闭。

需要 Windows 10/11 x64 与 Rust MSVC；普通权限运行，若 CS2 以管理员启动，本程序需同级权限。命令行：`cs2-counter-strafe.exe [any] [console] [--no-tray]`。

```powershell
cargo fmt --all -- --check
cargo clippy --all-targets --release -- -D warnings
cargo test --release
cargo build --release
```

更多资料：[更新日志](CHANGELOG.md) · [速度调研](docs/movement-speed-research.md) · [性能测试记录](docs/benchmarks/v0.6.1/report.md)。

MIT 许可，见 [LICENSE](LICENSE)。与 Valve、Counter-Strike、完美世界均无关联。
