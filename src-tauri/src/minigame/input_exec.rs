//! Controlled, opt-in Win32 input execution with UIPI privilege check and triple fail-safe guard.
//!
//! Strictly uses standard documented Win32 `SendInput` / `PostMessageW` / `RegisterWindowMessageW`
//! / `GetForegroundWindow` / `GetCursorPos` / `ShellExecuteW` APIs. Never touches target process
//! handles or memory, never installs hooks, and never attempts to bypass Windows UIPI elevation boundaries.

use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

pub const MANUAL_MOUSE_ABORT_PX: i32 = 48;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InputPrivilegeStatus {
    pub game_found: bool,
    pub can_send_input: bool,
    pub uipi_blocked: bool,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StopReason {
    UserToggle,
    EmergencyHotkey,
    FocusLost,
    ManualMouseTakeover,
    UipiBlocked,
    GameClosed,
    SceneExited,
    OrderUnclear,
    HandoffUnclear,
    RetryFailed,
    SelectionUnconfirmed,
    CaptureStalled,
    RecognitionFailed,
    ModifierHeld,
    InputFailed,
    MeterStalled,
    RunEnded,
}

impl StopReason {
    pub fn is_pause(&self) -> bool {
        matches!(self, Self::OrderUnclear | Self::HandoffUnclear | Self::RetryFailed
            | Self::SelectionUnconfirmed | Self::CaptureStalled | Self::MeterStalled)
    }

    pub fn as_message(&self) -> &'static str {
        match self {
            Self::UserToggle => "已手动停止小游戏辅助",
            Self::EmergencyHotkey => "已触发急停热键，立即停止自动执行",
            Self::FocusLost => "游戏窗口失去焦点，已自动中断执行",
            Self::ManualMouseTakeover => "检测到手动移动鼠标，已交还控制权并停止",
            Self::UipiBlocked => "游戏以管理员权限运行，Windows UIPI 已拦截自动点击！请在左侧「小游戏」面板点「以管理员身份重启助手」，或右键以管理员运行本程序（也可切纯视觉提示）",
            Self::GameClosed => "游戏窗口已关闭或最小化，已停止辅助",
            Self::SceneExited => "已离开当前玩法界面，自动停止辅助",
            Self::OrderUnclear => "订单或制作步骤不清晰，已暂停。确认画面后可重新开始辅助",
            Self::HandoffUnclear => "尚未确认换人，已暂停。等下一位到达首行后重新开始辅助",
            Self::RetryFailed => "同一杯重做后仍未成功，已暂停。请检查订单后重新开始辅助",
            Self::SelectionUnconfirmed => "选料或翻页未确认，已暂停。请检查当前选择后重新开始辅助",
            Self::CaptureStalled => "游戏画面没有更新，已暂停。画面恢复后请重新开始辅助",
            Self::RecognitionFailed => "红藤识别组件或学习库无法加载，请检查本地数据目录和离线组件",
            Self::ModifierHeld => "检测到修饰键按下，已停止以避免组合键误操作",
            Self::InputFailed => "未能完成键鼠操作，已停止。请检查游戏焦点和输入状态",
            Self::MeterStalled => "控火或打发进度未确认，已暂停。确认制作步骤后可重新开始辅助",
            Self::RunEnded => "本局红藤秘弈已结束，已自动停止辅助",
        }
    }
}

/// Returns a process-cached registered custom Win32 message ID used strictly as a no-op UIPI probe.
/// Unlike `WM_NULL` (which Windows UIPI exempts and allows across integrity levels), a custom
/// registered message (`0xC000..0xFFFF`) is cleanly rejected with `ERROR_ACCESS_DENIED` whenever
/// the target window runs at a higher integrity level, and harmlessly ignored when allowed.
#[cfg(windows)]
pub(crate) fn uipi_probe_message_id() -> u32 {
    static MSG_ID: OnceLock<u32> = OnceLock::new();
    *MSG_ID.get_or_init(|| {
        use windows_sys::Win32::UI::WindowsAndMessaging::{RegisterWindowMessageW, WM_APP};
        let name: Vec<u16> = "SilverPalaceMapCompanion_UipiProbe_NoOp\0"
            .encode_utf16()
            .collect();
        let id = unsafe { RegisterWindowMessageW(name.as_ptr()) };
        if id != 0 {
            id
        } else {
            WM_APP + 0x3F77
        }
    })
}

