use crate::{
    crystals::Status,
    emit_radar_data_snapshot,
    navigation::{NavigationEngine, MINIMAP_RADIUS_METERS},
    now_epoch_ms,
    pack_loader::{point_in_polygon, MarkerRecord, PackData},
    proximity_hud::{
        format_hud_marker_name, matches_elevation_filter, resolve_marker_elevation_level,
        HudPoseInput, ProximityHudRouteInfo, INDOOR_MINIMAP_R_PX, SURFACE_MINIMAP_R_PX,
    },
    resolve_and_emit_navigation_state, snapshot_config,
    storage::{atomic_write_json, normalize_elevation_filter, AppConfig, ProgressStore},
    sync_hud_window_and_hotkeys, AppState, RadarRoutePayload, RadarRouteStop,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    path::Path,
    sync::atomic::{AtomicU64, Ordering},
};
use tauri::{AppHandle, Emitter, Manager};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    Shortest,
    Value,
    Efficiency,
}

impl Mode {
    pub fn as_str(self) -> &'static str {
        match self {
            Mode::Shortest => "shortest",
            Mode::Value => "value",
            Mode::Efficiency => "efficiency",
        }
    }
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Filter {
    Visible,
    All,
    Deferred,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Layer {
    Both,
    Surface,
    Indoor,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Options {
    pub mode: Mode,
    pub filter: Filter,
    pub layer: Layer,
    pub current: bool,
    pub districts: Vec<String>,
    pub limit: usize,
    pub exclude_pending: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub options: Options,
    pub ids: Vec<String>,
    pub remaining: Vec<String>,
    pub running: bool,
    pub meters: u32,
    #[serde(default)]
    pub partial: bool,
    #[serde(skip_deserializing)]
    pub token: u64,
    #[serde(skip)]
    pub generation: u64,
}

fn eligible(m: &MarkerRecord, opt: &Options, progress: &ProgressStore) -> bool {
    !progress.collected_ids.contains(&m.id)
        && progress.deferred.contains_key(&m.id) == (opt.filter == Filter::Deferred)
        && (opt.mode == Mode::Shortest
            || (m.crystal.value.unwrap_or(0) > 0
                && !(opt.exclude_pending && m.crystal.status == Status::Pending)))
}

impl Plan {
    pub fn sync(
        &mut self,
        pack: &PackData,
        progress: &ProgressStore,
        pose_opt: Option<&HudPoseInput>,
    ) -> bool {
        let gen_changed = self.generation != pack.runtime_index.generation;
        let mut index_opt: Option<LayerIndex<'_>> = None;
        if gen_changed {
            let idx = LayerIndex::new(pack);
            let mut seen = HashSet::new();
            self.ids.retain(|id| {
                pack.marker_by_id(id)
                    .is_some_and(|m| location(pack, &idx, m, &self.options).is_some())
                    && seen.insert(id.clone())
            });
            index_opt = Some(idx);
        }
        // Zero-allocation fast-check: avoid allocating a new Vec<String> when the active route stops didn't change
        let remaining_unchanged = self
            .ids
            .iter()
            .filter(|id| {
                pack.marker_by_id(id)
                    .is_some_and(|m| eligible(m, &self.options, progress))
            })
            .eq(self.remaining.iter());
        let remaining_changed = !remaining_unchanged;
        if remaining_changed {
            let next_remaining: Vec<String> = self
                .ids
                .iter()
                .filter(|id| {
                    pack.marker_by_id(id)
                        .is_some_and(|m| eligible(m, &self.options, progress))
                })
                .cloned()
                .collect();
            self.remaining = next_remaining;
        }
        if gen_changed || remaining_changed {
            let idx = index_opt.get_or_insert_with(|| LayerIndex::new(pack));
            let (meters, partial) =
                measure_remaining(pack, idx, &self.options, &self.remaining, pose_opt);
            self.meters = meters;
            self.partial = partial;
        }
        self.generation = pack.runtime_index.generation;
        gen_changed || remaining_changed
    }

    pub fn refresh_metrics(&mut self, pack: &PackData, pose_opt: Option<&HudPoseInput>) {
        let idx = LayerIndex::new(pack);
        let (meters, partial) =
            measure_remaining(pack, &idx, &self.options, &self.remaining, pose_opt);
        self.meters = meters;
        self.partial = partial;
    }
}

const SURFACE_SCALE: f64 = MINIMAP_RADIUS_METERS / SURFACE_MINIMAP_R_PX;
const INDOOR_SCALE: f64 = MINIMAP_RADIUS_METERS / INDOOR_MINIMAP_R_PX;

fn next_route_token() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

#[inline(always)]
fn fast_dist_sq(a: [f64; 2], b: [f64; 2]) -> f64 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    dx.mul_add(dx, dy * dy)
}

#[inline(always)]
fn fast_dist(a: [f64; 2], b: [f64; 2]) -> f64 {
    fast_dist_sq(a, b).sqrt()
}

struct LayerIndex<'a> {
    scenes: HashMap<&'a str, (&'a crate::pack_loader::IndoorScene, u16)>,
    layers: HashMap<(&'a str, &'a str), u16>,
}

impl<'a> LayerIndex<'a> {
    fn new(pack: &'a PackData) -> Self {
        let mut scenes = HashMap::with_capacity(pack.indoor.scenes.len());
        let mut layers = HashMap::new();
        let mut next_layer: u16 = 1;
        for (idx, sc) in pack.indoor.scenes.iter().enumerate() {
            let scene_id = (idx + 1) as u16;
            scenes.insert(sc.id.as_str(), (sc, scene_id));
            for fl in &sc.floors {
                layers.insert((sc.id.as_str(), fl.id.as_str()), next_layer);
                next_layer = next_layer.saturating_add(1);
            }
        }
        Self { scenes, layers }
    }

    #[inline]
    fn point(&self, xy: [f64; 2], surface: [f64; 2], scene: &'a str, floor: &'a str) -> Point<'a> {
        if scene.is_empty() {
            return Point {
                xy,
                surface,
                scene_id: 0,
                layer_id: 0,
                scale: SURFACE_SCALE,
                entries: &[],
            };
        }
        let (entries, scene_id) = self
            .scenes
            .get(scene)
            .map(|(sc, id)| (sc.entries.as_slice(), *id))
            .unwrap_or((&[], u16::MAX));
        let layer_id = self
            .layers
            .get(&(scene, floor))
            .copied()
            .unwrap_or(u16::MAX);
        Point {
            xy,
            surface,
            scene_id,
            layer_id,
            scale: INDOOR_SCALE,
            entries,
        }
    }
}

#[derive(Clone, Copy)]
struct Point<'a> {
    xy: [f64; 2],
    surface: [f64; 2],
    scene_id: u16,
    layer_id: u16,
    scale: f64,
    entries: &'a [crate::pack_loader::IndoorEntry],
}

impl<'a> Point<'a> {
    #[inline(always)]
    fn same_layer(self, other: Self) -> bool {
        self.layer_id == other.layer_id
    }

