# CS2 手持武器满速与移动公式调研

> 调研日期：2026-12-18（本机日期）。对象：Counter-Strike 2 当前 PC 版数据。单位：Hammer units / second（u/s）。
> 数据源是 Valve 发布、由 SteamDatabase / GameTracking-CS2 跟踪的 `weapons.vdata`，不是手工抄录的攻略表。配套逐武器数据见 [weapon_speeds.csv](weapon_speeds.csv)。

## 1. 结论速览

- **切刀/持刀满速 = 250 u/s**。23 个 `weapon_knife*` 条目全部是 `[250.0, 250.0]`，不同刀型、皮肤、CT/T 默认刀均不影响速度。C4、Healthshot 也是 250。
- **所有枪械都 ≤ 250**：最快的是 240 档（Glock、USP-S、MAC-10、MP9 等），不是刀；主战步枪 AK-47 215、M4A4/M4A1-S 225、AWP 200（开镜 100）。
- **最慢常态是 Negev 150**；M249 195；R8 常态 220，但按住主攻击蓄力时降到 180。
- **手雷/燃烧瓶统一 245**，比刀慢 5 u/s。Zeus x27 为 230。
- 武器速度是武器脚本直接给出的绝对上限，**不是 250 减去枪械重量**。`m_iWeight` 不是物理质量；例如 FAMAS 的 `m_iWeight=75` 但速度 220，R8 的 weight 7 却可降到 180。

### 1.1 常态满速分组（全部 66 个可装备条目）

下表按“持在手上正常跑动”的实际上限分组；另列静步、全蹲和满速反向刹停的模型推算值，方便对比，后三列的推导见第 3、4 节。

| 常态满速 u/s | 相对刀 | 武器 | Shift 静步 ×0.52 | 全蹲 ×0.34 | 满速反向理论刹停 ms* |
|---:|---:|---|---:|---:|---:|
| **250** | 100% | 全部 23 个刀条目；C4 Explosive；Healthshot | 130.0 | 85.0 | 121.8 |
| **245** | 98% | Flashbang、HE Grenade、Smoke Grenade、Molotov、Incendiary Grenade、Decoy Grenade | 127.4 | 83.3 | 121.6 |
| **240** | 96% | CZ75-Auto、Dual Berettas、Five-SeveN、Glock-18、MAC-10、MP9、P2000、P250、PP-Bizon、Tec-9、USP-S | 124.8 | 81.6 | 121.4 |
| **235** | 94% | MP5-SD | 122.2 | 79.9 | 121.1 |
| **230** | 92% | Desert Eagle、P90、SSG 08、UMP-45、Zeus x27 | 119.6 | 78.2 | 120.9 |
| **225** | 90% | M4A1-S、M4A4、MAG-7 | 117.0 | 76.5 | 120.6 |
| **220** | 88% | AUG（未开镜）、FAMAS、MP7、Nova、R8 Revolver（常态/扇击） | 114.4 | 74.8 | 120.4 |
| **215** | 86% | AK-47、G3SG1（未开镜）、Galil AR、SCAR-20（未开镜）、XM1014 | 111.8 | 73.1 | 120.1 |
| **210** | 84% | SG 553（未开镜）、Sawed-Off | 109.2 | 71.4 | 119.8 |
| **200** | 80% | AWP（未开镜） | 104.0 | 68.0 | 119.1 |
| **195** | 78% | M249 | 101.4 | 66.3 | 118.7 |
| **180** | 72% | R8 Revolver——仅按住主攻击蓄力时（不是额外一把武器） | 93.6 | 61.2 | 117.4 |
| **150** | 60% | Negev | 78.0 | 51.0 | 113.9 |

\* 刹停 ms 是第 4 节地面模型的连续时间推算，不是 Valve 公布的 CS2 实测计时；R8 的 180 档同样适用。相对刀百分比四舍五入到整数。

### 1.2 开镜/备用模式

`m_flMaxSpeed` 在 CS2 运行时 dump 中类型为 `CFiringModeFloat`，武器文件里通常有两个槽；普通枪两槽相同，但以下条目不同：