/// Checks whether standard Win32 input/messaging to `game_hwnd` is blocked by Windows UIPI
/// (e.g. game running elevated as Administrator while this companion runs at Medium IL).
/// Uses a harmless registered no-op window message with zero process handle access.
pub fn check_input_privilege_compat(game_hwnd: isize) -> InputPrivilegeStatus {
    if game_hwnd == 0 {
        return InputPrivilegeStatus {
            game_found: false,
            can_send_input: false,
            uipi_blocked: false,
            message: "未检测到运行中的《白银之城》游戏窗口".to_string(),
        };
    }

    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::Foundation::{
            GetLastError, SetLastError, ERROR_ACCESS_DENIED, HWND,
        };
        use windows_sys::Win32::UI::WindowsAndMessaging::{IsIconic, IsWindow, PostMessageW};

        let hwnd = game_hwnd as HWND;
        if IsWindow(hwnd) == 0 || IsIconic(hwnd) != 0 {
            return InputPrivilegeStatus {
                game_found: false,
                can_send_input: false,
                uipi_blocked: false,
                message: "游戏窗口已关闭或处于最小化状态".to_string(),
            };
        }

        let probe_msg = uipi_probe_message_id();
        SetLastError(0);
        let ok = PostMessageW(hwnd, probe_msg, 0, 0);
        let err = GetLastError();
        if ok == 0 && err == ERROR_ACCESS_DENIED {
            return InputPrivilegeStatus {
                game_found: true,
                can_send_input: false,
                uipi_blocked: true,
                message: StopReason::UipiBlocked.as_message().to_string(),
            };
        }

        InputPrivilegeStatus {
            game_found: true,
            can_send_input: true,
            uipi_blocked: false,
            message: "输入权限校验通过（支持自动执行）".to_string(),
        }
    }

    #[cfg(not(windows))]
    {
        InputPrivilegeStatus {
            game_found: true,
            can_send_input: false,
            uipi_blocked: false,
            message: "自动输入仅在 Windows 平台受支持".to_string(),
        }
    }
}

/// Returns true if any physical modifier key (Alt/Ctrl/Shift/Win) is currently held down.
/// Used before sending simulated clicks or Spacebar taps right after a hotkey like `Alt+G`,
/// preventing unintended `Alt+Click` or `Alt+Space` (Win32 system window menu).
pub fn any_modifier_key_down() -> bool {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
            GetAsyncKeyState, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
        };
        const MOD_VKS: [i32; 5] = [
            VK_MENU as i32,
            VK_CONTROL as i32,
            VK_SHIFT as i32,
            VK_LWIN as i32,
            VK_RWIN as i32,
        ];
        MOD_VKS
            .iter()
            .any(|&vk| ((GetAsyncKeyState(vk) as u16) & 0x8000) != 0)
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Relaunches the current companion executable via standard Windows UAC elevation (`ShellExecuteW`
/// with verb `"runas"`). When `resume_game` is `Some(kind)`, the elevated instance launches
/// collapsed and immediately resumes AutoExecute for that minigame without covering the game.
pub fn relaunch_self_as_admin(resume_game: Option<&str>) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use std::ptr;
        use windows_sys::Win32::Foundation::{GetLastError, ERROR_CANCELLED};
        use windows_sys::Win32::UI::Shell::ShellExecuteW;
        use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

        let exe_path =
            std::env::current_exe().map_err(|e| format!("无法获取当前程序路径: {}", e))?;
        let exe_dir = exe_path.parent().map(|p| p.to_path_buf());

        let to_wide = |s: &std::ffi::OsStr| -> Vec<u16> {
            s.encode_wide().chain(std::iter::once(0)).collect()
        };
        let mut arg_str = "--skip-startup-update --elevated-relaunch".to_string();
        if let Some(game) = resume_game {
            arg_str.push_str(" --resume-minigame-auto=");
            arg_str.push_str(game);
        }
        arg_str.push('\0');

        let verb: Vec<u16> = "runas\0".encode_utf16().collect();
        let file_w = to_wide(exe_path.as_os_str());
        let params: Vec<u16> = arg_str.encode_utf16().collect();
        let dir_w = exe_dir.as_ref().map(|d| to_wide(d.as_os_str()));

        let rc = unsafe {
            ShellExecuteW(
                ptr::null_mut(),
                verb.as_ptr(),
                file_w.as_ptr(),
                params.as_ptr(),
                dir_w.as_ref().map_or(ptr::null(), |v| v.as_ptr()),
                SW_SHOWNORMAL,
            ) as isize
        };
        if rc > 32 {
            return Ok(());
        }
        let err = unsafe { GetLastError() };
        if rc == 5 || err == ERROR_CANCELLED {
            Err("已取消管理员权限授权（Windows UIPI 仍会拦截自动点击；可再次按热键授权或切纯视觉提示）".to_string())
        } else {
            Err(format!("以管理员身份重启失败（ShellExecute={}, err={}）", rc, err))
        }
    }
    #[cfg(not(windows))]
    {
        let _ = resume_game;
        Err("仅 Windows 平台支持管理员权限重启".to_string())
    }
}

