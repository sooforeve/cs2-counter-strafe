//! CS2 手持武器/道具的速度分组与公式推导的急停基准。
//!
//! 数据来源：`docs/movement-speed-research.md` 与 `docs/weapon_speeds.csv`。
//! `weapons.vdata` 的 `m_flMaxSpeed` 是直接上限（u/s），不是重量系数。
//! 这里只列实际可持有的运行速度状态；开镜、R8 蓄力是同一把武器的另一状态。

/// 一个同速组：组内所有武器、道具或武器状态共用一个速度上限和自适应力度。
#[derive(Clone, Copy, Debug)]
pub struct SpeedGroup {
    pub speed: u16,
    /// 托盘菜单用的简短中文列表。
    pub label: &'static str,
    /// 托盘菜单用的简短英文列表。
    pub label_en: &'static str,
}

impl SpeedGroup {
    pub fn localized_label(&self) -> &'static str {
        crate::i18n::tr(self.label_en, self.label)
    }
}

/// 按手持满速从高到低排列；同速的枪/道具/开镜或蓄力状态归为一组。
pub const SPEED_GROUPS: [SpeedGroup; SPEED_GROUP_COUNT] = [
    SpeedGroup {
        speed: 250,
        label: "全部刀 / C4 / Healthshot",
        label_en: "All knives / C4 / Healthshot",
    },
    SpeedGroup {
        speed: 245,
        label: "六种投掷物",
        label_en: "Six grenade types",
    },
    SpeedGroup {
        speed: 240,
        label: "多数手枪 / MAC-10 / MP9 / PP-Bizon",
        label_en: "Most pistols / MAC-10 / MP9 / PP-Bizon",
    },
    SpeedGroup {
        speed: 235,
        label: "MP5-SD",
        label_en: "MP5-SD",
    },
    SpeedGroup {
        speed: 230,
        label: "Desert Eagle / P90 / UMP-45 / SSG 08 / Zeus",
        label_en: "Desert Eagle / P90 / UMP-45 / SSG 08 / Zeus",
    },
    SpeedGroup {
        speed: 225,
        label: "M4A4 / M4A1-S / MAG-7",
        label_en: "M4A4 / M4A1-S / MAG-7",
    },
    SpeedGroup {
        speed: 220,
        label: "AUG / FAMAS / MP7 / Nova / R8常态",
        label_en: "AUG / FAMAS / MP7 / Nova / R8 normal",
    },
    SpeedGroup {
        speed: 215,
        label: "AK-47 / Galil / XM1014 / G3SG1、SCAR-20未开镜",
        label_en: "AK-47 / Galil / XM1014 / G3SG1, SCAR-20 unscoped",
    },
    SpeedGroup {
        speed: 210,
        label: "SG 553未开镜 / Sawed-Off",
        label_en: "SG 553 unscoped / Sawed-Off",
    },
    SpeedGroup {
        speed: 200,
        label: "AWP未开镜",
        label_en: "AWP unscoped",
    },
    SpeedGroup {
        speed: 195,
        label: "M249",
        label_en: "M249",
    },
    SpeedGroup {
        speed: 180,
        label: "R8蓄力（按住主攻击）",
        label_en: "R8 charge (hold primary attack)",
    },
    SpeedGroup {
        speed: 150,
        label: "Negev / AUG、SG 553开镜",
        label_en: "Negev / scoped AUG, SG 553",
    },
    SpeedGroup {
        speed: 120,
        label: "G3SG1、SCAR-20开镜",
        label_en: "Scoped G3SG1, SCAR-20",
    },
    SpeedGroup {
        speed: 100,
        label: "AWP开镜",
        label_en: "AWP scoped",
    },
];

pub const SPEED_GROUP_COUNT: usize = 15;
/// v0.2 迁移的旧全局 tap_ms 所属组：250 u/s（刀/C4/Healthshot）。
pub const DEFAULT_GROUP: usize = 0;
/// 首次运行/重置后的默认手持档：AK-47 所在的 215 u/s 组，使用均衡基准 123 ms。
pub const DEFAULT_ACTIVE_GROUP: usize = 7;

pub const PRESET_COUNT: usize = 3;
/// 托盘三档：稳健、均衡、灵敏。
pub const PRESET_NAMES: [&str; PRESET_COUNT] = ["稳健", "均衡", "灵敏"];
pub const PRESET_NAMES_EN: [&str; PRESET_COUNT] = ["Steady", "Balanced", "Agile"];

