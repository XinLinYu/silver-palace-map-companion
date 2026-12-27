//! Shared minigame runtime scheduler: manages manual start/stop lifecycle, 16:9 safe-zone
//! coordinate mapping, transparent overlay payload emission, and opt-in AutoExecute dispatch.

pub mod coffee;
pub mod coffee_templates;
mod flow;
pub mod input_exec;
mod meter;
mod queue;
pub mod redvine;
#[cfg(test)]
mod replay;

use self::coffee::{
    build_coffee_annotations, inspect_qte_bar_crop, CoffeeFrameAnalysis, CoffeeMatcher,
    CoffeePage, QteAction, QtePredictor, NEXT_BTN_NORM_RECT, QTE_CROP_NORM,
};
use self::flow::{Action, CoffeeFlow};
use self::input_exec::{
    any_modifier_key_down, check_input_privilege_compat, is_window_foreground, InputExecutor,
    InputPrivilegeStatus, SafetyGuard, StopReason,
};
use self::meter::{heat_gauge, HeatAction, Heating};
use self::queue::Queue;
use crate::screen_capture::{
    capture_game_rect_rgba_unified, capture_rect_rgba_reuse_persistent, find_game_window_hwnd,
    inspect_game_window, query_game_client_rect, release_thread_gdi_surface,
    resolve_capture_decision, ScreenRect,
};
use crate::wgc_capture;
use image::RgbaImage;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MinigameKind {
    Coffee,
    RedVine,
}

