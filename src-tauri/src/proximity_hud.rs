use crate::navigation::{format_distance_meters, NavigationStatePayload};
use crate::pack_loader::{point_in_polygon, MarkerRecord, PackData};
use crate::storage::{
    normalize_elevation_filter, normalize_hud_deferred_mode, normalize_hud_hotkey_modifier,
    normalize_hud_radius_frac, normalize_hud_radius_preset, AppConfig, ProgressStore,
    VALID_ELEVATION_LEVELS,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::OnceLock;

/// Empirically calibrated inner minimap radius in surface `map.webp` pixels (`1.36 * 80.0`).
pub const SURFACE_MINIMAP_R_PX: f64 = 108.8;
/// Empirically calibrated inner minimap radius in underground `floor_*.webp` pixels (`0.70 * 80.0`).
pub const INDOOR_MINIMAP_R_PX: f64 = 56.0;

pub const DEADZONE_ENTER_FRAC: f64 = 0.042;
pub const DEADZONE_EXIT_FRAC: f64 = 0.060;
pub const UNDO_TTL_MS: u64 = 5_000;
pub const DEMOTE_TTL_MS: u64 = 30_000;
pub const ELEVATION_MOMENTUM_TTL_MS: u64 = 90_000;
pub const DIRECTION_EMA_ALPHA: f64 = 0.35;
pub const SECTOR_HYSTERESIS_DEG: f64 = 5.0;
pub const DIRECTION_EMIT_DELTA_DEG: f64 = 3.0;

pub const HUD_DEFAULT_WIDTH: u32 = 268;
pub const HUD_DEFAULT_MAX_HEIGHT: u32 = 320;
pub const HUD_MIN_WIDTH: u32 = 236;
pub const HUD_MAX_WIDTH: u32 = 440;
pub const HUD_MIN_HEIGHT: u32 = 110;
pub const HUD_MAX_HEIGHT: u32 = 540;

const BUILTIN_ELEVATION_META_JSON: &str = include_str!("../../src/data/elevationMeta.json");

#[derive(Debug, Clone, Deserialize)]
struct RawElevationEntry {
    l: String,
    #[serde(default)]
    t: Option<String>,
}

fn builtin_elevation_meta() -> &'static HashMap<String, RawElevationEntry> {
    static META: OnceLock<HashMap<String, RawElevationEntry>> = OnceLock::new();
    META.get_or_init(|| {
        serde_json::from_str::<HashMap<String, RawElevationEntry>>(BUILTIN_ELEVATION_META_JSON)
            .unwrap_or_default()
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedElevation {
    pub level: String,
    pub short_label: String,
    pub detail_tag: String,
}

pub fn elevation_short_label(level: &str) -> &'static str {
    match level {
        "air" => "空中",
        "high" => "高处",
        "indoor" => "室内",
        "ground" => "平层",
        "low" => "低处",
        _ => "存疑",
    }
}

pub fn default_elevation_detail_tag(level: &str, is_sewer: bool) -> &'static str {
    match level {
        "air" => {
            if is_sewer {
                "高空悬吊"
            } else {
                "半空悬空"
            }
        }
        "high" => {
            if is_sewer {
                "上层平台"
            } else {
                "高处露天"
            }
        }
        "indoor" => {
            if is_sewer {
                "独立密室"
            } else {
                "建筑室内"
            }
        }
        "ground" => {
            if is_sewer {
                "本层平地"
            } else {
                "街面平层"
            }
        }
        "low" => {
            if is_sewer {
                "下层水渠"
            } else {
                "低处下沉"
            }
        }
        _ => "高度待核实",
    }
}

/// Zero-allocation elevation level lookup for hot filter paths (routes / HUD scanning).
#[inline]
pub fn resolve_marker_elevation_level<'a>(
    marker: &MarkerRecord,
    overrides: &'a BTreeMap<String, String>,
) -> &'a str {
    if let Some(ov) = overrides.get(&marker.id) {
        if VALID_ELEVATION_LEVELS.contains(&ov.as_str()) {
            return ov.as_str();
        }
    }
    if let Some(b) = builtin_elevation_meta().get(&marker.id) {
        if VALID_ELEVATION_LEVELS.contains(&b.l.as_str()) {
            return b.l.as_str();
        }
    }
    if marker.item_id == "chest_sky" {
        return "air";
    }
    "unknown"
}

pub fn resolve_marker_elevation(
    marker: &MarkerRecord,
    overrides: &BTreeMap<String, String>,
) -> ResolvedElevation {
    let is_sewer = marker.indoor.is_some();
    let builtin = builtin_elevation_meta().get(&marker.id);

    if let Some(ov) = overrides.get(&marker.id) {
        if VALID_ELEVATION_LEVELS.contains(&ov.as_str()) {
            let detail_tag = builtin
                .filter(|b| b.l == *ov)
                .and_then(|b| b.t.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| default_elevation_detail_tag(ov, is_sewer))
                .to_string();
            return ResolvedElevation {
                level: ov.clone(),
                short_label: elevation_short_label(ov).to_string(),
                detail_tag,
            };
        }
    }

    if let Some(b) = builtin {
        if VALID_ELEVATION_LEVELS.contains(&b.l.as_str()) {
            let detail_tag = b
                .t
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| default_elevation_detail_tag(&b.l, is_sewer))
                .to_string();
            return ResolvedElevation {
                level: b.l.clone(),
                short_label: elevation_short_label(&b.l).to_string(),
                detail_tag,
            };
        }
    }

    if marker.item_id == "chest_sky" {
        return ResolvedElevation {
            level: "air".to_string(),
            short_label: "空中".to_string(),
            detail_tag: "半空气球".to_string(),
        };
    }

    ResolvedElevation {
        level: "unknown".to_string(),
        short_label: "存疑".to_string(),
        detail_tag: "新增未标·待核实".to_string(),
    }
}

pub fn matches_item_filter(
    config: &AppConfig,
    marker: &MarkerRecord,
    is_deferred: bool,
    hidden: bool,
) -> bool {
    if config.only_deferred {
        return is_deferred;
    }
    !hidden && (!config.only_with_password || !marker.passwords.is_empty())
}

pub fn matches_elevation_filter(level: &str, filter: &str) -> bool {
    match filter {
        "all" | "" => true,
        "elevated" => level == "air" || level == "high",
        other => level == other,
    }
}

pub fn radius_frac_for_preset(preset: &str) -> f64 {
    match preset {
        "near" => 0.24,
        "far" => 0.52,
        _ => 0.36,
    }
}

/// Wraps an angle in degrees into `(-180.0, 180.0]`.
#[inline]
pub fn wrap_signed_180(deg: f64) -> f64 {
    let mut a = (deg + 180.0).rem_euclid(360.0) - 180.0;
    if a <= -180.0 {
        a += 360.0;
    }
    a
}

/// World bearing from player to marker in degrees clockwise from map North (`+lat`).
/// - North (`+lat`): `0°`, East (`+lng`): `90°`, South (`-lat`): `180°`, West (`-lng`): `270°`.
#[inline]
pub fn compute_world_bearing_deg(
    player_lat: f64,
    player_lng: f64,
    marker_lat: f64,
    marker_lng: f64,
) -> f64 {
    let d_north = marker_lat - player_lat;
    let d_east = marker_lng - player_lng;
    d_east.atan2(d_north).to_degrees().rem_euclid(360.0)
}

/// Relative bearing from player's current facing heading (`0°` = straight ahead, `+90°` = right, `-90°` = left).
#[inline]
pub fn compute_relative_angle_deg(bearing_deg: f64, player_heading_deg: f64) -> f64 {
    wrap_signed_180(bearing_deg - player_heading_deg)
}

const SECTOR_CENTERS: [f64; 8] = [0.0, 45.0, 90.0, 135.0, 180.0, -135.0, -90.0, -45.0];
const SECTOR_LABELS: [&str; 8] = ["正前", "右前", "正右", "右后", "正后", "左后", "正左", "左前"];

pub fn sector_index_with_hysteresis(rel_deg: f64, prev_sector: Option<u8>) -> u8 {
    let norm = wrap_signed_180(rel_deg);
    if let Some(prev) = prev_sector {
        let idx = (prev as usize).min(7);
        let diff = wrap_signed_180(norm - SECTOR_CENTERS[idx]).abs();
        if diff <= 22.5 + SECTOR_HYSTERESIS_DEG {
            return idx as u8;
        }
    }
    let shifted = (norm.rem_euclid(360.0) + 22.5).rem_euclid(360.0);
    ((shifted / 45.0).floor() as usize % 8) as u8
}

#[inline]
pub fn sector_label(idx: u8) -> &'static str {
    SECTOR_LABELS[(idx as usize).min(7)]
}

pub fn distance_tier_label(r_frac: f64, in_room: bool, deadzone: bool) -> &'static str {
    if in_room {
        "室内附近"
    } else if deadzone || r_frac <= 0.06 {
        "就在附近"
    } else if r_frac <= 0.16 {
        "极近"
    } else if r_frac <= 0.30 {
        "很近"
    } else {
        "附近"
    }
}

pub fn distance_tier_key(r_frac: f64, in_room: bool, deadzone: bool) -> &'static str {
    if in_room {
        "in_room"
    } else if deadzone || r_frac <= 0.06 {
        "right_here"
    } else if r_frac <= 0.16 {
        "very_close"
    } else if r_frac <= 0.30 {
        "close"
    } else {
        "nearby"
    }
}

pub fn format_hud_marker_name(marker: &MarkerRecord) -> String {
    let raw_name = marker.name.trim();
    let suffix = format!("-{}", marker.resolved_region.trim());
    let base = if !marker.resolved_region.trim().is_empty() && raw_name.ends_with(&suffix) {
        let stripped = raw_name[..raw_name.len() - suffix.len()].trim();
        if stripped.is_empty() {
            raw_name
        } else {
            stripped
        }
    } else {
        raw_name
    };

    if let Some(title) = marker.title.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        if !base.contains(title) {
            return format!("{} · {}", base, title);
        }
    }
    base.to_string()
}

fn clean_clause(text: &str) -> String {
    let trimmed = text
        .trim()
        .trim_end_matches(&['。', '！', '!', '；', ';', '，', ','][..])
        .trim();
    if let Some(pos) = trimmed.find("(=・") {
        trimmed[..pos].trim().to_string()
    } else {
        trimmed.to_string()
    }
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let taken: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{}…", taken)
    } else {
        taken
    }
}

pub fn extract_warning_text(marker: &MarkerRecord) -> Option<String> {
    if let Some(rn) = marker
        .reward_note
        .as_deref()
        .map(clean_clause)
        .filter(|s| !s.is_empty())
    {
        return Some(truncate_chars(&rn, 46));
    }

    const TIME_OR_PREREQ_KWS: &[&str] = &[
        "凌晨",
        "早晨",
        "清晨",
        "早上",
        "夜晚",
        "夜间",
        "晚上",
        "白天",
        "黄昏",
        "傍晚",
        "午夜",
        "游戏时间",
        "调整时间",
        "调至",
        "调到",
        "时钟",
        "需先",
        "先关闭",
        "先清理",
        "先调查",
        "先完成",
        "前置",
    ];

    for source in [marker.note.as_deref(), marker.objective.as_deref()]
        .into_iter()
        .flatten()
    {
        for clause in source.split(['。', '\n', '；', ';']) {
            let c = clean_clause(clause);
            if c.is_empty() {
                continue;
            }
            if TIME_OR_PREREQ_KWS.iter().any(|kw| c.contains(kw)) {
                return Some(truncate_chars(&c, 46));
            }
        }
    }
    None
}

pub fn extract_note_excerpt(
    marker: &MarkerRecord,
    user_note: Option<&str>,
    warning_text: Option<&str>,
) -> Option<String> {
    let raw = user_note
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| marker.note.as_deref().map(str::trim).filter(|s| !s.is_empty()))
        .or_else(|| {
            marker
                .objective
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
        })?;
    let cleaned = clean_clause(raw);
    if cleaned.is_empty() {
        return None;
    }
    if let Some(warn) = warning_text {
        if cleaned == warn {
            return None;
        }
    }
    Some(truncate_chars(&cleaned, 96))
}

