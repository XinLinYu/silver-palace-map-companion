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
    capture_game_rect_rgba_unified_opts, capture_rect_rgba_reuse_persistent, find_game_window_hwnd,
    inspect_game_window, is_abnormal_flat_rgba, query_game_client_rect,
    release_thread_gdi_surface, resolve_capture_decision, EffectiveCaptureBackend, ScreenRect,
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
    #[serde(rename = "redvine", alias = "redVine")]
    RedVine,
}

impl MinigameKind {
    pub fn stop_message(self, reason: &StopReason) -> &'static str {
        match (self, reason) {
            (Self::RedVine, StopReason::SelectionUnconfirmed) =>
                "红藤秘弈未确认操作结果，已暂停。请检查当前牌面后重新开始辅助",
            (Self::RedVine, StopReason::OrderUnclear) =>
                "红藤秘弈未能识别牌面或弹窗，已暂停。请检查游戏画面后重新开始辅助",
            _ => reason.as_message(),
        }
    }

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

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CoffeeSessionStats {
    pub orders_completed: u32,
    pub retries: u32,
    pub heats_done: u32,
    pub froth_taps: u32,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coffee_stats: Option<CoffeeSessionStats>,
    #[serde(skip_deserializing, skip_serializing_if = "Option::is_none")]
    pub redvine: Option<redvine::Advice>,
    /// True only when desktop GDI BitBlt is capturing frames and overlays must be excluded via
    /// `WDA_EXCLUDEFROMCAPTURE`. False under WGC (`CreateForWindow`), keeping HUDs visible to
    /// remote-desktop viewers (e.g. GameViewer/Parsec) and screen recorders.
    #[serde(skip)]
    pub exclude_overlays_from_capture: bool,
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
            coffee_stats: None,
            redvine: None,
            exclude_overlays_from_capture: true,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coffee_stats: Option<CoffeeSessionStats>,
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
            coffee_stats: None,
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

/// Horizontal layout mode on ultrawide screens (21:9, 32:9).
/// On 16:9, 16:10, 4:3, and 3:2 displays both variants are mathematically identical.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum HorizontalAnchor {
    /// Centered 16:9 UI safe-zone pillarbox.
    #[default]
    Pillarbox,
    /// Left HUD pinned to screen left edge (`nx < 0.35`), right HUD pinned to screen right edge (`nx > 0.70`).
    EdgePinned,
}

/// Resolution-adaptive 16:9 UI canvas inside any game client rectangle (16:9, 16:10, 21:9, 32:9, 4:3, 3:2).
#[derive(Debug, Clone, Copy)]
pub struct UiCanvasRect {
    pub client: ScreenRect,
    /// Offset of the 16:9 UI safe-zone origin inside the client image (pixels).
    pub ui_x: f32,
    pub ui_y: f32,
    pub ui_w: f32,
    pub ui_h: f32,
    /// Active rendered content bounds inside `client` (equals full client unless symmetric black bars exist).
    pub content_x: f32,
    pub content_y: f32,
    pub content_w: f32,
    pub content_h: f32,
    pub horiz_anchor: HorizontalAnchor,
}

/// Detects symmetric pure-black letterbox or pillarbox bars inside a captured client frame
/// (e.g. non-native fullscreen resolution padded with driver/engine black bars).
pub(crate) fn detect_inner_content_bounds(img: &RgbaImage) -> (u32, u32, u32, u32) {
    let w = img.width();
    let h = img.height();
    if w < 320 || h < 180 {
        return (0, 0, w, h);
    }
    let row_is_black = |y: u32| -> bool {
        let step = (w / 24).max(1);
        (0..w).step_by(step as usize).all(|x| {
            let p = img.get_pixel(x, y).0;
            p[0] <= 4 && p[1] <= 4 && p[2] <= 4
        })
    };
    let col_is_black = |x: u32| -> bool {
        let step = (h / 24).max(1);
        (0..h).step_by(step as usize).all(|y| {
            let p = img.get_pixel(x, y).0;
            p[0] <= 4 && p[1] <= 4 && p[2] <= 4
        })
    };

    let max_bar_y = h / 4;
    let mut top = 0u32;
    while top < max_bar_y && row_is_black(top) {
        top += 1;
    }
    let mut bot = 0u32;
    while bot < max_bar_y && row_is_black(h - 1 - bot) {
        bot += 1;
    }
    let min_bar_y = (h / 32).max(12);
    let (cy, ch) = if top >= min_bar_y && bot >= min_bar_y && top.abs_diff(bot) <= (h / 40).max(8)
    {
        let trim = top.min(bot);
        (trim, h.saturating_sub(trim * 2))
    } else {
        (0, h)
    };

    let max_bar_x = w / 4;
    let mut left = 0u32;
    while left < max_bar_x && col_is_black(left) {
        left += 1;
    }
    let mut right = 0u32;
    while right < max_bar_x && col_is_black(w - 1 - right) {
        right += 1;
    }
    let min_bar_x = (w / 32).max(12);
    let (cx, cw) =
        if left >= min_bar_x && right >= min_bar_x && left.abs_diff(right) <= (w / 40).max(8) {
            let trim = left.min(right);
            (trim, w.saturating_sub(trim * 2))
        } else {
            (0, w)
        };

    if cw < 320 || ch < 180 {
        (0, 0, w, h)
    } else {
        (cx, cy, cw, ch)
    }
}

impl UiCanvasRect {
    pub fn from_client_rect(client: ScreenRect) -> Self {
        Self::from_content_bounds(client, 0.0, 0.0, client.w.max(1) as f32, client.h.max(1) as f32)
    }

