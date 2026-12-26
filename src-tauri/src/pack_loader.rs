use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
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
const PACK_BACKUP_DIR_NAME: &str = "pack-cache-backup";
const PACK_STAGED_DIR_NAME: &str = "pack-cache-staged";
const STAGED_META_FILE_NAME: &str = ".staged_meta.json";
const STAGING_DIR_PREFIX: &str = ".staging_tmp_";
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
    #[serde(default)]
    pub errand: Option<serde_json::Value>,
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
    #[serde(default)]
    pub crystal: crate::crystals::Crystal,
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
    #[serde(default)]
    pub region: Option<String>,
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

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StagedPackMeta {
    pub git_ref: String,
    pub total_markers: usize,
    pub map_images_changed: bool,
    pub staged_files: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct PackStageOutcome {
    pub staged_ref: String,
    pub total_markers: usize,
    pub any_file_changed: bool,
    pub map_images_changed: bool,
    pub staged_ready: bool,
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

/// Returns the sibling last-known-good backup directory (`pack-cache-backup`) next to `cache_dir`.
pub fn pack_backup_dir(cache_dir: &Path) -> PathBuf {
    cache_dir
        .parent()
        .map(|p| p.join(PACK_BACKUP_DIR_NAME))
        .unwrap_or_else(|| cache_dir.with_file_name(PACK_BACKUP_DIR_NAME))
}

/// Returns the sibling persistent staged-update directory (`pack-cache-staged`) next to `cache_dir`.
pub fn pack_staged_dir(cache_dir: &Path) -> PathBuf {
    cache_dir
        .parent()
        .map(|p| p.join(PACK_STAGED_DIR_NAME))
        .unwrap_or_else(|| cache_dir.with_file_name(PACK_STAGED_DIR_NAME))
}

/// Removes any staged map update directory cleanly.
pub fn clear_staged_pack_update(cache_dir: &Path) {
    let staged_dir = pack_staged_dir(cache_dir);
    if staged_dir.exists() {
        let _ = fs::remove_dir_all(&staged_dir);
    }
}

fn looks_like_html_payload(bytes: &[u8]) -> bool {
    let body = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    let trimmed = body
        .iter()
        .skip_while(|b| b.is_ascii_whitespace())
        .take(32)
        .copied()
        .collect::<Vec<u8>>();
    if trimmed.is_empty() {
        return false;
    }
    let lower = String::from_utf8_lossy(&trimmed).to_ascii_lowercase();
    lower.starts_with("<!doctype")
        || lower.starts_with("<html")
        || lower.starts_with("<head")
        || lower.starts_with("<body")
        || lower.starts_with("<?xml")
}

fn validate_local_image_file(path: &Path, label: &str) -> Result<(), String> {
    let meta = fs::metadata(path)
        .map_err(|_| format!("所选目录缺少底图 {}: {}", label, path.display()))?;
    if meta.len() == 0 {
        return Err(format!("地图底图资源为空: {}", label));
    }
    let mut head = [0u8; 64];
    let mut f = fs::File::open(path)
        .map_err(|e| format!("读取地图底图 {} 失败: {}", label, e))?;
    let n = std::io::Read::read(&mut f, &mut head)
        .map_err(|e| format!("读取地图底图 {} 失败: {}", label, e))?;
    let slice = &head[..n];
    if looks_like_html_payload(slice) {
        return Err(format!("地图底图资源损坏（包含异常 HTML 响应）: {}", label));
    }
    let lower = label.to_ascii_lowercase();
    if lower.ends_with(".webp") {
        if n < 12 || &slice[0..4] != b"RIFF" || &slice[8..12] != b"WEBP" {
            return Err(format!("地图底图 WebP 文件头损坏: {}", label));
        }
    } else if lower.ends_with(".png") {
        if n < 8 || &slice[0..8] != b"\x89PNG\r\n\x1a\n" {
            return Err(format!("地图底图 PNG 文件头损坏: {}", label));
        }
    } else if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        if n < 3 || &slice[0..3] != b"\xFF\xD8\xFF" {
            return Err(format!("地图底图 JPEG 文件头损坏: {}", label));
        }
    }
    Ok(())
}

fn validate_remote_asset_bytes(rel_unix: &str, bytes: &[u8]) -> Result<(), String> {
    if bytes.is_empty() {
        return Err("返回空数据".to_string());
    }
    let lower = rel_unix.to_ascii_lowercase();
    if lower.ends_with(".webp") {
        if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WEBP" {
            return Err("WebP 文件头校验失败（可能为镜像错误页）".to_string());
        }
        return Ok(());
    }
    if lower.ends_with(".png") {
        if bytes.len() < 8 || &bytes[0..8] != b"\x89PNG\r\n\x1a\n" {
            return Err("PNG 文件头校验失败".to_string());
        }
        return Ok(());
    }
    if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        if bytes.len() < 3 || &bytes[0..3] != b"\xFF\xD8\xFF" {
            return Err("JPEG 文件头校验失败".to_string());
        }
        return Ok(());
    }
    if lower.ends_with(".js") || lower.ends_with(".json") {
        if looks_like_html_payload(bytes) {
            return Err("脚本资源返回了异常 HTML 页面".to_string());
        }
        if lower == "data.js" {
            let text = std::str::from_utf8(bytes)
                .map_err(|_| "data.js 非有效 UTF-8 文本".to_string())?;
            if !text.contains("markersData") || !text.contains("categories") {
                return Err("data.js 缺少核心数据声明".to_string());
            }
        } else if lower == "indoor-data.js" {
            let text = std::str::from_utf8(bytes)
                .map_err(|_| "indoor-data.js 非有效 UTF-8 文本".to_string())?;
            if !text.contains("window.INDOOR") {
                return Err("indoor-data.js 缺少 window.INDOOR 声明".to_string());
            }
        }
    }
    Ok(())
}

fn validate_staged_pack_dir(dir: &Path) -> Result<PackData, String> {
    validate_local_image_file(&dir.join("assets").join("map.webp"), "assets/map.webp")?;
    let pack = parse_pack_from_dir(dir)?;
    for sc in &pack.indoor.scenes {
        for fl in &sc.floors {
            let safe = sanitize_rel_path(&fl.img)?;
            let staged_floor = dir.join(&safe);
            validate_local_image_file(&staged_floor, &safe.display().to_string())?;
        }
    }
    Ok(pack)
}

/// Inspects `pack-cache-staged/` and returns verified `StagedPackMeta` when a newer, fully valid
/// staged map update is waiting to be applied. Cleans up obsolete or corrupted staged directories.
pub fn find_valid_staged_pack_update(
    cache_dir: &Path,
    current_ref: Option<&str>,
) -> Option<StagedPackMeta> {
    let staged_dir = pack_staged_dir(cache_dir);
    if !staged_dir.is_dir() {
        return None;
    }
    let meta_path = staged_dir.join(STAGED_META_FILE_NAME);
    let raw_meta = match fs::read_to_string(&meta_path) {
        Ok(s) => s,
        Err(_) => {
            let _ = fs::remove_dir_all(&staged_dir);
            return None;
        }
    };
    let mut meta: StagedPackMeta = match serde_json::from_str(&raw_meta) {
        Ok(m) => m,
        Err(_) => {
            let _ = fs::remove_dir_all(&staged_dir);
            return None;
        }
    };
    if let Some(cur) = current_ref {
        if is_valid_git_sha(cur) && meta.git_ref.eq_ignore_ascii_case(cur.trim()) {
            let _ = fs::remove_dir_all(&staged_dir);
            return None;
        }
    }
    match validate_staged_pack_dir(&staged_dir) {
        Ok(pack) if pack.total_markers > 0 => {
            meta.total_markers = pack.total_markers;
            Some(meta)
        }
        _ => {
            let _ = fs::remove_dir_all(&staged_dir);
            None
        }
    }
}