pub fn preset_name(preset: usize) -> &'static str {
    match preset {
        0 => crate::i18n::tr(PRESET_NAMES_EN[0], PRESET_NAMES[0]),
        1 => crate::i18n::tr(PRESET_NAMES_EN[1], PRESET_NAMES[1]),
        2 => crate::i18n::tr(PRESET_NAMES_EN[2], PRESET_NAMES[2]),
        _ => crate::i18n::tr("Custom", "自定义"),
    }
}
/// 相对模型满速反向刹停时长的标定余量（ms）：稳健多留、均衡沿用旧默认的约 +3 ms、灵敏少留。
/// 250 u/s 时模型值 121.82 ms，得到 145 / 125 / 105 ms，与 v0.2 的自适应三档一致。
pub const PRESET_MARGINS_MS: [f64; PRESET_COUNT] = [23.0, 3.0, -17.0];

/// 站立满速、无反修饰键时，按反向键从 V 刹到 0 的连续时间模型（毫秒）：
/// 摩擦 5.2、停速阈值 80、加速 5.5，反向加速与摩擦叠加。
/// 推导见 docs/movement-speed-research.md 第 4.2 节；这是理论值，运行期不再手动微调。
pub fn theoretical_brake_ms(speed: f64) -> f64 {
    let k = 5.5 * speed / 5.2;
    let t_high = ((speed + k) / (80.0 + k)).ln() / 5.2;
    let t_low = 80.0 / (416.0 + 5.5 * speed);
    (t_high + t_low) * 1000.0
}

/// 某速度组的一档预设力度（整数毫秒）。公式按组的速度分别计算，不是全局同一组数。
pub fn preset_tap_ms(group: usize, preset: usize) -> u64 {
    let g = SPEED_GROUPS
        .get(group)
        .unwrap_or(&SPEED_GROUPS[DEFAULT_GROUP]);
    let margin = PRESET_MARGINS_MS
        .get(preset)
        .copied()
        .unwrap_or(PRESET_MARGINS_MS[1]);
    (theoretical_brake_ms(g.speed as f64) + margin).round() as u64
}

/// 默认每组的均衡基准。
pub const DEFAULT_TAPS: [u64; SPEED_GROUP_COUNT] = [
    125, 125, 124, 124, 124, 124, 123, 123, 123, 122, 122, 120, 117, 111, 105,
];

/// 按 u/s 查组下标；配置只接受这些已知上限。
pub fn group_for_speed(speed: u16) -> Option<usize> {
    SPEED_GROUPS.iter().position(|g| g.speed == speed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn groups_are_strictly_descending_and_unique() {
        let mut seen = BTreeSet::new();
        for pair in SPEED_GROUPS.windows(2) {
            assert!(pair[0].speed > pair[1].speed);
        }
        for g in SPEED_GROUPS {
            assert!(seen.insert(g.speed));
        }
        assert_eq!(SPEED_GROUPS.len(), SPEED_GROUP_COUNT);
    }

    #[test]
    fn defaults_are_formula_derived_balanced_values() {
        for (i, g) in SPEED_GROUPS.iter().enumerate() {
            let expected = (theoretical_brake_ms(g.speed as f64) + 3.0).round() as u64;
            assert_eq!(DEFAULT_TAPS[i], expected, "{} u/s", g.speed);
            assert_eq!(preset_tap_ms(i, 1), expected);
            for p in 0..PRESET_COUNT {
                assert!((10..=300).contains(&preset_tap_ms(i, p)));
            }
            assert!(preset_tap_ms(i, 0) > preset_tap_ms(i, 1));
            assert!(preset_tap_ms(i, 1) > preset_tap_ms(i, 2));
        }
    }

    #[test]
    fn knife_presets_keep_reference_values_and_slower_groups_are_separate() {
        let knife = group_for_speed(250).unwrap();
        assert_eq!(preset_tap_ms(knife, 0), 145);
        assert_eq!(preset_tap_ms(knife, 1), 125);
        assert_eq!(preset_tap_ms(knife, 2), 105);
        let awp_scope = group_for_speed(100).unwrap();
        assert_eq!(preset_tap_ms(awp_scope, 0), 125);
        assert_eq!(preset_tap_ms(awp_scope, 1), 105);
        assert_eq!(preset_tap_ms(awp_scope, 2), 85);
        // 同速状态共用组：Negev 与开镜 AUG/SG 553 都是 150，落在同一个下标。
        assert_eq!(group_for_speed(150), Some(12));
        assert_eq!(SPEED_GROUPS[12].speed, 150);
        assert!(group_for_speed(151).is_none());
    }
}
