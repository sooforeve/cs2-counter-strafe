//! Native Win32 notification-area icon and popup menu (no external crates).

use super::*;
use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering::Relaxed};

type Hwnd = *mut c_void;
type Hicon = *mut c_void;
type Hmenu = *mut c_void;
type Atom = u16;

const WM_DESTROY: u32 = 0x0002;
const WM_CLOSE: u32 = 0x0010;
const WM_NULL: u32 = 0x0000;
const WM_RBUTTONUP: u32 = 0x0205;
const WM_LBUTTONDBLCLK: u32 = 0x0203;
const WM_CONTEXTMENU: u32 = 0x007B;
const WM_APP: u32 = 0x8000;
const WM_TRAY: u32 = WM_APP + 1;

const NIM_ADD: u32 = 0;
const NIM_MODIFY: u32 = 1;
const NIM_DELETE: u32 = 2;
const NIF_MESSAGE: u32 = 0x1;
const NIF_ICON: u32 = 0x2;
const NIF_TIP: u32 = 0x4;
const NIF_INFO: u32 = 0x10;
const NIIF_INFO: u32 = 0x1;
const NIIF_WARNING: u32 = 0x2;

const MF_STRING: u32 = 0x0;
const MF_GRAYED: u32 = 0x1;
const MF_CHECKED: u32 = 0x8;
const MF_POPUP: u32 = 0x10;
const MF_SEPARATOR: u32 = 0x800;
const TPM_RIGHTBUTTON: u32 = 0x2;
const TPM_RETURNCMD: u32 = 0x100;

const CMD_TOGGLE: u32 = 1001;
const CMD_FIRE_ONLY: u32 = 1002;
const CMD_PRESET_STEADY: u32 = 2001;
const CMD_PRESET_BALANCED: u32 = 2002;
const CMD_PRESET_AGILE: u32 = 2003;
const CMD_GROUP_BASE: u32 = 3000;
const CMD_OPEN_CONFIG: u32 = 1003;
const CMD_RELOAD_CONFIG: u32 = 1004;
const CMD_OPEN_LOG: u32 = 1005;
const CMD_ABOUT: u32 = 1006;
const CMD_EXIT: u32 = 1009;
const CMD_NOTIFICATIONS: u32 = 1010;
const CMD_LANG_EN: u32 = 1011;
const CMD_LANG_ZH: u32 = 1012;
const CMD_RESET_CONFIG: u32 = 1013;
const CMD_GSI_AUTO_DETECT: u32 = 1014;
const CMD_AUTOFIRE: u32 = 1015;

static HWND: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());
static ICON_ON: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());
static ICON_OFF: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());
static ADDED: AtomicBool = AtomicBool::new(false);

#[repr(C)]
struct WndClassExW {
    cb_size: u32,
    style: u32,
    lpfn_wndproc: Option<unsafe extern "system" fn(Hwnd, u32, WPARAM, LPARAM) -> LRESULT>,
    cb_cls_extra: i32,
    cb_wnd_extra: i32,
    h_instance: HINSTANCE,
    h_icon: Hicon,
    h_cursor: *mut c_void,
    hbr_background: *mut c_void,
    lpsz_menu_name: *const u16,
    lpsz_class_name: *const u16,
    h_icon_sm: Hicon,
}

#[repr(C)]
struct NotifyIconDataW {
    cb_size: u32,
    hwnd: Hwnd,
    u_id: u32,
    u_flags: u32,
    u_callback_message: u32,
    h_icon: Hicon,
    sz_tip: [u16; 128],
    dw_state: u32,
    dw_state_mask: u32,
    sz_info: [u16; 256],
    u_timeout_or_version: u32,
    sz_info_title: [u16; 64],
    dw_info_flags: u32,
    guid_item: [u8; 16],
    h_balloon_icon: Hicon,
}

