use crate::pack_loader::{point_in_polygon, PackData};
use crate::proximity_hud::{
    format_hud_marker_name, matches_elevation_filter, matches_item_filter, resolve_marker_elevation, HudPoseInput,
    INDOOR_MINIMAP_R_PX, SURFACE_MINIMAP_R_PX,
};
use crate::storage::{
    normalize_elevation_filter, normalize_hud_deferred_mode, AppConfig, ProgressStore,
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// Approximate walkable meters corresponding to one full minimap radius (`SURFACE_MINIMAP_R_PX` or `INDOOR_MINIMAP_R_PX`).
pub const MINIMAP_RADIUS_METERS: f64 = 90.0;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NavigationStatePayload {
    pub active: bool,
    pub marker_id: Option<String>,
    pub item_id: Option<String>,
    pub name: Option<String>,
    pub region: Option<String>,
    pub elevation_level: Option<String>,
    pub elevation_short_label: Option<String>,
    pub passwords: Vec<String>,
    pub target_kind: String,
    pub scene_id: Option<String>,
    pub floor_id: Option<String>,
    pub floor_label: Option<String>,
    pub marker_lat_lng: Option<[f64; 2]>,
    pub effective_kind: String,
    pub effective_lat_lng: Option<[f64; 2]>,
    pub stage: String,
    pub stage_label: String,
    pub stage_subtext: Option<String>,
    pub distance_meters: Option<u32>,
    pub auto_mode: bool,
    #[serde(default)]
    pub entry_id: Option<String>,
    #[serde(default)]
    pub entry_image: Option<String>,
    #[serde(default)]
    pub entry_scene_name: Option<String>,
}

impl Default for NavigationStatePayload {
    fn default() -> Self {
        Self::inactive()
    }
}

impl NavigationStatePayload {
    pub fn inactive() -> Self {
        Self {
            active: false,
            marker_id: None,
            item_id: None,
            name: None,
            region: None,
            elevation_level: None,
            elevation_short_label: None,
            passwords: Vec::new(),
            target_kind: "surface".to_string(),
            scene_id: None,
            floor_id: None,
            floor_label: None,
            marker_lat_lng: None,
            effective_kind: "surface".to_string(),
            effective_lat_lng: None,
            stage: "direct".to_string(),
            stage_label: String::new(),
            stage_subtext: None,
            distance_meters: None,
            auto_mode: false,
            entry_id: None,
            entry_image: None,
            entry_scene_name: None,
        }
    }
}

pub fn format_distance_meters(meters: Option<u32>, fallback_tier: &str) -> String {
    match meters {
        Some(m) if m <= 8 => "就在附近".to_string(),
        Some(m) => format!("约 {}m", m),
        None => fallback_tier.to_string(),
    }
}

pub struct NavigationEngine {
    pub(crate) route: Option<crate::routes::Plan>,
    pub(crate) preview: Option<crate::routes::Plan>,
    pub(crate) route_dirty: bool,
    pub(crate) last_radar_route_key: Option<(bool, u64)>,
    pinned_marker_id: Option<String>,
    auto_mode: bool,
    skipped_ids: HashSet<String>,
    last_region_key: Option<String>,
}

impl Default for NavigationEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl NavigationEngine {
    pub fn new() -> Self {
        Self {
            route: None,
            preview: None,
            route_dirty: false,
            last_radar_route_key: None,
            pinned_marker_id: None,
            auto_mode: false,
            skipped_ids: HashSet::new(),
            last_region_key: None,
        }
    }

    pub fn pinned_id(&self) -> Option<&str> {
        self.pinned_marker_id.as_deref()
    }

    pub fn pin_marker(&mut self, marker_id: String, auto_mode: bool) {
        self.skipped_ids.remove(&marker_id);
        self.pinned_marker_id = Some(marker_id);
        self.auto_mode = auto_mode;
    }

    pub fn clear(&mut self) {
        self.pinned_marker_id = None;
        self.auto_mode = false;
        self.skipped_ids.clear();
    }

    /// Finds the closest eligible uncollected marker, honoring current category/elevation/deferred
    /// filters and prioritizing the player's current layer & district before falling back city-wide.
    pub fn pick_nearest_marker(
        &self,
        pose_opt: Option<&HudPoseInput>,
        pack: &PackData,
        progress: &ProgressStore,
        config: &AppConfig,
        exclude_ids: &HashSet<String>,
    ) -> Option<String> {
        let hidden_set: HashSet<&str> = config.hidden_item_ids.iter().map(String::as_str).collect();
        let elev_filter = normalize_elevation_filter(&config.elevation_filter);
        let deferred_mode = normalize_hud_deferred_mode(&config.hud_deferred_mode);

        let ref_is_indoor = pose_opt
            .map(|p| p.target_kind == "indoor")
            .unwrap_or(false);
        let ref_scene = pose_opt.and_then(|p| p.scene_id.as_deref());
        let ref_floor = pose_opt.and_then(|p| p.floor_id.as_deref());
        let ref_lat = pose_opt
            .map(|p| p.lat)
            .unwrap_or(pack.map_height as f64 * 0.5);
        let ref_lng = pose_opt
            .map(|p| p.lng)
            .unwrap_or(pack.map_width as f64 * 0.5);

        let current_surface_region: Option<&str> = if !ref_is_indoor {
            pose_opt.and_then(|p| {
                pack.regions
                    .iter()
                    .find(|r| point_in_polygon(p.lat, p.lng, &r.points))
                    .map(|r| r.name.as_str())
            })
        } else {
            None
        };

        // Precompute active floor height if player is underground
        let active_floor_h = if ref_is_indoor {
            ref_scene.and_then(|sid| {
                let fid = ref_floor?;
                pack.indoor
                    .scenes
                    .iter()
                    .find(|s| s.id == sid)
                    .and_then(|sc| sc.floors.iter().find(|fl| fl.id == fid))
                    .map(|fl| fl.h as f64)
            })
        } else {
            None
        };

        // Fallback surface anchor if player is underground (use current scene's first entry)
        let underground_exit_surface: [f64; 2] = if ref_is_indoor {
            ref_scene
                .and_then(|sid| pack.indoor.scenes.iter().find(|s| s.id == sid))
                .and_then(|sc| sc.entries.first().map(|e| e.pos))
                .unwrap_or([pack.map_height as f64 * 0.5, pack.map_width as f64 * 0.5])
        } else {
            [ref_lat, ref_lng]
        };

        let mut best: Option<((u8, u8, u64), &str)> = None;

        for marker in &pack.markers {
            if progress.collected_ids.contains(&marker.id) {
                continue;
            }
            if exclude_ids.contains(&marker.id) {
                continue;
            }

            let is_deferred = progress.deferred.contains_key(&marker.id);
            let hidden = hidden_set.contains(marker.item_id.as_str())
                || (is_deferred && deferred_mode == "hide");
            if !matches_item_filter(config, marker, is_deferred, hidden) {
                continue;
            }
            let defer_rank: u8 = if is_deferred { 1 } else { 0 };

            if !config.only_deferred && elev_filter != "all" {
                let elev = resolve_marker_elevation(marker, &progress.elevation_overrides);
                if !matches_elevation_filter(&elev.level, &elev_filter) {
                    continue;
                }
            }

            let (bucket, dist_px) = if ref_is_indoor {
                if let Some(ind) = &marker.indoor {
                    if Some(ind.s.as_str()) == ref_scene && Some(ind.f.as_str()) == ref_floor {
                        let fl_h = active_floor_h.unwrap_or(2048.0);
                        let m_lat = fl_h - ind.y;
                        let m_lng = ind.x;
                        (0u8, (m_lat - ref_lat).hypot(m_lng - ref_lng))
                    } else if Some(ind.s.as_str()) == ref_scene {
                        let other_fl_h = pack.floor_height(&ind.s, &ind.f).unwrap_or(2048.0);
                        let m_lat = other_fl_h - ind.y;
                        (1u8, (m_lat - ref_lat).hypot(ind.x - ref_lng))
                    } else {
                        let entry_dist = nearest_entry_distance(pack, &ind.s, underground_exit_surface)
                            .unwrap_or(99_999.0);
                        (3u8, entry_dist)
                    }
                } else {
                    let d = (marker.pos[0] - underground_exit_surface[0])
                        .hypot(marker.pos[1] - underground_exit_surface[1]);
                    (2u8, d)
                }
            } else if let Some(ind) = &marker.indoor {
                let same_reg = current_surface_region
                    .map(|r| r == marker.resolved_region.as_str())
                    .unwrap_or(false);
                let entry_dist =
                    nearest_entry_distance(pack, &ind.s, [ref_lat, ref_lng]).unwrap_or(99_999.0);
                (if same_reg { 1u8 } else { 3u8 }, entry_dist)
            } else {
                let same_reg = current_surface_region
                    .map(|r| r == marker.resolved_region.as_str())
                    .unwrap_or(false);
                let d = (marker.pos[0] - ref_lat).hypot(marker.pos[1] - ref_lng);
                (if same_reg { 0u8 } else { 2u8 }, d)
            };

            let dist_key = (dist_px.max(0.0) * 100.0).round() as u64;
            let rank = (defer_rank, bucket, dist_key);
            let is_better = match best {
                None => true,
                Some((b_rank, b_id)) => rank < b_rank || (rank == b_rank && marker.id.as_str() < b_id),
            };
            if is_better {
                best = Some((rank, marker.id.as_str()));
            }
        }

        best.map(|(_, id)| id.to_string())
    }

    pub fn find_nearest(
        &mut self,
        pose_opt: Option<&HudPoseInput>,
        pack: &PackData,
        progress: &ProgressStore,
        config: &AppConfig,
    ) -> Option<String> {
        self.pause_route();
        self.skipped_ids.clear();
        let picked = self.pick_nearest_marker(pose_opt, pack, progress, config, &self.skipped_ids);
        if let Some(ref id) = picked {
            self.pinned_marker_id = Some(id.clone());
            self.auto_mode = true;
            self.last_region_key = region_key_for_pose(pose_opt, pack);
        } else {
            self.clear();
        }
        picked
    }

    pub fn skip_current(
        &mut self,
        pose_opt: Option<&HudPoseInput>,
        pack: &PackData,
        progress: &ProgressStore,
        config: &AppConfig,
    ) -> Option<String> {
        if let Some(route) = self.route.as_mut().filter(|r| r.running) {
            route.ids.retain(|id| Some(id) != self.pinned_marker_id.as_ref());
            self.advance_route_with_pose(pack, progress, pose_opt);
            self.route_dirty = true;
            return self.pinned_marker_id.clone();
        }
        let prev_id = self.pinned_marker_id.clone();
        if let Some(ref cur) = prev_id {
            self.skipped_ids.insert(cur.clone());
        }
        if let Some(next_id) =
            self.pick_nearest_marker(pose_opt, pack, progress, config, &self.skipped_ids)
        {
            self.pinned_marker_id = Some(next_id.clone());
            self.auto_mode = true;
            return Some(next_id);
        }

        // Wrapped around all eligible markers: reset skipped list (keeping only current excluded once)
        self.skipped_ids.clear();
        if let Some(ref cur) = prev_id {
            self.skipped_ids.insert(cur.clone());
        }
        if let Some(next_id) =
            self.pick_nearest_marker(pose_opt, pack, progress, config, &self.skipped_ids)
        {
            self.pinned_marker_id = Some(next_id.clone());
            self.auto_mode = true;
            return Some(next_id);
        }

        // Only 1 marker remains total: keep it active if still uncollected
        self.skipped_ids.clear();
        let fallback = self.pick_nearest_marker(pose_opt, pack, progress, config, &self.skipped_ids);
        self.pinned_marker_id = fallback.clone();
        fallback
    }

    /// Invoked whenever markers are marked collected or deferred.
    /// `newly_deferred_id` identifies a marker that was just explicitly deferred in this mutation so
    /// manual tracking of an already-deferred marker is preserved when unrelated markers are collected.
    /// Returns `true` if the active navigation target changed.
    pub fn on_progress_mutated(
        &mut self,
        pose_opt: Option<&HudPoseInput>,
        pack: &PackData,
        progress: &ProgressStore,
        config: &AppConfig,
    ) -> bool {
        self.on_progress_mutated_with_context(pose_opt, pack, progress, config, None)
    }

    pub fn on_progress_mutated_with_context(
        &mut self,
        pose_opt: Option<&HudPoseInput>,
        pack: &PackData,
        progress: &ProgressStore,
        config: &AppConfig,
        newly_deferred_id: Option<&str>,
    ) -> bool {
        let previous = self.pinned_marker_id.clone();
        if self.advance_route_with_pose(pack, progress, pose_opt) {
            return previous != self.pinned_marker_id;
        }
        let Some(cur_id) = self.pinned_marker_id.clone() else {
            return false;
        };
        let is_collected = progress.collected_ids.contains(&cur_id);
        let hide_deferred = normalize_hud_deferred_mode(&config.hud_deferred_mode) == "hide";
        let is_deferred = progress.deferred.contains_key(&cur_id);
        // Preserve manual tracking of an already-deferred marker when an unrelated marker is collected;
        // only react to deferral if auto-tracking OR the currently tracked marker was just deferred.
        let deferred_triggered = if config.only_deferred {
            !is_deferred
        } else {
            is_deferred && hide_deferred && (self.auto_mode || newly_deferred_id == Some(cur_id.as_str()))
        };
        if !is_collected && !deferred_triggered {
            return false;
        }
        if is_collected && config.nav_auto_next {
            self.skipped_ids.remove(&cur_id);
            let next_id =
                self.pick_nearest_marker(pose_opt, pack, progress, config, &self.skipped_ids);
            self.pinned_marker_id = next_id;
            if self.pinned_marker_id.is_none() {
                self.auto_mode = false;
                self.skipped_ids.clear();
            }
            true
        } else if deferred_triggered && self.auto_mode && config.nav_auto_next {
            let next_id =
                self.pick_nearest_marker(pose_opt, pack, progress, config, &self.skipped_ids);
            self.pinned_marker_id = next_id;
            if self.pinned_marker_id.is_none() {
                self.auto_mode = false;
                self.skipped_ids.clear();
            }
            true
        } else {
            self.clear();
            true
        }
    }

    pub fn resolve(
        &mut self,
        pose_opt: Option<&HudPoseInput>,
        pack: &PackData,
        progress: &ProgressStore,
    ) -> NavigationStatePayload {
        if self.pinned_marker_id.is_none() && self.skipped_ids.is_empty() {
            return NavigationStatePayload::inactive();
        }
        // Auto-reset skip list when player crosses into a new district / sewer layer
        let cur_reg_key = region_key_for_pose(pose_opt, pack);
        if cur_reg_key.is_some() && cur_reg_key != self.last_region_key {
            self.last_region_key = cur_reg_key;
            self.skipped_ids.clear();
        }

        let Some(marker_id) = self.pinned_marker_id.as_deref() else {
            return NavigationStatePayload::inactive();
        };
        if progress.collected_ids.contains(marker_id) {
            self.pinned_marker_id = None;
            return NavigationStatePayload::inactive();
        }
        let Some(marker) = pack.marker_by_id(marker_id) else {
            self.pinned_marker_id = None;
            return NavigationStatePayload::inactive();
        };

        let elev = resolve_marker_elevation(marker, &progress.elevation_overrides);
        let name = format_hud_marker_name(marker);

        if let Some(ind) = &marker.indoor {
            let scene_opt = pack.indoor.scenes.iter().find(|s| s.id == ind.s);
            let floor_opt = scene_opt.and_then(|sc| sc.floors.iter().find(|fl| fl.id == ind.f));
            let floor_h = floor_opt.map(|f| f.h as f64).unwrap_or(2048.0);
            let floor_label = floor_opt
                .map(|f| f.label.clone())
                .unwrap_or_else(|| ind.f.clone());
            let marker_lat_lng = [floor_h - ind.y, ind.x];

            let player_in_same_scene = pose_opt
                .map(|p| p.target_kind == "indoor" && p.scene_id.as_deref() == Some(ind.s.as_str()))
                .unwrap_or(false);
            let player_in_same_floor = player_in_same_scene
                && pose_opt
                    .map(|p| p.floor_id.as_deref() == Some(ind.f.as_str()))
                    .unwrap_or(false);

            if player_in_same_floor {
                let dist_m = pose_opt.map(|p| {
                    let d_px = (marker_lat_lng[0] - p.lat).hypot(marker_lat_lng[1] - p.lng);
                    ((d_px / INDOOR_MINIMAP_R_PX) * MINIMAP_RADIUS_METERS)
                        .round()
                        .max(1.0) as u32
                });
                NavigationStatePayload {
                    active: true,
                    marker_id: Some(marker.id.clone()),
                    item_id: Some(marker.item_id.clone()),
                    name: Some(name),
                    region: Some(marker.resolved_region.clone()),
                    elevation_level: Some(elev.level),
                    elevation_short_label: Some(elev.short_label),
                    passwords: marker.passwords.clone(),
                    target_kind: "indoor".to_string(),
                    scene_id: Some(ind.s.clone()),
                    floor_id: Some(ind.f.clone()),
                    floor_label: Some(floor_label),
                    marker_lat_lng: Some(marker_lat_lng),
                    effective_kind: "indoor".to_string(),
                    effective_lat_lng: Some(marker_lat_lng),
                    stage: "direct".to_string(),
                    stage_label: "正在追踪收集".to_string(),
                    stage_subtext: None,
                    distance_meters: dist_m,
                    auto_mode: self.auto_mode,
                    entry_id: None,
                    entry_image: None,
                    entry_scene_name: None,
                }
            } else if player_in_same_scene {
                NavigationStatePayload {
                    active: true,
                    marker_id: Some(marker.id.clone()),
                    item_id: Some(marker.item_id.clone()),
                    name: Some(name),
                    region: Some(marker.resolved_region.clone()),
                    elevation_level: Some(elev.level),
                    elevation_short_label: Some(elev.short_label),
                    passwords: marker.passwords.clone(),
                    target_kind: "indoor".to_string(),
                    scene_id: Some(ind.s.clone()),
                    floor_id: Some(ind.f.clone()),
                    floor_label: Some(floor_label.clone()),
                    marker_lat_lng: Some(marker_lat_lng),
                    effective_kind: "indoor".to_string(),
                    effective_lat_lng: Some(marker_lat_lng),
                    stage: "switch_floor".to_string(),
                    stage_label: format!("前往 {} 层", floor_label),
                    stage_subtext: Some(format!("目标位于 {}", floor_label)),
                    distance_meters: None,
                    auto_mode: self.auto_mode,
                    entry_id: None,
                    entry_image: None,
                    entry_scene_name: None,
                }
            } else {
                // Player is on surface (or another sewer): guide to nearest surface entry of target sewer
                let ref_surface = pose_opt
                    .filter(|p| p.target_kind == "surface")
                    .map(|p| [p.lat, p.lng]);
                let leaving = pose_opt.is_some_and(|p| p.target_kind == "indoor");
                let picked_entry = pick_nearest_scene_entry(pack, &ind.s, ref_surface);
                let entry_pos = picked_entry.map(|(_, e)| e.pos);
                let entry_id = picked_entry.map(|(_, e)| e.id.clone());
                let entry_image = picked_entry.and_then(|(_, e)| {
                    e.img
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string)
                });
                let entry_scene_name = picked_entry.map(|(sc, _)| sc.name.clone());
                let dist_m = match (ref_surface, entry_pos) {
                    (Some([plat, plng]), Some([elat, elng])) => {
                        let d_px = (elat - plat).hypot(elng - plng);
                        Some(
                            ((d_px / SURFACE_MINIMAP_R_PX) * MINIMAP_RADIUS_METERS)
                                .round()
                                .max(1.0) as u32,
                        )
                    }
                    _ => None,
                };
                NavigationStatePayload {
                    active: true,
                    marker_id: Some(marker.id.clone()),
                    item_id: Some(marker.item_id.clone()),
                    name: Some(name),
                    region: Some(marker.resolved_region.clone()),
                    elevation_level: Some(elev.level),
                    elevation_short_label: Some(elev.short_label),
                    passwords: marker.passwords.clone(),
                    target_kind: "indoor".to_string(),
                    scene_id: Some(ind.s.clone()),
                    floor_id: Some(ind.f.clone()),
                    floor_label: Some(floor_label.clone()),
                    marker_lat_lng: Some(marker_lat_lng),
                    effective_kind: "surface".to_string(),
                    effective_lat_lng: entry_pos,
                    stage: "to_sewer_entry".to_string(),
                    stage_label: "先去下水道入口".to_string(),
                    stage_subtext: Some(if leaving {
                        "返回地表后继续追踪".to_string()
                    } else {
                        format!("进下水道后自动切 {}", floor_label)
                    }),
                    distance_meters: dist_m,
                    auto_mode: self.auto_mode,
                    entry_id,
                    entry_image,
                    entry_scene_name,
                }
            }
        } else {
            let marker_lat_lng = marker.pos;
            let player_on_surface = pose_opt
                .map(|p| p.target_kind == "surface")
                .unwrap_or(false);
            let dist_m = if player_on_surface {
                pose_opt.map(|p| {
                    let d_px = (marker_lat_lng[0] - p.lat).hypot(marker_lat_lng[1] - p.lng);
                    ((d_px / SURFACE_MINIMAP_R_PX) * MINIMAP_RADIUS_METERS)
                        .round()
                        .max(1.0) as u32
                })
            } else {
                None
            };
            let subtext = if pose_opt.map(|p| p.target_kind == "indoor").unwrap_or(false) {
                Some("返回地表后继续追踪".to_string())
            } else {
                None
            };
            NavigationStatePayload {
                active: true,
                marker_id: Some(marker.id.clone()),
                item_id: Some(marker.item_id.clone()),
                name: Some(name),
                region: Some(marker.resolved_region.clone()),
                elevation_level: Some(elev.level),
                elevation_short_label: Some(elev.short_label),
                passwords: marker.passwords.clone(),
                target_kind: "surface".to_string(),
                scene_id: None,
                floor_id: None,
                floor_label: None,
                marker_lat_lng: Some(marker_lat_lng),
                effective_kind: "surface".to_string(),
                effective_lat_lng: Some(marker_lat_lng),
                stage: "direct".to_string(),
                stage_label: "正在追踪收集".to_string(),
                stage_subtext: subtext,
                distance_meters: dist_m,
                auto_mode: self.auto_mode,
                entry_id: None,
                entry_image: None,
                entry_scene_name: None,
            }
        }
    }
}

