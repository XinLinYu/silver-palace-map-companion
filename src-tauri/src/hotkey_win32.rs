use serde::{Deserialize, Serialize};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyAction {
    ToggleAndSync,
    SyncNow,
    FindNearest,
    QuickPeek,
    ToggleMinigame,
    EmergencyStopMinigame,
    QuickMarkSlot(usize),
    QuickUndo,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HudHotkeySyncReport {
    pub registered_slots: Vec<usize>,
    pub failed_slots: Vec<usize>,
    pub undo_registered: bool,
    pub undo_failed: bool,
}

pub const HUD_UNDO_KEY_LABEL: &str = "X";
const HUD_UNDO_VK: u32 = b'X' as u32;

pub fn format_hud_hotkey_warning(
    modifier_prefix: &str,
    failed_slots: &[usize],
    undo_failed: bool,
) -> Option<String> {
    let mut occupied = Vec::new();
    for &idx in failed_slots {
        occupied.push(format!("{}+{}", modifier_prefix, idx + 1));
    }
    if undo_failed {
        occupied.push(format!("{}+{}", modifier_prefix, HUD_UNDO_KEY_LABEL));
    }
    if occupied.is_empty() {
        None
    } else {
        Some(format!(
            "HUD 快捷键 {} 已被其他程序占用或与主热键冲突，可切换下方快捷前缀（如 Ctrl+Alt / Shift+Alt）",
            occupied.join(" / ")
        ))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParsedHotkey {
    pub modifiers: u32,
    pub vk: u32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HotkeyStatus {
    pub toggle_registered: bool,
    pub sync_registered: bool,
    pub find_nearest_registered: bool,
    pub quick_peek_registered: bool,
    pub warning: Option<String>,
}

pub fn parse_hotkey_spec(spec: &str) -> Result<ParsedHotkey, String> {
    #[cfg(windows)]
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN,
    };

    #[cfg(not(windows))]
    const MOD_ALT: u32 = 0x0001;
    #[cfg(not(windows))]
    const MOD_CONTROL: u32 = 0x0002;
    #[cfg(not(windows))]
    const MOD_SHIFT: u32 = 0x0004;
    #[cfg(not(windows))]
    const MOD_WIN: u32 = 0x0008;
    #[cfg(not(windows))]
    const MOD_NOREPEAT: u32 = 0x4000;

    let mut modifiers = MOD_NOREPEAT;
    let mut vk: Option<u32> = None;

    for part in spec.split('+').map(|s| s.trim()).filter(|s| !s.is_empty()) {
        let upper = part.to_ascii_uppercase();
        match upper.as_str() {
            "ALT" => modifiers |= MOD_ALT,
            "CTRL" | "CONTROL" => modifiers |= MOD_CONTROL,
            "SHIFT" => modifiers |= MOD_SHIFT,
            "WIN" | "SUPER" | "META" => modifiers |= MOD_WIN,
            "`" | "~" | "BACKQUOTE" | "GRAVE" => vk = Some(0xC0),
            "-" | "MINUS" => vk = Some(0xBD),
            "=" | "EQUAL" => vk = Some(0xBB),
            "[" | "BRACKETLEFT" => vk = Some(0xDB),
            "]" | "BRACKETRIGHT" => vk = Some(0xDD),
            s if s.len() == 1 => {
                let b = s.as_bytes()[0];
                if b.is_ascii_alphanumeric() {
                    vk = Some(b as u32);
                } else {
                    return Err(format!("不支持的热键字符: {}", part));
                }
            }
            s if s.starts_with('F') => {
                if let Ok(num) = s[1..].parse::<u32>() {
                    if (1..=12).contains(&num) {
                        vk = Some(0x6F + num);
                    } else {
                        return Err(format!("功能键范围需在 F1-F12: {}", part));
                    }
                } else {
                    return Err(format!("无法识别的热键: {}", part));
                }
            }
            "TAB" => vk = Some(0x09),
            "SPACE" => vk = Some(0x20),
            "INSERT" | "INS" => vk = Some(0x2D),
            "HOME" => vk = Some(0x24),
            "END" => vk = Some(0x23),
            "PAGEUP" | "PGUP" => vk = Some(0x21),
            "PAGEDOWN" | "PGDN" => vk = Some(0x22),
            _ => return Err(format!("无法识别的热键片段: {}", part)),
        }
    }

    let key = vk.ok_or_else(|| format!("热键 '{}' 缺少主键（例如 Alt+M）", spec))?;
    Ok(ParsedHotkey { modifiers, vk: key })
}

/// Polls whether the main virtual key of a hotkey spec is currently held down using standard
/// Win32 `GetAsyncKeyState` (strictly zero keyboard hooks).
pub fn is_hotkey_main_vk_down(spec: &str) -> bool {
    let Ok(parsed) = parse_hotkey_spec(spec) else {
        return false;
    };
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
        ((GetAsyncKeyState(parsed.vk as i32) as u16) & 0x8000) != 0
    }
    #[cfg(not(windows))]
    {
        let _ = parsed;
        false
    }
}

#[derive(Default)]
pub(crate) struct PeekHold {
    seen_main: bool,
    released_samples: u8,
}

impl PeekHold {
    pub fn released(&mut self, main_down: bool, modifiers_down: bool) -> bool {
        self.seen_main |= main_down;
        // A registered shortcut can arrive before the game exposes a usable main-key sample.
        // Once the main key was observed, releasing it must work even while Alt stays down.
        if main_down || (!self.seen_main && modifiers_down) {
            self.released_samples = 0;
        } else {
            self.released_samples = self.released_samples.saturating_add(1);
        }
        self.released_samples >= 3
    }

    pub fn needs_fallback(&self) -> bool {
        !self.seen_main
    }
}

pub(crate) fn peek_modifiers_down(spec: &str) -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
            GetAsyncKeyState, MOD_ALT, MOD_CONTROL, MOD_SHIFT, VK_CONTROL, VK_MENU, VK_SHIFT,
        };
        let Ok(key) = parse_hotkey_spec(spec) else { return false };
        let mods = key.modifiers & (MOD_ALT | MOD_CONTROL | MOD_SHIFT);
        mods != 0 && [(MOD_ALT, VK_MENU), (MOD_CONTROL, VK_CONTROL), (MOD_SHIFT, VK_SHIFT)]
            .iter().all(|&(mask, vk)| mods & mask == 0 || unsafe { GetAsyncKeyState(vk as i32) < 0 })
    }
    #[cfg(not(windows))]
    {
        let _ = spec;
        false
    }
}

