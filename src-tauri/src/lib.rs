pub mod diagnostics;
pub mod hotkey_win32;
pub mod minimap_tracker;
pub mod navigation;
pub mod pack_loader;
pub mod proximity_hud;
pub mod screen_capture;
pub mod storage;
pub mod updater;
pub mod vision_sync;
pub mod wgc_capture;

use diagnostics::{
    encode_preview_jpeg_data_url, evaluate_roi_on_wide_frame, resolve_roi_for_client,
    run_auto_calibrate_on_wide_frame, stage_label_and_detail, AutoCalibrateResult,
    CachedWideSnapshot, DiagnosticPreviewPayload, HotkeyProbeResult, RoiTestResult,
    TrackingDiagnosticSnapshot,
};
use hotkey_win32::{
    check_primary_vs_hud_hotkey_conflict, format_hud_hotkey_warning, parse_hotkey_spec,
    validate_primary_hotkey_spec, HotkeyAction, HotkeyController, HotkeyStatus,
    HudHotkeySyncReport,
};
use minimap_tracker::{
    now_epoch_ms, MinimapTrackerCore, PlayerPosePayload, TrackingAvailabilityPayload,
    TrackingAvailabilityTracker,
};
use navigation::{NavigationEngine, NavigationStatePayload};
use pack_loader::{
    check_latest_upstream_sha, download_core_pack_for_ref, parse_pack_from_dir,
    read_installed_pack_ref, resolve_or_fetch_pack_asset, try_resolve_local_pack_asset, PackData,
    PackUpdateStatusPayload,
};
use proximity_hud::{
    matches_elevation_filter, resolve_marker_elevation, HudGeometry, ProximityEngine,
    ProximityHudPayload, HUD_DEFAULT_MAX_HEIGHT, HUD_DEFAULT_WIDTH, HUD_MAX_HEIGHT, HUD_MAX_WIDTH,
    HUD_MIN_HEIGHT, HUD_MIN_WIDTH,
};
use screen_capture::{
    capture_game_rect_rgba_unified, capture_game_rect_rgba_unified_opts, capture_rect_rgba,
    compute_default_roi_calibration, compute_minimap_roi_spec_with_calibration,
    compute_wide_minimap_search_rect, detect_game_client_or_desktop_rect, find_game_window_hwnd,
    inspect_game_window, is_abnormal_flat_rgba, resolve_capture_decision, EffectiveCaptureBackend,
    MinimapRoiSpec, ScreenRect,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use storage::{
    aspect_bucket_key, load_config, load_progress, normalize_elevation_filter,
    normalize_hud_hotkey_modifier, save_config, save_progress, AppConfig, ConfigPatch,
    ImportSummary, MinimapRoiCalibration, ProgressStore, ProgressSummary, WindowRect,
};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent};
use updater::{
    cleanup_previous_update_artifacts, download_and_verify_update, fetch_latest_manifest,
    find_pending_staged_update, is_newer_version, launch_staged_update_installer,
    pending_update_to_status, try_apply_pending_update_on_startup, StartupUpdateOutcome,
    UpdateStatusPayload, CURRENT_APP_VERSION, SKIP_STARTUP_UPDATE_ARG,
};
use vision_sync::{
    auto_detect_minimap_in_wide_crop, extract_hud_minimap_patch, HudGateReject, MapFeatureIndex,
    ViewportMatchResult,
};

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

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HudBootstrapPayload {
    pub theme_mode: String,
    pub accent_preset: String,
    pub interactive: bool,
    pub geometry: HudGeometry,
    pub snapshot: ProximityHudPayload,
}