/// Validates a temporary download directory, compares against the currently active pack directory
/// (or `cache_dir`), and persists the verified payload into `pack-cache-staged/` without mutating
/// `cache_dir` whenever files differ OR the active pack is not yet running out of `cache_dir`.
fn validate_and_persist_staged_pack(
    temp_staging_dir: &Path,
    cache_dir: &Path,
    active_pack_dir: Option<&Path>,
    staged_dir: &Path,
    staged_rel_files: &[String],
    active_ref: &str,
) -> Result<PackStageOutcome, String> {
    let pack = validate_staged_pack_dir(temp_staging_dir)?;
    let compare_dir = active_pack_dir.unwrap_or(cache_dir);
    let active_matches_cache = active_pack_dir.map(|p| p == cache_dir).unwrap_or(false);

    let mut any_file_changed = false;
    let mut map_images_changed = false;
    for rel in staged_rel_files {
        let safe = sanitize_rel_path(rel)?;
        let staged_bytes = fs::read(temp_staging_dir.join(&safe))
            .map_err(|e| format!("读取暂存地图文件 {} 失败: {}", rel, e))?;
        let changed = match fs::read(compare_dir.join(&safe)) {
            Ok(existing) => existing != staged_bytes,
            Err(_) => true,
        };
        if changed {
            any_file_changed = true;
            if is_map_image_rel_path(rel) {
                map_images_changed = true;
            }
        }
    }

    if !any_file_changed && active_matches_cache {
        if is_valid_git_sha(active_ref) && cache_dir.join("data.js").is_file() {
            let _ = write_file_atomic(&cache_dir.join(PACK_REF_FILE_NAME), active_ref.as_bytes());
            if let Ok(mut slot) = resolved_ref_slot().lock() {
                *slot = Some(active_ref.to_string());
            }
        }
        if staged_dir.exists() {
            let _ = fs::remove_dir_all(staged_dir);
        }
        return Ok(PackStageOutcome {
            staged_ref: active_ref.to_string(),
            total_markers: pack.total_markers,
            any_file_changed: false,
            map_images_changed: false,
            staged_ready: false,
        });
    }

    if staged_dir.exists() {
        let _ = fs::remove_dir_all(staged_dir);
    }
    fs::create_dir_all(staged_dir).map_err(|e| format!("创建地图待安装暂存目录失败: {}", e))?;

    for rel in staged_rel_files {
        let safe = sanitize_rel_path(rel)?;
        let bytes = fs::read(temp_staging_dir.join(&safe))
            .map_err(|e| format!("读取暂存地图文件 {} 失败: {}", rel, e))?;
        write_file_atomic(&staged_dir.join(&safe), &bytes)?;
    }

    if is_valid_git_sha(active_ref) {
        let _ = write_file_atomic(&staged_dir.join(PACK_REF_FILE_NAME), active_ref.as_bytes());
    }
    let meta = StagedPackMeta {
        git_ref: active_ref.to_string(),
        total_markers: pack.total_markers,
        map_images_changed,
        staged_files: staged_rel_files.to_vec(),
    };
    let meta_bytes = serde_json::to_vec_pretty(&meta)
        .map_err(|e| format!("序列化地图暂存元数据失败: {}", e))?;
    write_file_atomic(&staged_dir.join(STAGED_META_FILE_NAME), &meta_bytes)?;

    Ok(PackStageOutcome {
        staged_ref: active_ref.to_string(),
        total_markers: pack.total_markers,
        any_file_changed,
        map_images_changed,
        staged_ready: true,
    })
}

/// Applies a verified persistent `pack-cache-staged/` update into `cache_dir` (backing up any
/// existing valid `cache_dir` into `pack-cache-backup/` first) and removes the staged directory.
pub fn apply_staged_pack_update(cache_dir: &Path) -> Result<PackSyncOutcome, String> {
    let staged_dir = pack_staged_dir(cache_dir);
    if !staged_dir.is_dir() {
        return Err("未找到已下载就绪的新版地图数据".to_string());
    }
    let meta_raw = fs::read_to_string(staged_dir.join(STAGED_META_FILE_NAME))
        .map_err(|e| format!("读取待安装地图元数据失败: {}", e))?;
    let meta: StagedPackMeta = serde_json::from_str(&meta_raw)
        .map_err(|e| format!("解析待安装地图元数据失败: {}", e))?;

    let backup_dir = pack_backup_dir(cache_dir);
    let outcome = validate_and_commit_staged_pack(
        &staged_dir,
        cache_dir,
        &backup_dir,
        &meta.staged_files,
        &meta.git_ref,
    )?;
    let _ = fs::remove_dir_all(&staged_dir);
    Ok(outcome)
}

/// Tries candidate pack directories in priority order and returns the first directory whose
/// `data.js` + `assets/map.webp` actually parse cleanly with `total_markers > 0`.
/// Corrupted, empty, or schema-incompatible directories are skipped automatically; returns `None`
/// on a fresh install where no valid local pack exists anywhere.
pub fn resolve_first_valid_pack(candidates: &[PathBuf]) -> Option<PackData> {
    let mut seen: Vec<PathBuf> = Vec::with_capacity(candidates.len());
    for dir in candidates {
        if dir.as_os_str().is_empty() || seen.iter().any(|p| p == dir) {
            continue;
        }
        seen.push(dir.clone());
        if !dir.join("data.js").is_file() || !dir.join("assets").join("map.webp").is_file() {
            continue;
        }
        if let Ok(pack) = parse_pack_from_dir(dir) {
            if pack.total_markers > 0 {
                return Some(pack);
            }
        }
    }
    None
}

/// Copies a verified core pack's essential files (`data.js`, `indoor-data.js`, `.pack_ref`,
/// `LICENSE`, `README.md`, `assets/map.webp`, and `assets/floors/*`) into `backup_dir`
/// so future failed updates or external cache corruption can always degrade cleanly.
pub fn snapshot_valid_pack_backup(source_dir: &Path, backup_dir: &Path) -> Result<bool, String> {
    if source_dir == backup_dir {
        return Ok(false);
    }
    if !source_dir.join("data.js").is_file()
        || !source_dir.join("assets").join("map.webp").is_file()
    {
        return Ok(false);
    }
    let parsed = match parse_pack_from_dir(source_dir) {
        Ok(p) if p.total_markers > 0 => p,
        _ => return Ok(false),
    };

    fs::create_dir_all(backup_dir).map_err(|e| format!("创建地图备份目录失败: {}", e))?;
    let mut rel_files: Vec<String> = vec![
        "data.js".to_string(),
        "indoor-data.js".to_string(),
        PACK_REF_FILE_NAME.to_string(),
        "LICENSE".to_string(),
        "README.md".to_string(),
        "assets/map.webp".to_string(),
    ];
    for sc in &parsed.indoor.scenes {
        for fl in &sc.floors {
            let rel = fl.img.trim_start_matches("./").trim_start_matches('/').to_string();
            if !rel.is_empty() && !rel_files.contains(&rel) {
                rel_files.push(rel);
            }
        }
    }

    let mut copied_any = false;
    for rel in rel_files {
        let Ok(safe) = sanitize_rel_path(&rel) else {
            continue;
        };
        let src_path = source_dir.join(&safe);
        if !src_path.is_file() {
            if rel == PACK_REF_FILE_NAME {
                let stale_ref = backup_dir.join(&safe);
                if stale_ref.is_file() {
                    let _ = fs::remove_file(&stale_ref);
                }
            }
            continue;
        }
        if let Ok(bytes) = fs::read(&src_path) {
            if write_file_if_changed(&backup_dir.join(&safe), &bytes)? {
                copied_any = true;
            }
        }
    }
    Ok(copied_any)
}

fn cleanup_stale_staging_dirs(cache_dir: &Path) {
    if let Ok(entries) = fs::read_dir(cache_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            if let Some(name) = path.file_name().and_then(|s| s.to_str()) {
                if name.starts_with(STAGING_DIR_PREFIX) {
                    let _ = fs::remove_dir_all(&path);
                }
            }
        }
    }
}

struct StagingDirGuard(PathBuf);