/// Strictly validates and canonicalizes a user-recorded primary hotkey:
/// - Disallows `Win` / `Meta` modifier to prevent OS shell clashes.
/// - Requires at least one modifier (`Ctrl` / `Alt` / `Shift`) unless the main key is `F1`–`F12`.
pub fn validate_primary_hotkey_spec(spec: &str) -> Result<(ParsedHotkey, String), String> {
    #[cfg(windows)]
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN,
    };

    #[cfg(not(windows))]
    const MOD_ALT: u32 = 0x0001;
    #[cfg(not(windows))]
    const MOD_CONTROL: u32 = 0x0002;
    #[cfg(not(windows))]
    const MOD_SHIFT: u32 = 0x0004;
    #[cfg(not(windows))]
    const MOD_WIN: u32 = 0x0008;
    #[cfg(not(windows))]
    const MOD_NOREPEAT: u32 = 0x4000;

    let parsed = parse_hotkey_spec(spec)?;
    if (parsed.modifiers & MOD_WIN) != 0 {
        return Err("暂不支持 Win 键组合，请改用 Ctrl / Alt / Shift 或 F1~F12".to_string());
    }
    let has_mod = (parsed.modifiers & (MOD_CONTROL | MOD_ALT | MOD_SHIFT)) != 0;
    let is_fn_key = (0x70..=0x7B).contains(&parsed.vk);
    if !has_mod && !is_fn_key {
        return Err("普通按键需搭配 Ctrl / Alt / Shift 组合，或直接单按 F1~F12".to_string());
    }

    // Reject critical Windows OS-reserved shortcuts so users cannot hijack system window controls
    let pure_mods = parsed.modifiers & (MOD_CONTROL | MOD_ALT | MOD_SHIFT);
    if (pure_mods == MOD_ALT && matches!(parsed.vk, 0x73 | 0x09 | 0x20))
        || (pure_mods == (MOD_ALT | MOD_SHIFT) && parsed.vk == 0x09)
    {
        return Err("该快捷键为 Windows 系统保留组合键（如 Alt+F4 / Alt+Tab / Alt+Space），请改用其他组合".to_string());
    }

    let mut parts: Vec<String> = Vec::with_capacity(4);
    if (parsed.modifiers & MOD_CONTROL) != 0 {
        parts.push("Ctrl".to_string());
    }
    if (parsed.modifiers & MOD_SHIFT) != 0 {
        parts.push("Shift".to_string());
    }
    if (parsed.modifiers & MOD_ALT) != 0 {
        parts.push("Alt".to_string());
    }
    let key_label = match parsed.vk {
        v if (b'A' as u32..=b'Z' as u32).contains(&v)
            || (b'0' as u32..=b'9' as u32).contains(&v) =>
        {
            (v as u8 as char).to_string()
        }
        v if (0x70..=0x7B).contains(&v) => format!("F{}", v - 0x6F),
        0x09 => "Tab".to_string(),
        0x20 => "Space".to_string(),
        0xC0 => "`".to_string(),
        0xBD => "-".to_string(),
        0xBB => "=".to_string(),
        0xDB => "[".to_string(),
        0xDD => "]".to_string(),
        0x2D => "Insert".to_string(),
        0x24 => "Home".to_string(),
        0x23 => "End".to_string(),
        0x21 => "PageUp".to_string(),
        0x22 => "PageDown".to_string(),
        _ => return Err(format!("不支持的主键: {}", spec)),
    };
    parts.push(key_label);
    let _ = MOD_NOREPEAT;
    Ok((parsed, parts.join("+")))
}

/// Checks whether a primary hotkey collides with enabled HUD quick-mark / undo hotkeys
/// (`<prefix>+1..=5` or `<prefix>+X`). Returns a human-readable Chinese conflict message if so.
pub fn check_primary_vs_hud_hotkey_conflict(
    primary_spec: &str,
    hud_hotkey_enabled: bool,
    hud_modifier_prefix: &str,
) -> Option<String> {
    if !hud_hotkey_enabled {
        return None;
    }
    let parsed = parse_hotkey_spec(primary_spec).ok()?;
    let hud_mods = parse_modifier_prefix(hud_modifier_prefix).ok()?;
    if parsed.modifiers != hud_mods {
        return None;
    }
    if (b'1' as u32..=b'5' as u32).contains(&parsed.vk) {
        let digit = parsed.vk as u8 as char;
        return Some(format!(
            "{}+{} 与已启用的 HUD 快捷标点（{}+1~5 / {}+{}）冲突，请更换组合键或调整 HUD 快捷前缀",
            hud_modifier_prefix, digit, hud_modifier_prefix, hud_modifier_prefix, HUD_UNDO_KEY_LABEL
        ));
    }
    if parsed.vk == HUD_UNDO_VK {
        return Some(format!(
            "{}+{} 与已启用的 HUD 快捷撤销热键冲突，请更换组合键或调整 HUD 快捷前缀",
            hud_modifier_prefix, HUD_UNDO_KEY_LABEL
        ));
    }
    None
}

pub fn parse_modifier_prefix(prefix: &str) -> Result<u32, String> {
    #[cfg(windows)]
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT,
    };

    #[cfg(not(windows))]
    const MOD_ALT: u32 = 0x0001;
    #[cfg(not(windows))]
    const MOD_CONTROL: u32 = 0x0002;
    #[cfg(not(windows))]
    const MOD_SHIFT: u32 = 0x0004;
    #[cfg(not(windows))]
    const MOD_NOREPEAT: u32 = 0x4000;

    let mut modifiers = MOD_NOREPEAT;
    let mut has_mod = false;
    for part in prefix.split('+').map(|s| s.trim()).filter(|s| !s.is_empty()) {
        match part.to_ascii_uppercase().as_str() {
            "ALT" => {
                modifiers |= MOD_ALT;
                has_mod = true;
            }
            "CTRL" | "CONTROL" => {
                modifiers |= MOD_CONTROL;
                has_mod = true;
            }
            "SHIFT" => {
                modifiers |= MOD_SHIFT;
                has_mod = true;
            }
            _ => return Err(format!("不支持的 HUD 快捷前缀: {}", prefix)),
        }
    }
    if !has_mod {
        return Err("HUD 快捷前缀不能为空".to_string());
    }
    Ok(modifiers)
}

fn build_status(
    toggle_spec: &str,
    toggle_ok: bool,
    sync_spec: &str,
    sync_ok: bool,
    find_nearest_spec: &str,
    find_nearest_ok: bool,
    quick_peek_spec: &str,
    quick_peek_ok: bool,
) -> HotkeyStatus {
    let mut occupied = Vec::new();
    if !toggle_ok {
        occupied.push(toggle_spec.to_string());
    }
    if !sync_ok {
        occupied.push(sync_spec.to_string());
    }
    if !find_nearest_ok {
        occupied.push(find_nearest_spec.to_string());
    }
    if !quick_peek_ok {
        occupied.push(quick_peek_spec.to_string());
    }
    let warning = if occupied.is_empty() {
        None
    } else {
        Some(format!(
            "热键 {} 已被其他程序占用，可在设置中更换组合键",
            occupied.join(" / ")
        ))
    };
    HotkeyStatus {
        toggle_registered: toggle_ok,
        sync_registered: sync_ok,
        find_nearest_registered: find_nearest_ok,
        quick_peek_registered: quick_peek_ok,
        warning,
    }
}

struct PendingRebind {
    toggle_spec: String,
    sync_spec: String,
    find_nearest_spec: String,
    quick_peek_spec: String,
    toggle: ParsedHotkey,
    sync: ParsedHotkey,
    find_nearest: ParsedHotkey,
    quick_peek: ParsedHotkey,
    reply: mpsc::Sender<HotkeyStatus>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct HudHotkeyDesired {
    modifier_prefix: String,
    active_slots: usize,
    undo_active: bool,
}

impl Default for HudHotkeyDesired {
    fn default() -> Self {
        Self {
            modifier_prefix: "Alt".to_string(),
            active_slots: 0,
            undo_active: false,
        }
    }
}

struct PendingHudSync {
    desired: HudHotkeyDesired,
    reply: Option<mpsc::Sender<HudHotkeySyncReport>>,
}

struct PendingHudProbe {
    modifier_prefix: String,
    max_slots: usize,
    reply: mpsc::Sender<HudHotkeySyncReport>,
}

struct PendingSingleProbe {
    candidate: ParsedHotkey,
    reply: mpsc::Sender<bool>,
}

struct PendingSuspend {
    suspended: bool,
    reply: mpsc::Sender<()>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct MinigameHotkeyDesired {
    toggle: Option<ParsedHotkey>,
    stop: Option<ParsedHotkey>,
}

struct PendingMinigameSync {
    desired: MinigameHotkeyDesired,
    reply: Option<mpsc::Sender<(bool, bool)>>,
}

enum HotkeyThreadCmd {
    Rebind(PendingRebind),
    HudSync(PendingHudSync),
    HudProbe(PendingHudProbe),
    SingleProbe(PendingSingleProbe),
    MinigameSync(PendingMinigameSync),
    Suspend(PendingSuspend),
    Shutdown,
}

const MINIGAME_TOGGLE_ID: i32 = 5;
const MINIGAME_STOP_ID: i32 = 6;
const HUD_SLOT_BASE_ID: i32 = 10;
const HUD_UNDO_ID: i32 = 15;
const HUD_PROBE_ID: i32 = 16;
const HUD_MAX_SLOTS: usize = 5;

#[cfg(windows)]
unsafe fn apply_hud_hotkeys_win32(
    desired: &HudHotkeyDesired,
    cur_toggle: ParsedHotkey,
    cur_sync: ParsedHotkey,
    cur_find_nearest: ParsedHotkey,
    cur_quick_peek: ParsedHotkey,
    cur_bindings: &mut [Option<ParsedHotkey>; 6],
) -> HudHotkeySyncReport {
    use std::ptr;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey};

