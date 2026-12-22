use serde::{Deserialize, Serialize};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyAction {
    ToggleAndSync,
    SyncNow,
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
            _ => return Err(format!("无法识别的热键片段: {}", part)),
        }
    }

    let key = vk.ok_or_else(|| format!("热键 '{}' 缺少主键（例如 Alt+M）", spec))?;
    Ok(ParsedHotkey { modifiers, vk: key })
}

fn build_status(toggle_spec: &str, toggle_ok: bool, sync_spec: &str, sync_ok: bool) -> HotkeyStatus {
    let mut occupied = Vec::new();
    if !toggle_ok {
        occupied.push(toggle_spec.to_string());
    }
    if !sync_ok {
        occupied.push(sync_spec.to_string());
    }
    let warning = if occupied.is_empty() {
        None
    } else {
        Some(format!(
            "热键 {} 已被其他程序占用，可在设置中更换组合键或使用屏幕边缘迷你浮球",
            occupied.join(" / ")
        ))
    };
    HotkeyStatus {
        toggle_registered: toggle_ok,
        sync_registered: sync_ok,
        warning,
    }
}

struct PendingRebind {
    toggle_spec: String,
    sync_spec: String,
    toggle: ParsedHotkey,
    sync: ParsedHotkey,
    reply: mpsc::Sender<HotkeyStatus>,
}

/// Manages standard OS global hotkeys using Win32 `RegisterHotKey` ONLY.
/// Never installs any low-level keyboard hook or inspects other processes.
pub struct HotkeyController {
    #[cfg(windows)]
    thread_id: u32,
    pending: Arc<Mutex<Option<PendingRebind>>>,
    initial_status: HotkeyStatus,
}

impl HotkeyController {
    pub fn initial_status(&self) -> HotkeyStatus {
        self.initial_status.clone()
    }

    #[cfg(windows)]
    pub fn start<F>(toggle_spec: &str, sync_spec: &str, callback: F) -> Result<Self, String>
    where
        F: Fn(HotkeyAction) + Send + 'static,
    {
        use std::ptr;
        use windows_sys::Win32::System::Threading::GetCurrentThreadId;
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey};
        use windows_sys::Win32::UI::WindowsAndMessaging::{GetMessageW, MSG, WM_APP, WM_HOTKEY};

        let toggle_spec_owned = toggle_spec.to_string();
        let sync_spec_owned = sync_spec.to_string();
        let init_toggle = parse_hotkey_spec(toggle_spec)
            .unwrap_or_else(|_| parse_hotkey_spec("Alt+M").unwrap());
        let init_sync = parse_hotkey_spec(sync_spec)
            .unwrap_or_else(|_| parse_hotkey_spec("Alt+S").unwrap());

        let pending: Arc<Mutex<Option<PendingRebind>>> = Arc::new(Mutex::new(None));
        let pending_clone = pending.clone();
        let (tx, rx) = mpsc::channel::<(u32, HotkeyStatus)>();

        std::thread::Builder::new()
            .name("win32-hotkey-loop".to_string())
            .spawn(move || unsafe {
                let tid = GetCurrentThreadId();
                let mut cur_toggle = init_toggle;
                let mut cur_sync = init_sync;
                let toggle_ok =
                    RegisterHotKey(ptr::null_mut(), 1, cur_toggle.modifiers, cur_toggle.vk) != 0;
                let sync_ok =
                    RegisterHotKey(ptr::null_mut(), 2, cur_sync.modifiers, cur_sync.vk) != 0;
                let status = build_status(&toggle_spec_owned, toggle_ok, &sync_spec_owned, sync_ok);
                let _ = tx.send((tid, status));

                let mut msg: MSG = std::mem::zeroed();
                while GetMessageW(&mut msg, ptr::null_mut(), 0, 0) > 0 {
                    if msg.message == WM_HOTKEY {
                        match msg.wParam {
                            1 => callback(HotkeyAction::ToggleAndSync),
                            2 => callback(HotkeyAction::SyncNow),
                            _ => {}
                        }
                    } else if msg.message == WM_APP + 1 {
                        if let Ok(mut guard) = pending_clone.lock() {
                            if let Some(rebind) = guard.take() {
                                UnregisterHotKey(ptr::null_mut(), 1);
                                UnregisterHotKey(ptr::null_mut(), 2);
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

                                if t_ok && s_ok {
                                    cur_toggle = rebind.toggle;
                                    cur_sync = rebind.sync;
                                } else {
                                    // Roll back to previous bindings if either new binding failed
                                    UnregisterHotKey(ptr::null_mut(), 1);
                                    UnregisterHotKey(ptr::null_mut(), 2);
                                    let _ = RegisterHotKey(
                                        ptr::null_mut(),
                                        1,
                                        cur_toggle.modifiers,
                                        cur_toggle.vk,
                                    );
                                    let _ = RegisterHotKey(
                                        ptr::null_mut(),
                                        2,
                                        cur_sync.modifiers,
                                        cur_sync.vk,
                                    );
                                }

                                let st = build_status(
                                    &rebind.toggle_spec,
                                    t_ok,
                                    &rebind.sync_spec,
                                    s_ok,
                                );
                                let _ = rebind.reply.send(st);
                            }
                        }
                    } else if msg.message == WM_APP + 2 {
                        break;
                    }
                }
                UnregisterHotKey(ptr::null_mut(), 1);
                UnregisterHotKey(ptr::null_mut(), 2);
            })
            .map_err(|e| format!("启动热键线程失败: {}", e))?;