    #[inline(always)]
    fn distance(self, other: Self) -> f64 {
        if self.layer_id == other.layer_id {
            return fast_dist(self.xy, other.xy) * self.scale;
        }
        // Entry points have surface coordinates only. Keep transition costs out of displayed mileage.
        if self.scene_id == other.scene_id {
            return MINIMAP_RADIUS_METERS;
        }
        let mut d = f64::INFINITY;
        if self.entries.is_empty() {
            for e in other.entries {
                d = d.min(fast_dist(self.surface, e.pos));
            }
        } else if other.entries.is_empty() {
            for e in self.entries {
                d = d.min(fast_dist(e.pos, other.surface));
            }
        } else {
            for a in self.entries {
                for b in other.entries {
                    d = d.min(fast_dist(a.pos, b.pos));
                }
            }
        }
        if !d.is_finite() {
            d = fast_dist(self.surface, other.surface);
        }
        d * SURFACE_SCALE + MINIMAP_RADIUS_METERS
    }
}

fn measure_remaining(
    pack: &PackData,
    index: &LayerIndex<'_>,
    options: &Options,
    remaining: &[String],
    pose_opt: Option<&HudPoseInput>,
) -> (u32, bool) {
    if remaining.is_empty() {
        return (0, false);
    }
    let mut meters = 0.0;
    let mut partial = false;
    let mut prev: Option<Point<'_>> = pose_opt.and_then(|pose| {
        let is_indoor = pose.target_kind == "indoor";
        let scene = if is_indoor {
            pose.scene_id.as_deref().unwrap_or_default()
        } else {
            ""
        };
        let floor = if is_indoor {
            pose.floor_id.as_deref().unwrap_or_default()
        } else {
            ""
        };
        if is_indoor && pack.floor_height(scene, floor).is_none() {
            return None;
        }
        let here = [pose.lat, pose.lng];
        let indoors = is_indoor
            .then(|| index.scenes.get(scene).map(|(s, _)| *s))
            .flatten();
        Some(index.point(
            here,
            indoors
                .and_then(|s| s.entries.first())
                .map(|e| e.pos)
                .unwrap_or(here),
            scene,
            floor,
        ))
    });
    for id in remaining {
        let Some(m) = pack.marker_by_id(id) else {
            continue;
        };
        let Some(at) = location(pack, index, m, options) else {
            continue;
        };
        if let Some(p) = prev {
            if p.same_layer(at) {
                meters += p.distance(at);
            } else {
                partial = true;
                if p.scene_id != at.scene_id && (!p.entries.is_empty() || !at.entries.is_empty()) {
                    meters += (p.distance(at) - MINIMAP_RADIUS_METERS).max(0.0);
                }
            }
        }
        prev = Some(at);
    }
    (meters.round() as u32, partial)
}

pub fn build_hud_route_info(plan: &Plan, pack: &PackData) -> Option<ProximityHudRouteInfo> {
    if !plan.running || plan.remaining.is_empty() {
        return None;
    }
    let total_stops = plan.ids.len().max(plan.remaining.len());
    let remaining_stops = plan.remaining.len();
    let completed_stops = total_stops.saturating_sub(remaining_stops);
    let remaining_crystals: u32 = plan
        .remaining
        .iter()
        .filter_map(|id| pack.marker_by_id(id).and_then(|m| m.crystal.value))
        .sum();
    let next_stop_name = plan
        .remaining
        .get(1)
        .and_then(|id| pack.marker_by_id(id))
        .map(format_hud_marker_name);
    Some(ProximityHudRouteInfo {
        mode: plan.options.mode.as_str().to_string(),
        total_stops,
        remaining_stops,
        completed_stops,
        remaining_crystals,
        meters: plan.meters,
        next_stop_name,
    })
}

pub fn build_radar_route_payload(
    plan_opt: Option<&Plan>,
    pack: &PackData,
    pose_opt: Option<&HudPoseInput>,
) -> RadarRoutePayload {
    let Some(plan) = plan_opt.filter(|p| p.running && !p.remaining.is_empty()) else {
        return RadarRoutePayload::inactive();
    };
    let mut stops: Vec<RadarRouteStop> = Vec::with_capacity(plan.remaining.len() + 8);
    let mut remaining_crystals = 0u32;
    let mut prev_surface: Option<[f64; 2]> = pose_opt.and_then(|p| {
        if p.target_kind == "surface" {
            Some([p.lat, p.lng])
        } else {
            p.scene_id
                .as_deref()
                .and_then(|sid| pack.indoor.scenes.iter().find(|s| s.id == sid))
                .and_then(|sc| sc.entries.first())
                .map(|e| e.pos)
        }
    });
    let mut prev_scene: Option<&str> = pose_opt
        .filter(|p| p.target_kind == "indoor")
        .and_then(|p| p.scene_id.as_deref());

    for (idx, id) in plan.remaining.iter().enumerate() {
        let Some(m) = pack.marker_by_id(id) else {
            continue;
        };
        remaining_crystals += m.crystal.value.unwrap_or(0);
        let num = idx + 1;
        if let Some(ind) = &m.indoor {
            // Surface sewer entrance hop when entering a different sewer (from surface, another sewer, or no pose)
            if prev_scene != Some(ind.s.as_str()) {
                if let Some(scene) = pack.indoor.scenes.iter().find(|s| s.id == ind.s) {
                    let picked = if let Some(from) = prev_surface {
                        scene.entries.iter().min_by(|a, b| {
                            let da = fast_dist(from, a.pos);
                            let db = fast_dist(from, b.pos);
                            da.total_cmp(&db)
                        })
                    } else {
                        scene.entries.first()
                    };
                    if let Some(entry) = picked {
                        stops.push(RadarRouteStop {
                            id: format!("__entry__{}__{}", ind.s, num),
                            lat: entry.pos[0],
                            lng: entry.pos[1],
                            scene_id: None,
                            floor_id: None,
                            is_entry: true,
                            num,
                        });
                        prev_surface = Some(entry.pos);
                    }
                }
            }
            if let Some(fl_h) = pack.floor_height(&ind.s, &ind.f) {
                stops.push(RadarRouteStop {
                    id: m.id.clone(),
                    lat: fl_h - ind.y,
                    lng: ind.x,
                    scene_id: Some(ind.s.clone()),
                    floor_id: Some(ind.f.clone()),
                    is_entry: false,
                    num,
                });
            }
            prev_scene = Some(ind.s.as_str());
        } else {
            stops.push(RadarRouteStop {
                id: m.id.clone(),
                lat: m.pos[0],
                lng: m.pos[1],
                scene_id: None,
                floor_id: None,
                is_entry: false,
                num,
            });
            prev_surface = Some(m.pos);
            prev_scene = None;
        }
    }

    RadarRoutePayload {
        active: true,
        mode: plan.options.mode.as_str().to_string(),
        remaining_count: plan.remaining.len(),
        total_count: plan.ids.len().max(plan.remaining.len()),
        remaining_crystals,
        meters: plan.meters,
        stops,
    }
}

#[derive(Clone, Copy)]
struct Stop<'a> {
    marker: &'a MarkerRecord,
    at: Point<'a>,
}