#[link(name = "user32")]
extern "system" {
    fn RegisterClassExW(wc: *const WndClassExW) -> Atom;
    fn CreateWindowExW(
        ex_style: u32,
        class_name: *const u16,
        window_name: *const u16,
        style: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        parent: Hwnd,
        menu: Hmenu,
        instance: HINSTANCE,
        param: *mut c_void,
    ) -> Hwnd;
    fn DestroyWindow(hwnd: Hwnd) -> i32;
    fn PostQuitMessage(exit_code: i32);
    fn PostMessageW(hwnd: Hwnd, msg: u32, w: WPARAM, l: LPARAM) -> i32;
    fn LoadIconW(instance: HINSTANCE, name: *const u16) -> Hicon;
    fn CreatePopupMenu() -> Hmenu;
    fn AppendMenuW(menu: Hmenu, flags: u32, id: usize, text: *const u16) -> i32;
    fn TrackPopupMenuEx(
        menu: Hmenu,
        flags: u32,
        x: i32,
        y: i32,
        hwnd: Hwnd,
        param: *mut c_void,
    ) -> i32;
    fn DestroyMenu(menu: Hmenu) -> i32;
    fn GetCursorPos(pt: *mut Point) -> i32;
    fn SetForegroundWindow(hwnd: Hwnd) -> i32;
    fn MessageBoxW(hwnd: Hwnd, text: *const u16, caption: *const u16, flags: u32) -> i32;
}

#[link(name = "kernel32")]
extern "system" {
    fn GetModuleHandleW(name: *const u16) -> HINSTANCE;
    fn GetLastError() -> u32;
}