pub const RADAR_DEFAULT_SIZE: u32 = 220;
pub const RADAR_MIN_SIZE: u32 = 160;
pub const RADAR_MAX_SIZE: u32 = 420;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RadarGeometry {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub avoided_minimap: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RadarMarkerBrief {
    pub id: String,
    pub item_id: String,
    pub name: String,
    pub region: String,
    pub lat: f64,
    pub lng: f64,
    pub scene_id: Option<String>,
    pub floor_id: Option<String>,
    pub elevation_level: String,
    pub elevation_short_label: String,
    pub passwords: Vec<String>,
    pub is_deferred: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RadarSceneEntry {
    pub scene_id: String,
    pub scene_name: String,
    pub lat: f64,
    pub lng: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RadarFloorInfo {
    pub scene_id: String,
    pub scene_name: String,
    pub floor_id: String,
    pub floor_label: String,
    pub img: String,
    pub w: u32,
    pub h: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RadarBootstrapPayload {
    pub theme_mode: String,
    pub accent_preset: String,
    pub interactive: bool,
    pub geometry: RadarGeometry,
    pub rotate_with_heading: bool,
    pub zoom: f32,
    pub opacity: f32,
    pub show_player_trail: bool,
    pub trail_window_minutes: u32,
    pub show_elevation_badges: bool,
    pub map_width: u32,
    pub map_height: u32,
    pub pack_revision: String,
    pub floors: Vec<RadarFloorInfo>,
    pub sewer_entries: Vec<RadarSceneEntry>,
    pub markers: Vec<RadarMarkerBrief>,
    pub player_pose: PlayerPosePayload,
    pub tracking_availability: TrackingAvailabilityPayload,
    pub navigation_state: NavigationStatePayload,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RadarDataUpdatePayload {
    pub rotate_with_heading: bool,
    pub zoom: f32,
    pub opacity: f32,
    pub show_player_trail: bool,
    pub trail_window_minutes: u32,
    pub show_elevation_badges: bool,
    pub map_width: u32,
    pub map_height: u32,
    pub pack_revision: String,
    pub floors: Vec<RadarFloorInfo>,
    pub sewer_entries: Vec<RadarSceneEntry>,
    pub markers: Vec<RadarMarkerBrief>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RadarDisplaySettingsPayload {
    pub rotate_with_heading: bool,
    pub zoom: f32,
    pub opacity: f32,
    pub show_player_trail: bool,
    pub trail_window_minutes: u32,
    pub show_elevation_badges: bool,
}

pub struct AppState {
    pub data_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub config: Mutex<AppConfig>,
    pub pack_route: Mutex<PackRouteSnapshot>,
    pub progress: Mutex<ProgressStore>,
    pub pack: Mutex<Option<Arc<PackData>>>,
    pub vision_index: Mutex<Option<Arc<MapFeatureIndex>>>,
    pub tracker: Mutex<MinimapTrackerCore>,
    pub availability: Mutex<TrackingAvailabilityTracker>,
    pub navigation: Mutex<NavigationEngine>,
    pub last_nav_emitted: Mutex<NavigationStatePayload>,
    pub proximity_hud: Mutex<ProximityEngine>,
    pub update_status: Mutex<UpdateStatusPayload>,
    pub update_busy: AtomicBool,
    pub pack_update_status: Mutex<PackUpdateStatusPayload>,
    pub pack_update_busy: AtomicBool,
    pub last_game_client_rect: Mutex<Option<ScreenRect>>,
    pub last_external_hwnd: AtomicIsize,
    pub last_fg_checked_hwnd: AtomicIsize,
    pub main_hwnd: AtomicIsize,
    pub mini_pill_mode: Mutex<bool>,
    pub pill_preferred: AtomicBool,
    pub pill_click_through: AtomicBool,
    pub radar_visible: AtomicBool,
    pub radar_data_dirty: AtomicBool,
    pub radar_click_through: AtomicBool,
    pub radar_resizing: AtomicBool,
    pub hud_visible: AtomicBool,
    pub hud_click_through: AtomicBool,
    pub hud_visible_height: AtomicU64,
    pub hud_resizing: AtomicBool,
    pub last_pill_pos_save_ms: AtomicU64,
    pub minimized_by_anim: AtomicBool,
    pub transition_busy: AtomicBool,
    pub expand_seq: AtomicU64,
    pub pending_expand_ack: Mutex<Option<(u64, tokio::sync::oneshot::Sender<()>)>>,
    pub hotkeys: Mutex<Option<HotkeyController>>,
    pub hotkey_status: Mutex<HotkeyStatus>,
    pub hud_hotkey_warning: Mutex<Option<String>>,
    pub gdi_anomaly_fallback: AtomicBool,
    pub runtime_auto_roi: Mutex<BTreeMap<String, MinimapRoiCalibration>>,
    pub diagnostic: Mutex<TrackingDiagnosticSnapshot>,
    pub diagnostic_wide_cache: Mutex<Option<CachedWideSnapshot>>,
    pub tray_items: Mutex<Option<(MenuItem<tauri::Wry>, MenuItem<tauri::Wry>)>>,
    pub selftest_mode: bool,
    pub selftest_overlay_lock: AtomicBool,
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
    pub hud_hotkey_warning: Option<String>,
    pub selftest_mode: bool,
    pub player_pose: PlayerPosePayload,
    pub tracking_availability: TrackingAvailabilityPayload,
    pub navigation_state: NavigationStatePayload,
    pub update_status: UpdateStatusPayload,
    pub pack_update_status: PackUpdateStatusPayload,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackUpdatedPayload {
    pub pack: PackData,
    pub revision: String,
    pub total_markers: usize,
    pub previous_markers: usize,
    pub map_images_changed: bool,
    pub silent: bool,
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

/// Resolves the app data directory before Tauri initializes WebView2/windows so a pending staged
/// update can be applied immediately with zero window flash.
fn resolve_early_data_dir() -> Option<PathBuf> {
    if let Some(env_dir) = std::env::var_os("SP_COMPANION_DATA_DIR") {
        return Some(PathBuf::from(env_dir));
    }
    if let Some(portable) = exe_sibling_dir("portable-data").filter(|p| p.is_dir()) {
        return Some(portable);
    }
    #[cfg(windows)]
    if let Some(appdata) = std::env::var_os("APPDATA") {
        return Some(PathBuf::from(appdata).join("com.silverpalace.mapcompanion"));
    }
    None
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

fn build_vision_index_in_background(app: AppHandle, pack: Arc<PackData>) {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let cache_file = feature_index_cache_path(&state.data_dir);
        match MapFeatureIndex::load_or_build(&pack, &cache_file) {
            Ok(idx) => {
                if let Ok(mut guard) = state.vision_index.lock() {
                    *guard = Some(Arc::new(idx));
                }
                let _ = app.emit_to("main", "vision-index-ready", true);
            }
            Err(err) => {
                let _ = app.emit_to("main", "vision-index-error", err);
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
    let _ = app.emit_to(
        "main",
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
fn configure_hud_window_exstyle(
    hud_win: &tauri::WebviewWindow,
    click_through: bool,
    always_on_top: bool,
) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, SetWindowLongPtrW, SetWindowPos, GWL_EXSTYLE, GWL_STYLE,
        HWND_NOTOPMOST, HWND_TOPMOST, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE,
        SWP_NOSENDCHANGING, SWP_NOSIZE, WS_CAPTION, WS_EX_LAYERED, WS_EX_NOACTIVATE,
        WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_POPUP,
        WS_SYSMENU, WS_THICKFRAME,
    };

    let Ok(hwnd) = hud_win.hwnd() else {
        return;
    };
    let raw_hwnd = hwnd.0 as windows_sys::Win32::Foundation::HWND;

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

        let style_changed = next_style != style || next_ex != ex;
        let z_after = if always_on_top {
            HWND_TOPMOST
        } else {
            HWND_NOTOPMOST
        };
        let swp_flags = SWP_NOMOVE
            | SWP_NOSIZE
            | SWP_NOACTIVATE
            | SWP_NOSENDCHANGING
            | if style_changed { SWP_FRAMECHANGED } else { 0 };
        let _ = SetWindowPos(raw_hwnd, z_after, 0, 0, 0, 0, swp_flags);
    }
}

#[cfg(not(windows))]
fn configure_hud_window_exstyle(
    _hud_win: &tauri::WebviewWindow,
    _click_through: bool,
    _always_on_top: bool,
) {
}

#[cfg(windows)]
fn apply_hud_window_rect_no_activate(
    hud_win: &tauri::WebviewWindow,
    rect: &WindowRect,
    always_on_top: bool,
) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SetWindowPos, HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOSENDCHANGING,
    };

    let Ok(hwnd) = hud_win.hwnd() else {
        return;
    };
    let raw_hwnd = hwnd.0 as windows_sys::Win32::Foundation::HWND;
    let z_after = if always_on_top {
        HWND_TOPMOST
    } else {
        HWND_NOTOPMOST
    };
    unsafe {
        let _ = SetWindowPos(
            raw_hwnd,
            z_after,
            rect.x,
            rect.y,
            rect.width.max(1) as i32,
            rect.height.max(1) as i32,
            SWP_NOACTIVATE | SWP_NOSENDCHANGING,
        );
    }
}

#[cfg(not(windows))]
fn apply_hud_window_rect_no_activate(
    hud_win: &tauri::WebviewWindow,
    rect: &WindowRect,
    _always_on_top: bool,
) {
    let _ = hud_win.set_position(tauri::Position::Physical(tauri::PhysicalPosition::new(
        rect.x, rect.y,
    )));
    let _ = hud_win.set_size(tauri::Size::Physical(tauri::PhysicalSize::new(
        rect.width.max(1),
        rect.height.max(1),
    )));
}

#[cfg(windows)]
fn show_hud_window_no_activate(
    hud_win: &tauri::WebviewWindow,
    click_through: bool,
    always_on_top: bool,
) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_SHOWNOACTIVATE};

    configure_hud_window_exstyle(hud_win, click_through, always_on_top);
    if let Ok(hwnd) = hud_win.hwnd() {
        let raw_hwnd = hwnd.0 as windows_sys::Win32::Foundation::HWND;
        unsafe {
            let _ = ShowWindow(raw_hwnd, SW_SHOWNOACTIVATE);
        }
    }
    configure_hud_window_exstyle(hud_win, click_through, always_on_top);
}

#[cfg(not(windows))]
fn show_hud_window_no_activate(
    hud_win: &tauri::WebviewWindow,
    _click_through: bool,
    _always_on_top: bool,
) {
    let _ = hud_win.show();
}

#[cfg(windows)]
fn hide_hud_window_cleanly(hud_win: &tauri::WebviewWindow) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_HIDE};

    if let Ok(hwnd) = hud_win.hwnd() {
        let raw_hwnd = hwnd.0 as windows_sys::Win32::Foundation::HWND;
        unsafe {
            let _ = ShowWindow(raw_hwnd, SW_HIDE);
        }
    }
}

#[cfg(not(windows))]
fn hide_hud_window_cleanly(hud_win: &tauri::WebviewWindow) {
    let _ = hud_win.hide();
}

#[cfg(windows)]
fn work_area_and_scale_for_phys_point(
    window: &tauri::WebviewWindow,
    phys_x: i32,
    phys_y: i32,
) -> (WindowRect, f64) {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };

    let fallback_scale = window.scale_factor().unwrap_or(1.0).max(0.5);
    let mut work = WindowRect {
        x: 0,
        y: 0,
        width: 1920,
        height: 1080,
    };
    unsafe {
        let hmon = MonitorFromPoint(POINT { x: phys_x, y: phys_y }, MONITOR_DEFAULTTONEAREST);
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(hmon, &mut mi) != 0 {
            work = WindowRect {
                x: mi.rcWork.left,
                y: mi.rcWork.top,
                width: (mi.rcWork.right - mi.rcWork.left).max(320) as u32,
                height: (mi.rcWork.bottom - mi.rcWork.top).max(240) as u32,
            };
        }
    }

    let monitors = window.available_monitors().unwrap_or_default();
    let matched_scale = monitors
        .into_iter()
        .find(|m| {
            let mp = m.position();
            let ms = m.size();
            phys_x >= mp.x
                && phys_x < mp.x + ms.width as i32
                && phys_y >= mp.y
                && phys_y < mp.y + ms.height as i32
        })
        .map(|m| m.scale_factor())
        .unwrap_or(fallback_scale)
        .max(0.5);

    (work, matched_scale)
}

#[cfg(not(windows))]
fn work_area_and_scale_for_phys_point(
    window: &tauri::WebviewWindow,
    _phys_x: i32,
    _phys_y: i32,
) -> (WindowRect, f64) {
    let scale = window.scale_factor().unwrap_or(1.0).max(0.5);
    if let Ok(Some(mon)) = window.primary_monitor() {
        let mp = mon.position();
        let ms = mon.size();
        return (
            WindowRect {
                x: mp.x,
                y: mp.y,
                width: ms.width.max(320),
                height: ms.height.max(240),
            },
            mon.scale_factor().max(0.5),
        );
    }
    (
        WindowRect {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
        },
        scale,
    )
}

fn compute_hud_geometry_clamped(
    hud_win: &tauri::WebviewWindow,
    state: &AppState,
    desired_logical_x: i32,
    desired_logical_y: i32,
    desired_width: u32,
    desired_max_height: u32,
    desired_visible_height: u32,
) -> (HudGeometry, WindowRect) {
    let width = desired_width.clamp(HUD_MIN_WIDTH, HUD_MAX_WIDTH);
    let max_height = desired_max_height.clamp(HUD_MIN_HEIGHT, HUD_MAX_HEIGHT);
    let visible_height = desired_visible_height.clamp(56, max_height.saturating_add(72));

    let base_scale = hud_win.scale_factor().unwrap_or(1.0).max(0.5);
    let probe_phys_x = (desired_logical_x as f64 * base_scale).round() as i32;
    let probe_phys_y = (desired_logical_y as f64 * base_scale).round() as i32;
    let (work, scale) = work_area_and_scale_for_phys_point(hud_win, probe_phys_x, probe_phys_y);

    let margin = (8.0 * scale).round() as i32;
    let phys_w = ((width as f64) * scale).round().max(120.0) as u32;
    let phys_h = ((visible_height as f64) * scale).round().max(56.0) as u32;
    let min_x = work.x + margin;
    let min_y = work.y + margin;
    let max_x = (work.x + work.width as i32 - phys_w as i32 - margin).max(min_x);
    let max_y = (work.y + work.height as i32 - phys_h as i32 - margin).max(min_y);

    let mut phys_x = ((desired_logical_x as f64) * scale)
        .round()
        .clamp(min_x as f64, max_x as f64) as i32;
    let mut phys_y = ((desired_logical_y as f64) * scale)
        .round()
        .clamp(min_y as f64, max_y as f64) as i32;

    // Minimap safe-zone avoidance: never let the HUD overlap the game's top-left minimap ROI
    let mut avoided_minimap = false;
    let game_client_opt = state
        .last_game_client_rect
        .lock()
        .ok()
        .and_then(|g| *g)
        .or_else(|| screen_capture::primary_desktop_rect().ok());
    if let Some(client_rc) = game_client_opt {
        let (spec, _, _, _) = resolve_calibrated_roi_spec(state, client_rc);
        let roi = spec.capture_rect;
        let pad = (10.0 * scale).round() as i32;
        let safe_roi = ScreenRect {
            x: roi.x - pad,
            y: roi.y - pad,
            w: roi.w.saturating_add((pad * 2) as u32),
            h: roi.h.saturating_add((pad * 2) as u32),
        };
        let hud_rc = ScreenRect {
            x: phys_x,
            y: phys_y,
            w: phys_w,
            h: phys_h,
        };
        if hud_rc.intersects(&safe_roi) {
            avoided_minimap = true;
            let shift_right = safe_roi.x + safe_roi.w as i32 + (12.0 * scale).round() as i32;
            if shift_right <= max_x {
                phys_x = shift_right;
            } else {
                let shift_down = safe_roi.y + safe_roi.h as i32 + (12.0 * scale).round() as i32;
                phys_y = shift_down.clamp(min_y, max_y);
            }
        }
    }

    let logical_x = (phys_x as f64 / scale).round() as i32;
    let logical_y = (phys_y as f64 / scale).round() as i32;
    (
        HudGeometry {
            x: logical_x,
            y: logical_y,
            width,
            max_height,
            visible_height,
            avoided_minimap,
        },
        WindowRect {
            x: phys_x,
            y: phys_y,
            width: phys_w,
            height: phys_h,
        },
    )
}

fn is_radar_collapse_mode(state: &AppState) -> bool {
    state
        .config
        .lock()
        .map(|c| c.collapse_mode == "radar")
        .unwrap_or(true)
}

fn compute_radar_geometry_clamped(
    radar_win: &tauri::WebviewWindow,
    state: &AppState,
    desired_logical_x: i32,
    desired_logical_y: i32,
    desired_width: u32,
    desired_height: u32,
) -> (RadarGeometry, WindowRect) {
    let width = desired_width.clamp(RADAR_MIN_SIZE, RADAR_MAX_SIZE);
    let height = desired_height.clamp(RADAR_MIN_SIZE, RADAR_MAX_SIZE);

    let base_scale = radar_win.scale_factor().unwrap_or(1.0).max(0.5);
    let probe_phys_x = (desired_logical_x as f64 * base_scale).round() as i32;
    let probe_phys_y = (desired_logical_y as f64 * base_scale).round() as i32;
    let (work, scale) = work_area_and_scale_for_phys_point(radar_win, probe_phys_x, probe_phys_y);

    let margin = (8.0 * scale).round() as i32;
    let phys_w = ((width as f64) * scale).round().max(120.0) as u32;
    let phys_h = ((height as f64) * scale).round().max(120.0) as u32;
    let min_x = work.x + margin;
    let min_y = work.y + margin;
    let max_x = (work.x + work.width as i32 - phys_w as i32 - margin).max(min_x);
    let max_y = (work.y + work.height as i32 - phys_h as i32 - margin).max(min_y);

    let mut phys_x = ((desired_logical_x as f64) * scale)
        .round()
        .clamp(min_x as f64, max_x as f64) as i32;
    let mut phys_y = ((desired_logical_y as f64) * scale)
        .round()
        .clamp(min_y as f64, max_y as f64) as i32;

    let mut avoided_minimap = false;
    let game_client_opt = state
        .last_game_client_rect
        .lock()
        .ok()
        .and_then(|g| *g)
        .or_else(|| screen_capture::primary_desktop_rect().ok());
    if let Some(client_rc) = game_client_opt {
        let (spec, _, _, _) = resolve_calibrated_roi_spec(state, client_rc);
        let roi = spec.capture_rect;
        let pad = (10.0 * scale).round() as i32;
        let safe_roi = ScreenRect {
            x: roi.x - pad,
            y: roi.y - pad,
            w: roi.w.saturating_add((pad * 2) as u32),
            h: roi.h.saturating_add((pad * 2) as u32),
        };
        let radar_rc = ScreenRect {
            x: phys_x,
            y: phys_y,
            w: phys_w,
            h: phys_h,
        };
        if radar_rc.intersects(&safe_roi) {
            avoided_minimap = true;
            let shift_right = safe_roi.x + safe_roi.w as i32 + (12.0 * scale).round() as i32;
            if shift_right <= max_x {
                phys_x = shift_right;
            } else {
                let shift_down = safe_roi.y + safe_roi.h as i32 + (12.0 * scale).round() as i32;
                phys_y = shift_down.clamp(min_y, max_y);
            }
        }
    }

    let logical_x = (phys_x as f64 / scale).round() as i32;
    let logical_y = (phys_y as f64 / scale).round() as i32;
    (
        RadarGeometry {
            x: logical_x,
            y: logical_y,
            width,
            height,
            avoided_minimap,
        },
        WindowRect {
            x: phys_x,
            y: phys_y,
            width: phys_w,
            height: phys_h,
        },
    )
}

fn resolve_current_radar_geometry(
    radar_win: &tauri::WebviewWindow,
    state: &AppState,
) -> (RadarGeometry, WindowRect) {
    let saved_bounds = state.config.lock().ok().and_then(|c| c.radar_bounds.clone());
    if let Some(b) = saved_bounds {
        return compute_radar_geometry_clamped(radar_win, state, b.x, b.y, b.width, b.height);
    }

    let scale = radar_win
        .primary_monitor()
        .ok()
        .flatten()
        .map(|m| m.scale_factor())
        .unwrap_or_else(|| radar_win.scale_factor().unwrap_or(1.0))
        .max(0.5);
    let (default_x, default_y) = if let Ok(Some(mon)) = radar_win.primary_monitor() {
        let mp = mon.position();
        let ms = mon.size();
        let right_log = ((mp.x + ms.width as i32) as f64 / scale).round() as i32;
        let top_log = (mp.y as f64 / scale).round() as i32;
        (right_log - RADAR_DEFAULT_SIZE as i32 - 18, top_log + 88)
    } else {
        (1660, 88)
    };

    compute_radar_geometry_clamped(
        radar_win,
        state,
        default_x,
        default_y,
        RADAR_DEFAULT_SIZE,
        RADAR_DEFAULT_SIZE,
    )
}

fn hide_collapsed_overlay_windows(app: &AppHandle, state: &AppState, save_positions: bool) {
    let was_radar_visible = state.radar_visible.swap(false, Ordering::SeqCst);
    if let Some(pill_win) = app.get_webview_window("pill") {
        if pill_win.is_visible().unwrap_or(false) {
            if save_positions {
                save_current_pill_position(&pill_win, state);
            }
            hide_pill_window_cleanly(&pill_win);
        }
    }
    let mut hid_radar = was_radar_visible;
    if let Some(radar_win) = app.get_webview_window("radar") {
        if radar_win.is_visible().unwrap_or(false) {
            hide_hud_window_cleanly(&radar_win);
            hid_radar = true;
        }
    }
    if hid_radar {
        let _ = app.emit_to("radar", "radar-hidden", true);
    }
}

fn build_radar_data_payload(state: &AppState) -> RadarDataUpdatePayload {
    let cfg = state.config.lock().map(|c| c.clone()).unwrap_or_default();
    let pack_opt = state.pack.lock().ok().and_then(|g| g.clone());
    let pack_rev = state
        .pack_update_status
        .lock()
        .ok()
        .and_then(|s| s.current_ref.clone())
        .unwrap_or_default();

    let Some(pack) = pack_opt else {
        return RadarDataUpdatePayload {
            rotate_with_heading: cfg.radar_rotate_with_heading,
            zoom: cfg.radar_zoom,
            opacity: cfg.radar_opacity,
            show_player_trail: cfg.show_player_trail,
            trail_window_minutes: cfg.trail_window_minutes,
            show_elevation_badges: cfg.show_elevation_badges,
            map_width: 6144,
            map_height: 4096,
            pack_revision: pack_rev,
            floors: Vec::new(),
            sewer_entries: Vec::new(),
            markers: Vec::new(),
        };
    };

    let hidden_set: HashSet<&str> = cfg.hidden_item_ids.iter().map(String::as_str).collect();
    let elev_filter = normalize_elevation_filter(&cfg.elevation_filter);

    let mut floors = Vec::new();
    let mut sewer_entries = Vec::new();
    for scene in &pack.indoor.scenes {
        for fl in &scene.floors {
            floors.push(RadarFloorInfo {
                scene_id: scene.id.clone(),
                scene_name: scene.name.clone(),
                floor_id: fl.id.clone(),
                floor_label: fl.label.clone(),
                img: fl.img.clone(),
                w: fl.w,
                h: fl.h,
            });
        }
        for entry in &scene.entries {
            sewer_entries.push(RadarSceneEntry {
                scene_id: scene.id.clone(),
                scene_name: scene.name.clone(),
                lat: entry.pos[0],
                lng: entry.pos[1],
            });
        }
    }

    let mut markers = Vec::with_capacity(pack.markers.len());
    if let Ok(progress) = state.progress.lock() {
        for m in &pack.markers {
            if progress.collected_ids.contains(&m.id) {
                continue;
            }
            if hidden_set.contains(m.item_id.as_str()) {
                continue;
            }
            let elev = resolve_marker_elevation(m, &progress.elevation_overrides);
            if !matches_elevation_filter(&elev.level, &elev_filter) {
                continue;
            }
            let (lat, lng, scene_id, floor_id) = if let Some(ind) = &m.indoor {
                let fl_h = pack.floor_height(&ind.s, &ind.f).unwrap_or(2048.0);
                (
                    fl_h - ind.y,
                    ind.x,
                    Some(ind.s.clone()),
                    Some(ind.f.clone()),
                )
            } else {
                (m.pos[0], m.pos[1], None, None)
            };
            markers.push(RadarMarkerBrief {
                id: m.id.clone(),
                item_id: m.item_id.clone(),
                name: proximity_hud::format_hud_marker_name(m),
                region: m.resolved_region.clone(),
                lat,
                lng,
                scene_id,
                floor_id,
                elevation_level: elev.level,
                elevation_short_label: elev.short_label,
                passwords: m.passwords.clone(),
                is_deferred: progress.deferred.contains_key(&m.id),
            });
        }
    }

    RadarDataUpdatePayload {
        rotate_with_heading: cfg.radar_rotate_with_heading,
        zoom: cfg.radar_zoom,
        opacity: cfg.radar_opacity,
        show_player_trail: cfg.show_player_trail,
        trail_window_minutes: cfg.trail_window_minutes,
        show_elevation_badges: cfg.show_elevation_badges,
        map_width: pack.map_width,
        map_height: pack.map_height,
        pack_revision: pack_rev,
        floors,
        sewer_entries,
        markers,
    }
}

fn emit_radar_data_snapshot(app: &AppHandle) {
    let state = app.state::<AppState>();
    if !state.radar_visible.load(Ordering::Relaxed) {
        state.radar_data_dirty.store(true, Ordering::Release);
        return;
    }
    state.radar_data_dirty.store(false, Ordering::Release);
    let payload = build_radar_data_payload(&state);
    let _ = app.emit_to("radar", "radar-data-updated", payload);
}

fn flush_radar_data_if_dirty(app: &AppHandle) {
    let state = app.state::<AppState>();
    if state.radar_data_dirty.swap(false, Ordering::AcqRel) {
        let payload = build_radar_data_payload(&state);
        let _ = app.emit_to("radar", "radar-data-updated", payload);
    }
}

fn emit_radar_display_settings(app: &AppHandle, cfg: &AppConfig) {
    let state = app.state::<AppState>();
    let payload = RadarDisplaySettingsPayload {
        rotate_with_heading: cfg.radar_rotate_with_heading,
        zoom: cfg.radar_zoom,
        opacity: cfg.radar_opacity,
        show_player_trail: cfg.show_player_trail,
        trail_window_minutes: cfg.trail_window_minutes,
        show_elevation_badges: cfg.show_elevation_badges,
    };
    if state.radar_visible.load(Ordering::Relaxed) {
        let _ = app.emit_to("radar", "radar-settings-updated", payload);
    } else {
        // Still push lightweight ~130-byte settings so radar is already synced before reveal
        let _ = app.emit_to("radar", "radar-settings-updated", payload);
    }
}

fn resolve_and_emit_navigation_state(app: &AppHandle, force_emit: bool) -> NavigationStatePayload {
    let state = app.state::<AppState>();

    // Zero-allocation 8 Hz fast-path when no target is pinned and last emitted state is already inactive
    if !force_emit {
        let has_pin = state
            .navigation
            .lock()
            .map(|n| n.pinned_id().is_some())
            .unwrap_or(true);
        if !has_pin {
            let last_active = state
                .last_nav_emitted
                .lock()
                .map(|l| l.active)
                .unwrap_or(true);
            if !last_active {
                return NavigationStatePayload::inactive();
            }
        }
    }

    let avail_status = state
        .availability
        .lock()
        .map(|a| a.status_str())
        .unwrap_or("idle");
    let in_room = avail_status == "in_room";
    let pose_opt = state
        .tracker
        .lock()
        .ok()
        .and_then(|tr| tr.latest_hud_pose(in_room));
    let pack_opt = state.pack.lock().ok().and_then(|g| g.clone());

    let next_nav = match pack_opt.as_ref() {
        Some(pack) => {
            let Ok(progress_guard) = state.progress.lock() else {
                return NavigationStatePayload::inactive();
            };
            let Ok(mut nav_guard) = state.navigation.lock() else {
                return NavigationStatePayload::inactive();
            };
            nav_guard.resolve(pose_opt.as_ref(), pack, &progress_guard)
        }
        None => NavigationStatePayload::inactive(),
    };

    let changed = if let Ok(mut last) = state.last_nav_emitted.lock() {
        if *last != next_nav {
            *last = next_nav.clone();
            true
        } else {
            false
        }
    } else {
        true
    };

    if changed || force_emit {
        let _ = app.emit_to("main", "navigation-state-updated", next_nav.clone());
        if force_emit || state.radar_visible.load(Ordering::Relaxed) {
            let _ = app.emit_to("radar", "navigation-state-updated", next_nav.clone());
        }
    }
    next_nav
}

fn resolve_current_hud_geometry(
    hud_win: &tauri::WebviewWindow,
    state: &AppState,
    override_visible_height: Option<u32>,
) -> (HudGeometry, WindowRect) {
    let vis_h = override_visible_height
        .unwrap_or_else(|| state.hud_visible_height.load(Ordering::Relaxed) as u32)
        .max(64);
    let (saved_bounds, saved_pill_pos, collapse_mode) = state
        .config
        .lock()
        .map(|c| (c.hud_bounds.clone(), c.pill_position, c.collapse_mode.clone()))
        .unwrap_or((None, None, "radar".to_string()));

    if let Some(b) = saved_bounds {
        return compute_hud_geometry_clamped(hud_win, state, b.x, b.y, b.width, b.height, vis_h);
    }

    // When collapsed mode is Floating Minimap ("radar"), auto-stack HUD directly beneath radar
    // (10px vertical gap, right-aligned) so the two overlays never collide by default.
    if collapse_mode == "radar" {
        if let Some(radar_win) = hud_win.app_handle().get_webview_window("radar") {
            let (rg, _) = resolve_current_radar_geometry(&radar_win, state);
            let default_x = rg.x + rg.width as i32 - HUD_DEFAULT_WIDTH as i32;
            let default_y = rg.y + rg.height as i32 + 10;
            return compute_hud_geometry_clamped(
                hud_win,
                state,
                default_x,
                default_y,
                HUD_DEFAULT_WIDTH,
                HUD_DEFAULT_MAX_HEIGHT,
                vis_h,
            );
        }
    }

    // Default dock for floating orb mode: directly beneath the orb on the right edge
    let scale = hud_win
        .primary_monitor()
        .ok()
        .flatten()
        .map(|m| m.scale_factor())
        .unwrap_or_else(|| hud_win.scale_factor().unwrap_or(1.0))
        .max(0.5);
    let (pill_x_phys, pill_y_phys) = if let Some([px, py]) = saved_pill_pos {
        if px > -20000 && py > -20000 {
            (px, py)
        } else {
            (0, 0)
        }
    } else if let Ok(Some(mon)) = hud_win.primary_monitor() {
        let mp = mon.position();
        let ms = mon.size();
        let mx = (64.0 * scale).round() as i32;
        let my = (96.0 * scale).round() as i32;
        ((mp.x + ms.width as i32 - mx).max(mp.x), mp.y + my)
    } else {
        (1600, 96)
    };

    let pill_right_log = ((pill_x_phys as f64) / scale).round() as i32 + 44;
    let pill_bottom_log = ((pill_y_phys as f64) / scale).round() as i32 + 44;
    let default_x = pill_right_log - HUD_DEFAULT_WIDTH as i32;
    let default_y = pill_bottom_log + 10;

    compute_hud_geometry_clamped(
        hud_win,
        state,
        default_x,
        default_y,
        HUD_DEFAULT_WIDTH,
        HUD_DEFAULT_MAX_HEIGHT,
        vis_h,
    )
}

fn set_and_emit_hud_hotkey_warning(app: &AppHandle, next: Option<String>) {
    let state = app.state::<AppState>();
    let changed = if let Ok(mut guard) = state.hud_hotkey_warning.lock() {
        if *guard != next {
            *guard = next.clone();
            true
        } else {
            false
        }
    } else {
        false
    };
    if changed {
        let _ = app.emit_to("main", "hud-hotkey-warning-changed", next);
    }
}

fn probe_and_emit_hud_hotkey_warning(app: &AppHandle, cfg: &AppConfig) {
    let next = if cfg.hud_hotkey_enabled {
        let state = app.state::<AppState>();
        let report = if let Ok(hk) = state.hotkeys.lock() {
            hk.as_ref().map(|ctrl| {
                ctrl.probe_hud_hotkeys(&cfg.hud_hotkey_modifier, cfg.hud_max_items as usize)
            })
        } else {
            None
        };
        report.and_then(|rep| {
            format_hud_hotkey_warning(&cfg.hud_hotkey_modifier, &rep.failed_slots, rep.undo_failed)
        })
    } else {
        None
    };
    set_and_emit_hud_hotkey_warning(app, next);
}

fn sync_hud_window_and_hotkeys(app: &AppHandle, force_window_sync: bool) {
    let nav_state = resolve_and_emit_navigation_state(app, false);
    let state = app.state::<AppState>();
    let is_pill = state.mini_pill_mode.lock().map(|g| *g).unwrap_or(false);
    let main_hwnd_raw = state.main_hwnd.load(Ordering::Relaxed);
    let (main_visible, _) = query_main_window_visibility_and_rect(main_hwnd_raw);
    let avail_status = state
        .availability
        .lock()
        .map(|a| a.status_str())
        .unwrap_or("idle");
    let in_room = avail_status == "in_room";

    // Zero-allocation fast-skip when HUD cannot be shown and is already hidden
    let (hud_enabled, live_track, dual_screen) = state
        .config
        .lock()
        .map(|c| (c.hud_enabled, c.live_track_player, c.hud_always_show_dual_screen))
        .unwrap_or((true, true, false));
    let allow_visible = !state.selftest_mode
        && hud_enabled
        && live_track
        && (is_pill || !main_visible || dual_screen)
        && (avail_status == "tracking" || avail_status == "in_room");

    if !allow_visible && !force_window_sync && !state.hud_visible.load(Ordering::Relaxed) {
        let has_undo = state
            .proximity_hud
            .lock()
            .map(|e| e.has_active_undo(now_epoch_ms()))
            .unwrap_or(false);
        if !has_undo {
            return;
        }
    }

    let cfg = state.config.lock().map(|c| c.clone()).unwrap_or_default();
    let now = now_epoch_ms();

    // Fast path: when HUD cannot be shown, skip locking pack/progress/tracker entirely (zero clones!)
    let (mut payload, mut should_emit) = if !allow_visible {
        let Ok(mut engine) = state.proximity_hud.lock() else {
            return;
        };
        engine.evaluate_hidden(&cfg, now)
    } else {
        let pose_opt = state
            .tracker
            .lock()
            .ok()
            .and_then(|tr| tr.latest_hud_pose(in_room));
        let pack_opt = state.pack.lock().ok().and_then(|g| g.clone());
        match pack_opt.as_ref() {
            Some(pack) => {
                // Strict lock order: `progress` -> `proximity_hud` (borrows ProgressStore with zero clones)
                let Ok(progress_guard) = state.progress.lock() else {
                    return;
                };
                let Ok(mut engine) = state.proximity_hud.lock() else {
                    return;
                };
                engine.evaluate_with_navigation(
                    pose_opt.as_ref(),
                    pack,
                    &progress_guard,
                    &cfg,
                    if nav_state.active { Some(&nav_state) } else { None },
                    true,
                    now,
                )
            }
            None => {
                let Ok(mut engine) = state.proximity_hud.lock() else {
                    return;
                };
                engine.evaluate_hidden(&cfg, now)
            }
        }
    };

    let active_slots = if payload.visible && cfg.hud_hotkey_enabled {
        let pin_slot = payload
            .pinned
            .as_ref()
            .and_then(|p| p.slot_index)
            .map(|_| 1)
            .unwrap_or(0);
        pin_slot + payload.items.len()
    } else {
        0
    };
    let undo_active = payload.visible && cfg.hud_hotkey_enabled && payload.undo.is_some();
    let hk_report = if let Ok(hk) = state.hotkeys.lock() {
        hk.as_ref()
            .map(|ctrl| ctrl.sync_hud_hotkeys(&cfg.hud_hotkey_modifier, active_slots, undo_active))
            .unwrap_or_default()
    } else {
        HudHotkeySyncReport::default()
    };

    if let Ok(mut engine) = state.proximity_hud.lock() {
        if engine.apply_hotkey_conflicts(hk_report.failed_slots.clone(), hk_report.undo_failed) {
            should_emit = true;
            payload = engine.current_snapshot();
        }
    }

    if !hk_report.failed_slots.is_empty() || hk_report.undo_failed {
        let warn = format_hud_hotkey_warning(
            &cfg.hud_hotkey_modifier,
            &hk_report.failed_slots,
            hk_report.undo_failed,
        );
        set_and_emit_hud_hotkey_warning(app, warn);
    } else if undo_active && hk_report.undo_registered && active_slots >= cfg.hud_max_items as usize {
        set_and_emit_hud_hotkey_warning(app, None);
    }

    let prev_vis = state.hud_visible.swap(payload.visible, Ordering::SeqCst);
    let vis_changed = prev_vis != payload.visible;

    if payload.visible {
        if should_emit || vis_changed || force_window_sync {
            let _ = app.emit_to("hud", "proximity-hud-updated", payload.clone());
        }
        if vis_changed || force_window_sync {
            let interactive = query_pill_should_be_interactive();
            let want_ct = !interactive;
            state.hud_click_through.store(want_ct, Ordering::SeqCst);
            let _ = app.emit_to("hud", "hud-interactive-changed", interactive);
            let app_c = app.clone();
            let aot = cfg.always_on_top;
            let _ = app.run_on_main_thread(move || {
                let st = app_c.state::<AppState>();
                if !st.hud_visible.load(Ordering::Relaxed) {
                    return;
                }
                if let Some(hud_win) = app_c.get_webview_window("hud") {
                    let (_, phys_rect) = resolve_current_hud_geometry(&hud_win, &st, None);
                    disable_dwm_transitions(&hud_win);
                    apply_hud_window_rect_no_activate(&hud_win, &phys_rect, aot);
                    show_hud_window_no_activate(&hud_win, want_ct, aot);
                }
            });
        }
    } else if vis_changed || force_window_sync {
        let _ = app.emit_to("hud", "proximity-hud-updated", payload);
        let app_c = app.clone();
        let _ = app.run_on_main_thread(move || {
            if let Some(hud_win) = app_c.get_webview_window("hud") {
                if hud_win.is_visible().unwrap_or(false) {
                    hide_hud_window_cleanly(&hud_win);
                }
            }
        });
    }
}

fn handle_progress_mutated_for_navigation(app: &AppHandle, newly_deferred_id: Option<&str>) {
    let state = app.state::<AppState>();
    let cfg = state.config.lock().map(|c| c.clone()).unwrap_or_default();
    let avail_status = state
        .availability
        .lock()
        .map(|a| a.status_str())
        .unwrap_or("idle");
    let in_room = avail_status == "in_room";
    let pose_opt = state
        .tracker
        .lock()
        .ok()
        .and_then(|tr| tr.latest_hud_pose(in_room));
    let pack_opt = state.pack.lock().ok().and_then(|g| g.clone());
    if let Some(pack) = pack_opt.as_ref() {
        if let Ok(progress_guard) = state.progress.lock() {
            if let Ok(mut nav_guard) = state.navigation.lock() {
                let _ = nav_guard.on_progress_mutated_with_context(
                    pose_opt.as_ref(),
                    pack,
                    &progress_guard,
                    &cfg,
                    newly_deferred_id,
                );
            }
        }
    }
}

fn perform_hud_quick_mark_marker(
    app: &AppHandle,
    marker_id: &str,
) -> Result<ProgressSummary, String> {
    let state = app.state::<AppState>();
    let marker_opt = state
        .pack
        .lock()
        .ok()
        .and_then(|g| g.as_ref().and_then(|p| p.marker_by_id(marker_id).cloned()));

    let (summary, elev_pair) = {
        let mut store = state
            .progress
            .lock()
            .map_err(|_| "进度锁获取失败".to_string())?;
        let elev = marker_opt
            .as_ref()
            .map(|m| resolve_marker_elevation(m, &store.elevation_overrides));
        store.set_collected(&[marker_id.to_string()], true, None);
        save_progress(&state.data_dir, &store)?;
        (store.to_summary(), elev)
    };

    if let (Some(marker), Some(elev)) = (marker_opt, elev_pair) {
        if let Ok(mut engine) = state.proximity_hud.lock() {
            engine.record_quick_mark(&marker, &elev.level, &elev.short_label, now_epoch_ms());
        }
    }

    handle_progress_mutated_for_navigation(app, None);
    let _ = app.emit_to("main", "progress-synced", summary.clone());
    emit_radar_data_snapshot(app);
    sync_hud_window_and_hotkeys(app, false);

    // Guarantee undo bar expires and unregisters Alt+X promptly after 5 seconds even if stationary/occluded
    let app_timer = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(
            proximity_hud::UNDO_TTL_MS + 80,
        ))
        .await;
        sync_hud_window_and_hotkeys(&app_timer, false);
    });

    Ok(summary)
}