fn optimize(origin: Point, path: &mut [Stop]) {
    let n = path.len();
    if n < 2 {
        return;
    }
    // Compact L1-friendly parallel arrays for coordinates, layers, and consecutive edge lengths,
    // combined with Bentley's "don't-look" bits so passes 2..8 skip converged neighborhoods.
    let mut xs = Vec::with_capacity(n);
    let mut ys = Vec::with_capacity(n);
    let mut layers = Vec::with_capacity(n);
    for s in path.iter() {
        xs.push(s.at.xy[0]);
        ys.push(s.at.xy[1]);
        layers.push(s.at.layer_id);
    }
    let mut edge_next = vec![0.0_f64; n];
    for k in 0..n - 1 {
        edge_next[k] = path[k].at.distance(path[k + 1].at);
    }
    let mut dont_look = vec![false; n];
    // Reverse open segments only. Keeping both ends on the same layer preserves grouped sewer visits.
    for _ in 0..8 {
        let mut changed = false;
        for i in 0..n {
            if dont_look[i] {
                continue;
            }
            let prev = if i == 0 { origin } else { path[i - 1].at };
            let prev_x = prev.xy[0];
            let prev_y = prev.xy[1];
            let mut a = path[i].at;
            let mut a_layer = layers[i];
            let mut prev_to_a = prev.distance(a);
            let prev_same_as_a = prev.layer_id == a_layer;
            let prev_scale = prev.scale;
            let inv_prev_scale = 1.0 / prev_scale;
            let mut improved_i = false;
            for j in i + 1..n {
                if a_layer != layers[j] {
                    continue;
                }
                let has_next = j + 1 < n;
                let prev_to_b = if prev_same_as_a {
                    let budget = if has_next {
                        prev_to_a + edge_next[j] - 0.01
                    } else {
                        prev_to_a - 0.01
                    };
                    if budget <= 0.0 {
                        continue;
                    }
                    let raw_budget = budget * inv_prev_scale;
                    let dx = prev_x - xs[j];
                    if dx.abs() >= raw_budget {
                        continue;
                    }
                    let dy = prev_y - ys[j];
                    let d_sq = dx.mul_add(dx, dy * dy);
                    if d_sq >= raw_budget * raw_budget {
                        continue;
                    }
                    d_sq.sqrt() * prev_scale
                } else {
                    prev.distance(path[j].at)
                };
                let mut delta = prev_to_b - prev_to_a;
                if has_next {
                    delta += a.distance(path[j + 1].at) - edge_next[j];
                }
                if delta < -0.01 {
                    path[i..=j].reverse();
                    xs[i..=j].reverse();
                    ys[i..=j].reverse();
                    layers[i..=j].reverse();
                    edge_next[i..j].reverse();
                    if i > 0 {
                        edge_next[i - 1] = path[i - 1].at.distance(path[i].at);
                        dont_look[i - 1] = false;
                    }
                    dont_look[i] = false;
                    dont_look[j] = false;
                    if has_next {
                        edge_next[j] = path[j].at.distance(path[j + 1].at);
                        dont_look[j + 1] = false;
                    }
                    a = path[i].at;
                    a_layer = layers[i];
                    prev_to_a = prev.distance(a);
                    improved_i = true;
                    changed = true;
                }
            }
            if !improved_i {
                dont_look[i] = true;
            }
        }
        if !changed {
            break;
        }
    }
}

fn location<'a>(
    pack: &'a PackData,
    index: &LayerIndex<'a>,
    m: &'a MarkerRecord,
    options: &Options,
) -> Option<Point<'a>> {
    let (at, region) = if let Some(ind) = &m.indoor {
        if options.layer == Layer::Surface {
            return None;
        }
        let h = pack.floor_height(&ind.s, &ind.f)?;
        let p = index.point([h - ind.y, ind.x], m.pos, &ind.s, &ind.f);
        let reg = index
            .scenes
            .get(ind.s.as_str())
            .and_then(|(s, _)| s.region.as_deref())
            .unwrap_or(m.resolved_region.trim_end_matches("·下水道"));
        (p, reg)
    } else {
        if options.layer == Layer::Indoor {
            return None;
        }
        (
            index.point(m.pos, m.pos, "", ""),
            m.resolved_region.as_str(),
        )
    };
    (options.districts.is_empty() || options.districts.iter().any(|s| s == region)).then_some(at)
}