    pub fn from_content_bounds(
        client: ScreenRect,
        content_x: f32,
        content_y: f32,
        content_w: f32,
        content_h: f32,
    ) -> Self {
        let cw = content_w.max(1.0);
        let ch = content_h.max(1.0);
        let ui_h = ch.min(cw * (9.0 / 16.0)).max(180.0);
        let ui_w = ui_h * (16.0 / 9.0);
        let ui_x = content_x + ((cw - ui_w) * 0.5).max(0.0);
        let ui_y = content_y + ((ch - ui_h) * 0.5).max(0.0);
        Self {
            client,
            ui_x,
            ui_y,
            ui_w,
            ui_h,
            content_x,
            content_y,
            content_w: cw,
            content_h: ch,
            horiz_anchor: HorizontalAnchor::Pillarbox,
        }
    }

    pub fn from_frame(img: &RgbaImage, client: ScreenRect, anchor: HorizontalAnchor) -> Self {
        let (cx, cy, cw, ch) = detect_inner_content_bounds(img);
        let mut canvas =
            Self::from_content_bounds(client, cx as f32, cy as f32, cw as f32, ch as f32);
        canvas.horiz_anchor = anchor;
        canvas
    }

    #[inline]
    pub fn is_ultrawide(&self) -> bool {
        self.content_w > self.ui_w + 16.0
    }

    #[inline]
    pub fn with_horizontal_anchor(mut self, anchor: HorizontalAnchor) -> Self {
        self.horiz_anchor = anchor;
        self
    }

    #[inline]
    fn resolve_edge_x(&self, nx: f32) -> f32 {
        match self.horiz_anchor {
            HorizontalAnchor::Pillarbox => self.ui_x + nx * self.ui_w,
            HorizontalAnchor::EdgePinned => {
                if nx < 0.35 {
                    self.content_x + nx * self.ui_w
                } else if nx > 0.70 {
                    self.content_x + self.content_w - (1.0 - nx) * self.ui_w
                } else {
                    self.ui_x + nx * self.ui_w
                }
            }
        }
    }

    #[inline]
    pub fn norm_to_img_f32(&self, nx: f32, ny: f32) -> (f32, f32) {
        (self.ui_x + nx * self.ui_w, self.ui_y + ny * self.ui_h)
    }

    /// Top-anchored UI coordinates (customer queue, timer bar, right selection grid).
    /// Identical to `norm_to_img_f32` on 16:9 and pillarboxed ultrawide, and adapts to
    /// top-pinned 16:10 and edge-pinned ultrawide HUDs.
    #[inline]
    pub fn top_norm_to_img_f32(&self, nx: f32, ny: f32) -> (f32, f32) {
        (self.resolve_edge_x(nx), self.content_y + ny * self.ui_h)
    }

    /// Bottom-anchored UI coordinates (right-panel Next button).
    /// Identical to `norm_to_img_f32` on 16:9 and pillarboxed ultrawide, and adapts to
    /// bottom-pinned 16:10 and edge-pinned ultrawide HUDs.
    #[inline]
    pub fn bottom_norm_to_img_f32(&self, nx: f32, ny: f32) -> (f32, f32) {
        (
            self.resolve_edge_x(nx),
            self.content_y + self.content_h - (1.0 - ny) * self.ui_h,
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
            self.resolve_edge_x(nr[0]) / cwf,
            (self.content_y + nr[1] * self.ui_h) / chf,
            (nr[2] * self.ui_w) / cwf,
            (nr[3] * self.ui_h) / chf,
        ]
    }

    pub fn bottom_ui_norm_rect_to_client_norm(&self, nr: [f32; 4], cw: u32, ch: u32) -> [f32; 4] {
        let cwf = cw.max(1) as f32;
        let chf = ch.max(1) as f32;
        let y0 = self.content_y + self.content_h - (1.0 - nr[1]) * self.ui_h;
        [
            self.resolve_edge_x(nr[0]) / cwf,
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
    pub coffee_action_key: String,
    pub coffee_auto_select: bool,
    pub coffee_auto_heat: bool,
    pub coffee_auto_froth: bool,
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
    redvine_state: Arc<Mutex<Option<redvine::RedvineStateSnapshot>>>,
    redvine_level_override: Arc<Mutex<Option<(usize, u32)>>>,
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
            redvine_state: Arc::new(Mutex::new(None)),
            redvine_level_override: Arc::new(Mutex::new(None)),
            worker: Mutex::new(None),
        }
    }

    pub fn is_active(&self) -> bool {
        self.active.load(Ordering::SeqCst)
    }

    pub fn redvine_active(&self) -> bool {
        self.is_active() && self.last_status.lock().is_ok_and(|s| s.active && s.game == MinigameKind::RedVine)
    }

    pub fn redvine_state_snapshot(&self) -> Option<redvine::RedvineStateSnapshot> {
        if !self.redvine_active() {
            return None;
        }
        self.redvine_state.lock().ok().and_then(|g| g.clone())
    }