| 武器 | 常态 u/s | 另一模式 u/s | 说明 |
|---|---:|---:|---|
| AWP | 200 | **100** | 开镜后 |
| AUG | 220 | **150** | 开镜后 |
| SG 553 | 210 | **150** | 开镜后 |
| G3SG1 | 215 | **120** | 开镜后 |
| SCAR-20 | 215 | **120** | 开镜后 |
| SSG 08 | 230 | 230 | 开镜不降速 |
| R8 Revolver | 220 | **180** | 按住主攻击蓄力；vdata 原顺序是 `[180,220]`，不要误把首槽当常态 |
| MP5-SD | 235 | 220 | vdata 原顺序 `[235,220]`；常态 235，220 槽在正常操作下何时启用未确认 |

其余武器两槽相同。`weapon_taser`（Zeus）在文件中是标量 `230.0`。

## 2. 原始数据与字段

- 源文件：`game/csgo/pak01_dir/scripts/weapons.vdata`（GameTracking-CS2 `master`，2026-12-17 仓库最后推送；下载大小 242,985 字节）。
- 下载文件 SHA-256：`cc04aa26fd8d4a34119df7c4b7f4f29c7ebe0c7862ce78e0a2a753642502ba0a`。
- 文件为文本 KV3。根下 `weapon_base` 是模板（`[1.0,1.0]`），不是实际武器；其余 66 个 `weapon_*` 块已全部收录到 CSV。
- 关键字段：`m_flMaxSpeed`（满速上限，u/s）；`m_iWeight`（自动切枪优先级，不是质量）；`m_flAttackMovespeedFactor`（全武器仅 Negev 为 0.5，其余 1.0；本次只讨论手持上限，不把该字段混入常态速度）。
- CSV 的 `other_mode_speed_u_s` 保留另一槽/另一状态值；R8 的 `normal_run_speed_u_s` 填实际常态 220，备注记录原始槽顺序。

## 3. 上限公式：武器 → 实际允许速度

设武器当前模式的脚本值为 `V_w = m_flMaxSpeed[mode]`。静止/移动状态的 permitted ground speed cap 为：

```text
站立跑动:        V_eff = V_w
仅按 Shift 静步:  V_eff = 0.52 × V_w
完全下蹲:        V_eff = 0.34 × V_w
开镜/蓄力:        取当前 firing mode 的 V_w（见 1.2）
```

例：AK-47 站立 215、静步 111.8、全蹲 73.1；AWP 站立 200、开镜 100；刀站立 250、静步 130、全蹲 85。结果保留浮点，HUD 整数显示可能有舍入/截断差异。

下蹲过程中速度倍率随蹲伏量 `d∈[0,1]` 连续变化。第三方 `cs2-movesim 0.2.1` 用 `1 − (1 − 0.34)·d = 1 − 0.66d`，即从 1 平滑到 0.34；完全站起 d=0，完全蹲下 d=1。这个过渡公式属于社区模拟实现，不是 Valve 公布规范。

**Shift + 下蹲同时按：** 经典 CS:GO 源码在蹲下时直接忽略 walk（`cs_gamemovement.cpp` 的 `CheckParameters` 注释与分支），因此取更低的蹲速 0.34×V_w，而不是 0.52×0.34。第三方 cs2-movesim v0.2.1 则把两者相乘。本调研没有找到 Valve 对 CS2 这一组合的正式说明，也没有实机标定；主表只给单修饰键值，宏若处理蹲下+静步建议沿用“下蹲优先”，但把它列为待实测项。

注意：上限不等于瞬时速度。手持更重的枪/开镜只是改变允许上限，当前水平速度要靠摩擦和加速度收敛。

## 4. 地面移动模型：怎么从上限得到速度与刹停

CS2 服务端源码未公开。以下为经典 Source/CS 地面移动方程，与 CS2 默认参数和社区 tick 模拟器一致；它是机制模型与宏计时起点，不是 Valve 对 CS2 的源码承诺。2025-09-17 后 CS2 的移动加速有 subtick 时间步进改进，精确手感必须实机标定。