pub fn foreground_hwnd() -> isize {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
        GetForegroundWindow() as isize
    }
    #[cfg(not(windows))]
    {
        0
    }
}

pub fn is_window_foreground(game_hwnd: isize) -> bool {
    game_hwnd != 0 && foreground_hwnd() == game_hwnd
}

pub fn focus_game_window(game_hwnd: isize) {
    if game_hwnd == 0 {
        return;
    }
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            AllowSetForegroundWindow, GetWindowThreadProcessId, IsIconic, SetForegroundWindow,
            ShowWindow, SW_RESTORE,
        };
        let hwnd = game_hwnd as HWND;
        if IsIconic(hwnd) != 0 {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid != 0 {
            let _ = AllowSetForegroundWindow(pid);
        }
        let _ = SetForegroundWindow(hwnd);
    }
}

#[derive(Debug, Clone)]
pub struct SafetyGuard {
    pub stop_flag: Arc<AtomicBool>,
    pub emergency_flag: Arc<AtomicBool>,
    pub game_hwnd: isize,
    pub enforce_foreground: bool,
    pub enforce_mouse: bool,
    pub expected_cursor: Option<(i32, i32)>,
    pub mouse_abort_px: i32,
    pub recenter_tol_px: i32,
    // The game can snap its cursor to the centre after Next. Accept only that one warp.
    recenter: Option<((i32, i32), Instant)>,
}

impl SafetyGuard {
    pub fn new(
        stop_flag: Arc<AtomicBool>,
        emergency_flag: Arc<AtomicBool>,
        game_hwnd: isize,
        enforce_foreground: bool,
    ) -> Self {
        Self {
            stop_flag,
            emergency_flag,
            game_hwnd,
            enforce_foreground,
            enforce_mouse: enforce_foreground,
            expected_cursor: None,
            mouse_abort_px: MANUAL_MOUSE_ABORT_PX,
            recenter_tol_px: 6,
            recenter: None,
        }
    }

    /// Scales manual mouse-takeover deadzone proportionally on high-DPI / 4K / 8K displays
    /// (48px at 1080p up to 128px on 5K/8K) so tiny finger tremor releasing `Alt+G` never false-aborts.
    pub fn with_client_width(mut self, client_w: u32) -> Self {
        let scaled = ((client_w as f32 * 0.022).round() as i32).clamp(MANUAL_MOUSE_ABORT_PX, 128);
        self.mouse_abort_px = scaled;
        self.recenter_tol_px = ((client_w as f32 * 0.003).round() as i32).clamp(4, 12);
        self
    }

    pub fn check_stop_only(&self) -> Result<(), StopReason> {
        if self.emergency_flag.load(Ordering::SeqCst) {
            return Err(StopReason::EmergencyHotkey);
        }
        if self.stop_flag.load(Ordering::SeqCst) {
            return Err(StopReason::UserToggle);
        }
        Ok(())
    }

    pub fn allow_page_recenter(&mut self, center: (i32, i32)) {
        self.recenter = Some((center, Instant::now() + Duration::from_millis(850)));
    }

    pub fn check_with_cursor_and_focus(
        &mut self,
        fg_hwnd: Option<isize>,
        cursor_pos: Option<(i32, i32)>,
    ) -> Result<(), StopReason> {
        self.check_stop_only()?;
        if self.enforce_foreground {
            if fg_hwnd != Some(self.game_hwnd) {
                return Err(StopReason::FocusLost);
            }
        }
        if self.enforce_mouse {
            let (cx, cy) = cursor_pos.ok_or(StopReason::ManualMouseTakeover)?;
            if let Some((ex, ey)) = self.expected_cursor {
                let dx = (cx - ex) as i64;
                let dy = (cy - ey) as i64;
                let limit = self.mouse_abort_px.max(12) as i64;
                if dx * dx + dy * dy > limit * limit {
                    let tol = self.recenter_tol_px.max(4);
                    let at_center = self.recenter.take().is_some_and(|((x, y), until)| {
                        Instant::now() <= until && (cx - x).abs() <= tol && (cy - y).abs() <= tol
                    });
                    if !at_center {
                        return Err(StopReason::ManualMouseTakeover);
                    }
                    self.expected_cursor = cursor_pos;
                }
            } else {
                self.expected_cursor = cursor_pos;
            }
        }
        Ok(())
    }

