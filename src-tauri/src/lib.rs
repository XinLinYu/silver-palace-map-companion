pub mod hotkey_win32;
pub mod minimap_tracker;
pub mod pack_loader;
pub mod screen_capture;
pub mod storage;
pub mod updater;
pub mod vision_sync;

use hotkey_win32::{HotkeyAction, HotkeyController, HotkeyStatus};
use minimap_tracker::{
    now_epoch_ms, MinimapTrackerCore, PlayerPosePayload, TrackingAvailabilityPayload,
    TrackingAvailabilityTracker,
};
use pack_loader::{
    download_core_pack, parse_pack_from_dir, resolve_or_fetch_pack_asset,
    try_resolve_local_pack_asset, PackData,
};
use screen_capture::{
    capture_rect_rgba, capture_rect_rgba_reuse, compute_minimap_roi_spec,
    detect_game_client_or_desktop_rect, detect_unoccluded_game_minimap, find_game_window_hwnd,
    MinimapCaptureGate, ScreenRect,
};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use storage::{
    load_config, load_progress, save_config, save_progress, AppConfig, ConfigPatch, ImportSummary,
    ProgressStore, ProgressSummary, WindowRect,
};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent};
use updater::{
    cleanup_previous_update_artifacts, download_and_verify_update, fetch_latest_manifest,
    is_newer_version, launch_staged_update_installer, UpdateStatusPayload, CURRENT_APP_VERSION,
};
use vision_sync::{extract_hud_minimap_patch, MapFeatureIndex, ViewportMatchResult};

#[derive(Debug, Clone)]
pub struct PackRouteSnapshot {
    pub active_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub allow_cdn: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExpandPreparePayload {
    pub seq: u64,
    pub was_pill: bool,
    pub is_maximized: bool,
    pub center_on_player: bool,
    pub player_pose: PlayerPosePayload,
    pub tracking_availability: TrackingAvailabilityPayload,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemeChangedPayload {
    pub theme_mode: String,
    pub accent_preset: String,
}

pub struct AppState {
    pub data_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub config: Mutex<AppConfig>,
    pub pack_route: Mutex<PackRouteSnapshot>,
    pub progress: Mutex<ProgressStore>,
    pub pack: Mutex<Option<PackData>>,
    pub vision_index: Mutex<Option<Arc<MapFeatureIndex>>>,
    pub tracker: Mutex<MinimapTrackerCore>,
    pub availability: Mutex<TrackingAvailabilityTracker>,
    pub update_status: Mutex<UpdateStatusPayload>,
    pub update_busy: AtomicBool,
    pub last_game_client_rect: Mutex<Option<ScreenRect>>,
    pub last_external_hwnd: AtomicIsize,
    pub last_fg_checked_hwnd: AtomicIsize,
    pub main_hwnd: AtomicIsize,
    pub mini_pill_mode: Mutex<bool>,
    pub pill_preferred: AtomicBool,
    pub pill_click_through: AtomicBool,
    pub last_pill_pos_save_ms: AtomicU64,
    pub minimized_by_anim: AtomicBool,
    pub transition_busy: AtomicBool,
    pub expand_seq: AtomicU64,
    pub pending_expand_ack: Mutex<Option<(u64, tokio::sync::oneshot::Sender<()>)>>,
    pub hotkeys: Mutex<Option<HotkeyController>>,
    pub hotkey_status: Mutex<HotkeyStatus>,
    pub tray_items: Mutex<Option<(MenuItem<tauri::Wry>, MenuItem<tauri::Wry>)>>,
    pub selftest_mode: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowAnimEvent {
    pub kind: String,
    pub is_maximized: bool,
    pub duration_ms: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PillWindowMetrics {
    pub logical_width: f64,
    pub logical_height: f64,
    pub is_visible: bool,
    pub has_layered: bool,
    pub has_transparent_flag: bool,
    pub has_noactivate: bool,
    pub click_through_state: bool,
    pub own_process_foreground: bool,
}

struct TransitionGuard<'a>(&'a AtomicBool);

impl Drop for TransitionGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

fn try_acquire_transition(state: &AppState) -> Option<TransitionGuard<'_>> {
    if state
        .transition_busy
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_ok()
    {
        Some(TransitionGuard(&state.transition_busy))
    } else {
        None
    }
}

async fn acquire_transition_wait<'a>(state: &'a AppState) -> Result<TransitionGuard<'a>, String> {
    for _ in 0..70 {
        if let Some(guard) = try_acquire_transition(state) {
            return Ok(guard);
        }
        tokio::time::sleep(std::time::Duration::from_millis(15)).await;
    }
    Err("窗口正在切换中，请稍候重试".to_string())
}

static PANIC_LOG_PATH: OnceLock<PathBuf> = OnceLock::new();

fn install_crash_diagnostics_panic_hook() {
    static HOOK_INSTALLED: OnceLock<()> = OnceLock::new();
    HOOK_INSTALLED.get_or_init(|| {
        let prev = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            if let Some(log_path) = PANIC_LOG_PATH.get() {
                use std::io::Write;
                let ts = now_epoch_ms();
                let th = std::thread::current()
                    .name()
                    .unwrap_or("unnamed")
                    .to_string();
                let loc = info
                    .location()
                    .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
                    .unwrap_or_else(|| "unknown".to_string());
                let msg = if let Some(s) = info.payload().downcast_ref::<&str>() {
                    (*s).to_string()
                } else if let Some(s) = info.payload().downcast_ref::<String>() {
                    s.clone()
                } else {
                    "opaque panic payload".to_string()
                };
                if let Ok(mut f) = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(log_path)
                {
                    let _ = writeln!(f, "[ts={} thread={} loc={}] {}", ts, th, loc, msg);
                }
            }
            prev(info);
        }));
    });
}

fn build_sppack_response(
    status: u16,
    mime: &str,
    body: Vec<u8>,
) -> tauri::http::Response<Vec<u8>> {
    let mut builder = tauri::http::Response::builder()
        .status(status)
        .header("Content-Type", mime)
        .header("Access-Control-Allow-Origin", "*");
    if status == 200 {
        builder = builder.header("Cache-Control", "public, max-age=86400");
    }
    builder
        .body(body)
        .unwrap_or_else(|_| tauri::http::Response::new(Vec::new()))
}

struct SppackResponderGuard {
    responder: Option<tauri::UriSchemeResponder>,
}

impl SppackResponderGuard {
    fn new(responder: tauri::UriSchemeResponder) -> Self {
        Self {
            responder: Some(responder),
        }
    }

    fn respond(mut self, response: tauri::http::Response<Vec<u8>>) {
        if let Some(r) = self.responder.take() {
            r.respond(response);
        }
    }
}

impl Drop for SppackResponderGuard {
    fn drop(&mut self) {
        if let Some(r) = self.responder.take() {
            r.respond(build_sppack_response(
                504,
                "text/plain; charset=utf-8",
                b"sppack async request cancelled".to_vec(),
            ));
        }
    }
}

async fn on_main_thread<R, F>(app: &AppHandle, f: F) -> Result<R, String>
where
    R: Send + 'static,
    F: FnOnce() -> R + Send + 'static,
{
    let (tx, rx) = tokio::sync::oneshot::channel::<Result<R, String>>();
    app.run_on_main_thread(move || {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f))
            .map_err(|_| "主线程任务内部异常".to_string());
        let _ = tx.send(res);
    })
    .map_err(|e| format!("主线程调度失败: {}", e))?;
    rx.await
        .map_err(|_| "主线程任务通道已关闭".to_string())?
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppBootstrapPayload {
    pub config: AppConfig,
    pub progress: ProgressSummary,
    pub pack: Option<PackData>,
    pub vision_ready: bool,
    pub mini_pill_mode: bool,
    pub hotkey_warning: Option<String>,
    pub selftest_mode: bool,
    pub player_pose: PlayerPosePayload,
    pub tracking_availability: TrackingAvailabilityPayload,
    pub update_status: UpdateStatusPayload,
}

fn resolve_pack_route_snapshot(cfg: &AppConfig, cache_dir: &Path) -> PackRouteSnapshot {
    let active_dir = cfg
        .active_pack_dir
        .as_deref()
        .map(PathBuf::from)
        .filter(|p| p.join("data.js").is_file())
        .or_else(bundled_pack_dir)
        .unwrap_or_else(|| cache_dir.to_path_buf());
    PackRouteSnapshot {
        active_dir,
        cache_dir: cache_dir.to_path_buf(),
        allow_cdn: cfg.online_cache_mode,
    }
}

fn refresh_pack_route(state: &AppState, cfg: &AppConfig) {
    let snap = resolve_pack_route_snapshot(cfg, &state.cache_dir);
    if let Ok(mut guard) = state.pack_route.lock() {
        *guard = snap;
    }
}

fn theme_window_bg_color(theme_mode: &str) -> tauri::window::Color {
    if theme_mode == "light" {
        tauri::window::Color(248, 250, 252, 255)
    } else {
        tauri::window::Color(14, 16, 21, 255)
    }
}

#[cfg(windows)]
fn set_window_cloaked(window: &tauri::WebviewWindow, cloaked: bool) {
    use std::ffi::c_void;
    use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_CLOAK};

    let Ok(hwnd) = window.hwnd() else {
        return;
    };
    let raw_hwnd = hwnd.0 as windows_sys::Win32::Foundation::HWND;
    let val: i32 = if cloaked { 1 } else { 0 };
    unsafe {
        let _ = DwmSetWindowAttribute(
            raw_hwnd,
            DWMWA_CLOAK as u32,
            &val as *const i32 as *const c_void,
            std::mem::size_of::<i32>() as u32,
        );
    }
}

#[cfg(not(windows))]
fn set_window_cloaked(_window: &tauri::WebviewWindow, _cloaked: bool) {}

fn feature_index_cache_path(data_dir: &Path) -> PathBuf {
    data_dir.join("feature_index_v3.bin")
}

fn exe_sibling_dir(name: &str) -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join(name)))
}

fn bundled_pack_dir() -> Option<PathBuf> {
    exe_sibling_dir("pack-data").filter(|p| {
        p.join("data.js").is_file() && p.join("assets").join("map.webp").is_file()
    })
}

fn clamp_pos_to_monitor(
    window: &tauri::WebviewWindow,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
) -> (i32, i32) {
    let monitors = window.available_monitors().unwrap_or_default();
    let best_mon = if !monitors.is_empty() {
        let cx = x as i64 + (w as i64 / 2);
        let cy = y as i64 + (h as i64 / 2);
        monitors
            .into_iter()
            .min_by_key(|mon| {
                let mp = mon.position();
                let ms = mon.size();
                let x0 = mp.x as i64;
                let y0 = mp.y as i64;
                let x1 = x0 + ms.width as i64;
                let y1 = y0 + ms.height as i64;
                let dx = if cx < x0 {
                    x0 - cx
                } else if cx > x1 {
                    cx - x1
                } else {
                    0
                };
                let dy = if cy < y0 {
                    y0 - cy
                } else if cy > y1 {
                    cy - y1
                } else {
                    0
                };
                dx * dx + dy * dy
            })
    } else {
        window.primary_monitor().ok().flatten()
    };

    if let Some(mon) = best_mon {
        let mp = mon.position();
        let ms = mon.size();
        let max_x = mp.x + (ms.width as i32) - w.min(ms.width as i32).max(40);
        let max_y = mp.y + (ms.height as i32) - h.min(ms.height as i32).max(40);
        return (
            x.clamp(mp.x, max_x.max(mp.x)),
            y.clamp(mp.y, max_y.max(mp.y)),
        );
    }
    (x.max(0), y.max(0))
}

fn build_vision_index_in_background(app: AppHandle, pack: PackData) {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let cache_file = feature_index_cache_path(&state.data_dir);
        match MapFeatureIndex::load_or_build(&pack, &cache_file) {
            Ok(idx) => {
                if let Ok(mut guard) = state.vision_index.lock() {
                    *guard = Some(Arc::new(idx));
                }
                let _ = app.emit("vision-index-ready", true);
            }
            Err(err) => {
                let _ = app.emit("vision-index-error", err);
            }
        }
    });
}

/// Evaluates a standard CSS `cubic-bezier(x1, y1, x2, y2)` easing function at normalized time `t`.
/// Solves `B_x(u) = t` via Newton-Raphson with bisection fallback, then evaluates `B_y(u)`.
pub fn eval_cubic_bezier(x1: f64, y1: f64, x2: f64, y2: f64, t: f64) -> f64 {
    if t <= 0.0 {
        return 0.0;
    }
    if t >= 1.0 {
        return 1.0;
    }

    let cx = 3.0 * x1;
    let bx = 3.0 * (x2 - x1) - cx;
    let ax = 1.0 - cx - bx;

    let cy = 3.0 * y1;
    let by = 3.0 * (y2 - y1) - cy;
    let ay = 1.0 - cy - by;

    let sample_x = |u: f64| ((ax * u + bx) * u + cx) * u;
    let sample_y = |u: f64| ((ay * u + by) * u + cy) * u;
    let sample_dx = |u: f64| (3.0 * ax * u + 2.0 * bx) * u + cx;

    let mut u = t;
    let mut solved = false;
    for _ in 0..8 {
        let err = sample_x(u) - t;
        if err.abs() < 1e-6 {
            solved = true;
            break;
        }
        let dx = sample_dx(u);
        if dx.abs() < 1e-6 {
            break;
        }
        u = (u - err / dx).clamp(0.0, 1.0);
    }

    if !solved {
        let mut lo = 0.0;
        let mut hi = 1.0;
        u = t;
        for _ in 0..16 {
            let x = sample_x(u);
            if (x - t).abs() < 1e-6 {
                break;
            }
            if x < t {
                lo = u;
            } else {
                hi = u;
            }
            u = 0.5 * (lo + hi);
        }
    }

    sample_y(u)
}

const BEZIER_STANDARD: (f64, f64, f64, f64) = (0.22, 1.0, 0.36, 1.0);
const BEZIER_EXIT: (f64, f64, f64, f64) = (0.32, 0.0, 0.67, 0.0);

#[inline]
fn lerp_i32(a: i32, b: i32, e: f64) -> i32 {
    (a as f64 + (b - a) as f64 * e).round() as i32
}

#[cfg(windows)]
fn dwm_flush_once() {
    use windows_sys::Win32::Graphics::Dwm::DwmFlush;
    let t0 = std::time::Instant::now();
    unsafe {
        let _ = DwmFlush();
    }
    if t0.elapsed() < std::time::Duration::from_millis(6) {
        std::thread::sleep(std::time::Duration::from_millis(8));
    }
}

#[cfg(not(windows))]
fn dwm_flush_once() {
    std::thread::sleep(std::time::Duration::from_millis(12));
}

#[cfg(windows)]
fn apply_raw_window_alpha(window: &tauri::WebviewWindow, alpha: u8, strip_layered_at_opaque: bool) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, SetLayeredWindowAttributes, SetWindowLongPtrW, GWL_EXSTYLE, LWA_ALPHA,
        WS_EX_LAYERED,
    };

    let Ok(hwnd) = window.hwnd() else {
        return;
    };
    let raw_hwnd = hwnd.0 as windows_sys::Win32::Foundation::HWND;
    unsafe {
        let ex = GetWindowLongPtrW(raw_hwnd, GWL_EXSTYLE);
        if alpha == 255 && strip_layered_at_opaque {
            if (ex & (WS_EX_LAYERED as isize)) != 0 {
                SetWindowLongPtrW(raw_hwnd, GWL_EXSTYLE, ex & !(WS_EX_LAYERED as isize));
            }
        } else {
            if (ex & (WS_EX_LAYERED as isize)) == 0 {
                SetWindowLongPtrW(raw_hwnd, GWL_EXSTYLE, ex | (WS_EX_LAYERED as isize));
            }
            let _ = SetLayeredWindowAttributes(raw_hwnd, 0, alpha, LWA_ALPHA);
        }
    }
}

#[cfg(not(windows))]
fn apply_raw_window_alpha(_window: &tauri::WebviewWindow, _alpha: u8, _strip: bool) {}

#[cfg(windows)]
fn read_window_alpha(window: &tauri::WebviewWindow) -> u8 {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetLayeredWindowAttributes, GetWindowLongPtrW, GWL_EXSTYLE, LWA_ALPHA, WS_EX_LAYERED,
    };

    let Ok(hwnd) = window.hwnd() else {
        return 255;
    };
    let raw_hwnd = hwnd.0 as windows_sys::Win32::Foundation::HWND;
    unsafe {
        let ex = GetWindowLongPtrW(raw_hwnd, GWL_EXSTYLE);
        if (ex & (WS_EX_LAYERED as isize)) == 0 {
            return 255;
        }
        let mut alpha: u8 = 255;
        let mut flags: u32 = 0;
        if GetLayeredWindowAttributes(raw_hwnd, std::ptr::null_mut(), &mut alpha, &mut flags) != 0
            && (flags & LWA_ALPHA) != 0
        {
            return alpha;
        }
        255
    }
}

#[cfg(not(windows))]
fn read_window_alpha(_window: &tauri::WebviewWindow) -> u8 {
    255
}

#[cfg(windows)]
fn apply_native_window_opacity(window: &tauri::WebviewWindow, opacity: f32) {
    let clamped = opacity.clamp(0.35, 1.0);
    let alpha = (clamped * 255.0).round().clamp(89.0, 255.0) as u8;
    // Keep WS_EX_LAYERED permanently attached on `main` even at alpha=255 so DWM never
    // tears down and recreates the layered redirection surface during expand/collapse fades.
    apply_raw_window_alpha(window, alpha, false);
}

#[cfg(not(windows))]
fn apply_native_window_opacity(_window: &tauri::WebviewWindow, _opacity: f32) {}

#[cfg(windows)]
fn get_window_rect_and_work_area(window: &tauri::WebviewWindow) -> Option<(WindowRect, WindowRect)> {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowRect;

    let hwnd = window.hwnd().ok()?;
    let raw_hwnd = hwnd.0 as windows_sys::Win32::Foundation::HWND;
    unsafe {
        let mut wr: RECT = std::mem::zeroed();
        if GetWindowRect(raw_hwnd, &mut wr) == 0 {
            return None;
        }
        let hmon = MonitorFromWindow(raw_hwnd, MONITOR_DEFAULTTONEAREST);
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(hmon, &mut mi) == 0 {
            return None;
        }
        let cur = WindowRect {
            x: wr.left,
            y: wr.top,
            width: (wr.right - wr.left).max(1) as u32,
            height: (wr.bottom - wr.top).max(1) as u32,
        };
        let work = WindowRect {
            x: mi.rcWork.left,
            y: mi.rcWork.top,
            width: (mi.rcWork.right - mi.rcWork.left).max(1) as u32,
            height: (mi.rcWork.bottom - mi.rcWork.top).max(1) as u32,
        };
        Some((cur, work))
    }
}