默认参数（社区通过 CS2 控制台变量/演示数据核对）：`sv_accelerate=5.5`、`sv_friction=5.2`、`sv_stopspeed=80`、`sv_gravity=800`；基础输入 `cl_forwardspeed=cl_sidespeed=450`，`sv_maxspeed=320` 是服务器通用封顶；武器的 150–250 上限先于通用上限生效。

每个时间步 `dt`，先摩擦、后加速：

```text
# 1) 地面摩擦：沿当前水平速度反方向
s  = sqrt(vx² + vy²)
drop = max(s, 80) × 5.2 × dt
s' = max(s − drop, 0)
v_h ← v_h × (s' / s)           # s=0 时保持 0

# 2) 由 WASD 得到希望方向 wishdir（单位向量，斜向已归一化）
wishspeed = min(希望速度大小, V_eff)
current   = dot(v_h, wishdir)    # 反向输入时为负
addspeed  = wishspeed − current
if addspeed > 0:
    dv = min(5.5 × wishspeed × dt, addspeed)
    v_h ← v_h + wishdir × dv

# 3) 接地速度封顶
if |v_h| > V_eff: v_h ← v_h × (V_eff / |v_h|)
```

持续同向满输入时，游戏会收敛到 `|v_h|=V_eff`。这就是“枪决定跑速”的落地公式：上限 V_w 决定 `wishspeed`，也决定反向加速的强度（加速项与 wishspeed 成正比）。

### 4.1 完全松开方向键（只靠摩擦滑停）

```text
当 v ≥ 80:  dv/dt = −5.2·v        → 指数衰减，时间常数 1/5.2 ≈ 192.3 ms
当 v < 80:  dv/dt = −5.2×80 = −416 u/s² → 线性降到 0

从初速 V 滑到 0：
T_coast(V) = ln(V/80)/5.2 + 1/5.2   （秒）
```

例：刀 250 → 411.4 ms；AK 215 → 382.4 ms；AWP 200 → 368.5 ms；Negev 150 → 313.2 ms；AWP 开镜 100 → 235.2 ms。以上是模型值；减速早期高于80时还受指数影响，不是简单线性。

### 4.2 满速反向按键急停（按住反方向，不使用鼠标/滚轮）

设当前沿正方向以初速 `V` 满跑，立即只按反方向；无反修饰键时 `wishspeed=V`，反向加速与摩擦同向叠加：

```text
v ≥ 80:  dv/dt = −5.2·v − 5.5·V
v < 80:  dv/dt = −(5.2×80 + 5.5·V) = −(416 + 5.5·V)

令 k = 5.5·V/5.2：
t_high = ln[(V + k)/(80 + k)] / 5.2
t_low  = 80 / (416 + 5.5·V)
T_brake(V) = t_high + t_low
```

这就是主表最后一列（连续模型）。用项目现有 0.5 ms 步进离散积分，250→约121.5 ms、215→约120.0 ms、150→约113.5 ms、100→约102.0 ms，与闭式差不到0.5 ms。注意这里的121 ms 是**反向按键主动急停**；4.1 的382 ms是**完全不按键自然滑停**，两者不是同一件事。

## 5. 对急停宏的直接含义

1. v0.2 曾把基准/估速上限固定为250（实际按 AK 等持枪时游戏上限更低）；**v0.3.0 已落地本报告的 15 个同速组**：当前组 `V_w` 同时用于初始估速、`wishspeed` 上限、反向加速项和自适应归一化，各组独立保存公式推导的基准 tap。托盘手动选择当前手持状态所属组，不读游戏内存。
2. **不要按 `V_w/250 × tap` 线性缩放。** 反向加速也随武器上限变化，满速理想急停时长在 100–250 u/s 只有约 102–122 ms 的差别。比如 Negev 150 的模型值是约113.9 ms，不是125×150/250=75 ms；AWP开镜100约102.5 ms，不是50 ms。
3. 慢枪主要影响“跑到满速需要多久/松键后多快降到射击精度阈值”，满速反向刹停时长反而不与枪速成正比。自适应估速仍应拿当前武器实际可达到的速度来比，而不是假设任何枪都能到250。
4. R8 的180只在按住主攻击蓄力时生效；AWP/AUG/SG 553/G3SG1/SCAR-20 开镜后上限降低；SSG 08 开镜不变。若以后宏要按当前武器选参数，需同时识别开镜/开火状态，不能只按武器ID。
5. 以上计时来自与现有项目一致的经典地面模型（accel×wishspeed、摩擦、stopspeed80），仅作理论起点与相对排序；CS2 subtick、帧率、网络、输入注入时延和真实急停手感仍需实机逐档调 tap_ms。