impl MinigameKind {
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "redvine" | "red_vine" => Self::RedVine,
            _ => Self::Coffee,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Coffee => "coffee",
            Self::RedVine => "redvine",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MinigameRunMode {
    VisualHint,
    AutoExecute,
}

impl MinigameRunMode {
    pub fn parse(raw: &str, risk_accepted: bool) -> Self {
        if !risk_accepted {
            return Self::VisualHint;
        }
        match raw.trim() {
            "autoExecute" | "auto_execute" | "auto" => Self::AutoExecute,
            _ => Self::VisualHint,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlayAnnotation {
    pub id: String,
    /// Normalized `[x, y, w, h]` relative to the full game client rectangle (`0.0..1.0`).
    pub norm_rect: [f32; 4],
    pub kind: String,
    pub badge: String,
    pub tone: String,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QteTelemetry {
    pub zone_top_norm: f32,
    pub zone_bot_norm: f32,
    pub pointer_y_norm: Option<f32>,
    pub predicted_y_norm: Option<f32>,
    pub velocity_norm_per_sec: f32,
    pub ready_to_hit: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MinigameOverlayPayload {
    pub active: bool,
    pub game: MinigameKind,
    pub mode: MinigameRunMode,
    pub phase_label: String,
    pub summary: String,
    pub hotkey_toggle: String,
    pub hotkey_stop: String,
    pub stop_reason: Option<String>,
    pub client_rect: [i32; 4],
    pub annotations: Vec<OverlayAnnotation>,
    pub qte_telemetry: Option<QteTelemetry>,
    #[serde(skip_deserializing, skip_serializing_if = "Option::is_none")]
    pub redvine: Option<redvine::Advice>,
}

impl Default for MinigameOverlayPayload {
    fn default() -> Self {
        Self {
            active: false,
            game: MinigameKind::Coffee,
            mode: MinigameRunMode::VisualHint,
            phase_label: String::new(),
            summary: String::new(),
            hotkey_toggle: "Alt+G".to_string(),
            hotkey_stop: "Alt+F10".to_string(),
            stop_reason: None,
            client_rect: [0, 0, 1280, 720],
            annotations: Vec::new(),
            qte_telemetry: None,
            redvine: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MinigameStatusPayload {
    pub active: bool,
    pub game: MinigameKind,
    pub mode: MinigameRunMode,
    pub phase_label: String,
    pub summary: String,
    pub last_stop_reason: Option<String>,
    pub privilege: InputPrivilegeStatus,
}

impl Default for MinigameStatusPayload {
    fn default() -> Self {
        Self {
            active: false,
            game: MinigameKind::Coffee,
            mode: MinigameRunMode::VisualHint,
            phase_label: "待命".to_string(),
            summary: "进入玩法后按热键手动开启".to_string(),
            last_stop_reason: None,
            privilege: InputPrivilegeStatus {
                game_found: false,
                can_send_input: false,
                uipi_blocked: false,
                message: "未检测游戏窗口".to_string(),
            },
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MinigameDiagnosticResult {
    pub ok: bool,
    pub game: MinigameKind,
    pub phase_label: String,
    pub summary: String,
    pub detected_items: Vec<String>,
    pub client_size: [u32; 2],
    pub capture_backend: String,
    pub elapsed_ms: u64,
}

/// Resolution-adaptive 16:9 UI canvas inside any game client rectangle (16:9, 16:10, 21:9, 32:9).
#[derive(Debug, Clone, Copy)]
pub struct UiCanvasRect {
    pub client: ScreenRect,
    /// Offset of the 16:9 UI safe-zone origin inside the client image (pixels).
    pub ui_x: f32,
    pub ui_y: f32,
    pub ui_w: f32,
    pub ui_h: f32,
}

impl UiCanvasRect {
    pub fn from_client_rect(client: ScreenRect) -> Self {
        let cw = client.w.max(1) as f32;
        let ch = client.h.max(1) as f32;
        let ui_h = ch.min(cw * (9.0 / 16.0)).max(180.0);
        let ui_w = ui_h * (16.0 / 9.0);
        let ui_x = ((cw - ui_w) * 0.5).max(0.0);
        let ui_y = ((ch - ui_h) * 0.5).max(0.0);
        Self {
            client,
            ui_x,
            ui_y,
            ui_w,
            ui_h,
        }
    }

    #[inline]
    pub fn norm_to_img_f32(&self, nx: f32, ny: f32) -> (f32, f32) {
        (self.ui_x + nx * self.ui_w, self.ui_y + ny * self.ui_h)
    }

    /// Top-anchored UI coordinates (customer queue, timer bar, right selection grid).
    /// Identical to `norm_to_img_f32` on 16:9 and ultrawide (where `ui_y == 0`),
    /// and matches the game's top-pinned layout on taller 16:10 screens.
    #[inline]
    pub fn top_norm_to_img_f32(&self, nx: f32, ny: f32) -> (f32, f32) {
        (self.ui_x + nx * self.ui_w, ny * self.ui_h)
    }

    /// Bottom-anchored UI coordinates (right-panel Next button).
    /// Identical to `norm_to_img_f32` on 16:9 and ultrawide, and matches bottom-pinned
    /// controls on taller 16:10 screens.
    #[inline]
    pub fn bottom_norm_to_img_f32(&self, nx: f32, ny: f32) -> (f32, f32) {
        (
            self.ui_x + nx * self.ui_w,
            self.client.h as f32 - (1.0 - ny) * self.ui_h,
        )
    }

    #[inline]
    pub fn norm_to_screen_px(&self, nx: f32, ny: f32) -> (i32, i32) {
        let (ix, iy) = self.norm_to_img_f32(nx, ny);
        (
            self.client.x + ix.round() as i32,
            self.client.y + iy.round() as i32,
        )
    }

    #[inline]
    pub fn top_norm_to_screen_px(&self, nx: f32, ny: f32) -> (i32, i32) {
        let (ix, iy) = self.top_norm_to_img_f32(nx, ny);
        (
            self.client.x + ix.round() as i32,
            self.client.y + iy.round() as i32,
        )
    }

    #[inline]
    pub fn bottom_norm_to_screen_px(&self, nx: f32, ny: f32) -> (i32, i32) {
        let (ix, iy) = self.bottom_norm_to_img_f32(nx, ny);
        (
            self.client.x + ix.round() as i32,
            self.client.y + iy.round() as i32,
        )
    }

    pub fn ui_norm_rect_to_screen_rect(&self, nr: [f32; 4]) -> ScreenRect {
        let x0 = self.client.x + (self.ui_x + nr[0] * self.ui_w).floor() as i32;
        let y0 = self.client.y + (self.ui_y + nr[1] * self.ui_h).floor() as i32;
        let w = ((nr[2] * self.ui_w).ceil() as u32).max(16);
        let h = ((nr[3] * self.ui_h).ceil() as u32).max(16);
        ScreenRect { x: x0, y: y0, w, h }
    }

    pub fn ui_norm_rect_to_client_norm(&self, nr: [f32; 4], cw: u32, ch: u32) -> [f32; 4] {
        let cwf = cw.max(1) as f32;
        let chf = ch.max(1) as f32;
        [
            (self.ui_x + nr[0] * self.ui_w) / cwf,
            (self.ui_y + nr[1] * self.ui_h) / chf,
            (nr[2] * self.ui_w) / cwf,
            (nr[3] * self.ui_h) / chf,
        ]
    }

    pub fn top_ui_norm_rect_to_client_norm(&self, nr: [f32; 4], cw: u32, ch: u32) -> [f32; 4] {
        let cwf = cw.max(1) as f32;
        let chf = ch.max(1) as f32;
        [
            (self.ui_x + nr[0] * self.ui_w) / cwf,
            (nr[1] * self.ui_h) / chf,
            (nr[2] * self.ui_w) / cwf,
            (nr[3] * self.ui_h) / chf,
        ]
    }

    pub fn bottom_ui_norm_rect_to_client_norm(&self, nr: [f32; 4], cw: u32, ch: u32) -> [f32; 4] {
        let cwf = cw.max(1) as f32;
        let chf = ch.max(1) as f32;
        let y0 = self.client.h as f32 - (1.0 - nr[1]) * self.ui_h;
        [
            (self.ui_x + nr[0] * self.ui_w) / cwf,
            y0 / chf,
            (nr[2] * self.ui_w) / cwf,
            (nr[3] * self.ui_h) / chf,
        ]
    }
}

#[derive(Debug, Clone)]
pub struct MinigameSessionConfig {
    pub game: MinigameKind,
    pub mode: MinigameRunMode,
    pub capture_backend: String,
    pub coffee_qte_lead_ms: u32,
    pub redvine_dir: std::path::PathBuf,
    pub redvine_deck: usize,
    pub hotkey_toggle: String,
    pub hotkey_stop: String,
}

pub struct MinigameManager {
    pub active: Arc<AtomicBool>,
    pub stop_flag: Arc<AtomicBool>,
    pub emergency_flag: Arc<AtomicBool>,
    last_overlay: Arc<Mutex<MinigameOverlayPayload>>,
    last_status: Arc<Mutex<MinigameStatusPayload>>,
    worker: Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl Default for MinigameManager {
    fn default() -> Self {
        Self::new()
    }
}

impl MinigameManager {
    pub fn new() -> Self {
        Self {
            active: Arc::new(AtomicBool::new(false)),
            stop_flag: Arc::new(AtomicBool::new(false)),
            emergency_flag: Arc::new(AtomicBool::new(false)),
            last_overlay: Arc::new(Mutex::new(MinigameOverlayPayload::default())),
            last_status: Arc::new(Mutex::new(MinigameStatusPayload::default())),
            worker: Mutex::new(None),
        }
    }

    pub fn is_active(&self) -> bool {
        self.active.load(Ordering::SeqCst)
    }

    pub fn redvine_active(&self) -> bool {
        self.is_active() && self.last_status.lock().is_ok_and(|s| s.active && s.game == MinigameKind::RedVine)
    }

    pub fn overlay_snapshot(&self) -> MinigameOverlayPayload {
        self.last_overlay
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    pub fn status_snapshot(&self, default_game: MinigameKind, default_mode: MinigameRunMode) -> MinigameStatusPayload {
        let game_hwnd = find_game_window_hwnd().unwrap_or(0);
        let priv_st = check_input_privilege_compat(game_hwnd);
        let mut st = self
            .last_status
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        if !self.is_active() {
            st.active = false;
            st.game = default_game;
            st.mode = if default_game == MinigameKind::RedVine { MinigameRunMode::VisualHint } else { default_mode };
        }
        st.privilege = priv_st;
        st
    }

    pub fn request_stop(&self, emergency: bool) {
        if emergency {
            self.emergency_flag.store(true, Ordering::SeqCst);
        }
        self.stop_flag.store(true, Ordering::SeqCst);
    }

    fn arm(&self, mode: MinigameRunMode, arm_stop: impl FnOnce() -> bool) -> Result<(), String> {
        self.stop_flag.store(false, Ordering::SeqCst);
        self.emergency_flag.store(false, Ordering::SeqCst);
        if !arm_stop() && mode == MinigameRunMode::AutoExecute {
            return Err("急停快捷键未能注册，请检查快捷键冲突后重试".to_string());
        }
        // A stop arriving while Windows registered the key must win over startup.
        if self.stop_flag.load(Ordering::SeqCst) {
            return Err(StopReason::EmergencyHotkey.as_message().to_string());
        }
        self.active.store(true, Ordering::SeqCst);
        Ok(())
    }

    /// Tauri exits the process after its event loop, without waiting for workers.
    /// Give a held mouse button or heating Space press a chance to send its key-up.
    pub fn shutdown(&self) {
        if let Ok(mut worker) = self.worker.lock() {
            self.request_stop(true);
            if let Some(handle) = worker.take() {
                let _ = handle.join();
            }
        }
    }

    pub fn start_session<FOverlay, FStatus, FDone>(
        &self,
        mut cfg: MinigameSessionConfig,
        on_overlay: FOverlay,
        on_status: FStatus,
        on_done: FDone,
        arm_stop: impl FnOnce() -> bool,
    ) -> Result<MinigameStatusPayload, String>
    where
        FOverlay: Fn(MinigameOverlayPayload) + Send + 'static,
        FStatus: Fn(MinigameStatusPayload) + Send + 'static,
        FDone: Fn(StopReason, ScreenRect) + Send + 'static,
    {
        if cfg.game == MinigameKind::RedVine {
            cfg.mode = MinigameRunMode::VisualHint;
            if !redvine::ocr::ready(&cfg.redvine_dir) {
                return Err("请在小游戏面板安装红藤离线识别组件".into());
            }
        }

        let mut worker = self.worker.try_lock().map_err(|_| "小游戏辅助正在启动")?;
        if self.is_active() {
            return Err("小游戏辅助已在运行".to_string());
        }
        if let Some(previous) = worker.take() {
            let _ = previous.join();
        }
        let Some(game_info) = inspect_game_window(None, |_, _| None).filter(|w| !w.is_fallback_fg) else {
            return Err("未检测到运行中的《白银之城》游戏窗口（请确认游戏未最小化）".to_string());
        };
        if game_info.is_iconic {
            return Err("游戏窗口处于最小化状态，请恢复窗口后再开启".to_string());
        }
        let game_hwnd = game_info.hwnd;
        let client_rect = game_info.client_rect;

        let privilege = check_input_privilege_compat(game_hwnd);
        if cfg.mode == MinigameRunMode::AutoExecute && !privilege.can_send_input {
            return Err(privilege.message);
        }

        self.arm(cfg.mode, arm_stop)?;

        let init_status = MinigameStatusPayload {
            active: true,
            game: cfg.game,
            mode: cfg.mode,
            phase_label: if cfg.game == MinigameKind::RedVine { "红藤秘弈" } else { "正在识别咖啡工坊..." }.to_string(),
            summary: if cfg.mode == MinigameRunMode::AutoExecute {
                format!(
                    "自动执行已启动（{} / {} / 移动鼠标即可急停）",
                    cfg.hotkey_toggle, cfg.hotkey_stop
                )
            } else {
                format!("纯视觉提示已启动（按 {} 停止）", cfg.hotkey_toggle)
            },
            last_stop_reason: None,
            privilege: privilege.clone(),
        };
        if let Ok(mut g) = self.last_status.lock() {
            *g = init_status.clone();
        }
        on_status(init_status.clone());

        let active_flag = self.active.clone();
        let stop_flag = self.stop_flag.clone();
        let emergency_flag = self.emergency_flag.clone();
        let last_overlay = self.last_overlay.clone();
        let last_status = self.last_status.clone();

        let handle = std::thread::Builder::new()
            .name(format!("sp-minigame-{}",cfg.game.as_str()))
            .spawn(move || {
                let stop_reason = run_worker_loop(
                    cfg.clone(),
                    game_hwnd,
                    client_rect,
                    stop_flag,
                    emergency_flag,
                    last_overlay.clone(),
                    last_status.clone(),
                    &on_overlay,
                    &on_status,
                );

                // Live tracking is suspended until this flag clears. Shut down
                // this capture stream and persistent GDI surface before resuming.
                wgc_capture::release_wgc_session();
                release_thread_gdi_surface();
                active_flag.store(false, Ordering::SeqCst);
                let reason_text = stop_reason.as_message().to_string();
                let manual_stop = matches!(
                    stop_reason,
                    StopReason::UserToggle | StopReason::EmergencyHotkey
                );
                let hide_overlay = MinigameOverlayPayload {
                    active: false,
                    game: cfg.game,
                    mode: cfg.mode,
                    phase_label: "已停止".to_string(),
                    summary: reason_text.clone(),
                    hotkey_toggle: cfg.hotkey_toggle.clone(),
                    hotkey_stop: cfg.hotkey_stop.clone(),
                    stop_reason: Some(reason_text.clone()),
                    client_rect: [
                        client_rect.x,
                        client_rect.y,
                        client_rect.w as i32,
                        client_rect.h as i32,
                    ],
                    annotations: Vec::new(),
                    qte_telemetry: None,
                    redvine: None,
                };
                if let Ok(mut g) = last_overlay.lock() {
                    *g = hide_overlay.clone();
                }
                if manual_stop || matches!(stop_reason, StopReason::FocusLost | StopReason::GameClosed) {
                    on_overlay(hide_overlay);
                }

                let final_status = MinigameStatusPayload {
                    active: false,
                    game: cfg.game,
                    mode: cfg.mode,
                    phase_label: if stop_reason.is_pause() { "已暂停" } else { "待命" }.to_string(),
                    summary: reason_text.clone(),
                    last_stop_reason: Some(reason_text.clone()),
                    privilege: check_input_privilege_compat(game_hwnd),
                };
                if let Ok(mut g) = last_status.lock() {
                    *g = final_status.clone();
                }
                on_status(final_status);
                on_done(stop_reason, client_rect);
            })
            .map_err(|e| {
                self.active.store(false, Ordering::SeqCst);
                format!("启动小游戏线程失败: {}", e)
            })?;

        *worker = Some(handle);
        Ok(init_status)
    }
}

/// Runs one single-frame Coffee Workshop recognition snapshot for diagnostics & calibration tests.
pub fn diagnose_coffee_snapshot(capture_backend: &str) -> Result<MinigameDiagnosticResult, String> {
    let t0 = Instant::now();
    let Some(info) = inspect_game_window(None, |_, _| None).filter(|w| !w.is_fallback_fg) else {
        return Err("未检测到运行中的《白银之城》游戏窗口".to_string());
    };
    if info.is_iconic {
        return Err("游戏窗口已最小化".to_string());
    }
    let rect = info.client_rect;
    let decision = resolve_capture_decision(capture_backend, rect, false);
    let mut reuse: Option<RgbaImage> = None;
    let (eff_backend, _) =
        capture_game_rect_rgba_unified(Some(info.hwnd), rect, &decision, &mut reuse)?;
    let img = reuse
        .as_ref()
        .ok_or_else(|| "抓帧缓冲区为空".to_string())?;
    let canvas = UiCanvasRect::from_client_rect(rect);
    let mut matcher = CoffeeMatcher::new();
    let analysis = matcher.analyze_full_frame(img, &canvas);
    let detected_items: Vec<String> = analysis
        .order
        .slots
        .iter()
        .map(|s| format!("{} ({:.0}%)", s.item.label_zh(), s.score * 100.0))
        .collect();
    Ok(MinigameDiagnosticResult {
        ok: analysis.page != CoffeePage::Unknown,
        game: MinigameKind::Coffee,
        phase_label: analysis.page.label_zh().to_string(),
        summary: analysis.summary,
        detected_items,
        client_size: [rect.w, rect.h],
        capture_backend: eff_backend.as_str().to_string(),
        elapsed_ms: t0.elapsed().as_millis() as u64,
    })
}

#[allow(clippy::too_many_arguments)]
fn run_worker_loop<FOverlay, FStatus>(
    cfg: MinigameSessionConfig,
    game_hwnd: isize,
    initial_rect: ScreenRect,
    stop_flag: Arc<AtomicBool>,
    emergency_flag: Arc<AtomicBool>,
    last_overlay: Arc<Mutex<MinigameOverlayPayload>>,
    last_status: Arc<Mutex<MinigameStatusPayload>>,
    on_overlay: &FOverlay,
    on_status: &FStatus,
) -> StopReason
where
    FOverlay: Fn(MinigameOverlayPayload),
    FStatus: Fn(MinigameStatusPayload),
{
    let mut last_status_summary = String::new();
    let mut last_phase = String::new();
    let mut last_emitted_overlay: Option<MinigameOverlayPayload> = None;
    let privilege = check_input_privilege_compat(game_hwnd);
    let mut emit = |payload: MinigameOverlayPayload| {
        if last_emitted_overlay.as_ref() != Some(&payload) {
            last_emitted_overlay = Some(payload.clone());
            if let Ok(mut g) = last_overlay.lock() {
                *g = payload.clone();
            }
            on_overlay(payload.clone());
        }
        if last_status_summary != payload.summary || last_phase != payload.phase_label {
            last_status_summary = payload.summary.clone();
            last_phase = payload.phase_label.clone();
            let status = MinigameStatusPayload {
                active: true,
                game: cfg.game,
                mode: cfg.mode,
                phase_label: payload.phase_label,
                summary: payload.summary,
                last_stop_reason: None,
                privilege: privilege.clone(),
            };
            if let Ok(mut g) = last_status.lock() {
                *g = status.clone();
            }
            on_status(status);
        }
    };
    let mut guard = SafetyGuard::new(stop_flag, emergency_flag, game_hwnd, false)
        .with_client_width(initial_rect.w);
    if cfg.game == MinigameKind::RedVine {
        return redvine::drive(&cfg, &mut guard, &mut emit).err().unwrap_or(StopReason::SceneExited);
    }
    let mut exec = InputExecutor::new();
    let result = drive_coffee(&cfg, initial_rect, &mut guard, &mut exec, &mut emit);
    if let Err(reason) = exec.release() {
        return reason;
    }
    result.err().unwrap_or(StopReason::SceneExited)
}

fn overlay(
    cfg: &MinigameSessionConfig,
    rect: ScreenRect,
    phase: &str,
    summary: String,
) -> MinigameOverlayPayload {
    MinigameOverlayPayload {
        active: true,
        game: cfg.game,
        mode: cfg.mode,
        phase_label: phase.to_string(),
        summary,
        hotkey_toggle: cfg.hotkey_toggle.clone(),
        hotkey_stop: cfg.hotkey_stop.clone(),
        stop_reason: None,
        client_rect: [rect.x, rect.y, rect.w as i32, rect.h as i32],
        annotations: Vec::new(),
        qte_telemetry: None,
        redvine: None,
    }
}

// Share one sequence across full and cropped reads. A timeout never reuses an old buffer.
struct Frames {
    seq: u64,
    last_good: Instant,
    use_gdi: bool,
    last_was_gdi: bool,
}

impl Frames {
    // A fresh sequence number is insufficient if the frame was already queued
    // before the last click. Discard it rather than evaluating stale feedback.
    fn accept(&mut self, timestamp: Option<Instant>, fast: bool) -> Result<Option<Instant>, StopReason> {
        let max_age = Duration::from_millis(if fast { 90 } else { 250 });
        if let Some(stamp) = timestamp.filter(|t| *t > self.last_good && t.elapsed() < max_age) {
            self.last_good = stamp;
            return Ok(Some(stamp));
        }
        if self.last_good.elapsed() >= Duration::from_secs(3) {
            return Err(StopReason::CaptureStalled);
        }
        Ok(None)
    }

    fn read(
        &mut self,
        cfg: &MinigameSessionConfig,
        hwnd: isize,
        rect: ScreenRect,
        fast: bool,
        buf: &mut Option<RgbaImage>,
    ) -> Result<Option<Instant>, StopReason> {
        let decision = resolve_capture_decision(&cfg.capture_backend, rect, false);
        let mut timestamp = None;
        if !self.use_gdi && decision.backend.is_wgc() {
            match wgc_capture::wait_next_wgc_crop_rgba(
                hwnd, rect, decision.hdr_info, self.seq, Duration::from_millis(20), buf,
            ) {
                Ok(Some(meta)) => {
                    self.seq = meta.seq;
                    timestamp = Some(meta.captured_at);
                }
                Ok(None) => {}
                Err(err) => {
                    eprintln!("[minigame] WGC capture failed; switching to GDI: {err}");
                    self.use_gdi = true;
                    wgc_capture::release_wgc_session();
                }
            }
        }
        let using_gdi = self.use_gdi || !decision.backend.is_wgc();
        self.last_was_gdi = using_gdi;
        if using_gdi {
            if !is_window_foreground(hwnd) { return Err(StopReason::FocusLost); }
            let start = Instant::now();
            if capture_rect_rgba_reuse_persistent(rect, buf).is_ok() {
                timestamp = Some(start);
            }
        }
        self.accept(timestamp, fast)
    }
}

fn drive_coffee(
    cfg: &MinigameSessionConfig,
    mut rect: ScreenRect,
    guard: &mut SafetyGuard,
    exec: &mut InputExecutor,
    emit: &mut impl FnMut(MinigameOverlayPayload),
) -> Result<(), StopReason> {
    let auto = cfg.mode == MinigameRunMode::AutoExecute;
    let hwnd = guard.game_hwnd;
    let start = Instant::now();
    // The sidebar returns focus asynchronously. Do not draw over or capture another app.
    while !is_window_foreground(hwnd) {
        if start.elapsed() >= Duration::from_secs(6) {
            return Err(StopReason::FocusLost);
        }
        guard.interruptible_sleep(Duration::from_millis(50))?;
    }
    guard.enforce_foreground = auto;
    if auto && any_modifier_key_down() {
        emit(overlay(cfg, rect, "等待松开快捷键", format!("松开 {} 后开始自动执行", cfg.hotkey_toggle)));
        while any_modifier_key_down() {
            guard.interruptible_sleep(Duration::from_millis(16))?;
        }
    }

    let origin = Instant::now();
    let mut frames = Frames { seq: 0, last_good: origin, use_gdi: false, last_was_gdi: false };
    let mut flow = CoffeeFlow::default();
    let mut matcher = CoffeeMatcher::new();
    let mut buf = None;
    let mut unknown_since = None;
    let mut outside_since = None;
    let mut seen = false;
    let mut last_scene_sig: Option<[u8; 96]> = None;
    loop {
        let iter_start = Instant::now();
        guard.check()?;
        if !is_window_foreground(hwnd) { return Err(StopReason::FocusLost); }
        let cur_rect = query_game_client_rect(hwnd).ok_or(StopReason::GameClosed)?;
        if rect != cur_rect {
            rect = cur_rect;
            *guard = guard.clone().with_client_width(rect.w);
            flow.break_streak();
        }
        let canvas = UiCanvasRect::from_client_rect(rect);
        let Some(captured) = frames.read(cfg, hwnd, rect, false, &mut buf)? else {
            if frames.last_good.elapsed() > Duration::from_millis(250) {
                flow.break_streak();
            }
            guard.interruptible_sleep(Duration::from_millis(12))?;
            continue;
        };
        let img = buf.as_ref().ok_or(StopReason::CaptureStalled)?;
        let mut a = matcher.analyze_full_frame(img, &canvas);
        let now = origin.elapsed().as_millis() as u64;
        if a.page == CoffeePage::Unknown {
            let start = *unknown_since.get_or_insert_with(Instant::now);
            if seen && !coffee::timer_visible(img, &canvas) {
                let outside = outside_since.get_or_insert_with(Instant::now);
                if outside.elapsed() >= Duration::from_secs(3) {
                    return Err(StopReason::SceneExited);
                }
            } else {
                outside_since = None;
            }
            if start.elapsed() >= Duration::from_secs(if seen { 12 } else { 6 }) {
                return Err(StopReason::SceneExited);
            }
            if seen { a.summary = "等待制作画面更新".to_string(); }
        } else {
            unknown_since = None;
            outside_since = None;
            seen = true;
        }
        let action = if auto {
            let mut q = Queue::read(img, &canvas, &matcher, &a, flow.watch_transition());
            let sig = coffee::scene_liveness_signature(img, &canvas);
            let moved = match last_scene_sig.as_ref() {
                None => {
                    last_scene_sig = Some(sig);
                    false
                }
                Some(prev) => {
                    if coffee::scene_signature_changed(prev, &sig) {
                        last_scene_sig = Some(sig);
                        true
                    } else {
                        false
                    }
                }
            };
            q.live_frame = moved;
            if captured.elapsed() > Duration::from_millis(300) {
                return Err(StopReason::CaptureStalled);
            }
            flow.observe(now, &a, q)?
        } else {
            match a.page {
                CoffeePage::Step3Heat => Action::Heat,
                CoffeePage::Step4Qte => Action::Froth,
                _ => Action::Wait,
            }
        };
        guard.check()?;
        if matches!(action, Action::Heat | Action::Froth) {
            run_meter(cfg, &canvas, &mut a, &mut frames, guard, exec, emit)?;
            frames.last_good = Instant::now();
            last_scene_sig = None;
            flow.meter_finished(origin.elapsed().as_millis() as u64);
            guard.interruptible_sleep(Duration::from_millis(20))?;
            continue;
        }
        let waiting = auto && action == Action::Wait;
        let show_active = !waiting || (auto && flow.is_choosing(a.page));
        let summary = match action {
            Action::Select(item) => format!("正在选择：{}", item.label_zh()),
            Action::Next => "正在进入下一步".to_string(),
            _ if waiting && seen => flow.waiting_label().to_string(),
            _ => a.summary.clone(),
        };
        let phase = if flow.retrying() {
            "重新核对配方，重做一次"
        } else if !show_active && seen {
            "核对中"
        } else {
            a.page.label_zh()
        };
        let mut notice = overlay(cfg, rect, phase, summary);
        if show_active {
            if auto {
                flow.apply_active_overlay(&mut a);
            }
            notice.annotations = build_coffee_annotations(&a, &canvas, rect.w, rect.h);
        }
        emit(notice);
        let acted = match action {
            Action::Select(item) => {
                let (x, y) = item.tile_icon_center();
                let (sx, sy) = canvas.top_norm_to_screen_px(x, y);
                exec.move_and_click(sx, sy, None, guard)?;
                frames.last_good = Instant::now();
                true
            }
            Action::Next => {
                let [x, y, w, h] = NEXT_BTN_NORM_RECT;
                let (sx, sy) = canvas.bottom_norm_to_screen_px(x + w * 0.5, y + h * 0.5);
                exec.move_and_click(sx, sy, Some(canvas.norm_to_screen_px(0.5, 0.5)), guard)?;
                frames.last_good = Instant::now();
                true
            }
            _ => false,
        };
        let sleep_dur = if !auto {
            Duration::from_millis(95).saturating_sub(iter_start.elapsed())
        } else if acted {
            Duration::from_millis(16)
        } else {
            Duration::from_millis(16)
                .saturating_sub(iter_start.elapsed())
                .max(Duration::from_millis(if frames.last_was_gdi { 8 } else { 4 }))
        };
        if !sleep_dur.is_zero() {
            guard.interruptible_sleep(sleep_dur)?;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn run_meter(
    cfg: &MinigameSessionConfig,
    canvas: &UiCanvasRect,
    a: &mut CoffeeFrameAnalysis,
    frames: &mut Frames,
    guard: &mut SafetyGuard,
    exec: &mut InputExecutor,
    emit: &mut impl FnMut(MinigameOverlayPayload),
) -> Result<(), StopReason> {
    let auto = cfg.mode == MinigameRunMode::AutoExecute;
    let rect = canvas.client;
    let crop = canvas.ui_norm_rect_to_screen_rect(QTE_CROP_NORM);
    let local = UiCanvasRect {
        ui_x: canvas.ui_x - (crop.x - rect.x) as f32,
        ui_y: canvas.ui_y - (crop.y - rect.y) as f32,
        ..*canvas
    };
    let heat = a.page == CoffeePage::Step3Heat;
    let mut heating = Heating::default();
    let mut predictor = QtePredictor::new(cfg.coffee_qte_lead_ms);
    let mut buf = None;
    let mut prev = None;
    let started = Instant::now();
    let mut last_seen = started;
    let mut last_emit = None;
    loop {
        guard.check()?;
        if !is_window_foreground(guard.game_hwnd) { return Err(StopReason::FocusLost); }
        if started.elapsed() > Duration::from_secs(12) {
            return Err(StopReason::MeterStalled);
        }
        let Some(stamp) = frames.read(cfg, guard.game_hwnd, crop, true, &mut buf)? else {
            if heat && auto && heating.target.is_some() && last_seen.elapsed() > Duration::from_millis(110) {
                return Err(StopReason::CaptureStalled);
            }
            guard.interruptible_sleep(Duration::from_millis(6))?;
            continue;
        };
        let img = buf.as_ref().ok_or(StopReason::CaptureStalled)?;
        let t = stamp.saturating_duration_since(started).as_secs_f64();
        let mut summary = a.summary.clone();
        let mut sent = false;
        let mut annotations = Vec::new();
        if heat {
            let Some(gauge) = heat_gauge(img, &local, heating.target) else {
                if auto {
                    exec.release()?;
                    return Err(StopReason::MeterStalled);
                }
                return Ok(());
            };
            if auto {
                match heating.update(t, gauge, cfg.coffee_qte_lead_ms)? {
                    HeatAction::Hold => {
                        exec.hold_space(guard)?;
                        frames.last_good = Instant::now();
                    }
                    HeatAction::Release => {
                        exec.release()?;
                        guard.allow_page_recenter(canvas.norm_to_screen_px(0.5, 0.5));
                        return Ok(());
                    }
                    HeatAction::Wait => {}
                }
                summary = "正在控火，接近目标刻线时松开空格".to_string();
            } else {
                heating.target = Some(gauge.target);
            }
            annotations.push(OverlayAnnotation {
                id: "heat-target".to_string(),
                norm_rect: canvas.ui_norm_rect_to_client_norm(
                    [0.653, gauge.target - 0.008, 0.025, 0.016], rect.w, rect.h),
                kind: "qte_zone".to_string(),
                badge: "目标火候".to_string(),
                tone: "warn".to_string(),
                detail: None,
            });
        } else {
            let obs = inspect_qte_bar_crop(img, prev.as_ref(), QTE_CROP_NORM);
            let ring = meter::froth_ring(img, &local);
            if ring == meter::Ring::Full {
                return Ok(());
            }
            if !obs.track_detected {
                // A new yellow band may appear after the scoring animation.
                // A visible pitcher means it is still the same frothing step.
                if ring == meter::Ring::Absent && last_seen.elapsed() >= Duration::from_millis(180) {
                    return Ok(());
                }
                guard.interruptible_sleep(Duration::from_millis(10))?;
                continue;
            }
            let (action, telemetry) = predictor.update(t, &obs);
            if auto && action == QteAction::TriggerSpace && !any_modifier_key_down() {
                exec.press_space(guard, 32)?;
                predictor.sent(t, &obs);
                frames.last_good = Instant::now();
                sent = true;
            }
            a.qte_telemetry = Some(telemetry);
            annotations = build_coffee_annotations(a, canvas, rect.w, rect.h);
            if auto {
                summary = if sent { "已按空格，等待打发反馈" } else { "正在追踪打发指针" }.to_string();
                if let Some(zone) = annotations.first_mut() {
                    zone.badge = if sent { "已按空格" } else { "打发目标" }.to_string();
                }
            }
            std::mem::swap(&mut buf, &mut prev);
        }
        last_seen = Instant::now();
        if sent || last_emit.is_none_or(|when: Instant| when.elapsed() >= Duration::from_millis(40)) {
            let mut payload = overlay(cfg, rect, a.page.label_zh(), summary);
            payload.annotations = annotations;
            payload.qte_telemetry = a.qte_telemetry.clone();
            emit(payload);
            last_emit = Some(Instant::now());
        }
        let pace = Duration::from_millis(10).saturating_sub(stamp.elapsed());
        if !pace.is_zero() {
            guard.interruptible_sleep(pace)?;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ui_canvas_rect_handles_16_9_and_ultrawide_pillarbox() {
        let std1080 = UiCanvasRect::from_client_rect(ScreenRect {
            x: 0,
            y: 0,
            w: 1920,
            h: 1080,
        });
        assert!((std1080.ui_w - 1920.0).abs() < 0.5);
        assert!((std1080.ui_h - 1080.0).abs() < 0.5);
        assert!(std1080.ui_x.abs() < 0.5);

        let uw21 = UiCanvasRect::from_client_rect(ScreenRect {
            x: 100,
            y: 50,
            w: 3440,
            h: 1440,
        });
        assert!((uw21.ui_h - 1440.0).abs() < 0.5);
        assert!((uw21.ui_w - 2560.0).abs() < 0.5);
        assert!((uw21.ui_x - 440.0).abs() < 0.5);
        let (sx, sy) = uw21.norm_to_screen_px(0.5, 0.5);
        assert_eq!(sx, 100 + 1720);
        assert_eq!(sy, 50 + 720);
        assert_eq!(std1080.top_norm_to_screen_px(0.784, 0.2507), std1080.norm_to_screen_px(0.784, 0.2507));
        assert_eq!(std1080.bottom_norm_to_screen_px(0.859, 0.918), std1080.norm_to_screen_px(0.859, 0.918));
        assert_eq!(uw21.top_norm_to_screen_px(0.784, 0.2507), uw21.norm_to_screen_px(0.784, 0.2507));
        assert_eq!(uw21.bottom_norm_to_screen_px(0.859, 0.918), uw21.norm_to_screen_px(0.859, 0.918));

        // 16:10 (2560x1600): top-pinned queue/grid, center-pinned gauges, bottom-pinned Next button.
        let r1610 = UiCanvasRect::from_client_rect(ScreenRect { x: 0, y: 0, w: 2560, h: 1600 });
        assert!((r1610.ui_w - 2560.0).abs() < 0.5);
        assert!((r1610.ui_h - 1440.0).abs() < 0.5);
        assert!((r1610.ui_y - 80.0).abs() < 0.5);
        assert!((r1610.top_norm_to_img_f32(0.784, 0.3182).1 - 458.2).abs() < 1.0);
        assert!((r1610.norm_to_img_f32(0.6655, 0.5).1 - 800.0).abs() < 1.0);
        assert!((r1610.bottom_norm_to_img_f32(0.859, 0.890).1 - 1441.6).abs() < 1.0);
    }

    #[test]
    fn queued_or_repeated_frames_never_advance_and_a_stuck_capture_times_out() {
        let now = Instant::now();
        let mut frames = Frames { seq: 0, last_good: now - Duration::from_millis(200), use_gdi: false, last_was_gdi: false };
        assert_eq!(frames.accept(Some(now - Duration::from_millis(130)), true), Ok(None));
        assert_eq!(frames.accept(Some(now), true), Ok(Some(now)));
        assert_eq!(frames.accept(Some(now), false), Ok(None));
        assert_eq!(frames.accept(Some(now - Duration::from_millis(50)), false), Ok(None));
        frames.last_good = now - Duration::from_secs(4);
        assert_eq!(frames.accept(None, false), Err(StopReason::CaptureStalled));
    }

    #[test]
    fn start_refuses_an_unavailable_stop_key_or_a_concurrent_emergency_stop() {
        let manager = MinigameManager::new();
        assert!(manager.arm(MinigameRunMode::AutoExecute, || false).is_err());
        assert!(!manager.is_active());
        assert!(manager.arm(MinigameRunMode::AutoExecute, || {
            manager.request_stop(true);
            true
        }).is_err());
        assert!(!manager.is_active());
        assert!(manager.arm(MinigameRunMode::VisualHint, || false).is_ok());
    }

    #[test]
    fn shutdown_waits_for_the_worker_to_release_control() {
        let manager = MinigameManager::new();
        let stop = manager.stop_flag.clone();
        let released = Arc::new(AtomicBool::new(false));
        let signal = released.clone();
        *manager.worker.lock().unwrap() = Some(std::thread::spawn(move || {
            while !stop.load(Ordering::SeqCst) {
                std::thread::yield_now();
            }
            signal.store(true, Ordering::SeqCst);
        }));
        manager.shutdown();
        assert!(released.load(Ordering::SeqCst));
    }

    #[test]
    fn run_mode_forces_visual_hint_until_risk_accepted() {
        assert_eq!(
            MinigameRunMode::parse("autoExecute", false),
            MinigameRunMode::VisualHint
        );
        assert_eq!(
            MinigameRunMode::parse("autoExecute", true),
            MinigameRunMode::AutoExecute
        );
    }
}
