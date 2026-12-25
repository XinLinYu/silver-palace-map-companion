use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use tokio::task::JoinSet;

pub const MAP_WIDTH: u32 = 6144;
pub const MAP_HEIGHT: u32 = 4096;

pub const UPSTREAM_REPO_SLUG: &str = "Mercynuonuo/gucia-library-map";
const UPSTREAM_GIT_REFS_URL: &str =
    "https://github.com/Mercynuonuo/gucia-library-map.git/info/refs?service=git-upload-pack";
const UPSTREAM_GITHUB_API_COMMIT_URL: &str =
    "https://api.github.com/repos/Mercynuonuo/gucia-library-map/commits/main";
const COMMIT_PROBE_PROXY_PREFIXES: &[&str] = &[
    "https://gh-proxy.com/",
    "https://hk.gh-proxy.com/",
    "https://v6.gh-proxy.com/",
];
const PACK_REF_FILE_NAME: &str = ".pack_ref";
const PACK_HTTP_USER_AGENT: &str = concat!(
    "SilverPalaceMapCompanion/",
    env!("CARGO_PKG_VERSION"),
    " (+https://github.com/XinLinYu/silver-palace-map-companion)"
);

/// Domestic-friendly public GitHub/jsDelivr CDN mirrors first, followed by raw GitHub fallback.
/// Upstream personal hosting endpoints (such as `pages.dev`) are intentionally excluded.
pub const CDN_MIRROR_BASES: &[&str] = &[
    "https://gcore.jsdelivr.net/gh/Mercynuonuo/gucia-library-map@main/",
    "https://testingcf.jsdelivr.net/gh/Mercynuonuo/gucia-library-map@main/",
    "https://fastly.jsdelivr.net/gh/Mercynuonuo/gucia-library-map@main/",
    "https://cdn.jsdelivr.net/gh/Mercynuonuo/gucia-library-map@main/",
    "https://raw.githubusercontent.com/Mercynuonuo/gucia-library-map/main/",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PreferredEndpoint {
    mirror_idx: usize,
    use_direct: bool,
}

static PREFERRED_ENDPOINT: OnceLock<Mutex<Option<PreferredEndpoint>>> = OnceLock::new();
static RESOLVED_UPSTREAM_REF: OnceLock<Mutex<Option<String>>> = OnceLock::new();
static ASSET_HTTP_CLIENTS: OnceLock<(reqwest::Client, reqwest::Client)> = OnceLock::new();
static ATOMIC_TMP_SEQ: AtomicU64 = AtomicU64::new(1);
static PACK_RUNTIME_GEN: AtomicU64 = AtomicU64::new(1);

fn preferred_slot() -> &'static Mutex<Option<PreferredEndpoint>> {
    PREFERRED_ENDPOINT.get_or_init(|| Mutex::new(None))
}

fn resolved_ref_slot() -> &'static Mutex<Option<String>> {
    RESOLVED_UPSTREAM_REF.get_or_init(|| Mutex::new(None))
}