## 6. 证据强度与未确认项

- **高（直接读游戏数据）**：全部 66 条武器上限、两槽原始值、C4/Healthshot/刀的250、手雷245、Negev150、Zeus230。文件哈希固定，CSV 可由原始 vdata 重新抽取复核。
- **较高（Valve 控制台参数 + 社区反推一致）**：静步×0.52、全蹲×0.34、地面参数5.5/5.2/80。CS2 非开源，这些不是公开服务端源码逐行引用。
- **模型推算，需标定**：刹停毫秒表、蹲伏量线性过渡、Shift+蹲下的叠加规则。`cs2-movesim` 代码还把两者相乘，经典 CS:GO 源码是蹲下忽略 Shift；本调研未实机测这一组合。
- **未确认的具体机制**：MP5-SD 的220备用槽正常如何触发；`m_flAttackMovespeedFactor` 对 Negev 实际开火移速的精确公式；切枪/开镜切换瞬间速度如何衰减。这些不影响常态持枪满速主表。
- 数据会随更新变化，尤其是 Zeus（2024-04-25 更新调整过移速）等平衡性改动；接入宏前应固定并核对当前版本 vdata。

## 7. 来源

1. Valve 数据，SteamDatabase/GameTracking-CS2 跟踪：[weapons.vdata](https://github.com/SteamDatabase/GameTracking-CS2/blob/master/game/csgo/pak01_dir/scripts/weapons.vdata)，原始直链 [raw](https://raw.githubusercontent.com/SteamDatabase/GameTracking-CS2/master/game/csgo/pak01_dir/scripts/weapons.vdata)。本报告读取的是2026-12-17推送的 master 快照，SHA-256见上。
2. CS2 运行时字段类型：[a2x/cs2-dumper generated client.dll.cs](https://github.com/a2x/cs2-dumper/blob/main/generated/client.dll.cs)，`m_flMaxSpeed` 标注为 `CFiringModeFloat`。
3. 默认移动参数与武器表交叉核对：[counterstrikego.com — CS2 movement](https://counterstrikego.com/guides/cs2-movement/)。该站按 vdata 列出的数值与本报告一致；其把 R8 放在180组只反映首槽，实际常态220见下条。
4. R8 常态220、按住主攻击180：[Liquipedia R8 Revolver](https://liquipedia.net/counterstrike/R8_Revolver)、[Skinport R8 数据说明](https://skinport.com/blog/desert-eagle-vs-r8-revolver-which-pistol-is-better)。
5. 第三方 tick 级模拟器 `cs2-movesim 0.2.1`：[源码仓库](https://github.com/370025263/cs2-movesim)。本报告参考其 `params.py`（默认常量、walk0.52/duck0.34、accel/friction模型）与 `physics.py`（先摩擦后加速、封顶）；它是独立社区项目，不是 Valve 官方规范。
6. 历史对照：[CS:GO cstrike15_src — cs_gamemovement.cpp](https://github.com/perilouswithadollarsign/cstrike15_src/blob/master/game/shared/cstrike15/cs_gamemovement.cpp)，`CheckParameters` 中 walk/duck 处理、`HandleDuckingSpeedCrop` 中蹲伏乘数；仅作为经典机制参考，不能当作 CS2 服务端源码。

## 8. 复核

- [weapon_speeds.csv](weapon_speeds.csv)：UTF-8 BOM，66 行数据，字段 `category,weapon_id,display_name,normal_run_speed_u_s,other_mode_speed_u_s,notes`。
- 分组计数：250有25条、245有6条、240有11条、235有1条、230有5条、225有3条、220有5条、215有5条、210有2条、200有1条、195有1条、150有1条，合计66；R8另列180状态不重复计数。
