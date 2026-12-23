use crate::pack_loader::{point_in_polygon, MarkerRecord, PackData};
use crate::storage::{
    normalize_elevation_filter, normalize_hud_hotkey_modifier, normalize_hud_radius_preset,
    AppConfig, ProgressStore, VALID_ELEVATION_LEVELS,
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
    pub dir_label: String,
    pub distance_tier: String,
    pub show_arrow: bool,
    pub deadzone: bool,
    pub in_room: bool,
    pub passwords: Vec<String>,
    pub warning_text: Option<String>,
    pub note_excerpt: Option<String>,
    pub image: Option<String>,
    pub is_demoted: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProximityHudUndo {
    pub marker_id: String,
    pub name: String,
    pub elevation_level: String,
    pub elevation_short_label: String,
    pub expires_at_ms: u64,
    pub remaining_ms: u64,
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
    name: String,
    elevation_level: String,
    elevation_short_label: String,
    expires_at_ms: u64,
}

pub struct ProximityEngine {
    motion_states: HashMap<String, MarkerMotionState>,
    last_displayed_ids: HashSet<String>,
    last_marked: Option<QuickUndoEntry>,
    demoted_ids: HashMap<String, u64>,
    last_marked_elevation: Option<(String, u64)>,
    last_hotkey_conflict_slots: Vec<usize>,
    last_undo_hotkey_conflict: bool,
    last_emitted: Option<ProximityHudPayload>,
    current_snapshot: ProximityHudPayload,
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
            last_displayed_ids: HashSet::new(),
            last_marked: None,
            demoted_ids: HashMap::new(),
            last_marked_elevation: None,
            last_hotkey_conflict_slots: Vec::new(),
            last_undo_hotkey_conflict: false,
            last_emitted: None,
            current_snapshot: ProximityHudPayload::default(),
        }
    }

    pub fn current_snapshot(&self) -> ProximityHudPayload {
        self.current_snapshot.clone()
    }

    pub fn apply_hotkey_conflicts(&mut self, failed_slots: Vec<usize>, undo_conflict: bool) -> bool {
        let active = self.current_snapshot.visible && self.current_snapshot.hotkey_enabled;
        let item_count = self.current_snapshot.items.len();
        let next_slots: Vec<usize> = if active {
            failed_slots.into_iter().filter(|&i| i < item_count).collect()
        } else {
            Vec::new()
        };
        let next_undo = active && self.current_snapshot.undo.is_some() && undo_conflict;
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
        self.current_snapshot
            .items
            .get(slot_index)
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
        self.demoted_ids.remove(&marker.id);
        self.last_marked_elevation = Some((elevation_level.to_string(), now_ms));
        self.last_marked = Some(QuickUndoEntry {
            marker_id: marker.id.clone(),
            name: format_hud_marker_name(marker),
            elevation_level: elevation_level.to_string(),
            elevation_short_label: elevation_short_label.to_string(),
            expires_at_ms: now_ms.saturating_add(UNDO_TTL_MS),
        });
    }

    pub fn consume_quick_undo(&mut self, now_ms: u64) -> Option<String> {
        let entry = self.last_marked.take()?;
        if now_ms >= entry.expires_at_ms {
            return None;
        }
        self.demoted_ids
            .insert(entry.marker_id.clone(), now_ms.saturating_add(DEMOTE_TTL_MS));
        Some(entry.marker_id)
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
        let radius_frac = radius_frac_for_preset(&normalize_hud_radius_preset(&config.hud_radius_preset));
        let exit_radius_frac = radius_frac * 1.08;
        let max_items = (config.hud_max_items as usize).clamp(1, 5);
        let elev_filter = normalize_elevation_filter(&config.elevation_filter);
        let hidden_set: HashSet<&str> = config.hidden_item_ids.iter().map(String::as_str).collect();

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

        let momentum_elev = self
            .last_marked_elevation
            .as_ref()
            .filter(|(_, ts)| now_ms.saturating_sub(*ts) <= ELEVATION_MOMENTUM_TTL_MS)
            .map(|(lv, _)| lv.as_str());

        struct RankedCandidate {
            demoted_rank: u8,
            room_rank: u8,
            score: f64,
            r_frac: f64,
            item: ProximityHudItem,
        }

        let mut candidates: Vec<RankedCandidate> = Vec::new();

        for marker in &pack.markers {
            if progress.collected_ids.contains(&marker.id) {
                continue;
            }
            if hidden_set.contains(marker.item_id.as_str()) {
                continue;
            }

            let (m_lat, m_lng) = if is_indoor_layer {
                let Some(ind) = &marker.indoor else {
                    continue;
                };
                if Some(ind.s.as_str()) != pose.scene_id.as_deref()
                    || Some(ind.f.as_str()) != pose.floor_id.as_deref()
                {
                    continue;
                }
                let (_, _, fl_h) = active_floor.unwrap();
                (fl_h - ind.y, ind.x)
            } else {
                if marker.indoor.is_some() {
                    continue;
                }
                (marker.pos[0], marker.pos[1])
            };

            let dist_px = (m_lat - pose.lat).hypot(m_lng - pose.lng);
            let r_frac = dist_px / minimap_r;
            let was_displayed = self.last_displayed_ids.contains(&marker.id);
            let max_r = if was_displayed {
                exit_radius_frac
            } else {
                radius_frac
            };
            if r_frac > max_r {
                continue;
            }

            let elev = resolve_marker_elevation(marker, &progress.elevation_overrides);
            if !matches_elevation_filter(&elev.level, &elev_filter) {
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

            let warning_text = extract_warning_text(marker);
            let user_note = progress.notes.get(&marker.id).map(String::as_str);
            let note_excerpt = extract_note_excerpt(marker, user_note, warning_text.as_deref());

            candidates.push(RankedCandidate {
                demoted_rank,
                room_rank,
                score,
                r_frac,
                item: ProximityHudItem {
                    id: marker.id.clone(),
                    slot_index: 0,
                    item_id: marker.item_id.clone(),
                    name: format_hud_marker_name(marker),
                    region: marker.resolved_region.clone(),
                    elevation_level: elev.level,
                    elevation_short_label: elev.short_label,
                    elevation_detail_tag: elev.detail_tag,
                    rel_deg: (smoothed_rel_deg * 10.0).round() / 10.0,
                    dir_label,
                    distance_tier: tier,
                    show_arrow,
                    deadzone,
                    in_room: pose.in_room,
                    passwords: marker.passwords.clone(),
                    warning_text,
                    note_excerpt,
                    image: marker.image.clone(),
                    is_demoted,
                },
            });
        }

        candidates.sort_by(|a, b| {
            a.demoted_rank
                .cmp(&b.demoted_rank)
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

        candidates.truncate(max_items);

        let mut items: Vec<ProximityHudItem> = Vec::with_capacity(candidates.len());
        self.last_displayed_ids.clear();
        for (idx, mut c) in candidates.into_iter().enumerate() {
            c.item.slot_index = idx;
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
                .unwrap_or_else(|| "白银之城".to_string());
            if pose.in_room {
                format!("{} · 室内", base_reg)
            } else {
                base_reg
            }
        };

        let visible = !items.is_empty() || undo_payload.is_some();
        let conflict_slots: Vec<usize> = if visible && hk_enabled {
            self.last_hotkey_conflict_slots
                .iter()
                .copied()
                .filter(|&i| i < items.len())
                .collect()
        } else {
            Vec::new()
        };
        let undo_conflict = visible && hk_enabled && undo_payload.is_some() && self.last_undo_hotkey_conflict;
        let next = ProximityHudPayload {
            visible,
            in_room: pose.in_room,
            region_label,
            hotkey_enabled: hk_enabled,
            hotkey_modifier: hk_modifier,
            hotkey_conflict_slots: conflict_slots,
            undo_hotkey_conflict: undo_conflict,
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
}

fn payloads_differ(a: &ProximityHudPayload, b: &ProximityHudPayload) -> bool {
    if a.visible != b.visible
        || a.in_room != b.in_room
        || a.region_label != b.region_label
        || a.hotkey_enabled != b.hotkey_enabled
        || a.hotkey_modifier != b.hotkey_modifier
        || a.hotkey_conflict_slots != b.hotkey_conflict_slots
        || a.undo_hotkey_conflict != b.undo_hotkey_conflict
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

    for (ia, ib) in a.items.iter().zip(b.items.iter()) {
        if ia.id != ib.id
            || ia.slot_index != ib.slot_index
            || ia.item_id != ib.item_id
            || ia.name != ib.name
            || ia.elevation_level != ib.elevation_level
            || ia.elevation_short_label != ib.elevation_short_label
            || ia.dir_label != ib.dir_label
            || ia.distance_tier != ib.distance_tier
            || ia.show_arrow != ib.show_arrow
            || ia.deadzone != ib.deadzone
            || ia.in_room != ib.in_room
            || ia.passwords != ib.passwords
            || ia.warning_text != ib.warning_text
            || ia.note_excerpt != ib.note_excerpt
            || ia.image != ib.image
            || ia.is_demoted != ib.is_demoted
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
        PackData {
            pack_dir: String::new(),
            map_width: 6144,
            map_height: 4096,
            categories: Vec::new(),
            markers,
            regions: Vec::new(),
            indoor: IndoorData {
                scenes: vec![IndoorScene {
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
        }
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
}