fn plan(
    pack: &PackData,
    cfg: &AppConfig,
    progress: &ProgressStore,
    pose: &HudPoseInput,
    mut options: Options,
    restrict: Option<&HashSet<String>>,
) -> Result<Plan, String> {
    let index = LayerIndex::new(pack);
    let is_indoor = pose.target_kind == "indoor";
    let scene = if is_indoor {
        pose.scene_id.as_deref().unwrap_or_default()
    } else {
        ""
    };
    let floor = if is_indoor {
        pose.floor_id.as_deref().unwrap_or_default()
    } else {
        ""
    };
    let here = [pose.lat, pose.lng];
    let indoors = is_indoor
        .then(|| index.scenes.get(scene).map(|(s, _)| *s))
        .flatten();
    if is_indoor && pack.floor_height(scene, floor).is_none() {
        return Err("waiting".into());
    }
    let origin = index.point(
        here,
        indoors
            .and_then(|s| s.entries.first())
            .map(|e| e.pos)
            .unwrap_or(here),
        scene,
        floor,
    );
    if !options.districts.is_empty() {
        options.districts = options
            .districts
            .into_iter()
            .map(|d| d.trim().to_owned())
            .filter(|d| !d.is_empty())
            .collect();
    }
    if options.current {
        let district = if let Some(sc) = indoors {
            Some(
                sc.region
                    .as_deref()
                    .unwrap_or(sc.name.trim_end_matches("·下水道")),
            )
        } else {
            pack.regions
                .iter()
                .find(|r| point_in_polygon(pose.lat, pose.lng, &r.points))
                .map(|r| r.name.as_str())
        }
        .ok_or("district")?;
        options.districts = vec![district.to_owned()];
        options.current = false;
    }
    let hidden_set: HashSet<&str> = cfg.hidden_item_ids.iter().map(String::as_str).collect();
    let elev_filter = normalize_elevation_filter(&cfg.elevation_filter);
    let mut seen = HashSet::new();
    let mut candidates = Vec::new();
    for m in &pack.markers {
        if !eligible(m, &options, progress) || !seen.insert(&m.id) {
            continue;
        }
        if let Some(ids) = restrict {
            if !ids.contains(&m.id) {
                continue;
            }
        } else if options.filter == Filter::Visible
            && (hidden_set.contains(m.item_id.as_str())
                || (cfg.only_with_password && m.passwords.is_empty())
                || !matches_elevation_filter(
                    resolve_marker_elevation_level(m, &progress.elevation_overrides),
                    &elev_filter,
                ))
        {
            continue;
        }
        let Some(at) = location(pack, &index, m, &options) else {
            continue;
        };
        candidates.push(Stop { marker: m, at });
    }
    if candidates.is_empty() {
        return Err("empty".into());
    }
    let limit = if options.mode == Mode::Shortest || options.limit == 0 || restrict.is_some() {
        candidates.len()
    } else {
        options.limit.min(candidates.len())
    };
    let value = |s: &Stop| s.marker.crystal.value.unwrap_or(0);
    if options.mode == Mode::Value {
        let mut ranked: Vec<(u32, f64, Stop<'_>)> = candidates
            .into_iter()
            .map(|s| (value(&s), origin.distance(s.at), s))
            .collect();
        ranked.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| a.1.total_cmp(&b.1))
                .then_with(|| a.2.marker.id.cmp(&b.2.marker.id))
        });
        ranked.truncate(limit);
        candidates = ranked.into_iter().map(|(_, _, s)| s).collect();
    }
    if options.mode == Mode::Efficiency {
        let mut at = origin;
        let mut chosen = Vec::with_capacity(limit);
        for _ in 0..limit {
            let score = |s: &Stop| (at.distance(s.at).max(1.0)) / f64::from(value(s));
            let idx = candidates
                .iter()
                .enumerate()
                .min_by(|(_, a), (_, b)| {
                    score(a)
                        .total_cmp(&score(b))
                        .then_with(|| a.marker.id.cmp(&b.marker.id))
                })
                .unwrap()
                .0;
            let next = candidates.swap_remove(idx);
            at = next.at;
            chosen.push(next);
        }
        candidates = chosen;
    }
    let mut path = Vec::with_capacity(limit);
    let mut at = origin;
    // Preserve the first ranked stop even when the player requests every reward.
    if options.mode != Mode::Shortest {
        let first = candidates.swap_remove(0);
        at = first.at;
        path.push(first);
    }
    while !candidates.is_empty() {
        let mut best_idx = 0usize;
        let mut best_rank = u8::MAX;
        let mut best_metric = f64::INFINITY;
        let mut best_id = "";
        for (idx, s) in candidates.iter().enumerate() {
            let rank = if at.scene_id == 0 || at.layer_id == s.at.layer_id {
                0u8
            } else if at.scene_id == s.at.scene_id {
                1u8
            } else {
                2u8
            };
            if rank > best_rank {
                continue;
            }
            // Use exact squared distance when both candidates are on the same layer to skip sqrt().
            let metric = if at.layer_id == s.at.layer_id {
                fast_dist_sq(at.xy, s.at.xy) * (at.scale * at.scale)
            } else {
                let d = at.distance(s.at);
                d * d
            };
            let better = rank < best_rank
                || match metric.total_cmp(&best_metric) {
                    std::cmp::Ordering::Less => true,
                    std::cmp::Ordering::Equal => s.marker.id.as_str() < best_id,
                    std::cmp::Ordering::Greater => false,
                };
            if better {
                best_idx = idx;
                best_rank = rank;
                best_metric = metric;
                best_id = s.marker.id.as_str();
            }
        }
        let next = candidates.swap_remove(best_idx);
        at = next.at;
        path.push(next);
    }
    if options.mode == Mode::Shortest {
        optimize(origin, &mut path);
    } else {
        optimize(path[0].at, &mut path[1..]);
    }
    let mut meters = 0.;
    let mut partial = false;
    at = origin;
    for s in &path {
        if at.same_layer(s.at) {
            meters += at.distance(s.at);
        } else {
            partial = true;
            if at.scene_id != s.at.scene_id && (!at.entries.is_empty() || !s.at.entries.is_empty()) {
                meters += (at.distance(s.at) - MINIMAP_RADIUS_METERS).max(0.);
            }
        }
        at = s.at;
    }
    let ids = path.iter().map(|s| s.marker.id.clone()).collect::<Vec<_>>();
    Ok(Plan {
        options,
        remaining: ids.clone(),
        ids,
        running: false,
        meters: meters.round() as u32,
        partial,
        token: next_route_token(),
        generation: pack.runtime_index.generation,
    })
}

impl NavigationEngine {
    pub fn restore_route(&mut self, dir: &Path, pack: Option<&PackData>, progress: &ProgressStore) {
        let Ok(data) = std::fs::read(dir.join("route.json")) else {
            return;
        };
        if let Ok(mut plan) = serde_json::from_slice::<Plan>(&data) {
            plan.running = false;
            if plan.token == 0 {
                plan.token = next_route_token();
            }
            if let Some(pack) = pack {
                plan.sync(pack, progress, None);
            }
            if !plan.remaining.is_empty() {
                self.route = Some(plan);
            }
        }
    }

    pub fn pause_route(&mut self) {
        if let Some(route) = &mut self.route {
            if route.running {
                route.running = false;
                self.route_dirty = true;
                self.clear();
            }
        }
    }

    pub fn advance_route(&mut self, pack: &PackData, progress: &ProgressStore) -> bool {
        self.advance_route_with_pose(pack, progress, None)
    }

    pub fn advance_route_with_pose(
        &mut self,
        pack: &PackData,
        progress: &ProgressStore,
        pose_opt: Option<&HudPoseInput>,
    ) -> bool {
        // Keep any in-flight preview synchronized when a marker is collected/deferred
        if let Some(prev) = &mut self.preview {
            prev.sync(pack, progress, pose_opt);
        }
        let Some(route) = &mut self.route else {
            return false;
        };
        let active = route.running;
        if route.sync(pack, progress, pose_opt) {
            self.route_dirty = true;
        }
        if active {
            if let Some(next) = route.remaining.first().cloned() {
                self.pin_marker(next, false);
            } else {
                route.running = false;
                self.route_dirty = true;
                self.clear();
            }
        }
        active
    }
}

pub fn publish(app: &AppHandle) {
    let state = app.state::<AppState>();
    let (snapshot, radar_membership_changed) = {
        let Ok(mut nav) = state.navigation.lock() else {
            return;
        };
        if !nav.route_dirty {
            return;
        }
        nav.route_dirty = false;
        let next_key = nav.route.as_ref().map(|r| (r.running, r.token));
        let membership_changed = nav.last_radar_route_key != next_key;
        nav.last_radar_route_key = next_key;
        (nav.route.clone(), membership_changed)
    };
    state.bump_mobile_route();
    let _ = app.emit_to("main", "route-updated", &snapshot);

    // Keep Floating Minimap route path & markers in sync with minimal IPC:
    // - Skip when radar is hidden (flush_radar_data_if_dirty pushes fresh route on reveal).
    // - Only send full ~250KB marker snapshot when route starts/pauses/ends/switches; single-stop
    //   collection already updates radar markers via lightweight ~200B `emit_radar_markers_delta`.
    if state.radar_visible.load(Ordering::Relaxed) {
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
        let radar_route = match pack_opt.as_ref() {
            Some(pack) => build_radar_route_payload(snapshot.as_ref(), pack, pose_opt.as_ref()),
            None => RadarRoutePayload::inactive(),
        };
        let _ = app.emit_to("radar", "radar-route-updated", radar_route);
        if radar_membership_changed {
            emit_radar_data_snapshot(app);
        }
    } else if radar_membership_changed {
        state.radar_data_dirty.store(true, Ordering::Release);
    }

    if state.selftest_mode {
        return;
    }
    // Persist route.json off the hot IPC thread (serialized via state.route_save so latest state always wins)
    let app_save = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let st = app_save.state::<AppState>();
        let Ok(_guard) = st.route_save.lock() else {
            return;
        };
        let current = st.navigation.lock().ok().and_then(|n| n.route.clone());
        if let Ok(data) = serde_json::to_vec(&current) {
            if atomic_write_json(&st.data_dir.join("route.json"), &data, "route", false).is_err() {
                let _ = app_save.emit_to("main", "route-save-failed", ());
            }
        }
    });
}

