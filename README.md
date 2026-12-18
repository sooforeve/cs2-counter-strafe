# CS2 Counter-Strafe

[English](README.en.md) · 简体中文

松开方向键，剩下的交给它。

一个给 CS2 用的 Windows 急停小工具。Rust + Win32 原生实现，零第三方 crate、静态 CRT；只模拟键盘输入，不读游戏内存，也不注入 DLL。

> [!WARNING]
> 这是输入自动化，不是 Valve 官方认可的玩法。官服可能检测并踢人，第三方竞技平台也可能当作弊处理。建议先离线或创意工坊试试，风险自担。它唯一会联网的地方，是监听本机的 GSI 回环地址 `127.0.0.1:36521`。

## 它能帮你干嘛

- **松键就补反向**：松开最后一根 W/A/S/D 时，自动按住整组反向键，比如 `W+D` 变 `S+A`。只松开其中一根、方向还在转（`W+D → W`）时不会乱触发。
- **15 个手持速度组，每组三档**：同速的武器、道具、开镜或蓄力状态共用一组。稳健、均衡、灵敏随便挑，不用自己算毫秒，也没有 PgUp/PgDn 手调。
- **GSI 自动认枪**：装好随包的 cfg，它看到你手里拿的是普通档武器，就自己切到对应的速度组；开镜、蓄力这些 GSI 看不清的状态，手动选组接管。
- **死了就歇会儿**：本人死亡或观战时暂停急停并松开宏按住的键；复活后继续，但不会擅自解除你按 RShift 设的手动暂停。

新配置默认用 AK-47 档（215 u/s）的均衡预设，满速基准 123 ms。每次实际按多久还会跟着估速变，不是所有情况都按同一个死数字。

## 三分钟上手

1. 到 [GitHub Releases](https://github.com/sooforeve/cs2-counter-strafe/releases) 或 [Gitee Releases](https://gitee.com/soforeve/cs2-counter-strafe/releases) 下载最新压缩包，解压。旧版还在运行的话，先从托盘退出。
2. 启动 `cs2-counter-strafe.exe`，再开 CS2。只有 `cs2.exe` 在前台时才干活；`RShift`（或双击托盘图标）随时暂停/继续。
3. 想用自动选组：把 `gsi\gamestate_integration_cs2_counter_strafe.cfg` 复制到 CS2 的 `game\csgo\cfg\`，重启游戏。它只在这个地址收状态，不会让游戏替你按键。
4. 右击托盘 → **Held-speed group / 手持速度分组**。顶部的 **自动检测并切换 / Auto detect & switch** 默认勾着；自动时，托盘提示里原来说速度的地方只写 **自动**（英文界面 **Auto**）。
5. 想固定用某个速度？点任意数字组，自动检测会关闭，立刻按你选的组来；切枪、复活都不会把它抢走。再点一下“自动检测并切换”就回到自动，已知你活着且手里有枪时马上切，否则等下一份游戏快照。
6. 觉得力度太冲或太肉？去托盘的 **急停力度预设**，给当前组换个稳健、均衡或灵敏。

GSI 接收和死亡/观战暂停是一直在线的，没有单独的 GSI 开关。没装 cfg、快照超时或遇到不认识的武器时，就老实用你保存的手动组；自动开关没关时，托盘照样显示“自动”。

不知道选多少？AK-47/Galil/XM1014 这类是 **215**，M4A4/M4A1-S 是 **225**，AWP 没开镜 **200**、开镜 **100**，刀/C4/Healthshot 是 **250**。完整列表在 [weapon_speeds.csv](docs/weapon_speeds.csv)。

## 配置？平时可以不管

配置就在 exe 旁边，叫 `cs2-counter-strafe.ini`；目录只读时会退到 `%APPDATA%\cs2-counter-strafe\config.ini`。想手改就看 [config.example.ini](config.example.ini)，注释中英文都有，界面切语言也不会删掉另一种。

常改的其实就两个：`gsi_auto_group` 是自动检测开关（默认 `true`），`active_speed` 是你手动选的那组。自动模式临时切到的组不写进配置。旧版的 `gsi_enabled`、`gsi_pause_on_death` 已经退休，旧配置里留着也会被忽略。

托盘里还能开关“仅开火时触发”、系统通知提示、切换 English / 中文、重载配置、查看日志。点“重置配置文件为默认值”会回到 AK-47 档均衡、English、通知开启、自动检测开启。

## 它大概怎么算的

- **只旁观物理松键**：低级键盘钩子不拦截你的原按键，也会忽略程序自己发的输入，不会套娃。松开最后一个方向键时，把当时的移动方向反过来按一小会儿。
- **先估速，再决定按多久**：用经典的地面加速/摩擦模型，把站立、静步、下蹲和还没抬起的反向键都算进去。三档预设相当于该组满速时的三个起点，实际按住多久随当前估速缩放，免得低速时把你往回推。
- **GSI 只看状态，不碰内存**：它只接收游戏主动 POST 到本机回环的公开状态。模型是理论起点，不是 Valve 服务端源码，也不是逐把武器实测出来的“神参数”。

## 自己动手

需要 Windows 10/11 x64 和 Rust MSVC；普通权限运行即可，如果 CS2 用管理员启动，这边也一样。

```powershell
cargo fmt --all -- --check
cargo clippy --all-targets --release -- -D warnings
cargo test --release
cargo build --release
```

命令行玩法：`cs2-counter-strafe.exe [any] [console] [--no-tray]`。`any` 不限制前台进程，方便拿记事本测试。

想翻旧账或看细节：[更新日志](CHANGELOG.md) · [全部速度组与调研](docs/movement-speed-research.md) · [性能测试记录](docs/benchmarks/v0.6.1/report.md)。

MIT 许可，见 [LICENSE](LICENSE)。与 Valve、Counter-Strike、完美世界均无关联。