    pub fn check(&mut self) -> Result<(), StopReason> {
        self.check_stop_only()?;
        #[cfg(windows)]
        {
            if self.enforce_foreground || self.enforce_mouse {
                use windows_sys::Win32::Foundation::{HWND, POINT};
                use windows_sys::Win32::UI::WindowsAndMessaging::{
                    GetCursorPos, GetForegroundWindow, IsIconic, IsWindow,
                };
                unsafe {
                    let hwnd = self.game_hwnd as HWND;
                    if IsWindow(hwnd) == 0 || IsIconic(hwnd) != 0 {
                        return Err(StopReason::GameClosed);
                    }
                    let fg = GetForegroundWindow() as isize;
                    let mut pt = POINT { x: 0, y: 0 };
                    let cur = if self.enforce_mouse {
                        if GetCursorPos(&mut pt) != 0 {
                            Some((pt.x, pt.y))
                        } else {
                            None
                        }
                    } else {
                        None
                    };
                    return self.check_with_cursor_and_focus(Some(fg), cur);
                }
            }
        }
        Ok(())
    }

    pub fn interruptible_sleep(&mut self, dur: Duration) -> Result<(), StopReason> {
        let deadline = Instant::now() + dur;
        loop {
            self.check()?;
            let rem = deadline.saturating_duration_since(Instant::now());
            if rem.is_zero() {
                return Ok(());
            }
            std::thread::sleep(rem.min(Duration::from_millis(12)));
        }
    }
}

/// Resolves a user-configured Coffee action key name (`"Space"`, `"F"`, `"E"`, `"Enter"`,
/// `"J"`, `"K"`, `"L"`, `"A"-"Z"`, `"0"-"9"`, `"F1"-"F12"`) into a Windows virtual-key code.
pub fn parse_action_key_vk(name: &str) -> u16 {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("space") {
        return 0x20; // VK_SPACE
    }
    if trimmed.eq_ignore_ascii_case("enter") || trimmed.eq_ignore_ascii_case("return") {
        return 0x0D; // VK_RETURN
    }
    if trimmed.eq_ignore_ascii_case("tab") {
        return 0x09; // VK_TAB
    }
    let upper = trimmed.to_ascii_uppercase();
    if upper.len() == 1 {
        let b = upper.as_bytes()[0];
        if b.is_ascii_alphanumeric() {
            return b as u16;
        }
    }
    if let Some(rest) = upper.strip_prefix('F') {
        if let Ok(num) = rest.parse::<u16>() {
            if (1..=12).contains(&num) {
                return 0x6F + num;
            }
        }
    }
    0x20
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Button {
    Left,
    Space,
    Key(u16),
}

fn send_button(button: Button, down: bool) -> Result<(), StopReason> {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
            GetAsyncKeyState, MapVirtualKeyW, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE,
            KEYBDINPUT, KEYEVENTF_KEYUP, MAPVK_VK_TO_VSC, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP,
            MOUSEINPUT, VK_LBUTTON, VK_SPACE,
        };
        let vk = match button {
            Button::Left => VK_LBUTTON,
            Button::Space => VK_SPACE,
            Button::Key(k) => k,
        };
        if down && any_modifier_key_down() {
            return Err(StopReason::ModifierHeld);
        }
        if down && GetAsyncKeyState(vk as i32) < 0 {
            if button == Button::Left {
                return Err(StopReason::ManualMouseTakeover);
            }
            return Err(StopReason::InputFailed);
        }
        let event = match button {
            Button::Left => INPUT {
                r#type: INPUT_MOUSE,
                Anonymous: INPUT_0 {
                    mi: MOUSEINPUT {
                        dwFlags: if down { MOUSEEVENTF_LEFTDOWN } else { MOUSEEVENTF_LEFTUP },
                        ..std::mem::zeroed()
                    },
                },
            },
            Button::Space | Button::Key(_) => INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: vk,
                        wScan: MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) as u16,
                        dwFlags: if down { 0 } else { KEYEVENTF_KEYUP },
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            },
        };
        if SendInput(1, &event, std::mem::size_of::<INPUT>() as i32) == 1 {
            return Ok(());
        }
    }
    #[cfg(not(windows))]
    let _ = (button, down);
    Err(StopReason::InputFailed)
}