fn live_pose(state: &AppState) -> Result<HudPoseInput, String> {
    if !state.cfg_live_track_player.load(Ordering::Relaxed)
        || !state
            .availability
            .lock()
            .is_ok_and(|a| a.status_str() == "tracking")
    {
        return Err("waiting".into());
    }
    let tracker = state.tracker.lock().map_err(|_| "waiting")?;
    if !tracker.has_recent_pose(now_epoch_ms(), 2000) || tracker.has_occlusion_gap() {
        return Err("waiting".into());
    }
    tracker.latest_hud_pose(false).ok_or("waiting".into())
}

pub async fn preview_route_for_app(
    app: AppHandle,
    options: Options,
    reorder: bool,
    hidden_override: Option<Vec<String>>,
) -> Result<Plan, String> {
    let state = app.state::<AppState>();
    let pose = live_pose(&state)?;
    let pack = state
        .pack
        .lock()
        .map_err(|_| "pack")?
        .clone()
        .ok_or("pack")?;
    let mut cfg = (*snapshot_config(&state)).clone();
    if let Some(hidden) = hidden_override {
        // Mobile map only filters by its own item visibility list (no PC password/elevation filter).
        cfg.hidden_item_ids = hidden;
        cfg.only_with_password = false;
        cfg.elevation_filter = "all".to_string();
    }
    let mut progress = ProgressStore::default();
    {
        let p = state.progress.lock().map_err(|_| "progress")?;
        progress.collected_ids = p.collected_ids.clone();
        progress.deferred = p.deferred.clone();
        progress.elevation_overrides = p.elevation_overrides.clone();
    }
    let (opts, restrict) = if reorder {
        let nav = state.navigation.lock().map_err(|_| "route")?;
        let r = nav.route.as_ref().ok_or("empty")?;
        (
            r.options.clone(),
            Some(r.remaining.iter().cloned().collect()),
        )
    } else {
        (options, None)
    };
    let next = tauri::async_runtime::spawn_blocking(move || {
        plan(&pack, &cfg, &progress, &pose, opts, restrict.as_ref())
    })
    .await
    .map_err(|_| "route")??;
    state.navigation.lock().map_err(|_| "route")?.preview = Some(next.clone());
    Ok(next)
}

#[tauri::command]
pub async fn preview_route(
    app: AppHandle,
    options: Options,
    reorder: bool,
) -> Result<Plan, String> {
    preview_route_for_app(app, options, reorder, None).await
}

#[tauri::command]
pub fn route_state(app: AppHandle) -> Option<Plan> {
    let state = app.state::<AppState>();
    let result = state.navigation.lock().ok().and_then(|n| n.route.clone());
    result
}

pub fn route_action_for_app(
    app: AppHandle,
    action: String,
    token: Option<u64>,
) -> Result<Option<Plan>, String> {
    let state = app.state::<AppState>();
    let pack = state
        .pack
        .lock()
        .map_err(|_| "pack")?
        .clone()
        .ok_or("pack")?;
    let pose_opt = if action == "resume" || action == "start" {
        Some(live_pose(&state)?)
    } else {
        state
            .tracker
            .lock()
            .ok()
            .and_then(|tr| tr.latest_hud_pose(false))
    };
    let result = {
        let progress = state.progress.lock().map_err(|_| "progress")?;
        let mut nav = state.navigation.lock().map_err(|_| "route")?;
        match action.as_str() {
            "start" => {
                let mut p = nav
                    .preview
                    .clone()
                    .filter(|p| {
                        Some(p.token) == token && p.generation == pack.runtime_index.generation
                    })
                    .ok_or("expired")?;
                p.sync(&pack, &progress, pose_opt.as_ref());
                if p.remaining.is_empty() {
                    return Err("empty".into());
                }
                p.refresh_metrics(&pack, pose_opt.as_ref());
                p.running = true;
                nav.preview = None;
                nav.route = Some(p);
            }
            "resume" => {
                let r = nav.route.as_mut().ok_or("empty")?;
                r.sync(&pack, &progress, pose_opt.as_ref());
                if r.remaining.is_empty() {
                    return Err("empty".into());
                }
                r.refresh_metrics(&pack, pose_opt.as_ref());
                r.running = true;
            }
            "pause" => nav.pause_route(),
            "end" => {
                nav.pause_route();
                nav.route = None;
                nav.preview = None;
            }
            _ => return Err("route".into()),
        }
        nav.advance_route_with_pose(&pack, &progress, pose_opt.as_ref());
        nav.route_dirty = true;
        nav.route.clone()
    };
    publish(&app);
    resolve_and_emit_navigation_state(&app, true);
    sync_hud_window_and_hotkeys(&app, false);
    Ok(result)
}