#[derive(Debug, Clone)]
pub struct HudPoseInput {
    pub target_kind: String,
    pub scene_id: Option<String>,
    pub floor_id: Option<String>,
    pub lat: f64,
    pub lng: f64,
    pub heading_deg: f64,
    pub in_room: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProximityHudPinnedItem {
    pub marker_id: String,
    pub slot_index: Option<usize>,
    pub in_proximity: bool,
    pub item_id: String,
    pub name: String,
    pub region: String,
    pub elevation_level: String,
    pub elevation_short_label: String,
    pub stage: String,
    pub stage_label: String,
    pub stage_subtext: Option<String>,
    pub rel_deg: f64,
    #[serde(default)]
    pub sector_idx: Option<u8>,
    pub dir_label: String,
    #[serde(default)]
    pub distance_meters: Option<u32>,
    pub distance_text: String,
    pub show_arrow: bool,
    pub passwords: Vec<String>,
    #[serde(default)]
    pub floor_label: Option<String>,
    #[serde(default)]
    pub entry_id: Option<String>,
    #[serde(default)]
    pub entry_scene_name: Option<String>,
    #[serde(default)]
    pub image: Option<String>,
    #[serde(default)]
    pub note_excerpt: Option<String>,
    #[serde(default)]
    pub warning_text: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProximityHudItem {
    pub id: String,
    pub slot_index: usize,
    pub item_id: String,
    pub name: String,
    pub region: String,
    pub elevation_level: String,
    pub elevation_short_label: String,
    pub elevation_detail_tag: String,
    pub rel_deg: f64,
    #[serde(default)]
    pub sector_idx: Option<u8>,
    pub dir_label: String,
    #[serde(default)]
    pub distance_tier_key: String,
    pub distance_tier: String,
    pub show_arrow: bool,
    pub deadzone: bool,
    pub in_room: bool,
    pub passwords: Vec<String>,
    pub warning_text: Option<String>,
    pub note_excerpt: Option<String>,
    pub image: Option<String>,
    pub is_demoted: bool,
    #[serde(default)]
    pub is_deferred: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuickPeekPayload {
    pub visible: bool,
    /// `"pinned_sewer_entry"` | `"pinned_marker"` | `"nearby_marker"` | `"empty"`
    pub source_kind: String,
    pub marker_id: Option<String>,
    pub item_id: Option<String>,
    pub name: String,
    pub region: String,
    pub elevation_level: String,
    pub stage: String,
    pub floor_label: Option<String>,
    pub distance_meters: Option<u32>,
    pub distance_tier_key: Option<String>,
    pub distance_text: String,
    pub passwords: Vec<String>,
    pub warning_text: Option<String>,
    pub note_excerpt: Option<String>,
    pub image: Option<String>,
    pub entry_id: Option<String>,
    pub entry_scene_name: Option<String>,
    /// `"hold"` | `"toggle"`
    pub mode: String,
    pub hotkey_label: String,
}

impl Default for QuickPeekPayload {
    fn default() -> Self {
        Self {
            visible: false,
            source_kind: "empty".to_string(),
            marker_id: None,
            item_id: None,
            name: String::new(),
            region: String::new(),
            elevation_level: "ground".to_string(),
            stage: "direct".to_string(),
            floor_label: None,
            distance_meters: None,
            distance_tier_key: None,
            distance_text: String::new(),
            passwords: Vec::new(),
            warning_text: None,
            note_excerpt: None,
            image: None,
            entry_id: None,
            entry_scene_name: None,
            mode: "hold".to_string(),
            hotkey_label: "Alt+Q".to_string(),
        }
    }
}

/// Builds the instant guide-photo preview payload from the latest HUD snapshot:
/// 1. Pinned target in `to_sewer_entry` stage -> nearest sewer entry photo.
/// 2. Pinned target with its own guide screenshot -> pinned target photo.
/// 3. First nearby HUD item that has a guide screenshot -> that nearby item photo.
/// 4. Fallback to pinned target or first nearby item even without photo (passwords/notes card).
/// 5. Empty hint when no tracked or nearby targets exist.
pub fn build_quick_peek_payload(
    snapshot: &ProximityHudPayload,
    mode: &str,
    hotkey_label: &str,
    visible: bool,
) -> QuickPeekPayload {
    let clean_mode = if mode.eq_ignore_ascii_case("toggle") {
        "toggle".to_string()
    } else {
        "hold".to_string()
    };
    let hk = hotkey_label.to_string();

    let from_pinned = |p: &ProximityHudPinnedItem, source_kind: &str| QuickPeekPayload {
        visible,
        source_kind: source_kind.to_string(),
        marker_id: Some(p.marker_id.clone()),
        item_id: Some(p.item_id.clone()),
        name: p.name.clone(),
        region: p.region.clone(),
        elevation_level: p.elevation_level.clone(),
        stage: p.stage.clone(),
        floor_label: p.floor_label.clone(),
        distance_meters: p.distance_meters,
        distance_tier_key: None,
        distance_text: p.distance_text.clone(),
        passwords: p.passwords.clone(),
        warning_text: p.warning_text.clone(),
        note_excerpt: p.note_excerpt.clone(),
        image: p.image.clone(),
        entry_id: p.entry_id.clone(),
        entry_scene_name: p.entry_scene_name.clone(),
        mode: clean_mode.clone(),
        hotkey_label: hk.clone(),
    };

    let from_nearby = |it: &ProximityHudItem| QuickPeekPayload {
        visible,
        source_kind: "nearby_marker".to_string(),
        marker_id: Some(it.id.clone()),
        item_id: Some(it.item_id.clone()),
        name: it.name.clone(),
        region: it.region.clone(),
        elevation_level: it.elevation_level.clone(),
        stage: "direct".to_string(),
        floor_label: None,
        distance_meters: None,
        distance_tier_key: Some(it.distance_tier_key.clone()),
        distance_text: it.distance_tier.clone(),
        passwords: it.passwords.clone(),
        warning_text: it.warning_text.clone(),
        note_excerpt: it.note_excerpt.clone(),
        image: it.image.clone(),
        entry_id: None,
        entry_scene_name: None,
        mode: clean_mode.clone(),
        hotkey_label: hk.clone(),
    };

    if let Some(p) = &snapshot.pinned {
        if p.stage == "to_sewer_entry" {
            return from_pinned(p, "pinned_sewer_entry");
        }
        if p.image.as_deref().map(|s| !s.trim().is_empty()).unwrap_or(false) {
            return from_pinned(p, "pinned_marker");
        }
    }

    if let Some(it) = snapshot
        .items
        .iter()
        .find(|x| x.image.as_deref().map(|s| !s.trim().is_empty()).unwrap_or(false))
    {
        return from_nearby(it);
    }

    if let Some(p) = &snapshot.pinned {
        return from_pinned(p, "pinned_marker");
    }

    if let Some(it) = snapshot.items.first() {
        return from_nearby(it);
    }

    QuickPeekPayload {
        visible,
        source_kind: "empty".to_string(),
        mode: clean_mode,
        hotkey_label: hk,
        ..QuickPeekPayload::default()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProximityHudUndo {
    pub marker_id: String,
    #[serde(default)]
    pub item_id: String,
    pub name: String,
    pub elevation_level: String,
    pub elevation_short_label: String,
    pub expires_at_ms: u64,
    pub remaining_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProximityHudRouteInfo {
    pub mode: String,
    pub total_stops: usize,
    pub remaining_stops: usize,
    pub completed_stops: usize,
    pub remaining_crystals: u32,
    pub meters: u32,
    #[serde(default)]
    pub next_stop_name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProximityHudPayload {
    pub visible: bool,
    pub in_room: bool,
    pub region_label: String,
    pub hotkey_enabled: bool,
    pub hotkey_modifier: String,
    #[serde(default)]
    pub hotkey_conflict_slots: Vec<usize>,
    #[serde(default)]
    pub undo_hotkey_conflict: bool,
    #[serde(default)]
    pub route: Option<ProximityHudRouteInfo>,
    #[serde(default)]
    pub pinned: Option<ProximityHudPinnedItem>,
    pub items: Vec<ProximityHudItem>,
    pub undo: Option<ProximityHudUndo>,
    pub updated_at_ms: u64,
}

impl Default for ProximityHudPayload {
    fn default() -> Self {
        Self {
            visible: false,
            in_room: false,
            region_label: String::new(),
            hotkey_enabled: true,
            hotkey_modifier: "Alt".to_string(),
            hotkey_conflict_slots: Vec::new(),
            undo_hotkey_conflict: false,
            route: None,
            pinned: None,
            items: Vec::new(),
            undo: None,
            updated_at_ms: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HudGeometry {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub max_height: u32,
    pub visible_height: u32,
    pub avoided_minimap: bool,
}

#[derive(Debug, Clone)]
struct MarkerMotionState {
    deadzone: bool,
    smoothed_rel_deg: f64,
    sector_idx: u8,
    last_seen_ms: u64,
}

#[derive(Debug, Clone)]
struct QuickUndoEntry {
    marker_id: String,
    deferred_reason: Option<String>,
    item_id: String,
    name: String,
    elevation_level: String,
    elevation_short_label: String,
    expires_at_ms: u64,
}

#[derive(Debug, Clone)]
struct PrecomputedHudMeta {
    display_name: String,
    warning_text: Option<String>,
    builtin_elevation: ResolvedElevation,
}

pub struct ProximityEngine {
    motion_states: HashMap<String, MarkerMotionState>,
    pinned_motion: Option<(String, MarkerMotionState)>,
    last_displayed_ids: HashSet<String>,
    last_marked: Option<QuickUndoEntry>,
    demoted_ids: HashMap<String, u64>,
    last_marked_elevation: Option<(String, u64)>,
    last_hotkey_conflict_slots: Vec<usize>,
    last_undo_hotkey_conflict: bool,
    last_emitted: Option<ProximityHudPayload>,
    current_snapshot: ProximityHudPayload,
    cached_pack_key: (u64, usize),
    cached_hud_meta: Vec<PrecomputedHudMeta>,
}

impl Default for ProximityEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl ProximityEngine {
    pub fn new() -> Self {
        Self {
            motion_states: HashMap::new(),
            pinned_motion: None,
            last_displayed_ids: HashSet::new(),
            last_marked: None,
            demoted_ids: HashMap::new(),
            last_marked_elevation: None,
            last_hotkey_conflict_slots: Vec::new(),
            last_undo_hotkey_conflict: false,
            last_emitted: None,
            current_snapshot: ProximityHudPayload::default(),
            cached_pack_key: (0, 0),
            cached_hud_meta: Vec::new(),
        }
    }

    fn ensure_meta_cache(&mut self, pack: &PackData) {
        let pack_tag = if pack.runtime_index.generation != 0 {
            pack.runtime_index.generation
        } else {
            pack as *const PackData as u64
        };
        let key = (pack_tag, pack.markers.len());
        if self.cached_pack_key == key && self.cached_hud_meta.len() == pack.markers.len() {
            return;
        }
        let empty_overrides = BTreeMap::new();
        self.cached_hud_meta = pack
            .markers
            .iter()
            .map(|m| PrecomputedHudMeta {
                display_name: format_hud_marker_name(m),
                warning_text: extract_warning_text(m),
                builtin_elevation: resolve_marker_elevation(m, &empty_overrides),
            })
            .collect();
        self.cached_pack_key = key;
    }

    pub fn current_snapshot(&self) -> ProximityHudPayload {
        self.current_snapshot.clone()
    }

    pub fn active_slot_count(&self) -> usize {
        let pin_slot = self
            .current_snapshot
            .pinned
            .as_ref()
            .and_then(|p| p.slot_index)
            .map(|_| 1)
            .unwrap_or(0);
        pin_slot + self.current_snapshot.items.len()
    }

    pub fn apply_hotkey_conflicts(&mut self, failed_slots: Vec<usize>, undo_conflict: bool) -> bool {
        let active = self.current_snapshot.visible && self.current_snapshot.hotkey_enabled;
        let slot_count = self.active_slot_count();
        let next_slots: Vec<usize> = if active {
            failed_slots.into_iter().filter(|&i| i < slot_count).collect()
        } else {
            Vec::new()
        };
        let next_undo = active && self.current_snapshot.undo.is_some() && undo_conflict;
        if self.last_hotkey_conflict_slots == next_slots
            && self.last_undo_hotkey_conflict == next_undo
            && self.current_snapshot.hotkey_conflict_slots == next_slots
            && self.current_snapshot.undo_hotkey_conflict == next_undo
        {
            return false;
        }
        self.last_hotkey_conflict_slots = next_slots.clone();
        self.last_undo_hotkey_conflict = next_undo;
        self.current_snapshot.hotkey_conflict_slots = next_slots;
        self.current_snapshot.undo_hotkey_conflict = next_undo;
        let changed = match &self.last_emitted {
            None => true,
            Some(prev) => payloads_differ(prev, &self.current_snapshot),
        };
        if changed {
            self.last_emitted = Some(self.current_snapshot.clone());
        }
        changed
    }

    pub fn slot_marker_id(&self, slot_index: usize) -> Option<String> {
        if let Some(pin) = &self.current_snapshot.pinned {
            if pin.slot_index == Some(slot_index) {
                return Some(pin.marker_id.clone());
            }
        }
        self.current_snapshot
            .items
            .iter()
            .find(|it| it.slot_index == slot_index)
            .map(|it| it.id.clone())
    }

    pub fn has_active_undo(&self, now_ms: u64) -> bool {
        self.last_marked
            .as_ref()
            .map(|u| now_ms < u.expires_at_ms)
            .unwrap_or(false)
    }

    pub fn record_quick_mark(
        &mut self,
        marker: &MarkerRecord,
        elevation_level: &str,
        elevation_short_label: &str,
        now_ms: u64,
    ) {
        self.record_quick_mark_with_reason(marker, elevation_level, elevation_short_label, now_ms, None);
    }

    pub(crate) fn record_quick_mark_with_reason(
        &mut self,
        marker: &MarkerRecord,
        elevation_level: &str,
        elevation_short_label: &str,
        now_ms: u64,
        deferred_reason: Option<String>,
    ) {
        self.demoted_ids.remove(&marker.id);
        self.last_marked_elevation = Some((elevation_level.to_string(), now_ms));
        self.last_marked = Some(QuickUndoEntry {
            marker_id: marker.id.clone(),
            deferred_reason,
            item_id: marker.item_id.clone(),
            name: format_hud_marker_name(marker),
            elevation_level: elevation_level.to_string(),
            elevation_short_label: elevation_short_label.to_string(),
            expires_at_ms: now_ms.saturating_add(UNDO_TTL_MS),
        });
    }

    pub fn consume_quick_undo(&mut self, now_ms: u64) -> Option<String> {
        self.consume_quick_undo_with_reason(now_ms).map(|(id, _)| id)
    }

    pub(crate) fn consume_quick_undo_with_reason(&mut self, now_ms: u64) -> Option<(String, Option<String>)> {
        let entry = self.last_marked.take()?;
        if now_ms >= entry.expires_at_ms {
            return None;
        }
        self.demoted_ids
            .insert(entry.marker_id.clone(), now_ms.saturating_add(DEMOTE_TTL_MS));
        Some((entry.marker_id, entry.deferred_reason))
    }

    fn purge_expired(&mut self, now_ms: u64) {
        if let Some(u) = &self.last_marked {
            if now_ms >= u.expires_at_ms {
                self.last_marked = None;
            }
        }
        self.demoted_ids.retain(|_, &mut exp| now_ms < exp);
        if let Some((_, ts)) = &self.last_marked_elevation {
            if now_ms.saturating_sub(*ts) > ELEVATION_MOMENTUM_TTL_MS {
                self.last_marked_elevation = None;
            }
        }
        self.motion_states
            .retain(|_, st| now_ms.saturating_sub(st.last_seen_ms) <= 60_000);
        if self
            .pinned_motion
            .as_ref()
            .is_some_and(|(_, st)| now_ms.saturating_sub(st.last_seen_ms) > 60_000)
        {
            self.pinned_motion = None;
        }
    }

    pub fn evaluate_hidden(
        &mut self,
        config: &AppConfig,
        now_ms: u64,
    ) -> (ProximityHudPayload, bool) {
        self.purge_expired(now_ms);
        self.last_displayed_ids.clear();
        self.last_hotkey_conflict_slots.clear();
        self.last_undo_hotkey_conflict = false;
        let next = ProximityHudPayload {
            visible: false,
            in_room: false,
            region_label: String::new(),
            hotkey_enabled: config.hud_hotkey_enabled,
            hotkey_modifier: normalize_hud_hotkey_modifier(&config.hud_hotkey_modifier),
            hotkey_conflict_slots: Vec::new(),
            undo_hotkey_conflict: false,
            route: None,
            pinned: None,
            items: Vec::new(),
            undo: None,
            updated_at_ms: now_ms,
        };
        let should_emit = self.commit_snapshot(next.clone());
        (next, should_emit)
    }

    pub fn evaluate(
        &mut self,
        pose_opt: Option<&HudPoseInput>,
        pack: &PackData,
        progress: &ProgressStore,
        config: &AppConfig,
        allow_visible: bool,
        now_ms: u64,
    ) -> (ProximityHudPayload, bool) {
        self.evaluate_with_navigation(pose_opt, pack, progress, config, None, allow_visible, now_ms)
    }

    pub fn evaluate_with_navigation(
        &mut self,
        pose_opt: Option<&HudPoseInput>,
        pack: &PackData,
        progress: &ProgressStore,
        config: &AppConfig,
        nav_opt: Option<&NavigationStatePayload>,
        allow_visible: bool,
        now_ms: u64,
    ) -> (ProximityHudPayload, bool) {
        self.evaluate_with_navigation_and_route(
            pose_opt,
            pack,
            progress,
            config,
            nav_opt,
            None,
            allow_visible,
            now_ms,
        )
    }

    pub fn evaluate_with_navigation_and_route(
        &mut self,
        pose_opt: Option<&HudPoseInput>,
        pack: &PackData,
        progress: &ProgressStore,
        config: &AppConfig,
        nav_opt: Option<&NavigationStatePayload>,
        route_opt: Option<&ProximityHudRouteInfo>,
        allow_visible: bool,
        now_ms: u64,
    ) -> (ProximityHudPayload, bool) {
        self.purge_expired(now_ms);

        let hk_enabled = config.hud_hotkey_enabled;
        let hk_modifier = normalize_hud_hotkey_modifier(&config.hud_hotkey_modifier);

        if !allow_visible || !config.hud_enabled {
            return self.evaluate_hidden(config, now_ms);
        }

        let undo_payload = self.last_marked.as_ref().and_then(|u| {
            if now_ms < u.expires_at_ms {
                Some(ProximityHudUndo {
                    marker_id: u.marker_id.clone(),
                    item_id: u.item_id.clone(),
                    name: u.name.clone(),
                    elevation_level: u.elevation_level.clone(),
                    elevation_short_label: u.elevation_short_label.clone(),
                    expires_at_ms: u.expires_at_ms,
                    remaining_ms: u.expires_at_ms.saturating_sub(now_ms),
                })
            } else {
                None
            }
        });

        let Some(pose) = pose_opt else {
            let visible = undo_payload.is_some();
            self.last_displayed_ids.clear();
            let undo_conflict = visible && hk_enabled && self.last_undo_hotkey_conflict;
            let next = ProximityHudPayload {
                visible,
                in_room: false,
                region_label: String::new(),
                hotkey_enabled: hk_enabled,
                hotkey_modifier: hk_modifier,
                hotkey_conflict_slots: Vec::new(),
                undo_hotkey_conflict: undo_conflict,
                route: None,
                pinned: None,
                items: Vec::new(),
                undo: undo_payload,
                updated_at_ms: now_ms,
            };
            let should_emit = self.commit_snapshot(next.clone());
            return (next, should_emit);
        };

        let is_indoor_layer = pose.target_kind == "indoor";
        let minimap_r = if is_indoor_layer {
            INDOOR_MINIMAP_R_PX
        } else {
            SURFACE_MINIMAP_R_PX
        };
        let radius_frac = if config.hud_radius_frac > 0.01 && config.hud_radius_frac.is_finite() {
            normalize_hud_radius_frac(config.hud_radius_frac) as f64
        } else {
            radius_frac_for_preset(&normalize_hud_radius_preset(&config.hud_radius_preset))
        };
        let exit_radius_frac = radius_frac * 1.08;
        let max_items = (config.hud_max_items as usize).clamp(1, 5);
        let elev_filter = normalize_elevation_filter(&config.elevation_filter);
        let deferred_mode = normalize_hud_deferred_mode(&config.hud_deferred_mode);
        let hidden_set: Option<HashSet<&str>> = if config.hidden_item_ids.len() > 16 {
            Some(config.hidden_item_ids.iter().map(String::as_str).collect())
        } else {
            None
        };

        let active_floor = if is_indoor_layer {
            pose.scene_id.as_deref().and_then(|sid| {
                let fid = pose.floor_id.as_deref()?;
                pack.indoor.scenes.iter().find(|s| s.id == sid).and_then(|sc| {
                    sc.floors
                        .iter()
                        .find(|fl| fl.id == fid)
                        .map(|fl| (sc.name.as_str(), fl.label.as_str(), fl.h as f64))
                })
            })
        } else {
            None
        };

        if is_indoor_layer && active_floor.is_none() {
            return self.evaluate_hidden(config, now_ms);
        }

        self.ensure_meta_cache(pack);

        // Build persistent pinned tracking card (active even beyond proximity radius)
        let mut pinned_payload: Option<ProximityHudPinnedItem> = None;
        let mut pinned_marker_id_owned: Option<String> = None;
        if let Some(nav) = nav_opt.filter(|n| n.active) {
            if let Some(ref pid) = nav.marker_id {
                if !progress.collected_ids.contains(pid) {
                    let same_layer_direct = nav.stage == "direct"
                        && nav.effective_kind == pose.target_kind
                        && nav.effective_lat_lng.is_some();
                    let can_point = !pose.in_room
                        && nav.effective_lat_lng.is_some()
                        && nav.effective_kind == pose.target_kind
                        && nav.stage != "switch_floor";

                    let mut r_frac_pin = f64::INFINITY;
                    let mut show_arrow = false;
                    let mut rel_deg = 0.0;
                    let mut pin_sector_idx: Option<u8> = None;
                    let mut dir_label = if pose.in_room {
                        "室内".to_string()
                    } else if nav.stage == "switch_floor" {
                        nav.floor_label
                            .as_deref()
                            .map(|f| format!("前往 {}", f))
                            .unwrap_or_else(|| "切换楼层".to_string())
                    } else {
                        "跨层目标".to_string()
                    };

                    if let Some([t_lat, t_lng]) = nav.effective_lat_lng {
                        if nav.effective_kind == pose.target_kind {
                            let d_px = (t_lat - pose.lat).hypot(t_lng - pose.lng);
                            r_frac_pin = d_px / minimap_r;
                            if can_point {
                                let prev_st = self
                                    .pinned_motion
                                    .as_ref()
                                    .filter(|(id, _)| id == pid)
                                    .map(|(_, st)| st.clone());
                                let deadzone = if let Some(ref ps) = prev_st {
                                    if ps.deadzone {
                                        r_frac_pin < DEADZONE_EXIT_FRAC
                                    } else {
                                        r_frac_pin <= DEADZONE_ENTER_FRAC
                                    }
                                } else {
                                    r_frac_pin <= DEADZONE_ENTER_FRAC
                                };
                                let bearing =
                                    compute_world_bearing_deg(pose.lat, pose.lng, t_lat, t_lng);
                                let raw_rel = compute_relative_angle_deg(bearing, pose.heading_deg);
                                let smooth = if let Some(ref ps) = prev_st {
                                    let delta = wrap_signed_180(raw_rel - ps.smoothed_rel_deg);
                                    wrap_signed_180(ps.smoothed_rel_deg + DIRECTION_EMA_ALPHA * delta)
                                } else {
                                    raw_rel
                                };
                                let sec = sector_index_with_hysteresis(
                                    smooth,
                                    prev_st.as_ref().map(|s| s.sector_idx),
                                );
                                let next_st = MarkerMotionState {
                                    deadzone,
                                    smoothed_rel_deg: smooth,
                                    sector_idx: sec,
                                    last_seen_ms: now_ms,
                                };
                                match &mut self.pinned_motion {
                                    Some((id, st)) if id == pid => *st = next_st,
                                    slot => *slot = Some((pid.clone(), next_st)),
                                }
                                show_arrow = !deadzone;
                                rel_deg = (smooth * 10.0).round() / 10.0;
                                pin_sector_idx = if deadzone { None } else { Some(sec) };
                                dir_label = if deadzone {
                                    "就在附近".to_string()
                                } else {
                                    sector_label(sec).to_string()
                                };
                            }
                        }
                    }

                    let in_proximity = same_layer_direct && r_frac_pin <= exit_radius_frac;
                    let dist_text = format_distance_meters(
                        nav.distance_meters,
                        if pose.in_room { "室内" } else { "查看大地图" },
                    );
                    let pinned_idx = pack.marker_index_by_id(pid);
                    let pinned_marker = pinned_idx.map(|idx| &pack.markers[idx]);
                    let pinned_warning = pinned_idx
                        .and_then(|idx| self.cached_hud_meta.get(idx))
                        .and_then(|meta| meta.warning_text.clone())
                        .or_else(|| pinned_marker.and_then(extract_warning_text));
                    let pinned_note = pinned_marker.and_then(|m| {
                        let user_note = progress.notes.get(&m.id).map(String::as_str);
                        extract_note_excerpt(m, user_note, pinned_warning.as_deref())
                    });
                    let pinned_image = if nav.stage == "to_sewer_entry" {
                        nav.entry_image.clone()
                    } else {
                        pinned_marker.and_then(|m| m.image.clone())
                    };
                    pinned_marker_id_owned = Some(pid.clone());
                    pinned_payload = Some(ProximityHudPinnedItem {
                        marker_id: pid.clone(),
                        slot_index: if in_proximity { Some(0) } else { None },
                        in_proximity,
                        item_id: nav.item_id.clone().unwrap_or_default(),
                        name: nav.name.clone().unwrap_or_default(),
                        region: nav.region.clone().unwrap_or_default(),
                        elevation_level: nav
                            .elevation_level
                            .clone()
                            .unwrap_or_else(|| "ground".to_string()),
                        elevation_short_label: nav
                            .elevation_short_label
                            .clone()
                            .unwrap_or_else(|| "平层".to_string()),
                        stage: nav.stage.clone(),
                        stage_label: nav.stage_label.clone(),
                        stage_subtext: nav.stage_subtext.clone(),
                        rel_deg,
                        sector_idx: pin_sector_idx,
                        dir_label,
                        distance_meters: nav.distance_meters,
                        distance_text: dist_text,
                        show_arrow,
                        passwords: nav.passwords.clone(),
                        floor_label: nav.floor_label.clone(),
                        entry_id: nav.entry_id.clone(),
                        entry_scene_name: nav.entry_scene_name.clone(),
                        image: pinned_image,
                        note_excerpt: pinned_note,
                        warning_text: pinned_warning,
                    });
                }
            }
        }

        let pin_claims_slot_0 = pinned_payload
            .as_ref()
            .map(|p| p.in_proximity)
            .unwrap_or(false);

        let momentum_elev = self
            .last_marked_elevation
            .as_ref()
            .filter(|(_, ts)| now_ms.saturating_sub(*ts) <= ELEVATION_MOMENTUM_TTL_MS)
            .map(|(lv, _)| lv.as_str());

        struct RankedCandidate {
            deferred_rank: u8,
            demoted_rank: u8,
            room_rank: u8,
            score: f64,
            r_frac: f64,
            item: ProximityHudItem,
        }

        let max_dist_px = exit_radius_frac * minimap_r;
        let mut candidates: Vec<RankedCandidate> = Vec::with_capacity(12);

        // Select only the markers belonging to the active layer (O(1) bucket lookup when indexed)
        let layer_indices: Option<&[usize]> = if is_indoor_layer {
            pose.scene_id
                .as_deref()
                .zip(pose.floor_id.as_deref())
                .and_then(|(sid, fid)| pack.indoor_marker_indices(sid, fid))
        } else {
            pack.surface_marker_indices()
        };
        let active_floor_h = active_floor.map(|(_, _, h)| h).unwrap_or(2048.0);
        let total_markers_len = pack.markers.len();
        let iter_len = layer_indices.map(|s| s.len()).unwrap_or(total_markers_len);

        for pos_idx in 0..iter_len {
            let m_idx = layer_indices.map(|s| s[pos_idx]).unwrap_or(pos_idx);
            let marker = &pack.markers[m_idx];

            // Fast spatial AABB pre-filter (2 float subtractions reject >98% of surface markers
            // before any HashMap/HashSet lookups or hypot sqrt!)
            let (m_lat, m_lng) = if is_indoor_layer {
                let Some(ind) = &marker.indoor else {
                    continue;
                };
                if layer_indices.is_none()
                    && (Some(ind.s.as_str()) != pose.scene_id.as_deref()
                        || Some(ind.f.as_str()) != pose.floor_id.as_deref())
                {
                    continue;
                }
                (active_floor_h - ind.y, ind.x)
            } else {
                if layer_indices.is_none() && marker.indoor.is_some() {
                    continue;
                }
                (marker.pos[0], marker.pos[1])
            };

            let d_lat = m_lat - pose.lat;
            if d_lat.abs() > max_dist_px {
                continue;
            }
            let d_lng = m_lng - pose.lng;
            if d_lng.abs() > max_dist_px {
                continue;
            }

            let dist_px = d_lat.hypot(d_lng);
            let r_frac = dist_px / minimap_r;
            if r_frac > exit_radius_frac {
                continue;
            }

            if progress.collected_ids.contains(&marker.id) {
                continue;
            }
            if pinned_marker_id_owned.as_deref() == Some(marker.id.as_str()) {
                // Already rendered in top pinned tracking strip -> never duplicate in list
                continue;
            }
            let is_hidden = match &hidden_set {
                Some(set) => set.contains(marker.item_id.as_str()),
                None => config
                    .hidden_item_ids
                    .iter()
                    .any(|id| id == &marker.item_id),
            };
            let is_deferred = progress.deferred.contains_key(&marker.id);
            let hidden = is_hidden || (is_deferred && deferred_mode == "hide");
            if !matches_item_filter(config, marker, is_deferred, hidden) {
                continue;
            }

            let was_displayed = self.last_displayed_ids.contains(&marker.id);
            let max_r = if was_displayed {
                exit_radius_frac
            } else {
                radius_frac
            };
            if r_frac > max_r {
                continue;
            }

            let meta = &self.cached_hud_meta[m_idx];
            let elev = if progress.elevation_overrides.contains_key(&marker.id) {
                resolve_marker_elevation(marker, &progress.elevation_overrides)
            } else {
                meta.builtin_elevation.clone()
            };
            if !config.only_deferred && !matches_elevation_filter(&elev.level, &elev_filter) {
                continue;
            }

            let prev_st = self.motion_states.get(&marker.id).cloned();
            let deadzone = if pose.in_room {
                false
            } else if let Some(ref ps) = prev_st {
                if ps.deadzone {
                    r_frac < DEADZONE_EXIT_FRAC
                } else {
                    r_frac <= DEADZONE_ENTER_FRAC
                }
            } else {
                r_frac <= DEADZONE_ENTER_FRAC
            };

            let (smoothed_rel_deg, sector_idx) = if pose.in_room {
                let keep_deg = prev_st.as_ref().map(|s| s.smoothed_rel_deg).unwrap_or(0.0);
                let keep_sec = prev_st.as_ref().map(|s| s.sector_idx).unwrap_or(0);
                (keep_deg, keep_sec)
            } else {
                let bearing = compute_world_bearing_deg(pose.lat, pose.lng, m_lat, m_lng);
                let raw_rel = compute_relative_angle_deg(bearing, pose.heading_deg);
                let smooth = if let Some(ref ps) = prev_st {
                    let delta = wrap_signed_180(raw_rel - ps.smoothed_rel_deg);
                    wrap_signed_180(ps.smoothed_rel_deg + DIRECTION_EMA_ALPHA * delta)
                } else {
                    raw_rel
                };
                let sec = sector_index_with_hysteresis(smooth, prev_st.as_ref().map(|s| s.sector_idx));
                (smooth, sec)
            };

            self.motion_states.insert(
                marker.id.clone(),
                MarkerMotionState {
                    deadzone,
                    smoothed_rel_deg,
                    sector_idx,
                    last_seen_ms: now_ms,
                },
            );

            let show_arrow = !pose.in_room && !deadzone;
            let dir_label = if pose.in_room {
                "室内".to_string()
            } else if deadzone {
                "就在附近".to_string()
            } else {
                sector_label(sector_idx).to_string()
            };
            let tier = distance_tier_label(r_frac, pose.in_room, deadzone).to_string();
            let tier_key = distance_tier_key(r_frac, pose.in_room, deadzone).to_string();

            let is_demoted = self.demoted_ids.contains_key(&marker.id);
            let demoted_rank = if is_demoted { 1 } else { 0 };
            let room_rank = if pose.in_room {
                if elev.level == "indoor" {
                    0
                } else {
                    1
                }
            } else {
                0
            };

            let mut score = r_frac;
            if show_arrow {
                let abs_rel = smoothed_rel_deg.abs();
                if abs_rel <= 60.0 {
                    score -= 0.035 * (1.0 - abs_rel / 60.0);
                }
            }
            if let Some(m_elev) = momentum_elev {
                let same_band = elev.level == m_elev
                    || ((m_elev == "high" || m_elev == "air")
                        && (elev.level == "high" || elev.level == "air"));
                if same_band {
                    score -= 0.025;
                }
            }

            let warning_text = meta.warning_text.clone();
            let user_note = progress.notes.get(&marker.id).map(String::as_str);
            let note_excerpt = extract_note_excerpt(marker, user_note, warning_text.as_deref());

            candidates.push(RankedCandidate {
                deferred_rank: if is_deferred { 1 } else { 0 },
                demoted_rank,
                room_rank,
                score,
                r_frac,
                item: ProximityHudItem {
                    id: marker.id.clone(),
                    slot_index: 0,
                    item_id: marker.item_id.clone(),
                    name: meta.display_name.clone(),
                    region: marker.resolved_region.clone(),
                    elevation_level: elev.level,
                    elevation_short_label: elev.short_label,
                    elevation_detail_tag: elev.detail_tag,
                    rel_deg: (smoothed_rel_deg * 10.0).round() / 10.0,
                    sector_idx: if show_arrow { Some(sector_idx) } else { None },
                    dir_label,
                    distance_tier_key: tier_key,
                    distance_tier: tier,
                    show_arrow,
                    deadzone,
                    in_room: pose.in_room,
                    passwords: marker.passwords.clone(),
                    warning_text,
                    note_excerpt,
                    image: marker.image.clone(),
                    is_demoted,
                    is_deferred,
                },
            });
        }

        candidates.sort_by(|a, b| {
            a.deferred_rank
                .cmp(&b.deferred_rank)
                .then_with(|| a.demoted_rank.cmp(&b.demoted_rank))
                .then_with(|| a.room_rank.cmp(&b.room_rank))
                .then_with(|| {
                    a.score
                        .partial_cmp(&b.score)
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
                .then_with(|| {
                    a.r_frac
                        .partial_cmp(&b.r_frac)
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
                .then_with(|| a.item.id.cmp(&b.item.id))
        });

        let list_cap = if pin_claims_slot_0 {
            max_items.saturating_sub(1)
        } else {
            max_items
        };
        candidates.truncate(list_cap);

        let slot_offset = if pin_claims_slot_0 { 1 } else { 0 };
        let mut items: Vec<ProximityHudItem> = Vec::with_capacity(candidates.len());
        self.last_displayed_ids.clear();
        for (idx, mut c) in candidates.into_iter().enumerate() {
            c.item.slot_index = idx + slot_offset;
            self.last_displayed_ids.insert(c.item.id.clone());
            items.push(c.item);
        }

        let region_label = if let Some((scene_name, floor_label, _)) = active_floor {
            let short_scene = scene_name.trim_end_matches("·下水道");
            format!("{} · {}", short_scene, floor_label)
        } else {
            let base_reg = items
                .first()
                .map(|it| it.region.clone())
                .or_else(|| {
                    pack.regions
                        .iter()
                        .find(|r| point_in_polygon(pose.lat, pose.lng, &r.points))
                        .map(|r| r.name.clone())
                })
                .or_else(|| pinned_payload.as_ref().map(|p| p.region.clone()))
                .unwrap_or_else(|| "白银之城".to_string());
            if pose.in_room {
                format!("{} · 室内", base_reg)
            } else {
                base_reg
            }
        };

        let visible = pinned_payload.is_some() || !items.is_empty() || undo_payload.is_some();
        let total_slots = slot_offset + items.len();
        let conflict_slots: Vec<usize> = if visible && hk_enabled {
            self.last_hotkey_conflict_slots
                .iter()
                .copied()
                .filter(|&i| i < total_slots)
                .collect()
        } else {
            Vec::new()
        };
        let undo_conflict =
            visible && hk_enabled && undo_payload.is_some() && self.last_undo_hotkey_conflict;
        let next = ProximityHudPayload {
            visible,
            in_room: pose.in_room,
            region_label,
            hotkey_enabled: hk_enabled,
            hotkey_modifier: hk_modifier,
            hotkey_conflict_slots: conflict_slots,
            undo_hotkey_conflict: undo_conflict,
            route: route_opt.cloned(),
            pinned: pinned_payload,
            items,
            undo: undo_payload,
            updated_at_ms: now_ms,
        };
        let should_emit = self.commit_snapshot(next.clone());
        (next, should_emit)
    }

    fn commit_snapshot(&mut self, next: ProximityHudPayload) -> bool {
        self.current_snapshot = next.clone();
        let changed = match &self.last_emitted {
            None => true,
            Some(prev) => payloads_differ(prev, &next),
        };
        if changed {
            self.last_emitted = Some(next);
        }
        changed
    }

    /// Evaluates a snapshot strictly on-demand for Quick Peek (`Alt+Q`) without mutating
    /// always-on HUD state (`current_snapshot`/`last_emitted`/`last_displayed_ids`).
    /// Reuses `self.cached_hud_meta`, ignores `config.hud_enabled`, and also resolves
    /// pinned targets even when live pose tracking is not yet locked (`pose_opt == None`).
    pub fn evaluate_quick_peek_on_demand(
        &mut self,
        pose_opt: Option<&HudPoseInput>,
        pack: &PackData,
        progress: &ProgressStore,
        config: &AppConfig,
        nav_opt: Option<&NavigationStatePayload>,
        now_ms: u64,
    ) -> ProximityHudPayload {
        self.ensure_meta_cache(pack);

        let mut pinned_payload: Option<ProximityHudPinnedItem> = None;
        let mut pinned_id_owned: Option<String> = None;
        if let Some(nav) = nav_opt.filter(|n| n.active) {
            if let Some(ref pid) = nav.marker_id {
                if !progress.collected_ids.contains(pid) {
                    let in_room = pose_opt.map(|p| p.in_room).unwrap_or(false);
                    let dist_text = format_distance_meters(
                        nav.distance_meters,
                        if in_room { "室内" } else { "查看大地图" },
                    );
                    let pinned_marker = pack.marker_by_id(pid);
                    let pinned_warning = pinned_marker.and_then(extract_warning_text);
                    let pinned_note = pinned_marker.and_then(|m| {
                        let user_note = progress.notes.get(&m.id).map(String::as_str);
                        extract_note_excerpt(m, user_note, pinned_warning.as_deref())
                    });
                    let pinned_image = if nav.stage == "to_sewer_entry" {
                        nav.entry_image.clone()
                    } else {
                        pinned_marker.and_then(|m| m.image.clone())
                    };
                    pinned_id_owned = Some(pid.clone());
                    pinned_payload = Some(ProximityHudPinnedItem {
                        marker_id: pid.clone(),
                        slot_index: None,
                        in_proximity: false,
                        item_id: nav.item_id.clone().unwrap_or_default(),
                        name: nav.name.clone().unwrap_or_default(),
                        region: nav.region.clone().unwrap_or_default(),
                        elevation_level: nav
                            .elevation_level
                            .clone()
                            .unwrap_or_else(|| "ground".to_string()),
                        elevation_short_label: nav
                            .elevation_short_label
                            .clone()
                            .unwrap_or_else(|| "平层".to_string()),
                        stage: nav.stage.clone(),
                        stage_label: nav.stage_label.clone(),
                        stage_subtext: nav.stage_subtext.clone(),
                        rel_deg: 0.0,
                        sector_idx: None,
                        dir_label: if in_room { "室内" } else { "跨层目标" }.to_string(),
                        distance_meters: nav.distance_meters,
                        distance_text: dist_text,
                        show_arrow: false,
                        passwords: nav.passwords.clone(),
                        floor_label: nav.floor_label.clone(),
                        entry_id: nav.entry_id.clone(),
                        entry_scene_name: nav.entry_scene_name.clone(),
                        image: pinned_image,
                        note_excerpt: pinned_note,
                        warning_text: pinned_warning,
                    });
                }
            }
        }

        if pinned_payload.is_some() {
            return ProximityHudPayload {
                visible: true,
                in_room: pose_opt.map(|p| p.in_room).unwrap_or(false),
                region_label: String::new(),
                hotkey_enabled: config.hud_hotkey_enabled,
                hotkey_modifier: normalize_hud_hotkey_modifier(&config.hud_hotkey_modifier),
                hotkey_conflict_slots: Vec::new(),
                undo_hotkey_conflict: false,
                route: None,
                pinned: pinned_payload,
                items: Vec::new(),
                undo: None,
                updated_at_ms: now_ms,
            };
        }

        let Some(pose) = pose_opt else {
            return ProximityHudPayload::default();
        };

        let is_indoor_layer = pose.target_kind == "indoor";
        let minimap_r = if is_indoor_layer {
            INDOOR_MINIMAP_R_PX
        } else {
            SURFACE_MINIMAP_R_PX
        };
        let radius_frac = if config.hud_radius_frac > 0.01 && config.hud_radius_frac.is_finite() {
            normalize_hud_radius_frac(config.hud_radius_frac) as f64
        } else {
            radius_frac_for_preset(&normalize_hud_radius_preset(&config.hud_radius_preset))
        };
        let max_dist_px = radius_frac * 1.08 * minimap_r;
        let elev_filter = normalize_elevation_filter(&config.elevation_filter);
        let deferred_mode = normalize_hud_deferred_mode(&config.hud_deferred_mode);
        let hidden_set: Option<HashSet<&str>> = if config.hidden_item_ids.len() > 16 {
            Some(config.hidden_item_ids.iter().map(String::as_str).collect())
        } else {
            None
        };

        let active_floor_h = if is_indoor_layer {
            let Some(h) = pose
                .scene_id
                .as_deref()
                .zip(pose.floor_id.as_deref())
                .and_then(|(sid, fid)| pack.floor_height(sid, fid))
            else {
                return ProximityHudPayload::default();
            };
            h
        } else {
            2048.0
        };

        let layer_indices: Option<&[usize]> = if is_indoor_layer {
            pose.scene_id
                .as_deref()
                .zip(pose.floor_id.as_deref())
                .and_then(|(sid, fid)| pack.indoor_marker_indices(sid, fid))
        } else {
            pack.surface_marker_indices()
        };
        let iter_len = layer_indices.map(|s| s.len()).unwrap_or(pack.markers.len());

        let mut best: Option<(u8, u8, f64, usize, ResolvedElevation, bool)> = None;
        for pos_idx in 0..iter_len {
            let m_idx = layer_indices.map(|s| s[pos_idx]).unwrap_or(pos_idx);
            let marker = &pack.markers[m_idx];
            let (m_lat, m_lng) = if is_indoor_layer {
                let Some(ind) = &marker.indoor else {
                    continue;
                };
                if layer_indices.is_none()
                    && (Some(ind.s.as_str()) != pose.scene_id.as_deref()
                        || Some(ind.f.as_str()) != pose.floor_id.as_deref())
                {
                    continue;
                }
                (active_floor_h - ind.y, ind.x)
            } else {
                if layer_indices.is_none() && marker.indoor.is_some() {
                    continue;
                }
                (marker.pos[0], marker.pos[1])
            };

            let d_lat = m_lat - pose.lat;
            if d_lat.abs() > max_dist_px {
                continue;
            }
            let d_lng = m_lng - pose.lng;
            if d_lng.abs() > max_dist_px {
                continue;
            }
            let r_frac = d_lat.hypot(d_lng) / minimap_r;
            if r_frac > radius_frac {
                continue;
            }
            if progress.collected_ids.contains(&marker.id) {
                continue;
            }
            if pinned_id_owned.as_deref() == Some(marker.id.as_str()) {
                continue;
            }
            let is_hidden = match &hidden_set {
                Some(set) => set.contains(marker.item_id.as_str()),
                None => config.hidden_item_ids.iter().any(|id| id == &marker.item_id),
            };
            let is_deferred = progress.deferred.contains_key(&marker.id);
            let hidden = is_hidden || (is_deferred && deferred_mode == "hide");
            if !matches_item_filter(config, marker, is_deferred, hidden) {
                continue;
            }

            let meta = &self.cached_hud_meta[m_idx];
            let elev = if progress.elevation_overrides.contains_key(&marker.id) {
                resolve_marker_elevation(marker, &progress.elevation_overrides)
            } else {
                meta.builtin_elevation.clone()
            };
            if !config.only_deferred && !matches_elevation_filter(&elev.level, &elev_filter) {
                continue;
            }
            let defer_rank: u8 = if is_deferred { 1 } else { 0 };
            let room_rank: u8 = if pose.in_room && elev.level != "indoor" {
                1
            } else {
                0
            };
            let better = match &best {
                None => true,
                Some((bd, br, bfrac, bidx, _, _)) => {
                    (defer_rank, room_rank) < (*bd, *br)
                        || ((defer_rank, room_rank) == (*bd, *br)
                            && (r_frac < *bfrac
                                || (r_frac == *bfrac && marker.id < pack.markers[*bidx].id)))
                }
            };
            if better {
                best = Some((defer_rank, room_rank, r_frac, m_idx, elev, is_deferred));
            }
        }

        let mut items = Vec::new();
        if let Some((_, _, r_frac, m_idx, elev, is_deferred)) = best {
            let marker = &pack.markers[m_idx];
            let meta = &self.cached_hud_meta[m_idx];
            let deadzone = !pose.in_room && r_frac <= DEADZONE_ENTER_FRAC;
            let user_note = progress.notes.get(&marker.id).map(String::as_str);
            let note_excerpt =
                extract_note_excerpt(marker, user_note, meta.warning_text.as_deref());
            items.push(ProximityHudItem {
                id: marker.id.clone(),
                slot_index: 0,
                item_id: marker.item_id.clone(),
                name: meta.display_name.clone(),
                region: marker.resolved_region.clone(),
                elevation_level: elev.level,
                elevation_short_label: elev.short_label,
                elevation_detail_tag: elev.detail_tag,
                rel_deg: 0.0,
                sector_idx: None,
                dir_label: if pose.in_room {
                    "室内".to_string()
                } else {
                    "就在附近".to_string()
                },
                distance_tier_key: distance_tier_key(r_frac, pose.in_room, deadzone).to_string(),
                distance_tier: distance_tier_label(r_frac, pose.in_room, deadzone).to_string(),
                show_arrow: false,
                deadzone,
                in_room: pose.in_room,
                passwords: marker.passwords.clone(),
                warning_text: meta.warning_text.clone(),
                note_excerpt,
                image: marker.image.clone(),
                is_demoted: false,
                is_deferred,
            });
        }

        ProximityHudPayload {
            visible: !items.is_empty(),
            in_room: pose.in_room,
            region_label: String::new(),
            hotkey_enabled: config.hud_hotkey_enabled,
            hotkey_modifier: normalize_hud_hotkey_modifier(&config.hud_hotkey_modifier),
            hotkey_conflict_slots: Vec::new(),
            undo_hotkey_conflict: false,
            route: None,
            pinned: None,
            items,
            undo: None,
            updated_at_ms: now_ms,
        }
    }
}

fn payloads_differ(a: &ProximityHudPayload, b: &ProximityHudPayload) -> bool {
    if a.visible != b.visible
        || a.in_room != b.in_room
        || a.region_label != b.region_label
        || a.hotkey_enabled != b.hotkey_enabled
        || a.hotkey_modifier != b.hotkey_modifier
        || a.hotkey_conflict_slots != b.hotkey_conflict_slots
        || a.undo_hotkey_conflict != b.undo_hotkey_conflict
        || a.route != b.route
        || a.items.len() != b.items.len()
    {
        return true;
    }

    let undo_diff = match (&a.undo, &b.undo) {
        (None, None) => false,
        (Some(ua), Some(ub)) => ua.marker_id != ub.marker_id || ua.expires_at_ms != ub.expires_at_ms,
        _ => true,
    };
    if undo_diff {
        return true;
    }

    let pin_diff = match (&a.pinned, &b.pinned) {
        (None, None) => false,
        (Some(pa), Some(pb)) => {
            pa.marker_id != pb.marker_id
                || pa.slot_index != pb.slot_index
                || pa.in_proximity != pb.in_proximity
                || pa.stage != pb.stage
                || pa.stage_label != pb.stage_label
                || pa.stage_subtext != pb.stage_subtext
                || pa.elevation_level != pb.elevation_level
                || pa.elevation_short_label != pb.elevation_short_label
                || pa.dir_label != pb.dir_label
                || pa.distance_text != pb.distance_text
                || pa.show_arrow != pb.show_arrow
                || pa.passwords != pb.passwords
                || pa.floor_label != pb.floor_label
                || pa.entry_id != pb.entry_id
                || pa.entry_scene_name != pb.entry_scene_name
                || pa.image != pb.image
                || pa.note_excerpt != pb.note_excerpt
                || pa.warning_text != pb.warning_text
                || (pa.show_arrow
                    && wrap_signed_180(pa.rel_deg - pb.rel_deg).abs() >= DIRECTION_EMIT_DELTA_DEG)
        }
        _ => true,
    };
    if pin_diff {
        return true;
    }

    for (ia, ib) in a.items.iter().zip(b.items.iter()) {
        if ia.id != ib.id
            || ia.slot_index != ib.slot_index
            || ia.item_id != ib.item_id
            || ia.name != ib.name
            || ia.elevation_level != ib.elevation_level
            || ia.elevation_short_label != ib.elevation_short_label
            || ia.elevation_detail_tag != ib.elevation_detail_tag
            || ia.dir_label != ib.dir_label
            || ia.distance_tier_key != ib.distance_tier_key
            || ia.distance_tier != ib.distance_tier
            || ia.show_arrow != ib.show_arrow
            || ia.deadzone != ib.deadzone
            || ia.in_room != ib.in_room
            || ia.passwords != ib.passwords
            || ia.warning_text != ib.warning_text
            || ia.note_excerpt != ib.note_excerpt
            || ia.image != ib.image
            || ia.is_demoted != ib.is_demoted
            || ia.is_deferred != ib.is_deferred
        {
            return true;
        }
        if ia.show_arrow && wrap_signed_180(ia.rel_deg - ib.rel_deg).abs() >= DIRECTION_EMIT_DELTA_DEG
        {
            return true;
        }
    }

    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pack_loader::{IndoorData, IndoorFloor, IndoorPlacement, IndoorScene};

    fn make_surface_marker(
        id: &str,
        item_id: &str,
        name: &str,
        lat: f64,
        lng: f64,
        note: Option<&str>,
        reward_note: Option<&str>,
        passwords: Vec<&str>,
    ) -> MarkerRecord {
        MarkerRecord {
            id: id.to_string(),
            category_id: "chest".to_string(),
            item_id: item_id.to_string(),
            name: name.to_string(),
            pos: [lat, lng],
            note: note.map(String::from),
            rewards: Vec::new(),
            crystal: Default::default(),
            image: None,
            title: None,
            reward_note: reward_note.map(String::from),
            resolved_region: "首冠区".to_string(),
            objective: None,
            indoor: None,
            provisional: false,
            range: None,
            passwords: passwords.into_iter().map(String::from).collect(),
        }
    }

    fn make_test_pack(markers: Vec<MarkerRecord>) -> PackData {
        let total = markers.len();
        let mut pack = PackData {
            pack_dir: String::new(),
            map_width: 6144,
            map_height: 4096,
            categories: Vec::new(),
            markers,
            regions: Vec::new(),
            indoor: IndoorData {
                scenes: vec![IndoorScene {
                    region: None,
                    id: "sewer_a".to_string(),
                    name: "首冠区·下水道".to_string(),
                    floors: vec![IndoorFloor {
                        id: "f1".to_string(),
                        label: "B1".to_string(),
                        img: "./assets/floor_1.webp".to_string(),
                        w: 1000,
                        h: 800,
                        r#box: None,
                    }],
                    entries: Vec::new(),
                }],
            },
            total_markers: total,
            runtime_index: crate::pack_loader::PackRuntimeIndex::default(),
        };
        pack.rebuild_runtime_index();
        pack
    }

    #[test]
    fn all_eight_world_bearings_and_eight_headings_wrap_cleanly() {
        let p_lat = 2000.0;
        let p_lng = 3000.0;
        let r = 20.0;
        // 8 world directions: N, NE, E, SE, S, SW, W, NW
        let targets: [(f64, f64, f64); 8] = [
            (r, 0.0, 0.0),
            (r * 0.70710678, r * 0.70710678, 45.0),
            (0.0, r, 90.0),
            (-r * 0.70710678, r * 0.70710678, 135.0),
            (-r, 0.0, 180.0),
            (-r * 0.70710678, -r * 0.70710678, 225.0),
            (0.0, -r, 270.0),
            (r * 0.70710678, -r * 0.70710678, 315.0),
        ];
        let headings = [0.0, 45.0, 90.0, 135.0, 180.0, 225.0, 270.0, 315.0];

        for &(d_lat, d_lng, expected_world) in &targets {
            let b = compute_world_bearing_deg(p_lat, p_lng, p_lat + d_lat, p_lng + d_lng);
            assert!(
                wrap_signed_180(b - expected_world).abs() < 0.05,
                "world bearing mismatch: got {}, expected {}",
                b,
                expected_world
            );

            for &hdg in &headings {
                let rel = compute_relative_angle_deg(b, hdg);
                let expected_rel = wrap_signed_180(expected_world - hdg);
                assert!(
                    wrap_signed_180(rel - expected_rel).abs() < 0.05,
                    "rel mismatch for world={} hdg={}: got {}, expected {}",
                    expected_world,
                    hdg,
                    rel,
                    expected_rel
                );
                let sec = sector_index_with_hysteresis(rel, None);
                let expected_sec = (((expected_world - hdg).rem_euclid(360.0) / 45.0).round() as usize) % 8;
                assert_eq!(
                    sec as usize, expected_sec,
                    "sector mismatch for world={} hdg={}: label={}",
                    expected_world,
                    hdg,
                    sector_label(sec)
                );
            }
        }

        // Verify 359° <-> 1° cross-zero wrap & shortest arc
        assert!((compute_relative_angle_deg(1.0, 359.0) - 2.0).abs() < 1e-6);
        assert!((compute_relative_angle_deg(359.0, 1.0) - (-2.0)).abs() < 1e-6);
    }

    #[test]
    fn surface_and_indoor_coordinates_match_cardinal_directions() {
        let mut ind_north = make_surface_marker("IND_N", "Chest_Medium", "地下宝箱", 0.0, 0.0, None, None, vec![]);
        ind_north.indoor = Some(IndoorPlacement { s: "sewer_a".into(), f: "f1".into(), x: 500.0, y: 388.0 }); // lat = 412 (12px North of 400)
        let mut ind_east = make_surface_marker("IND_E", "Chest_Medium", "地下宝箱", 0.0, 0.0, None, None, vec![]);
        ind_east.indoor = Some(IndoorPlacement { s: "sewer_a".into(), f: "f1".into(), x: 512.0, y: 400.0 }); // lng = 512 (12px East of 500)
        let mut ind_south = make_surface_marker("IND_S", "Chest_Medium", "地下宝箱", 0.0, 0.0, None, None, vec![]);
        ind_south.indoor = Some(IndoorPlacement { s: "sewer_a".into(), f: "f1".into(), x: 500.0, y: 412.0 }); // lat = 388 (12px South of 400)
        let mut ind_west = make_surface_marker("IND_W", "Chest_Medium", "地下宝箱", 0.0, 0.0, None, None, vec![]);
        ind_west.indoor = Some(IndoorPlacement { s: "sewer_a".into(), f: "f1".into(), x: 488.0, y: 400.0 }); // lng = 488 (12px West of 500)

        let pack = make_test_pack(vec![ind_north, ind_east, ind_south, ind_west]);
        let progress = ProgressStore::default();
        let cfg = AppConfig::default();
        let mut engine = ProximityEngine::new();

        // Player at (x=500, y=400) => (lat=400, lng=500), facing East (90°)
        let pose = HudPoseInput {
            target_kind: "indoor".to_string(),
            scene_id: Some("sewer_a".to_string()),
            floor_id: Some("f1".to_string()),
            lat: 400.0,
            lng: 500.0,
            heading_deg: 90.0,
            in_room: false,
        };
        let (payload, _) = engine.evaluate(Some(&pose), &pack, &progress, &cfg, true, 1000);
        assert!(payload.visible);
        assert_eq!(payload.items.len(), 4);
        assert_eq!(payload.region_label, "首冠区 · B1");

        let find_dir = |id: &str| {
            payload
                .items
                .iter()
                .find(|i| i.id == id)
                .map(|i| (i.dir_label.as_str(), i.rel_deg))
                .unwrap()
        };
        assert_eq!(find_dir("IND_E"), ("正前", 0.0));
        assert_eq!(find_dir("IND_S"), ("正右", 90.0));
        assert_eq!(find_dir("IND_N"), ("正左", -90.0));
        assert_eq!(find_dir("IND_W").0, "正后");
        assert!((find_dir("IND_W").1.abs() - 180.0).abs() < 0.2);
    }

    #[test]
    fn deadzone_hysteresis_in_room_safety_and_sector_debounce() {
        let m = make_surface_marker("MB0905", "MailBox", "邮筒-首冠区", 2000.0, 3000.0, None, None, vec![]);
        let pack = make_test_pack(vec![m]);
        let progress = ProgressStore::default();
        let cfg = AppConfig::default();
        let mut engine = ProximityEngine::new();

        // 1. Start at 10px south (r_frac = 10/108.8 = 0.0919 > 0.042): arrow visible, facing North -> 正前
        let p1 = HudPoseInput {
            target_kind: "surface".into(),
            scene_id: None,
            floor_id: None,
            lat: 1990.0,
            lng: 3000.0,
            heading_deg: 0.0,
            in_room: false,
        };
        let (r1, _) = engine.evaluate(Some(&p1), &pack, &progress, &cfg, true, 1000);
        assert!(r1.items[0].show_arrow);
        assert!(!r1.items[0].deadzone);
        assert_eq!(r1.items[0].dir_label, "正前");

        // 2. Step inside deadzone (4.0px -> r_frac = 0.0368 <= 0.042): arrow hidden
        let p2 = HudPoseInput { lat: 1996.0, ..p1.clone() };
        let (r2, _) = engine.evaluate(Some(&p2), &pack, &progress, &cfg, true, 1200);
        assert!(!r2.items[0].show_arrow);
        assert!(r2.items[0].deadzone);
        assert_eq!(r2.items[0].distance_tier, "就在附近");

        // 3. Step to 5.5px (r_frac = 0.0506 < 0.060 exit): MUST stay in deadzone!
        let p3 = HudPoseInput { lat: 1994.5, ..p1.clone() };
        let (r3, _) = engine.evaluate(Some(&p3), &pack, &progress, &cfg, true, 1400);
        assert!(!r3.items[0].show_arrow);
        assert!(r3.items[0].deadzone);

        // 4. Step to 7.0px (r_frac = 0.0643 >= 0.060 exit): arrow restored!
        let p4 = HudPoseInput { lat: 1993.0, ..p1.clone() };
        let (r4, _) = engine.evaluate(Some(&p4), &pack, &progress, &cfg, true, 1600);
        assert!(r4.items[0].show_arrow);
        assert!(!r4.items[0].deadzone);

        // 5. Enter in_room: arrow forced hidden & tier becomes 室内附近
        let p5 = HudPoseInput { in_room: true, ..p4.clone() };
        let (r5, _) = engine.evaluate(Some(&p5), &pack, &progress, &cfg, true, 1800);
        assert!(!r5.items[0].show_arrow);
        assert!(r5.items[0].in_room);
        assert_eq!(r5.items[0].distance_tier, "室内附近");

        // 6. Sector ±5° boundary hysteresis: 0 -> +25° stays 正前, +28° switches 右前, +20° stays 右前, +17° returns 正前
        assert_eq!(sector_index_with_hysteresis(25.0, Some(0)), 0);
        assert_eq!(sector_index_with_hysteresis(28.0, Some(0)), 1);
        assert_eq!(sector_index_with_hysteresis(20.0, Some(1)), 1);
        assert_eq!(sector_index_with_hysteresis(17.0, Some(1)), 0);
    }

    #[test]
    fn ranking_warnings_passwords_undo_demotion_and_filters_work() {
        let m_safe = make_surface_marker(
            "SF0906",
            "chest_safe",
            "保险箱-首冠区",
            2008.0,
            3000.0,
            Some("看墙上画作数字，密码2468。"),
            None,
            vec!["2468"],
        );
        let m_prereq = make_surface_marker(
            "FC0905",
            "Chest_Medium",
            "精工宝箱-首冠区",
            2014.0,
            3000.0,
            Some("沿红线关闭电闸"),
            Some("关闭故障电网后开启"),
            vec![],
        );
        let m_time = make_surface_marker(
            "PP0702",
            "gather_paper",
            "纸页收藏品-首冠区",
            2018.0,
            3000.0,
            Some("将游戏时间调至凌晨 1 点后出现。(=・ω・=)"),
            None,
            vec![],
        );
        let m_hidden = make_surface_marker(
            "GW0001",
            "gather_whitesand",
            "白砂",
            2002.0,
            3000.0,
            None,
            None,
            vec![],
        );

        let pack = make_test_pack(vec![m_safe.clone(), m_prereq, m_time, m_hidden]);
        let mut progress = ProgressStore::default();
        let mut cfg = AppConfig::default(); // hides gather_whitesand by default
        let mut engine = ProximityEngine::new();
        let pose = HudPoseInput {
            target_kind: "surface".into(),
            scene_id: None,
            floor_id: None,
            lat: 2000.0,
            lng: 3000.0,
            heading_deg: 0.0,
            in_room: false,
        };

        let (p1, _) = engine.evaluate(Some(&pose), &pack, &progress, &cfg, true, 10_000);
        // gather_whitesand must be filtered out via hidden_item_ids
        assert_eq!(p1.items.len(), 3);
        assert_eq!(p1.items[0].id, "SF0906");
        assert_eq!(p1.items[0].name, "保险箱");
        assert_eq!(p1.items[0].passwords, vec!["2468"]);
        assert_eq!(p1.items[1].id, "FC0905");
        assert_eq!(p1.items[1].warning_text.as_deref(), Some("关闭故障电网后开启"));
        assert_eq!(p1.items[2].id, "PP0702");
        assert_eq!(
            p1.items[2].warning_text.as_deref(),
            Some("将游戏时间调至凌晨 1 点后出现")
        );

        // Quick-mark SF0906 -> undo slot active, SF0906 removed from list
        progress.set_collected(&["SF0906".to_string()], true, None);
        engine.record_quick_mark(&m_safe, "indoor", "室内", 10_500);
        let (p2, _) = engine.evaluate(Some(&pose), &pack, &progress, &cfg, true, 10_600);
        assert_eq!(p2.items.len(), 2);
        assert_eq!(p2.undo.as_ref().map(|u| u.marker_id.as_str()), Some("SF0906"));

        // Undo SF0906 within 5s -> restored but demoted to bottom for 30s!
        let undone_id = engine.consume_quick_undo(12_000).expect("undo active");
        assert_eq!(undone_id, "SF0906");
        progress.set_collected(&[undone_id], false, None);
        let (p3, _) = engine.evaluate(Some(&pose), &pack, &progress, &cfg, true, 12_100);
        assert_eq!(p3.items.len(), 3);
        assert!(p3.undo.is_none());
        assert_eq!(p3.items[2].id, "SF0906", "Undone marker must sink to bottom");
        assert!(p3.items[2].is_demoted);

        // After 30s demotion expires -> SF0906 returns to #1
        let (p4, _) = engine.evaluate(Some(&pose), &pack, &progress, &cfg, true, 43_000);
        assert_eq!(p4.items[0].id, "SF0906");
        assert!(!p4.items[0].is_demoted);

        // Elevation filter sync: filter to "indoor" only keeps SF0906 (built-in indoor)
        cfg.elevation_filter = "indoor".to_string();
        let (p5, _) = engine.evaluate(Some(&pose), &pack, &progress, &cfg, true, 44_000);
        assert_eq!(p5.items.len(), 1);
        assert_eq!(p5.items[0].id, "SF0906");
    }

    #[test]
    fn hotkey_conflict_state_propagates_without_spurious_reemits() {
        let m1 = make_surface_marker("SF0906", "chest_safe", "保险箱-首冠区", 2008.0, 3000.0, None, None, vec![]);
        let m2 = make_surface_marker("FC0905", "Chest_Medium", "精工宝箱-首冠区", 2014.0, 3000.0, None, None, vec![]);
        let pack = make_test_pack(vec![m1.clone(), m2]);
        let mut progress = ProgressStore::default();
        let cfg = AppConfig::default();
        let mut engine = ProximityEngine::new();
        let pose = HudPoseInput {
            target_kind: "surface".into(),
            scene_id: None,
            floor_id: None,
            lat: 2000.0,
            lng: 3000.0,
            heading_deg: 0.0,
            in_room: false,
        };

        let (_, emit1) = engine.evaluate(Some(&pose), &pack, &progress, &cfg, true, 10_000);
        assert!(emit1);
        assert!(engine.apply_hotkey_conflicts(vec![1], false));
        assert_eq!(engine.current_snapshot().hotkey_conflict_slots, vec![1]);
        assert!(!engine.current_snapshot().undo_hotkey_conflict);

        // Steady-state next tick must keep conflict info without spurious re-emit
        let (_, emit2) = engine.evaluate(Some(&pose), &pack, &progress, &cfg, true, 10_125);
        assert!(!emit2);
        assert!(!engine.apply_hotkey_conflicts(vec![1], false));

        // Quick-mark triggers undo bar; undo hotkey conflict surfaces and clears on undo expiry
        progress.set_collected(&["SF0906".to_string()], true, None);
        engine.record_quick_mark(&m1, "indoor", "室内", 10_200);
        let (_, emit3) = engine.evaluate(Some(&pose), &pack, &progress, &cfg, true, 10_250);
        assert!(emit3);
        assert!(engine.apply_hotkey_conflicts(vec![], true));
        assert!(engine.current_snapshot().undo_hotkey_conflict);
        assert!(engine.current_snapshot().hotkey_conflict_slots.is_empty());

        // After 5s undo TTL expires, undo conflict clears automatically
        let (p_exp, emit4) = engine.evaluate(Some(&pose), &pack, &progress, &cfg, true, 16_000);
        assert!(emit4);
        assert!(p_exp.undo.is_none());
        assert!(!p_exp.undo_hotkey_conflict);
    }

    #[test]
    fn pinned_tracking_card_continuous_radius_and_deferred_mode_work() {
        use crate::navigation::NavigationEngine;

        let m_far_pin = make_surface_marker(
            "SF_PIN",
            "chest_safe",
            "保险箱-钟楼阁楼",
            2180.0, // far outside default 0.36 * 108.8 = ~39px radius
            3000.0,
            None,
            None,
            vec!["4721"],
        );
        let m_near_def = make_surface_marker(
            "DEFER_1",
            "chest_gold",
            "金色宝箱-商业区",
            2010.0,
            3000.0,
            None,
            None,
            vec![],
        );
        let m_mid = make_surface_marker(
            "MID_1",
            "chest_white",
            "普通宝箱-商业区",
            2055.0, // ~55px -> r_frac = 0.505 (hidden at 0.36, visible at 0.65)
            3000.0,
            None,
            None,
            vec![],
        );

        let pack = make_test_pack(vec![m_far_pin.clone(), m_near_def, m_mid]);
        let mut progress = ProgressStore::default();
        progress.set_deferred("DEFER_1", true, Some("缺前置"));

        let mut cfg = AppConfig::default();
        cfg.hud_radius_frac = 0.36;
        cfg.hud_deferred_mode = "hide".to_string();

        let pose_far = HudPoseInput {
            target_kind: "surface".into(),
            scene_id: None,
            floor_id: None,
            lat: 2000.0,
            lng: 3000.0,
            heading_deg: 0.0,
            in_room: false,
        };

        let mut nav = NavigationEngine::new();
        nav.pin_marker("SF_PIN".to_string(), true);
        let nav_far = nav.resolve(Some(&pose_far), &pack, &progress);

        let mut engine = ProximityEngine::new();
        let (p1, _) = engine.evaluate_with_navigation(
            Some(&pose_far),
            &pack,
            &progress,
            &cfg,
            Some(&nav_far),
            true,
            10_000,
        );
        // Far pin still keeps HUD visible; DEFER_1 hidden; MID_1 outside 0.36 radius
        assert!(p1.visible);
        assert!(p1.items.is_empty());
        let pin1 = p1.pinned.as_ref().expect("pinned card should be present");
        assert_eq!(pin1.marker_id, "SF_PIN");
        assert_eq!(pin1.stage_label, "正在追踪收集");
        assert!(!pin1.in_proximity);
        assert_eq!(pin1.slot_index, None);
        assert_eq!(pin1.passwords, vec!["4721"]);

        // Expand continuous radius to 0.65 + switch deferred to demote
        cfg.hud_radius_frac = 0.65;
        cfg.hud_deferred_mode = "demote".to_string();
        let (p2, _) = engine.evaluate_with_navigation(
            Some(&pose_far),
            &pack,
            &progress,
            &cfg,
            Some(&nav_far),
            true,
            10_200,
        );
        assert_eq!(p2.items.len(), 2);
        assert_eq!(p2.items[0].id, "MID_1");
        assert!(!p2.items[0].is_deferred);
        assert_eq!(p2.items[1].id, "DEFER_1", "Deferred item must sink to bottom");
        assert!(p2.items[1].is_deferred);

        // Walk right next to SF_PIN -> pinned claims slot 0 (Alt+1) and never duplicates in items
        let pose_near_pin = HudPoseInput {
            target_kind: "surface".into(),
            scene_id: None,
            floor_id: None,
            lat: 2170.0,
            lng: 3000.0,
            heading_deg: 0.0,
            in_room: false,
        };
        let nav_near = nav.resolve(Some(&pose_near_pin), &pack, &progress);
        let (p3, _) = engine.evaluate_with_navigation(
            Some(&pose_near_pin),
            &pack,
            &progress,
            &cfg,
            Some(&nav_near),
            true,
            10_500,
        );
        let pin3 = p3.pinned.as_ref().expect("pinned card present near target");
        assert!(pin3.in_proximity);
        assert_eq!(pin3.slot_index, Some(0));
        assert!(p3.items.iter().all(|it| it.id != "SF_PIN"));
        assert_eq!(engine.slot_marker_id(0).as_deref(), Some("SF_PIN"));
    }

    #[test]
    fn pinned_elevation_override_change_triggers_reemit_and_hud_tick_perf_benchmark() {
        let mut markers: Vec<MarkerRecord> = Vec::with_capacity(1629);
        markers.push(make_surface_marker(
            "PIN_ELEV",
            "chest_safe",
            "保险箱-首冠区",
            2050.0,
            3000.0,
            None,
            None,
            vec!["1234"],
        ));
        for i in 1..1507 {
            let lat = ((i * 73) % 4000) as f64;
            let lng = ((i * 137) % 6000) as f64;
            markers.push(make_surface_marker(
                &format!("M_{:04}", i),
                "chest_gold",
                "宝箱-首冠区",
                lat,
                lng,
                None,
                None,
                Vec::new(),
            ));
        }
        for i in 0..122 {
            let mut m = make_surface_marker(
                &format!("IND_{:03}", i),
                "chest_gold",
                "下水道宝箱",
                0.0,
                0.0,
                None,
                None,
                Vec::new(),
            );
            m.indoor = Some(IndoorPlacement {
                s: "sewer_a".into(),
                f: "f1".into(),
                x: ((i * 29) % 900) as f64,
                y: ((i * 43) % 700) as f64,
            });
            markers.push(m);
        }
        let pack = make_test_pack(markers);
        let mut progress = ProgressStore::default();
        let cfg = AppConfig::default();
        let mut nav = crate::navigation::NavigationEngine::new();
        nav.pin_marker("PIN_ELEV".into(), false);

        let pose = HudPoseInput {
            target_kind: "surface".into(),
            scene_id: None,
            floor_id: None,
            lat: 2000.0,
            lng: 3000.0,
            heading_deg: 0.0,
            in_room: false,
        };
        let mut engine = ProximityEngine::new();
        let nav1 = nav.resolve(Some(&pose), &pack, &progress);
        let (p1, emit1) = engine.evaluate_with_navigation(
            Some(&pose),
            &pack,
            &progress,
            &cfg,
            Some(&nav1),
            true,
            10_000,
        );
        assert!(emit1);
        assert_eq!(p1.pinned.as_ref().unwrap().elevation_level, "unknown");

        // Changing elevation override on the pinned target must trigger should_emit == true
        progress.elevation_overrides.insert("PIN_ELEV".into(), "high".into());
        let nav2 = nav.resolve(Some(&pose), &pack, &progress);
        let (p2, emit2) = engine.evaluate_with_navigation(
            Some(&pose),
            &pack,
            &progress,
            &cfg,
            Some(&nav2),
            true,
            10_125,
        );
        assert!(emit2, "Updating pinned marker elevation override must trigger HUD re-emit");
        assert_eq!(p2.pinned.as_ref().unwrap().elevation_level, "high");

        // Performance benchmark: 200 full 8Hz HUD evaluations over 1,629 markers
        let t0 = std::time::Instant::now();
        for step in 0..200u64 {
            let p_step = HudPoseInput {
                target_kind: "surface".into(),
                scene_id: None,
                floor_id: None,
                lat: 2000.0 + (step as f64) * 0.5,
                lng: 3000.0 + (step as f64) * 0.3,
                heading_deg: (step as f64 * 3.0) % 360.0,
                in_room: false,
            };
            let _ = engine.evaluate_with_navigation(
                Some(&p_step),
                &pack,
                &progress,
                &cfg,
                Some(&nav2),
                true,
                10_200 + step * 125,
            );
        }
        let avg_us = t0.elapsed().as_secs_f64() * 1_000_000.0 / 200.0;
        println!("BENCH ProximityEngine 1,629 markers (indexed + cached): avg={:.1} us/tick", avg_us);
        assert!(
            avg_us < 800.0,
            "HUD evaluation too slow: avg={:.1} us/tick",
            avg_us
        );
    }

    #[test]
    fn generation_key_invalidates_meta_cache_on_same_count_pack_reload() {
        let mut pack_a = make_test_pack(vec![make_surface_marker(
            "M1",
            "chest_gold",
            "旧名黄金箱",
            2005.0,
            3000.0,
            None,
            None,
            Vec::new(),
        )]);
        pack_a.rebuild_runtime_index();

        let mut pack_b = make_test_pack(vec![make_surface_marker(
            "M1",
            "chest_gold",
            "更新后黄金箱",
            2005.0,
            3000.0,
            None,
            None,
            Vec::new(),
        )]);
        pack_b.rebuild_runtime_index();
        assert_ne!(
            pack_a.runtime_index.generation,
            pack_b.runtime_index.generation,
            "Distinct rebuilt packs must get unique monotonic generations"
        );

        let progress = ProgressStore::default();
        let cfg = AppConfig::default();
        let pose = HudPoseInput {
            target_kind: "surface".into(),
            scene_id: None,
            floor_id: None,
            lat: 2000.0,
            lng: 3000.0,
            heading_deg: 0.0,
            in_room: false,
        };

        let mut engine = ProximityEngine::new();
        let (p1, _) = engine.evaluate(Some(&pose), &pack_a, &progress, &cfg, true, 1000);
        assert_eq!(p1.items.len(), 1);
        assert_eq!(p1.items[0].name, "旧名黄金箱");

        // Replacing pack with same marker count must invalidate cached_hud_meta cleanly via generation
        let (p2, emit2) = engine.evaluate(Some(&pose), &pack_b, &progress, &cfg, true, 1200);
        assert!(emit2);
        assert_eq!(p2.items[0].name, "更新后黄金箱");

        // Unchanged hotkey conflicts must early-return false without spurious re-emits
        assert!(!engine.apply_hotkey_conflicts(Vec::new(), false));
        assert!(engine.apply_hotkey_conflicts(vec![0], false));
        assert!(!engine.apply_hotkey_conflicts(vec![0], false));
        assert!(engine.apply_hotkey_conflicts(Vec::new(), false));
    }

    #[test]
    fn quick_peek_prioritizes_sewer_entry_then_pinned_then_nearby_with_photo() {
        let nearby_no_img = ProximityHudItem {
            id: "N1".into(),
            slot_index: 0,
            item_id: "chest_white".into(),
            name: "白箱".into(),
            region: "首冠区".into(),
            elevation_level: "ground".into(),
            elevation_short_label: "平层".into(),
            elevation_detail_tag: "街面平层".into(),
            rel_deg: 0.0,
            sector_idx: Some(0),
            dir_label: "正前".into(),
            distance_tier_key: "very_close".into(),
            distance_tier: "极近".into(),
            show_arrow: true,
            deadzone: false,
            in_room: false,
            passwords: vec![],
            warning_text: None,
            note_excerpt: Some("角落后面".into()),
            image: None,
            is_demoted: false,
            is_deferred: false,
        };
        let nearby_with_img = ProximityHudItem {
            id: "N2".into(),
            slot_index: 1,
            image: Some("./assets/screenshots/n2.webp".into()),
            ..nearby_no_img.clone()
        };

        // 1. Pinned sewer entry stage wins even when nearby items have photos
        let snap_sewer = ProximityHudPayload {
            visible: true,
            pinned: Some(ProximityHudPinnedItem {
                marker_id: "S1".into(),
                slot_index: None,
                in_proximity: false,
                item_id: "chest_safe".into(),
                name: "地下保险箱".into(),
                region: "中心环塔".into(),
                elevation_level: "low".into(),
                elevation_short_label: "低处".into(),
                stage: "to_sewer_entry".into(),
                stage_label: "先去下水道入口".into(),
                stage_subtext: Some("进下水道后自动切 地下一层".into()),
                rel_deg: 12.0,
                sector_idx: Some(0),
                dir_label: "正前".into(),
                distance_meters: Some(45),
                distance_text: "约 45m".into(),
                show_arrow: true,
                passwords: vec!["1234".into()],
                floor_label: Some("地下一层".into()),
                entry_id: Some("SE1201".into()),
                entry_scene_name: Some("中心环塔·下水道".into()),
                image: Some("./assets/screenshots/Central Toroid/SE1201.webp".into()),
                note_excerpt: None,
                warning_text: None,
            }),
            items: vec![nearby_no_img.clone(), nearby_with_img.clone()],
            ..ProximityHudPayload::default()
        };
        let peek1 = build_quick_peek_payload(&snap_sewer, "hold", "Alt+Q", true);
        assert_eq!(peek1.source_kind, "pinned_sewer_entry");
        assert_eq!(peek1.entry_id.as_deref(), Some("SE1201"));
        assert_eq!(
            peek1.image.as_deref(),
            Some("./assets/screenshots/Central Toroid/SE1201.webp")
        );

        // 2. No pinned target -> skips N1 (no photo) and picks N2 (first nearby with photo)
        let snap_nearby = ProximityHudPayload {
            visible: true,
            items: vec![nearby_no_img.clone(), nearby_with_img.clone()],
            ..ProximityHudPayload::default()
        };
        let peek2 = build_quick_peek_payload(&snap_nearby, "toggle", "Alt+Q", true);
        assert_eq!(peek2.source_kind, "nearby_marker");
        assert_eq!(peek2.marker_id.as_deref(), Some("N2"));
        assert_eq!(peek2.mode, "toggle");

        // 3. Only photo-less nearby item -> falls back cleanly to text/note card
        let snap_text = ProximityHudPayload {
            visible: true,
            items: vec![nearby_no_img],
            ..ProximityHudPayload::default()
        };
        let peek3 = build_quick_peek_payload(&snap_text, "hold", "Alt+Q", true);
        assert_eq!(peek3.source_kind, "nearby_marker");
        assert_eq!(peek3.marker_id.as_deref(), Some("N1"));
        assert!(peek3.image.is_none());

        // 4. Empty HUD -> empty source_kind
        let peek_empty = build_quick_peek_payload(&ProximityHudPayload::default(), "hold", "Alt+Q", true);
        assert_eq!(peek_empty.source_kind, "empty");
    }

    #[test]
    fn quick_peek_on_demand_works_with_hud_disabled_no_pose_and_password_filter() {
        use crate::navigation::NavigationEngine;

        let mut m_plain = make_surface_marker(
            "PLAIN_1",
            "chest_gold",
            "普通宝箱-首冠区",
            2005.0,
            3000.0,
            Some("就在路边"),
            None,
            vec![],
        );
        m_plain.image = Some("./assets/screenshots/plain.webp".into());

        let mut m_safe = make_surface_marker(
            "SAFE_1",
            "chest_safe",
            "保险箱-首冠区",
            2012.0,
            3000.0,
            Some("墙壁提示密码 4321"),
            None,
            vec!["4321"],
        );
        m_safe.image = Some("./assets/screenshots/safe.webp".into());

        let pack = make_test_pack(vec![m_plain.clone(), m_safe.clone()]);
        let progress = ProgressStore::default();
        let mut cfg = AppConfig::default();
        cfg.only_with_password = true;

        let pose = HudPoseInput {
            target_kind: "surface".into(),
            scene_id: None,
            floor_id: None,
            lat: 2000.0,
            lng: 3000.0,
            heading_deg: 0.0,
            in_room: false,
        };

        let mut engine = ProximityEngine::new();
        // 1. Regular HUD evaluation honors only_with_password
        let (hud_pwd, _) = engine.evaluate_with_navigation(
            Some(&pose),
            &pack,
            &progress,
            &cfg,
            None,
            true,
            10_000,
        );
        assert_eq!(hud_pwd.items.len(), 1);
        assert_eq!(hud_pwd.items[0].id, "SAFE_1");

        // 2. HUD disabled -> regular evaluate returns hidden/empty, but evaluate_quick_peek_on_demand still finds SAFE_1
        cfg.hud_enabled = false;
        let (hud_off, _) = engine.evaluate_with_navigation(
            Some(&pose),
            &pack,
            &progress,
            &cfg,
            None,
            true,
            10_100,
        );
        assert!(!hud_off.visible);
        assert!(hud_off.items.is_empty());

        let peek_snap = engine.evaluate_quick_peek_on_demand(
            Some(&pose),
            &pack,
            &progress,
            &cfg,
            None,
            10_200,
        );
        assert_eq!(peek_snap.items.len(), 1);
        assert_eq!(peek_snap.items[0].id, "SAFE_1");
        let peek_payload = build_quick_peek_payload(&peek_snap, "hold", "Alt+Q", true);
        assert_eq!(peek_payload.source_kind, "nearby_marker");
        assert_eq!(peek_payload.marker_id.as_deref(), Some("SAFE_1"));

        // 3. No live pose at all (pose == None) + pinned target -> evaluate_quick_peek_on_demand STILL resolves pinned target!
        let mut nav = NavigationEngine::new();
        nav.pin_marker("PLAIN_1".into(), false);
        let nav_state = nav.resolve(None, &pack, &progress);
        let peek_no_pose = engine.evaluate_quick_peek_on_demand(
            None,
            &pack,
            &progress,
            &cfg,
            Some(&nav_state),
            10_300,
        );
        assert!(peek_no_pose.pinned.is_some());
        let peek_pinned_payload = build_quick_peek_payload(&peek_no_pose, "hold", "Alt+Q", true);
        assert_eq!(peek_pinned_payload.source_kind, "pinned_marker");
        assert_eq!(peek_pinned_payload.marker_id.as_deref(), Some("PLAIN_1"));
        assert_eq!(
            peek_pinned_payload.image.as_deref(),
            Some("./assets/screenshots/plain.webp")
        );

        // 4. Quick-mark undo carries item_id for localized frontend labels
        cfg.hud_enabled = true;
        engine.record_quick_mark(&m_safe, "indoor", "室内", 10_400);
        let (hud_undo, _) = engine.evaluate(Some(&pose), &pack, &progress, &cfg, true, 10_500);
        let undo = hud_undo.undo.as_ref().expect("undo entry should exist");
        assert_eq!(undo.marker_id, "SAFE_1");
        assert_eq!(undo.item_id, "chest_safe");

        let mut deferred = progress.clone();
        deferred.set_deferred("PLAIN_1", true, None);
        let mut only_deferred = cfg.clone();
        only_deferred.only_deferred = true;
        only_deferred.hidden_item_ids.push("chest_gold".into());
        only_deferred.elevation_filter = "elevated".into();
        let mut filtered_engine = ProximityEngine::new();
        let (hud, _) = filtered_engine.evaluate(
            Some(&pose), &pack, &deferred, &only_deferred, true, 11_000,
        );
        assert_eq!(hud.items.len(), 1);
        assert_eq!(hud.items[0].id, "PLAIN_1");
        only_deferred.hud_enabled = false;
        let peek = filtered_engine.evaluate_quick_peek_on_demand(
            Some(&pose), &pack, &deferred, &only_deferred, None, 11_100,
        );
        assert_eq!(peek.items.len(), 1);
        assert_eq!(peek.items[0].id, "PLAIN_1");

        // 5. payloads_differ detects pinned note/warning/floor changes and item distance_tier_key changes
        let mut a = peek_no_pose.clone();
        let mut b = peek_no_pose;
        assert!(!payloads_differ(&a, &b));
        b.pinned.as_mut().unwrap().note_excerpt = Some("补充攻略".into());
        assert!(payloads_differ(&a, &b));
        a.pinned.as_mut().unwrap().note_excerpt = Some("补充攻略".into());
        b.pinned.as_mut().unwrap().warning_text = Some("夜间限定".into());
        assert!(payloads_differ(&a, &b));
        a.pinned.as_mut().unwrap().warning_text = Some("夜间限定".into());
        b.pinned.as_mut().unwrap().floor_label = Some("B2".into());
        assert!(payloads_differ(&a, &b));

        // 6. Active route info propagates to HUD payload and triggers diff when middle/last stop changes
        let mut route_engine = ProximityEngine::new();
        let route_a = ProximityHudRouteInfo {
            mode: "shortest".into(),
            total_stops: 4,
            remaining_stops: 4,
            completed_stops: 0,
            remaining_crystals: 85,
            meters: 320,
            next_stop_name: Some("普通宝箱".into()),
        };
        let (p1, ch1) = route_engine.evaluate_with_navigation_and_route(
            Some(&pose),
            &pack,
            &progress,
            &cfg,
            Some(&nav_state),
            Some(&route_a),
            true,
            12_000,
        );
        assert!(ch1);
        assert_eq!(p1.route.as_ref(), Some(&route_a));
        assert_eq!(p1.pinned.as_ref().map(|x| x.marker_id.as_str()), Some("PLAIN_1"));

        let (_p2, ch2) = route_engine.evaluate_with_navigation_and_route(
            Some(&pose),
            &pack,
            &progress,
            &cfg,
            Some(&nav_state),
            Some(&route_a),
            true,
            12_100,
        );
        assert!(!ch2, "identical route & pose should not trigger redundant HUD emit");

        let route_b = ProximityHudRouteInfo {
            remaining_stops: 3,
            completed_stops: 1,
            meters: 260,
            ..route_a
        };
        let (p3, ch3) = route_engine.evaluate_with_navigation_and_route(
            Some(&pose),
            &pack,
            &progress,
            &cfg,
            Some(&nav_state),
            Some(&route_b),
            true,
            12_200,
        );
        assert!(ch3, "collecting middle/last stop must re-emit updated HUD route info");
        assert_eq!(p3.route.as_ref(), Some(&route_b));

        let (p4, ch4) = route_engine.evaluate_with_navigation_and_route(
            Some(&pose),
            &pack,
            &progress,
            &cfg,
            Some(&nav_state),
            None,
            true,
            12_300,
        );
        assert!(ch4);
        assert!(p4.route.is_none());
    }
}
