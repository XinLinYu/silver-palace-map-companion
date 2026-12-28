use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

static STORAGE_TMP_SEQ: AtomicU64 = AtomicU64::new(1);

pub const POINT_ID_SCHEME: &str = "region-blocks-v1";
pub const CURRENT_CONFIG_VERSION: u32 = 3;
pub const DEFAULT_HIDDEN_REFRESHABLE_ITEMS: &[&str] = &[
    "gather_whitesand",
    "gather_snail",
    "gather_electrocore",
    "gather_mistletoe",
];
pub const VALID_ELEVATION_LEVELS: &[&str] = &["air", "high", "indoor", "ground", "low", "unknown"];
pub const VALID_THEME_MODES: &[&str] = &["dark", "light"];
pub const VALID_ACCENT_PRESETS: &[&str] = &[
    "cobalt",
    "silver-teal",
    "amber",
    "emerald",
    "violet",
    "rose",
];
pub const VALID_HUD_RADIUS_PRESETS: &[&str] = &["near", "medium", "far"];
pub const VALID_HUD_HOTKEY_MODIFIERS: &[&str] = &["Alt", "Ctrl+Alt", "Shift+Alt"];
pub const VALID_ELEVATION_FILTERS: &[&str] = &[
    "all", "elevated", "indoor", "ground", "low", "unknown",
];
pub const VALID_CAPTURE_BACKENDS: &[&str] = &["auto", "gdi", "wgc"];
pub const VALID_COLLAPSE_MODES: &[&str] = &["radar", "pill"];
pub const VALID_HUD_DEFERRED_MODES: &[&str] = &["hide", "demote"];
pub const VALID_LOCALES: &[&str] = &["auto", "zh-CN", "zh-TW", "en-US"];
pub const VALID_QUICK_PEEK_MODES: &[&str] = &["hold", "toggle"];
pub const VALID_MINIGAME_KINDS: &[&str] = &["coffee", "redvine"];
pub const VALID_MINIGAME_MODES: &[&str] = &["visualHint", "autoExecute"];
pub const DEFAULT_COFFEE_QTE_LEAD_MS: u32 = 28;
pub const DEFAULT_COFFEE_ACTION_KEY: &str = "Space";
pub const MAX_CUSTOM_FILTER_PRESETS: usize = 8;
pub const HUD_RADIUS_FRAC_MIN: f32 = 0.20;
pub const HUD_RADIUS_FRAC_MAX: f32 = 0.80;
pub const DEFAULT_HUD_RADIUS_FRAC: f32 = 0.36;
const MAX_HISTORY_SNAPSHOTS: usize = 5;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MinimapRoiCalibration {
    /// Normalized minimap center X relative to game client width (`cx / client_w`).
    pub cx_ratio: f32,
    /// Normalized minimap center Y relative to game client height (`cy / client_h`).
    pub cy_ratio: f32,
    /// Normalized inner minimap radius relative to `min(client_w, client_h)` (`r_inner / min(w, h)`).
    pub r_ratio: f32,
    #[serde(default)]
    pub manual: bool,
    #[serde(default)]
    pub ref_resolution: String,
}

impl MinimapRoiCalibration {
    pub fn is_valid(&self) -> bool {
        self.cx_ratio.is_finite()
            && self.cy_ratio.is_finite()
            && self.r_ratio.is_finite()
            && (0.01..=0.60).contains(&self.cx_ratio)
            && (0.01..=0.60).contains(&self.cy_ratio)
            && (0.02..=0.25).contains(&self.r_ratio)
    }

    pub fn sanitized(&self) -> Self {
        Self {
            cx_ratio: self.cx_ratio.clamp(0.015, 0.58),
            cy_ratio: self.cy_ratio.clamp(0.015, 0.58),
            r_ratio: self.r_ratio.clamp(0.025, 0.22),
            manual: self.manual,
            ref_resolution: self.ref_resolution.chars().take(32).collect(),
        }
    }
}

