//! CS2 急停宏（Windows 专用，零第三方依赖）
//!
//! 原理：用低级键盘钩子（WH_KEYBOARD_LL）监听物理键盘事件。
//! 当 cs2.exe 位于前台、且物理方向键全部松开（角色即将停下）时：
//!   1) 取这次停下前完整的方向键组合，把移动向量取反得到反方向组合；
//!      单键：W->S、A->D、S->W、D->A；
//!      斜向：W+D->S+A、W+A->S+D、S+D->W+A、S+A->W+D；
//!      只松开斜向中的一根（如 W+A -> W）时角色仍在移动，不注入任何键；
//!      斜向两键先后松开且间隔在合并窗口内，则只在最后一键松开时按完整斜向补反向；
//!   2) 立即用 SendInput 同时注入整组反方向键（扫描码）；
//!   3) 自适应保持一段时间后同时注入抬起（自适应始终开启，没有固定模式）：
//!      用 CS2 的加速/摩擦模型持续估算当前速度，松开时反推“刚好把估速刹到 0”
//!      所需的保持时长；低速短按、满速长按，避免低速被推回去。模型跟踪左 Shift
//!      静步（×0.52）和 Ctrl 下蹲（×0.34），并按当前手持速度组的上限计算。
//!
//! 武器/道具按手持满速分组（见 weapons.rs）：同速共用一项基准力度。250/245/...
//! 各组默认值由各自速度代入满速反向刹停公式推导；默认 AK-47 的 215 组均衡档。
//! 力度只能按当前组选择稳健/均衡/灵敏预设，不提供手动微调或增减 tap 热键。
//!
//! 默认且唯一的快捷键 RShift 启用/暂停；可在配置文件修改 hotkey_toggle（见 config.rs）。
//! 自己注入的按键带 LLKHF_INJECTED 标志，会被钩子忽略，所以不会递归触发。
//!
//! 用法：cs2-counter-strafe.exe [any] [console] [no-tray]
//!       默认以 Windows GUI 子系统运行，创建托盘图标，不显示命令行窗口。
//!       配置默认保存在 exe 同目录的 cs2-counter-strafe.ini（只读时回退 %APPDATA%）。
//!       console（或 --console）附着/新建控制台输出日志；托盘菜单可打开配置、重载配置、查看日志、退出。
//!       仅开火时触发、热键作用域、是否写日志等均在配置文件中设置。

#![cfg(windows)]
// 默认不分配控制台窗口；带 console 参数时在运行时 AttachConsole / AllocConsole
#![windows_subsystem = "windows"]
// Win32 句柄类型沿用原生命名（HHOOK/HWND 等），便于与平台文档对照。
#![allow(clippy::upper_case_acronyms)]

mod config;
mod gsi;
mod i18n;
mod tray;
mod weapons;

use i18n::{tr, Lang};
use std::ffi::c_void;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;
use std::ptr;
use std::sync::atomic::{
    AtomicBool, AtomicU32, AtomicU64, AtomicU8, AtomicUsize, Ordering::Relaxed,
};
use std::sync::{Condvar, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

/// 是否为 console 模式：只有参数里带 console 才为 true。
static LOG_ENABLED: AtomicBool = AtomicBool::new(false);
/// 是否把同样的日志追加写入本地文件（默认关闭，不联网）。
static FILE_LOG_ENABLED: AtomicBool = AtomicBool::new(false);
static CONFIG_PATH: OnceLock<PathBuf> = OnceLock::new();
static START_TIME: OnceLock<Instant> = OnceLock::new();

fn write_log_line(msg: &str) {
    let console = LOG_ENABLED.load(Relaxed);
    let file = FILE_LOG_ENABLED.load(Relaxed);
    if console {
        println!("{msg}");
        let _ = std::io::stdout().flush();
    }
    if file {
        let path = config::log_path();
        // Keep the log small: rotate once when it exceeds about 1 MiB.
        if let Ok(meta) = std::fs::metadata(&path) {
            if meta.len() > 1_048_576 {
                let old = path.with_extension("log.old");
                let _ = std::fs::rename(&path, &old);
            }
        }
        if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&path) {
            let _ = writeln!(f, "{msg}");
        }
    }
}

/// 统一日志：有 console 时打印，同时在开启文件日志时落盘；默认 GUI 模式保持静默。
macro_rules! logln {
    ($($arg:tt)*) => {{
        $crate::write_log_line(&format!($($arg)*));
    }};
}

/// 错误日志同样遵循 console / 文件日志开关。
macro_rules! logerr {
    ($($arg:tt)*) => {{
        $crate::write_log_line(&format!("[错误] {}", format_args!($($arg)*)));
    }};
}

type HHOOK = *mut c_void;
type HINSTANCE = *mut c_void;
type HWND = *mut c_void;
type HANDLE = *mut c_void;
type WPARAM = usize;
type LPARAM = isize;
type LRESULT = isize;

const WH_KEYBOARD_LL: i32 = 13;
const WH_MOUSE_LL: i32 = 14;
const HC_ACTION: i32 = 0;
const WM_KEYDOWN: u32 = 0x0100;
const WM_KEYUP: u32 = 0x0101;
const WM_SYSKEYDOWN: u32 = 0x0104;
const WM_SYSKEYUP: u32 = 0x0105;

const LLKHF_INJECTED: u32 = 0x10;
const LLKHF_LOWER_IL_INJECTED: u32 = 0x02;

const WM_LBUTTONDOWN: u32 = 0x0201;
const WM_LBUTTONUP: u32 = 0x0202;
const LLMHF_INJECTED: u32 = 0x01;
const LLMHF_LOWER_IL_INJECTED: u32 = 0x02;

const INPUT_MOUSE: u32 = 0;
const INPUT_KEYBOARD: u32 = 1;
const KEYEVENTF_KEYUP: u32 = 0x0002;
const KEYEVENTF_SCANCODE: u32 = 0x0008;
const MOUSEEVENTF_LEFTDOWN: u32 = 0x0002;
const MOUSEEVENTF_LEFTUP: u32 = 0x0004;
const CURSOR_SHOWING: u32 = 0x0000_0001;
/// Long enough to span at least one game frame, short enough never to reach the
/// next semi-auto trigger in our whitelist.
const AUTOFIRE_PULSE_MS: u64 = 15;

const VK_LBUTTON: i32 = 0x01; // 鼠标左键（仅开火触发模式用）
const VK_LSHIFT: u32 = 0xA0; // 左 Shift：静步（+walk）
const VK_LCONTROL: u32 = 0xA2; // 左 Ctrl：下蹲（+duck）
const VK_RCONTROL: u32 = 0xA3; // 右 Ctrl：下蹲（+duck）

/// 每个同速组自己的“当前组满速基准 tap”（估速达到该组上限时反向键的保持时长）。
/// 低速时再按模型反推的刹停时长相对该组满速基准缩短；只能通过该组三档预设设置。
const DEFAULT_TAP_MS: u64 = weapons::DEFAULT_TAPS[weapons::DEFAULT_GROUP];
const DEFAULT_MIN_HOLD_MS: u64 = 20;
const TAP_MIN_MS: u64 = 10;
const TAP_MAX_MS: u64 = 300;

/// CS2 默认地面移动参数（社区常用默认值）。
const SV_ACCELERATE: f64 = 5.5;
const SV_FRICTION: f64 = 5.2;
const SV_STOPSPEED: f64 = 80.0;
/// 静步（左 Shift）×0.52、下蹲（Ctrl）×0.34 的速度倍率，作用于当前手持速度组的 V。
/// 以刀250为例静步130、蹲走85；AK215则111.8/73.1。两者同时按住时取更低的下蹲结果，不叠乘。
const WALK_SPEED_MULT: f64 = 0.52;
const DUCK_SPEED_MULT: f64 = 0.34;

// State.mods 的位定义
const MOD_WALK_LSHIFT: u8 = 1 << 0;
const MOD_CROUCH_LCTRL: u8 = 1 << 1;
const MOD_CROUCH_RCTRL: u8 = 1 << 2;
const MOD_CROUCH_ANY: u8 = MOD_CROUCH_LCTRL | MOD_CROUCH_RCTRL;

/// 速度估算器的积分步长：在 64 tick 的时间粒度上再细分一倍，减小刹停越过 0 时的量化误差
const ESTIMATOR_STEP: f64 = 1.0 / 128.0;
/// 自适应结果的下限：再低速也保留一个最短反方向点按
const MIN_ADAPTIVE_TAP_MS: f64 = 10.0;

/// 组合松键合并窗口下限：斜向急停时两根手指不会在同一微秒抬起，
/// 窗口内的后续松开事件视为同一次急停，不再重复触发。
/// 实际窗口 = max(COMBO_WINDOW_MS, 当前组基准 tap)，保证不短于反向键按住时间。
const COMBO_WINDOW_MS: u64 = 80;

const TH32CS_SNAPPROCESS: u32 = 0x0000_0002;

#[repr(C)]
struct KbdLlHookStruct {
    vk_code: u32,
    scan_code: u32,
    flags: u32,
    time: u32,
    dw_extra_info: usize,
}

#[repr(C)]
struct MsllHookStruct {
    pt: Point,
    mouse_data: u32,
    flags: u32,
    time: u32,
    dw_extra_info: usize,
}

#[repr(C)]
struct Point {
    x: i32,
    y: i32,
}

#[repr(C)]
struct CursorInfo {
    cb_size: u32,
    flags: u32,
    h_cursor: *mut c_void,
    pt_screen_pos: Point,
}

#[repr(C)]
struct Msg {
    hwnd: HWND,
    message: u32,
    w_param: WPARAM,
    l_param: LPARAM,
    time: u32,
    pt: Point,
    l_private: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct KeyboardInput {
    w_vk: u16,
    w_scan: u16,
    dw_flags: u32,
    time: u32,
    dw_extra_info: usize,
}

/// 仅用于撑大 INPUT 联合体到与 Win32 一致的大小（x64: 32 字节）。
#[repr(C)]
#[derive(Clone, Copy)]
struct MouseInput {
    dx: i32,
    dy: i32,
    mouse_data: u32,
    dw_flags: u32,
    time: u32,
    dw_extra_info: usize,
}

#[repr(C)]
union InputUnion {
    ki: KeyboardInput,
    _mi: MouseInput,
}

#[repr(C)]
struct Input {
    kind: u32,
    u: InputUnion,
}

// 与 Win32 ABI 对齐的编译期校验（x64）
#[cfg(target_pointer_width = "64")]
const _: () = {
    assert!(std::mem::size_of::<Input>() == 40);
    assert!(std::mem::size_of::<KbdLlHookStruct>() == 24);
    assert!(std::mem::size_of::<MsllHookStruct>() == 32);
};

#[link(name = "user32")]
extern "system" {
    fn SetWindowsHookExW(
        id_hook: i32,
        lpfn: Option<unsafe extern "system" fn(i32, WPARAM, LPARAM) -> LRESULT>,
        hmod: HINSTANCE,
        thread_id: u32,
    ) -> HHOOK;
    fn CallNextHookEx(hhk: HHOOK, n_code: i32, w_param: WPARAM, l_param: LPARAM) -> LRESULT;
    fn UnhookWindowsHookEx(hhk: HHOOK) -> i32;
    fn GetMessageW(lp_msg: *mut Msg, hwnd: HWND, min: u32, max: u32) -> i32;
    fn SendInput(count: u32, inputs: *const Input, cb_size: i32) -> u32;
    fn GetForegroundWindow() -> HWND;
    fn GetWindowThreadProcessId(hwnd: HWND, pid: *mut u32) -> u32;
    fn GetAsyncKeyState(vk: i32) -> i16;
    fn GetCursorInfo(info: *mut CursorInfo) -> i32;
    fn DispatchMessageW(msg: *const Msg) -> LRESULT;
    fn MessageBoxW(hwnd: HWND, text: *const u16, caption: *const u16, flags: u32) -> i32;
}

#[link(name = "kernel32")]
extern "system" {
    fn GetModuleHandleW(name: *const u16) -> HINSTANCE;
    fn GetLastError() -> u32;
    fn CreateMutexW(attributes: *const c_void, initial_owner: i32, name: *const u16) -> HANDLE;
    fn CloseHandle(handle: HANDLE) -> i32;
    fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> HANDLE;
    fn Process32FirstW(snapshot: HANDLE, entry: *mut ProcessEntry32W) -> i32;
    fn Process32NextW(snapshot: HANDLE, entry: *mut ProcessEntry32W) -> i32;
    // —— 仅 console 模式使用：附着/创建控制台并接管标准输出 ——
    fn AttachConsole(process_id: u32) -> i32;
    fn AllocConsole() -> i32;
    fn GetStdHandle(std_handle: u32) -> HANDLE;
    fn SetStdHandle(std_handle: u32, handle: HANDLE) -> i32;
    fn CreateFileW(
        name: *const u16,
        desired_access: u32,
        share_mode: u32,
        security_attributes: *const c_void,
        creation_disposition: u32,
        flags_and_attributes: u32,
        template_file: HANDLE,
    ) -> HANDLE;
}

const STD_OUTPUT_HANDLE: u32 = 0xFFFF_FFF5; // -11
const STD_ERROR_HANDLE: u32 = 0xFFFF_FFF4; // -12
const ATTACH_PARENT_PROCESS: u32 = 0xFFFF_FFFF;
const GENERIC_READ: u32 = 0x8000_0000;
const GENERIC_WRITE: u32 = 0x4000_0000;
const FILE_SHARE_READ: u32 = 0x0000_0001;
const FILE_SHARE_WRITE: u32 = 0x0000_0002;
const OPEN_EXISTING: u32 = 3;

/// console 模式专用：附着到启动它的终端；没有终端（双击/快捷方式）则新开一个控制台窗口。
/// 已被重定向的 stdout/stderr（管道或文件）保持原样，方便 `> log.txt` 抓输出。
fn open_console() {
    unsafe {
        if AttachConsole(ATTACH_PARENT_PROCESS) == 0 {
            let _ = AllocConsole();
        }
        // CONOUT$ + NUL 结尾
        let mut name: Vec<u16> = "CONOUT$".encode_utf16().collect();
        name.push(0);
        let conout = CreateFileW(
            name.as_ptr(),
            GENERIC_READ | GENERIC_WRITE,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            ptr::null(),
            OPEN_EXISTING,
            0,
            ptr::null_mut(),
        );
        if conout.is_null() || conout == (-1isize as HANDLE) {
            return;
        }
        for which in [STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
            let current = GetStdHandle(which);
            if current.is_null() || current == (-1isize as HANDLE) {
                SetStdHandle(which, conout);
            }
        }
    }
}

// 1ms 计时器精度，消除默认 ~15.6ms 睡眠粒度造成的抬起过冲。
#[link(name = "winmm")]
extern "system" {
    fn timeBeginPeriod(period: u32) -> u32;
    fn timeEndPeriod(period: u32) -> u32;
}

#[repr(C)]
struct ProcessEntry32W {
    dw_size: u32,
    cnt_usage: u32,
    th32_process_id: u32,
    th32_default_heap_id: usize,
    th32_module_id: u32,
    cnt_threads: u32,
    th32_parent_process_id: u32,
    pc_pri_class_base: i32,
    dw_flags: u32,
    sz_exe_file: [u16; 260],
}

#[cfg(target_pointer_width = "64")]
const _: () = {
    assert!(std::mem::size_of::<ProcessEntry32W>() == 568);
};

/// W / A / S / D；索引异或 2 即反方向（0<->2, 1<->3）。
struct KeyDef {
    vk: u32,
    scan: u16,
}

const KEYS: [KeyDef; 4] = [
    KeyDef {
        vk: 0x57,
        scan: 0x11,
    }, // W -> S
    KeyDef {
        vk: 0x41,
        scan: 0x1E,
    }, // A -> D
    KeyDef {
        vk: 0x53,
        scan: 0x1F,
    }, // S -> W
    KeyDef {
        vk: 0x44,
        scan: 0x20,
    }, // D -> A
];

struct State {
    /// 每个方向键本次物理按下的起始时间
    held_since: [Option<Instant>; 4],
    /// 物理按住的键位掩码
    phys_down: u8,
    /// 由本宏注入并仍处于按下状态的键位掩码
    tap_held: u8,
    /// 最近一次物理松开的时刻；用于把斜向两键的先后松开合并成一次完整反向
    last_release: Option<Instant>,
    /// 本次停下过程中已松开的方向键组合（仅在 last_release 仍在合并窗口内时有效）
    released_combo: u8,
    /// 速度估算器的状态：估计的水平速度（u/s），vx 向右为正，vy 向前为正
    vx: f64,
    vy: f64,
    /// 上次把速度估算推进到的时刻
    last_est: Option<Instant>,
    /// 影响速度上限的物理修饰键状态（左 Shift 静步、Ctrl 下蹲），位定义见 MOD_*
    mods: u8,
}

static STATE: Mutex<State> = Mutex::new(State {
    held_since: [None, None, None, None],
    phys_down: 0,
    tap_held: 0,
    last_release: None,
    released_combo: 0,
    vx: 0.0,
    vy: 0.0,
    last_est: None,
    mods: 0,
});

static ENABLED: AtomicBool = AtomicBool::new(true);
/// Effective held-speed group used by the estimator and trigger. GSI may select it
/// automatically without touching the saved manual fallback or the INI.
static ACTIVE_GROUP: AtomicUsize = AtomicUsize::new(weapons::DEFAULT_ACTIVE_GROUP);
/// User's saved manual choice; restored when GSI is offline/inactive/unknown.
static MANUAL_GROUP: AtomicUsize = AtomicUsize::new(weapons::DEFAULT_ACTIVE_GROUP);
/// The single GSI switch shown inside tray > Held-speed group as
/// "自动检测并切换 / Auto detect & switch". true = follow the local held weapon's
/// ordinary group; false = keep the numeric manual group effective.
static GSI_AUTO_DETECT: AtomicBool = AtomicBool::new(true);
/// GSI telemetry and local death/spectator guarding are always on. They are
/// deliberately layered separately from ENABLED: automatic death pause must
/// never overwrite the user's manual pause preference.
/// True only while the local player's own GSI view is dead or spectating.
static GSI_PAUSED: AtomicBool = AtomicBool::new(false);
/// True while ACTIVE_GROUP is currently supplied by GSI rather than MANUAL_GROUP.
static GSI_AUTO_ACTIVE: AtomicBool = AtomicBool::new(false);
static GSI_ONLINE: AtomicBool = AtomicBool::new(false);
/// 0 = inactive/unknown, 1 = local playing with health>0, 2 = local dead/spectating.
static GSI_PRESENCE: AtomicU8 = AtomicU8::new(0);
static GSI_LAST_WEAPON: Mutex<String> = Mutex::new(String::new());
/// Guarded trigger-to-trigger period for the currently held, explicitly alive
/// local weapon; 0 means no recognised semi-auto autofire cadence.
static GSI_AUTOFIRE_INTERVAL_MS: AtomicU64 = AtomicU64::new(0);
/// 每个同速组独立的满速基准毫秒；相同速度的武器/道具共用一个原子。
static GROUP_TAP_MS: [AtomicU64; weapons::SPEED_GROUP_COUNT] =
    [const { AtomicU64::new(DEFAULT_TAP_MS) }; weapons::SPEED_GROUP_COUNT];
static MIN_HOLD_MS: AtomicU64 = AtomicU64::new(DEFAULT_MIN_HOLD_MS);
/// true=只在按住鼠标左键时响应，默认 false（保持原有行为）。
static FIRE_ONLY: AtomicBool = AtomicBool::new(false);
/// Tray/config switch for hold-click on the explicit semi-auto whitelist.
static AUTOFIRE_ENABLED: AtomicBool = AtomicBool::new(false);
/// Set only after both WH_MOUSE_LL and its pulse worker are ready.
static AUTOFIRE_HOOK_READY: AtomicBool = AtomicBool::new(false);
static AUTOFIRE_SHUTDOWN: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy)]
struct AutofireState {
    /// The physical left-down was swallowed; the software owns left output
    /// until the matching physical left-up. This stays true even after abort.
    owned: bool,
    /// This hold may still emit pulses. Cleared by release, pause, death,
    /// weapon change, foreground loss or config reload and never re-armed
    /// until a fresh physical left-down.
    engaged: bool,
    injected_down: bool,
    release_at: Option<Instant>,
    next_press: Option<Instant>,
}