#[cfg(not(windows))]
fn get_window_rect_and_work_area(_window: &tauri::WebviewWindow) -> Option<(WindowRect, WindowRect)> {
    None
}

#[cfg(windows)]
fn set_window_rect_fast(window: &tauri::WebviewWindow, rect: &WindowRect) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SetWindowPos, SWP_NOACTIVATE, SWP_NOZORDER,
    };
    if let Ok(hwnd) = window.hwnd() {
        let raw_hwnd = hwnd.0 as windows_sys::Win32::Foundation::HWND;
        unsafe {
            let _ = SetWindowPos(
                raw_hwnd,
                std::ptr::null_mut(),
                rect.x,
                rect.y,
                rect.width as i32,
                rect.height as i32,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }
}

#[cfg(not(windows))]
fn set_window_rect_fast(_window: &tauri::WebviewWindow, _rect: &WindowRect) {}

#[cfg(windows)]
fn set_window_pos_only(window: &tauri::WebviewWindow, x: i32, y: i32) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SetWindowPos, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER,
    };
    if let Ok(hwnd) = window.hwnd() {
        let raw_hwnd = hwnd.0 as windows_sys::Win32::Foundation::HWND;
        unsafe {
            let _ = SetWindowPos(
                raw_hwnd,
                std::ptr::null_mut(),
                x,
                y,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }
}

#[cfg(not(windows))]
fn set_window_pos_only(_window: &tauri::WebviewWindow, _x: i32, _y: i32) {}

#[cfg(windows)]
fn apply_window_placement(window: &tauri::WebviewWindow, normal_rect: &WindowRect, show_cmd: u32) {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowPlacement, SetWindowPlacement, WINDOWPLACEMENT,
    };
    if let Ok(hwnd) = window.hwnd() {
        let raw_hwnd = hwnd.0 as windows_sys::Win32::Foundation::HWND;
        unsafe {
            let mut wp: WINDOWPLACEMENT = std::mem::zeroed();
            wp.length = std::mem::size_of::<WINDOWPLACEMENT>() as u32;
            let _ = GetWindowPlacement(raw_hwnd, &mut wp);
            wp.showCmd = show_cmd;
            wp.rcNormalPosition = RECT {
                left: normal_rect.x,
                top: normal_rect.y,
                right: normal_rect.x + normal_rect.width as i32,
                bottom: normal_rect.y + normal_rect.height as i32,
            };
            let _ = SetWindowPlacement(raw_hwnd, &wp);
        }
    }
}

#[cfg(not(windows))]
fn apply_window_placement(_window: &tauri::WebviewWindow, _normal_rect: &WindowRect, _show_cmd: u32) {}

fn compute_target_windowed_rect(
    saved: Option<&WindowRect>,
    work: &WindowRect,
    scale: f64,
) -> WindowRect {
    let min_w = (680.0 * scale).round() as u32;
    let min_h = (460.0 * scale).round() as u32;

    if let Some(r) = saved {
        let clearly_smaller =
            r.width + 36 < work.width || r.height + 36 < work.height;
        if r.width >= min_w && r.height >= min_h && clearly_smaller {
            let w = r.width.min(work.width);
            let h = r.height.min(work.height);
            let max_x = work.x + (work.width as i32) - (w as i32);
            let max_y = work.y + (work.height as i32) - (h as i32);
            return WindowRect {
                x: r.x.clamp(work.x, max_x.max(work.x)),
                y: r.y.clamp(work.y, max_y.max(work.y)),
                width: w,
                height: h,
            };
        }
    }

    let desired_w = ((1240.0 * scale).round() as u32)
        .min((work.width as f64 * 0.84).round() as u32)
        .max(min_w.min(work.width));
    let desired_h = ((800.0 * scale).round() as u32)
        .min((work.height as f64 * 0.86).round() as u32)
        .max(min_h.min(work.height));
    let cx = work.x + ((work.width as i32 - desired_w as i32) / 2).max(0);
    let cy = work.y + ((work.height as i32 - desired_h as i32) / 2).max(0);
    WindowRect {
        x: cx,
        y: cy,
        width: desired_w,
        height: desired_h,
    }
}

/// Drives a pure Win32 DWM hardware alpha fade directly against `main_hwnd` from a high-priority
/// worker thread on a fixed 8ms (~120Hz) monotonic cadence, completely decoupled from the WebView2
/// UI thread and GPU-stalled `DwmFlush()` waits so transitions stay silky even at 100% GPU load.
#[cfg(windows)]
async fn animate_main_window_alpha(
    app: &AppHandle,
    from_opacity: f32,
    to_opacity: f32,
    duration_ms: u64,
    bezier: (f64, f64, f64, f64),
    _final_strip_if_opaque: bool,
) {
    let mut raw_hwnd_val = app.state::<AppState>().main_hwnd.load(Ordering::Relaxed);
    if raw_hwnd_val == 0 {
        let app_c = app.clone();
        if let Ok(Some(h)) = on_main_thread(app, move || {
            app_c
                .get_webview_window("main")
                .and_then(|w| w.hwnd().ok())
                .map(|h| h.0 as isize)
        })
        .await
        {
            raw_hwnd_val = h;
            app.state::<AppState>()
                .main_hwnd
                .store(h, Ordering::SeqCst);
        }
    }
    if raw_hwnd_val == 0 {
        return;
    }

    let _ = tokio::task::spawn_blocking(move || {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::System::Threading::{
            GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL,
            THREAD_PRIORITY_NORMAL,
        };
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GetWindowLongPtrW, SetLayeredWindowAttributes, SetWindowLongPtrW, GWL_EXSTYLE,
            LWA_ALPHA, WS_EX_LAYERED,
        };

        let raw_hwnd = raw_hwnd_val as HWND;
        let thread = unsafe { GetCurrentThread() };
        unsafe {
            let _ = SetThreadPriority(thread, THREAD_PRIORITY_ABOVE_NORMAL);
            let ex = GetWindowLongPtrW(raw_hwnd, GWL_EXSTYLE);
            if (ex & (WS_EX_LAYERED as isize)) == 0 {
                SetWindowLongPtrW(raw_hwnd, GWL_EXSTYLE, ex | (WS_EX_LAYERED as isize));
            }
        }

        let start = std::time::Instant::now();
        let dur = std::time::Duration::from_millis(duration_ms.max(16));
        let (x1, y1, x2, y2) = bezier;
        let mut last_alpha: Option<u8> = None;
        let mut frame: u64 = 0;

        loop {
            let raw_t = (start.elapsed().as_secs_f64() / dur.as_secs_f64()).clamp(0.0, 1.0);
            let eased = eval_cubic_bezier(x1, y1, x2, y2, raw_t);
            let op = (from_opacity as f64 + (to_opacity - from_opacity) as f64 * eased)
                .clamp(0.0, 1.0);
            let alpha = (op * 255.0).round() as u8;
            if last_alpha != Some(alpha) || raw_t >= 1.0 {
                unsafe {
                    let _ = SetLayeredWindowAttributes(raw_hwnd, 0, alpha, LWA_ALPHA);
                }
                last_alpha = Some(alpha);
            }
            if raw_t >= 1.0 {
                break;
            }
            frame += 1;
            let next_target = start + std::time::Duration::from_millis(frame * 5);
            let now = std::time::Instant::now();
            if next_target > now {
                std::thread::sleep(next_target - now);
            }
        }

        unsafe {
            let _ = SetThreadPriority(thread, THREAD_PRIORITY_NORMAL);
        }
    })
    .await;
}

#[cfg(not(windows))]
async fn animate_main_window_alpha(
    _app: &AppHandle,
    _from_opacity: f32,
    _to_opacity: f32,
    duration_ms: u64,
    _bezier: (f64, f64, f64, f64),
    _final_strip_if_opaque: bool,
) {
    tokio::time::sleep(std::time::Duration::from_millis(duration_ms.min(160))).await;
}

fn emit_window_anim(app: &AppHandle, kind: &str, is_maximized: bool, duration_ms: u32) {
    let _ = app.emit(
        "window-anim-state",
        WindowAnimEvent {
            kind: kind.to_string(),
            is_maximized,
            duration_ms,
        },
    );
}

/// Configures the floating pill window as a pure WS_POPUP (bypassing Windows 136px SM_CXMINTRACK
/// width clamp) with exact 44x44 logical size and WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
/// actively re-asserting topmost Z-order above borderless games and toggling WS_EX_TRANSPARENT
/// for 100% OS-level mouse click-through without touching SetLayeredWindowAttributes.
#[cfg(windows)]
fn configure_pill_window_exstyle(
    pill_win: &tauri::WebviewWindow,
    click_through: bool,
    always_on_top: bool,
) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, SetWindowLongPtrW, SetWindowPos, GWL_EXSTYLE, GWL_STYLE,
        HWND_NOTOPMOST, HWND_TOPMOST, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE,
        SWP_NOSENDCHANGING, WS_CAPTION, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
        WS_EX_TRANSPARENT, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_POPUP, WS_SYSMENU, WS_THICKFRAME,
    };

    let Ok(hwnd) = pill_win.hwnd() else {
        return;
    };
    let raw_hwnd = hwnd.0 as windows_sys::Win32::Foundation::HWND;
    let scale = pill_win.scale_factor().unwrap_or(1.0);
    let phys_side = (44.0 * scale).round() as i32;

    unsafe {
        let style = GetWindowLongPtrW(raw_hwnd, GWL_STYLE);
        let strip_mask =
            (WS_CAPTION | WS_THICKFRAME | WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_SYSMENU) as isize;
        let next_style = (style & !strip_mask) | (WS_POPUP as isize);
        if next_style != style {
            SetWindowLongPtrW(raw_hwnd, GWL_STYLE, next_style);
        }

        let ex = GetWindowLongPtrW(raw_hwnd, GWL_EXSTYLE);
        let base_flags = (WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW) as isize;
        let next_ex = if click_through {
            (ex | base_flags) | (WS_EX_TRANSPARENT as isize)
        } else {
            (ex | base_flags) & !(WS_EX_TRANSPARENT as isize)
        };
        if next_ex != ex {
            SetWindowLongPtrW(raw_hwnd, GWL_EXSTYLE, next_ex);
        }

        let z_after = if always_on_top {
            HWND_TOPMOST
        } else {
            HWND_NOTOPMOST
        };
        let _ = SetWindowPos(
            raw_hwnd,
            z_after,
            0,
            0,
            phys_side,
            phys_side,
            SWP_NOMOVE | SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_NOSENDCHANGING,
        );
    }
}

#[cfg(not(windows))]
fn configure_pill_window_exstyle(
    _pill_win: &tauri::WebviewWindow,
    _click_through: bool,
    _always_on_top: bool,
) {
}

/// Shows the floating pill window strictly without activating it (`SW_SHOWNOACTIVATE`) and
/// without going through `tao::Window::set_visible(true)`, which clears `WS_EX_NOACTIVATE`
/// and calls `ShowWindow(SW_SHOW)` (stealing foreground focus away from the game).
#[cfg(windows)]
fn show_pill_window_no_activate(
    pill_win: &tauri::WebviewWindow,
    click_through: bool,
    always_on_top: bool,
) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_SHOWNOACTIVATE};

    configure_pill_window_exstyle(pill_win, click_through, always_on_top);
    if let Ok(hwnd) = pill_win.hwnd() {
        let raw_hwnd = hwnd.0 as windows_sys::Win32::Foundation::HWND;
        unsafe {
            let _ = ShowWindow(raw_hwnd, SW_SHOWNOACTIVATE);
        }
    }
    configure_pill_window_exstyle(pill_win, click_through, always_on_top);
}

#[cfg(not(windows))]
fn show_pill_window_no_activate(
    pill_win: &tauri::WebviewWindow,
    _click_through: bool,
    _always_on_top: bool,
) {
    let _ = pill_win.show();
}

/// Hides the floating pill window directly via Win32 `SW_HIDE` without triggering
/// `tao`'s cached style/exstyle rewrite.
#[cfg(windows)]
fn hide_pill_window_cleanly(pill_win: &tauri::WebviewWindow) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_HIDE};

    if let Ok(hwnd) = pill_win.hwnd() {
        let raw_hwnd = hwnd.0 as windows_sys::Win32::Foundation::HWND;
        unsafe {
            let _ = ShowWindow(raw_hwnd, SW_HIDE);
        }
    }
}

#[cfg(not(windows))]
fn hide_pill_window_cleanly(pill_win: &tauri::WebviewWindow) {
    let _ = pill_win.hide();
}

#[cfg(windows)]
fn move_pill_window_no_activate(pill_win: &tauri::WebviewWindow, x: i32, y: i32) {
    set_window_pos_only(pill_win, x, y);
}

#[cfg(not(windows))]
fn move_pill_window_no_activate(pill_win: &tauri::WebviewWindow, x: i32, y: i32) {
    let _ = pill_win.set_position(tauri::Position::Physical(tauri::PhysicalPosition::new(x, y)));
}

#[cfg(windows)]
fn is_ignored_restore_class(class_name: &str) -> bool {
    matches!(
        class_name,
        "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "NotifyIconOverflowWindow"
            | "TopLevelWindowForOverflowXamlIsland"
            | "Windows.UI.Core.CoreWindow"
            | "MultitaskingViewFrame"
            | "XamlExplorerHostIslandWindow"
            | "Progman"
            | "WorkerW"
            | "IME"
            | "MSCTFIME UI"
            | "DummyDWMListenerWindow"
            | "EdgeUiInputTopWndClass"
    )
}

#[cfg(windows)]
fn is_eligible_restore_target(raw_hwnd: isize, own_pid: u32) -> bool {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetClassNameW, GetWindowLongPtrW, GetWindowTextW, GetWindowThreadProcessId, IsIconic,
        IsWindow, IsWindowVisible, GWL_EXSTYLE, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    };

    if raw_hwnd == 0 {
        return false;
    }
    let hwnd = raw_hwnd as HWND;
    unsafe {
        if IsWindow(hwnd) == 0 || IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
            return false;
        }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == 0 || pid == own_pid {
            return false;
        }

        let mut cls_buf = [0u16; 128];
        let clen = GetClassNameW(hwnd, cls_buf.as_mut_ptr(), cls_buf.len() as i32);
        if clen > 0 {
            let cls = String::from_utf16_lossy(&cls_buf[..clen as usize]);
            if is_ignored_restore_class(&cls) {
                return false;
            }
        }

        let mut title_buf = [0u16; 256];
        let tlen = GetWindowTextW(hwnd, title_buf.as_mut_ptr(), title_buf.len() as i32);
        let title = if tlen > 0 {
            String::from_utf16_lossy(&title_buf[..tlen as usize])
        } else {
            String::new()
        };
        if screen_capture::is_self_window_title(&title) {
            return false;
        }

        if !screen_capture::is_known_game_title(&title) {
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            if (ex & ((WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW) as isize)) != 0 {
                return false;
            }
        }
        true
    }
}

#[cfg(windows)]
fn is_own_process_foreground() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowThreadProcessId,
    };

    unsafe {
        let fg = GetForegroundWindow();
        if fg.is_null() {
            return false;
        }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(fg, &mut pid);
        pid == std::process::id()
    }
}

#[cfg(not(windows))]
fn is_own_process_foreground() -> bool {
    false
}

#[cfg(windows)]
fn is_own_or_empty_foreground() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowThreadProcessId,
    };

    unsafe {
        let fg = GetForegroundWindow();
        if fg.is_null() {
            return true;
        }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(fg, &mut pid);
        pid == 0 || pid == std::process::id()
    }
}

#[cfg(not(windows))]
fn is_own_or_empty_foreground() -> bool {
    false
}

#[cfg(windows)]
fn record_current_external_foreground(state: &AppState) {
    use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

    let fg = unsafe { GetForegroundWindow() };
    let raw = fg as isize;
    if raw == 0 || raw == state.last_fg_checked_hwnd.load(Ordering::Relaxed) {
        return;
    }
    state.last_fg_checked_hwnd.store(raw, Ordering::Relaxed);
    if is_eligible_restore_target(raw, std::process::id()) {
        state.last_external_hwnd.store(raw, Ordering::SeqCst);
    }
}

#[cfg(not(windows))]
fn record_current_external_foreground(_state: &AppState) {}

#[cfg(windows)]
fn resolve_restore_focus_target(state: &AppState) -> Option<isize> {
    let own_pid = std::process::id();
    let last = state.last_external_hwnd.load(Ordering::Relaxed);
    if is_eligible_restore_target(last, own_pid) {
        return Some(last);
    }
    find_game_window_hwnd().filter(|&h| is_eligible_restore_target(h, own_pid))
}

#[cfg(not(windows))]
fn resolve_restore_focus_target(_state: &AppState) -> Option<isize> {
    None
}

#[cfg(windows)]
fn restore_focus_to_hwnd(target_raw: isize) -> bool {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        AllowSetForegroundWindow, GetForegroundWindow, GetWindowThreadProcessId,
        SetForegroundWindow,
    };

    if !is_eligible_restore_target(target_raw, std::process::id()) {
        return false;
    }
    let target = target_raw as HWND;
    unsafe {
        if GetForegroundWindow() == target {
            return true;
        }
        let mut target_pid: u32 = 0;
        GetWindowThreadProcessId(target, &mut target_pid);
        if target_pid != 0 {
            let _ = AllowSetForegroundWindow(target_pid);
        }
        let _ = SetForegroundWindow(target);
        GetForegroundWindow() == target
    }
}

#[cfg(not(windows))]
fn restore_focus_to_hwnd(_target_raw: isize) -> bool {
    false
}

#[cfg(windows)]
fn strip_main_transparent_exstyle(window: &tauri::WebviewWindow) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, SetWindowLongPtrW, GWL_EXSTYLE, WS_EX_TRANSPARENT,
    };

    if let Ok(hwnd) = window.hwnd() {
        let raw_hwnd = hwnd.0 as windows_sys::Win32::Foundation::HWND;
        unsafe {
            let ex = GetWindowLongPtrW(raw_hwnd, GWL_EXSTYLE);
            if (ex & (WS_EX_TRANSPARENT as isize)) != 0 {
                SetWindowLongPtrW(raw_hwnd, GWL_EXSTYLE, ex & !(WS_EX_TRANSPARENT as isize));
            }
        }
    }
}

#[cfg(not(windows))]
fn strip_main_transparent_exstyle(_window: &tauri::WebviewWindow) {}