#[link(name = "shell32")]
extern "system" {
    fn Shell_NotifyIconW(message: u32, data: *const NotifyIconDataW) -> i32;
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn copy_wide(dst: &mut [u16], s: &str) {
    dst.fill(0);
    for (i, u) in s
        .encode_utf16()
        .take(dst.len().saturating_sub(1))
        .enumerate()
    {
        dst[i] = u;
    }
}

fn base_nid(hwnd: Hwnd) -> NotifyIconDataW {
    let mut nid: NotifyIconDataW = unsafe { std::mem::zeroed() };
    nid.cb_size = std::mem::size_of::<NotifyIconDataW>() as u32;
    nid.hwnd = hwnd;
    nid.u_id = 1;
    nid
}
/// The leading speed/mode shown by the tray tooltip. While Auto detect &
/// switch is ON the numeric u/s must be replaced by the localized word "自动".
fn speed_mode_label(auto_mode: bool, speed: u16, zh: bool) -> String {
    if auto_mode {
        if zh {
            "自动".to_string()
        } else {
            "Auto".to_string()
        }
    } else if zh {
        format!("{speed}u/s")
    } else {
        format!("{speed} u/s")
    }
}

fn status_text() -> String {
    let enabled = ENABLED.load(Relaxed);
    let group = super::active_group_index();
    let speed = super::weapons::SPEED_GROUPS[group].speed;
    let tap = super::GROUP_TAP_MS[group].load(Relaxed);
    let any = ANY_FOREGROUND.load(Relaxed);
    let gsi_paused = GSI_PAUSED.load(Relaxed);
    // Show the mode selected by the switch, not a transient numeric group:
    // automatic mode replaces the leading "215 u/s" with "自动" / "Auto".
    let auto_mode = super::GSI_AUTO_DETECT.load(Relaxed);
    let zh = i18n::is_zh();
    let mode = speed_mode_label(auto_mode, speed, zh);
    if zh {
        if !enabled {
            format!("CS2急停宏 · 已暂停（右击托盘启用）｜{mode} · {tap}ms")
        } else if gsi_paused {
            format!("CS2急停宏 · GSI死亡/观战暂停，待复活｜{mode} · {tap}ms")
        } else if any {
            format!("CS2急停宏 · 测试模式运行中｜{mode} · {tap}ms")
        } else if auto_mode {
            format!("CS2急停宏 · 自动检测并切换已开启｜{mode} · {tap}ms")
        } else if CS2_PID.load(Relaxed) != 0 {
            format!("CS2急停宏 · 已启用，已检测到 cs2.exe｜{mode} · {tap}ms")
        } else {
            format!("CS2急停宏 · 已启用，等待 cs2.exe｜{mode} · {tap}ms")
        }
    } else {
        if !enabled {
            format!("CS2 Strafe · Paused (right-click tray to enable) | {mode} · {tap} ms")
        } else if gsi_paused {
            format!("CS2 Strafe · GSI death/spectator pause, awaiting respawn | {mode} · {tap} ms")
        } else if any {
            format!("CS2 Strafe · Test mode | {mode} · {tap} ms")
        } else if auto_mode {
            format!("CS2 Strafe · Auto detect & switch ON | {mode} · {tap} ms")
        } else if CS2_PID.load(Relaxed) != 0 {
            format!("CS2 Strafe · Enabled, cs2.exe detected | {mode} · {tap} ms")
        } else {
            format!("CS2 Strafe · Enabled, waiting for cs2.exe | {mode} · {tap} ms")
        }
    }
}

/// Refresh icon and tooltip from the current atomic state. Safe from any thread.
pub fn refresh() {
    if !ADDED.load(Relaxed) {
        return;
    }
    let hwnd = HWND.load(Relaxed);
    if hwnd.is_null() {
        return;
    }
    let mut nid = base_nid(hwnd);
    nid.u_flags = NIF_TIP | NIF_ICON;
    // Effective injection uses the colored icon; death hold and manual pause gray it.
    nid.h_icon = if ENABLED.load(Relaxed) && !GSI_PAUSED.load(Relaxed) {
        ICON_ON.load(Relaxed)
    } else {
        ICON_OFF.load(Relaxed)
    };
    copy_wide(&mut nid.sz_tip, &status_text());
    unsafe {
        Shell_NotifyIconW(NIM_MODIFY, &nid);
    }
}

pub fn notify(title: &str, body: &str, warning: bool) {
    if !super::NOTIFICATIONS.load(Relaxed) || !ADDED.load(Relaxed) {
        return;
    }
    let hwnd = HWND.load(Relaxed);
    if hwnd.is_null() {
        return;
    }
    let mut nid = base_nid(hwnd);
    nid.u_flags = NIF_INFO;
    copy_wide(&mut nid.sz_info_title, title);
    copy_wide(&mut nid.sz_info, body);
    nid.u_timeout_or_version = 5000;
    nid.dw_info_flags = if warning { NIIF_WARNING } else { NIIF_INFO };
    unsafe {
        Shell_NotifyIconW(NIM_MODIFY, &nid);
    }
}

pub fn init() -> bool {
    unsafe {
        let instance = GetModuleHandleW(ptr::null());
        // MAKEINTRESOURCEW: low-word integer IDs represented as pointer values.
        let mut on = LoadIconW(instance, ptr::without_provenance::<u16>(1));
        if on.is_null() {
            on = LoadIconW(ptr::null_mut(), ptr::without_provenance::<u16>(32512));
        }
        // Resource ID 2 is the gray paused icon embedded by assets/app.rc.
        let mut off = LoadIconW(instance, ptr::without_provenance::<u16>(2));
        if off.is_null() {
            off = on;
        }
        ICON_ON.store(on, Relaxed);
        ICON_OFF.store(off, Relaxed);

        let class = wide("Cs2CounterStrafeTrayWindow");
        let title = wide("cs2-counter-strafe");
        let wc = WndClassExW {
            cb_size: std::mem::size_of::<WndClassExW>() as u32,
            style: 0,
            lpfn_wndproc: Some(wndproc),
            cb_cls_extra: 0,
            cb_wnd_extra: 0,
            h_instance: instance,
            h_icon: on,
            h_cursor: ptr::null_mut(),
            hbr_background: ptr::null_mut(),
            lpsz_menu_name: ptr::null(),
            lpsz_class_name: class.as_ptr(),
            h_icon_sm: on,
        };
        let atom = RegisterClassExW(&wc);
        if atom == 0 && GetLastError() != 1410 {
            return false;
        }
        let hwnd = CreateWindowExW(
            0,
            class.as_ptr(),
            title.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            ptr::null_mut(),
            ptr::null_mut(),
            instance,
            ptr::null_mut(),
        );
        if hwnd.is_null() {
            return false;
        }
        HWND.store(hwnd, Relaxed);

        let mut nid = base_nid(hwnd);
        nid.u_flags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        nid.u_callback_message = WM_TRAY;
        nid.h_icon = on;
        copy_wide(&mut nid.sz_tip, &status_text());
        if Shell_NotifyIconW(NIM_ADD, &nid) == 0 {
            return false;
        }
        ADDED.store(true, Relaxed);
        refresh();
        true
    }
}

pub fn remove_icon() {
    if ADDED.swap(false, Relaxed) {
        let hwnd = HWND.load(Relaxed);
        if !hwnd.is_null() {
            let nid = base_nid(hwnd);
            unsafe {
                Shell_NotifyIconW(NIM_DELETE, &nid);
            }
        }
    }
}

fn append(menu: Hmenu, flags: u32, id: usize, text: &str) {
    let w = wide(text);
    unsafe {
        AppendMenuW(menu, flags, id, w.as_ptr());
    }
}

fn show_menu(hwnd: Hwnd) {
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        let zh = i18n::is_zh();
        let checked = |on: bool| MF_STRING | if on { MF_CHECKED } else { 0 };
        append(menu, MF_STRING | MF_GRAYED, 0, &status_text());
        append(menu, MF_SEPARATOR, 0, "");
        let toggle_label = if ENABLED.load(Relaxed) {
            tr(
                "Pause macro (restore normal input)",
                "暂停宏（恢复默认输入）",
            )
        } else {
            tr("Enable macro", "启用宏")
        };
        append(
            menu,
            MF_STRING,
            CMD_TOGGLE as usize,
            &format!("{toggle_label}\t{}", hotkey_label()),
        );
        append(
            menu,
            checked(FIRE_ONLY.load(Relaxed)),
            CMD_FIRE_ONLY as usize,
            tr(
                "Trigger only while firing (hold left mouse button)",
                "仅开火时触发（按住鼠标左键）",
            ),
        );
        append(
            menu,
            checked(super::AUTOFIRE_ENABLED.load(Relaxed)),
            CMD_AUTOFIRE as usize,
            tr(
                "Hold-click semi-auto weapons (hold left mouse button)",
                "半自动武器按住连发（按住鼠标左键）",
            ),
        );
        append(
            menu,
            checked(super::NOTIFICATIONS.load(Relaxed)),
            CMD_NOTIFICATIONS as usize,
            tr("System notification hints", "系统通知提示"),
        );

        // GSI telemetry/death guard stay permanently on. The one GSI switch is
        // inside Held-speed group below, labelled Auto detect & switch.
        let langs = CreatePopupMenu();
        if !langs.is_null() {
            append(langs, checked(!zh), CMD_LANG_EN as usize, "English");
            append(langs, checked(zh), CMD_LANG_ZH as usize, "中文");
            append(langs, MF_SEPARATOR, 0, "");
            append(
                langs,
                MF_STRING | MF_GRAYED,
                0,
                tr("Applies immediately and is saved", "立即生效并保存到配置"),
            );
            append(
                menu,
                MF_POPUP,
                langs as usize,
                tr("Interface language / 界面语言", "界面语言 / Language"),
            );
        }
        append(menu, MF_SEPARATOR, 0, "");

        // 手持速度分组：顶部是唯一的 GSI 开关“自动检测并切换”，下面是数字手动组。
        // 自动开启时勾选自动项，不再同时勾选运行时临时命中的数字组；关闭时只勾选手动回退组。
        let active = super::active_group_index();
        let auto_mode = super::GSI_AUTO_DETECT.load(Relaxed);
        let groups = CreatePopupMenu();
        if !groups.is_null() {
            append(
                groups,
                MF_STRING | if auto_mode { MF_CHECKED } else { 0 },
                CMD_GSI_AUTO_DETECT as usize,
                tr("Auto detect & switch", "自动检测并切换"),
            );
            append(groups, MF_SEPARATOR, 0, "");
            let manual = super::MANUAL_GROUP
                .load(Relaxed)
                .min(super::weapons::SPEED_GROUP_COUNT - 1);
            for (idx, g) in super::weapons::SPEED_GROUPS.iter().enumerate() {
                let flags = MF_STRING
                    | if !auto_mode && idx == manual {
                        MF_CHECKED
                    } else {
                        0
                    };
                append(
                    groups,
                    flags,
                    CMD_GROUP_BASE as usize + idx,
                    &format!("{} u/s · {}", g.speed, g.localized_label()),
                );
            }
            append(groups, MF_SEPARATOR, 0, "");
            append(
                groups,
                MF_STRING | MF_GRAYED,
                0,
                tr(
                    "Auto detect & switch follows the alive local held weapon; choosing a numeric group turns it off. Death/spectator pause stays always on.",
                    "“自动检测并切换”按本人存活时的手持武器选普通档；选择数字分组会关闭自动并固定使用该组。死亡/观战暂停始终开启。",
                ),
            );
            let speed = super::weapons::SPEED_GROUPS[active].speed;
            let title = if auto_mode {
                tr("Held-speed group (Auto)", "当前手持速度分组（自动）").to_string()
            } else if zh {
                format!("当前手持速度分组（{speed} u/s）")
            } else {
                format!("Held-speed group ({speed} u/s)")
            };
            append(menu, MF_POPUP, groups as usize, &title);
        }

        // 力度预设：标题显示当前组基准毫秒；子项只显示毫秒。
        // 之前标题只写当前速度组的 u/s，容易被误读成预设值本身是速度。
        let cur = super::GROUP_TAP_MS[active].load(Relaxed);
        let sub = CreatePopupMenu();
        if !sub.is_null() {
            for (idx, id) in [
                (0usize, CMD_PRESET_STEADY),
                (1, CMD_PRESET_BALANCED),
                (2, CMD_PRESET_AGILE),
            ] {
                let ms = super::tap_for_preset(active, idx);
                let flags = MF_STRING | if cur == ms { MF_CHECKED } else { 0 };
                append(
                    sub,
                    flags,
                    id as usize,
                    &if zh {
                        format!("{}（满速基准 {ms} ms）", super::weapons::preset_name(idx))
                    } else {
                        format!(
                            "{} (full-speed base {ms} ms)",
                            super::weapons::preset_name(idx)
                        )
                    },
                );
            }
            append(sub, MF_SEPARATOR, 0, "");
            append(
                sub,
                MF_STRING | MF_GRAYED,
                0,
                tr(
                    "Derived from this group's speed formula; manual tap tuning was removed. Switching presets changes this group only.",
                    "按当前组速度公式推导；已取消手动微调。选择预设只改当前组。",
                ),
            );
            append(
                menu,
                MF_POPUP,
                sub as usize,
                &if zh {
                    format!("急停力度预设（当前组基准 {cur} ms）")
                } else {
                    format!("Force presets (current group base: {cur} ms)")
                },
            );
        }
        append(menu, MF_SEPARATOR, 0, "");
        append(
            menu,
            MF_STRING,
            CMD_OPEN_CONFIG as usize,
            tr(
                "Open config file (settings / toggle hotkey)...",
                "打开配置文件（设置 / 开关热键）…",
            ),
        );
        append(
            menu,
            MF_STRING,
            CMD_RELOAD_CONFIG as usize,
            tr("Reload config", "重新加载配置"),
        );
        append(
            menu,
            MF_STRING,
            CMD_RESET_CONFIG as usize,
            tr("Reset config to defaults...", "重置配置文件为默认值…"),
        );
        append(
            menu,
            MF_STRING,
            CMD_OPEN_LOG as usize,
            tr("View runtime log", "查看运行日志"),
        );
        append(
            menu,
            MF_STRING,
            CMD_ABOUT as usize,
            tr("About / Help", "关于 / 使用说明"),
        );
        append(menu, MF_SEPARATOR, 0, "");
        append(menu, MF_STRING, CMD_EXIT as usize, tr("Exit", "退出"));
        let mut pt = Point { x: 0, y: 0 };
        GetCursorPos(&mut pt);
        SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenuEx(
            menu,
            TPM_RIGHTBUTTON | TPM_RETURNCMD,
            pt.x,
            pt.y,
            hwnd,
            ptr::null_mut(),
        );
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(menu);
        if cmd != 0 {
            handle_command(hwnd, cmd as u32);
        }
    }
}

