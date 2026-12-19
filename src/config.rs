//! Persistent user settings for cs2-counter-strafe.
//!
//! The file is a small, human-editable INI stored next to the executable when
//! that directory is writable, otherwise in %APPDATA%\\cs2-counter-strafe.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use crate::i18n::Lang;
use crate::weapons;

pub const DEFAULT_TOGGLE_VK: u32 = 0xA1; // RShift

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub enabled: bool,
    /// 当前手持速度分组（u/s）。自适应始终开启，估算与基准都跟随这一组。
    pub active_speed: u16,
    /// 每个同速组各自的满速基准 tap（ms）；由该组三档预设设置，不再提供手动微调。
    pub tap_ms: [u64; weapons::SPEED_GROUP_COUNT],
    pub min_hold_ms: u64,
    pub fire_only: bool,
    /// Tray > hold-click semi-automatic weapons. Off by default; only the
    /// explicit GSI weapon whitelist is intercepted, never every mouse click.
    pub autofire_enabled: bool,
    pub log_to_file: bool,
    /// 唯一的快捷键：启用/暂停。PgUp/PgDn 增减力度已移除。
    pub hotkey_toggle: u32,
    /// Whether tray balloon / system notification hints are shown. Default on.
    pub notifications: bool,
    /// Interface language: English by default, Chinese selectable at runtime.
    pub language: Lang,
    /// Tray > Held-speed group > "自动检测并切换 / Auto detect & switch".
    /// true = GSI picks the ordinary held-weapon group; false = the numeric manual
    /// group stays effective. GSI telemetry and death/spectator guarding stay on.
    pub gsi_auto_group: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            enabled: true,
            active_speed: weapons::SPEED_GROUPS[weapons::DEFAULT_ACTIVE_GROUP].speed,
            tap_ms: weapons::DEFAULT_TAPS,
            min_hold_ms: 20,
            fire_only: false,
            autofire_enabled: false,
            log_to_file: false,
            hotkey_toggle: DEFAULT_TOGGLE_VK,
            notifications: true,
            language: Lang::En,
            gsi_auto_group: true,
        }
    }
}

pub fn normalize_key(text: &str) -> String {
    text.trim()
        .to_ascii_lowercase()
        .replace([' ', '-', '_'], "")
}

/// Names accepted in config.ini -> Win32 virtual-key code.
const KEY_NAMES: &[(&str, u32)] = &[
    ("lshift", 0xA0),
    ("rshift", 0xA1),
    ("shift", 0xA0),
    ("lctrl", 0xA2),
    ("rctrl", 0xA3),
    ("lcontrol", 0xA2),
    ("rcontrol", 0xA3),
    ("lalt", 0xA4),
    ("ralt", 0xA5),
    ("alt", 0xA4),
    ("pgup", 0x21),
    ("pageup", 0x21),
    ("prior", 0x21),
    ("pgdn", 0x22),
    ("pagedown", 0x22),
    ("next", 0x22),
    ("home", 0x24),
    ("end", 0x23),
    ("insert", 0x2D),
    ("ins", 0x2D),
    ("delete", 0x2E),
    ("del", 0x2E),
    ("tab", 0x09),
    ("capslock", 0x14),
    ("scrolllock", 0x91),
    ("pause", 0x13),
    ("space", 0x20),
    ("escape", 0x1B),
    ("esc", 0x1B),
    ("backspace", 0x08),
    ("enter", 0x0D),
    ("return", 0x0D),
    ("numpad0", 0x60),
    ("numpad1", 0x61),
    ("numpad2", 0x62),
    ("numpad3", 0x63),
    ("numpad4", 0x64),
    ("numpad5", 0x65),
    ("numpad6", 0x66),
    ("numpad7", 0x67),
    ("numpad8", 0x68),
    ("numpad9", 0x69),
    ("multiply", 0x6A),
    ("add", 0x6B),
    ("subtract", 0x6D),
    ("decimal", 0x6E),
    ("divide", 0x6F),
    ("numpadmultiply", 0x6A),
    ("numpadadd", 0x6B),
    ("numpadsubtract", 0x6D),
    ("numpaddecimal", 0x6E),
    ("numpaddivide", 0x6F),
    ("minus", 0xBD),
    ("equal", 0xBB),
    ("plus", 0xBB),
    ("bracketleft", 0xDB),
    ("bracketright", 0xDD),
    ("backslash", 0xDC),
    ("semicolon", 0xBA),
    ("quote", 0xDE),
    ("comma", 0xBC),
    ("period", 0xBE),
    ("slash", 0xBF),
    ("backquote", 0xC0),
    ("grave", 0xC0),
    ("tilde", 0xC0),
    ("lbracket", 0xDB),
    ("rbracket", 0xDD),
    ("apostrophe", 0xDE),
    ("oemminus", 0xBD),
    ("oemplus", 0xBB),
    ("oemcomma", 0xBC),
    ("oemperiod", 0xBE),
    ("oemslash", 0xBF),
    ("oemgrave", 0xC0),
    ("oemsemicolon", 0xBA),
    ("oemquote", 0xDE),
    ("oembracketl", 0xDB),
    ("oembracketr", 0xDD),
    ("oembackslash", 0xDC),
];