    let mods_opt = parse_modifier_prefix(&desired.modifier_prefix).ok();
    let slots = desired.active_slots.min(HUD_MAX_SLOTS);
    let mut target: [Option<ParsedHotkey>; 6] = [None; 6];
    if let Some(mods) = mods_opt {
        for i in 0..slots {
            let cand = ParsedHotkey {
                modifiers: mods,
                vk: (b'1' + i as u8) as u32,
            };
            if cand != cur_toggle
                && cand != cur_sync
                && cand != cur_find_nearest
                && cand != cur_quick_peek
            {
                target[i] = Some(cand);
            }
        }
        if desired.undo_active {
            let undo_cand = ParsedHotkey {
                modifiers: mods,
                vk: HUD_UNDO_VK,
            };
            if undo_cand != cur_toggle
                && undo_cand != cur_sync
                && undo_cand != cur_find_nearest
                && undo_cand != cur_quick_peek
            {
                target[5] = Some(undo_cand);
            }
        }
    }

    // 1. Unregister any changed or deactivated HUD bindings first
    for idx in 0..6 {
        if cur_bindings[idx] != target[idx] && cur_bindings[idx].is_some() {
            let hk_id = if idx < 5 {
                HUD_SLOT_BASE_ID + idx as i32
            } else {
                HUD_UNDO_ID
            };
            UnregisterHotKey(ptr::null_mut(), hk_id);
            cur_bindings[idx] = None;
        }
    }

    // 2. Register newly activated HUD bindings
    for idx in 0..6 {
        if let Some(want) = target[idx] {
            if cur_bindings[idx].is_none() {
                let hk_id = if idx < 5 {
                    HUD_SLOT_BASE_ID + idx as i32
                } else {
                    HUD_UNDO_ID
                };
                if RegisterHotKey(ptr::null_mut(), hk_id, want.modifiers, want.vk) != 0 {
                    cur_bindings[idx] = Some(want);
                }
            }
        }
    }

    let registered_slots = (0..slots)
        .filter(|&i| cur_bindings[i].is_some())
        .collect();
    let failed_slots = (0..slots)
        .filter(|&i| cur_bindings[i].is_none())
        .collect();
    HudHotkeySyncReport {
        registered_slots,
        failed_slots,
        undo_registered: cur_bindings[5].is_some(),
        undo_failed: desired.undo_active && cur_bindings[5].is_none(),
    }
}

#[cfg(windows)]
unsafe fn probe_hud_hotkeys_win32(
    modifier_prefix: &str,
    max_slots: usize,
    cur_toggle: ParsedHotkey,
    cur_sync: ParsedHotkey,
    cur_find_nearest: ParsedHotkey,
    cur_quick_peek: ParsedHotkey,
    cur_bindings: &[Option<ParsedHotkey>; 6],
) -> HudHotkeySyncReport {
    use std::ptr;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey};

    let slots = max_slots.min(HUD_MAX_SLOTS);
    let Ok(mods) = parse_modifier_prefix(modifier_prefix) else {
        return HudHotkeySyncReport {
            registered_slots: Vec::new(),
            failed_slots: (0..slots).collect(),
            undo_registered: false,
            undo_failed: true,
        };
    };

    let probe_one = |cand: ParsedHotkey| -> bool {
        if cand == cur_toggle
            || cand == cur_sync
            || cand == cur_find_nearest
            || cand == cur_quick_peek
        {
            return false;
        }
        if cur_bindings.iter().any(|b| *b == Some(cand)) {
            return true;
        }
        if RegisterHotKey(ptr::null_mut(), HUD_PROBE_ID, cand.modifiers, cand.vk) != 0 {
            UnregisterHotKey(ptr::null_mut(), HUD_PROBE_ID);
            true
        } else {
            false
        }
    };

    let mut registered_slots = Vec::new();
    let mut failed_slots = Vec::new();
    for i in 0..slots {
        let cand = ParsedHotkey {
            modifiers: mods,
            vk: (b'1' + i as u8) as u32,
        };
        if probe_one(cand) {
            registered_slots.push(i);
        } else {
            failed_slots.push(i);
        }
    }
    let undo_ok = probe_one(ParsedHotkey {
        modifiers: mods,
        vk: HUD_UNDO_VK,
    });
    HudHotkeySyncReport {
        registered_slots,
        failed_slots,
        undo_registered: undo_ok,
        undo_failed: !undo_ok,
    }
}

/// Manages standard OS global hotkeys using Win32 `RegisterHotKey` ONLY.
/// Never installs any low-level keyboard hook or inspects other processes.
pub struct HotkeyController {
    #[cfg(windows)]
    thread_id: u32,
    #[cfg(windows)]
    thread_handle: Mutex<Option<std::thread::JoinHandle<()>>>,
    #[cfg(windows)]
    cmd_tx: Mutex<mpsc::Sender<HotkeyThreadCmd>>,
    last_hud_desired: Mutex<HudHotkeyDesired>,
    last_hud_report: Arc<Mutex<HudHotkeySyncReport>>,
    initial_status: HotkeyStatus,
}

impl HotkeyController {
    pub fn initial_status(&self) -> HotkeyStatus {
        self.initial_status.clone()
    }

    #[cfg(windows)]
    fn dispatch_cmd(&self, cmd: HotkeyThreadCmd) {
        if let Ok(tx) = self.cmd_tx.lock() {
            let _ = tx.send(cmd);
        }
        unsafe {
            use windows_sys::Win32::UI::WindowsAndMessaging::{PostThreadMessageW, WM_APP};
            PostThreadMessageW(self.thread_id, WM_APP + 1, 0, 0);
        }
    }

    #[cfg(windows)]
    pub fn start<F>(
        toggle_spec: &str,
        sync_spec: &str,
        find_nearest_spec: &str,
        quick_peek_spec: &str,
        callback: F,
    ) -> Result<Self, String>
    where
        F: Fn(HotkeyAction) + Send + 'static,
    {
        use std::ptr;
        use windows_sys::Win32::System::Threading::GetCurrentThreadId;
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey};
        use windows_sys::Win32::UI::WindowsAndMessaging::{GetMessageW, MSG, WM_APP, WM_HOTKEY};

