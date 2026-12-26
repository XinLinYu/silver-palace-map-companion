use crate::vision_sync::{
    MinimapHint, MinimapMatchResult, CANONICAL_INDOOR_MAP_PX_PER_HUD_PX,
    CANONICAL_MAP_PX_PER_HUD_PX,
};
use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_RETAIN_MS: u64 = 30 * 60 * 1000;
const MAX_POINTS_TOTAL: usize = 7200;
const MIN_TRAIL_STEP_PX: f64 = 1.1;
const COLD_START_CONFIRM_FRAMES: usize = 2;
const OCCLUSION_RESUME_CONFIRM_FRAMES: usize = 2;
const TELEPORT_CONFIRM_FRAMES: usize = 3;
const OCCLUSION_CONTINUE_RADIUS_PX: f64 = 14.0;
pub const NO_HUD_UNAVAILABLE_STREAK: u32 = 5;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackingAvailabilityPayload {
    /// `"idle"` | `"tracking"` | `"in_room"` | `"unavailable"`
    pub status: String,
    pub episode_id: u64,
}

impl Default for TrackingAvailabilityPayload {
    fn default() -> Self {
        Self {
            status: "idle".to_string(),
            episode_id: 0,
        }
    }
}

/// Deterministic availability state machine that distinguishes:
/// - `idle`: game not running or live tracking disabled
/// - `tracking`: actively locked on overworld or mapped underground sewer
/// - `in_room`: game HUD circular minimap + player chevron are visible, but interior is blank
///   or an unmapped indoor room — MUST NEVER trigger the "unavailable" Toast!
/// - `unavailable`: game is running & visible, top-left minimap is absent (menus, cutscenes,
///   story scenes), and it is NOT the in-game `M` big map.
#[derive(Debug, Clone)]
pub struct TrackingAvailabilityTracker {
    status: &'static str,
    episode_id: u64,
    no_hud_streak: u32,
}

impl Default for TrackingAvailabilityTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl TrackingAvailabilityTracker {
    pub fn new() -> Self {
        Self {
            status: "idle",
            episode_id: 0,
            no_hud_streak: 0,
        }
    }

    pub fn payload(&self) -> TrackingAvailabilityPayload {
        TrackingAvailabilityPayload {
            status: self.status.to_string(),
            episode_id: self.episode_id,
        }
    }