pub fn is_valid_git_sha(s: &str) -> bool {
    let trimmed = s.trim();
    trimmed.len() == 40 && trimmed.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Extracts the 40-char commit SHA of `refs/heads/main` from a Git smart-HTTP `info/refs` body.
pub fn parse_git_main_sha(body: &str) -> Option<String> {
    for line in body.lines() {
        let stripped = line.trim();
        let Some(ref_pos) = stripped.find("refs/heads/main") else {
            continue;
        };
        let suffix = &stripped[ref_pos + "refs/heads/main".len()..];
        if !suffix.is_empty() && !suffix.starts_with('\0') && !suffix.starts_with(' ') {
            continue;
        }
        let prefix = stripped[..ref_pos].trim_end();
        if prefix.len() >= 40 {
            let candidate = &prefix[prefix.len() - 40..];
            if is_valid_git_sha(candidate) {
                return Some(candidate.to_ascii_lowercase());
            }
        }
    }
    None
}

/// Extracts a 40-char commit SHA from either plain text (`application/vnd.github.sha`) or GitHub commit JSON.
pub fn parse_github_commit_sha(body: &str) -> Option<String> {
    let trimmed = body.trim();
    if is_valid_git_sha(trimmed) {
        return Some(trimmed.to_ascii_lowercase());
    }
    let val: serde_json::Value = serde_json::from_str(trimmed).ok()?;
    let sha = val.get("sha")?.as_str()?.trim();
    if is_valid_git_sha(sha) {
        Some(sha.to_ascii_lowercase())
    } else {
        None
    }
}

/// Rewrites a mirror base URL from `@main/` or `/main/` to a specific commit SHA so jsDelivr serves
/// freshly pushed upstream updates immediately with zero branch-cache delay.
pub fn mirror_base_for_ref(base: &str, git_ref: &str) -> String {
    let trimmed = git_ref.trim();
    if trimmed.is_empty() || trimmed == "main" {
        return base.to_string();
    }
    if let Some((prefix, rest)) = base.split_once("@main/") {
        return format!("{}@{}/{}", prefix, trimmed, rest);
    }
    if let Some(prefix) = base.strip_suffix("/main/") {
        return format!("{}/{}/", prefix, trimmed);
    }
    base.to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RewardEntry {
    pub name: String,
    pub count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CategoryItemDef {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub icon: String,
    #[serde(default)]
    pub color: String,
    #[serde(default)]
    pub marker_size: Option<f64>,
    #[serde(default = "default_true")]
    pub visible: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CategoryDef {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub icon: String,
    #[serde(default = "default_true")]
    pub expanded: bool,
    #[serde(default)]
    pub items: Vec<CategoryItemDef>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IndoorPlacement {
    pub s: String,
    pub f: String,
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawMarkerRecord {
    pub id: String,
    #[serde(default)]
    pub category_id: String,
    pub item_id: String,
    #[serde(default)]
    pub name: String,
    pub pos: [f64; 2],
    #[serde(default)]
    pub collected: bool,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default)]
    pub rewards: Vec<RewardEntry>,
    #[serde(default)]
    pub image: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub reward_note: Option<String>,
    #[serde(default)]
    pub region: Option<String>,
    #[serde(default)]
    pub objective: Option<String>,
    #[serde(default)]
    pub indoor: Option<IndoorPlacement>,
    #[serde(default)]
    pub provisional: Option<bool>,
    #[serde(default)]
    pub range: Option<Vec<[f64; 2]>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MarkerRecord {
    pub id: String,
    pub category_id: String,
    pub item_id: String,
    pub name: String,
    pub pos: [f64; 2],
    pub note: Option<String>,
    pub rewards: Vec<RewardEntry>,
    pub image: Option<String>,
    pub title: Option<String>,
    pub reward_note: Option<String>,
    pub resolved_region: String,
    pub objective: Option<String>,
    pub indoor: Option<IndoorPlacement>,
    pub provisional: bool,
    pub range: Option<Vec<[f64; 2]>>,
    pub passwords: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DistrictRegion {
    pub id: String,
    pub name: String,
    pub points: Vec<[f64; 2]>,
    #[serde(default = "default_true")]
    pub visible: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IndoorFloor {
    pub id: String,
    pub label: String,
    pub img: String,
    pub w: u32,
    pub h: u32,
    #[serde(default)]
    pub r#box: Option<[f64; 4]>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IndoorEntry {
    pub id: String,
    pub pos: [f64; 2],
    #[serde(default)]
    pub img: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IndoorScene {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub floors: Vec<IndoorFloor>,
    #[serde(default)]
    pub entries: Vec<IndoorEntry>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IndoorData {
    #[serde(default)]
    pub scenes: Vec<IndoorScene>,
}

#[derive(Debug, Clone, Default)]
pub struct PackRuntimeIndex {
    pub built: bool,
    pub generation: u64,
    pub marker_by_id: HashMap<String, usize>,
    pub surface_indices: Vec<usize>,
    pub indoor_indices: HashMap<(String, String), Vec<usize>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackData {
    pub pack_dir: String,
    pub map_width: u32,
    pub map_height: u32,
    pub categories: Vec<CategoryDef>,
    pub markers: Vec<MarkerRecord>,
    pub regions: Vec<DistrictRegion>,
    pub indoor: IndoorData,
    pub total_markers: usize,
    #[serde(skip)]
    pub runtime_index: PackRuntimeIndex,
}

impl PackData {
    pub fn rebuild_runtime_index(&mut self) {
        let mut marker_by_id = HashMap::with_capacity(self.markers.len());
        let mut surface_indices = Vec::with_capacity(self.markers.len());
        let mut indoor_indices: HashMap<(String, String), Vec<usize>> = HashMap::new();
        for (idx, m) in self.markers.iter().enumerate() {
            marker_by_id.insert(m.id.clone(), idx);
            if let Some(ind) = &m.indoor {
                indoor_indices
                    .entry((ind.s.clone(), ind.f.clone()))
                    .or_default()
                    .push(idx);
            } else {
                surface_indices.push(idx);
            }
        }
        let generation = PACK_RUNTIME_GEN.fetch_add(1, Ordering::Relaxed);
        self.runtime_index = PackRuntimeIndex {
            built: true,
            generation,
            marker_by_id,
            surface_indices,
            indoor_indices,
        };
    }

    pub fn marker_index_by_id(&self, id: &str) -> Option<usize> {
        if self.runtime_index.built {
            self.runtime_index.marker_by_id.get(id).copied()
        } else {
            self.markers.iter().position(|m| m.id == id)
        }
    }

    pub fn marker_by_id(&self, id: &str) -> Option<&MarkerRecord> {
        let idx = self.marker_index_by_id(id)?;
        self.markers.get(idx)
    }

    pub fn floor_height(&self, scene_id: &str, floor_id: &str) -> Option<f64> {
        if self.runtime_index.built {
            // Avoid String allocation on lookup by scanning small floor map or checking scenes
            self.indoor
                .scenes
                .iter()
                .find(|s| s.id == scene_id)
                .and_then(|sc| sc.floors.iter().find(|fl| fl.id == floor_id))
                .map(|fl| fl.h as f64)
        } else {
            self.indoor
                .scenes
                .iter()
                .find(|s| s.id == scene_id)
                .and_then(|sc| sc.floors.iter().find(|fl| fl.id == floor_id))
                .map(|fl| fl.h as f64)
        }
    }

    pub fn surface_marker_indices(&self) -> Option<&[usize]> {
        if self.runtime_index.built {
            Some(self.runtime_index.surface_indices.as_slice())
        } else {
            None
        }
    }

    pub fn indoor_marker_indices(&self, scene_id: &str, floor_id: &str) -> Option<&[usize]> {
        if self.runtime_index.built {
            self.runtime_index
                .indoor_indices
                .iter()
                .find(|((s, f), _)| s == scene_id && f == floor_id)
                .map(|(_, v)| v.as_slice())
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadProgress {
    pub current: usize,
    pub total: usize,
    pub file: String,
    pub stage: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackUpdateStatusPayload {
    /// `idle` | `checking` | `upToDate` | `downloading` | `updated` | `error`
    pub state: String,
    pub current_ref: Option<String>,
    pub latest_ref: Option<String>,
    pub total_markers: Option<usize>,
    pub previous_markers: Option<usize>,
    pub progress_pct: u8,
    pub file: Option<String>,
    pub stage: Option<String>,
    pub error: Option<String>,
    pub checked_at_ms: Option<u64>,
}

impl PackUpdateStatusPayload {
    pub fn idle(current_ref: Option<String>, total_markers: Option<usize>) -> Self {
        Self {
            state: "idle".to_string(),
            current_ref,
            latest_ref: None,
            total_markers,
            previous_markers: None,
            progress_pct: 0,
            file: None,
            stage: None,
            error: None,
            checked_at_ms: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct PackSyncOutcome {
    pub pack: PackData,
    pub installed_ref: String,
    pub any_file_changed: bool,
    pub map_images_changed: bool,
}

pub fn read_installed_pack_ref(pack_dir: &Path) -> Option<String> {
    let raw = fs::read_to_string(pack_dir.join(PACK_REF_FILE_NAME)).ok()?;
    let trimmed = raw.trim();
    if is_valid_git_sha(trimmed) {
        Some(trimmed.to_ascii_lowercase())
    } else {
        None
    }
}

pub fn short_ref_label(git_ref: &str) -> String {
    let trimmed = git_ref.trim();
    if trimmed.len() >= 7 {
        trimmed[..7].to_string()
    } else {
        trimmed.to_string()
    }
}

/// Safely extracts a JSON object/array assigned in JS (e.g. `const markersData = [...];`)
/// without running any JavaScript engine or eval.
pub fn extract_js_assigned_json<'a>(src: &'a str, var_pattern: &str) -> Result<&'a str, String> {
    let start_idx = src
        .find(var_pattern)
        .ok_or_else(|| format!("未在数据包中找到声明: {}", var_pattern))?;
    let after_var = &src[start_idx + var_pattern.len()..];
    let eq_rel = after_var
        .find('=')
        .ok_or_else(|| format!("声明 {} 缺少赋值符 '='", var_pattern))?;
    let after_eq = &after_var[eq_rel + 1..];

    let mut iter = after_eq.char_indices().peekable();
    let (json_start, open_ch, close_ch) = loop {
        match iter.next() {
            Some((_idx, ch)) if ch.is_whitespace() => continue,
            Some((idx, '{')) => break (idx, '{', '}'),
            Some((idx, '[')) => break (idx, '[', ']'),
            Some((_, ch)) => {
                return Err(format!(
                    "声明 {} 赋值起始字符非 JSON 对象/数组: '{}'",
                    var_pattern, ch
                ));
            }
            None => return Err(format!("声明 {} 后内容为空", var_pattern)),
        }
    };

    let mut depth: i32 = 1;
    let mut in_string = false;
    let mut escaped = false;

    for (idx, ch) in iter {
        if in_string {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }
        match ch {
            '"' => in_string = true,
            c if c == open_ch => depth += 1,
            c if c == close_ch => {
                depth -= 1;
                if depth == 0 {
                    return Ok(&after_eq[json_start..idx + ch.len_utf8()]);
                }
            }
            _ => {}
        }
    }

    Err(format!("声明 {} 的 JSON 括号未正确闭合", var_pattern))
}

/// Extracts unique 4-digit safe/puzzle passcodes following 密码 / 密碼 / 口令.
pub fn extract_passwords(text: &str) -> Vec<String> {
    let keywords = ["密码", "密碼", "口令"];
    let mut found = Vec::new();
    let mut seen = HashSet::new();

    for kw in keywords {
        let mut search_from = 0usize;
        while let Some(rel) = text[search_from..].find(kw) {
            let after_pos = search_from + rel + kw.len();
            search_from = after_pos;

            let tail = &text[after_pos..];
            let mut chars = tail.chars().peekable();
            let mut skipped = 0usize;

            while let Some(&ch) = chars.peek() {
                if skipped > 10 {
                    break;
                }
                if ch.is_whitespace()
                    || matches!(
                        ch,
                        '是' | '为' | '為' | ':' | '：' | '(' | '（' | '[' | '「' | '“' | '"' | '`'
                    )
                {
                    chars.next();
                    skipped += 1;
                } else {
                    break;
                }
            }

            let mut digits = String::new();
            while let Some(&ch) = chars.peek() {
                if ch.is_ascii_digit() {
                    digits.push(ch);
                    chars.next();
                } else {
                    break;
                }
            }

            if digits.len() == 4 && seen.insert(digits.clone()) {
                found.push(digits);
            }
        }
    }

    found
}

/// 2D ray-casting point-in-polygon check on Leaflet `[lat, lng]` coordinates.
pub fn point_in_polygon(lat: f64, lng: f64, poly: &[[f64; 2]]) -> bool {
    let n = poly.len();
    if n < 3 {
        return false;
    }
    let mut inside = false;
    let mut j = n - 1;
    for i in 0..n {
        let (yi, xi) = (poly[i][0], poly[i][1]);
        let (yj, xj) = (poly[j][0], poly[j][1]);
        let intersects = ((yi > lat) != (yj > lat))
            && (lng < (xj - xi) * (lat - yi) / ((yj - yi) + 1e-12) + xi);
        if intersects {
            inside = !inside;
        }
        j = i;
    }
    inside
}

fn polygon_centroid(poly: &[[f64; 2]]) -> [f64; 2] {
    if poly.is_empty() {
        return [0.0, 0.0];
    }
    let mut s_lat = 0.0;
    let mut s_lng = 0.0;
    for p in poly {
        s_lat += p[0];
        s_lng += p[1];
    }
    [s_lat / poly.len() as f64, s_lng / poly.len() as f64]
}

pub fn resolve_marker_region(
    raw: &RawMarkerRecord,
    regions: &[DistrictRegion],
    scene_names: &HashMap<String, String>,
) -> String {
    if let Some(ind) = &raw.indoor {
        if let Some(scene_name) = scene_names.get(&ind.s) {
            return scene_name.clone();
        }
    }
    if let Some(reg) = &raw.region {
        let trimmed = reg.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }

    let [lat, lng] = raw.pos;
    for r in regions {
        if point_in_polygon(lat, lng, &r.points) {
            return r.name.clone();
        }
    }

    if let Some((_, suffix)) = raw.name.rsplit_once('-') {
        let s = suffix.trim();
        if !s.is_empty() {
            return s.to_string();
        }
    }

    let mut best_name = "白银之城".to_string();
    let mut best_dist = f64::INFINITY;
    for r in regions {
        let c = polygon_centroid(&r.points);
        let d = (c[0] - lat).hypot(c[1] - lng);
        if d < best_dist {
            best_dist = d;
            best_name = r.name.clone();
        }
    }
    best_name
}

pub fn parse_pack_from_dir(pack_dir: &Path) -> Result<PackData, String> {
    let data_js_path = pack_dir.join("data.js");
    let map_img_path = pack_dir.join("assets").join("map.webp");
    if !data_js_path.exists() {
        return Err(format!("所选目录缺少 data.js: {}", data_js_path.display()));
    }
    if !map_img_path.exists() {
        return Err(format!(
            "所选目录缺少底图 assets/map.webp: {}",
            map_img_path.display()
        ));
    }

    let data_src = fs::read_to_string(&data_js_path)
        .map_err(|e| format!("读取 data.js 失败: {}", e))?;

    let cats_json = extract_js_assigned_json(&data_src, "const categories")?;
    let categories: Vec<CategoryDef> =
        serde_json::from_str(cats_json).map_err(|e| format!("解析 categories 失败: {}", e))?;

    let markers_json = extract_js_assigned_json(&data_src, "const markersData")?;
    let raw_markers: Vec<RawMarkerRecord> =
        serde_json::from_str(markers_json).map_err(|e| format!("解析 markersData 失败: {}", e))?;

    let regions_json = extract_js_assigned_json(&data_src, "const DEFAULT_REGIONS")?;
    let regions: Vec<DistrictRegion> = serde_json::from_str(regions_json)
        .map_err(|e| format!("解析 DEFAULT_REGIONS 失败: {}", e))?;

    let reward_templates: HashMap<String, Vec<RewardEntry>> =
        match extract_js_assigned_json(&data_src, "const REWARD_TEMPLATES") {
            Ok(rt_json) => serde_json::from_str(rt_json).unwrap_or_default(),
            Err(_) => HashMap::new(),
        };

    let indoor_js_path = pack_dir.join("indoor-data.js");
    let indoor: IndoorData = if indoor_js_path.exists() {
        let ind_src = fs::read_to_string(&indoor_js_path)
            .map_err(|e| format!("读取 indoor-data.js 失败: {}", e))?;
        let ind_json = extract_js_assigned_json(&ind_src, "window.INDOOR")?;
        serde_json::from_str(ind_json).map_err(|e| format!("解析 window.INDOOR 失败: {}", e))?
    } else {
        IndoorData::default()
    };

    let mut item_to_cat: HashMap<String, String> = HashMap::new();
    for cat in &categories {
        for item in &cat.items {
            item_to_cat.insert(item.id.clone(), cat.id.clone());
        }
    }

    let scene_names: HashMap<String, String> = indoor
        .scenes
        .iter()
        .map(|s| (s.id.clone(), s.name.clone()))
        .collect();

    let markers: Vec<MarkerRecord> = raw_markers
        .into_iter()
        .map(|raw| {
            let category_id = if raw.category_id.is_empty() {
                item_to_cat
                    .get(&raw.item_id)
                    .cloned()
                    .unwrap_or_else(|| "explore".to_string())
            } else {
                raw.category_id.clone()
            };

            let rewards = if raw.rewards.is_empty() {
                reward_templates
                    .get(&raw.item_id)
                    .cloned()
                    .unwrap_or_default()
            } else {
                raw.rewards.clone()
            };

            let mut text_for_pwd = String::new();
            if let Some(t) = &raw.title {
                text_for_pwd.push_str(t);
                text_for_pwd.push(' ');
            }
            if let Some(n) = &raw.note {
                text_for_pwd.push_str(n);
                text_for_pwd.push(' ');
            }
            if let Some(rn) = &raw.reward_note {
                text_for_pwd.push_str(rn);
            }
            let passwords = extract_passwords(&text_for_pwd);
            let resolved_region = resolve_marker_region(&raw, &regions, &scene_names);

            MarkerRecord {
                id: raw.id,
                category_id,
                item_id: raw.item_id,
                name: raw.name,
                pos: raw.pos,
                note: raw.note,
                rewards,
                image: raw.image,
                title: raw.title,
                reward_note: raw.reward_note,
                resolved_region,
                objective: raw.objective,
                indoor: raw.indoor,
                provisional: raw.provisional.unwrap_or(false),
                range: raw.range,
                passwords,
            }
        })
        .collect();

    let total_markers = markers.len();
    if total_markers == 0 {
        return Err("地图数据包中未解析到任何有效点位，请检查数据文件是否完整".to_string());
    }
    let mut pack = PackData {
        pack_dir: pack_dir.to_string_lossy().to_string(),
        map_width: MAP_WIDTH,
        map_height: MAP_HEIGHT,
        categories,
        markers,
        regions,
        indoor,
        total_markers,
        runtime_index: PackRuntimeIndex::default(),
    };
    pack.rebuild_runtime_index();
    Ok(pack)
}

pub fn percent_decode_path(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

pub fn percent_encode_rel_path(rel: &str) -> String {
    let mut out = String::with_capacity(rel.len() + 16);
    for b in rel.as_bytes() {
        let safe = b.is_ascii_alphanumeric() || matches!(*b, b'/' | b'-' | b'_' | b'.' | b'~');
        if safe {
            out.push(*b as char);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

pub fn sanitize_rel_path(raw_rel: &str) -> Result<PathBuf, String> {
    let decoded = percent_decode_path(raw_rel);
    let trimmed = decoded
        .trim_start_matches('/')
        .trim_start_matches("./")
        .replace('\\', "/");
    let mut safe = PathBuf::new();
    for comp in Path::new(&trimmed).components() {
        match comp {
            Component::Normal(seg) => safe.push(seg),
            Component::CurDir => {}
            _ => return Err(format!("非法资源路径: {}", raw_rel)),
        }
    }
    if safe.as_os_str().is_empty() {
        return Err("空资源路径".to_string());
    }
    Ok(safe)
}

pub fn guess_mime(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("webp") => "image/webp",
        Some("png") => "image/png",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("svg") => "image/svg+xml",
        Some("json") => "application/json",
        Some("js") => "application/javascript",
        _ => "application/octet-stream",
    }
}

fn build_dual_clients(timeout_secs: u64) -> Result<(reqwest::Client, reqwest::Client), String> {
    let connect_secs = timeout_secs.min(4).max(2);
    let direct = reqwest::Client::builder()
        .no_proxy()
        .timeout(std::time::Duration::from_secs(timeout_secs))
        .connect_timeout(std::time::Duration::from_secs(connect_secs))
        .user_agent(PACK_HTTP_USER_AGENT)
        .build()
        .map_err(|e| format!("初始化直连 HTTP 客户端失败: {}", e))?;

    let system = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(timeout_secs))
        .connect_timeout(std::time::Duration::from_secs(connect_secs))
        .user_agent(PACK_HTTP_USER_AGENT)
        .build()
        .map_err(|e| format!("初始化系统 HTTP 客户端失败: {}", e))?;

    Ok((direct, system))
}

fn shared_asset_clients() -> Result<(reqwest::Client, reqwest::Client), String> {
    if let Some(pair) = ASSET_HTTP_CLIENTS.get() {
        return Ok(pair.clone());
    }
    let built = build_dual_clients(10)?;
    let _ = ASSET_HTTP_CLIENTS.set(built.clone());
    Ok(built)
}

fn mirror_supports_path(base: &str, rel_unix: &str) -> bool {
    // jsDelivr blocks raw .svg delivery with HTTP 403; skip jsDelivr for SVG paths.
    if rel_unix.to_ascii_lowercase().ends_with(".svg") && base.contains("jsdelivr.net") {
        return false;
    }
    true
}

fn read_cached_pack_ref(cache_dir: &Path) -> String {
    if let Ok(slot) = resolved_ref_slot().lock() {
        if let Some(ref existing) = *slot {
            if is_valid_git_sha(existing) {
                return existing.clone();
            }
        }
    }
    if let Ok(raw) = fs::read_to_string(cache_dir.join(PACK_REF_FILE_NAME)) {
        let trimmed = raw.trim();
        if is_valid_git_sha(trimmed) {
            let normalized = trimmed.to_ascii_lowercase();
            if let Ok(mut slot) = resolved_ref_slot().lock() {
                *slot = Some(normalized.clone());
            }
            return normalized;
        }
    }
    "main".to_string()
}

/// Races lightweight Git smart-HTTP `info/refs` (via domestic proxies + direct/system) and GitHub
/// commit SHA API to pin jsDelivr mirrors to the exact latest commit on `main`, bypassing jsDelivr's
/// 12–24h branch cache. Falls back cleanly to `"main"` within ~3s if unreachable.
async fn resolve_latest_upstream_ref(
    direct_client: &reqwest::Client,
    system_client: &reqwest::Client,
    direct_only: bool,
) -> String {
    let mut set: JoinSet<Option<String>> = JoinSet::new();

    // 1. Domestic proxy + direct Git smart-HTTP info/refs (no GitHub REST API rate limit)
    for &prefix in COMMIT_PROBE_PROXY_PREFIXES {
        let url = format!("{}{}", prefix, UPSTREAM_GIT_REFS_URL);
        let c = direct_client.clone();
        set.spawn(async move {
            let resp = tokio::time::timeout(
                std::time::Duration::from_secs(3),
                c.get(&url).send(),
            )
            .await
            .ok()?
            .ok()?;
            if !resp.status().is_success() {
                return None;
            }
            let text = resp.text().await.ok()?;
            parse_git_main_sha(&text)
        });
    }

    {
        let c = direct_client.clone();
        set.spawn(async move {
            let resp = tokio::time::timeout(
                std::time::Duration::from_secs(3),
                c.get(UPSTREAM_GIT_REFS_URL).send(),
            )
            .await
            .ok()?
            .ok()?;
            if !resp.status().is_success() {
                return None;
            }
            let text = resp.text().await.ok()?;
            parse_git_main_sha(&text)
        });
    }

    {
        let c = direct_client.clone();
        set.spawn(async move {
            let resp = tokio::time::timeout(
                std::time::Duration::from_secs(3),
                c.get(UPSTREAM_GITHUB_API_COMMIT_URL)
                    .header("Accept", "application/vnd.github.sha")
                    .send(),
            )
            .await
            .ok()?
            .ok()?;
            if !resp.status().is_success() {
                return None;
            }
            let text = resp.text().await.ok()?;
            parse_github_commit_sha(&text)
        });
    }

    if !direct_only {
        let c_git = system_client.clone();
        set.spawn(async move {
            let resp = tokio::time::timeout(
                std::time::Duration::from_secs(3),
                c_git.get(UPSTREAM_GIT_REFS_URL).send(),
            )
            .await
            .ok()?
            .ok()?;
            if !resp.status().is_success() {
                return None;
            }
            let text = resp.text().await.ok()?;
            parse_git_main_sha(&text)
        });

        let c_api = system_client.clone();
        set.spawn(async move {
            let resp = tokio::time::timeout(
                std::time::Duration::from_secs(3),
                c_api
                    .get(UPSTREAM_GITHUB_API_COMMIT_URL)
                    .header("Accept", "application/vnd.github.sha")
                    .send(),
            )
            .await
            .ok()?
            .ok()?;
            if !resp.status().is_success() {
                return None;
            }
            let text = resp.text().await.ok()?;
            parse_github_commit_sha(&text)
        });
    }

    while let Some(res) = set.join_next().await {
        if let Ok(Some(sha)) = res {
            set.abort_all();
            if let Ok(mut slot) = resolved_ref_slot().lock() {
                *slot = Some(sha.clone());
            }
            return sha;
        }
    }

    "main".to_string()
}

/// Races lightweight Git smart-HTTP `info/refs` (via domestic proxies + direct/system) and GitHub
/// commit SHA API to fetch the exact latest 40-char commit SHA on upstream `main`.
pub async fn check_latest_upstream_sha(direct_only: bool) -> Result<String, String> {
    let (direct_client, system_client) = build_dual_clients(8)?;
    let resolved =
        resolve_latest_upstream_ref(&direct_client, &system_client, direct_only).await;
    if is_valid_git_sha(&resolved) {
        Ok(resolved)
    } else {
        Err("无法获取上游最新地图版本（请检查网络后重试）".to_string())
    }
}

/// Races domestic-friendly direct connections alongside system-proxy connections on `indoor-data.js`
/// to pick the fastest reachable mirror in the user's actual network environment.
async fn probe_fastest_endpoint(
    direct_client: &reqwest::Client,
    system_client: &reqwest::Client,
    git_ref: &str,
    direct_only: bool,
) -> Option<(PreferredEndpoint, Vec<u8>)> {
    let mut set = JoinSet::new();
    for (idx, &base) in CDN_MIRROR_BASES.iter().enumerate() {
        let resolved_base = mirror_base_for_ref(base, git_ref);
        let url = format!("{}indoor-data.js", resolved_base);
        let c_direct = direct_client.clone();
        let u_direct = url.clone();
        set.spawn(async move {
            let resp = tokio::time::timeout(
                std::time::Duration::from_secs(4),
                c_direct.get(&u_direct).send(),
            )
            .await
            .ok()?
            .ok()?;
            if !resp.status().is_success() {
                return None;
            }
            let bytes = resp.bytes().await.ok()?.to_vec();
            let text = std::str::from_utf8(&bytes).ok()?;
            if text.contains("window.INDOOR") {
                Some((
                    PreferredEndpoint {
                        mirror_idx: idx,
                        use_direct: true,
                    },
                    bytes,
                ))
            } else {
                None
            }
        });

        if !direct_only {
            let c_sys = system_client.clone();
            set.spawn(async move {
                let resp = tokio::time::timeout(
                    std::time::Duration::from_secs(4),
                    c_sys.get(&url).send(),
                )
                .await
                .ok()?
                .ok()?;
                if !resp.status().is_success() {
                    return None;
                }
                let bytes = resp.bytes().await.ok()?.to_vec();
                let text = std::str::from_utf8(&bytes).ok()?;
                if text.contains("window.INDOOR") {
                    Some((
                        PreferredEndpoint {
                            mirror_idx: idx,
                            use_direct: false,
                        },
                        bytes,
                    ))
                } else {
                    None
                }
            });
        }
    }

    while let Some(res) = set.join_next().await {
        if let Ok(Some(found)) = res {
            set.abort_all();
            if let Ok(mut slot) = preferred_slot().lock() {
                *slot = Some(found.0);
            }
            return Some(found);
        }
    }
    None
}

async fn fetch_from_mirrors(
    direct_client: &reqwest::Client,
    system_client: &reqwest::Client,
    rel_unix: &str,
    git_ref: &str,
    preferred: Option<PreferredEndpoint>,
    direct_only: bool,
) -> Result<Vec<u8>, String> {
    let clean_rel = rel_unix.trim_start_matches("./").trim_start_matches('/');
    let encoded = percent_encode_rel_path(clean_rel);

    let mut candidates: Vec<PreferredEndpoint> = Vec::with_capacity(CDN_MIRROR_BASES.len() * 2);
    if let Some(pref) = preferred {
        if (!direct_only || pref.use_direct)
            && pref.mirror_idx < CDN_MIRROR_BASES.len()
            && mirror_supports_path(CDN_MIRROR_BASES[pref.mirror_idx], clean_rel)
        {
            candidates.push(pref);
        }
    }
    // Always try domestic direct mirrors first, then system-proxy channel fallback
    for (idx, base) in CDN_MIRROR_BASES.iter().enumerate() {
        if !mirror_supports_path(base, clean_rel) {
            continue;
        }
        let ep_direct = PreferredEndpoint {
            mirror_idx: idx,
            use_direct: true,
        };
        if !candidates.contains(&ep_direct) {
            candidates.push(ep_direct);
        }
        if !direct_only {
            let ep_sys = PreferredEndpoint {
                mirror_idx: idx,
                use_direct: false,
            };
            if !candidates.contains(&ep_sys) {
                candidates.push(ep_sys);
            }
        }
    }

    let mut last_err = String::new();
    for ep in candidates {
        let base = mirror_base_for_ref(CDN_MIRROR_BASES[ep.mirror_idx], git_ref);
        let url = format!("{}{}", base, encoded);
        let client = if ep.use_direct {
            direct_client
        } else {
            system_client
        };
        match client.get(&url).send().await {
            Ok(resp) if resp.status().is_success() => match resp.bytes().await {
                Ok(b) if !b.is_empty() => {
                    if let Ok(mut slot) = preferred_slot().lock() {
                        *slot = Some(ep);
                    }
                    return Ok(b.to_vec());
                }
                Ok(_) => last_err = format!("{} 返回空数据", url),
                Err(e) => last_err = format!("读取 {} 数据失败: {}", url, e),
            },
            Ok(resp) => last_err = format!("{} 返回状态码 {}", url, resp.status()),
            Err(e) => last_err = format!("连接 {} 失败: {}", url, e),
        }
    }
    Err(format!("所有国内镜像与源站均下载失败：{}", last_err))
}

fn write_file_atomic(target: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("创建目录失败: {}", e))?;
    }
    let seq = ATOMIC_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = target.with_extension(format!("download_tmp_{}", seq));
    fs::write(&tmp, bytes).map_err(|e| format!("写入缓存文件失败: {}", e))?;
    if let Err(rename_err) = fs::rename(&tmp, target) {
        let _ = fs::remove_file(&tmp);
        fs::write(target, bytes)
            .map_err(|write_err| format!("提交缓存文件失败: {} / {}", rename_err, write_err))?;
    }
    Ok(())
}

/// Writes `bytes` to `target` only when missing or content changed; returns `Ok(true)` if updated.
fn write_file_if_changed(target: &Path, bytes: &[u8]) -> Result<bool, String> {
    if let Ok(existing) = fs::read(target) {
        if existing == bytes {
            return Ok(false);
        }
    }
    write_file_atomic(target, bytes)?;
    Ok(true)
}

fn is_map_image_rel_path(rel_unix: &str) -> bool {
    let clean = rel_unix.trim_start_matches("./").trim_start_matches('/');
    clean.eq_ignore_ascii_case("assets/map.webp") || clean.starts_with("assets/floors/")
}

async fn download_core_pack_internal<F>(
    cache_dir: &Path,
    preferred_ref: Option<&str>,
    direct_only: bool,
    mut on_progress: F,
) -> Result<PackSyncOutcome, String>
where
    F: FnMut(DownloadProgress),
{
    fs::create_dir_all(cache_dir).map_err(|e| format!("创建缓存目录失败: {}", e))?;
    let (direct_client, system_client) = build_dual_clients(28)?;

    let initial_files = [
        "data.js",
        "indoor-data.js",
        "LICENSE",
        "README.md",
        "assets/map.webp",
    ];
    let mut files_to_fetch: Vec<String> = initial_files.iter().map(|s| s.to_string()).collect();

    on_progress(DownloadProgress {
        current: 0,
        total: 12,
        file: "indoor-data.js".to_string(),
        stage: "获取最新版本并测速国内镜像".to_string(),
    });

    let mut active_ref = match preferred_ref {
        Some(r) if is_valid_git_sha(r) => r.trim().to_ascii_lowercase(),
        _ => resolve_latest_upstream_ref(&direct_client, &system_client, direct_only).await,
    };

    let (preferred, indoor_bytes) = if let Some((ep, bytes)) =
        probe_fastest_endpoint(&direct_client, &system_client, &active_ref, direct_only).await
    {
        (Some(ep), bytes)
    } else {
        match fetch_from_mirrors(
            &direct_client,
            &system_client,
            "indoor-data.js",
            &active_ref,
            None,
            direct_only,
        )
        .await
        {
            Ok(bytes) => {
                let pref = preferred_slot().lock().ok().and_then(|g| *g);
                (pref, bytes)
            }
            Err(_) if active_ref != "main" => {
                active_ref = "main".to_string();
                let bytes = fetch_from_mirrors(
                    &direct_client,
                    &system_client,
                    "indoor-data.js",
                    &active_ref,
                    None,
                    direct_only,
                )
                .await?;
                let pref = preferred_slot().lock().ok().and_then(|g| *g);
                (pref, bytes)
            }
            Err(e) => return Err(e),
        }
    };

    let mut any_file_changed =
        write_file_if_changed(&cache_dir.join("indoor-data.js"), &indoor_bytes)?;
    let mut map_images_changed = false;

    if let Ok(ind_str) = std::str::from_utf8(&indoor_bytes) {
        if let Ok(ind_json) = extract_js_assigned_json(ind_str, "window.INDOOR") {
            if let Ok(indoor_data) = serde_json::from_str::<IndoorData>(ind_json) {
                for scene in indoor_data.scenes {
                    for fl in scene.floors {
                        let rel = fl.img.trim_start_matches("./").to_string();
                        if !files_to_fetch.contains(&rel) {
                            files_to_fetch.push(rel);
                        }
                    }
                }
            }
        }
    }

    let remaining: Vec<String> = files_to_fetch
        .into_iter()
        .filter(|rel| rel != "indoor-data.js")
        .collect();
    let total = remaining.len() + 1;
    let mut completed = 1usize;

    on_progress(DownloadProgress {
        current: completed,
        total,
        file: "indoor-data.js".to_string(),
        stage: "正在高速同步地图与点位数据".to_string(),
    });

    // Download up to 4 files concurrently
    let mut queue = remaining.into_iter();
    let mut in_flight: JoinSet<Result<(String, Vec<u8>), String>> = JoinSet::new();

    let spawn_one = |set: &mut JoinSet<Result<(String, Vec<u8>), String>>,
                     rel: String,
                     dc: reqwest::Client,
                     sc: reqwest::Client,
                     git_ref: String| {
        set.spawn(async move {
            let bytes =
                fetch_from_mirrors(&dc, &sc, &rel, &git_ref, preferred, direct_only).await?;
            Ok((rel, bytes))
        });
    };

    for _ in 0..4 {
        if let Some(rel) = queue.next() {
            spawn_one(
                &mut in_flight,
                rel,
                direct_client.clone(),
                system_client.clone(),
                active_ref.clone(),
            );
        }
    }

    while let Some(joined) = in_flight.join_next().await {
        let (rel, bytes) = joined.map_err(|e| format!("下载并发任务异常: {}", e))??;
        let safe = sanitize_rel_path(&rel)?;
        let changed = write_file_if_changed(&cache_dir.join(safe), &bytes)?;
        if changed {
            any_file_changed = true;
            if is_map_image_rel_path(&rel) {
                map_images_changed = true;
            }
        }
        completed += 1;
        on_progress(DownloadProgress {
            current: completed,
            total,
            file: rel,
            stage: "正在高速同步地图与点位数据".to_string(),
        });
        if let Some(next_rel) = queue.next() {
            spawn_one(
                &mut in_flight,
                next_rel,
                direct_client.clone(),
                system_client.clone(),
                active_ref.clone(),
            );
        }
    }

    on_progress(DownloadProgress {
        current: total,
        total,
        file: "data.js".to_string(),
        stage: "正在整理点位与城区坐标".to_string(),
    });

    let pack = parse_pack_from_dir(cache_dir)?;

    // Persist `.pack_ref` only after every core file downloaded & parsed cleanly
    if is_valid_git_sha(&active_ref) {
        let _ = write_file_atomic(&cache_dir.join(PACK_REF_FILE_NAME), active_ref.as_bytes());
        if let Ok(mut slot) = resolved_ref_slot().lock() {
            *slot = Some(active_ref.clone());
        }
    }

    Ok(PackSyncOutcome {
        pack,
        installed_ref: active_ref,
        any_file_changed,
        map_images_changed,
    })
}

pub async fn download_core_pack_for_ref<F>(
    cache_dir: &Path,
    target_ref: Option<&str>,
    on_progress: F,
) -> Result<PackSyncOutcome, String>
where
    F: FnMut(DownloadProgress),
{
    download_core_pack_internal(cache_dir, target_ref, false, on_progress).await
}

pub async fn download_core_pack<F>(cache_dir: &Path, on_progress: F) -> Result<PackData, String>
where
    F: FnMut(DownloadProgress),
{
    let outcome = download_core_pack_internal(cache_dir, None, false, on_progress).await?;
    Ok(outcome.pack)
}

/// Forces `no_proxy()` direct connection to domestic CDN mirrors (used by integration tests).
pub async fn download_core_pack_direct_no_proxy<F>(
    cache_dir: &Path,
    on_progress: F,
) -> Result<PackData, String>
where
    F: FnMut(DownloadProgress),
{
    let outcome = download_core_pack_internal(cache_dir, None, true, on_progress).await?;
    Ok(outcome.pack)
}

/// Fast synchronous disk lookup for `sppack://` assets so cached base maps, floor maps, and
/// screenshots are served directly on the WebView2 UI thread without spawning async tasks.
pub fn try_resolve_local_pack_asset(
    active_pack_dir: &Path,
    cache_dir: &Path,
    raw_rel_path: &str,
) -> Result<Option<(Vec<u8>, &'static str)>, String> {
    let safe_rel = sanitize_rel_path(raw_rel_path)?;
    let mime = guess_mime(&safe_rel);

    let local_candidate = active_pack_dir.join(&safe_rel);
    if local_candidate.is_file() {
        let bytes = fs::read(&local_candidate).map_err(|e| e.to_string())?;
        return Ok(Some((bytes, mime)));
    }

    let cache_candidate = cache_dir.join(&safe_rel);
    if cache_candidate.is_file() {
        let bytes = fs::read(&cache_candidate).map_err(|e| e.to_string())?;
        return Ok(Some((bytes, mime)));
    }

    Ok(None)
}

pub async fn resolve_or_fetch_pack_asset(
    active_pack_dir: &Path,
    cache_dir: &Path,
    allow_cdn: bool,
    raw_rel_path: &str,
) -> Result<(Vec<u8>, &'static str), String> {
    if let Some(hit) = try_resolve_local_pack_asset(active_pack_dir, cache_dir, raw_rel_path)? {
        return Ok(hit);
    }
    let safe_rel = sanitize_rel_path(raw_rel_path)?;
    let mime = guess_mime(&safe_rel);
    let cache_candidate = cache_dir.join(&safe_rel);

    if !allow_cdn {
        return Err(format!("本地数据包中缺少资源: {}", safe_rel.display()));
    }

    let rel_unix = safe_rel.to_string_lossy().replace('\\', "/");
    let (direct_client, system_client) = shared_asset_clients()?;
    let preferred = preferred_slot().lock().ok().and_then(|g| *g);
    let git_ref = read_cached_pack_ref(cache_dir);
    let bytes = match fetch_from_mirrors(
        &direct_client,
        &system_client,
        &rel_unix,
        &git_ref,
        preferred,
        false,
    )
    .await
    {
        Ok(b) => b,
        Err(_) if git_ref != "main" => {
            fetch_from_mirrors(
                &direct_client,
                &system_client,
                &rel_unix,
                "main",
                preferred,
                false,
            )
            .await?
        }
        Err(e) => return Err(e),
    };
    let _ = write_file_atomic(&cache_candidate, &bytes);
    Ok((bytes, mime))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_js_assigned_json_handles_strings_and_braces() {
        let sample = r#"
// header comment
const markersData = [
  {"id": "SF0208", "note": "门锁密码是：3842; 内含符号 \"};\" 不应截断"}
];
const DEFAULT_REGIONS = [{"id":"r1","name":"临河区","points":[[0,0],[0,10],[10,10],[10,0]]}];
"#;
        let m = extract_js_assigned_json(sample, "const markersData").unwrap();
        let v: serde_json::Value = serde_json::from_str(m).unwrap();
        assert_eq!(v.as_array().unwrap().len(), 1);
        assert_eq!(v[0]["id"], "SF0208");

        let r = extract_js_assigned_json(sample, "const DEFAULT_REGIONS").unwrap();
        let rv: serde_json::Value = serde_json::from_str(r).unwrap();
        assert_eq!(rv[0]["name"], "临河区");
    }

    #[test]
    fn password_extractor_finds_only_exact_four_digit_codes() {
        assert_eq!(extract_passwords("门锁密码是：3842，切记"), vec!["3842"]);
        assert_eq!(extract_passwords("临河区保险箱密码0421"), vec!["0421"]);
        assert_eq!(
            extract_passwords("口令: 9527；备用密碼為 0019；重复密码：9527"),
            vec!["9527", "0019"]
        );
        assert!(extract_passwords("奖励 10000 盎司，密码12345").is_empty());
    }

    #[test]
    fn point_in_polygon_and_percent_decode_work() {
        let poly = [[100.0, 200.0], [100.0, 400.0], [300.0, 400.0], [300.0, 200.0]];
        assert!(point_in_polygon(200.0, 300.0, &poly));
        assert!(!point_in_polygon(50.0, 300.0, &poly));
        assert_eq!(
            percent_decode_path("/assets/screenshots/UMI%20Branch%20Quarter/BC0814.webp"),
            "/assets/screenshots/UMI Branch Quarter/BC0814.webp"
        );
    }

    #[test]
    fn extract_passwords_from_reward_note_in_marker_parse() {
        let dir = std::env::temp_dir().join(format!(
            "sp_pack_loader_pwd_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("assets")).unwrap();
        fs::write(dir.join("assets").join("map.webp"), b"RIFF0000WEBP").unwrap();
        let data_js = r#"
const categories = [{"id":"explore","name":"探索","items":[{"id":"safe","name":"保险箱"}]}];
const markersData = [
  {"id":"SF9901","itemId":"safe","name":"测试保险箱","pos":[1000,2000],"note":"密码：1234","rewardNote":"备用密码：5678，重复密码1234"}
];
const DEFAULT_REGIONS = [{"id":"r1","name":"临河区","points":[[0,0],[0,4000],[4000,4000],[4000,0]]}];
"#;
        fs::write(dir.join("data.js"), data_js).unwrap();
        let pack = parse_pack_from_dir(&dir).unwrap();
        assert_eq!(pack.markers.len(), 1);
        assert_eq!(pack.markers[0].passwords, vec!["1234", "5678"]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn mirror_list_excludes_pages_dev_and_guards_svg_and_ref_pinning() {
        assert!(
            CDN_MIRROR_BASES
                .iter()
                .all(|base| !base.contains("pages.dev")),
            "CDN_MIRROR_BASES must not target personal pages.dev hosting"
        );
        assert!(!mirror_supports_path(
            "https://gcore.jsdelivr.net/gh/Mercynuonuo/gucia-library-map@main/",
            "assets/icons/chest_gold.svg"
        ));
        assert!(mirror_supports_path(
            "https://gcore.jsdelivr.net/gh/Mercynuonuo/gucia-library-map@main/",
            "assets/map.webp"
        ));
        assert!(mirror_supports_path(
            "https://raw.githubusercontent.com/Mercynuonuo/gucia-library-map/main/",
            "assets/icons/chest_gold.svg"
        ));

        let sha = "0123456789abcdef0123456789abcdef01234567";
        assert_eq!(
            mirror_base_for_ref(
                "https://gcore.jsdelivr.net/gh/Mercynuonuo/gucia-library-map@main/",
                sha
            ),
            format!("https://gcore.jsdelivr.net/gh/Mercynuonuo/gucia-library-map@{}/", sha)
        );
        assert_eq!(
            mirror_base_for_ref(
                "https://raw.githubusercontent.com/Mercynuonuo/gucia-library-map/main/",
                sha
            ),
            format!("https://raw.githubusercontent.com/Mercynuonuo/gucia-library-map/{}/", sha)
        );
        assert_eq!(
            mirror_base_for_ref(
                "https://gcore.jsdelivr.net/gh/Mercynuonuo/gucia-library-map@main/",
                "main"
            ),
            "https://gcore.jsdelivr.net/gh/Mercynuonuo/gucia-library-map@main/"
        );

        let pkt_refs = format!(
            "001e# service=git-upload-pack\n00000155{sha} HEAD\0multi_ack\n003d{sha} refs/heads/main\n0000"
        );
        assert_eq!(parse_git_main_sha(&pkt_refs).as_deref(), Some(sha));
        assert_eq!(parse_github_commit_sha(&format!("{}\n", sha.to_uppercase())).as_deref(), Some(sha));
        assert_eq!(
            parse_github_commit_sha(&format!(r#"{{"sha":"{}"}}"#, sha)).as_deref(),
            Some(sha)
        );
        assert_eq!(short_ref_label(sha), "0123456");
        assert!(is_map_image_rel_path("assets/map.webp"));
        assert!(is_map_image_rel_path("assets/floors/floor_11601.webp"));
        assert!(!is_map_image_rel_path("data.js"));
    }

    #[test]
    fn write_file_if_changed_and_pack_ref_persistence_work() {
        let dir = std::env::temp_dir().join(format!(
            "sp_pack_loader_change_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let target = dir.join("data.js");
        assert!(write_file_if_changed(&target, b"v1").unwrap());
        assert!(!write_file_if_changed(&target, b"v1").unwrap());
        assert!(write_file_if_changed(&target, b"v2").unwrap());
        assert_eq!(fs::read(&target).unwrap(), b"v2");

        assert!(read_installed_pack_ref(&dir).is_none());
        let sha = "abcdef0123456789abcdef0123456789abcdef01";
        write_file_atomic(&dir.join(PACK_REF_FILE_NAME), sha.as_bytes()).unwrap();
        assert_eq!(read_installed_pack_ref(&dir).as_deref(), Some(sha));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn parse_pack_from_dir_rejects_empty_zero_marker_pack() {
        let dir = std::env::temp_dir().join(format!(
            "sp_pack_loader_empty_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("assets")).unwrap();
        fs::write(
            dir.join("data.js"),
            "const REWARD_TEMPLATES = {};\nconst categories = [];\nconst markersData = [];\nconst DEFAULT_REGIONS = [];\n",
        )
        .unwrap();
        fs::write(dir.join("assets").join("map.webp"), b"RIFF").unwrap();

        let err = parse_pack_from_dir(&dir).expect_err("0-marker pack must be rejected");
        assert!(err.contains("有效点位") || err.contains("点位"), "unexpected error: {}", err);

        let _ = fs::remove_dir_all(&dir);
    }
}