fn hotkey_label() -> String {
    config::vk_to_name(super::TOGGLE_VK.load(Relaxed))
}

fn handle_command(hwnd: Hwnd, cmd: u32) {
    if (CMD_GROUP_BASE..CMD_GROUP_BASE + super::weapons::SPEED_GROUP_COUNT as u32).contains(&cmd) {
        super::select_speed_group((cmd - CMD_GROUP_BASE) as usize);
        return;
    }
    match cmd {
        CMD_TOGGLE => super::toggle_enabled(!ENABLED.load(Relaxed)),
        CMD_FIRE_ONLY => super::set_fire_only(!FIRE_ONLY.load(Relaxed)),
        CMD_AUTOFIRE => {
            super::set_autofire_enabled(!super::AUTOFIRE_ENABLED.load(Relaxed));
        }
        CMD_NOTIFICATIONS => super::set_notifications(!super::NOTIFICATIONS.load(Relaxed)),
        CMD_GSI_AUTO_DETECT => super::set_gsi_auto_detect(!super::GSI_AUTO_DETECT.load(Relaxed)),
        CMD_LANG_EN => super::set_language(i18n::Lang::En),
        CMD_LANG_ZH => super::set_language(i18n::Lang::Zh),
        CMD_PRESET_STEADY => super::apply_tap_preset(0),
        CMD_PRESET_BALANCED => super::apply_tap_preset(1),
        CMD_PRESET_AGILE => super::apply_tap_preset(2),
        CMD_OPEN_CONFIG => super::open_config_file(),
        CMD_RELOAD_CONFIG => super::reload_config(),
        CMD_RESET_CONFIG => confirm_reset(hwnd),
        CMD_OPEN_LOG => super::open_log_file(),
        CMD_ABOUT => show_about(hwnd),
        CMD_EXIT => {
            super::stop_autofire_output();
            super::release_all_injected();
            remove_icon();
            unsafe {
                PostMessageW(hwnd, WM_CLOSE, 0, 0);
            }
        }
        _ => {}
    }
}