#[cfg(windows)]
fn query_pill_should_be_interactive() -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_MENU};
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetCursorInfo, CURSORINFO, CURSOR_SHOWING};

    unsafe {
        let alt_down = ((GetAsyncKeyState(VK_MENU as i32) as u16) & 0x8000) != 0;
        if alt_down {
            return true;
        }
        let mut ci: CURSORINFO = std::mem::zeroed();
        ci.cbSize = std::mem::size_of::<CURSORINFO>() as u32;
        if GetCursorInfo(&mut ci) != 0 {
            return (ci.flags & CURSOR_SHOWING) != 0;
        }
        false
    }
}

#[cfg(not(windows))]
fn query_pill_should_be_interactive() -> bool {
    true
}

#[cfg(windows)]
fn read_pill_win32_flags(pill_win: &tauri::WebviewWindow) -> (bool, bool, bool) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, GWL_EXSTYLE, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TRANSPARENT,
    };

    let Ok(hwnd) = pill_win.hwnd() else {
        return (false, false, false);
    };
    let raw_hwnd = hwnd.0 as windows_sys::Win32::Foundation::HWND;
    unsafe {
        let ex = GetWindowLongPtrW(raw_hwnd, GWL_EXSTYLE);
        (
            (ex & (WS_EX_LAYERED as isize)) != 0,
            (ex & (WS_EX_TRANSPARENT as isize)) != 0,
            (ex & (WS_EX_NOACTIVATE as isize)) != 0,
        )
    }
}

#[cfg(not(windows))]
fn read_pill_win32_flags(_pill_win: &tauri::WebviewWindow) -> (bool, bool, bool) {
    (true, false, true)
}

#[cfg(windows)]
fn disable_dwm_transitions(window: &tauri::WebviewWindow) {
    use std::ffi::c_void;
    use windows_sys::Win32::Graphics::Dwm::{
        DwmSetWindowAttribute, DWMWA_TRANSITIONS_FORCEDISABLED,
    };

    let Ok(hwnd) = window.hwnd() else {
        return;
    };
    let raw_hwnd = hwnd.0 as windows_sys::Win32::Foundation::HWND;
    let disable: i32 = 1;
    unsafe {
        let _ = DwmSetWindowAttribute(
            raw_hwnd,
            DWMWA_TRANSITIONS_FORCEDISABLED as u32,
            &disable as *const i32 as *const c_void,
            std::mem::size_of::<i32>() as u32,
        );
    }
}

#[cfg(not(windows))]
fn disable_dwm_transitions(_window: &tauri::WebviewWindow) {}

#[cfg(windows)]
fn hide_main_window_instant(window: &tauri::WebviewWindow) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, SetLayeredWindowAttributes, SetWindowLongPtrW, ShowWindow, GWL_EXSTYLE,
        LWA_ALPHA, SW_HIDE, WS_EX_LAYERED, WS_EX_TRANSPARENT,
    };

    if let Ok(hwnd) = window.hwnd() {
        let raw_hwnd = hwnd.0 as windows_sys::Win32::Foundation::HWND;
        unsafe {
            let ex = GetWindowLongPtrW(raw_hwnd, GWL_EXSTYLE);
            if (ex & (WS_EX_LAYERED as isize)) == 0 {
                SetWindowLongPtrW(raw_hwnd, GWL_EXSTYLE, ex | (WS_EX_LAYERED as isize));
            }
            let _ = SetLayeredWindowAttributes(raw_hwnd, 0, 0, LWA_ALPHA);
            let _ = ShowWindow(raw_hwnd, SW_HIDE);
            let ex_after = GetWindowLongPtrW(raw_hwnd, GWL_EXSTYLE);
            if (ex_after & (WS_EX_TRANSPARENT as isize)) != 0 {
                SetWindowLongPtrW(
                    raw_hwnd,
                    GWL_EXSTYLE,
                    ex_after & !(WS_EX_TRANSPARENT as isize),
                );
            }
        }
    }
    let _ = window.hide();
}

#[cfg(not(windows))]
fn hide_main_window_instant(window: &tauri::WebviewWindow) {
    let _ = window.hide();
}

/// Transfers foreground focus back to `restore_target` (typically the game window) while our
/// process still holds Win32 foreground rights, making `main_win` temporarily click-through at
/// alpha 0 so immediate hit-tests during target `WM_ACTIVATE` pass through to the game, then
/// hides `main_win` cleanly and verifies focus landed outside our process.
#[cfg(windows)]
fn hide_main_and_restore_focus(main_win: &tauri::WebviewWindow, restore_target: Option<isize>) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, SetLayeredWindowAttributes, SetWindowLongPtrW, GWL_EXSTYLE, LWA_ALPHA,
        WS_EX_LAYERED, WS_EX_TRANSPARENT,
    };

    let can_transfer = is_own_or_empty_foreground();
    if can_transfer {
        if let Some(target) = restore_target {
            if let Ok(hwnd) = main_win.hwnd() {
                let raw_hwnd = hwnd.0 as windows_sys::Win32::Foundation::HWND;
                unsafe {
                    let ex = GetWindowLongPtrW(raw_hwnd, GWL_EXSTYLE);
                    let want = ex | ((WS_EX_LAYERED | WS_EX_TRANSPARENT) as isize);
                    if want != ex {
                        SetWindowLongPtrW(raw_hwnd, GWL_EXSTYLE, want);
                    }
                    let _ = SetLayeredWindowAttributes(raw_hwnd, 0, 0, LWA_ALPHA);
                }
            }
            let _ = restore_focus_to_hwnd(target);
        }
    }

    hide_main_window_instant(main_win);

    if can_transfer {
        if let Some(target) = restore_target {
            if is_own_or_empty_foreground() {
                let _ = restore_focus_to_hwnd(target);
            }
        }
    }
}

#[cfg(not(windows))]
fn hide_main_and_restore_focus(main_win: &tauri::WebviewWindow, _restore_target: Option<isize>) {
    hide_main_window_instant(main_win);
}

#[cfg(windows)]
fn flush_dwm_for_clean_capture() {
    use windows_sys::Win32::Graphics::Dwm::DwmFlush;

    let t0 = std::time::Instant::now();
    unsafe {
        let _ = DwmFlush();
        let _ = DwmFlush();
    }
    let elapsed = t0.elapsed();
    let min_wait = std::time::Duration::from_millis(45);
    if elapsed < min_wait {
        std::thread::sleep(min_wait - elapsed);
    }
}

#[cfg(not(windows))]
fn flush_dwm_for_clean_capture() {
    std::thread::sleep(std::time::Duration::from_millis(45));
}

#[cfg(windows)]
fn flush_dwm_brief() {
    use windows_sys::Win32::Graphics::Dwm::DwmFlush;

    let t0 = std::time::Instant::now();
    unsafe {
        let _ = DwmFlush();
    }
    let elapsed = t0.elapsed();
    let min_wait = std::time::Duration::from_millis(24);
    if elapsed < min_wait {
        std::thread::sleep(min_wait - elapsed);
    }
}

#[cfg(not(windows))]
fn flush_dwm_brief() {
    std::thread::sleep(std::time::Duration::from_millis(24));
}

#[cfg(windows)]
fn activate_window_cleanly(window: &tauri::WebviewWindow) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{BringWindowToTop, SetForegroundWindow};

    if let Ok(hwnd) = window.hwnd() {
        let raw_hwnd = hwnd.0 as windows_sys::Win32::Foundation::HWND;
        unsafe {
            let _ = BringWindowToTop(raw_hwnd);
            let _ = SetForegroundWindow(raw_hwnd);
        }
    }
}

#[cfg(not(windows))]
fn activate_window_cleanly(window: &tauri::WebviewWindow) {
    let _ = window.set_focus();
}

fn save_current_expanded_rect(window: &tauri::WebviewWindow, state: &AppState) {
    if window.is_minimized().unwrap_or(false) {
        return;
    }
    let is_max = window.is_maximized().unwrap_or(false);
    let next_bounds = if !is_max {
        if let (Ok(pos), Ok(size)) = (window.outer_position(), window.outer_size()) {
            if pos.x > -20000 && pos.y > -20000 && size.width >= 300 && size.height >= 260 {
                Some(WindowRect {
                    x: pos.x,
                    y: pos.y,
                    width: size.width,
                    height: size.height,
                })
            } else {
                None
            }
        } else {
            None
        }
    } else {
        None
    };

    if let Ok(mut cfg) = state.config.lock() {
        let mut dirty = false;
        if cfg.was_maximized != is_max {
            cfg.was_maximized = is_max;
            dirty = true;
        }
        if let Some(rect) = next_bounds {
            if cfg.expanded_bounds.as_ref() != Some(&rect) {
                cfg.expanded_bounds = Some(rect);
                dirty = true;
            }
        }
        if dirty {
            let _ = save_config(&state.data_dir, &cfg);
        }
    }
}

fn save_current_pill_position(window: &tauri::WebviewWindow, state: &AppState) {
    if let Ok(pos) = window.outer_position() {
        if pos.x <= -20000 || pos.y <= -20000 {
            return;
        }
        let next_pos = Some([pos.x, pos.y]);
        if let Ok(mut cfg) = state.config.lock() {
            if cfg.pill_position != next_pos {
                cfg.pill_position = next_pos;
                let _ = save_config(&state.data_dir, &cfg);
                state
                    .last_pill_pos_save_ms
                    .store(now_epoch_ms(), Ordering::Relaxed);
            }
        }
    }
}

fn show_main_window_cleanly(app: &AppHandle, main_win: &tauri::WebviewWindow, state: &AppState) {
    let (was_max, opacity) = state
        .config
        .lock()
        .ok()
        .map(|cfg| (cfg.was_maximized, cfg.window_opacity))
        .unwrap_or((true, 0.96));

    if let Ok(mut g) = state.mini_pill_mode.lock() {
        *g = false;
    }
    if let Some(pill_win) = app.get_webview_window("pill") {
        if pill_win.is_visible().unwrap_or(false) {
            hide_pill_window_cleanly(&pill_win);
        }
    }
    state.minimized_by_anim.store(false, Ordering::SeqCst);
    strip_main_transparent_exstyle(main_win);
    if main_win.is_minimized().unwrap_or(false) {
        let _ = main_win.unminimize();
        if was_max {
            let _ = main_win.maximize();
        }
    }
    let _ = main_win.show();
    apply_native_window_opacity(main_win, opacity);
    activate_window_cleanly(main_win);
}

fn position_pill_window(pill_win: &tauri::WebviewWindow, state: &AppState) {
    let saved = state.config.lock().ok().and_then(|cfg| cfg.pill_position);
    if let Some([px, py]) = saved {
        if px > -20000 && py > -20000 {
            let pill_phys = (44.0 * pill_win.scale_factor().unwrap_or(1.0)).round() as i32;
            let (cx, cy) = clamp_pos_to_monitor(pill_win, px, py, pill_phys, pill_phys);
            move_pill_window_no_activate(pill_win, cx, cy);
            return;
        }
    }
    if let Ok(Some(mon)) = pill_win.primary_monitor() {
        let mp = mon.position();
        let ms = mon.size();
        let margin_x = (64.0 * mon.scale_factor()).round() as i32;
        let margin_y = (96.0 * mon.scale_factor()).round() as i32;
        let px = mp.x + (ms.width as i32) - margin_x;
        let py = mp.y + margin_y;
        move_pill_window_no_activate(pill_win, px.max(mp.x), py);
    }
}

fn unready_vision_result() -> ViewportMatchResult {
    ViewportMatchResult {
        matched: false,
        target_kind: "none".to_string(),
        scene_id: None,
        floor_id: None,
        leaflet_bounds: None,
        center_lat_lng: None,
        pixel_rect: None,
        scale_map_per_screen: None,
        inliers: 0,
        confidence: 0.0,
        elapsed_ms: 0,
        message: "正在准备地图定位数据，请稍候...".to_string(),
        player_lat_lng: None,
        player_map_pixel: None,
        player_heading_deg: None,
    }
}

/// Reads our own `main` window visibility & outer screen rect directly via Win32 HWND (< 2 µs)
/// with zero main-thread dispatch overhead.
#[cfg(windows)]
fn query_main_window_visibility_and_rect(main_hwnd_raw: isize) -> (bool, Option<ScreenRect>) {
    use windows_sys::Win32::Foundation::{HWND, RECT};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetLayeredWindowAttributes, GetWindowLongPtrW, GetWindowRect, IsIconic, IsWindowVisible,
        GWL_EXSTYLE, LWA_ALPHA, WS_EX_LAYERED,
    };

    if main_hwnd_raw == 0 {
        return (false, None);
    }
    let hwnd = main_hwnd_raw as HWND;
    unsafe {
        if IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
            return (false, None);
        }
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        if (ex & (WS_EX_LAYERED as isize)) != 0 {
            let mut alpha: u8 = 255;
            let mut flags: u32 = 0;
            if GetLayeredWindowAttributes(hwnd, std::ptr::null_mut(), &mut alpha, &mut flags) != 0
                && (flags & LWA_ALPHA) != 0
                && alpha < 16
            {
                return (false, None);
            }
        }
        let mut wr: RECT = std::mem::zeroed();
        if GetWindowRect(hwnd, &mut wr) == 0 {
            return (true, None);
        }
        let w = (wr.right - wr.left).max(0) as u32;
        let h = (wr.bottom - wr.top).max(0) as u32;
        if w == 0 || h == 0 {
            return (true, None);
        }
        (
            true,
            Some(ScreenRect {
                x: wr.left,
                y: wr.top,
                w,
                h,
            }),
        )
    }
}

#[cfg(not(windows))]
fn query_main_window_visibility_and_rect(_main_hwnd_raw: isize) -> (bool, Option<ScreenRect>) {
    (true, None)
}

#[cfg(windows)]
fn lower_current_thread_priority() {
    use windows_sys::Win32::System::Threading::{
        GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL,
    };
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
    }
}

#[cfg(not(windows))]
fn lower_current_thread_priority() {}

fn emit_player_pose_snapshot(app: &AppHandle) {
    let state = app.state::<AppState>();
    let (active, win_min) = state
        .config
        .lock()
        .map(|c| (c.live_track_player, c.trail_window_minutes))
        .unwrap_or((true, 10));
    let now = now_epoch_ms();
    let payload_opt = if let Ok(mut tr) = state.tracker.lock() {
        let payload = tr.build_payload(active, win_min, now);
        tr.mark_full_snapshot_sent();
        let _ = tr.should_emit_live_update();
        Some(payload)
    } else {
        None
    };
    if let Some(payload) = payload_opt {
        let _ = app.emit("player-pose-updated", payload);
    }
}

fn apply_viewport_player_calibration(app: &AppHandle, vp: &ViewportMatchResult) {
    if !vp.matched {
        return;
    }
    let (Some(px), Some(ll), Some(hdg)) =
        (vp.player_map_pixel, vp.player_lat_lng, vp.player_heading_deg)
    else {
        return;
    };
    let state = app.state::<AppState>();
    let (active, win_min) = state
        .config
        .lock()
        .map(|c| (c.live_track_player, c.trail_window_minutes))
        .unwrap_or((true, 10));
    let now = now_epoch_ms();
    let payload_opt = if let Ok(mut tr) = state.tracker.lock() {
        tr.ingest_viewport_player_calibration(
            &vp.target_kind,
            vp.scene_id.clone(),
            vp.floor_id.clone(),
            px,
            ll,
            hdg,
            now,
        );
        let _ = tr.should_emit_live_update();
        let payload = tr.build_payload(active, win_min, now);
        tr.mark_full_snapshot_sent();
        Some(payload)
    } else {
        None
    };
    if let Some(payload) = payload_opt {
        let _ = app.emit("player-pose-updated", payload);
    }
}

/// Starts the 60ms lightweight guard that makes the floating pill 100% click-through
/// while rotating camera in-game, unlocks it automatically when Alt is held or cursor is shown,
/// and runs a ~1s self-healing watchdog ensuring the pill never drops off-screen, behind a
/// borderless DX12 game, or out of sync with the main map window.
fn start_pill_clickthrough_guard(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let mut watchdog_ticks: u32 = 0;
        loop {
            let state = app.state::<AppState>();
            record_current_external_foreground(&state);
            let is_pill = state.mini_pill_mode.lock().map(|g| *g).unwrap_or(false);
            if !is_pill {
                watchdog_ticks = 0;
                tokio::time::sleep(std::time::Duration::from_millis(400)).await;
                continue;
            }

            let interactive = query_pill_should_be_interactive();
            let want_click_through = !interactive;
            let prev_ct = state.pill_click_through.load(Ordering::Relaxed);
            let always_on_top = state
                .config
                .lock()
                .map(|c| c.always_on_top)
                .unwrap_or(true);
            let busy = state.transition_busy.load(Ordering::Relaxed);

            if want_click_through != prev_ct {
                state
                    .pill_click_through
                    .store(want_click_through, Ordering::SeqCst);
                let app_c = app.clone();
                let _ = app.run_on_main_thread(move || {
                    if let Some(pill_win) = app_c.get_webview_window("pill") {
                        configure_pill_window_exstyle(&pill_win, want_click_through, always_on_top);
                    }
                });
                let _ = app.emit("pill-interactive-changed", interactive);
            }

            watchdog_ticks = watchdog_ticks.wrapping_add(1);
            if !busy && watchdog_ticks % 16 == 0 {
                let app_w = app.clone();
                let _ = app.run_on_main_thread(move || {
                    let st = app_w.state::<AppState>();
                    if st.transition_busy.load(Ordering::Relaxed) {
                        return;
                    }
                    let still_pill = st.mini_pill_mode.lock().map(|g| *g).unwrap_or(false);
                    if !still_pill {
                        return;
                    }
                    // Self-heal broken mutual exclusion if `main` became visible while pill flag stayed true
                    if let Some(main_win) = app_w.get_webview_window("main") {
                        if main_win.is_visible().unwrap_or(false)
                            && !main_win.is_minimized().unwrap_or(false)
                        {
                            if let Ok(mut g) = st.mini_pill_mode.lock() {
                                *g = false;
                            }
                            if let Some(pill_win) = app_w.get_webview_window("pill") {
                                hide_pill_window_cleanly(&pill_win);
                            }
                            let _ = app_w.emit("pill-mode-changed", false);
                            return;
                        }
                    }
                    if let Some(pill_win) = app_w.get_webview_window("pill") {
                        let visible = pill_win.is_visible().unwrap_or(false);
                        let scale = pill_win.scale_factor().unwrap_or(1.0);
                        let pill_phys = (44.0 * scale).round() as i32;
                        if let Ok(pos) = pill_win.outer_position() {
                            let (cx, cy) = clamp_pos_to_monitor(
                                &pill_win, pos.x, pos.y, pill_phys, pill_phys,
                            );
                            if (cx - pos.x).abs() > 2 || (cy - pos.y).abs() > 2 {
                                move_pill_window_no_activate(&pill_win, cx, cy);
                            }
                        } else {
                            position_pill_window(&pill_win, &st);
                        }
                        if !visible {
                            show_pill_window_no_activate(&pill_win, want_click_through, always_on_top);
                        } else {
                            configure_pill_window_exstyle(&pill_win, want_click_through, always_on_top);
                        }
                    }
                });
            }

            tokio::time::sleep(std::time::Duration::from_millis(60)).await;
        }
    });
}