pub struct InputExecutor {
    jitter_seed: u64,
    held: Option<Button>,
    action_vk: u16,
    send: fn(Button, bool) -> Result<(), StopReason>,
}

impl Drop for InputExecutor {
    fn drop(&mut self) {
        // Releasing an input we own must not depend on the foreground/stop checks.
        if self.release().is_err() {
            eprintln!("[minigame] failed to release held input on shutdown");
        }
    }
}

impl Default for InputExecutor {
    fn default() -> Self {
        Self::new()
    }
}

impl InputExecutor {
    pub fn new() -> Self {
        Self {
            jitter_seed: 0xC0FF_EE20_2612_2701,
            held: None,
            action_vk: 0x20,
            send: send_button,
        }
    }

    pub fn with_action_key(mut self, key_name: &str) -> Self {
        self.action_vk = parse_action_key_vk(key_name);
        self
    }

    fn action_button(&self) -> Button {
        if self.action_vk == 0x20 {
            Button::Space
        } else {
            Button::Key(self.action_vk)
        }
    }

    fn next_jitter(&mut self, max_abs: i32) -> i32 {
        if max_abs <= 0 {
            return 0;
        }
        self.jitter_seed = self
            .jitter_seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let span = (max_abs * 2 + 1) as u64;
        ((self.jitter_seed >> 33) % span) as i32 - max_abs
    }