        let toggle_spec_owned = toggle_spec.to_string();
        let sync_spec_owned = sync_spec.to_string();
        let find_nearest_spec_owned = find_nearest_spec.to_string();
        let quick_peek_spec_owned = quick_peek_spec.to_string();
        let init_toggle = parse_hotkey_spec(toggle_spec)
            .unwrap_or_else(|_| parse_hotkey_spec("Alt+M").unwrap());
        let init_sync = parse_hotkey_spec(sync_spec)
            .unwrap_or_else(|_| parse_hotkey_spec("Alt+S").unwrap());
        let init_find_nearest = parse_hotkey_spec(find_nearest_spec)
            .unwrap_or_else(|_| parse_hotkey_spec("Alt+N").unwrap());
        let init_quick_peek = parse_hotkey_spec(quick_peek_spec)
            .unwrap_or_else(|_| parse_hotkey_spec("Alt+Q").unwrap());

        let (cmd_tx, cmd_rx) = mpsc::channel::<HotkeyThreadCmd>();
        let last_hud_report: Arc<Mutex<HudHotkeySyncReport>> =
            Arc::new(Mutex::new(HudHotkeySyncReport::default()));
        let last_hud_report_clone = last_hud_report.clone();
        let (tx, rx) = mpsc::channel::<(u32, HotkeyStatus)>();