pub fn vk_from_name(text: &str) -> Option<u32> {
    let n = normalize_key(text);
    if n.is_empty() {
        return None;
    }
    // Function keys F1..F24.
    if let Some(rest) = n.strip_prefix('f') {
        if !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()) {
            if let Ok(n) = rest.parse::<u32>() {
                if (1..=24).contains(&n) {
                    return Some(0x70 + n - 1);
                }
            }
        }
    }
    if n.len() == 1 {
        let c = n.as_bytes()[0];
        if c.is_ascii_lowercase() {
            return Some(c.to_ascii_uppercase() as u32);
        }
        if c.is_ascii_digit() {
            return Some(c as u32);
        }
    }
    for &(name, vk) in KEY_NAMES {
        if n == name {
            return Some(vk);
        }
    }
    // Also accept raw virtual-key numbers, decimal or 0x-prefixed hex.
    if let Some(hex) = n.strip_prefix("0x") {
        return u32::from_str_radix(hex, 16)
            .ok()
            .filter(|&v| v > 0 && v < 0xE0);
    }
    n.parse::<u32>().ok().filter(|&v| v > 0 && v < 0xE0)
}

pub fn vk_to_name(vk: u32) -> String {
    const TABLE: &[(u32, &str)] = &[
        (0x08, "Backspace"),
        (0x09, "Tab"),
        (0x0D, "Enter"),
        (0x13, "Pause"),
        (0x14, "CapsLock"),
        (0x1B, "Escape"),
        (0x20, "Space"),
        (0x21, "PgUp"),
        (0x22, "PgDn"),
        (0x23, "End"),
        (0x24, "Home"),
        (0x2D, "Insert"),
        (0x2E, "Delete"),
        (0x60, "Numpad0"),
        (0x61, "Numpad1"),
        (0x62, "Numpad2"),
        (0x63, "Numpad3"),
        (0x64, "Numpad4"),
        (0x65, "Numpad5"),
        (0x66, "Numpad6"),
        (0x67, "Numpad7"),
        (0x68, "Numpad8"),
        (0x69, "Numpad9"),
        (0x6A, "NumpadMultiply"),
        (0x6B, "NumpadAdd"),
        (0x6D, "NumpadSubtract"),
        (0x6E, "NumpadDecimal"),
        (0x6F, "NumpadDivide"),
        (0x70, "F1"),
        (0x71, "F2"),
        (0x72, "F3"),
        (0x73, "F4"),
        (0x74, "F5"),
        (0x75, "F6"),
        (0x76, "F7"),
        (0x77, "F8"),
        (0x78, "F9"),
        (0x79, "F10"),
        (0x7A, "F11"),
        (0x7B, "F12"),
        (0x90, "NumLock"),
        (0x91, "ScrollLock"),
        (0xA0, "LShift"),
        (0xA1, "RShift"),
        (0xA2, "LCtrl"),
        (0xA3, "RCtrl"),
        (0xA4, "LAlt"),
        (0xA5, "RAlt"),
        (0xBA, "Semicolon"),
        (0xBB, "Equal"),
        (0xBC, "Comma"),
        (0xBD, "Minus"),
        (0xBE, "Period"),
        (0xBF, "Slash"),
        (0xC0, "Backquote"),
        (0xDB, "LBracket"),
        (0xDC, "Backslash"),
        (0xDD, "RBracket"),
        (0xDE, "Quote"),
    ];
    if (0x41..=0x5A).contains(&vk) {
        return ((vk as u8) as char).to_string();
    }
    if (0x30..=0x39).contains(&vk) {
        return ((vk as u8) as char).to_string();
    }
    for &(v, name) in TABLE {
        if v == vk {
            return name.to_string();
        }
    }
    format!("0x{vk:02X}")
}

/// Keys that the macro itself needs for movement / walk / crouch tracking.
pub fn is_reserved_hotkey(vk: u32) -> bool {
    matches!(vk, 0x57 | 0x41 | 0x53 | 0x44 | 0xA0 | 0xA2 | 0xA3)
}

fn parse_bool(s: &str) -> Option<bool> {
    match s.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Some(true),
        "0" | "false" | "no" | "off" => Some(false),
        _ => None,
    }
}

/// Parse a base-10 integer and clamp it to `lo..=hi`; bool reports whether clamping happened.
fn parse_clamped(s: &str, lo: i64, hi: i64) -> Result<(u64, bool), std::num::ParseIntError> {
    let n = s.parse::<i64>()?;
    let c = n.clamp(lo, hi);
    Ok((c as u64, c != n))
}