fn confirm_reset(hwnd: Hwnd) {
    let zh = i18n::is_zh();
    let text = if zh {
        "要把配置文件重置为默认值吗？\n\n• 默认手持档：AK-47 的 215 u/s 组，均衡预设（满速基准 123 ms）\n• 所有其他速度组恢复各自公式推导的均衡预设\n• 界面语言恢复 English，系统通知恢复开启\n• 启用、仅开火、半自动按住连发（默认关闭）、日志、最短按住时长和热键恢复默认\n• 手持速度分组顶部的“自动检测并切换”恢复开启（默认自动），手动回退组恢复为 AK-47 215 u/s；GSI 接收与本人死亡/观战自动暂停仍永久开启，不受该开关影响\n\n当前各组数值与其他自定义设置会被覆盖。"
    } else {
        "Reset the configuration to defaults?\n\n• Default held-speed group: AK-47, 215 u/s, Balanced preset (full-speed baseline 123 ms)\n• Every other speed group returns to its formula-derived Balanced preset\n• Interface language returns to English; notifications return to ON\n• Enabled state, fire-only, semi-auto hold-click (OFF by default), logging, minimum hold and hotkey return to defaults\n• Auto detect & switch at the top of Held-speed group returns to ON (automatic by default) and the manual fallback returns to AK-47 215 u/s; the GSI receiver and local death/spectator auto-pause stay permanently on regardless of that switch\n\nCurrent per-group values and other custom settings will be overwritten."
    };
    let title = tr("Reset configuration", "重置配置文件");
    let t = wide(text);
    let c = wide(title);
    let answer = unsafe { MessageBoxW(hwnd, t.as_ptr(), c.as_ptr(), 0x0000_0024) };
    if answer == 6 {
        super::reset_config_to_defaults();
    }
}