        let thread_handle = std::thread::Builder::new()
            .name("win32-hotkey-loop".to_string())
            .spawn(move || unsafe {
                let tid = GetCurrentThreadId();
                let mut cur_toggle = init_toggle;
                let mut cur_sync = init_sync;
                let mut cur_find_nearest = init_find_nearest;
                let mut cur_quick_peek = init_quick_peek;
                let mut cur_hud_desired = HudHotkeyDesired::default();
                let mut cur_hud_bindings: [Option<ParsedHotkey>; 6] = [None; 6];
                let mut cur_minigame_desired = MinigameHotkeyDesired::default();
                let mut cur_minigame_toggle: Option<ParsedHotkey> = None;
                let mut cur_minigame_stop: Option<ParsedHotkey> = None;
                let mut is_suspended = false;
                let mut toggle_registered =
                    RegisterHotKey(ptr::null_mut(), 1, cur_toggle.modifiers, cur_toggle.vk) != 0;
                let mut sync_registered =
                    RegisterHotKey(ptr::null_mut(), 2, cur_sync.modifiers, cur_sync.vk) != 0;
                let mut find_nearest_registered = RegisterHotKey(
                    ptr::null_mut(),
                    3,
                    cur_find_nearest.modifiers,
                    cur_find_nearest.vk,
                ) != 0;
                let mut quick_peek_registered = RegisterHotKey(
                    ptr::null_mut(),
                    4,
                    cur_quick_peek.modifiers,
                    cur_quick_peek.vk,
                ) != 0;
                let status = build_status(
                    &toggle_spec_owned,
                    toggle_registered,
                    &sync_spec_owned,
                    sync_registered,
                    &find_nearest_spec_owned,
                    find_nearest_registered,
                    &quick_peek_spec_owned,
                    quick_peek_registered,
                );
                let _ = tx.send((tid, status));

                let mut msg: MSG = std::mem::zeroed();
                'msg_loop: while GetMessageW(&mut msg, ptr::null_mut(), 0, 0) > 0 {
                    if msg.message == WM_HOTKEY {
                        match msg.wParam as i32 {
                            1 => callback(HotkeyAction::ToggleAndSync),
                            2 => callback(HotkeyAction::SyncNow),
                            3 => callback(HotkeyAction::FindNearest),
                            4 => callback(HotkeyAction::QuickPeek),
                            MINIGAME_TOGGLE_ID => callback(HotkeyAction::ToggleMinigame),
                            MINIGAME_STOP_ID => callback(HotkeyAction::EmergencyStopMinigame),
                            id if (HUD_SLOT_BASE_ID..HUD_SLOT_BASE_ID + HUD_MAX_SLOTS as i32)
                                .contains(&id) =>
                            {
                                callback(HotkeyAction::QuickMarkSlot(
                                    (id - HUD_SLOT_BASE_ID) as usize,
                                ));
                            }
                            HUD_UNDO_ID => callback(HotkeyAction::QuickUndo),
                            _ => {}
                        }
                    } else if msg.message == WM_APP + 1 {
                        while let Ok(cmd) = cmd_rx.try_recv() {
                            match cmd {
                                HotkeyThreadCmd::Rebind(rebind) => {
                                    is_suspended = false;
                                    // Temporarily drop any HUD binding colliding with new primary hotkeys
                                    for idx in 0..6 {
                                        if let Some(b) = cur_hud_bindings[idx] {
                                            if b == rebind.toggle
                                                || b == rebind.sync
                                                || b == rebind.find_nearest
                                                || b == rebind.quick_peek
                                            {
                                                let hk_id = if idx < 5 {
                                                    HUD_SLOT_BASE_ID + idx as i32
                                                } else {
                                                    HUD_UNDO_ID
                                                };
                                                UnregisterHotKey(ptr::null_mut(), hk_id);
                                                cur_hud_bindings[idx] = None;
                                            }
                                        }
                                    }
                                    UnregisterHotKey(ptr::null_mut(), 1);
                                    UnregisterHotKey(ptr::null_mut(), 2);
                                    UnregisterHotKey(ptr::null_mut(), 3);
                                    UnregisterHotKey(ptr::null_mut(), 4);
                                    let t_ok = RegisterHotKey(
                                        ptr::null_mut(),
                                        1,
                                        rebind.toggle.modifiers,
                                        rebind.toggle.vk,
                                    ) != 0;
                                    let s_ok = RegisterHotKey(
                                        ptr::null_mut(),
                                        2,
                                        rebind.sync.modifiers,
                                        rebind.sync.vk,
                                    ) != 0;
                                    let f_ok = RegisterHotKey(
                                        ptr::null_mut(),
                                        3,
                                        rebind.find_nearest.modifiers,
                                        rebind.find_nearest.vk,
                                    ) != 0;
                                    let q_ok = RegisterHotKey(
                                        ptr::null_mut(),
                                        4,
                                        rebind.quick_peek.modifiers,
                                        rebind.quick_peek.vk,
                                    ) != 0;

                                    if t_ok && s_ok && f_ok && q_ok {
                                        cur_toggle = rebind.toggle;
                                        cur_sync = rebind.sync;
                                        cur_find_nearest = rebind.find_nearest;
                                        cur_quick_peek = rebind.quick_peek;
                                        toggle_registered = true;
                                        sync_registered = true;
                                        find_nearest_registered = true;
                                        quick_peek_registered = true;
                                    } else {
                                        // Roll back to previous bindings if any new binding failed
                                        UnregisterHotKey(ptr::null_mut(), 1);
                                        UnregisterHotKey(ptr::null_mut(), 2);
                                        UnregisterHotKey(ptr::null_mut(), 3);
                                        UnregisterHotKey(ptr::null_mut(), 4);
                                        toggle_registered = RegisterHotKey(
                                            ptr::null_mut(),
                                            1,
                                            cur_toggle.modifiers,
                                            cur_toggle.vk,
                                        ) != 0;
                                        sync_registered = RegisterHotKey(
                                            ptr::null_mut(),
                                            2,
                                            cur_sync.modifiers,
                                            cur_sync.vk,
                                        ) != 0;
                                        find_nearest_registered = RegisterHotKey(
                                            ptr::null_mut(),
                                            3,
                                            cur_find_nearest.modifiers,
                                            cur_find_nearest.vk,
                                        ) != 0;
                                        quick_peek_registered = RegisterHotKey(
                                            ptr::null_mut(),
                                            4,
                                            cur_quick_peek.modifiers,
                                            cur_quick_peek.vk,
                                        ) != 0;
                                    }
                                    let hud_rep = apply_hud_hotkeys_win32(
                                        &cur_hud_desired,
                                        cur_toggle,
                                        cur_sync,
                                        cur_find_nearest,
                                        cur_quick_peek,
                                        &mut cur_hud_bindings,
                                    );
                                    if let Ok(mut rep_guard) = last_hud_report_clone.lock() {
                                        *rep_guard = hud_rep;
                                    }

                                    let st = build_status(
                                        &rebind.toggle_spec,
                                        t_ok,
                                        &rebind.sync_spec,
                                        s_ok,
                                        &rebind.find_nearest_spec,
                                        f_ok,
                                        &rebind.quick_peek_spec,
                                        q_ok,
                                    );
                                    let _ = rebind.reply.send(st);
                                }
                                HotkeyThreadCmd::HudSync(req) => {
                                    cur_hud_desired = req.desired;
                                    let report = if is_suspended {
                                        HudHotkeySyncReport::default()
                                    } else {
                                        apply_hud_hotkeys_win32(
                                            &cur_hud_desired,
                                            cur_toggle,
                                            cur_sync,
                                            cur_find_nearest,
                                            cur_quick_peek,
                                            &mut cur_hud_bindings,
                                        )
                                    };
                                    if let Ok(mut rep_guard) = last_hud_report_clone.lock() {
                                        *rep_guard = report.clone();
                                    }
                                    if let Some(reply) = req.reply {
                                        let _ = reply.send(report);
                                    }
                                }
                                HotkeyThreadCmd::HudProbe(req) => {
                                    let report = probe_hud_hotkeys_win32(
                                        &req.modifier_prefix,
                                        req.max_slots,
                                        cur_toggle,
                                        cur_sync,
                                        cur_find_nearest,
                                        cur_quick_peek,
                                        &cur_hud_bindings,
                                    );
                                    let _ = req.reply.send(report);
                                }
                                HotkeyThreadCmd::MinigameSync(req) => {
                                    cur_minigame_desired = req.desired;
                                    let (tog_ok, stp_ok) = if is_suspended {
                                        (false, false)
                                    } else {
                                        let want_t = cur_minigame_desired.toggle.filter(|&k| {
                                            k != cur_toggle
                                                && k != cur_sync
                                                && k != cur_find_nearest
                                                && k != cur_quick_peek
                                        });
                                        let want_s = cur_minigame_desired.stop.filter(|&k| {
                                            k != cur_toggle
                                                && k != cur_sync
                                                && k != cur_find_nearest
                                                && k != cur_quick_peek
                                                && Some(k) != want_t
                                        });
                                        if cur_minigame_toggle != want_t {
                                            if cur_minigame_toggle.is_some() {
                                                UnregisterHotKey(ptr::null_mut(), MINIGAME_TOGGLE_ID);
                                                cur_minigame_toggle = None;
                                            }
                                            if let Some(k) = want_t {
                                                if RegisterHotKey(
                                                    ptr::null_mut(),
                                                    MINIGAME_TOGGLE_ID,
                                                    k.modifiers,
                                                    k.vk,
                                                ) != 0
                                                {
                                                    cur_minigame_toggle = Some(k);
                                                }
                                            }
                                        }
                                        if cur_minigame_stop != want_s {
                                            if cur_minigame_stop.is_some() {
                                                UnregisterHotKey(ptr::null_mut(), MINIGAME_STOP_ID);
                                                cur_minigame_stop = None;
                                            }
                                            if let Some(k) = want_s {
                                                if RegisterHotKey(
                                                    ptr::null_mut(),
                                                    MINIGAME_STOP_ID,
                                                    k.modifiers,
                                                    k.vk,
                                                ) != 0
                                                {
                                                    cur_minigame_stop = Some(k);
                                                }
                                            }
                                        }
                                        (cur_minigame_toggle.is_some(), cur_minigame_stop.is_some())
                                    };
                                    if let Some(reply) = req.reply {
                                        let _ = reply.send((tog_ok, stp_ok));
                                    }
                                }
                                HotkeyThreadCmd::Suspend(req) => {
                                    if req.suspended && !is_suspended {
                                        is_suspended = true;
                                        UnregisterHotKey(ptr::null_mut(), 1);
                                        UnregisterHotKey(ptr::null_mut(), 2);
                                        UnregisterHotKey(ptr::null_mut(), 3);
                                        UnregisterHotKey(ptr::null_mut(), 4);
                                        if cur_minigame_toggle.is_some() {
                                            UnregisterHotKey(ptr::null_mut(), MINIGAME_TOGGLE_ID);
                                            cur_minigame_toggle = None;
                                        }
                                        if cur_minigame_stop.is_some() {
                                            UnregisterHotKey(ptr::null_mut(), MINIGAME_STOP_ID);
                                            cur_minigame_stop = None;
                                        }
                                        toggle_registered = false;
                                        sync_registered = false;
                                        find_nearest_registered = false;
                                        quick_peek_registered = false;
                                        for idx in 0..6 {
                                            if cur_hud_bindings[idx].is_some() {
                                                let hk_id = if idx < 5 {
                                                    HUD_SLOT_BASE_ID + idx as i32
                                                } else {
                                                    HUD_UNDO_ID
                                                };
                                                UnregisterHotKey(ptr::null_mut(), hk_id);
                                                cur_hud_bindings[idx] = None;
                                            }
                                        }
                                    } else if !req.suspended && is_suspended {
                                        is_suspended = false;
                                        toggle_registered = RegisterHotKey(
                                            ptr::null_mut(),
                                            1,
                                            cur_toggle.modifiers,
                                            cur_toggle.vk,
                                        ) != 0;
                                        sync_registered = RegisterHotKey(
                                            ptr::null_mut(),
                                            2,
                                            cur_sync.modifiers,
                                            cur_sync.vk,
                                        ) != 0;
                                        find_nearest_registered = RegisterHotKey(
                                            ptr::null_mut(),
                                            3,
                                            cur_find_nearest.modifiers,
                                            cur_find_nearest.vk,
                                        ) != 0;
                                        quick_peek_registered = RegisterHotKey(
                                            ptr::null_mut(),
                                            4,
                                            cur_quick_peek.modifiers,
                                            cur_quick_peek.vk,
                                        ) != 0;
                                        if let Some(k) = cur_minigame_desired.toggle {
                                            if RegisterHotKey(
                                                ptr::null_mut(),
                                                MINIGAME_TOGGLE_ID,
                                                k.modifiers,
                                                k.vk,
                                            ) != 0
                                            {
                                                cur_minigame_toggle = Some(k);
                                            }
                                        }
                                        if let Some(k) = cur_minigame_desired.stop {
                                            if RegisterHotKey(
                                                ptr::null_mut(),
                                                MINIGAME_STOP_ID,
                                                k.modifiers,
                                                k.vk,
                                            ) != 0
                                            {
                                                cur_minigame_stop = Some(k);
                                            }
                                        }
                                        let report = apply_hud_hotkeys_win32(
                                            &cur_hud_desired,
                                            cur_toggle,
                                            cur_sync,
                                            cur_find_nearest,
                                            cur_quick_peek,
                                            &mut cur_hud_bindings,
                                        );
                                        if let Ok(mut rep_guard) = last_hud_report_clone.lock() {
                                            *rep_guard = report;
                                        }
                                    }
                                    let _ = req.reply.send(());
                                }
                                HotkeyThreadCmd::SingleProbe(req) => {
                                    let owned_by_us = !is_suspended
                                        && ((req.candidate == cur_toggle && toggle_registered)
                                            || (req.candidate == cur_sync && sync_registered)
                                            || (req.candidate == cur_find_nearest
                                                && find_nearest_registered)
                                            || (req.candidate == cur_quick_peek
                                                && quick_peek_registered)
                                            || cur_minigame_toggle == Some(req.candidate)
                                            || cur_minigame_stop == Some(req.candidate)
                                            || cur_hud_bindings
                                                .iter()
                                                .any(|b| *b == Some(req.candidate)));
                                    let available = if owned_by_us {
                                        true
                                    } else if RegisterHotKey(
                                        ptr::null_mut(),
                                        HUD_PROBE_ID,
                                        req.candidate.modifiers,
                                        req.candidate.vk,
                                    ) != 0
                                    {
                                        UnregisterHotKey(ptr::null_mut(), HUD_PROBE_ID);
                                        true
                                    } else {
                                        false
                                    };
                                    let _ = req.reply.send(available);
                                }
                                HotkeyThreadCmd::Shutdown => {
                                    break 'msg_loop;
                                }
                            }
                        }
                    }
                }
                for idx in 0..6 {
                    if cur_hud_bindings[idx].is_some() {
                        let hk_id = if idx < 5 {
                            HUD_SLOT_BASE_ID + idx as i32
                        } else {
                            HUD_UNDO_ID
                        };
                        UnregisterHotKey(ptr::null_mut(), hk_id);
                    }
                }
                if cur_minigame_toggle.is_some() {
                    UnregisterHotKey(ptr::null_mut(), MINIGAME_TOGGLE_ID);
                }
                if cur_minigame_stop.is_some() {
                    UnregisterHotKey(ptr::null_mut(), MINIGAME_STOP_ID);
                }
                UnregisterHotKey(ptr::null_mut(), 1);
                UnregisterHotKey(ptr::null_mut(), 2);
                UnregisterHotKey(ptr::null_mut(), 3);
                UnregisterHotKey(ptr::null_mut(), 4);
            })
            .map_err(|e| format!("启动热键线程失败: {}", e))?;

        let (thread_id, initial_status) = rx
            .recv_timeout(Duration::from_secs(2))
            .map_err(|_| "热键线程初始化未响应".to_string())?;
        Ok(Self {
            thread_id,
            thread_handle: Mutex::new(Some(thread_handle)),
            cmd_tx: Mutex::new(cmd_tx),
            last_hud_desired: Mutex::new(HudHotkeyDesired::default()),
            last_hud_report,
            initial_status,
        })
    }

    #[cfg(not(windows))]
    pub fn start<F>(
        _toggle_spec: &str,
        _sync_spec: &str,
        _find_nearest_spec: &str,
        _quick_peek_spec: &str,
        _callback: F,
    ) -> Result<Self, String>
    where
        F: Fn(HotkeyAction) + Send + 'static,
    {
        Ok(Self {
            last_hud_desired: Mutex::new(HudHotkeyDesired::default()),
            last_hud_report: Arc::new(Mutex::new(HudHotkeySyncReport::default())),
            initial_status: HotkeyStatus {
                toggle_registered: true,
                sync_registered: true,
                find_nearest_registered: true,
                quick_peek_registered: true,
                warning: None,
            },
        })
    }

    /// Dynamically registers/updates the minigame manual toggle hotkey (`Alt+G`) and optional
    /// emergency-stop hotkey (`Alt+F10`, registered only while a minigame session is active).
    pub fn sync_minigame_hotkeys(
        &self,
        toggle_spec: Option<&str>,
        stop_spec: Option<&str>,
    ) -> (bool, bool) {
        let next = MinigameHotkeyDesired {
            toggle: toggle_spec.and_then(|s| parse_hotkey_spec(s).ok()),
            stop: stop_spec.and_then(|s| parse_hotkey_spec(s).ok()),
        };
        // The worker owns the actual registration. An unchanged request may have
        // failed on a conflict or timed out, so never report the desired state as success.
        #[cfg(not(windows))]
        {
            return (next.toggle.is_some(), next.stop.is_some());
        }
        #[cfg(windows)]
        {
            let (tx, rx) = mpsc::channel();
            self.dispatch_cmd(HotkeyThreadCmd::MinigameSync(PendingMinigameSync {
                desired: next,
                reply: Some(tx),
            }));
            rx.recv_timeout(Duration::from_millis(400))
                .unwrap_or((false, false))
        }
    }

    /// Temporarily suspends/resumes all OS global hotkeys while the Settings hotkey recorder is armed.
    pub fn set_suspended(&self, suspended: bool) {
        #[cfg(not(windows))]
        {
            let _ = suspended;
            return;
        }
        #[cfg(windows)]
        {
            let (tx, rx) = mpsc::channel();
            self.dispatch_cmd(HotkeyThreadCmd::Suspend(PendingSuspend {
                suspended,
                reply: tx,
            }));
            let _ = rx.recv_timeout(Duration::from_millis(400));
        }
    }

    /// Probes whether a single parsed hotkey can be registered cleanly in Windows right now.
    pub fn probe_single_hotkey(&self, candidate: ParsedHotkey) -> bool {
        #[cfg(not(windows))]
        {
            let _ = candidate;
            return true;
        }
        #[cfg(windows)]
        {
            let (tx, rx) = mpsc::channel();
            self.dispatch_cmd(HotkeyThreadCmd::SingleProbe(PendingSingleProbe {
                candidate,
                reply: tx,
            }));
            rx.recv_timeout(Duration::from_millis(400)).unwrap_or(false)
        }
    }

    /// Dynamically registers/unregisters Mode A HUD quick-mark hotkeys (`<prefix>+1..N` and `<prefix>+X`).
    /// No-ops with zero Win32 syscalls when desired state is unchanged, returning the cached OS report.
    pub fn sync_hud_hotkeys(
        &self,
        modifier_prefix: &str,
        active_slots: usize,
        undo_active: bool,
    ) -> HudHotkeySyncReport {
        let next = HudHotkeyDesired {
            modifier_prefix: modifier_prefix.to_string(),
            active_slots: active_slots.min(HUD_MAX_SLOTS),
            undo_active,
        };
        let Ok(mut last) = self.last_hud_desired.lock() else {
            return self
                .last_hud_report
                .lock()
                .map(|g| g.clone())
                .unwrap_or_default();
        };
        if *last == next {
            return self
                .last_hud_report
                .lock()
                .map(|g| g.clone())
                .unwrap_or_default();
        }
        *last = next.clone();

        #[cfg(not(windows))]
        {
            let rep = HudHotkeySyncReport {
                registered_slots: (0..active_slots.min(HUD_MAX_SLOTS)).collect(),
                failed_slots: Vec::new(),
                undo_registered: undo_active,
                undo_failed: false,
            };
            if let Ok(mut g) = self.last_hud_report.lock() {
                *g = rep.clone();
            }
            return rep;
        }
        #[cfg(windows)]
        {
            let (tx, rx) = mpsc::channel();
            self.dispatch_cmd(HotkeyThreadCmd::HudSync(PendingHudSync {
                desired: next,
                reply: Some(tx),
            }));
            drop(last);
            rx.recv_timeout(Duration::from_millis(250)).unwrap_or_else(|_| {
                self.last_hud_report
                    .lock()
                    .map(|g| g.clone())
                    .unwrap_or_default()
            })
        }
    }

    /// Probes whether `<prefix>+1..max_slots` and `<prefix>+X` can be registered cleanly in Windows
    /// without leaving any temporary bindings behind.
    pub fn probe_hud_hotkeys(
        &self,
        modifier_prefix: &str,
        max_slots: usize,
    ) -> HudHotkeySyncReport {
        let clamped = max_slots.min(HUD_MAX_SLOTS);
        #[cfg(not(windows))]
        {
            let _ = modifier_prefix;
            return HudHotkeySyncReport {
                registered_slots: (0..clamped).collect(),
                failed_slots: Vec::new(),
                undo_registered: true,
                undo_failed: false,
            };
        }
        #[cfg(windows)]
        {
            let (tx, rx) = mpsc::channel();
            self.dispatch_cmd(HotkeyThreadCmd::HudProbe(PendingHudProbe {
                modifier_prefix: modifier_prefix.to_string(),
                max_slots: clamped,
                reply: tx,
            }));
            rx.recv_timeout(Duration::from_millis(500)).unwrap_or_default()
        }
    }

    /// Synchronous variant used by tests to inspect exact OS hotkey registration state.
    pub fn sync_hud_hotkeys_and_wait(
        &self,
        modifier_prefix: &str,
        active_slots: usize,
        undo_active: bool,
    ) -> Result<HudHotkeySyncReport, String> {
        let next = HudHotkeyDesired {
            modifier_prefix: modifier_prefix.to_string(),
            active_slots: active_slots.min(HUD_MAX_SLOTS),
            undo_active,
        };
        let Ok(mut last) = self.last_hud_desired.lock() else {
            return Err("HUD 热键状态锁异常".to_string());
        };
        *last = next.clone();

        #[cfg(not(windows))]
        {
            return Ok(HudHotkeySyncReport {
                registered_slots: (0..active_slots.min(HUD_MAX_SLOTS)).collect(),
                failed_slots: Vec::new(),
                undo_registered: undo_active,
                undo_failed: false,
            });
        }
        #[cfg(windows)]
        {
            let (tx, rx) = mpsc::channel();
            self.dispatch_cmd(HotkeyThreadCmd::HudSync(PendingHudSync {
                desired: next,
                reply: Some(tx),
            }));
            drop(last);
            rx.recv_timeout(Duration::from_millis(800))
                .map_err(|_| "同步 HUD 热键超时".to_string())
        }
    }

    pub fn rebind(
        &self,
        toggle_spec: &str,
        sync_spec: &str,
        find_nearest_spec: &str,
        quick_peek_spec: &str,
    ) -> Result<HotkeyStatus, String> {
        let toggle = parse_hotkey_spec(toggle_spec)?;
        let sync = parse_hotkey_spec(sync_spec)?;
        let find_nearest = parse_hotkey_spec(find_nearest_spec)?;
        let quick_peek = parse_hotkey_spec(quick_peek_spec)?;
        if toggle == sync
            || toggle == find_nearest
            || toggle == quick_peek
            || sync == find_nearest
            || sync == quick_peek
            || find_nearest == quick_peek
        {
            return Err("四个全局快捷键不能设置为同一个组合键".to_string());
        }
        #[cfg(not(windows))]
        {
            let _ = (toggle_spec, sync_spec, find_nearest_spec, quick_peek_spec);
            return Ok(HotkeyStatus {
                toggle_registered: true,
                sync_registered: true,
                find_nearest_registered: true,
                quick_peek_registered: true,
                warning: None,
            });
        }
        #[cfg(windows)]
        {
            let (tx, rx) = mpsc::channel::<HotkeyStatus>();
            self.dispatch_cmd(HotkeyThreadCmd::Rebind(PendingRebind {
                toggle_spec: toggle_spec.to_string(),
                sync_spec: sync_spec.to_string(),
                find_nearest_spec: find_nearest_spec.to_string(),
                quick_peek_spec: quick_peek_spec.to_string(),
                toggle,
                sync,
                find_nearest,
                quick_peek,
                reply: tx,
            }));
            let st = rx
                .recv_timeout(Duration::from_millis(800))
                .map_err(|_| "更新热键超时".to_string())?;
            if let Some(warn) = &st.warning {
                return Err(warn.clone());
            }
            Ok(st)
        }
    }
}