static AUTOFIRE_STATE: Mutex<AutofireState> = Mutex::new(AutofireState {
    owned: false,
    engaged: false,
    injected_down: false,
    release_at: None,
    next_press: None,
});
static AUTOFIRE_WAKE: Condvar = Condvar::new();
/// true=显示托盘/系统通知气泡；false=静默（日志仍照常记录）。默认开启。
static NOTIFICATIONS: AtomicBool = AtomicBool::new(true);
/// 唯一可配置快捷键：启用/暂停的虚拟键码与按下去重状态。
static TOGGLE_VK: AtomicU32 = AtomicU32::new(config::DEFAULT_TOGGLE_VK);
static TOGGLE_HELD: AtomicBool = AtomicBool::new(false);
static CONFIG_REVISION: AtomicU64 = AtomicU64::new(0);

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn show_message(title: &str, text: &str, error: bool) {
    let t = wide(text);
    let c = wide(title);
    let flags = if error { 0x10u32 } else { 0x40u32 };
    unsafe {
        MessageBoxW(ptr::null_mut(), t.as_ptr(), c.as_ptr(), flags);
    }
}

/// Snapshot all live settings into the serializable configuration.
fn current_config() -> config::Config {
    config::Config {
        enabled: ENABLED.load(Relaxed),
        active_speed: weapons::SPEED_GROUPS[MANUAL_GROUP.load(Relaxed)].speed,
        tap_ms: std::array::from_fn(|i| GROUP_TAP_MS[i].load(Relaxed)),
        min_hold_ms: MIN_HOLD_MS.load(Relaxed),
        fire_only: FIRE_ONLY.load(Relaxed),
        autofire_enabled: AUTOFIRE_ENABLED.load(Relaxed),
        log_to_file: FILE_LOG_ENABLED.load(Relaxed),
        hotkey_toggle: TOGGLE_VK.load(Relaxed),
        notifications: NOTIFICATIONS.load(Relaxed),
        language: i18n::current(),
        gsi_auto_group: GSI_AUTO_DETECT.load(Relaxed),
    }
}

fn apply_config(cfg: &config::Config) {
    ENABLED.store(cfg.enabled, Relaxed);
    let group = weapons::group_for_speed(cfg.active_speed).unwrap_or(weapons::DEFAULT_ACTIVE_GROUP);
    MANUAL_GROUP.store(group, Relaxed);
    ACTIVE_GROUP.store(group, Relaxed);
    // A reload starts from the saved manual fallback; the next fresh valid
    // packet re-applies live selection only if the auto-detect switch is on.
    // Automatic selection is never saved as the manual group.
    GSI_AUTO_DETECT.store(cfg.gsi_auto_group, Relaxed);
    GSI_AUTO_ACTIVE.store(false, Relaxed);
    // Reloading/reset must not briefly reopen injection while the local player is
    // still dead. Preserve only a fresh death gate; stale telemetry clears it and
    // its motion. GSI and the death guard have no off switch.
    let fresh = gsi::packet_age_ms().is_some_and(|age| age <= gsi::STALE_MS);
    let keep_pause = GSI_ONLINE.load(Relaxed) && fresh && GSI_PRESENCE.load(Relaxed) == 2;
    if GSI_PAUSED.swap(keep_pause, Relaxed) && !keep_pause {
        clear_gsi_motion();
    }
    for (i, ms) in cfg.tap_ms.iter().enumerate() {
        GROUP_TAP_MS[i].store(*ms, Relaxed);
    }
    MIN_HOLD_MS.store(cfg.min_hold_ms, Relaxed);
    FIRE_ONLY.store(cfg.fire_only, Relaxed);
    AUTOFIRE_ENABLED.store(cfg.autofire_enabled, Relaxed);
    // Reload/reset is a new session: lift any synthetic button still down and
    // abandon the current hold. The hook keeps swallowing the old physical
    // left button until its release, so reload can never double-fire.
    abort_autofire_hold();
    NOTIFICATIONS.store(cfg.notifications, Relaxed);
    i18n::set(cfg.language);
    FILE_LOG_ENABLED.store(cfg.log_to_file, Relaxed);
    TOGGLE_VK.store(cfg.hotkey_toggle, Relaxed);
    TOGGLE_HELD.store(false, Relaxed);
    CONFIG_REVISION.fetch_add(1, Relaxed);
}

/// 当前组的速度上限 V（u/s）与它的基准毫秒。
fn active_group_index() -> usize {
    ACTIVE_GROUP.load(Relaxed)
}

fn group_speed(index: usize) -> f64 {
    weapons::SPEED_GROUPS[index].speed as f64
}

fn active_tap_ms() -> u64 {
    GROUP_TAP_MS[active_group_index()].load(Relaxed)
}

/// 切换当前组时把估算器的速度限制到新组上限；升高上限则保留现有估速继续加速。
/// 组的实际速度改变由用户选择/配置重载触发，不假装读取了游戏内存。
fn clamp_estimator_to_active_group() {
    if let Ok(mut st) = STATE.lock() {
        clamp_estimator_state(&mut st);
    }
}

fn clamp_estimator_state(st: &mut State) {
    st.last_est = Some(Instant::now());
    let cap = wishspeed_for(st.mods);
    let speed = (st.vx * st.vx + st.vy * st.vy).sqrt();
    if speed > cap && speed > 0.0 {
        let scale = cap / speed;
        st.vx *= scale;
        st.vy *= scale;
    }
}

/// A GSI death/spectator gate is layered ABOVE the user's ENABLED preference.
/// Both must allow input; resurrection only clears the GSI layer.
fn gsi_gate_open() -> bool {
    !GSI_PAUSED.load(Relaxed)
}

/// Drop momentum and partial-release history when entering/leaving a GSI pause.
/// Physical key ownership and modifier state stay accurate. A direction key held
/// through death has no trigger start time, so it must be pressed afresh after
/// respawn; releasing the stale hold cannot inject or join an old combo.
fn discard_motion_for_gsi_pause(st: &mut State, now: Instant) {
    st.vx = 0.0;
    st.vy = 0.0;
    st.last_est = Some(now);
    st.last_release = None;
    st.released_combo = 0;
    for (i, slot) in st.held_since.iter_mut().enumerate() {
        if st.phys_down & (1u8 << i) != 0 {
            *slot = None;
        }
    }
}

fn clear_gsi_motion() {
    if let Ok(mut st) = STATE.lock() {
        discard_motion_for_gsi_pause(&mut st, Instant::now());
    }
}

/// Enter GSI auto-pause: atomically revoke the gate, release only macro-owned
/// direction keys (never a key the user is physically holding), then clear the
/// estimator. Safe to call repeatedly; only a real transition is logged.
fn suspend_for_gsi_pause() {
    // The software may own the left button during a death/spectator packet:
    // lift its synthetic press immediately and keep the old physical hold
    // swallowed until release. A respawn must not resume firing by itself.
    abort_autofire_hold();
    let now = Instant::now();
    let mut released = 0u8;
    let Ok(mut st) = STATE.lock() else { return };
    let held = st.tap_held;
    st.tap_held = 0;
    for (i, key) in KEYS.iter().enumerate() {
        let bit = 1u8 << i;
        if held & bit != 0 && st.phys_down & bit == 0 {
            send_key(key.scan, true);
            released |= bit;
        }
    }
    discard_motion_for_gsi_pause(&mut st, now);
    drop(st);
    if i18n::is_zh() {
        logln!("[GSI] 本地玩家死亡或观战中：已自动暂停急停注入（释放 {} 个宏按键，忽略观战对象血量/武器）", released.count_ones());
    } else {
        logln!("[GSI] Local player dead/spectating: injection auto-paused ({} macro key(s) released; spectated health/weapon ignored)", released.count_ones());
    }
}

/// Shared lock discipline for group changes: swap the effective group and clamp
/// the estimator under STATE, so a trigger never pairs a new speed cap with the
/// old group's logic. GSI selection never writes MANUAL_GROUP or the config file.
fn switch_runtime_group(group: usize, from_gsi: bool) -> Option<usize> {
    let mut st = STATE.lock().ok()?;
    let prev = ACTIVE_GROUP.swap(group, Relaxed);
    if prev != group {
        clamp_estimator_state(&mut st);
    }
    drop(st);
    GSI_AUTO_ACTIVE.store(from_gsi, Relaxed);
    Some(prev)
}

/// Drop automatic selection and make the saved manual group effective again.
fn restore_manual_group() -> Option<usize> {
    let was_auto = GSI_AUTO_ACTIVE.load(Relaxed);
    let target = MANUAL_GROUP
        .load(Relaxed)
        .min(weapons::SPEED_GROUP_COUNT - 1);
    let prev = switch_runtime_group(target, false)?;
    if was_auto {
        let zh = i18n::is_zh();
        logln!(
            "{}",
            if zh {
                format!(
                    "[GSI] 结束自动选组，恢复手动回退组：{} u/s",
                    weapons::SPEED_GROUPS[target].speed
                )
            } else {
                format!(
                    "[GSI] Auto group ended; restored manual fallback: {} u/s",
                    weapons::SPEED_GROUPS[target].speed
                )
            }
        );
        let _ = prev;
    }
    Some(prev)
}

fn set_last_weapon(name: Option<&str>) -> bool {
    let interval = name
        .and_then(weapons::gsi_autofire_interval_ms)
        .unwrap_or(0);
    GSI_AUTOFIRE_INTERVAL_MS.store(interval, Relaxed);
    AUTOFIRE_WAKE.notify_all();
    if let Ok(mut last) = GSI_LAST_WEAPON.lock() {
        let old = if let Some(n) = name {
            std::mem::replace(&mut *last, n.to_string())
        } else {
            let old = std::mem::take(&mut *last);
            return !old.is_empty();
        };
        old != name.unwrap_or("")
    } else {
        false
    }
}

/// Apply the weapon's ordinary/unscoped group when Auto detect & switch is on.
/// Called only for an explicit live first-person local player; never from a
/// dead/spectator packet. When the switch is off, remember only the local held
/// weapon so re-enabling can react immediately, without touching ACTIVE_GROUP.
fn apply_gsi_auto_weapon(name: &str) {
    let changed = set_last_weapon(Some(name));
    if !GSI_AUTO_DETECT.load(Relaxed) {
        return;
    }
    let Some(group) = weapons::gsi_weapon_group(name) else {
        let was_auto = GSI_AUTO_ACTIVE.load(Relaxed);
        restore_manual_group();
        if changed || !was_auto {
            if i18n::is_zh() {
                logln!(
                    "[GSI] 未识别/不支持自动映射的武器 {name}：保留手动回退组，不猜测开镜或蓄力"
                );
            } else {
                logln!("[GSI] Unknown/unsupported weapon {name}: keeping manual fallback, not guessing scope/charge state");
            }
        }
        return;
    };
    let was_auto = GSI_AUTO_ACTIVE.load(Relaxed);
    let Some(prev) = switch_runtime_group(group, true) else {
        return;
    };
    if changed || !was_auto {
        let speed = weapons::SPEED_GROUPS[group].speed;
        let deferred = if weapons::gsi_state_dependent(name) {
            if i18n::is_zh() {
                "；开镜/蓄力是另一档，GSI 不提供该状态时应手动选组"
            } else {
                "; scoped/charged is a different group and is not reported by GSI; select it manually when needed"
            }
        } else {
            ""
        };
        if i18n::is_zh() {
            logln!("[GSI] 自动选组：{name} -> {speed} u/s（基准组）{deferred}");
        } else {
            logln!("[GSI] Auto group: {name} -> {speed} u/s (base state){deferred}");
        }
        let _ = prev;
    }
}

/// Entry point from the loopback receiver thread. Only state transitions are
/// logged; GSI's heartbeat can arrive many times per second without disk churn.
fn on_gsi_observation(obs: gsi::Observation) {
    gsi::mark_packet();
    if !GSI_ONLINE.swap(true, Relaxed) {
        if i18n::is_zh() {
            logln!("[GSI] 已收到本机 CS2 状态快照：死亡/观战暂停始终开启，自动检测并切换由手持分组开关控制");
        } else {
            logln!("[GSI] Receiving local CS2 snapshots: death/spectator pause is always on; Auto detect & switch is controlled by the held-speed group switch");
        }
    }
    match obs.presence {
        gsi::Presence::Alive => {
            GSI_PRESENCE.store(1, Relaxed);
            if GSI_PAUSED.swap(false, Relaxed) {
                clear_gsi_motion();
                if i18n::is_zh() {
                    logln!("[GSI] 本地玩家复活（playing 且 health>0）：解除 GSI 暂停，保留手动开关；死亡前的估速与半截组合已清零");
                } else {
                    logln!("[GSI] Local player respawned (playing, health>0): GSI pause cleared; manual switch preserved; pre-death momentum/partial combo discarded");
                }
            }
            if let Some(weapon) = obs.weapon.as_deref() {
                // Also records the local weapon while the switch is off, so
                // turning it back on can react without waiting for a new gun.
                apply_gsi_auto_weapon(weapon);
            } else {
                // A live player packet without an active/reloading weapon is
                // not enough evidence to keep a possibly stale auto-selected
                // group; fall back to the saved manual group.
                let changed = set_last_weapon(None);
                let was_auto = GSI_AUTO_ACTIVE.load(Relaxed);
                restore_manual_group();
                if (changed || was_auto) && i18n::is_zh() {
                    logln!("[GSI] 存活快照没有当前武器：暂用手动回退组");
                }
            }
        }
        gsi::Presence::Dead => {
            GSI_PRESENCE.store(2, Relaxed);
            set_last_weapon(None);
            // Never use the spectated target's weapon/health. Unconditionally
            // enter the death gate on the first packet, even in manual mode.
            restore_manual_group();
            if !GSI_PAUSED.swap(true, Relaxed) {
                suspend_for_gsi_pause();
            }
        }
        gsi::Presence::Inactive => {
            GSI_PRESENCE.store(0, Relaxed);
            set_last_weapon(None);
            restore_manual_group();
            if GSI_PAUSED.swap(false, Relaxed) {
                clear_gsi_motion();
                if i18n::is_zh() {
                    logln!("[GSI] 离开对局视角（菜单/输入等非游戏状态）：解除 GSI 暂停并清空估速");
                } else {
                    logln!("[GSI] Left gameplay view (menu/text input/inactive): GSI pause cleared and estimator discarded");
                }
            }
        }
    }
}