impl Drop for StagingDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Validates a fully staged core pack directory (`data.js`, `indoor-data.js`, `assets/map.webp`,
/// and every referenced floor image) before snapping a backup of any existing valid `cache_dir`
/// and committing the staged files into `cache_dir`. If validation fails, `cache_dir` is left
/// completely untouched.
fn validate_and_commit_staged_pack(
    staging_dir: &Path,
    cache_dir: &Path,
    backup_dir: &Path,
    staged_rel_files: &[String],
    active_ref: &str,
) -> Result<PackSyncOutcome, String> {
    let mut pack = validate_staged_pack_dir(staging_dir)?;

    // Snapshot any existing valid local cache into `pack-cache-backup` before overwriting.
    let _ = snapshot_valid_pack_backup(cache_dir, backup_dir);

    let mut any_file_changed = false;
    let mut map_images_changed = false;

    for rel in staged_rel_files {
        let safe = sanitize_rel_path(rel)?;
        let staged_path = staging_dir.join(&safe);
        let bytes = fs::read(&staged_path)
            .map_err(|e| format!("读取暂存地图文件 {} 失败: {}", rel, e))?;
        if write_file_if_changed(&cache_dir.join(&safe), &bytes)? {
            any_file_changed = true;
            if is_map_image_rel_path(rel) {
                map_images_changed = true;
            }
        }
    }

    pack.pack_dir = cache_dir.to_string_lossy().to_string();

    // Persist `.pack_ref` only after every core file validated and committed cleanly.
    if is_valid_git_sha(active_ref) {
        let _ = write_file_atomic(&cache_dir.join(PACK_REF_FILE_NAME), active_ref.as_bytes());
        if let Ok(mut slot) = resolved_ref_slot().lock() {
            *slot = Some(active_ref.to_string());
        }
    }

    Ok(PackSyncOutcome {
        pack,
        installed_ref: active_ref.to_string(),
        any_file_changed,
        map_images_changed,
    })
}

pub fn short_ref_label(git_ref: &str) -> String {
    let trimmed = git_ref.trim();
    if trimmed.len() >= 7 {
        trimmed[..7].to_string()
    } else {
        trimmed.to_string()
    }
}

/// Skips leading ASCII/Unicode whitespace and JS `//` or `/* ... */` comments, returning the
/// byte offset of the first significant character.
fn skip_js_ws_and_comments(src: &str, mut pos: usize) -> usize {
    let bytes = src.as_bytes();
    let len = bytes.len();
    while pos < len {
        let rest = &src[pos..];
        let Some(ch) = rest.chars().next() else {
            break;
        };
        if ch.is_whitespace() {
            pos += ch.len_utf8();
            continue;
        }
        if bytes[pos] == b'/' && pos + 1 < len {
            if bytes[pos + 1] == b'/' {
                pos += 2;
                while pos < len && bytes[pos] != b'\n' {
                    pos += 1;
                }
                continue;
            }
            if bytes[pos + 1] == b'*' {
                pos += 2;
                while pos + 1 < len && !(bytes[pos] == b'*' && bytes[pos + 1] == b'/') {
                    pos += 1;
                }
                pos = (pos + 2).min(len);
                continue;
            }
        }
        break;
    }
    pos
}

/// Scans a balanced JS delimiter span (`(...)`, `[...]`, or `{...}`) starting at byte offset 0
/// of `src`, properly skipping single/double/template strings and `//` / `/* */` comments.
/// Returns the byte length of the balanced span (inclusive of closing delimiter).
fn scan_js_balanced_len(src: &str, open_ch: char, close_ch: char) -> Result<usize, String> {
    let mut iter = src.char_indices().peekable();
    match iter.next() {
        Some((0, ch)) if ch == open_ch => {}
        _ => {
            return Err(format!("预期起始分隔符 '{}'", open_ch));
        }
    }

    let mut depth: i32 = 1;
    let mut string_quote: Option<char> = None;
    let mut escaped = false;

    while let Some((idx, ch)) = iter.next() {
        if let Some(q) = string_quote {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == q {
                string_quote = None;
            }
            continue;
        }

        if ch == '/' {
            if let Some(&(_, '/')) = iter.peek() {
                iter.next();
                while let Some((_, c)) = iter.next() {
                    if c == '\n' {
                        break;
                    }
                }
                continue;
            }
            if let Some(&(_, '*')) = iter.peek() {
                iter.next();
                while let Some((_, c)) = iter.next() {
                    if c == '*' {
                        if let Some(&(_, '/')) = iter.peek() {
                            iter.next();
                            break;
                        }
                    }
                }
                continue;
            }
        }

        match ch {
            '"' | '\'' | '`' => string_quote = Some(ch),
            c if c == open_ch => depth += 1,
            c if c == close_ch => {
                depth -= 1;
                if depth == 0 {
                    return Ok(idx + ch.len_utf8());
                }
            }
            _ => {}
        }
    }

    Err(format!("JS 分隔符 '{}' 未正确闭合", open_ch))
}

fn is_js_ident_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '_' || ch == '$'
}

/// Locates a top-level/code JS variable assignment (`<var_pattern> = ...`) while skipping
/// `//` line comments, `/* ... */` block comments, string/template literals, and identifier
/// prefix collisions (e.g. `const markersDataBackup`). Returns the slice right after `=`.
fn find_js_var_assignment<'a>(src: &'a str, var_pattern: &str) -> Result<&'a str, String> {
    let bytes = src.as_bytes();
    let len = bytes.len();
    let pat_len = var_pattern.len();
    let mut pos = 0usize;
    let mut string_quote: Option<u8> = None;
    let mut escaped = false;

    while pos < len {
        if let Some(q) = string_quote {
            let b = bytes[pos];
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == q {
                string_quote = None;
            }
            pos += 1;
            continue;
        }

        if bytes[pos] == b'/' && pos + 1 < len {
            if bytes[pos + 1] == b'/' {
                pos += 2;
                while pos < len && bytes[pos] != b'\n' {
                    pos += 1;
                }
                continue;
            }
            if bytes[pos + 1] == b'*' {
                pos += 2;
                while pos + 1 < len && !(bytes[pos] == b'*' && bytes[pos + 1] == b'/') {
                    pos += 1;
                }
                pos = (pos + 2).min(len);
                continue;
            }
        }

        if matches!(bytes[pos], b'"' | b'\'' | b'`') {
            string_quote = Some(bytes[pos]);
            pos += 1;
            continue;
        }

        if pos + pat_len <= len && &src.as_bytes()[pos..pos + pat_len] == var_pattern.as_bytes() {
            let prev_ok = pos == 0
                || src[..pos]
                    .chars()
                    .next_back()
                    .map(|c| !is_js_ident_char(c))
                    .unwrap_or(true);
            let after_pos = pos + pat_len;
            let next_ok = after_pos >= len
                || src[after_pos..]
                    .chars()
                    .next()
                    .map(|c| !is_js_ident_char(c))
                    .unwrap_or(true);
            if prev_ok && next_ok {
                let eq_off = skip_js_ws_and_comments(src, after_pos);
                if eq_off < len && bytes[eq_off] == b'=' && bytes.get(eq_off + 1) != Some(&b'=') {
                    return Ok(&src[eq_off + 1..]);
                }
                return Err(format!("声明 {} 缺少赋值符 '='", var_pattern));
            }
        }

        let ch_len = src[pos..].chars().next().map(|c| c.len_utf8()).unwrap_or(1);
        pos += ch_len;
    }

    Err(format!("未在数据包中找到声明: {}", var_pattern))
}

/// Safely extracts a JSON object/array assigned in JS (e.g. `const categories = [...];`)
/// without running any JavaScript engine or eval.
pub fn extract_js_assigned_json<'a>(src: &'a str, var_pattern: &str) -> Result<&'a str, String> {
    let after_eq = find_js_var_assignment(src, var_pattern)?;

    let start_off = skip_js_ws_and_comments(after_eq, 0);
    let trimmed = &after_eq[start_off..];
    let Some(first_ch) = trimmed.chars().next() else {
        return Err(format!("声明 {} 后内容为空", var_pattern));
    };

    let (target_slice, open_ch, close_ch) = match first_ch {
        '{' => (trimmed, '{', '}'),
        '[' => (trimmed, '[', ']'),
        '(' => {
            let paren_len = scan_js_balanced_len(trimmed, '(', ')')
                .map_err(|_| format!("声明 {} 的括号表达式未正确闭合", var_pattern))?;
            let inner = &trimmed[1..paren_len - 1];
            let inner_off = skip_js_ws_and_comments(inner, 0);
            let inner_trimmed = &inner[inner_off..];
            match inner_trimmed.chars().next() {
                Some('{') => (inner_trimmed, '{', '}'),
                Some('[') => (inner_trimmed, '[', ']'),
                _ => {
                    return Err(format!(
                        "声明 {} 赋值起始字符非 JSON 对象/数组: '{}'",
                        var_pattern, first_ch
                    ));
                }
            }
        }
        ch => {
            return Err(format!(
                "声明 {} 赋值起始字符非 JSON 对象/数组: '{}'",
                var_pattern, ch
            ));
        }
    };

    let json_len = scan_js_balanced_len(target_slice, open_ch, close_ch)
        .map_err(|_| format!("声明 {} 的 JSON 括号未正确闭合", var_pattern))?;
    Ok(&target_slice[..json_len])
}