fn emit_availability_if_changed(
    app: &AppHandle,
    change: Option<TrackingAvailabilityPayload>,
) {
    if let Some(payload) = change {
        let _ = app.emit("tracking-availability-changed", payload);
    }
}

/// Dedicated low-priority (`THREAD_PRIORITY_BELOW_NORMAL`) adaptive minimap tracker thread.
/// - Gear 1 (Locked): 125ms (8 Hz) local ZNCC (< 0.35ms CPU) for smooth multi-loop circular trails.
/// - Gear 2 (Unlocked / Unmapped Room): 750ms -> 1400ms throttled global search + static-frame skip.
/// - Gear 3 (Occluded / Companion Open / Game Minimized): 0ms image capture & 0 IPC wakeups.
/// - Reuses a single `RgbaImage` capture buffer (zero per-frame 200KB allocations) and drives the
///   deterministic room-safe `TrackingAvailabilityTracker` so rooms NEVER emit false toasts.
fn start_minimap_tracker_loop(app: AppHandle) {
    let _ = std::thread::Builder::new()
        .name("sp-minimap-tracker".to_string())
        .spawn(move || {
            lower_current_thread_priority();

            let mut last_prune_emit_ms = 0u64;
            let mut local_miss_streak = 0u32;
            let mut pending_miss_streak = 0u32;
            let mut consecutive_global_misses = 0u32;
            let mut static_skip_count = 0u32;
            let mut last_unmatched_sig: Option<[u8; 64]> = None;
            let mut capture_buf: Option<image::RgbaImage> = None;

            loop {
                let tick_res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> u64 {
                    let state = app.state::<AppState>();
                    if state.selftest_mode || state.transition_busy.load(Ordering::Relaxed) {
                        return 320;
                    }

                    let (live_track, window_minutes) = state
                        .config
                        .lock()
                        .map(|c| (c.live_track_player, c.trail_window_minutes))
                        .unwrap_or((true, 10));
                    if !live_track {
                        let chg = state.availability.lock().ok().and_then(|mut a| a.on_idle());
                        emit_availability_if_changed(&app, chg);
                        return 350;
                    }

                    let idx_opt = state.vision_index.lock().ok().and_then(|g| g.clone());
                    let Some(idx) = idx_opt else {
                        return 350;
                    };

                    let main_hwnd_raw = state.main_hwnd.load(Ordering::Relaxed);
                    let (main_visible, own_main_rect) =
                        query_main_window_visibility_and_rect(main_hwnd_raw);
                    let is_pill = state.mini_pill_mode.lock().map(|g| *g).unwrap_or(false);
                    let last_client = state.last_game_client_rect.lock().ok().and_then(|g| *g);

                    let gate = detect_unoccluded_game_minimap(own_main_rect, last_client);
                    let spec = match gate {
                        MinimapCaptureGate::Ready(spec) => {
                            if let Ok(mut g) = state.last_game_client_rect.lock() {
                                *g = Some(spec.client_rect);
                            }
                            spec
                        }
                        MinimapCaptureGate::OccludedBySelf(client_rect) => {
                            if let Ok(mut g) = state.last_game_client_rect.lock() {
                                *g = Some(client_rect);
                            }
                            if let Ok(mut tr) = state.tracker.lock() {
                                tr.mark_occluded_gap();
                            }
                            // If we are currently showing the pose-unavailable Toast while maximized
                            // over the game and the user closes the game, clear back to idle cleanly.
                            let is_unavail = state
                                .availability
                                .lock()
                                .map(|a| a.is_unavailable())
                                .unwrap_or(false);
                            if is_unavail && find_game_window_hwnd().is_none() {
                                if let Ok(mut g) = state.last_game_client_rect.lock() {
                                    *g = None;
                                }
                                let chg = state
                                    .availability
                                    .lock()
                                    .ok()
                                    .and_then(|mut a| a.on_idle());
                                emit_availability_if_changed(&app, chg);
                            }
                            local_miss_streak = 0;
                            pending_miss_streak = 0;
                            static_skip_count = 0;
                            last_unmatched_sig = None;
                            return 320;
                        }
                        MinimapCaptureGate::OccludedOther(updated_client) => {
                            if let Ok(mut g) = state.last_game_client_rect.lock() {
                                *g = updated_client;
                            }
                            if let Ok(mut tr) = state.tracker.lock() {
                                tr.mark_occluded_gap();
                            }
                            if find_game_window_hwnd().is_none() {
                                let chg =
                                    state.availability.lock().ok().and_then(|mut a| a.on_idle());
                                emit_availability_if_changed(&app, chg);
                            }
                            local_miss_streak = 0;
                            pending_miss_streak = 0;
                            static_skip_count = 0;
                            last_unmatched_sig = None;
                            return 380;
                        }
                    };

                    if capture_rect_rgba_reuse(spec.capture_rect, &mut capture_buf).is_err() {
                        return 280;
                    }
                    let Some(crop_rgba) = capture_buf.as_ref() else {
                        return 280;
                    };

                    let patch = match extract_hud_minimap_patch(
                        crop_rgba,
                        spec.nominal_cx_local,
                        spec.nominal_cy_local,
                        spec.nominal_r_inner,
                    ) {
                        Ok(p) => p,
                        Err(rej) if rej.indicates_in_room_hud() => {
                            // Live 3D HUD circular bezel & gold player chevron are present (e.g.
                            // unmapped dark-void shop/room or partially bright bezel edge):
                            // strictly classify as `in_room` — NEVER emit an unavailable Toast!
                            let chg = state
                                .availability
                                .lock()
                                .ok()
                                .and_then(|mut a| a.on_in_room());
                            emit_availability_if_changed(&app, chg);
                            return 220;
                        }
                        Err(_) => {
                            // Top-left circular HUD minimap is absent (menus, cutscenes, story
                            // scenes, dialogue, gacha, loading, or in-game M big map).
                            if let Ok(mut tr) = state.tracker.lock() {
                                tr.mark_occluded_gap();
                            }
                            let reached_thresh = state
                                .availability
                                .lock()
                                .ok()
                                .map(|mut a| a.record_no_hud_frame())
                                .unwrap_or(false);
                            if reached_thresh {
                                // Verify it is NOT the in-game M big map before raising unavailable
                                let is_mmap = capture_rect_rgba(spec.client_rect)
                                    .ok()
                                    .map(|full| idx.match_viewport_rgba(&full).matched)
                                    .unwrap_or(false);
                                let chg = state.availability.lock().ok().and_then(|mut a| {
                                    if is_mmap {
                                        a.on_matched()
                                    } else {
                                        a.confirm_unavailable()
                                    }
                                });
                                emit_availability_if_changed(&app, chg);
                            }
                            local_miss_streak = 0;
                            pending_miss_streak = 0;
                            static_skip_count = 0;
                            last_unmatched_sig = None;
                            return 260;
                        }
                    };

                    // Live HUD minimap with circular bezel + player chevron confirmed:
                    // immediately exit `unavailable` if we were previously in a menu/cutscene.
                    let hud_clear_chg = state
                        .availability
                        .lock()
                        .ok()
                        .and_then(|mut a| a.on_hud_present_transient());
                    emit_availability_if_changed(&app, hud_clear_chg);

                    let now_before = now_epoch_ms();
                    let (hint, pending_hint, has_recent_lock, north_up_confirmed) = state
                        .tracker
                        .lock()
                        .ok()
                        .map(|t| {
                            let recent =
                                t.has_recent_pose(now_before, 4500) && !t.has_occlusion_gap();
                            (
                                t.current_hint(),
                                t.pending_hint(),
                                recent,
                                t.is_north_up_confirmed(),
                            )
                        })
                        .unwrap_or((None, None, false, false));

                    let mut next_sleep_ms: u64;
                    let match_res_opt = if let Some(ref p_hint) = pending_hint {
                        // Fast 80ms local confirmation for pending teleport / layer-switch / cold-start frames 2..3 (< 0.5 ms)
                        let res = idx.match_hud_minimap(&patch, Some(p_hint), north_up_confirmed);
                        if res.matched {
                            local_miss_streak = 0;
                            pending_miss_streak = 0;
                            consecutive_global_misses = 0;
                            static_skip_count = 0;
                            last_unmatched_sig = None;
                            next_sleep_ms = 80;
                            Some(res)
                        } else {
                            pending_miss_streak = pending_miss_streak.saturating_add(1);
                            if pending_miss_streak >= 2 {
                                pending_miss_streak = 0;
                                if let Ok(mut tr) = state.tracker.lock() {
                                    tr.clear_pending_jumps();
                                }
                            }
                            if has_recent_lock && hint.is_some() && local_miss_streak < 2 {
                                let fallback = idx.match_hud_minimap(
                                    &patch,
                                    hint.as_ref(),
                                    north_up_confirmed,
                                );
                                if fallback.matched {
                                    local_miss_streak = 0;
                                    pending_miss_streak = 0;
                                    consecutive_global_misses = 0;
                                    static_skip_count = 0;
                                    last_unmatched_sig = None;
                                    next_sleep_ms = 125;
                                } else {
                                    local_miss_streak += 1;
                                    next_sleep_ms = 120;
                                }
                                Some(fallback)
                            } else {
                                local_miss_streak += 1;
                                next_sleep_ms = 120;
                                Some(res)
                            }
                        }
                    } else if has_recent_lock && hint.is_some() && local_miss_streak < 2 {
                        // Gear 1 (Locked 8 Hz): fast local dense ZNCC (< 0.35ms), never skip on smooth plazas
                        let res = idx.match_hud_minimap(&patch, hint.as_ref(), north_up_confirmed);
                        if res.matched {
                            local_miss_streak = 0;
                            pending_miss_streak = 0;
                            consecutive_global_misses = 0;
                            static_skip_count = 0;
                            last_unmatched_sig = None;
                            next_sleep_ms = 125;
                        } else {
                            local_miss_streak += 1;
                            next_sleep_ms = 120;
                        }
                        Some(res)
                    } else {
                        // Gear 2 (Unlocked / Cold Backoff): throttled global search with bounded static-room skip
                        // (capped to max 3 consecutive skips so fade-in transitions never latch permanently).
                        let static_unmapped = consecutive_global_misses >= 2
                            && static_skip_count < 3
                            && last_unmatched_sig
                                .as_ref()
                                .map(|prev_sig| patch.signature_l1_diff(prev_sig) < 1.8)
                                .unwrap_or(false);

                        if static_unmapped {
                            static_skip_count = static_skip_count.saturating_add(1);
                            let chg = state
                                .availability
                                .lock()
                                .ok()
                                .and_then(|mut a| a.on_in_room());
                            emit_availability_if_changed(&app, chg);
                            next_sleep_ms = 900;
                            None
                        } else {
                            static_skip_count = 0;
                            // Only try local before global when resuming after an occlusion gap (`local_miss_streak == 0`),
                            // avoiding a redundant failed local search right after Gear 1 already missed twice.
                            let local_try = if local_miss_streak == 0 {
                                if let Some(h) = hint.as_ref() {
                                    let r =
                                        idx.match_hud_minimap(&patch, Some(h), north_up_confirmed);
                                    if r.matched { Some(r) } else { None }
                                } else {
                                    None
                                }
                            } else {
                                None
                            };

                            let res = match local_try {
                                Some(r) => r,
                                None => idx.match_hud_minimap(&patch, None, false),
                            };

                            if res.matched {
                                local_miss_streak = 0;
                                pending_miss_streak = 0;
                                consecutive_global_misses = 0;
                                static_skip_count = 0;
                                last_unmatched_sig = None;
                                next_sleep_ms = 80;
                            } else {
                                consecutive_global_misses =
                                    consecutive_global_misses.saturating_add(1);
                                last_unmatched_sig = Some(patch.signature_64);
                                // Live HUD bezel + chevron present, but floorplan is unmapped -> Room!
                                let chg = state
                                    .availability
                                    .lock()
                                    .ok()
                                    .and_then(|mut a| a.on_in_room());
                                emit_availability_if_changed(&app, chg);
                                next_sleep_ms = if consecutive_global_misses >= 3 {
                                    1400
                                } else {
                                    750
                                };
                            }
                            Some(res)
                        }
                    };

                    if let Some(match_res) = match_res_opt {
                        if match_res.matched {
                            let chg = state
                                .availability
                                .lock()
                                .ok()
                                .and_then(|mut a| a.on_matched());
                            emit_availability_if_changed(&app, chg);
                        }
                        let now = now_epoch_ms();
                        let ui_awake = main_visible && !is_pill;
                        let payload_opt = if let Ok(mut tr) = state.tracker.lock() {
                            let changed = tr.ingest_observation(&match_res, now);
                            if tr.pending_hint().is_none() && next_sleep_ms == 80 {
                                next_sleep_ms = 125;
                            }
                            let periodic_full = now.saturating_sub(last_prune_emit_ms) >= 10_000;
                            if ui_awake
                                && ((changed && tr.should_emit_live_update()) || periodic_full)
                            {
                                if periodic_full {
                                    last_prune_emit_ms = now;
                                }
                                Some(tr.build_live_payload(
                                    true,
                                    window_minutes,
                                    now,
                                    periodic_full,
                                ))
                            } else {
                                None
                            }
                        } else {
                            None
                        };

                        if let Some(payload) = payload_opt {
                            let _ = app.emit("player-pose-updated", payload);
                        }
                    }

                    next_sleep_ms
                }));

                let sleep_ms = tick_res.unwrap_or(500);
                std::thread::sleep(std::time::Duration::from_millis(sleep_ms));
            }
        });
}

enum DeferredExpandVisionJob {
    GlobalHud {
        patch: vision_sync::HudMinimapPatch,
    },
    FullScreenMMap {
        screenshot: image::RgbaImage,
        allow_m_map_sync: bool,
        allow_player_center: bool,
    },
}

fn spawn_deferred_expand_vision_job(app: AppHandle, job: DeferredExpandVisionJob) {
    tauri::async_runtime::spawn_blocking(move || {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let state = app.state::<AppState>();
            let idx_opt = state.vision_index.lock().ok().and_then(|g| g.clone());
            let window_minutes = state
                .config
                .lock()
                .map(|c| c.trail_window_minutes)
                .unwrap_or(10);

            match job {
                DeferredExpandVisionJob::GlobalHud { patch } => {
                    let Some(idx) = idx_opt else {
                        return;
                    };
                    let mm_res = idx.match_hud_minimap(&patch, None, false);
                    if !mm_res.matched {
                        let chg = state.availability.lock().ok().and_then(|mut a| a.on_in_room());
                        emit_availability_if_changed(&app, chg);
                        return;
                    }
                    let chg = state.availability.lock().ok().and_then(|mut a| a.on_matched());
                    emit_availability_if_changed(&app, chg);
                    let now = now_epoch_ms();
                    let pose_opt = if let Ok(mut tr) = state.tracker.lock() {
                        tr.ingest_expand_snapshot_observation(&mm_res, now);
                        let _ = tr.should_emit_live_update();
                        let payload = tr.build_payload(true, window_minutes, now);
                        tr.mark_full_snapshot_sent();
                        Some(payload)
                    } else {
                        None
                    };
                    if let Some(p) = pose_opt {
                        let _ = app.emit("center-on-player", p);
                    }
                }
                DeferredExpandVisionJob::FullScreenMMap {
                    screenshot,
                    allow_m_map_sync,
                    allow_player_center,
                } => {
                    if let Some(idx) = idx_opt.as_ref() {
                        let vp_res = idx.match_viewport_rgba(&screenshot);
                        if vp_res.matched {
                            let chg = state.availability.lock().ok().and_then(|mut a| a.on_matched());
                            emit_availability_if_changed(&app, chg);
                            apply_viewport_player_calibration(&app, &vp_res);
                            if allow_m_map_sync {
                                let _ = app.emit("viewport-synced", vp_res);
                            }
                            return;
                        }
                    }
                    if allow_player_center {
                        let chg = state
                            .availability
                            .lock()
                            .ok()
                            .and_then(|mut a| a.confirm_unavailable());
                        emit_availability_if_changed(&app, chg);
                    }
                }
            }
        }));
    });
}

async fn perform_clean_viewport_sync(
    app: AppHandle,
    hide_window_briefly: bool,
    expand_if_pill: bool,
) -> Result<ViewportMatchResult, String> {
    let state = app.state::<AppState>();
    record_current_external_foreground(&state);
    let _guard = acquire_transition_wait(&state).await?;

    let idx = match state.vision_index.lock().ok().and_then(|g| g.clone()) {
        Some(idx) => idx,
        None => {
            let res = unready_vision_result();
            let _ = app.emit("viewport-synced", res.clone());
            return Ok(res);
        }
    };

    let mut did_hide_main = false;
    let mut did_hide_pill = false;
    let mut was_pill = false;

    if hide_window_briefly {
        let app_c = app.clone();
        let (hm, hp, wp) = on_main_thread(&app, move || {
            let st = app_c.state::<AppState>();
            let is_pill = st.mini_pill_mode.lock().map(|g| *g).unwrap_or(false);
            let mut hid_main = false;
            let mut hid_pill = false;

            if let Some(main_win) = app_c.get_webview_window("main") {
                if main_win.is_visible().unwrap_or(false) {
                    hide_main_window_instant(&main_win);
                    hid_main = true;
                }
            }
            if let Some(pill_win) = app_c.get_webview_window("pill") {
                if pill_win.is_visible().unwrap_or(false) {
                    if expand_if_pill {
                        save_current_pill_position(&pill_win, &st);
                    }
                    hide_pill_window_cleanly(&pill_win);
                    hid_pill = true;
                }
            }
            (hid_main, hid_pill, is_pill)
        })
        .await?;
        did_hide_main = hm;
        did_hide_pill = hp;
        was_pill = wp;
    }

    let need_flush = did_hide_main || did_hide_pill;
    let last_client = state.last_game_client_rect.lock().ok().and_then(|g| *g);
    let shot_res = tokio::task::spawn_blocking(move || {
        if need_flush {
            flush_dwm_for_clean_capture();
        }
        let target_rect = detect_game_client_or_desktop_rect(last_client)?;
        capture_rect_rgba(target_rect)
    })
    .await
    .map_err(|e| format!("桌面快照任务异常: {}", e))?;

    if hide_window_briefly {
        let app_c = app.clone();
        let should_expand = was_pill && expand_if_pill;
        let _ = on_main_thread(&app, move || {
            let st = app_c.state::<AppState>();
            let always_on_top = st.config.lock().map(|c| c.always_on_top).unwrap_or(true);
            if should_expand {
                if let Some(main_win) = app_c.get_webview_window("main") {
                    show_main_window_cleanly(&app_c, &main_win, &st);
                }
            } else if was_pill && did_hide_pill {
                if let Some(pill_win) = app_c.get_webview_window("pill") {
                    let ct = st.pill_click_through.load(Ordering::Relaxed);
                    show_pill_window_no_activate(&pill_win, ct, always_on_top);
                }
            } else if did_hide_main {
                if let Some(main_win) = app_c.get_webview_window("main") {
                    show_main_window_cleanly(&app_c, &main_win, &st);
                }
            }
        })
        .await;

        if should_expand {
            let _ = app.emit("pill-mode-changed", false);
        }
    }

    let shot = shot_res?;
    let result = tokio::task::spawn_blocking(move || idx.match_viewport_rgba(&shot))
        .await
        .map_err(|e| format!("视野匹配线程异常: {}", e))?;

    if result.matched {
        let chg = state
            .availability
            .lock()
            .ok()
            .and_then(|mut a| a.on_matched());
        emit_availability_if_changed(&app, chg);
    }
    apply_viewport_player_calibration(&app, &result);
    let _ = app.emit("viewport-synced", result.clone());
    Ok(result)
}