/// Called once per second by the existing background thread. A missing/dead CS2
/// must not leave the macro death-paused or auto-selected forever.
fn gsi_watchdog() {
    if !GSI_ONLINE.load(Relaxed) {
        return;
    }
    if gsi::packet_age_ms().is_some_and(|age| age <= gsi::STALE_MS) {
        return;
    }
    GSI_ONLINE.store(false, Relaxed);
    GSI_PRESENCE.store(0, Relaxed);
    set_last_weapon(None);
    if GSI_PAUSED.swap(false, Relaxed) {
        clear_gsi_motion();
        if i18n::is_zh() {
            logln!("[GSI] 状态快照超时：解除 GSI 死亡门控，恢复手动开关控制，估速已清空");
        } else {
            logln!("[GSI] Snapshot timeout: GSI death gate cleared, manual switch controls input again, estimator discarded");
        }
    }
    restore_manual_group();
    if i18n::is_zh() {
        logln!(
            "[GSI] 超时 {} ms 未收到快照，视为离线并回退手动分组",
            gsi::packet_age_ms().unwrap_or(u64::MAX)
        );
    } else {
        logln!(
            "[GSI] No snapshot for over {} ms: offline, using manual fallback group",
            gsi::STALE_MS
        );
    }
}

fn persist_runtime_config() -> bool {
    let Some(path) = CONFIG_PATH.get() else {
        return false;
    };
    let text = current_config().to_ini();
    if let Err(e) = std::fs::write(path, text) {
        if i18n::is_zh() {
            logerr!("保存配置失败（{}）：{e}", path.display());
            tray::notify(
                "配置保存失败",
                &format!("无法写入 {}：{e}", path.display()),
                true,
            );
        } else {
            logerr!("Failed to save config ({}): {e}", path.display());
            tray::notify(
                "Could not save config",
                &format!("Cannot write {}: {e}", path.display()),
                true,
            );
        }
        return false;
    }
    true
}

/// Tray > Reset config: every setting returns to factory defaults and the file
/// is rewritten as canonical bilingual INI. Defaults: AK-47 215 group, Balanced
/// 123 ms baseline for it (all groups formula Balanced), English, notifications on.
fn reset_config_to_defaults() -> bool {
    let defaults = config::Config::default();
    apply_config(&defaults);
    clamp_estimator_to_active_group();
    let saved = persist_runtime_config();
    if saved {
        let tap = active_tap_ms();
        logln!("[Tray] Config reset to defaults: held-speed group 215 u/s (AK-47), Balanced tap {tap} ms, language en, notifications on");
    }
    tray::refresh();
    if saved {
        let tap = active_tap_ms();
        tray::notify(
            "CS2 Strafe · Config reset",
            &format!("Defaults restored: AK-47 215 u/s, Balanced {tap} ms, English UI, notifications on."),
            false,
        );
    }
    saved
}

fn set_fire_only(v: bool) {
    FIRE_ONLY.store(v, Relaxed);
    persist_runtime_config();
    let zh = i18n::is_zh();
    logln!(
        "{}",
        if zh {
            format!("[托盘] 仅开火时触发已{}", if v { "开启" } else { "关闭" })
        } else {
            format!("[Tray] Fire-only trigger: {}", if v { "ON" } else { "OFF" })
        }
    );
    tray::refresh();
    tray::notify(
        tr("CS2 Strafe", "CS2 急停宏"),
        if zh {
            if v {
                "仅开火时触发：已开启"
            } else {
                "仅开火时触发：已关闭"
            }
        } else if v {
            "Fire-only trigger: ON"
        } else {
            "Fire-only trigger: OFF"
        },
        false,
    );
}

fn set_autofire_enabled(v: bool) {
    let prev = AUTOFIRE_ENABLED.swap(v, Relaxed);
    if prev == v {
        tray::refresh();
        return;
    }
    if !v {
        abort_autofire_hold();
    } else {
        AUTOFIRE_WAKE.notify_all();
    }
    persist_runtime_config();
    let zh = i18n::is_zh();
    let unavailable = v && !AUTOFIRE_HOOK_READY.load(Relaxed);
    logln!(
        "{}",
        if zh {
            format!(
                "[托盘] 半自动武器按住连发已{}（默认关闭；仅真实 CS2 前台、本人存活、GSI 明确识别到白名单武器时替换物理左键）{}",
                if v { "开启" } else { "关闭" },
                if unavailable { "；鼠标钩子不可用" } else { "" }
            )
        } else {
            format!(
                "[Tray] Semi-auto hold-click: {} (off by default; replaces physical left input only with real CS2 foreground, alive local player and an explicitly whitelisted GSI weapon) {}",
                if v { "ON" } else { "OFF" },
                if unavailable { "; mouse hook unavailable" } else { "" }
            )
        }
    );
    tray::refresh();
    let msg = if zh {
        if v && unavailable {
            "半自动按住连发：已开启，但鼠标钩子不可用，当前不会生效"
        } else if v {
            "半自动按住连发：已开启（需要 GSI 与白名单武器）"
        } else {
            "半自动按住连发：已关闭"
        }
    } else if v && unavailable {
        "Semi-auto hold-click: ON, but the mouse hook is unavailable"
    } else if v {
        "Semi-auto hold-click: ON (requires GSI and a whitelisted weapon)"
    } else {
        "Semi-auto hold-click: OFF"
    };
    tray::notify(tr("CS2 Strafe", "CS2 急停宏"), msg, false);
}

fn toggle_enabled(enable: bool) {
    let was = ENABLED.swap(enable, Relaxed);
    if was != enable {
        if !enable {
            abort_autofire_hold();
        }
        persist_runtime_config();
        let zh = i18n::is_zh();
        logln!(
            "{}",
            if zh {
                format!("[热键/托盘] 宏已{}", if enable { "启用" } else { "暂停" })
            } else {
                format!(
                    "[Hotkey/Tray] Macro {}",
                    if enable { "ENABLED" } else { "PAUSED" }
                )
            }
        );
        tray::refresh();
        tray::notify(
            tr("CS2 Strafe", "CS2 急停宏"),
            if zh {
                if enable {
                    "宏已启用"
                } else {
                    "宏已暂停（恢复默认输入）"
                }
            } else if enable {
                "Macro enabled"
            } else {
                "Macro paused (normal input restored)"
            },
            false,
        );
    }
}

/// Show or hide tray balloon / system notification hints. Errors are still logged.
fn set_notifications(enable: bool) {
    let prev = NOTIFICATIONS.swap(enable, Relaxed);
    if prev == enable {
        tray::refresh();
        return;
    }
    persist_runtime_config();
    let zh = i18n::is_zh();
    logln!(
        "{}",
        if zh {
            format!(
                "[托盘] 系统通知提示已{}",
                if enable {
                    "开启"
                } else {
                    "关闭（仅写日志）"
                }
            )
        } else {
            format!(
                "[Tray] System notifications: {}",
                if enable { "ON" } else { "OFF (log only)" }
            )
        }
    );
    tray::refresh();
    if enable {
        tray::notify(
            tr("CS2 Strafe", "CS2 急停宏"),
            tr("System notification hints enabled.", "系统通知提示已开启。"),
            false,
        );
    }
}

/// Switch interface language immediately and persist it. Default is English.
fn set_language(lang: Lang) {
    if i18n::current() == lang {
        tray::refresh();
        return;
    }
    i18n::set(lang);
    persist_runtime_config();
    let zh = i18n::is_zh();
    logln!(
        "{}",
        if zh {
            "[托盘] 界面语言已切换为中文"
        } else {
            "[Tray] Interface language switched to English"
        }
    );
    tray::refresh();
    tray::notify(
        tr("CS2 Strafe", "CS2 急停宏"),
        tr(
            "Interface language switched to English.",
            "界面语言已切换为中文。",
        ),
        false,
    );
}

/// 托盘急停力度预设：每组速度分别代入公式计算，三档为稳健/均衡/灵敏。
fn tap_for_preset(group: usize, preset: usize) -> u64 {
    weapons::preset_tap_ms(group, preset).clamp(TAP_MIN_MS, TAP_MAX_MS)
}

/// 只修改当前手持速度组的三档预设力度；其他同速武器/道具共用，其他速度组不受影响。
fn apply_tap_preset(preset: usize) {
    let group = active_group_index();
    let speed = weapons::SPEED_GROUPS[group].speed;
    let prev = GROUP_TAP_MS[group].load(Relaxed);
    let next = tap_for_preset(group, preset);
    if prev == next {
        tray::refresh();
        return;
    }
    GROUP_TAP_MS[group].store(next, Relaxed);
    persist_runtime_config();
    let name = weapons::preset_name(preset);
    if i18n::is_zh() {
        logln!(
            "[托盘] 当前 {} u/s 组已切换急停预设：{name}，满速基准 tap {} ms -> {} ms（仅此组）",
            speed,
            prev,
            next
        );
        tray::notify(
            "CS2 急停宏",
            &format!(
                "{} u/s · {name}：满速基准 tap {} → {} ms（仅此组）",
                speed, prev, next
            ),
            false,
        );
    } else {
        logln!("[Tray] Active {} u/s preset: {name}; full-speed baseline tap {} ms -> {} ms (this group only)", speed, prev, next);
        tray::notify(
            "CS2 Strafe",
            &format!(
                "{} u/s · {name}: full-speed baseline {} → {} ms (this group only)",
                speed, prev, next
            ),
            false,
        );
    }
    tray::refresh();
}

/// Toggle the single GSI switch shown inside tray > Held-speed group as
/// "自动检测并切换 / Auto detect & switch". Turning it off never disables the GSI
/// receiver or the local death/spectator guard; it only stops automatic weapon
/// group selection and makes the saved numeric manual group effective. Turning
/// it on can immediately follow the already-known alive local weapon; otherwise
/// the next fresh alive snapshot takes over.
fn set_gsi_auto_detect(enabled: bool) {
    let was_enabled = GSI_AUTO_DETECT.swap(enabled, Relaxed);
    if was_enabled == enabled {
        tray::refresh();
        return;
    }
    if enabled {
        let local_weapon = if GSI_ONLINE.load(Relaxed) && GSI_PRESENCE.load(Relaxed) == 1 {
            GSI_LAST_WEAPON
                .lock()
                .ok()
                .map(|s| s.clone())
                .filter(|s| !s.is_empty())
        } else {
            None
        };
        if let Some(weapon) = local_weapon.as_deref() {
            apply_gsi_auto_weapon(weapon);
        } else {
            GSI_AUTO_ACTIVE.store(false, Relaxed);
        }
    } else {
        // restore_manual_group logs the end of an actually active GSI selection.
        restore_manual_group();
    }
    persist_runtime_config();
    let fallback = weapons::SPEED_GROUPS[MANUAL_GROUP.load(Relaxed)].speed;
    if i18n::is_zh() {
        if enabled {
            logln!("[托盘] 手持速度分组：自动检测并切换已开启；存活时按本地手持武器普通档自动选组，托盘速度显示“自动”，GSI 死亡/观战暂停始终开启");
            tray::notify(
                "CS2 急停宏 · 手持速度分组",
                "自动检测并切换：已开启。托盘速度显示“自动”；GSI 死亡/观战暂停始终开启。",
                false,
            );
        } else {
            logln!(
                "[托盘] 手持速度分组：自动检测并切换已关闭，使用手动组 {} u/s；GSI 死亡/观战暂停仍始终开启",
                fallback
            );
            tray::notify(
                "CS2 急停宏 · 手持速度分组",
                &format!(
                    "自动检测并切换：已关闭，使用手动组 {} u/s；GSI 死亡/观战暂停仍始终开启。",
                    fallback
                ),
                false,
            );
        }
    } else if enabled {
        logln!("[Tray] Held-speed group: Auto detect & switch ON; alive local weapons auto-select their ordinary group and tray speed shows Auto; GSI death/spectator pause is always on");
        tray::notify(
            "CS2 Strafe · Held-speed group",
            "Auto detect & switch: ON. Tray speed shows Auto; GSI death/spectator pause stays always on.",
            false,
        );
    } else {
        logln!(
            "[Tray] Held-speed group: Auto detect & switch OFF; using manual group {} u/s; GSI death/spectator pause remains always on",
            fallback
        );
        tray::notify(
            "CS2 Strafe · Held-speed group",
            &format!("Auto detect & switch: OFF; using manual group {} u/s. GSI death/spectator pause stays always on.", fallback),
            false,
        );
    }
    tray::refresh();
}

/// Choosing a numeric group in tray > Held-speed group switches Auto detect &
/// switch off, saves that group as the manual choice and applies it at once.
/// GSI telemetry still runs and its local death/spectator guard stays always on.
fn select_speed_group(group: usize) {
    let Some(g) = weapons::SPEED_GROUPS.get(group) else {
        return;
    };
    let prev_manual = MANUAL_GROUP.swap(group, Relaxed);
    let was_auto_mode = GSI_AUTO_DETECT.swap(false, Relaxed);
    // Same STATE lock discipline as trigger: effective swap + clamp is atomic.
    let Some(prev_effective) = switch_runtime_group(group, false) else {
        return;
    };
    if prev_manual == group && prev_effective == group && !was_auto_mode {
        tray::refresh();
        return;
    }
    if prev_manual != group || was_auto_mode {
        persist_runtime_config();
    }
    let tap = GROUP_TAP_MS[group].load(Relaxed);
    let label = g.localized_label();
    if i18n::is_zh() {
        let suffix = if was_auto_mode {
            "；自动检测并切换已关闭，改用手动组；GSI 死亡/观战暂停仍始终开启"
        } else {
            "；自动检测并切换保持关闭；GSI 死亡/观战暂停仍始终开启"
        };
        logln!(
            "[托盘] 手持速度分组：{} -> {} u/s（{}），满速基准 tap {} ms{}",
            weapons::SPEED_GROUPS[prev_manual].speed,
            g.speed,
            label,
            tap,
            suffix
        );
        tray::notify(
            "CS2 急停宏 · 手持速度分组",
            &format!("{} u/s：{}，满速基准 {} ms{}", g.speed, label, tap, suffix),
            false,
        );
    } else {
        let suffix = if was_auto_mode {
            "; Auto detect & switch is now OFF, manual group applies; GSI death/spectator pause remains always on"
        } else {
            "; Auto detect & switch remains OFF; GSI death/spectator pause remains always on"
        };
        logln!(
            "[Tray] Held-speed group: {} -> {} u/s ({}); full-speed baseline tap {} ms{}",
            weapons::SPEED_GROUPS[prev_manual].speed,
            g.speed,
            label,
            tap,
            suffix
        );
        tray::notify(
            "CS2 Strafe · Held-speed group",
            &format!(
                "{} u/s: {}; full-speed baseline {} ms{}",
                g.speed, label, tap, suffix
            ),
            false,
        );
    }
    tray::refresh();
}

fn handle_hotkey() {
    toggle_enabled(!ENABLED.load(Relaxed));
}

fn open_config_file() {
    let Some(path) = CONFIG_PATH.get() else {
        return;
    };
    if !path.exists() {
        persist_runtime_config();
    }
    match std::process::Command::new("notepad.exe").arg(path).spawn() {
        Ok(_) => logln!(
            "{}",
            if i18n::is_zh() {
                format!("[托盘] 已用记事本打开配置：{}", path.display())
            } else {
                format!("[Tray] Opened config in Notepad: {}", path.display())
            }
        ),
        Err(e) => {
            if i18n::is_zh() {
                logerr!("打开配置失败：{e}");
                tray::notify(
                    "无法打开配置文件",
                    &format!("{}：{e}", path.display()),
                    true,
                );
            } else {
                logerr!("Failed to open config: {e}");
                tray::notify(
                    "Could not open config file",
                    &format!("{}: {e}", path.display()),
                    true,
                );
            }
        }
    }
}

fn open_log_file() {
    let path = config::log_path();
    if !path.exists() {
        tray::notify(
            tr("No log file yet", "尚未生成日志"),
            tr("Set log_to_file = true in the config and reload. Logs stay local; no network access.", "可在配置文件中设置 log_to_file = true 后重新加载；日志只写本地，不联网。"),
            false,
        );
        return;
    }
    if let Err(e) = std::process::Command::new("notepad.exe").arg(&path).spawn() {
        if i18n::is_zh() {
            logerr!("打开日志失败：{e}");
            tray::notify("无法打开日志", &format!("{}：{e}", path.display()), true);
        } else {
            logerr!("Failed to open log: {e}");
            tray::notify(
                "Could not open log file",
                &format!("{}: {e}", path.display()),
                true,
            );
        }
    }
}