    pub fn queue_redvine_level_override(&self, kind: usize, level: u32) -> Result<(), String> {
        if !self.redvine_active() {
            return Err("红藤秘弈辅助未在运行".into());
        }
        if kind >= 9 || !(1..=99).contains(&level) {
            return Err("牌型或等级超出范围".into());
        }
        if let Ok(mut g) = self.redvine_level_override.lock() {
            *g = Some((kind, level));
        }
        Ok(())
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
            st.mode = default_mode;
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
        cfg: MinigameSessionConfig,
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
            if !redvine::ocr::ready(&cfg.redvine_dir) {
                return Err("请在小游戏面板安装红藤离线识别组件".into());
            }
        } else if cfg.mode == MinigameRunMode::AutoExecute
            && !cfg.coffee_auto_select
            && !cfg.coffee_auto_heat
            && !cfg.coffee_auto_froth
        {
            return Err("自动执行模式下请至少开启选料、控火或打发中的一项，或切换为纯视觉提示".into());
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
            coffee_stats: (cfg.game == MinigameKind::Coffee).then(CoffeeSessionStats::default),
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
        let redvine_state = self.redvine_state.clone();
        let redvine_level_override = self.redvine_level_override.clone();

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
                    redvine_state.clone(),
                    redvine_level_override.clone(),
                    &on_overlay,
                    &on_status,
                );

                if let Ok(mut st) = redvine_state.lock() {
                    *st = None;
                }
                if let Ok(mut ov) = redvine_level_override.lock() {
                    *ov = None;
                }

                // Live tracking is suspended until this flag clears. Shut down
                // this capture stream and persistent GDI surface before resuming.
                wgc_capture::release_wgc_session();
                release_thread_gdi_surface();
                active_flag.store(false, Ordering::SeqCst);
                let last_stats = last_status
                    .lock()
                    .ok()
                    .and_then(|s| s.coffee_stats);
                let reason_text = if cfg.game == MinigameKind::Coffee
                    && stop_reason == StopReason::SceneExited
                    && last_stats.is_some_and(|st| st.orders_completed > 0)
                {
                    let st = last_stats.unwrap();
                    format!(
                        "{}（本次完成 {} 杯）",
                        stop_reason.as_message(),
                        st.orders_completed
                    )
                } else {
                    cfg.game.stop_message(&stop_reason).to_string()
                };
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
                    coffee_stats: last_stats,
                    redvine: None,
                    exclude_overlays_from_capture: false,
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
                    coffee_stats: last_stats,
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

/// Captures a single diagnostic frame of the game client while automatically bypassing
/// self-occlusion from our own main window via WGC (and auto-retrying WGC if GDI yields a flat frame).
pub(super) fn capture_minigame_diagnostic_frame(
    capture_backend: &str,
    own_main_rect: Option<ScreenRect>,
) -> Result<(ScreenRect, RgbaImage, EffectiveCaptureBackend), String> {
    let Some(info) = inspect_game_window(own_main_rect, |_, _| None).filter(|w| !w.is_fallback_fg)
    else {
        return Err("未检测到运行中的《白银之城》游戏窗口".to_string());
    };
    if info.is_iconic {
        return Err("游戏窗口已最小化".to_string());
    }
    let rect = info.client_rect;
    let self_occluded = own_main_rect.is_some_and(|m| m.intersects(&rect));
    let wgc_ok = wgc_capture::query_wgc_capabilities().supported;
    let user_forced_gdi = capture_backend.trim().eq_ignore_ascii_case("gdi");

    if self_occluded && (user_forced_gdi || !wgc_ok) {
        return Err(
            "主窗口遮挡了游戏画面（当前为 GDI 抓帧），请先移开/收起主窗口，或在设置中切为 WGC 后重试"
                .to_string(),
        );
    }

    let prefer_wgc = self_occluded && !user_forced_gdi && wgc_ok;
    let decision = resolve_capture_decision(capture_backend, rect, prefer_wgc);
    let mut reuse: Option<RgbaImage> = None;
    let (mut eff_backend, _) = capture_game_rect_rgba_unified_opts(
        Some(info.hwnd),
        rect,
        &decision,
        &mut reuse,
        !self_occluded,
    )?;
    if eff_backend == EffectiveCaptureBackend::Gdi
        && !user_forced_gdi
        && wgc_ok
        && reuse.as_ref().is_some_and(is_abnormal_flat_rgba)
    {
        let fallback_dec = resolve_capture_decision(capture_backend, rect, true);
        if let Ok((wgc_eff, _)) = capture_game_rect_rgba_unified_opts(
            Some(info.hwnd),
            rect,
            &fallback_dec,
            &mut reuse,
            false,
        ) {
            eff_backend = wgc_eff;
        }
    }
    let img = reuse.ok_or_else(|| "抓帧缓冲区为空".to_string())?;
    Ok((rect, img, eff_backend))
}

/// Runs one single-frame Coffee Workshop recognition snapshot for diagnostics & calibration tests.
pub fn diagnose_coffee_snapshot(
    capture_backend: &str,
    own_main_rect: Option<ScreenRect>,
) -> Result<MinigameDiagnosticResult, String> {
    let t0 = Instant::now();
    let (rect, img, eff_backend) =
        capture_minigame_diagnostic_frame(capture_backend, own_main_rect)?;
    let mut canvas = UiCanvasRect::from_frame(&img, rect, HorizontalAnchor::Pillarbox);
    let mut matcher = CoffeeMatcher::new();
    let mut analysis = matcher.analyze_full_frame(&img, &canvas);
    if analysis.page == CoffeePage::Unknown && canvas.is_ultrawide() {
        let edge_canvas = canvas.with_horizontal_anchor(HorizontalAnchor::EdgePinned);
        let edge_analysis = matcher.analyze_full_frame(&img, &edge_canvas);
        if edge_analysis.page != CoffeePage::Unknown {
            canvas = edge_canvas;
            analysis = edge_analysis;
        }
    }
    let _ = canvas;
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
    redvine_state: Arc<Mutex<Option<redvine::RedvineStateSnapshot>>>,
    redvine_level_override: Arc<Mutex<Option<(usize, u32)>>>,
    on_overlay: &FOverlay,
    on_status: &FStatus,
) -> StopReason
where
    FOverlay: Fn(MinigameOverlayPayload),
    FStatus: Fn(MinigameStatusPayload),
{
    let mut last_status_summary = String::new();
    let mut last_phase = String::new();
    let mut last_stats: Option<CoffeeSessionStats> = None;
    let mut last_emitted_overlay: Option<MinigameOverlayPayload> = None;
    let privilege = check_input_privilege_compat(game_hwnd);
    let mut emit = |payload: MinigameOverlayPayload| {
        if !payload.active || last_emitted_overlay.as_ref() != Some(&payload) {
            last_emitted_overlay = Some(payload.clone());
            if let Ok(mut g) = last_overlay.lock() {
                *g = payload.clone();
            }
            on_overlay(payload.clone());
        }
        if last_status_summary != payload.summary
            || last_phase != payload.phase_label
            || last_stats != payload.coffee_stats
        {
            last_status_summary = payload.summary.clone();
            last_phase = payload.phase_label.clone();
            last_stats = payload.coffee_stats;
            let status = MinigameStatusPayload {
                active: true,
                game: cfg.game,
                mode: cfg.mode,
                phase_label: payload.phase_label,
                summary: payload.summary,
                last_stop_reason: None,
                privilege: privilege.clone(),
                coffee_stats: payload.coffee_stats,
            };
            if let Ok(mut g) = last_status.lock() {
                *g = status.clone();
            }
            on_status(status);
        }
    };
    let mut guard = SafetyGuard::new(stop_flag, emergency_flag, game_hwnd, false)
        .with_client_width(initial_rect.w);
    let mut exec = InputExecutor::new().with_action_key(&cfg.coffee_action_key);
    let result = if cfg.game == MinigameKind::RedVine {
        redvine::drive(
            &cfg,
            &mut guard,
            &mut exec,
            &redvine_state,
            &redvine_level_override,
            &mut emit,
        )
    } else {
        drive_coffee(&cfg, initial_rect, &mut guard, &mut exec, &mut emit)
    };
    if let Err(reason) = exec.release() {
        return reason;
    }
    if cfg.game == MinigameKind::RedVine && result == Err(StopReason::ModifierHeld) {
        // Alt can arrive just before the toggle/stop event. Never resend the interrupted input.
        if let Err(reason) = guard.interruptible_sleep(Duration::from_millis(180)) {
            return reason;
        }
    }
    result.err().unwrap_or(StopReason::SceneExited)
}

fn overlay(
    cfg: &MinigameSessionConfig,
    rect: ScreenRect,
    phase: &str,
    summary: String,
) -> MinigameOverlayPayload {
    let uses_gdi = !resolve_capture_decision(&cfg.capture_backend, rect, false)
        .backend
        .is_wgc();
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
        coffee_stats: None,
        redvine: None,
        exclude_overlays_from_capture: uses_gdi,
    }
}