fn perform_hud_quick_mark_slot(app: &AppHandle, slot_index: usize) {
    let state = app.state::<AppState>();
    let marker_id = state
        .proximity_hud
        .lock()
        .ok()
        .and_then(|engine| engine.slot_marker_id(slot_index));
    if let Some(id) = marker_id {
        let _ = perform_hud_quick_mark_marker(app, &id);
    }
}

fn perform_hud_quick_undo(app: &AppHandle) -> Result<Option<ProgressSummary>, String> {
    let state = app.state::<AppState>();
    let undone_id = state
        .proximity_hud
        .lock()
        .ok()
        .and_then(|mut engine| engine.consume_quick_undo(now_epoch_ms()));
    let Some(marker_id) = undone_id else {
        return Ok(None);
    };

    let summary = {
        let mut store = state
            .progress
            .lock()
            .map_err(|_| "进度锁获取失败".to_string())?;
        store.set_collected(&[marker_id], false, None);
        save_progress(&state.data_dir, &store)?;
        store.to_summary()
    };

    let _ = app.emit_to("main", "progress-synced", summary.clone());
    emit_radar_data_snapshot(app);
    sync_hud_window_and_hotkeys(app, false);
    Ok(Some(summary))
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
    let (was_max, opacity, dual_screen) = state
        .config
        .lock()
        .ok()
        .map(|cfg| (cfg.was_maximized, cfg.window_opacity, cfg.hud_always_show_dual_screen))
        .unwrap_or((true, 0.96, false));

    if let Ok(mut g) = state.mini_pill_mode.lock() {
        *g = false;
    }
    hide_collapsed_overlay_windows(app, state, false);
    if !dual_screen {
        state.hud_visible.store(false, Ordering::SeqCst);
        if let Some(hud_win) = app.get_webview_window("hud") {
            if hud_win.is_visible().unwrap_or(false) {
                hide_hud_window_cleanly(&hud_win);
            }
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

fn emit_player_pose_targeted(
    app: &AppHandle,
    payload: PlayerPosePayload,
    to_main: bool,
    to_radar: bool,
) {
    match (to_main, to_radar) {
        (true, true) => {
            let _ = app.emit_to("main", "player-pose-updated", payload.clone());
            let _ = app.emit_to("radar", "player-pose-updated", payload);
        }
        (true, false) => {
            let _ = app.emit_to("main", "player-pose-updated", payload);
        }
        (false, true) => {
            let _ = app.emit_to("radar", "player-pose-updated", payload);
        }
        (false, false) => {}
    }
}

fn emit_player_pose_snapshot_for_targets(app: &AppHandle, to_main: bool, to_radar: bool) {
    if !to_main && !to_radar {
        return;
    }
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
        emit_player_pose_targeted(app, payload, to_main, to_radar);
    }
}

fn emit_player_pose_snapshot(app: &AppHandle) {
    let state = app.state::<AppState>();
    let radar_awake = state.radar_visible.load(Ordering::Relaxed);
    emit_player_pose_snapshot_for_targets(app, true, radar_awake);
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
        let radar_awake = state.radar_visible.load(Ordering::Relaxed);
        emit_player_pose_targeted(app, payload, true, radar_awake);
    }
}

/// Starts the 60ms lightweight guard that makes the floating pill AND proximity HUD 100% click-through
/// while rotating camera in-game, unlocks them automatically when Alt is held or cursor is shown,
/// and runs a ~1s self-healing watchdog ensuring neither overlay drops off-screen, behind a
/// borderless DX12 game, or out of sync with the main map window.
fn start_pill_clickthrough_guard(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let mut watchdog_ticks: u32 = 0;
        loop {
            let state = app.state::<AppState>();
            if state.selftest_overlay_lock.load(Ordering::Relaxed) {
                tokio::time::sleep(std::time::Duration::from_millis(120)).await;
                continue;
            }
            record_current_external_foreground(&state);
            let is_collapsed = state.mini_pill_mode.lock().map(|g| *g).unwrap_or(false);
            let use_radar = is_radar_collapse_mode(&state);
            let is_pill_active = is_collapsed && !use_radar;
            let is_radar_active =
                (is_collapsed && use_radar) || state.radar_visible.load(Ordering::Relaxed);
            let is_hud = state.hud_visible.load(Ordering::Relaxed);
            if !is_pill_active && !is_radar_active && !is_hud {
                watchdog_ticks = 0;
                tokio::time::sleep(std::time::Duration::from_millis(320)).await;
                continue;
            }

            let interactive = query_pill_should_be_interactive();
            let want_click_through = !interactive;
            let prev_pill_ct = state.pill_click_through.load(Ordering::Relaxed);
            let prev_radar_ct = state.radar_click_through.load(Ordering::Relaxed);
            let prev_hud_ct = state.hud_click_through.load(Ordering::Relaxed);
            let always_on_top = state
                .config
                .lock()
                .map(|c| c.always_on_top)
                .unwrap_or(true);
            let busy = state.transition_busy.load(Ordering::Relaxed);

            let update_pill = is_pill_active && want_click_through != prev_pill_ct;
            let update_radar = is_radar_active && want_click_through != prev_radar_ct;
            let update_hud = is_hud && want_click_through != prev_hud_ct;

            if update_pill || update_radar || update_hud {
                if update_pill {
                    state
                        .pill_click_through
                        .store(want_click_through, Ordering::SeqCst);
                }
                if update_radar {
                    state
                        .radar_click_through
                        .store(want_click_through, Ordering::SeqCst);
                }
                if update_hud {
                    state
                        .hud_click_through
                        .store(want_click_through, Ordering::SeqCst);
                }
                let app_c = app.clone();
                let _ = app.run_on_main_thread(move || {
                    if update_pill {
                        if let Some(pill_win) = app_c.get_webview_window("pill") {
                            configure_pill_window_exstyle(
                                &pill_win,
                                want_click_through,
                                always_on_top,
                            );
                        }
                    }
                    if update_radar {
                        if let Some(radar_win) = app_c.get_webview_window("radar") {
                            configure_hud_window_exstyle(
                                &radar_win,
                                want_click_through,
                                always_on_top,
                            );
                        }
                    }
                    if update_hud {
                        if let Some(hud_win) = app_c.get_webview_window("hud") {
                            configure_hud_window_exstyle(
                                &hud_win,
                                want_click_through,
                                always_on_top,
                            );
                        }
                    }
                });
                if update_pill {
                    let _ = app.emit_to("pill", "pill-interactive-changed", interactive);
                }
                if update_radar {
                    let _ = app.emit_to("radar", "radar-interactive-changed", interactive);
                }
                if update_hud {
                    let _ = app.emit_to("hud", "hud-interactive-changed", interactive);
                }
            }

            watchdog_ticks = watchdog_ticks.wrapping_add(1);
            if !busy && watchdog_ticks % 16 == 0 {
                let app_w = app.clone();
                let _ = app.run_on_main_thread(move || {
                    let st = app_w.state::<AppState>();
                    if st.transition_busy.load(Ordering::Relaxed) {
                        return;
                    }
                    let still_collapsed = st.mini_pill_mode.lock().map(|g| *g).unwrap_or(false);
                    let still_radar_mode = is_radar_collapse_mode(&st);
                    if still_collapsed {
                        // Self-heal broken mutual exclusion if `main` became visible while collapsed flag stayed true
                        if let Some(main_win) = app_w.get_webview_window("main") {
                            if main_win.is_visible().unwrap_or(false)
                                && !main_win.is_minimized().unwrap_or(false)
                            {
                                if let Ok(mut g) = st.mini_pill_mode.lock() {
                                    *g = false;
                                }
                                hide_collapsed_overlay_windows(&app_w, &st, false);
                                let _ = app_w.emit_to("main", "pill-mode-changed", false);
                                return;
                            }
                        }
                        if still_radar_mode {
                            if let Some(pill_win) = app_w.get_webview_window("pill") {
                                if pill_win.is_visible().unwrap_or(false) {
                                    hide_pill_window_cleanly(&pill_win);
                                }
                            }
                            if !st.radar_resizing.load(Ordering::Relaxed) {
                                if let Some(radar_win) = app_w.get_webview_window("radar") {
                                    let visible = radar_win.is_visible().unwrap_or(false);
                                    if !visible {
                                        let (_, phys_rect) =
                                            resolve_current_radar_geometry(&radar_win, &st);
                                        apply_hud_window_rect_no_activate(
                                            &radar_win,
                                            &phys_rect,
                                            always_on_top,
                                        );
                                        show_hud_window_no_activate(
                                            &radar_win,
                                            want_click_through,
                                            always_on_top,
                                        );
                                        st.radar_visible.store(true, Ordering::SeqCst);
                                        let _ = app_w.emit_to("radar", "radar-appear", true);
                                    } else {
                                        configure_hud_window_exstyle(
                                            &radar_win,
                                            want_click_through,
                                            always_on_top,
                                        );
                                    }
                                }
                            }
                        } else {
                            let was_radar = st.radar_visible.swap(false, Ordering::SeqCst);
                            let mut hid_radar = was_radar;
                            if let Some(radar_win) = app_w.get_webview_window("radar") {
                                if radar_win.is_visible().unwrap_or(false) {
                                    hide_hud_window_cleanly(&radar_win);
                                    hid_radar = true;
                                }
                            }
                            if hid_radar {
                                let _ = app_w.emit_to("radar", "radar-hidden", true);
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
                                    show_pill_window_no_activate(
                                        &pill_win,
                                        want_click_through,
                                        always_on_top,
                                    );
                                } else {
                                    configure_pill_window_exstyle(
                                        &pill_win,
                                        want_click_through,
                                        always_on_top,
                                    );
                                }
                            }
                        }
                    }

                    let still_hud = st.hud_visible.load(Ordering::Relaxed);
                    if still_hud && !st.hud_resizing.load(Ordering::Relaxed) {
                        if let Some(hud_win) = app_w.get_webview_window("hud") {
                            let visible = hud_win.is_visible().unwrap_or(false);
                            if !visible {
                                let (_, phys_rect) =
                                    resolve_current_hud_geometry(&hud_win, &st, None);
                                apply_hud_window_rect_no_activate(
                                    &hud_win,
                                    &phys_rect,
                                    always_on_top,
                                );
                                show_hud_window_no_activate(
                                    &hud_win,
                                    want_click_through,
                                    always_on_top,
                                );
                            } else {
                                configure_hud_window_exstyle(
                                    &hud_win,
                                    want_click_through,
                                    always_on_top,
                                );
                            }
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
        let state = app.state::<AppState>();
        if state.radar_visible.load(Ordering::Relaxed) {
            let _ = app.emit_to("main", "tracking-availability-changed", payload.clone());
            let _ = app.emit_to("radar", "tracking-availability-changed", payload);
        } else {
            let _ = app.emit_to("main", "tracking-availability-changed", payload);
        }
    }
}

fn lookup_roi_calibration_for_dims(
    state: &AppState,
    w: u32,
    h: u32,
) -> Option<MinimapRoiCalibration> {
    let bucket = aspect_bucket_key(w, h);
    if let Ok(cfg) = state.config.lock() {
        if let Some(cal) = cfg.minimap_roi_profiles.get(&bucket).filter(|c| c.is_valid()) {
            return Some(cal.sanitized());
        }
    }
    if let Ok(auto_map) = state.runtime_auto_roi.lock() {
        if let Some(cal) = auto_map.get(&bucket).filter(|c| c.is_valid()) {
            return Some(cal.sanitized());
        }
    }
    None
}

fn resolve_calibrated_roi_spec(
    state: &AppState,
    client: ScreenRect,
) -> (MinimapRoiSpec, MinimapRoiCalibration, &'static str, String) {
    let bucket = aspect_bucket_key(client.w, client.h);
    if let Ok(cfg) = state.config.lock() {
        if let Some(cal) = cfg
            .minimap_roi_profiles
            .get(&bucket)
            .filter(|c| c.is_valid())
        {
            let clean = cal.sanitized();
            let src = if clean.manual { "manual" } else { "auto" };
            let spec = compute_minimap_roi_spec_with_calibration(client, Some(&clean));
            return (spec, clean, src, bucket);
        }
    }
    if let Ok(rt) = state.runtime_auto_roi.lock() {
        if let Some(cal) = rt.get(&bucket).filter(|c| c.is_valid()) {
            let clean = cal.sanitized();
            let spec = compute_minimap_roi_spec_with_calibration(client, Some(&clean));
            return (spec, clean, "auto", bucket);
        }
    }
    let def_cal = compute_default_roi_calibration(client);
    let spec = compute_minimap_roi_spec_with_calibration(client, None);
    (spec, def_cal, "default", bucket)
}

#[allow(clippy::too_many_arguments)]
fn update_diagnostic_state(
    state: &AppState,
    capture_backend_cfg: &str,
    active_backend: EffectiveCaptureBackend,
    fallback_reason: Option<String>,
    hdr_info: wgc_capture::MonitorHdrInfo,
    game_title: Option<String>,
    client_rect: Option<ScreenRect>,
    roi_source: &str,
    active_roi: Option<MinimapRoiCalibration>,
    stage: &str,
    confidence: f32,
    capture_ms: f32,
    match_ms: f32,
    north_up: Option<bool>,
    target_kind: &str,
) {
    let (cw, ch, bucket) = match client_rect {
        Some(rc) if rc.w > 0 && rc.h > 0 => (rc.w, rc.h, aspect_bucket_key(rc.w, rc.h)),
        _ => (0, 0, "16:9".to_string()),
    };
    let caps = wgc_capture::query_wgc_capabilities();
    let now = now_epoch_ms();
    let backend_str = active_backend.as_str();
    if let Ok(mut diag) = state.diagnostic.lock() {
        let stage_meta_changed = diag.stage != stage
            || diag.active_backend != backend_str
            || diag.hdr_enabled != hdr_info.hdr_enabled
            || diag.aspect_bucket != bucket
            || diag.stage_detail.is_empty();
        if stage_meta_changed {
            let (stage_label, stage_detail) =
                stage_label_and_detail(stage, backend_str, hdr_info.hdr_enabled, &bucket);
            diag.stage = stage.to_string();
            diag.stage_label = stage_label.to_string();
            diag.stage_detail = stage_detail;
        }
        if diag.capture_backend_config != capture_backend_cfg {
            diag.capture_backend_config = capture_backend_cfg.to_string();
        }
        if diag.active_backend != backend_str {
            diag.active_backend = backend_str.to_string();
        }
        diag.auto_fallback_reason = fallback_reason;
        diag.hdr_supported = hdr_info.hdr_supported;
        diag.hdr_enabled = hdr_info.hdr_enabled;
        diag.sdr_white_nits = hdr_info.sdr_white_nits;
        diag.wgc_supported = caps.supported;
        diag.wgc_borderless_supported = caps.borderless_supported;
        diag.game_detected = game_title.is_some();
        diag.game_title = game_title;
        diag.client_width = cw;
        diag.client_height = ch;
        if diag.aspect_bucket != bucket {
            diag.aspect_bucket = bucket;
        }
        if diag.roi_source != roi_source {
            diag.roi_source = roi_source.to_string();
        }
        if let Some(cal) = active_roi {
            diag.active_roi = cal;
        }
        diag.confidence = confidence;
        diag.capture_ms = capture_ms;
        diag.match_ms = match_ms;
        diag.north_up = north_up;
        if diag.target_kind != target_kind {
            diag.target_kind = target_kind.to_string();
        }
        diag.updated_at_ms = now;
    }
}

/// Dedicated low-priority (`THREAD_PRIORITY_BELOW_NORMAL`) adaptive minimap tracker thread.
/// - Gear 1 (Locked): 125ms (8 Hz) local ZNCC (< 0.35ms CPU) for smooth multi-loop circular trails.
/// - Gear 2 (Unlocked / Unmapped Room): 750ms -> 1400ms throttled global search + static-frame skip.
/// - Gear 3 (Occluded / Companion Open under GDI / Game Minimized): 0ms image capture & 0 IPC wakeups.
/// - Unified GDI/WGC capture with automatic Win11 HDR tone-mapping, GDI anomaly failover, and
///   low-frequency non-16:9 wide-region auto-adaptation.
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
            let mut wide_probe_buf: Option<image::RgbaImage> = None;
            let mut gdi_flat_streak = 0u32;
            let mut non_16_9_miss_streak = 0u32;
            let mut last_wide_probe_ms = 0u64;

            loop {
                let tick_res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> u64 {
                    let state = app.state::<AppState>();
                    if state.selftest_mode || state.transition_busy.load(Ordering::Relaxed) {
                        return 320;
                    }

                    let (live_track, window_minutes, capture_backend_cfg) = state
                        .config
                        .lock()
                        .map(|c| {
                            (
                                c.live_track_player,
                                c.trail_window_minutes,
                                c.capture_backend.clone(),
                            )
                        })
                        .unwrap_or((true, 10, "auto".to_string()));
                    if !live_track {
                        wgc_capture::release_thread_wgc_session();
                        let chg = state.availability.lock().ok().and_then(|mut a| a.on_idle());
                        emit_availability_if_changed(&app, chg);
                        sync_hud_window_and_hotkeys(&app, false);
                        let hdr_info = screen_capture::cached_monitor_hdr_info(
                            screen_capture::primary_desktop_rect().unwrap_or(ScreenRect {
                                x: 0,
                                y: 0,
                                w: 1920,
                                h: 1080,
                            }),
                        );
                        update_diagnostic_state(
                            &state,
                            &capture_backend_cfg,
                            EffectiveCaptureBackend::Gdi,
                            None,
                            hdr_info,
                            None,
                            None,
                            "default",
                            None,
                            "idle",
                            0.0,
                            0.0,
                            0.0,
                            None,
                            "none",
                        );
                        return 350;
                    }

                    let idx_opt = state.vision_index.lock().ok().and_then(|g| g.clone());
                    let Some(idx) = idx_opt else {
                        let hdr_info = screen_capture::cached_monitor_hdr_info(
                            screen_capture::primary_desktop_rect().unwrap_or(ScreenRect {
                                x: 0,
                                y: 0,
                                w: 1920,
                                h: 1080,
                            }),
                        );
                        update_diagnostic_state(
                            &state,
                            &capture_backend_cfg,
                            EffectiveCaptureBackend::Gdi,
                            None,
                            hdr_info,
                            None,
                            None,
                            "default",
                            None,
                            "index_building",
                            0.0,
                            0.0,
                            0.0,
                            None,
                            "none",
                        );
                        return 350;
                    };

                    let main_hwnd_raw = state.main_hwnd.load(Ordering::Relaxed);
                    let (main_visible, own_main_rect) =
                        query_main_window_visibility_and_rect(main_hwnd_raw);
                    let is_pill = state.mini_pill_mode.lock().map(|g| *g).unwrap_or(false);

                    let detected_opt = inspect_game_window(own_main_rect, |w, h| {
                        lookup_roi_calibration_for_dims(&state, w, h)
                    });

                    let Some(game) = detected_opt else {
                        wgc_capture::release_thread_wgc_session();
                        if let Ok(mut tr) = state.tracker.lock() {
                            tr.mark_occluded_gap();
                        }
                        // `inspect_game_window` already checked all game windows (including minimized ones)
                        let chg = state.availability.lock().ok().and_then(|mut a| a.on_idle());
                        emit_availability_if_changed(&app, chg);
                        let desk = screen_capture::primary_desktop_rect().unwrap_or(ScreenRect {
                            x: 0,
                            y: 0,
                            w: 1920,
                            h: 1080,
                        });
                        let dec = resolve_capture_decision(
                            &capture_backend_cfg,
                            desk,
                            state.gdi_anomaly_fallback.load(Ordering::Relaxed),
                        );
                        update_diagnostic_state(
                            &state,
                            &capture_backend_cfg,
                            dec.backend,
                            dec.fallback_reason,
                            dec.hdr_info,
                            None,
                            None,
                            "default",
                            None,
                            "no_game",
                            0.0,
                            0.0,
                            0.0,
                            None,
                            "none",
                        );
                        local_miss_streak = 0;
                        pending_miss_streak = 0;
                        static_skip_count = 0;
                        last_unmatched_sig = None;
                        gdi_flat_streak = 0;
                        non_16_9_miss_streak = 0;
                        sync_hud_window_and_hotkeys(&app, false);
                        return 380;
                    };

                    if let Ok(mut g) = state.last_game_client_rect.lock() {
                        *g = Some(game.client_rect);
                    }
                    let (spec, active_roi, roi_source, aspect_bucket) =
                        resolve_calibrated_roi_spec(&state, game.client_rect);
                    let gdi_fallback_flag = state.gdi_anomaly_fallback.load(Ordering::Relaxed);
                    let decision = resolve_capture_decision(
                        &capture_backend_cfg,
                        game.client_rect,
                        gdi_fallback_flag,
                    );

                    // Under GDI, covering the minimap with our own main window or another window must pause capture.
                    // Under WGC, capturing the game HWND directly sees through overlapping companion windows!
                    if game.is_iconic || (!decision.backend.is_wgc() && game.occluded_by_other) {
                        if game.is_iconic {
                            wgc_capture::release_thread_wgc_session();
                        }
                        if let Ok(mut tr) = state.tracker.lock() {
                            tr.mark_occluded_gap();
                        }
                        update_diagnostic_state(
                            &state,
                            &capture_backend_cfg,
                            decision.backend,
                            decision.fallback_reason,
                            decision.hdr_info,
                            Some(game.title.clone()),
                            Some(game.client_rect),
                            roi_source,
                            Some(active_roi),
                            "occluded_other",
                            0.0,
                            0.0,
                            0.0,
                            None,
                            "none",
                        );
                        local_miss_streak = 0;
                        pending_miss_streak = 0;
                        static_skip_count = 0;
                        last_unmatched_sig = None;
                        sync_hud_window_and_hotkeys(&app, false);
                        return 380;
                    }

                    if !decision.backend.is_wgc() && game.occluded_by_self {
                        if let Ok(mut tr) = state.tracker.lock() {
                            tr.mark_occluded_gap();
                        }
                        let is_unavail = state
                            .availability
                            .lock()
                            .map(|a| a.is_unavailable())
                            .unwrap_or(false);
                        if is_unavail && game.is_fallback_fg {
                            if let Ok(mut g) = state.last_game_client_rect.lock() {
                                *g = None;
                            }
                            let chg = state.availability.lock().ok().and_then(|mut a| a.on_idle());
                            emit_availability_if_changed(&app, chg);
                        }
                        update_diagnostic_state(
                            &state,
                            &capture_backend_cfg,
                            decision.backend,
                            decision.fallback_reason,
                            decision.hdr_info,
                            Some(game.title.clone()),
                            Some(game.client_rect),
                            roi_source,
                            Some(active_roi),
                            "occluded_self",
                            0.0,
                            0.0,
                            0.0,
                            None,
                            "none",
                        );
                        local_miss_streak = 0;
                        pending_miss_streak = 0;
                        static_skip_count = 0;
                        last_unmatched_sig = None;
                        sync_hud_window_and_hotkeys(&app, false);
                        return 320;
                    }

                    let cap_t0 = std::time::Instant::now();
                    let cap_res = capture_game_rect_rgba_unified(
                        Some(game.hwnd),
                        spec.capture_rect,
                        &decision,
                        &mut capture_buf,
                    );
                    let capture_ms = cap_t0.elapsed().as_secs_f32() * 1000.0;
                    let Ok((eff_backend, eff_fallback_reason)) = cap_res else {
                        update_diagnostic_state(
                            &state,
                            &capture_backend_cfg,
                            decision.backend,
                            decision.fallback_reason,
                            decision.hdr_info,
                            Some(game.title.clone()),
                            Some(game.client_rect),
                            roi_source,
                            Some(active_roi),
                            "capture_error",
                            0.0,
                            capture_ms,
                            0.0,
                            None,
                            "none",
                        );
                        return 280;
                    };
                    let Some(crop_rgba) = capture_buf.as_ref() else {
                        return 280;
                    };

                    // Auto-failover from GDI to WGC ONLY if GDI yields 8 consecutive degenerate black/white frames
                    // AND a live WGC probe confirms the game window itself actually has non-flat content
                    // (prevents normal black loading screens from permanently switching SDR users onto WGC!).
                    if capture_backend_cfg == "auto" && eff_backend == EffectiveCaptureBackend::Gdi {
                        if is_abnormal_flat_rgba(crop_rgba) {
                            gdi_flat_streak = gdi_flat_streak.saturating_add(1);
                            if gdi_flat_streak >= 8
                                && wgc_capture::query_wgc_capabilities().supported
                            {
                                let mut probe_buf = None;
                                let wgc_sees_real_content = wgc_capture::capture_window_screen_rect_rgba_reuse(
                                    game.hwnd,
                                    spec.capture_rect,
                                    decision.hdr_info,
                                    &mut probe_buf,
                                )
                                .is_ok()
                                    && probe_buf
                                        .as_ref()
                                        .map(|img| !is_abnormal_flat_rgba(img))
                                        .unwrap_or(false);
                                if wgc_sees_real_content {
                                    state.gdi_anomaly_fallback.store(true, Ordering::Relaxed);
                                } else {
                                    // Both GDI and WGC see a flat screen (normal loading screen / fade-to-black)
                                    wgc_capture::release_wgc_session();
                                    gdi_flat_streak = 0;
                                }
                            }
                        } else {
                            gdi_flat_streak = 0;
                        }
                    } else {
                        gdi_flat_streak = 0;
                    }

                    let patch = match extract_hud_minimap_patch(
                        crop_rgba,
                        spec.nominal_cx_local,
                        spec.nominal_cy_local,
                        spec.nominal_r_inner,
                    ) {
                        Ok(p) => {
                            non_16_9_miss_streak = 0;
                            p
                        }
                        Err(rej) if rej.indicates_in_room_hud() => {
                            non_16_9_miss_streak = 0;
                            let chg = state
                                .availability
                                .lock()
                                .ok()
                                .and_then(|mut a| a.on_in_room());
                            emit_availability_if_changed(&app, chg);
                            update_diagnostic_state(
                                &state,
                                &capture_backend_cfg,
                                eff_backend,
                                eff_fallback_reason,
                                decision.hdr_info,
                                Some(game.title.clone()),
                                Some(game.client_rect),
                                roi_source,
                                Some(active_roi),
                                "in_room",
                                0.0,
                                capture_ms,
                                0.0,
                                None,
                                "none",
                            );
                            sync_hud_window_and_hotkeys(&app, false);
                            return 220;
                        }
                        Err(rej) => {
                            // Background low-frequency auto-adaptation for non-16:9 monitors (21:9 / 16:10 / 32:9)
                            // when no manual calibration exists yet and default ROI missed repeatedly.
                            let now_probe = now_epoch_ms();
                            if aspect_bucket != "16:9" && roi_source == "default" {
                                non_16_9_miss_streak = non_16_9_miss_streak.saturating_add(1);
                                if non_16_9_miss_streak >= 4
                                    && now_probe.saturating_sub(last_wide_probe_ms) >= 3000
                                {
                                    last_wide_probe_ms = now_probe;
                                    let wide_rc = compute_wide_minimap_search_rect(game.client_rect);
                                    if capture_game_rect_rgba_unified(
                                        Some(game.hwnd),
                                        wide_rc,
                                        &decision,
                                        &mut wide_probe_buf,
                                    )
                                    .is_ok()
                                    {
                                        if let Some(wide_img) = wide_probe_buf.as_ref() {
                                            if let Some(det) = auto_detect_minimap_in_wide_crop(
                                                wide_img,
                                                wide_rc.x,
                                                wide_rc.y,
                                                game.client_rect.x,
                                                game.client_rect.y,
                                                game.client_rect.w,
                                                game.client_rect.h,
                                            ) {
                                                // Verify real map match before caching auto-adapted ROI
                                                let verified = det
                                                    .patch
                                                    .as_ref()
                                                    .map(|p| idx.match_hud_minimap(p, None, false).matched)
                                                    .unwrap_or(false);
                                                if verified {
                                                    let auto_cal = MinimapRoiCalibration {
                                                        cx_ratio: det.cx_ratio,
                                                        cy_ratio: det.cy_ratio,
                                                        r_ratio: det.r_ratio,
                                                        manual: false,
                                                        ref_resolution: format!(
                                                            "{}x{}",
                                                            game.client_rect.w, game.client_rect.h
                                                        ),
                                                    };
                                                    if let Ok(mut rm) = state.runtime_auto_roi.lock() {
                                                        rm.insert(
                                                            aspect_bucket.clone(),
                                                            auto_cal.clone(),
                                                        );
                                                    }
                                                    if let Ok(mut cfg) = state.config.lock() {
                                                        if !cfg
                                                            .minimap_roi_profiles
                                                            .get(&aspect_bucket)
                                                            .map(|c| c.manual)
                                                            .unwrap_or(false)
                                                        {
                                                            cfg.minimap_roi_profiles.insert(
                                                                aspect_bucket.clone(),
                                                                auto_cal,
                                                            );
                                                            let _ = save_config(&state.data_dir, &cfg);
                                                        }
                                                    }
                                                    non_16_9_miss_streak = 0;
                                                    return 80;
                                                }
                                            }
                                        }
                                    }
                                }
                            }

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
                                let mut full_buf = None;
                                let is_mmap = capture_game_rect_rgba_unified(
                                    Some(game.hwnd),
                                    spec.client_rect,
                                    &decision,
                                    &mut full_buf,
                                )
                                .ok()
                                .and_then(|_| full_buf)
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
                            let diag_stage = match rej {
                                HudGateReject::NoCircularBezel => "no_bezel",
                                _ => "no_chevron",
                            };
                            update_diagnostic_state(
                                &state,
                                &capture_backend_cfg,
                                eff_backend,
                                eff_fallback_reason,
                                decision.hdr_info,
                                Some(game.title.clone()),
                                Some(game.client_rect),
                                roi_source,
                                Some(active_roi),
                                diag_stage,
                                0.0,
                                capture_ms,
                                0.0,
                                None,
                                "none",
                            );
                            local_miss_streak = 0;
                            pending_miss_streak = 0;
                            static_skip_count = 0;
                            last_unmatched_sig = None;
                            sync_hud_window_and_hotkeys(&app, false);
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
                        let diag_stage = if match_res.matched {
                            "tracking"
                        } else {
                            "unmatched"
                        };
                        update_diagnostic_state(
                            &state,
                            &capture_backend_cfg,
                            eff_backend,
                            eff_fallback_reason,
                            decision.hdr_info,
                            Some(game.title.clone()),
                            Some(game.client_rect),
                            roi_source,
                            Some(active_roi),
                            diag_stage,
                            match_res.confidence,
                            capture_ms,
                            match_res.elapsed_ms as f32,
                            Some(north_up_confirmed),
                            &match_res.target_kind,
                        );
                        let now = now_epoch_ms();
                        let radar_awake = state.radar_visible.load(Ordering::Relaxed);
                        let ui_awake = (main_visible && !is_pill) || radar_awake;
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
                            emit_player_pose_targeted(
                                &app,
                                payload,
                                main_visible && !is_pill,
                                radar_awake,
                            );
                        }
                    }

                    sync_hud_window_and_hotkeys(&app, false);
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
                        let _ = app.emit_to("main", "center-on-player", p);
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
                                let _ = app.emit_to("main", "viewport-synced", vp_res);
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
            let _ = app.emit_to("main", "viewport-synced", res.clone());
            return Ok(res);
        }
    };

    let capture_backend_cfg = state
        .config
        .lock()
        .map(|c| c.capture_backend.clone())
        .unwrap_or_else(|_| "auto".to_string());
    let gdi_anomaly_flag = state.gdi_anomaly_fallback.load(Ordering::Relaxed);
    let last_client = state.last_game_client_rect.lock().ok().and_then(|g| *g);

    // Check if WGC can capture the game HWND directly (works under HDR & needs zero window hide!)
    let wgc_game_target = tokio::task::spawn_blocking({
        let cfg_mode = capture_backend_cfg.clone();
        move || {
            let game = inspect_game_window(None, |_, _| None)?;
            if game.is_iconic {
                return None;
            }
            let dec = resolve_capture_decision(&cfg_mode, game.client_rect, gdi_anomaly_flag);
            if dec.backend.is_wgc() {
                Some((game.hwnd, game.client_rect, dec))
            } else {
                None
            }
        }
    })
    .await
    .ok()
    .flatten();

    // Try WGC direct window capture first when active (works under HDR & needs zero window hide).
    // Never silently fall back to GDI while our main window is still visible on screen!
    let wgc_shot_opt: Option<image::RgbaImage> = if let Some((hwnd, client_rect, dec)) = wgc_game_target {
        tokio::task::spawn_blocking(move || {
            let mut buf = None;
            capture_game_rect_rgba_unified_opts(Some(hwnd), client_rect, &dec, &mut buf, false).ok()?;
            buf
        })
        .await
        .ok()
        .flatten()
    } else {
        None
    };

    let mut did_hide_main = false;
    let mut did_hide_pill = false;
    let mut was_pill = false;
    let need_hide_for_gdi = hide_window_briefly && wgc_shot_opt.is_none();

    if need_hide_for_gdi {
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
            if let Some(radar_win) = app_c.get_webview_window("radar") {
                if radar_win.is_visible().unwrap_or(false) {
                    hide_hud_window_cleanly(&radar_win);
                    hid_pill = true;
                }
            }
            (hid_main, hid_pill, is_pill)
        })
        .await?;
        did_hide_main = hm;
        did_hide_pill = hp;
        was_pill = wp;
    } else if expand_if_pill {
        was_pill = state.mini_pill_mode.lock().map(|g| *g).unwrap_or(false);
    }

    let shot_res = if let Some(img) = wgc_shot_opt {
        Ok(img)
    } else {
        let need_flush = did_hide_main || did_hide_pill;
        tokio::task::spawn_blocking(move || {
            if need_flush {
                flush_dwm_for_clean_capture();
            }
            let target_rect = detect_game_client_or_desktop_rect(last_client)?;
            capture_rect_rgba(target_rect)
        })
        .await
        .map_err(|e| format!("桌面快照任务异常: {}", e))?
    };

    let should_expand = was_pill && expand_if_pill;
    if need_hide_for_gdi || should_expand {
        let app_c = app.clone();
        let _ = on_main_thread(&app, move || {
            let st = app_c.state::<AppState>();
            let always_on_top = st.config.lock().map(|c| c.always_on_top).unwrap_or(true);
            if should_expand {
                if let Some(pill_win) = app_c.get_webview_window("pill") {
                    if pill_win.is_visible().unwrap_or(false) {
                        save_current_pill_position(&pill_win, &st);
                    }
                }
                if let Some(main_win) = app_c.get_webview_window("main") {
                    show_main_window_cleanly(&app_c, &main_win, &st);
                }
            } else if was_pill && did_hide_pill {
                if is_radar_collapse_mode(&st) {
                    if let Some(radar_win) = app_c.get_webview_window("radar") {
                        let ct = st.radar_click_through.load(Ordering::Relaxed);
                        show_hud_window_no_activate(&radar_win, ct, always_on_top);
                        st.radar_visible.store(true, Ordering::SeqCst);
                        let _ = app_c.emit_to("radar", "radar-appear", true);
                    }
                } else if let Some(pill_win) = app_c.get_webview_window("pill") {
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
            let _ = app.emit_to("main", "pill-mode-changed", false);
            sync_hud_window_and_hotkeys(&app, false);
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
    let _ = app.emit_to("main", "viewport-synced", result.clone());
    Ok(result)
}

fn show_main_window_at_zero_alpha(
    app: &AppHandle,
    main_win: &tauri::WebviewWindow,
    state: &AppState,
) -> (bool, f32) {
    let (was_max, opacity, dual_screen) = state
        .config
        .lock()
        .ok()
        .map(|cfg| (cfg.was_maximized, cfg.window_opacity, cfg.hud_always_show_dual_screen))
        .unwrap_or((true, 0.96, false));

    if let Ok(mut g) = state.mini_pill_mode.lock() {
        *g = false;
    }
    hide_collapsed_overlay_windows(app, state, false);
    if !dual_screen {
        state.hud_visible.store(false, Ordering::SeqCst);
        if let Some(hud_win) = app.get_webview_window("hud") {
            if hud_win.is_visible().unwrap_or(false) {
                hide_hud_window_cleanly(&hud_win);
            }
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

/// Shared collapse implementation (caller must already hold `TransitionGuard`):
/// reveals either Floating Minimap (`radar`) or Floating Orb (`pill`) per `config.collapse_mode`.
async fn collapse_main_to_pill_inner(app: AppHandle) -> Result<bool, String> {
    let state = app.state::<AppState>();
    let use_radar = is_radar_collapse_mode(&state);
    // Start click-through on collapse so overlays never intercept mouse input when returning
    // to 3D gameplay; the 60ms guard immediately unlocks them if a visible cursor remains.
    let init_click_through = true;
    state
        .pill_click_through
        .store(init_click_through, Ordering::SeqCst);
    state
        .radar_click_through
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

    if use_radar {
        flush_radar_data_if_dirty(&app);
        emit_player_pose_snapshot_for_targets(&app, false, true);
        let avail_payload = state
            .availability
            .lock()
            .map(|a| a.payload())
            .unwrap_or_default();
        let _ = app.emit_to("radar", "tracking-availability-changed", avail_payload);
        let _ = resolve_and_emit_navigation_state(&app, true);
    }

    let app_c = app.clone();
    on_main_thread(&app, move || -> Result<(), String> {
        let st = app_c.state::<AppState>();
        let main_win = app_c
            .get_webview_window("main")
            .ok_or_else(|| "主窗口不存在".to_string())?;

        let restore_target = resolve_restore_focus_target(&st);
        if let Ok(mut g) = st.mini_pill_mode.lock() {
            *g = true;
        }
        st.minimized_by_anim.store(false, Ordering::SeqCst);

        // Hand foreground focus back to the game/external window and hide `main` BEFORE
        // revealing the collapsed overlay via SW_SHOWNOACTIVATE so it can never steal focus.
        hide_main_and_restore_focus(&main_win, restore_target);

        if use_radar {
            if let Some(pill_win) = app_c.get_webview_window("pill") {
                if pill_win.is_visible().unwrap_or(false) {
                    hide_pill_window_cleanly(&pill_win);
                }
            }
            if let Some(radar_win) = app_c.get_webview_window("radar") {
                let (_, phys_rect) = resolve_current_radar_geometry(&radar_win, &st);
                disable_dwm_transitions(&radar_win);
                apply_hud_window_rect_no_activate(&radar_win, &phys_rect, always_on_top);
                show_hud_window_no_activate(&radar_win, init_click_through, always_on_top);
                st.radar_visible.store(true, Ordering::SeqCst);
            }
        } else {
            let was_radar = st.radar_visible.swap(false, Ordering::SeqCst);
            let mut hid_radar = was_radar;
            if let Some(radar_win) = app_c.get_webview_window("radar") {
                if radar_win.is_visible().unwrap_or(false) {
                    hide_hud_window_cleanly(&radar_win);
                    hid_radar = true;
                }
            }
            if hid_radar {
                let _ = app_c.emit_to("radar", "radar-hidden", true);
            }
            let pill_win = app_c
                .get_webview_window("pill")
                .ok_or_else(|| "浮球窗口不存在".to_string())?;
            position_pill_window(&pill_win, &st);
            disable_dwm_transitions(&pill_win);
            show_pill_window_no_activate(&pill_win, init_click_through, always_on_top);
        }

        if let Some(target) = restore_target {
            if is_own_or_empty_foreground() {
                let _ = restore_focus_to_hwnd(target);
            }
        }
        Ok(())
    })
    .await??;

    if use_radar {
        let _ = app.emit_to("radar", "radar-interactive-changed", false);
        let _ = app.emit_to("radar", "radar-appear", true);
    } else {
        let _ = app.emit_to("pill", "pill-interactive-changed", false);
        let _ = app.emit_to("pill", "pill-appear", true);
    }
    let _ = app.emit_to("main", "pill-mode-changed", true);
    emit_window_anim(&app, "idle", was_max, 0);
    sync_hud_window_and_hotkeys(&app, true);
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
        if let Some(radar_win) = app_p.get_webview_window("radar") {
            if radar_win.is_visible().unwrap_or(false) {
                if let (Ok(pos), Ok(sz)) = (radar_win.outer_position(), radar_win.outer_size()) {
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
        let capture_backend_cfg = state
            .config
            .lock()
            .map(|c| c.capture_backend.clone())
            .unwrap_or_else(|_| "auto".to_string());
        let gdi_anomaly_flag = state.gdi_anomaly_fallback.load(Ordering::Relaxed);
        let saved_rois = state
            .config
            .lock()
            .map(|c| c.minimap_roi_profiles.clone())
            .unwrap_or_default();
        let runtime_rois = state
            .runtime_auto_roi
            .lock()
            .map(|m| m.clone())
            .unwrap_or_default();

        // Inspect game window & resolve capture backend + calibrated ROI cleanly.
        let (game_running, capture_target) = tokio::task::spawn_blocking(move || {
            let Some(game) = inspect_game_window(None, |w, h| {
                let b = aspect_bucket_key(w, h);
                saved_rois
                    .get(&b)
                    .or_else(|| runtime_rois.get(&b))
                    .filter(|c| c.is_valid())
                    .map(|c| c.sanitized())
            }) else {
                return (find_game_window_hwnd().is_some(), None);
            };
            if game.is_iconic {
                return (true, None);
            }
            let dec = resolve_capture_decision(
                &capture_backend_cfg,
                game.client_rect,
                gdi_anomaly_flag,
            );
            if !dec.backend.is_wgc() && game.occluded_by_other {
                return (true, None);
            }
            let (cal, src, _) = resolve_roi_for_client(game.client_rect, &saved_rois, &runtime_rois);
            let spec = if src == "default" {
                compute_minimap_roi_spec_with_calibration(game.client_rect, None)
            } else {
                compute_minimap_roi_spec_with_calibration(game.client_rect, Some(&cal))
            };
            (true, Some((game.hwnd, spec, dec)))
        })
        .await
        .unwrap_or((false, None));

        if !game_running {
            let chg = state.availability.lock().ok().and_then(|mut a| a.on_idle());
            emit_availability_if_changed(&app, chg);
        } else if let Some((game_hwnd, spec, dec)) = capture_target {
            let client = spec.client_rect;
            let pill_overlaps_minimap = !dec.backend.is_wgc()
                && pill_rect_opt
                    .map(|pr| pr.intersects(&spec.capture_rect))
                    .unwrap_or(false);

            if pill_overlaps_minimap {
                let app_hp = app.clone();
                let _ = on_main_thread(&app, move || {
                    let st = app_hp.state::<AppState>();
                    hide_collapsed_overlay_windows(&app_hp, &st, false);
                })
                .await;
                pill_hidden_already = true;
            }

            let dec_for_hud = dec.clone();
            let hud_eval = tokio::task::spawn_blocking(move || {
                if pill_overlaps_minimap {
                    flush_dwm_brief();
                }
                let mut crop_buf = None;
                capture_game_rect_rgba_unified(
                    Some(game_hwnd),
                    spec.capture_rect,
                    &dec_for_hud,
                    &mut crop_buf,
                )
                .ok()?;
                let crop = crop_buf?;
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
                            let st = app_hp.state::<AppState>();
                            hide_collapsed_overlay_windows(&app_hp, &st, false);
                        })
                        .await;
                        pill_hidden_already = true;
                    }
                    let need_brief_flush = pill_hidden_already && !dec.backend.is_wgc();
                    let dec_for_mmap = dec.clone();
                    let shot_opt = tokio::task::spawn_blocking(move || {
                        if need_brief_flush {
                            flush_dwm_brief();
                        }
                        let mut full_buf = None;
                        capture_game_rect_rgba_unified(
                            Some(game_hwnd),
                            client,
                            &dec_for_mmap,
                            &mut full_buf,
                        )
                        .ok()?;
                        full_buf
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
    let _ = app.emit_to(
        "main",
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
        let _ = app.emit_to("main", "viewport-synced", vp_res);
    }

    let _ = tokio::time::timeout(std::time::Duration::from_millis(140), ack_rx).await;
    if let Ok(mut slot) = state.pending_expand_ack.lock() {
        if slot.as_ref().map(|(s, _)| *s == seq).unwrap_or(false) {
            *slot = None;
        }
    }

    animate_main_window_alpha(&app, 0.0, target_opacity, 90, BEZIER_STANDARD, false).await;
    emit_window_anim(&app, "idle", is_max_now, 0);
    sync_hud_window_and_hotkeys(&app, false);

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
            sync_hud_window_and_hotkeys(&app_clone, false);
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

fn perform_find_nearest_collectible(app: &AppHandle) -> NavigationStatePayload {
    let state = app.state::<AppState>();
    let cfg = state.config.lock().map(|c| c.clone()).unwrap_or_default();
    let avail_status = state
        .availability
        .lock()
        .map(|a| a.payload().status)
        .unwrap_or_else(|_| "idle".to_string());
    let in_room = avail_status == "in_room";
    let pose_opt = state
        .tracker
        .lock()
        .ok()
        .and_then(|tr| tr.latest_hud_pose(in_room));
    let pack_opt = state.pack.lock().ok().and_then(|g| g.clone());

    if let Some(pack) = pack_opt.as_ref() {
        if let Ok(progress_guard) = state.progress.lock() {
            if let Ok(mut nav_guard) = state.navigation.lock() {
                let _ = nav_guard.find_nearest(pose_opt.as_ref(), pack, &progress_guard, &cfg);
            }
        }
    }

    let next_nav = resolve_and_emit_navigation_state(app, true);
    sync_hud_window_and_hotkeys(app, false);
    next_nav
}

fn handle_hotkey_find_nearest(app: &AppHandle) {
    let app_clone = app.clone();
    tauri::async_runtime::spawn(async move {
        let _ = perform_find_nearest_collectible(&app_clone);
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
    let pack = state
        .pack
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|arc| (**arc).clone()));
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
    let hud_hotkey_warning = state
        .hud_hotkey_warning
        .lock()
        .ok()
        .and_then(|g| g.clone());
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
    let navigation_state = state
        .last_nav_emitted
        .lock()
        .map(|n| n.clone())
        .unwrap_or_default();
    let update_status = state
        .update_status
        .lock()
        .map(|u| u.clone())
        .unwrap_or_else(|_| UpdateStatusPayload::idle());
    let pack_update_status = state
        .pack_update_status
        .lock()
        .map(|u| u.clone())
        .unwrap_or_else(|_| {
            PackUpdateStatusPayload::idle(
                read_installed_pack_ref(&state.cache_dir),
                pack.as_ref().map(|p| p.total_markers),
            )
        });

    AppBootstrapPayload {
        config,
        progress,
        pack,
        vision_ready,
        mini_pill_mode,
        hotkey_warning,
        hud_hotkey_warning,
        selftest_mode: state.selftest_mode,
        player_pose,
        tracking_availability,
        navigation_state,
        update_status,
        pack_update_status,
    }
}

fn set_and_emit_pack_update_status(app: &AppHandle, next: PackUpdateStatusPayload) {
    let state = app.state::<AppState>();
    if let Ok(mut guard) = state.pack_update_status.lock() {
        *guard = next.clone();
    }
    let _ = app.emit_to("main", "pack-update-status", next);
}

fn invalidate_cached_vision_index_files(data_dir: &Path) {
    let bin = feature_index_cache_path(data_dir);
    let dense = bin.with_extension("dense");
    let _ = std::fs::remove_file(&bin);
    let _ = std::fs::remove_file(&dense);
}

async fn run_pack_update_check_and_apply(app: AppHandle, silent: bool) -> PackUpdateStatusPayload {
    let state = app.state::<AppState>();
    let (online_mode, has_pack, prev_markers, active_dir_matches_cache) = {
        let cfg = state.config.lock().map(|c| c.clone()).unwrap_or_default();
        let pack_info = state
            .pack
            .lock()
            .ok()
            .and_then(|p| p.as_ref().map(|pk| (pk.total_markers, PathBuf::from(&pk.pack_dir))));
        let matches_cache = pack_info
            .as_ref()
            .map(|(_, dir)| dir == &state.cache_dir)
            .unwrap_or(false);
        (
            cfg.online_cache_mode,
            pack_info.is_some(),
            pack_info.map(|(n, _)| n),
            matches_cache,
        )
    };
    let installed_ref = read_installed_pack_ref(&state.cache_dir);

    // Silent background check never overrides an explicitly chosen offline local pack directory
    // or interrupts first-run setup when no pack is loaded yet.
    if silent && (!online_mode || !has_pack) {
        return state
            .pack_update_status
            .lock()
            .map(|u| u.clone())
            .unwrap_or_else(|_| PackUpdateStatusPayload::idle(installed_ref, prev_markers));
    }

    if state
        .pack_update_busy
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return state
            .pack_update_status
            .lock()
            .map(|u| u.clone())
            .unwrap_or_else(|_| PackUpdateStatusPayload::idle(installed_ref, prev_markers));
    }
    struct PackBusyGuard<'a>(&'a AtomicBool);
    impl Drop for PackBusyGuard<'_> {
        fn drop(&mut self) {
            self.0.store(false, Ordering::SeqCst);
        }
    }
    let _busy_guard = PackBusyGuard(&state.pack_update_busy);

    let mut st = PackUpdateStatusPayload::idle(installed_ref.clone(), prev_markers);
    st.state = "checking".to_string();
    st.stage = Some("正在检测地图数据更新...".to_string());
    set_and_emit_pack_update_status(&app, st.clone());

    let latest_sha = match check_latest_upstream_sha(false).await {
        Ok(sha) => sha,
        Err(err) => {
            st.checked_at_ms = Some(now_epoch_ms());
            if silent {
                st.state = "idle".to_string();
                st.stage = None;
                st.error = None;
            } else {
                st.state = "error".to_string();
                st.stage = None;
                st.error = Some(err);
            }
            set_and_emit_pack_update_status(&app, st.clone());
            return st;
        }
    };

    st.checked_at_ms = Some(now_epoch_ms());
    st.latest_ref = Some(latest_sha.clone());

    let cache_ready = state.cache_dir.join("data.js").is_file()
        && state.cache_dir.join("assets").join("map.webp").is_file();
    if installed_ref.as_deref() == Some(latest_sha.as_str())
        && cache_ready
        && active_dir_matches_cache
    {
        st.state = "upToDate".to_string();
        st.stage = None;
        st.error = None;
        set_and_emit_pack_update_status(&app, st.clone());
        return st;
    }

    // Newer map version discovered -> automatically download & apply in background
    st.state = "downloading".to_string();
    st.progress_pct = 0;
    st.stage = Some("发现新版地图数据，正在同步...".to_string());
    st.error = None;
    set_and_emit_pack_update_status(&app, st.clone());

    let cache_dir = state.cache_dir.clone();
    let app_prog = app.clone();
    let base_st = st.clone();
    match download_core_pack_for_ref(&cache_dir, Some(&latest_sha), move |prog| {
        let pct = if prog.total > 0 {
            ((prog.current.min(prog.total) * 100) / prog.total) as u8
        } else {
            0
        };
        let mut p = base_st.clone();
        p.state = "downloading".to_string();
        p.progress_pct = pct;
        p.file = Some(prog.file.clone());
        p.stage = Some(prog.stage.clone());
        set_and_emit_pack_update_status(&app_prog, p);
        let _ = app_prog.emit_to("main", "pack-download-progress", prog);
    })
    .await
    {
        Ok(outcome) => {
            let new_markers = outcome.pack.total_markers;
            let revision = outcome.installed_ref.clone();
            let prev_count = prev_markers.unwrap_or(new_markers);

            // If cached files already matched upstream byte-for-byte on an initial `.pack_ref` bootstrap,
            // record the ref silently as `upToDate` without disturbing the active viewport.
            if !outcome.any_file_changed && active_dir_matches_cache {
                st.state = "upToDate".to_string();
                st.current_ref = Some(revision);
                st.total_markers = Some(new_markers);
                st.progress_pct = 100;
                st.stage = None;
                st.file = None;
                st.error = None;
                set_and_emit_pack_update_status(&app, st.clone());
                return st;
            }

            let pack_arc = Arc::new(outcome.pack);
            if let Ok(mut guard) = state.pack.lock() {
                *guard = Some(pack_arc.clone());
            }
            if let Ok(mut cfg) = state.config.lock() {
                cfg.active_pack_dir = Some(cache_dir.to_string_lossy().to_string());
                cfg.online_cache_mode = true;
                let _ = save_config(&state.data_dir, &cfg);
                refresh_pack_route(&state, &cfg);
            }

            let images_or_dir_changed = outcome.map_images_changed || !active_dir_matches_cache;
            let need_vision_rebuild = images_or_dir_changed || !has_pack;
            if need_vision_rebuild {
                if outcome.map_images_changed {
                    invalidate_cached_vision_index_files(&state.data_dir);
                }
                if let Ok(mut idx_guard) = state.vision_index.lock() {
                    *idx_guard = None;
                }
                build_vision_index_in_background(app.clone(), pack_arc.clone());
            }

            st.state = "updated".to_string();
            st.current_ref = Some(revision.clone());
            st.total_markers = Some(new_markers);
            st.previous_markers = Some(prev_count);
            st.progress_pct = 100;
            st.stage = None;
            st.file = None;
            st.error = None;
            set_and_emit_pack_update_status(&app, st.clone());

            let _ = app.emit_to("hud", "pack-revision-changed", revision.clone());
            emit_radar_data_snapshot(&app);
            let _ = app.emit_to(
                "main",
                "pack-updated",
                PackUpdatedPayload {
                    pack: (*pack_arc).clone(),
                    revision,
                    total_markers: new_markers,
                    previous_markers: prev_count,
                    map_images_changed: images_or_dir_changed,
                    silent,
                },
            );
            sync_hud_window_and_hotkeys(&app, false);
            st
        }
        Err(err) => {
            st.checked_at_ms = Some(now_epoch_ms());
            if silent {
                st.state = "idle".to_string();
                st.error = None;
            } else {
                st.state = "error".to_string();
                st.error = Some(err);
            }
            st.stage = None;
            st.file = None;
            set_and_emit_pack_update_status(&app, st.clone());
            st
        }
    }
}

#[tauri::command]
fn get_pack_update_status(state: State<'_, AppState>) -> PackUpdateStatusPayload {
    state
        .pack_update_status
        .lock()
        .map(|u| u.clone())
        .unwrap_or_else(|_| PackUpdateStatusPayload::idle(None, None))
}

#[tauri::command]
async fn check_pack_update(app: AppHandle) -> PackUpdateStatusPayload {
    run_pack_update_check_and_apply(app, false).await
}

fn set_and_emit_update_status(app: &AppHandle, next: UpdateStatusPayload) {
    let state = app.state::<AppState>();
    if let Ok(mut guard) = state.update_status.lock() {
        *guard = next.clone();
    }
    let _ = app.emit_to("main", "app-update-status", next);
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

    let existing_ready = state.update_status.lock().ok().and_then(|u| {
        if u.state == "ready" && u.staged_path.is_some() {
            Some(u.clone())
        } else {
            None
        }
    });

    let mut st = UpdateStatusPayload::idle();
    if !(silent && existing_ready.is_some()) {
        st.state = "checking".to_string();
        set_and_emit_update_status(&app, st.clone());
    }

    let manifest = match fetch_latest_manifest().await {
        Ok(m) => m,
        Err(err) => {
            if silent {
                if let Some(prev) = existing_ready {
                    return prev;
                }
                st.checked_at_ms = Some(now_epoch_ms());
                st.state = "idle".to_string();
                st.error = None;
            } else {
                st.checked_at_ms = Some(now_epoch_ms());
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
    let same_ready_ver = existing_ready
        .as_ref()
        .and_then(|r| r.latest_version.as_deref())
        .map(|v| updater::parse_semver_triplet(v) == updater::parse_semver_triplet(&manifest.version))
        .unwrap_or(false);
    st.state = "downloading".to_string();
    st.total_bytes = manifest.size;
    st.progress_pct = 0;
    st.error = None;
    if !(silent && same_ready_ver) {
        set_and_emit_update_status(&app, st.clone());
    }

    let data_dir = state.data_dir.clone();
    let app_prog = app.clone();
    let base_st = st.clone();
    match download_and_verify_update(&data_dir, &manifest, move |dl, total, pct| {
        if silent && same_ready_ver && pct == 100 {
            return;
        }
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
            if silent {
                if let Some(prev) = existing_ready {
                    return prev;
                }
            }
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
fn clear_player_trail(app: AppHandle, state: State<'_, AppState>) -> Result<PlayerPosePayload, String> {
    let (active, win_min) = state
        .config
        .lock()
        .map(|c| (c.live_track_player, c.trail_window_minutes))
        .unwrap_or((true, 10));
    let payload = {
        let mut tracker = state
            .tracker
            .lock()
            .map_err(|_| "轨迹状态锁获取失败".to_string())?;
        tracker.clear_trail();
        let p = tracker.build_payload(active, win_min, now_epoch_ms());
        tracker.mark_full_snapshot_sent();
        p
    };
    let radar_awake = state.radar_visible.load(Ordering::Relaxed);
    emit_player_pose_targeted(&app, payload.clone(), true, radar_awake);
    Ok(payload)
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
async fn get_radar_window_metrics(app: AppHandle) -> Result<PillWindowMetrics, String> {
    let app_c = app.clone();
    on_main_thread(&app, move || -> Result<PillWindowMetrics, String> {
        let st = app_c.state::<AppState>();
        let radar = app_c
            .get_webview_window("radar")
            .ok_or_else(|| "悬浮小地图窗口不存在".to_string())?;
        let scale = radar.scale_factor().unwrap_or(1.0);
        let sz = radar
            .outer_size()
            .map_err(|e| format!("读取小地图尺寸失败: {}", e))?;
        let is_visible = radar.is_visible().unwrap_or(false);
        let (has_layered, has_transparent_flag, has_noactivate) = read_pill_win32_flags(&radar);
        Ok(PillWindowMetrics {
            logical_width: sz.width as f64 / scale,
            logical_height: sz.height as f64 / scale,
            is_visible,
            has_layered,
            has_transparent_flag,
            has_noactivate,
            click_through_state: st.radar_click_through.load(Ordering::Relaxed),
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
    if state
        .pack_update_busy
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return Err("地图数据正在后台同步中，请稍候片刻".to_string());
    }
    struct PackBusyGuard<'a>(&'a AtomicBool);
    impl Drop for PackBusyGuard<'_> {
        fn drop(&mut self) {
            self.0.store(false, Ordering::SeqCst);
        }
    }
    let _busy_guard = PackBusyGuard(&state.pack_update_busy);

    let prev_markers = state
        .pack
        .lock()
        .ok()
        .and_then(|p| p.as_ref().map(|pk| pk.total_markers));
    let cache_dir = state.cache_dir.clone();
    let app_for_emit = app.clone();
    let outcome = download_core_pack_for_ref(&cache_dir, None, move |prog| {
        let _ = app_for_emit.emit_to("main", "pack-download-progress", prog);
    })
    .await?;

    let pack_arc = Arc::new(outcome.pack);
    if let Ok(mut guard) = state.pack.lock() {
        *guard = Some(pack_arc.clone());
    }
    if outcome.map_images_changed {
        invalidate_cached_vision_index_files(&state.data_dir);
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

    let mut st = PackUpdateStatusPayload::idle(
        Some(outcome.installed_ref.clone()),
        Some(pack_arc.total_markers),
    );
    st.state = "updated".to_string();
    st.latest_ref = Some(outcome.installed_ref.clone());
    st.previous_markers = prev_markers;
    st.progress_pct = 100;
    st.checked_at_ms = Some(now_epoch_ms());
    set_and_emit_pack_update_status(&app, st);
    let _ = app.emit_to("hud", "pack-revision-changed", outcome.installed_ref);
    emit_radar_data_snapshot(&app);

    build_vision_index_in_background(app, pack_arc.clone());
    Ok((*pack_arc).clone())
}

#[tauri::command]
async fn select_local_pack_dir(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
) -> Result<PackData, String> {
    let dir = PathBuf::from(&path);
    let local_ref = read_installed_pack_ref(&dir);
    let pack = tokio::task::spawn_blocking(move || parse_pack_from_dir(&dir))
        .await
        .map_err(|e| format!("解析任务异常: {}", e))??;

    let pack_arc = Arc::new(pack);
    if let Ok(mut guard) = state.pack.lock() {
        *guard = Some(pack_arc.clone());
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

    set_and_emit_pack_update_status(
        &app,
        PackUpdateStatusPayload::idle(local_ref.clone(), Some(pack_arc.total_markers)),
    );
    let _ = app.emit_to(
        "hud",
        "pack-revision-changed",
        local_ref.unwrap_or_else(|| now_epoch_ms().to_string()),
    );
    emit_radar_data_snapshot(&app);

    build_vision_index_in_background(app, pack_arc.clone());
    Ok((*pack_arc).clone())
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
    mut patch: ConfigPatch,
) -> Result<AppConfig, String> {
    let mut cfg = state
        .config
        .lock()
        .map_err(|_| "配置锁获取失败".to_string())?;
    let hotkeys_changed = patch.hotkey_toggle.is_some()
        || patch.hotkey_sync.is_some()
        || patch.hotkey_find_nearest.is_some();
    let hud_hk_changed = patch.hud_hotkey_enabled.is_some() || patch.hud_hotkey_modifier.is_some();
    let hud_hk_reprobe = hotkeys_changed || hud_hk_changed || patch.hud_max_items.is_some();
    let capture_backend_changed = patch.capture_backend.is_some();
    let aot_changed = patch.always_on_top;
    let opacity_changed = patch.window_opacity;
    let route_changed = patch.active_pack_dir.is_some() || patch.online_cache_mode.is_some();
    let theme_changed = patch.theme_mode.is_some() || patch.accent_preset.is_some();
    let collapse_mode_changed = patch.collapse_mode.is_some();
    let radar_markers_changed =
        patch.hidden_item_ids.is_some() || patch.elevation_filter.is_some();
    let radar_display_changed = patch.show_elevation_badges.is_some()
        || patch.show_player_trail.is_some()
        || patch.trail_window_minutes.is_some()
        || patch.radar_rotate_with_heading.is_some()
        || patch.radar_zoom.is_some()
        || patch.radar_opacity.is_some();
    let live_track_turned_off = patch.live_track_player == Some(false);

    let eff_hud_enabled = patch.hud_hotkey_enabled.unwrap_or(cfg.hud_hotkey_enabled);
    let eff_hud_mod = patch
        .hud_hotkey_modifier
        .as_deref()
        .map(normalize_hud_hotkey_modifier)
        .unwrap_or_else(|| cfg.hud_hotkey_modifier.clone());

    if let Some(ref raw_toggle) = patch.hotkey_toggle {
        let (_, canonical) = validate_primary_hotkey_spec(raw_toggle)?;
        patch.hotkey_toggle = Some(canonical);
    }
    if let Some(ref raw_sync) = patch.hotkey_sync {
        let (_, canonical) = validate_primary_hotkey_spec(raw_sync)?;
        patch.hotkey_sync = Some(canonical);
    }
    if let Some(ref raw_find) = patch.hotkey_find_nearest {
        let (_, canonical) = validate_primary_hotkey_spec(raw_find)?;
        patch.hotkey_find_nearest = Some(canonical);
    }

    let next_toggle = patch
        .hotkey_toggle
        .as_deref()
        .unwrap_or(&cfg.hotkey_toggle)
        .to_string();
    let next_sync = patch
        .hotkey_sync
        .as_deref()
        .unwrap_or(&cfg.hotkey_sync)
        .to_string();
    let next_find = patch
        .hotkey_find_nearest
        .as_deref()
        .unwrap_or(&cfg.hotkey_find_nearest)
        .to_string();

    if hotkeys_changed || hud_hk_changed {
        let p_toggle = parse_hotkey_spec(&next_toggle)?;
        let p_sync = parse_hotkey_spec(&next_sync)?;
        let p_find = parse_hotkey_spec(&next_find)?;
        if p_toggle == p_sync || p_toggle == p_find || p_sync == p_find {
            return Err("三个全局快捷键不能设置为同一个组合键".to_string());
        }
        if let Some(msg) =
            check_primary_vs_hud_hotkey_conflict(&next_toggle, eff_hud_enabled, &eff_hud_mod)
        {
            return Err(msg);
        }
        if let Some(msg) =
            check_primary_vs_hud_hotkey_conflict(&next_sync, eff_hud_enabled, &eff_hud_mod)
        {
            return Err(msg);
        }
        if let Some(msg) =
            check_primary_vs_hud_hotkey_conflict(&next_find, eff_hud_enabled, &eff_hud_mod)
        {
            return Err(msg);
        }
    }

    if hotkeys_changed {
        if let Ok(hk) = state.hotkeys.lock() {
            if let Some(ctrl) = hk.as_ref() {
                let status = ctrl.rebind(&next_toggle, &next_sync, &next_find)?;
                if let Ok(mut st) = state.hotkey_status.lock() {
                    *st = status;
                }
            }
        }
    }

    if capture_backend_changed {
        state.gdi_anomaly_fallback.store(false, Ordering::Relaxed);
        if patch.capture_backend.as_deref() == Some("gdi") {
            wgc_capture::release_wgc_session();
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
                if let Some(r) = app_c.get_webview_window("radar") {
                    #[cfg(not(windows))]
                    let _ = r.set_always_on_top(aot);
                    if r.is_visible().unwrap_or(false) {
                        let ct = st.radar_click_through.load(Ordering::Relaxed);
                        configure_hud_window_exstyle(&r, ct, aot);
                    }
                }
                if let Some(h) = app_c.get_webview_window("hud") {
                    #[cfg(not(windows))]
                    let _ = h.set_always_on_top(aot);
                    if h.is_visible().unwrap_or(false) {
                        let ct = st.hud_click_through.load(Ordering::Relaxed);
                        configure_hud_window_exstyle(&h, ct, aot);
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

    let out = cfg.clone();
    drop(cfg);
    let _ = app.emit_to("main", "config-updated", out.clone());
    if radar_markers_changed || collapse_mode_changed {
        emit_radar_data_snapshot(&app);
    } else if radar_display_changed {
        emit_radar_display_settings(&app, &out);
    }
    sync_hud_window_and_hotkeys(&app, collapse_mode_changed);
    if hud_hk_reprobe {
        probe_and_emit_hud_hotkey_warning(&app, &out);
    }
    Ok(out)
}

#[tauri::command]
fn get_tracking_diagnostics(state: State<'_, AppState>) -> TrackingDiagnosticSnapshot {
    let mut snap = state
        .diagnostic
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default();
    if let Ok(cfg) = state.config.lock() {
        snap.capture_backend_config = cfg.capture_backend.clone();
    }
    // If tracker hasn't seen a game yet, refresh HDR/WGC capability live for accurate summary display
    if !snap.game_detected {
        let desk = screen_capture::primary_desktop_rect().unwrap_or(ScreenRect {
            x: 0,
            y: 0,
            w: 1920,
            h: 1080,
        });
        let dec = resolve_capture_decision(
            &snap.capture_backend_config,
            desk,
            state.gdi_anomaly_fallback.load(Ordering::Relaxed),
        );
        let caps = wgc_capture::query_wgc_capabilities();
        snap.active_backend = dec.backend.as_str().to_string();
        snap.auto_fallback_reason = dec.fallback_reason;
        snap.hdr_supported = dec.hdr_info.hdr_supported;
        snap.hdr_enabled = dec.hdr_info.hdr_enabled;
        snap.sdr_white_nits = dec.hdr_info.sdr_white_nits;
        snap.wgc_supported = caps.supported;
        snap.wgc_borderless_supported = caps.borderless_supported;
    }
    snap
}

#[tauri::command]
async fn capture_diagnostic_preview(
    app: AppHandle,
    state: State<'_, AppState>,
    hide_window_briefly: bool,
) -> Result<DiagnosticPreviewPayload, String> {
    let capture_backend_cfg = state
        .config
        .lock()
        .map(|c| c.capture_backend.clone())
        .unwrap_or_else(|_| "auto".to_string());
    let gdi_anomaly_flag = state.gdi_anomaly_fallback.load(Ordering::Relaxed);
    let saved_rois = state
        .config
        .lock()
        .map(|c| c.minimap_roi_profiles.clone())
        .unwrap_or_default();
    let runtime_rois = state
        .runtime_auto_roi
        .lock()
        .map(|m| m.clone())
        .unwrap_or_default();
    let main_hwnd_raw = state.main_hwnd.load(Ordering::Relaxed);
    let (_, own_main_rect) = query_main_window_visibility_and_rect(main_hwnd_raw);

    let saved_clone = saved_rois.clone();
    let runtime_clone = runtime_rois.clone();
    let inspected = tokio::task::spawn_blocking(move || {
        inspect_game_window(own_main_rect, |w, h| {
            let b = aspect_bucket_key(w, h);
            saved_clone
                .get(&b)
                .or_else(|| runtime_clone.get(&b))
                .filter(|c| c.is_valid())
                .map(|c| c.sanitized())
        })
    })
    .await
    .map_err(|e| format!("检测游戏窗口失败: {}", e))?;

    let Some(game) = inspected else {
        let diag = get_tracking_diagnostics(state);
        let def_roi = compute_default_roi_calibration(ScreenRect {
            x: 0,
            y: 0,
            w: 1920,
            h: 1080,
        });
        return Ok(DiagnosticPreviewPayload {
            ok: false,
            message: "未检测到运行中的《白银之城》游戏窗口，请先启动游戏（无边框窗口化或窗口化）".to_string(),
            occluded_by_self: false,
            image_data_url: None,
            preview_width: 0,
            preview_height: 0,
            wide_rect: [0, 0, 0, 0],
            client_rect: [0, 0, 0, 0],
            aspect_bucket: "16:9".to_string(),
            roi_source: "default".to_string(),
            active_roi: def_roi.clone(),
            default_roi: def_roi,
            test_result: None,
            diagnostic: diag,
        });
    };

    if game.is_iconic {
        let diag = get_tracking_diagnostics(state);
        let (active_roi, roi_source, bucket) =
            resolve_roi_for_client(game.client_rect, &saved_rois, &runtime_rois);
        let def_roi = compute_default_roi_calibration(game.client_rect);
        return Ok(DiagnosticPreviewPayload {
            ok: false,
            message: "游戏窗口当前处于最小化状态，请先将游戏恢复显示后再刷新预览".to_string(),
            occluded_by_self: false,
            image_data_url: None,
            preview_width: 0,
            preview_height: 0,
            wide_rect: [0, 0, 0, 0],
            client_rect: [
                game.client_rect.x,
                game.client_rect.y,
                game.client_rect.w as i32,
                game.client_rect.h as i32,
            ],
            aspect_bucket: bucket,
            roi_source: roi_source.to_string(),
            active_roi,
            default_roi: def_roi,
            test_result: None,
            diagnostic: diag,
        });
    }

    if let Ok(mut g) = state.last_game_client_rect.lock() {
        *g = Some(game.client_rect);
    }

    let decision = resolve_capture_decision(&capture_backend_cfg, game.client_rect, gdi_anomaly_flag);
    let (active_roi, roi_source, bucket) =
        resolve_roi_for_client(game.client_rect, &saved_rois, &runtime_rois);
    let def_roi = compute_default_roi_calibration(game.client_rect);
    let wide_rect = compute_wide_minimap_search_rect(game.client_rect);

    // If GDI and our own main window overlaps the wide top-left area, avoid capturing ourselves
    // unless the user requested the brief 200ms hide-and-capture snapshot.
    let wide_occluded_by_self = !decision.backend.is_wgc()
        && own_main_rect
            .map(|r| r.intersects(&wide_rect))
            .unwrap_or(false);

    if wide_occluded_by_self && !hide_window_briefly {
        update_diagnostic_state(
            &state,
            &capture_backend_cfg,
            decision.backend,
            decision.fallback_reason.clone(),
            decision.hdr_info,
            Some(game.title.clone()),
            Some(game.client_rect),
            roi_source,
            Some(active_roi.clone()),
            "occluded_self",
            0.0,
            0.0,
            0.0,
            None,
            "none",
        );
        let diag = state
            .diagnostic
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        return Ok(DiagnosticPreviewPayload {
            ok: false,
            message: "当前为 GDI 截屏且助手主窗挡住了游戏左上角。请点击「暂隐本窗抓一帧画面」进行校准，或切换至 WGC 后端实时穿透预览。".to_string(),
            occluded_by_self: true,
            image_data_url: None,
            preview_width: 0,
            preview_height: 0,
            wide_rect: [wide_rect.x, wide_rect.y, wide_rect.w as i32, wide_rect.h as i32],
            client_rect: [
                game.client_rect.x,
                game.client_rect.y,
                game.client_rect.w as i32,
                game.client_rect.h as i32,
            ],
            aspect_bucket: bucket,
            roi_source: roi_source.to_string(),
            active_roi,
            default_roi: def_roi,
            test_result: None,
            diagnostic: diag,
        });
    }

    let need_hide = hide_window_briefly && !decision.backend.is_wgc();
    let _transition_guard = if need_hide {
        Some(acquire_transition_wait(&state).await?)
    } else {
        None
    };
    let mut did_hide_main = false;
    if need_hide {
        let app_c = app.clone();
        did_hide_main = on_main_thread(&app, move || {
            if let Some(main_win) = app_c.get_webview_window("main") {
                if main_win.is_visible().unwrap_or(false) {
                    hide_main_window_instant(&main_win);
                    return true;
                }
            }
            false
        })
        .await
        .unwrap_or(false);
    }

    let own_covers_wide = own_main_rect
        .map(|r| r.intersects(&wide_rect))
        .unwrap_or(false);
    let allow_gdi_fallback = did_hide_main || !own_covers_wide;

    let dec_c = decision.clone();
    let hwnd_c = game.hwnd;
    let cap_t0 = std::time::Instant::now();
    let cap_outcome = tokio::task::spawn_blocking(move || {
        if did_hide_main {
            flush_dwm_for_clean_capture();
        }
        let mut buf = None;
        let (eff_backend, eff_reason) = capture_game_rect_rgba_unified_opts(
            Some(hwnd_c),
            wide_rect,
            &dec_c,
            &mut buf,
            allow_gdi_fallback,
        )?;
        let img = buf.ok_or_else(|| "捕获宽域预览图为空".to_string())?;
        Ok::<_, String>((img, eff_backend, eff_reason))
    })
    .await
    .map_err(|e| format!("预览抓图线程异常: {}", e))?;
    let capture_ms = cap_t0.elapsed().as_secs_f32() * 1000.0;

    if did_hide_main {
        let app_r = app.clone();
        let _ = on_main_thread(&app, move || {
            let st = app_r.state::<AppState>();
            let (op, aot) = st
                .config
                .lock()
                .map(|c| (c.window_opacity, c.always_on_top))
                .unwrap_or((0.96, true));
            if let Some(main_win) = app_r.get_webview_window("main") {
                let _ = main_win.set_always_on_top(aot);
                let _ = main_win.show();
                apply_native_window_opacity(&main_win, op);
                activate_window_cleanly(&main_win);
            }
        })
        .await;
    }
    drop(_transition_guard);

    let (wide_img, eff_backend, eff_reason) = match cap_outcome {
        Ok(v) => v,
        Err(err) => {
            update_diagnostic_state(
                &state,
                &capture_backend_cfg,
                decision.backend,
                decision.fallback_reason.clone(),
                decision.hdr_info,
                Some(game.title.clone()),
                Some(game.client_rect),
                roi_source,
                Some(active_roi.clone()),
                "capture_error",
                0.0,
                capture_ms,
                0.0,
                None,
                "none",
            );
            let diag = state
                .diagnostic
                .lock()
                .map(|g| g.clone())
                .unwrap_or_default();
            return Ok(DiagnosticPreviewPayload {
                ok: false,
                message: format!("抓取游戏预览图失败：{}", err),
                occluded_by_self: own_covers_wide && !did_hide_main,
                image_data_url: None,
                preview_width: 0,
                preview_height: 0,
                wide_rect: [wide_rect.x, wide_rect.y, wide_rect.w as i32, wide_rect.h as i32],
                client_rect: [
                    game.client_rect.x,
                    game.client_rect.y,
                    game.client_rect.w as i32,
                    game.client_rect.h as i32,
                ],
                aspect_bucket: bucket,
                roi_source: roi_source.to_string(),
                active_roi,
                default_roi: def_roi,
                test_result: None,
                diagnostic: diag,
            });
        }
    };

    let idx_opt = state.vision_index.lock().ok().and_then(|g| g.clone());
    let wide_for_eval = wide_img.clone();
    let active_roi_eval = active_roi.clone();
    let client_rect = game.client_rect;
    let (data_url, pw, ph, test_res) = tokio::task::spawn_blocking(move || {
        let (url, w, h) = encode_preview_jpeg_data_url(&wide_for_eval, 640)?;
        let eval = evaluate_roi_on_wide_frame(
            &wide_for_eval,
            wide_rect,
            client_rect,
            active_roi_eval.cx_ratio,
            active_roi_eval.cy_ratio,
            active_roi_eval.r_ratio,
            idx_opt.as_ref(),
        );
        Ok::<_, String>((url, w, h, eval))
    })
    .await
    .map_err(|e| format!("预览图处理异常: {}", e))??;

    // Cache the raw wide snapshot so auto-calibrate and slider tests run instantaneously
    if let Ok(mut cache) = state.diagnostic_wide_cache.lock() {
        *cache = Some(CachedWideSnapshot {
            wide_rgba: wide_img,
            wide_rect,
            client_rect,
            aspect_bucket: bucket.clone(),
            active_backend: eff_backend,
            hdr_info: decision.hdr_info,
            captured_at_ms: now_epoch_ms(),
        });
    }

    update_diagnostic_state(
        &state,
        &capture_backend_cfg,
        eff_backend,
        eff_reason,
        decision.hdr_info,
        Some(game.title.clone()),
        Some(client_rect),
        roi_source,
        Some(active_roi.clone()),
        &test_res.stage,
        test_res.confidence,
        capture_ms,
        0.0,
        None,
        &test_res.target_kind,
    );
    let diag = state
        .diagnostic
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default();

    Ok(DiagnosticPreviewPayload {
        ok: true,
        message: test_res.message.clone(),
        occluded_by_self: false,
        image_data_url: Some(data_url),
        preview_width: pw,
        preview_height: ph,
        wide_rect: [wide_rect.x, wide_rect.y, wide_rect.w as i32, wide_rect.h as i32],
        client_rect: [
            client_rect.x,
            client_rect.y,
            client_rect.w as i32,
            client_rect.h as i32,
        ],
        aspect_bucket: bucket,
        roi_source: roi_source.to_string(),
        active_roi,
        default_roi: def_roi,
        test_result: Some(test_res),
        diagnostic: diag,
    })
}

#[tauri::command]
async fn auto_calibrate_minimap_roi(state: State<'_, AppState>) -> Result<AutoCalibrateResult, String> {
    let cached = state
        .diagnostic_wide_cache
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|c| (c.wide_rgba.clone(), c.wide_rect, c.client_rect)));
    let Some((wide_img, wide_rect, client_rect)) = cached else {
        return Err("请先抓取一帧游戏画面预览，再执行一键自动侦测".to_string());
    };
    let idx_opt = state.vision_index.lock().ok().and_then(|g| g.clone());
    tokio::task::spawn_blocking(move || {
        run_auto_calibrate_on_wide_frame(&wide_img, wide_rect, client_rect, idx_opt.as_ref())
    })
    .await
    .map_err(|e| format!("自动侦测任务异常: {}", e))
}

#[tauri::command]
async fn test_minimap_roi_calibration(
    state: State<'_, AppState>,
    cx_ratio: f32,
    cy_ratio: f32,
    r_ratio: f32,
) -> Result<RoiTestResult, String> {
    let cached = state
        .diagnostic_wide_cache
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|c| (c.wide_rgba.clone(), c.wide_rect, c.client_rect)));
    let Some((wide_img, wide_rect, client_rect)) = cached else {
        return Err("请先抓取一帧游戏画面预览，再测试圆环校准".to_string());
    };
    let idx_opt = state.vision_index.lock().ok().and_then(|g| g.clone());
    tokio::task::spawn_blocking(move || {
        evaluate_roi_on_wide_frame(
            &wide_img,
            wide_rect,
            client_rect,
            cx_ratio,
            cy_ratio,
            r_ratio,
            idx_opt.as_ref(),
        )
    })
    .await
    .map_err(|e| format!("校验圆环任务异常: {}", e))
}

#[tauri::command]
fn save_minimap_roi_calibration(
    state: State<'_, AppState>,
    aspect_bucket: String,
    calibration: MinimapRoiCalibration,
) -> Result<AppConfig, String> {
    let bucket = aspect_bucket.trim().to_string();
    if bucket.is_empty() {
        return Err("宽高比分组不能为空".to_string());
    }
    if !calibration.is_valid() {
        return Err("小地图校准参数超出合理范围".to_string());
    }
    let mut clean = calibration.sanitized();
    clean.manual = true;

    let mut cfg = state
        .config
        .lock()
        .map_err(|_| "配置锁获取失败".to_string())?;
    cfg.minimap_roi_profiles.insert(bucket.clone(), clean.clone());
    cfg.minimap_calibration_completed = true;
    save_config(&state.data_dir, &cfg)?;
    if let Ok(mut rt) = state.runtime_auto_roi.lock() {
        rt.remove(&bucket);
    }
    if let Ok(mut diag) = state.diagnostic.lock() {
        if diag.aspect_bucket == bucket {
            diag.roi_source = "manual".to_string();
            diag.active_roi = clean;
        }
    }
    Ok(cfg.clone())
}

#[tauri::command]
fn reset_minimap_roi_calibration(
    state: State<'_, AppState>,
    aspect_bucket: Option<String>,
) -> Result<AppConfig, String> {
    let mut cfg = state
        .config
        .lock()
        .map_err(|_| "配置锁获取失败".to_string())?;
    let target_bucket = aspect_bucket
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    if let Some(ref bucket) = target_bucket {
        cfg.minimap_roi_profiles.remove(bucket);
        if let Ok(mut rt) = state.runtime_auto_roi.lock() {
            rt.remove(bucket);
        }
    } else {
        cfg.minimap_roi_profiles.clear();
        if let Ok(mut rt) = state.runtime_auto_roi.lock() {
            rt.clear();
        }
    }
    save_config(&state.data_dir, &cfg)?;
    if let Ok(mut diag) = state.diagnostic.lock() {
        let applies = target_bucket
            .as_deref()
            .map(|b| diag.aspect_bucket == b)
            .unwrap_or(true);
        if applies {
            let rc = ScreenRect {
                x: 0,
                y: 0,
                w: diag.client_width.max(1920),
                h: diag.client_height.max(1080),
            };
            diag.roi_source = "default".to_string();
            diag.active_roi = compute_default_roi_calibration(rc);
        }
    }
    Ok(cfg.clone())
}

#[tauri::command]
fn clear_diagnostic_preview_cache(state: State<'_, AppState>) {
    if let Ok(mut cache) = state.diagnostic_wide_cache.lock() {
        *cache = None;
    }
    let live_track = state
        .config
        .lock()
        .map(|c| c.live_track_player)
        .unwrap_or(true);
    if !live_track {
        wgc_capture::release_wgc_session();
    }
}

#[tauri::command]
fn set_hotkey_recording_suspended(state: State<'_, AppState>, suspended: bool) {
    if let Ok(hk) = state.hotkeys.lock() {
        if let Some(ctrl) = hk.as_ref() {
            ctrl.set_suspended(suspended);
        }
    }
}

#[tauri::command]
fn probe_primary_hotkey(
    state: State<'_, AppState>,
    spec: String,
    role: String,
    peer_spec: Option<String>,
) -> HotkeyProbeResult {
    let (parsed, canonical) = match validate_primary_hotkey_spec(&spec) {
        Ok(v) => v,
        Err(msg) => {
            return HotkeyProbeResult {
                ok: false,
                canonical: None,
                error: Some(msg),
                conflict_kind: Some("invalid".to_string()),
            };
        }
    };

    let (saved_toggle, saved_sync, saved_find, hud_enabled, hud_mod) = state
        .config
        .lock()
        .map(|c| {
            (
                c.hotkey_toggle.clone(),
                c.hotkey_sync.clone(),
                c.hotkey_find_nearest.clone(),
                c.hud_hotkey_enabled,
                c.hud_hotkey_modifier.clone(),
            )
        })
        .unwrap_or_else(|_| {
            (
                "Alt+M".to_string(),
                "Alt+S".to_string(),
                "Alt+N".to_string(),
                true,
                "Alt".to_string(),
            )
        });

    let mut peers: Vec<(&str, String)> = Vec::new();
    if role != "toggle" {
        peers.push(("展开 / 收起地图", saved_toggle));
    }
    if role != "sync" {
        peers.push(("对齐游戏大地图", saved_sync));
    }
    if role != "findNearest" {
        peers.push(("寻找最近收集品", saved_find));
    }
    if let Some(explicit_peer) = peer_spec.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        peers.push(("其他快捷键", explicit_peer.to_string()));
    }

    for (label, peer_val) in peers {
        if let Ok(other_parsed) = parse_hotkey_spec(&peer_val) {
            if parsed == other_parsed {
                return HotkeyProbeResult {
                    ok: false,
                    canonical: Some(canonical.clone()),
                    error: Some(format!("{} 与「{}」快捷键重复，请换用其他组合键", canonical, label)),
                    conflict_kind: Some("peer".to_string()),
                };
            }
        }
    }

    if let Some(msg) = check_primary_vs_hud_hotkey_conflict(&canonical, hud_enabled, &hud_mod) {
        return HotkeyProbeResult {
            ok: false,
            canonical: Some(canonical),
            error: Some(msg),
            conflict_kind: Some("hud".to_string()),
        };
    }

    let os_free = state
        .hotkeys
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|c| c.probe_single_hotkey(parsed)))
        .unwrap_or(true);
    if !os_free {
        return HotkeyProbeResult {
            ok: false,
            canonical: Some(canonical.clone()),
            error: Some(format!("热键 {} 已被系统或其他程序占用，请更换组合键", canonical)),
            conflict_kind: Some("os".to_string()),
        };
    }

    HotkeyProbeResult {
        ok: true,
        canonical: Some(canonical),
        error: None,
        conflict_kind: None,
    }
}

#[tauri::command]
fn set_markers_collected(
    app: AppHandle,
    state: State<'_, AppState>,
    ids: Vec<String>,
    collected: bool,
    snapshot_reason: Option<String>,
) -> Result<ProgressSummary, String> {
    let summary = {
        let mut store = state
            .progress
            .lock()
            .map_err(|_| "进度锁获取失败".to_string())?;
        store.set_collected(&ids, collected, snapshot_reason.as_deref());
        save_progress(&state.data_dir, &store)?;
        store.to_summary()
    };
    handle_progress_mutated_for_navigation(&app, None);
    let _ = app.emit_to("main", "progress-synced", summary.clone());
    emit_radar_data_snapshot(&app);
    sync_hud_window_and_hotkeys(&app, false);
    Ok(summary)
}

#[tauri::command]
fn set_marker_deferred(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    deferred: bool,
    reason: Option<String>,
) -> Result<ProgressSummary, String> {
    let summary = {
        let mut store = state
            .progress
            .lock()
            .map_err(|_| "进度锁获取失败".to_string())?;
        store.set_deferred(&id, deferred, reason.as_deref());
        save_progress(&state.data_dir, &store)?;
        store.to_summary()
    };
    handle_progress_mutated_for_navigation(&app, if deferred { Some(id.as_str()) } else { None });
    let _ = app.emit_to("main", "progress-synced", summary.clone());
    emit_radar_data_snapshot(&app);
    sync_hud_window_and_hotkeys(&app, false);
    Ok(summary)
}

#[tauri::command]
fn pin_navigation_target(
    app: AppHandle,
    state: State<'_, AppState>,
    marker_id: String,
) -> Result<NavigationStatePayload, String> {
    if let Ok(mut nav) = state.navigation.lock() {
        nav.pin_marker(marker_id, false);
    }
    let next = resolve_and_emit_navigation_state(&app, true);
    sync_hud_window_and_hotkeys(&app, false);
    Ok(next)
}

#[tauri::command]
fn find_nearest_collectible(app: AppHandle) -> NavigationStatePayload {
    perform_find_nearest_collectible(&app)
}

#[tauri::command]
fn skip_navigation_target(app: AppHandle, state: State<'_, AppState>) -> NavigationStatePayload {
    let cfg = state.config.lock().map(|c| c.clone()).unwrap_or_default();
    let avail_status = state
        .availability
        .lock()
        .map(|a| a.payload().status)
        .unwrap_or_else(|_| "idle".to_string());
    let in_room = avail_status == "in_room";
    let pose_opt = state
        .tracker
        .lock()
        .ok()
        .and_then(|tr| tr.latest_hud_pose(in_room));
    let pack_opt = state.pack.lock().ok().and_then(|g| g.clone());

    if let Some(pack) = pack_opt.as_ref() {
        if let Ok(progress_guard) = state.progress.lock() {
            if let Ok(mut nav_guard) = state.navigation.lock() {
                let _ = nav_guard.skip_current(pose_opt.as_ref(), pack, &progress_guard, &cfg);
            }
        }
    }
    let next = resolve_and_emit_navigation_state(&app, true);
    sync_hud_window_and_hotkeys(&app, false);
    next
}

#[tauri::command]
fn clear_navigation_target(app: AppHandle, state: State<'_, AppState>) -> NavigationStatePayload {
    if let Ok(mut nav) = state.navigation.lock() {
        nav.clear();
    }
    let next = resolve_and_emit_navigation_state(&app, true);
    sync_hud_window_and_hotkeys(&app, false);
    next
}

#[tauri::command]
fn save_marker_note(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    note: String,
) -> Result<ProgressSummary, String> {
    let summary = {
        let mut store = state
            .progress
            .lock()
            .map_err(|_| "进度锁获取失败".to_string())?;
        store.set_note(&id, note);
        save_progress(&state.data_dir, &store)?;
        store.to_summary()
    };
    sync_hud_window_and_hotkeys(&app, false);
    Ok(summary)
}

#[tauri::command]
fn save_marker_elevation(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    level: Option<String>,
) -> Result<ProgressSummary, String> {
    let summary = {
        let mut store = state
            .progress
            .lock()
            .map_err(|_| "进度锁获取失败".to_string())?;
        store.set_elevation_override(&id, level.as_deref())?;
        save_progress(&state.data_dir, &store)?;
        store.to_summary()
    };
    emit_radar_data_snapshot(&app);
    sync_hud_window_and_hotkeys(&app, false);
    Ok(summary)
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
    app: AppHandle,
    state: State<'_, AppState>,
    raw_json: String,
) -> Result<ImportSummary, String> {
    let summary = {
        let mut store = state
            .progress
            .lock()
            .map_err(|_| "进度锁获取失败".to_string())?;
        let summary = store.import_gucia_json(&raw_json)?;
        save_progress(&state.data_dir, &store)?;
        summary
    };
    handle_progress_mutated_for_navigation(&app, None);
    emit_radar_data_snapshot(&app);
    sync_hud_window_and_hotkeys(&app, false);
    Ok(summary)
}

#[tauri::command]
fn import_progress_from_file(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
) -> Result<ImportSummary, String> {
    let raw = std::fs::read_to_string(&path).map_err(|e| format!("读取进度文件失败: {}", e))?;
    import_progress_json(app, state, raw)
}

#[tauri::command]
fn restore_backup_snapshot(
    app: AppHandle,
    state: State<'_, AppState>,
    index: usize,
) -> Result<ProgressSummary, String> {
    let summary = {
        let mut store = state
            .progress
            .lock()
            .map_err(|_| "进度锁获取失败".to_string())?;
        store.restore_snapshot(index)?;
        save_progress(&state.data_dir, &store)?;
        store.to_summary()
    };
    handle_progress_mutated_for_navigation(&app, None);
    emit_radar_data_snapshot(&app);
    sync_hud_window_and_hotkeys(&app, false);
    Ok(summary)
}

#[tauri::command]
fn reset_all_progress(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<ProgressSummary, String> {
    let summary = {
        let mut store = state
            .progress
            .lock()
            .map_err(|_| "进度锁获取失败".to_string())?;
        store.reset_all();
        save_progress(&state.data_dir, &store)?;
        store.to_summary()
    };
    if let Ok(mut nav) = state.navigation.lock() {
        nav.clear();
    }
    emit_radar_data_snapshot(&app);
    sync_hud_window_and_hotkeys(&app, false);
    Ok(summary)
}

#[tauri::command]
async fn get_radar_initial_state(app: AppHandle) -> Result<RadarBootstrapPayload, String> {
    let app_c = app.clone();
    on_main_thread(&app, move || -> Result<RadarBootstrapPayload, String> {
        let st = app_c.state::<AppState>();
        let cfg = st.config.lock().map(|c| c.clone()).unwrap_or_default();
        let interactive = !st.radar_click_through.load(Ordering::Relaxed);
        let geometry = if let Some(radar_win) = app_c.get_webview_window("radar") {
            resolve_current_radar_geometry(&radar_win, &st).0
        } else {
            RadarGeometry {
                x: 1660,
                y: 88,
                width: RADAR_DEFAULT_SIZE,
                height: RADAR_DEFAULT_SIZE,
                avoided_minimap: false,
            }
        };
        st.radar_data_dirty.store(false, Ordering::Release);
        let data = build_radar_data_payload(&st);
        let player_pose = st
            .tracker
            .lock()
            .map(|t| t.build_payload(cfg.live_track_player, cfg.trail_window_minutes, now_epoch_ms()))
            .unwrap_or_else(|_| PlayerPosePayload {
                matched: false,
                tracking_active: cfg.live_track_player,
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
        let tracking_availability = st
            .availability
            .lock()
            .map(|a| a.payload())
            .unwrap_or_default();
        let navigation_state = st
            .last_nav_emitted
            .lock()
            .map(|n| n.clone())
            .unwrap_or_default();

        Ok(RadarBootstrapPayload {
            theme_mode: cfg.theme_mode,
            accent_preset: cfg.accent_preset,
            interactive,
            geometry,
            rotate_with_heading: data.rotate_with_heading,
            zoom: data.zoom,
            opacity: data.opacity,
            show_player_trail: data.show_player_trail,
            trail_window_minutes: data.trail_window_minutes,
            show_elevation_badges: data.show_elevation_badges,
            map_width: data.map_width,
            map_height: data.map_height,
            pack_revision: data.pack_revision,
            floors: data.floors,
            sewer_entries: data.sewer_entries,
            markers: data.markers,
            player_pose,
            tracking_availability,
            navigation_state,
        })
    })
    .await?
}

#[tauri::command]
async fn radar_set_geometry(
    app: AppHandle,
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    persist: bool,
    resizing: Option<bool>,
) -> Result<RadarGeometry, String> {
    let app_c = app.clone();
    let (geom, should_realign_hud) = on_main_thread(&app, move || -> Result<(RadarGeometry, bool), String> {
        let st = app_c.state::<AppState>();
        if let Some(r) = resizing {
            st.radar_resizing.store(r, Ordering::SeqCst);
        }
        let radar_win = app_c
            .get_webview_window("radar")
            .ok_or_else(|| "悬浮小地图窗口不存在".to_string())?;
        let (geom, phys_rect) =
            compute_radar_geometry_clamped(&radar_win, &st, x, y, width, height);
        let aot = st.config.lock().map(|c| c.always_on_top).unwrap_or(true);
        apply_hud_window_rect_no_activate(&radar_win, &phys_rect, aot);

        let mut realign_hud = false;
        if persist {
            if let Ok(mut cfg) = st.config.lock() {
                cfg.radar_bounds = Some(WindowRect {
                    x: geom.x,
                    y: geom.y,
                    width: geom.width,
                    height: geom.height,
                });
                realign_hud = cfg.hud_bounds.is_none();
                let _ = save_config(&st.data_dir, &cfg);
            }
        }
        Ok((geom, realign_hud))
    })
    .await??;

    if should_realign_hud {
        sync_hud_window_and_hotkeys(&app, true);
    }
    Ok(geom)
}

#[tauri::command]
async fn radar_reset_geometry(app: AppHandle) -> Result<RadarGeometry, String> {
    let app_c = app.clone();
    let geom = on_main_thread(&app, move || -> Result<RadarGeometry, String> {
        let st = app_c.state::<AppState>();
        if let Ok(mut cfg) = st.config.lock() {
            cfg.radar_bounds = None;
            let _ = save_config(&st.data_dir, &cfg);
        }
        let aot = st.config.lock().map(|c| c.always_on_top).unwrap_or(true);
        let radar_win = app_c
            .get_webview_window("radar")
            .ok_or_else(|| "悬浮小地图窗口不存在".to_string())?;
        let (geom, phys_rect) = resolve_current_radar_geometry(&radar_win, &st);
        apply_hud_window_rect_no_activate(&radar_win, &phys_rect, aot);
        Ok(geom)
    })
    .await??;
    let _ = app.emit_to("radar", "radar-geometry-reset", geom.clone());
    sync_hud_window_and_hotkeys(&app, true);
    Ok(geom)
}

#[tauri::command]
async fn get_hud_initial_state(app: AppHandle) -> Result<HudBootstrapPayload, String> {
    let app_c = app.clone();
    on_main_thread(&app, move || -> Result<HudBootstrapPayload, String> {
        let st = app_c.state::<AppState>();
        let (theme_mode, accent_preset) = st
            .config
            .lock()
            .map(|c| (c.theme_mode.clone(), c.accent_preset.clone()))
            .unwrap_or_else(|_| ("dark".to_string(), "cobalt".to_string()));
        let interactive = !st.hud_click_through.load(Ordering::Relaxed);
        let snapshot = st
            .proximity_hud
            .lock()
            .map(|e| e.current_snapshot())
            .unwrap_or_default();
        let geometry = if let Some(hud_win) = app_c.get_webview_window("hud") {
            resolve_current_hud_geometry(&hud_win, &st, None).0
        } else {
            HudGeometry {
                x: 1200,
                y: 120,
                width: HUD_DEFAULT_WIDTH,
                max_height: HUD_DEFAULT_MAX_HEIGHT,
                visible_height: st.hud_visible_height.load(Ordering::Relaxed) as u32,
                avoided_minimap: false,
            }
        };
        Ok(HudBootstrapPayload {
            theme_mode,
            accent_preset,
            interactive,
            geometry,
            snapshot,
        })
    })
    .await?
}

#[tauri::command]
fn hud_quick_mark_marker(app: AppHandle, marker_id: String) -> Result<ProgressSummary, String> {
    perform_hud_quick_mark_marker(&app, &marker_id)
}

#[tauri::command]
fn hud_quick_undo(app: AppHandle) -> Result<Option<ProgressSummary>, String> {
    perform_hud_quick_undo(&app)
}

#[tauri::command]
async fn hud_open_marker_in_main(app: AppHandle, marker_id: String) -> Result<(), String> {
    let state = app.state::<AppState>();
    let _guard = acquire_transition_wait(&state).await?;
    let was_pill = state.mini_pill_mode.lock().map(|g| *g).unwrap_or(false);

    let app_q = app.clone();
    let main_visible = on_main_thread(&app, move || {
        app_q
            .get_webview_window("main")
            .map(|w| w.is_visible().unwrap_or(false) && !w.is_minimized().unwrap_or(false))
            .unwrap_or(false)
    })
    .await
    .unwrap_or(false);

    if !main_visible || was_pill {
        let _ = expand_main_window_smoothly(app.clone(), was_pill, false).await;
    } else {
        let app_act = app.clone();
        let _ = on_main_thread(&app, move || {
            if let Some(main_win) = app_act.get_webview_window("main") {
                activate_window_cleanly(&main_win);
            }
        })
        .await;
    }

    let _ = app.emit_to("main", "focus-marker-by-id", marker_id);
    Ok(())
}

#[tauri::command]
async fn hud_set_geometry(
    app: AppHandle,
    x: i32,
    y: i32,
    width: u32,
    max_height: u32,
    visible_height: u32,
    persist: bool,
    resizing: Option<bool>,
) -> Result<HudGeometry, String> {
    let app_c = app.clone();
    on_main_thread(&app, move || -> Result<HudGeometry, String> {
        let st = app_c.state::<AppState>();
        if let Some(r) = resizing {
            st.hud_resizing.store(r, Ordering::SeqCst);
        }
        let hud_win = app_c
            .get_webview_window("hud")
            .ok_or_else(|| "HUD 窗口不存在".to_string())?;
        let (geom, phys_rect) =
            compute_hud_geometry_clamped(&hud_win, &st, x, y, width, max_height, visible_height);
        st.hud_visible_height
            .store(geom.visible_height as u64, Ordering::SeqCst);
        let aot = st.config.lock().map(|c| c.always_on_top).unwrap_or(true);
        apply_hud_window_rect_no_activate(&hud_win, &phys_rect, aot);

        if persist {
            if let Ok(mut cfg) = st.config.lock() {
                cfg.hud_bounds = Some(WindowRect {
                    x: geom.x,
                    y: geom.y,
                    width: geom.width,
                    height: geom.max_height,
                });
                let _ = save_config(&st.data_dir, &cfg);
            }
        }
        Ok(geom)
    })
    .await?
}

#[tauri::command]
async fn hud_reset_geometry(app: AppHandle) -> Result<HudGeometry, String> {
    let app_c = app.clone();
    let geom = on_main_thread(&app, move || -> Result<HudGeometry, String> {
        let st = app_c.state::<AppState>();
        if let Ok(mut cfg) = st.config.lock() {
            cfg.hud_bounds = None;
            let _ = save_config(&st.data_dir, &cfg);
        }
        st.hud_visible_height
            .store(HUD_DEFAULT_MAX_HEIGHT as u64, Ordering::SeqCst);
        let aot = st.config.lock().map(|c| c.always_on_top).unwrap_or(true);
        let hud_win = app_c
            .get_webview_window("hud")
            .ok_or_else(|| "HUD 窗口不存在".to_string())?;
        let (geom, phys_rect) = resolve_current_hud_geometry(&hud_win, &st, None);
        apply_hud_window_rect_no_activate(&hud_win, &phys_rect, aot);
        Ok(geom)
    })
    .await??;
    let _ = app.emit_to("hud", "hud-geometry-reset", geom.clone());
    Ok(geom)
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
        hide_collapsed_overlay_windows(&app_c, &st, true);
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
        let _ = app.emit_to("main", "pill-mode-changed", false);
    }
    if let Some((_, is_max, _)) = main_info {
        emit_window_anim(&app, "idle", is_max, 0);
    }
    sync_hud_window_and_hotkeys(&app, false);
}

#[tauri::command]
async fn capture_selftest_screenshot(
    app: AppHandle,
    state: State<'_, AppState>,
    name: String,
    window_label: Option<String>,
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
    let target_label = match window_label.as_deref() {
        Some("hud") => "hud",
        Some("radar") => "radar",
        Some("pill") => "pill",
        _ => "main",
    };

    let app_q = app.clone();
    let rect_opt = on_main_thread(&app, move || {
        let win = app_q.get_webview_window(target_label)?;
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
async fn selftest_preview_hud(
    app: AppHandle,
    state: State<'_, AppState>,
    show: bool,
    interactive: Option<bool>,
    width: Option<u32>,
    max_height: Option<u32>,
    visible_height: Option<u32>,
    snapshot: Option<ProximityHudPayload>,
) -> Result<bool, String> {
    if !state.selftest_mode {
        return Ok(false);
    }
    state.selftest_overlay_lock.store(show, Ordering::SeqCst);
    let is_interactive = interactive.unwrap_or(false);
    state
        .hud_click_through
        .store(!is_interactive, Ordering::SeqCst);
    if let Some(snap) = snapshot {
        let _ = app.emit_to("hud", "proximity-hud-updated", snap);
    }
    let _ = app.emit_to("hud", "hud-interactive-changed", is_interactive);
    let app_c = app.clone();
    on_main_thread(&app, move || {
        let st = app_c.state::<AppState>();
        let Some(hud_win) = app_c.get_webview_window("hud") else {
            return false;
        };
        if !show {
            hide_hud_window_cleanly(&hud_win);
            return true;
        }
        let w = width.unwrap_or(HUD_DEFAULT_WIDTH).clamp(HUD_MIN_WIDTH, HUD_MAX_WIDTH);
        let max_h = max_height
            .unwrap_or(HUD_DEFAULT_MAX_HEIGHT)
            .clamp(HUD_MIN_HEIGHT, HUD_MAX_HEIGHT);
        let vis_h = visible_height.unwrap_or(max_h).clamp(80, max_h);
        st.hud_visible_height.store(vis_h as u64, Ordering::SeqCst);
        let (_, phys_rect) = compute_hud_geometry_clamped(&hud_win, &st, 120, 120, w, max_h, vis_h);
        disable_dwm_transitions(&hud_win);
        apply_hud_window_rect_no_activate(&hud_win, &phys_rect, true);
        show_hud_window_no_activate(&hud_win, !is_interactive, true);
        true
    })
    .await
}

#[tauri::command]
async fn selftest_preview_radar(
    app: AppHandle,
    state: State<'_, AppState>,
    show: bool,
    interactive: Option<bool>,
    size: Option<u32>,
    pose: Option<PlayerPosePayload>,
    nav: Option<NavigationStatePayload>,
    availability: Option<TrackingAvailabilityPayload>,
) -> Result<bool, String> {
    if !state.selftest_mode {
        return Ok(false);
    }
    state.selftest_overlay_lock.store(show, Ordering::SeqCst);
    let is_interactive = interactive.unwrap_or(false);
    state
        .radar_click_through
        .store(!is_interactive, Ordering::SeqCst);
    state.radar_visible.store(show, Ordering::SeqCst);

    if show {
        let data_payload = build_radar_data_payload(&state);
        let _ = app.emit_to("radar", "radar-data-updated", data_payload);
        if let Some(p) = pose {
            let _ = app.emit_to("radar", "player-pose-updated", p);
        }
        if let Some(n) = nav {
            let _ = app.emit_to("radar", "navigation-state-updated", n);
        }
        if let Some(a) = availability {
            let _ = app.emit_to("radar", "tracking-availability-changed", a);
        }
    }

    let app_c = app.clone();
    let shown = on_main_thread(&app, move || {
        let st = app_c.state::<AppState>();
        let Some(radar_win) = app_c.get_webview_window("radar") else {
            return false;
        };
        if !show {
            hide_hud_window_cleanly(&radar_win);
            return true;
        }
        let s = size
            .unwrap_or(RADAR_DEFAULT_SIZE)
            .clamp(RADAR_MIN_SIZE, RADAR_MAX_SIZE);
        let (_, phys_rect) = compute_radar_geometry_clamped(&radar_win, &st, 120, 120, s, s);
        disable_dwm_transitions(&radar_win);
        apply_hud_window_rect_no_activate(&radar_win, &phys_rect, true);
        show_hud_window_no_activate(&radar_win, !is_interactive, true);
        true
    })
    .await?;

    if show {
        let _ = app.emit_to("radar", "radar-interactive-changed", is_interactive);
        let _ = app.emit_to("radar", "radar-appear", true);
    } else {
        let _ = app.emit_to("radar", "radar-hidden", true);
    }
    Ok(shown)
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
    let skip_startup_update = std::env::args().any(|a| a == SKIP_STARTUP_UPDATE_ARG);
    let allow_startup_update = !selftest_mode
        && !skip_startup_update
        && (!cfg!(debug_assertions) || std::env::var_os("SP_FORCE_STARTUP_UPDATE").is_some());

    let mut early_checked_data_dir: Option<PathBuf> = None;
    if allow_startup_update {
        if let Some(early_dir) = resolve_early_data_dir() {
            match try_apply_pending_update_on_startup(&early_dir, CURRENT_APP_VERSION) {
                StartupUpdateOutcome::AppliedAndExiting
                | StartupUpdateOutcome::AlreadyInProgress => {
                    return;
                }
                StartupUpdateOutcome::NonePending
                | StartupUpdateOutcome::SkippedNotApplicable => {}
            }
            early_checked_data_dir = Some(early_dir);
        }
    }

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
                    "hud" => {
                        api.prevent_close();
                        let app_handle = window.app_handle();
                        if let Some(hud_win) = app_handle.get_webview_window("hud") {
                            hide_hud_window_cleanly(&hud_win);
                        } else {
                            let _ = window.hide();
                        }
                    }
                    "radar" => {
                        api.prevent_close();
                        let app_handle = window.app_handle();
                        let state = app_handle.state::<AppState>();
                        let is_collapsed = state.mini_pill_mode.lock().map(|g| *g).unwrap_or(false);
                        if !is_collapsed || !is_radar_collapse_mode(&state) {
                            state.radar_visible.store(false, Ordering::SeqCst);
                            if let Some(radar_win) = app_handle.get_webview_window("radar") {
                                hide_hud_window_cleanly(&radar_win);
                            } else {
                                let _ = window.hide();
                            }
                            let _ = app_handle.emit_to("radar", "radar-hidden", true);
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
                            hide_collapsed_overlay_windows(app_handle, &state, false);
                            let _ = app_handle.emit_to("main", "pill-mode-changed", false);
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
            if allow_startup_update && early_checked_data_dir.as_deref() != Some(data_dir.as_path())
            {
                match try_apply_pending_update_on_startup(&data_dir, CURRENT_APP_VERSION) {
                    StartupUpdateOutcome::AppliedAndExiting
                    | StartupUpdateOutcome::AlreadyInProgress => {
                        std::process::exit(0);
                    }
                    StartupUpdateOutcome::NonePending
                    | StartupUpdateOutcome::SkippedNotApplicable => {}
                }
            }
            cleanup_previous_update_artifacts(&data_dir);
            let init_update_status = if selftest_mode {
                UpdateStatusPayload::idle()
            } else {
                find_pending_staged_update(&data_dir, CURRENT_APP_VERSION)
                    .map(|p| pending_update_to_status(&p))
                    .unwrap_or_else(UpdateStatusPayload::idle)
            };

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
                &cfg.hotkey_find_nearest,
                move |action| match action {
                    HotkeyAction::ToggleAndSync => handle_hotkey_toggle_and_sync(&handle_for_hk),
                    HotkeyAction::SyncNow => handle_hotkey_sync_now(&handle_for_hk),
                    HotkeyAction::FindNearest => handle_hotkey_find_nearest(&handle_for_hk),
                    HotkeyAction::QuickMarkSlot(idx) => {
                        let app_q = handle_for_hk.clone();
                        tauri::async_runtime::spawn(async move {
                            perform_hud_quick_mark_slot(&app_q, idx);
                        });
                    }
                    HotkeyAction::QuickUndo => {
                        let app_u = handle_for_hk.clone();
                        tauri::async_runtime::spawn(async move {
                            let _ = perform_hud_quick_undo(&app_u);
                        });
                    }
                },
            )
            .ok();

            let hk_status = hk_controller
                .as_ref()
                .map(|c| c.initial_status())
                .unwrap_or_else(|| HotkeyStatus {
                    toggle_registered: false,
                    sync_registered: false,
                    find_nearest_registered: false,
                    warning: Some("全局快捷键被占用，可在设置中更换组合键".to_string()),
                });
            let init_hud_hk_warning = if cfg.hud_hotkey_enabled {
                hk_controller.as_ref().and_then(|c| {
                    let rep = c.probe_hud_hotkeys(&cfg.hud_hotkey_modifier, cfg.hud_max_items as usize);
                    format_hud_hotkey_warning(
                        &cfg.hud_hotkey_modifier,
                        &rep.failed_slots,
                        rep.undo_failed,
                    )
                })
            } else {
                None
            };

            let initial_pack_arc = initial_pack.map(Arc::new);
            let pack_to_index = initial_pack_arc.clone();
            let init_pack_ref = initial_pack_arc
                .as_ref()
                .and_then(|p| read_installed_pack_ref(Path::new(&p.pack_dir)))
                .or_else(|| read_installed_pack_ref(&cache_dir));
            let init_pack_update_status = PackUpdateStatusPayload::idle(
                init_pack_ref,
                initial_pack_arc.as_ref().map(|p| p.total_markers),
            );
            let always_on_top = cfg.always_on_top;
            let init_opacity = cfg.window_opacity;

            app.manage(AppState {
                data_dir,
                cache_dir,
                config: Mutex::new(cfg),
                pack_route: Mutex::new(pack_route),
                progress: Mutex::new(progress),
                pack: Mutex::new(initial_pack_arc),
                vision_index: Mutex::new(None),
                tracker: Mutex::new(MinimapTrackerCore::new()),
                availability: Mutex::new(TrackingAvailabilityTracker::new()),
                navigation: Mutex::new(NavigationEngine::new()),
                last_nav_emitted: Mutex::new(NavigationStatePayload::inactive()),
                proximity_hud: Mutex::new(ProximityEngine::new()),
                update_status: Mutex::new(init_update_status),
                update_busy: AtomicBool::new(false),
                pack_update_status: Mutex::new(init_pack_update_status),
                pack_update_busy: AtomicBool::new(false),
                last_game_client_rect: Mutex::new(None),
                last_external_hwnd: AtomicIsize::new(0),
                last_fg_checked_hwnd: AtomicIsize::new(0),
                main_hwnd: AtomicIsize::new(0),
                mini_pill_mode: Mutex::new(false),
                pill_preferred: AtomicBool::new(true),
                pill_click_through: AtomicBool::new(true),
                radar_visible: AtomicBool::new(false),
                radar_data_dirty: AtomicBool::new(true),
                radar_click_through: AtomicBool::new(true),
                radar_resizing: AtomicBool::new(false),
                hud_visible: AtomicBool::new(false),
                hud_click_through: AtomicBool::new(true),
                hud_visible_height: AtomicU64::new(180),
                hud_resizing: AtomicBool::new(false),
                last_pill_pos_save_ms: AtomicU64::new(0),
                minimized_by_anim: AtomicBool::new(false),
                transition_busy: AtomicBool::new(false),
                expand_seq: AtomicU64::new(0),
                pending_expand_ack: Mutex::new(None),
                hotkeys: Mutex::new(hk_controller),
                hotkey_status: Mutex::new(hk_status),
                hud_hotkey_warning: Mutex::new(init_hud_hk_warning),
                gdi_anomaly_fallback: AtomicBool::new(false),
                runtime_auto_roi: Mutex::new(BTreeMap::new()),
                diagnostic: Mutex::new(TrackingDiagnosticSnapshot::default()),
                diagnostic_wide_cache: Mutex::new(None),
                tray_items: Mutex::new(None),
                selftest_mode,
                selftest_overlay_lock: AtomicBool::new(false),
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
            if let Some(hud) = app.get_webview_window("hud") {
                disable_dwm_transitions(&hud);
                #[cfg(not(windows))]
                let _ = hud.set_always_on_top(always_on_top);
                let st = app.state::<AppState>();
                let (_, phys_rect) = resolve_current_hud_geometry(&hud, &st, None);
                apply_hud_window_rect_no_activate(&hud, &phys_rect, always_on_top);
                configure_hud_window_exstyle(&hud, true, always_on_top);
            }
            if let Some(radar) = app.get_webview_window("radar") {
                disable_dwm_transitions(&radar);
                #[cfg(not(windows))]
                let _ = radar.set_always_on_top(always_on_top);
                let st = app.state::<AppState>();
                let (_, phys_rect) = resolve_current_radar_geometry(&radar, &st);
                apply_hud_window_rect_no_activate(&radar, &phys_rect, always_on_top);
                configure_hud_window_exstyle(&radar, true, always_on_top);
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

                let app_pack_upd = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_secs(3)).await;
                    let _ = run_pack_update_check_and_apply(app_pack_upd, true).await;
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
            let item_pill = MenuItem::with_id(app, "pill", "切换悬浮小地图 / 浮球", true, None::<&str>)?;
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
            get_pack_update_status,
            check_pack_update,
            confirm_expand_frame_ready,
            clear_player_trail,
            get_main_window_alpha,
            get_pill_window_metrics,
            get_radar_window_metrics,
            get_hud_initial_state,
            hud_quick_mark_marker,
            hud_quick_undo,
            hud_open_marker_in_main,
            hud_set_geometry,
            hud_reset_geometry,
            get_radar_initial_state,
            radar_set_geometry,
            radar_reset_geometry,
            set_marker_deferred,
            pin_navigation_target,
            find_nearest_collectible,
            skip_navigation_target,
            clear_navigation_target,
            download_online_pack,
            select_local_pack_dir,
            trigger_viewport_sync,
            set_mini_pill_mode,
            update_config,
            get_tracking_diagnostics,
            capture_diagnostic_preview,
            auto_calibrate_minimap_roi,
            test_minimap_roi_calibration,
            save_minimap_roi_calibration,
            reset_minimap_roi_calibration,
            clear_diagnostic_preview_cache,
            set_hotkey_recording_suspended,
            probe_primary_hotkey,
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
            selftest_preview_hud,
            selftest_preview_radar,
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
        let _gui_guard = crate::screen_capture::test_gui_lock();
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