fn reload_config() {
    let Some(path) = CONFIG_PATH.get() else {
        return;
    };
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) => {
            if i18n::is_zh() {
                logerr!("读取配置失败（{}）：{e}", path.display());
                tray::notify("重新加载失败", &format!("{}：{e}", path.display()), true);
            } else {
                logerr!("Failed to read config ({}): {e}", path.display());
                tray::notify("Reload failed", &format!("{}: {e}", path.display()), true);
            }
            return;
        }
    };
    let (cfg, warnings) = config::Config::parse_auto(&text);
    apply_config(&cfg);
    clamp_estimator_to_active_group();
    for w in &warnings {
        logerr!(
            "{}",
            if i18n::is_zh() {
                format!("配置：{w}")
            } else {
                format!("Config: {w}")
            }
        );
    }
    logln!(
        "{}",
        if i18n::is_zh() {
            format!("[托盘] 已重新加载配置：{}", path.display())
        } else {
            format!("[Tray] Reloaded config: {}", path.display())
        }
    );
    tray::refresh();
    if warnings.is_empty() {
        tray::notify(
            tr("CS2 Strafe", "CS2 急停宏"),
            tr("Configuration reloaded.", "配置已重新加载。"),
            false,
        );
    } else {
        let zh = i18n::is_zh();
        let msg = if zh {
            format!("配置有问题，已用安全默认值：\n{}", warnings.join("\n"))
        } else {
            format!(
                "Some settings were invalid; safe defaults are in use:\n{}",
                warnings.join("\n")
            )
        };
        let _ = std::fs::write(path, cfg.to_ini());
        tray::notify(
            tr("Config corrected", "配置已回退并修正"),
            &warnings.join(if zh { "；" } else { "; " }),
            true,
        );
        show_message(tr("Config issues", "配置有问题"), &msg, false);
    }
}

/// Release every direction key injected by the macro. Physical keys are untouched.
fn release_all_injected() {
    let Ok(mut st) = STATE.lock() else {
        return;
    };
    let held = st.tap_held;
    if held == 0 {
        return;
    }
    advance_estimator(&mut st, Instant::now());
    for (i, key) in KEYS.iter().enumerate() {
        if held & (1u8 << i) != 0 {
            send_key(key.scan, true);
        }
    }
    st.tap_held = 0;
    logln!(
        "{}",
        tr(
            "[Exit] Released direction keys injected by the macro",
            "[退出] 已释放宏注入的方向键"
        )
    );
}

fn left_button_down() -> bool {
    unsafe { (GetAsyncKeyState(VK_LBUTTON) as u16 & 0x8000) != 0 }
}

/// 通过扫描码注入一次键盘按下/抬起，游戏 Raw Input 可直接识别。
fn send_key(scan: u16, key_up: bool) {
    let mut input: Input = unsafe { std::mem::zeroed() };
    input.kind = INPUT_KEYBOARD;
    input.u.ki = KeyboardInput {
        w_vk: 0,
        w_scan: scan,
        dw_flags: KEYEVENTF_SCANCODE | if key_up { KEYEVENTF_KEYUP } else { 0 },
        time: 0,
        dw_extra_info: 0,
    };
    unsafe {
        SendInput(1, &input, std::mem::size_of::<Input>() as i32);
    }
}

/// True only while every layer allows replacing the physical left button with
/// guarded semi-auto pulses. Unknown/offline weapons fail closed to native input.
fn autofire_cycle_ms() -> Option<u64> {
    if !AUTOFIRE_HOOK_READY.load(Relaxed)
        || !AUTOFIRE_ENABLED.load(Relaxed)
        || !ENABLED.load(Relaxed)
        || GSI_PAUSED.load(Relaxed)
        || !GSI_ONLINE.load(Relaxed)
        || GSI_PRESENCE.load(Relaxed) != 1
        || !gsi::packet_age_ms().is_some_and(|age| age <= gsi::STALE_MS)
        || !real_cs2_in_foreground()
        // Buy/inventory/scoreboard UIs show the system cursor. Never turn a
        // click there into a stream of trigger pulses; pass it through instead.
        || system_cursor_visible()
    {
        return None;
    }
    let interval = GSI_AUTOFIRE_INTERVAL_MS.load(Relaxed);
    (interval > 0).then_some(interval)
}

fn system_cursor_visible() -> bool {
    let mut info = CursorInfo {
        cb_size: std::mem::size_of::<CursorInfo>() as u32,
        flags: 0,
        h_cursor: ptr::null_mut(),
        pt_screen_pos: Point { x: 0, y: 0 },
    };
    unsafe { GetCursorInfo(&mut info) != 0 && info.flags & CURSOR_SHOWING != 0 }
}

/// Inject only a left-button transition with no movement or wheel data.
fn send_mouse_left(down: bool) {
    let mut input: Input = unsafe { std::mem::zeroed() };
    input.kind = INPUT_MOUSE;
    input.u._mi = MouseInput {
        dx: 0,
        dy: 0,
        mouse_data: 0,
        dw_flags: if down {
            MOUSEEVENTF_LEFTDOWN
        } else {
            MOUSEEVENTF_LEFTUP
        },
        time: 0,
        dw_extra_info: 0,
    };
    unsafe {
        SendInput(1, &input, std::mem::size_of::<Input>() as i32);
    }
}

/// Revoke permission for the current hold and lift our pulse if down. `owned`
/// intentionally remains set: the matching physical up stays swallowed, so a
/// pause/death/weapon change can never leak a native shot.
fn abort_autofire_hold() {
    if let Ok(mut af) = AUTOFIRE_STATE.lock() {
        af.engaged = false;
        af.next_press = None;
        af.release_at = None;
        if af.injected_down {
            // Keep the mutex across SendInput: the worker uses the same lock
            // around every transition, so an abort can never be reordered ahead
            // of a just-started down pulse and leave the button stuck down.
            af.injected_down = false;
            send_mouse_left(false);
        }
    }
    AUTOFIRE_WAKE.notify_all();
}

/// Final shutdown path: unlike a temporary abort this also forgets ownership
/// so the process can exit without waiting for a physical button release.
fn stop_autofire_output() {
    AUTOFIRE_SHUTDOWN.store(true, Relaxed);
    if let Ok(mut af) = AUTOFIRE_STATE.lock() {
        af.owned = false;
        af.engaged = false;
        af.next_press = None;
        af.release_at = None;
        if af.injected_down {
            af.injected_down = false;
            send_mouse_left(false);
        }
    }
    AUTOFIRE_WAKE.notify_all();
}

/// Single owner of synthetic left-button pulses. Event-driven while idle; while
/// a hold is active it wakes on release/pulse boundaries or explicit gate kicks.
fn run_autofire_worker() {
    let Ok(mut af) = AUTOFIRE_STATE.lock() else {
        return;
    };
    loop {
        if AUTOFIRE_SHUTDOWN.load(Relaxed) {
            return;
        }
        if !af.engaged {
            if af.injected_down {
                af.injected_down = false;
                af.release_at = None;
                send_mouse_left(false);
                continue;
            }
            af = AUTOFIRE_WAKE
                .wait(af)
                .unwrap_or_else(|poison| poison.into_inner());
            continue;
        }

        let Some(interval_ms) = autofire_cycle_ms() else {
            // Gate closed: stop immediately but keep intercepting the old
            // physical hold until its up event. No automatic resume on respawn.
            af.engaged = false;
            af.next_press = None;
            if af.injected_down {
                af.injected_down = false;
                af.release_at = None;
                send_mouse_left(false);
            }
            continue;
        };

        let now = Instant::now();
        if af.injected_down {
            let Some(release_at) = af.release_at else {
                af.injected_down = false;
                send_mouse_left(false);
                continue;
            };
            if now >= release_at {
                af.injected_down = false;
                af.release_at = None;
                send_mouse_left(false);
                continue;
            }
            let timeout = release_at.saturating_duration_since(now);
            let (next, _) = AUTOFIRE_WAKE
                .wait_timeout(af, timeout)
                .unwrap_or_else(|poison| poison.into_inner());
            af = next;
            continue;
        }

        let due = af.next_press.unwrap_or(now);
        if now >= due {
            af.injected_down = true;
            af.release_at = Some(now + Duration::from_millis(AUTOFIRE_PULSE_MS));
            af.next_press = Some(now + Duration::from_millis(interval_ms));
            send_mouse_left(true);
            continue;
        }
        let timeout = due.saturating_duration_since(now);
        let (next, _) = AUTOFIRE_WAKE
            .wait_timeout(af, timeout)
            .unwrap_or_else(|poison| poison.into_inner());
        af = next;
    }
}

/// WH_MOUSE_LL callback. Physical left events are observed globally, but only a
/// physical down already cleared by `autofire_cycle_ms` is replaced. Injected
/// pulses (ours and other software's) pass through untouched. A swallowed down
/// owns its matching up even if autofire later closes its gate.
unsafe extern "system" fn low_level_mouse_proc(
    code: i32,
    w_param: WPARAM,
    l_param: LPARAM,
) -> LRESULT {
    if code == HC_ACTION && l_param != 0 {
        let ms = &*(l_param as *const MsllHookStruct);
        let injected = ms.flags & (LLMHF_INJECTED | LLMHF_LOWER_IL_INJECTED) != 0;
        let w = w_param as u32;
        if !injected && (w == WM_LBUTTONDOWN || w == WM_LBUTTONUP) {
            if let Ok(mut af) = AUTOFIRE_STATE.lock() {
                if w == WM_LBUTTONDOWN {
                    if af.owned {
                        return 1;
                    }
                    if autofire_cycle_ms().is_some() {
                        af.owned = true;
                        af.engaged = true;
                        af.injected_down = false;
                        af.release_at = None;
                        af.next_press = Some(Instant::now());
                        AUTOFIRE_WAKE.notify_all();
                        return 1;
                    }
                } else if af.owned {
                    af.owned = false;
                    af.engaged = false;
                    af.next_press = None;
                    AUTOFIRE_WAKE.notify_all();
                    return 1;
                }
            }
        }
    }
    CallNextHookEx(ptr::null_mut(), code, w_param, l_param)
}

static CS2_PID: AtomicU32 = AtomicU32::new(0);
static ANY_FOREGROUND: AtomicBool = AtomicBool::new(false);

/// sz_exe_file 是定长缓冲区，名字后面全是 NUL 填充；必须先截到第一个 NUL 再比较。
fn is_cs2_exe(field: &[u16]) -> bool {
    let len = field.iter().position(|&c| c == 0).unwrap_or(field.len());
    String::from_utf16_lossy(&field[..len]).eq_ignore_ascii_case("cs2.exe")
}

/// 枚举进程，找到 cs2.exe 的 PID（没有则返回 0）。
fn find_cs2_pid() -> u32 {
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap.is_null() || snap == (-1isize as HANDLE) {
            return 0;
        }
        let mut entry: ProcessEntry32W = std::mem::zeroed();
        entry.dw_size = std::mem::size_of::<ProcessEntry32W>() as u32;
        let mut found = 0u32;
        if Process32FirstW(snap, &mut entry) != 0 {
            loop {
                if is_cs2_exe(&entry.sz_exe_file) {
                    found = entry.th32_process_id;
                    break;
                }
                if Process32NextW(snap, &mut entry) == 0 {
                    break;
                }
            }
        }
        CloseHandle(snap);
        found
    }
}

fn refresh_cs2_pid() {
    let pid = find_cs2_pid();
    let prev = CS2_PID.swap(pid, Relaxed);
    if pid != prev {
        if pid != 0 {
            logln!(
                "{}",
                if i18n::is_zh() {
                    format!("[识别] 检测到 cs2.exe，PID = {}", pid)
                } else {
                    format!("[Watch] cs2.exe detected, PID = {}", pid)
                }
            );
        } else {
            logln!("{}", tr("[Watch] cs2.exe exited", "[识别] cs2.exe 已退出"));
        }
    }
}

/// Actual CS2 foreground check, ignoring the keyboard-only --any test bypass.
/// Mouse autofire must never start clicking on a desktop, terminal or game menu
/// merely because the diagnostic flag is set.
fn real_cs2_in_foreground() -> bool {
    let cs2 = CS2_PID.load(Relaxed);
    if cs2 == 0 {
        return false;
    }
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_null() {
            return false;
        }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        pid == cs2
    }
}

/// 只比较前台窗口的 PID 与缓存的 cs2.exe PID，热路径上不再打开进程/读路径。
fn cs2_in_foreground() -> bool {
    ANY_FOREGROUND.load(Relaxed) || real_cs2_in_foreground()
}

/// 自旋到指定时刻：先粗睡到截止前 2ms，最后 2ms 自旋，抬起时刻误差压到微秒级。
/// 调用前已开启 timeBeginPeriod(1)，粗睡过冲不超过约 1ms。
fn spin_until(deadline: Instant) {
    const SPIN_WINDOW: Duration = Duration::from_millis(2);
    loop {
        let now = Instant::now();
        if now >= deadline {
            break;
        }
        let remain = deadline - now;
        if remain > SPIN_WINDOW {
            thread::sleep(remain - SPIN_WINDOW);
        } else {
            std::hint::spin_loop();
        }
    }
}

/// 松键合并窗口：取固定下限与当前保持时长的较大值。斜向两键在此窗口内先后松开，
/// 视为同一次停下，只在最后一键松开时按完整组合补反向。
fn combo_window() -> Duration {
    Duration::from_millis(COMBO_WINDOW_MS.max(active_tap_ms()))
}

/// 把“松开前一刻”的物理方向键集合映射为反方向键集合。
/// 索引：0=W(+y) 1=A(-x) 2=S(-y) 3=D(+x)；把合成向量 (x, y) 取反即可。
/// 例：W+D -> (x=+1,y=+1) -> (-1,-1) -> A+S。
fn opposite_mask(before: u8) -> u8 {
    let w = before & (1 << 0) != 0;
    let a = before & (1 << 1) != 0;
    let s = before & (1 << 2) != 0;
    let d = before & (1 << 3) != 0;

    let y = w as i32 - s as i32; // 前为正
    let x = d as i32 - a as i32; // 右为正

    let mut out = 0u8;
    if y > 0 {
        out |= 1 << 2; // 原向前 -> 补 S
    } else if y < 0 {
        out |= 1 << 0; // 原向后 -> 补 W
    }
    if x > 0 {
        out |= 1 << 1; // 原向右 -> 补 A
    } else if x < 0 {
        out |= 1 << 3; // 原向左 -> 补 D
    }
    out
}

/// 计算这次物理松开后应补的反向键：只有所有方向键都松开（角色即将停下）才补，
/// 仍按住其他方向键时返回 0。released_combo 是本次停下过程中已松开的方向键组合。
fn counter_mask_for_release(remaining: u8, released_combo: u8) -> u8 {
    if remaining != 0 {
        0
    } else {
        opposite_mask(released_combo)
    }
}

/// 把本次松开的键 bit 并入“本次停下的组合”：距上次松开仍在窗口内则累加，否则重新开始。
fn accumulate_released(
    prev: u8,
    last: Option<Instant>,
    now: Instant,
    window: Duration,
    bit: u8,
) -> u8 {
    let within = last
        .map(|t| now.saturating_duration_since(t) < window)
        .unwrap_or(false);
    if within {
        prev | bit
    } else {
        bit
    }
}

/// 由方向键掩码取原始输入向量 (dx, dy)：dx 向右为正，dy 向前为正。
fn input_vector(mask: u8) -> (i32, i32) {
    let w = mask & (1 << 0) != 0;
    let a = mask & (1 << 1) != 0;
    let s = mask & (1 << 2) != 0;
    let d = mask & (1 << 3) != 0;
    (d as i32 - a as i32, w as i32 - s as i32)
}

/// 某手持速度上限 V 与修饰键状态下的有效 wishspeed（也是加速度的基准）：
///   站立跑 V；静步 0.52V；全蹲 0.34V；蹲下 + 静步仍为 0.34V（取更低的那个）。
/// 推导自经典 CS 移动代码：+walk 只把上限乘 0.52；+duck 压低移动输入乘 0.34；
/// 最终 wishspeed = min(输入幅值, maxspeed)。游戏里按 shift/ctrl 不会瞬间砍掉现有速度：
/// 上限变低后只是停止正向加速，原有高速由摩擦拉回新上限，这里用同一套公式逐步积分来复现。
fn wishspeed_for_base(mods: u8, base_speed: f64) -> f64 {
    let mut wishspeed = base_speed;
    if mods & MOD_CROUCH_ANY != 0 {
        wishspeed *= DUCK_SPEED_MULT; // 下蹲直接压低输入幅值
    }
    let mut maxspeed = base_speed;
    if mods & MOD_WALK_LSHIFT != 0 {
        maxspeed *= WALK_SPEED_MULT; // 静步降低允许的速度上限
    }
    wishspeed.min(maxspeed)
}