/// Maps any client resolution `(w, h)` to a stable aspect-ratio bucket key (e.g. `"16:9"`,
/// `"16:10"`, `"21:9"`, `"32:9"`) so ROI calibrations stay portable across same-aspect resolutions
/// without bleeding across different monitors.
pub fn aspect_bucket_key(w: u32, h: u32) -> String {
    if w == 0 || h == 0 {
        return "16:9".to_string();
    }
    let ratio = w as f64 / h as f64;
    if (1.72..=1.83).contains(&ratio) {
        "16:9".to_string()
    } else if (1.54..=1.66).contains(&ratio) {
        "16:10".to_string()
    } else if (2.25..=2.48).contains(&ratio) {
        "21:9".to_string()
    } else if (3.40..=3.70).contains(&ratio) {
        "32:9".to_string()
    } else if (1.28..=1.39).contains(&ratio) {
        "4:3".to_string()
    } else if (1.45..=1.53).contains(&ratio) {
        "3:2".to_string()
    } else {
        format!("{:.2}:1", ratio)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowRect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomFilterPreset {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub hidden_item_ids: Vec<String>,
    #[serde(default = "default_elevation_filter")]
    pub elevation_filter: String,
    #[serde(default)]
    pub only_with_password: bool,
}

fn default_true_bool() -> bool {
    true
}

fn default_config_version() -> u32 {
    // Missing field in v0.1.0 config.json deserializes as 1 so migration runs once.
    1
}

fn default_trail_window_minutes() -> u32 {
    10
}

fn default_theme_mode() -> String {
    "dark".to_string()
}

fn default_accent_preset() -> String {
    "cobalt".to_string()
}

fn default_hud_radius_preset() -> String {
    "medium".to_string()
}

fn default_hud_max_items() -> u8 {
    5
}

fn default_hud_hotkey_modifier() -> String {
    "Alt".to_string()
}

fn default_elevation_filter() -> String {
    "all".to_string()
}

fn default_capture_backend() -> String {
    "auto".to_string()
}

fn default_hotkey_find_nearest() -> String {
    "Alt+N".to_string()
}

fn default_hotkey_quick_peek() -> String {
    "Alt+Q".to_string()
}

fn default_hotkey_minigame_toggle() -> String {
    "Alt+G".to_string()
}

fn default_hotkey_minigame_stop() -> String {
    "Alt+F10".to_string()
}

fn default_minigame_selected() -> String {
    "coffee".to_string()
}

fn default_minigame_mode() -> String {
    "autoExecute".to_string()
}

fn default_coffee_qte_lead_ms() -> u32 {
    DEFAULT_COFFEE_QTE_LEAD_MS
}

fn default_coffee_action_key() -> String {
    DEFAULT_COFFEE_ACTION_KEY.to_string()
}

pub fn normalize_coffee_action_key(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("space") {
        return "Space".to_string();
    }
    if trimmed.eq_ignore_ascii_case("enter") || trimmed.eq_ignore_ascii_case("return") {
        return "Enter".to_string();
    }
    if trimmed.eq_ignore_ascii_case("tab") {
        return "Tab".to_string();
    }
    let upper = trimmed.to_ascii_uppercase();
    if upper.len() == 1 && upper.as_bytes()[0].is_ascii_alphanumeric() {
        return upper;
    }
    if let Some(rest) = upper.strip_prefix('F') {
        if let Ok(n) = rest.parse::<u32>() {
            if (1..=12).contains(&n) {
                return format!("F{}", n);
            }
        }
    }
    default_coffee_action_key()
}

pub fn normalize_minigame_selected(raw: &str) -> String {
    let lower = raw.trim().to_ascii_lowercase();
    if VALID_MINIGAME_KINDS.contains(&lower.as_str()) {
        lower
    } else {
        default_minigame_selected()
    }
}

pub fn normalize_minigame_mode(raw: &str) -> String {
    match raw.trim() {
        "autoExecute" | "auto_execute" | "auto" => "autoExecute".to_string(),
        _ => "visualHint".to_string(),
    }
}

pub fn normalize_coffee_qte_lead_ms(raw: u32) -> u32 {
    raw.clamp(0, 80)
}

fn default_quick_peek_mode() -> String {
    "hold".to_string()
}

fn default_locale() -> String {
    "auto".to_string()
}

fn default_collapse_mode() -> String {
    "radar".to_string()
}

fn default_radar_zoom() -> f32 {
    1.0
}

fn default_ui_scale() -> f32 {
    1.0
}

pub fn normalize_ui_scale(raw: f32) -> f32 {
    if !raw.is_finite() {
        return default_ui_scale();
    }
    ((raw.clamp(0.5, 1.5) * 100.0).round() / 100.0).clamp(0.5, 1.5)
}

fn default_radar_opacity() -> f32 {
    0.92
}

fn default_hud_deferred_mode() -> String {
    "hide".to_string()
}

pub fn normalize_collapse_mode(raw: &str) -> String {
    let lower = raw.trim().to_ascii_lowercase();
    if VALID_COLLAPSE_MODES.contains(&lower.as_str()) {
        lower
    } else {
        default_collapse_mode()
    }
}

pub fn normalize_hud_deferred_mode(raw: &str) -> String {
    let lower = raw.trim().to_ascii_lowercase();
    if VALID_HUD_DEFERRED_MODES.contains(&lower.as_str()) {
        lower
    } else {
        default_hud_deferred_mode()
    }
}

pub fn radius_frac_from_preset(preset: &str) -> f32 {
    match preset.trim().to_ascii_lowercase().as_str() {
        "near" => 0.24,
        "far" => 0.52,
        _ => DEFAULT_HUD_RADIUS_FRAC,
    }
}

pub fn radius_preset_from_frac(frac: f32) -> String {
    if frac <= 0.29 {
        "near".to_string()
    } else if frac >= 0.45 {
        "far".to_string()
    } else {
        "medium".to_string()
    }
}

pub fn normalize_hud_radius_frac(val: f32) -> f32 {
    if val.is_finite() {
        val.clamp(HUD_RADIUS_FRAC_MIN, HUD_RADIUS_FRAC_MAX)
    } else {
        DEFAULT_HUD_RADIUS_FRAC
    }
}

pub fn normalize_radar_zoom(val: f32) -> f32 {
    if val.is_finite() {
        val.clamp(0.60, 2.20)
    } else {
        default_radar_zoom()
    }
}

pub fn normalize_radar_opacity(val: f32) -> f32 {
    if val.is_finite() {
        val.clamp(0.45, 1.0)
    } else {
        default_radar_opacity()
    }
}

pub fn sanitize_deferred_reason(raw: &str) -> String {
    raw.trim().chars().take(24).collect()
}

pub fn normalize_seen_guide_ids(raw: Vec<String>) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for item in raw {
        let trimmed: String = item.trim().chars().take(64).collect();
        if trimmed.is_empty() {
            continue;
        }
        if seen.insert(trimmed.clone()) {
            out.push(trimmed);
            if out.len() >= 128 {
                break;
            }
        }
    }
    out
}

pub fn normalize_capture_backend(raw: &str) -> String {
    let lower = raw.trim().to_ascii_lowercase();
    if VALID_CAPTURE_BACKENDS.contains(&lower.as_str()) {
        lower
    } else {
        default_capture_backend()
    }
}

pub fn normalize_theme_mode(raw: &str) -> String {
    let lower = raw.trim().to_ascii_lowercase();
    if VALID_THEME_MODES.contains(&lower.as_str()) {
        lower
    } else {
        default_theme_mode()
    }
}

pub fn normalize_accent_preset(raw: &str) -> String {
    let lower = raw.trim().to_ascii_lowercase();
    if VALID_ACCENT_PRESETS.contains(&lower.as_str()) {
        lower
    } else {
        default_accent_preset()
    }
}

pub fn normalize_hud_radius_preset(raw: &str) -> String {
    let lower = raw.trim().to_ascii_lowercase();
    if VALID_HUD_RADIUS_PRESETS.contains(&lower.as_str()) {
        lower
    } else {
        default_hud_radius_preset()
    }
}

pub fn normalize_hud_hotkey_modifier(raw: &str) -> String {
    let compact: String = raw
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .to_ascii_lowercase();
    match compact.as_str() {
        "alt" => "Alt".to_string(),
        "ctrl+alt" | "control+alt" | "alt+ctrl" | "alt+control" => "Ctrl+Alt".to_string(),
        "shift+alt" | "alt+shift" => "Shift+Alt".to_string(),
        _ => default_hud_hotkey_modifier(),
    }
}

pub fn normalize_elevation_filter(raw: &str) -> String {
    let lower = raw.trim().to_ascii_lowercase();
    if VALID_ELEVATION_FILTERS.contains(&lower.as_str()) {
        lower
    } else {
        default_elevation_filter()
    }
}

pub fn normalize_locale(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.eq_ignore_ascii_case("auto") {
        return "auto".to_string();
    }
    let lower = trimmed.to_ascii_lowercase().replace('_', "-");
    if lower == "zh-cn" || lower == "zh-hans" || lower == "zh-sg" {
        "zh-CN".to_string()
    } else if lower == "zh-tw" || lower == "zh-hk" || lower == "zh-mo" || lower == "zh-hant" {
        "zh-TW".to_string()
    } else if lower == "en" || lower.starts_with("en-") {
        "en-US".to_string()
    } else {
        default_locale()
    }
}

pub fn normalize_quick_peek_mode(raw: &str) -> String {
    let lower = raw.trim().to_ascii_lowercase();
    if VALID_QUICK_PEEK_MODES.contains(&lower.as_str()) {
        lower
    } else {
        default_quick_peek_mode()
    }
}

pub fn normalize_custom_filter_presets(raw: Vec<CustomFilterPreset>) -> Vec<CustomFilterPreset> {
    let mut seen_ids = BTreeSet::new();
    let mut out = Vec::new();
    for preset in raw {
        let id: String = preset.id.trim().chars().take(48).collect();
        let name: String = preset.name.trim().chars().take(24).collect();
        if id.is_empty() || name.is_empty() || !seen_ids.insert(id.clone()) {
            continue;
        }
        let mut hidden_set = BTreeSet::new();
        let mut hidden_item_ids = Vec::new();
        for item_id in preset.hidden_item_ids {
            let clean: String = item_id.trim().chars().take(64).collect();
            if !clean.is_empty() && hidden_set.insert(clean.clone()) {
                hidden_item_ids.push(clean);
            }
        }
        out.push(CustomFilterPreset {
            id,
            name,
            hidden_item_ids,
            elevation_filter: normalize_elevation_filter(&preset.elevation_filter),
            only_with_password: preset.only_with_password,
        });
        if out.len() >= MAX_CUSTOM_FILTER_PRESETS {
            break;
        }
    }
    out
}

fn default_hidden_items() -> Vec<String> {
    DEFAULT_HIDDEN_REFRESHABLE_ITEMS
        .iter()
        .map(|s| (*s).to_string())
        .collect()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppConfig {
    #[serde(default = "default_config_version")]
    pub config_version: u32,
    pub hotkey_toggle: String,
    pub hotkey_sync: String,
    #[serde(default = "default_hotkey_find_nearest")]
    pub hotkey_find_nearest: String,
    #[serde(default = "default_hotkey_quick_peek")]
    pub hotkey_quick_peek: String,
    #[serde(default = "default_quick_peek_mode")]
    pub quick_peek_mode: String,
    #[serde(default = "default_locale")]
    pub locale: String,
    #[serde(default)]
    pub only_with_password: bool,
    // This temporary view must reset on launch even if the last session ended with an empty list.
    #[serde(skip_deserializing)]
    pub only_deferred: bool,
    #[serde(default)]
    pub quick_filter_collapsed: bool,
    #[serde(default)]
    pub custom_filter_presets: Vec<CustomFilterPreset>,
    pub auto_sync_viewport: bool,
    #[serde(default = "default_true_bool")]
    pub live_track_player: bool,
    #[serde(default = "default_true_bool")]
    pub follow_player_center: bool,
    #[serde(default = "default_true_bool")]
    pub show_player_trail: bool,
    #[serde(default = "default_trail_window_minutes")]
    pub trail_window_minutes: u32,
    pub hide_collected: bool,
    #[serde(default = "default_true_bool")]
    pub show_elevation_badges: bool,
    pub always_on_top: bool,
    pub window_opacity: f32,
    #[serde(default = "default_ui_scale")]
    pub ui_scale: f32,
    pub active_pack_dir: Option<String>,
    pub online_cache_mode: bool,
    #[serde(default = "default_hidden_items")]
    pub hidden_item_ids: Vec<String>,
    pub expanded_bounds: Option<WindowRect>,
    #[serde(default)]
    pub pill_position: Option<[i32; 2]>,
    #[serde(default = "default_collapse_mode")]
    pub collapse_mode: String,
    #[serde(default)]
    pub radar_bounds: Option<WindowRect>,
    #[serde(default)]
    pub radar_rotate_with_heading: bool,
    #[serde(default = "default_radar_zoom")]
    pub radar_zoom: f32,
    #[serde(default = "default_radar_opacity")]
    pub radar_opacity: f32,
    #[serde(default = "default_true_bool")]
    pub was_maximized: bool,
    #[serde(default = "default_theme_mode")]
    pub theme_mode: String,
    #[serde(default = "default_accent_preset")]
    pub accent_preset: String,
    #[serde(default = "default_true_bool")]
    pub hud_enabled: bool,
    #[serde(default)]
    pub hud_always_show_dual_screen: bool,
    #[serde(default = "default_hud_radius_preset")]
    pub hud_radius_preset: String,
    #[serde(default)]
    pub hud_radius_frac: f32,
    #[serde(default = "default_hud_max_items")]
    pub hud_max_items: u8,
    #[serde(default = "default_true_bool")]
    pub hud_hotkey_enabled: bool,
    #[serde(default = "default_hud_hotkey_modifier")]
    pub hud_hotkey_modifier: String,
    #[serde(default)]
    pub hud_bounds: Option<WindowRect>,
    #[serde(default = "default_hud_deferred_mode")]
    pub hud_deferred_mode: String,
    #[serde(default = "default_true_bool")]
    pub nav_auto_next: bool,
    #[serde(default = "default_elevation_filter")]
    pub elevation_filter: String,
    #[serde(default = "default_capture_backend")]
    pub capture_backend: String,
    #[serde(default)]
    pub minimap_roi_profiles: BTreeMap<String, MinimapRoiCalibration>,
    #[serde(default)]
    pub minimap_calibration_completed: bool,
    #[serde(default)]
    pub onboarding_calibration_dismissed: bool,
    #[serde(default)]
    pub seen_guide_ids: Vec<String>,
    #[serde(default)]
    pub last_seen_app_version: Option<String>,
    #[serde(default = "default_hotkey_minigame_toggle")]
    pub hotkey_minigame_toggle: String,
    #[serde(default = "default_hotkey_minigame_stop")]
    pub hotkey_minigame_stop: String,
    #[serde(default = "default_minigame_selected")]
    pub minigame_selected: String,
    #[serde(default = "default_minigame_mode")]
    pub minigame_mode: String,
    #[serde(default = "default_true_bool")]
    pub minigame_auto_risk_accepted: bool,
    #[serde(default = "default_coffee_qte_lead_ms")]
    pub coffee_qte_lead_ms: u32,
    #[serde(default = "default_coffee_action_key")]
    pub coffee_action_key: String,
    #[serde(default = "default_true_bool")]
    pub coffee_auto_select: bool,
    #[serde(default = "default_true_bool")]
    pub coffee_auto_heat: bool,
    #[serde(default = "default_true_bool")]
    pub coffee_auto_froth: bool,
    #[serde(default)]
    pub redvine_deck: usize,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            config_version: CURRENT_CONFIG_VERSION,
            hotkey_toggle: "Alt+M".to_string(),
            hotkey_sync: "Alt+S".to_string(),
            hotkey_find_nearest: default_hotkey_find_nearest(),
            hotkey_quick_peek: default_hotkey_quick_peek(),
            quick_peek_mode: default_quick_peek_mode(),
            locale: default_locale(),
            only_with_password: false,
            only_deferred: false,
            quick_filter_collapsed: false,
            custom_filter_presets: Vec::new(),
            auto_sync_viewport: true,
            live_track_player: true,
            follow_player_center: true,
            show_player_trail: true,
            trail_window_minutes: 10,
            hide_collected: true,
            show_elevation_badges: true,
            always_on_top: true,
            window_opacity: 0.96,
            ui_scale: default_ui_scale(),
            active_pack_dir: None,
            online_cache_mode: true,
            hidden_item_ids: default_hidden_items(),
            expanded_bounds: None,
            pill_position: None,
            collapse_mode: default_collapse_mode(),
            radar_bounds: None,
            radar_rotate_with_heading: false,
            radar_zoom: default_radar_zoom(),
            radar_opacity: default_radar_opacity(),
            was_maximized: true,
            theme_mode: default_theme_mode(),
            accent_preset: default_accent_preset(),
            hud_enabled: true,
            hud_always_show_dual_screen: false,
            hud_radius_preset: default_hud_radius_preset(),
            hud_radius_frac: DEFAULT_HUD_RADIUS_FRAC,
            hud_max_items: default_hud_max_items(),
            hud_hotkey_enabled: true,
            hud_hotkey_modifier: default_hud_hotkey_modifier(),
            hud_bounds: None,
            hud_deferred_mode: default_hud_deferred_mode(),
            nav_auto_next: true,
            elevation_filter: default_elevation_filter(),
            capture_backend: default_capture_backend(),
            minimap_roi_profiles: BTreeMap::new(),
            minimap_calibration_completed: false,
            onboarding_calibration_dismissed: false,
            seen_guide_ids: Vec::new(),
            last_seen_app_version: None,
            hotkey_minigame_toggle: default_hotkey_minigame_toggle(),
            hotkey_minigame_stop: default_hotkey_minigame_stop(),
            minigame_selected: default_minigame_selected(),
            minigame_mode: default_minigame_mode(),
            minigame_auto_risk_accepted: true,
            coffee_qte_lead_ms: default_coffee_qte_lead_ms(),
            coffee_action_key: default_coffee_action_key(),
            coffee_auto_select: true,
            coffee_auto_heat: true,
            coffee_auto_froth: true,
            redvine_deck: 0,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigPatch {
    pub hotkey_toggle: Option<String>,
    pub hotkey_sync: Option<String>,
    pub hotkey_find_nearest: Option<String>,
    pub hotkey_quick_peek: Option<String>,
    pub quick_peek_mode: Option<String>,
    pub locale: Option<String>,
    pub only_with_password: Option<bool>,
    pub only_deferred: Option<bool>,
    pub quick_filter_collapsed: Option<bool>,
    pub custom_filter_presets: Option<Vec<CustomFilterPreset>>,
    pub auto_sync_viewport: Option<bool>,
    pub live_track_player: Option<bool>,
    pub follow_player_center: Option<bool>,
    pub show_player_trail: Option<bool>,
    pub trail_window_minutes: Option<u32>,
    pub hide_collected: Option<bool>,
    pub show_elevation_badges: Option<bool>,
    pub always_on_top: Option<bool>,
    pub window_opacity: Option<f32>,
    pub ui_scale: Option<f32>,
    pub active_pack_dir: Option<Option<String>>,
    pub online_cache_mode: Option<bool>,
    pub hidden_item_ids: Option<Vec<String>>,
    pub expanded_bounds: Option<Option<WindowRect>>,
    pub pill_position: Option<Option<[i32; 2]>>,
    pub collapse_mode: Option<String>,
    pub radar_bounds: Option<Option<WindowRect>>,
    pub radar_rotate_with_heading: Option<bool>,
    pub radar_zoom: Option<f32>,
    pub radar_opacity: Option<f32>,
    pub theme_mode: Option<String>,
    pub accent_preset: Option<String>,
    pub hud_enabled: Option<bool>,
    pub hud_always_show_dual_screen: Option<bool>,
    pub hud_radius_preset: Option<String>,
    pub hud_radius_frac: Option<f32>,
    pub hud_max_items: Option<u8>,
    pub hud_hotkey_enabled: Option<bool>,
    pub hud_hotkey_modifier: Option<String>,
    pub hud_bounds: Option<Option<WindowRect>>,
    pub hud_deferred_mode: Option<String>,
    pub nav_auto_next: Option<bool>,
    pub elevation_filter: Option<String>,
    pub capture_backend: Option<String>,
    pub minimap_roi_profiles: Option<BTreeMap<String, MinimapRoiCalibration>>,
    pub minimap_calibration_completed: Option<bool>,
    pub onboarding_calibration_dismissed: Option<bool>,
    pub seen_guide_ids: Option<Vec<String>>,
    pub last_seen_app_version: Option<Option<String>>,
    pub hotkey_minigame_toggle: Option<String>,
    pub hotkey_minigame_stop: Option<String>,
    pub minigame_selected: Option<String>,
    pub minigame_mode: Option<String>,
    pub minigame_auto_risk_accepted: Option<bool>,
    pub coffee_qte_lead_ms: Option<u32>,
    pub coffee_action_key: Option<String>,
    pub coffee_auto_select: Option<bool>,
    pub coffee_auto_heat: Option<bool>,
    pub coffee_auto_froth: Option<bool>,
    pub redvine_deck: Option<usize>,
}

impl AppConfig {
    pub fn apply_patch(&mut self, patch: ConfigPatch) {
        if let Some(v) = patch.hotkey_toggle {
            self.hotkey_toggle = v;
        }
        if let Some(v) = patch.hotkey_sync {
            self.hotkey_sync = v;
        }
        if let Some(v) = patch.hotkey_find_nearest {
            self.hotkey_find_nearest = v;
        }
        if let Some(v) = patch.hotkey_quick_peek {
            self.hotkey_quick_peek = v;
        }
        if let Some(v) = patch.quick_peek_mode {
            self.quick_peek_mode = normalize_quick_peek_mode(&v);
        }
        if let Some(v) = patch.locale {
            self.locale = normalize_locale(&v);
        }
        if let Some(v) = patch.only_with_password {
            self.only_with_password = v;
        }
        if let Some(v) = patch.only_deferred {
            self.only_deferred = v;
        }
        if let Some(v) = patch.quick_filter_collapsed {
            self.quick_filter_collapsed = v;
        }
        if let Some(v) = patch.custom_filter_presets {
            self.custom_filter_presets = normalize_custom_filter_presets(v);
        }
        if let Some(v) = patch.auto_sync_viewport {
            self.auto_sync_viewport = v;
        }
        if let Some(v) = patch.live_track_player {
            self.live_track_player = v;
        }
        if let Some(v) = patch.follow_player_center {
            self.follow_player_center = v;
        }
        if let Some(v) = patch.show_player_trail {
            self.show_player_trail = v;
        }
        if let Some(v) = patch.trail_window_minutes {
            self.trail_window_minutes = v.clamp(3, 30);
        }
        if let Some(v) = patch.hide_collected {
            self.hide_collected = v;
        }
        if let Some(v) = patch.show_elevation_badges {
            self.show_elevation_badges = v;
        }
        if let Some(v) = patch.always_on_top {
            self.always_on_top = v;
        }
        if let Some(v) = patch.window_opacity {
            self.window_opacity = v.clamp(0.35, 1.0);
        }
        if let Some(v) = patch.ui_scale {
            self.ui_scale = normalize_ui_scale(v);
        }
        if let Some(v) = patch.active_pack_dir {
            self.active_pack_dir = v;
        }
        if let Some(v) = patch.online_cache_mode {
            self.online_cache_mode = v;
        }
        if let Some(v) = patch.hidden_item_ids {
            self.hidden_item_ids = v;
        }
        if let Some(v) = patch.expanded_bounds {
            self.expanded_bounds = v;
        }
        if let Some(v) = patch.pill_position {
            self.pill_position = v;
        }
        if let Some(v) = patch.collapse_mode {
            self.collapse_mode = normalize_collapse_mode(&v);
        }
        if let Some(v) = patch.radar_bounds {
            self.radar_bounds = v;
        }
        if let Some(v) = patch.radar_rotate_with_heading {
            self.radar_rotate_with_heading = v;
        }
        if let Some(v) = patch.radar_zoom {
            self.radar_zoom = normalize_radar_zoom(v);
        }
        if let Some(v) = patch.radar_opacity {
            self.radar_opacity = normalize_radar_opacity(v);
        }
        if let Some(v) = patch.theme_mode {
            self.theme_mode = normalize_theme_mode(&v);
        }
        if let Some(v) = patch.accent_preset {
            self.accent_preset = normalize_accent_preset(&v);
        }
        if let Some(v) = patch.hud_enabled {
            self.hud_enabled = v;
        }
        if let Some(v) = patch.hud_always_show_dual_screen {
            self.hud_always_show_dual_screen = v;
        }
        if let Some(v) = patch.hud_radius_preset {
            let norm = normalize_hud_radius_preset(&v);
            if patch.hud_radius_frac.is_none() {
                self.hud_radius_frac = radius_frac_from_preset(&norm);
            }
            self.hud_radius_preset = norm;
        }
        if let Some(v) = patch.hud_radius_frac {
            let norm = normalize_hud_radius_frac(v);
            self.hud_radius_frac = norm;
            self.hud_radius_preset = radius_preset_from_frac(norm);
        }
        if let Some(v) = patch.hud_max_items {
            self.hud_max_items = v.clamp(1, 5);
        }
        if let Some(v) = patch.hud_hotkey_enabled {
            self.hud_hotkey_enabled = v;
        }
        if let Some(v) = patch.hud_hotkey_modifier {
            self.hud_hotkey_modifier = normalize_hud_hotkey_modifier(&v);
        }
        if let Some(v) = patch.hud_bounds {
            self.hud_bounds = v;
        }
        if let Some(v) = patch.hud_deferred_mode {
            self.hud_deferred_mode = normalize_hud_deferred_mode(&v);
        }
        if let Some(v) = patch.nav_auto_next {
            self.nav_auto_next = v;
        }
        if let Some(v) = patch.elevation_filter {
            self.elevation_filter = normalize_elevation_filter(&v);
        }
        if let Some(v) = patch.capture_backend {
            self.capture_backend = normalize_capture_backend(&v);
        }
        if let Some(map) = patch.minimap_roi_profiles {
            self.minimap_roi_profiles = map
                .into_iter()
                .filter(|(k, v)| !k.trim().is_empty() && v.is_valid())
                .map(|(k, v)| (k.trim().to_string(), v.sanitized()))
                .collect();
        }
        if let Some(done) = patch.minimap_calibration_completed {
            self.minimap_calibration_completed = done;
        }
        if let Some(dismissed) = patch.onboarding_calibration_dismissed {
            self.onboarding_calibration_dismissed = dismissed;
        }
        if let Some(ids) = patch.seen_guide_ids {
            self.seen_guide_ids = normalize_seen_guide_ids(ids);
        }
        if let Some(ver_opt) = patch.last_seen_app_version {
            self.last_seen_app_version = ver_opt
                .map(|s| s.trim().trim_start_matches(['v', 'V']).chars().take(32).collect::<String>())
                .filter(|s| !s.is_empty());
        }
        if let Some(v) = patch.hotkey_minigame_toggle {
            self.hotkey_minigame_toggle = v;
        }
        if let Some(v) = patch.hotkey_minigame_stop {
            self.hotkey_minigame_stop = v;
        }
        if let Some(v) = patch.minigame_selected {
            self.minigame_selected = normalize_minigame_selected(&v);
        }
        if let Some(v) = patch.minigame_auto_risk_accepted {
            self.minigame_auto_risk_accepted = v;
            if !v {
                self.minigame_mode = "visualHint".to_string();
            }
        }
        if let Some(v) = patch.minigame_mode {
            let norm = normalize_minigame_mode(&v);
            if norm == "autoExecute" && !self.minigame_auto_risk_accepted {
                self.minigame_mode = "visualHint".to_string();
            } else {
                self.minigame_mode = norm;
            }
        }
        if let Some(v) = patch.coffee_qte_lead_ms {
            self.coffee_qte_lead_ms = normalize_coffee_qte_lead_ms(v);
        }
        if let Some(v) = patch.coffee_action_key {
            self.coffee_action_key = normalize_coffee_action_key(&v);
        }
        if let Some(v) = patch.coffee_auto_select {
            self.coffee_auto_select = v;
        }
        if let Some(v) = patch.coffee_auto_heat {
            self.coffee_auto_heat = v;
        }
        if let Some(v) = patch.coffee_auto_froth {
            self.coffee_auto_froth = v;
        }
        if let Some(v) = patch.redvine_deck {
            self.redvine_deck = v.min(5);
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProgressSnapshot {
    pub reason: String,
    pub timestamp_ms: u64,
    pub ids: Vec<String>,
    pub notes: BTreeMap<String, String>,
    #[serde(default)]
    pub elevation_overrides: BTreeMap<String, String>,
    #[serde(default)]
    pub deferred: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProgressStorageStatus {
    #[default]
    Normal,
    Recovered,
    Damaged,
    ReadOnly,
    BackupFailed,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProgressStore {
    #[serde(skip)]
    pub storage_status: ProgressStorageStatus,
    pub collected_ids: BTreeSet<String>,
    pub notes: BTreeMap<String, String>,
    #[serde(default)]
    pub elevation_overrides: BTreeMap<String, String>,
    #[serde(default)]
    pub deferred: BTreeMap<String, String>,
    pub history: Vec<ProgressSnapshot>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProgressSummary {
    #[serde(default)]
    pub storage_status: ProgressStorageStatus,
    pub collected_ids: Vec<String>,
    pub notes: BTreeMap<String, String>,
    #[serde(default)]
    pub elevation_overrides: BTreeMap<String, String>,
    #[serde(default)]
    pub deferred: BTreeMap<String, String>,
    pub history: Vec<ProgressSnapshotMeta>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProgressSnapshotMeta {
    pub index: usize,
    pub reason: String,
    pub timestamp_ms: u64,
    pub count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportSummary {
    pub imported_collected: usize,
    pub imported_notes: usize,
    pub summary: ProgressSummary,
}

pub fn migrate_point_id(id: &str) -> String {
    match id {
        "RR0103" => "RR0102".to_string(),
        "NT1201" => "PP1202".to_string(),
        "NT1202" => "PP1203".to_string(),
        other => other.to_string(),
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

impl ProgressStore {
    pub fn commit<T>(
        &mut self,
        data_dir: &Path,
        edit: impl FnOnce(&mut Self) -> Result<T, String>,
    ) -> Result<T, String> {
        let mut next = self.clone();
        let result = edit(&mut next)?;
        next.storage_status = save_progress(data_dir, &next)?;
        *self = next;
        Ok(result)
    }

    pub fn to_summary(&self) -> ProgressSummary {
        let history = self
            .history
            .iter()
            .enumerate()
            .map(|(index, snap)| ProgressSnapshotMeta {
                index,
                reason: snap.reason.clone(),
                timestamp_ms: snap.timestamp_ms,
                count: snap.ids.len(),
            })
            .collect();
        ProgressSummary {
            storage_status: self.storage_status,
            collected_ids: self.collected_ids.iter().cloned().collect(),
            notes: self.notes.clone(),
            elevation_overrides: self.elevation_overrides.clone(),
            deferred: self.deferred.clone(),
            history,
        }
    }

    pub fn push_snapshot(&mut self, reason: &str) {
        let snap = ProgressSnapshot {
            reason: reason.to_string(),
            timestamp_ms: now_ms(),
            ids: self.collected_ids.iter().cloned().collect(),
            notes: self.notes.clone(),
            elevation_overrides: self.elevation_overrides.clone(),
            deferred: self.deferred.clone(),
        };
        self.history.insert(0, snap);
        if self.history.len() > MAX_HISTORY_SNAPSHOTS {
            self.history.truncate(MAX_HISTORY_SNAPSHOTS);
        }
    }

    pub fn set_collected(&mut self, ids: &[String], collected: bool, snapshot_reason: Option<&str>) {
        if let Some(reason) = snapshot_reason {
            self.push_snapshot(reason);
        }
        for id in ids {
            let norm = migrate_point_id(id);
            if collected {
                self.collected_ids.insert(norm.clone());
                self.deferred.remove(&norm);
            } else {
                self.collected_ids.remove(&norm);
            }
        }
    }

    pub(crate) fn undo_collection(&mut self, id: &str, previous_reason: Option<&str>) {
        let norm = migrate_point_id(id);
        // Do not overwrite a more recent "Later" edit. An empty reason is still a tag.
        if self.collected_ids.remove(&norm) {
            if let Some(reason) = previous_reason {
                self.deferred.insert(norm, sanitize_deferred_reason(reason));
            }
        }
    }

    pub fn set_deferred(&mut self, id: &str, deferred: bool, reason: Option<&str>) {
        let norm = migrate_point_id(id);
        if deferred {
            self.collected_ids.remove(&norm);
            let clean = reason.map(sanitize_deferred_reason).unwrap_or_default();
            self.deferred.insert(norm, clean);
        } else {
            self.deferred.remove(&norm);
        }
    }

    pub fn set_note(&mut self, id: &str, note: String) {
        let norm = migrate_point_id(id);
        if note.trim().is_empty() {
            self.notes.remove(&norm);
        } else {
            self.notes.insert(norm, note);
        }
    }

    pub fn set_elevation_override(&mut self, id: &str, level: Option<&str>) -> Result<(), String> {
        let norm = migrate_point_id(id);
        match level.map(str::trim) {
            None | Some("") | Some("reset") => {
                self.elevation_overrides.remove(&norm);
                Ok(())
            }
            Some(lvl) if VALID_ELEVATION_LEVELS.contains(&lvl) => {
                self.elevation_overrides.insert(norm, lvl.to_string());
                Ok(())
            }
            Some(other) => Err(format!("无效的高度类型: {}", other)),
        }
    }

    pub fn restore_snapshot(&mut self, index: usize) -> Result<(), String> {
        let target = self
            .history
            .get(index)
            .cloned()
            .ok_or_else(|| format!("备份索引 {} 不存在", index))?;
        self.push_snapshot("restore");
        self.collected_ids = target.ids.into_iter().map(|s| migrate_point_id(&s)).collect();
        self.notes = target
            .notes
            .into_iter()
            .map(|(k, v)| (migrate_point_id(&k), v))
            .collect();
        self.elevation_overrides = target
            .elevation_overrides
            .into_iter()
            .filter(|(_, v)| VALID_ELEVATION_LEVELS.contains(&v.as_str()))
            .map(|(k, v)| (migrate_point_id(&k), v))
            .collect();
        self.deferred = target
            .deferred
            .into_iter()
            .map(|(k, v)| (migrate_point_id(&k), sanitize_deferred_reason(&v)))
            .filter(|(k, _)| !self.collected_ids.contains(k))
            .collect();
        Ok(())
    }

    pub fn reset_all(&mut self) {
        self.push_snapshot("reset");
        self.collected_ids.clear();
        self.deferred.clear();
    }

    pub fn export_gucia_json(&self, all_marker_ids: &[String]) -> String {
        let mut root = serde_json::Map::new();
        root.insert(
            "__idScheme".to_string(),
            serde_json::Value::String(POINT_ID_SCHEME.to_string()),
        );
        for id in all_marker_ids {
            root.insert(
                id.clone(),
                serde_json::Value::Bool(self.collected_ids.contains(id)),
            );
        }
        for id in &self.collected_ids {
            if !root.contains_key(id) {
                root.insert(id.clone(), serde_json::Value::Bool(true));
            }
        }
        if !self.notes.is_empty() {
            let mut notes_map = serde_json::Map::new();
            for (k, v) in &self.notes {
                notes_map.insert(k.clone(), serde_json::Value::String(v.clone()));
            }
            root.insert("__notes".to_string(), serde_json::Value::Object(notes_map));
        }
        if !self.elevation_overrides.is_empty() {
            let mut elev_map = serde_json::Map::new();
            for (k, v) in &self.elevation_overrides {
                elev_map.insert(k.clone(), serde_json::Value::String(v.clone()));
            }
            root.insert(
                "__elevations".to_string(),
                serde_json::Value::Object(elev_map),
            );
        }
        if !self.deferred.is_empty() {
            let mut def_map = serde_json::Map::new();
            for (k, v) in &self.deferred {
                if !self.collected_ids.contains(k) {
                    def_map.insert(k.clone(), serde_json::Value::String(v.clone()));
                }
            }
            if !def_map.is_empty() {
                root.insert("__deferred".to_string(), serde_json::Value::Object(def_map));
            }
        }
        serde_json::to_string_pretty(&serde_json::Value::Object(root))
            .unwrap_or_else(|_| "{}".to_string())
    }

    pub fn import_gucia_json(&mut self, raw_json: &str) -> Result<ImportSummary, String> {
        let cleaned = raw_json.trim_start_matches('\u{feff}').trim();
        let val: serde_json::Value =
            serde_json::from_str(cleaned).map_err(|e| format!("JSON 格式解析失败: {}", e))?;

        let mut next_collected: BTreeSet<String> = self.collected_ids.clone();
        let mut next_notes: BTreeMap<String, String> = self.notes.clone();
        let mut next_elevations: BTreeMap<String, String> = self.elevation_overrides.clone();
        let mut next_deferred: BTreeMap<String, String> = self.deferred.clone();
        let mut imported_collected = 0usize;
        let mut imported_notes = 0usize;

        match val {
            serde_json::Value::Array(arr) => {
                next_collected.clear();
                for item in arr {
                    let id = item
                        .as_str()
                        .ok_or_else(|| "数组格式进度包含非字符串点位 ID".to_string())?;
                    let norm = migrate_point_id(id);
                    next_deferred.remove(&norm);
                    next_collected.insert(norm);
                    imported_collected += 1;
                }
            }
            serde_json::Value::Object(map) => {
                if let Some(scheme) = map.get("__idScheme").and_then(|v| v.as_str()) {
                    if scheme != POINT_ID_SCHEME {
                        return Err(format!(
                            "不兼容的点位编号方案: {} (期望 {})",
                            scheme, POINT_ID_SCHEME
                        ));
                    }
                }
                for (k, v) in &map {
                    if k == "__idScheme" {
                        continue;
                    }
                    if k == "__notes" {
                        if let Some(notes_obj) = v.as_object() {
                            for (nk, nv) in notes_obj {
                                if let Some(s) = nv.as_str() {
                                    next_notes.insert(migrate_point_id(nk), s.to_string());
                                    imported_notes += 1;
                                }
                            }
                        }
                        continue;
                    }
                    if k == "__elevations" {
                        if let Some(elev_obj) = v.as_object() {
                            for (ek, ev) in elev_obj {
                                if let Some(s) = ev.as_str() {
                                    let lvl = s.trim();
                                    if VALID_ELEVATION_LEVELS.contains(&lvl) {
                                        next_elevations
                                            .insert(migrate_point_id(ek), lvl.to_string());
                                    }
                                }
                            }
                        }
                        continue;
                    }
                    if k == "__deferred" {
                        if let Some(def_obj) = v.as_object() {
                            for (dk, dv) in def_obj {
                                let norm = migrate_point_id(dk);
                                if let Some(s) = dv.as_str() {
                                    next_deferred.insert(norm, sanitize_deferred_reason(s));
                                } else if dv.as_bool() == Some(true) {
                                    next_deferred.insert(norm, String::new());
                                }
                            }
                        }
                        continue;
                    }
                    if let Some(flag) = v.as_bool() {
                        let norm = migrate_point_id(k);
                        if flag {
                            next_collected.insert(norm);
                            imported_collected += 1;
                        } else {
                            next_collected.remove(&norm);
                        }
                    }
                }
            }
            _ => return Err("进度文件根节点必须为 JSON 对象或数组".to_string()),
        }

        next_deferred.retain(|k, _| !next_collected.contains(k));

        self.push_snapshot("import");
        self.collected_ids = next_collected;
        self.notes = next_notes;
        self.elevation_overrides = next_elevations;
        self.deferred = next_deferred;

        Ok(ImportSummary {
            imported_collected,
            imported_notes,
            summary: self.to_summary(),
        })
    }
}

pub fn config_path(data_dir: &Path) -> PathBuf {
    data_dir.join("config.json")
}

pub fn progress_path(data_dir: &Path) -> PathBuf {
    data_dir.join("progress.json")
}

pub fn load_config(data_dir: &Path) -> AppConfig {
    let p = config_path(data_dir);
    let parsed = fs::read_to_string(&p)
        .ok()
        .and_then(|s| serde_json::from_str::<AppConfig>(s.trim_start_matches('\u{feff}')).ok());

    let Some(mut cfg) = parsed else {
        return AppConfig::default();
    };

    let mut migrated = false;
    if cfg.config_version < 2 {
        for &item in DEFAULT_HIDDEN_REFRESHABLE_ITEMS {
            if !cfg.hidden_item_ids.iter().any(|s| s == item) {
                cfg.hidden_item_ids.push(item.to_string());
            }
        }
        cfg.trail_window_minutes = cfg.trail_window_minutes.clamp(3, 30);
        migrated = true;
    }
    if cfg.config_version < 3 {
        cfg.collapse_mode = default_collapse_mode();
        migrated = true;
    }

    cfg.hud_radius_preset = normalize_hud_radius_preset(&cfg.hud_radius_preset);
    if cfg.hud_radius_frac <= 0.01 || !cfg.hud_radius_frac.is_finite() {
        cfg.hud_radius_frac = radius_frac_from_preset(&cfg.hud_radius_preset);
    } else {
        cfg.hud_radius_frac = normalize_hud_radius_frac(cfg.hud_radius_frac);
        cfg.hud_radius_preset = radius_preset_from_frac(cfg.hud_radius_frac);
    }

    if migrated {
        cfg.config_version = CURRENT_CONFIG_VERSION;
        let _ = save_config(data_dir, &cfg);
    }

    if cfg.hotkey_find_nearest.trim().is_empty() {
        cfg.hotkey_find_nearest = default_hotkey_find_nearest();
    }
    if cfg.hotkey_quick_peek.trim().is_empty() {
        cfg.hotkey_quick_peek = default_hotkey_quick_peek();
    }
    cfg.quick_peek_mode = normalize_quick_peek_mode(&cfg.quick_peek_mode);
    cfg.ui_scale = normalize_ui_scale(cfg.ui_scale);
    cfg.locale = normalize_locale(&cfg.locale);
    cfg.custom_filter_presets = normalize_custom_filter_presets(cfg.custom_filter_presets);
    cfg.collapse_mode = normalize_collapse_mode(&cfg.collapse_mode);
    cfg.radar_zoom = normalize_radar_zoom(cfg.radar_zoom);
    cfg.radar_opacity = normalize_radar_opacity(cfg.radar_opacity);
    cfg.theme_mode = normalize_theme_mode(&cfg.theme_mode);
    cfg.accent_preset = normalize_accent_preset(&cfg.accent_preset);
    cfg.hud_max_items = cfg.hud_max_items.clamp(1, 5);
    cfg.hud_hotkey_modifier = normalize_hud_hotkey_modifier(&cfg.hud_hotkey_modifier);
    cfg.hud_deferred_mode = normalize_hud_deferred_mode(&cfg.hud_deferred_mode);
    cfg.elevation_filter = normalize_elevation_filter(&cfg.elevation_filter);
    cfg.capture_backend = normalize_capture_backend(&cfg.capture_backend);
    cfg.minimap_roi_profiles
        .retain(|k, v| !k.trim().is_empty() && v.is_valid());
    for cal in cfg.minimap_roi_profiles.values_mut() {
        *cal = cal.sanitized();
    }
    cfg.seen_guide_ids = normalize_seen_guide_ids(cfg.seen_guide_ids);
    cfg.last_seen_app_version = cfg
        .last_seen_app_version
        .map(|s| s.trim().trim_start_matches(['v', 'V']).chars().take(32).collect::<String>())
        .filter(|s| !s.is_empty());

    cfg
}

pub(crate) fn atomic_write_json(target: &Path, json: &[u8], label: &str, allow_direct: bool) -> Result<(), String> {
    let seq = STORAGE_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let base_name = target
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("state.json");
    let tmp = target.with_file_name(format!("{}.tmp.{}.{}", base_name, std::process::id(), seq));
    if let Err(e) = fs::write(&tmp, json) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("写入{}失败: {}", label, e));
    }

    for attempt in 0..4 {
        match fs::rename(&tmp, target) {
            Ok(()) => return Ok(()),
            Err(_) if attempt < 3 => {
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(e) if !allow_direct => {
                let _ = fs::remove_file(&tmp);
                return Err(format!("保存{}失败: {}", label, e));
            }
            Err(_) => break,
        }
    }

    // Fallback for transient Windows Defender / indexer rename locks on the target path
    let direct_res = fs::write(target, json).map_err(|e| format!("保存{}失败: {}", label, e));
    let _ = fs::remove_file(&tmp);
    direct_res
}

pub fn save_config(data_dir: &Path, cfg: &AppConfig) -> Result<(), String> {
    fs::create_dir_all(data_dir).map_err(|e| format!("创建配置目录失败: {}", e))?;
    let p = config_path(data_dir);
    let json = serde_json::to_vec_pretty(cfg).map_err(|e| e.to_string())?;
    atomic_write_json(&p, &json, "配置", true)
}

pub fn load_progress(data_dir: &Path) -> ProgressStore {
    let primary = progress_path(data_dir);
    let backup = data_dir.join("progress.backup.json");
    let mut status = ProgressStorageStatus::Normal;
    for path in [&primary, &backup] {
        let bytes = match fs::read(path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => {
                // A transient read error must never authorize overwriting an unseen save.
                status = ProgressStorageStatus::ReadOnly;
                continue;
            }
        };
        let json = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
        let Ok(mut store) = serde_json::from_slice::<ProgressStore>(json) else {
            let preserved = path.with_extension(format!("json.corrupt.{}", now_ms()));
            if fs::copy(path, preserved).is_err() {
                status = ProgressStorageStatus::ReadOnly;
            } else if status != ProgressStorageStatus::ReadOnly {
                status = ProgressStorageStatus::Damaged;
            }
            continue;
        };
        store.storage_status = if status == ProgressStorageStatus::ReadOnly {
            status
        } else if path == &backup {
            match atomic_write_json(&primary, json, "进度存档", false) {
                Ok(()) => ProgressStorageStatus::Recovered,
                Err(_) => ProgressStorageStatus::ReadOnly,
            }
        } else if fs::read(&backup).as_deref().ok() != Some(json)
            && atomic_write_json(&backup, json, "进度备份", false).is_err()
        {
            ProgressStorageStatus::BackupFailed
        } else {
            ProgressStorageStatus::Normal
        };
        return store;
    }
    ProgressStore { storage_status: status, ..ProgressStore::default() }
}

pub fn save_progress(data_dir: &Path, store: &ProgressStore) -> Result<ProgressStorageStatus, String> {
    if store.storage_status == ProgressStorageStatus::ReadOnly {
        return Err("存档读取异常，已暂停写入。请检查文件权限后重新启动。".into());
    }
    fs::create_dir_all(data_dir).map_err(|e| format!("创建存档目录失败: {}", e))?;
    let p = progress_path(data_dir);
    let json = serde_json::to_vec_pretty(store).map_err(|e| e.to_string())?;
    atomic_write_json(&p, &json, "进度存档", false)?;
    let backup = data_dir.join("progress.backup.json");
    Ok(if atomic_write_json(&backup, &json, "进度备份", false).is_err() {
        ProgressStorageStatus::BackupFailed
    } else {
        ProgressStorageStatus::Normal
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gucia_progress_round_trip_and_alias_migration() {
        let mut store = ProgressStore::default();
        store.set_collected(&["SF0208".to_string(), "RR0103".to_string()], true, None);
        store.set_note("SF0208", "密码 3842".to_string());

        assert!(store.collected_ids.contains("SF0208"));
        assert!(store.collected_ids.contains("RR0102"));
        assert!(!store.collected_ids.contains("RR0103"));

        let exported = store.export_gucia_json(&[
            "SF0208".to_string(),
            "RR0102".to_string(),
            "CR1301".to_string(),
        ]);
        let parsed: serde_json::Value = serde_json::from_str(&exported).unwrap();
        assert_eq!(parsed["__idScheme"], POINT_ID_SCHEME);
        assert_eq!(parsed["SF0208"], true);
        assert_eq!(parsed["RR0102"], true);
        assert_eq!(parsed["CR1301"], false);
        assert_eq!(parsed["__notes"]["SF0208"], "密码 3842");

        let mut target = ProgressStore::default();
        let legacy_json = "\u{feff}{\"__idScheme\":\"region-blocks-v1\",\"NT1201\":true,\"SF0208\":true,\"CR1301\":false,\"__notes\":{\"NT1202\":\"备注\"}}";
        let res = target.import_gucia_json(legacy_json).unwrap();
        assert_eq!(res.imported_collected, 2);
        assert!(target.collected_ids.contains("PP1202"));
        assert!(target.collected_ids.contains("SF0208"));
        assert_eq!(target.notes.get("PP1203").map(String::as_str), Some("备注"));
    }

    #[test]
    fn history_keeps_at_most_five_snapshots() {
        let mut store = ProgressStore::default();
        for i in 0..8 {
            store.set_collected(&[format!("BC000{}", i)], true, Some("batch"));
        }
        assert_eq!(store.history.len(), 5);
        store.restore_snapshot(2).unwrap();
        assert_eq!(store.history.len(), 5);
        assert_eq!(store.history[0].reason, "restore");
    }

    #[test]
    fn v1_config_migrates_to_hide_refreshable_gather_items() {
        let tmp_dir = std::env::temp_dir().join("sp_test_cfg_migration_v2");
        let _ = fs::remove_dir_all(&tmp_dir);
        fs::create_dir_all(&tmp_dir).unwrap();
        let legacy_v1 = r#"{
            "hotkeyToggle": "Alt+M",
            "hotkeySync": "Alt+S",
            "autoSyncViewport": true,
            "hideCollected": true,
            "alwaysOnTop": true,
            "windowOpacity": 0.96,
            "activePackDir": null,
            "onlineCacheMode": true,
            "hiddenItemIds": [],
            "expandedBounds": null
        }"#;
        fs::write(config_path(&tmp_dir), legacy_v1).unwrap();

        let loaded = load_config(&tmp_dir);
        assert_eq!(loaded.config_version, CURRENT_CONFIG_VERSION);
        assert!(loaded.live_track_player);
        assert!(loaded.follow_player_center);
        assert!(loaded.show_player_trail);
        assert_eq!(loaded.trail_window_minutes, 10);
        for item in DEFAULT_HIDDEN_REFRESHABLE_ITEMS {
            assert!(
                loaded.hidden_item_ids.iter().any(|s| s == item),
                "Expected default hidden item '{}' after v1->v2 migration",
                item
            );
        }

        // Subsequent load with user explicitly clearing hidden items must keep empty list
        let mut cleared = loaded.clone();
        cleared.hidden_item_ids.clear();
        save_config(&tmp_dir, &cleared).unwrap();
        let reloaded = load_config(&tmp_dir);
        assert_eq!(reloaded.config_version, CURRENT_CONFIG_VERSION);
        assert!(reloaded.hidden_item_ids.is_empty());

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn elevation_overrides_round_trip_and_validation() {
        let mut store = ProgressStore::default();
        store.set_elevation_override("BC0506", Some("high")).unwrap();
        store.set_elevation_override("RR0103", Some("indoor")).unwrap();
        assert_eq!(
            store.elevation_overrides.get("BC0506").map(String::as_str),
            Some("high")
        );
        assert_eq!(
            store.elevation_overrides.get("RR0102").map(String::as_str),
            Some("indoor")
        );
        assert!(store.set_elevation_override("BC0506", Some("invalid_xyz")).is_err());

        let exported = store.export_gucia_json(&["BC0506".to_string(), "RR0102".to_string()]);
        let parsed: serde_json::Value = serde_json::from_str(&exported).unwrap();
        assert_eq!(parsed["__elevations"]["BC0506"], "high");
        assert_eq!(parsed["__elevations"]["RR0102"], "indoor");

        let mut target = ProgressStore::default();
        target.import_gucia_json(&exported).unwrap();
        assert_eq!(
            target.elevation_overrides.get("BC0506").map(String::as_str),
            Some("high")
        );
        assert_eq!(
            target.elevation_overrides.get("RR0102").map(String::as_str),
            Some("indoor")
        );

        // Reset removes override cleanly; reset_all preserves overrides
        target.set_elevation_override("BC0506", None).unwrap();
        assert!(!target.elevation_overrides.contains_key("BC0506"));
        target.reset_all();
        assert_eq!(
            target.elevation_overrides.get("RR0102").map(String::as_str),
            Some("indoor")
        );
    }

    #[test]
    fn progress_recovers_latest_complete_save_after_corruption_or_loss() {
        let dir = std::env::temp_dir().join(format!("sp_recover_{}_{}", std::process::id(), now_ms()));
        let primary = progress_path(&dir);
        let backup = dir.join("progress.backup.json");
        let mut store = load_progress(&dir);
        assert_eq!(store.storage_status, ProgressStorageStatus::Normal);
        store.set_note("A", "桥下".into());
        store.set_elevation_override("A", Some("low")).unwrap();
        store.set_deferred("A", true, Some("回头"));
        save_progress(&dir, &store).unwrap();
        store.set_collected(&["B".into()], true, Some("batch"));
        save_progress(&dir, &store).unwrap();
        let expected = fs::read(&primary).unwrap();
        assert_eq!(fs::read(&backup).unwrap(), expected);
        fs::write(&primary, b"{broken").unwrap();
        let recovered = load_progress(&dir);
        assert_eq!(recovered.storage_status, ProgressStorageStatus::Recovered);
        assert_eq!(serde_json::to_value(&recovered).unwrap(), serde_json::to_value(&store).unwrap());
        assert_eq!(fs::read(&primary).unwrap(), expected);
        assert!(fs::read_dir(&dir).unwrap().flatten().any(|entry| {
            entry.file_name().to_string_lossy().starts_with("progress.json.corrupt.")
                && fs::read(entry.path()).unwrap() == b"{broken"
        }));
        fs::remove_file(&primary).unwrap();
        assert!(load_progress(&dir).collected_ids.contains("B"));
        fs::remove_file(&backup).unwrap();
        assert_eq!(load_progress(&dir).storage_status, ProgressStorageStatus::Normal);
        assert_eq!(fs::read(&backup).unwrap(), expected);
        fs::write(&primary, [0xff, 0x00]).unwrap();
        fs::write(&backup, b"{}").unwrap();
        assert_eq!(load_progress(&dir).storage_status, ProgressStorageStatus::Damaged);
        assert_eq!(fs::read(&primary).unwrap(), [0xff, 0x00]);
        assert_eq!(fs::read(&backup).unwrap(), b"{}");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn failed_commit_keeps_memory_and_valid_backup_intact() {
        let dir = std::env::temp_dir().join(format!("sp_blocked_{}_{}", std::process::id(), now_ms()));
        let primary = progress_path(&dir);
        let backup = dir.join("progress.backup.json");
        let mut store = ProgressStore::default();
        store.set_collected(&["A".into()], true, None);
        save_progress(&dir, &store).unwrap();
        let original = fs::read(&backup).unwrap();
        fs::remove_file(&primary).unwrap();
        fs::create_dir(&primary).unwrap();
        assert!(store.commit(&dir, |s| {
            s.reset_all();
            Ok(())
        }).is_err());
        assert!(store.collected_ids.contains("A"));
        assert!(store.history.is_empty());
        let blocked = load_progress(&dir);
        assert!(blocked.collected_ids.contains("A"));
        assert_eq!(blocked.storage_status, ProgressStorageStatus::ReadOnly);
        assert!(save_progress(&dir, &blocked).is_err());
        assert_eq!(fs::read(&backup).unwrap(), original);
        fs::remove_dir(&primary).unwrap();
        fs::remove_file(&backup).unwrap();
        fs::create_dir(&backup).unwrap();
        assert_eq!(save_progress(&dir, &store).unwrap(), ProgressStorageStatus::BackupFailed);
        assert_eq!(fs::read(&primary).unwrap(), original);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn rapid_atomic_writes_round_trip_without_temp_residue() {
        let tmp_dir = std::env::temp_dir().join("sp_test_atomic_writes_v1");
        let _ = fs::remove_dir_all(&tmp_dir);
        fs::create_dir_all(&tmp_dir).unwrap();

        let mut cfg = AppConfig::default();
        let mut store = ProgressStore::default();
        for i in 0..24u32 {
            cfg.window_opacity = 0.5 + (i as f32 * 0.02);
            save_config(&tmp_dir, &cfg).expect("atomic save_config");
            store.set_collected(&[format!("BC{:04}", i)], true, None);
            save_progress(&tmp_dir, &store).expect("atomic save_progress");
        }

        let loaded_cfg = load_config(&tmp_dir);
        let loaded_store = load_progress(&tmp_dir);
        assert_eq!(loaded_store.collected_ids.len(), 24);
        assert!((loaded_cfg.window_opacity - cfg.window_opacity).abs() < 1e-4);

        let leftover_tmps: Vec<_> = fs::read_dir(&tmp_dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().contains(".tmp."))
            .collect();
        assert!(leftover_tmps.is_empty(), "Unexpected temp files left behind: {:?}", leftover_tmps);
        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn theme_mode_and_accent_preset_persist_and_normalize_legacy_config() {
        let tmp_dir = std::env::temp_dir().join(format!("sp_test_theme_cfg_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp_dir);
        fs::create_dir_all(&tmp_dir).unwrap();

        // Legacy v2 config without themeMode / accentPreset must default cleanly to dark + cobalt
        let legacy = r#"{
            "configVersion": 2,
            "hotkeyToggle": "Alt+M",
            "hotkeySync": "Alt+S",
            "autoSyncViewport": true,
            "hideCollected": true,
            "alwaysOnTop": true,
            "windowOpacity": 0.96,
            "activePackDir": null,
            "onlineCacheMode": true,
            "hiddenItemIds": [],
            "expandedBounds": null
        }"#;
        fs::write(config_path(&tmp_dir), legacy).unwrap();
        let mut cfg = load_config(&tmp_dir);
        assert_eq!(cfg.theme_mode, "dark");
        assert_eq!(cfg.accent_preset, "cobalt");

        cfg.apply_patch(ConfigPatch {
            theme_mode: Some("light".to_string()),
            accent_preset: Some("amber".to_string()),
            ..Default::default()
        });
        save_config(&tmp_dir, &cfg).unwrap();
        let reloaded = load_config(&tmp_dir);
        assert_eq!(reloaded.theme_mode, "light");
        assert_eq!(reloaded.accent_preset, "amber");

        // Invalid values safely fall back to defaults
        let mut bad = reloaded.clone();
        bad.apply_patch(ConfigPatch {
            theme_mode: Some("neon_invalid".to_string()),
            accent_preset: Some("rainbow_invalid".to_string()),
            ..Default::default()
        });
        assert_eq!(bad.theme_mode, "dark");
        assert_eq!(bad.accent_preset, "cobalt");

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn hud_config_defaults_and_normalization_work_on_legacy_json() {
        let tmp_dir = std::env::temp_dir().join(format!("sp_test_hud_cfg_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp_dir);
        fs::create_dir_all(&tmp_dir).unwrap();

        let legacy = r#"{
            "configVersion": 2,
            "hotkeyToggle": "Alt+M",
            "hotkeySync": "Alt+S",
            "autoSyncViewport": true,
            "hideCollected": true,
            "alwaysOnTop": true,
            "windowOpacity": 0.96,
            "activePackDir": null,
            "onlineCacheMode": true,
            "hiddenItemIds": [],
            "expandedBounds": null
        }"#;
        fs::write(config_path(&tmp_dir), legacy).unwrap();
        let mut cfg = load_config(&tmp_dir);
        assert!(cfg.hud_enabled);
        assert!(!cfg.hud_always_show_dual_screen);
        assert_eq!(cfg.hud_radius_preset, "medium");
        assert_eq!(cfg.hud_max_items, 5);
        assert!(cfg.hud_hotkey_enabled);
        assert_eq!(cfg.hud_hotkey_modifier, "Alt");
        assert!(cfg.hud_bounds.is_none());
        assert_eq!(cfg.elevation_filter, "all");

        cfg.apply_patch(ConfigPatch {
            hud_radius_preset: Some("far".to_string()),
            hud_max_items: Some(99),
            hud_hotkey_modifier: Some("ctrl + alt".to_string()),
            hud_always_show_dual_screen: Some(true),
            elevation_filter: Some("elevated".to_string()),
            hud_bounds: Some(Some(WindowRect {
                x: 1200,
                y: 120,
                width: 300,
                height: 360,
            })),
            ..Default::default()
        });
        assert_eq!(cfg.hud_max_items, 5);
        assert_eq!(cfg.hud_hotkey_modifier, "Ctrl+Alt");
        assert_eq!(cfg.hud_radius_preset, "far");
        assert_eq!(cfg.elevation_filter, "elevated");
        save_config(&tmp_dir, &cfg).unwrap();

        let reloaded = load_config(&tmp_dir);
        assert!(reloaded.hud_always_show_dual_screen);
        assert_eq!(reloaded.hud_hotkey_modifier, "Ctrl+Alt");
        assert_eq!(reloaded.hud_bounds.as_ref().map(|r| r.width), Some(300));

        let mut clamped = reloaded.clone();
        clamped.apply_patch(ConfigPatch {
            hud_max_items: Some(0),
            hud_radius_preset: Some("bogus".to_string()),
            hud_hotkey_modifier: Some("Win+Alt".to_string()),
            elevation_filter: Some("invalid".to_string()),
            ..Default::default()
        });
        assert_eq!(clamped.hud_max_items, 1);
        assert_eq!(clamped.hud_radius_preset, "medium");
        assert_eq!(clamped.hud_hotkey_modifier, "Alt");
        assert_eq!(clamped.elevation_filter, "all");

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn load_config_and_progress_handle_utf8_bom() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "sp_storage_bom_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp_dir);
        fs::create_dir_all(&tmp_dir).unwrap();

        let cfg_bom = format!("\u{feff}{}", serde_json::to_string(&AppConfig {
            theme_mode: "light".to_string(),
            accent_preset: "emerald".to_string(),
            ..AppConfig::default()
        }).unwrap());
        fs::write(config_path(&tmp_dir), cfg_bom).unwrap();
        let loaded_cfg = load_config(&tmp_dir);
        assert_eq!(loaded_cfg.theme_mode, "light");
        assert_eq!(loaded_cfg.accent_preset, "emerald");

        let mut st = ProgressStore::default();
        st.set_collected(&["SF0006".to_string()], true, None);
        let prog_bom = format!("\u{feff}{}", serde_json::to_string(&st).unwrap());
        fs::write(progress_path(&tmp_dir), prog_bom).unwrap();
        let loaded_prog = load_progress(&tmp_dir);
        assert!(loaded_prog.collected_ids.contains("SF0006"));

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn v2_config_migrates_to_v3_radar_default_and_continuous_hud_radius() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "sp_test_v2_to_v3_cfg_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp_dir);
        fs::create_dir_all(&tmp_dir).unwrap();

        let v2_json = r#"{
            "configVersion": 2,
            "hotkeyToggle": "Alt+M",
            "hotkeySync": "Alt+S",
            "autoSyncViewport": true,
            "hideCollected": true,
            "alwaysOnTop": true,
            "windowOpacity": 0.96,
            "activePackDir": null,
            "onlineCacheMode": true,
            "hiddenItemIds": [],
            "expandedBounds": null,
            "hudRadiusPreset": "far"
        }"#;
        fs::write(config_path(&tmp_dir), v2_json).unwrap();

        let mut cfg = load_config(&tmp_dir);
        assert_eq!(cfg.config_version, CURRENT_CONFIG_VERSION);
        assert_eq!(cfg.collapse_mode, "radar");
        assert_eq!(cfg.hotkey_find_nearest, "Alt+N");
        assert!((cfg.hud_radius_frac - 0.52).abs() < 1e-4);
        assert_eq!(cfg.hud_deferred_mode, "hide");
        assert!(cfg.nav_auto_next);

        // User switching back to pill persists across reloads
        cfg.apply_patch(ConfigPatch {
            collapse_mode: Some("pill".to_string()),
            hud_radius_frac: Some(0.68),
            radar_rotate_with_heading: Some(true),
            radar_zoom: Some(1.4),
            radar_opacity: Some(0.82),
            ..Default::default()
        });
        assert_eq!(cfg.collapse_mode, "pill");
        assert!((cfg.hud_radius_frac - 0.68).abs() < 1e-4);
        assert_eq!(cfg.hud_radius_preset, "far");
        save_config(&tmp_dir, &cfg).unwrap();

        let reloaded = load_config(&tmp_dir);
        assert_eq!(reloaded.collapse_mode, "pill");
        assert!(reloaded.radar_rotate_with_heading);
        assert!((reloaded.hud_radius_frac - 0.68).abs() < 1e-4);
        assert!((reloaded.radar_zoom - 1.4).abs() < 1e-4);
        assert!((reloaded.radar_opacity - 0.82).abs() < 1e-4);

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn deferred_markers_round_trip_gucia_and_clear_on_collect() {
        let mut store = ProgressStore::default();
        store.set_deferred("SF0208", true, Some("缺前置"));
        store.set_deferred("RR0103", true, Some(""));
        assert_eq!(store.deferred.get("SF0208").map(String::as_str), Some("缺前置"));
        assert_eq!(store.deferred.get("RR0102").map(String::as_str), Some(""));

        let exported = store.export_gucia_json(&["SF0208".to_string(), "RR0102".to_string()]);
        let parsed: serde_json::Value = serde_json::from_str(&exported).unwrap();
        assert_eq!(parsed["SF0208"], false);
        assert_eq!(parsed["__deferred"]["SF0208"], "缺前置");
        assert_eq!(parsed["__deferred"]["RR0102"], "");

        let mut target = ProgressStore::default();
        target.import_gucia_json(&exported).unwrap();
        assert_eq!(target.deferred.get("SF0208").map(String::as_str), Some("缺前置"));
        assert_eq!(target.deferred.get("RR0102").map(String::as_str), Some(""));

        // Collecting a deferred marker automatically clears deferred status
        target.set_collected(&["SF0208".to_string()], true, Some("single"));
        assert!(target.collected_ids.contains("SF0208"));
        assert!(!target.deferred.contains_key("SF0208"));

        // Restoring snapshot restores deferred status cleanly
        target.restore_snapshot(0).unwrap();
        assert!(!target.collected_ids.contains("SF0208"));
        assert_eq!(target.deferred.get("SF0208").map(String::as_str), Some("缺前置"));
    }

    #[test]
    fn undo_collection_preserves_empty_reasons_aliases_and_later_edits() {
        let mut store = ProgressStore::default();
        store.set_collected(&["RR0103".into(), "SF0208".into()], true, None);
        store.undo_collection("RR0103", Some(""));
        assert!(store.collected_ids.contains("SF0208"));
        assert_eq!(store.deferred["RR0102"], "");
        store.set_deferred("RR0102", true, Some("新原因"));
        store.undo_collection("RR0103", Some("旧原因"));
        assert_eq!(store.deferred["RR0102"], "新原因");
        store.undo_collection("SF0208", Some("缺前置"));
        assert_eq!(store.deferred["SF0208"], "缺前置");
        assert!(store.collected_ids.is_empty());
    }

    #[test]
    fn seen_guide_ids_defaults_empty_dedups_and_persists() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "sp_test_seen_guide_ids_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp_dir);
        fs::create_dir_all(&tmp_dir).unwrap();

        // Existing v1.3.0 config without seenGuideIds loads as empty
        let legacy_json = r#"{
            "configVersion": 3,
            "hotkeyToggle": "Alt+M",
            "hotkeySync": "Alt+S",
            "autoSyncViewport": true,
            "hideCollected": true,
            "alwaysOnTop": true,
            "windowOpacity": 0.96,
            "activePackDir": null,
            "onlineCacheMode": true,
            "hiddenItemIds": [],
            "expandedBounds": null
        }"#;
        fs::write(config_path(&tmp_dir), legacy_json).unwrap();

        let mut cfg = load_config(&tmp_dir);
        assert!(cfg.seen_guide_ids.is_empty());

        cfg.apply_patch(ConfigPatch {
            seen_guide_ids: Some(vec![
                " v130_map_search ".to_string(),
                "".to_string(),
                "v130_marker_actions".to_string(),
                "v130_map_search".to_string(),
                "   ".to_string(),
            ]),
            ..Default::default()
        });
        assert_eq!(
            cfg.seen_guide_ids,
            vec!["v130_map_search".to_string(), "v130_marker_actions".to_string()]
        );

        save_config(&tmp_dir, &cfg).unwrap();
        let reloaded = load_config(&tmp_dir);
        assert_eq!(
            reloaded.seen_guide_ids,
            vec!["v130_map_search".to_string(), "v130_marker_actions".to_string()]
        );

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn minimap_calibration_completed_defaults_false_for_upgrades_and_persists() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "sp_test_minimap_calib_done_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp_dir);
        fs::create_dir_all(&tmp_dir).unwrap();

        // Even an older config that already saved a minimapRoiProfiles entry must default to false
        let legacy_json = r#"{
            "configVersion": 3,
            "hotkeyToggle": "Alt+M",
            "hotkeySync": "Alt+S",
            "autoSyncViewport": true,
            "hideCollected": true,
            "alwaysOnTop": true,
            "windowOpacity": 0.96,
            "activePackDir": null,
            "onlineCacheMode": true,
            "hiddenItemIds": [],
            "expandedBounds": null,
            "minimapRoiProfiles": {
                "21:9": {
                    "cxRatio": 0.20,
                    "cyRatio": 0.13,
                    "rRatio": 0.07,
                    "manual": true,
                    "refResolution": "3440x1440"
                }
            }
        }"#;
        fs::write(config_path(&tmp_dir), legacy_json).unwrap();

        let mut cfg = load_config(&tmp_dir);
        assert!(!cfg.minimap_calibration_completed);
        assert!(cfg.minimap_roi_profiles.contains_key("21:9"));

        cfg.apply_patch(ConfigPatch {
            minimap_calibration_completed: Some(true),
            ..Default::default()
        });
        assert!(cfg.minimap_calibration_completed);

        save_config(&tmp_dir, &cfg).unwrap();
        let reloaded = load_config(&tmp_dir);
        assert!(reloaded.minimap_calibration_completed);

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn v131_locale_quick_peek_and_custom_presets_sanitize_and_persist() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "sp_test_v131_config_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp_dir);
        fs::create_dir_all(&tmp_dir).unwrap();

        let mut cfg = AppConfig::default();
        assert_eq!(cfg.locale, "auto");
        assert_eq!(cfg.hotkey_quick_peek, "Alt+Q");
        assert_eq!(cfg.quick_peek_mode, "hold");
        assert!(!cfg.only_with_password);
        assert!(!cfg.quick_filter_collapsed);

        let mut many_presets = Vec::new();
        for i in 0..12 {
            many_presets.push(CustomFilterPreset {
                id: format!("p_{}", i),
                name: format!("方案 {}", i),
                hidden_item_ids: vec!["gather_whitesand".to_string(), "gather_whitesand".to_string()],
                elevation_filter: if i == 0 { "elevated".to_string() } else { "bogus".to_string() },
                only_with_password: i % 2 == 0,
            });
        }
        many_presets.push(CustomFilterPreset {
            id: "   ".to_string(),
            name: "空ID".to_string(),
            hidden_item_ids: vec![],
            elevation_filter: "all".to_string(),
            only_with_password: false,
        });

        cfg.apply_patch(ConfigPatch {
            locale: Some("zh_tw".to_string()),
            hotkey_quick_peek: Some("Alt+V".to_string()),
            quick_peek_mode: Some("toggle".to_string()),
            only_with_password: Some(true),
            only_deferred: Some(true),
            quick_filter_collapsed: Some(true),
            custom_filter_presets: Some(many_presets),
            ..Default::default()
        });

        assert_eq!(cfg.locale, "zh-TW");
        assert_eq!(cfg.quick_peek_mode, "toggle");
        assert_eq!(serde_json::to_value(&cfg).unwrap()["onlyDeferred"], true);
        assert_eq!(cfg.custom_filter_presets.len(), MAX_CUSTOM_FILTER_PRESETS);
        assert_eq!(cfg.custom_filter_presets[0].elevation_filter, "elevated");
        assert_eq!(cfg.custom_filter_presets[0].hidden_item_ids, vec!["gather_whitesand".to_string()]);
        assert_eq!(cfg.custom_filter_presets[1].elevation_filter, "all");

        save_config(&tmp_dir, &cfg).unwrap();
        let reloaded = load_config(&tmp_dir);
        assert_eq!(reloaded.locale, "zh-TW");
        assert_eq!(reloaded.hotkey_quick_peek, "Alt+V");
        assert_eq!(reloaded.quick_peek_mode, "toggle");
        assert!(reloaded.only_with_password);
        assert!(!reloaded.only_deferred);
        assert!(reloaded.quick_filter_collapsed);
        assert_eq!(reloaded.custom_filter_presets.len(), MAX_CUSTOM_FILTER_PRESETS);

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn ui_scale_defaults_clamps_and_persists_cleanly() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "sp_ui_scale_test_{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = fs::create_dir_all(&tmp_dir);

        let mut cfg = AppConfig::default();
        assert!((cfg.ui_scale - 1.0).abs() < 1e-6);

        cfg.apply_patch(ConfigPatch {
            ui_scale: Some(0.2),
            ..Default::default()
        });
        assert!((cfg.ui_scale - 0.5).abs() < 1e-6);

        cfg.apply_patch(ConfigPatch {
            ui_scale: Some(2.4),
            ..Default::default()
        });
        assert!((cfg.ui_scale - 1.5).abs() < 1e-6);

        cfg.apply_patch(ConfigPatch {
            ui_scale: Some(f32::NAN),
            ..Default::default()
        });
        assert!((cfg.ui_scale - 1.0).abs() < 1e-6);

        cfg.apply_patch(ConfigPatch {
            ui_scale: Some(1.25),
            ..Default::default()
        });
        save_config(&tmp_dir, &cfg).unwrap();
        let reloaded = load_config(&tmp_dir);
        assert!((reloaded.ui_scale - 1.25).abs() < 1e-6);

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn last_seen_app_version_patch_sanitizes_and_persists() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "sp_last_seen_ver_test_{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = fs::create_dir_all(&tmp_dir);

        let mut cfg = AppConfig::default();
        assert_eq!(cfg.last_seen_app_version, None);

        cfg.apply_patch(ConfigPatch {
            last_seen_app_version: Some(Some("  v1.4.0  ".to_string())),
            ..Default::default()
        });
        assert_eq!(cfg.last_seen_app_version.as_deref(), Some("1.4.0"));

        save_config(&tmp_dir, &cfg).unwrap();
        let reloaded = load_config(&tmp_dir);
        assert_eq!(reloaded.last_seen_app_version.as_deref(), Some("1.4.0"));

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn minigame_coffee_stage_and_key_config_migration_and_roundtrip() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "sp_coffee_cfg_mig_test_{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = fs::create_dir_all(&tmp_dir);

        // Legacy v3 config missing all new Coffee fields must deserialize with safe enabled defaults
        let legacy_json = r#"{
            "configVersion": 3,
            "hotkeyToggle": "Alt+M",
            "hotkeySync": "Alt+S",
            "autoSyncViewport": true,
            "hideCollected": true,
            "alwaysOnTop": true,
            "windowOpacity": 0.96,
            "onlineCacheMode": true,
            "minigameSelected": "coffee",
            "minigameMode": "autoExecute",
            "minigameAutoRiskAccepted": true,
            "coffeeQteLeadMs": 32
        }"#;
        fs::write(tmp_dir.join("config.json"), legacy_json).unwrap();
        let mut cfg = load_config(&tmp_dir);
        assert_eq!(cfg.coffee_action_key, "Space");
        assert!(cfg.coffee_auto_select);
        assert!(cfg.coffee_auto_heat);
        assert!(cfg.coffee_auto_froth);

        // Patch normalization & persistence roundtrip
        cfg.apply_patch(ConfigPatch {
            coffee_action_key: Some(" f ".to_string()),
            coffee_auto_select: Some(false),
            coffee_auto_heat: Some(true),
            coffee_auto_froth: Some(false),
            ..Default::default()
        });
        assert_eq!(cfg.coffee_action_key, "F");
        assert!(!cfg.coffee_auto_select);
        assert!(cfg.coffee_auto_heat);
        assert!(!cfg.coffee_auto_froth);

        save_config(&tmp_dir, &cfg).unwrap();
        let reloaded = load_config(&tmp_dir);
        assert_eq!(reloaded.coffee_action_key, "F");
        assert!(!reloaded.coffee_auto_select);
        assert!(reloaded.coffee_auto_heat);
        assert!(!reloaded.coffee_auto_froth);

        // Invalid key falls back cleanly to Space
        cfg.apply_patch(ConfigPatch {
            coffee_action_key: Some("Ctrl+Alt+Del".to_string()),
            ..Default::default()
        });
        assert_eq!(cfg.coffee_action_key, "Space");

        let _ = fs::remove_dir_all(&tmp_dir);
    }
}