#[tauri::command]
pub fn route_action(
    app: AppHandle,
    action: String,
    token: Option<u64>,
) -> Result<Option<Plan>, String> {
    route_action_for_app(app, action, token)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pack_loader::parse_pack_from_dir;
    use serde_json::json;
    fn opts(mode: Mode) -> Options {
        Options {
            mode,
            filter: Filter::All,
            layer: Layer::Both,
            current: false,
            districts: vec![],
            limit: 1,
            exclude_pending: false,
        }
    }
    fn pose() -> HudPoseInput {
        HudPoseInput {
            target_kind: "surface".into(),
            scene_id: None,
            floor_id: None,
            lat: 50.,
            lng: 50.,
            heading_deg: 0.,
            in_room: false,
        }
    }
    fn fixture() -> PackData {
        let mut pack:PackData=serde_json::from_value(json!({
            "packDir":"private","mapWidth":500,"mapHeight":500,"categories":[],"totalMarkers":4,
            "regions":[{"id":"d","name":"A","points":[[0,0],[0,100],[100,100],[100,0]]}],
            "indoor":{"scenes":[{"id":"s","name":"S","region":"A","entries":[{"id":"gate","pos":[60,60]}],
                "floors":[{"id":"b1","label":"B1","w":100,"h":100,"img":"./assets/floors/test.webp"}]}]},
            "markers":[]
        })).unwrap();
        for (id, lng, amount) in [
            ("near", 51, 5),
            ("next", 70, 10),
            ("far", 300, 50),
            ("below", 75, 20),
        ] {
            let mut m: MarkerRecord = serde_json::from_value(json!({
                "id":id,"categoryId":"x","itemId":"chest_white","name":id,
                "pos":[50,lng],"resolvedRegion":if lng>100{"B"}else{"A"},"provisional":false,
                "rewards":[],"passwords":[],
                "indoor":if id=="below"{json!({"s":"s","f":"b1","x":60,"y":10})}else{json!(null)}
            }))
            .unwrap();
            m.crystal.value = Some(amount);
            m.crystal.status = if id == "far" {
                Status::Pending
            } else {
                Status::Estimated
            };
            pack.markers.push(m);
        }
        pack.rebuild_runtime_index();
        pack
    }

    #[test]
    fn ranking_scope_and_layer() {
        let pack = fixture();
        let mut options = opts(Mode::Value);
        let progress = ProgressStore::default();
        let cfg = AppConfig::default();
        let run = |opt: &Options| {
            plan(&pack, &cfg, &progress, &pose(), opt.clone(), None)
                .unwrap()
                .remaining
        };
        assert_eq!(run(&options), ["far"]);
        options.exclude_pending = true;
        assert_eq!(run(&options), ["below"]);
        options = opts(Mode::Efficiency);
        assert_eq!(run(&options), ["near"]);
        options.limit = 0;
        assert_eq!(run(&options)[0], "near");
        options.mode = Mode::Value;
        assert_eq!(run(&options)[0], "far");
        options = opts(Mode::Shortest);
        options.current = true;
        options.layer = Layer::Surface;
        assert_eq!(run(&options), ["near", "next"]);
        options.layer = Layer::Indoor;
        assert_eq!(run(&options), ["below"]);
        let mut p = pose();
        p.target_kind = "indoor".into();
        p.scene_id = Some("s".into());
        p.floor_id = Some("b1".into());
        p.lat = 90.;
        p.lng = 60.;
        assert_eq!(
            plan(&pack, &cfg, &progress, &p, options, None)
                .unwrap()
                .meters,
            0
        );
        let mut options = opts(Mode::Shortest);
        options.districts = vec!["B".into()];
        assert_eq!(run(&options), ["far"]);
    }

    #[test]
    fn filters_progress_undo_skip_and_resume() {
        let pack = fixture();
        let mut cfg = AppConfig::default();
        cfg.hidden_item_ids = vec!["chest_white".into()];
        let mut p = ProgressStore::default();
        p.set_deferred("below", true, None);
        let mut opt = opts(Mode::Shortest);
        opt.filter = Filter::Visible;
        assert_eq!(
            plan(&pack, &cfg, &p, &pose(), opt.clone(), None).unwrap_err(),
            "empty"
        );
        opt.filter = Filter::Deferred;
        assert_eq!(
            plan(&pack, &cfg, &p, &pose(), opt.clone(), None)
                .unwrap()
                .ids,
            ["below"]
        );
        opt.filter = Filter::All;
        let mut r = plan(&pack, &cfg, &p, &pose(), opt, None).unwrap();
        assert_eq!(r.ids, ["near", "next", "far"]);
        r.running = true;
        let mut nav = NavigationEngine::new();
        nav.route = Some(r);
        nav.advance_route(&pack, &p);
        assert_eq!(nav.pinned_id(), Some("near"));
        p.set_collected(&["near".into(), "far".into()], true, None);
        nav.on_progress_mutated(None, &pack, &p, &cfg);
        assert_eq!(nav.pinned_id(), Some("next"));
        p.set_collected(&["near".into()], false, None);
        nav.on_progress_mutated(None, &pack, &p, &cfg);
        assert_eq!(nav.pinned_id(), Some("near"));
        nav.skip_current(None, &pack, &p, &cfg);
        assert_eq!(nav.pinned_id(), Some("next"));
        let dir = std::env::temp_dir().join(format!(
            "sp_route_{}_{}",
            std::process::id(),
            now_epoch_ms()
        ));
        std::fs::create_dir(&dir).unwrap();
        let file = dir.join("route.json");
        atomic_write_json(
            &file,
            &serde_json::to_vec(&nav.route).unwrap(),
            "test",
            false,
        )
        .unwrap();
        let mut restored = NavigationEngine::new();
        restored.restore_route(&dir, Some(&pack), &p);
        assert!(!restored.route.as_ref().unwrap().running);
        assert_eq!(restored.route.unwrap().remaining, ["next"]);
        std::fs::remove_file(file).unwrap();
        std::fs::remove_dir(dir).unwrap();
        nav.find_nearest(None, &pack, &p, &cfg);
        assert!(!nav.route.unwrap().running);
    }

    #[test]
    fn collect_first_middle_last_and_preview_keeps_route_active_and_builds_hud_radar() {
        let pack = fixture();
        let cfg = AppConfig::default();
        let mut p = ProgressStore::default();
        let cur_pose = pose();
        let opt = opts(Mode::Shortest);
        let plan_full = plan(&pack, &cfg, &p, &cur_pose, opt.clone(), None).unwrap();
        assert_eq!(plan_full.ids, ["near", "next", "below", "far"]);

        let mut nav = NavigationEngine::new();
        nav.preview = Some(plan_full.clone());
        let mut running = plan_full;
        running.running = true;
        nav.route = Some(running);
        assert!(nav.advance_route_with_pose(&pack, &p, Some(&cur_pose)));
        assert_eq!(nav.pinned_id(), Some("near"));

        // Verify HUD route info & Radar route payload (including surface -> sewer entry hop)
        let hud_info = build_hud_route_info(nav.route.as_ref().unwrap(), &pack)
            .expect("active running route yields HUD info");
        assert_eq!(hud_info.total_stops, 4);
        assert_eq!(hud_info.remaining_stops, 4);
        assert_eq!(hud_info.completed_stops, 0);
        assert_eq!(hud_info.remaining_crystals, 85);
        assert!(hud_info.meters > 0);

        let radar_payload = build_radar_route_payload(nav.route.as_ref(), &pack, Some(&cur_pose));
        assert!(radar_payload.active);
        assert_eq!(radar_payload.remaining_count, 4);
        assert!(
            radar_payload.stops.iter().any(|s| s.is_entry && s.scene_id.is_none()),
            "expected surface sewer entrance hop before underground stop"
        );
        assert!(radar_payload.stops.iter().any(|s| s.id == "below" && s.scene_id.as_deref() == Some("s")));

        // 1. Collect MIDDLE stop ("next"): route stays running, stop #1 ("near") stays pinned, preview synced too
        p.set_collected(&["next".into()], true, None);
        nav.on_progress_mutated_with_context(Some(&cur_pose), &pack, &p, &cfg, None);
        assert!(nav.route.as_ref().unwrap().running);
        assert_eq!(nav.route.as_ref().unwrap().remaining, ["near", "below", "far"]);
        assert_eq!(nav.pinned_id(), Some("near"));
        assert_eq!(nav.preview.as_ref().unwrap().remaining, ["near", "below", "far"]);

        // 2. Collect LAST stop ("far"): route stays running, stop #1 ("near") stays pinned
        p.set_collected(&["far".into()], true, None);
        nav.on_progress_mutated_with_context(Some(&cur_pose), &pack, &p, &cfg, None);
        assert!(nav.route.as_ref().unwrap().running);
        assert_eq!(nav.route.as_ref().unwrap().remaining, ["near", "below"]);
        assert_eq!(nav.pinned_id(), Some("near"));

        // 3. Collect FIRST stop ("near"): route stays running, pinned advances to new first ("below")
        p.set_collected(&["near".into()], true, None);
        nav.on_progress_mutated_with_context(Some(&cur_pose), &pack, &p, &cfg, None);
        assert!(nav.route.as_ref().unwrap().running);
        assert_eq!(nav.route.as_ref().unwrap().remaining, ["below"]);
        assert_eq!(nav.pinned_id(), Some("below"));

        // 4. Undo middle stop ("next"): restores in original slot before "below", pins new first ("next")
        p.set_collected(&["next".into()], false, None);
        nav.on_progress_mutated_with_context(Some(&cur_pose), &pack, &p, &cfg, None);
        assert!(nav.route.as_ref().unwrap().running);
        assert_eq!(nav.route.as_ref().unwrap().remaining, ["next", "below"]);
        assert_eq!(nav.pinned_id(), Some("next"));

        // 5. Collect remaining stops -> route completes cleanly
        p.set_collected(&["next".into(), "below".into()], true, None);
        nav.on_progress_mutated_with_context(Some(&cur_pose), &pack, &p, &cfg, None);
        assert!(!nav.route.as_ref().unwrap().running);
        assert!(nav.route.as_ref().unwrap().remaining.is_empty());
        assert_eq!(nav.pinned_id(), None);
        assert!(build_hud_route_info(nav.route.as_ref().unwrap(), &pack).is_none());
        assert!(!build_radar_route_payload(nav.route.as_ref(), &pack, Some(&cur_pose)).active);
    }

    #[test]
    fn open_path_removes_crossing() {
        let pack = fixture();
        let index = LayerIndex::new(&pack);
        let origin = index.point([0., 0.], [0., 0.], "", "");
        let mut path = [[10., 10.], [10., 0.], [0., 10.]].map(|xy| Stop {
            marker: &pack.markers[0],
            at: Point { xy, ..origin },
        });
        optimize(origin, &mut path);
        let length = origin.distance(path[0].at)
            + path[0].at.distance(path[1].at)
            + path[1].at.distance(path[2].at);
        assert!(length < 25.);
    }

    #[test]
    fn cached_map_reward_and_route_audit() {
        let Some(base) = std::env::var_os("APPDATA") else {
            return;
        };
        let dir = std::path::PathBuf::from(base).join("com.silverpalace.mapcompanion/pack-cache");
        if !dir.join("data.js").exists() {
            return;
        }
        let pack = parse_pack_from_dir(&dir).unwrap();
        let sum = |raw: bool| {
            pack.markers
                .iter()
                .filter_map(|m| if raw { m.crystal.raw } else { m.crystal.value })
                .sum::<u32>()
        };
        let count = |status: Status| {
            pack.markers
                .iter()
                .filter(|m| m.crystal.status == status)
                .count()
        };
        println!(
            "source={}, estimate={}, disputes={}, pending={}, unknown={}",
            sum(true),
            sum(false),
            count(Status::Disputed),
            count(Status::Pending),
            count(Status::Unknown)
        );
        if std::fs::read_to_string(dir.join(".pack_ref"))
            .unwrap_or_default()
            .trim()
            == "dcf0e7e87e89793ce8ba7c2fa4d2e11be8b2d69c"
        {
            assert_eq!(sum(true), 9030);
            assert_eq!(sum(false), 7465);
            assert_eq!(count(Status::Fixed), 66 + 44 + 38 + 35);
            assert_eq!(count(Status::Excluded), 97 + 22);
            assert_eq!(count(Status::Unknown), 166 - 97 - 35);
            assert_eq!(count(Status::Pending), 0);
            assert_eq!(count(Status::Disputed), 0);
            for (category, expected) in [
                ("chest", 4685),
                ("explore", 2270),
                ("anecdote", 510),
                ("errand", 0),
            ] {
                let amount: u32 = pack
                    .markers
                    .iter()
                    .filter(|m| m.category_id == category)
                    .filter_map(|m| m.crystal.value)
                    .sum();
                assert_eq!(amount, expected, "{category}");
            }
            for mode in [Mode::Value, Mode::Efficiency] {
                let mut options = opts(mode);
                options.limit = 0;
                let r = plan(
                    &pack,
                    &AppConfig::default(),
                    &ProgressStore::default(),
                    &pose(),
                    options,
                    None,
                )
                .unwrap();
                assert_eq!(r.remaining.len(), 693);
                let amount: u32 = r
                    .remaining
                    .iter()
                    .map(|id| pack.marker_by_id(id).unwrap().crystal.value.unwrap())
                    .sum();
                assert_eq!(amount, 7465);
            }
        }
        for mode in [Mode::Shortest, Mode::Value, Mode::Efficiency] {
            let start = std::time::Instant::now();
            let mut o = opts(mode);
            o.limit = 20;
            let r = plan(
                &pack,
                &AppConfig::default(),
                &ProgressStore::default(),
                &pose(),
                o,
                None,
            )
            .unwrap();
            assert_eq!(r.ids.iter().collect::<HashSet<_>>().len(), r.ids.len());
            if mode == Mode::Shortest {
                assert_eq!(r.ids.len(), pack.markers.len());
            } else {
                assert_eq!(r.ids.len(), 20);
                assert!(r.ids.iter().all(|id| pack
                    .marker_by_id(id)
                    .unwrap()
                    .crystal
                    .value
                    .unwrap_or(0)
                    > 0));
            }
            println!("{mode:?}: {} stops in {:?}", r.ids.len(), start.elapsed());
        }
    }

    #[test]
    fn partial_flag_syncs_metrics_refresh_on_pose_and_multi_sewer_radar_hops() {
        let mut pack = fixture();
        // Add a second sewer scene s2 and a marker inside it
        pack.indoor.scenes.push(crate::pack_loader::IndoorScene {
            id: "s2".into(),
            name: "S2".into(),
            region: Some("B".into()),
            entries: vec![crate::pack_loader::IndoorEntry {
                id: "gate2".into(),
                pos: [50.0, 260.0],
                img: None,
            }],
            floors: vec![crate::pack_loader::IndoorFloor {
                id: "b1".into(),
                label: "B1".into(),
                w: 100,
                h: 100,
                img: "./assets/floors/test2.webp".into(),
                r#box: None,
            }],
        });
        let mut m2: MarkerRecord = serde_json::from_value(json!({
            "id":"below2","categoryId":"x","itemId":"chest_white","name":"below2",
            "pos":[50,260],"resolvedRegion":"B","provisional":false,
            "rewards":[],"passwords":[],
            "indoor":{"s":"s2","f":"b1","x":40,"y":20}
        }))
        .unwrap();
        m2.crystal.value = Some(30);
        pack.markers.push(m2);
        pack.total_markers = pack.markers.len();
        pack.rebuild_runtime_index();

        let cfg = AppConfig::default();
        let mut progress = ProgressStore::default();
        let cur_pose = pose();
        let mut opt = opts(Mode::Shortest);
        opt.layer = Layer::Both;
        let mut r = plan(&pack, &cfg, &progress, &cur_pose, opt, None).unwrap();
        assert!(r.partial, "Mixed surface + indoor route must start with partial=true");
        let meters_with_sewers = r.meters;

        // Collect both indoor stops -> remaining is pure surface, so partial MUST clear to false
        progress.set_collected(&["below".into(), "below2".into()], true, None);
        assert!(r.sync(&pack, &progress, Some(&cur_pose)));
        assert!(!r.partial, "Removing all indoor stops must clear partial flag");
        let meters_near = r.meters;
        assert!(meters_near > 0);
        assert!(meters_with_sewers >= meters_near);

        // Moving player pose far away and refreshing metrics updates meters accurately
        let mut far_pose = cur_pose.clone();
        far_pose.lng = 450.0;
        r.refresh_metrics(&pack, Some(&far_pose));
        assert!(
            r.meters > meters_near,
            "refresh_metrics must recompute meters from updated pose ({} vs {})",
            r.meters,
            meters_near
        );

        // Surface pose with stale scene_id must still be treated as surface
        let mut stale_surface_pose = cur_pose.clone();
        stale_surface_pose.scene_id = Some("s".into());
        stale_surface_pose.floor_id = Some("b1".into());
        let mut surf_opt = opts(Mode::Shortest);
        surf_opt.current = true;
        surf_opt.layer = Layer::Surface;
        let surf_plan = plan(&pack, &cfg, &ProgressStore::default(), &stale_surface_pose, surf_opt, None).unwrap();
        assert_eq!(surf_plan.ids, ["near", "next"]);

        // Multi-sewer consecutive indoor route emits surface entrance hops for BOTH sewers even without pose
        let mut indoor_only = Plan {
            options: opts(Mode::Shortest),
            ids: vec!["below".into(), "below2".into()],
            remaining: vec!["below".into(), "below2".into()],
            running: true,
            meters: 100,
            partial: true,
            token: 99,
            generation: pack.runtime_index.generation,
        };
        let radar_no_pose = build_radar_route_payload(Some(&indoor_only), &pack, None);
        let entry_stops: Vec<_> = radar_no_pose.stops.iter().filter(|s| s.is_entry).collect();
        assert_eq!(
            entry_stops.len(),
            2,
            "Expected surface entrance hops for both s and s2 even with pose=None, got {:?}",
            entry_stops
        );
        assert_eq!(entry_stops[0].num, 1);
        assert_eq!(entry_stops[1].num, 2);

        // Unnormalized elevation_filter in Filter::Visible still filters cleanly
        let mut cfg_unnorm = AppConfig::default();
        cfg_unnorm.elevation_filter = "  GROUND ".into();
        let mut prog_elev = ProgressStore::default();
        prog_elev
            .elevation_overrides
            .insert("near".into(), "ground".into());
        let mut vis_opt = opts(Mode::Shortest);
        vis_opt.filter = Filter::Visible;
        let vis_plan = plan(&pack, &cfg_unnorm, &prog_elev, &cur_pose, vis_opt, None).unwrap();
        assert_eq!(vis_plan.ids, ["near"]);
        indoor_only.remaining.clear();
        assert!(!build_radar_route_payload(Some(&indoor_only), &pack, Some(&cur_pose)).active);
    }

    #[test]
    fn restore_token_gen_recompute_skip_last_undo_and_reorder_edge_cases() {
        let mut pack = fixture();
        let cfg = AppConfig::default();
        let mut progress = ProgressStore::default();
        let cur_pose = pose();

        // 1. Trimmed district names and outside-district error
        let mut opt = opts(Mode::Shortest);
        opt.districts = vec!["  B  ".into()];
        let b_plan = plan(&pack, &cfg, &progress, &cur_pose, opt, None).unwrap();
        assert_eq!(b_plan.ids, ["far"]);

        let mut outside_pose = cur_pose.clone();
        outside_pose.lat = 450.0;
        outside_pose.lng = 450.0;
        let mut cur_opt = opts(Mode::Shortest);
        cur_opt.current = true;
        assert_eq!(
            plan(&pack, &cfg, &progress, &outside_pose, cur_opt, None).unwrap_err(),
            "district"
        );

        // 2. Skip the last remaining stop completes route cleanly
        let mut single = b_plan.clone();
        single.running = true;
        let mut nav = NavigationEngine::new();
        nav.route = Some(single);
        nav.advance_route_with_pose(&pack, &progress, Some(&cur_pose));
        assert_eq!(nav.pinned_id(), Some("far"));
        let next_after_skip = nav.skip_current(Some(&cur_pose), &pack, &progress, &cfg);
        assert_eq!(next_after_skip, None);
        assert!(!nav.route.as_ref().unwrap().running);
        assert!(nav.route.as_ref().unwrap().remaining.is_empty());

        // 3. Collect last stop -> completes; undo last stop -> restores remaining while staying paused
        let mut single2 = b_plan.clone();
        single2.running = true;
        nav.route = Some(single2);
        nav.advance_route_with_pose(&pack, &progress, Some(&cur_pose));
        progress.set_collected(&["far".into()], true, None);
        nav.on_progress_mutated_with_context(Some(&cur_pose), &pack, &progress, &cfg, None);
        assert!(!nav.route.as_ref().unwrap().running);
        assert!(nav.route.as_ref().unwrap().remaining.is_empty());

        progress.set_collected(&["far".into()], false, None);
        nav.on_progress_mutated_with_context(Some(&cur_pose), &pack, &progress, &cfg, None);
        assert!(!nav.route.as_ref().unwrap().running);
        assert_eq!(nav.route.as_ref().unwrap().remaining, ["far"]);

        // 4. Restored route gets non-zero token and recomputes meters on pack generation change
        let dir = std::env::temp_dir().join(format!(
            "sp_route_restore_{}_{}",
            std::process::id(),
            now_epoch_ms()
        ));
        std::fs::create_dir(&dir).unwrap();
        let file = dir.join("route.json");
        let two_stop = plan(&pack, &cfg, &progress, &cur_pose, opts(Mode::Shortest), None).unwrap();
        atomic_write_json(&file, &serde_json::to_vec(&two_stop).unwrap(), "test", false).unwrap();
        // Shift marker "far" farther away and bump generation
        if let Some(m) = pack.markers.iter_mut().find(|m| m.id == "far") {
            m.pos = [50.0, 480.0];
        }
        pack.rebuild_runtime_index();
        let mut restored = NavigationEngine::new();
        restored.restore_route(&dir, Some(&pack), &progress);
        let r = restored.route.as_ref().expect("restored route");
        assert!(r.token > 0, "restored route must receive a non-zero token");
        assert_eq!(r.generation, pack.runtime_index.generation);
        assert!(r.meters > 0);
        std::fs::remove_file(file).unwrap();
        std::fs::remove_dir(dir).unwrap();

        // 5. Reorder from far side reorders remaining stops ignoring current visibility filter
        let mut cfg_hide = AppConfig::default();
        cfg_hide.hidden_item_ids = vec!["chest_white".into()];
        let restrict: HashSet<String> = ["near".into(), "next".into(), "far".into()].into_iter().collect();
        let mut far_pose = cur_pose.clone();
        far_pose.lng = 470.0;
        let mut vis_opt = opts(Mode::Shortest);
        vis_opt.filter = Filter::Visible;
        let reordered = plan(&pack, &cfg_hide, &progress, &far_pose, vis_opt, Some(&restrict)).unwrap();
        assert_eq!(reordered.ids, ["far", "next", "near"]);
    }
}
