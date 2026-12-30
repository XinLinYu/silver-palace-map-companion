mod crystals;
pub mod diagnostics;
pub mod hotkey_win32;
pub mod minigame;
pub mod minimap_tracker;
pub mod navigation;
mod routes;
mod mobile;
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
    check_primary_vs_hud_hotkey_conflict, format_hud_hotkey_warning, is_hotkey_main_vk_down,
    parse_hotkey_spec, validate_primary_hotkey_spec, HotkeyAction, HotkeyController, HotkeyStatus,
    HudHotkeySyncReport,
};
use minimap_tracker::{
    now_epoch_ms, MinimapTrackerCore, PlayerPosePayload, TrackingAvailabilityPayload,
    TrackingAvailabilityTracker,
};
use navigation::{NavigationEngine, NavigationStatePayload};
use pack_loader::{
    apply_staged_pack_update, check_latest_upstream_sha, clear_staged_pack_update,
    download_core_pack_for_ref, find_valid_staged_pack_update, pack_backup_dir,
    parse_pack_from_dir, read_installed_pack_ref, resolve_first_valid_pack,
    resolve_or_fetch_pack_asset, snapshot_valid_pack_backup, stage_core_pack_update_for_ref,
    try_resolve_local_pack_asset, PackData, PackUpdateStatusPayload,
};
use proximity_hud::{
    build_quick_peek_payload, matches_elevation_filter, matches_item_filter, resolve_marker_elevation, HudGeometry,
    ProximityEngine, ProximityHudPayload, QuickPeekPayload, HUD_DEFAULT_MAX_HEIGHT,
    HUD_DEFAULT_WIDTH, HUD_MAX_HEIGHT, HUD_MAX_WIDTH, HUD_MIN_HEIGHT, HUD_MIN_WIDTH,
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
    normalize_hud_hotkey_modifier, normalize_locale, save_config, AppConfig,
    ConfigPatch, ImportSummary, MinimapRoiCalibration, ProgressStore, ProgressSummary, WindowRect,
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
    pub locale: String,
    pub pack_revision: String,
    pub interactive: bool,
    pub geometry: HudGeometry,
    pub snapshot: ProximityHudPayload,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PillBootstrapPayload {
    pub locale: String,
}

pub const PROJECT_GITHUB_URL: &str = "https://github.com/XinLinYu/silver-palace-map-companion";
pub const PEEK_DEFAULT_WIDTH: u32 = 460;
pub const PEEK_DEFAULT_HEIGHT: u32 = 340;
pub const PEEK_MIN_HEIGHT: u32 = 120;
pub const PEEK_MAX_HEIGHT: u32 = 520;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuickPeekBootstrapPayload {
    pub theme_mode: String,
    pub accent_preset: String,
    pub locale: String,
    pub pack_revision: String,
    pub payload: QuickPeekPayload,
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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RadarRouteStop {
    pub id: String,
    pub lat: f64,
    pub lng: f64,
    pub scene_id: Option<String>,
    pub floor_id: Option<String>,
    pub is_entry: bool,
    pub num: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RadarRoutePayload {
    pub active: bool,
    pub mode: String,
    pub remaining_count: usize,
    pub total_count: usize,
    pub remaining_crystals: u32,
    pub meters: u32,
    pub stops: Vec<RadarRouteStop>,
}

impl RadarRoutePayload {
    pub fn inactive() -> Self {
        Self {
            active: false,
            mode: "shortest".to_string(),
            remaining_count: 0,
            total_count: 0,
            remaining_crystals: 0,
            meters: 0,
            stops: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RadarBootstrapPayload {
    pub theme_mode: String,
    pub accent_preset: String,
    pub locale: String,
    pub visible: bool,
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
    pub route: RadarRoutePayload,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RadarMarkersDeltaPayload {
    pub remove_ids: Vec<String>,
    pub upsert: Vec<RadarMarkerBrief>,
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
    pub config: Mutex<Arc<AppConfig>>,
    pub cfg_always_on_top: AtomicBool,
    pub cfg_collapse_is_radar: AtomicBool,
    pub cfg_hud_enabled: AtomicBool,
    pub cfg_live_track_player: AtomicBool,
    pub cfg_hud_dual_screen: AtomicBool,
    pub pack_route: Mutex<PackRouteSnapshot>,
    pub progress: Mutex<ProgressStore>,
    pub pack: Mutex<Option<Arc<PackData>>>,
    pub vision_index: Mutex<Option<Arc<MapFeatureIndex>>>,
    pub tracker: Mutex<MinimapTrackerCore>,
    pub availability: Mutex<TrackingAvailabilityTracker>,
    pub navigation: Mutex<NavigationEngine>,
    route_save: Mutex<()>,
    mobile: Mutex<Option<mobile::Service>>,
    pub mobile_wake: Arc<tokio::sync::Notify>,
    pub mobile_progress_rev: AtomicU64,
    pub mobile_route_rev: AtomicU64,
    pub mobile_nav_rev: AtomicU64,
    pub mobile_pack_rev: AtomicU64,
    pub mobile_ui_rev: AtomicU64,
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
    pub mini_pill_mode: AtomicBool,
    pub pill_preferred: AtomicBool,
    pub pill_click_through: AtomicBool,
    pub radar_visible: AtomicBool,
    pub radar_data_dirty: AtomicBool,
    pub radar_click_through: AtomicBool,
    pub radar_resizing: AtomicBool,
    pub hud_visible: AtomicBool,
    pub hud_hotkeys_active: AtomicBool,
    pub hud_click_through: AtomicBool,
    pub hud_visible_height: AtomicU64,
    pub hud_resizing: AtomicBool,
    pub peek_visible: AtomicBool,
    pub peek_session_seq: AtomicU64,
    pub peek_height: AtomicU64,
    pub last_peek_payload: Mutex<QuickPeekPayload>,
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
    pub tray_items: Mutex<
        Option<(
            MenuItem<tauri::Wry>,
            MenuItem<tauri::Wry>,
            MenuItem<tauri::Wry>,
            MenuItem<tauri::Wry>,
        )>,
    >,
    pub selftest_mode: bool,
    pub selftest_overlay_lock: AtomicBool,
    pub upgraded_from_version: Option<String>,
    pub minigame: minigame::MinigameManager,
    pub minigame_overlay_visible: AtomicBool,
    pub minigame_capture_excluded: AtomicBool,
    pub redvine_hud_synced: AtomicBool,
    pub minigame_overlay_rect: Mutex<Option<WindowRect>>,
    pub minigame_notice_seq: AtomicU64,
    pub minigame_uac_busy: AtomicBool,
    pub minigame_verify_mode: AtomicBool,
}

impl AppState {
    pub fn bump_mobile_progress(&self) {
        self.mobile_progress_rev.fetch_add(1, Ordering::Release);
        self.mobile_wake.notify_waiters();
    }

    pub fn bump_mobile_route(&self) {
        self.mobile_route_rev.fetch_add(1, Ordering::Release);
        self.mobile_wake.notify_waiters();
    }

    pub fn bump_mobile_nav(&self) {
        self.mobile_nav_rev.fetch_add(1, Ordering::Release);
        self.mobile_wake.notify_waiters();
    }

    pub fn bump_mobile_pack(&self) {
        self.mobile_pack_rev.fetch_add(1, Ordering::Release);
        self.mobile_wake.notify_waiters();
    }

    pub fn bump_mobile_ui(&self) {
        self.mobile_ui_rev.fetch_add(1, Ordering::Release);
        self.mobile_wake.notify_waiters();
    }

    pub fn notify_mobile_pose(&self) {
        self.mobile_wake.notify_waiters();
    }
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

/// Zero-copy serializable handle to a shared `Arc<PackData>` so bootstrap & pack-update IPC
/// events never deep-clone 1,600+ marker structs just to serialize them to JSON.
#[derive(Debug, Clone)]
pub struct SharedPack(pub Arc<PackData>);

impl Serialize for SharedPack {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        self.0.as_ref().serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for SharedPack {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        PackData::deserialize(deserializer).map(|p| SharedPack(Arc::new(p)))
    }
}

#[inline]
fn snapshot_config(state: &AppState) -> Arc<AppConfig> {
    state
        .config
        .lock()
        .map(|g| Arc::clone(&*g))
        .unwrap_or_else(|_| Arc::new(AppConfig::default()))
}

#[inline]
fn sync_config_hot_flags(state: &AppState, cfg: &AppConfig) {
    state
        .cfg_always_on_top
        .store(cfg.always_on_top, Ordering::Relaxed);
    state
        .cfg_collapse_is_radar
        .store(cfg.collapse_mode == "radar", Ordering::Relaxed);
    state
        .cfg_hud_enabled
        .store(cfg.hud_enabled, Ordering::Relaxed);
    state
        .cfg_live_track_player
        .store(cfg.live_track_player, Ordering::Relaxed);
    state
        .cfg_hud_dual_screen
        .store(cfg.hud_always_show_dual_screen, Ordering::Relaxed);
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppBootstrapPayload {
    pub config: AppConfig,
    pub progress: ProgressSummary,
    pub pack: Option<SharedPack>,
    pub vision_ready: bool,
    pub mini_pill_mode: bool,
    pub hotkey_warning: Option<String>,
    pub hud_hotkey_warning: Option<String>,
    pub selftest_mode: bool,
    pub current_app_version: String,
    pub upgraded_from_version: Option<String>,
    pub player_pose: PlayerPosePayload,
    pub tracking_availability: TrackingAvailabilityPayload,
    pub navigation_state: NavigationStatePayload,
    pub update_status: UpdateStatusPayload,
    pub pack_update_status: PackUpdateStatusPayload,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackUpdatedPayload {
    pub pack: SharedPack,
    pub revision: String,
    pub total_markers: usize,
    pub previous_markers: usize,
    pub map_images_changed: bool,
    pub silent: bool,
}

fn collect_local_pack_candidates(cfg: &AppConfig, cache_dir: &Path) -> Vec<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::with_capacity(4);
    if let Some(active) = cfg.active_pack_dir.as_deref() {
        let p = PathBuf::from(active);
        if !p.as_os_str().is_empty() {
            candidates.push(p);
        }
    }
    candidates.push(cache_dir.to_path_buf());
    if let Some(bundled) = bundled_pack_dir() {
        candidates.push(bundled);
    }
    candidates.push(pack_backup_dir(cache_dir));
    candidates
}

fn resolve_pack_route_snapshot(
    cfg: &AppConfig,
    cache_dir: &Path,
    loaded_pack_dir: Option<&Path>,
) -> PackRouteSnapshot {
    let active_dir = loaded_pack_dir
        .filter(|p| p.join("data.js").is_file() && p.join("assets").join("map.webp").is_file())
        .map(Path::to_path_buf)
        .or_else(|| {
            cfg.active_pack_dir
                .as_deref()
                .map(PathBuf::from)
                .filter(|p| p.join("data.js").is_file())
        })
        .or_else(bundled_pack_dir)
        .unwrap_or_else(|| cache_dir.to_path_buf());
    PackRouteSnapshot {
        active_dir,
        cache_dir: cache_dir.to_path_buf(),
        allow_cdn: cfg.online_cache_mode,
    }
}

fn refresh_pack_route(state: &AppState, cfg: &AppConfig) {
    let loaded_dir = state
        .pack
        .lock()
        .ok()
        .and_then(|p| p.as_ref().map(|pk| PathBuf::from(&pk.pack_dir)));
    let snap = resolve_pack_route_snapshot(cfg, &state.cache_dir, loaded_dir.as_deref());
    if let Ok(mut guard) = state.pack_route.lock() {
        *guard = snap;
    }
    let pack = state.pack.lock().ok().and_then(|p| p.clone());
    if let Some(pack) = pack {
        if let Ok(progress) = state.progress.lock() {
            if let Ok(mut nav) = state.navigation.lock() {
                nav.advance_route(&pack, &progress);
            }
        }
    }
}

/// Attempts to recover a valid local map pack from `active_pack_dir`, `pack-cache`,
/// bundled `pack-data`, or `pack-cache-backup` when an online update/download fails while
/// no pack is loaded in memory. Returns `None` on a true fresh install with no local data.
fn try_recover_local_fallback_pack(app: &AppHandle) -> Option<Arc<PackData>> {
    let state = app.state::<AppState>();
    let cfg = snapshot_config(&state);
    let candidates = collect_local_pack_candidates(&cfg, &state.cache_dir);
    let fallback = resolve_first_valid_pack(&candidates)?;
    let fallback_ref = read_installed_pack_ref(Path::new(&fallback.pack_dir))
        .unwrap_or_else(|| now_epoch_ms().to_string());
    let total_markers = fallback.total_markers;
    let pack_arc = Arc::new(fallback);

    if let Ok(mut guard) = state.pack.lock() {
        *guard = Some(pack_arc.clone());
    }
    state.bump_mobile_pack();
    if let Ok(mut st_guard) = state.pack_update_status.lock() {
        st_guard.current_ref = read_installed_pack_ref(Path::new(&pack_arc.pack_dir));
        st_guard.total_markers = Some(total_markers);
    }
    refresh_pack_route(&state, &cfg);
    if let Ok(mut idx_guard) = state.vision_index.lock() {
        *idx_guard = None;
    }
    build_vision_index_in_background(app.clone(), pack_arc.clone());

    let _ = app.emit_to("hud", "pack-revision-changed", fallback_ref.clone());
    let _ = app.emit_to("peek", "pack-revision-changed", fallback_ref.clone());
    emit_radar_data_snapshot(app);
    let _ = app.emit_to(
        "main",
        "pack-updated",
        PackUpdatedPayload {
            pack: SharedPack(Arc::clone(&pack_arc)),
            revision: fallback_ref,
            total_markers,
            previous_markers: 0,
            map_images_changed: true,
            silent: true,
        },
    );
    sync_hud_window_and_hotkeys(app, false);
    Some(pack_arc)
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
            let next_target = start + std::time::Duration::from_millis(frame * 8);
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

/// Resolves the monitor work area and DPI scale factor for a saved logical point `(logical_x, logical_y)`.
/// Correctly handles multi-monitor mixed-DPI configurations by probing each monitor in its own
/// logical coordinate space before falling back to the window/primary scale factor.
fn work_area_and_scale_for_logical_point(
    window: &tauri::WebviewWindow,
    logical_x: i32,
    logical_y: i32,
) -> (WindowRect, f64) {
    if let Ok(monitors) = window.available_monitors() {
        for m in monitors {
            let s = m.scale_factor().max(0.5);
            let mp = m.position();
            let ms = m.size();
            let px = (logical_x as f64 * s).round() as i32;
            let py = (logical_y as f64 * s).round() as i32;
            if px >= mp.x
                && px < mp.x + ms.width as i32
                && py >= mp.y
                && py < mp.y + ms.height as i32
            {
                return work_area_and_scale_for_phys_point(window, px, py);
            }
        }
    }
    let fallback_scale = window
        .primary_monitor()
        .ok()
        .flatten()
        .map(|m| m.scale_factor())
        .unwrap_or_else(|| window.scale_factor().unwrap_or(1.0))
        .max(0.5);
    let probe_x = (logical_x as f64 * fallback_scale).round() as i32;
    let probe_y = (logical_y as f64 * fallback_scale).round() as i32;
    work_area_and_scale_for_phys_point(window, probe_x, probe_y)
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

const HUD_RADAR_GAP: i32 = 10;
const HUD_MIN_BELOW_RADAR_SPACE: i32 = 160;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct LogicalRect {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

impl LogicalRect {
    fn right(&self) -> i32 {
        self.x + self.w
    }

    fn bottom(&self) -> i32 {
        self.y + self.h
    }

    fn intersects(&self, other: &LogicalRect) -> bool {
        self.x < other.right()
            && self.right() > other.x
            && self.y < other.bottom()
            && self.bottom() > other.y
    }
}

/// Pure default HUD layout solver (used when `cfg.hud_bounds` is `None`).
/// Guarantees zero upward ratcheting onto our Floating Minimap:
/// - Anchors directly below the Floating Minimap whenever `>= 160px` remains below, capping
///   `max_height` / `visible_height` to fit inside the remaining vertical space (internal scroll).
/// - Docks cleanly above (or to the left/right) of the Floating Minimap if the minimap was dragged
///   too close to the screen bottom (`< 160px` below), guaranteeing zero overlap.
/// - Also avoids the in-game top-left minimap safe zone (`game_safe_opt`).
fn compute_default_hud_layout_logical(
    work: LogicalRect,
    radar_opt: Option<LogicalRect>,
    pill_anchor_opt: Option<(i32, i32)>,
    game_safe_opt: Option<LogicalRect>,
    desired_visible_height: u32,
) -> HudGeometry {
    let margin = 8;
    let work_left = work.x + margin;
    let work_top = work.y + margin;
    let work_right = (work.right() - margin).max(work_left + HUD_MIN_WIDTH as i32);
    let work_bottom = (work.bottom() - margin).max(work_top + 120);

    let width = HUD_DEFAULT_WIDTH.min((work_right - work_left).max(HUD_MIN_WIDTH as i32) as u32);
    let w_i = width as i32;
    let base_max_h = HUD_DEFAULT_MAX_HEIGHT;
    let req_vis_h = desired_visible_height.clamp(56, base_max_h.saturating_add(72));

    let clamp_x = |cand_x: i32| cand_x.clamp(work_left, (work_right - w_i).max(work_left));

    let (mut x, mut y, mut eff_max_h, mut eff_vis_h) = if let Some(radar) = radar_opt {
        let pref_x = clamp_x(radar.right() - w_i);
        let below_y = radar.bottom() + HUD_RADAR_GAP;
        let avail_below = work_bottom - below_y;
        let above_bottom = radar.y - HUD_RADAR_GAP;
        let avail_above = above_bottom - work_top;

        if avail_below >= HUD_MIN_BELOW_RADAR_SPACE {
            let cap_vis = (avail_below as u32).max(56);
            let vis = req_vis_h.min(cap_vis);
            let cap_max = base_max_h.min((avail_below - 6).max(HUD_MIN_HEIGHT as i32) as u32);
            (pref_x, below_y, cap_max, vis)
        } else if avail_above >= HUD_MIN_BELOW_RADAR_SPACE {
            let cap_vis = (avail_above as u32).max(56);
            let vis = req_vis_h.min(cap_vis);
            let cap_max = base_max_h.min((avail_above - 6).max(HUD_MIN_HEIGHT as i32) as u32);
            let top_y = (above_bottom - vis as i32).max(work_top);
            (pref_x, top_y, cap_max, vis)
        } else {
            // Neither below nor above has 160px -> dock cleanly to the left or right of radar
            let left_x = radar.x - HUD_RADAR_GAP - w_i;
            let right_x = radar.right() + HUD_RADAR_GAP;
            let total_avail_h = (work_bottom - work_top).max(120);
            let cap_vis = (total_avail_h as u32).max(56);
            let vis = req_vis_h.min(cap_vis);
            let cap_max = base_max_h.min((total_avail_h - 6).max(HUD_MIN_HEIGHT as i32) as u32);
            let side_y = radar
                .y
                .clamp(work_top, (work_bottom - vis as i32).max(work_top));
            if left_x >= work_left {
                (left_x, side_y, cap_max, vis)
            } else if right_x + w_i <= work_right {
                (right_x, side_y, cap_max, vis)
            } else if avail_below >= avail_above && avail_below >= 56 {
                let cap_b = avail_below as u32;
                let vis_b = req_vis_h.min(cap_b);
                let max_b = base_max_h.min(cap_b.saturating_sub(6).max(56));
                (pref_x, below_y, max_b, vis_b)
            } else if avail_above >= 56 {
                let cap_a = avail_above as u32;
                let vis_a = req_vis_h.min(cap_a);
                let max_a = base_max_h.min(cap_a.saturating_sub(6).max(56));
                let top_y = (above_bottom - vis_a as i32).max(work_top);
                (pref_x, top_y, max_a, vis_a)
            } else {
                (
                    clamp_x(left_x),
                    side_y,
                    cap_max,
                    vis,
                )
            }
        }
    } else if let Some((pill_right, pill_bottom)) = pill_anchor_opt {
        let pref_x = clamp_x(pill_right - w_i);
        let below_y = pill_bottom + HUD_RADAR_GAP;
        let avail_below = work_bottom - below_y;
        let above_bottom = (pill_bottom - 44) - HUD_RADAR_GAP;
        let avail_above = above_bottom - work_top;
        if avail_below >= HUD_MIN_BELOW_RADAR_SPACE || avail_below >= avail_above {
            let cap_vis = (avail_below.max(56)) as u32;
            let vis = req_vis_h.min(cap_vis);
            let cap_max = base_max_h.min((avail_below - 6).max(HUD_MIN_HEIGHT as i32) as u32);
            (
                pref_x,
                below_y.clamp(work_top, (work_bottom - vis as i32).max(work_top)),
                cap_max,
                vis,
            )
        } else {
            let cap_vis = (avail_above.max(56)) as u32;
            let vis = req_vis_h.min(cap_vis);
            let cap_max = base_max_h.min((avail_above - 6).max(HUD_MIN_HEIGHT as i32) as u32);
            let top_y = (above_bottom - vis as i32).max(work_top);
            (pref_x, top_y, cap_max, vis)
        }
    } else {
        let total_avail_h = (work_bottom - work_top).max(120);
        let vis = req_vis_h.min(total_avail_h as u32);
        let cap_max = base_max_h.min((total_avail_h - 6).max(HUD_MIN_HEIGHT as i32) as u32);
        (work_right - w_i, work_top + 88, cap_max, vis)
    };

    // Game minimap safe-zone avoidance (never overlap game's top-left minimap AND never jump onto our radar)
    let mut avoided_minimap = false;
    if let Some(safe) = game_safe_opt {
        let cur = LogicalRect {
            x,
            y,
            w: w_i,
            h: eff_vis_h as i32,
        };
        if cur.intersects(&safe) {
            avoided_minimap = true;
            let shift_right = safe.right() + 12;
            let cand_right = LogicalRect {
                x: shift_right,
                y,
                w: w_i,
                h: eff_vis_h as i32,
            };
            let collides_radar_right = radar_opt
                .map(|r| cand_right.intersects(&r))
                .unwrap_or(false);
            if shift_right + w_i <= work_right && !collides_radar_right {
                x = shift_right;
            } else {
                let shift_down = safe.bottom() + 12;
                let avail_after_safe = work_bottom - shift_down;
                if avail_after_safe >= 80 {
                    let cand_h = eff_vis_h.min(avail_after_safe as u32);
                    let cand_down = LogicalRect {
                        x,
                        y: shift_down,
                        w: w_i,
                        h: cand_h as i32,
                    };
                    let collides_radar_down = radar_opt
                        .map(|r| cand_down.intersects(&r))
                        .unwrap_or(false);
                    if !collides_radar_down {
                        y = shift_down;
                        eff_vis_h = cand_h;
                        eff_max_h = eff_max_h
                            .min(cand_h.saturating_sub(6).max(HUD_MIN_HEIGHT).min(eff_max_h));
                    } else if shift_right + w_i <= work_right {
                        x = shift_right;
                    }
                }
            }
        }
    }

    HudGeometry {
        x,
        y,
        width,
        max_height: eff_max_h,
        visible_height: eff_vis_h,
        avoided_minimap,
    }
}

/// Pure manual HUD height-sync solver (preserves the user's saved anchor `b.y` without ratcheting
/// upward permanently when content expands near the bottom edge).
fn compute_manual_hud_height_sync_logical(
    work: LogicalRect,
    anchor: &WindowRect,
    desired_visible_height: u32,
    game_safe_opt: Option<LogicalRect>,
) -> HudGeometry {
    let margin = 8;
    let work_left = work.x + margin;
    let work_top = work.y + margin;
    let work_right = (work.right() - margin).max(work_left + HUD_MIN_WIDTH as i32);
    let work_bottom = (work.bottom() - margin).max(work_top + 120);

    let width = anchor.width.clamp(HUD_MIN_WIDTH, HUD_MAX_WIDTH);
    let w_i = width as i32;
    let saved_max_h = anchor.height.clamp(HUD_MIN_HEIGHT, HUD_MAX_HEIGHT);
    let req_vis_h = desired_visible_height.clamp(56, saved_max_h.saturating_add(72));

    let mut x = anchor.x.clamp(work_left, (work_right - w_i).max(work_left));
    let mut y = anchor.y.clamp(work_top, (work_bottom - 56).max(work_top));
    let avail_below = (work_bottom - y).max(56);

    let (eff_max_h, eff_vis_h) = if avail_below >= HUD_MIN_HEIGHT as i32 {
        // Keep the user's anchor top edge completely stationary; cap height to fit below.
        let vis = req_vis_h.min(avail_below as u32);
        let cap_max = saved_max_h.min((avail_below - 6).max(HUD_MIN_HEIGHT as i32) as u32);
        (cap_max, vis)
    } else {
        // User intentionally placed anchor at the very bottom edge -> shift transiently up to fit
        let vis = req_vis_h.min((work_bottom - work_top).max(56) as u32);
        y = (work_bottom - vis as i32).max(work_top);
        (saved_max_h, vis)
    };

    let mut avoided_minimap = false;
    if let Some(safe) = game_safe_opt {
        let cur = LogicalRect {
            x,
            y,
            w: w_i,
            h: eff_vis_h as i32,
        };
        if cur.intersects(&safe) {
            avoided_minimap = true;
            let shift_right = safe.right() + 12;
            if shift_right + w_i <= work_right {
                x = shift_right;
            } else {
                let shift_down = safe.bottom() + 12;
                y = shift_down.clamp(work_top, (work_bottom - eff_vis_h as i32).max(work_top));
            }
        }
    }

    HudGeometry {
        x,
        y,
        width,
        max_height: eff_max_h,
        visible_height: eff_vis_h,
        avoided_minimap,
    }
}

fn game_safe_roi_logical(state: &AppState, scale: f64) -> Option<LogicalRect> {
    let client_rc = state
        .last_game_client_rect
        .lock()
        .ok()
        .and_then(|g| *g)
        .or_else(|| screen_capture::primary_desktop_rect().ok())?;
    let (spec, _, _, _) = resolve_calibrated_roi_spec(state, client_rc);
    let roi = spec.capture_rect;
    let pad = (10.0 * scale).round() as i32;
    let safe_x = roi.x - pad;
    let safe_y = roi.y - pad;
    let safe_w = roi.w.saturating_add((pad * 2) as u32) as i32;
    let safe_h = roi.h.saturating_add((pad * 2) as u32) as i32;
    Some(LogicalRect {
        x: (safe_x as f64 / scale).floor() as i32,
        y: (safe_y as f64 / scale).floor() as i32,
        w: (safe_w as f64 / scale).ceil().max(1.0) as i32,
        h: (safe_h as f64 / scale).ceil().max(1.0) as i32,
    })
}

fn hud_geometry_to_phys_rect(geom: &HudGeometry, scale: f64) -> WindowRect {
    WindowRect {
        x: (geom.x as f64 * scale).round() as i32,
        y: (geom.y as f64 * scale).round() as i32,
        width: (geom.width as f64 * scale).round().max(120.0) as u32,
        height: (geom.visible_height as f64 * scale).round().max(56.0) as u32,
    }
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

    let (work, scale) =
        work_area_and_scale_for_logical_point(hud_win, desired_logical_x, desired_logical_y);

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

#[cfg(windows)]
fn detect_system_locale() -> &'static str {
    extern "system" {
        fn GetUserDefaultUILanguage() -> u16;
    }
    let lang_id = unsafe { GetUserDefaultUILanguage() };
    let primary = lang_id & 0x03ff;
    let sub = (lang_id >> 10) & 0x003f;
    if primary == 0x04 {
        if matches!(sub, 0x01 | 0x03 | 0x05) {
            "zh-TW"
        } else {
            "zh-CN"
        }
    } else {
        "en-US"
    }
}

#[cfg(not(windows))]
fn detect_system_locale() -> &'static str {
    "zh-CN"
}

fn resolve_effective_locale(pref: &str) -> &'static str {
    match normalize_locale(pref).as_str() {
        "zh-CN" => "zh-CN",
        "zh-TW" => "zh-TW",
        "en-US" => "en-US",
        _ => detect_system_locale(),
    }
}

fn localized_tray_strings(
    eff_locale: &str,
    hk_toggle: &str,
    hk_sync: &str,
) -> (String, String, &'static str, &'static str, &'static str) {
    match eff_locale {
        "zh-TW" => (
            format!("展開 / 收起地圖 ({})", hk_toggle),
            format!("對齊目前遊戲大地圖 ({})", hk_sync),
            "切換懸浮小地圖 / 浮球",
            "結束尋跡圖鑑",
            "白銀之城 · 尋跡圖鑑",
        ),
        "en-US" => (
            format!("Toggle Map ({})", hk_toggle),
            format!("Sync Game Map ({})", hk_sync),
            "Toggle Floating Minimap / Orb",
            "Quit Silver Palace Companion",
            "Silver Palace · Map Companion",
        ),
        _ => (
            format!("展开 / 收起地图 ({})", hk_toggle),
            format!("对齐当前游戏大地图 ({})", hk_sync),
            "切换悬浮小地图 / 浮球",
            "退出寻迹图鉴",
            "白银之城 · 寻迹图鉴",
        ),
    }
}

fn apply_tray_and_window_locale(app: &AppHandle, cfg: &AppConfig) {
    let eff = resolve_effective_locale(&cfg.locale);
    let (toggle_txt, sync_txt, pill_txt, quit_txt, main_title) =
        localized_tray_strings(eff, &cfg.hotkey_toggle, &cfg.hotkey_sync);
    let state = app.state::<AppState>();
    if let Ok(items) = state.tray_items.lock() {
        if let Some((ref i_toggle, ref i_sync, ref i_pill, ref i_quit)) = *items {
            let _ = i_toggle.set_text(toggle_txt);
            let _ = i_sync.set_text(sync_txt);
            let _ = i_pill.set_text(pill_txt);
            let _ = i_quit.set_text(quit_txt);
        }
    }
    if let Some(tray) = app.tray_by_id("main-tray") {
        let _ = tray.set_tooltip(Some(main_title));
    }
    let title_owned = main_title.to_string();
    let app_c = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(w) = app_c.get_webview_window("main") {
            let _ = w.set_title(&title_owned);
        }
    });
}

fn compute_peek_window_rect(
    peek_win: &tauri::WebviewWindow,
    app: &AppHandle,
    state: &AppState,
    desired_logical_height: u32,
) -> WindowRect {
    let logical_w = PEEK_DEFAULT_WIDTH;
    let logical_h = desired_logical_height.clamp(PEEK_MIN_HEIGHT, PEEK_MAX_HEIGHT);

    // Anchor beside the Proximity HUD (or fallback to resolved HUD geometry)
    let anchor_phys: WindowRect = if let Some(hud_win) = app.get_webview_window("hud") {
        if hud_win.is_visible().unwrap_or(false) {
            if let (Ok(pos), Ok(sz)) = (hud_win.outer_position(), hud_win.outer_size()) {
                WindowRect {
                    x: pos.x,
                    y: pos.y,
                    width: sz.width.max(120),
                    height: sz.height.max(56),
                }
            } else {
                resolve_current_hud_geometry(&hud_win, state, None).1
            }
        } else {
            resolve_current_hud_geometry(&hud_win, state, None).1
        }
    } else {
        WindowRect {
            x: 1520,
            y: 120,
            width: HUD_DEFAULT_WIDTH,
            height: 220,
        }
    };

    let anchor_cx = anchor_phys.x + (anchor_phys.width as i32) / 2;
    let anchor_cy = anchor_phys.y + (anchor_phys.height as i32) / 2;
    let (work, scale) = work_area_and_scale_for_phys_point(peek_win, anchor_cx, anchor_cy);

    let margin = (10.0 * scale).round() as i32;
    let gap = (10.0 * scale).round() as i32;
    let phys_w = ((logical_w as f64) * scale).round().max(260.0) as u32;
    let phys_h = ((logical_h as f64) * scale).round().max(100.0) as u32;

    let min_x = work.x + margin;
    let min_y = work.y + margin;
    let max_x = (work.x + work.width as i32 - phys_w as i32 - margin).max(min_x);
    let max_y = (work.y + work.height as i32 - phys_h as i32 - margin).max(min_y);

    let work_mid_x = work.x + (work.width as i32) / 2;
    let prefer_left = anchor_cx >= work_mid_x;
    let left_x = anchor_phys.x - phys_w as i32 - gap;
    let right_x = anchor_phys.x + anchor_phys.width as i32 + gap;

    let mut phys_x = if prefer_left {
        if left_x >= min_x {
            left_x
        } else if right_x <= max_x {
            right_x
        } else {
            left_x.clamp(min_x, max_x)
        }
    } else if right_x <= max_x {
        right_x
    } else if left_x >= min_x {
        left_x
    } else {
        right_x.clamp(min_x, max_x)
    };
    let mut phys_y = anchor_phys.y.clamp(min_y, max_y);

    // Avoid overlapping the game's top-left minimap ROI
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
        let peek_rc = ScreenRect {
            x: phys_x,
            y: phys_y,
            w: phys_w,
            h: phys_h,
        };
        if peek_rc.intersects(&safe_roi) {
            let shift_down = safe_roi.y + safe_roi.h as i32 + (12.0 * scale).round() as i32;
            if shift_down <= max_y {
                phys_y = shift_down;
            } else {
                let shift_right = safe_roi.x + safe_roi.w as i32 + (12.0 * scale).round() as i32;
                phys_x = shift_right.clamp(min_x, max_x);
            }
        }
    }

    WindowRect {
        x: phys_x,
        y: phys_y,
        width: phys_w,
        height: phys_h,
    }
}

fn resolve_snapshot_for_quick_peek(app: &AppHandle) -> ProximityHudPayload {
    let state = app.state::<AppState>();
    let cached = state
        .proximity_hud
        .lock()
        .map(|e| e.current_snapshot())
        .unwrap_or_default();
    if cached.pinned.is_some() || !cached.items.is_empty() {
        return cached;
    }

    // Even if always-on HUD is currently disabled/hidden, evaluate on-demand from latest pose + navigation
    let cfg = snapshot_config(&state);
    let nav_state = resolve_and_emit_navigation_state(app, false);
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
        if let (Ok(progress_guard), Ok(mut engine)) =
            (state.progress.lock(), state.proximity_hud.lock())
        {
            return engine.evaluate_quick_peek_on_demand(
                pose_opt.as_ref(),
                pack,
                &progress_guard,
                &cfg,
                if nav_state.active {
                    Some(&nav_state)
                } else {
                    None
                },
                now_epoch_ms(),
            );
        }
    }
    cached
}

fn hide_quick_peek_overlay(app: &AppHandle, expected: Option<u64>) {
    let state = app.state::<AppState>();
    let Ok(mut guard) = state.last_peek_payload.lock() else { return };
    if expected.is_some_and(|id| state.peek_session_seq.load(Ordering::SeqCst) != id) {
        return;
    }
    let was_vis = state.peek_visible.swap(false, Ordering::SeqCst);
    let closed = state.peek_session_seq.fetch_add(1, Ordering::SeqCst) + 1;
    guard.visible = false;
    let _ = app.emit_to("peek", "quick-peek-updated", guard.clone());
    drop(guard);
    if was_vis {
        let app_c = app.clone();
        let _ = app.run_on_main_thread(move || {
            let st = app_c.state::<AppState>();
            if st.peek_session_seq.load(Ordering::SeqCst) != closed {
                return;
            }
            if let Some(peek_win) = app_c.get_webview_window("peek") {
                if peek_win.is_visible().unwrap_or(false) {
                    hide_hud_window_cleanly(&peek_win);
                }
            }
        });
    }
}

fn show_quick_peek_overlay(app: &AppHandle, payload: QuickPeekPayload, aot: bool, seq: u64) {
    let state = app.state::<AppState>();
    let Ok(mut guard) = state.last_peek_payload.lock() else { return };
    if state.peek_session_seq.load(Ordering::SeqCst) != seq {
        return;
    }
    state.peek_visible.store(true, Ordering::SeqCst);
    *guard = payload.clone();
    let _ = app.emit_to("peek", "quick-peek-updated", payload);
    drop(guard);
    let app_c = app.clone();
    let _ = app.run_on_main_thread(move || {
        let st = app_c.state::<AppState>();
        if !st.peek_visible.load(Ordering::Relaxed) {
            return;
        }
        if let Some(peek_win) = app_c.get_webview_window("peek") {
            let h = (st.peek_height.load(Ordering::Relaxed) as u32)
                .clamp(PEEK_MIN_HEIGHT, PEEK_MAX_HEIGHT);
            let phys_rect = compute_peek_window_rect(&peek_win, &app_c, &st, h);
            disable_dwm_transitions(&peek_win);
            apply_hud_window_rect_no_activate(&peek_win, &phys_rect, aot);
            show_hud_window_no_activate(&peek_win, true, aot);
        }
    });
}

fn handle_hotkey_quick_peek(app: &AppHandle) {
    if app.state::<AppState>().minigame.redvine_active() { return; }
    let app_clone = app.clone();
    tauri::async_runtime::spawn(async move {
        let state = app_clone.state::<AppState>();
        let cfg = snapshot_config(&state);
        let is_toggle = cfg.quick_peek_mode.eq_ignore_ascii_case("toggle");
        if is_toggle && state.peek_visible.load(Ordering::Relaxed) {
            hide_quick_peek_overlay(&app_clone, None);
            return;
        }

        let seq = state.peek_session_seq.fetch_add(1, Ordering::SeqCst) + 1;
        let mut hold = hotkey_win32::PeekHold::default();
        if !is_toggle {
            hold.released(is_hotkey_main_vk_down(&cfg.hotkey_quick_peek), true);
        }
        let snap = resolve_snapshot_for_quick_peek(&app_clone);
        let payload = build_quick_peek_payload(
            &snap,
            &cfg.quick_peek_mode,
            &cfg.hotkey_quick_peek,
            true,
        );
        show_quick_peek_overlay(&app_clone, payload, cfg.always_on_top, seq);

        if !is_toggle {
            let spec = cfg.hotkey_quick_peek.clone();
            let app_poll = app_clone.clone();
            tauri::async_runtime::spawn(async move {
                // Brief grace period so instant tap doesn't flicker before rendering
                tokio::time::sleep(std::time::Duration::from_millis(80)).await;
                let max_ticks = 850u32; // ~30s safety cap
                let mut fallback_ticks = 0;
                loop {
                    let st = app_poll.state::<AppState>();
                    if !st.peek_visible.load(Ordering::Acquire)
                        || st.peek_session_seq.load(Ordering::Acquire) != seq
                    {
                        return;
                    }
                    let down = is_hotkey_main_vk_down(&spec);
                    let fallback = hold.needs_fallback() && !down && hotkey_win32::peek_modifiers_down(&spec);
                    if fallback {
                        fallback_ticks += 1;
                    }
                    if hold.released(down, fallback) || fallback_ticks >= max_ticks {
                        hide_quick_peek_overlay(&app_poll, Some(seq));
                        return;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(35)).await;
                }
            });
        }
    });
}

#[inline]
fn is_radar_collapse_mode(state: &AppState) -> bool {
    state.cfg_collapse_is_radar.load(Ordering::Relaxed)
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

    let (work, scale) =
        work_area_and_scale_for_logical_point(radar_win, desired_logical_x, desired_logical_y);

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
    let cfg = snapshot_config(state);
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
    let active_route_ids: HashSet<String> = state
        .navigation
        .lock()
        .ok()
        .and_then(|nav| {
            nav.route
                .as_ref()
                .filter(|r| r.running)
                .map(|r| r.remaining.iter().cloned().collect())
        })
        .unwrap_or_default();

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
            let in_route = active_route_ids.contains(&m.id);
            let is_deferred = progress.deferred.contains_key(&m.id);
            if !in_route
                && !matches_item_filter(&cfg, m, is_deferred, hidden_set.contains(m.item_id.as_str()))
            {
                continue;
            }
            let elev = resolve_marker_elevation(m, &progress.elevation_overrides);
            if !in_route && !cfg.only_deferred && !matches_elevation_filter(&elev.level, &elev_filter) {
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
                is_deferred,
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

/// Sends a lightweight (~200 B) incremental delta to Floating Minimap instead of re-serializing
/// all ~1,500 markers (~250 KB JSON) on single collect/undo/defer/elevation edits.
fn emit_radar_markers_delta(app: &AppHandle, affected_ids: &[String]) {
    if affected_ids.is_empty() {
        return;
    }
    let state = app.state::<AppState>();
    if !state.radar_visible.load(Ordering::Relaxed) {
        state.radar_data_dirty.store(true, Ordering::Release);
        return;
    }
    if affected_ids.len() > 64 || state.radar_data_dirty.load(Ordering::Acquire) {
        emit_radar_data_snapshot(app);
        return;
    }

    let cfg = snapshot_config(&state);
    let Some(pack) = state.pack.lock().ok().and_then(|g| g.clone()) else {
        return;
    };
    let hidden_set: HashSet<&str> = cfg.hidden_item_ids.iter().map(String::as_str).collect();
    let elev_filter = normalize_elevation_filter(&cfg.elevation_filter);
    let active_route_ids: HashSet<String> = state
        .navigation
        .lock()
        .ok()
        .and_then(|nav| {
            nav.route
                .as_ref()
                .filter(|r| r.running)
                .map(|r| r.remaining.iter().cloned().collect())
        })
        .unwrap_or_default();

    let mut remove_ids = Vec::new();
    let mut upsert = Vec::new();
    if let Ok(progress) = state.progress.lock() {
        for id in affected_ids {
            let Some(m) = pack.marker_by_id(id) else {
                remove_ids.push(id.clone());
                continue;
            };
            let in_route = active_route_ids.contains(&m.id);
            let is_deferred = progress.deferred.contains_key(&m.id);
            if progress.collected_ids.contains(&m.id)
                || (!in_route
                    && !matches_item_filter(
                        &cfg,
                        m,
                        is_deferred,
                        hidden_set.contains(m.item_id.as_str()),
                    ))
            {
                remove_ids.push(id.clone());
                continue;
            }
            let elev = resolve_marker_elevation(m, &progress.elevation_overrides);
            if !in_route && !cfg.only_deferred && !matches_elevation_filter(&elev.level, &elev_filter) {
                remove_ids.push(id.clone());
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
            upsert.push(RadarMarkerBrief {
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
                is_deferred,
            });
        }
    }

    if !remove_ids.is_empty() || !upsert.is_empty() {
        let _ = app.emit_to(
            "radar",
            "radar-markers-delta",
            RadarMarkersDeltaPayload { remove_ids, upsert },
        );
    }
}

fn emit_radar_route_snapshot(app: &AppHandle) {
    let state = app.state::<AppState>();
    let pack_opt = state.pack.lock().ok().and_then(|g| g.clone());
    let avail_in_room = state
        .availability
        .lock()
        .map(|a| a.status_str() == "in_room")
        .unwrap_or(false);
    let pose_opt = state
        .tracker
        .lock()
        .ok()
        .and_then(|tr| tr.latest_hud_pose(avail_in_room));
    let route_payload = match pack_opt.as_ref() {
        Some(pack) => state
            .navigation
            .lock()
            .ok()
            .map(|nav| routes::build_radar_route_payload(nav.route.as_ref(), pack, pose_opt.as_ref()))
            .unwrap_or_else(RadarRoutePayload::inactive),
        None => RadarRoutePayload::inactive(),
    };
    let _ = app.emit_to("radar", "radar-route-updated", route_payload);
}

fn flush_radar_data_if_dirty(app: &AppHandle) {
    let state = app.state::<AppState>();
    if state.radar_data_dirty.swap(false, Ordering::AcqRel) {
        let payload = build_radar_data_payload(&state);
        let _ = app.emit_to("radar", "radar-data-updated", payload);
    }
    emit_radar_route_snapshot(app);
    let nav_payload = state.last_nav_emitted.lock().ok().map(|nav| nav.clone());
    if let Some(nav_payload) = nav_payload {
        let _ = app.emit_to("radar", "navigation-state-updated", nav_payload);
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
    routes::publish(app);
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

    if changed {
        state.bump_mobile_nav();
    }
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
        let (work_phys, scale) = work_area_and_scale_for_logical_point(hud_win, b.x, b.y);
        let work_log = LogicalRect {
            x: (work_phys.x as f64 / scale).round() as i32,
            y: (work_phys.y as f64 / scale).round() as i32,
            w: (work_phys.width as f64 / scale).round() as i32,
            h: (work_phys.height as f64 / scale).round() as i32,
        };
        let safe_log = game_safe_roi_logical(state, scale);
        let geom = compute_manual_hud_height_sync_logical(work_log, &b, vis_h, safe_log);
        let phys = hud_geometry_to_phys_rect(&geom, scale);
        return (geom, phys);
    }

    // When collapsed mode is Floating Minimap ("radar"), anchor HUD cleanly beneath the radar
    // on the exact same monitor/DPI scale, capping height to remaining bottom space (or docking
    // above/beside radar if bottom space < 160px) so the two overlays NEVER collide.
    if collapse_mode == "radar" {
        if let Some(radar_win) = hud_win.app_handle().get_webview_window("radar") {
            let (_, radar_phys) = resolve_current_radar_geometry(&radar_win, state);
            let probe_x = radar_phys.x + (radar_phys.width as i32 / 2);
            let probe_y = radar_phys.y + (radar_phys.height as i32 / 2);
            let (work_phys, scale) =
                work_area_and_scale_for_phys_point(&radar_win, probe_x, probe_y);
            let work_log = LogicalRect {
                x: (work_phys.x as f64 / scale).round() as i32,
                y: (work_phys.y as f64 / scale).round() as i32,
                w: (work_phys.width as f64 / scale).round() as i32,
                h: (work_phys.height as f64 / scale).round() as i32,
            };
            let radar_log = LogicalRect {
                x: (radar_phys.x as f64 / scale).round() as i32,
                y: (radar_phys.y as f64 / scale).round() as i32,
                w: (radar_phys.width as f64 / scale).round() as i32,
                h: (radar_phys.height as f64 / scale).round() as i32,
            };
            let safe_log = game_safe_roi_logical(state, scale);
            let geom = compute_default_hud_layout_logical(
                work_log,
                Some(radar_log),
                None,
                safe_log,
                vis_h,
            );
            let phys = hud_geometry_to_phys_rect(&geom, scale);
            return (geom, phys);
        }
    }

    // Default dock for floating orb mode: directly beneath the orb on the right edge
    let fallback_scale = hud_win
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
        let mx = (64.0 * fallback_scale).round() as i32;
        let my = (96.0 * fallback_scale).round() as i32;
        ((mp.x + ms.width as i32 - mx).max(mp.x), mp.y + my)
    } else {
        (1600, 96)
    };

    let (work_phys, scale) = work_area_and_scale_for_phys_point(hud_win, pill_x_phys, pill_y_phys);
    let work_log = LogicalRect {
        x: (work_phys.x as f64 / scale).round() as i32,
        y: (work_phys.y as f64 / scale).round() as i32,
        w: (work_phys.width as f64 / scale).round() as i32,
        h: (work_phys.height as f64 / scale).round() as i32,
    };
    let pill_right_log = ((pill_x_phys as f64) / scale).round() as i32 + 44;
    let pill_bottom_log = ((pill_y_phys as f64) / scale).round() as i32 + 44;
    let safe_log = game_safe_roi_logical(state, scale);
    let geom = compute_default_hud_layout_logical(
        work_log,
        None,
        Some((pill_right_log, pill_bottom_log)),
        safe_log,
        vis_h,
    );
    let phys = hud_geometry_to_phys_rect(&geom, scale);
    (geom, phys)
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
    if app.state::<AppState>().minigame.redvine_active() { return; }
    let nav_state = resolve_and_emit_navigation_state(app, false);
    let state = app.state::<AppState>();
    let is_pill = state.mini_pill_mode.load(Ordering::Relaxed);
    let main_hwnd_raw = state.main_hwnd.load(Ordering::Relaxed);
    let (main_visible, _) = query_main_window_visibility_and_rect(main_hwnd_raw);
    let avail_status = state
        .availability
        .lock()
        .map(|a| a.status_str())
        .unwrap_or("idle");
    let in_room = avail_status == "in_room";

    // Zero-lock & zero-allocation fast-skip when HUD cannot be shown and is already hidden
    let hud_enabled = state.cfg_hud_enabled.load(Ordering::Relaxed);
    let live_track = state.cfg_live_track_player.load(Ordering::Relaxed);
    let dual_screen = state.cfg_hud_dual_screen.load(Ordering::Relaxed);
    let allow_visible = !state.selftest_mode
        && hud_enabled
        && live_track
        && (is_pill || !main_visible || dual_screen)
        && (avail_status == "tracking" || avail_status == "in_room");

    if !allow_visible
        && !force_window_sync
        && !state.hud_visible.load(Ordering::Relaxed)
        && !state.hud_hotkeys_active.load(Ordering::Acquire)
    {
        let has_undo = state
            .proximity_hud
            .lock()
            .map(|e| e.has_active_undo(now_epoch_ms()))
            .unwrap_or(false);
        if !has_undo {
            return;
        }
    }

    let cfg = snapshot_config(&state);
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
                let route_info = state.navigation.lock().ok().and_then(|nav| {
                    nav.route
                        .as_ref()
                        .and_then(|r| routes::build_hud_route_info(r, pack))
                });
                // Strict lock order: `progress` -> `proximity_hud` (borrows ProgressStore with zero clones)
                let Ok(progress_guard) = state.progress.lock() else {
                    return;
                };
                let Ok(mut engine) = state.proximity_hud.lock() else {
                    return;
                };
                engine.evaluate_with_navigation_and_route(
                    pose_opt.as_ref(),
                    pack,
                    &progress_guard,
                    &cfg,
                    if nav_state.active { Some(&nav_state) } else { None },
                    route_info.as_ref(),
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
    let any_hud_hk_live = !hk_report.registered_slots.is_empty() || hk_report.undo_registered;
    state.hud_hotkeys_active.store(any_hud_hk_live, Ordering::Release);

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
            // A held photo belongs to the key press. Live HUD changes must not replace its image.
            if state.peek_visible.load(Ordering::Acquire) && cfg.quick_peek_mode == "toggle" {
                let peek_snap =
                    if payload.pinned.is_none() && payload.items.is_empty() && !cfg.hud_enabled {
                        resolve_snapshot_for_quick_peek(app)
                    } else {
                        payload.clone()
                    };
                let next_peek = build_quick_peek_payload(
                    &peek_snap,
                    &cfg.quick_peek_mode,
                    &cfg.hotkey_quick_peek,
                    true,
                );
                if let Ok(mut guard) = state.last_peek_payload.lock() {
                    if guard.visible && guard.mode == "toggle" && *guard != next_peek {
                        *guard = next_peek.clone();
                        let _ = app.emit_to("peek", "quick-peek-updated", next_peek);
                    }
                }
            }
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
                    let (geom, phys_rect) = resolve_current_hud_geometry(&hud_win, &st, None);
                    disable_dwm_transitions(&hud_win);
                    apply_hud_window_rect_no_activate(&hud_win, &phys_rect, aot);
                    show_hud_window_no_activate(&hud_win, want_ct, aot);
                    let _ = app_c.emit_to("hud", "hud-geometry-updated", geom);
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
    let cfg = snapshot_config(&state);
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

    let (summary, elev_pair, previous_reason) = {
        let mut store = state
            .progress
            .lock()
            .map_err(|_| "进度锁获取失败".to_string())?;
        let elev = marker_opt
            .as_ref()
            .map(|m| resolve_marker_elevation(m, &store.elevation_overrides));
        let norm = storage::migrate_point_id(marker_id);
        if store.collected_ids.contains(&norm) {
            return Ok(store.to_summary());
        }
        let previous_reason = store.deferred.get(&norm).cloned();
        store.commit(&state.data_dir, |s| {
            s.set_collected(&[marker_id.to_string()], true, None);
            Ok(())
        })?;
        (store.to_summary(), elev, previous_reason)
    };

    if let (Some(marker), Some(elev)) = (marker_opt, elev_pair) {
        if let Ok(mut engine) = state.proximity_hud.lock() {
            engine.record_quick_mark_with_reason(
                &marker, &elev.level, &elev.short_label, now_epoch_ms(), previous_reason,
            );
        }
    }

    state.bump_mobile_progress();
    handle_progress_mutated_for_navigation(app, None);
    let _ = app.emit_to("main", "progress-synced", summary.clone());
    emit_radar_markers_delta(app, &[marker_id.to_string()]);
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
    if app.state::<AppState>().minigame.redvine_active() { return; }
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
    if app.state::<AppState>().minigame.redvine_active() { return Ok(None); }
    let state = app.state::<AppState>();
    let undone_id = state
        .proximity_hud
        .lock()
        .ok()
        .and_then(|mut engine| engine.consume_quick_undo_with_reason(now_epoch_ms()));
    let Some((marker_id, previous_reason)) = undone_id else {
        return Ok(None);
    };

    let summary = {
        let mut store = state
            .progress
            .lock()
            .map_err(|_| "进度锁获取失败".to_string())?;
        store.commit(&state.data_dir, |s| {
            s.undo_collection(&marker_id, previous_reason.as_deref());
            Ok(())
        })?;
        store.to_summary()
    };

    state.bump_mobile_progress();
    handle_progress_mutated_for_navigation(app, None);
    let _ = app.emit_to("main", "progress-synced", summary.clone());
    emit_radar_markers_delta(app, &[marker_id]);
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

    if let Ok(mut cfg_guard) = state.config.lock() {
        let mut dirty = false;
        if cfg_guard.was_maximized != is_max {
            dirty = true;
        }
        if let Some(ref rect) = next_bounds {
            if cfg_guard.expanded_bounds.as_ref() != Some(rect) {
                dirty = true;
            }
        }
        if dirty {
            let cfg = Arc::make_mut(&mut *cfg_guard);
            cfg.was_maximized = is_max;
            if let Some(rect) = next_bounds {
                cfg.expanded_bounds = Some(rect);
            }
            let _ = save_config(&state.data_dir, cfg);
        }
    }
}

fn save_current_pill_position(window: &tauri::WebviewWindow, state: &AppState) {
    if let Ok(pos) = window.outer_position() {
        if pos.x <= -20000 || pos.y <= -20000 {
            return;
        }
        let next_pos = Some([pos.x, pos.y]);
        if let Ok(mut cfg_guard) = state.config.lock() {
            if cfg_guard.pill_position != next_pos {
                let cfg = Arc::make_mut(&mut *cfg_guard);
                cfg.pill_position = next_pos;
                let _ = save_config(&state.data_dir, cfg);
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

    state.mini_pill_mode.store(false, Ordering::SeqCst);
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
    app.state::<AppState>().notify_mobile_pose();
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
            let is_collapsed = state.mini_pill_mode.load(Ordering::Relaxed);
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
            let always_on_top = state.cfg_always_on_top.load(Ordering::Relaxed);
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
                    let still_collapsed = st.mini_pill_mode.load(Ordering::Relaxed);
                    let still_radar_mode = is_radar_collapse_mode(&st);
                    if still_collapsed {
                        // Self-heal broken mutual exclusion if `main` became visible while collapsed flag stayed true
                        if let Some(main_win) = app_w.get_webview_window("main") {
                            if main_win.is_visible().unwrap_or(false)
                                && !main_win.is_minimized().unwrap_or(false)
                            {
                                st.mini_pill_mode.store(false, Ordering::SeqCst);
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
                                let (geom, phys_rect) =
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
                                let _ = app_w.emit_to("hud", "hud-geometry-updated", geom);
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
        state.notify_mobile_pose();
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
                    if state.selftest_mode
                        || state.transition_busy.load(Ordering::Relaxed)
                        || state.minigame.is_active()
                    {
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
                    let is_pill = state.mini_pill_mode.load(Ordering::Relaxed);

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
                                                    if let Ok(mut cfg_guard) = state.config.lock() {
                                                        if !cfg_guard
                                                            .minimap_roi_profiles
                                                            .get(&aspect_bucket)
                                                            .map(|c| c.manual)
                                                            .unwrap_or(false)
                                                        {
                                                            let cfg = Arc::make_mut(&mut *cfg_guard);
                                                            cfg.minimap_roi_profiles.insert(
                                                                aspect_bucket.clone(),
                                                                auto_cal,
                                                            );
                                                            let _ = save_config(&state.data_dir, cfg);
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
                        let mut teleport = false;
                        let mut pose_changed = false;
                        let payload_opt = if let Ok(mut tr) = state.tracker.lock() {
                            let changed = tr.ingest_observation(&match_res, now);
                            pose_changed = changed;
                            teleport = changed && tr.teleported();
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

                        if teleport {
                            let _ = app.emit_to("main", "route-teleport", ());
                        }
                        if let Some(payload) = payload_opt {
                            emit_player_pose_targeted(
                                &app,
                                payload,
                                main_visible && !is_pill,
                                radar_awake,
                            );
                        } else if pose_changed {
                            state.notify_mobile_pose();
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
            let is_pill = st.mini_pill_mode.load(Ordering::Relaxed);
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
        was_pill = state.mini_pill_mode.load(Ordering::Relaxed);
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
            let always_on_top = st.cfg_always_on_top.load(Ordering::Relaxed);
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
            sync_hud_window_and_hotkeys(&app, true);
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

    state.mini_pill_mode.store(false, Ordering::SeqCst);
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
        st.mini_pill_mode.store(true, Ordering::SeqCst);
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
    hide_quick_peek_overlay(&app, None);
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
            trail_start_ms: None,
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
    sync_hud_window_and_hotkeys(&app, true);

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
                let is_pill = st.mini_pill_mode.load(Ordering::Relaxed);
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
            sync_hud_window_and_hotkeys(&app_clone, true);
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
    let cfg = snapshot_config(&state);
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
    let config_arc = snapshot_config(&state);
    let config = (*config_arc).clone();
    let progress = state
        .progress
        .lock()
        .map(|g| g.to_summary())
        .unwrap_or_else(|_| ProgressStore::default().to_summary());
    let pack = state
        .pack
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|arc| SharedPack(Arc::clone(arc))));
    let vision_ready = state
        .vision_index
        .lock()
        .map(|g| g.is_some())
        .unwrap_or(false);
    let mini_pill_mode = state.mini_pill_mode.load(Ordering::Relaxed);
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
            trail_start_ms: None,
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
                pack.as_ref().map(|p| p.0.total_markers),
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
        current_app_version: CURRENT_APP_VERSION.to_string(),
        upgraded_from_version: state.upgraded_from_version.clone(),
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
    let (online_mode, has_valid_pack, prev_markers, active_pack_dir_opt, active_dir_matches_cache) = {
        let cfg = snapshot_config(&state);
        let pack_info = state
            .pack
            .lock()
            .ok()
            .and_then(|p| p.as_ref().map(|pk| (pk.total_markers, PathBuf::from(&pk.pack_dir))));
        let valid = pack_info.as_ref().map(|(n, _)| *n > 0).unwrap_or(false);
        let dir_opt = pack_info.as_ref().map(|(_, dir)| dir.clone());
        let matches_cache = dir_opt
            .as_ref()
            .map(|dir| dir == &state.cache_dir)
            .unwrap_or(false);
        (
            cfg.online_cache_mode,
            valid,
            pack_info.filter(|(n, _)| *n > 0).map(|(n, _)| n),
            dir_opt,
            matches_cache,
        )
    };
    let installed_ref = match active_pack_dir_opt.as_deref() {
        Some(dir) => read_installed_pack_ref(dir),
        None => read_installed_pack_ref(&state.cache_dir),
    };

    // Silent background check never overrides a working, explicitly chosen offline local pack.
    // However, when local map data is missing or has 0 markers, ALWAYS proceed to auto-download.
    if silent && !online_mode && has_valid_pack {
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
    st.stage = Some(if has_valid_pack {
        "正在检测地图数据更新...".to_string()
    } else {
        "正在准备下载地图数据...".to_string()
    });
    set_and_emit_pack_update_status(&app, st.clone());

    let latest_sha_opt = match check_latest_upstream_sha(false).await {
        Ok(sha) => Some(sha),
        Err(err) => {
            if has_valid_pack {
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
            // When local data is missing/empty, still fall back to domestic mirrors with default ref.
            None
        }
    };

    st.checked_at_ms = Some(now_epoch_ms());
    st.latest_ref = latest_sha_opt.clone();

    if has_valid_pack
        && latest_sha_opt.is_some()
        && installed_ref.as_deref() == latest_sha_opt.as_deref()
    {
        if active_dir_matches_cache {
            clear_staged_pack_update(&state.cache_dir);
        }
        st.state = "upToDate".to_string();
        st.stage = None;
        st.error = None;
        set_and_emit_pack_update_status(&app, st.clone());
        return st;
    }

    // Newer map version discovered (or local data missing/0 markers) ->
    // - When a working local pack already exists (`has_valid_pack == true`): download & verify
    //   silently into `pack-cache-staged/` and emit `state = "ready"` so a non-intrusive topbar
    //   install icon & popover prompt the user (matching app updates) without disrupting gameplay.
    // - When local data is missing (fresh install): download & apply immediately.
    if has_valid_pack {
        if let Some(target_sha) = latest_sha_opt.as_deref() {
            if let Some(existing_staged) =
                find_valid_staged_pack_update(&state.cache_dir, installed_ref.as_deref())
            {
                if existing_staged.git_ref.eq_ignore_ascii_case(target_sha) {
                    st.state = "ready".to_string();
                    st.current_ref = installed_ref;
                    st.latest_ref = Some(existing_staged.git_ref);
                    st.total_markers = Some(existing_staged.total_markers);
                    st.previous_markers = prev_markers;
                    st.progress_pct = 100;
                    st.stage = None;
                    st.file = None;
                    st.error = None;
                    set_and_emit_pack_update_status(&app, st.clone());
                    return st;
                }
            }
        }

        st.state = "downloading".to_string();
        st.progress_pct = 0;
        st.stage = Some("发现新版地图数据，正在后台下载...".to_string());
        st.error = None;
        set_and_emit_pack_update_status(&app, st.clone());

        let cache_dir = state.cache_dir.clone();
        let active_dir_for_stage = active_pack_dir_opt.clone();
        let app_prog = app.clone();
        let base_st = st.clone();
        match stage_core_pack_update_for_ref(
            &cache_dir,
            active_dir_for_stage.as_deref(),
            latest_sha_opt.as_deref(),
            move |prog| {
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
            },
        )
        .await
        {
            Ok(staged) => {
                // If user switched to an offline local directory while silent staging was in flight,
                // discard the staged files and avoid clobbering their offline status.
                if silent && !snapshot_config(&state).online_cache_mode {
                    clear_staged_pack_update(&state.cache_dir);
                    return state
                        .pack_update_status
                        .lock()
                        .map(|u| u.clone())
                        .unwrap_or(st);
                }
                st.checked_at_ms = Some(now_epoch_ms());
                st.progress_pct = 100;
                st.stage = None;
                st.file = None;
                st.error = None;
                if !staged.staged_ready {
                    st.state = "upToDate".to_string();
                    st.current_ref = Some(staged.staged_ref.clone());
                    st.latest_ref = Some(staged.staged_ref);
                    st.total_markers = Some(staged.total_markers);
                } else {
                    st.state = "ready".to_string();
                    st.current_ref = installed_ref;
                    st.latest_ref = Some(staged.staged_ref);
                    st.total_markers = Some(staged.total_markers);
                    st.previous_markers = prev_markers;
                }
                set_and_emit_pack_update_status(&app, st.clone());
                return st;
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
                return st;
            }
        }
    }

    st.state = "downloading".to_string();
    st.progress_pct = 0;
    st.stage = Some("正在自动下载官方地图数据...".to_string());
    st.error = None;
    set_and_emit_pack_update_status(&app, st.clone());

    let cache_dir = state.cache_dir.clone();
    let app_prog = app.clone();
    let base_st = st.clone();
    match download_core_pack_for_ref(&cache_dir, latest_sha_opt.as_deref(), move |prog| {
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
            if outcome.pack.total_markers == 0 {
                st.checked_at_ms = Some(now_epoch_ms());
                st.state = "error".to_string();
                st.stage = None;
                st.file = None;
                st.error = Some("下载的地图数据包为空（0 处点位），请稍后重试".to_string());
                set_and_emit_pack_update_status(&app, st.clone());
                return st;
            }
            let new_markers = outcome.pack.total_markers;
            let revision = outcome.installed_ref.clone();
            let prev_count = prev_markers.unwrap_or(0);

            let pack_arc = Arc::new(outcome.pack);
            if let Ok(mut guard) = state.pack.lock() {
                *guard = Some(pack_arc.clone());
            }
            state.bump_mobile_pack();
            if let Ok(mut cfg_guard) = state.config.lock() {
                let cfg = Arc::make_mut(&mut *cfg_guard);
                cfg.active_pack_dir = Some(cache_dir.to_string_lossy().to_string());
                cfg.online_cache_mode = true;
                let _ = save_config(&state.data_dir, cfg);
                refresh_pack_route(&state, cfg);
            }

            if outcome.map_images_changed {
                invalidate_cached_vision_index_files(&state.data_dir);
            }
            if let Ok(mut idx_guard) = state.vision_index.lock() {
                *idx_guard = None;
            }
            build_vision_index_in_background(app.clone(), pack_arc.clone());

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
            let _ = app.emit_to("peek", "pack-revision-changed", revision.clone());
            emit_radar_data_snapshot(&app);
            let _ = app.emit_to(
                "main",
                "pack-updated",
                PackUpdatedPayload {
                    pack: SharedPack(Arc::clone(&pack_arc)),
                    revision,
                    total_markers: new_markers,
                    previous_markers: prev_count,
                    map_images_changed: true,
                    silent,
                },
            );
            sync_hud_window_and_hotkeys(&app, false);
            st
        }
        Err(err) => {
            st.checked_at_ms = Some(now_epoch_ms());
            // If no pack was loaded in memory yet, try recovering any valid local cache/bundled/backup
            // pack before failing so an upstream outage never bricks an existing installation.
            let mut usable_local_pack = has_valid_pack;
            if !usable_local_pack {
                if let Some(recovered) = try_recover_local_fallback_pack(&app) {
                    usable_local_pack = true;
                    st.current_ref = read_installed_pack_ref(Path::new(&recovered.pack_dir));
                    st.total_markers = Some(recovered.total_markers);
                }
            }
            // When local data is truly absent (fresh install), always surface the error so the user can retry.
            if silent && usable_local_pack {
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

#[tauri::command]
async fn install_staged_pack_update(app: AppHandle) -> Result<PackUpdateStatusPayload, String> {
    let state = app.state::<AppState>();
    if state
        .pack_update_busy
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return Err("地图数据正在同步中，请稍候片刻".to_string());
    }
    struct PackBusyGuard<'a>(&'a AtomicBool);
    impl Drop for PackBusyGuard<'_> {
        fn drop(&mut self) {
            self.0.store(false, Ordering::SeqCst);
        }
    }
    let _busy_guard = PackBusyGuard(&state.pack_update_busy);

    let (prev_markers, prev_ref, active_dir_matches_cache) = state
        .pack
        .lock()
        .ok()
        .and_then(|p| {
            p.as_ref().map(|pk| {
                let pdir = PathBuf::from(&pk.pack_dir);
                let pref = read_installed_pack_ref(&pdir);
                (pk.total_markers, pref, pdir == state.cache_dir)
            })
        })
        .unwrap_or((0, None, false));

    let cache_dir = state.cache_dir.clone();
    let outcome = match tokio::task::spawn_blocking(move || apply_staged_pack_update(&cache_dir))
        .await
        .map_err(|e| format!("应用新版地图数据任务异常: {}", e))
        .and_then(|r| r)
    {
        Ok(o) => o,
        Err(err) => {
            clear_staged_pack_update(&state.cache_dir);
            let mut err_st = PackUpdateStatusPayload::idle(
                prev_ref,
                if prev_markers > 0 { Some(prev_markers) } else { None },
            );
            err_st.state = "error".to_string();
            err_st.error = Some(err.clone());
            err_st.checked_at_ms = Some(now_epoch_ms());
            set_and_emit_pack_update_status(&app, err_st);
            return Err(err);
        }
    };

    let new_markers = outcome.pack.total_markers;
    let revision = outcome.installed_ref.clone();
    let pack_arc = Arc::new(outcome.pack);

    if let Ok(mut guard) = state.pack.lock() {
        *guard = Some(pack_arc.clone());
    }
    state.bump_mobile_pack();
    if let Ok(mut cfg_guard) = state.config.lock() {
        let cfg = Arc::make_mut(&mut *cfg_guard);
        cfg.active_pack_dir = Some(state.cache_dir.to_string_lossy().to_string());
        cfg.online_cache_mode = true;
        let _ = save_config(&state.data_dir, cfg);
        refresh_pack_route(&state, cfg);
    }

    let images_or_dir_changed = outcome.map_images_changed || !active_dir_matches_cache;
    if images_or_dir_changed {
        if outcome.map_images_changed {
            invalidate_cached_vision_index_files(&state.data_dir);
        }
        if let Ok(mut idx_guard) = state.vision_index.lock() {
            *idx_guard = None;
        }
        build_vision_index_in_background(app.clone(), pack_arc.clone());
    }

    let mut st = PackUpdateStatusPayload::idle(Some(revision.clone()), Some(new_markers));
    st.state = "updated".to_string();
    st.latest_ref = Some(revision.clone());
    st.previous_markers = Some(prev_markers);
    st.progress_pct = 100;
    st.checked_at_ms = Some(now_epoch_ms());
    set_and_emit_pack_update_status(&app, st.clone());

    let _ = app.emit_to("hud", "pack-revision-changed", revision.clone());
    let _ = app.emit_to("peek", "pack-revision-changed", revision.clone());
    emit_radar_data_snapshot(&app);
    let _ = app.emit_to(
        "main",
        "pack-updated",
        PackUpdatedPayload {
            pack: SharedPack(Arc::clone(&pack_arc)),
            revision,
            total_markers: new_markers,
            previous_markers: prev_markers,
            map_images_changed: images_or_dir_changed,
            silent: false,
        },
    );
    sync_hud_window_and_hotkeys(&app, false);
    Ok(st)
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
            trail_start_ms: None,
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

    let prev_pack_info = state.pack.lock().ok().and_then(|p| {
        p.as_ref().map(|pk| {
            (
                pk.total_markers,
                read_installed_pack_ref(Path::new(&pk.pack_dir)),
            )
        })
    });
    let prev_markers = prev_pack_info.as_ref().map(|(n, _)| *n);
    let cache_dir = state.cache_dir.clone();
    let app_for_emit = app.clone();
    let outcome = match download_core_pack_for_ref(&cache_dir, None, move |prog| {
        let _ = app_for_emit.emit_to("main", "pack-download-progress", prog);
    })
    .await
    {
        Ok(o) => o,
        Err(err) => {
            let (fallback_markers, fallback_ref) = if let Some((n, r)) = prev_pack_info {
                (Some(n), r)
            } else if let Some(recovered) = try_recover_local_fallback_pack(&app) {
                let r = read_installed_pack_ref(Path::new(&recovered.pack_dir));
                (Some(recovered.total_markers), r)
            } else {
                (None, read_installed_pack_ref(&cache_dir))
            };
            let mut st = PackUpdateStatusPayload::idle(fallback_ref, fallback_markers);
            st.state = "error".to_string();
            st.error = Some(err.clone());
            st.checked_at_ms = Some(now_epoch_ms());
            set_and_emit_pack_update_status(&app, st);
            return Err(err);
        }
    };

    let pack_arc = Arc::new(outcome.pack);
    if let Ok(mut guard) = state.pack.lock() {
        *guard = Some(pack_arc.clone());
    }
    state.bump_mobile_pack();
    if outcome.map_images_changed {
        invalidate_cached_vision_index_files(&state.data_dir);
    }
    if let Ok(mut idx_guard) = state.vision_index.lock() {
        *idx_guard = None;
    }
    if let Ok(mut cfg_guard) = state.config.lock() {
        let cfg = Arc::make_mut(&mut *cfg_guard);
        cfg.active_pack_dir = Some(cache_dir.to_string_lossy().to_string());
        cfg.online_cache_mode = true;
        let _ = save_config(&state.data_dir, cfg);
        refresh_pack_route(&state, cfg);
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
    let _ = app.emit_to("hud", "pack-revision-changed", outcome.installed_ref.clone());
    let _ = app.emit_to("peek", "pack-revision-changed", outcome.installed_ref);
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
    state.bump_mobile_pack();
    if let Ok(mut idx_guard) = state.vision_index.lock() {
        *idx_guard = None;
    }
    if let Ok(mut cfg_guard) = state.config.lock() {
        let cfg = Arc::make_mut(&mut *cfg_guard);
        cfg.active_pack_dir = Some(path);
        cfg.online_cache_mode = false;
        let _ = save_config(&state.data_dir, cfg);
        refresh_pack_route(&state, cfg);
    }

    clear_staged_pack_update(&state.cache_dir);
    set_and_emit_pack_update_status(
        &app,
        PackUpdateStatusPayload::idle(local_ref.clone(), Some(pack_arc.total_markers)),
    );
    let rev_str = local_ref.unwrap_or_else(|| now_epoch_ms().to_string());
    let _ = app.emit_to("hud", "pack-revision-changed", rev_str.clone());
    let _ = app.emit_to("peek", "pack-revision-changed", rev_str);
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
    let mut cfg_guard = state
        .config
        .lock()
        .map_err(|_| "配置锁获取失败".to_string())?;
    let cfg = Arc::make_mut(&mut *cfg_guard);
    let hotkeys_changed = patch.hotkey_toggle.is_some()
        || patch.hotkey_sync.is_some()
        || patch.hotkey_find_nearest.is_some()
        || patch.hotkey_quick_peek.is_some();
    let hud_hk_changed = patch.hud_hotkey_enabled.is_some() || patch.hud_hotkey_modifier.is_some();
    let hud_hk_reprobe = hotkeys_changed || hud_hk_changed || patch.hud_max_items.is_some();
    let capture_backend_changed = patch.capture_backend.is_some();
    let aot_changed = patch.always_on_top;
    let opacity_changed = patch.window_opacity;
    let ui_scale_changed = patch.ui_scale.map(storage::normalize_ui_scale);
    let route_changed = patch.active_pack_dir.is_some() || patch.online_cache_mode.is_some();
    let theme_changed = patch.theme_mode.is_some() || patch.accent_preset.is_some();
    let locale_changed = patch.locale.is_some();
    let peek_mode_changed = patch.quick_peek_mode.as_ref().is_some_and(|mode| mode != &cfg.quick_peek_mode)
        || patch.hotkey_quick_peek.as_ref().is_some_and(|key| key != &cfg.hotkey_quick_peek);
    let collapse_mode_changed = patch.collapse_mode.is_some();
    let deferred_view_changed = patch.only_deferred.is_some_and(|v| v != cfg.only_deferred);
    let radar_markers_changed = deferred_view_changed
        || patch.hidden_item_ids.is_some()
        || patch.elevation_filter.is_some()
        || patch.only_with_password.is_some();
    let trail_window_changed = patch.trail_window_minutes.is_some_and(|v| v != cfg.trail_window_minutes);
    let radar_display_changed = patch.show_elevation_badges.is_some()
        || patch.show_player_trail.is_some()
        || patch.trail_window_minutes.is_some()
        || patch.radar_rotate_with_heading.is_some()
        || patch.radar_zoom.is_some()
        || patch.radar_opacity.is_some();
    let live_track_turned_off = patch.live_track_player == Some(false);
    let live_track_changed = patch.live_track_player.is_some();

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
    if let Some(ref raw_peek) = patch.hotkey_quick_peek {
        let (_, canonical) = validate_primary_hotkey_spec(raw_peek)?;
        patch.hotkey_quick_peek = Some(canonical);
    }
    if let Some(ref raw_mg_toggle) = patch.hotkey_minigame_toggle {
        let (_, canonical) = validate_primary_hotkey_spec(raw_mg_toggle)?;
        patch.hotkey_minigame_toggle = Some(canonical);
    }
    if let Some(ref raw_mg_stop) = patch.hotkey_minigame_stop {
        let (_, canonical) = validate_primary_hotkey_spec(raw_mg_stop)?;
        patch.hotkey_minigame_stop = Some(canonical);
    }
    let minigame_hk_changed =
        patch.hotkey_minigame_toggle.is_some() || patch.hotkey_minigame_stop.is_some();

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
    let next_peek = patch
        .hotkey_quick_peek
        .as_deref()
        .unwrap_or(&cfg.hotkey_quick_peek)
        .to_string();

    let next_mg_toggle = patch
        .hotkey_minigame_toggle
        .as_deref()
        .unwrap_or(&cfg.hotkey_minigame_toggle)
        .to_string();
    let next_mg_stop = patch
        .hotkey_minigame_stop
        .as_deref()
        .unwrap_or(&cfg.hotkey_minigame_stop)
        .to_string();

    if hotkeys_changed || minigame_hk_changed || hud_hk_changed {
        let all_specs = [
            &next_toggle,
            &next_sync,
            &next_find,
            &next_peek,
            &next_mg_toggle,
            &next_mg_stop,
        ];
        let mut parsed_all = Vec::with_capacity(all_specs.len());
        for spec in all_specs {
            parsed_all.push(parse_hotkey_spec(spec)?);
        }
        for i in 0..parsed_all.len() {
            for j in (i + 1)..parsed_all.len() {
                if parsed_all[i] == parsed_all[j] {
                    return Err("全局快捷键不能重复设置为同一个组合键".to_string());
                }
            }
        }
        for spec in all_specs {
            if let Some(msg) =
                check_primary_vs_hud_hotkey_conflict(spec, eff_hud_enabled, &eff_hud_mod)
            {
                return Err(msg);
            }
        }
    }

    if hotkeys_changed {
        if let Ok(hk) = state.hotkeys.lock() {
            if let Some(ctrl) = hk.as_ref() {
                let status = ctrl.rebind(&next_toggle, &next_sync, &next_find, &next_peek)?;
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
    sync_config_hot_flags(&state, cfg);
    save_config(&state.data_dir, cfg)?;

    if minigame_hk_changed || hotkeys_changed {
        let stop_opt = if state.minigame.is_active() {
            Some(cfg.hotkey_minigame_stop.as_str())
        } else {
            None
        };
        if let Ok(hk) = state.hotkeys.lock() {
            if let Some(ctrl) = hk.as_ref() {
                let (_, armed) = ctrl.sync_minigame_hotkeys(Some(&cfg.hotkey_minigame_toggle), stop_opt);
                if stop_opt.is_some() && !armed {
                    state.minigame.request_stop(true);
                }
            }
        }
    }

    if route_changed {
        refresh_pack_route(&state, cfg);
    }
    if live_track_turned_off {
        let chg = state.availability.lock().ok().and_then(|mut a| a.on_idle());
        emit_availability_if_changed(&app, chg);
    }
    if live_track_changed {
        state.notify_mobile_pose();
    }
    if theme_changed || locale_changed {
        state.bump_mobile_ui();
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

    if hotkeys_changed || locale_changed {
        apply_tray_and_window_locale(&app, &cfg);
    }
    if locale_changed {
        let _ = app.emit("locale-changed", cfg.locale.clone());
    }
    if peek_mode_changed {
        hide_quick_peek_overlay(&app, None);
    }

    if aot_changed.is_some() || opacity_changed.is_some() || ui_scale_changed.is_some() {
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
                if let Some(pk) = app_c.get_webview_window("peek") {
                    #[cfg(not(windows))]
                    let _ = pk.set_always_on_top(aot);
                    if pk.is_visible().unwrap_or(false) {
                        configure_hud_window_exstyle(&pk, true, aot);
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
            if let Some(scale) = ui_scale_changed {
                if let Some(w) = app_c.get_webview_window("main") {
                    let _ = w.set_zoom(scale as f64);
                }
            }
        });
    }

    let out = cfg.clone();
    drop(cfg_guard);
    if deferred_view_changed {
        handle_progress_mutated_for_navigation(&app, None);
    }
    let _ = app.emit_to("main", "config-updated", out.clone());
    if radar_markers_changed || collapse_mode_changed {
        emit_radar_data_snapshot(&app);
    } else if radar_display_changed {
        emit_radar_display_settings(&app, &out);
    }
    if trail_window_changed {
        emit_player_pose_snapshot(&app);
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
    app: AppHandle,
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

    let updated = {
        let mut cfg_guard = state
            .config
            .lock()
            .map_err(|_| "配置锁获取失败".to_string())?;
        let cfg = Arc::make_mut(&mut *cfg_guard);
        cfg.minimap_roi_profiles.insert(bucket.clone(), clean.clone());
        cfg.minimap_calibration_completed = true;
        save_config(&state.data_dir, cfg)?;
        cfg.clone()
    };
    if let Ok(mut rt) = state.runtime_auto_roi.lock() {
        rt.remove(&bucket);
    }
    if let Ok(mut diag) = state.diagnostic.lock() {
        if diag.aspect_bucket == bucket {
            diag.roi_source = "manual".to_string();
            diag.active_roi = clean;
        }
    }
    let _ = app.emit_to("main", "config-updated", updated.clone());
    sync_hud_window_and_hotkeys(&app, true);
    if state.radar_visible.load(Ordering::Relaxed) {
        let app_r = app.clone();
        let aot = updated.always_on_top;
        let _ = app.run_on_main_thread(move || {
            let st = app_r.state::<AppState>();
            if let Some(radar_win) = app_r.get_webview_window("radar") {
                let (geom, phys) = resolve_current_radar_geometry(&radar_win, &st);
                apply_hud_window_rect_no_activate(&radar_win, &phys, aot);
                let _ = app_r.emit_to("radar", "radar-geometry-reset", geom);
            }
        });
    }
    Ok(updated)
}

#[tauri::command]
fn reset_minimap_roi_calibration(
    app: AppHandle,
    state: State<'_, AppState>,
    aspect_bucket: Option<String>,
) -> Result<AppConfig, String> {
    let target_bucket = aspect_bucket
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let updated = {
        let mut cfg_guard = state
            .config
            .lock()
            .map_err(|_| "配置锁获取失败".to_string())?;
        let cfg = Arc::make_mut(&mut *cfg_guard);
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
        save_config(&state.data_dir, cfg)?;
        cfg.clone()
    };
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
    let _ = app.emit_to("main", "config-updated", updated.clone());
    sync_hud_window_and_hotkeys(&app, true);
    if state.radar_visible.load(Ordering::Relaxed) {
        let app_r = app.clone();
        let aot = updated.always_on_top;
        let _ = app.run_on_main_thread(move || {
            let st = app_r.state::<AppState>();
            if let Some(radar_win) = app_r.get_webview_window("radar") {
                let (geom, phys) = resolve_current_radar_geometry(&radar_win, &st);
                apply_hud_window_rect_no_activate(&radar_win, &phys, aot);
                let _ = app_r.emit_to("radar", "radar-geometry-reset", geom);
            }
        });
    }
    Ok(updated)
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
    if suspended && state.minigame.is_active() {
        state.minigame.request_stop(true);
    }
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

    let (
        saved_toggle,
        saved_sync,
        saved_find,
        saved_peek,
        saved_mg_toggle,
        saved_mg_stop,
        hud_enabled,
        hud_mod,
    ) = state
        .config
        .lock()
        .map(|c| {
            (
                c.hotkey_toggle.clone(),
                c.hotkey_sync.clone(),
                c.hotkey_find_nearest.clone(),
                c.hotkey_quick_peek.clone(),
                c.hotkey_minigame_toggle.clone(),
                c.hotkey_minigame_stop.clone(),
                c.hud_hotkey_enabled,
                c.hud_hotkey_modifier.clone(),
            )
        })
        .unwrap_or_else(|_| {
            (
                "Alt+M".to_string(),
                "Alt+S".to_string(),
                "Alt+N".to_string(),
                "Alt+Q".to_string(),
                "Alt+G".to_string(),
                "Alt+F10".to_string(),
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
    if role != "quickPeek" {
        peers.push(("攻略大图快览", saved_peek));
    }
    if role != "minigameToggle" {
        peers.push(("小游戏辅助启停", saved_mg_toggle));
    }
    if role != "minigameStop" {
        peers.push(("小游戏自动执行急停", saved_mg_stop));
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

pub(crate) fn mutate_markers_collected_internal(
    app: &AppHandle,
    ids: Vec<String>,
    collected: bool,
    snapshot_reason: Option<String>,
    restore_deferred: Option<BTreeMap<String, String>>,
) -> Result<ProgressSummary, String> {
    let state = app.state::<AppState>();
    let summary = {
        let mut store = state
            .progress
            .lock()
            .map_err(|_| "进度锁获取失败".to_string())?;
        store.commit(&state.data_dir, |s| {
            if let (false, Some(reasons)) = (collected, restore_deferred) {
                for id in &ids {
                    s.undo_collection(id, reasons.get(id).map(String::as_str));
                }
            } else {
                s.set_collected(&ids, collected, snapshot_reason.as_deref());
            }
            Ok(())
        })?;
        store.to_summary()
    };
    state.bump_mobile_progress();
    handle_progress_mutated_for_navigation(app, None);
    let _ = app.emit_to("main", "progress-synced", summary.clone());
    emit_radar_markers_delta(app, &ids);
    sync_hud_window_and_hotkeys(app, false);
    Ok(summary)
}

#[tauri::command]
fn set_markers_collected(
    app: AppHandle,
    ids: Vec<String>,
    collected: bool,
    snapshot_reason: Option<String>,
    restore_deferred: Option<BTreeMap<String, String>>,
) -> Result<ProgressSummary, String> {
    mutate_markers_collected_internal(&app, ids, collected, snapshot_reason, restore_deferred)
}

pub(crate) fn mutate_marker_deferred_internal(
    app: &AppHandle,
    id: String,
    deferred: bool,
    reason: Option<String>,
) -> Result<ProgressSummary, String> {
    let state = app.state::<AppState>();
    let summary = {
        let mut store = state
            .progress
            .lock()
            .map_err(|_| "进度锁获取失败".to_string())?;
        store.commit(&state.data_dir, |s| {
            s.set_deferred(&id, deferred, reason.as_deref());
            Ok(())
        })?;
        store.to_summary()
    };
    state.bump_mobile_progress();
    handle_progress_mutated_for_navigation(app, if deferred { Some(id.as_str()) } else { None });
    let _ = app.emit_to("main", "progress-synced", summary.clone());
    emit_radar_markers_delta(app, &[id]);
    sync_hud_window_and_hotkeys(app, false);
    Ok(summary)
}

#[tauri::command]
fn set_marker_deferred(
    app: AppHandle,
    id: String,
    deferred: bool,
    reason: Option<String>,
) -> Result<ProgressSummary, String> {
    mutate_marker_deferred_internal(&app, id, deferred, reason)
}

pub(crate) fn pin_navigation_target_internal(
    app: &AppHandle,
    marker_id: String,
) -> Result<NavigationStatePayload, String> {
    let state = app.state::<AppState>();
    if let Ok(mut nav) = state.navigation.lock() {
        nav.pause_route();
        nav.pin_marker(marker_id, false);
    }
    let next = resolve_and_emit_navigation_state(app, true);
    sync_hud_window_and_hotkeys(app, false);
    Ok(next)
}

#[tauri::command]
fn pin_navigation_target(
    app: AppHandle,
    marker_id: String,
) -> Result<NavigationStatePayload, String> {
    pin_navigation_target_internal(&app, marker_id)
}

#[tauri::command]
fn find_nearest_collectible(app: AppHandle) -> NavigationStatePayload {
    perform_find_nearest_collectible(&app)
}

pub(crate) fn skip_navigation_target_internal(app: &AppHandle) -> NavigationStatePayload {
    let state = app.state::<AppState>();
    let cfg = snapshot_config(&state);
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

    let mut skipped_route_id: Option<String> = None;
    if let Some(pack) = pack_opt.as_ref() {
        if let Ok(progress_guard) = state.progress.lock() {
            if let Ok(mut nav_guard) = state.navigation.lock() {
                if nav_guard.route.as_ref().is_some_and(|r| r.running) {
                    skipped_route_id = nav_guard.pinned_id().map(str::to_string);
                }
                let _ = nav_guard.skip_current(pose_opt.as_ref(), pack, &progress_guard, &cfg);
            }
        }
    }
    let next = resolve_and_emit_navigation_state(app, true);
    if let Some(skipped_id) = skipped_route_id {
        emit_radar_markers_delta(app, &[skipped_id]);
    }
    sync_hud_window_and_hotkeys(app, false);
    next
}

#[tauri::command]
fn skip_navigation_target(app: AppHandle) -> NavigationStatePayload {
    skip_navigation_target_internal(&app)
}

pub(crate) fn clear_navigation_target_internal(app: &AppHandle) -> NavigationStatePayload {
    let state = app.state::<AppState>();
    if let Ok(mut nav) = state.navigation.lock() {
        nav.pause_route();
        nav.clear();
    }
    let next = resolve_and_emit_navigation_state(app, true);
    sync_hud_window_and_hotkeys(app, false);
    next
}

#[tauri::command]
fn clear_navigation_target(app: AppHandle) -> NavigationStatePayload {
    clear_navigation_target_internal(&app)
}

pub(crate) fn mutate_marker_note_internal(
    app: &AppHandle,
    id: String,
    note: String,
) -> Result<ProgressSummary, String> {
    let state = app.state::<AppState>();
    let summary = {
        let mut store = state
            .progress
            .lock()
            .map_err(|_| "进度锁获取失败".to_string())?;
        store.commit(&state.data_dir, |s| {
            s.set_note(&id, note);
            Ok(())
        })?;
        store.to_summary()
    };
    state.bump_mobile_progress();
    let _ = app.emit_to("main", "progress-synced", summary.clone());
    sync_hud_window_and_hotkeys(app, false);
    Ok(summary)
}

#[tauri::command]
fn save_marker_note(
    app: AppHandle,
    id: String,
    note: String,
) -> Result<ProgressSummary, String> {
    mutate_marker_note_internal(&app, id, note)
}

pub(crate) fn mutate_marker_elevation_internal(
    app: &AppHandle,
    id: String,
    level: Option<String>,
) -> Result<ProgressSummary, String> {
    let state = app.state::<AppState>();
    let summary = {
        let mut store = state
            .progress
            .lock()
            .map_err(|_| "进度锁获取失败".to_string())?;
        store.commit(&state.data_dir, |s| s.set_elevation_override(&id, level.as_deref()))?;
        store.to_summary()
    };
    state.bump_mobile_progress();
    let _ = app.emit_to("main", "progress-synced", summary.clone());
    emit_radar_markers_delta(app, &[id]);
    sync_hud_window_and_hotkeys(app, false);
    Ok(summary)
}

#[tauri::command]
fn save_marker_elevation(
    app: AppHandle,
    id: String,
    level: Option<String>,
) -> Result<ProgressSummary, String> {
    mutate_marker_elevation_internal(&app, id, level)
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
        let mut summary = store.commit(&state.data_dir, |s| s.import_gucia_json(&raw_json))?;
        summary.summary.storage_status = store.storage_status;
        summary
    };
    state.bump_mobile_progress();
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
        store.commit(&state.data_dir, |s| s.restore_snapshot(index))?;
        store.to_summary()
    };
    state.bump_mobile_progress();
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
        store.commit(&state.data_dir, |s| {
            s.reset_all();
            Ok(())
        })?;
        store.to_summary()
    };
    state.bump_mobile_progress();
    if let Ok(mut nav) = state.navigation.lock() {
        nav.clear();
        nav.route = None;
        nav.preview = None;
        nav.route_dirty = true;
    }
    routes::publish(&app);
    let _ = resolve_and_emit_navigation_state(&app, true);
    emit_radar_data_snapshot(&app);
    sync_hud_window_and_hotkeys(&app, true);
    Ok(summary)
}

#[tauri::command]
async fn get_radar_initial_state(app: AppHandle) -> Result<RadarBootstrapPayload, String> {
    let app_c = app.clone();
    on_main_thread(&app, move || -> Result<RadarBootstrapPayload, String> {
        let st = app_c.state::<AppState>();
        let cfg = snapshot_config(&st);
        let interactive = !st.radar_click_through.load(Ordering::Relaxed);
        let visible = st.radar_visible.load(Ordering::Relaxed);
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
                trail_start_ms: None,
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
        let pack_opt = st.pack.lock().ok().and_then(|g| g.clone());
        let avail_in_room = tracking_availability.status == "in_room";
        let pose_for_route = st
            .tracker
            .lock()
            .ok()
            .and_then(|tr| tr.latest_hud_pose(avail_in_room));
        let route = match pack_opt.as_ref() {
            Some(pack) => st
                .navigation
                .lock()
                .ok()
                .map(|nav| {
                    routes::build_radar_route_payload(
                        nav.route.as_ref(),
                        pack,
                        pose_for_route.as_ref(),
                    )
                })
                .unwrap_or_else(RadarRoutePayload::inactive),
            None => RadarRoutePayload::inactive(),
        };

        Ok(RadarBootstrapPayload {
            theme_mode: cfg.theme_mode.clone(),
            accent_preset: cfg.accent_preset.clone(),
            locale: cfg.locale.clone(),
            visible,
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
            route,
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
        let aot = st.cfg_always_on_top.load(Ordering::Relaxed);
        apply_hud_window_rect_no_activate(&radar_win, &phys_rect, aot);

        let mut realign_hud = false;
        if persist {
            if let Ok(mut cfg_guard) = st.config.lock() {
                let cfg = Arc::make_mut(&mut *cfg_guard);
                cfg.radar_bounds = Some(WindowRect {
                    x: geom.x,
                    y: geom.y,
                    width: geom.width,
                    height: geom.height,
                });
                realign_hud = cfg.hud_bounds.is_none();
                let _ = save_config(&st.data_dir, cfg);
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
        if let Ok(mut cfg_guard) = st.config.lock() {
            let cfg = Arc::make_mut(&mut *cfg_guard);
            cfg.radar_bounds = None;
            let _ = save_config(&st.data_dir, cfg);
        }
        let aot = st.cfg_always_on_top.load(Ordering::Relaxed);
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
        let (theme_mode, accent_preset, locale) = st
            .config
            .lock()
            .map(|c| (c.theme_mode.clone(), c.accent_preset.clone(), c.locale.clone()))
            .unwrap_or_else(|_| ("dark".to_string(), "cobalt".to_string(), "auto".to_string()));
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
        let pack_revision = st
            .pack_update_status
            .lock()
            .ok()
            .and_then(|s| s.current_ref.clone())
            .unwrap_or_else(|| "local".to_string());
        Ok(HudBootstrapPayload {
            theme_mode,
            accent_preset,
            locale,
            pack_revision,
            interactive,
            geometry,
            snapshot,
        })
    })
    .await?
}

#[tauri::command]
fn get_pill_initial_state(state: State<'_, AppState>) -> PillBootstrapPayload {
    let locale = state
        .config
        .lock()
        .map(|c| c.locale.clone())
        .unwrap_or_else(|_| "auto".to_string());
    PillBootstrapPayload { locale }
}

#[tauri::command]
fn get_quick_peek_initial_state(state: State<'_, AppState>) -> QuickPeekBootstrapPayload {
    let (theme_mode, accent_preset, locale) = state
        .config
        .lock()
        .map(|c| (c.theme_mode.clone(), c.accent_preset.clone(), c.locale.clone()))
        .unwrap_or_else(|_| ("dark".to_string(), "cobalt".to_string(), "auto".to_string()));
    let pack_revision = state
        .pack_update_status
        .lock()
        .ok()
        .and_then(|s| s.current_ref.clone())
        .unwrap_or_else(|| "local".to_string());
    let payload = state
        .last_peek_payload
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default();
    QuickPeekBootstrapPayload {
        theme_mode,
        accent_preset,
        locale,
        pack_revision,
        payload,
    }
}

#[tauri::command]
async fn peek_sync_height(app: AppHandle, height: u32) -> Result<(), String> {
    let clamped = height.clamp(PEEK_MIN_HEIGHT, PEEK_MAX_HEIGHT);
    let state = app.state::<AppState>();
    state.peek_height.store(clamped as u64, Ordering::SeqCst);
    if !state.peek_visible.load(Ordering::Relaxed) {
        return Ok(());
    }
    let aot = state.config.lock().map(|c| c.always_on_top).unwrap_or(true);
    let app_c = app.clone();
    let _ = on_main_thread(&app, move || {
        let st = app_c.state::<AppState>();
        if !st.peek_visible.load(Ordering::Relaxed) {
            return;
        }
        if let Some(peek_win) = app_c.get_webview_window("peek") {
            let phys_rect = compute_peek_window_rect(&peek_win, &app_c, &st, clamped);
            apply_hud_window_rect_no_activate(&peek_win, &phys_rect, aot);
        }
    })
    .await;
    Ok(())
}

#[tauri::command]
fn open_project_github(state: State<'_, AppState>) -> Result<(), String> {
    if state.selftest_mode {
        return Ok(());
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::process::Command::new("rundll32.exe")
            .args(["url.dll,FileProtocolHandler", PROJECT_GITHUB_URL])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| format!("无法打开浏览器: {}", e))?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        Err("仅支持 Windows 平台打开默认浏览器".to_string())
    }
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
    let was_pill = state.mini_pill_mode.load(Ordering::Relaxed);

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
async fn hud_sync_height(app: AppHandle, visible_height: u32) -> Result<Option<HudGeometry>, String> {
    let app_c = app.clone();
    on_main_thread(&app, move || -> Result<Option<HudGeometry>, String> {
        let st = app_c.state::<AppState>();
        // Preview sizes are explicit. Do not replace them with the user's saved geometry.
        if st.selftest_overlay_lock.load(Ordering::Relaxed) {
            return Ok(None);
        }
        if st.hud_resizing.load(Ordering::Relaxed) {
            let hud_win = app_c
                .get_webview_window("hud")
                .ok_or_else(|| "HUD 窗口不存在".to_string())?;
            return Ok(Some(resolve_current_hud_geometry(&hud_win, &st, None).0));
        }
        let hud_win = app_c
            .get_webview_window("hud")
            .ok_or_else(|| "HUD 窗口不存在".to_string())?;
        let rv_rect = if st.minigame.redvine_active() {
            st.minigame_overlay_rect
                .lock()
                .ok()
                .and_then(|g| g.clone())
        } else {
            None
        };
        let (geom, phys_rect) = if let Some(game_rect) = rv_rect {
            resolve_redvine_hud_geometry(&hud_win, &st, &game_rect, Some(visible_height.max(56)))
        } else {
            resolve_current_hud_geometry(&hud_win, &st, Some(visible_height.max(56)))
        };
        st.hud_visible_height
            .store(geom.visible_height as u64, Ordering::SeqCst);
        let aot = st.config.lock().map(|c| c.always_on_top).unwrap_or(true);
        if st.minigame.redvine_active() {
            apply_minigame_overlay_rect_dpi_safe(&hud_win, &phys_rect, aot);
        } else {
            apply_hud_window_rect_no_activate(&hud_win, &phys_rect, aot);
        }
        Ok(Some(geom))
    })
    .await?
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
        let aot = st.cfg_always_on_top.load(Ordering::Relaxed);
        apply_hud_window_rect_no_activate(&hud_win, &phys_rect, aot);

        if persist {
            if let Ok(mut cfg_guard) = st.config.lock() {
                let cfg = Arc::make_mut(&mut *cfg_guard);
                cfg.hud_bounds = Some(WindowRect {
                    x: geom.x,
                    y: geom.y,
                    width: geom.width,
                    height: geom.max_height,
                });
                let _ = save_config(&st.data_dir, cfg);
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
        if let Ok(mut cfg_guard) = st.config.lock() {
            let cfg = Arc::make_mut(&mut *cfg_guard);
            cfg.hud_bounds = None;
            let _ = save_config(&st.data_dir, cfg);
        }
        st.hud_visible_height
            .store(HUD_DEFAULT_MAX_HEIGHT as u64, Ordering::SeqCst);
        let aot = st.cfg_always_on_top.load(Ordering::Relaxed);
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

            if let Ok(mut cfg_guard) = state.config.lock() {
                let cfg = Arc::make_mut(&mut *cfg_guard);
                cfg.was_maximized = false;
                cfg.expanded_bounds = Some(target_rect);
                let _ = save_config(&state.data_dir, cfg);
            }
            emit_window_anim(&app, "idle", false, 0);
            return Ok(false);
        } else {
            // Save pre-maximize windowed bounds so future restore returns here precisely.
            if let Ok(mut cfg_guard) = state.config.lock() {
                let cfg = Arc::make_mut(&mut *cfg_guard);
                cfg.expanded_bounds = Some(start_rect.clone());
                let _ = save_config(&state.data_dir, cfg);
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

            if let Ok(mut cfg_guard) = state.config.lock() {
                let cfg = Arc::make_mut(&mut *cfg_guard);
                cfg.was_maximized = true;
                let _ = save_config(&state.data_dir, cfg);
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
        let prev_pill = st.mini_pill_mode.swap(false, Ordering::SeqCst);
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
    hide_quick_peek_overlay(&app, None);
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
        Some("peek") => "peek",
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

    let rect = rect_opt.ok_or_else(|| format!("自检截图时窗口不可见: {target_label}"))?;

    let out_dir = PathBuf::from(shot_dir_raw);
    let out_path = out_dir.join(format!("{}.png", clean_name));
    tokio::task::spawn_blocking(move || -> Result<bool, String> {
        std::fs::create_dir_all(&out_dir).map_err(|e| format!("创建自检截图目录失败: {e}"))?;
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
        let vis_h = visible_height.unwrap_or(max_h).clamp(80, max_h + 72);
        st.hud_visible_height.store(vis_h as u64, Ordering::SeqCst);
        let (geom, phys_rect) = compute_hud_geometry_clamped(&hud_win, &st, 120, 120, w, max_h, vis_h);
        let _ = app_c.emit_to("hud", "hud-geometry-updated", geom);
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
    route: Option<RadarRoutePayload>,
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
        let _ = app.emit_to(
            "radar",
            "radar-route-updated",
            route.unwrap_or_else(RadarRoutePayload::inactive),
        );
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
async fn selftest_preview_peek(
    app: AppHandle,
    state: State<'_, AppState>,
    show: bool,
    payload: Option<QuickPeekPayload>,
) -> Result<bool, String> {
    if !state.selftest_mode {
        return Ok(false);
    }
    state.selftest_overlay_lock.store(show, Ordering::SeqCst);
    state.peek_visible.store(show, Ordering::SeqCst);
    if let Some(p) = payload {
        if let Ok(mut g) = state.last_peek_payload.lock() {
            *g = p.clone();
        }
        let _ = app.emit_to("peek", "quick-peek-updated", p);
    } else if !show {
        let mut hidden_p = QuickPeekPayload::default();
        hidden_p.visible = false;
        let _ = app.emit_to("peek", "quick-peek-updated", hidden_p);
    }

    let app_c = app.clone();
    on_main_thread(&app, move || {
        let st = app_c.state::<AppState>();
        let Some(peek_win) = app_c.get_webview_window("peek") else {
            return false;
        };
        if !show {
            hide_hud_window_cleanly(&peek_win);
            return true;
        }
        let h = st
            .peek_height
            .load(Ordering::Relaxed)
            .clamp(PEEK_MIN_HEIGHT as u64, PEEK_MAX_HEIGHT as u64) as u32;
        let phys_rect = compute_peek_window_rect(&peek_win, &app_c, &st, h);
        disable_dwm_transitions(&peek_win);
        apply_hud_window_rect_no_activate(&peek_win, &phys_rect, true);
        show_hud_window_no_activate(&peek_win, true, true);
        true
    })
    .await
}

#[tauri::command]
fn finish_selftest(app: AppHandle, state: State<'_, AppState>, passed: bool, report_json: String) {
    let _ = std::fs::write(state.data_dir.join("selftest_report.json"), report_json);
    app.exit(if passed { 0 } else { 2 });
}

#[tauri::command]
fn selftest_seed_live_pose(
    state: State<'_, AppState>,
    clear: Option<bool>,
    target_kind: Option<String>,
    scene_id: Option<String>,
    floor_id: Option<String>,
    lat: Option<f64>,
    lng: Option<f64>,
) -> Result<bool, String> {
    if !state.selftest_mode {
        return Ok(false);
    }
    if clear.unwrap_or(false) {
        if let Ok(mut tr) = state.tracker.lock() {
            tr.clear_trail();
        }
        if let Ok(mut av) = state.availability.lock() {
            av.on_idle();
        }
        state.notify_mobile_pose();
        return Ok(true);
    }
    let tk = target_kind.unwrap_or_else(|| "surface".to_string());
    let la = lat.unwrap_or(2048.0);
    let ln = lng.unwrap_or(3072.0);
    let img_h = if tk == "indoor" {
        state
            .pack
            .lock()
            .ok()
            .and_then(|g| {
                g.as_ref().and_then(|p| {
                    p.floor_height(scene_id.as_deref()?, floor_id.as_deref()?)
                })
            })
            .unwrap_or(1024.0)
    } else {
        4096.0
    };
    let map_px = [ln, (img_h - la).max(0.0)];
    if let Ok(mut tr) = state.tracker.lock() {
        tr.ingest_viewport_player_calibration(
            &tk,
            scene_id,
            floor_id,
            map_px,
            [la, ln],
            0.0,
            now_epoch_ms(),
        );
    }
    if let Ok(mut av) = state.availability.lock() {
        av.on_matched();
    }
    state.notify_mobile_pose();
    Ok(true)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MinigameOverlayBootstrapPayload {
    pub theme_mode: String,
    pub accent_preset: String,
    pub locale: String,
    pub payload: minigame::MinigameOverlayPayload,
}

#[cfg(windows)]
fn set_window_capture_excluded(win: &tauri::WebviewWindow, excluded: bool) -> bool {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE, WDA_NONE,
    };
    let Ok(hwnd) = win.hwnd() else {
        return false;
    };
    let affinity = if excluded {
        WDA_EXCLUDEFROMCAPTURE
    } else {
        WDA_NONE
    };
    unsafe { SetWindowDisplayAffinity(hwnd.0 as HWND, affinity) != 0 }
}

#[cfg(not(windows))]
fn set_window_capture_excluded(_win: &tauri::WebviewWindow, _excluded: bool) -> bool {
    false
}

#[cfg(windows)]
fn apply_minigame_overlay_rect_dpi_safe(
    win: &tauri::WebviewWindow,
    rect: &WindowRect,
    always_on_top: bool,
) {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowRect;

    apply_hud_window_rect_no_activate(win, rect, always_on_top);
    // Moving a Per-Monitor-v2 WebView2 window across monitors with different DPI scales can
    // trigger a WM_DPICHANGED resize that overrides our requested physical rect; re-apply once
    // if the resulting window rectangle drifted.
    if let Ok(hwnd) = win.hwnd() {
        let mut actual: RECT = unsafe { std::mem::zeroed() };
        if unsafe { GetWindowRect(hwnd.0 as windows_sys::Win32::Foundation::HWND, &mut actual) } != 0 {
            let aw = (actual.right - actual.left).max(0) as u32;
            let ah = (actual.bottom - actual.top).max(0) as u32;
            if actual.left != rect.x
                || actual.top != rect.y
                || aw != rect.width.max(1)
                || ah != rect.height.max(1)
            {
                apply_hud_window_rect_no_activate(win, rect, always_on_top);
            }
        }
    }
}

#[cfg(not(windows))]
fn apply_minigame_overlay_rect_dpi_safe(
    win: &tauri::WebviewWindow,
    rect: &WindowRect,
    always_on_top: bool,
) {
    apply_hud_window_rect_no_activate(win, rect, always_on_top);
}

/// Resolves HUD geometry for Red Vine advice anchored on the same monitor as the game window
/// when the user has not manually positioned the HUD, avoiding covering the center cards/shop.
fn resolve_redvine_hud_geometry(
    hud_win: &tauri::WebviewWindow,
    state: &AppState,
    game_rect: &WindowRect,
    override_visible_height: Option<u32>,
) -> (HudGeometry, WindowRect) {
    let saved_bounds = state
        .config
        .lock()
        .ok()
        .and_then(|c| c.hud_bounds.clone());
    if saved_bounds.is_some() {
        return resolve_current_hud_geometry(hud_win, state, override_visible_height);
    }
    let vis_h = override_visible_height
        .unwrap_or_else(|| state.hud_visible_height.load(Ordering::Relaxed) as u32)
        .max(160);
    let probe_x = game_rect.x + (game_rect.width as i32 / 2);
    let probe_y = game_rect.y + (game_rect.height as i32 / 2);
    let (work_phys, scale) = work_area_and_scale_for_phys_point(hud_win, probe_x, probe_y);
    let work_log = LogicalRect {
        x: (work_phys.x as f64 / scale).round() as i32,
        y: (work_phys.y as f64 / scale).round() as i32,
        w: (work_phys.width as f64 / scale).round() as i32,
        h: (work_phys.height as f64 / scale).round() as i32,
    };
    let width = HUD_DEFAULT_WIDTH.min((work_log.w - 24).max(HUD_MIN_WIDTH as i32) as u32);
    let max_height = HUD_DEFAULT_MAX_HEIGHT.min((work_log.h - 48).max(HUD_MIN_HEIGHT as i32) as u32);
    let visible_height = vis_h.clamp(HUD_MIN_HEIGHT, max_height);
    // Anchor at the lower-right edge of the game monitor work area (open margin away from center
    // cards, shop offers, left informants, and top-right score/seals).
    let x = (work_log.x + work_log.w - width as i32 - 14).max(work_log.x + 14);
    let y = (work_log.y + work_log.h - visible_height as i32 - 20).max(work_log.y + 14);
    let geom = HudGeometry {
        x,
        y,
        width,
        max_height,
        visible_height,
        avoided_minimap: true,
    };
    let phys = hud_geometry_to_phys_rect(&geom, scale);
    (geom, phys)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct RedvineOverlayMeta {
    mode: minigame::MinigameRunMode,
    phase_label: String,
    summary: String,
    hotkey_toggle: String,
    hotkey_stop: String,
}

fn sync_minigame_overlay_window(app: &AppHandle, payload: &minigame::MinigameOverlayPayload) {
    let is_redvine = payload.game == minigame::MinigameKind::RedVine;
    if let Some(advice) = &payload.redvine {
        let _ = app.emit_to("hud", "redvine-advice", advice);
        let _ = app.emit_to("main", "redvine-advice", advice);
    }
    if is_redvine {
        if payload.active {
            let meta = RedvineOverlayMeta {
                mode: payload.mode,
                phase_label: payload.phase_label.clone(),
                summary: payload.summary.clone(),
                hotkey_toggle: payload.hotkey_toggle.clone(),
                hotkey_stop: payload.hotkey_stop.clone(),
            };
            let _ = app.emit_to("hud", "redvine-overlay-meta", meta);
        } else if payload.redvine.is_none() {
            let _ = app.emit_to("hud", "redvine-overlay-meta", ());
        }
    }
    let _ = app.emit_to("minigame", "minigame-overlay-update", payload.clone());
    let active = payload.active;
    let payload_excl = payload.exclude_overlays_from_capture;
    let rect = WindowRect {
        x: payload.client_rect[0],
        y: payload.client_rect[1],
        width: payload.client_rect[2].max(320) as u32,
        height: payload.client_rect[3].max(180) as u32,
    };
    let app_c = app.clone();
    let show_advice = payload.redvine.is_some();
    let _ = app.run_on_main_thread(move || {
        let st = app_c.state::<AppState>();
        let aot = st.cfg_always_on_top.load(Ordering::Relaxed);
        let verify_mode = st.minigame_verify_mode.load(Ordering::Relaxed);
        let want_excl = !verify_mode && payload_excl;
        let prev_excl = st.minigame_capture_excluded.swap(want_excl, Ordering::SeqCst);
        let excl_changed = prev_excl != want_excl;

        if (show_advice || is_redvine) && st.minigame.redvine_active() {
            if let Some(hud) = app_c.get_webview_window("hud") {
                if active {
                    let was_synced = st.redvine_hud_synced.swap(true, Ordering::SeqCst);
                    let was_hud_vis = st.hud_visible.swap(true, Ordering::SeqCst);
                    let native_vis = hud.is_visible().unwrap_or(false);
                    if !was_synced || !was_hud_vis || !native_vis {
                        let (geom, area) = resolve_redvine_hud_geometry(&hud, &st, &rect, None);
                        let _ = set_window_capture_excluded(&hud, want_excl);
                        apply_minigame_overlay_rect_dpi_safe(&hud, &area, aot);
                        st.hud_click_through.store(true, Ordering::SeqCst);
                        show_hud_window_no_activate(&hud, true, aot);
                        let _ = app_c.emit_to("hud", "hud-interactive-changed", false);
                        let _ = app_c.emit_to("hud", "hud-geometry-updated", geom);
                    } else if excl_changed {
                        let _ = set_window_capture_excluded(&hud, want_excl);
                    }
                } else {
                    st.redvine_hud_synced.store(false, Ordering::SeqCst);
                    let hud_dragging = !st.hud_click_through.load(Ordering::Relaxed)
                        || hud.is_focused().unwrap_or(false);
                    if !hud_dragging && st.hud_visible.swap(false, Ordering::SeqCst) {
                        hide_hud_window_cleanly(&hud);
                    }
                }
            }
        }
        if let Some(win) = app_c.get_webview_window("minigame") {
            if active {
                let was_visible = st.minigame_overlay_visible.swap(true, Ordering::SeqCst);
                let rect_changed = st
                    .minigame_overlay_rect
                    .lock()
                    .ok()
                    .map(|mut g| {
                        let changed = g.as_ref() != Some(&rect);
                        if changed {
                            *g = Some(rect.clone());
                        }
                        changed
                    })
                    .unwrap_or(true);
                if !was_visible || rect_changed {
                    disable_dwm_transitions(&win);
                    apply_minigame_overlay_rect_dpi_safe(&win, &rect, aot);
                }
                if !was_visible || excl_changed {
                    let _ = set_window_capture_excluded(&win, want_excl);
                }
                if !was_visible {
                    let _ = win.set_ignore_cursor_events(true);
                    show_hud_window_no_activate(&win, true, aot);
                    let _ = win.set_ignore_cursor_events(true);
                }
            } else {
                st.minigame_overlay_visible.store(false, Ordering::SeqCst);
                if let Ok(mut g) = st.minigame_overlay_rect.lock() {
                    *g = None;
                }
                hide_hud_window_cleanly(&win);
            }
        }
    });
}

fn resolve_notice_overlay_rect(app: &AppHandle, preferred: Option<ScreenRect>) -> [i32; 4] {
    if let Some(r) = preferred {
        return [r.x, r.y, r.w.max(320) as i32, r.h.max(180) as i32];
    }
    if let Some(info) = inspect_game_window(None, |_, _| None) {
        let r = info.client_rect;
        return [r.x, r.y, r.w.max(320) as i32, r.h.max(180) as i32];
    }
    if let Some(win) = app.get_webview_window("minigame") {
        if let Ok(Some(mon)) = win.primary_monitor() {
            let pos = mon.position();
            let sz = mon.size();
            return [pos.x, pos.y, sz.width.max(640) as i32, sz.height.max(360) as i32];
        }
    }
    [0, 0, 1280, 720]
}

fn show_minigame_overlay_notice(
    app: &AppHandle,
    game: minigame::MinigameKind,
    preferred_rect: Option<ScreenRect>,
    phase_label: String,
    reason: String,
    duration_ms: u64,
) {
    let state = app.state::<AppState>();
    let cfg = snapshot_config(&state);
    let seq = state.minigame_notice_seq.fetch_add(1, Ordering::SeqCst) + 1;
    if !find_game_window_hwnd().is_some_and(minigame::input_exec::is_window_foreground) {
        let mut hidden = state.minigame.overlay_snapshot();
        hidden.active = false;
        sync_minigame_overlay_window(app, &hidden);
        return;
    }
    let client_rect = resolve_notice_overlay_rect(app, preferred_rect);
    let notice_screen = ScreenRect {
        x: client_rect[0],
        y: client_rect[1],
        w: client_rect[2].max(320) as u32,
        h: client_rect[3].max(180) as u32,
    };
    let notice_excl = !screen_capture::resolve_capture_decision(&cfg.capture_backend, notice_screen, false)
        .backend
        .is_wgc();
    let payload = minigame::MinigameOverlayPayload {
        active: true,
        game,
        mode: minigame::MinigameRunMode::parse(
            &cfg.minigame_mode,
            cfg.minigame_auto_risk_accepted,
        ),
        phase_label,
        summary: reason.clone(),
        hotkey_toggle: cfg.hotkey_minigame_toggle.clone(),
        hotkey_stop: cfg.hotkey_minigame_stop.clone(),
        stop_reason: Some(reason),
        client_rect,
        annotations: Vec::new(),
        qte_telemetry: None,
        coffee_stats: None,
        redvine: None,
        exclude_overlays_from_capture: notice_excl,
    };
    sync_minigame_overlay_window(app, &payload);

    let app_hide = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(duration_ms)).await;
        let st = app_hide.state::<AppState>();
        if !st.minigame.is_active() && st.minigame_notice_seq.load(Ordering::SeqCst) == seq {
            let mut hide_payload = payload;
            hide_payload.active = false;
            sync_minigame_overlay_window(&app_hide, &hide_payload);
        }
    });
}

fn release_hotkeys_and_exit_soon(app: &AppHandle) {
    let state = app.state::<AppState>();
    if let Ok(mut hk) = state.hotkeys.lock() {
        *hk = None;
    }
    let app_exit = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(90)).await;
        app_exit.exit(0);
    });
}

async fn request_uac_relaunch_internal(
    app: &AppHandle,
    resume_game: Option<String>,
) -> Result<(), String> {
    let state = app.state::<AppState>();
    if state
        .minigame_uac_busy
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return Err("正在等待管理员权限授权，请先确认系统 UAC 弹窗".to_string());
    }

    let res = tokio::task::spawn_blocking(move || {
        minigame::input_exec::relaunch_self_as_admin(resume_game.as_deref())
    })
    .await
    .map_err(|e| format!("拉起管理员授权异常: {}", e))?;

    match res {
        Ok(()) => {
            release_hotkeys_and_exit_soon(app);
            Ok(())
        }
        Err(err) => {
            state.minigame_uac_busy.store(false, Ordering::SeqCst);
            Err(err)
        }
    }
}

fn sync_minigame_hotkeys_now(app: &AppHandle, stop_active: bool) -> bool {
    let state = app.state::<AppState>();
    let cfg = snapshot_config(&state);
    if let Ok(hk) = state.hotkeys.lock() {
        if let Some(ctrl) = hk.as_ref() {
            let stop_spec = if stop_active {
                Some(cfg.hotkey_minigame_stop.as_str())
            } else {
                None
            };
            return ctrl.sync_minigame_hotkeys(Some(&cfg.hotkey_minigame_toggle), stop_spec).1;
        }
    }
    false
}

async fn toggle_minigame_internal(
    app: &AppHandle,
    override_game: Option<String>,
    override_mode: Option<String>,
) -> Result<minigame::MinigameStatusPayload, String> {
    let state = app.state::<AppState>();
    let cfg = snapshot_config(&state);
    let game = minigame::MinigameKind::parse(
        override_game
            .as_deref()
            .unwrap_or(&cfg.minigame_selected),
    );
    let mode = minigame::MinigameRunMode::parse(
        override_mode.as_deref().unwrap_or(&cfg.minigame_mode),
        cfg.minigame_auto_risk_accepted,
    );

    // Cancel any previous transient alert hide timer
    state.minigame_notice_seq.fetch_add(1, Ordering::SeqCst);

    if state.minigame.is_active() {
        state.minigame.request_stop(false);
        return Ok(state.minigame.status_snapshot(game, mode));
    }

    // If AutoExecute is blocked by Windows UIPI (game runs as Administrator while companion is
    // standard user), immediately trigger standard Windows UAC elevation and auto-resume upon approval.
    if mode == minigame::MinigameRunMode::AutoExecute {
        if let Some(game_info) = inspect_game_window(None, |_, _| None).filter(|w| !w.is_fallback_fg) {
            if !game_info.is_iconic {
                let priv_st = minigame::input_exec::check_input_privilege_compat(game_info.hwnd);
                if priv_st.uipi_blocked {
                    if std::env::args().any(|a| a == "--elevated-relaunch") {
                        return Err(
                            "即使以管理员权限运行仍被系统/反作弊拦截自动点击，请切换「纯视觉提示」模式"
                                .to_string(),
                        );
                    }
                    request_uac_relaunch_internal(app, Some(game.as_str().to_string())).await?;
                    let game_zh = if game == minigame::MinigameKind::RedVine {
                        "红藤秘弈"
                    } else {
                        "咖啡工坊"
                    };
                    return Ok(minigame::MinigameStatusPayload {
                        active: false,
                        game,
                        mode,
                        phase_label: "正在切换至管理员进程...".to_string(),
                        summary: format!(
                            "已通过 UAC 授权，正在以管理员身份重启并自动开始{}",
                            game_zh
                        ),
                        last_stop_reason: None,
                        privilege: priv_st,
                        coffee_stats: None,
                    });
                }
            }
        }
    }

    let session_cfg = minigame::MinigameSessionConfig {
        game,
        mode,
        capture_backend: cfg.capture_backend.clone(),
        coffee_qte_lead_ms: cfg.coffee_qte_lead_ms,
        coffee_action_key: cfg.coffee_action_key.clone(),
        coffee_auto_select: cfg.coffee_auto_select,
        coffee_auto_heat: cfg.coffee_auto_heat,
        coffee_auto_froth: cfg.coffee_auto_froth,
        redvine_dir: state.data_dir.join("redvine"),
        redvine_deck: cfg.redvine_deck.min(5),
        hotkey_toggle: cfg.hotkey_minigame_toggle.clone(),
        hotkey_stop: cfg.hotkey_minigame_stop.clone(),
    };

    let app_ov = app.clone();
    let app_st = app.clone();
    let app_dn = app.clone();
    let started = state.minigame.start_session(
        session_cfg,
        move |payload| {
            sync_minigame_overlay_window(&app_ov, &payload);
        },
        move |status| {
            let _ = app_st.emit_to("main", "minigame-status-changed", status);
        },
        move |stop_reason, rect| {
            sync_minigame_hotkeys_now(&app_dn, false);
            if game == minigame::MinigameKind::RedVine {
                app_dn.state::<AppState>().redvine_hud_synced.store(false, Ordering::SeqCst);
                let _ = app_dn.emit_to("hud", "redvine-advice", ());
                let _ = app_dn.emit_to("hud", "redvine-overlay-meta", ());
                let _ = app_dn.emit_to("main", "redvine-advice", ());
                let app_hud = app_dn.clone();
                let _ = app_dn.run_on_main_thread(move || {
                    if let Some(hud) = app_hud.get_webview_window("hud") {
                        let _ = set_window_capture_excluded(&hud, false);
                    }
                });
                sync_hud_window_and_hotkeys(&app_dn, true);
            }
            use minigame::input_exec::StopReason;
            match stop_reason {
                StopReason::UserToggle if game == minigame::MinigameKind::RedVine => {
                    show_minigame_overlay_notice(
                        &app_dn,
                        game,
                        Some(rect),
                        "已停止".into(),
                        stop_reason.as_message().into(),
                        1500,
                    );
                }
                StopReason::UserToggle | StopReason::EmergencyHotkey
                | StopReason::FocusLost | StopReason::GameClosed => {}
                StopReason::UipiBlocked => {
                    show_minigame_overlay_notice(
                        &app_dn,
                        game,
                        Some(rect),
                        "自动输入被拦截".to_string(),
                        stop_reason.as_message().to_string(),
                        6500,
                    );
                }
                StopReason::RunEnded => {
                    show_minigame_overlay_notice(
                        &app_dn,
                        game,
                        Some(rect),
                        "红藤秘弈已结束".to_string(),
                        stop_reason.as_message().to_string(),
                        4500,
                    );
                }
                _ => {
                    show_minigame_overlay_notice(
                        &app_dn,
                        game,
                        Some(rect),
                        if stop_reason.is_pause() { "已暂停" } else { "小游戏辅助已中断" }.to_string(),
                        game.stop_message(&stop_reason).to_string(),
                        if stop_reason.is_pause() { 6000 } else { 3600 },
                    );
                }
            }
        },
        || sync_minigame_hotkeys_now(app, true),
    ).inspect_err(|_| {
        if !state.minigame.is_active() {
            sync_minigame_hotkeys_now(app, false);
        }
    })?;

    if game == minigame::MinigameKind::RedVine {
        hide_quick_peek_overlay(app, None);
        if let Ok(hotkeys) = state.hotkeys.lock() {
            if let Some(ctrl) = hotkeys.as_ref() {
                ctrl.sync_hud_hotkeys(&cfg.hud_hotkey_modifier, 0, false);
                state.hud_hotkeys_active.store(false, Ordering::Release);
            }
        }
    }
    // If user clicked Start from the main companion window, automatically collapse/return focus
    // to the game window so both VisualHint and AutoExecute work immediately without Alt+Tab.
    if let Some(game_hwnd) = find_game_window_hwnd() {
        let app_f = app.clone();
        tauri::async_runtime::spawn(async move {
            let main_visible = app_f
                .get_webview_window("main")
                .and_then(|w| w.is_visible().ok())
                .unwrap_or(false);
            if main_visible {
                let _ = switch_mini_pill_mode(app_f.clone(), true, false).await;
                tokio::time::sleep(std::time::Duration::from_millis(80)).await;
            }
            if main_visible && app_f.state::<AppState>().minigame.is_active() {
                minigame::input_exec::focus_game_window(game_hwnd);
            }
        });
    }

    Ok(started)
}

fn handle_hotkey_toggle_minigame(app: &AppHandle) {
    let state = app.state::<AppState>();
    // A stop must not turn into a new start if the worker exits before the async task runs.
    if state.minigame.is_active() {
        state.minigame.request_stop(false);
        return;
    }
    // A global shortcut pressed in a different application must never steal focus.
    if !find_game_window_hwnd().is_some_and(minigame::input_exec::is_window_foreground) {
        return;
    }
    let app_c = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(err) = toggle_minigame_internal(&app_c, None, None).await {
            let state = app_c.state::<AppState>();
            let cfg = snapshot_config(&state);
            let mut st = state.minigame.status_snapshot(
                minigame::MinigameKind::parse(&cfg.minigame_selected),
                minigame::MinigameRunMode::parse(
                    &cfg.minigame_mode,
                    cfg.minigame_auto_risk_accepted,
                ),
            );
            st.last_stop_reason = Some(err.clone());
            st.summary = err.clone();
            let _ = app_c.emit_to("main", "minigame-status-changed", st);
            show_minigame_overlay_notice(
                &app_c,
                minigame::MinigameKind::parse(&cfg.minigame_selected),
                None,
                "无法启动小游戏辅助".to_string(),
                err,
                5500,
            );
        }
    });
}

fn handle_hotkey_emergency_stop_minigame(app: &AppHandle) {
    let state = app.state::<AppState>();
    state.minigame_notice_seq.fetch_add(1, Ordering::SeqCst);
    // This callback runs on the hotkey thread itself. The worker unregisters on exit.
    state.minigame.request_stop(true);
}

#[tauri::command]
fn get_minigame_status(state: State<'_, AppState>) -> minigame::MinigameStatusPayload {
    let cfg = snapshot_config(&state);
    state.minigame.status_snapshot(
        minigame::MinigameKind::parse(&cfg.minigame_selected),
        minigame::MinigameRunMode::parse(&cfg.minigame_mode, cfg.minigame_auto_risk_accepted),
    )
}

#[tauri::command]
fn get_minigame_overlay_initial_state(
    state: State<'_, AppState>,
) -> MinigameOverlayBootstrapPayload {
    let cfg = snapshot_config(&state);
    MinigameOverlayBootstrapPayload {
        theme_mode: cfg.theme_mode.clone(),
        accent_preset: cfg.accent_preset.clone(),
        locale: cfg.locale.clone(),
        payload: state.minigame.overlay_snapshot(),
    }
}

#[tauri::command]
async fn toggle_minigame_session(
    app: AppHandle,
    game: Option<String>,
    mode: Option<String>,
) -> Result<minigame::MinigameStatusPayload, String> {
    toggle_minigame_internal(&app, game, mode).await
}

#[tauri::command]
async fn relaunch_as_admin(app: AppHandle) -> Result<(), String> {
    request_uac_relaunch_internal(&app, None).await
}

#[tauri::command]
fn stop_minigame_session(
    state: State<'_, AppState>,
) -> minigame::MinigameStatusPayload {
    state.minigame.request_stop(false);
    let cfg = snapshot_config(&state);
    state.minigame.status_snapshot(
        minigame::MinigameKind::parse(&cfg.minigame_selected),
        minigame::MinigameRunMode::parse(&cfg.minigame_mode, cfg.minigame_auto_risk_accepted),
    )
}

#[tauri::command]
fn check_minigame_input_privilege() -> minigame::input_exec::InputPrivilegeStatus {
    let hwnd = find_game_window_hwnd().unwrap_or(0);
    minigame::input_exec::check_input_privilege_compat(hwnd)
}

#[tauri::command]
async fn redvine_library(state: State<'_, AppState>) -> Result<Vec<minigame::redvine::Entry>, String> {
    let dir = state.data_dir.join("redvine");
    tokio::task::spawn_blocking(move || minigame::redvine::entries(&dir))
        .await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn redvine_reset_library(
    state: State<'_, AppState>,
    only_blocked: bool,
) -> Result<usize, String> {
    if state.minigame.redvine_active() {
        return Err("请先停止红藤秘弈辅助再操作记忆库".into());
    }
    let dir = state.data_dir.join("redvine");
    tokio::task::spawn_blocking(move || {
        if only_blocked {
            minigame::redvine::clear_blocked(&dir)
        } else {
            minigame::redvine::reset_library(&dir).map(|_| 0)
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn redvine_clear_ocr(state: State<'_, AppState>) -> Result<usize, String> {
    if state.minigame.redvine_active() {
        return Err("请先停止红藤秘弈辅助再清理离线组件".into());
    }
    let dir = state.data_dir.join("redvine");
    tokio::task::spawn_blocking(move || minigame::redvine::clear_ocr_cache(&dir))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
fn redvine_get_state(state: State<'_, AppState>) -> Option<minigame::redvine::RedvineStateSnapshot> {
    state.minigame.redvine_state_snapshot()
}

#[tauri::command]
fn redvine_override_level(
    state: State<'_, AppState>,
    kind: usize,
    level: u32,
) -> Result<(), String> {
    state.minigame.queue_redvine_level_override(kind, level)
}

#[tauri::command]
async fn redvine_resources(app: AppHandle, state: State<'_, AppState>, install: bool) -> Result<bool, String> {
    let dir = state.data_dir.join("redvine");
    if install {
        minigame::redvine::ocr::install(&dir, |pct| {
            let _ = app.emit_to("main", "redvine-download-progress", pct);
        }).await?;
        return Ok(true);
    }
    tokio::task::spawn_blocking(move || minigame::redvine::ocr::ready(&dir))
        .await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn diagnose_minigame_snapshot(
    state: State<'_, AppState>,
) -> Result<minigame::MinigameDiagnosticResult, String> {
    let cfg = snapshot_config(&state);
    let backend = cfg.capture_backend.clone();
    let main_hwnd_raw = state.main_hwnd.load(Ordering::Relaxed);
    let (main_visible, main_rect) = query_main_window_visibility_and_rect(main_hwnd_raw);
    let own_main_rect = if main_visible { main_rect } else { None };
    if cfg.minigame_selected == "redvine" {
        let dir = state.data_dir.join("redvine");
        return tokio::task::spawn_blocking(move || {
            minigame::redvine::diagnose(&backend, &dir, own_main_rect)
        })
        .await
        .map_err(|e| e.to_string())?;
    }
    tokio::task::spawn_blocking(move || {
        minigame::diagnose_coffee_snapshot(&backend, own_main_rect)
    })
    .await
    .map_err(|e| format!("诊断任务异常: {}", e))?
}

#[cfg(windows)]
fn run_live_minigame_overlay_verification(app: AppHandle) {
    use std::ffi::c_void;
    use std::ptr;
    use std::sync::atomic::AtomicU32;
    use windows_sys::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::{
        BeginPaint, CreateSolidBrush, DeleteObject, EndPaint, FillRect, InvalidateRect,
        UpdateWindow, PAINTSTRUCT,
    };
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_LEFTDOWN,
        MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MOVE, MOUSEEVENTF_VIRTUALDESK, MOUSEINPUT,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetSystemMetrics,
        GetWindowLongPtrW, PeekMessageW, RegisterClassW, ShowWindow, TranslateMessage, GWL_EXSTYLE,
        MSG, PM_REMOVE, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
        SM_YVIRTUALSCREEN, SW_SHOWNOACTIVATE, WM_LBUTTONDOWN, WM_PAINT, WNDCLASSW,
        WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_POPUP,
    };

    static BACK_CLICKS: AtomicU32 = AtomicU32::new(0);

    unsafe extern "system" fn back_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if msg == WM_PAINT {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            // Distinct bright crimson BGR: R=224, G=48, B=40
            let brush = CreateSolidBrush(0x0028_30E0 as COLORREF);
            let rc = RECT {
                left: 0,
                top: 0,
                right: 760,
                bottom: 460,
            };
            FillRect(hdc, &rc, brush);
            DeleteObject(brush as *mut c_void);
            EndPaint(hwnd, &ps);
            return 0;
        }
        if msg == WM_LBUTTONDOWN {
            BACK_CLICKS.fetch_add(1, Ordering::SeqCst);
            return 0;
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }

    // Hide main window so it never interferes with our test patch
    let app_h = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(m) = app_h.get_webview_window("main") {
            let _ = m.hide();
        }
    });
    std::thread::sleep(std::time::Duration::from_millis(600));

    let pump = || unsafe {
        let mut m: MSG = std::mem::zeroed();
        while PeekMessageW(&mut m, ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    };

    unsafe {
        let cls: Vec<u16> = format!("SpMgBackVerify_{}\0", std::process::id())
            .encode_utf16()
            .collect();
        let mut wc: WNDCLASSW = std::mem::zeroed();
        wc.lpfnWndProc = Some(back_proc);
        wc.lpszClassName = cls.as_ptr();
        RegisterClassW(&wc);

        let back = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            cls.as_ptr(),
            cls.as_ptr(),
            WS_POPUP,
            120,
            120,
            760,
            460,
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null(),
        );
        ShowWindow(back, SW_SHOWNOACTIVATE);
        InvalidateRect(back, ptr::null(), 1);
        UpdateWindow(back);
        for _ in 0..8 {
            pump();
            std::thread::sleep(std::time::Duration::from_millis(20));
        }

        // Show the REAL Tauri WebView2 "minigame" window covering the exact same rect
        let payload = minigame::MinigameOverlayPayload {
            active: true,
            game: minigame::MinigameKind::Coffee,
            mode: minigame::MinigameRunMode::VisualHint,
            phase_label: "Step 1 · 咖啡豆 & 杯型".to_string(),
            summary: "本页应选：木香型 → 按空格下一步".to_string(),
            hotkey_toggle: "Alt+G".to_string(),
            hotkey_stop: "Alt+F10".to_string(),
            stop_reason: None,
            client_rect: [120, 120, 760, 460],
            annotations: vec![minigame::OverlayAnnotation {
                id: "verify-tile".to_string(),
                norm_rect: [0.80, 0.25, 0.14, 0.22],
                kind: "click".to_string(),
                badge: "1 · 木香型".to_string(),
                tone: "primary".to_string(),
                detail: None,
            }],
            qte_telemetry: None,
            coffee_stats: None,
            redvine: None,
            exclude_overlays_from_capture: false,
        };
        sync_minigame_overlay_window(&app, &payload);

        for _ in 0..45 {
            pump();
            std::thread::sleep(std::time::Duration::from_millis(25));
        }

        // 1. Verify native ExStyle flags on "minigame" window
        let mut ex_ok = false;
        if let Some(mg) = app.get_webview_window("minigame") {
            if let Ok(hwnd) = mg.hwnd() {
                let ex = GetWindowLongPtrW(hwnd.0 as HWND, GWL_EXSTYLE) as u32;
                ex_ok = (ex & WS_EX_LAYERED) != 0
                    && (ex & WS_EX_TRANSPARENT) != 0
                    && (ex & WS_EX_NOACTIVATE) != 0;
                println!("VERIFY_EXSTYLE=0x{:08X} ok={}", ex, ex_ok);
            }
        }

        // 2. Capture REAL composited desktop right over the overlay center (must be crimson, NOT #0E1015!)
        let shot = capture_rect_rgba(ScreenRect {
            x: 120,
            y: 120,
            w: 760,
            h: 460,
        })
        .expect("capture desktop over minigame overlay");
        let center_px = shot.get_pixel(380, 230).0;
        let transparent_ok = center_px[0] > 180 && center_px[1] < 80 && center_px[2] < 80;
        println!(
            "VERIFY_CENTER_RGB=({},{},{}) transparent_ok={}",
            center_px[0], center_px[1], center_px[2], transparent_ok
        );

        // Save proof image for visual inspection
        if let Ok(path) = std::env::var("SP_VERIFY_OVERLAY_OUT") {
            let _ = shot.save(path);
        }

        // 3. Send a real click right at the overlay center (500, 350) -> must pass through to `back`!
        let vx = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let vy = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let vw = GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1);
        let vh = GetSystemMetrics(SM_CYVIRTUALSCREEN).max(1);
        let ax = ((((500 - vx) as f64) * 65535.0) / ((vw - 1).max(1) as f64)).round() as i32;
        let ay = ((((350 - vy) as f64) * 65535.0) / ((vh - 1).max(1) as f64)).round() as i32;
        let inputs = [
            INPUT {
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
            },
            INPUT {
                r#type: INPUT_MOUSE,
                Anonymous: INPUT_0 {
                    mi: MOUSEINPUT {
                        dx: 0,
                        dy: 0,
                        mouseData: 0,
                        dwFlags: MOUSEEVENTF_LEFTDOWN,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            },
            INPUT {
                r#type: INPUT_MOUSE,
                Anonymous: INPUT_0 {
                    mi: MOUSEINPUT {
                        dx: 0,
                        dy: 0,
                        mouseData: 0,
                        dwFlags: MOUSEEVENTF_LEFTUP,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            },
        ];
        SendInput(3, inputs.as_ptr(), std::mem::size_of::<INPUT>() as i32);
        for _ in 0..12 {
            pump();
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let clicks = BACK_CLICKS.load(Ordering::SeqCst);
        let clickthrough_ok = clicks >= 1;
        println!(
            "VERIFY_CLICKTHROUGH_HITS={} clickthrough_ok={}",
            clicks, clickthrough_ok
        );

        // 4. Verify WDA_EXCLUDEFROMCAPTURE hides the overlay from GDI BitBlt self-capture
        let mut excl_ok = false;
        if let Some(mg) = app.get_webview_window("minigame") {
            let set_ok = set_window_capture_excluded(&mg, true);
            for _ in 0..8 {
                pump();
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            if set_ok {
                if let Ok(shot2) = capture_rect_rgba(ScreenRect {
                    x: 120,
                    y: 120,
                    w: 760,
                    h: 460,
                }) {
                    // Top status bar region (center-top y=26) must now read crimson, not dark pill!
                    let top_px = shot2.get_pixel(380, 26).0;
                    excl_ok = top_px[0] > 180 && top_px[1] < 80 && top_px[2] < 80;
                    println!(
                        "VERIFY_CAPTURE_EXCLUDED_TOP_RGB=({},{},{}) excl_ok={}",
                        top_px[0], top_px[1], top_px[2], excl_ok
                    );
                }
            }
        }

        let _ = DestroyWindow(back);
        if ex_ok && transparent_ok && clickthrough_ok && excl_ok {
            println!("VERIFY_MINIGAME_OVERLAY_PASS");
            std::process::exit(0);
        } else {
            eprintln!("VERIFY_MINIGAME_OVERLAY_FAIL");
            std::process::exit(2);
        }
    }
}

pub fn run() {
    install_crash_diagnostics_panic_hook();
    let selftest_mode = std::env::args().any(|a| a == "--self-test");
    let verify_minigame_overlay = std::env::args().any(|a| a == "--verify-minigame-overlay");
    let elevated_relaunch = std::env::args().any(|a| a == "--elevated-relaunch");
    let resume_minigame_game: Option<String> = std::env::args().find_map(|a| {
        if a == "--resume-minigame-auto" {
            Some("coffee".to_string())
        } else {
            a.strip_prefix("--resume-minigame-auto=")
                .map(|s| s.to_string())
        }
    });
    if elevated_relaunch {
        // Give the outgoing non-elevated instance a brief moment to release Win32 global hotkeys.
        std::thread::sleep(std::time::Duration::from_millis(350));
    }
    let skip_startup_update =
        std::env::args().any(|a| a == SKIP_STARTUP_UPDATE_ARG) || elevated_relaunch;
    let allow_startup_update = !selftest_mode
        && !skip_startup_update
        && (!cfg!(debug_assertions) || std::env::var_os("SP_FORCE_STARTUP_UPDATE").is_some());

    let data_dir = resolve_early_data_dir()
        .unwrap_or_else(|| PathBuf::from(".silver-palace-data"));
    let cache_dir = data_dir.join("pack-cache");
    let _ = std::fs::create_dir_all(&cache_dir);
    let _ = PANIC_LOG_PATH.set(data_dir.join("crash_diagnostics.log"));

    if allow_startup_update {
        match try_apply_pending_update_on_startup(&data_dir, CURRENT_APP_VERSION) {
            StartupUpdateOutcome::AppliedAndExiting
            | StartupUpdateOutcome::AlreadyInProgress => {
                return;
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

    let had_existing_install =
        storage::config_path(&data_dir).is_file() || storage::progress_path(&data_dir).is_file();
    let mut cfg = load_config(&data_dir);
    let upgraded_from_version: Option<String> = if selftest_mode {
        None
    } else if !had_existing_install {
        cfg.last_seen_app_version = Some(CURRENT_APP_VERSION.to_string());
        let _ = save_config(&data_dir, &cfg);
        None
    } else {
        match cfg.last_seen_app_version.as_deref() {
            None => Some("1.3.3".to_string()),
            Some(prev) if is_newer_version(CURRENT_APP_VERSION, prev) => Some(prev.to_string()),
            Some(_) => None,
        }
    };
    let progress = load_progress(&data_dir);
    let init_theme_mode = cfg.theme_mode.clone();
    let always_on_top = cfg.always_on_top;
    let init_opacity = cfg.window_opacity;
    let init_ui_scale = cfg.ui_scale;

    // Auto-apply any verified staged map pack update from a previous session on startup
    // (mirroring app updates: silent background staging, automatic apply on next launch).
    // Only treat `cache_dir/.pack_ref` as already-installed if `cache_dir` itself parses cleanly,
    // so a valid staged pack can still repair a corrupted `cache_dir` even with the same SHA.
    if !selftest_mode && cfg.online_cache_mode {
        let cache_healthy = parse_pack_from_dir(&cache_dir)
            .map(|p| p.total_markers > 0)
            .unwrap_or(false);
        let cur_ref = if cache_healthy {
            read_installed_pack_ref(&cache_dir)
        } else {
            None
        };
        if find_valid_staged_pack_update(&cache_dir, cur_ref.as_deref()).is_some() {
            match apply_staged_pack_update(&cache_dir) {
                Ok(outcome) => {
                    if outcome.map_images_changed {
                        invalidate_cached_vision_index_files(&data_dir);
                    }
                    cfg.active_pack_dir = Some(cache_dir.to_string_lossy().to_string());
                    let _ = save_config(&data_dir, &cfg);
                }
                Err(_) => {
                    clear_staged_pack_update(&cache_dir);
                }
            }
        }
    }

    // Try every local pack candidate (`active_pack_dir` -> `pack-cache` -> bundled `pack-data`
    // -> `pack-cache-backup`) and pick the first one that actually parses cleanly, so a corrupted
    // or incompatible update cache degrades to any valid local pack instead of bricking startup.
    let pack_candidates = collect_local_pack_candidates(&cfg, &cache_dir);
    let initial_pack = resolve_first_valid_pack(&pack_candidates);
    if let Some(ref pk) = initial_pack {
        let loaded_dir = Path::new(&pk.pack_dir);
        let backup_dir = pack_backup_dir(&cache_dir);
        if loaded_dir == cache_dir
            && (!backup_dir.join("data.js").is_file()
                || !backup_dir.join("assets").join("map.webp").is_file())
        {
            let _ = snapshot_valid_pack_backup(&cache_dir, &backup_dir);
        }
    }
    let pack_route = resolve_pack_route_snapshot(
        &cfg,
        &cache_dir,
        initial_pack.as_ref().map(|p| Path::new(&p.pack_dir)),
    );

    let initial_pack_arc = initial_pack.map(Arc::new);
    let has_initial_pack = initial_pack_arc.is_some();
    let pack_to_index = initial_pack_arc.clone();
    let init_pack_ref = match initial_pack_arc.as_ref() {
        Some(p) => read_installed_pack_ref(Path::new(&p.pack_dir)),
        None => read_installed_pack_ref(&cache_dir),
    };
    let init_pack_update_status = PackUpdateStatusPayload::idle(
        init_pack_ref,
        initial_pack_arc.as_ref().map(|p| p.total_markers),
    );
    let init_hk_toggle = cfg.hotkey_toggle.clone();
    let init_hk_sync = cfg.hotkey_sync.clone();
    let init_hk_find = cfg.hotkey_find_nearest.clone();
    let init_hk_peek = cfg.hotkey_quick_peek.clone();
    let init_hud_hk_enabled = cfg.hud_hotkey_enabled;
    let init_hud_hk_mod = cfg.hud_hotkey_modifier.clone();
    let init_hud_max_items = cfg.hud_max_items as usize;

    let init_always_on_top = cfg.always_on_top;
    let init_collapse_is_radar = cfg.collapse_mode == "radar";
    let init_hud_enabled = cfg.hud_enabled;
    let init_live_track_player = cfg.live_track_player;
    let init_hud_dual_screen = cfg.hud_always_show_dual_screen;

    // Manage AppState BEFORE Tauri builds any WebView window so early IPC calls
    // (`get_initial_state`, `get_hud_initial_state`, `sppack://`, `on_window_event`)
    // can never race against `.setup()`.
    let mut navigation = NavigationEngine::new();
    if !selftest_mode {
        navigation.restore_route(&data_dir, initial_pack_arc.as_deref(), &progress);
    }
    let initial_state = AppState {
        data_dir,
        cache_dir,
        config: Mutex::new(Arc::new(cfg)),
        cfg_always_on_top: AtomicBool::new(init_always_on_top),
        cfg_collapse_is_radar: AtomicBool::new(init_collapse_is_radar),
        cfg_hud_enabled: AtomicBool::new(init_hud_enabled),
        cfg_live_track_player: AtomicBool::new(init_live_track_player),
        cfg_hud_dual_screen: AtomicBool::new(init_hud_dual_screen),
        pack_route: Mutex::new(pack_route),
        progress: Mutex::new(progress),
        pack: Mutex::new(initial_pack_arc),
        vision_index: Mutex::new(None),
        tracker: Mutex::new(MinimapTrackerCore::new()),
        availability: Mutex::new(TrackingAvailabilityTracker::new()),
        navigation: Mutex::new(navigation),
        route_save: Mutex::new(()),
        mobile: Mutex::new(None),
        mobile_wake: Arc::new(tokio::sync::Notify::new()),
        mobile_progress_rev: AtomicU64::new(1),
        mobile_route_rev: AtomicU64::new(1),
        mobile_nav_rev: AtomicU64::new(1),
        mobile_pack_rev: AtomicU64::new(1),
        mobile_ui_rev: AtomicU64::new(1),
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
        mini_pill_mode: AtomicBool::new(false),
        pill_preferred: AtomicBool::new(true),
        pill_click_through: AtomicBool::new(true),
        radar_visible: AtomicBool::new(false),
        radar_data_dirty: AtomicBool::new(true),
        radar_click_through: AtomicBool::new(true),
        radar_resizing: AtomicBool::new(false),
        hud_visible: AtomicBool::new(false),
        hud_hotkeys_active: AtomicBool::new(false),
        hud_click_through: AtomicBool::new(true),
        hud_visible_height: AtomicU64::new(180),
        hud_resizing: AtomicBool::new(false),
        peek_visible: AtomicBool::new(false),
        peek_session_seq: AtomicU64::new(0),
        peek_height: AtomicU64::new(PEEK_DEFAULT_HEIGHT as u64),
        last_peek_payload: Mutex::new(QuickPeekPayload::default()),
        last_pill_pos_save_ms: AtomicU64::new(0),
        minimized_by_anim: AtomicBool::new(false),
        transition_busy: AtomicBool::new(false),
        expand_seq: AtomicU64::new(0),
        pending_expand_ack: Mutex::new(None),
        hotkeys: Mutex::new(None),
        hotkey_status: Mutex::new(HotkeyStatus {
            toggle_registered: true,
            sync_registered: true,
            find_nearest_registered: true,
            quick_peek_registered: true,
            warning: None,
        }),
        hud_hotkey_warning: Mutex::new(None),
        gdi_anomaly_fallback: AtomicBool::new(false),
        runtime_auto_roi: Mutex::new(BTreeMap::new()),
        diagnostic: Mutex::new(TrackingDiagnosticSnapshot::default()),
        diagnostic_wide_cache: Mutex::new(None),
        tray_items: Mutex::new(None),
        selftest_mode,
        selftest_overlay_lock: AtomicBool::new(false),
        upgraded_from_version,
        minigame: minigame::MinigameManager::new(),
        minigame_overlay_visible: AtomicBool::new(false),
        minigame_capture_excluded: AtomicBool::new(!verify_minigame_overlay),
        redvine_hud_synced: AtomicBool::new(false),
        minigame_overlay_rect: Mutex::new(None),
        minigame_notice_seq: AtomicU64::new(0),
        minigame_uac_busy: AtomicBool::new(false),
        minigame_verify_mode: AtomicBool::new(verify_minigame_overlay),
    };

    let mut builder = tauri::Builder::default();
    if selftest_mode {
        builder = builder.append_invoke_initialization_script("window.__SP_SELF_TEST__ = true;");
    }
    builder
        .manage(initial_state)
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
                        let is_pill = state.mini_pill_mode.load(Ordering::Relaxed);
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
                        let is_collapsed = state.mini_pill_mode.load(Ordering::Relaxed);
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
                    "peek" => {
                        api.prevent_close();
                        let app_handle = window.app_handle();
                        hide_quick_peek_overlay(app_handle, None);
                    }
                    "minigame" => {
                        api.prevent_close();
                        let app_handle = window.app_handle();
                        app_handle.state::<AppState>().minigame.request_stop(false);
                        if let Some(mg_win) = app_handle.get_webview_window("minigame") {
                            hide_hud_window_cleanly(&mg_win);
                        }
                    }
                    _ => {}
                },
                WindowEvent::Moved(pos) if window.label() == "pill" => {
                    let app_handle = window.app_handle();
                    let state = app_handle.state::<AppState>();
                    let is_pill = state.mini_pill_mode.load(Ordering::Relaxed);
                    if is_pill
                        && !state.transition_busy.load(Ordering::Relaxed)
                        && pos.x > -20000
                        && pos.y > -20000
                    {
                        let now = now_epoch_ms();
                        let last = state.last_pill_pos_save_ms.load(Ordering::Relaxed);
                        if let Ok(mut cfg_guard) = state.config.lock() {
                            let cfg = Arc::make_mut(&mut *cfg_guard);
                            cfg.pill_position = Some([pos.x, pos.y]);
                            if now.saturating_sub(last) >= 500 {
                                state.last_pill_pos_save_ms.store(now, Ordering::Relaxed);
                                let _ = save_config(&state.data_dir, cfg);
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
                        let was_pill = state.mini_pill_mode.swap(false, Ordering::SeqCst);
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
            let handle_for_hk = app.handle().clone();
            let hk_controller = HotkeyController::start(
                &init_hk_toggle,
                &init_hk_sync,
                &init_hk_find,
                &init_hk_peek,
                move |action| match action {
                    HotkeyAction::ToggleAndSync => handle_hotkey_toggle_and_sync(&handle_for_hk),
                    HotkeyAction::SyncNow => handle_hotkey_sync_now(&handle_for_hk),
                    HotkeyAction::FindNearest => handle_hotkey_find_nearest(&handle_for_hk),
                    HotkeyAction::QuickPeek => handle_hotkey_quick_peek(&handle_for_hk),
                    HotkeyAction::ToggleMinigame => handle_hotkey_toggle_minigame(&handle_for_hk),
                    HotkeyAction::EmergencyStopMinigame => {
                        handle_hotkey_emergency_stop_minigame(&handle_for_hk)
                    }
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
                    quick_peek_registered: false,
                    warning: Some("全局快捷键被占用，可在设置中更换组合键".to_string()),
                });
            let init_hud_hk_warning = if init_hud_hk_enabled {
                hk_controller.as_ref().and_then(|c| {
                    let rep = c.probe_hud_hotkeys(&init_hud_hk_mod, init_hud_max_items);
                    format_hud_hotkey_warning(
                        &init_hud_hk_mod,
                        &rep.failed_slots,
                        rep.undo_failed,
                    )
                })
            } else {
                None
            };

            if let Some(ref ctrl) = hk_controller {
                let init_mg_toggle = app
                    .state::<AppState>()
                    .config
                    .lock()
                    .map(|c| c.hotkey_minigame_toggle.clone())
                    .unwrap_or_else(|_| "Alt+G".to_string());
                let _ = ctrl.sync_minigame_hotkeys(Some(&init_mg_toggle), None);
            }

            {
                let st = app.state::<AppState>();
                if let Ok(mut g) = st.hotkeys.lock() {
                    *g = hk_controller;
                }
                if let Ok(mut g) = st.hotkey_status.lock() {
                    *g = hk_status;
                }
                if let Ok(mut g) = st.hud_hotkey_warning.lock() {
                    *g = init_hud_hk_warning.clone();
                };
            }
            if let Some(warn) = init_hud_hk_warning {
                let _ = app.emit_to("main", "hud-hotkey-warning-changed", Some(warn));
            }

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
                if resume_minigame_game.is_some() {
                    let _ = win.hide();
                } else {
                    let _ = win.maximize();
                }
                apply_native_window_opacity(&win, init_opacity);
                if (init_ui_scale - 1.0).abs() > 0.001 {
                    let _ = win.set_zoom(init_ui_scale as f64);
                }
            }
            if let Some(pill) = app.get_webview_window("pill") {
                disable_dwm_transitions(&pill);
                #[cfg(not(windows))]
                let _ = pill.set_always_on_top(always_on_top);
                let st = app.state::<AppState>();
                position_pill_window(&pill, &st);
                configure_pill_window_exstyle(&pill, true, always_on_top);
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
            if let Some(hud) = app.get_webview_window("hud") {
                disable_dwm_transitions(&hud);
                #[cfg(not(windows))]
                let _ = hud.set_always_on_top(always_on_top);
                let st = app.state::<AppState>();
                let (_, phys_rect) = resolve_current_hud_geometry(&hud, &st, None);
                apply_hud_window_rect_no_activate(&hud, &phys_rect, always_on_top);
                configure_hud_window_exstyle(&hud, true, always_on_top);
            }
            if let Some(peek) = app.get_webview_window("peek") {
                disable_dwm_transitions(&peek);
                #[cfg(not(windows))]
                let _ = peek.set_always_on_top(always_on_top);
                configure_hud_window_exstyle(&peek, true, always_on_top);
            }
            if let Some(mg) = app.get_webview_window("minigame") {
                disable_dwm_transitions(&mg);
                #[cfg(not(windows))]
                let _ = mg.set_always_on_top(always_on_top);
                if !verify_minigame_overlay {
                    let _ = set_window_capture_excluded(&mg, true);
                }
                let _ = mg.set_ignore_cursor_events(true);
                configure_hud_window_exstyle(&mg, true, always_on_top);
            }

            if let Some(resume_game) = resume_minigame_game.clone() {
                let app_r = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    let _ = switch_mini_pill_mode(app_r.clone(), true, false).await;
                    if let Some(game_hwnd) = find_game_window_hwnd() {
                        minigame::input_exec::focus_game_window(game_hwnd);
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(650)).await;
                    if let Err(err) = toggle_minigame_internal(
                        &app_r,
                        Some(resume_game.clone()),
                        Some("autoExecute".to_string()),
                    )
                    .await
                    {
                        show_minigame_overlay_notice(
                            &app_r,
                            minigame::MinigameKind::parse(&resume_game),
                            None,
                            "自动恢复启动失败".to_string(),
                            err,
                            5500,
                        );
                    }
                });
            }

            #[cfg(windows)]
            if verify_minigame_overlay {
                let app_v = app.handle().clone();
                std::thread::spawn(move || {
                    run_live_minigame_overlay_verification(app_v);
                });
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
                    // When local pack is missing or empty, kick off auto-download right away
                    // after a brief delay so main WebView listeners are attached.
                    let delay_ms = if has_initial_pack { 3000 } else { 450 };
                    tokio::time::sleep(std::time::Duration::from_millis(delay_ms)).await;
                    let _ = run_pack_update_check_and_apply(app_pack_upd, true).await;
                });
            }

            // Build system tray with user's configured locale & hotkey labels
            let (tray_locale, tray_hk_toggle, tray_hk_sync) = app
                .state::<AppState>()
                .config
                .lock()
                .map(|c| (c.locale.clone(), c.hotkey_toggle.clone(), c.hotkey_sync.clone()))
                .unwrap_or_else(|_| ("auto".to_string(), "Alt+M".to_string(), "Alt+S".to_string()));
            let eff_locale = resolve_effective_locale(&tray_locale);
            let (lbl_toggle, lbl_sync, lbl_pill, lbl_quit, lbl_title) =
                localized_tray_strings(eff_locale, &tray_hk_toggle, &tray_hk_sync);
            if let Some(win) = app.get_webview_window("main") {
                let _ = win.set_title(lbl_title);
            }
            let item_toggle =
                MenuItem::with_id(app, "toggle", lbl_toggle, true, None::<&str>)?;
            let item_sync =
                MenuItem::with_id(app, "sync", lbl_sync, true, None::<&str>)?;
            let item_pill =
                MenuItem::with_id(app, "pill", lbl_pill, true, None::<&str>)?;
            let item_quit =
                MenuItem::with_id(app, "quit", lbl_quit, true, None::<&str>)?;
            let tray_menu =
                Menu::with_items(app, &[&item_toggle, &item_sync, &item_pill, &item_quit])?;
            if let Ok(mut items) = app.state::<AppState>().tray_items.lock() {
                *items = Some((item_toggle, item_sync, item_pill, item_quit));
            }

            let mut tray_builder = TrayIconBuilder::with_id("main-tray")
                .menu(&tray_menu)
                .tooltip(lbl_title)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "toggle" => handle_hotkey_toggle_and_sync(app),
                    "sync" => handle_hotkey_sync_now(app),
                    "pill" => {
                        let app_c = app.clone();
                        tauri::async_runtime::spawn(async move {
                            let currently_pill = app_c
                                .state::<AppState>()
                                .mini_pill_mode
                                .load(Ordering::Relaxed);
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
            routes::preview_route,
            routes::route_action,
            mobile::mobile_share,
            mobile::selftest_phone,
            selftest_seed_live_pose,
            routes::route_state,
            get_vision_status,
            get_player_tracking_state,
            get_update_status,
            check_app_update,
            install_staged_update,
            get_pack_update_status,
            check_pack_update,
            install_staged_pack_update,
            confirm_expand_frame_ready,
            clear_player_trail,
            get_main_window_alpha,
            get_pill_window_metrics,
            get_radar_window_metrics,
            get_hud_initial_state,
            get_pill_initial_state,
            get_quick_peek_initial_state,
            peek_sync_height,
            open_project_github,
            hud_quick_mark_marker,
            hud_quick_undo,
            hud_open_marker_in_main,
            hud_sync_height,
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
            selftest_preview_peek,
            finish_selftest,
            get_minigame_status,
            get_minigame_overlay_initial_state,
            toggle_minigame_session,
            stop_minigame_session,
            relaunch_as_admin,
            check_minigame_input_privilege,
            diagnose_minigame_snapshot,
            redvine_resources,
            redvine_library,
            redvine_reset_library,
            redvine_clear_ocr,
            redvine_get_state,
            redvine_override_level,
        ])
        .build(tauri::generate_context!())
        .expect("error while running Silver Palace Map Companion")
        .run(|app, event| {
            if matches!(event, tauri::RunEvent::ExitRequested { .. }) {
                app.state::<AppState>().minigame.shutdown();
            }
        });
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

    #[test]
    fn hud_default_geometry_stays_below_radar_without_ratcheting_or_overlapping() {
        use crate::{compute_default_hud_layout_logical, LogicalRect};

        // 1920x1080 @ 150% DPI -> logical work area 1280x693, radar top-right (1042, 88, 220x220)
        let work = LogicalRect { x: 0, y: 0, w: 1280, h: 693 };
        let radar = LogicalRect { x: 1042, y: 88, w: 220, h: 220 };
        let game_safe = LogicalRect { x: 30, y: 20, w: 210, h: 210 };

        // Normal small height
        let g1 = compute_default_hud_layout_logical(work, Some(radar), None, Some(game_safe), 160);
        assert_eq!(g1.y, radar.bottom() + 10);
        assert_eq!(g1.visible_height, 160);
        let r1 = LogicalRect { x: g1.x, y: g1.y, w: g1.width as i32, h: g1.visible_height as i32 };
        assert!(!r1.intersects(&radar), "HUD must never overlap Floating Minimap");

        // Tall expansion (e.g. 5 items + pinned + hover drawer = 450px > remaining 367px below radar)
        // Must cap height & stay anchored at radar.bottom() + 10 instead of ratcheting upward onto radar!
        let g2 = compute_default_hud_layout_logical(work, Some(radar), None, Some(game_safe), 450);
        assert_eq!(g2.y, radar.bottom() + 10, "Default HUD y must NEVER drift upward onto radar");
        assert!(g2.visible_height <= (work.bottom() - 8 - g2.y) as u32);
        let r2 = LogicalRect { x: g2.x, y: g2.y, w: g2.width as i32, h: g2.visible_height as i32 };
        assert!(!r2.intersects(&radar), "Tall HUD must not overlap Floating Minimap");

        // Shrinking back down keeps the exact same anchor
        let g3 = compute_default_hud_layout_logical(work, Some(radar), None, Some(game_safe), 140);
        assert_eq!(g3.y, g1.y);
        assert_eq!(g3.x, g1.x);
    }

    #[test]
    fn hud_default_geometry_docks_above_or_left_when_radar_near_bottom() {
        use crate::{compute_default_hud_layout_logical, LogicalRect};

        let work = LogicalRect { x: 0, y: 0, w: 1280, h: 693 };
        // User dragged radar close to screen bottom (only ~40px left below radar < 160px)
        let radar_bottom = LogicalRect { x: 1042, y: 420, w: 220, h: 220 };
        let g_above = compute_default_hud_layout_logical(work, Some(radar_bottom), None, None, 220);
        let r_above = LogicalRect {
            x: g_above.x,
            y: g_above.y,
            w: g_above.width as i32,
            h: g_above.visible_height as i32,
        };
        assert!(!r_above.intersects(&radar_bottom), "HUD docked above must not overlap radar");
        assert_eq!(r_above.bottom(), radar_bottom.y - 10);

        // Giant radar filling middle vertically so neither above nor below has 160px -> docks to left
        let tiny_work = LogicalRect { x: 0, y: 0, w: 1280, h: 520 };
        let huge_radar = LogicalRect { x: 840, y: 120, w: 320, h: 320 };
        let g_side = compute_default_hud_layout_logical(tiny_work, Some(huge_radar), None, None, 220);
        let r_side = LogicalRect {
            x: g_side.x,
            y: g_side.y,
            w: g_side.width as i32,
            h: g_side.visible_height as i32,
        };
        assert!(!r_side.intersects(&huge_radar), "Side-docked HUD must not overlap giant radar");
        assert!(r_side.right() <= huge_radar.x - 10);
    }

    #[test]
    fn hud_manual_height_sync_preserves_user_anchor_y() {
        use crate::storage::WindowRect;
        use crate::{compute_manual_hud_height_sync_logical, LogicalRect};

        let work = LogicalRect { x: 0, y: 0, w: 1920, h: 1040 };
        let saved = WindowRect { x: 1500, y: 780, width: 280, height: 360 };

        // Expansion near bottom caps height instead of shifting user's anchor y upward permanently
        let expanded = compute_manual_hud_height_sync_logical(work, &saved, 360, None);
        assert_eq!(expanded.y, 780);
        assert!(expanded.visible_height <= (1040 - 8 - 780) as u32);

        // Shrinking returns exact height at exact same anchor y
        let shrunk = compute_manual_hud_height_sync_logical(work, &saved, 150, None);
        assert_eq!(shrunk.y, 780);
        assert_eq!(shrunk.visible_height, 150);
    }

    #[test]
    fn onboarding_calibration_dismissed_persists_in_config_patch() {
        use crate::storage::{AppConfig, ConfigPatch};

        let mut cfg = AppConfig::default();
        assert!(!cfg.onboarding_calibration_dismissed);
        cfg.apply_patch(ConfigPatch {
            onboarding_calibration_dismissed: Some(true),
            ..Default::default()
        });
        assert!(cfg.onboarding_calibration_dismissed);
        let json = serde_json::to_string(&cfg).unwrap();
        let decoded: AppConfig = serde_json::from_str(&json).unwrap();
        assert!(decoded.onboarding_calibration_dismissed);
    }

    #[test]
    fn minigame_config_enforces_risk_gate_and_persists_roundtrip() {
        use crate::storage::{AppConfig, ConfigPatch};

        let mut cfg = AppConfig::default();
        assert_eq!(cfg.hotkey_minigame_toggle, "Alt+G");
        assert_eq!(cfg.hotkey_minigame_stop, "Alt+F10");
        assert_eq!(cfg.minigame_mode, "autoExecute");
        assert!(cfg.minigame_auto_risk_accepted);
        assert_eq!(cfg.coffee_qte_lead_ms, 28);

        // Revoking risk acceptance forces visualHint and clamps QTE lead ms
        cfg.apply_patch(ConfigPatch {
            minigame_auto_risk_accepted: Some(false),
            minigame_mode: Some("autoExecute".to_string()),
            coffee_qte_lead_ms: Some(120),
            ..Default::default()
        });
        assert_eq!(cfg.minigame_mode, "visualHint");
        assert_eq!(cfg.coffee_qte_lead_ms, 80);

        // Re-accepting risk enables autoExecute and survives JSON roundtrip
        cfg.apply_patch(ConfigPatch {
            minigame_auto_risk_accepted: Some(true),
            minigame_mode: Some("autoExecute".to_string()),
            hotkey_minigame_toggle: Some("Ctrl+Alt+G".to_string()),
            ..Default::default()
        });
        assert_eq!(cfg.minigame_mode, "autoExecute");
        let encoded = serde_json::to_string(&cfg).unwrap();
        let decoded: AppConfig = serde_json::from_str(&encoded).unwrap();
        assert!(decoded.minigame_auto_risk_accepted);
        assert_eq!(decoded.minigame_mode, "autoExecute");
        assert_eq!(decoded.hotkey_minigame_toggle, "Ctrl+Alt+G");
    }

    #[test]
    fn radar_bootstrap_payload_includes_visible_flag() {
        use crate::{RadarBootstrapPayload, RadarGeometry};

        let payload = RadarBootstrapPayload {
            theme_mode: "dark".to_string(),
            accent_preset: "cobalt".to_string(),
            locale: "zh-CN".to_string(),
            visible: true,
            interactive: false,
            geometry: RadarGeometry {
                x: 100,
                y: 80,
                width: 220,
                height: 220,
                avoided_minimap: false,
            },
            rotate_with_heading: false,
            zoom: 1.0,
            opacity: 0.92,
            show_player_trail: true,
            trail_window_minutes: 10,
            show_elevation_badges: true,
            map_width: 6144,
            map_height: 4096,
            pack_revision: "rev1".to_string(),
            floors: vec![],
            sewer_entries: vec![],
            markers: vec![],
            player_pose: crate::minimap_tracker::PlayerPosePayload {
                matched: false,
                tracking_active: false,
                target_kind: "none".to_string(),
                scene_id: None,
                floor_id: None,
                lat_lng: None,
                heading_deg: 0.0,
                confidence: 0.0,
                teleported: false,
                updated_at_ms: 0,
                segments: vec![],
                trail_incremental: false,
                trail_start_ms: None,
            },
            tracking_availability: crate::minimap_tracker::TrackingAvailabilityPayload::default(),
            navigation_state: crate::navigation::NavigationStatePayload::default(),
            route: crate::RadarRoutePayload::inactive(),
        };
        let v = serde_json::to_value(&payload).unwrap();
        assert_eq!(v.get("visible").and_then(|x| x.as_bool()), Some(true));
    }

    #[test]
    fn shared_pack_serializes_identically_to_owned_pack_data() {
        use crate::pack_loader::{IndoorData, PackData};
        use crate::SharedPack;
        use std::sync::Arc;

        let pack = PackData {
            pack_dir: "C:/mock/pack".to_string(),
            map_width: 6144,
            map_height: 4096,
            categories: vec![],
            markers: vec![],
            regions: vec![],
            indoor: IndoorData::default(),
            total_markers: 0,
            runtime_index: Default::default(),
        };
        let owned_json = serde_json::to_string(&pack).unwrap();
        let shared = SharedPack(Arc::new(pack));
        let shared_json = serde_json::to_string(&shared).unwrap();
        assert_eq!(owned_json, shared_json);
    }
}