impl Config {
    /// Canonical INI. Explanations are deliberately bilingual (English + 中文)
    /// regardless of interface language, so switching language only changes the
    /// \`language\` value and both native-language readers can understand the file.
    pub fn to_ini(&self) -> String {
        let mut s = String::new();
        macro_rules! bi {
            ($en:expr, $zh:expr) => {
                s.push_str($en);
                s.push_str("\r\n");
                s.push_str($zh);
                s.push_str("\r\n");
            };
        }
        bi!(
            "; cs2-counter-strafe configuration (UTF-8)",
            "; cs2-counter-strafe 配置文件（UTF-8）"
        );
        bi!("; Every comment is written in English and Chinese together. Changing the interface language below never removes either explanation.", "; 每条说明都同时保留英文和中文；切换下面的界面语言不会移除任何一种说明。");
        bi!("; After editing, choose Reload config or Reset config in the tray menu, or restart the app.", "; 修改后可在托盘菜单选择“重新加载配置”或“重置配置文件”，或重启程序。");
        bi!("; Booleans accept true / false (also 1/0, yes/no, on/off). Every key is optional; omitted keys use defaults.", "; 布尔值支持 true / false（也接受 1/0、yes/no、on/off）。所有键均可省略，省略时使用默认值。");
        s.push_str("\r\n");
        bi!("; Start with injection enabled.", "; 启动时启用宏。");
        s.push_str(&format!("enabled = {}\r\n", self.enabled));
        bi!("; Timing is always calculated automatically. Fixed duration / turning automatic calculation off is not available.", "; 时长始终按估速自动计算，不提供固定时长或关闭自动计算的选项。");
        bi!("; Held-speed group (u/s): choose in the tray the group matching your held weapon/item/scope or charge state; same-speed states share one group.", "; 当前手持速度分组（u/s）：在托盘选择与手中武器/道具/开镜或蓄力状态相同的一组，同速对象共用一组。");
        bi!("; This value is the saved manual/fallback group. Fresh installs and Reset config use 215 (AK-47 group) with the Balanced preset. While Auto detect & switch is on, fresh alive snapshots may temporarily select another runtime group without overwriting this fallback. Choosing a numeric group turns Auto detect & switch off and makes that group effective.", "; 此值是保存的手动/回退分组。首次运行和重置配置默认使用 215（AK-47 档）的均衡预设。“自动检测并切换”开启时，新鲜存活快照可临时切换到其他生效组，但不会覆盖此回退值；点选具体数字分组会关闭自动模式并让该组生效。");
        s.push_str(&format!("active_speed = {}\r\n", self.active_speed));
        bi!("; Per-group full-speed model baselines in ms (10-300). They are changed ONLY by selecting a group's Steady / Balanced / Agile preset; there is no manual tap tuning or hotkey. Actual tap still scales with estimated speed, walking and crouching.", "; 各组独立的满速基准毫秒（10-300）。只能为当前组选择 稳健 / 均衡 / 灵敏 预设；已移除手动调节与调 tap 热键。实际时长仍随估速、静步和下蹲自动缩放。");
        bi!("; Older/custom numeric values are still read for compatibility; Reset config restores every group to its formula-derived Balanced default.", "; 旧版或手改的数值仍为兼容而读取；重置配置会把所有组恢复为公式推导的均衡默认值。");
        for (i, g) in weapons::SPEED_GROUPS.iter().enumerate() {
            s.push_str(&format!(
                "; {} u/s | {} | {}\r\n",
                g.speed, g.label_en, g.label
            ));
            s.push_str(&format!("tap_{} = {}\r\n", g.speed, self.tap_ms[i]));
        }
        s.push_str("\r\n");
        bi!(
            "; Minimum physical direction-key hold before a trigger, anti-misfire (0-2000 ms).",
            "; 物理方向键至少按住多久才触发，防误触（0~2000 ms）。"
        );
        s.push_str(&format!("min_hold_ms = {}\r\n", self.min_hold_ms));
        bi!("; true = respond to a release only while the left mouse button (fire) is held; false = always.", "; true = 仅在按住鼠标左键（开火）期间响应松键；false = 始终响应。");
        s.push_str(&format!("fire_only = {}\r\n", self.fire_only));
        bi!("; true = hold-click semi-automatic weapons: while CS2 is the real foreground window, you are alive and the equipped GSI weapon is on the semi-auto whitelist (Glock, P2000, USP-S, Dual Berettas, P250, Five-SeveN, Tec-9, Desert Eagle, Nova, Sawed-Off, MAG-7), holding the physical left button emits repeated clicks at that weapon's nominal fire cycle. R8, CZ75-Auto, XM1014, Zeus, automatic weapons and unknown/offline weapons pass through normally. The macro enable switch and death/spectator pause still gate output. Off by default.", "; true = 半自动武器按住连发：仅当 CS2 真实位于前台、本人存活且 GSI 当前武器在明确白名单内（Glock、P2000、USP-S、双持贝瑞塔、P250、Five-SeveN、Tec-9、沙漠之鹰、Nova、Sawed-Off、MAG-7）时，按住物理左键会按该武器的标称开火周期自动重复点击。R8、CZ75-Auto、XM1014、Zeus、全自动武器及未知/离线武器保持原始输入。总开关与死亡/观战暂停仍然有效。默认关闭。");
        s.push_str(&format!("autofire_enabled = {}\r\n", self.autofire_enabled));
        bi!("; true = also write runtime messages to cs2-counter-strafe.log beside this file; the log stays local.", "; true = 同时把运行日志写入本文件旁的 cs2-counter-strafe.log；日志只保存在本地，不联网。");
        s.push_str(&format!("log_to_file = {}\r\n", self.log_to_file));
        bi!("; true = show tray / system notification balloons; false = silent, while errors are still written to the log.", "; true = 显示托盘/系统通知提示气泡；false = 不弹通知，错误仍写入日志。");
        s.push_str(&format!("notifications = {}\r\n", self.notifications));
        bi!("; Game State Integration (GSI): CS2 POSTs snapshots to http://127.0.0.1:36521/ only after you copy the bundled gamestate_integration_*.cfg into the game cfg folder and restart CS2. Loopback only; the macro never reads game memory or sends game input through GSI.", "; 游戏状态集成（GSI）：只有把随包提供的 gamestate_integration_*.cfg 复制到游戏 cfg 目录并重启 CS2 后，游戏才会向 http://127.0.0.1:36521/ 发送状态快照。仅本机回环；宏不读取游戏内存，也不通过 GSI 注入游戏输入。");
        bi!("; GSI auto-detect is the single switch inside the tray Held-speed group menu, labelled Auto detect & switch. gsi_auto_group = true follows the local ordinary held weapon while explicitly alive; false keeps the numeric manual group. The GSI receiver and local death/spectator pause are ALWAYS ON; older gsi_enabled and gsi_pause_on_death lines are ignored.", "; 托盘“手持速度分组”内只有一个 GSI 开关，显示为“自动检测并切换”。gsi_auto_group = true 时本人明确存活则按本地手持武器普通档自动选组；false 时使用数字手动分组。GSI 接收与本人死亡/观战暂停始终开启；旧 gsi_enabled、gsi_pause_on_death 键忽略。");
        bi!("; Only explicit playing + health>0 selects an automatic group. Local death/spectating pauses and releases macro-owned injections; a spectated target's health>0 or weapon is ignored; respawn resumes unless manually paused. Without fresh snapshots the saved active_speed is the fallback. Scoped AWP/G3SG1/SCAR-20/AUG/SG 553 and R8 charge are not reported by GSI: choose their numeric group to switch auto-detection off.", "; 只有明确 playing 且 health>0 才自动选组。本地死亡/观战会暂停并释放宏注入；观战对象的 health>0 或武器均被忽略；复活后恢复，但不覆盖手动暂停。没有新鲜快照时回退到保存的 active_speed。GSI 不报告 AWP/G3SG1/SCAR-20/AUG/SG 553 开镜或 R8 蓄力：请直接选择对应数字分组，此时自动检测关闭。");
        s.push_str(&format!("gsi_auto_group = {}\r\n\r\n", self.gsi_auto_group));
        bi!("; Interface language: en = English (default), zh = Simplified Chinese. Tray changes apply immediately and rewrite only values; comments stay bilingual.", "; 界面语言：en = English（默认），zh = 简体中文。托盘切换立即生效，重写时仅改设置值；本说明始终保持双语。");
        s.push_str(&format!("language = {}\r\n\r\n", self.language.code()));
        bi!("; Only ONE hotkey remains: enable / pause the macro. PgUp/PgDn and increase/decrease actions were removed.", "; 只保留一个快捷键：启用/暂停宏。PgUp/PgDn 及增减 tap 的动作已移除。");
        bi!("; Accepted names: RShift, F1-F12, Insert, Home, Numpad0, punctuation names, 0xNN, etc. W/A/S/D, left Shift and left/right Ctrl are reserved; invalid values restore RShift.", "; 可用名称：RShift、F1~F12、Insert、Home、Numpad0、标点键名、0xNN 等。W/A/S/D、左 Shift、左/右 Ctrl 保留不可用；无效值恢复为 RShift。");
        s.push_str(&format!(
            "hotkey_toggle = {}\r\n",
            vk_to_name(self.hotkey_toggle)
        ));
        s
    }