    #[inline]
    pub fn status_str(&self) -> &'static str {
        self.status
    }

    pub fn is_unavailable(&self) -> bool {
        self.status == "unavailable"
    }

    pub fn is_in_room(&self) -> bool {
        self.status == "in_room"
    }

    /// Resets to `idle` (game closed / tracking disabled). Returns `Some(payload)` if state changed.
    pub fn on_idle(&mut self) -> Option<TrackingAvailabilityPayload> {
        self.no_hud_streak = 0;
        if self.status != "idle" {
            self.status = "idle";
            Some(self.payload())
        } else {
            None
        }
    }

    /// Called when a valid overworld/underground match (or M-map match) succeeded.
    pub fn on_matched(&mut self) -> Option<TrackingAvailabilityPayload> {
        self.no_hud_streak = 0;
        if self.status != "tracking" {
            self.status = "tracking";
            Some(self.payload())
        } else {
            None
        }
    }

    /// Called whenever live 3D HUD circular minimap chrome is confirmed (even if dark void or
    /// unmapped room floorplan). Immediately clears any pending cutscene streak and exits `unavailable`.
    pub fn on_in_room(&mut self) -> Option<TrackingAvailabilityPayload> {
        self.no_hud_streak = 0;
        if self.status != "in_room" {
            self.status = "in_room";
            Some(self.payload())
        } else {
            None
        }
    }

    /// Clears consecutive no-HUD counter when HUD chevron+bezel are present during a transient miss.
    pub fn on_hud_present_transient(&mut self) -> Option<TrackingAvailabilityPayload> {
        self.no_hud_streak = 0;
        if self.status == "unavailable" {
            self.status = "in_room";
            Some(self.payload())
        } else {
            None
        }
    }

    /// Increments no-HUD streak on `NoPlayerChevron` / `NoCircularBezel`.
    /// Returns `true` when the debounce threshold is reached and caller should verify non-M-map
    /// before calling `confirm_unavailable()`.
    pub fn record_no_hud_frame(&mut self) -> bool {
        self.no_hud_streak = self.no_hud_streak.saturating_add(1);
        self.status != "unavailable" && self.no_hud_streak >= NO_HUD_UNAVAILABLE_STREAK
    }

    /// Commits `unavailable` (after confirming game is active and screen is not the M-map).
    pub fn confirm_unavailable(&mut self) -> Option<TrackingAvailabilityPayload> {
        if self.status != "unavailable" {
            self.status = "unavailable";
            self.episode_id = self.episode_id.saturating_add(1);
            Some(self.payload())
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrailPoint {
    pub lat: f64,
    pub lng: f64,
    pub timestamp_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrailSegment {
    pub target_kind: String,
    pub scene_id: Option<String>,
    pub floor_id: Option<String>,
    pub points: Vec<TrailPoint>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerPosePayload {
    pub matched: bool,
    pub tracking_active: bool,
    pub target_kind: String,
    pub scene_id: Option<String>,
    pub floor_id: Option<String>,
    pub lat_lng: Option<[f64; 2]>,
    pub heading_deg: f32,
    pub confidence: f32,
    pub teleported: bool,
    pub updated_at_ms: u64,
    pub segments: Vec<TrailSegment>,
    #[serde(default)]
    pub trail_incremental: bool,
    /// Inclusive lower bound for retained points when applying a live delta.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trail_start_ms: Option<u64>,
}

#[derive(Debug, Clone)]
struct PendingJump {
    target_kind: String,
    scene_id: Option<String>,
    floor_id: Option<String>,
    map_x: f64,
    map_y: f64,
    lat: f64,
    lng: f64,
    scale: f32,
    heading_deg: f32,
    map_rot_deg: f32,
    confidence: f32,
    timestamp_ms: u64,
}

#[derive(Debug, Clone)]
struct FilterState {
    target_kind: String,
    scene_id: Option<String>,
    floor_id: Option<String>,
    map_x: f64,
    map_y: f64,
    img_h: f64,
    scale: f32,
    heading_deg: f32,
    map_rot_deg: f32,
    confidence: f32,
    last_ts_ms: u64,
}

pub struct MinimapTrackerCore {
    filter: Option<FilterState>,
    cold_start_pending: Vec<PendingJump>,
    pending_jumps: Vec<PendingJump>,
    segments: Vec<TrailSegment>,
    occluded_streak: usize,
    had_occlusion_gap: bool,
    north_up_evidence: u32,
    last_teleported: bool,
    last_emitted_pos: Option<[f64; 2]>,
    last_emitted_heading: f32,
    last_emitted_seg_count: usize,
    emitted_seg_len: usize,
    emitted_last_seg_pts: usize,
    needs_full_sync: bool,
}

impl Default for MinimapTrackerCore {
    fn default() -> Self {
        Self::new()
    }
}

pub fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

impl MinimapTrackerCore {
    pub fn new() -> Self {
        Self {
            filter: None,
            cold_start_pending: Vec::new(),
            pending_jumps: Vec::new(),
            segments: Vec::new(),
            occluded_streak: 0,
            had_occlusion_gap: false,
            north_up_evidence: 0,
            last_teleported: false,
            last_emitted_pos: None,
            last_emitted_heading: 0.0,
            last_emitted_seg_count: 0,
            emitted_seg_len: 0,
            emitted_last_seg_pts: 0,
            needs_full_sync: true,
        }
    }

    pub fn clear_trail(&mut self) {
        self.segments.clear();
        self.last_emitted_seg_count = 0;
        self.emitted_seg_len = 0;
        self.emitted_last_seg_pts = 0;
        self.needs_full_sync = true;
        if let Some(f) = &self.filter {
            let lat = f.img_h - f.map_y;
            let lng = f.map_x;
            self.segments.push(TrailSegment {
                target_kind: f.target_kind.clone(),
                scene_id: f.scene_id.clone(),
                floor_id: f.floor_id.clone(),
                points: vec![TrailPoint {
                    lat,
                    lng,
                    timestamp_ms: f.last_ts_ms,
                }],
            });
        }
    }

    /// Marks that the minimap was occluded (overlay/menu/M-map/minimized).
    /// After 2 consecutive occluded ticks, flags `had_occlusion_gap` so resuming far away
    /// cleanly starts a new segment instead of drawing a fake straight line across buildings;
    /// clears pending jump buffers only after 4 ticks so brief glances do not drop transitions.
    pub fn mark_occluded_gap(&mut self) {
        self.occluded_streak = self.occluded_streak.saturating_add(1);
        if self.occluded_streak >= 2 {
            self.had_occlusion_gap = true;
        }
        if self.occluded_streak >= 4 {
            self.pending_jumps.clear();
            self.cold_start_pending.clear();
        }
    }

    pub fn has_occlusion_gap(&self) -> bool {
        self.had_occlusion_gap
    }

    pub fn is_north_up_confirmed(&self) -> bool {
        self.north_up_evidence >= 4
    }

    pub fn current_hint(&self) -> Option<MinimapHint> {
        let f = self.filter.as_ref()?;
        Some(MinimapHint {
            target_kind: f.target_kind.clone(),
            scene_id: f.scene_id.clone(),
            floor_id: f.floor_id.clone(),
            map_x: f.map_x,
            map_y: f.map_y,
            scale_map_per_screen: f.scale,
            heading_rad: f.heading_deg.to_radians(),
            map_rot_deg: f.map_rot_deg,
            roi_center: None,
        })
    }

    /// Returns a fast local verification hint for an unconfirmed jump or cold-start candidate
    /// so frames 2/3 confirm in < 0.5 ms locally instead of repeating heavy global searches.
    pub fn pending_hint(&self) -> Option<MinimapHint> {
        let pj = self
            .pending_jumps
            .last()
            .or_else(|| self.cold_start_pending.last())?;
        Some(MinimapHint {
            target_kind: pj.target_kind.clone(),
            scene_id: pj.scene_id.clone(),
            floor_id: pj.floor_id.clone(),
            map_x: pj.map_x,
            map_y: pj.map_y,
            scale_map_per_screen: pj.scale,
            heading_rad: pj.heading_deg.to_radians(),
            map_rot_deg: pj.map_rot_deg,
            roi_center: None,
        })
    }

    pub fn clear_pending_jumps(&mut self) {
        self.pending_jumps.clear();
        self.cold_start_pending.clear();
    }

    pub(crate) fn teleported(&self) -> bool {
        self.last_teleported
    }

    pub fn has_recent_pose(&self, now_ms: u64, max_age_ms: u64) -> bool {
        self.filter
            .as_ref()
            .map(|f| now_ms.saturating_sub(f.last_ts_ms) <= max_age_ms)
            .unwrap_or(false)
    }

    /// Returns the latest filtered player pose formatted for the proximity HUD engine.
    pub fn latest_hud_pose(&self, in_room: bool) -> Option<crate::proximity_hud::HudPoseInput> {
        let f = self.filter.as_ref()?;
        Some(crate::proximity_hud::HudPoseInput {
            target_kind: f.target_kind.clone(),
            scene_id: f.scene_id.clone(),
            floor_id: f.floor_id.clone(),
            lat: f.img_h - f.map_y,
            lng: f.map_x,
            heading_deg: f.heading_deg as f64,
            in_room,
        })
    }

    /// Returns `true` when the filtered pose moved >= 0.4px, rotated >= 2.5°, or split segments
    /// since the last UI emission (avoids redundant IPC redraws while stationary).
    pub fn should_emit_live_update(&mut self) -> bool {
        let Some(f) = &self.filter else {
            return false;
        };
        let moved = self
            .last_emitted_pos
            .map(|[lx, ly]| (f.map_x - lx).hypot(f.map_y - ly) >= 0.4)
            .unwrap_or(true);
        let turned = angle_diff_deg(f.heading_deg, self.last_emitted_heading) >= 2.5;
        let seg_changed = self.segments.len() != self.last_emitted_seg_count;
        if moved || turned || seg_changed || self.last_teleported {
            self.last_emitted_pos = Some([f.map_x, f.map_y]);
            self.last_emitted_heading = f.heading_deg;
            self.last_emitted_seg_count = self.segments.len();
            true
        } else {
            false
        }
    }

    /// Immediately calibrates player position & heading from an open in-game `M` big map alignment.
    /// Starts a clean separate trail segment whenever the calibrated pose is outside the continuous
    /// local radius or on a different map layer (never draws a cross-city straight jump).
    pub fn ingest_viewport_player_calibration(
        &mut self,
        target_kind: &str,
        scene_id: Option<String>,
        floor_id: Option<String>,
        map_pixel: [f64; 2],
        leaflet_pos: [f64; 2],
        heading_deg: f32,
        timestamp_ms: u64,
    ) -> bool {
        let [mx, my] = map_pixel;
        let [lat, lng] = leaflet_pos;
        if !mx.is_finite()
            || !my.is_finite()
            || !lat.is_finite()
            || !lng.is_finite()
            || !heading_deg.is_finite()
        {
            return false;
        }
        self.prune_old_points(timestamp_ms, MAX_RETAIN_MS);
        self.occluded_streak = 0;
        self.had_occlusion_gap = false;
        self.pending_jumps.clear();
        self.cold_start_pending.clear();

        let img_h = lat + my;

        let should_continue = self
            .filter
            .as_ref()
            .map(|prev| {
                prev.target_kind == target_kind
                    && prev.scene_id == scene_id
                    && prev.floor_id == floor_id
                    && (prev.map_x - mx).hypot(prev.map_y - my) <= OCCLUSION_CONTINUE_RADIUS_PX
            })
            .unwrap_or(false);

        let default_scale = if target_kind == "indoor" {
            CANONICAL_INDOOR_MAP_PX_PER_HUD_PX
        } else {
            CANONICAL_MAP_PX_PER_HUD_PX
        };
        let preserved_scale = self
            .filter
            .as_ref()
            .filter(|p| {
                p.target_kind == target_kind
                    && if target_kind == "indoor" {
                        (0.50..=1.35).contains(&p.scale)
                    } else {
                        (1.05..=2.00).contains(&p.scale)
                    }
            })
            .map(|p| p.scale)
            .unwrap_or(default_scale);
        let preserved_rot = self.filter.as_ref().map(|p| p.map_rot_deg).unwrap_or(0.0);

        self.filter = Some(FilterState {
            target_kind: target_kind.to_string(),
            scene_id: scene_id.clone(),
            floor_id: floor_id.clone(),
            map_x: mx,
            map_y: my,
            img_h,
            scale: preserved_scale,
            heading_deg: heading_deg.rem_euclid(360.0),
            map_rot_deg: preserved_rot,
            confidence: 0.92,
            last_ts_ms: timestamp_ms,
        });

        if should_continue {
            self.last_teleported = false;
            self.append_point_if_moved(target_kind, scene_id, floor_id, lat, lng, timestamp_ms);
        } else {
            self.last_teleported = true;
            self.start_new_segment(target_kind, scene_id, floor_id, lat, lng, timestamp_ms);
        }
        true
    }

    /// Ingests one minimap match result at `timestamp_ms`.
    /// Returns `true` when the filtered player pose updated meaningfully.
    pub fn ingest_observation(&mut self, obs: &MinimapMatchResult, timestamp_ms: u64) -> bool {
        self.last_teleported = false;
        self.prune_old_points(timestamp_ms, MAX_RETAIN_MS);

        if !obs.matched {
            if obs.occluded {
                self.mark_occluded_gap();
            }
            return false;
        }

        let (Some([obs_mx, obs_my]), Some([obs_lat, obs_lng])) =
            (obs.map_pixel, obs.leaflet_pos)
        else {
            return false;
        };
        if !obs_mx.is_finite()
            || !obs_my.is_finite()
            || !obs_lat.is_finite()
            || !obs_lng.is_finite()
            || !obs.heading_deg.is_finite()
            || !obs.map_rot_deg.is_finite()
            || !obs.confidence.is_finite()
        {
            return false;
        }
        let obs_img_h = obs_lat + obs_my;
        let default_obs_scale = if obs.target_kind == "indoor" {
            CANONICAL_INDOOR_MAP_PX_PER_HUD_PX
        } else {
            CANONICAL_MAP_PX_PER_HUD_PX
        };
        let obs_scale = obs
            .scale_map_per_screen
            .filter(|v| v.is_finite() && *v > 0.05)
            .unwrap_or(default_obs_scale);
        let obs_rot = obs.map_rot_deg.rem_euclid(360.0);
        self.occluded_streak = 0;

        let Some(prev) = self.filter.clone() else {
            // Cold-start lock: accept immediately on very strong confidence (>= 0.72),
            // otherwise require 2 coherent consecutive observations to prevent single-frame mislocks.
            if obs.confidence >= 0.72 {
                self.cold_start_pending.clear();
                self.had_occlusion_gap = false;
                self.filter = Some(FilterState {
                    target_kind: obs.target_kind.clone(),
                    scene_id: obs.scene_id.clone(),
                    floor_id: obs.floor_id.clone(),
                    map_x: obs_mx,
                    map_y: obs_my,
                    img_h: obs_img_h,
                    scale: obs_scale,
                    heading_deg: obs.heading_deg,
                    map_rot_deg: obs_rot,
                    confidence: obs.confidence,
                    last_ts_ms: timestamp_ms,
                });
                self.start_new_segment(
                    &obs.target_kind,
                    obs.scene_id.clone(),
                    obs.floor_id.clone(),
                    obs_lat,
                    obs_lng,
                    timestamp_ms,
                );
                return true;
            }

            let pj = PendingJump {
                target_kind: obs.target_kind.clone(),
                scene_id: obs.scene_id.clone(),
                floor_id: obs.floor_id.clone(),
                map_x: obs_mx,
                map_y: obs_my,
                lat: obs_lat,
                lng: obs_lng,
                scale: obs_scale,
                heading_deg: obs.heading_deg,
                map_rot_deg: obs_rot,
                confidence: obs.confidence,
                timestamp_ms,
            };
            let coherent = self.cold_start_pending.last().map(|last| {
                pending_jumps_coherent(last, &pj, 28.0)
            });
            match coherent {
                Some(true) => self.cold_start_pending.push(pj),
                _ => {
                    self.cold_start_pending.clear();
                    self.cold_start_pending.push(pj);
                }
            }
            if self.cold_start_pending.len() >= COLD_START_CONFIRM_FRAMES {
                let pending = std::mem::take(&mut self.cold_start_pending);
                let confirmed = pending.last().unwrap().clone();
                let first_pt = pending.first().unwrap().clone();
                self.had_occlusion_gap = false;
                self.filter = Some(FilterState {
                    target_kind: confirmed.target_kind.clone(),
                    scene_id: confirmed.scene_id.clone(),
                    floor_id: confirmed.floor_id.clone(),
                    map_x: confirmed.map_x,
                    map_y: confirmed.map_y,
                    img_h: confirmed.lat + confirmed.map_y,
                    scale: confirmed.scale,
                    heading_deg: confirmed.heading_deg,
                    map_rot_deg: confirmed.map_rot_deg,
                    confidence: confirmed.confidence,
                    last_ts_ms: confirmed.timestamp_ms,
                });
                self.start_new_segment(
                    &confirmed.target_kind,
                    confirmed.scene_id.clone(),
                    confirmed.floor_id.clone(),
                    first_pt.lat,
                    first_pt.lng,
                    first_pt.timestamp_ms,
                );
                for mid in pending.into_iter().skip(1) {
                    self.append_point_if_moved(
                        &confirmed.target_kind,
                        confirmed.scene_id.clone(),
                        confirmed.floor_id.clone(),
                        mid.lat,
                        mid.lng,
                        mid.timestamp_ms,
                    );
                }
                return true;
            }
            return false;
        };

        let same_view = prev.target_kind == obs.target_kind
            && prev.scene_id == obs.scene_id
            && prev.floor_id == obs.floor_id;

        let dt_secs = ((timestamp_ms.saturating_sub(prev.last_ts_ms)) as f64 / 1000.0).max(0.04);
        let raw_dist = (obs_mx - prev.map_x).hypot(obs_my - prev.map_y);

        // Case 1: Resuming after an occlusion gap or long tracking pause (> 1.8s)
        let resuming_from_gap = self.had_occlusion_gap || dt_secs > 1.8;
        if resuming_from_gap {
            if same_view && raw_dist <= OCCLUSION_CONTINUE_RADIUS_PX {
                self.had_occlusion_gap = false;
                self.pending_jumps.clear();
                let new_x = prev.map_x + 0.75 * (obs_mx - prev.map_x);
                let new_y = prev.map_y + 0.75 * (obs_my - prev.map_y);
                let smooth_heading = lerp_angle_deg(prev.heading_deg, obs.heading_deg, 0.70);
                self.update_north_up_evidence(prev.heading_deg, obs.heading_deg, obs_rot);
                self.filter = Some(FilterState {
                    target_kind: prev.target_kind,
                    scene_id: prev.scene_id,
                    floor_id: prev.floor_id,
                    map_x: new_x,
                    map_y: new_y,
                    img_h: obs_img_h,
                    scale: prev.scale * 0.75 + obs_scale * 0.25,
                    heading_deg: smooth_heading,
                    map_rot_deg: obs_rot,
                    confidence: obs.confidence,
                    last_ts_ms: timestamp_ms,
                });
                self.append_point_if_moved(
                    &obs.target_kind,
                    obs.scene_id.clone(),
                    obs.floor_id.clone(),
                    obs_img_h - new_y,
                    new_x,
                    timestamp_ms,
                );
                return true;
            }
            // Moved outside local continue radius during occlusion: confirm 2 coherent frames
            // and start a clean separate segment so we never draw a wall-piercing straight line.
            return self.queue_segment_jump(
                obs,
                obs_mx,
                obs_my,
                obs_lat,
                obs_lng,
                obs_scale,
                obs_rot,
                timestamp_ms,
                OCCLUSION_RESUME_CONFIRM_FRAMES,
                24.0,
            );
        }

        // Case 2: Continuous real-time tracking — zero-overshoot adaptive position smoothing
        let max_continuous_step = (14.0 + dt_secs * 38.0).min(42.0);

        if same_view && raw_dist <= max_continuous_step {
            self.pending_jumps.clear();
            let alpha = if raw_dist < 0.75 {
                0.25
            } else if raw_dist < 2.2 {
                0.25 + 0.57 * ((raw_dist - 0.75) / 1.45)
            } else {
                0.85
            };
            let new_x = prev.map_x + alpha * (obs_mx - prev.map_x);
            let new_y = prev.map_y + alpha * (obs_my - prev.map_y);
            let smooth_heading = lerp_angle_deg(prev.heading_deg, obs.heading_deg, 0.68);
            self.update_north_up_evidence(prev.heading_deg, obs.heading_deg, obs_rot);

            self.filter = Some(FilterState {
                target_kind: prev.target_kind,
                scene_id: prev.scene_id,
                floor_id: prev.floor_id,
                map_x: new_x,
                map_y: new_y,
                img_h: obs_img_h,
                scale: prev.scale * 0.8 + obs_scale * 0.2,
                heading_deg: smooth_heading,
                map_rot_deg: obs_rot,
                confidence: obs.confidence,
                last_ts_ms: timestamp_ms,
            });

            self.append_point_if_moved(
                &obs.target_kind,
                obs.scene_id.clone(),
                obs.floor_id.clone(),
                obs_img_h - new_y,
                new_x,
                timestamp_ms,
            );
            return true;
        }

        // Same-scene underground sibling-floor switch (e.g. walking down stairs B1 -> B2):
        // confirm in 2 coherent frames (~80ms via pending fast path) so floor transitions feel
        // instantaneous while still blocking single-frame flicker.
        let same_indoor_scene_floor_change = prev.target_kind == "indoor"
            && obs.target_kind == "indoor"
            && prev.scene_id == obs.scene_id
            && prev.floor_id != obs.floor_id
            && raw_dist <= max_continuous_step;
        let required_confirm = if same_indoor_scene_floor_change {
            OCCLUSION_RESUME_CONFIRM_FRAMES
        } else {
            TELEPORT_CONFIRM_FRAMES
        };

        // Potential teleport, floor transition, or single-frame outlier spike
        self.queue_segment_jump(
            obs,
            obs_mx,
            obs_my,
            obs_lat,
            obs_lng,
            obs_scale,
            obs_rot,
            timestamp_ms,
            required_confirm,
            35.0,
        )
    }

    /// Commits a pre-expand single desktop snapshot observation immediately when expanding the
    /// companion window over live 3D gameplay (since `main` immediately covers the top-left HUD
    /// minimap afterward, preventing multi-frame confirmation while expanded).
    pub fn ingest_expand_snapshot_observation(
        &mut self,
        obs: &MinimapMatchResult,
        timestamp_ms: u64,
    ) -> bool {
        if !obs.matched {
            return false;
        }
        let (Some([obs_mx, obs_my]), Some([obs_lat, obs_lng])) =
            (obs.map_pixel, obs.leaflet_pos)
        else {
            return false;
        };
        if !obs_mx.is_finite()
            || !obs_my.is_finite()
            || !obs_lat.is_finite()
            || !obs_lng.is_finite()
            || !obs.heading_deg.is_finite()
            || !obs.map_rot_deg.is_finite()
            || !obs.confidence.is_finite()
        {
            return false;
        }

        let same_local = self
            .filter
            .as_ref()
            .map(|prev| {
                prev.target_kind == obs.target_kind
                    && prev.scene_id == obs.scene_id
                    && prev.floor_id == obs.floor_id
                    && (obs_mx - prev.map_x).hypot(obs_my - prev.map_y) <= 42.0
            })
            .unwrap_or(false);

        if same_local {
            return self.ingest_observation(obs, timestamp_ms);
        }

        let matches_pending = self
            .pending_hint()
            .map(|ph| {
                ph.target_kind == obs.target_kind
                    && ph.scene_id == obs.scene_id
                    && ph.floor_id == obs.floor_id
                    && (obs_mx - ph.map_x).hypot(obs_my - ph.map_y) <= 35.0
            })
            .unwrap_or(false);

        if obs.confidence >= 0.53 || matches_pending {
            self.prune_old_points(timestamp_ms, MAX_RETAIN_MS);
            let obs_img_h = obs_lat + obs_my;
            let default_obs_scale = if obs.target_kind == "indoor" {
                CANONICAL_INDOOR_MAP_PX_PER_HUD_PX
            } else {
                CANONICAL_MAP_PX_PER_HUD_PX
            };
            let obs_scale = obs
                .scale_map_per_screen
                .filter(|v| v.is_finite() && *v > 0.05)
                .unwrap_or(default_obs_scale);
            let obs_rot = obs.map_rot_deg.rem_euclid(360.0);

            let can_continue = self
                .filter
                .as_ref()
                .map(|prev| {
                    prev.target_kind == obs.target_kind
                        && prev.scene_id == obs.scene_id
                        && prev.floor_id == obs.floor_id
                        && (obs_mx - prev.map_x).hypot(obs_my - prev.map_y)
                            <= OCCLUSION_CONTINUE_RADIUS_PX
                })
                .unwrap_or(false);

            self.occluded_streak = 0;
            self.had_occlusion_gap = false;
            self.pending_jumps.clear();
            self.cold_start_pending.clear();

            self.filter = Some(FilterState {
                target_kind: obs.target_kind.clone(),
                scene_id: obs.scene_id.clone(),
                floor_id: obs.floor_id.clone(),
                map_x: obs_mx,
                map_y: obs_my,
                img_h: obs_img_h,
                scale: obs_scale,
                heading_deg: obs.heading_deg,
                map_rot_deg: obs_rot,
                confidence: obs.confidence,
                last_ts_ms: timestamp_ms,
            });

            if can_continue {
                self.last_teleported = false;
                self.append_point_if_moved(
                    &obs.target_kind,
                    obs.scene_id.clone(),
                    obs.floor_id.clone(),
                    obs_lat,
                    obs_lng,
                    timestamp_ms,
                );
            } else {
                self.last_teleported = true;
                self.start_new_segment(
                    &obs.target_kind,
                    obs.scene_id.clone(),
                    obs.floor_id.clone(),
                    obs_lat,
                    obs_lng,
                    timestamp_ms,
                );
            }
            return true;
        }

        self.ingest_observation(obs, timestamp_ms)
    }

    #[allow(clippy::too_many_arguments)]
    fn queue_segment_jump(
        &mut self,
        obs: &MinimapMatchResult,
        obs_mx: f64,
        obs_my: f64,
        obs_lat: f64,
        obs_lng: f64,
        obs_scale: f32,
        obs_rot: f32,
        timestamp_ms: u64,
        required_frames: usize,
        coherence_px: f64,
    ) -> bool {
        let pj = PendingJump {
            target_kind: obs.target_kind.clone(),
            scene_id: obs.scene_id.clone(),
            floor_id: obs.floor_id.clone(),
            map_x: obs_mx,
            map_y: obs_my,
            lat: obs_lat,
            lng: obs_lng,
            scale: obs_scale,
            heading_deg: obs.heading_deg,
            map_rot_deg: obs_rot,
            confidence: obs.confidence,
            timestamp_ms,
        };

        let coherent_with_pending = self.pending_jumps.last().map(|last| {
            pending_jumps_coherent(last, &pj, coherence_px)
        });

        match coherent_with_pending {
            Some(true) => self.pending_jumps.push(pj),
            _ => {
                self.pending_jumps.clear();
                self.pending_jumps.push(pj);
            }
        }

        if self.pending_jumps.len() >= required_frames {
            let pending = std::mem::take(&mut self.pending_jumps);
            let confirmed = pending.last().unwrap().clone();
            let first_pt = pending.first().unwrap().clone();
            let img_h = confirmed.lat + confirmed.map_y;

            self.had_occlusion_gap = false;
            self.filter = Some(FilterState {
                target_kind: confirmed.target_kind.clone(),
                scene_id: confirmed.scene_id.clone(),
                floor_id: confirmed.floor_id.clone(),
                map_x: confirmed.map_x,
                map_y: confirmed.map_y,
                img_h,
                scale: confirmed.scale,
                heading_deg: confirmed.heading_deg,
                map_rot_deg: confirmed.map_rot_deg,
                confidence: confirmed.confidence,
                last_ts_ms: confirmed.timestamp_ms,
            });
            self.start_new_segment(
                &confirmed.target_kind,
                confirmed.scene_id.clone(),
                confirmed.floor_id.clone(),
                first_pt.lat,
                first_pt.lng,
                first_pt.timestamp_ms,
            );
            for mid in pending.into_iter().skip(1) {
                self.append_point_if_moved(
                    &confirmed.target_kind,
                    confirmed.scene_id.clone(),
                    confirmed.floor_id.clone(),
                    mid.lat,
                    mid.lng,
                    mid.timestamp_ms,
                );
            }
            self.last_teleported = true;
            return true;
        }

        false
    }

    fn update_north_up_evidence(&mut self, prev_hdg: f32, cur_hdg: f32, map_rot_deg: f32) {
        let rot_dist = angle_diff_deg(map_rot_deg, 0.0);
        if rot_dist >= 10.0 {
            self.north_up_evidence = 0;
        } else if rot_dist <= 3.0 && angle_diff_deg(prev_hdg, cur_hdg) >= 8.0 {
            self.north_up_evidence = self.north_up_evidence.saturating_add(1).min(20);
        }
    }

    fn start_new_segment(
        &mut self,
        target_kind: &str,
        scene_id: Option<String>,
        floor_id: Option<String>,
        lat: f64,
        lng: f64,
        timestamp_ms: u64,
    ) {
        self.segments.push(TrailSegment {
            target_kind: target_kind.to_string(),
            scene_id,
            floor_id,
            points: vec![TrailPoint {
                lat,
                lng,
                timestamp_ms,
            }],
        });
        self.needs_full_sync = true;
        self.enforce_point_cap();
    }

    fn append_point_if_moved(
        &mut self,
        target_kind: &str,
        scene_id: Option<String>,
        floor_id: Option<String>,
        lat: f64,
        lng: f64,
        timestamp_ms: u64,
    ) {
        let needs_new = self
            .segments
            .last()
            .map(|seg| {
                seg.target_kind != target_kind
                    || seg.scene_id != scene_id
                    || seg.floor_id != floor_id
            })
            .unwrap_or(true);

        if needs_new {
            self.start_new_segment(target_kind, scene_id, floor_id, lat, lng, timestamp_ms);
            return;
        }

        if let Some(seg) = self.segments.last_mut() {
            let far_enough = seg
                .points
                .last()
                .map(|p| (p.lat - lat).hypot(p.lng - lng) >= MIN_TRAIL_STEP_PX)
                .unwrap_or(true);
            if far_enough {
                seg.points.push(TrailPoint {
                    lat,
                    lng,
                    timestamp_ms,
                });
                self.enforce_point_cap();
            }
        }
    }

    fn enforce_point_cap(&mut self) {
        let total: usize = self.segments.iter().map(|s| s.points.len()).sum();
        if total <= MAX_POINTS_TOTAL {
            return;
        }
        let mut to_drop = total - MAX_POINTS_TOTAL;
        let count = self.segments.len();
        for (idx, seg) in self.segments.iter_mut().enumerate() {
            if to_drop == 0 {
                break;
            }
            if seg.points.len() <= to_drop {
                to_drop -= seg.points.len();
                seg.points.clear();
                self.needs_full_sync = true;
            } else {
                seg.points.drain(0..to_drop);
                // The live cursor indexes the last segment, not the entire history.
                if idx + 1 == count {
                    self.emitted_last_seg_pts = self.emitted_last_seg_pts.saturating_sub(to_drop);
                }
                to_drop = 0;
            }
        }
        self.segments.retain(|s| !s.points.is_empty());
        debug_assert_eq!(self.segments.iter().map(|s| s.points.len()).sum::<usize>(), MAX_POINTS_TOTAL);
    }

    pub fn prune_old_points(&mut self, now_ms: u64, window_ms: u64) {
        let cutoff = now_ms.saturating_sub(window_ms);
        // O(segments) fast-path: timestamps inside each segment are monotonic, so skip full scan
        // when every segment's oldest point is still within the retention window.
        let needs_prune = self
            .segments
            .iter()
            .any(|seg| seg.points.first().map(|p| p.timestamp_ms < cutoff).unwrap_or(false));
        if !needs_prune {
            return;
        }
        let count = self.segments.len();
        for (idx, seg) in self.segments.iter_mut().enumerate() {
            let cut_idx = seg.points.partition_point(|p| p.timestamp_ms < cutoff);
            if cut_idx > 0 {
                seg.points.drain(0..cut_idx);
                if idx + 1 == count {
                    self.emitted_last_seg_pts = self.emitted_last_seg_pts.saturating_sub(cut_idx);
                }
            }
        }
        self.segments.retain(|seg| !seg.points.is_empty());
        if self.segments.len() != count {
            self.needs_full_sync = true;
        }
    }

    pub fn mark_full_snapshot_sent(&mut self) {
        self.needs_full_sync = false;
        self.emitted_seg_len = self.segments.len();
        self.emitted_last_seg_pts = self.segments.last().map(|s| s.points.len()).unwrap_or(0);
    }

    /// Builds an incremental delta payload during continuous walking on the same
    /// trail segment, automatically falling back to a full snapshot on segment split, teleport,
    /// removal of a segment, or explicit `force_full`. Sliding a segment's start
    /// only advances the cutoff, even after reaching the 7,200-point cap.
    pub fn build_live_payload(
        &mut self,
        tracking_active: bool,
        window_minutes: u32,
        now_ms: u64,
        force_full: bool,
    ) -> PlayerPosePayload {
        let can_incremental = !force_full
            && !self.needs_full_sync
            && !self.last_teleported
            && !self.segments.is_empty()
            && self.segments.len() == self.emitted_seg_len
            && self
                .segments
                .last()
                .map(|s| s.points.len() >= self.emitted_last_seg_pts)
                .unwrap_or(false);

        if !can_incremental {
            let full = self.build_payload(tracking_active, window_minutes, now_ms);
            self.mark_full_snapshot_sent();
            return full;
        }

        let delta_segments = if let Some(last_seg) = self.segments.last() {
            let start = self.emitted_last_seg_pts;
            self.emitted_last_seg_pts = last_seg.points.len();
            if start < last_seg.points.len() {
                vec![TrailSegment {
                    target_kind: last_seg.target_kind.clone(),
                    scene_id: last_seg.scene_id.clone(),
                    floor_id: last_seg.floor_id.clone(),
                    points: last_seg.points[start..].to_vec(),
                }]
            } else {
                Vec::new()
            }
        } else {
            Vec::new()
        };

        if let Some(f) = &self.filter {
            let cutoff = now_ms.saturating_sub((window_minutes as u64).clamp(3, 30) * 60_000);
            PlayerPosePayload {
                matched: true,
                tracking_active,
                target_kind: f.target_kind.clone(),
                scene_id: f.scene_id.clone(),
                floor_id: f.floor_id.clone(),
                lat_lng: Some([f.img_h - f.map_y, f.map_x]),
                heading_deg: f.heading_deg,
                confidence: f.confidence,
                teleported: false,
                updated_at_ms: f.last_ts_ms,
                segments: delta_segments,
                trail_incremental: true,
                trail_start_ms: Some(cutoff.max(self.segments[0].points[0].timestamp_ms)),
            }
        } else {
            let full = self.build_payload(tracking_active, window_minutes, now_ms);
            self.mark_full_snapshot_sent();
            full
        }
    }

    pub fn build_payload(
        &self,
        tracking_active: bool,
        window_minutes: u32,
        now_ms: u64,
    ) -> PlayerPosePayload {
        let cutoff = now_ms.saturating_sub((window_minutes as u64).clamp(3, 30) * 60_000);
        let filtered_segments: Vec<TrailSegment> = self
            .segments
            .iter()
            .filter_map(|seg| {
                let start_idx = seg.points.partition_point(|p| p.timestamp_ms < cutoff);
                if start_idx >= seg.points.len() {
                    None
                } else {
                    Some(TrailSegment {
                        target_kind: seg.target_kind.clone(),
                        scene_id: seg.scene_id.clone(),
                        floor_id: seg.floor_id.clone(),
                        points: seg.points[start_idx..].to_vec(),
                    })
                }
            })
            .collect();

        if let Some(f) = &self.filter {
            PlayerPosePayload {
                matched: true,
                tracking_active,
                target_kind: f.target_kind.clone(),
                scene_id: f.scene_id.clone(),
                floor_id: f.floor_id.clone(),
                lat_lng: Some([f.img_h - f.map_y, f.map_x]),
                heading_deg: f.heading_deg,
                confidence: f.confidence,
                teleported: self.last_teleported,
                updated_at_ms: f.last_ts_ms,
                segments: filtered_segments,
                trail_incremental: false,
                trail_start_ms: None,
            }
        } else {
            PlayerPosePayload {
                matched: false,
                tracking_active,
                target_kind: "none".to_string(),
                scene_id: None,
                floor_id: None,
                lat_lng: None,
                heading_deg: 0.0,
                confidence: 0.0,
                teleported: false,
                updated_at_ms: now_ms,
                segments: filtered_segments,
                trail_incremental: false,
                trail_start_ms: None,
            }
        }
    }
}

/// Checks whether two consecutive pending jump observations refer to the same continuous
/// candidate destination. For multi-floor underground scenes (e.g. Central Toroid B1..B4
/// sharing identical stairwells/outer rings), frame 1 may briefly match a sibling floor before
/// frame 2 disambiguates to the exact floor as the player steps out — treating same `scene_id`
/// + continuous `(map_x, map_y)` as coherent prevents dropping valid floor transitions.
#[inline]
fn pending_jumps_coherent(last: &PendingJump, cur: &PendingJump, max_dist: f64) -> bool {
    last.target_kind == cur.target_kind
        && last.scene_id == cur.scene_id
        && (last.target_kind == "indoor" || last.floor_id == cur.floor_id)
        && (last.map_x - cur.map_x).hypot(last.map_y - cur.map_y) <= max_dist
}

#[inline]
fn angle_diff_deg(a: f32, b: f32) -> f32 {
    ((a - b + 540.0).rem_euclid(360.0) - 180.0).abs()
}

fn lerp_angle_deg(a: f32, b: f32, t: f32) -> f32 {
    let diff = ((b - a + 540.0).rem_euclid(360.0)) - 180.0;
    (a + diff * t).rem_euclid(360.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_obs(
        kind: &str,
        scene: Option<&str>,
        floor: Option<&str>,
        mx: f64,
        my: f64,
    ) -> MinimapMatchResult {
        MinimapMatchResult {
            matched: true,
            occluded: false,
            target_kind: kind.to_string(),
            scene_id: scene.map(String::from),
            floor_id: floor.map(String::from),
            map_pixel: Some([mx, my]),
            leaflet_pos: Some([4096.0 - my, mx]),
            scale_map_per_screen: Some(CANONICAL_MAP_PX_PER_HUD_PX),
            heading_deg: 45.0,
            map_rot_deg: 0.0,
            inliers: 24,
            confidence: 0.9,
            used_gradient_fallback: false,
            elapsed_ms: 2,
        }
    }

    #[test]
    fn tracker_rejects_single_frame_outlier_and_breaks_segment_on_real_teleport() {
        let mut tracker = MinimapTrackerCore::new();
        let base_t = 1_700_000_000_000u64;

        // 1. Walk smoothly along a street
        for step in 0..8 {
            let x = 2000.0 + step as f64 * 12.0;
            let y = 1500.0 + step as f64 * 6.0;
            assert!(tracker.ingest_observation(
                &mk_obs("surface", None, None, x, y),
                base_t + step * 350
            ));
        }
        let p1 = tracker.build_payload(true, 10, base_t + 3000);
        assert_eq!(p1.segments.len(), 1);
        assert_eq!(p1.segments[0].points.len(), 8);

        // 2. Inject a single-frame false outlier spike 900px away -> MUST be rejected (zero drift!)
        let spike = mk_obs("surface", None, None, 2950.0, 2400.0);
        assert!(!tracker.ingest_observation(&spike, base_t + 3350));
        let p_after_spike = tracker.build_payload(true, 10, base_t + 3400);
        assert_eq!(p_after_spike.segments.len(), 1);
        assert_eq!(p_after_spike.segments[0].points.len(), 8);
        assert!(
            (p_after_spike.lat_lng.unwrap()[1] - 2084.0).abs() < 15.0,
            "Single outlier spike must never pull player position off-track"
        );

        // 3. Continue normal walking -> spike buffer clears cleanly
        assert!(tracker.ingest_observation(
            &mk_obs("surface", None, None, 2096.0, 1548.0),
            base_t + 3700
        ));
        assert_eq!(
            tracker.build_payload(true, 10, base_t + 3800).segments.len(),
            1
        );

        // 4. Real teleport across the city: 3 coherent consecutive frames confirm teleport & start new segment
        assert!(!tracker.ingest_observation(
            &mk_obs("surface", None, None, 4100.0, 2600.0),
            base_t + 4050
        ));
        assert!(!tracker.ingest_observation(
            &mk_obs("surface", None, None, 4110.0, 2605.0),
            base_t + 4400
        ));
        assert!(tracker.ingest_observation(
            &mk_obs("surface", None, None, 4120.0, 2610.0),
            base_t + 4750
        ));

        let p_tp = tracker.build_payload(true, 10, base_t + 4800);
        assert!(p_tp.teleported);
        assert_eq!(
            p_tp.segments.len(),
            2,
            "Confirmed teleport must start a clean separate trail segment"
        );
        assert!((p_tp.lat_lng.unwrap()[1] - 4120.0).abs() < 1.0);
    }

    #[test]
    fn circular_walk_preserves_multi_loop_curvature_and_occlusion_breaks_cleanly() {
        let mut tracker = MinimapTrackerCore::new();
        let base_t = 1_700_000_000_000u64;
        let cx = 4420.0f64;
        let cy = 2180.0f64;
        let radius = 7.5f64; // 15 map_px diameter small courtyard circle

        // Walk 3 full circles at 8 Hz (125ms ticks, 24 samples per loop = 72 samples)
        for step in 0..72u64 {
            let theta = (step as f64 / 24.0) * std::f64::consts::TAU;
            let mx = cx + radius * theta.cos();
            let my = cy + radius * theta.sin();
            let mut obs = mk_obs("surface", None, None, mx, my);
            obs.heading_deg = ((theta.to_degrees() + 90.0).rem_euclid(360.0)) as f32;
            assert!(tracker.ingest_observation(&obs, base_t + step * 125));
        }

        let payload = tracker.build_payload(true, 10, base_t + 72 * 125);
        assert_eq!(payload.segments.len(), 1, "Continuous circling must stay 1 segment");
        let pts = &payload.segments[0].points;
        assert!(
            pts.len() >= 55,
            "3 circular loops should record >= 55 arc vertices, got {}",
            pts.len()
        );
        assert!(
            tracker.is_north_up_confirmed(),
            "Turning full circles with map_rot=0 should confirm Fixed North-Up mode"
        );

        let mut mean_r = 0.0f64;
        let mut quad_hits = [0usize; 4];
        for p in pts {
            let dx = p.lng - cx;
            let dy = (4096.0 - p.lat) - cy;
            mean_r += dx.hypot(dy);
            let q = match (dx >= 0.0, dy >= 0.0) {
                (true, true) => 0,
                (false, true) => 1,
                (false, false) => 2,
                (true, false) => 3,
            };
            quad_hits[q] += 1;
        }
        mean_r /= pts.len() as f64;
        assert!(
            mean_r >= 6.2 && mean_r <= 8.2,
            "Circle radius collapsed or overshot: mean_r={:.2} (expected ~7.5)",
            mean_r
        );
        for (qi, &cnt) in quad_hits.iter().enumerate() {
            assert!(
                cnt >= 12,
                "Quadrant {} under-sampled ({} pts) across 3 loops",
                qi,
                cnt
            );
        }

        // Simulate 4s occlusion gap (opening M-map / menu) and walking 35px away -> MUST split segment!
        tracker.mark_occluded_gap();
        tracker.mark_occluded_gap();
        assert!(tracker.has_occlusion_gap());

        let t_resume = base_t + 72 * 125 + 4000;
        assert!(!tracker.ingest_observation(
            &mk_obs("surface", None, None, cx + 35.0, cy + 12.0),
            t_resume
        ));
        assert!(tracker.ingest_observation(
            &mk_obs("surface", None, None, cx + 37.0, cy + 13.0),
            t_resume + 125
        ));
        let p_after = tracker.build_payload(true, 10, t_resume + 200);
        assert_eq!(
            p_after.segments.len(),
            2,
            "Resuming 35px away after occlusion gap MUST start a new segment (no wall-piercing chord)"
        );
    }

    #[test]
    fn mmap_calibration_snaps_pose_and_splits_on_far_jump() {
        let mut tracker = MinimapTrackerCore::new();
        let t0 = 1_700_000_000_000u64;
        tracker.ingest_observation(&mk_obs("surface", None, None, 2000.0, 1500.0), t0);

        // Calibrate from M-map far away -> immediate snap + clean 2nd segment
        assert!(tracker.ingest_viewport_player_calibration(
            "surface",
            None,
            None,
            [4420.0, 2180.0],
            [4096.0 - 2180.0, 4420.0],
            285.0,
            t0 + 2000,
        ));
        let p = tracker.build_payload(true, 10, t0 + 2100);
        assert_eq!(p.segments.len(), 2);
        assert!((p.lat_lng.unwrap()[1] - 4420.0).abs() < 1e-6);
        assert!((p.heading_deg - 285.0).abs() < 1e-3);
    }

    #[test]
    fn saturated_trail_sends_only_new_points_and_preserves_snapshot() {
        let mut tracker = MinimapTrackerCore::new();
        let t0 = 1_700_000_000_000u64;
        tracker.ingest_observation(&mk_obs("surface", None, None, 1000.0, 1000.0), t0);
        for i in 1..MAX_POINTS_TOTAL {
            tracker.append_point_if_moved(
                "surface", None, None, 3096.0, 1000.0 + i as f64 * 2.0, t0 + i as u64 * 125,
            );
        }
        let mut now = t0 + MAX_POINTS_TOTAL as u64 * 125;
        let full = tracker.build_live_payload(true, 30, now, false);
        assert!(!full.trail_incremental);
        let mut points = full.segments[0].points.clone();
        assert_eq!(points.len(), MAX_POINTS_TOTAL);
        for step in 0..4 {
            tracker.append_point_if_moved(
                "surface", None, None, 3096.0, 1500.0 + step as f64 * 2.0, now,
            );
            let delta = tracker.build_live_payload(true, 30, now, false);
            let snapshot = tracker.build_payload(true, 30, now);
            if step == 0 {
                println!(
                    "Saturated trail: live={} bytes, snapshot={} bytes",
                    serde_json::to_vec(&delta).unwrap().len(),
                    serde_json::to_vec(&snapshot).unwrap().len(),
                );
            }
            assert!(delta.trail_incremental);
            assert_eq!(delta.segments[0].points.len(), 1);
            points.extend_from_slice(&delta.segments[0].points);
            let start = delta.trail_start_ms.unwrap();
            points.retain(|p| p.timestamp_ms >= start);
            assert_eq!(points.len(), snapshot.segments[0].points.len());
            assert!(points.iter().zip(&snapshot.segments[0].points)
                .all(|(a, b)| a.timestamp_ms == b.timestamp_ms && a.lat == b.lat && a.lng == b.lng));
            now += 125;
        }
        tracker.clear_trail();
        assert!(!tracker.build_live_payload(true, 30, now, false).trail_incremental);
    }

    #[test]
    fn pruning_adjusts_live_cursor_but_segment_changes_force_full_sync() {
        let mut tr = MinimapTrackerCore::new();
        let t = 1_700_000_000_000;
        tr.ingest_observation(&mk_obs("surface", None, None, 1000.0, 1000.0), t);
        tr.append_point_if_moved("surface", None, None, 3096.0, 1002.0, t + 100);
        tr.mark_full_snapshot_sent();
        tr.prune_old_points(t + 200, 100);
        tr.append_point_if_moved("surface", None, None, 3096.0, 1004.0, t + 200);
        let delta = tr.build_live_payload(true, 10, t + 200, false);
        assert!(delta.trail_incremental);
        assert_eq!(delta.trail_start_ms, Some(t + 100));
        assert_eq!(delta.segments[0].points.len(), 1);
        assert_eq!(delta.segments[0].points[0].timestamp_ms, t + 200);
        tr.start_new_segment("surface", None, None, 3000.0, 2000.0, t + 300);
        let split = tr.build_live_payload(true, 10, t + 300, false);
        assert!(!split.trail_incremental);
        assert_eq!(split.segments.len(), 2);
        tr.prune_old_points(t + 400, 100);
        let merged = tr.build_live_payload(true, 10, t + 400, false);
        assert!(!merged.trail_incremental);
        assert_eq!(merged.segments.len(), 1);
        assert_eq!(merged.segments[0].points[0].timestamp_ms, t + 300);
    }

    #[test]
    fn tracker_prunes_points_outside_sliding_time_window() {
        let mut tracker = MinimapTrackerCore::new();
        let t0 = 1_700_000_000_000u64;
        tracker.ingest_observation(&mk_obs("surface", None, None, 1000.0, 1000.0), t0);
        tracker.ingest_observation(&mk_obs("surface", None, None, 1015.0, 1000.0), t0 + 1000);
        // 11 minutes later -> first two points fall outside 10-minute window
        let t_later = t0 + 11 * 60_000;
        let payload = tracker.build_payload(true, 10, t_later);
        assert!(payload.segments.is_empty());
    }

    #[test]
    fn pending_hint_exposes_jump_candidate_and_indoor_calibration_uses_2_656_scale() {
        let mut tracker = MinimapTrackerCore::new();
        let t0 = 1_700_000_000_000u64;
        tracker.ingest_observation(&mk_obs("surface", None, None, 2000.0, 1500.0), t0);
        assert!(tracker.pending_hint().is_none());

        // Frame 1 of cross-layer jump into sewer -> queued in pending_jumps and exposed via pending_hint()
        let mut sewer_obs = mk_obs(
            "indoor",
            Some("current_indoor_118"),
            Some("floor_11801"),
            480.0,
            1220.0,
        );
        sewer_obs.scale_map_per_screen = Some(CANONICAL_INDOOR_MAP_PX_PER_HUD_PX);
        assert!(!tracker.ingest_observation(&sewer_obs, t0 + 125));
        let ph = tracker.pending_hint().expect("pending_hint must be Some after jump frame 1");
        assert_eq!(ph.target_kind, "indoor");
        assert_eq!(ph.floor_id.as_deref(), Some("floor_11801"));
        assert!((ph.scale_map_per_screen - CANONICAL_INDOOR_MAP_PX_PER_HUD_PX).abs() < 1e-3);

        // Frames 2 & 3 confirm jump and clear pending_hint
        assert!(!tracker.ingest_observation(&sewer_obs, t0 + 250));
        assert!(tracker.ingest_observation(&sewer_obs, t0 + 375));
        assert!(tracker.pending_hint().is_none());
        assert_eq!(tracker.current_hint().unwrap().floor_id.as_deref(), Some("floor_11801"));

        // M-map indoor calibration from surface defaults to CANONICAL_INDOOR_MAP_PX_PER_HUD_PX
        let mut cal_tracker = MinimapTrackerCore::new();
        cal_tracker.ingest_viewport_player_calibration(
            "indoor",
            Some("current_indoor_117".to_string()),
            Some("floor_11701".to_string()),
            [500.0, 520.0],
            [504.0, 500.0],
            120.0,
            t0 + 1000,
        );
        assert!(
            (cal_tracker.current_hint().unwrap().scale_map_per_screen
                - CANONICAL_INDOOR_MAP_PX_PER_HUD_PX)
                .abs()
                < 1e-3
        );
    }

    #[test]
    fn expand_snapshot_commits_surface_to_sewer_and_sewer_to_surface_in_one_frame() {
        let mut tracker = MinimapTrackerCore::new();
        let t0 = 1_700_000_000_000u64;

        // Start on surface
        let surf0 = mk_obs("surface", None, None, 2100.0, 1400.0);
        assert!(tracker.ingest_expand_snapshot_observation(&surf0, t0));
        assert_eq!(tracker.current_hint().unwrap().target_kind, "surface");
        assert_eq!(tracker.build_payload(true, 10, t0 + 100).segments.len(), 1);

        // Single pre-expand snapshot inside floor_11801 -> commits immediately on frame 1!
        let mut obs118 = mk_obs(
            "indoor",
            Some("current_indoor_118"),
            Some("floor_11801"),
            418.0,
            1525.0,
        );
        obs118.scale_map_per_screen = Some(CANONICAL_INDOOR_MAP_PX_PER_HUD_PX);
        obs118.confidence = 0.64;
        assert!(tracker.ingest_expand_snapshot_observation(&obs118, t0 + 2000));
        let h118 = tracker.current_hint().unwrap();
        assert_eq!(h118.target_kind, "indoor");
        assert_eq!(h118.floor_id.as_deref(), Some("floor_11801"));
        assert!((h118.scale_map_per_screen - CANONICAL_INDOOR_MAP_PX_PER_HUD_PX).abs() < 1e-3);

        // Single pre-expand snapshot switching to floor_11604 -> commits immediately as new segment
        let mut obs116 = mk_obs(
            "indoor",
            Some("current_indoor_116"),
            Some("floor_11604"),
            1510.0,
            1480.0,
        );
        obs116.scale_map_per_screen = Some(0.94);
        obs116.confidence = 0.61;
        assert!(tracker.ingest_expand_snapshot_observation(&obs116, t0 + 4000));
        assert_eq!(
            tracker.current_hint().unwrap().floor_id.as_deref(),
            Some("floor_11604")
        );

        // Return to surface on single pre-expand snapshot -> clean 4th segment, zero cross-layer line
        let mut surf1 = mk_obs("surface", None, None, 3150.0, 1820.0);
        surf1.confidence = 0.62;
        assert!(tracker.ingest_expand_snapshot_observation(&surf1, t0 + 6000));
        let h_surf = tracker.current_hint().unwrap();
        assert_eq!(h_surf.target_kind, "surface");
        let payload = tracker.build_payload(true, 10, t0 + 6100);
        assert_eq!(payload.segments.len(), 4);
        assert_eq!(payload.segments[0].target_kind, "surface");
        assert_eq!(payload.segments[1].floor_id.as_deref(), Some("floor_11801"));
        assert_eq!(payload.segments[2].floor_id.as_deref(), Some("floor_11604"));
        assert_eq!(payload.segments[3].target_kind, "surface");
    }

    #[test]
    fn viewport_calibration_preserves_true_indoor_scale() {
        let mut tracker = MinimapTrackerCore::new();
        let t0 = 1_700_000_000_000u64;
        let mut obs = mk_obs(
            "indoor",
            Some("current_indoor_118"),
            Some("floor_11801"),
            363.0,
            1494.0,
        );
        obs.scale_map_per_screen = Some(0.715);
        obs.confidence = 0.85;
        assert!(tracker.ingest_observation(&obs, t0));

        // Calibrating from M-map while already indoor must preserve the measured ~0.715 scale
        tracker.ingest_viewport_player_calibration(
            "indoor",
            Some("current_indoor_118".to_string()),
            Some("floor_11801".to_string()),
            [364.0, 1496.0],
            [3072.0 - 1496.0, 364.0],
            190.0,
            t0 + 500,
        );
        let h = tracker.current_hint().unwrap();
        assert!(
            (h.scale_map_per_screen - 0.715).abs() < 1e-3,
            "Expected preserved 0.715 indoor scale, got {}",
            h.scale_map_per_screen
        );
    }

    #[test]
    fn tracking_availability_never_triggers_in_rooms_and_debounces_cutscenes() {
        let mut av = TrackingAvailabilityTracker::new();
        assert_eq!(av.payload().status, "idle");

        // Overworld lock -> tracking
        let p = av.on_matched().expect("idle -> tracking");
        assert_eq!(p.status, "tracking");
        assert!(av.on_matched().is_none());

        // Enter room -> in_room (never unavailable)
        let p = av.on_in_room().expect("tracking -> in_room");
        assert_eq!(p.status, "in_room");
        assert!(!av.is_unavailable());

        // Brief 1..4 frame blink must NOT trigger unavailable
        for _ in 0..(NO_HUD_UNAVAILABLE_STREAK - 1) {
            assert!(!av.record_no_hud_frame());
        }
        assert!(!av.is_unavailable());

        // Room HUD returns -> clears streak immediately
        assert!(av.on_in_room().is_none());
        assert!(!av.record_no_hud_frame());

        // Sustained cutscene / menu (NO_HUD_UNAVAILABLE_STREAK frames) -> reaches threshold
        let mut reached = false;
        for _ in 0..NO_HUD_UNAVAILABLE_STREAK {
            if av.record_no_hud_frame() {
                reached = true;
            }
        }
        assert!(reached);
        let p_unavail = av.confirm_unavailable().expect("must enter unavailable");
        assert_eq!(p_unavail.status, "unavailable");
        assert_eq!(p_unavail.episode_id, 1);

        // Returning to a room (or overworld) immediately exits unavailable
        let p_room = av.on_in_room().expect("unavailable -> in_room");
        assert_eq!(p_room.status, "in_room");
        assert!(!av.is_unavailable());

        // Second cutscene increments episode_id cleanly
        let p_unavail2 = av.confirm_unavailable().expect("second unavailable episode");
        assert_eq!(p_unavail2.episode_id, 2);

        // Game closed -> idle
        let p_idle = av.on_idle().expect("unavailable -> idle");
        assert_eq!(p_idle.status, "idle");
        assert_eq!(av.status_str(), "idle");
    }

    #[test]
    fn tracking_availability_status_str_matches_payload_across_transitions() {
        let mut av = TrackingAvailabilityTracker::new();
        assert_eq!(av.status_str(), "idle");
        av.on_matched();
        assert_eq!(av.status_str(), "tracking");
        av.on_in_room();
        assert_eq!(av.status_str(), "in_room");
        av.confirm_unavailable();
        assert_eq!(av.status_str(), "unavailable");
        av.on_idle();
        assert_eq!(av.status_str(), "idle");
    }
}