fn show_main_window_at_zero_alpha(
    app: &AppHandle,
    main_win: &tauri::WebviewWindow,
    state: &AppState,
) -> (bool, f32) {
    let (was_max, opacity) = state
        .config
        .lock()
        .ok()
        .map(|cfg| (cfg.was_maximized, cfg.window_opacity))
        .unwrap_or((true, 0.96));

    if let Ok(mut g) = state.mini_pill_mode.lock() {
        *g = false;
    }
    if let Some(pill_win) = app.get_webview_window("pill") {
        if pill_win.is_visible().unwrap_or(false) {
            hide_pill_window_cleanly(&pill_win);
        }
    }
    state.minimized_by_anim.store(false, Ordering::SeqCst);
    strip_main_transparent_exstyle(main_win);
    // Momentarily cloak during ShowWindow + activation so DWM never flashes a 1-frame
    // non-client shadow or stale WebView2 backbuffer, then immediately uncloak while
    // LWA_ALPHA == 0 so Chromium's WindowOcclusionTracker runs rAF at full framerate.
    set_window_cloaked(main_win, true);
    apply_raw_window_alpha(main_win, 0, false);
    if main_win.is_minimized().unwrap_or(false) {
        let _ = main_win.unminimize();
        if was_max {
            let _ = main_win.maximize();
        }
    }
    let _ = main_win.show();
    activate_window_cleanly(main_win);
    apply_raw_window_alpha(main_win, 0, false);
    set_window_cloaked(main_win, false);
    let is_max_now = main_win.is_maximized().unwrap_or(was_max);
    (is_max_now, opacity)
}

/// Shared collapse-to-pill implementation (caller must already hold `TransitionGuard`).
async fn collapse_main_to_pill_inner(app: AppHandle) -> Result<bool, String> {
    let state = app.state::<AppState>();
    // Start click-through on collapse so the pill never intercepts mouse input when returning
    // to 3D gameplay; the 60ms guard immediately unlocks it if a visible cursor remains.
    let init_click_through = true;
    state
        .pill_click_through
        .store(init_click_through, Ordering::SeqCst);

    let app_q = app.clone();
    let (was_vis, was_max, base_opacity, always_on_top) = on_main_thread(&app, move || {
        let st = app_q.state::<AppState>();
        let (op, aot) = st
            .config
            .lock()
            .map(|c| (c.window_opacity, c.always_on_top))
            .unwrap_or((0.96, true));
        if let Some(main_win) = app_q.get_webview_window("main") {
            let vis = main_win.is_visible().unwrap_or(false);
            let max = main_win.is_maximized().unwrap_or(false);
            if vis {
                save_current_expanded_rect(&main_win, &st);
            }
            return (vis, max, op, aot);
        }
        (false, false, op, aot)
    })
    .await?;

    if was_vis {
        emit_window_anim(&app, "to-pill", was_max, 80);
        animate_main_window_alpha(&app, base_opacity, 0.0, 80, BEZIER_EXIT, false).await;
    }

    let app_c = app.clone();
    on_main_thread(&app, move || -> Result<(), String> {
        let st = app_c.state::<AppState>();
        let main_win = app_c
            .get_webview_window("main")
            .ok_or_else(|| "主窗口不存在".to_string())?;
        let pill_win = app_c
            .get_webview_window("pill")
            .ok_or_else(|| "浮球窗口不存在".to_string())?;

        let restore_target = resolve_restore_focus_target(&st);
        if let Ok(mut g) = st.mini_pill_mode.lock() {
            *g = true;
        }
        st.minimized_by_anim.store(false, Ordering::SeqCst);

        // Hand foreground focus back to the game/external window and hide `main` BEFORE
        // revealing `pill` via SW_SHOWNOACTIVATE so the pill can never steal focus.
        hide_main_and_restore_focus(&main_win, restore_target);

        position_pill_window(&pill_win, &st);
        disable_dwm_transitions(&pill_win);
        show_pill_window_no_activate(&pill_win, init_click_through, always_on_top);

        if let Some(target) = restore_target {
            if is_own_or_empty_foreground() {
                let _ = restore_focus_to_hwnd(target);
            }
        }
        Ok(())
    })
    .await??;

    let _ = app.emit("pill-interactive-changed", false);
    let _ = app.emit("pill-appear", true);
    let _ = app.emit("pill-mode-changed", true);
    emit_window_anim(&app, "idle", was_max, 0);
    Ok(true)
}

/// Shared flicker-free expand implementation used by both floating pill click and `Alt+M` hotkey
/// (caller must already hold `TransitionGuard`):
/// 1. Captures the top-left HUD minimap ROI (< 1ms) when the game is running to update position
///    or classify `in_room` vs `unavailable` (cutscene/menu, excluding in-game `M` big map).
/// 2. Reveals `main` completely invisibly (`LWA_ALPHA = 0` with momentary `DWMWA_CLOAK`), sends a
///    single atomic `expand-prepare` event, and awaits the frontend's `confirm_expand_frame_ready`
///    ACK after synchronous canvas repaint + 2× `requestAnimationFrame` (bounded at 140ms).
/// 3. Runs a crisp 90ms direct-HWND hardware alpha fade with zero white flash, zero empty-canvas
///    pop-in, and zero post-fade camera jump.
async fn expand_main_window_smoothly(
    app: AppHandle,
    was_pill: bool,
    sync_on_expand: bool,
) -> Result<bool, String> {
    let state = app.state::<AppState>();
    record_current_external_foreground(&state);
    let (auto_sync, live_track, window_minutes) = state
        .config
        .lock()
        .map(|g| (g.auto_sync_viewport, g.live_track_player, g.trail_window_minutes))
        .unwrap_or((true, true, 10));

    let app_p = app.clone();
    let pill_rect_opt: Option<ScreenRect> = on_main_thread(&app, move || {
        let st = app_p.state::<AppState>();
        if let Some(pill_win) = app_p.get_webview_window("pill") {
            if pill_win.is_visible().unwrap_or(false) {
                save_current_pill_position(&pill_win, &st);
                if let (Ok(pos), Ok(sz)) = (pill_win.outer_position(), pill_win.outer_size()) {
                    return Some(ScreenRect {
                        x: pos.x,
                        y: pos.y,
                        w: sz.width.max(1),
                        h: sz.height.max(1),
                    });
                }
            }
        }
        None
    })
    .await?;

    let mut pill_hidden_already = false;
    let mut deferred_job: Option<DeferredExpandVisionJob> = None;
    let mut ready_viewport_sync: Option<ViewportMatchResult> = None;
    let mut allow_center_on_player = sync_on_expand && live_track;

    if sync_on_expand && (auto_sync || live_track) {
        let last_client = state.last_game_client_rect.lock().ok().and_then(|g| *g);
        // Verify Z-order occlusion before capturing so another app covering the game (e.g.
        // Chrome/WeChat/Discord) is NEVER captured and misclassified as a cutscene/menu Toast!
        let (game_running, unoccluded_spec) = tokio::task::spawn_blocking(move || {
            match detect_unoccluded_game_minimap(None, last_client) {
                MinimapCaptureGate::Ready(spec) => (true, Some(spec)),
                MinimapCaptureGate::OccludedBySelf(rc) => {
                    (true, Some(compute_minimap_roi_spec(rc)))
                }
                MinimapCaptureGate::OccludedOther(_) => (find_game_window_hwnd().is_some(), None),
            }
        })
        .await
        .unwrap_or((false, None));

        if !game_running {
            let chg = state.availability.lock().ok().and_then(|mut a| a.on_idle());
            emit_availability_if_changed(&app, chg);
        } else if let Some(spec) = unoccluded_spec {
            let client = spec.client_rect;
            let pill_overlaps_minimap = pill_rect_opt
                .map(|pr| pr.intersects(&spec.capture_rect))
                .unwrap_or(false);

            if pill_overlaps_minimap {
                let app_hp = app.clone();
                let _ = on_main_thread(&app, move || {
                    if let Some(pill_win) = app_hp.get_webview_window("pill") {
                        hide_pill_window_cleanly(&pill_win);
                    }
                })
                .await;
                pill_hidden_already = true;
            }

            let hud_eval = tokio::task::spawn_blocking(move || {
                if pill_overlaps_minimap {
                    flush_dwm_brief();
                }
                let crop = match capture_rect_rgba(spec.capture_rect) {
                    Ok(c) => c,
                    Err(_) => return None,
                };
                Some(extract_hud_minimap_patch(
                    &crop,
                    spec.nominal_cx_local,
                    spec.nominal_cy_local,
                    spec.nominal_r_inner,
                ))
            })
            .await
            .ok()
            .flatten();

            match hud_eval {
                Some(Ok(patch)) => {
                    // Live 3D HUD circular bezel + player chevron confirmed!
                    // Never show unavailable Toast on live HUD.
                    if live_track {
                        let idx_opt = state.vision_index.lock().ok().and_then(|g| g.clone());
                        if let Some(idx) = idx_opt {
                            let (active_hint, fallback_hint, north_up) = state
                                .tracker
                                .lock()
                                .ok()
                                .map(|t| {
                                    let ph = t.pending_hint();
                                    let ch = t.current_hint();
                                    let primary = ph.clone().or_else(|| ch.clone());
                                    let secondary = if ph.is_some() { ch } else { None };
                                    (primary, secondary, t.is_north_up_confirmed())
                                })
                                .unwrap_or((None, None, false));

                            let mut matched_now = false;
                            if active_hint.is_some() {
                                let patch_c = patch.clone();
                                let idx_c = idx.clone();
                                let local_res = tokio::task::spawn_blocking(move || {
                                    let mut res = idx_c.match_hud_minimap(
                                        &patch_c,
                                        active_hint.as_ref(),
                                        north_up,
                                    );
                                    if !res.matched {
                                        if let Some(ref fb) = fallback_hint {
                                            res = idx_c.match_hud_minimap(
                                                &patch_c,
                                                Some(fb),
                                                north_up,
                                            );
                                        }
                                    }
                                    res
                                })
                                .await
                                .ok();

                                if let Some(res) = local_res {
                                    if res.matched {
                                        matched_now = true;
                                        let now = now_epoch_ms();
                                        if let Ok(mut tr) = state.tracker.lock() {
                                            tr.ingest_expand_snapshot_observation(&res, now);
                                        }
                                        let _ = state.availability.lock().map(|mut a| a.on_matched());
                                    }
                                }
                            }

                            if !matched_now {
                                // Bounded 85ms pre-reveal global search prevents post-fade camera jumps
                                // on teleports/sewer entries while keeping Alt+M instant.
                                let patch_g = patch.clone();
                                let idx_g = idx.clone();
                                let global_handle = tokio::task::spawn_blocking(move || {
                                    idx_g.match_hud_minimap(&patch_g, None, false)
                                });
                                match tokio::time::timeout(
                                    std::time::Duration::from_millis(85),
                                    global_handle,
                                )
                                .await
                                {
                                    Ok(Ok(res)) if res.matched => {
                                        let now = now_epoch_ms();
                                        if let Ok(mut tr) = state.tracker.lock() {
                                            tr.ingest_expand_snapshot_observation(&res, now);
                                        }
                                        let _ = state.availability.lock().map(|mut a| a.on_matched());
                                    }
                                    Ok(Ok(_)) => {
                                        // Live HUD circular bezel + chevron present, unmapped room!
                                        let _ = state.availability.lock().map(|mut a| a.on_in_room());
                                        allow_center_on_player = false;
                                    }
                                    _ => {
                                        let _ = state
                                            .availability
                                            .lock()
                                            .map(|mut a| a.on_hud_present_transient());
                                        deferred_job =
                                            Some(DeferredExpandVisionJob::GlobalHud { patch });
                                    }
                                }
                            }
                        } else {
                            let _ = state
                                .availability
                                .lock()
                                .map(|mut a| a.on_hud_present_transient());
                        }
                    }
                }
                Some(Err(rej)) if rej.indicates_in_room_hud() => {
                    // Player is inside an unmapped room/shop (circular bezel + gold chevron visible):
                    // strictly classify as `in_room` — NEVER show Toast and do not snap to stale overworld pose.
                    let _ = state.availability.lock().map(|mut a| a.on_in_room());
                    allow_center_on_player = false;
                }
                Some(Err(_)) => {
                    // Top-left circular minimap is absent (menu, cutscene, story scene, or in-game M big map).
                    // Check full client screenshot to distinguish M-map from cutscene/menu.
                    if pill_rect_opt.is_some() && !pill_hidden_already {
                        let app_hp = app.clone();
                        let _ = on_main_thread(&app, move || {
                            if let Some(pill_win) = app_hp.get_webview_window("pill") {
                                hide_pill_window_cleanly(&pill_win);
                            }
                        })
                        .await;
                        pill_hidden_already = true;
                    }
                    let need_brief_flush = pill_hidden_already;
                    let shot_opt = tokio::task::spawn_blocking(move || {
                        if need_brief_flush {
                            flush_dwm_brief();
                        }
                        capture_rect_rgba(client).ok()
                    })
                    .await
                    .ok()
                    .flatten();

                    if let Some(screenshot) = shot_opt {
                        if let Some(idx) = state.vision_index.lock().ok().and_then(|g| g.clone()) {
                            let shot_for_vp = screenshot.clone();
                            let vp_task = tokio::task::spawn_blocking(move || {
                                idx.match_viewport_rgba(&shot_for_vp)
                            });
                            match tokio::time::timeout(
                                std::time::Duration::from_millis(120),
                                vp_task,
                            )
                            .await
                            {
                                Ok(Ok(vp_res)) if vp_res.matched => {
                                    let _ = state.availability.lock().map(|mut a| a.on_matched());
                                    apply_viewport_player_calibration(&app, &vp_res);
                                    if auto_sync {
                                        ready_viewport_sync = Some(vp_res);
                                        allow_center_on_player = false;
                                    }
                                }
                                Ok(Ok(_)) => {
                                    if live_track {
                                        let _ = state
                                            .availability
                                            .lock()
                                            .map(|mut a| a.confirm_unavailable());
                                        allow_center_on_player = false;
                                    }
                                }
                                _ => {
                                    // Heavy 4K frame took > 120ms; resolve in background without false flash
                                    allow_center_on_player = false;
                                    deferred_job = Some(DeferredExpandVisionJob::FullScreenMMap {
                                        screenshot,
                                        allow_m_map_sync: auto_sync,
                                        allow_player_center: live_track,
                                    });
                                }
                            }
                        } else if live_track {
                            let _ = state
                                .availability
                                .lock()
                                .map(|mut a| a.confirm_unavailable());
                            allow_center_on_player = false;
                        }
                    } else if live_track {
                        let _ = state
                            .availability
                            .lock()
                            .map(|mut a| a.confirm_unavailable());
                        allow_center_on_player = false;
                    }
                }
                None => {}
            }
        }
    }

    let app_c2 = app.clone();
    let (is_max_now, target_opacity) =
        on_main_thread(&app, move || -> Result<(bool, f32), String> {
            let st = app_c2.state::<AppState>();
            let main_win = app_c2
                .get_webview_window("main")
                .ok_or_else(|| "主窗口不存在".to_string())?;
            Ok(show_main_window_at_zero_alpha(&app_c2, &main_win, &st))
        })
        .await??;

    let expand_pose = if let Ok(mut tr) = state.tracker.lock() {
        let now = now_epoch_ms();
        let payload = tr.build_payload(live_track, window_minutes, now);
        tr.mark_full_snapshot_sent();
        let _ = tr.should_emit_live_update();
        payload
    } else {
        PlayerPosePayload {
            matched: false,
            tracking_active: live_track,
            target_kind: "none".to_string(),
            scene_id: None,
            floor_id: None,
            lat_lng: None,
            heading_deg: 0.0,
            confidence: 0.0,
            teleported: false,
            updated_at_ms: now_epoch_ms(),
            segments: Vec::new(),
            trail_incremental: false,
        }
    };
    let availability_payload = state
        .availability
        .lock()
        .map(|a| a.payload())
        .unwrap_or_default();
    let should_center = allow_center_on_player
        && expand_pose.matched
        && availability_payload.status != "unavailable"
        && availability_payload.status != "in_room";

    let seq = state.expand_seq.fetch_add(1, Ordering::SeqCst) + 1;
    let (ack_tx, ack_rx) = tokio::sync::oneshot::channel::<()>();
    if let Ok(mut slot) = state.pending_expand_ack.lock() {
        *slot = Some((seq, ack_tx));
    }

    // Atomic pre-reveal handshake: frontend unpauses, centers/switches floor, renders markers &
    // track synchronously, waits 2x rAF for GPU composition, then invokes `confirm_expand_frame_ready`.
    let _ = app.emit(
        "expand-prepare",
        ExpandPreparePayload {
            seq,
            was_pill,
            is_maximized: is_max_now,
            center_on_player: should_center,
            player_pose: expand_pose,
            tracking_availability: availability_payload,
        },
    );
    if let Some(vp_res) = ready_viewport_sync {
        let _ = app.emit("viewport-synced", vp_res);
    }

    let _ = tokio::time::timeout(std::time::Duration::from_millis(140), ack_rx).await;
    if let Ok(mut slot) = state.pending_expand_ack.lock() {
        if slot.as_ref().map(|(s, _)| *s == seq).unwrap_or(false) {
            *slot = None;
        }
    }

    animate_main_window_alpha(&app, 0.0, target_opacity, 90, BEZIER_STANDARD, false).await;
    emit_window_anim(&app, "idle", is_max_now, 0);

    if let Some(job) = deferred_job {
        spawn_deferred_expand_vision_job(app.clone(), job);
    }

    Ok(false)
}