// Share one sequence across full and cropped reads. A timeout never reuses an old buffer.
struct Frames {
    seq: u64,
    last_good: Instant,
    use_gdi: bool,
    last_was_gdi: bool,
    gdi_anomaly_fallback: bool,
    gdi_bad_streak: u8,
}

impl Frames {
    fn new(now: Instant) -> Self {
        Self {
            seq: 0,
            last_good: now,
            use_gdi: false,
            last_was_gdi: false,
            gdi_anomaly_fallback: false,
            gdi_bad_streak: 0,
        }
    }

    // A fresh sequence number is insufficient if the frame was already queued
    // before the last click. Discard it rather than evaluating stale feedback.
    fn accept(&mut self, timestamp: Option<Instant>, fast: bool) -> Result<Option<Instant>, StopReason> {
        let max_age = Duration::from_millis(if fast { 110 } else { 250 });
        if let Some(stamp) = timestamp.filter(|t| *t > self.last_good && t.elapsed() < max_age) {
            self.last_good = stamp;
            return Ok(Some(stamp));
        }
        if self.last_good.elapsed() >= Duration::from_secs(3) {
            return Err(StopReason::CaptureStalled);
        }
        Ok(None)
    }

    fn record_gdi_frame(
        &mut self,
        img: &RgbaImage,
        capture_backend: &str,
        wgc_supported: bool,
    ) -> bool {
        if !self.use_gdi
            && !capture_backend.trim().eq_ignore_ascii_case("gdi")
            && is_abnormal_flat_rgba(img)
        {
            self.gdi_bad_streak = self.gdi_bad_streak.saturating_add(1);
            if self.gdi_bad_streak >= 2 && wgc_supported {
                eprintln!("[minigame] GDI flat/black frame anomaly; switching to WGC");
                self.gdi_anomaly_fallback = true;
                self.gdi_bad_streak = 0;
                return true;
            }
        } else {
            self.gdi_bad_streak = 0;
        }
        false
    }