fn show_about(hwnd: Hwnd) {
    let toggle = hotkey_label();
    let zh = i18n::is_zh();
    let text = if zh {
        format!(
            "CS2 急停宏 v{}\n\n快捷键：只有 {toggle} 启用/暂停（可在配置的 hotkey_toggle 修改）；双击托盘图标等效。PgUp/PgDn 增减 tap 和手动微调已移除。\n\n时长按估速自动计算：默认 AK-47 的 215 u/s 档、均衡预设。右键“当前手持速度分组”选择与手中武器/道具/开镜或蓄力状态相同的一组，同速共用；每组只能选稳健/均衡/灵敏三档，各组选择独立保存。“急停力度预设”父项显示当前组毫秒基准，子项显示三档毫秒值。\n\n“重置配置文件为默认值…”会恢复 AK-47 215 档均衡、所有组均衡、English、通知开启、“自动检测并切换”恢复开启（默认自动）及默认热键/其他选项；GSI 接收与死亡/观战暂停始终开启。\n\nGSI：把发行包 gsi 目录中的 gamestate_integration_cs2_counter_strafe.cfg 复制到 CS2 的 game\\csgo\\cfg 后重启游戏。宏只监听 127.0.0.1:36521 的游戏状态，不读内存、不通过 GSI 输入。本人 playing 且 health>0 才自动选组；本地死亡或 spectating 时自动暂停并释放注入，观战对象 health>0 或其武器不会解除暂停或改变分组。复活后恢复，但不会覆盖用户的手动暂停。“当前手持速度分组”菜单顶部只有一个 GSI 开关“自动检测并切换”：开启时托盘最上方的 u/s 显示为“自动”，本人明确 playing 且 health>0 时按手持武器普通档自动选组；点选任意数字分组会关闭自动并立即固定使用该组，自动模式下再点一次“自动检测并切换”也会关闭并恢复已保存的手动组。GSI 接收与本人死亡/观战暂停始终开启，不受该开关影响；本地死亡/观战释放宏注入并暂停，观战对象 health>0 或武器不解除暂停、不改变分组；复活后恢复，但不覆盖用户手动暂停。AWP/AUG/G3SG1 等开镜或 R8 蓄力不在 GSI 中：请直接选择对应数字分组，此时自动检测关闭。\n\n“半自动武器按住连发”（autofire_enabled，默认关闭）只替换白名单半自动武器的物理左键：手枪 Glock、P2000、USP-S、双持贝瑞塔、P250、Five-SeveN、Tec-9、沙漠之鹰；霰弹枪 Nova、Sawed-Off、MAG-7。R8、CZ75-Auto、XM1014、Zeus、全自动武器及未知/离线武器保持原样。须总开关启用、CS2 真实前台、本机 GSI 明确为存活且当前武器在白名单内；托盘/购买界面等系统光标可见时放行。按住后按各武器标称开火周期脉冲点击，松开、暂停、死亡/观战、切到非白名单武器或失焦立即停止；暂停/死亡期间不自动恢复，须重新按下。单发脉冲会逐发触发 autoexec 中绑定到 mouse1 的按下/抬起效果（如 +sens_fire）；此功能不改写游戏 cfg。\n\n配置说明始终同时为英文和中文；切换界面语言只改 language 值。\n\n提醒：Valve 官方服务器会检测输入自动化并可能踢出对局；完美世界竞技平台规则将鼠标宏列为作弊。请自行评估账号风险。",
            env!("CARGO_PKG_VERSION")
        )
    } else {
        format!(
            "CS2 Strafe v{}\n\nHotkey: only {toggle} enables/pauses (edit hotkey_toggle in the config); double-clicking the tray icon is equivalent. PgUp/PgDn timing shortcuts and manual tap tuning were removed.\n\nTiming is calculated automatically from estimated speed. Fresh defaults: AK-47 215 u/s group, Balanced preset. Right-click > Held-speed group and pick the group matching your held weapon/item/scope or charge state; same-speed states share one group. Each group only offers Steady, Balanced and Agile presets, stored independently. The Force presets parent shows the current millisecond baseline and each child shows its preset in ms.\n\nReset config to defaults restores AK-47 215 Balanced, Balanced for every group, English UI, notifications ON, Auto detect & switch ON (default) and default hotkey/options; the GSI receiver and death/spectator pause stay permanently on.\n\nGSI: copy gsi\\gamestate_integration_cs2_counter_strafe.cfg from the release package into CS2's game\\csgo\\cfg and restart the game. The macro only receives game snapshots on 127.0.0.1:36521; it does not read memory or inject through GSI. Only explicit playing + health>0 (the local first-person view) drives auto-group. Local death or spectating releases taps and pauses injection even if the spectated target has health>0; that target's health/weapon never resume input or change groups. Respawn restores according to your manual switch, never overriding a manual pause. The only GSI switch is Auto detect & switch at the top of the Held-speed group menu: when ON, the leading speed in the tray tooltip reads Auto and the alive local player's ordinary held weapon selects the group automatically. Choosing any numeric group turns auto off and applies that manual group immediately; clicking Auto detect & switch again while it is ON also turns auto off and restores the saved manual group. The GSI receiver and local death/spectator pause stay permanently ON regardless of this switch. Local death/spectating releases macro injections and pauses; the spectated target's health>0 or weapon cannot resume input or change groups; respawn resumes unless you manually paused. Scoped AWP/AUG/G3SG1 etc. and R8 charge are not reported by GSI: choose their numeric group, which turns auto off.\n\nSemi-auto hold-click (autofire_enabled, OFF by default) replaces physical left-button input only for the whitelist: pistols Glock, P2000, USP-S, Dual Berettas, P250, Five-SeveN, Tec-9, Desert Eagle; shotguns Nova, Sawed-Off, MAG-7. R8, CZ75-Auto, XM1014, Zeus, automatic weapons and unknown/offline weapons pass through untouched. It requires the master switch, the real CS2 foreground window and fresh local GSI explicitly showing the live player with a whitelisted weapon; clicks pass through whenever the system cursor is visible, such as buy/tray UIs. Holding left emits per-weapon nominal-cycle trigger pulses; release, pause, death/spectating, a non-whitelist weapon or focus loss stops output immediately, and pause/death never auto-resumes on the old hold. Each pulse triggers mouse1 press/release effects in autoexec (for example +sens_fire); this feature does not rewrite game cfg files.\n\nConfig explanations always include both English and Chinese. Switching the interface language only changes the language value.\n\nThe model tracks Left Shift walk and Ctrl crouch and scales the reverse tap with estimated speed. Diagonal-to-straight releases do not trigger; a full counter is injected only when the last movement key is released.\n\nReminder: Valve official servers detect input automation and may kick you; Perfect World Arena rules classify mouse macros as cheating. Assess your account risk yourself.",
            env!("CARGO_PKG_VERSION")
        )
    };
    let t = wide(&text);
    let c = wide(tr("About CS2 Strafe", "关于 CS2 急停宏"));
    unsafe {
        MessageBoxW(hwnd, t.as_ptr(), c.as_ptr(), 0x40);
    }
}