async fn switch_mini_pill_mode(
    app: AppHandle,
    collapsed: bool,
    sync_on_expand: bool,
) -> Result<bool, String> {
    let state = app.state::<AppState>();
    if !collapsed {
        record_current_external_foreground(&state);
    }
    let _guard = acquire_transition_wait(&state).await?;

    if collapsed {
        state.pill_preferred.store(true, Ordering::SeqCst);
        collapse_main_to_pill_inner(app.clone()).await
    } else {
        expand_main_window_smoothly(app.clone(), true, sync_on_expand).await
    }
}

fn handle_hotkey_toggle_and_sync(app: &AppHandle) {
    record_current_external_foreground(&app.state::<AppState>());
    let app_clone = app.clone();
    tauri::async_runtime::spawn(async move {
        let state = app_clone.state::<AppState>();
        let Some(_guard) = try_acquire_transition(&state) else {
            return;
        };

        let app_q = app_clone.clone();
        let Ok((main_visible, main_minimized, is_pill, is_max, base_opacity)) =
            on_main_thread(&app_clone, move || {
                let st = app_q.state::<AppState>();
                let is_pill = st.mini_pill_mode.lock().map(|g| *g).unwrap_or(false);
                let op = st.config.lock().map(|g| g.window_opacity).unwrap_or(0.96);
                let (vis, min, max) = app_q
                    .get_webview_window("main")
                    .map(|w| {
                        (
                            w.is_visible().unwrap_or(false),
                            w.is_minimized().unwrap_or(false),
                            w.is_maximized().unwrap_or(false),
                        )
                    })
                    .unwrap_or((false, false, false));
                (vis, min, is_pill, max, op)
            })
            .await
        else {
            return;
        };

        if !main_visible || main_minimized || is_pill {
            let _ = expand_main_window_smoothly(app_clone.clone(), is_pill, true).await;
        } else if state.pill_preferred.load(Ordering::Relaxed) {
            // Preserve the floating pill when closing via Alt+M so users never lose the pill
            let _ = collapse_main_to_pill_inner(app_clone.clone()).await;
        } else {
            emit_window_anim(&app_clone, "hiding", is_max, 80);
            animate_main_window_alpha(&app_clone, base_opacity, 0.0, 80, BEZIER_EXIT, false).await;
            let app_h = app_clone.clone();
            let _ = on_main_thread(&app_clone, move || {
                let st = app_h.state::<AppState>();
                if let Some(main_win) = app_h.get_webview_window("main") {
                    let restore_target = resolve_restore_focus_target(&st);
                    save_current_expanded_rect(&main_win, &st);
                    hide_main_and_restore_focus(&main_win, restore_target);
                }
            })
            .await;
            emit_window_anim(&app_clone, "idle", is_max, 0);
        }
    });
}

fn handle_hotkey_sync_now(app: &AppHandle) {
    record_current_external_foreground(&app.state::<AppState>());
    let app_clone = app.clone();
    tauri::async_runtime::spawn(async move {
        let _ = perform_clean_viewport_sync(app_clone, true, true).await;
    });
}

#[tauri::command]
fn get_initial_state(state: State<'_, AppState>) -> AppBootstrapPayload {
    let _ = std::fs::write(state.data_dir.join("ui_ipc_ready.stamp"), b"ready");
    let config = state.config.lock().map(|g| g.clone()).unwrap_or_default();
    let progress = state
        .progress
        .lock()
        .map(|g| g.to_summary())
        .unwrap_or_else(|_| ProgressStore::default().to_summary());
    let pack = state.pack.lock().ok().and_then(|g| g.clone());
    let vision_ready = state
        .vision_index
        .lock()
        .map(|g| g.is_some())
        .unwrap_or(false);
    let mini_pill_mode = state.mini_pill_mode.lock().map(|g| *g).unwrap_or(false);
    let hotkey_warning = state
        .hotkey_status
        .lock()
        .ok()
        .and_then(|g| g.warning.clone());
    let player_pose = state
        .tracker
        .lock()
        .map(|t| t.build_payload(config.live_track_player, config.trail_window_minutes, now_epoch_ms()))
        .unwrap_or_else(|_| PlayerPosePayload {
            matched: false,
            tracking_active: config.live_track_player,
            target_kind: "none".to_string(),
            scene_id: None,
            floor_id: None,
            lat_lng: None,
            heading_deg: 0.0,
            confidence: 0.0,
            teleported: false,
            updated_at_ms: now_epoch_ms(),
            segments: Vec::new(),
            trail_incremental: false,
        });

    let tracking_availability = state
        .availability
        .lock()
        .map(|a| a.payload())
        .unwrap_or_default();
    let update_status = state
        .update_status
        .lock()
        .map(|u| u.clone())
        .unwrap_or_else(|_| UpdateStatusPayload::idle());

    AppBootstrapPayload {
        config,
        progress,
        pack,
        vision_ready,
        mini_pill_mode,
        hotkey_warning,
        selftest_mode: state.selftest_mode,
        player_pose,
        tracking_availability,
        update_status,
    }
}

fn set_and_emit_update_status(app: &AppHandle, next: UpdateStatusPayload) {
    let state = app.state::<AppState>();
    if let Ok(mut guard) = state.update_status.lock() {
        *guard = next.clone();
    }
    let _ = app.emit("app-update-status", next);
}

async fn run_update_check_and_download(app: AppHandle, silent: bool) -> UpdateStatusPayload {
    let state = app.state::<AppState>();
    if state
        .update_busy
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return state
            .update_status
            .lock()
            .map(|u| u.clone())
            .unwrap_or_else(|_| UpdateStatusPayload::idle());
    }
    struct UpdateBusyGuard<'a>(&'a AtomicBool);
    impl Drop for UpdateBusyGuard<'_> {
        fn drop(&mut self) {
            self.0.store(false, Ordering::SeqCst);
        }
    }
    let _busy_guard = UpdateBusyGuard(&state.update_busy);

    let mut st = UpdateStatusPayload::idle();
    st.state = "checking".to_string();
    set_and_emit_update_status(&app, st.clone());

    let manifest = match fetch_latest_manifest().await {
        Ok(m) => m,
        Err(err) => {
            st.checked_at_ms = Some(now_epoch_ms());
            if silent {
                st.state = "idle".to_string();
                st.error = None;
            } else {
                st.state = "error".to_string();
                st.error = Some(err);
            }
            set_and_emit_update_status(&app, st.clone());
            return st;
        }
    };

    st.checked_at_ms = Some(now_epoch_ms());
    st.latest_version = Some(manifest.version.clone());
    st.notes = if manifest.notes.trim().is_empty() {
        None
    } else {
        Some(manifest.notes.clone())
    };
    st.pub_date = if manifest.pub_date.trim().is_empty() {
        None
    } else {
        Some(manifest.pub_date.clone())
    };

    if !is_newer_version(&manifest.version, CURRENT_APP_VERSION) {
        st.state = "upToDate".to_string();
        st.error = None;
        set_and_emit_update_status(&app, st.clone());
        return st;
    }

    // Newer version found -> automatically download in background via domestic mirrors
    st.state = "downloading".to_string();
    st.total_bytes = manifest.size;
    st.progress_pct = 0;
    st.error = None;
    set_and_emit_update_status(&app, st.clone());

    let data_dir = state.data_dir.clone();
    let app_prog = app.clone();
    let base_st = st.clone();
    match download_and_verify_update(&data_dir, &manifest, move |dl, total, pct| {
        let mut p = base_st.clone();
        p.state = "downloading".to_string();
        p.downloaded_bytes = dl;
        p.total_bytes = total;
        p.progress_pct = pct;
        set_and_emit_update_status(&app_prog, p);
    })
    .await
    {
        Ok(staged) => {
            let final_size = std::fs::metadata(&staged)
                .map(|m| m.len())
                .unwrap_or(manifest.size);
            st.state = "ready".to_string();
            st.progress_pct = 100;
            st.downloaded_bytes = final_size;
            st.total_bytes = final_size;
            st.staged_path = Some(staged.to_string_lossy().to_string());
            st.error = None;
            set_and_emit_update_status(&app, st.clone());
            st
        }
        Err(err) => {
            st.state = "error".to_string();
            st.error = Some(err);
            set_and_emit_update_status(&app, st.clone());
            st
        }
    }
}

#[tauri::command]
fn get_update_status(state: State<'_, AppState>) -> UpdateStatusPayload {
    state
        .update_status
        .lock()
        .map(|u| u.clone())
        .unwrap_or_else(|_| UpdateStatusPayload::idle())
}

#[tauri::command]
async fn check_app_update(app: AppHandle) -> UpdateStatusPayload {
    run_update_check_and_download(app, false).await
}

#[tauri::command]
fn install_staged_update(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    let staged_str = state
        .update_status
        .lock()
        .ok()
        .and_then(|u| {
            if u.state == "ready" {
                u.staged_path.clone()
            } else {
                None
            }
        })
        .ok_or_else(|| "当前没有已就绪的更新包".to_string())?;
    let staged = PathBuf::from(staged_str);
    launch_staged_update_installer(&state.data_dir, &staged)?;
    app.exit(0);
    Ok(())
}

#[tauri::command]
fn confirm_expand_frame_ready(state: State<'_, AppState>, seq: u64) {
    if let Ok(mut slot) = state.pending_expand_ack.lock() {
        if slot.as_ref().map(|(s, _)| *s == seq).unwrap_or(false) {
            if let Some((_, tx)) = slot.take() {
                let _ = tx.send(());
            }
        }
    }
}

#[tauri::command]
fn get_vision_status(state: State<'_, AppState>) -> bool {
    state
        .vision_index
        .lock()
        .map(|g| g.is_some())
        .unwrap_or(false)
}

#[tauri::command]
fn get_player_tracking_state(state: State<'_, AppState>) -> PlayerPosePayload {
    let (active, win_min) = state
        .config
        .lock()
        .map(|c| (c.live_track_player, c.trail_window_minutes))
        .unwrap_or((true, 10));
    state
        .tracker
        .lock()
        .map(|t| t.build_payload(active, win_min, now_epoch_ms()))
        .unwrap_or_else(|_| PlayerPosePayload {
            matched: false,
            tracking_active: active,
            target_kind: "none".to_string(),
            scene_id: None,
            floor_id: None,
            lat_lng: None,
            heading_deg: 0.0,
            confidence: 0.0,
            teleported: false,
            updated_at_ms: now_epoch_ms(),
            segments: Vec::new(),
            trail_incremental: false,
        })
}

#[tauri::command]
fn clear_player_trail(state: State<'_, AppState>) -> Result<PlayerPosePayload, String> {
    let (active, win_min) = state
        .config
        .lock()
        .map(|c| (c.live_track_player, c.trail_window_minutes))
        .unwrap_or((true, 10));
    let mut tracker = state
        .tracker
        .lock()
        .map_err(|_| "轨迹状态锁获取失败".to_string())?;
    tracker.clear_trail();
    Ok(tracker.build_payload(active, win_min, now_epoch_ms()))
}

#[tauri::command]
async fn get_main_window_alpha(app: AppHandle) -> Result<u8, String> {
    let app_c = app.clone();
    on_main_thread(&app, move || {
        app_c
            .get_webview_window("main")
            .map(|w| read_window_alpha(&w))
            .unwrap_or(255)
    })
    .await
}

#[tauri::command]
async fn get_pill_window_metrics(app: AppHandle) -> Result<PillWindowMetrics, String> {
    let app_c = app.clone();
    on_main_thread(&app, move || -> Result<PillWindowMetrics, String> {
        let st = app_c.state::<AppState>();
        let pill = app_c
            .get_webview_window("pill")
            .ok_or_else(|| "浮球窗口不存在".to_string())?;
        let scale = pill.scale_factor().unwrap_or(1.0);
        let sz = pill
            .outer_size()
            .map_err(|e| format!("读取浮球尺寸失败: {}", e))?;
        let is_visible = pill.is_visible().unwrap_or(false);
        let (has_layered, has_transparent_flag, has_noactivate) = read_pill_win32_flags(&pill);
        Ok(PillWindowMetrics {
            logical_width: sz.width as f64 / scale,
            logical_height: sz.height as f64 / scale,
            is_visible,
            has_layered,
            has_transparent_flag,
            has_noactivate,
            click_through_state: st.pill_click_through.load(Ordering::Relaxed),
            own_process_foreground: is_own_process_foreground(),
        })
    })
    .await?
}