/// Decodes Gucia Library v1.0.3+ columnar-table encoded `markersData` payload:
/// `[[fields, columns, records], ...]` where `row[0]` is the original array index and
/// `point[fields[i]] = row[columns[i]]`.
fn decode_columnar_marker_tables(tables_json: &str) -> Result<Vec<RawMarkerRecord>, String> {
    let tables_val: serde_json::Value = serde_json::from_str(tables_json)
        .map_err(|e| format!("解析 markersData 压缩表 JSON 失败: {}", e))?;
    let tables = tables_val
        .as_array()
        .ok_or_else(|| "markersData 压缩表根节点不是数组".to_string())?;

    if tables.is_empty() {
        return Ok(Vec::new());
    }

    // If the IIFE argument is already a direct array of marker objects, deserialize directly.
    if tables[0].is_object() {
        return serde_json::from_value(tables_val)
            .map_err(|e| format!("解析 markersData 对象数组失败: {}", e));
    }

    let mut ordered: BTreeMap<usize, RawMarkerRecord> = BTreeMap::new();

    for (t_idx, table) in tables.iter().enumerate() {
        let parts = table
            .as_array()
            .ok_or_else(|| format!("markersData 压缩表 #{} 格式无效（非数组）", t_idx))?;
        if parts.len() < 3 {
            return Err(format!(
                "markersData 压缩表 #{} 缺少 fields/columns/records 三元组",
                t_idx
            ));
        }

        let fields_arr = parts[0]
            .as_array()
            .ok_or_else(|| format!("markersData 压缩表 #{} fields 非数组", t_idx))?;
        let cols_arr = parts[1]
            .as_array()
            .ok_or_else(|| format!("markersData 压缩表 #{} columns 非数组", t_idx))?;
        let records_arr = parts[2]
            .as_array()
            .ok_or_else(|| format!("markersData 压缩表 #{} records 非数组", t_idx))?;

        if fields_arr.len() != cols_arr.len() {
            return Err(format!(
                "markersData 压缩表 #{} fields({}) 与 columns({}) 长度不一致",
                t_idx,
                fields_arr.len(),
                cols_arr.len()
            ));
        }

        let mut field_cols: Vec<(&str, usize)> = Vec::with_capacity(fields_arr.len());
        for (fi, (f_val, c_val)) in fields_arr.iter().zip(cols_arr.iter()).enumerate() {
            let fname = f_val.as_str().ok_or_else(|| {
                format!("markersData 压缩表 #{} 字段名 #{} 非字符串", t_idx, fi)
            })?;
            let cidx = c_val.as_u64().ok_or_else(|| {
                format!("markersData 压缩表 #{} 列索引 #{} 非有效整数", t_idx, fi)
            })? as usize;
            field_cols.push((fname, cidx));
        }

        for (r_idx, rec_val) in records_arr.iter().enumerate() {
            let row = rec_val.as_array().ok_or_else(|| {
                format!("markersData 压缩表 #{} 第 {} 行非数组", t_idx, r_idx)
            })?;
            let point_idx = row
                .first()
                .and_then(|v| v.as_u64())
                .ok_or_else(|| {
                    format!(
                        "markersData 压缩表 #{} 第 {} 行缺少有效行序号",
                        t_idx, r_idx
                    )
                })? as usize;

            let mut obj = serde_json::Map::with_capacity(field_cols.len());
            for &(fname, col_idx) in &field_cols {
                let cell = row.get(col_idx).ok_or_else(|| {
                    format!(
                        "markersData 压缩表 #{} 第 {} 行列索引 {} 越界 (len={})",
                        t_idx,
                        r_idx,
                        col_idx,
                        row.len()
                    )
                })?;
                if !cell.is_null() {
                    obj.insert(fname.to_string(), cell.clone());
                }
            }

            let raw_rec: RawMarkerRecord = serde_json::from_value(serde_json::Value::Object(obj))
                .map_err(|e| {
                    format!(
                        "解析 markersData 压缩表 #{} 第 {} 行 (index={}) 失败: {}",
                        t_idx, r_idx, point_idx, e
                    )
                })?;
            ordered.insert(point_idx, raw_rec);
        }
    }

    Ok(ordered.into_values().collect())
}

/// Decodes a markersData RHS expression (direct array, parenthesized array, or IIFE invocation
/// in either `((tables) => { ... })([...])` or `(function(tables) { ... }([...]))` form).
fn decode_markers_rhs_expr(expr: &str, var_pattern: &str, depth: u8) -> Result<Vec<RawMarkerRecord>, String> {
    if depth > 4 {
        return Err(format!("声明 {} 的括号嵌套层级过深", var_pattern));
    }
    let first_off = skip_js_ws_and_comments(expr, 0);
    let expr = &expr[first_off..];
    let Some(first_ch) = expr.chars().next() else {
        return Err(format!("声明 {} 后内容为空", var_pattern));
    };

    if first_ch == '[' {
        let json_len = scan_js_balanced_len(expr, '[', ']')
            .map_err(|_| format!("声明 {} 的 JSON 括号未正确闭合", var_pattern))?;
        let markers_json = &expr[..json_len];
        return serde_json::from_str(markers_json)
            .map_err(|e| format!("解析 markersData 失败: {}", e));
    }

    if first_ch == '(' {
        let outer_len = scan_js_balanced_len(expr, '(', ')')
            .map_err(|_| format!("声明 {} 的括号表达式未正确闭合", var_pattern))?;
        let after_outer = &expr[outer_len..];
        let next_off = skip_js_ws_and_comments(after_outer, 0);
        let call_tail = &after_outer[next_off..];

        // Case 1: Standard IIFE invocation `((tables) => { ... })([ ... ])`
        if call_tail.starts_with('(') {
            let call_len = scan_js_balanced_len(call_tail, '(', ')')
                .map_err(|_| format!("声明 {} 的 IIFE 参数括号未正确闭合", var_pattern))?;
            let arg_inner = &call_tail[1..call_len - 1];
            let arg_off = skip_js_ws_and_comments(arg_inner, 0);
            let arg_expr = &arg_inner[arg_off..];
            if arg_expr.starts_with('[') {
                let arr_len = scan_js_balanced_len(arg_expr, '[', ']')
                    .map_err(|_| format!("声明 {} 的压缩表 JSON 括号未正确闭合", var_pattern))?;
                return decode_columnar_marker_tables(&arg_expr[..arr_len]);
            }
            return Err(format!(
                "声明 {} 的 IIFE 参数非 JSON 数组: {:?}",
                var_pattern,
                arg_expr.chars().next()
            ));
        }

        // Case 2: Unwrap outer parentheses — handles `([ ... ])`, `(((tables)=>{...})([...]))`,
        // and Crockford-style `(function(tables) { ... }([...]))`.
        let inner = &expr[1..outer_len - 1];
        let inner_off = skip_js_ws_and_comments(inner, 0);
        let inner_expr = &inner[inner_off..];
        if inner_expr.starts_with('[') || inner_expr.starts_with('(') {
            return decode_markers_rhs_expr(inner_expr, var_pattern, depth + 1);
        }
        if inner_expr.starts_with("function") {
            if let Some(body_rel) = inner_expr.find('{') {
                let body_slice = &inner_expr[body_rel..];
                if let Ok(body_len) = scan_js_balanced_len(body_slice, '{', '}') {
                    let after_body = &body_slice[body_len..];
                    let call_off = skip_js_ws_and_comments(after_body, 0);
                    let call_part = &after_body[call_off..];
                    if call_part.starts_with('(') {
                        let call_len = scan_js_balanced_len(call_part, '(', ')')
                            .map_err(|_| format!("声明 {} 的 IIFE 参数括号未正确闭合", var_pattern))?;
                        let arg_inner = &call_part[1..call_len - 1];
                        let arg_off = skip_js_ws_and_comments(arg_inner, 0);
                        let arg_expr = &arg_inner[arg_off..];
                        if arg_expr.starts_with('[') {
                            let arr_len = scan_js_balanced_len(arg_expr, '[', ']')
                                .map_err(|_| format!("声明 {} 的压缩表 JSON 括号未正确闭合", var_pattern))?;
                            return decode_columnar_marker_tables(&arg_expr[..arr_len]);
                        }
                    }
                }
            }
        }

        return Err(format!(
            "声明 {} 的括号表达式格式不受支持",
            var_pattern
        ));
    }

    Err(format!(
        "声明 {} 赋值起始字符非 JSON 对象/数组或 IIFE 表达式: '{}'",
        var_pattern, first_ch
    ))
}