    #[cfg(windows)]
    fn virtual_desktop_abs(px: i32, py: i32) -> (i32, i32) {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
            SM_YVIRTUALSCREEN,
        };
        unsafe {
            let vx = GetSystemMetrics(SM_XVIRTUALSCREEN);
            let vy = GetSystemMetrics(SM_YVIRTUALSCREEN);
            let vw = GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1);
            let vh = GetSystemMetrics(SM_CYVIRTUALSCREEN).max(1);
            let ax = ((((px - vx) as f64) * 65535.0) / ((vw - 1).max(1) as f64)).round() as i32;
            let ay = ((((py - vy) as f64) * 65535.0) / ((vh - 1).max(1) as f64)).round() as i32;
            (ax.clamp(0, 65535), ay.clamp(0, 65535))
        }
    }

    fn down(&mut self, button: Button) -> Result<(), StopReason> {
        if self.held.is_some() {
            return Err(StopReason::InputFailed);
        }
        (self.send)(button, true)?;
        self.held = Some(button);
        Ok(())
    }

    pub fn release(&mut self) -> Result<(), StopReason> {
        if let Some(button) = self.held {
            (self.send)(button, false)?;
            self.held = None;
        }
        Ok(())
    }

    fn tap(
        &mut self,
        button: Button,
        wait: impl FnOnce() -> Result<(), StopReason>,
    ) -> Result<(), StopReason> {
        self.down(button)?;
        let result = wait();
        self.release()?;
        result
    }

    fn move_pointer_to(
        &mut self,
        tx: i32,
        ty: i32,
        tol_px: i32,
        guard: &mut SafetyGuard,
    ) -> Result<(), StopReason> {
        #[cfg(windows)]
        unsafe {
            use windows_sys::Win32::Foundation::POINT;
            use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
                SendInput, INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_MOVE,
                MOUSEEVENTF_VIRTUALDESK, MOUSEINPUT,
            };
            use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;

            let (ax, ay) = Self::virtual_desktop_abs(tx, ty);
            let move_in = INPUT {
                r#type: INPUT_MOUSE,
                Anonymous: INPUT_0 {
                    mi: MOUSEINPUT {
                        dx: ax,
                        dy: ay,
                        mouseData: 0,
                        dwFlags: MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            };
            if SendInput(1, &move_in, std::mem::size_of::<INPUT>() as i32) != 1 {
                return Err(StopReason::InputFailed);
            }
            guard.recenter = None;
            // Let the posted cursor movement settle before measuring displacement.
            // On Windows mixed-DPI multi-monitor setups, the first absolute SendInput across
            // monitors can be DPI-clamped short of the target; issue one corrective hop before
            // applying the manual-takeover distance check.
            let settle_start = Instant::now();
            let mut pt = POINT { x: 0, y: 0 };
            let mut retried_cross_dpi = false;
            loop {
                std::thread::sleep(Duration::from_millis(2));
                guard.check_stop_only()?;
                if guard.enforce_foreground && !is_window_foreground(guard.game_hwnd) {
                    return Err(StopReason::FocusLost);
                }
                if GetCursorPos(&mut pt) != 0
                    && (pt.x - tx).abs() <= 4
                    && (pt.y - ty).abs() <= 4
                    && settle_start.elapsed() >= Duration::from_millis(8)
                {
                    break;
                }
                if !retried_cross_dpi && settle_start.elapsed() >= Duration::from_millis(12) {
                    retried_cross_dpi = true;
                    let _ = SendInput(1, &move_in, std::mem::size_of::<INPUT>() as i32);
                }
                if settle_start.elapsed() >= Duration::from_millis(26) {
                    break;
                }
            }
            if GetCursorPos(&mut pt) == 0
                || (pt.x - tx).abs() > tol_px
                || (pt.y - ty).abs() > tol_px
            {
                return Err(StopReason::ManualMouseTakeover);
            }
            guard.expected_cursor = Some((pt.x, pt.y));
        }
        #[cfg(not(windows))]
        let _ = (tx, ty, tol_px, guard);
        Ok(())
    }

    pub fn move_cursor(
        &mut self,
        px: i32,
        py: i32,
        guard: &mut SafetyGuard,
    ) -> Result<(), StopReason> {
        guard.check()?;
        if any_modifier_key_down() {
            return Err(StopReason::ModifierHeld);
        }
        let tx = px + self.next_jitter(2);
        let ty = py + self.next_jitter(2);
        self.move_pointer_to(tx, ty, 16, guard)
    }

    pub fn move_and_click(
        &mut self,
        px: i32,
        py: i32,
        recenter: Option<(i32, i32)>,
        settle: Duration,
        guard: &mut SafetyGuard,
    ) -> Result<(), StopReason> {
        guard.check()?;
        if any_modifier_key_down() {
            return Err(StopReason::ModifierHeld);
        }
        let tx = px + self.next_jitter(2);
        let ty = py + self.next_jitter(2);
        self.move_pointer_to(tx, ty, 16, guard)?;
        guard.interruptible_sleep(settle)?;
        if let Some(center) = recenter {
            guard.allow_page_recenter(center);
        }
        let hold = Duration::from_millis(26).max(settle);
        self.tap(Button::Left, || guard.interruptible_sleep(hold))
    }

    pub fn hold_space(&mut self, guard: &mut SafetyGuard) -> Result<(), StopReason> {
        guard.check()?;
        let btn = self.action_button();
        self.down(btn)
    }

    pub fn press_space(&mut self, guard: &mut SafetyGuard, hold_ms: u64) -> Result<(), StopReason> {
        guard.check()?;
        let btn = self.action_button();
        self.tap(btn, || guard.interruptible_sleep(Duration::from_millis(hold_ms)))
    }

    /// Smooth pointer drag primitive used for Informant (vertical) and hand-card (horizontal)
    /// reordering. Always tracks `Button::Left` in `self.held` so aborting mid-drag cleanly
    /// releases the mouse button.
    pub fn drag(
        &mut self,
        from_x: i32,
        from_y: i32,
        to_x: i32,
        to_y: i32,
        steps: usize,
        guard: &mut SafetyGuard,
    ) -> Result<(), StopReason> {
        guard.check()?;
        if any_modifier_key_down() {
            return Err(StopReason::ModifierHeld);
        }
        let steps = steps.clamp(6, 36);
        let sx = from_x + self.next_jitter(1);
        let sy = from_y + self.next_jitter(1);
        let ex = to_x + self.next_jitter(1);
        let ey = to_y + self.next_jitter(1);
        self.move_pointer_to(sx, sy, 16, guard)?;
        guard.interruptible_sleep(Duration::from_millis(28))?;
        self.down(Button::Left)?;
        let drag_res = (|| -> Result<(), StopReason> {
            guard.interruptible_sleep(Duration::from_millis(45))?;
            let step_tol = guard.mouse_abort_px.max(24);
            for i in 1..=steps {
                let t = i as f64 / steps as f64;
                let cx = (sx as f64 + (ex - sx) as f64 * t).round() as i32;
                let cy = (sy as f64 + (ey - sy) as f64 * t).round() as i32;
                #[cfg(windows)]
                unsafe {
                    use windows_sys::Win32::Foundation::POINT;
                    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
                        SendInput, INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_ABSOLUTE,
                        MOUSEEVENTF_MOVE, MOUSEEVENTF_VIRTUALDESK, MOUSEINPUT,
                    };
                    use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;

                    let (ax, ay) = Self::virtual_desktop_abs(cx, cy);
                    let step_mv = INPUT {
                        r#type: INPUT_MOUSE,
                        Anonymous: INPUT_0 {
                            mi: MOUSEINPUT {
                                dx: ax,
                                dy: ay,
                                mouseData: 0,
                                dwFlags: MOUSEEVENTF_MOVE
                                    | MOUSEEVENTF_ABSOLUTE
                                    | MOUSEEVENTF_VIRTUALDESK,
                                time: 0,
                                dwExtraInfo: 0,
                            },
                        },
                    };
                    if SendInput(1, &step_mv, std::mem::size_of::<INPUT>() as i32) != 1 {
                        return Err(StopReason::InputFailed);
                    }
                    let mut pt = POINT { x: 0, y: 0 };
                    for _ in 0..3 {
                        std::thread::sleep(Duration::from_millis(2));
                        if GetCursorPos(&mut pt) != 0
                            && (pt.x - cx).abs() <= 8
                            && (pt.y - cy).abs() <= 8
                        {
                            break;
                        }
                    }
                    if GetCursorPos(&mut pt) == 0
                        || (pt.x - cx).abs() > step_tol
                        || (pt.y - cy).abs() > step_tol
                    {
                        return Err(StopReason::ManualMouseTakeover);
                    }
                    guard.expected_cursor = Some((pt.x, pt.y));
                }
                #[cfg(not(windows))]
                let _ = (cx, cy, step_tol);
                guard.interruptible_sleep(Duration::from_millis(10))?;
            }
            guard.interruptible_sleep(Duration::from_millis(55))?;
            Ok(())
        })();
        let rel_res = self.release();
        drag_res?;
        rel_res?;
        guard.interruptible_sleep(Duration::from_millis(35))
    }

    /// Smooth vertical drag helper for Informant reordering.
    #[allow(dead_code)]
    pub fn drag_vertical(
        &mut self,
        px: i32,
        from_y: i32,
        to_y: i32,
        steps: usize,
        guard: &mut SafetyGuard,
    ) -> Result<(), StopReason> {
        self.drag(px, from_y, px, to_y, steps, guard)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safety_guard_aborts_on_hotkey_focus_loss_and_manual_mouse_move() {
        let stop = Arc::new(AtomicBool::new(false));
        let emergency = Arc::new(AtomicBool::new(false));
        let mut guard = SafetyGuard::new(stop.clone(), emergency.clone(), 42, true);
        guard.expected_cursor = Some((500, 500));

        // Within deadzone & focused -> OK
        assert_eq!(
            guard.check_with_cursor_and_focus(Some(42), Some((520, 515))),
            Ok(())
        );
        // Manual mouse move > 48px -> immediate ManualMouseTakeover
        assert_eq!(
            guard.check_with_cursor_and_focus(Some(42), Some((560, 500))),
            Err(StopReason::ManualMouseTakeover)
        );
        // Foreground switched away -> FocusLost
        assert_eq!(
            guard.check_with_cursor_and_focus(Some(99), Some((500, 500))),
            Err(StopReason::FocusLost)
        );
        // User toggle -> UserToggle
        stop.store(true, Ordering::SeqCst);
        assert_eq!(
            guard.check_with_cursor_and_focus(Some(42), Some((500, 500))),
            Err(StopReason::UserToggle)
        );
        // Emergency hotkey takes precedence
        emergency.store(true, Ordering::SeqCst);
        assert_eq!(
            guard.check_with_cursor_and_focus(Some(42), Some((500, 500))),
            Err(StopReason::EmergencyHotkey)
        );
    }

    #[test]
    fn privilege_check_reports_missing_window_cleanly() {
        let st = check_input_privilege_compat(0);
        assert!(!st.game_found);
        assert!(!st.can_send_input);
        assert!(!st.uipi_blocked);
    }

    #[test]
    fn only_a_single_page_recenter_is_not_a_takeover() {
        let mut guard = SafetyGuard::new(Arc::default(), Arc::default(), 7, true);
        guard.expected_cursor = Some((20, 20));
        guard.allow_page_recenter((960, 540));
        assert_eq!(guard.check_with_cursor_and_focus(Some(7), Some((960, 540))), Ok(()));
        assert_eq!(guard.check_with_cursor_and_focus(Some(7), Some((1060, 540))), Err(StopReason::ManualMouseTakeover));
        assert_eq!(guard.check_with_cursor_and_focus(None, None), Err(StopReason::FocusLost));
    }

    #[test]
    fn interrupted_taps_and_aborted_heating_always_release_owned_input() {
        thread_local! {
            static EDGES: std::cell::RefCell<Vec<(Button, bool)>> = const { std::cell::RefCell::new(Vec::new()) };
        }
        let mut exec = InputExecutor::new();
        exec.send = |button, down| {
            EDGES.with(|events| events.borrow_mut().push((button, down)));
            Ok(())
        };
        for b in [Button::Left, Button::Space] {
            assert_eq!(exec.tap(b, || Err(StopReason::FocusLost)), Err(StopReason::FocusLost));
        }
        exec.down(Button::Space).unwrap();
        drop(exec);
        EDGES.with(|events| assert_eq!(*events.borrow(), [
            (Button::Left, true), (Button::Left, false),
            (Button::Space, true), (Button::Space, false),
            (Button::Space, true), (Button::Space, false),
        ]));
        let mut blocked = InputExecutor::new();
        blocked.send = |_, down| { assert!(down); Err(StopReason::InputFailed) };
        assert!(blocked.down(Button::Space).is_err());
        assert!(blocked.held.is_none());
    }

    #[cfg(windows)]
    #[test]
    fn uipi_probe_uses_non_null_registered_message() {
        let id = uipi_probe_message_id();
        assert!(
            id >= 0x8000,
            "UIPI probe must never use WM_NULL (0x0000); got 0x{:X}",
            id
        );
    }

    #[test]
    fn parse_action_key_vk_maps_common_keys_and_falls_back_to_space() {
        assert_eq!(parse_action_key_vk("Space"), 0x20);
        assert_eq!(parse_action_key_vk("Enter"), 0x0D);
        assert_eq!(parse_action_key_vk("f"), b'F' as u16);
        assert_eq!(parse_action_key_vk("E"), b'E' as u16);
        assert_eq!(parse_action_key_vk("F5"), 0x74);
        assert_eq!(parse_action_key_vk("unknown_key"), 0x20);
    }

    #[test]
    fn run_ended_stop_reason_is_non_pause_terminal() {
        assert!(!StopReason::RunEnded.is_pause());
        assert!(StopReason::RunEnded.as_message().contains("结束"));
    }

    #[test]
    fn hybrid_stage_safety_guard_separates_foreground_and_mouse_and_custom_key_releases() {
        // Manual select + auto QTE: enforce_foreground=true, enforce_mouse=false
        let mut guard = SafetyGuard::new(Arc::default(), Arc::default(), 42, true).with_client_width(5120);
        assert_eq!(guard.mouse_abort_px, 113);
        guard.enforce_mouse = false;
        guard.expected_cursor = Some((100, 100));
        // Free mouse movement must NOT abort when enforce_mouse is false
        assert_eq!(guard.check_with_cursor_and_focus(Some(42), Some((1800, 900))), Ok(()));
        // Losing foreground MUST still abort immediately!
        assert_eq!(
            guard.check_with_cursor_and_focus(Some(99), Some((100, 100))),
            Err(StopReason::FocusLost)
        );
        // 8K clamp caps deadzone at 128px
        let guard8k = SafetyGuard::new(Arc::default(), Arc::default(), 42, true).with_client_width(7680);
        assert_eq!(guard8k.mouse_abort_px, 128);
        assert_eq!(guard8k.recenter_tol_px, 12);

        // Custom action key "F" dispatches Button::Key(b'F') and always releases on Drop
        thread_local! {
            static CUSTOM_EDGES: std::cell::RefCell<Vec<(Button, bool)>> = const { std::cell::RefCell::new(Vec::new()) };
        }
        let mut exec = InputExecutor::new().with_action_key("f");
        exec.send = |button, down| {
            CUSTOM_EDGES.with(|e| e.borrow_mut().push((button, down)));
            Ok(())
        };
        let btn = exec.action_button();
        assert_eq!(btn, Button::Key(b'F' as u16));
        exec.down(btn).unwrap();
        drop(exec);
        CUSTOM_EDGES.with(|e| {
            assert_eq!(
                *e.borrow(),
                [(Button::Key(b'F' as u16), true), (Button::Key(b'F' as u16), false)]
            );
        });
    }
}