#[tauri::command]
async fn download_online_pack(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<PackData, String> {
    let cache_dir = state.cache_dir.clone();
    let app_for_emit = app.clone();
    let pack = download_core_pack(&cache_dir, move |prog| {
        let _ = app_for_emit.emit("pack-download-progress", prog);
    })
    .await?;

    if let Ok(mut guard) = state.pack.lock() {
        *guard = Some(pack.clone());
    }
    if let Ok(mut idx_guard) = state.vision_index.lock() {
        *idx_guard = None;
    }
    if let Ok(mut cfg) = state.config.lock() {
        cfg.active_pack_dir = Some(cache_dir.to_string_lossy().to_string());
        cfg.online_cache_mode = true;
        let _ = save_config(&state.data_dir, &cfg);
        refresh_pack_route(&state, &cfg);
    }

    build_vision_index_in_background(app, pack.clone());
    Ok(pack)
}

#[tauri::command]
async fn select_local_pack_dir(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
) -> Result<PackData, String> {
    let dir = PathBuf::from(&path);
    let pack = tokio::task::spawn_blocking(move || parse_pack_from_dir(&dir))
        .await
        .map_err(|e| format!("解析任务异常: {}", e))??;

    if let Ok(mut guard) = state.pack.lock() {
        *guard = Some(pack.clone());
    }
    if let Ok(mut idx_guard) = state.vision_index.lock() {
        *idx_guard = None;
    }
    if let Ok(mut cfg) = state.config.lock() {
        cfg.active_pack_dir = Some(path);
        cfg.online_cache_mode = false;
        let _ = save_config(&state.data_dir, &cfg);
        refresh_pack_route(&state, &cfg);
    }

    build_vision_index_in_background(app, pack.clone());
    Ok(pack)
}

#[tauri::command]
async fn trigger_viewport_sync(
    app: AppHandle,
    hide_window_briefly: bool,
) -> Result<ViewportMatchResult, String> {
    perform_clean_viewport_sync(app, hide_window_briefly, false).await
}

#[tauri::command]
async fn set_mini_pill_mode(
    app: AppHandle,
    collapsed: bool,
    sync_on_expand: bool,
) -> Result<bool, String> {
    switch_mini_pill_mode(app, collapsed, sync_on_expand).await
}

#[tauri::command]
fn update_config(
    app: AppHandle,
    state: State<'_, AppState>,
    patch: ConfigPatch,
) -> Result<AppConfig, String> {
    let mut cfg = state
        .config
        .lock()
        .map_err(|_| "配置锁获取失败".to_string())?;
    let hotkeys_changed = patch.hotkey_toggle.is_some() || patch.hotkey_sync.is_some();
    let aot_changed = patch.always_on_top;
    let opacity_changed = patch.window_opacity;
    let route_changed = patch.active_pack_dir.is_some() || patch.online_cache_mode.is_some();
    let theme_changed = patch.theme_mode.is_some() || patch.accent_preset.is_some();
    let live_track_turned_off = patch.live_track_player == Some(false);

    if hotkeys_changed {
        let next_toggle = patch
            .hotkey_toggle
            .as_deref()
            .unwrap_or(&cfg.hotkey_toggle);
        let next_sync = patch.hotkey_sync.as_deref().unwrap_or(&cfg.hotkey_sync);
        if let Ok(hk) = state.hotkeys.lock() {
            if let Some(ctrl) = hk.as_ref() {
                let status = ctrl.rebind(next_toggle, next_sync)?;
                if let Ok(mut st) = state.hotkey_status.lock() {
                    *st = status;
                }
            }
        }
    }

    cfg.apply_patch(patch);
    save_config(&state.data_dir, &cfg)?;

    if route_changed {
        refresh_pack_route(&state, &cfg);
    }
    if live_track_turned_off {
        let chg = state.availability.lock().ok().and_then(|mut a| a.on_idle());
        emit_availability_if_changed(&app, chg);
    }
    if theme_changed {
        let mode_clone = cfg.theme_mode.clone();
        let app_t = app.clone();
        let _ = app.run_on_main_thread(move || {
            if let Some(w) = app_t.get_webview_window("main") {
                let _ = w.set_background_color(Some(theme_window_bg_color(&mode_clone)));
            }
        });
        let _ = app.emit(
            "theme-changed",
            ThemeChangedPayload {
                theme_mode: cfg.theme_mode.clone(),
                accent_preset: cfg.accent_preset.clone(),
            },
        );
    }

    if hotkeys_changed {
        if let Ok(items) = state.tray_items.lock() {
            if let Some((ref item_toggle, ref item_sync)) = *items {
                let _ = item_toggle.set_text(format!("展开 / 收起地图 ({})", cfg.hotkey_toggle));
                let _ = item_sync.set_text(format!("对齐当前游戏大地图 ({})", cfg.hotkey_sync));
            }
        }
    }

    if aot_changed.is_some() || opacity_changed.is_some() {
        let app_c = app.clone();
        let _ = app.run_on_main_thread(move || {
            let st = app_c.state::<AppState>();
            if let Some(aot) = aot_changed {
                if let Some(w) = app_c.get_webview_window("main") {
                    let _ = w.set_always_on_top(aot);
                }
                if let Some(p) = app_c.get_webview_window("pill") {
                    #[cfg(not(windows))]
                    let _ = p.set_always_on_top(aot);
                    if p.is_visible().unwrap_or(false) {
                        let ct = st.pill_click_through.load(Ordering::Relaxed);
                        configure_pill_window_exstyle(&p, ct, aot);
                    }
                }
            }
            if let Some(op) = opacity_changed {
                if let Some(w) = app_c.get_webview_window("main") {
                    if w.is_visible().unwrap_or(false) {
                        apply_native_window_opacity(&w, op);
                    }
                }
            }
        });
    }

    Ok(cfg.clone())
}

#[tauri::command]
fn set_markers_collected(
    state: State<'_, AppState>,
    ids: Vec<String>,
    collected: bool,
    snapshot_reason: Option<String>,
) -> Result<ProgressSummary, String> {
    let mut store = state
        .progress
        .lock()
        .map_err(|_| "进度锁获取失败".to_string())?;
    store.set_collected(&ids, collected, snapshot_reason.as_deref());
    save_progress(&state.data_dir, &store)?;
    Ok(store.to_summary())
}

#[tauri::command]
fn save_marker_note(
    state: State<'_, AppState>,
    id: String,
    note: String,
) -> Result<ProgressSummary, String> {
    let mut store = state
        .progress
        .lock()
        .map_err(|_| "进度锁获取失败".to_string())?;
    store.set_note(&id, note);
    save_progress(&state.data_dir, &store)?;
    Ok(store.to_summary())
}

#[tauri::command]
fn save_marker_elevation(
    state: State<'_, AppState>,
    id: String,
    level: Option<String>,
) -> Result<ProgressSummary, String> {
    let mut store = state
        .progress
        .lock()
        .map_err(|_| "进度锁获取失败".to_string())?;
    store.set_elevation_override(&id, level.as_deref())?;
    save_progress(&state.data_dir, &store)?;
    Ok(store.to_summary())
}

#[tauri::command]
fn export_progress_json(state: State<'_, AppState>) -> Result<String, String> {
    let all_ids: Vec<String> = state
        .pack
        .lock()
        .ok()
        .and_then(|g| {
            g.as_ref()
                .map(|p| p.markers.iter().map(|m| m.id.clone()).collect())
        })
        .unwrap_or_default();
    let store = state
        .progress
        .lock()
        .map_err(|_| "进度锁获取失败".to_string())?;
    Ok(store.export_gucia_json(&all_ids))
}

#[tauri::command]
fn export_progress_to_file(state: State<'_, AppState>, path: String) -> Result<(), String> {
    let json = export_progress_json(state)?;
    std::fs::write(&path, json.as_bytes()).map_err(|e| format!("写入导出文件失败: {}", e))
}

#[tauri::command]
fn import_progress_json(
    state: State<'_, AppState>,
    raw_json: String,
) -> Result<ImportSummary, String> {
    let mut store = state
        .progress
        .lock()
        .map_err(|_| "进度锁获取失败".to_string())?;
    let summary = store.import_gucia_json(&raw_json)?;
    save_progress(&state.data_dir, &store)?;
    Ok(summary)
}

#[tauri::command]
fn import_progress_from_file(
    state: State<'_, AppState>,
    path: String,
) -> Result<ImportSummary, String> {
    let raw = std::fs::read_to_string(&path).map_err(|e| format!("读取进度文件失败: {}", e))?;
    import_progress_json(state, raw)
}

#[tauri::command]
fn restore_backup_snapshot(
    state: State<'_, AppState>,
    index: usize,
) -> Result<ProgressSummary, String> {
    let mut store = state
        .progress
        .lock()
        .map_err(|_| "进度锁获取失败".to_string())?;
    store.restore_snapshot(index)?;
    save_progress(&state.data_dir, &store)?;
    Ok(store.to_summary())
}

#[tauri::command]
fn reset_all_progress(state: State<'_, AppState>) -> Result<ProgressSummary, String> {
    let mut store = state
        .progress
        .lock()
        .map_err(|_| "进度锁获取失败".to_string())?;
    store.reset_all();
    save_progress(&state.data_dir, &store)?;
    Ok(store.to_summary())
}

#[tauri::command]
async fn animate_toggle_maximize(app: AppHandle) -> Result<bool, String> {
    let state = app.state::<AppState>();
    let Some(_guard) = try_acquire_transition(&state) else {
        let app_q = app.clone();
        return on_main_thread(&app, move || {
            app_q
                .get_webview_window("main")
                .and_then(|w| w.is_maximized().ok())
                .unwrap_or(false)
        })
        .await;
    };

    let app_q = app.clone();
    let info = on_main_thread(&app, move || {
        let st = app_q.state::<AppState>();
        let win = app_q.get_webview_window("main")?;
        let is_max = win.is_maximized().unwrap_or(false);
        let scale = win.scale_factor().unwrap_or(1.0);
        let saved = st.config.lock().ok().and_then(|c| c.expanded_bounds.clone());
        let rects = get_window_rect_and_work_area(&win);
        Some((is_max, scale, saved, rects))
    })
    .await?;

    let Some((was_max, scale, saved, rects)) = info else {
        return Err("主窗口不存在".to_string());
    };

    #[cfg(windows)]
    if let Some((start_rect, work_rect)) = rects {
        use windows_sys::Win32::UI::WindowsAndMessaging::{SW_SHOWMAXIMIZED, SW_SHOWNORMAL};

        if was_max {
            let target_rect = compute_target_windowed_rect(saved.as_ref(), &work_rect, scale);
            emit_window_anim(&app, "unmaximizing", false, 235);

            // Exit WS_MAXIMIZE in-place at full work-area bounds so frame 0 has zero snap.
            let app_prep = app.clone();
            let prep_rect = start_rect.clone();
            let _ = on_main_thread(&app, move || {
                if let Some(win) = app_prep.get_webview_window("main") {
                    apply_window_placement(&win, &prep_rect, SW_SHOWNORMAL as u32);
                }
            })
            .await;

            let start = std::time::Instant::now();
            let dur = std::time::Duration::from_millis(225);
            loop {
                let raw_t = (start.elapsed().as_secs_f64() / dur.as_secs_f64()).clamp(0.0, 1.0);
                let e = eval_cubic_bezier(
                    BEZIER_STANDARD.0,
                    BEZIER_STANDARD.1,
                    BEZIER_STANDARD.2,
                    BEZIER_STANDARD.3,
                    raw_t,
                );
                let cur = WindowRect {
                    x: lerp_i32(start_rect.x, target_rect.x, e),
                    y: lerp_i32(start_rect.y, target_rect.y, e),
                    width: lerp_i32(start_rect.width as i32, target_rect.width as i32, e).max(320)
                        as u32,
                    height: lerp_i32(start_rect.height as i32, target_rect.height as i32, e)
                        .max(240) as u32,
                };
                let app_step = app.clone();
                let _ = on_main_thread(&app, move || {
                    if let Some(win) = app_step.get_webview_window("main") {
                        set_window_rect_fast(&win, &cur);
                    }
                })
                .await;
                if raw_t >= 1.0 {
                    break;
                }
                let _ = tokio::task::spawn_blocking(dwm_flush_once).await;
            }

            if let Ok(mut cfg) = state.config.lock() {
                cfg.was_maximized = false;
                cfg.expanded_bounds = Some(target_rect);
                let _ = save_config(&state.data_dir, &cfg);
            }
            emit_window_anim(&app, "idle", false, 0);
            return Ok(false);
        } else {
            // Save pre-maximize windowed bounds so future restore returns here precisely.
            if let Ok(mut cfg) = state.config.lock() {
                cfg.expanded_bounds = Some(start_rect.clone());
                let _ = save_config(&state.data_dir, &cfg);
            }
            emit_window_anim(&app, "maximizing", true, 235);

            let start = std::time::Instant::now();
            let dur = std::time::Duration::from_millis(225);
            loop {
                let raw_t = (start.elapsed().as_secs_f64() / dur.as_secs_f64()).clamp(0.0, 1.0);
                let e = eval_cubic_bezier(
                    BEZIER_STANDARD.0,
                    BEZIER_STANDARD.1,
                    BEZIER_STANDARD.2,
                    BEZIER_STANDARD.3,
                    raw_t,
                );
                let cur = WindowRect {
                    x: lerp_i32(start_rect.x, work_rect.x, e),
                    y: lerp_i32(start_rect.y, work_rect.y, e),
                    width: lerp_i32(start_rect.width as i32, work_rect.width as i32, e).max(320)
                        as u32,
                    height: lerp_i32(start_rect.height as i32, work_rect.height as i32, e)
                        .max(240) as u32,
                };
                let app_step = app.clone();
                let _ = on_main_thread(&app, move || {
                    if let Some(win) = app_step.get_webview_window("main") {
                        set_window_rect_fast(&win, &cur);
                    }
                })
                .await;
                if raw_t >= 1.0 {
                    break;
                }
                let _ = tokio::task::spawn_blocking(dwm_flush_once).await;
            }

            let app_fin = app.clone();
            let restore_rect = start_rect.clone();
            let _ = on_main_thread(&app, move || {
                if let Some(win) = app_fin.get_webview_window("main") {
                    apply_window_placement(&win, &restore_rect, SW_SHOWMAXIMIZED as u32);
                }
            })
            .await;

            if let Ok(mut cfg) = state.config.lock() {
                cfg.was_maximized = true;
                let _ = save_config(&state.data_dir, &cfg);
            }
            emit_window_anim(&app, "idle", true, 0);
            return Ok(true);
        }
    }

    let app_fb = app.clone();
    on_main_thread(&app, move || {
        if let Some(win) = app_fb.get_webview_window("main") {
            let cur = win.is_maximized().unwrap_or(false);
            if cur {
                let _ = win.unmaximize();
                return false;
            } else {
                let _ = win.maximize();
                return true;
            }
        }
        false
    })
    .await
}

#[tauri::command]
async fn animate_minimize(app: AppHandle) -> Result<(), String> {
    let state = app.state::<AppState>();
    let Some(_guard) = try_acquire_transition(&state) else {
        return Ok(());
    };

    let app_q = app.clone();
    let prep = on_main_thread(&app, move || {
        let st = app_q.state::<AppState>();
        let win = app_q.get_webview_window("main")?;
        if !win.is_visible().unwrap_or(false) || win.is_minimized().unwrap_or(false) {
            return None;
        }
        save_current_expanded_rect(&win, &st);
        let was_max = win.is_maximized().unwrap_or(false);
        let base_op = st.config.lock().map(|c| c.window_opacity).unwrap_or(0.96);
        let start_rect = get_window_rect_and_work_area(&win).map(|(r, _)| r);
        Some((was_max, base_op, start_rect))
    })
    .await?;

    let Some((was_max, base_op, start_rect)) = prep else {
        return Ok(());
    };

    emit_window_anim(&app, "minimizing", was_max, 150);

    if was_max {
        animate_main_window_alpha(&app, base_op, 0.0, 150, BEZIER_EXIT, false).await;
    } else {
        let start = std::time::Instant::now();
        let dur = std::time::Duration::from_millis(150);
        let mut frame: u64 = 0;
        loop {
            let raw_t = (start.elapsed().as_secs_f64() / dur.as_secs_f64()).clamp(0.0, 1.0);
            let e = eval_cubic_bezier(
                BEZIER_EXIT.0,
                BEZIER_EXIT.1,
                BEZIER_EXIT.2,
                BEZIER_EXIT.3,
                raw_t,
            );
            let alpha = ((base_op as f64) * (1.0 - e)).clamp(0.0, 1.0);
            let alpha_u8 = (alpha * 255.0).round() as u8;
            let shifted_pos = start_rect
                .as_ref()
                .map(|r| (r.x, r.y + (24.0 * e).round() as i32));
            let app_step = app.clone();
            let _ = on_main_thread(&app, move || {
                if let Some(win) = app_step.get_webview_window("main") {
                    apply_raw_window_alpha(&win, alpha_u8, false);
                    if let Some((nx, ny)) = shifted_pos {
                        set_window_pos_only(&win, nx, ny);
                    }
                }
            })
            .await;
            if raw_t >= 1.0 {
                break;
            }
            frame += 1;
            let next_t = start + std::time::Duration::from_millis(frame * 12);
            let now = std::time::Instant::now();
            if next_t > now {
                tokio::time::sleep(next_t - now).await;
            }
        }
    }

    let app_fin = app.clone();
    let orig_pos = if !was_max {
        start_rect.map(|r| (r.x, r.y))
    } else {
        None
    };
    let _ = on_main_thread(&app, move || {
        let st = app_fin.state::<AppState>();
        let restore_target = if is_own_or_empty_foreground() {
            resolve_restore_focus_target(&st)
        } else {
            None
        };
        if let Some(win) = app_fin.get_webview_window("main") {
            if let Some((ox, oy)) = orig_pos {
                set_window_pos_only(&win, ox, oy);
            }
            let _ = win.minimize();
            // Mark minimized_by_anim strictly AFTER win.minimize() on main thread so no pre-minimize
            // Resized/Focused event can prematurely consume the flag and leave alpha at 0.
            st.minimized_by_anim.store(true, Ordering::SeqCst);
            if let Some(target) = restore_target {
                if is_own_or_empty_foreground() {
                    let _ = restore_focus_to_hwnd(target);
                }
            }
        }
    })
    .await;

    emit_window_anim(&app, "minimized", was_max, 0);
    Ok(())
}

#[tauri::command]
async fn hide_to_tray(app: AppHandle) {
    let state = app.state::<AppState>();
    let _guard = try_acquire_transition(&state);
    state.pill_preferred.store(false, Ordering::SeqCst);

    let app_q = app.clone();
    let main_info = on_main_thread(&app, move || {
        let st = app_q.state::<AppState>();
        let op = st.config.lock().map(|c| c.window_opacity).unwrap_or(0.96);
        app_q.get_webview_window("main").map(|w| {
            (
                w.is_visible().unwrap_or(false),
                w.is_maximized().unwrap_or(false),
                op,
            )
        })
    })
    .await
    .ok()
    .flatten();

    if let Some((true, is_max, base_op)) = main_info {
        emit_window_anim(&app, "hiding", is_max, 140);
        animate_main_window_alpha(&app, base_op, 0.0, 140, BEZIER_EXIT, false).await;
    }

    let app_c = app.clone();
    let was_pill = on_main_thread(&app, move || {
        let st = app_c.state::<AppState>();
        let prev_pill = st
            .mini_pill_mode
            .lock()
            .map(|mut g| {
                let prev = *g;
                *g = false;
                prev
            })
            .unwrap_or(false);
        let restore_target = resolve_restore_focus_target(&st);
        st.minimized_by_anim.store(false, Ordering::SeqCst);
        if let Some(pill_win) = app_c.get_webview_window("pill") {
            if pill_win.is_visible().unwrap_or(false) {
                save_current_pill_position(&pill_win, &st);
                hide_pill_window_cleanly(&pill_win);
            }
        }
        if let Some(main_win) = app_c.get_webview_window("main") {
            if main_win.is_visible().unwrap_or(false) {
                save_current_expanded_rect(&main_win, &st);
                hide_main_and_restore_focus(&main_win, restore_target);
            }
        }
        prev_pill
    })
    .await
    .unwrap_or(false);

    if was_pill {
        let _ = app.emit("pill-mode-changed", false);
    }
    if let Some((_, is_max, _)) = main_info {
        emit_window_anim(&app, "idle", is_max, 0);
    }
}

#[tauri::command]
async fn capture_selftest_screenshot(
    app: AppHandle,
    state: State<'_, AppState>,
    name: String,
) -> Result<bool, String> {
    if !state.selftest_mode {
        return Ok(false);
    }
    let Ok(shot_dir_raw) = std::env::var("SP_SELFTEST_SHOT_DIR") else {
        return Ok(false);
    };
    let clean_name: String = name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    if clean_name.is_empty() {
        return Ok(false);
    }

    let app_q = app.clone();
    let rect_opt = on_main_thread(&app, move || {
        let win = app_q.get_webview_window("main")?;
        if !win.is_visible().unwrap_or(false) {
            return None;
        }
        get_window_rect_and_work_area(&win).map(|(cur, _)| ScreenRect {
            x: cur.x,
            y: cur.y,
            w: cur.width.max(1),
            h: cur.height.max(1),
        })
    })
    .await?;

    let Some(rect) = rect_opt else {
        return Ok(false);
    };

    let out_dir = PathBuf::from(shot_dir_raw);
    let out_path = out_dir.join(format!("{}.png", clean_name));
    tokio::task::spawn_blocking(move || -> Result<bool, String> {
        let _ = std::fs::create_dir_all(&out_dir);
        let rgba = capture_rect_rgba(rect)?;
        rgba.save(&out_path)
            .map_err(|e| format!("保存自检截图失败: {}", e))?;
        Ok(true)
    })
    .await
    .map_err(|e| format!("截图线程异常: {}", e))?
}

#[tauri::command]
fn finish_selftest(app: AppHandle, state: State<'_, AppState>, passed: bool, report_json: String) {
    let _ = std::fs::write(state.data_dir.join("selftest_report.json"), report_json);
    app.exit(if passed { 0 } else { 2 });
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    install_crash_diagnostics_panic_hook();
    let selftest_mode = std::env::args().any(|a| a == "--self-test");

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .on_window_event(|window, event| {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match event {
                WindowEvent::CloseRequested { api, .. } => match window.label() {
                    "main" => {
                        let app_handle = window.app_handle();
                        let state = app_handle.state::<AppState>();
                        if let Some(main_win) = app_handle.get_webview_window("main") {
                            if main_win.is_visible().unwrap_or(false) {
                                save_current_expanded_rect(&main_win, &state);
                            }
                        }
                        app_handle.exit(0);
                    }
                    "pill" => {
                        api.prevent_close();
                        let app_handle = window.app_handle();
                        let state = app_handle.state::<AppState>();
                        let is_pill = state.mini_pill_mode.lock().map(|g| *g).unwrap_or(false);
                        if !is_pill {
                            if let Some(pill_win) = app_handle.get_webview_window("pill") {
                                hide_pill_window_cleanly(&pill_win);
                            } else {
                                let _ = window.hide();
                            }
                        }
                    }
                    _ => {}
                },
                WindowEvent::Moved(pos) if window.label() == "pill" => {
                    let app_handle = window.app_handle();
                    let state = app_handle.state::<AppState>();
                    let is_pill = state.mini_pill_mode.lock().map(|g| *g).unwrap_or(false);
                    if is_pill
                        && !state.transition_busy.load(Ordering::Relaxed)
                        && pos.x > -20000
                        && pos.y > -20000
                    {
                        let now = now_epoch_ms();
                        let last = state.last_pill_pos_save_ms.load(Ordering::Relaxed);
                        if let Ok(mut cfg) = state.config.lock() {
                            cfg.pill_position = Some([pos.x, pos.y]);
                            if now.saturating_sub(last) >= 500 {
                                state.last_pill_pos_save_ms.store(now, Ordering::Relaxed);
                                let _ = save_config(&state.data_dir, &cfg);
                            }
                        }
                    }
                }
                WindowEvent::Resized(_) | WindowEvent::Focused(true) if window.label() == "main" => {
                    let app_handle = window.app_handle();
                    let state = app_handle.state::<AppState>();
                    let not_minimized = !window.is_minimized().unwrap_or(true);
                    let need_anim_restore = not_minimized
                        && state.minimized_by_anim.load(Ordering::Relaxed)
                        && state
                            .minimized_by_anim
                            .compare_exchange(true, false, Ordering::SeqCst, Ordering::SeqCst)
                            .is_ok();
                    if need_anim_restore {
                        let target_op = state
                            .config
                            .lock()
                            .map(|c| c.window_opacity)
                            .unwrap_or(0.96);
                        let is_max = window.is_maximized().unwrap_or(false);
                        let app_c = app_handle.clone();
                        tauri::async_runtime::spawn(async move {
                            emit_window_anim(&app_c, "restoring", is_max, 150);
                            animate_main_window_alpha(
                                &app_c,
                                0.0,
                                target_op,
                                150,
                                BEZIER_STANDARD,
                                false,
                            )
                            .await;
                            emit_window_anim(&app_c, "idle", is_max, 0);
                            emit_player_pose_snapshot(&app_c);
                        });
                    } else if not_minimized
                        && !state.transition_busy.load(Ordering::Relaxed)
                        && window.is_visible().unwrap_or(false)
                    {
                        // Enforce strict mutual exclusion: if `main` became visible while pill flag
                        // stayed true (e.g. taskbar click), hide pill and unpause main immediately.
                        let was_pill = state
                            .mini_pill_mode
                            .lock()
                            .map(|mut g| {
                                let prev = *g;
                                *g = false;
                                prev
                            })
                            .unwrap_or(false);
                        if was_pill {
                            if let Some(pill_win) = app_handle.get_webview_window("pill") {
                                hide_pill_window_cleanly(&pill_win);
                            }
                            let _ = app_handle.emit("pill-mode-changed", false);
                        }
                        // Ghost-window safety net: if main window is visible & unminimized outside
                        // an active transition, never allow its Win32 layered alpha to stay near 0.
                        if let Some(main_win) = app_handle.get_webview_window("main") {
                            if read_window_alpha(&main_win) < 16 {
                                let target_op = state
                                    .config
                                    .lock()
                                    .map(|c| c.window_opacity)
                                    .unwrap_or(0.96);
                                apply_native_window_opacity(&main_win, target_op);
                            }
                        }
                    }
                }
                _ => {}
            }));
        })
        .register_asynchronous_uri_scheme_protocol("sppack", |ctx, request, responder| {
            let app_handle = ctx.app_handle().clone();
            let raw_path = request.uri().path().to_string();
            let route = {
                let state = app_handle.state::<AppState>();
                state
                    .pack_route
                    .lock()
                    .map(|g| g.clone())
                    .unwrap_or_else(|_| PackRouteSnapshot {
                        active_dir: state.cache_dir.clone(),
                        cache_dir: state.cache_dir.clone(),
                        allow_cdn: true,
                    })
            };
            let (active_dir, cache_dir, allow_cdn) =
                (route.active_dir, route.cache_dir, route.allow_cdn);

            // Fast synchronous local path directly on WebView2 STA UI thread (zero tokio spawn or COM transfer)
            match try_resolve_local_pack_asset(&active_dir, &cache_dir, &raw_path) {
                Ok(Some((bytes, mime))) => {
                    responder.respond(build_sppack_response(200, mime, bytes));
                    return;
                }
                Err(err) => {
                    responder.respond(build_sppack_response(
                        404,
                        "text/plain; charset=utf-8",
                        err.into_bytes(),
                    ));
                    return;
                }
                Ok(None) if !allow_cdn => {
                    responder.respond(build_sppack_response(
                        404,
                        "text/plain; charset=utf-8",
                        b"local pack asset missing".to_vec(),
                    ));
                    return;
                }
                Ok(None) => {}
            }

            let guard = SppackResponderGuard::new(responder);
            tauri::async_runtime::spawn(async move {
                let fetch_res = tokio::time::timeout(
                    std::time::Duration::from_secs(12),
                    resolve_or_fetch_pack_asset(&active_dir, &cache_dir, true, &raw_path),
                )
                .await;

                match fetch_res {
                    Ok(Ok((bytes, mime))) => {
                        guard.respond(build_sppack_response(200, mime, bytes));
                    }
                    Ok(Err(err)) => {
                        guard.respond(build_sppack_response(
                            404,
                            "text/plain; charset=utf-8",
                            err.into_bytes(),
                        ));
                    }
                    Err(_) => {
                        guard.respond(build_sppack_response(
                            504,
                            "text/plain; charset=utf-8",
                            b"sppack remote mirror timeout".to_vec(),
                        ));
                    }
                }
            });
        })
        .setup(move |app| {
            let data_dir = std::env::var_os("SP_COMPANION_DATA_DIR")
                .map(PathBuf::from)
                .or_else(|| exe_sibling_dir("portable-data").filter(|p| p.is_dir()))
                .unwrap_or_else(|| {
                    app.path()
                        .app_data_dir()
                        .unwrap_or_else(|_| PathBuf::from(".silver-palace-data"))
                });
            let cache_dir = data_dir.join("pack-cache");
            let _ = std::fs::create_dir_all(&cache_dir);
            let _ = PANIC_LOG_PATH.set(data_dir.join("crash_diagnostics.log"));
            cleanup_previous_update_artifacts(&data_dir);

            let cfg = load_config(&data_dir);
            let progress = load_progress(&data_dir);
            let pack_route = resolve_pack_route_snapshot(&cfg, &cache_dir);
            let init_theme_mode = cfg.theme_mode.clone();

            let initial_pack = cfg
                .active_pack_dir
                .as_deref()
                .map(PathBuf::from)
                .filter(|p| {
                    p.join("data.js").is_file() && p.join("assets").join("map.webp").is_file()
                })
                .or_else(bundled_pack_dir)
                .or_else(|| {
                    if cache_dir.join("data.js").is_file()
                        && cache_dir.join("assets").join("map.webp").is_file()
                    {
                        Some(cache_dir.clone())
                    } else {
                        None
                    }
                })
                .and_then(|dir| parse_pack_from_dir(&dir).ok());

            let handle_for_hk = app.handle().clone();
            let hk_controller = HotkeyController::start(
                &cfg.hotkey_toggle,
                &cfg.hotkey_sync,
                move |action| match action {
                    HotkeyAction::ToggleAndSync => handle_hotkey_toggle_and_sync(&handle_for_hk),
                    HotkeyAction::SyncNow => handle_hotkey_sync_now(&handle_for_hk),
                },
            )
            .ok();

            let hk_status = hk_controller
                .as_ref()
                .map(|c| c.initial_status())
                .unwrap_or_else(|| HotkeyStatus {
                    toggle_registered: false,
                    sync_registered: false,
                    warning: Some("全局快捷键被占用，可在设置中更换或使用边缘小浮球".to_string()),
                });

            let pack_to_index = initial_pack.clone();
            let always_on_top = cfg.always_on_top;
            let init_opacity = cfg.window_opacity;

            app.manage(AppState {
                data_dir,
                cache_dir,
                config: Mutex::new(cfg),
                pack_route: Mutex::new(pack_route),
                progress: Mutex::new(progress),
                pack: Mutex::new(initial_pack),
                vision_index: Mutex::new(None),
                tracker: Mutex::new(MinimapTrackerCore::new()),
                availability: Mutex::new(TrackingAvailabilityTracker::new()),
                update_status: Mutex::new(UpdateStatusPayload::idle()),
                update_busy: AtomicBool::new(false),
                last_game_client_rect: Mutex::new(None),
                last_external_hwnd: AtomicIsize::new(0),
                last_fg_checked_hwnd: AtomicIsize::new(0),
                main_hwnd: AtomicIsize::new(0),
                mini_pill_mode: Mutex::new(false),
                pill_preferred: AtomicBool::new(true),
                pill_click_through: AtomicBool::new(true),
                last_pill_pos_save_ms: AtomicU64::new(0),
                minimized_by_anim: AtomicBool::new(false),
                transition_busy: AtomicBool::new(false),
                expand_seq: AtomicU64::new(0),
                pending_expand_ack: Mutex::new(None),
                hotkeys: Mutex::new(hk_controller),
                hotkey_status: Mutex::new(hk_status),
                tray_items: Mutex::new(None),
                selftest_mode,
            });

            if let Some(pack) = pack_to_index {
                build_vision_index_in_background(app.handle().clone(), pack);
            }

            if let Some(win) = app.get_webview_window("main") {
                #[cfg(windows)]
                if let Ok(hwnd) = win.hwnd() {
                    app.state::<AppState>()
                        .main_hwnd
                        .store(hwnd.0 as isize, Ordering::SeqCst);
                }
                disable_dwm_transitions(&win);
                let _ = win.set_background_color(Some(theme_window_bg_color(&init_theme_mode)));
                let _ = win.set_always_on_top(always_on_top);
                let _ = win.maximize();
                apply_native_window_opacity(&win, init_opacity);
            }
            if let Some(pill) = app.get_webview_window("pill") {
                disable_dwm_transitions(&pill);
                #[cfg(not(windows))]
                let _ = pill.set_always_on_top(always_on_top);
                let st = app.state::<AppState>();
                position_pill_window(&pill, &st);
                configure_pill_window_exstyle(&pill, true, always_on_top);
            }

            start_pill_clickthrough_guard(app.handle().clone());
            start_minimap_tracker_loop(app.handle().clone());

            // Non-blocking startup auto-check + silent auto-download via domestic mirrors
            if !selftest_mode {
                let app_upd = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                    let _ = run_update_check_and_download(app_upd, true).await;
                });
            }

            // Build system tray with user's configured hotkey labels
            let (tray_hk_toggle, tray_hk_sync) = app
                .state::<AppState>()
                .config
                .lock()
                .map(|c| (c.hotkey_toggle.clone(), c.hotkey_sync.clone()))
                .unwrap_or_else(|_| ("Alt+M".to_string(), "Alt+S".to_string()));
            let item_toggle = MenuItem::with_id(
                app,
                "toggle",
                format!("展开 / 收起地图 ({})", tray_hk_toggle),
                true,
                None::<&str>,
            )?;
            let item_sync = MenuItem::with_id(
                app,
                "sync",
                format!("对齐当前游戏大地图 ({})", tray_hk_sync),
                true,
                None::<&str>,
            )?;
            let item_pill = MenuItem::with_id(app, "pill", "切换罗盘小浮球", true, None::<&str>)?;
            let item_quit = MenuItem::with_id(app, "quit", "退出寻迹图鉴", true, None::<&str>)?;
            let tray_menu =
                Menu::with_items(app, &[&item_toggle, &item_sync, &item_pill, &item_quit])?;
            if let Ok(mut items) = app.state::<AppState>().tray_items.lock() {
                *items = Some((item_toggle, item_sync));
            }

            let mut tray_builder = TrayIconBuilder::new()
                .menu(&tray_menu)
                .tooltip("白银之城 · 寻迹图鉴")
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "toggle" => handle_hotkey_toggle_and_sync(app),
                    "sync" => handle_hotkey_sync_now(app),
                    "pill" => {
                        let app_c = app.clone();
                        tauri::async_runtime::spawn(async move {
                            let currently_pill = app_c
                                .state::<AppState>()
                                .mini_pill_mode
                                .lock()
                                .map(|g| *g)
                                .unwrap_or(false);
                            let _ = switch_mini_pill_mode(app_c, !currently_pill, false).await;
                        });
                    }
                    "quit" => {
                        app.exit(0);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        handle_hotkey_toggle_and_sync(tray.app_handle());
                    }
                });

            if let Some(icon) = app.default_window_icon() {
                tray_builder = tray_builder.icon(icon.clone());
            }
            let _ = tray_builder.build(app)?;

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_initial_state,
            get_vision_status,
            get_player_tracking_state,
            get_update_status,
            check_app_update,
            install_staged_update,
            confirm_expand_frame_ready,
            clear_player_trail,
            get_main_window_alpha,
            get_pill_window_metrics,
            download_online_pack,
            select_local_pack_dir,
            trigger_viewport_sync,
            set_mini_pill_mode,
            update_config,
            set_markers_collected,
            save_marker_note,
            save_marker_elevation,
            export_progress_json,
            export_progress_to_file,
            import_progress_json,
            import_progress_from_file,
            restore_backup_snapshot,
            reset_all_progress,
            animate_toggle_maximize,
            animate_minimize,
            hide_to_tray,
            capture_selftest_screenshot,
            finish_selftest,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Silver Palace Map Companion");
}