fn region_key_for_pose(pose_opt: Option<&HudPoseInput>, pack: &PackData) -> Option<String> {
    let p = pose_opt?;
    if p.target_kind == "indoor" {
        return Some(format!(
            "indoor:{}:{}",
            p.scene_id.as_deref().unwrap_or(""),
            p.floor_id.as_deref().unwrap_or("")
        ));
    }
    pack.regions
        .iter()
        .find(|r| point_in_polygon(p.lat, p.lng, &r.points))
        .map(|r| format!("surface:{}", r.name))
}

fn pick_nearest_scene_entry<'a>(
    pack: &'a PackData,
    scene_id: &str,
    ref_surface: Option<[f64; 2]>,
) -> Option<(&'a crate::pack_loader::IndoorScene, &'a crate::pack_loader::IndoorEntry)> {
    let scene = pack.indoor.scenes.iter().find(|s| s.id == scene_id)?;
    let Some([rlat, rlng]) = ref_surface else {
        return scene.entries.first().map(|e| (scene, e));
    };
    scene
        .entries
        .iter()
        .min_by(|a, b| {
            let da = (a.pos[0] - rlat).hypot(a.pos[1] - rlng);
            let db = (b.pos[0] - rlat).hypot(b.pos[1] - rlng);
            da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
        })
        .map(|e| (scene, e))
}