impl Drop for HotkeyController {
    fn drop(&mut self) {
        #[cfg(windows)]
        {
            self.dispatch_cmd(HotkeyThreadCmd::Shutdown);
            if let Ok(mut g) = self.thread_handle.lock() {
                if let Some(h) = g.take() {
                    let _ = h.join();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn peek_hold_survives_delayed_samples_and_releases() {
        let mut hold = PeekHold::default();
        for _ in 0..30 {
            assert!(!hold.released(false, true));
        }
        assert!(!hold.released(true, true));
        assert!(!hold.released(false, false));
        assert!(!hold.released(false, true));
        for _ in 0..1000 {
            assert!(!hold.released(true, true));
        }
        assert!(!hold.needs_fallback());
        assert!(!hold.released(false, true));
        assert!(!hold.released(false, true));
        assert!(hold.released(false, true));

        let mut masked = PeekHold::default();
        assert!(!masked.released(false, true));
        assert!(!masked.released(false, false));
        assert!(!masked.released(false, false));
        assert!(masked.released(false, false));
    }

    #[test]
    fn hotkey_parser_supports_standard_combinations() {
        let m = parse_hotkey_spec("Alt+M").unwrap();
        assert_eq!(m.vk, b'M' as u32);
        let f8 = parse_hotkey_spec("Ctrl+Shift+F8").unwrap();
        assert_eq!(f8.vk, 0x77);
        assert!(parse_hotkey_spec("Alt+").is_err());

        // Strict primary recorder validation
        assert_eq!(
            validate_primary_hotkey_spec("alt + m").unwrap().1,
            "Alt+M"
        );
        assert_eq!(
            validate_primary_hotkey_spec("f9").unwrap().1,
            "F9"
        );
        assert_eq!(
            validate_primary_hotkey_spec("ctrl+shift+`").unwrap().1,
            "Ctrl+Shift+`"
        );
        assert!(validate_primary_hotkey_spec("Win+M").is_err());
        assert!(validate_primary_hotkey_spec("M").is_err());
        assert!(validate_primary_hotkey_spec("Space").is_err());
        assert!(validate_primary_hotkey_spec("Alt+F4").is_err());
        assert!(validate_primary_hotkey_spec("Alt+Tab").is_err());
        assert!(validate_primary_hotkey_spec("Alt+Space").is_err());

        // Bidirectional HUD hotkey conflict check
        assert!(check_primary_vs_hud_hotkey_conflict("Alt+1", true, "Alt").is_some());
        assert!(check_primary_vs_hud_hotkey_conflict("Alt+X", true, "Alt").is_some());
        assert!(check_primary_vs_hud_hotkey_conflict("Alt+M", true, "Alt").is_none());
        assert!(check_primary_vs_hud_hotkey_conflict("Alt+1", false, "Alt").is_none());
        assert!(check_primary_vs_hud_hotkey_conflict("Ctrl+Alt+3", true, "Ctrl+Alt").is_some());
    }

    #[cfg(windows)]
    #[test]
    fn live_win32_hotkey_conflict_is_detected_and_cleaned_up() {
        let ctrl1 = HotkeyController::start(
            "Ctrl+Alt+Shift+F11",
            "Ctrl+Alt+Shift+F12",
            "Ctrl+Alt+Shift+F5",
            "Ctrl+Alt+Shift+Q",
            |_| {},
        )
        .expect("first hotkey controller should start");
        assert!(ctrl1.initial_status().toggle_registered);
        assert!(ctrl1.initial_status().sync_registered);
        assert!(ctrl1.initial_status().find_nearest_registered);
        assert!(ctrl1.initial_status().quick_peek_registered);
        assert!(ctrl1.initial_status().warning.is_none());

        // Second controller trying to claim identical hotkeys must detect OS conflict cleanly
        // AND probing its own unregistered toggle hotkey must honestly report false (not ours!)
        let ctrl2 = HotkeyController::start(
            "Ctrl+Alt+Shift+F11",
            "Ctrl+Alt+Shift+F12",
            "Ctrl+Alt+Shift+F5",
            "Ctrl+Alt+Shift+Q",
            |_| {},
        )
        .expect("second hotkey controller should start");
        assert!(!ctrl2.initial_status().toggle_registered);
        assert!(!ctrl2.initial_status().sync_registered);
        assert!(!ctrl2.initial_status().find_nearest_registered);
        assert!(!ctrl2.initial_status().quick_peek_registered);
        assert!(ctrl2.initial_status().warning.is_some());
        let occupied_f11 = parse_hotkey_spec("Ctrl+Alt+Shift+F11").unwrap();
        assert!(
            !ctrl2.probe_single_hotkey(occupied_f11),
            "Unregistered startup conflict hotkey must not report available on probe"
        );

        // Rebinding ctrl1 to identical hotkeys must error cleanly
        assert!(ctrl1
            .rebind(
                "Ctrl+Alt+Shift+F10",
                "Ctrl+Alt+Shift+F10",
                "Ctrl+Alt+Shift+F5",
                "Ctrl+Alt+Shift+Q",
            )
            .is_err());
        assert!(ctrl1
            .rebind(
                "Ctrl+Alt+Shift+F10",
                "Ctrl+Alt+Shift+F9",
                "Ctrl+Alt+Shift+F10",
                "Ctrl+Alt+Shift+Q",
            )
            .is_err());
        assert!(ctrl1
            .rebind(
                "Ctrl+Alt+Shift+F10",
                "Ctrl+Alt+Shift+F9",
                "Ctrl+Alt+Shift+F5",
                "Ctrl+Alt+Shift+F10",
            )
            .is_err());

        // Suspending ctrl1 must temporarily free its hotkeys so a recorder can receive them
        ctrl1.set_suspended(true);
        let probe_while_suspended = HotkeyController::start(
            "Ctrl+Alt+Shift+F11",
            "Ctrl+Alt+Shift+F12",
            "Ctrl+Alt+Shift+F5",
            "Ctrl+Alt+Shift+Q",
            |_| {},
        )
        .expect("probe while suspended");
        assert!(probe_while_suspended.initial_status().toggle_registered);
        assert!(probe_while_suspended.initial_status().sync_registered);
        assert!(probe_while_suspended.initial_status().find_nearest_registered);
        assert!(probe_while_suspended.initial_status().quick_peek_registered);
        drop(probe_while_suspended);
        ctrl1.set_suspended(false);

        // Single hotkey probe must report free vs occupied accurately
        let free_hk = parse_hotkey_spec("Ctrl+Alt+Shift+F7").unwrap();
        assert!(ctrl1.probe_single_hotkey(free_hk));
        let blocker = HotkeyController::start(
            "Ctrl+Alt+Shift+F7",
            "Ctrl+Alt+Shift+F6",
            "Ctrl+Alt+Shift+F4",
            "Ctrl+Alt+Shift+P",
            |_| {},
        )
        .expect("blocker");
        assert!(!ctrl1.probe_single_hotkey(free_hk));
        drop(blocker);

        drop(ctrl2);
        drop(ctrl1);
    }

    #[cfg(windows)]
    #[test]
    fn hud_dynamic_hotkeys_register_release_and_avoid_primary_conflicts() {
        // Use Shift+Alt (distinct from user apps) and intentionally collide slot 2 (Shift+Alt+2)
        // with primary sync hotkey to verify conflict avoidance & failed_slots reporting!
        let ctrl = HotkeyController::start(
            "Ctrl+Alt+Shift+F9",
            "Shift+Alt+2",
            "Ctrl+Alt+Shift+F3",
            "Ctrl+Alt+Shift+W",
            |_| {},
        )
        .expect("hotkey controller should start");
        assert!(ctrl.initial_status().toggle_registered);
        assert!(ctrl.initial_status().sync_registered);
        assert!(ctrl.initial_status().find_nearest_registered);
        assert!(ctrl.initial_status().quick_peek_registered);

        // Probe must detect Shift+Alt+2 primary collision while Shift+Alt+1/3/X are free
        let probe_init = ctrl.probe_hud_hotkeys("Shift+Alt", 3);
        assert_eq!(probe_init.registered_slots, vec![0, 2]);
        assert_eq!(probe_init.failed_slots, vec![1]);
        assert!(probe_init.undo_registered);
        assert!(!probe_init.undo_failed);

        // Occupy Shift+Alt+X externally to verify live undo conflict detection
        let blocker = HotkeyController::start(
            "Shift+Alt+X",
            "Ctrl+Alt+Shift+F8",
            "Ctrl+Alt+Shift+F2",
            "Ctrl+Alt+Shift+E",
            |_| {},
        )
        .expect("blocker controller should start");
        assert!(blocker.initial_status().toggle_registered);

        let rep_blocked = ctrl
            .sync_hud_hotkeys_and_wait("Shift+Alt", 3, true)
            .expect("sync with blocked undo");
        assert_eq!(rep_blocked.registered_slots, vec![0, 2]);
        assert_eq!(rep_blocked.failed_slots, vec![1]);
        assert!(!rep_blocked.undo_registered);
        assert!(rep_blocked.undo_failed);
        let warn = format_hud_hotkey_warning(
            "Shift+Alt",
            &rep_blocked.failed_slots,
            rep_blocked.undo_failed,
        )
        .expect("warning must be generated on conflict");
        assert!(warn.contains("Shift+Alt+2"));
        assert!(warn.contains("Shift+Alt+X"));

        drop(blocker);

        // Once external blocker releases Shift+Alt+X, re-syncing registers undo cleanly
        let rep1 = ctrl
            .sync_hud_hotkeys_and_wait("Shift+Alt", 3, true)
            .expect("sync 3 slots + undo");
        assert_eq!(rep1.registered_slots, vec![0, 2]);
        assert_eq!(rep1.failed_slots, vec![1]);
        assert!(rep1.undo_registered);
        assert!(!rep1.undo_failed);

        // Verify slot 0 (Shift+Alt+1) and undo (Shift+Alt+X) are genuinely claimed in OS
        let probe_conflict = HotkeyController::start(
            "Shift+Alt+1",
            "Shift+Alt+X",
            "Ctrl+Alt+Shift+F1",
            "Ctrl+Alt+Shift+R",
            |_| {},
        )
        .expect("probe controller");
        assert!(!probe_conflict.initial_status().toggle_registered);
        assert!(!probe_conflict.initial_status().sync_registered);
        drop(probe_conflict);

        // Hide HUD -> unregister all slots and undo
        let rep0 = ctrl
            .sync_hud_hotkeys_and_wait("Shift+Alt", 0, false)
            .expect("release all HUD hotkeys");
        assert!(rep0.registered_slots.is_empty());
        assert!(rep0.failed_slots.is_empty());
        assert!(!rep0.undo_registered);
        assert!(!rep0.undo_failed);

        // Now Shift+Alt+1 and Shift+Alt+X must be 100% free in the OS again!
        let probe_free = HotkeyController::start(
            "Shift+Alt+1",
            "Shift+Alt+X",
            "Ctrl+Alt+Shift+F1",
            "Ctrl+Alt+Shift+R",
            |_| {},
        )
        .expect("probe free controller");
        assert!(probe_free.initial_status().toggle_registered);
        assert!(probe_free.initial_status().sync_registered);
        drop(probe_free);
        drop(ctrl);
    }
}