unsafe extern "system" fn wndproc(
    hwnd: Hwnd,
    msg: u32,
    w_param: WPARAM,
    l_param: LPARAM,
) -> LRESULT {
    match msg {
        WM_TRAY => {
            let event = l_param as u32;
            if event == WM_RBUTTONUP || event == WM_CONTEXTMENU {
                show_menu(hwnd);
            } else if event == WM_LBUTTONDBLCLK {
                super::toggle_enabled(!ENABLED.load(Relaxed));
            }
            0
        }
        WM_CLOSE => {
            unsafe { DestroyWindow(hwnd) };
            0
        }
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, w_param, l_param) },
    }
}

#[link(name = "user32")]
extern "system" {
    fn DefWindowProcW(hwnd: Hwnd, msg: u32, w_param: WPARAM, l_param: LPARAM) -> LRESULT;
}

#[cfg(target_pointer_width = "64")]
const _: () = {
    assert!(std::mem::size_of::<NotifyIconDataW>() == 976);
};

#[cfg(test)]
mod tests {
    use super::speed_mode_label;

    #[test]
    fn auto_mode_replaces_numeric_speed_with_localized_auto_label() {
        // The mode switch, not a transient detected group, controls the tooltip.
        assert_eq!(speed_mode_label(true, 215, true), "自动");
        assert_eq!(speed_mode_label(true, 200, true), "自动");
        assert_eq!(speed_mode_label(true, 215, false), "Auto");
        assert_eq!(speed_mode_label(true, 200, false), "Auto");
    }

    #[test]
    fn manual_mode_keeps_the_numeric_speed_label() {
        assert_eq!(speed_mode_label(false, 235, true), "235u/s");
        assert_eq!(speed_mode_label(false, 235, false), "235 u/s");
    }
}