        let (thread_id, initial_status) = rx
            .recv_timeout(Duration::from_secs(2))
            .map_err(|_| "热键线程初始化未响应".to_string())?;
        Ok(Self {
            thread_id,
            pending,
            initial_status,
        })
    }

    #[cfg(not(windows))]
    pub fn start<F>(_toggle_spec: &str, _sync_spec: &str, _callback: F) -> Result<Self, String>
    where
        F: Fn(HotkeyAction) + Send + 'static,
    {
        Ok(Self {
            pending: Arc::new(Mutex::new(None)),
            initial_status: HotkeyStatus {
                toggle_registered: true,
                sync_registered: true,
                warning: None,
            },
        })
    }

    pub fn rebind(&self, toggle_spec: &str, sync_spec: &str) -> Result<HotkeyStatus, String> {
        let toggle = parse_hotkey_spec(toggle_spec)?;
        let sync = parse_hotkey_spec(sync_spec)?;
        if toggle == sync {
            return Err("呼出热键与重拍同步热键不能设置为同一个组合键".to_string());
        }
        let (tx, rx) = mpsc::channel::<HotkeyStatus>();
        if let Ok(mut guard) = self.pending.lock() {
            *guard = Some(PendingRebind {
                toggle_spec: toggle_spec.to_string(),
                sync_spec: sync_spec.to_string(),
                toggle,
                sync,
                reply: tx,
            });
        }
        #[cfg(windows)]
        unsafe {
            use windows_sys::Win32::UI::WindowsAndMessaging::{PostThreadMessageW, WM_APP};
            PostThreadMessageW(self.thread_id, WM_APP + 1, 0, 0);
        }
        #[cfg(not(windows))]
        {
            return Ok(HotkeyStatus {
                toggle_registered: true,
                sync_registered: true,
                warning: None,
            });
        }
        let st = rx
            .recv_timeout(Duration::from_millis(800))
            .map_err(|_| "更新热键超时".to_string())?;
        if let Some(warn) = &st.warning {
            return Err(warn.clone());
        }
        Ok(st)
    }
}

impl Drop for HotkeyController {
    fn drop(&mut self) {
        #[cfg(windows)]
        unsafe {
            use windows_sys::Win32::UI::WindowsAndMessaging::{PostThreadMessageW, WM_APP};
            PostThreadMessageW(self.thread_id, WM_APP + 2, 0, 0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hotkey_parser_supports_standard_combinations() {
        let m = parse_hotkey_spec("Alt+M").unwrap();
        assert_eq!(m.vk, b'M' as u32);
        let f8 = parse_hotkey_spec("Ctrl+Shift+F8").unwrap();
        assert_eq!(f8.vk, 0x77);
        assert!(parse_hotkey_spec("Alt+").is_err());
    }

    #[cfg(windows)]
    #[test]
    fn live_win32_hotkey_conflict_is_detected_and_cleaned_up() {
        let ctrl1 = HotkeyController::start("Ctrl+Alt+Shift+F11", "Ctrl+Alt+Shift+F12", |_| {})
            .expect("first hotkey controller should start");
        assert!(ctrl1.initial_status().toggle_registered);
        assert!(ctrl1.initial_status().sync_registered);
        assert!(ctrl1.initial_status().warning.is_none());

        // Second controller trying to claim identical hotkeys must detect OS conflict cleanly
        let ctrl2 = HotkeyController::start("Ctrl+Alt+Shift+F11", "Ctrl+Alt+Shift+F12", |_| {})
            .expect("second hotkey controller should start");
        assert!(!ctrl2.initial_status().toggle_registered);
        assert!(!ctrl2.initial_status().sync_registered);
        assert!(ctrl2.initial_status().warning.is_some());

        // Rebinding ctrl1 to identical toggle/sync must error cleanly
        assert!(ctrl1.rebind("Ctrl+Alt+Shift+F10", "Ctrl+Alt+Shift+F10").is_err());
        drop(ctrl2);
        drop(ctrl1);
    }
}