    /// Detect a valid language key so even parse diagnostics use the selected language.
    fn detect_language(text: &str) -> Option<Lang> {
        let mut found = None;
        for raw in text.lines() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
                continue;
            }
            let body = line.split(';').next().unwrap_or("").trim();
            let Some((k, v)) = body.split_once('=') else {
                continue;
            };
            if k.trim().eq_ignore_ascii_case("language") {
                found = Lang::parse(v.trim());
            }
        }
        found
    }

    /// Parse using the file's language for diagnostics (English when absent/invalid).
    pub fn parse_auto(text: &str) -> (Self, Vec<String>) {
        Self::parse_localized(text, Self::detect_language(text).unwrap_or_default())
    }

    /// Parse INI text with Chinese diagnostics (tests).
    #[cfg(test)]
    pub fn parse(text: &str) -> (Self, Vec<String>) {
        Self::parse_localized(text, Lang::Zh)
    }

    /// Parse INI text. Invalid fields fall back to defaults and are reported in warnings.
    fn parse_localized(text: &str, warn_lang: Lang) -> (Self, Vec<String>) {
        let zh = warn_lang == Lang::Zh;
        let mut map: BTreeMap<String, String> = BTreeMap::new();
        let mut warnings = Vec::new();
        for (idx, raw) in text.lines().enumerate() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
                continue;
            }
            let body = line.split(';').next().unwrap_or("").trim();
            let Some((k, v)) = body.split_once('=') else {
                warnings.push(if zh {
                    format!("第 {} 行无法解析，已忽略：{}", idx + 1, raw.trim())
                } else {
                    format!("Line {} cannot be parsed; ignored: {}", idx + 1, raw.trim())
                });
                continue;
            };
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim();
            if key.is_empty() {
                warnings.push(if zh {
                    format!("第 {} 行键名为空，已忽略", idx + 1)
                } else {
                    format!("Line {} has an empty key; ignored", idx + 1)
                });
                continue;
            }
            map.insert(key, val.to_string());
        }
        let mut cfg = Config::default();
        let mut notes: Vec<String> = Vec::new();
        let mut legacy_fixed_mode = false;
        let bad = |msg: String, notes: &mut Vec<String>| notes.push(msg);

        if let Some(v) = map.remove("enabled") {
            match parse_bool(&v) {
                Some(b) => cfg.enabled = b,
                None => bad(
                    if zh {
                        format!("enabled={v} 无效，使用默认 true")
                    } else {
                        format!("enabled={v} is invalid; using default true")
                    },
                    &mut warnings,
                ),
            }
        }
        if let Some(v) = map.remove("notifications") {
            match parse_bool(&v) {
                Some(b) => cfg.notifications = b,
                None => bad(
                    if zh {
                        format!("notifications={v} 无效，使用默认 true")
                    } else {
                        format!("notifications={v} is invalid; using default true")
                    },
                    &mut warnings,
                ),
            }
        }
        // One persisted switch selects automatic weapon detection. The GSI
        // receiver and death/spectator guard have no switch; ignore legacy keys
        // for those two silently and never emit them again.
        if let Some(v) = map.remove("gsi_auto_group") {
            match parse_bool(&v) {
                Some(b) => cfg.gsi_auto_group = b,
                None => bad(
                    if zh {
                        format!("gsi_auto_group={v} 无效，使用默认 true")
                    } else {
                        format!("gsi_auto_group={v} is invalid; using default true")
                    },
                    &mut warnings,
                ),
            }
        }
        for removed in ["gsi_enabled", "gsi_pause_on_death"] {
            map.remove(removed);
        }
        if let Some(v) = map.remove("language") {
            match Lang::parse(&v) {
                Some(lang) => cfg.language = lang,
                None => bad(
                    if zh {
                        format!("language={v} 无效，使用默认 en（English）")
                    } else {
                        format!("language={v} is invalid; using default en (English)")
                    },
                    &mut warnings,
                ),
            }
        }
        // v0.2 的 mode 已废弃：adaptive 是唯一模式，旧文件静默兼容；fixed 明确提示已被移除。
        if let Some(v) = map.remove("mode") {
            if !v.eq_ignore_ascii_case("adaptive") {
                legacy_fixed_mode = v.eq_ignore_ascii_case("fixed");
                bad(
                    if zh {
                        format!("mode={v} 已不再支持：时长始终自动计算，固定模式已移除")
                    } else {
                        format!("mode={v} is no longer supported: timing is always calculated automatically and fixed mode has been removed")
                    },
                    &mut warnings,
                );
            }
        }
        if let Some(v) = map.remove("active_speed") {
            match v.parse::<u16>().ok().and_then(weapons::group_for_speed) {
                Some(idx) => cfg.active_speed = weapons::SPEED_GROUPS[idx].speed,
                None => {
                    bad(
                        if zh {
                            format!("active_speed={v} 不是已知手持速度组，使用默认 250")
                        } else {
                            format!("active_speed={v} is not a known held-speed group; using default 250")
                        },
                        &mut warnings,
                    )
                }
            }
        }
        // v0.2 的全局 tap_ms 迁移为 250 u/s（刀/C4/Healthshot）组的基准，其他组用各自公式默认值。
        // 但旧 fixed 的 tap_ms 是“恒定保持时长”，语义不是自适应基准；忽略它，用公式默认值，
        // 避免把旧的固定 80 ms 错当自适应满速基准而刹不住。
        if let Some(v) = map.remove("tap_ms") {
            if !legacy_fixed_mode {
                match parse_clamped(&v, 10, 300) {
                    Ok((n, clamped)) => {
                        cfg.tap_ms[weapons::DEFAULT_GROUP] = n;
                        if clamped {
                            bad(
                                if zh {
                                    format!(
                                        "旧 tap_ms={v} 超出 10~300，已取 {n} 作为 250 u/s 组基准"
                                    )
                                } else {
                                    format!("Legacy tap_ms={v} is outside 10-300; using {n} as the 250 u/s group baseline")
                                },
                                &mut warnings,
                            );
                        }
                    }
                    Err(_) => bad(
                        if zh {
                            format!(
                                "旧 tap_ms={v} 不是整数，250 u/s 组使用默认 {}",
                                cfg.tap_ms[0]
                            )
                        } else {
                            format!("Legacy tap_ms={v} is not an integer; the 250 u/s group uses default {}", cfg.tap_ms[0])
                        },
                        &mut warnings,
                    ),
                }
            }
        }
        // 每组自己的键优先于旧全局 tap_ms。
        for (i, g) in weapons::SPEED_GROUPS.iter().enumerate() {
            let key = format!("tap_{}", g.speed);
            if let Some(v) = map.remove(&key) {
                match parse_clamped(&v, 10, 300) {
                    Ok((n, clamped)) => {
                        cfg.tap_ms[i] = n;
                        if clamped {
                            bad(
                                if zh {
                                    format!("{key}={v} 超出 10~300，已取 {n}")
                                } else {
                                    format!("{key}={v} is outside 10-300; clamped to {n}")
                                },
                                &mut warnings,
                            );
                        }
                    }
                    Err(_) => bad(
                        if zh {
                            format!("{key}={v} 不是整数，使用默认 {}", cfg.tap_ms[i])
                        } else {
                            format!(
                                "{key}={v} is not an integer; using default {}",
                                cfg.tap_ms[i]
                            )
                        },
                        &mut warnings,
                    ),
                }
            }
        }
        if let Some(v) = map.remove("min_hold_ms") {
            match v.parse::<i64>() {
                Ok(n) => {
                    let c = n.clamp(0, 2000);
                    if c != n {
                        bad(
                            if zh {
                                format!("min_hold_ms={n} 超出 0~2000，已取 {c}")
                            } else {
                                format!("min_hold_ms={n} is outside 0-2000; clamped to {c}")
                            },
                            &mut warnings,
                        );
                    }
                    cfg.min_hold_ms = c as u64;
                }
                Err(_) => bad(
                    if zh {
                        format!("min_hold_ms={v} 不是整数，使用默认 20")
                    } else {
                        format!("min_hold_ms={v} is not an integer; using default 20")
                    },
                    &mut warnings,
                ),
            }
        }
        if let Some(v) = map.remove("fire_only") {
            match parse_bool(&v) {
                Some(b) => cfg.fire_only = b,
                None => bad(
                    if zh {
                        format!("fire_only={v} 无效，使用默认 false")
                    } else {
                        format!("fire_only={v} is invalid; using default false")
                    },
                    &mut warnings,
                ),
            }
        }
        if let Some(v) = map.remove("autofire_enabled") {
            match parse_bool(&v) {
                Some(b) => cfg.autofire_enabled = b,
                None => bad(
                    if zh {
                        format!("autofire_enabled={v} 无效，使用默认 false")
                    } else {
                        format!("autofire_enabled={v} is invalid; using default false")
                    },
                    &mut warnings,
                ),
            }
        }
        if let Some(v) = map.remove("log_to_file") {
            match parse_bool(&v) {
                Some(b) => cfg.log_to_file = b,
                None => bad(
                    if zh {
                        format!("log_to_file={v} 无效，使用默认 false")
                    } else {
                        format!("log_to_file={v} is invalid; using default false")
                    },
                    &mut warnings,
                ),
            }
        }
        // v0.4 and earlier tuning controls were removed in v0.5.
        // Accept old files without errors, but ignore their values: presets are the only runtime tuning.
        map.remove("tap_step_ms");
        map.remove("hotkey_scope");
        map.remove("hotkey_increase");
        map.remove("hotkey_decrease");
        if let Some(v) = map.remove("hotkey_toggle") {
            match vk_from_name(&v) {
                Some(vk) if !is_reserved_hotkey(vk) => cfg.hotkey_toggle = vk,
                Some(_) => bad(
                    if zh {
                        format!("hotkey_toggle={v} 与移动/静步/下蹲按键冲突，已恢复默认 RShift")
                    } else {
                        format!("hotkey_toggle={v} conflicts with movement/walk/crouch keys; restoring default RShift")
                    },
                    &mut warnings,
                ),
                None => bad(
                    if zh {
                        format!("hotkey_toggle={v} 不是可识别的键名，已恢复默认 RShift")
                    } else {
                        format!("hotkey_toggle={v} is not a recognized key name; restoring default RShift")
                    },
                    &mut warnings,
                ),
            }
        }
        for k in map.keys() {
            notes.push(if zh {
                format!("未知配置项 {k}，已忽略")
            } else {
                format!("Unknown setting {k}; ignored")
            });
        }
        warnings.extend(notes);
        (cfg, warnings)
    }
}