fn nearest_entry_distance(pack: &PackData, scene_id: &str, ref_surface: [f64; 2]) -> Option<f64> {
    let (_, entry) = pick_nearest_scene_entry(pack, scene_id, Some(ref_surface))?;
    Some((entry.pos[0] - ref_surface[0]).hypot(entry.pos[1] - ref_surface[1]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pack_loader::{
        DistrictRegion, IndoorData, IndoorEntry, IndoorFloor, IndoorPlacement, IndoorScene,
        MarkerRecord,
    };

    fn make_marker(
        id: &str,
        item_id: &str,
        region: &str,
        lat: f64,
        lng: f64,
        indoor: Option<IndoorPlacement>,
    ) -> MarkerRecord {
        MarkerRecord {
            id: id.to_string(),
            category_id: "chest".to_string(),
            item_id: item_id.to_string(),
            name: format!("点位 {}", id),
            pos: [lat, lng],
            note: None,
            rewards: Vec::new(),
            crystal: Default::default(),
            image: None,
            title: None,
            reward_note: None,
            resolved_region: region.to_string(),
            objective: None,
            indoor,
            provisional: false,
            range: None,
            passwords: Vec::new(),
        }
    }

    fn make_pack(markers: Vec<MarkerRecord>) -> PackData {
        let mut pack = PackData {
            pack_dir: ".".to_string(),
            map_width: 6144,
            map_height: 4096,
            categories: Vec::new(),
            markers,
            regions: vec![
                DistrictRegion {
                    id: "d1".to_string(),
                    name: "商业区".to_string(),
                    points: vec![[0.0, 0.0], [1000.0, 0.0], [1000.0, 1000.0], [0.0, 1000.0]],
                    visible: true,
                },
                DistrictRegion {
                    id: "d2".to_string(),
                    name: "港口区".to_string(),
                    points: vec![
                        [0.0, 1000.0],
                        [1000.0, 1000.0],
                        [1000.0, 2000.0],
                        [0.0, 2000.0],
                    ],
                    visible: true,
                },
            ],
            indoor: IndoorData {
                scenes: vec![IndoorScene {
                    region: None,
                    id: "sewer_a".to_string(),
                    name: "商业区·下水道".to_string(),
                    floors: vec![
                        IndoorFloor {
                            id: "b1".to_string(),
                            label: "B1".to_string(),
                            img: "assets/indoor/b1.webp".to_string(),
                            w: 1000,
                            h: 1000,
                            r#box: None,
                        },
                        IndoorFloor {
                            id: "b2".to_string(),
                            label: "B2".to_string(),
                            img: "assets/indoor/b2.webp".to_string(),
                            w: 1000,
                            h: 1000,
                            r#box: None,
                        },
                    ],
                    entries: vec![
                        IndoorEntry {
                            id: "e_far".to_string(),
                            pos: [900.0, 900.0],
                            img: None,
                        },
                        IndoorEntry {
                            id: "e_near".to_string(),
                            pos: [520.0, 520.0],
                            img: Some("./assets/screenshots/sewer_near.webp".to_string()),
                        },
                    ],
                }],
            },
            total_markers: 0,
            runtime_index: crate::pack_loader::PackRuntimeIndex::default(),
        };
        pack.total_markers = pack.markers.len();
        pack.rebuild_runtime_index();
        pack
    }

    #[test]
    fn nearest_prioritizes_current_district_skips_deferred_and_auto_advances() {
        let pack = make_pack(vec![
            // Closer overall, but in neighboring district "港口区"
            make_marker("M_OTHER_NEAR", "chest_gold", "港口区", 500.0, 1010.0, None),
            // In current district "商业区", deferred (must be skipped when hide)
            make_marker("M_CUR_DEFER", "chest_gold", "商业区", 500.0, 960.0, None),
            // In current district "商业区", eligible
            make_marker("M_CUR_1", "chest_gold", "商业区", 500.0, 900.0, None),
            make_marker("M_CUR_2", "chest_white", "商业区", 500.0, 820.0, None),
        ]);
        let mut progress = ProgressStore::default();
        progress.set_deferred("M_CUR_DEFER", true, Some("缺前置"));
        let cfg = AppConfig::default();
        let pose = HudPoseInput {
            target_kind: "surface".to_string(),
            scene_id: None,
            floor_id: None,
            lat: 500.0,
            lng: 980.0,
            heading_deg: 0.0,
            in_room: false,
        };

        let mut nav = NavigationEngine::new();
        let first = nav.find_nearest(Some(&pose), &pack, &progress, &cfg);
        assert_eq!(first.as_deref(), Some("M_CUR_1"));

        // Skip switches to second marker in current district
        let skipped = nav.skip_current(Some(&pose), &pack, &progress, &cfg);
        assert_eq!(skipped.as_deref(), Some("M_CUR_2"));

        // Mark M_CUR_2 collected -> auto-next picks M_OTHER_NEAR (since M_CUR_1 was skipped in this district)
        progress.set_collected(&["M_CUR_2".to_string()], true, None);
        assert!(nav.on_progress_mutated(Some(&pose), &pack, &progress, &cfg));
        assert_eq!(nav.pinned_id(), Some("M_OTHER_NEAR"));
    }

    #[test]
    fn underground_target_routes_via_nearest_sewer_entry_then_switches_direct() {
        let pack = make_pack(vec![make_marker(
            "SEWER_B2_BOX",
            "chest_safe",
            "商业区",
            0.0,
            0.0,
            Some(IndoorPlacement {
                s: "sewer_a".to_string(),
                f: "b2".to_string(),
                x: 300.0,
                y: 250.0,
            }),
        )]);
        let progress = ProgressStore::default();
        let mut nav = NavigationEngine::new();
        nav.pin_marker("SEWER_B2_BOX".to_string(), false);

        // On surface -> routes to nearest entry e_near (520, 520)
        let surface_pose = HudPoseInput {
            target_kind: "surface".to_string(),
            scene_id: None,
            floor_id: None,
            lat: 500.0,
            lng: 500.0,
            heading_deg: 0.0,
            in_room: false,
        };
        let st_surface = nav.resolve(Some(&surface_pose), &pack, &progress);
        assert!(st_surface.active);
        assert_eq!(st_surface.stage, "to_sewer_entry");
        assert_eq!(st_surface.stage_label, "先去下水道入口");
        assert_eq!(st_surface.effective_kind, "surface");
        assert_eq!(st_surface.effective_lat_lng, Some([520.0, 520.0]));
        assert_eq!(st_surface.entry_id.as_deref(), Some("e_near"));
        assert_eq!(
            st_surface.entry_image.as_deref(),
            Some("./assets/screenshots/sewer_near.webp")
        );
        assert_eq!(st_surface.entry_scene_name.as_deref(), Some("商业区·下水道"));
        assert!(st_surface.distance_meters.is_some());

        // Inside sewer_a on B1 -> prompts floor switch to B2
        let b1_pose = HudPoseInput {
            target_kind: "indoor".to_string(),
            scene_id: Some("sewer_a".to_string()),
            floor_id: Some("b1".to_string()),
            lat: 700.0,
            lng: 280.0,
            heading_deg: 0.0,
            in_room: false,
        };
        let st_b1 = nav.resolve(Some(&b1_pose), &pack, &progress);
        assert_eq!(st_b1.stage, "switch_floor");
        assert_eq!(st_b1.stage_label, "前往 B2 层");

        // Inside sewer_a on B2 -> direct to real indoor coordinates (1000 - 250 = 750, 300)
        let b2_pose = HudPoseInput {
            target_kind: "indoor".to_string(),
            scene_id: Some("sewer_a".to_string()),
            floor_id: Some("b2".to_string()),
            lat: 700.0,
            lng: 280.0,
            heading_deg: 0.0,
            in_room: false,
        };
        let st_b2 = nav.resolve(Some(&b2_pose), &pack, &progress);
        assert_eq!(st_b2.stage, "direct");
        assert_eq!(st_b2.stage_label, "正在追踪收集");
        assert_eq!(st_b2.effective_kind, "indoor");
        assert_eq!(st_b2.effective_lat_lng, Some([750.0, 300.0]));
        assert!(st_b2.distance_meters.is_some());
    }

    #[test]
    fn cross_floor_sewer_distance_uses_flipped_lat_and_manual_deferred_tracking_survives_unrelated_collect() {
        let pack = make_pack(vec![
            // On B2 (h=1000): x=300, y=850 => m_lat = 150 (0px away from ref_lat=150!)
            make_marker(
                "B2_CLOSE",
                "chest_gold",
                "商业区·下水道",
                0.0,
                0.0,
                Some(IndoorPlacement {
                    s: "sewer_a".to_string(),
                    f: "b2".to_string(),
                    x: 300.0,
                    y: 850.0,
                }),
            ),
            // On B2 (h=1000): x=300, y=100 => m_lat = 900 (750px away from ref_lat=150!)
            make_marker(
                "B2_FAR",
                "chest_gold",
                "商业区·下水道",
                0.0,
                0.0,
                Some(IndoorPlacement {
                    s: "sewer_a".to_string(),
                    f: "b2".to_string(),
                    x: 300.0,
                    y: 100.0,
                }),
            ),
            make_marker("SURF_DEF", "chest_gold", "商业区", 500.0, 500.0, None),
            make_marker("SURF_OTHER", "chest_white", "商业区", 520.0, 520.0, None),
        ]);

        let mut progress = ProgressStore::default();
        let cfg = AppConfig::default();
        let b1_pose = HudPoseInput {
            target_kind: "indoor".to_string(),
            scene_id: Some("sewer_a".to_string()),
            floor_id: Some("b1".to_string()),
            lat: 150.0,
            lng: 300.0,
            heading_deg: 0.0,
            in_room: false,
        };

        let mut nav = NavigationEngine::new();
        let picked = nav.find_nearest(Some(&b1_pose), &pack, &progress, &cfg);
        assert_eq!(
            picked.as_deref(),
            Some("B2_CLOSE"),
            "Cross-floor indoor distance must convert y via fl_h - y before comparing against ref_lat"
        );

        // User manually pins an already-deferred marker from the 稍后再拿 list, then collects an unrelated marker
        progress.set_deferred("SURF_DEF", true, Some("缺前置"));
        nav.pin_marker("SURF_DEF".to_string(), false);
        progress.set_collected(&["SURF_OTHER".to_string()], true, None);
        let changed = nav.on_progress_mutated_with_context(
            Some(&b1_pose),
            &pack,
            &progress,
            &cfg,
            None,
        );
        assert!(!changed, "Collecting an unrelated marker must NOT clear manually pinned deferred marker");
        assert_eq!(nav.pinned_id(), Some("SURF_DEF"));

        // Explicitly deferring the currently tracked marker DOES clear manual tracking
        let changed_on_defer = nav.on_progress_mutated_with_context(
            Some(&b1_pose),
            &pack,
            &progress,
            &cfg,
            Some("SURF_DEF"),
        );
        assert!(changed_on_defer);
        assert_eq!(nav.pinned_id(), None);
    }

    #[test]
    fn deferred_view_limits_nearest_skip_and_auto_next_until_exit() {
        let pack = make_pack(vec![
            make_marker("A", "chest_white", "商业区", 500.0, 500.0, None),
            make_marker("B", "chest_gold", "商业区", 500.0, 510.0, None),
            make_marker("C", "chest_gold", "商业区", 500.0, 520.0, None),
        ]);
        let pose = HudPoseInput {
            target_kind: "surface".into(), scene_id: None, floor_id: None,
            lat: 500.0, lng: 500.0, heading_deg: 0.0, in_room: false,
        };
        let mut progress = ProgressStore::default();
        let mut nav = NavigationEngine::new();
        let mut cfg = AppConfig::default();
        nav.pin_marker("A".into(), true);
        cfg.only_deferred = true;
        cfg.only_with_password = true;
        cfg.hidden_item_ids.push("chest_gold".into());
        cfg.elevation_filter = "elevated".into();
        assert!(nav.find_nearest(Some(&pose), &pack, &progress, &cfg).is_none());
        assert!(nav.pinned_id().is_none());
        progress.set_deferred("B", true, None);
        progress.set_deferred("C", true, Some("回头"));
        assert_eq!(nav.find_nearest(Some(&pose), &pack, &progress, &cfg).as_deref(), Some("B"));
        assert_eq!(nav.skip_current(Some(&pose), &pack, &progress, &cfg).as_deref(), Some("C"));
        cfg.hud_deferred_mode = "demote".into();
        nav.find_nearest(Some(&pose), &pack, &progress, &cfg);
        progress.set_collected(&["B".into()], true, None);
        assert!(nav.on_progress_mutated(Some(&pose), &pack, &progress, &cfg));
        assert_eq!(nav.pinned_id(), Some("C"));
        progress.set_deferred("C", false, None);
        assert!(nav.on_progress_mutated(Some(&pose), &pack, &progress, &cfg));
        assert!(nav.pinned_id().is_none());
        cfg.only_deferred = false;
        assert!(nav.find_nearest(Some(&pose), &pack, &progress, &cfg).is_none());
    }

    #[test]
    fn nearest_honors_only_with_password_filter() {
        let mut safe_marker = make_marker("M_SAFE", "chest_safe", "商业区", 500.0, 700.0, None);
        safe_marker.passwords = vec!["1357".to_string()];
        let near_plain = make_marker("M_PLAIN", "chest_gold", "商业区", 500.0, 960.0, None);
        let pack = make_pack(vec![near_plain, safe_marker]);
        let progress = ProgressStore::default();
        let pose = HudPoseInput {
            target_kind: "surface".to_string(),
            scene_id: None,
            floor_id: None,
            lat: 500.0,
            lng: 980.0,
            heading_deg: 0.0,
            in_room: false,
        };

        let mut cfg = AppConfig::default();
        let mut nav = NavigationEngine::new();
        assert_eq!(
            nav.find_nearest(Some(&pose), &pack, &progress, &cfg).as_deref(),
            Some("M_PLAIN")
        );

        cfg.only_with_password = true;
        nav.clear();
        assert_eq!(
            nav.find_nearest(Some(&pose), &pack, &progress, &cfg).as_deref(),
            Some("M_SAFE"),
            "Alt+N nearest navigation must skip passwordless markers when only_with_password is active"
        );
    }
}