/// 当前选中速度组 + 实际修饰键状态下的 wishspeed；估算、反向加速与参考输出共用。
fn wishspeed_for(mods: u8) -> f64 {
    wishspeed_for_base(mods, group_speed(active_group_index()))
}

/// 用 CS2 默认地面移动模型把速度向量 (vx, vy) 推进 h 秒：
///   先按摩擦力减速，再沿输入方向加速（目标速度 wishspeed，加速度 5.5*wishspeed*h，封顶 add speed）。
/// dx/dy 为当前键盘输入向量，对角会被归一化；dx=dy=0 表示没有方向输入，只受摩擦。
/// wishspeed 由当前修饰键决定：站立跑 250，静步 130，下蹲 85，下蹲同时静步仍为 85。
fn step_velocity(vx: &mut f64, vy: &mut f64, dx: i32, dy: i32, wishspeed: f64, h: f64) {
    let speed = (*vx * *vx + *vy * *vy).sqrt();
    if speed > 0.0 {
        // 摩擦：drop = max(speed, stopspeed) * friction * dt，沿速度反方向作用
        let drop = speed.max(SV_STOPSPEED) * SV_FRICTION * h;
        let new_speed = (speed - drop).max(0.0);
        let scale = new_speed / speed;
        *vx *= scale;
        *vy *= scale;
    }
    if dx != 0 || dy != 0 {
        let len = ((dx * dx + dy * dy) as f64).sqrt();
        let wx = dx as f64 / len;
        let wy = dy as f64 / len;
        let current = *vx * wx + *vy * wy; // 当前速度在希望方向上的分量（反向时为负）
        let add = wishspeed - current;
        if add > 0.0 {
            // 加速度与 wishspeed 成正比：静步/下蹲时既跑不快，反向加速也更弱
            let accel = (SV_ACCELERATE * wishspeed * h).min(add);
            *vx += accel * wx;
            *vy += accel * wy;
        }
    }
}

/// 把速度估算推进到 now。估算器的“实际输入”= 物理按住的键 ∪ 宏当前注入按住的键，
/// 所以反向 tap 本身也被计入；否则连按两次时第二次的估速会虚高。
/// 加速/摩擦使用当前 mods 决定的 wishspeed；积分会跨越期间发生的修饰键变化（变化时会先推进到当时再改 mods）。
fn advance_estimator(st: &mut State, now: Instant) {
    let Some(prev) = st.last_est else {
        st.last_est = Some(now);
        return;
    };
    st.last_est = Some(now);
    let dt = now.saturating_duration_since(prev).as_secs_f64();
    if dt <= 0.0 {
        return;
    }
    // 只受摩擦时最高 250 u/s 也在 0.5s 内归零，超过 1.5s 的部分无需再积分
    let mut remaining = dt.min(1.5);
    let mask = st.phys_down | st.tap_held;
    let (dx, dy) = input_vector(mask);
    let wishspeed = wishspeed_for(st.mods);
    while remaining > 1e-9 {
        let h = remaining.min(ESTIMATOR_STEP);
        step_velocity(&mut st.vx, &mut st.vy, dx, dy, wishspeed, h);
        remaining -= h;
    }
}

/// 从当前估计速度出发，保持给定的输入与 wishspeed，模拟到“速度规模降到最低点”所需的毫秒数。
/// 这就是刚好抵消当前动量、不产生反向回弹的理想 tap 时长。
/// 注意 wishspeed 取当前修饰键下的上限：静步时反向加速也受 ×0.52 限制，所以停得更慢、tap 更长。
fn simulate_brake_ms(vx0: f64, vy0: f64, input_mask: u8, wishspeed: f64) -> f64 {
    let (dx, dy) = input_vector(input_mask);
    let mut vx = vx0;
    let mut vy = vy0;
    let mut speed = (vx * vx + vy * vy).sqrt();
    if speed < 1.0 {
        return 0.0;
    }
    const STEP: f64 = 0.0005; // 0.5ms 精度
    let mut best = speed;
    let mut best_t = 0.0;
    let mut t = 0.0;
    while t < 0.6 {
        step_velocity(&mut vx, &mut vy, dx, dy, wishspeed, STEP);
        t += STEP;
        speed = (vx * vx + vy * vy).sqrt();
        if speed < best {
            best = speed;
            best_t = t;
        } else if speed > best + 0.5 {
            break; // 已越过最低点并开始反向加速
        }
        if speed < 0.5 {
            break; // 可视为已完全停住
        }
    }
    best_t * 1000.0
}

/// 某速度组站立满速 V 时，模型反向打满到 0 的基准时长；每组只算一次。
/// 分母与分子必须用同一组 V：组内低速用实际/估速算出的刹停时长，满速用该组 V 的刹停时长。
fn full_speed_brake_ms_for(group: usize) -> f64 {
    static FULL: OnceLock<[f64; weapons::SPEED_GROUP_COUNT]> = OnceLock::new();
    FULL.get_or_init(|| {
        std::array::from_fn(|i| {
            let v = group_speed(i);
            simulate_brake_ms(0.0, v, 1 << 2, v) // 站立满速向前 -> 反向 S
        })
    })[group]
}

/// 按估速算出自适应 tap 时长：以当前组的独立基准毫秒除以“该组满速刹停时长”归一化。
/// 自适应始终开启；低速时结果更短，避免在低速时反向推过头。
fn adaptive_tap_ms_for_group(
    group: usize,
    vx: f64,
    vy: f64,
    effective_mask: u8,
    wishspeed: f64,
) -> f64 {
    let raw = GROUP_TAP_MS[group].load(Relaxed) as f64;
    let brake = simulate_brake_ms(vx, vy, effective_mask, wishspeed);
    let scaled = brake * raw / full_speed_brake_ms_for(group);
    scaled.clamp(MIN_ADAPTIVE_TAP_MS.min(raw), raw * 1.5)
}

/// 仅用于启动日志：当前组从静止按住 W 指定毫秒后松开，自适应会给出的 tap 参考。
fn adaptive_reference_ms_for_group(hold_ms: u64, group: usize) -> f64 {
    let base = group_speed(group);
    let mut vx = 0.0f64;
    let mut vy = 0.0f64;
    let mut remaining = hold_ms as f64 / 1000.0;
    while remaining > 1e-9 {
        let h = remaining.min(ESTIMATOR_STEP);
        step_velocity(&mut vx, &mut vy, 0, 1, base, h);
        remaining -= h;
    }
    let raw = GROUP_TAP_MS[group].load(Relaxed) as f64;
    let brake = simulate_brake_ms(vx, vy, 1 << 2, base); // 站立松开 W 后只按 S
    (brake * raw / full_speed_brake_ms_for(group)).clamp(MIN_ADAPTIVE_TAP_MS.min(raw), raw * 1.5)
}

/// 立即同时按下 opp 里的整组反方向键，保持当前组的自适应时长后同时抬起。
/// 返回是否真的发起了这次急停（目标反方向键都已被占用时返回 false）。
/// 合并且冷却已经在 on_key_event 的松键组合逻辑里完成，这里只负责真正注入。
fn trigger_counter(opp: u8) -> bool {
    let (todo, hold_ms) = {
        let mut st = STATE.lock().unwrap();
        // Re-check the full gate under STATE: a GSI death may arrive between the
        // hook's release decision and this function. Death sets GSI_PAUSED before
        // taking STATE to release keys, so either it wins here (no injection) or
        // its release runs after this tap is recorded and retracts it safely.
        if !ENABLED.load(Relaxed) || !gsi_gate_open() || !cs2_in_foreground() {
            return false;
        }
        // 与分组切换同锁读取，保证本次计算的 V、基准与所求刹停时长来自同一组。
        let group = active_group_index();
        // 先把速度估算推进到此刻（当前掩码已不含刚松开的物理键）
        advance_estimator(&mut st, Instant::now());

        let mut todo = 0u8;
        for i in 0..4 {
            let bit = 1u8 << i;
            // 反方向键正被手指按住，或已被宏按住：该键不插手
            if opp & bit != 0 && st.phys_down & bit == 0 && st.tap_held & bit == 0 {
                todo |= bit;
            }
        }
        if todo == 0 {
            return false;
        }

        // 注入后游戏实际收到的方向输入 = 仍按住的物理键 + 尚未结束的旧注入 + 本次注入
        let effective_mask = st.phys_down | st.tap_held | todo;
        // 反向加速同样受当前手持速度 V 与静步/下蹲状态的上限约束
        let wishspeed = wishspeed_for(st.mods);
        let hold_ms = adaptive_tap_ms_for_group(group, st.vx, st.vy, effective_mask, wishspeed);

        st.tap_held |= todo;
        (todo, hold_ms)
    };

    // 整组按下：循环里连续同步注入，键与键之间只有几微秒
    for (i, key) in KEYS.iter().enumerate() {
        if todo & (1u8 << i) != 0 {
            send_key(key.scan, false);
        }
    }

    // 截止时刻从“按下已注入”之后起算；保持时长在下一次触发时重新按估速计算
    let deadline = Instant::now() + Duration::from_secs_f64(hold_ms / 1000.0);
    thread::spawn(move || {
        spin_until(deadline);
        let mut st = STATE.lock().unwrap();
        // release_all_injected (exit) or a GSI auto-pause may have revoked this
        // tap before its timer fired. Only release bits still owned by THIS tap;
        // a stale timer must never lift a newer tap or a physical key.
        let owned = todo & st.tap_held;
        if owned == 0 {
            return;
        }
        // 抬起前把估算推进到此刻：这段时间里注入键一直是按下的，模型已计入反向加速
        advance_estimator(&mut st, Instant::now());
        for (i, key) in KEYS.iter().enumerate() {
            let bit = 1u8 << i;
            if owned & bit != 0 {
                // 若保持期间用户已亲手按住该键，按键所有权交给用户，不注入抬起
                if st.phys_down & bit == 0 {
                    send_key(key.scan, true);
                }
                st.tap_held &= !bit;
            }
        }
    });
    true
}

fn on_key_event(idx: usize, is_down: bool) {
    let bit = 1u8 << idx;
    // Physical keys are still tracked while GSI-paused, but estimator/gating
    // treats death exactly like non-gameplay input: discard momentum/history.
    let in_game = cs2_in_foreground() && gsi_gate_open();
    let now = Instant::now();

    let mut st = STATE.lock().unwrap();
    if in_game {
        advance_estimator(&mut st, now);
    } else {
        // 不在 CS2 前台（或还没识别到 cs2.exe）：清空速度估算，
        // 避免把桌面/聊天框里打出的 w/a/s/d 当成移动累积速度
        st.vx = 0.0;
        st.vy = 0.0;
        st.last_est = Some(now);
        st.last_release = None;
        st.released_combo = 0;
    }

    if is_down {
        if st.phys_down & bit == 0 {
            // 首次按下；系统自动重复的 keydown 会被这里忽略
            st.phys_down |= bit;
            st.held_since[idx] = Some(now);
            // 用户开始了新的一次移动按键动作，之前松键的历史不再属于同一次停下
            st.last_release = None;
            st.released_combo = 0;
        }
        return;
    }

    // ---- 物理抬起 ----
    let before = st.phys_down; // 松开前一刻的物理组合（含本次松开的键）
    let was_down = before & bit != 0;
    st.phys_down = before & !bit;
    let held_for = st.held_since[idx].take();
    let remaining = st.phys_down;

    if !was_down || !ENABLED.load(Relaxed) || !in_game {
        // 宏关闭或不在游戏前台时不积累松键历史，避免重新开启后拼进旧按键
        st.released_combo = 0;
        st.last_release = None;
        drop(st);
        return;
    }
    let Some(t0) = held_for else {
        drop(st);
        return;
    };
    if now.duration_since(t0) < Duration::from_millis(MIN_HOLD_MS.load(Relaxed)) {
        drop(st);
        return; // 按住太短，视为误触，也不计入本次停下的组合
    }

    // 可选“仅开火时触发”：没按住左键时松方向键属于普通移动，不补反向、也不积累组合。
    if FIRE_ONLY.load(Relaxed) && !left_button_down() {
        st.released_combo = 0;
        st.last_release = None;
        drop(st);
        return;
    }

    // 记录本次松开的方向键。斜向两键先后松开且间隔在合并窗口内时，
    // 到最后一键松开时就能还原出完整斜向组合（如 W+A）。
    let window = combo_window();
    st.released_combo = accumulate_released(st.released_combo, st.last_release, now, window, bit);
    st.last_release = Some(now);

    // 还按着别的方向键（例如 W+A 松开 A 只剩 W）：角色仍在移动，不补反向键，
    // 否则原先“反向整个组合”会注入 S+D，把仍在前进的角色往右推、产生顿挫。
    // 只把这个已松开的键记进组合历史，等最后一根方向键松开时再一次性补齐。
    let combo = st.released_combo;
    let opp = counter_mask_for_release(remaining, combo);
    if remaining == 0 {
        st.released_combo = 0;
        st.last_release = None;
    }
    drop(st);

    if opp != 0 {
        trigger_counter(opp);
    }
}

/// 物理修饰键（左 Shift 静步、左/右 Ctrl 下蹲）按下或松开。
/// 先用旧的 mods 把估算推进到此刻，再更新 mods，之后的时间按新的速度上限积分。
fn on_modifier_event(bit: u8, is_down: bool, is_up: bool) {
    let now = Instant::now();
    let in_game = cs2_in_foreground() && gsi_gate_open();
    let mut st = STATE.lock().unwrap();
    if in_game {
        advance_estimator(&mut st, now);
    } else {
        st.vx = 0.0;
        st.vy = 0.0;
        st.last_est = Some(now);
    }
    if is_down {
        st.mods |= bit;
    } else if is_up {
        st.mods &= !bit;
    }
}

unsafe extern "system" fn low_level_keyboard_proc(
    code: i32,
    w_param: WPARAM,
    l_param: LPARAM,
) -> LRESULT {
    if code == HC_ACTION && l_param != 0 {
        let kb = &*(l_param as *const KbdLlHookStruct);
        // 忽略任何注入事件（包括本宏自己发出的），避免递归；只处理物理键盘
        let injected = kb.flags & (LLKHF_INJECTED | LLKHF_LOWER_IL_INJECTED) != 0;
        if !injected {
            let w = w_param as u32;
            let is_down = w == WM_KEYDOWN || w == WM_SYSKEYDOWN;
            let is_up = w == WM_KEYUP || w == WM_SYSKEYUP;

            // 唯一热键：启用/暂停。每次按下时动态读取键码，可在重新加载配置后热更新。
            if (is_down || is_up) && kb.vk_code == TOGGLE_VK.load(Relaxed) {
                if is_down {
                    if !TOGGLE_HELD.swap(true, Relaxed) {
                        // 写盘与提示放到独立线程，低级钩子回调只做原子操作。
                        thread::spawn(handle_hotkey);
                    }
                } else {
                    TOGGLE_HELD.store(false, Relaxed);
                }
                return CallNextHookEx(ptr::null_mut(), code, w_param, l_param);
            }

            match kb.vk_code {
                // 影响移动速度上限的修饰键：只喂给估算器，不拦截、不改变原有按键行为
                VK_LSHIFT if is_down || is_up => on_modifier_event(MOD_WALK_LSHIFT, is_down, is_up),
                VK_LCONTROL if is_down || is_up => {
                    on_modifier_event(MOD_CROUCH_LCTRL, is_down, is_up)
                }
                VK_RCONTROL if is_down || is_up => {
                    on_modifier_event(MOD_CROUCH_RCTRL, is_down, is_up)
                }
                _ if is_down || is_up => {
                    if let Some(idx) = KEYS.iter().position(|k| k.vk == kb.vk_code) {
                        on_key_event(idx, is_down);
                    }
                }
                _ => {}
            }
        }
    }
    CallNextHookEx(ptr::null_mut(), code, w_param, l_param)
}