pub fn exe_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|x| x.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Prefer a writable config beside the exe (portable mode); otherwise use %APPDATA%.
pub fn config_path() -> PathBuf {
    let local = exe_dir().join("cs2-counter-strafe.ini");
    if local.exists() {
        return local;
    }
    let writable = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&local)
        .is_ok();
    if writable {
        return local;
    }
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(exe_dir);
    let dir = base.join("cs2-counter-strafe");
    let _ = fs::create_dir_all(&dir);
    dir.join("config.ini")
}

pub fn log_path() -> PathBuf {
    config_path()
        .parent()
        .map(|d| d.join("cs2-counter-strafe.log"))
        .unwrap_or_else(|| exe_dir().join("cs2-counter-strafe.log"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_ak47_group_balanced_bilingual_and_roundtrip() {
        let cfg = Config::default();
        assert_eq!(cfg.active_speed, 215);
        assert_eq!(cfg.tap_ms[weapons::DEFAULT_ACTIVE_GROUP], 123);
        assert_eq!(cfg.tap_ms, weapons::DEFAULT_TAPS);
        assert_eq!(cfg.hotkey_toggle, DEFAULT_TOGGLE_VK);
        assert!(cfg.notifications && cfg.language == Lang::En);
        assert!(cfg.gsi_auto_group);
        assert!(!cfg.autofire_enabled);
        let text = cfg.to_ini();
        assert!(
            text.contains("仅本机回环")
                && text.contains("Loopback only")
                && text.contains("spectated target's health>0 or weapon is ignored")
        );
        assert!(
            text.contains("ALWAYS ON")
                && text.contains("始终开启")
                && text.contains("Auto detect & switch")
                && text.contains("自动检测并切换")
        );
        assert!(text.contains("\ngsi_auto_group = true"));
        assert!(text.contains("\nautofire_enabled = false"));
        for removed in ["\ngsi_enabled =", "\ngsi_pause_on_death ="] {
            assert!(
                !text.contains(removed),
                "permanent GSI key emitted: {removed}"
            );
        }
        assert!(text.contains("active_speed = 215"));
        assert!(text.contains("tap_215 = 123"));
        assert!(text.contains("tap_250 = 125"));
        assert!(text.contains("tap_100 = 105"));
        assert!(text.contains("hotkey_toggle = RShift"));
        // Every generated explanation is bilingual regardless of interface language.
        assert!(text.contains("Every comment is written in English and Chinese together."));
        assert!(text.contains("每条说明都同时保留英文和中文"));
        assert!(text.contains("Only ONE hotkey remains"));
        assert!(text.contains("只保留一个快捷键"));
        for removed in [
            "\ntap_step_ms =",
            "\nhotkey_increase =",
            "\nhotkey_decrease =",
            "\nhotkey_scope =",
            "\nmode =",
        ] {
            assert!(
                !text.contains(removed),
                "removed setting emitted: {removed}"
            );
        }
        let (back, warnings) = Config::parse(&text);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(back, cfg);
    }

    #[test]
    fn another_language_only_changes_values_not_bilingual_comments() {
        let zh = Config {
            language: Lang::Zh,
            notifications: false,
            gsi_auto_group: false,
            ..Config::default()
        };
        let en_text = Config::default().to_ini();
        let zh_text = zh.to_ini();
        let comments = |text: &str| -> Vec<String> {
            text.lines()
                .filter(|l| l.starts_with(';'))
                .map(str::to_string)
                .collect()
        };
        assert_eq!(
            comments(&en_text),
            comments(&zh_text),
            "切换语言不得移除任一种说明"
        );
        for text in [&en_text, &zh_text] {
            assert!(text.contains("Every comment is written in English and Chinese together."));
            assert!(text.contains("每条说明都同时保留英文和中文"));
            assert!(text.contains("English (default)") && text.contains("简体中文"));
            assert!(
                text.contains("All knives / C4 / Healthshot")
                    && text.contains("全部刀 / C4 / Healthshot")
            );
        }
        assert!(en_text.contains("language = en") && zh_text.contains("language = zh"));
        assert!(
            en_text.contains("notifications = true") && zh_text.contains("notifications = false")
        );
        let (back, w) = Config::parse_auto(&zh_text);
        assert!(w.is_empty(), "{w:?}");
        assert_eq!(back, zh);
        assert!(!zh_text.contains("\ngsi_enabled ="));
        assert!(!en_text.contains("\ngsi_enabled ="));
        assert!(
            en_text.contains("gsi_auto_group = true") && zh_text.contains("gsi_auto_group = false")
        );
    }

    #[test]
    fn gsi_auto_switch_roundtrips_while_permanent_guard_keys_are_ignored() {
        // v0.6.0 also exposed master/death switches. Only auto-detect is a real
        // switch now; receiver and death guard are always on and never emitted.
        let legacy = "enabled = true\nactive_speed = 200\ntap_200 = 122\nfire_only = true\nlanguage = en\ngsi_enabled = 0\ngsi_auto_group = off\ngsi_pause_on_death = no\n";
        let (back, w) = Config::parse(legacy);
        assert!(w.is_empty(), "{w:?}");
        assert_eq!(back.active_speed, 200);
        assert!(back.fire_only && back.enabled);
        assert!(
            !back.gsi_auto_group,
            "old auto-group false is the persisted manual mode"
        );
        let canonical = back.to_ini();
        for key in ["gsi_enabled", "gsi_pause_on_death"] {
            assert!(
                !canonical.contains(&format!("\n{key} =")),
                "permanent GSI guard must not gain a switch: {key}"
            );
        }
        assert!(canonical.contains("\ngsi_auto_group = false"));
        assert!(canonical.contains("ALWAYS ON") && canonical.contains("始终开启"));
        let (again, w) = Config::parse_auto(&canonical);
        assert!(w.is_empty(), "{w:?}");
        assert_eq!(again, back);
        let (again, w) = Config::parse_auto(
            "language = en\ngsi_enabled = maybe\ngsi_auto_group = \ngsi_pause_on_death = 2\n",
        );
        assert_eq!(w.len(), 1, "only invalid auto switch warns: {w:?}");
        assert!(
            again.gsi_auto_group,
            "invalid auto-detect value defaults true"
        );
        assert!(w[0].contains("using default true"));
    }

    #[test]
    fn custom_values_and_toggle_roundtrip_and_removed_tuning_is_ignored() {
        let text = "enabled = false\nactive_speed = 100\ntap_215 = 140\ntap_100 = 90\ntap_step_ms = 10\nmin_hold_ms = 35\nfire_only = true\nautofire_enabled = on\nhotkey_scope = global\nlog_to_file = true\nhotkey_toggle = F8\nhotkey_increase = NumpadAdd\nhotkey_decrease = insert\nlanguage = en\n";
        let (c, w) = Config::parse(text);
        assert!(w.is_empty(), "old tuning keys must migrate silently: {w:?}");
        assert!(!c.enabled && c.active_speed == 100);
        assert_eq!(c.tap_ms[weapons::group_for_speed(215).unwrap()], 140);
        assert_eq!(c.tap_ms[weapons::group_for_speed(100).unwrap()], 90);
        assert_eq!(c.tap_ms[weapons::group_for_speed(250).unwrap()], 125);
        assert_eq!(c.min_hold_ms, 35);
        assert!(c.fire_only && c.autofire_enabled && c.log_to_file);
        assert_eq!(c.hotkey_toggle, 0x77);
        let canonical = c.to_ini();
        assert!(!canonical.contains("hotkey_increase ="));
        let again = Config::parse(&canonical).0;
        assert_eq!(again, c, "canonical hotkey names must roundtrip");
    }

    #[test]
    fn punctuation_and_digit_hotkeys_roundtrip() {
        for vk in [
            0xBA, 0xBB, 0xBC, 0xBD, 0xBE, 0xBF, 0xC0, 0xDB, 0xDC, 0xDD, 0xDE, 0x30, 0x5A, 0x7B,
            0x6F,
        ] {
            let name = vk_to_name(vk);
            assert_eq!(vk_from_name(&name), Some(vk), "name={name}");
        }
    }

    #[test]
    fn legacy_adaptive_config_and_global_tap_migrate_silently() {
        let old = "enabled = true\nmode = adaptive\ntap_ms = 130\nhotkey_toggle = RShift\n";
        let (c, w) = Config::parse(old);
        assert!(w.is_empty(), "{w:?}");
        assert_eq!(c.tap_ms[weapons::DEFAULT_GROUP], 130);
        assert_eq!(c.tap_ms[1], weapons::DEFAULT_TAPS[1]);
        let (c, w) = Config::parse("tap_ms=130\ntap_250=140\n");
        assert!(w.is_empty(), "{w:?}");
        assert_eq!(c.tap_ms[0], 140);
    }

    #[test]
    fn fixed_mode_is_removed_and_never_offered() {
        let (c, w) = Config::parse("mode=fixed\ntap_ms=80\n");
        assert!(w.iter().any(|x| x.contains("时长始终自动计算")), "{w:?}");
        assert_eq!(c.tap_ms[0], 125);
        assert_eq!(c.active_speed, 215);
        let (c, _) = Config::parse("mode=fixed\ntap_ms=80\ntap_250=132\n");
        assert_eq!(c.tap_ms[0], 132);
        assert_eq!(c.active_speed, 215);
        let ini = c.to_ini();
        assert!(!ini.contains("\nmode ="));
        let (back, w) = Config::parse_auto(&ini);
        assert!(w.is_empty(), "{w:?}");
        assert_eq!(back, c);
    }

    #[test]
    fn notifications_and_language_parse_aliases() {
        let (c, w) = Config::parse_auto("language = zh-CN\nnotifications = false\n");
        assert!(w.is_empty(), "{w:?}");
        assert_eq!(c.language, Lang::Zh);
        assert!(!c.notifications);
        for raw in ["en", "EN-us", "english"] {
            assert_eq!(
                Config::parse_auto(&format!("language={raw}\n")).0.language,
                Lang::En
            );
        }
        for raw in ["zh", "ZH-cn", "中文"] {
            assert_eq!(
                Config::parse_auto(&format!("language={raw}\n")).0.language,
                Lang::Zh
            );
        }
    }

    #[test]
    fn invalid_new_settings_report_in_the_selected_language() {
        let (c, w) = Config::parse_auto("enabled = maybe\nnotifications = maybe\nlanguage = fr\n");
        assert!(c.notifications);
        assert_eq!(c.language, Lang::En);
        assert!(
            w.iter()
                .any(|x| x.contains("is invalid; using default true")),
            "{w:?}"
        );
        assert!(w.len() >= 3, "{w:?}");
        let (_, w) = Config::parse_auto("language = zh\nnotifications = maybe\n");
        assert!(w.iter().any(|x| x.contains("无效，使用默认 true")), "{w:?}");
    }

    #[test]
    fn bad_values_are_reported_and_clamped() {
        let (c, w) = Config::parse("tap_250=9999\ntap_215=nope\nactive_speed=999\ntap_step_ms=0\nmin_hold_ms=-3\nenabled=maybe\nmode=wat\nunknown_key=1\nnot a pair\n");
        assert_eq!(c.tap_ms[0], 300);
        assert_eq!(c.tap_ms[weapons::group_for_speed(215).unwrap()], 123);
        assert_eq!(c.active_speed, 215);
        assert_eq!(c.min_hold_ms, 0);
        assert!(c.enabled);
        assert_eq!(
            w.len(),
            8,
            "tap_step_ms is a silently ignored legacy key: {w:?}"
        );
    }

    #[test]
    fn bad_toggle_hotkeys_fall_back_to_rshift() {
        for bad in [
            "hotkey_toggle=W\n",
            "hotkey_toggle=LShift\n",
            "hotkey_toggle=NotAKey\n",
            "hotkey_toggle=RCtrl\n",
        ] {
            let (c, w) = Config::parse(bad);
            assert!(!w.is_empty(), "{bad}");
            assert_eq!(c.hotkey_toggle, DEFAULT_TOGGLE_VK, "{bad}");
        }
        let (c, w) = Config::parse("hotkey_toggle=F1\nhotkey_increase=F1\nhotkey_decrease=F1\n");
        assert!(w.is_empty(), "{w:?}");
        assert_eq!(c.hotkey_toggle, 0x70);
    }

    #[test]
    fn inline_comments_and_hash_lines_are_ignored() {
        let (c, w) = Config::parse(
            "# comment\n; comment\ntap_215 = 146 ; another preset\nenabled = true ; on\n",
        );
        assert!(w.is_empty(), "{w:?}");
        assert_eq!(c.tap_ms[weapons::group_for_speed(215).unwrap()], 146);
        assert!(c.enabled);
    }
}