#[cfg(test)]
mod security_audit_tests {
    use std::fs;
    use std::path::Path;

    fn collect_files(dir: &Path, ext: &str, out: &mut Vec<std::path::PathBuf>) {
        if let Ok(entries) = fs::read_dir(dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    collect_files(&path, ext, out);
                } else if path.extension().and_then(|e| e.to_str()) == Some(ext) {
                    out.push(path);
                }
            }
        }
    }

    #[test]
    fn zero_injection_and_zero_hook_static_source_audit() {
        let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
        let rust_src = manifest_dir.join("src");
        let ts_src = manifest_dir.parent().unwrap().join("src");

        let forbidden: Vec<String> = vec![
            ["SetWindows", "HookEx"].concat(),
            ["WH_KEYBOARD", "_LL"].concat(),
            ["Open", "Process"].concat(),
            ["ReadProcess", "Memory"].concat(),
            ["WriteProcess", "Memory"].concat(),
            ["CreateRemote", "Thread"].concat(),
            ["NtReadVirtual", "Memory"].concat(),
        ];

        let mut files = Vec::new();
        collect_files(&rust_src, "rs", &mut files);
        collect_files(&ts_src, "ts", &mut files);

        for path in &files {
            let content = fs::read_to_string(path).unwrap();
            for sym in &forbidden {
                assert!(
                    !content.contains(sym.as_str()),
                    "Security audit failed: forbidden API '{}' found in {}",
                    sym,
                    path.display()
                );
            }
        }
        assert!(
            files.len() >= 15,
            "Expected to audit all Rust + TS modules, got {}",
            files.len()
        );
        println!(
            "Anti-cheat static safety audit PASSED across {} Rust & TypeScript source files (0 forbidden APIs).",
            files.len()
        );
    }

    #[test]
    fn cubic_bezier_solver_matches_css_curves() {
        use crate::{eval_cubic_bezier, BEZIER_EXIT, BEZIER_STANDARD};

        assert!((eval_cubic_bezier(0.22, 1.0, 0.36, 1.0, 0.0)).abs() < 1e-9);
        assert!((eval_cubic_bezier(0.22, 1.0, 0.36, 1.0, 1.0) - 1.0).abs() < 1e-9);

        // Deceleration standard curve rises rapidly in first half and is monotonically increasing
        let mut prev = 0.0;
        for step in 1..=20 {
            let t = step as f64 / 20.0;
            let y = eval_cubic_bezier(
                BEZIER_STANDARD.0,
                BEZIER_STANDARD.1,
                BEZIER_STANDARD.2,
                BEZIER_STANDARD.3,
                t,
            );
            assert!(y >= prev - 1e-6, "Standard bezier must be monotonic at t={}", t);
            prev = y;
        }
        let mid_std = eval_cubic_bezier(
            BEZIER_STANDARD.0,
            BEZIER_STANDARD.1,
            BEZIER_STANDARD.2,
            BEZIER_STANDARD.3,
            0.5,
        );
        assert!(mid_std > 0.75, "Standard ease-out curve should exceed 0.75 at t=0.5, got {}", mid_std);

        // Exit acceleration curve stays below linear at midpoint
        let mid_exit = eval_cubic_bezier(
            BEZIER_EXIT.0,
            BEZIER_EXIT.1,
            BEZIER_EXIT.2,
            BEZIER_EXIT.3,
            0.5,
        );
        assert!(mid_exit < 0.35, "Exit ease-in curve should stay below 0.35 at t=0.5, got {}", mid_exit);

        // Spring overshoot curve exceeds 1.0 before settling at 1.0
        let spring_peak = eval_cubic_bezier(0.34, 1.48, 0.64, 1.0, 0.55);
        assert!(spring_peak > 1.01, "Spring bezier should overshoot 1.0, got {}", spring_peak);
    }

    #[cfg(windows)]
    #[test]
    fn restore_focus_class_filter_and_noactivate_pill_preserve_foreground() {
        use crate::{is_eligible_restore_target, is_ignored_restore_class};
        use std::ptr;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, GetForegroundWindow, IsWindowVisible, SetWindowPos,
            ShowWindow, HWND_TOPMOST, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE,
            SWP_NOSENDCHANGING, SW_SHOWNOACTIVATE, WS_EX_LAYERED, WS_EX_NOACTIVATE,
            WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_POPUP,
        };

        assert!(is_ignored_restore_class("Shell_TrayWnd"));
        assert!(is_ignored_restore_class("Progman"));
        assert!(is_ignored_restore_class("WorkerW"));
        assert!(is_ignored_restore_class("IME"));
        assert!(is_ignored_restore_class("NotifyIconOverflowWindow"));
        assert!(!is_ignored_restore_class("UnrealWindow"));
        assert!(!is_ignored_restore_class("UnityWndClass"));
        assert!(!is_eligible_restore_target(0, std::process::id()));

        // Verify creating and revealing a pill-style popup via SW_SHOWNOACTIVATE never steals
        // foreground focus and is rejected as an external restore target (own PID).
        let class_name: Vec<u16> = "STATIC\0".encode_utf16().collect();
        let title: Vec<u16> = "PillNoActivateTest\0".encode_utf16().collect();
        let fg_before = unsafe { GetForegroundWindow() };
        let test_hwnd = unsafe {
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT,
                class_name.as_ptr(),
                title.as_ptr(),
                WS_POPUP,
                8,
                8,
                44,
                44,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null(),
            )
        };
        assert!(!test_hwnd.is_null(), "Failed to create Win32 test popup window");
        unsafe {
            let _ = ShowWindow(test_hwnd, SW_SHOWNOACTIVATE);
            let _ = SetWindowPos(
                test_hwnd,
                HWND_TOPMOST,
                0,
                0,
                44,
                44,
                SWP_NOMOVE | SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_NOSENDCHANGING,
            );
            assert_ne!(IsWindowVisible(test_hwnd), 0);
            let fg_after = GetForegroundWindow();
            assert_ne!(
                fg_after, test_hwnd,
                "SW_SHOWNOACTIVATE pill window must never become foreground"
            );
            if !fg_before.is_null() {
                assert_eq!(
                    fg_after, fg_before,
                    "Revealing pill must preserve the existing foreground window"
                );
            }
            assert!(
                !is_eligible_restore_target(test_hwnd as isize, std::process::id()),
                "Own-process window must never be selected as external restore target"
            );
            let _ = DestroyWindow(test_hwnd);
        }
    }
}