fn main() {
    let _ = START_TIME.set(Instant::now());
    let args: Vec<String> = std::env::args().collect();

    // 默认无窗口、无输出；只有显式带 console / --console 参数才接管或新建控制台
    let console = args
        .iter()
        .skip(1)
        .any(|a| a.eq_ignore_ascii_case("console") || a.eq_ignore_ascii_case("--console"));
    if console {
        LOG_ENABLED.store(true, Relaxed);
        open_console();
    }

    // 单实例：双击两次也不会出现两个宏互相争抢输入。Mutex 句柄随进程存活。
    let mutex_name = wide("Local\\cs2-counter-strafe-single-instance-v1");
    let instance_mutex = unsafe { CreateMutexW(ptr::null(), 1, mutex_name.as_ptr()) };
    let already_running = !instance_mutex.is_null() && unsafe { GetLastError() } == 183;
    if already_running {
        let msg = tr(
            "CS2 Strafe is already running.\nCheck the notification area (tray icon). Right-click it to pause, change settings or exit.",
            "CS2 急停宏已经在运行。\n请查看任务栏通知区域的图标（右击菜单可暂停、改配置或退出）。",
        );
        logln!("{msg}");
        if !console {
            show_message(tr("CS2 Strafe", "CS2 急停宏"), msg, false);
        }
        return;
    }

    // —— 读取 / 首次生成配置 ——
    let cfg_path = config::config_path();
    let _ = CONFIG_PATH.set(cfg_path.clone());
    let (cfg, warnings) = if !cfg_path.exists()
        || std::fs::metadata(&cfg_path)
            .map(|m| m.len() == 0)
            .unwrap_or(true)
    {
        let d = config::Config::default();
        if let Err(e) = std::fs::write(&cfg_path, d.to_ini()) {
            // 只读目录：仍以默认值在内存运行，只是无法持久化。
            let mut w = Vec::new();
            w.push(if i18n::is_zh() {
                format!("无法写入配置文件，设置不会保存：{e}")
            } else {
                format!("Cannot write the config file; settings will not be saved: {e}")
            });
            (d, w)
        } else {
            (d, Vec::new())
        }
    } else {
        match std::fs::read_to_string(&cfg_path) {
            Ok(text) => config::Config::parse_auto(&text),
            Err(e) => {
                let mut w = Vec::new();
                w.push(if i18n::is_zh() {
                    format!("读取配置失败：{e}")
                } else {
                    format!("Failed to read config: {e}")
                });
                (config::Config::default(), w)
            }
        }
    };
    apply_config(&cfg);

    // —— 命令行：仅调试标志；不再接受数值覆盖 tap，力度由分组预设决定 ——
    let has_flag = |name: &str| {
        args.iter()
            .skip(1)
            .any(|a| a.eq_ignore_ascii_case(name) || a.eq_ignore_ascii_case(&format!("--{name}")))
    };
    // fixed 是 v0.2 的旧参数，已移除；仍识别它只为提示用户，绝不关闭自适应。
    let legacy_fixed_flag = has_flag("fixed");
    let legacy_timing_args = args.iter().skip(1).any(|s| s.parse::<u64>().is_ok());
    let any = has_flag("any");
    ANY_FOREGROUND.store(any, Relaxed);
    let no_tray = has_flag("no-tray");
    let active = active_group_index();
    let active_info = weapons::SPEED_GROUPS[active];
    let tap = active_tap_ms();
    let min_hold = MIN_HOLD_MS.load(Relaxed);

    // 先同步识别一次 cs2.exe，再由后台线程每秒刷新缓存并更新托盘状态。
    refresh_cs2_pid();
    thread::spawn(|| {
        let mut last_present = CS2_PID.load(Relaxed) != 0;
        loop {
            thread::sleep(Duration::from_secs(1));
            refresh_cs2_pid();
            gsi_watchdog();
            let present = CS2_PID.load(Relaxed) != 0;
            if present != last_present {
                if present {
                    logln!(
                        "{}",
                        tr("[State] cs2.exe detected", "[状态] 已检测到 cs2.exe")
                    );
                } else {
                    logln!("{}", tr("[State] cs2.exe exited", "[状态] cs2.exe 已退出"));
                }
                last_present = present;
            }
            tray::refresh();
        }
    });

    let tray_ok = if no_tray { false } else { tray::init() };
    if tray_ok {
        logln!("{}", tr("[UI] Tray icon created: right-click to pause, toggle notifications/language, open or reload config, view logs or exit.", "[界面] 托盘图标已创建：右击菜单可暂停、开关系统通知与语言、打开/重新加载配置、查看日志或退出。"));
    } else if !no_tray {
        logln!("{}", tr("[Info] System tray unavailable; running without UI. Use the console argument to view logs.", "[提示] 系统托盘不可用，当前以无界面模式运行；可用 console 参数查看日志。"));
    }

    // Loopback-only GSI receiver. Failure to bind (for example another local
    // program owns the port) never prevents the manual macro from starting.
    match gsi::start() {
        Ok(()) => logln!("[GSI] Loopback receiver ready at http://127.0.0.1:{}/ (always-on local death/spectator guard; Auto detect & switch is in the held-speed group menu); install the bundled gamestate_integration_*.cfg in CS2 and restart the game to send snapshots.", gsi::PORT),
        Err(e) => logerr!("[GSI] Loopback receiver could not bind 127.0.0.1:{}: {e}; continuing with manual group and manual switch only.", gsi::PORT),
    }

    // 配置有问题时修正为默认值并提示，绝不让坏配置阻止启动。
    if !warnings.is_empty() {
        let zh = i18n::is_zh();
        for w in &warnings {
            logerr!(
                "{}",
                if zh {
                    format!("配置：{w}")
                } else {
                    format!("Config: {w}")
                }
            );
        }
        let msg = if zh {
            format!(
                "配置文件 {} 有误，已按默认值运行：\n{}",
                cfg_path.display(),
                warnings.join("\n")
            )
        } else {
            format!(
                "Config file {} has issues; running with defaults:\n{}",
                cfg_path.display(),
                warnings.join("\n")
            )
        };
        if console {
            eprintln!("{msg}");
        }
        if tray_ok {
            tray::notify(
                tr("Config corrected to defaults", "配置已修正为默认值"),
                &warnings.join(if zh { "；" } else { "; " }),
                true,
            );
        }
    }

    unsafe {
        timeBeginPeriod(1);
        let hook = SetWindowsHookExW(
            WH_KEYBOARD_LL,
            Some(low_level_keyboard_proc),
            GetModuleHandleW(ptr::null()),
            0,
        );
        if hook.is_null() {
            let msg = if i18n::is_zh() {
                format!(
                    "安装键盘钩子失败，错误码 {}。请检查安全软件是否拦截。",
                    GetLastError()
                )
            } else {
                format!("Failed to install the keyboard hook (error {}). Check whether security software is blocking it.", GetLastError())
            };
            logerr!("{msg}");
            if tray_ok {
                tray::remove_icon();
            }
            show_message(
                tr("CS2 Strafe failed to start", "CS2 急停宏启动失败"),
                &msg,
                true,
            );
            timeEndPeriod(1);
            std::process::exit(1);
        }
        // Optional second hook enables hold-click for whitelisted semi-autos.
        // Its failure never takes down the always-available keyboard macro.
        let mouse_hook = SetWindowsHookExW(
            WH_MOUSE_LL,
            Some(low_level_mouse_proc),
            GetModuleHandleW(ptr::null()),
            0,
        );
        let autofire_worker_ok = if mouse_hook.is_null() {
            logerr!(
                "[Autofire] Mouse hook unavailable (error {}); semi-auto hold-click will pass mouse input through. Keyboard macro continues.",
                GetLastError()
            );
            false
        } else {
            match thread::Builder::new()
                .name("cs2-autofire-pulse".into())
                .spawn(run_autofire_worker)
            {
                Ok(_) => true,
                Err(e) => {
                    logerr!("[Autofire] Could not start pulse worker: {e}; semi-auto hold-click disabled.");
                    false
                }
            }
        };
        AUTOFIRE_HOOK_READY.store(autofire_worker_ok, Relaxed);
        if autofire_worker_ok {
            logln!(
                "[Autofire] Mouse hook and pulse worker ready (off by default; enable in tray)."
            );
        }
        if legacy_fixed_flag {
            logln!("{}", tr("[Compat] fixed / --fixed has been removed; fixed mode is not offered. Timing is always calculated automatically from estimated speed.", "[兼容] fixed / --fixed 已移除，固定模式不再提供；当前始终按估速自动计算时长。"));
        }
        if legacy_timing_args {
            logln!("{}", tr("[Compat] Numeric tap/min-hold command-line overrides were removed; use tray presets and set min_hold_ms in the config.", "[兼容] 已移除命令行数值覆盖 tap/最短按住时长；请使用托盘预设，最短按住时长在配置中设置。"));
        }
        let toggle = config::vk_to_name(TOGGLE_VK.load(Relaxed));
        let model_ms = full_speed_brake_ms_for(active);
        let refs = [
            adaptive_reference_ms_for_group(100, active),
            adaptive_reference_ms_for_group(200, active),
            adaptive_reference_ms_for_group(300, active),
            adaptive_reference_ms_for_group(500, active),
        ];
        if i18n::is_zh() {
            logln!("CS2 急停宏已启动：按估速自动计算时长｜当前手持速度组 {} u/s（{}）｜该组满速基准 tap {} ms（模型满速刹停参考 {:.1} ms）｜最短原键按住 {} ms", active_info.speed, active_info.localized_label(), tap, model_ms, min_hold);
            logln!("松开时按该组估速动态给时长：约按住 100/200/300/500ms 松开 -> tap 约 {:.0}/{:.0}/{:.0}/{:.0} ms。", refs[0], refs[1], refs[2], refs[3]);
            logln!("同速武器/道具共用一组；托盘“手持速度分组”切换当前状态，“急停力度预设”按当前组速度公式分档。");
            logln!("配置：{}", cfg_path.display());
            logln!("快捷键：{toggle} 启用/暂停（唯一快捷键；双击托盘图标等效）。力度不再支持手动微调，请用当前组预设或重置配置。");
            if FIRE_ONLY.load(Relaxed) {
                logln!("触发范围：仅按住鼠标左键（开火）时响应松键。");
            }
            if AUTOFIRE_ENABLED.load(Relaxed) {
                logln!("半自动按住连发：已开启。仅真实 CS2 前台、本人存活且 GSI 明确识别白名单武器时替换物理左键；R8/CZ75-Auto/XM1014/Zeus 与其他武器原样通过。");
            }
            if any {
                logln!(
                    "[测试模式] 不限制前台进程：可在记事本里按住 W 再松开，应出现一个短促的 s。"
                );
            } else {
                logln!("仅 cs2.exe 为前台窗口时生效；游戏启动后约 1 秒内自动识别。");
                if CS2_PID.load(Relaxed) == 0 {
                    logln!("提示：当前未检测到 cs2.exe。");
                }
            }
        } else {
            logln!("CS2 Strafe started: timing calculated automatically | held-speed group {} u/s ({}) | group full-speed baseline tap {} ms (model brake ref {:.1} ms) | min physical hold {} ms", active_info.speed, active_info.localized_label(), tap, model_ms, min_hold);
            logln!("Tap duration follows estimated speed within this group: releasing after ~100/200/300/500 ms -> tap ~{:.0}/{:.0}/{:.0}/{:.0} ms.", refs[0], refs[1], refs[2], refs[3]);
            logln!("Same-speed weapons/items share one group. Tray Held-speed group selects the held state; Force presets use this group's speed formula.");
            logln!("Config: {}", cfg_path.display());
            logln!("Hotkey: {toggle} enable/pause (the only hotkey; double-click the tray icon does the same). Manual tap tuning is removed; use this group's presets or Reset config.");
            if FIRE_ONLY.load(Relaxed) {
                logln!("Trigger scope: release is handled only while the left mouse button (fire) is held.");
            }
            if AUTOFIRE_ENABLED.load(Relaxed) {
                logln!("Semi-auto hold-click: ON. Physical left input is replaced only with real CS2 foreground, an alive local player and an explicitly whitelisted GSI weapon; R8/CZ75-Auto/XM1014/Zeus and all other weapons pass through.");
            }
            if any {
                logln!("[Test mode] Foreground process is unrestricted: hold W then release in Notepad to see a short injected s.");
            } else {
                logln!("Active only while cs2.exe is the foreground window; auto-detected within about one second after game launch.");
                if CS2_PID.load(Relaxed) == 0 {
                    logln!("Note: cs2.exe is not running at the moment.");
                }
            }
        }

        if tray_ok {
            let hot = if i18n::is_zh() {
                format!("按 {toggle} 启用/暂停；右击托盘图标可选择分组与稳健/均衡/灵敏预设、切换语言或重置配置。")
            } else {
                format!("Press {toggle} to enable/pause. Right-click the tray icon for held-speed groups, Steady/Balanced/Agile presets, language or Reset config.")
            };
            tray::notify(tr("CS2 Strafe started", "CS2 急停宏已启动"), &hot, false);
        }

        let mut msg: Msg = std::mem::zeroed();
        loop {
            let ret = GetMessageW(&mut msg, ptr::null_mut(), 0, 0);
            if ret <= 0 {
                break;
            }
            DispatchMessageW(&msg);
        }
        stop_autofire_output();
        release_all_injected();
        if !mouse_hook.is_null() {
            UnhookWindowsHookEx(mouse_hook);
        }
        UnhookWindowsHookEx(hook);
        timeEndPeriod(1);
        tray::remove_icon();
    }
}

#[cfg(test)]
mod tests {
    use super::{
        accumulate_released, counter_mask_for_release, input_vector, is_cs2_exe, opposite_mask,
        simulate_brake_ms, step_velocity, wishspeed_for_base, ESTIMATOR_STEP, MOD_CROUCH_LCTRL,
        MOD_CROUCH_RCTRL, MOD_WALK_LSHIFT,
    };
    use std::time::{Duration, Instant};

    /// Serializes the few tests that intentionally exercise process-global runtime
    /// atomics; pure model tests remain parallel.
    static RUNTIME_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// 旧测试的基准上限：刀/C4/Healthshot 组。其他组用各自 V 的新测试在下方。
    const MAX_SPEED: f64 = 250.0;

    #[test]
    fn exe_name_is_trimmed_at_first_nul() {
        let mut field = [0u16; 260];
        for (i, c) in "cs2.exe".encode_utf16().enumerate() {
            field[i] = c;
        }
        assert!(is_cs2_exe(&field));
        field[0] = 'C' as u16;
        field[4] = 'E' as u16;
        field[6] = 'E' as u16;
        assert!(is_cs2_exe(&field)); // 大小写不敏感：CS2.EXE
        field[0] = 'n' as u16;
        assert!(!is_cs2_exe(&field));
        assert!(!is_cs2_exe(&[0u16; 260]));
    }

    #[test]
    fn tap_presets_are_ordered_and_within_range() {
        // 250：与旧版自适应三档一致；每个速度组分别由自己的公式得到三档，且只有自适应。
        let knife = crate::weapons::group_for_speed(250).unwrap();
        assert_eq!(
            (0..3)
                .map(|p| super::tap_for_preset(knife, p))
                .collect::<Vec<_>>(),
            vec![145, 125, 105]
        );
        let ak = crate::weapons::group_for_speed(215).unwrap();
        assert_eq!(
            (0..3)
                .map(|p| super::tap_for_preset(ak, p))
                .collect::<Vec<_>>(),
            vec![143, 123, 103]
        );
        let awp_scope = crate::weapons::group_for_speed(100).unwrap();
        assert_eq!(
            (0..3)
                .map(|p| super::tap_for_preset(awp_scope, p))
                .collect::<Vec<_>>(),
            vec![125, 105, 85]
        );
        for group in 0..crate::weapons::SPEED_GROUP_COUNT {
            let p: Vec<u64> = (0..crate::weapons::PRESET_COUNT)
                .map(|i| super::tap_for_preset(group, i))
                .collect();
            assert!(p[0] > p[1] && p[1] > p[2]);
            for v in p {
                assert!((super::TAP_MIN_MS..=super::TAP_MAX_MS).contains(&v));
            }
        }
    }

    #[test]
    fn runtime_presets_only_change_active_groups_tap_and_default_is_ak_balanced() {
        let _serial = RUNTIME_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        use std::sync::atomic::Ordering::Relaxed;
        let original = super::active_group_index();
        assert_eq!(original, crate::weapons::DEFAULT_ACTIVE_GROUP);
        let default_snapshot = super::current_config();
        assert_eq!(default_snapshot.active_speed, 215);
        assert_eq!(default_snapshot.tap_ms[original], 123);

        // Only presets may change a baseline. Operate on group 0 to avoid the explicit
        // group 7/14 atomics used by the other adaptive test running in parallel.
        let saved0 = super::GROUP_TAP_MS[0].load(Relaxed);
        let saved1 = super::GROUP_TAP_MS[1].load(Relaxed);
        // active_speed in the snapshot is the saved manual fallback, not a live
        // GSI-selected effective group.
        let saved_manual = super::MANUAL_GROUP.swap(0, Relaxed);
        super::ACTIVE_GROUP.store(0, Relaxed);
        super::GROUP_TAP_MS[0].store(125, Relaxed);
        super::apply_tap_preset(0); // Steady
        assert_eq!(super::GROUP_TAP_MS[0].load(Relaxed), 145);
        super::apply_tap_preset(2); // Agile
        assert_eq!(super::GROUP_TAP_MS[0].load(Relaxed), 105);
        super::apply_tap_preset(1); // Balanced
        assert_eq!(super::GROUP_TAP_MS[0].load(Relaxed), 125);
        let snapshot = super::current_config();
        assert_eq!(snapshot.active_speed, 250);
        assert_eq!(snapshot.tap_ms[0], 125);
        assert_eq!(
            super::GROUP_TAP_MS[1].load(Relaxed),
            saved1,
            "other groups stay untouched"
        );
        super::GROUP_TAP_MS[0].store(saved0, Relaxed);
        super::ACTIVE_GROUP.store(original, Relaxed);
        super::MANUAL_GROUP.store(saved_manual, Relaxed);
    }