    fn read(
        &mut self,
        cfg: &MinigameSessionConfig,
        hwnd: isize,
        rect: ScreenRect,
        fast: bool,
        buf: &mut Option<RgbaImage>,
    ) -> Result<Option<Instant>, StopReason> {
        let decision = resolve_capture_decision(&cfg.capture_backend, rect, self.gdi_anomaly_fallback);
        let mut timestamp = None;
        if !self.use_gdi && decision.backend.is_wgc() {
            match wgc_capture::wait_next_wgc_crop_rgba(
                hwnd, rect, decision.hdr_info, self.seq, Duration::from_millis(20), buf,
            ) {
                Ok(Some(meta)) => {
                    self.seq = meta.seq;
                    self.gdi_bad_streak = 0;
                    timestamp = Some(meta.captured_at);
                }
                Ok(None) => {}
                Err(err) => {
                    eprintln!("[minigame] WGC capture failed; switching to GDI: {err}");
                    self.use_gdi = true;
                    self.gdi_anomaly_fallback = false;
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
                if let Some(img) = buf.as_ref() {
                    if self.record_gdi_frame(
                        img,
                        &cfg.capture_backend,
                        wgc_capture::query_wgc_capabilities().supported,
                    ) {
                        return self.accept(None, fast);
                    }
                }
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
    let auto_select = auto && cfg.coffee_auto_select;
    let auto_heat = auto && cfg.coffee_auto_heat;
    let auto_froth = auto && cfg.coffee_auto_froth;
    let any_auto = auto_select || auto_heat || auto_froth;
    let hwnd = guard.game_hwnd;
    let start = Instant::now();
    // The sidebar returns focus asynchronously. Do not draw over or capture another app.
    while !is_window_foreground(hwnd) {
        if start.elapsed() >= Duration::from_secs(6) {
            return Err(StopReason::FocusLost);
        }
        guard.interruptible_sleep(Duration::from_millis(50))?;
    }
    // Always enforce foreground focus when any stage sends input; only enforce mouse-takeover
    // abort while auto-select owns the cursor so manual-select + auto-QTE stays uninterrupted.
    guard.enforce_foreground = any_auto;
    guard.enforce_mouse = auto_select;
    if any_auto && any_modifier_key_down() {
        emit(overlay(cfg, rect, "等待松开快捷键", format!("松开 {} 后开始自动执行", cfg.hotkey_toggle)));
        while any_modifier_key_down() {
            guard.interruptible_sleep(Duration::from_millis(16))?;
        }
    }

    let origin = Instant::now();
    let mut frames = Frames::new(origin);
    let mut flow = CoffeeFlow::default();
    let mut matcher = CoffeeMatcher::new();
    let mut buf = None;
    let mut unknown_since = None;
    let mut outside_since = None;
    let mut seen = false;
    let mut last_scene_sig: Option<[u8; 96]> = None;
    let mut detected_anchor: Option<HorizontalAnchor> = None;
    let mut stats = CoffeeSessionStats::default();
    loop {
        let iter_start = Instant::now();
        guard.check()?;
        if !is_window_foreground(hwnd) { return Err(StopReason::FocusLost); }
        let cur_rect = query_game_client_rect(hwnd).ok_or(StopReason::GameClosed)?;
        if rect != cur_rect {
            rect = cur_rect;
            *guard = guard.clone().with_client_width(rect.w);
            flow.break_streak();
            detected_anchor = None;
        }
        let Some(captured) = frames.read(cfg, hwnd, rect, false, &mut buf)? else {
            if frames.last_good.elapsed() > Duration::from_millis(250) {
                flow.break_streak();
            }
            guard.interruptible_sleep(Duration::from_millis(12))?;
            continue;
        };
        let img = buf.as_ref().ok_or(StopReason::CaptureStalled)?;
        let mut canvas = UiCanvasRect::from_frame(
            img,
            rect,
            detected_anchor.unwrap_or(HorizontalAnchor::Pillarbox),
        );
        let mut a = matcher.analyze_full_frame(img, &canvas);
        if a.page == CoffeePage::Unknown && detected_anchor.is_none() && canvas.is_ultrawide() {
            let edge_canvas = canvas.with_horizontal_anchor(HorizontalAnchor::EdgePinned);
            let edge_a = matcher.analyze_full_frame(img, &edge_canvas);
            if edge_a.page != CoffeePage::Unknown {
                canvas = edge_canvas;
                a = edge_a;
                detected_anchor = Some(HorizontalAnchor::EdgePinned);
            }
        } else if a.page != CoffeePage::Unknown && detected_anchor.is_none() && canvas.is_ultrawide() {
            detected_anchor = Some(HorizontalAnchor::Pillarbox);
        }
        let now = origin.elapsed().as_millis() as u64;
        if a.page == CoffeePage::Unknown {
            let start = *unknown_since.get_or_insert_with(Instant::now);
            if seen && !coffee::timer_visible(img, &canvas) {
                let outside = outside_since.get_or_insert_with(Instant::now);
                if outside.elapsed() >= Duration::from_millis(1800) {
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
        let action = if auto_select {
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
            // In VisualHint (or manual-select + auto-QTE) mode, preview the upcoming Row 2..4
            // customer card whenever Row 1 is mid-completion so visual cues stay gap-free.
            if matches!(a.page, CoffeePage::Step1 | CoffeePage::Step2) && !a.order.complete {
                let q = Queue::read(img, &canvas, &matcher, &a, true);
                let upcoming = q
                    .second
                    .as_ref()
                    .map(|t| (t, q.second_row_cy))
                    .or_else(|| q.third.as_ref().map(|t| (t, q.third_row_cy)))
                    .or_else(|| q.fourth.as_ref().map(|t| (t, q.fourth_row_cy)));
                if let Some((next_ticket, Some(row_cy))) = upcoming {
                    a.order = coffee::CustomerOrder {
                        slots: next_ticket
                            .items
                            .iter()
                            .enumerate()
                            .map(|(slot_index, &item)| coffee::RecognizedSlot {
                                slot_index,
                                item,
                                score: 1.0,
                                margin: 1.0,
                            })
                            .collect(),
                        complete: true,
                        visible_slots: next_ticket.items.len(),
                        row_cy,
                    };
                    a.page_targets = next_ticket.items_for_page(a.page);
                    a.summary = if a.page_targets.is_empty() {
                        format!("本页无需添加（{}），可以直接下一步", a.order.summary_text())
                    } else {
                        let cur: Vec<&str> =
                            a.page_targets.iter().map(|i| i.label_zh()).collect();
                        format!("本页应选：{} → 按空格下一步", cur.join(" + "))
                    };
                }
            }
            match a.page {
                CoffeePage::Step3Heat => Action::Heat,
                CoffeePage::Step4Qte => Action::Froth,
                _ => Action::Wait,
            }
        };
        stats.orders_completed = flow.orders_completed();
        stats.retries = flow.retries_total();
        guard.check()?;
        if matches!(action, Action::Heat | Action::Froth) {
            let meter_auto = if action == Action::Heat { auto_heat } else { auto_froth };
            let prev_mouse_guard = guard.enforce_mouse;
            if !meter_auto && prev_mouse_guard {
                guard.enforce_mouse = false;
                guard.expected_cursor = None;
            }
            let meter_res = run_meter(cfg, meter_auto, &canvas, &mut a, &mut frames, &mut stats, guard, exec, emit);
            if !meter_auto && prev_mouse_guard {
                guard.enforce_mouse = true;
                guard.expected_cursor = None;
            }
            meter_res?;
            frames.last_good = Instant::now();
            last_scene_sig = None;
            flow.meter_finished(origin.elapsed().as_millis() as u64);
            guard.interruptible_sleep(Duration::from_millis(20))?;
            continue;
        }
        let waiting = auto_select && action == Action::Wait;
        let show_active = !waiting || (auto_select && flow.is_choosing(a.page));
        let summary = match action {
            Action::Select(item) => format!("正在选择：{}", item.label_zh()),
            Action::Deselect(item) => format!("正在取消多余配料：{}", item.label_zh()),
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
        notice.exclude_overlays_from_capture = frames.last_was_gdi;
        notice.coffee_stats = Some(stats);
        if show_active {
            if auto_select {
                flow.apply_active_overlay(&mut a);
            }
            notice.annotations = build_coffee_annotations(&a, &canvas, rect.w, rect.h);
        }
        emit(notice);
        let acted = match action {
            Action::Select(item) | Action::Deselect(item) => {
                let (x, y) = item.tile_icon_center();
                let (sx, sy) = canvas.top_norm_to_screen_px(x, y);
                exec.move_and_click(sx, sy, None, Duration::ZERO, guard)?;
                frames.last_good = Instant::now();
                true
            }
            Action::Next => {
                let [x, y, w, h] = NEXT_BTN_NORM_RECT;
                let (sx, sy) = canvas.bottom_norm_to_screen_px(x + w * 0.5, y + h * 0.5);
                exec.move_and_click(sx, sy, Some(canvas.norm_to_screen_px(0.5, 0.5)), Duration::ZERO, guard)?;
                frames.last_good = Instant::now();
                true
            }
            _ => false,
        };
        let sleep_dur = if !auto_select {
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
    auto: bool,
    canvas: &UiCanvasRect,
    a: &mut CoffeeFrameAnalysis,
    frames: &mut Frames,
    stats: &mut CoffeeSessionStats,
    guard: &mut SafetyGuard,
    exec: &mut InputExecutor,
    emit: &mut impl FnMut(MinigameOverlayPayload),
) -> Result<(), StopReason> {
    let mut rect = canvas.client;
    let mut active_canvas = *canvas;
    let mut crop = active_canvas.ui_norm_rect_to_screen_rect(QTE_CROP_NORM);
    let mut local = UiCanvasRect {
        ui_x: active_canvas.ui_x - (crop.x - rect.x) as f32,
        ui_y: active_canvas.ui_y - (crop.y - rect.y) as f32,
        ..active_canvas
    };
    let heat = a.page == CoffeePage::Step3Heat;
    let mut heating = Heating::default();
    let visual_lead_ms = (cfg.coffee_qte_lead_ms + 90).min(180);
    let mut predictor = if auto {
        QtePredictor::new(cfg.coffee_qte_lead_ms)
    } else {
        QtePredictor::new_with_cap(visual_lead_ms, 220)
    };
    let mut buf = None;
    let mut prev = None;
    let started = Instant::now();
    let mut last_seen = started;
    let mut last_emit = None;
    let mut heat_miss_frames: u8 = 0;
    let mut heat_miss_since: Option<Instant> = None;
    loop {
        guard.check()?;
        if !is_window_foreground(guard.game_hwnd) { return Err(StopReason::FocusLost); }
        let cur_rect = query_game_client_rect(guard.game_hwnd).ok_or(StopReason::GameClosed)?;
        if cur_rect != rect {
            if auto && heating.target.is_some() {
                exec.release()?;
                return Err(StopReason::MeterStalled);
            }
            rect = cur_rect;
            active_canvas = UiCanvasRect::from_client_rect(rect)
                .with_horizontal_anchor(active_canvas.horiz_anchor);
            crop = active_canvas.ui_norm_rect_to_screen_rect(QTE_CROP_NORM);
            local = UiCanvasRect {
                ui_x: active_canvas.ui_x - (crop.x - rect.x) as f32,
                ui_y: active_canvas.ui_y - (crop.y - rect.y) as f32,
                ..active_canvas
            };
            prev = None;
        }
        if auto && started.elapsed() > Duration::from_secs(20) {
            return Err(StopReason::MeterStalled);
        }
        let Some(stamp) = frames.read(cfg, guard.game_hwnd, crop, true, &mut buf)? else {
            if heat && auto && heating.target.is_some() && last_seen.elapsed() > Duration::from_millis(180) {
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
                heat_miss_frames = heat_miss_frames.saturating_add(1);
                let miss_start = *heat_miss_since.get_or_insert_with(Instant::now);
                if auto {
                    if heating.target.is_none() && last_seen.elapsed() < Duration::from_millis(120) {
                        guard.interruptible_sleep(Duration::from_millis(8))?;
                        continue;
                    }
                    if heating.target.is_some()
                        && heat_miss_frames < 2
                        && miss_start.elapsed() < Duration::from_millis(35)
                    {
                        guard.interruptible_sleep(Duration::from_millis(8))?;
                        continue;
                    }
                    exec.release()?;
                    return Err(StopReason::MeterStalled);
                }
                if miss_start.elapsed() < Duration::from_millis(180) {
                    guard.interruptible_sleep(Duration::from_millis(10))?;
                    continue;
                }
                return Ok(());
            };
            heat_miss_frames = 0;
            heat_miss_since = None;
            let mut release_cue = false;
            if auto {
                if heating.target.is_none() && any_modifier_key_down() {
                    guard.interruptible_sleep(Duration::from_millis(8))?;
                    continue;
                }
                match heating.update(t, gauge, cfg.coffee_qte_lead_ms)? {
                    HeatAction::Hold => {
                        exec.hold_space(guard)?;
                        frames.last_good = Instant::now();
                    }
                    HeatAction::Release => {
                        exec.release()?;
                        stats.heats_done = stats.heats_done.saturating_add(1);
                        guard.allow_page_recenter(active_canvas.norm_to_screen_px(0.5, 0.5));
                        return Ok(());
                    }
                    HeatAction::Wait => {}
                }
                summary = "正在控火，接近目标刻线时松开空格".to_string();
            } else {
                release_cue = heating.update_visual(t, gauge, visual_lead_ms);
                summary = if release_cue {
                    "松开空格！".to_string()
                } else {
                    "按住空格升温，接近目标刻线时松开".to_string()
                };
            }
            annotations.push(OverlayAnnotation {
                id: "heat-target".to_string(),
                norm_rect: active_canvas.ui_norm_rect_to_client_norm(
                    [0.653, gauge.target - 0.008, 0.025, 0.016], rect.w, rect.h),
                kind: "qte_zone".to_string(),
                badge: if release_cue { "松开空格！".to_string() } else { "目标火候".to_string() },
                tone: if release_cue { "success".to_string() } else { "warn".to_string() },
                detail: None,
            });
            if !auto && gauge.level < 0.715 {
                annotations.push(OverlayAnnotation {
                    id: "heat-level".to_string(),
                    norm_rect: active_canvas.ui_norm_rect_to_client_norm(
                        [0.648, (gauge.level - 0.006).max(0.24), 0.036, 0.012],
                        rect.w,
                        rect.h,
                    ),
                    kind: "qte_pointer".to_string(),
                    badge: String::new(),
                    tone: if release_cue { "success".to_string() } else { "primary".to_string() },
                    detail: None,
                });
            }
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
                stats.froth_taps = stats.froth_taps.saturating_add(1);
                frames.last_good = Instant::now();
                sent = true;
            }
            a.qte_telemetry = Some(telemetry);
            annotations = build_coffee_annotations(a, &active_canvas, rect.w, rect.h);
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
            payload.exclude_overlays_from_capture = frames.last_was_gdi;
            payload.annotations = annotations;
            payload.qte_telemetry = a.qte_telemetry.clone();
            payload.coffee_stats = Some(*stats);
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
        let mut frames = Frames::new(now - Duration::from_millis(200));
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
    fn start_session_rejects_auto_execute_with_all_coffee_stages_disabled() {
        let manager = MinigameManager::new();
        let cfg = MinigameSessionConfig {
            game: MinigameKind::Coffee,
            mode: MinigameRunMode::AutoExecute,
            capture_backend: "auto".into(),
            coffee_qte_lead_ms: 28,
            coffee_action_key: "Space".into(),
            coffee_auto_select: false,
            coffee_auto_heat: false,
            coffee_auto_froth: false,
            redvine_dir: std::env::temp_dir(),
            redvine_deck: 0,
            hotkey_toggle: "Alt+G".into(),
            hotkey_stop: "Alt+F10".into(),
        };
        let err = manager
            .start_session(cfg, |_| {}, |_| {}, |_, _| {}, || true)
            .unwrap_err();
        assert!(err.contains("至少开启"), "unexpected error: {err}");
        assert!(!manager.is_active());
    }

    #[test]
    fn redvine_pause_matches_overlay_game_and_keeps_coffee_messages_separate() {
        let mut payload = MinigameOverlayPayload::default();
        payload.game = MinigameKind::RedVine;
        payload.phase_label = "已暂停".into();
        for reason in [StopReason::SelectionUnconfirmed, StopReason::OrderUnclear] {
            payload.stop_reason = Some(payload.game.stop_message(&reason).to_string());
            let event = serde_json::to_value(&payload).unwrap();
            assert_eq!(event["game"], "redvine");
            assert_eq!(event["phaseLabel"], "已暂停");
            assert!(event["stopReason"].as_str().unwrap().contains("红藤"));
            assert_eq!(MinigameKind::Coffee.stop_message(&reason), reason.as_message());
        }
        assert_eq!(serde_json::from_str::<MinigameKind>(r#""redVine""#).unwrap(), MinigameKind::RedVine);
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

    #[test]
    fn ultrawide_edge_pinned_and_inner_black_bar_trimming() {
        // 3440x1440 ultrawide with EdgePinned anchors left/right HUD panels to screen edges while keeping center gauges centered.
        let rect = ScreenRect { x: 0, y: 0, w: 3440, h: 1440 };
        let pb = UiCanvasRect::from_client_rect(rect);
        let ep = pb.with_horizontal_anchor(HorizontalAnchor::EdgePinned);
        assert!(pb.is_ultrawide());
        assert!(ep.top_norm_to_img_f32(0.10, 0.25).0 < pb.top_norm_to_img_f32(0.10, 0.25).0 - 400.0);
        assert!(ep.top_norm_to_img_f32(0.85, 0.25).0 > pb.top_norm_to_img_f32(0.85, 0.25).0 + 400.0);
        assert!((ep.norm_to_img_f32(0.50, 0.50).0 - pb.norm_to_img_f32(0.50, 0.50).0).abs() < 0.5);

        // Internal pillarbox black bars (3440x1440 containing centered 2560x1440 scene) are trimmed automatically.
        let mut uw = RgbaImage::from_pixel(3440, 1440, image::Rgba([0, 0, 0, 255]));
        for y in 0..1440 {
            for x in 440..3000 {
                uw.put_pixel(x, y, image::Rgba([90, 95, 110, 255]));
            }
        }
        let (cx, cy, cw, ch) = detect_inner_content_bounds(&uw);
        assert_eq!((cx, cy, cw, ch), (440, 0, 2560, 1440));
        let trimmed = UiCanvasRect::from_frame(&uw, rect, HorizontalAnchor::EdgePinned);
        assert!(!trimmed.is_ultrawide());
        assert!((trimmed.ui_x - 440.0).abs() < 0.5);
    }

    #[test]
    fn frames_gdi_anomaly_switches_to_wgc_after_consecutive_flat_frames() {
        let mut frames = Frames::new(Instant::now());
        assert!(!frames.gdi_anomaly_fallback);
        let black = RgbaImage::from_pixel(320, 180, image::Rgba([0, 0, 0, 255]));
        let normal = RgbaImage::from_fn(320, 180, |x, y| {
            image::Rgba([(x % 255) as u8, (y % 255) as u8, 128, 255])
        });
        assert!(!frames.record_gdi_frame(&black, "auto", true));
        assert!(!frames.gdi_anomaly_fallback);
        // Normal frame resets streak
        assert!(!frames.record_gdi_frame(&normal, "auto", true));
        assert!(!frames.record_gdi_frame(&black, "auto", true));
        // Forced GDI never switches away
        assert!(!frames.record_gdi_frame(&black, "gdi", true));
        assert!(!frames.gdi_anomaly_fallback);
        // Two consecutive flat frames in auto mode flip fallback to WGC
        assert!(!frames.record_gdi_frame(&black, "auto", true));
        assert!(frames.record_gdi_frame(&black, "auto", true));
        assert!(frames.gdi_anomaly_fallback);
    }

    #[test]
    fn multi_resolution_aspect_ratios_stay_in_bounds_and_protect_dark_scenes() {
        let sizes = [
            (640u32, 360u32),
            (800, 600),
            (1280, 720),
            (1366, 768),
            (1600, 900),
            (1920, 1080),
            (1920, 1200),
            (2560, 1080),
            (2560, 1440),
            (2560, 1600),
            (3440, 1440),
            (3840, 2160),
            (5120, 1440),
            (7680, 4320),
        ];
        for &(w, h) in &sizes {
            let rect = ScreenRect { x: -1920, y: 120, w, h };
            for anchor in [HorizontalAnchor::Pillarbox, HorizontalAnchor::EdgePinned] {
                let c = UiCanvasRect::from_client_rect(rect).with_horizontal_anchor(anchor);
                assert!(c.ui_w > 0.0 && c.ui_h > 0.0);
                for nr in [
                    [0.05, 0.20, 0.15, 0.08],
                    [0.65, 0.40, 0.03, 0.12],
                    [0.78, 0.25, 0.08, 0.08],
                    [0.82, 0.88, 0.12, 0.06],
                ] {
                    let cn = c.ui_norm_rect_to_client_norm(nr, w, h);
                    let tn = c.top_ui_norm_rect_to_client_norm(nr, w, h);
                    let bn = c.bottom_ui_norm_rect_to_client_norm(nr, w, h);
                    for r in [cn, tn, bn] {
                        assert!(r.iter().all(|v| v.is_finite()), "NaN/inf at {w}x{h} {anchor:?}");
                        assert!(r[0] >= -0.01 && r[1] >= -0.01 && r[2] > 0.0 && r[3] > 0.0);
                        assert!(r[0] + r[2] <= 1.02 && r[1] + r[3] <= 1.02);
                    }
                    let sr = c.ui_norm_rect_to_screen_rect(nr);
                    assert!(sr.w >= 16 && sr.h >= 16);
                }
            }
        }

        // Dark non-black night gameplay scene (rgb 18,20,24) must NEVER be trimmed as black bars
        let dark_scene = RgbaImage::from_pixel(1920, 1200, image::Rgba([18, 20, 24, 255]));
        assert_eq!(detect_inner_content_bounds(&dark_scene), (0, 0, 1920, 1200));

        // Symmetric 16:9 letterbox inside 1920x1200 (60px pure-black top/bottom bars) IS trimmed
        let mut letterbox = RgbaImage::from_pixel(1920, 1200, image::Rgba([0, 0, 0, 255]));
        for y in 60..1140 {
            for x in 0..1920 {
                letterbox.put_pixel(x, y, image::Rgba([45, 50, 62, 255]));
            }
        }
        assert_eq!(detect_inner_content_bounds(&letterbox), (0, 60, 1920, 1080));
    }
}