/// Safely extracts and decodes `const markersData` from `data.js` without executing JS.
/// Supports both legacy direct JSON arrays (`const markersData = [...];`) and Gucia Library
/// v1.0.3+ columnar-table IIFE payloads (`const markersData = ((tables) => { ... })([...]);`).
pub fn extract_markers_data(src: &str) -> Result<Vec<RawMarkerRecord>, String> {
    let var_pattern = "const markersData";
    let after_eq = find_js_var_assignment(src, var_pattern)?;
    decode_markers_rhs_expr(after_eq, var_pattern, 0)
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

pub fn parse_pack_from_sources(
    pack_dir: &Path,
    data_src: &str,
    indoor_src: Option<&str>,
) -> Result<PackData, String> {
    let map_img_path = pack_dir.join("assets").join("map.webp");
    validate_local_image_file(&map_img_path, "assets/map.webp")?;

    let cats_json = extract_js_assigned_json(data_src, "const categories")?;
    let mut categories: Vec<CategoryDef> =
        serde_json::from_str(cats_json).map_err(|e| format!("解析 categories 失败: {}", e))?;

    let raw_markers = extract_markers_data(data_src)?;

    let regions_json = extract_js_assigned_json(data_src, "const DEFAULT_REGIONS")?;
    let regions: Vec<DistrictRegion> = serde_json::from_str(regions_json)
        .map_err(|e| format!("解析 DEFAULT_REGIONS 失败: {}", e))?;

    let reward_templates: HashMap<String, Vec<RewardEntry>> =
        match extract_js_assigned_json(data_src, "const REWARD_TEMPLATES") {
            Ok(rt_json) => serde_json::from_str(rt_json).unwrap_or_default(),
            Err(_) => HashMap::new(),
        };

    let indoor: IndoorData = if let Some(ind_src) = indoor_src {
        let ind_json = extract_js_assigned_json(ind_src, "window.INDOOR")?;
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

    // Synthesize CategoryItemDef entries for itemIds present in `markersData` that upstream
    // registers dynamically outside `data.js` (e.g. `catalog_book` / `catalog_story` in v1.0.3+)
    // so they remain filterable in the sidebar and included in category progress counts.
    for raw in &raw_markers {
        if raw.item_id.trim().is_empty() || item_to_cat.contains_key(&raw.item_id) {
            continue;
        }
        let target_cat_id = if raw.category_id.trim().is_empty() {
            "explore"
        } else {
            raw.category_id.trim()
        };
        let inferred_name = match raw.item_id.as_str() {
            "catalog_book" => "典籍馆藏".to_string(),
            "catalog_story" => "街谈巷议".to_string(),
            "catalog_scraps" => "散页与告示".to_string(),
            _ => raw
                .name
                .split_once('-')
                .map(|(prefix, _)| prefix.trim())
                .filter(|s| !s.is_empty())
                .unwrap_or(&raw.item_id)
                .to_string(),
        };
        if let Some(cat) = categories.iter_mut().find(|c| c.id == target_cat_id) {
            let color = cat
                .items
                .first()
                .map(|it| it.color.clone())
                .unwrap_or_default();
            cat.items.push(CategoryItemDef {
                id: raw.item_id.clone(),
                name: inferred_name,
                icon: String::new(),
                color,
                marker_size: Some(45.0),
                visible: true,
            });
            item_to_cat.insert(raw.item_id.clone(), cat.id.clone());
        } else {
            categories.push(CategoryDef {
                id: target_cat_id.to_string(),
                name: target_cat_id.to_string(),
                icon: String::new(),
                expanded: true,
                items: vec![CategoryItemDef {
                    id: raw.item_id.clone(),
                    name: inferred_name,
                    icon: String::new(),
                    color: String::new(),
                    marker_size: Some(45.0),
                    visible: true,
                }],
            });
            item_to_cat.insert(raw.item_id.clone(), target_cat_id.to_string());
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
                crystal: crate::crystals::resolve(
                    &raw.id,
                    &raw.item_id,
                    &category_id,
                    &rewards,
                    raw.rewards.is_empty(),
                    raw.errand.as_ref().and_then(|e| e.get("rewardPending"))
                        .and_then(|v| v.as_bool()).unwrap_or(false),
                ),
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

pub fn parse_pack_from_dir(pack_dir: &Path) -> Result<PackData, String> {
    let data_js_path = pack_dir.join("data.js");
    if !data_js_path.exists() {
        return Err(format!("所选目录缺少 data.js: {}", data_js_path.display()));
    }
    let data_src = fs::read_to_string(&data_js_path)
        .map_err(|e| format!("读取 data.js 失败: {}", e))?;

    let indoor_js_path = pack_dir.join("indoor-data.js");
    let indoor_src = if indoor_js_path.exists() {
        Some(
            fs::read_to_string(&indoor_js_path)
                .map_err(|e| format!("读取 indoor-data.js 失败: {}", e))?,
        )
    } else {
        None
    };

    parse_pack_from_sources(pack_dir, &data_src, indoor_src.as_deref())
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
                Ok(b) => match validate_remote_asset_bytes(clean_rel, &b) {
                    Ok(()) => {
                        if let Ok(mut slot) = preferred_slot().lock() {
                            *slot = Some(ep);
                        }
                        return Ok(b.to_vec());
                    }
                    Err(reason) => last_err = format!("{} 内容校验失败: {}", url, reason),
                },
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

async fn download_core_pack_to_temp_staging<F>(
    cache_dir: &Path,
    staging_dir: &Path,
    preferred_ref: Option<&str>,
    direct_only: bool,
    mut on_progress: F,
) -> Result<(String, Vec<String>), String>
where
    F: FnMut(DownloadProgress),
{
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

    write_file_atomic(&staging_dir.join("indoor-data.js"), &indoor_bytes)?;
    let mut staged_rel_files: Vec<String> = vec!["indoor-data.js".to_string()];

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

    // Download up to 4 files concurrently into the isolated staging directory so `cache_dir`
    // is never partially overwritten if any download or parse step fails.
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
        write_file_atomic(&staging_dir.join(safe), &bytes)?;
        staged_rel_files.push(rel.clone());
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

    let _ = cache_dir;
    Ok((active_ref, staged_rel_files))
}

async fn download_core_pack_internal<F>(
    cache_dir: &Path,
    preferred_ref: Option<&str>,
    direct_only: bool,
    on_progress: F,
) -> Result<PackSyncOutcome, String>
where
    F: FnMut(DownloadProgress),
{
    fs::create_dir_all(cache_dir).map_err(|e| format!("创建缓存目录失败: {}", e))?;
    cleanup_stale_staging_dirs(cache_dir);
    let stage_seq = ATOMIC_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let staging_dir = cache_dir.join(format!("{}{}", STAGING_DIR_PREFIX, stage_seq));
    fs::create_dir_all(&staging_dir).map_err(|e| format!("创建地图更新暂存目录失败: {}", e))?;
    let _staging_guard = StagingDirGuard(staging_dir.clone());

    let (active_ref, staged_rel_files) = download_core_pack_to_temp_staging(
        cache_dir,
        &staging_dir,
        preferred_ref,
        direct_only,
        on_progress,
    )
    .await?;

    let backup_dir = pack_backup_dir(cache_dir);
    let outcome = validate_and_commit_staged_pack(
        &staging_dir,
        cache_dir,
        &backup_dir,
        &staged_rel_files,
        &active_ref,
    )?;
    clear_staged_pack_update(cache_dir);
    Ok(outcome)
}

/// Silently downloads and validates a newer map pack into `pack-cache-staged/` without mutating
/// the active `cache_dir`. The user can then apply it on click from the top toolbar or automatically
/// on next app launch.
pub async fn stage_core_pack_update_for_ref<F>(
    cache_dir: &Path,
    active_pack_dir: Option<&Path>,
    target_ref: Option<&str>,
    on_progress: F,
) -> Result<PackStageOutcome, String>
where
    F: FnMut(DownloadProgress),
{
    fs::create_dir_all(cache_dir).map_err(|e| format!("创建缓存目录失败: {}", e))?;
    cleanup_stale_staging_dirs(cache_dir);
    let stage_seq = ATOMIC_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let temp_staging_dir = cache_dir.join(format!("{}{}", STAGING_DIR_PREFIX, stage_seq));
    fs::create_dir_all(&temp_staging_dir)
        .map_err(|e| format!("创建地图更新暂存目录失败: {}", e))?;
    let _staging_guard = StagingDirGuard(temp_staging_dir.clone());

    let (active_ref, staged_rel_files) = download_core_pack_to_temp_staging(
        cache_dir,
        &temp_staging_dir,
        target_ref,
        false,
        on_progress,
    )
    .await?;

    let staged_dir = pack_staged_dir(cache_dir);
    validate_and_persist_staged_pack(
        &temp_staging_dir,
        cache_dir,
        active_pack_dir,
        &staged_dir,
        &staged_rel_files,
        &active_ref,
    )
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
    let git_ref = read_installed_pack_ref(active_pack_dir)
        .unwrap_or_else(|| read_cached_pack_ref(cache_dir));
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
        fs::write(dir.join("assets").join("map.webp"), b"RIFF0000WEBP").unwrap();

        let err = parse_pack_from_dir(&dir).expect_err("0-marker pack must be rejected");
        assert!(err.contains("有效点位") || err.contains("点位"), "unexpected error: {}", err);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn extract_markers_data_decodes_columnar_iife_and_synthesizes_catalog_items() {
        let dir = std::env::temp_dir().join(format!(
            "sp_pack_loader_iife_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("assets")).unwrap();
        fs::write(dir.join("assets").join("map.webp"), b"RIFF0000WEBP").unwrap();

        let data_js = r##"
// Gucia Library v1.0.3+ columnar IIFE format
const REWARD_TEMPLATES = {};
const categories = [
  {"id":"chest","name":"宝箱","items":[{"id":"chest_safe","name":"保险箱","color":"#FFC107"}]},
  {"id":"collect","name":"收藏品","items":[{"id":"gather_paper","name":"纸页收藏品","color":"#4CAF50"},{"id":"collect_special","name":"特殊收藏品","color":"#4CAF50"}]}
];
const markersData = ((tables) => {
  const points = [];
  for (const [fields, columns, records] of tables) {
    for (const row of records) {
      const point = {};
      for (let i = 0; i < fields.length; i++) point[fields[i]] = row[columns[i]];
      points[row[0]] = point;
    }
  }
  return points;
})([
  [
    ["id","categoryId","itemId","name","pos","collected","note","title"],
    [5,2,3,1,4,6,7,8],
    [
      [2,"保险箱-临河区","chest","chest_safe",[1200.5,2400.25],"SF0403",false,"密码是：3842; 包含\")\"字符",null],
      [0,"特殊收藏品-桥前区","collect","collect_special",[2747.29,1947.44],"SC0201",false,"在黑帮赌场地下室","赌场的特制筹码"]
    ]
  ],
  [
    ["id","categoryId","itemId","name","region","title","pos","range","collected","catalog"],
    [4,5,8,9,7,3,6,2,10,1],
    [
      [1,{"order":20,"kind":"task","radius":12.8},[[1465.0,2300.0],[1491.0,2326.0]],"《市场咨询报告》","BK0701","collect",[1478.6,2313.3],"中心环塔","catalog_book","典籍馆藏-中心环塔",false],
      [3,{"order":1,"kind":"story","place":"滨河公园"},[[3335.0,3005.0],[3337.0,3007.0]],"天才与怪才","ST0301","collect",[3336.3,3005.9],"丰草区","catalog_story","街谈巷议-丰草区",false]
    ]
  ]
]);
const DEFAULT_REGIONS = [{"id":"r1","name":"临河区","points":[[0,0],[0,4000],[4000,4000],[4000,0]]}];
"##;
        fs::write(dir.join("data.js"), data_js).unwrap();
        let pack = parse_pack_from_dir(&dir).expect("IIFE columnar pack should parse cleanly");

        // Verify exact row[0] index reconstruction order: 0, 1, 2, 3
        let ids: Vec<&str> = pack.markers.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, vec!["SC0201", "BK0701", "SF0403", "ST0301"]);
        assert_eq!(pack.markers[2].passwords, vec!["3842"]);
        assert_eq!(pack.markers[0].title.as_deref(), Some("赌场的特制筹码"));
        assert_eq!(pack.markers[1].resolved_region, "中心环塔");
        assert!(pack.markers[1].range.is_some());

        // Verify catalog_book and catalog_story were synthesized into `collect` category
        let collect_cat = pack
            .categories
            .iter()
            .find(|c| c.id == "collect")
            .expect("collect category exists");
        let collect_item_ids: Vec<&str> = collect_cat.items.iter().map(|it| it.id.as_str()).collect();
        assert!(collect_item_ids.contains(&"collect_special"));
        assert!(collect_item_ids.contains(&"catalog_book"));
        assert!(collect_item_ids.contains(&"catalog_story"));
        let book_def = collect_cat.items.iter().find(|it| it.id == "catalog_book").unwrap();
        assert_eq!(book_def.name, "典籍馆藏");
        let story_def = collect_cat.items.iter().find(|it| it.id == "catalog_story").unwrap();
        assert_eq!(story_def.name, "街谈巷议");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn extract_markers_data_rejects_malformed_columnar_table() {
        let bad_mismatch = r#"const markersData = ((t) => t)([[["id","itemId"],[1],[[0,"A"]]]]);"#;
        let err = extract_markers_data(bad_mismatch).expect_err("fields/columns mismatch must fail");
        assert!(err.contains("长度不一致"), "unexpected err: {}", err);

        let bad_oob = r#"const markersData = ((t) => t)([[["id"],[5],[[0,"A"]]]]);"#;
        let err2 = extract_markers_data(bad_oob).expect_err("oob column index must fail");
        assert!(err2.contains("越界"), "unexpected err: {}", err2);
    }

    fn write_minimal_pack(dir: &Path, marker_id: &str, map_bytes: &[u8]) {
        fs::create_dir_all(dir.join("assets").join("floors")).unwrap();
        fs::write(dir.join("assets").join("map.webp"), map_bytes).unwrap();
        fs::write(
            dir.join("assets").join("floors").join("floor_1.webp"),
            b"RIFF0000WEBPFLR1",
        )
        .unwrap();
        let data_js = format!(
            r#"const REWARD_TEMPLATES = {{}};
const categories = [{{"id":"chest","name":"宝箱","items":[{{"id":"chest_safe","name":"保险箱"}}]}}];
const markersData = [{{"id":"{marker_id}","categoryId":"chest","itemId":"chest_safe","name":"保险箱-临河区","pos":[1000,2000]}}];
const DEFAULT_REGIONS = [{{"id":"r1","name":"临河区","points":[[0,0],[0,4000],[4000,4000],[4000,0]]}}];
"#
        );
        fs::write(dir.join("data.js"), data_js).unwrap();
        fs::write(
            dir.join("indoor-data.js"),
            r#"window.INDOOR = {"scenes":[{"id":"s1","name":"测试下水道","floors":[{"id":"f1","label":"地下一层","img":"./assets/floors/floor_1.webp","w":1024,"h":1024}],"entries":[]}]};"#,
        )
        .unwrap();
    }

    #[test]
    fn resolve_first_valid_pack_falls_back_past_corrupted_primary_and_returns_none_on_fresh() {
        let base = std::env::temp_dir().join(format!(
            "sp_pack_fallback_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&base);

        // Fresh install: no valid pack anywhere -> None
        let broken_dir = base.join("broken");
        let empty_dir = base.join("empty");
        let valid_backup = base.join("pack-cache-backup");
        assert!(resolve_first_valid_pack(&[
            broken_dir.clone(),
            empty_dir.clone(),
            valid_backup.clone()
        ])
        .is_none());

        // Broken primary (unparseable JS) + 0-marker secondary + valid backup -> recovers backup!
        fs::create_dir_all(broken_dir.join("assets")).unwrap();
        fs::write(broken_dir.join("assets").join("map.webp"), b"RIFF0000WEBPBRKN").unwrap();
        fs::write(broken_dir.join("data.js"), "const markersData = (broken;").unwrap();

        fs::create_dir_all(empty_dir.join("assets")).unwrap();
        fs::write(empty_dir.join("assets").join("map.webp"), b"RIFF0000WEBPEMPT").unwrap();
        fs::write(
            empty_dir.join("data.js"),
            "const categories = []; const markersData = []; const DEFAULT_REGIONS = [];",
        )
        .unwrap();

        write_minimal_pack(&valid_backup, "SF_FALLBACK", b"RIFF0000WEBPGOOD");

        let recovered = resolve_first_valid_pack(&[broken_dir, empty_dir, valid_backup.clone()])
            .expect("should skip broken/empty dirs and recover valid local backup");
        assert_eq!(recovered.markers.len(), 1);
        assert_eq!(recovered.markers[0].id, "SF_FALLBACK");
        assert_eq!(PathBuf::from(&recovered.pack_dir), valid_backup);

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn transactional_stage_commit_protects_existing_cache_on_error_and_snapshots_backup() {
        let base = std::env::temp_dir().join(format!(
            "sp_pack_txn_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&base);

        let cache_dir = base.join("pack-cache");
        let backup_dir = pack_backup_dir(&cache_dir);
        let bad_stage = base.join("stage_bad");
        let good_stage = base.join("stage_good");

        // 1. Seed existing working local cache (v1)
        write_minimal_pack(&cache_dir, "SF_V1", b"RIFF0000WEBPV1__");
        let v1_sha = "1111111111111111111111111111111111111111";
        write_file_atomic(&cache_dir.join(PACK_REF_FILE_NAME), v1_sha.as_bytes()).unwrap();

        // 2. Simulate broken upstream update (bad data.js + different map.webp) in staging
        fs::create_dir_all(bad_stage.join("assets").join("floors")).unwrap();
        fs::write(bad_stage.join("assets").join("map.webp"), b"RIFF0000WEBPBAD_").unwrap();
        fs::write(
            bad_stage.join("assets").join("floors").join("floor_1.webp"),
            b"RIFF0000WEBPBADF",
        )
        .unwrap();
        fs::write(bad_stage.join("data.js"), "const categories = []; const markersData = (unexpected;").unwrap();
        fs::write(bad_stage.join("indoor-data.js"), "window.INDOOR = {\"scenes\":[]};").unwrap();

        let bad_files = vec![
            "indoor-data.js".to_string(),
            "data.js".to_string(),
            "assets/map.webp".to_string(),
            "assets/floors/floor_1.webp".to_string(),
        ];
        let v2_sha = "2222222222222222222222222222222222222222";
        assert!(
            validate_and_commit_staged_pack(&bad_stage, &cache_dir, &backup_dir, &bad_files, v2_sha)
                .is_err(),
            "broken staged pack must fail validation"
        );

        // Existing cache must remain 100% intact (both data.js, map.webp, and .pack_ref)
        let still_v1 = parse_pack_from_dir(&cache_dir).expect("v1 cache must stay intact");
        assert_eq!(still_v1.markers[0].id, "SF_V1");
        assert_eq!(
            fs::read(cache_dir.join("assets").join("map.webp")).unwrap(),
            b"RIFF0000WEBPV1__"
        );
        assert_eq!(read_installed_pack_ref(&cache_dir).as_deref(), Some(v1_sha));

        // 3. Valid v2 staged update commits cleanly AND snapshots v1 into pack-cache-backup
        write_minimal_pack(&good_stage, "SF_V2", b"RIFF0000WEBPV2__");
        let outcome = validate_and_commit_staged_pack(
            &good_stage,
            &cache_dir,
            &backup_dir,
            &bad_files,
            v2_sha,
        )
        .expect("valid v2 staged pack should commit");
        assert_eq!(outcome.pack.markers[0].id, "SF_V2");
        assert_eq!(PathBuf::from(&outcome.pack.pack_dir), cache_dir);
        assert!(outcome.any_file_changed);
        assert!(outcome.map_images_changed);
        assert_eq!(read_installed_pack_ref(&cache_dir).as_deref(), Some(v2_sha));

        // Verify backup holds v1 and can recover if cache_dir is later corrupted externally
        fs::write(cache_dir.join("data.js"), "CORRUPTED_BY_DISK_ERROR").unwrap();
        let recovered = resolve_first_valid_pack(&[cache_dir.clone(), backup_dir.clone()])
            .expect("backup_dir must recover v1 when cache_dir is corrupted");
        assert_eq!(recovered.markers[0].id, "SF_V1");
        assert_eq!(read_installed_pack_ref(&backup_dir).as_deref(), Some(v1_sha));

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn persistent_staged_pack_keeps_active_cache_untouched_until_explicit_apply() {
        let base = std::env::temp_dir().join(format!(
            "sp_pack_staged_apply_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&base);

        let cache_dir = base.join("pack-cache");
        let staged_dir = pack_staged_dir(&cache_dir);
        let temp_dl = base.join("temp_dl");

        let v1_sha = "1111111111111111111111111111111111111111";
        let v2_sha = "2222222222222222222222222222222222222222";
        write_minimal_pack(&cache_dir, "SF_V1", b"RIFF0000WEBPV1__");
        write_file_atomic(&cache_dir.join(PACK_REF_FILE_NAME), v1_sha.as_bytes()).unwrap();

        write_minimal_pack(&temp_dl, "SF_V2", b"RIFF0000WEBPV2__");
        let rels = vec![
            "indoor-data.js".to_string(),
            "data.js".to_string(),
            "assets/map.webp".to_string(),
            "assets/floors/floor_1.webp".to_string(),
        ];

        // 1. Stage v2 silently -> active cache MUST stay on v1!
        let st = validate_and_persist_staged_pack(
            &temp_dl,
            &cache_dir,
            Some(&cache_dir),
            &staged_dir,
            &rels,
            v2_sha,
        )
        .expect("staging v2 should succeed");
        assert!(st.staged_ready);
        assert!(st.any_file_changed);
        assert!(st.map_images_changed);
        assert_eq!(st.total_markers, 1);
        assert_eq!(parse_pack_from_dir(&cache_dir).unwrap().markers[0].id, "SF_V1");
        assert_eq!(read_installed_pack_ref(&cache_dir).as_deref(), Some(v1_sha));

        // 2. find_valid_staged_pack_update discovers v2 ready to install
        let pending = find_valid_staged_pack_update(&cache_dir, Some(v1_sha))
            .expect("staged v2 should be detected");
        assert_eq!(pending.git_ref, v2_sha);
        assert_eq!(pending.total_markers, 1);

        // 3. Explicit apply commits v2 -> cache_dir, backs up v1 -> pack-cache-backup, removes staged dir
        let applied = apply_staged_pack_update(&cache_dir).expect("applying staged v2 should succeed");
        assert_eq!(applied.pack.markers[0].id, "SF_V2");
        assert_eq!(read_installed_pack_ref(&cache_dir).as_deref(), Some(v2_sha));
        assert!(!staged_dir.exists(), "staged dir must be cleaned up after apply");
        assert_eq!(
            parse_pack_from_dir(&pack_backup_dir(&cache_dir)).unwrap().markers[0].id,
            "SF_V1"
        );

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn extract_markers_data_ignores_comments_prefix_collisions_and_supports_crockford_iife() {
        // 1. Comments containing fake `const markersData` + prefix collision `const markersDataBackup`
        //    + Crockford-style `(function(tables) { ... }([...]))` + null cells + sparse row indices.
        let src_crockford = r##"
// Note: const markersData = [{"id":"FAKE_COMMENT"}];
/* Multi-line comment:
   const markersData = (broken;
*/
const markersDataBackup = [{"id":"FAKE_PREFIX"}];
const markersData = (function(tables) {
  const points = [];
  for (const [fields, columns, records] of tables) {
    for (const row of records) {
      const p = {};
      for (let i = 0; i < fields.length; i++) p[fields[i]] = row[columns[i]];
      points[row[0]] = p;
    }
  }
  return points;
}([
  [
    ["id","categoryId","itemId","name","pos","collected","note","rewards"],
    [1,2,3,4,5,6,7,8],
    [
      [10,"SC1101","collect","collect_special","特殊收藏品-哨区",[1340.9,3477.06],null,null,null],
      [2,"BK0301","collect","catalog_book","典籍馆藏-丰草区",[2994.0,2587.4],false,"备注含//和/*不截断*/",null]
    ]
  ]
]));
"##;
        let recs = extract_markers_data(src_crockford)
            .expect("Crockford IIFE with comments & prefix collision must parse");
        assert_eq!(recs.len(), 2);
        assert_eq!(recs[0].id, "BK0301");
        assert_eq!(recs[0].note.as_deref(), Some("备注含//和/*不截断*/"));
        assert_eq!(recs[1].id, "SC1101");
        assert!(!recs[1].collected);
        assert!(recs[1].rewards.is_empty());

        // 2. Double-parenthesized arrow IIFE `(((tables) => { ... })([...]))`
        let src_double_paren = r#"
const markersData = /* inline */ (((tables) => { return tables; })([
  [
    ["id","itemId","pos"],
    [1,2,3],
    [[0,"ST0301","catalog_story",[3336.3,3005.9]]]
  ]
]));
"#;
        let recs2 = extract_markers_data(src_double_paren)
            .expect("double-parenthesized arrow IIFE must parse");
        assert_eq!(recs2.len(), 1);
        assert_eq!(recs2[0].id, "ST0301");
        assert_eq!(recs2[0].item_id, "catalog_story");

        // 3. `extract_js_assigned_json` ignores commented fake declarations & prefix collisions
        let cat_src = r#"
// const categories = [{"id":"fake"}];
const categoriesBackup = [{"id":"fake2"}];
const categories = /* comment */ ([{"id":"collect","name":"收藏品","items":[]}]);
"#;
        let cat_json = extract_js_assigned_json(cat_src, "const categories")
            .expect("should locate real categories assignment");
        let parsed: Vec<CategoryDef> = serde_json::from_str(cat_json).unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].id, "collect");
    }

    #[test]
    fn validate_remote_and_local_assets_reject_empty_and_html_spoofed_files() {
        // Remote mirror validation
        assert!(validate_remote_asset_bytes("assets/map.webp", b"RIFF\x24\x00\x00\x00WEBP1234").is_ok());
        assert!(validate_remote_asset_bytes("assets/map.webp", b"").is_err());
        assert!(validate_remote_asset_bytes("assets/map.webp", b"<!DOCTYPE html><html>502 Bad Gateway</html>").is_err());
        assert!(validate_remote_asset_bytes("assets/floors/f1.webp", b"<html>blocked</html>").is_err());
        assert!(validate_remote_asset_bytes("assets/a.png", b"\x89PNG\r\n\x1a\n1234").is_ok());
        assert!(validate_remote_asset_bytes("assets/a.png", b"not a png").is_err());
        assert!(validate_remote_asset_bytes("assets/a.jpg", b"\xFF\xD8\xFF\xE01234").is_ok());
        assert!(validate_remote_asset_bytes("data.js", b"const categories=[]; const markersData=[];").is_ok());
        assert!(validate_remote_asset_bytes("data.js", b"<!DOCTYPE html><html>error</html>").is_err());
        assert!(validate_remote_asset_bytes("indoor-data.js", b"window.INDOOR = {};").is_ok());
        assert!(validate_remote_asset_bytes("indoor-data.js", b"<html>404</html>").is_err());

        // Local pack fallback skips 0-byte, HTML, UTF-8 BOM HTML, plain-text 502, and truncated map.webp
        let base = std::env::temp_dir().join(format!(
            "sp_pack_html_img_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&base);
        let empty_img_dir = base.join("empty_map");
        let html_img_dir = base.join("html_map");
        let bom_html_dir = base.join("bom_html_map");
        let text_502_dir = base.join("text_502_map");
        let truncated_dir = base.join("truncated_map");
        let good_backup = base.join("backup");

        write_minimal_pack(&empty_img_dir, "SF_EMPTY_MAP", b"");
        write_minimal_pack(&html_img_dir, "SF_HTML_MAP", b"<!DOCTYPE html><html>502</html>");
        write_minimal_pack(
            &bom_html_dir,
            "SF_BOM_HTML",
            b"\xEF\xBB\xBF<!DOCTYPE html><html>502</html>",
        );
        write_minimal_pack(&text_502_dir, "SF_TEXT_502", b"502 Bad Gateway");
        write_minimal_pack(&truncated_dir, "SF_TRUNC", b"RIFF");
        write_minimal_pack(&good_backup, "SF_GOOD_BACKUP", b"RIFF0000WEBPGOOD");

        assert!(parse_pack_from_dir(&empty_img_dir).is_err());
        assert!(parse_pack_from_dir(&html_img_dir).is_err());
        assert!(parse_pack_from_dir(&bom_html_dir).is_err());
        assert!(parse_pack_from_dir(&text_502_dir).is_err());
        assert!(parse_pack_from_dir(&truncated_dir).is_err());

        let recovered = resolve_first_valid_pack(&[
            empty_img_dir.clone(),
            html_img_dir.clone(),
            bom_html_dir.clone(),
            text_502_dir.clone(),
            truncated_dir.clone(),
            good_backup.clone(),
        ])
        .expect("fallback chain must skip 0-byte, HTML/BOM-HTML, 502 text, and truncated map.webp dirs");
        assert_eq!(recovered.markers[0].id, "SF_GOOD_BACKUP");

        // Staging validation rejects HTML-spoofed floor image without touching cache
        let html_floor_stage = base.join("html_floor_stage");
        write_minimal_pack(&html_floor_stage, "SF_BAD_FLOOR", b"RIFF0000WEBPMAP_");
        fs::write(
            html_floor_stage.join("assets").join("floors").join("floor_1.webp"),
            b"\xEF\xBB\xBF<html>502 Bad Gateway</html>",
        )
        .unwrap();
        assert!(validate_staged_pack_dir(&html_floor_stage).is_err());

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn staging_from_non_cache_active_dir_always_persists_staged_dir_even_when_cache_matches() {
        // Regression test: when running from bundled `pack-data` (v1) while `cache_dir` already
        // contains v2 bytes, staging v2 MUST still write `pack-cache-staged/` (`staged_ready=true`)
        // so clicking "Apply Map Update" succeeds instead of failing with missing staged dir.
        let base = std::env::temp_dir().join(format!(
            "sp_pack_non_cache_stage_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&base);

        let bundled_dir = base.join("pack-data");
        let cache_dir = base.join("pack-cache");
        let staged_dir = pack_staged_dir(&cache_dir);
        let temp_dl = base.join("temp_dl");

        let v1_sha = "1111111111111111111111111111111111111111";
        let v2_sha = "2222222222222222222222222222222222222222";
        write_minimal_pack(&bundled_dir, "SF_V1", b"RIFF0000WEBPV1__");
        write_file_atomic(&bundled_dir.join(PACK_REF_FILE_NAME), v1_sha.as_bytes()).unwrap();
        write_minimal_pack(&cache_dir, "SF_V2", b"RIFF0000WEBPV2__");
        write_minimal_pack(&temp_dl, "SF_V2", b"RIFF0000WEBPV2__");

        let rels = vec![
            "indoor-data.js".to_string(),
            "data.js".to_string(),
            "assets/map.webp".to_string(),
            "assets/floors/floor_1.webp".to_string(),
        ];

        let st = validate_and_persist_staged_pack(
            &temp_dl,
            &cache_dir,
            Some(&bundled_dir),
            &staged_dir,
            &rels,
            v2_sha,
        )
        .expect("staging v2 while running from bundled v1 must succeed");
        assert!(st.staged_ready, "staged dir must be persisted when active != cache");
        assert!(st.any_file_changed);
        assert!(staged_dir.join(STAGED_META_FILE_NAME).is_file());

        let applied = apply_staged_pack_update(&cache_dir)
            .expect("applying persisted staged pack must succeed");
        assert_eq!(applied.pack.markers[0].id, "SF_V2");
        assert!(!staged_dir.exists());

        // Now active == cache_dir and bytes match -> upToDate (`staged_ready=false`, no staged dir)
        let st_same = validate_and_persist_staged_pack(
            &temp_dl,
            &cache_dir,
            Some(&cache_dir),
            &staged_dir,
            &rels,
            v2_sha,
        )
        .expect("idempotent check against cache_dir must succeed");
        assert!(!st_same.staged_ready);
        assert!(!st_same.any_file_changed);
        assert!(!staged_dir.exists());

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn corrupted_cache_with_matching_ref_repairs_via_staged_and_backup_cleans_stale_ref() {
        let base = std::env::temp_dir().join(format!(
            "sp_pack_repair_and_ref_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&base);

        let cache_dir = base.join("pack-cache");
        let staged_dir = pack_staged_dir(&cache_dir);
        let backup_dir = pack_backup_dir(&cache_dir);
        let temp_dl = base.join("temp_dl");

        let v1_sha = "1111111111111111111111111111111111111111";
        let v2_sha = "2222222222222222222222222222222222222222";
        write_minimal_pack(&cache_dir, "SF_V1", b"RIFF0000WEBPV1__");
        write_file_atomic(&cache_dir.join(PACK_REF_FILE_NAME), v1_sha.as_bytes()).unwrap();
        snapshot_valid_pack_backup(&cache_dir, &backup_dir).unwrap();
        assert_eq!(read_installed_pack_ref(&backup_dir).as_deref(), Some(v1_sha));

        // Remove .pack_ref from cache_dir and re-snapshot -> stale backup .pack_ref must be removed!
        let _ = fs::remove_file(cache_dir.join(PACK_REF_FILE_NAME));
        snapshot_valid_pack_backup(&cache_dir, &backup_dir).unwrap();
        assert!(read_installed_pack_ref(&backup_dir).is_none());

        // Stage valid v2, then corrupt cache_dir/data.js while setting cache_dir/.pack_ref = v2_sha
        write_minimal_pack(&temp_dl, "SF_V2", b"RIFF0000WEBPV2__");
        let rels = vec![
            "indoor-data.js".to_string(),
            "data.js".to_string(),
            "assets/map.webp".to_string(),
            "assets/floors/floor_1.webp".to_string(),
        ];
        validate_and_persist_staged_pack(
            &temp_dl,
            &cache_dir,
            Some(&cache_dir),
            &staged_dir,
            &rels,
            v2_sha,
        )
        .unwrap();

        fs::write(cache_dir.join("data.js"), "CORRUPTED_DATA").unwrap();
        write_file_atomic(&cache_dir.join(PACK_REF_FILE_NAME), v2_sha.as_bytes()).unwrap();

        // Startup logic: because cache_dir is unhealthy, pass `None` as current_ref so staged v2 repairs it!
        let cache_healthy = parse_pack_from_dir(&cache_dir)
            .map(|p| p.total_markers > 0)
            .unwrap_or(false);
        assert!(!cache_healthy);
        let cur_ref = if cache_healthy {
            read_installed_pack_ref(&cache_dir)
        } else {
            None
        };
        assert!(find_valid_staged_pack_update(&cache_dir, cur_ref.as_deref()).is_some());
        let repaired = apply_staged_pack_update(&cache_dir).expect("staged v2 must repair broken cache");
        assert_eq!(repaired.pack.markers[0].id, "SF_V2");
        assert_eq!(parse_pack_from_dir(&cache_dir).unwrap().markers[0].id, "SF_V2");

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn find_valid_staged_pack_update_cleans_corrupted_or_obsolete_staged_dirs() {
        let base = std::env::temp_dir().join(format!(
            "sp_pack_staged_cleanup_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&base);
        let cache_dir = base.join("pack-cache");
        let staged_dir = pack_staged_dir(&cache_dir);
        let sha = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

        // 1. Missing meta json -> cleaned
        fs::create_dir_all(&staged_dir).unwrap();
        assert!(find_valid_staged_pack_update(&cache_dir, None).is_none());
        assert!(!staged_dir.exists());

        // 2. Corrupt meta json -> cleaned
        fs::create_dir_all(&staged_dir).unwrap();
        fs::write(staged_dir.join(STAGED_META_FILE_NAME), "{not json").unwrap();
        assert!(find_valid_staged_pack_update(&cache_dir, None).is_none());
        assert!(!staged_dir.exists());

        // 3. Valid meta json but missing floor image -> cleaned
        write_minimal_pack(&staged_dir, "SF_S1", b"RIFF0000WEBPS1__");
        let _ = fs::remove_file(staged_dir.join("assets").join("floors").join("floor_1.webp"));
        let meta = StagedPackMeta {
            git_ref: sha.to_string(),
            total_markers: 1,
            map_images_changed: false,
            staged_files: vec!["data.js".to_string()],
        };
        fs::write(
            staged_dir.join(STAGED_META_FILE_NAME),
            serde_json::to_vec(&meta).unwrap(),
        )
        .unwrap();
        assert!(find_valid_staged_pack_update(&cache_dir, None).is_none());
        assert!(!staged_dir.exists());

        // 4. Fully valid staged pack whose sha matches current_ref -> cleaned as obsolete
        write_minimal_pack(&staged_dir, "SF_S2", b"RIFF0000WEBPS2__");
        fs::write(
            staged_dir.join(STAGED_META_FILE_NAME),
            serde_json::to_vec(&meta).unwrap(),
        )
        .unwrap();
        assert!(find_valid_staged_pack_update(&cache_dir, Some(sha)).is_none());
        assert!(!staged_dir.exists());

        // 5. clear_staged_pack_update is safe when directory does not exist
        clear_staged_pack_update(&cache_dir);
        assert!(!staged_dir.exists());

        let _ = fs::remove_dir_all(&base);
    }
}