    #[test]
    fn runtime_language_and_notification_switches_update_snapshot_and_labels() {
        let _serial = RUNTIME_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        use super::{set_language, set_notifications, Lang, NOTIFICATIONS};
        use crate::{i18n, weapons};
        let old_lang = i18n::current();
        let old_notify = NOTIFICATIONS.load(super::Relaxed);
        set_notifications(false);
        assert!(!NOTIFICATIONS.load(super::Relaxed));
        assert!(!super::current_config().notifications);
        set_language(Lang::Zh);
        assert_eq!(i18n::current(), Lang::Zh);
        assert_eq!(super::current_config().language, Lang::Zh);
        assert_eq!(weapons::preset_name(0), "稳健");
        assert!(weapons::SPEED_GROUPS[0]
            .localized_label()
            .contains("全部刀"));
        set_language(Lang::En);
        assert_eq!(i18n::current(), Lang::En);
        assert_eq!(super::current_config().language, Lang::En);
        assert_eq!(weapons::preset_name(0), "Steady");
        assert_eq!(
            weapons::SPEED_GROUPS[0].localized_label(),
            "All knives / C4 / Healthshot"
        );
        set_notifications(old_notify);
        set_language(old_lang);
        assert_eq!(NOTIFICATIONS.load(super::Relaxed), old_notify);
    }

    #[test]
    fn gsi_auto_switch_death_guard_and_manual_mode_work_together() {
        use super::*;
        let _serial = RUNTIME_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        // Save process-global runtime state so this test is a good citizen.
        let saved = (
            ENABLED.load(Relaxed),
            ACTIVE_GROUP.load(Relaxed),
            MANUAL_GROUP.load(Relaxed),
            GSI_PAUSED.load(Relaxed),
            GSI_AUTO_ACTIVE.load(Relaxed),
            GSI_ONLINE.load(Relaxed),
            GSI_PRESENCE.load(Relaxed),
            GSI_AUTO_DETECT.load(Relaxed),
        );
        let saved_weapon = GSI_LAST_WEAPON
            .lock()
            .map(|s| s.clone())
            .unwrap_or_default();
        let snapshot_state = || {
            let st = STATE.lock().unwrap();
            (
                st.held_since,
                st.phys_down,
                st.tap_held,
                st.last_release,
                st.released_combo,
                st.vx,
                st.vy,
                st.last_est,
                st.mods,
            )
        };
        let saved_state = snapshot_state();

        ENABLED.store(true, Relaxed);
        GSI_AUTO_DETECT.store(true, Relaxed);
        GSI_PAUSED.store(false, Relaxed);
        GSI_AUTO_ACTIVE.store(false, Relaxed);
        GSI_ONLINE.store(false, Relaxed);
        GSI_PRESENCE.store(0, Relaxed);
        MANUAL_GROUP.store(7, Relaxed);
        ACTIVE_GROUP.store(7, Relaxed);
        // Live movement, a partial-release combo and a physical W held down.
        {
            let mut st = STATE.lock().unwrap();
            let now = Instant::now();
            st.phys_down = 1; // W
            st.tap_held = 0;
            st.mods = 0;
            st.held_since = [Some(now), None, None, None];
            st.last_release = Some(now);
            st.released_combo = 1;
            st.vx = 100.0;
            st.vy = 100.0;
            st.last_est = Some(now);
        }
        let obs = |presence, weapon: Option<&str>| gsi::Observation {
            presence,
            weapon: weapon.map(str::to_string),
        };

        // Explicit local first person: AK -> 215, then M4A4 (weapon_m4a1) -> 225.
        on_gsi_observation(obs(gsi::Presence::Alive, Some("weapon_ak47")));
        assert_eq!(ACTIVE_GROUP.load(Relaxed), 7);
        assert_eq!(
            GSI_AUTOFIRE_INTERVAL_MS.load(Relaxed),
            0,
            "automatic rifles are never on the semi-auto hold-click whitelist"
        );
        assert!(GSI_AUTO_ACTIVE.load(Relaxed) && GSI_ONLINE.load(Relaxed));
        on_gsi_observation(obs(gsi::Presence::Alive, Some("weapon_m4a1")));
        assert_eq!(ACTIVE_GROUP.load(Relaxed), 5);
        assert_eq!(GSI_AUTOFIRE_INTERVAL_MS.load(Relaxed), 0);
        assert_eq!(weapons::SPEED_GROUPS[ACTIVE_GROUP.load(Relaxed)].speed, 225);
        assert_eq!(
            MANUAL_GROUP.load(Relaxed),
            7,
            "auto selection must not overwrite saved manual fallback"
        );
        let cfg_snapshot = current_config();
        assert_eq!(cfg_snapshot.active_speed, 215);
        assert!(cfg_snapshot.gsi_auto_group);
        let ini = cfg_snapshot.to_ini();
        assert!(ini.contains("\ngsi_auto_group = true"));
        assert!(!ini.contains("\ngsi_enabled =") && !ini.contains("\ngsi_pause_on_death ="));

        // Dead local player: even with a positive-health spectated target carrying
        // an AWP, snapshot presence is Dead and its weapon must not select AWP group.
        on_gsi_observation(obs(gsi::Presence::Dead, Some("weapon_awp")));
        assert!(GSI_PAUSED.load(Relaxed));
        assert!(
            !GSI_AUTO_ACTIVE.load(Relaxed),
            "no auto control while spectating"
        );
        assert_eq!(ACTIVE_GROUP.load(Relaxed), 7);
        assert_eq!(MANUAL_GROUP.load(Relaxed), 7);
        assert!(
            GSI_LAST_WEAPON.lock().unwrap().is_empty(),
            "spectated weapon not retained as local weapon"
        );
        {
            let st = STATE.lock().unwrap();
            assert_eq!((st.vx, st.vy), (0.0, 0.0));
            assert_eq!(st.released_combo, 0);
            assert_eq!(st.held_since[0], None);
            assert_eq!(st.phys_down, 1, "physical tracking survives GSI pause");
            assert_eq!(st.tap_held, 0);
        }
        assert!(
            !trigger_counter(2),
            "trigger must refuse while the local-player death gate is closed"
        );
        // Reloading/resetting while the fresh snapshot still says local dead must
        // preserve the death gate instead of briefly reopening injection.
        let live_cfg = current_config();
        apply_config(&live_cfg);
        assert!(GSI_PAUSED.load(Relaxed) && GSI_ONLINE.load(Relaxed));
        assert_eq!(ACTIVE_GROUP.load(Relaxed), 7);
        // Repeated packets (e.g. target's health>0) cannot reopen or invent a weapon.
        on_gsi_observation(obs(gsi::Presence::Dead, Some("weapon_m4a1")));
        assert!(GSI_PAUSED.load(Relaxed));
        assert_eq!(ACTIVE_GROUP.load(Relaxed), 7);

        // User manually paused before respawn. GSI auto-group follows the local
        // respawn weapon, but ENABLED stays false: resurrection never overrides it.
        ENABLED.store(false, Relaxed);
        on_gsi_observation(obs(gsi::Presence::Alive, Some("weapon_awp")));
        assert!(!GSI_PAUSED.load(Relaxed));
        assert!(!ENABLED.load(Relaxed));
        assert!(GSI_AUTO_ACTIVE.load(Relaxed));
        assert_eq!(ACTIVE_GROUP.load(Relaxed), 9);
        assert_eq!(MANUAL_GROUP.load(Relaxed), 7);
        ENABLED.store(true, Relaxed);

        // A live packet with no current weapon falls back to the saved manual group.
        on_gsi_observation(obs(gsi::Presence::Alive, None));
        assert!(!GSI_AUTO_ACTIVE.load(Relaxed));
        assert_eq!(ACTIVE_GROUP.load(Relaxed), 7);

        // Unknown future weapon name: never guess, use manual fallback.
        on_gsi_observation(obs(gsi::Presence::Alive, Some("weapon_awp")));
        assert_eq!(ACTIVE_GROUP.load(Relaxed), 9);
        on_gsi_observation(obs(gsi::Presence::Alive, Some("weapon_future_unknown")));
        assert!(!GSI_AUTO_ACTIVE.load(Relaxed));
        assert_eq!(ACTIVE_GROUP.load(Relaxed), 7);
        assert_eq!(GSI_AUTOFIRE_INTERVAL_MS.load(Relaxed), 0);

        // Autofire cadence is cached independently of the held-speed group and
        // remains available in manual grouping mode too. Dead/spectator packets
        // and missing weapons clear it; automatic guns always cache zero.
        on_gsi_observation(obs(gsi::Presence::Alive, Some("weapon_p250")));
        assert_eq!(GSI_AUTOFIRE_INTERVAL_MS.load(Relaxed), 150);
        assert_eq!(ACTIVE_GROUP.load(Relaxed), 2);
        on_gsi_observation(obs(gsi::Presence::Alive, Some("weapon_revolver")));
        assert_eq!(GSI_AUTOFIRE_INTERVAL_MS.load(Relaxed), 0);
        on_gsi_observation(obs(gsi::Presence::Alive, Some("weapon_xm1014")));
        assert_eq!(GSI_AUTOFIRE_INTERVAL_MS.load(Relaxed), 0);
        on_gsi_observation(obs(gsi::Presence::Alive, Some("weapon_nova")));
        assert_eq!(GSI_AUTOFIRE_INTERVAL_MS.load(Relaxed), 880);
        on_gsi_observation(obs(gsi::Presence::Dead, Some("weapon_nova")));
        assert_eq!(GSI_AUTOFIRE_INTERVAL_MS.load(Relaxed), 0);
        on_gsi_observation(obs(gsi::Presence::Alive, Some("weapon_ak47")));
        assert!(!GSI_PAUSED.load(Relaxed));
        assert_eq!(GSI_AUTOFIRE_INTERVAL_MS.load(Relaxed), 0);

        // Selecting a numeric group explicitly turns Auto detect & switch OFF,
        // saves it as the manual group and keeps it effective across heartbeats.
        select_speed_group(3);
        assert!(!GSI_AUTO_DETECT.load(Relaxed));
        assert!(!GSI_AUTO_ACTIVE.load(Relaxed));
        assert_eq!(MANUAL_GROUP.load(Relaxed), 3);
        assert_eq!(ACTIVE_GROUP.load(Relaxed), 3);
        assert!(!current_config().gsi_auto_group);
        assert_eq!(current_config().active_speed, 235);
        for weapon in [
            "weapon_future_unknown",
            "weapon_ak47",
            "weapon_awp",
            "weapon_m4a1_silencer",
        ] {
            on_gsi_observation(obs(gsi::Presence::Alive, Some(weapon)));
            assert_eq!(
                ACTIVE_GROUP.load(Relaxed),
                3,
                "manual mode ignores {weapon}"
            );
            assert!(!GSI_AUTO_ACTIVE.load(Relaxed));
            assert_eq!(MANUAL_GROUP.load(Relaxed), 3);
        }
        // Switching auto-detect back ON while alive uses the already-known local
        // M4A1-S immediately, without waiting for the next weapon change.
        set_gsi_auto_detect(true);
        assert!(GSI_AUTO_DETECT.load(Relaxed) && GSI_AUTO_ACTIVE.load(Relaxed));
        assert_eq!(ACTIVE_GROUP.load(Relaxed), 5);
        assert_eq!(MANUAL_GROUP.load(Relaxed), 3);
        assert!(current_config().gsi_auto_group);
        assert_eq!(current_config().active_speed, 235);
        on_gsi_observation(obs(gsi::Presence::Alive, Some("weapon_awp")));
        assert_eq!(ACTIVE_GROUP.load(Relaxed), 9);
        assert!(GSI_AUTO_ACTIVE.load(Relaxed));

        // Death with auto ON still pauses even though auto-group ends and the
        // manual group is restored. Respawn resumes auto while the switch is ON.
        on_gsi_observation(obs(gsi::Presence::Dead, Some("weapon_awp")));
        assert!(GSI_PAUSED.load(Relaxed));
        assert!(!GSI_AUTO_ACTIVE.load(Relaxed));
        assert_eq!(ACTIVE_GROUP.load(Relaxed), 3);
        assert!(GSI_LAST_WEAPON.lock().unwrap().is_empty());
        on_gsi_observation(obs(gsi::Presence::Alive, Some("weapon_awp")));
        assert!(!GSI_PAUSED.load(Relaxed));
        assert!(GSI_AUTO_ACTIVE.load(Relaxed));
        assert_eq!(ACTIVE_GROUP.load(Relaxed), 9);
        assert_eq!(MANUAL_GROUP.load(Relaxed), 3);

        // AWP scope is not reported by GSI. Selecting the scoped numeric group
        // is now a real mode choice: auto OFF, chosen group immediately active.
        select_speed_group(14);
        assert_eq!(ACTIVE_GROUP.load(Relaxed), 14);
        assert_eq!(MANUAL_GROUP.load(Relaxed), 14);
        assert!(!GSI_AUTO_DETECT.load(Relaxed) && !GSI_AUTO_ACTIVE.load(Relaxed));
        for _ in 0..3 {
            on_gsi_observation(obs(gsi::Presence::Alive, Some("weapon_awp")));
            assert_eq!(ACTIVE_GROUP.load(Relaxed), 14, "manual scoped group stays");
            assert!(!GSI_AUTO_ACTIVE.load(Relaxed));
        }
        assert_eq!(
            current_config().active_speed,
            weapons::SPEED_GROUPS[14].speed
        );

        // GSI receiver and death/spectator guard remain always on in manual mode.
        // Respawn with another weapon does not steal the chosen manual group.
        on_gsi_observation(obs(gsi::Presence::Dead, Some("weapon_ak47")));
        assert!(GSI_PAUSED.load(Relaxed));
        assert_eq!(ACTIVE_GROUP.load(Relaxed), 14);
        assert!(!GSI_AUTO_ACTIVE.load(Relaxed));
        on_gsi_observation(obs(gsi::Presence::Alive, Some("weapon_m4a1_silencer")));
        assert!(!GSI_PAUSED.load(Relaxed));
        assert!(!GSI_AUTO_ACTIVE.load(Relaxed));
        assert_eq!(ACTIVE_GROUP.load(Relaxed), 14);
        assert_eq!(MANUAL_GROUP.load(Relaxed), 14);
        // Turning auto ON again immediately follows the known local M4A1-S (225).
        set_gsi_auto_detect(true);
        assert!(GSI_AUTO_DETECT.load(Relaxed) && GSI_AUTO_ACTIVE.load(Relaxed));
        assert_eq!(ACTIVE_GROUP.load(Relaxed), 5);

        // Menu/inactive view clears auto control and the death gate, not the mode.
        on_gsi_observation(obs(gsi::Presence::Inactive, None));
        assert!(!GSI_PAUSED.load(Relaxed) && !GSI_AUTO_ACTIVE.load(Relaxed));
        assert!(GSI_AUTO_DETECT.load(Relaxed));
        assert_eq!(ACTIVE_GROUP.load(Relaxed), 14);
        on_gsi_observation(obs(gsi::Presence::Alive, Some("weapon_ak47")));
        assert_eq!(ACTIVE_GROUP.load(Relaxed), 7);
        assert!(GSI_AUTO_ACTIVE.load(Relaxed));

        // The dedicated switch can also turn auto off while alive; it restores
        // the saved manual group without stopping telemetry or the death guard.
        set_gsi_auto_detect(false);
        assert!(!GSI_AUTO_DETECT.load(Relaxed));
        assert!(!GSI_AUTO_ACTIVE.load(Relaxed));
        assert_eq!(ACTIVE_GROUP.load(Relaxed), 14);
        on_gsi_observation(obs(gsi::Presence::Alive, Some("weapon_knife_t")));
        assert_eq!(ACTIVE_GROUP.load(Relaxed), 14);
        on_gsi_observation(obs(gsi::Presence::Dead, Some("weapon_m4a1")));
        assert!(GSI_PAUSED.load(Relaxed));
        assert_eq!(ACTIVE_GROUP.load(Relaxed), 14);
        on_gsi_observation(obs(gsi::Presence::Alive, Some("weapon_awp")));
        assert!(!GSI_PAUSED.load(Relaxed));
        assert_eq!(ACTIVE_GROUP.load(Relaxed), 14, "still manual after respawn");
        assert!(!GSI_AUTO_ACTIVE.load(Relaxed));
        // Switch ON with the live local AWP already recorded selects AWP (200).
        set_gsi_auto_detect(true);
        assert!(GSI_AUTO_DETECT.load(Relaxed) && GSI_AUTO_ACTIVE.load(Relaxed));
        assert_eq!(ACTIVE_GROUP.load(Relaxed), 9);
        assert_eq!(MANUAL_GROUP.load(Relaxed), 14);

        // Restore globals and STATE for other tests.
        {
            let mut st = STATE.lock().unwrap();
            st.held_since = saved_state.0;
            st.phys_down = saved_state.1;
            st.tap_held = saved_state.2;
            st.last_release = saved_state.3;
            st.released_combo = saved_state.4;
            st.vx = saved_state.5;
            st.vy = saved_state.6;
            st.last_est = saved_state.7;
            st.mods = saved_state.8;
        }
        if let Ok(mut s) = GSI_LAST_WEAPON.lock() {
            *s = saved_weapon;
        }
        ENABLED.store(saved.0, Relaxed);
        ACTIVE_GROUP.store(saved.1, Relaxed);
        MANUAL_GROUP.store(saved.2, Relaxed);
        GSI_PAUSED.store(saved.3, Relaxed);
        GSI_AUTO_ACTIVE.store(saved.4, Relaxed);
        GSI_ONLINE.store(saved.5, Relaxed);
        GSI_PRESENCE.store(saved.6, Relaxed);
        GSI_AUTO_DETECT.store(saved.7, Relaxed);
    }

    const W: u8 = 1 << 0;
    const A: u8 = 1 << 1;
    const S: u8 = 1 << 2;
    const D: u8 = 1 << 3;

    #[test]
    fn single_keys() {
        assert_eq!(opposite_mask(W), S);
        assert_eq!(opposite_mask(A), D);
        assert_eq!(opposite_mask(S), W);
        assert_eq!(opposite_mask(D), A);
    }

    #[test]
    fn diagonals() {
        assert_eq!(opposite_mask(W | D), S | A);
        assert_eq!(opposite_mask(W | A), S | D);
        assert_eq!(opposite_mask(S | D), W | A);
        assert_eq!(opposite_mask(S | A), W | D);
    }

    fn vector(mask: u8) -> (i32, i32) {
        let w = (mask & W != 0) as i32;
        let a = (mask & A != 0) as i32;
        let s = (mask & S != 0) as i32;
        let d = (mask & D != 0) as i32;
        (d - a, w - s) // (x 右为正, y 前为正)
    }

    #[test]
    fn opposite_vector_is_exact_negation_for_every_mask() {
        for mask in 0u8..=15 {
            let (x, y) = vector(mask);
            let (ox, oy) = vector(opposite_mask(mask));
            assert_eq!((ox, oy), (-x, -y), "mask = {mask:04b}");
        }
    }

    #[test]
    fn cancelling_or_empty_combos_do_not_trigger() {
        assert_eq!(opposite_mask(0), 0);
        assert_eq!(opposite_mask(W | S), 0);
        assert_eq!(opposite_mask(A | D), 0);
        assert_eq!(opposite_mask(W | A | S | D), 0);
        // 三键组合只补缺少的那个方向的反向
        assert_eq!(opposite_mask(W | A | S), D);
        assert_eq!(opposite_mask(W | D | A), S);
    }

    #[test]
    fn releasing_one_diagonal_key_while_other_held_does_not_counter() {
        // W+A -> W：松开 A 时 W 仍按住，角色还在前进，不补任何键（尤其不能补 S/D）
        assert_eq!(counter_mask_for_release(W, A), 0);
        // W+A -> A：同上，不补 S/D
        assert_eq!(counter_mask_for_release(A, W), 0);
        // W+D -> W / D：同理
        assert_eq!(counter_mask_for_release(W, D), 0);
        assert_eq!(counter_mask_for_release(D, W), 0);
        // S+A -> S / A 同理
        assert_eq!(counter_mask_for_release(S, A), 0);
        assert_eq!(counter_mask_for_release(A, S), 0);
    }

    #[test]
    fn counter_fires_only_when_last_direction_key_released() {
        // 单键松开：与原来一致
        assert_eq!(counter_mask_for_release(0, W), S);
        assert_eq!(counter_mask_for_release(0, D), A);
        // 斜向最后一键松开：按完整斜向补反向
        assert_eq!(counter_mask_for_release(0, W | A), S | D);
        assert_eq!(counter_mask_for_release(0, W | D), S | A);
        // 互相抵消的组合没有可补方向
        assert_eq!(counter_mask_for_release(0, W | S), 0);
    }

    #[test]
    fn staggered_diagonal_release_merges_only_within_window() {
        let t0 = Instant::now();
        let window = Duration::from_millis(125);

        // W+A：先松 A（W 还按着）只记 A，不触发
        let after_a = accumulate_released(0, None, t0, window, A);
        assert_eq!(after_a, A);
        assert_eq!(counter_mask_for_release(W, after_a), 0);

        // 30ms 后松 W：两键合并成 W|A，一次性补 S|D
        let t1 = t0 + Duration::from_millis(30);
        let after_w = accumulate_released(after_a, Some(t0), t1, window, W);
        assert_eq!(after_w, W | A);
        assert_eq!(counter_mask_for_release(0, after_w), S | D);

        // 若先松 A 后继续只按 W 超过合并窗口才松 W：只按 W 单键补 S
        let t2 = t0 + Duration::from_millis(300);
        let late_w = accumulate_released(after_a, Some(t0), t2, window, W);
        assert_eq!(late_w, W);
        assert_eq!(counter_mask_for_release(0, late_w), S);
    }

    fn hold_with(ms: u64, dx: i32, dy: i32, wishspeed: f64) -> (f64, f64) {
        let mut vx = 0.0f64;
        let mut vy = 0.0f64;
        let mut remaining = ms as f64 / 1000.0;
        while remaining > 1e-9 {
            let h = remaining.min(ESTIMATOR_STEP);
            step_velocity(&mut vx, &mut vy, dx, dy, wishspeed, h);
            remaining -= h;
        }
        (vx, vy)
    }

    fn hold(ms: u64, dx: i32, dy: i32) -> (f64, f64) {
        hold_with(ms, dx, dy, MAX_SPEED)
    }

    #[test]
    fn input_vectors_from_wasd() {
        assert_eq!(input_vector(W), (0, 1));
        assert_eq!(input_vector(A), (-1, 0));
        assert_eq!(input_vector(S), (0, -1));
        assert_eq!(input_vector(D), (1, 0));
        assert_eq!(input_vector(W | D), (1, 1));
        assert_eq!(input_vector(W | S), (0, 0));
    }

    #[test]
    fn estimator_reaches_about_max_speed_and_never_exceeds_it() {
        let (_, vy) = hold(800, 0, 1);
        assert!((vy - 250.0).abs() < 0.5, "vy = {vy}");
        assert!(vy <= 250.0 + 1e-9);
        let (_, short) = hold(100, 0, 1);
        assert!(short > 80.0 && short < 110.0, "100ms speed = {short}");
    }

    #[test]
    fn diagonal_accelerates_same_magnitude_as_straight() {
        let (sx, sy) = hold(300, 0, 1);
        let (dx, dy) = hold(300, 1, 1);
        let straight = (sx * sx + sy * sy).sqrt();
        let diag = (dx * dx + dy * dy).sqrt();
        assert!((straight - diag).abs() < 0.05, "{straight} vs {diag}");
        assert!((dx - dy).abs() < 1e-6, "对角分量应相等");
        assert!(dx > 0.0 && dy > 0.0);
    }

    #[test]
    fn brake_time_grows_with_estimated_speed() {
        let full = simulate_brake_ms(0.0, 250.0, S, MAX_SPEED);
        let half = simulate_brake_ms(0.0, 125.0, S, MAX_SPEED);
        let low = simulate_brake_ms(0.0, 60.0, S, MAX_SPEED);
        assert!(full > 110.0 && full < 135.0, "full = {full}");
        assert!(half < full && low < half, "{low} {half} {full}");
        assert_eq!(simulate_brake_ms(0.0, 0.0, S, MAX_SPEED), 0.0);
    }

    #[test]
    fn braking_for_computed_time_actually_stops() {
        for v0 in [40.0, 100.0, 160.0, 220.0, 250.0] {
            let ms = simulate_brake_ms(0.0, v0, S, MAX_SPEED);
            let mut vx = 0.0f64;
            let mut vy = v0;
            let mut remaining = ms / 1000.0;
            while remaining > 1e-9 {
                let h = remaining.min(0.0005);
                step_velocity(&mut vx, &mut vy, 0, -1, MAX_SPEED, h);
                remaining -= h;
            }
            let speed = (vx * vx + vy * vy).sqrt();
            assert!(speed < 2.0, "v0={v0} ms={ms} ended at speed {speed}");
            assert!(vy > -2.0, "v0={v0} ms={ms} overshot to vy={vy}");
        }
    }

    #[test]
    fn reverse_tap_is_included_in_estimator() {
        // 按住 W 300ms 后松开并注入 S tap：按模型算出的刹停时长反向推完，估速应接近 0。
        let (_, vy) = hold(300, 0, 1);
        let brake = simulate_brake_ms(0.0, vy, S, MAX_SPEED);
        let mut vx = 0.0f64;
        let mut vy_after = vy;
        let mut remaining = brake / 1000.0;
        while remaining > 1e-9 {
            let h = remaining.min(ESTIMATOR_STEP);
            step_velocity(&mut vx, &mut vy_after, 0, -1, MAX_SPEED, h);
            remaining -= h;
        }
        assert!(vy_after.abs() < 3.0, "vy_after = {vy_after}");
    }

    #[test]
    fn walk_and_crouch_wishspeeds() {
        let close = |a: f64, b: f64| (a - b).abs() < 1e-9;
        assert!(close(wishspeed_for_base(0, 250.0), 250.0));
        assert!(close(wishspeed_for_base(MOD_WALK_LSHIFT, 250.0), 130.0));
        assert!(close(wishspeed_for_base(MOD_CROUCH_LCTRL, 250.0), 85.0));
        assert!(close(wishspeed_for_base(MOD_CROUCH_RCTRL, 250.0), 85.0));
        // 下蹲压低输入、静步降低上限：同时按住由更低的 85 决定，不是 44.2
        assert!(close(
            wishspeed_for_base(MOD_CROUCH_LCTRL | MOD_WALK_LSHIFT, 250.0),
            85.0
        ));
        // 左右 Ctrl 同时按住，松开一个仍算下蹲：两个位都置位时结果不变
        assert!(close(
            wishspeed_for_base(MOD_CROUCH_LCTRL | MOD_CROUCH_RCTRL, 250.0),
            85.0
        ));
    }

    #[test]
    fn walking_and_crouching_cap_acceleration() {
        let walk_ws = wishspeed_for_base(MOD_WALK_LSHIFT, 250.0);
        let (_, walked) = hold_with(1200, 0, 1, walk_ws);
        assert!((walked - 130.0).abs() < 0.5, "walk speed = {walked}");
        assert!(walked <= 130.0 + 1e-9);

        let crouch_ws = wishspeed_for_base(MOD_CROUCH_LCTRL, 250.0);
        let (_, crouched) = hold_with(2400, 0, 1, crouch_ws);
        assert!((crouched - 85.0).abs() < 0.5, "crouch speed = {crouched}");
        assert!(crouched <= 85.0 + 1e-9);
        // 蹲走加速比站立慢得多：按同样的 300ms，蹲走远未到 85，站立已超过 200
        let (_, quick_crouch) = hold_with(300, 0, 1, crouch_ws);
        assert!(quick_crouch < 30.0, "300ms crouch speed = {quick_crouch}");
        let (_, quick_run) = hold(300, 0, 1);
        assert!(quick_run > 190.0, "300ms run speed = {quick_run}");

        // 蹲着再按静步，wishspeed 仍为 85，曲线与单纯下蹲一致
        let both_ws = wishspeed_for_base(MOD_CROUCH_LCTRL | MOD_WALK_LSHIFT, 250.0);
        let (_, both) = hold_with(2400, 0, 1, both_ws);
        assert!(
            (both - crouched).abs() < 1e-6,
            "both = {both}, crouched = {crouched}"
        );
    }

    #[test]
    fn dropping_speed_cap_decelerates_by_friction() {
        // 站立跑满 250 后按下静步：上限降到 130，不再正向加速，速度由摩擦拉回 130 附近
        let mut vx = 0.0f64;
        let mut vy = 250.0f64;
        let walk_ws = wishspeed_for_base(MOD_WALK_LSHIFT, 250.0);
        for _ in 0..(128 / 2) {
            step_velocity(&mut vx, &mut vy, 0, 1, walk_ws, 1.0 / 128.0);
        }
        assert!(vy > 125.0 && vy < 135.0, "after 0.5s walking vy = {vy}");

        // 同上，但下蹲：上限 85
        let mut vx = 0.0f64;
        let mut vy = 250.0f64;
        let crouch_ws = wishspeed_for_base(MOD_CROUCH_LCTRL, 250.0);
        for _ in 0..(128 * 2) {
            step_velocity(&mut vx, &mut vy, 0, 1, crouch_ws, 1.0 / 128.0);
        }
        assert!(vy > 80.0 && vy < 90.0, "after 2s crouching vy = {vy}");
    }

    #[test]
    fn walking_brakes_slower_than_running_at_same_speed() {
        // 同样从 130 u/s 开始反向：站立上限 250 的反向加速更强，停得更快；
        // 静步上限 130 时反向加速度也被削弱，需要更长 tap。
        let running = simulate_brake_ms(0.0, 130.0, S, MAX_SPEED);
        let walking = simulate_brake_ms(0.0, 130.0, S, wishspeed_for_base(MOD_WALK_LSHIFT, 250.0));
        let crouched = simulate_brake_ms(0.0, 85.0, S, wishspeed_for_base(MOD_CROUCH_LCTRL, 250.0));
        assert!(
            walking > running + 10.0,
            "running brake {running}ms vs walking brake {walking}ms"
        );
        assert!(
            crouched > 80.0,
            "crouched stop from 85 u/s should be slow, got {crouched}ms"
        );
    }

    #[test]
    fn weapon_groups_scale_run_walk_and_crouch_from_their_own_cap() {
        let close = |a: f64, b: f64| (a - b).abs() < 1e-9;
        // AK-47 215：静步 111.8、全蹲 73.1。
        assert!(close(wishspeed_for_base(0, 215.0), 215.0));
        assert!(close(wishspeed_for_base(MOD_WALK_LSHIFT, 215.0), 111.8));
        assert!(close(wishspeed_for_base(MOD_CROUCH_LCTRL, 215.0), 73.1));
        assert!(close(
            wishspeed_for_base(MOD_CROUCH_LCTRL | MOD_WALK_LSHIFT, 215.0),
            73.1
        ));
        // AWP 开镜 100：静步 52、全蹲 34。
        assert!(close(wishspeed_for_base(0, 100.0), 100.0));
        assert!(close(wishspeed_for_base(MOD_WALK_LSHIFT, 100.0), 52.0));
        assert!(close(wishspeed_for_base(MOD_CROUCH_LCTRL, 100.0), 34.0));
        // 不能超过本组上限。
        for g in &crate::weapons::SPEED_GROUPS {
            let base = g.speed as f64;
            let (_, run) = hold_with(1500, 0, 1, wishspeed_for_base(0, base));
            assert!(
                (run - base).abs() < 0.5 && run <= base + 1e-9,
                "{} -> {run}",
                g.speed
            );
        }
    }

    #[test]
    fn adaptive_ms_uses_each_groups_own_weapon_cap_and_baseline() {
        use std::sync::atomic::Ordering::Relaxed;
        let ak = crate::weapons::group_for_speed(215).unwrap();
        let awp_scope = crate::weapons::group_for_speed(100).unwrap();
        super::GROUP_TAP_MS[ak].store(123, Relaxed);
        super::GROUP_TAP_MS[awp_scope].store(105, Relaxed);
        let s = 1u8 << 2;

        // AK 组：估速收敛到 215；满速时输出恰为该组基准 123，而不是刀的125。
        let ak_ws = wishspeed_for_base(0, 215.0);
        let (_, vy) = hold_with(1200, 0, 1, ak_ws);
        assert!((vy - 215.0).abs() < 0.5, "vy={vy}");
        let full = super::adaptive_tap_ms_for_group(ak, 0.0, vy, s, ak_ws);
        assert!((full - 123.0).abs() < 0.01, "full={full}");
        // 同组的半速/低速自适应仍自动缩短，不会退化成固定时长。
        let half = super::adaptive_tap_ms_for_group(ak, 0.0, 90.0, s, ak_ws);
        assert!(half > 10.0 && half < full, "half={half}, full={full}");
        assert_eq!(
            super::adaptive_tap_ms_for_group(ak, 0.0, 0.0, s, ak_ws),
            10.0
        );

        // AWP 开镜组使用 100 的速度上限与105基准；同样初速90时，低上限的反向加速更弱。
        let scope_ws = wishspeed_for_base(0, 100.0);
        let (_, scope_v) = hold_with(1200, 0, 1, scope_ws);
        assert!((scope_v - 100.0).abs() < 0.5, "scope_v={scope_v}");
        let scope_full = super::adaptive_tap_ms_for_group(awp_scope, 0.0, scope_v, s, scope_ws);
        assert!((scope_full - 105.0).abs() < 0.01, "scope_full={scope_full}");
        let scope_at_90 = super::adaptive_tap_ms_for_group(awp_scope, 0.0, 90.0, s, scope_ws);
        let ak_at_90 = super::adaptive_tap_ms_for_group(ak, 0.0, 90.0, s, ak_ws);
        assert!(
            scope_at_90 > ak_at_90,
            "scope@90={scope_at_90}, ak@90={ak_at_90}"
        );
    }
}
