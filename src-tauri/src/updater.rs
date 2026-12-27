use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::task::JoinSet;

/// Fresh, low-latency manifest endpoints (China-direct raw proxies + direct GitHub raw)
/// with 0–5 minute freshness so newly published releases are detected immediately on first launch.
pub const UPDATE_MANIFEST_FRESH_URLS: &[&str] = &[
    "https://gh-proxy.com/https://raw.githubusercontent.com/XinLinYu/silver-palace-map-companion/main/update.json",
    "https://hk.gh-proxy.com/https://raw.githubusercontent.com/XinLinYu/silver-palace-map-companion/main/update.json",
    "https://v6.gh-proxy.com/https://raw.githubusercontent.com/XinLinYu/silver-palace-map-companion/main/update.json",
    "https://raw.githubusercontent.com/XinLinYu/silver-palace-map-companion/main/update.json",
];

/// jsDelivr package metadata API (5-minute TTL, China-direct) used to discover the latest git tag
/// and fetch its immutable `@v<tag>/update.json` without 12-hour `@main` branch staleness.
const JSDELIVR_TAGS_API_URL: &str =
    "https://data.jsdelivr.com/v1/packages/gh/XinLinYu/silver-palace-map-companion";
const JSDELIVR_TAG_MANIFEST_BASES: &[&str] = &[
    "https://gcore.jsdelivr.net/gh/XinLinYu/silver-palace-map-companion@",
    "https://cdn.jsdelivr.net/gh/XinLinYu/silver-palace-map-companion@",
];

/// Stale-prone `@main` jsDelivr CDN mirrors (12h edge cache). Kept strictly as a last-resort
/// fallback: a cached `@main` response can never preempt in-flight fresh sources.
pub const UPDATE_MANIFEST_URLS: &[&str] = &[
    "https://cdn.jsdelivr.net/gh/XinLinYu/silver-palace-map-companion@main/update.json",
    "https://gcore.jsdelivr.net/gh/XinLinYu/silver-palace-map-companion@main/update.json",
    "https://testingcf.jsdelivr.net/gh/XinLinYu/silver-palace-map-companion@main/update.json",
    "https://fastly.jsdelivr.net/gh/XinLinYu/silver-palace-map-companion@main/update.json",
];

/// Built-in domestic GitHub Release acceleration proxies (can also be overridden/extended dynamically
/// from `update.json` via `mirrorUrls` and `proxyPrefixes` without requiring a client patch).
pub const DEFAULT_RELEASE_PROXY_PREFIXES: &[&str] = &[
    "https://gh-proxy.com/",
    "https://hk.gh-proxy.com/",
    "https://v6.gh-proxy.com/",
    "https://ghfast.top/",
];

pub const CURRENT_APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// CLI flag passed by the replacement script when falling back to relaunching the previous
/// executable after a failed swap, preventing an infinite startup update loop.
pub const SKIP_STARTUP_UPDATE_ARG: &str = "--skip-startup-update";

const APPLY_LOCK_FILE_NAME: &str = "apply_in_progress.lock";
const APPLY_LOCK_TTL_SECS: u64 = 12;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StagedUpdateMeta {
    pub version: String,
    #[serde(default)]
    pub sha256: String,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub pub_date: String,
}

#[derive(Debug, Clone)]
pub struct PendingStagedUpdate {
    pub version: String,
    pub exe_path: PathBuf,
    pub meta_path: Option<PathBuf>,
    pub meta: Option<StagedUpdateMeta>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartupUpdateOutcome {
    /// No verified newer staged update exists; continue normal startup.
    NonePending,
    /// Another instance recently spawned the replacement script; exit cleanly without duplicating it.
    AlreadyInProgress,
    /// Verified newer staged update found and replacement script spawned; caller should exit immediately.
    AppliedAndExiting,
    /// Newer update exists, but target exe folder is not writable or launching the swapper failed;
    /// continue normal startup so the app is never bricked.
    SkippedNotApplicable,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateManifest {
    pub version: String,
    #[serde(default)]
    pub pub_date: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub asset_name: String,
    #[serde(default)]
    pub sha256: String,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub github_url: String,
    #[serde(default)]
    pub mirror_urls: Vec<String>,
    #[serde(default)]
    pub proxy_prefixes: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateStatusPayload {
    /// `idle` | `checking` | `upToDate` | `downloading` | `ready` | `error`
    pub state: String,
    pub current_version: String,
    pub latest_version: Option<String>,
    pub notes: Option<String>,
    pub pub_date: Option<String>,
    pub progress_pct: u8,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub error: Option<String>,
    pub staged_path: Option<String>,
    pub checked_at_ms: Option<u64>,
}

impl UpdateStatusPayload {
    pub fn idle() -> Self {
        Self {
            state: "idle".to_string(),
            current_version: CURRENT_APP_VERSION.to_string(),
            latest_version: None,
            notes: None,
            pub_date: None,
            progress_pct: 0,
            downloaded_bytes: 0,
            total_bytes: 0,
            error: None,
            staged_path: None,
            checked_at_ms: None,
        }
    }
}

/// Parses a `v1.2.3` / `1.2.3-beta.1` semantic version string into `(major, minor, patch)`.
pub fn parse_semver_triplet(raw: &str) -> Option<(u64, u64, u64)> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    let core = trimmed.split(['-', '+']).next()?.trim();
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

/// Returns `true` strictly when `remote` is a newer semantic version than `current`.
pub fn is_newer_version(remote: &str, current: &str) -> bool {
    match (parse_semver_triplet(remote), parse_semver_triplet(current)) {
        (Some(r), Some(c)) => r > c,
        _ => false,
    }
}

/// Computes lowercase hex SHA-256 of a byte slice.
pub fn sha256_hex_bytes(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    let digest = hasher.finalize();
    hex_encode(&digest)
}

/// Computes lowercase hex SHA-256 of a file on disk using streaming chunks.
pub fn sha256_hex_file(path: &Path) -> Result<String, String> {
    use std::io::Read;
    let mut file = fs::File::open(path).map_err(|e| format!("打开校验文件失败: {}", e))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 65536];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| format!("读取校验文件失败: {}", e))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex_encode(&hasher.finalize()))
}

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

/// Validates that a staged executable has a valid Windows PE (`MZ`) header and matches the
/// manifest SHA-256 (when provided).
pub fn verify_staged_executable(path: &Path, expected_sha256: &str) -> Result<(), String> {
    use std::io::Read;
    let meta = fs::metadata(path).map_err(|e| format!("更新包元数据不可用: {}", e))?;
    if meta.len() < 1024 * 64 {
        return Err("下载的更新文件体积异常（可能被拦截为错误页面）".to_string());
    }
    let mut head = [0u8; 2];
    {
        let mut f = fs::File::open(path).map_err(|e| format!("打开更新文件失败: {}", e))?;
        f.read_exact(&mut head)
            .map_err(|e| format!("读取更新文件头失败: {}", e))?;
    }
    if head != *b"MZ" {
        return Err("更新文件格式无效（非 Windows 可执行程序）".to_string());
    }

    let expected = expected_sha256.trim().to_ascii_lowercase();
    if !expected.is_empty() {
        let actual = sha256_hex_file(path)?;
        if actual != expected {
            return Err(format!(
                "更新文件校验失败（SHA-256 不一致），已自动丢弃以确保安全"
            ));
        }
    }
    Ok(())
}

/// Builds deduplicated domestic-first candidate download URLs from a manifest.
pub fn build_download_candidates(manifest: &UpdateManifest) -> Vec<String> {
    let mut urls: Vec<String> = Vec::new();
    let mut push_unique = |u: String| {
        let trimmed = u.trim().to_string();
        if (trimmed.starts_with("https://") || trimmed.starts_with("http://"))
            && !urls.iter().any(|x| x == &trimmed)
        {
            urls.push(trimmed);
        }
    };

    // 1. Explicit domestic mirrors provided in update.json
    for m in &manifest.mirror_urls {
        push_unique(m.clone());
    }

    let gh = manifest.github_url.trim();
    if !gh.is_empty() {
        // 2. Dynamic proxy prefixes from update.json
        for p in &manifest.proxy_prefixes {
            let clean = p.trim();
            if clean.starts_with("https://") || clean.starts_with("http://") {
                let sep = if clean.ends_with('/') { "" } else { "/" };
                push_unique(format!("{}{}{}", clean, sep, gh));
            }
        }
        // 3. Built-in domestic GitHub Release acceleration proxies
        for &p in DEFAULT_RELEASE_PROXY_PREFIXES {
            push_unique(format!("{}{}", p, gh));
        }
        // 4. Direct upstream GitHub Release fallback
        push_unique(gh.to_string());
    }

    urls
}

pub(crate) fn build_dual_http_clients(
    connect_secs: u64,
    total_secs: u64,
) -> Result<(reqwest::Client, reqwest::Client), String> {
    let ua = format!("SilverPalaceMapCompanion/{}", CURRENT_APP_VERSION);
    let direct = reqwest::Client::builder()
        .no_proxy()
        .connect_timeout(Duration::from_secs(connect_secs))
        .timeout(Duration::from_secs(total_secs))
        .user_agent(&ua)
        .build()
        .map_err(|e| format!("创建直连客户端失败: {}", e))?;

    let system = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(connect_secs))
        .timeout(Duration::from_secs(total_secs))
        .user_agent(&ua)
        .build()
        .map_err(|e| format!("创建系统代理客户端失败: {}", e))?;

    Ok((direct, system))
}

#[derive(Debug, Clone)]
struct ManifestProbeHit {
    manifest: UpdateManifest,
    is_fresh: bool,
}

fn pick_higher_manifest(
    current_best: Option<UpdateManifest>,
    candidate: UpdateManifest,
) -> UpdateManifest {
    match current_best {
        None => candidate,
        Some(best) => {
            let cand_ver = parse_semver_triplet(&candidate.version);
            let best_ver = parse_semver_triplet(&best.version);
            if cand_ver > best_ver {
                candidate
            } else {
                best
            }
        }
    }
}

/// Parses `data.jsdelivr.com/v1/packages/gh/...` JSON and returns the highest semver version tag.
pub fn parse_jsdelivr_latest_version_tag(body: &str) -> Option<String> {
    let val: serde_json::Value = serde_json::from_str(body).ok()?;
    let versions = val.get("versions")?.as_array()?;
    let mut best: Option<((u64, u64, u64), String)> = None;
    for entry in versions {
        let Some(ver_str) = entry.get("version").and_then(|v| v.as_str()) else {
            continue;
        };
        let Some(triplet) = parse_semver_triplet(ver_str) else {
            continue;
        };
        let replace = best.as_ref().map(|(b, _)| triplet > *b).unwrap_or(true);
        if replace {
            let trimmed = ver_str.trim();
            let tag = if trimmed.starts_with('v') || trimmed.starts_with('V') {
                trimmed.to_string()
            } else {
                format!("v{}", trimmed)
            };
            best = Some((triplet, tag));
        }
    }
    best.map(|(_, tag)| tag)
}

async fn fetch_manifest_url(client: &reqwest::Client, url: &str) -> Option<UpdateManifest> {
    let resp = tokio::time::timeout(
        Duration::from_secs(6),
        client
            .get(url)
            .header("Cache-Control", "no-cache")
            .header("Pragma", "no-cache")
            .send(),
    )
    .await
    .ok()?
    .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let text = tokio::time::timeout(Duration::from_secs(4), resp.text())
        .await
        .ok()?
        .ok()?;
    let parsed = serde_json::from_str::<UpdateManifest>(&text).ok()?;
    parse_semver_triplet(&parsed.version)?;
    Some(parsed)
}

async fn fetch_tag_pinned_jsdelivr_manifest(client: &reqwest::Client) -> Option<UpdateManifest> {
    let resp = tokio::time::timeout(
        Duration::from_secs(5),
        client
            .get(JSDELIVR_TAGS_API_URL)
            .header("Cache-Control", "no-cache")
            .send(),
    )
    .await
    .ok()?
    .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let body = tokio::time::timeout(Duration::from_secs(4), resp.text())
        .await
        .ok()?
        .ok()?;
    let tag = parse_jsdelivr_latest_version_tag(&body)?;
    for &base in JSDELIVR_TAG_MANIFEST_BASES {
        let url = format!("{}{}/update.json", base, tag);
        if let Some(manifest) = fetch_manifest_url(client, &url).await {
            return Some(manifest);
        }
    }
    None
}

async fn collect_best_manifest(
    mut set: JoinSet<Option<ManifestProbeHit>>,
    current_version: &str,
    fresh_newer_settle: Duration,
    fresh_uptodate_settle: Duration,
    cdn_newer_settle: Duration,
    cdn_fallback_wait: Duration,
) -> Result<UpdateManifest, String> {
    let mut best: Option<UpdateManifest> = None;
    let mut fresh_hit = false;
    let mut settle_deadline: Option<tokio::time::Instant> = None;

    let clamp_deadline =
        |cur: Option<tokio::time::Instant>, candidate: tokio::time::Instant| -> Option<tokio::time::Instant> {
            Some(match cur {
                Some(existing) => existing.min(candidate),
                None => candidate,
            })
        };

    loop {
        let next_res = match settle_deadline {
            Some(dl) => {
                tokio::select! {
                    biased;
                    res = set.join_next() => res,
                    _ = tokio::time::sleep_until(dl) => break,
                }
            }
            None => set.join_next().await,
        };

        let Some(res) = next_res else {
            break;
        };

        if let Ok(Some(hit)) = res {
            let now = tokio::time::Instant::now();
            best = Some(pick_higher_manifest(best, hit.manifest));
            if hit.is_fresh {
                fresh_hit = true;
            }
            let best_is_newer = best
                .as_ref()
                .map(|m| is_newer_version(&m.version, current_version))
                .unwrap_or(false);

            if fresh_hit && best_is_newer {
                settle_deadline = clamp_deadline(settle_deadline, now + fresh_newer_settle);
            } else if fresh_hit {
                settle_deadline = clamp_deadline(settle_deadline, now + fresh_uptodate_settle);
            } else if best_is_newer {
                settle_deadline = clamp_deadline(settle_deadline, now + cdn_newer_settle);
            } else {
                // Stale-prone `@main` CDN mirror returned <= current version: NEVER abort fresh
                // sources early; only arm a generous fallback deadline in case all fresh nodes fail.
                settle_deadline = clamp_deadline(settle_deadline, now + cdn_fallback_wait);
            }
        }
    }

    set.abort_all();
    best.ok_or_else(|| "暂时无法连接更新服务，请稍后重试".to_string())
}

/// Concurrently probes China-direct fresh raw proxies, direct GitHub raw, tag-pinned immutable
/// jsDelivr, and `@main` CDN fallbacks (both direct & system proxy), always selecting the highest
/// semantic version and never allowing a stale 12h CDN edge cache to preempt fresh sources.
pub async fn fetch_latest_manifest() -> Result<UpdateManifest, String> {
    let (direct, system) = build_dual_http_clients(5, 10)?;
    let mut set: JoinSet<Option<ManifestProbeHit>> = JoinSet::new();

    // 1. Fresh sources: China-direct GitHub raw proxies + direct raw.githubusercontent.com
    for &base_url in UPDATE_MANIFEST_FRESH_URLS {
        for client in [direct.clone(), system.clone()] {
            let u = base_url.to_string();
            set.spawn(async move {
                fetch_manifest_url(&client, &u)
                    .await
                    .map(|manifest| ManifestProbeHit {
                        manifest,
                        is_fresh: true,
                    })
            });
        }
    }

    // 2. Fresh China-direct tag-pinned jsDelivr (`data.jsdelivr.com` -> `@v<latest>/update.json`)
    for client in [direct.clone(), system.clone()] {
        set.spawn(async move {
            fetch_tag_pinned_jsdelivr_manifest(&client)
                .await
                .map(|manifest| ManifestProbeHit {
                    manifest,
                    is_fresh: true,
                })
        });
    }

    // 3. Stale-prone `@main` jsDelivr mirrors kept purely as last-resort fallback
    for &base_url in UPDATE_MANIFEST_URLS {
        for client in [direct.clone(), system.clone()] {
            let u = base_url.to_string();
            set.spawn(async move {
                fetch_manifest_url(&client, &u)
                    .await
                    .map(|manifest| ManifestProbeHit {
                        manifest,
                        is_fresh: false,
                    })
            });
        }
    }

    collect_best_manifest(
        set,
        CURRENT_APP_VERSION,
        Duration::from_millis(250),
        Duration::from_millis(400),
        Duration::from_millis(650),
        Duration::from_millis(5500),
    )
    .await
}

pub fn updates_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("updates")
}

fn safe_version_stem(version: &str) -> String {
    version
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '.' || *c == '-' || *c == '_')
        .collect()
}

pub fn staged_exe_path(data_dir: &Path, version: &str) -> PathBuf {
    updates_dir(data_dir).join(format!("pending_{}.exe", safe_version_stem(version)))
}

pub fn staged_meta_path(data_dir: &Path, version: &str) -> PathBuf {
    updates_dir(data_dir).join(format!("pending_{}.json", safe_version_stem(version)))
}

fn apply_lock_path(data_dir: &Path) -> PathBuf {
    updates_dir(data_dir).join(APPLY_LOCK_FILE_NAME)
}

fn extract_pending_version<'a>(file_name: &'a str, suffix: &str) -> Option<&'a str> {
    if file_name.len() <= "pending_".len() + suffix.len() {
        return None;
    }
    let prefix = file_name.get(.."pending_".len())?;
    let tail = file_name.get(file_name.len() - suffix.len()..)?;
    if !prefix.eq_ignore_ascii_case("pending_") || !tail.eq_ignore_ascii_case(suffix) {
        return None;
    }
    file_name.get("pending_".len()..file_name.len() - suffix.len())
}

fn write_staged_meta(data_dir: &Path, manifest: &UpdateManifest, final_size: u64) {
    let dir = updates_dir(data_dir);
    let _ = fs::create_dir_all(&dir);
    let meta = StagedUpdateMeta {
        version: manifest.version.clone(),
        sha256: manifest.sha256.trim().to_ascii_lowercase(),
        size: final_size,
        notes: manifest.notes.clone(),
        pub_date: manifest.pub_date.clone(),
    };
    if let Ok(json) = serde_json::to_vec_pretty(&meta) {
        let meta_path = staged_meta_path(data_dir, &manifest.version);
        let tmp_path = meta_path.with_extension("json.tmp");
        if fs::write(&tmp_path, &json).is_ok() {
            if fs::rename(&tmp_path, &meta_path).is_err() {
                let _ = fs::remove_file(&meta_path);
                let _ = fs::rename(&tmp_path, &meta_path);
            }
        } else {
            let _ = fs::write(&meta_path, &json);
        }
    }
}

fn prune_older_staged_updates(data_dir: &Path, keep_version: &str) {
    let dir = updates_dir(data_dir);
    let Some(new_triplet) = parse_semver_triplet(keep_version) else {
        return;
    };
    if let Ok(entries) = fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            let Some(name) = p.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            let ver = extract_pending_version(name, ".exe")
                .or_else(|| extract_pending_version(name, ".json"));
            if let Some(v) = ver {
                if let Some(t) = parse_semver_triplet(v) {
                    if t < new_triplet {
                        let _ = fs::remove_file(&p);
                    }
                }
            }
        }
    }
}

/// Scans `data_dir/updates/` for the highest-semver `pending_<ver>.exe` strictly newer than
/// `current_version`, re-verifying PE header, size, and sidecar SHA-256 (when present).
/// Corrupted staged files are removed automatically so they never block startup.
pub fn find_pending_staged_update(
    data_dir: &Path,
    current_version: &str,
) -> Option<PendingStagedUpdate> {
    let dir = updates_dir(data_dir);
    let entries = fs::read_dir(&dir).ok()?;
    let mut candidates: Vec<((u64, u64, u64), String, PathBuf)> = Vec::new();

    for entry in entries.flatten() {
        let p = entry.path();
        if !p.is_file() {
            continue;
        }
        let Some(name) = p.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        let Some(ver) = extract_pending_version(name, ".exe") else {
            continue;
        };
        let Some(triplet) = parse_semver_triplet(ver) else {
            continue;
        };
        if !is_newer_version(ver, current_version) {
            continue;
        }
        candidates.push((triplet, ver.to_string(), p));
    }

    candidates.sort_by(|a, b| b.0.cmp(&a.0));

    for (triplet, version, exe_path) in candidates {
        let meta_candidate = exe_path.with_extension("json");
        let meta = if meta_candidate.is_file() {
            fs::read_to_string(&meta_candidate)
                .ok()
                .and_then(|raw| serde_json::from_str::<StagedUpdateMeta>(&raw).ok())
                .filter(|m| parse_semver_triplet(&m.version) == Some(triplet))
        } else {
            None
        };
        let expected_sha = meta
            .as_ref()
            .map(|m| m.sha256.as_str())
            .unwrap_or("");

        if verify_staged_executable(&exe_path, expected_sha).is_ok() {
            let meta_path = meta_candidate.is_file().then_some(meta_candidate);
            return Some(PendingStagedUpdate {
                version,
                exe_path,
                meta_path,
                meta,
            });
        }

        // Remove corrupted / tampered / SHA-mismatched staged update cleanly.
        let _ = fs::remove_file(&exe_path);
        if meta_candidate.is_file() {
            let _ = fs::remove_file(&meta_candidate);
        }
    }

    None
}

/// Converts a verified local `PendingStagedUpdate` into a ready `UpdateStatusPayload` (used when
/// startup auto-apply was skipped, e.g. read-only directory or fallback relaunch).
pub fn pending_update_to_status(pending: &PendingStagedUpdate) -> UpdateStatusPayload {
    let size = fs::metadata(&pending.exe_path)
        .map(|m| m.len())
        .unwrap_or_else(|_| pending.meta.as_ref().map(|m| m.size).unwrap_or(0));
    let notes = pending
        .meta
        .as_ref()
        .map(|m| m.notes.trim().to_string())
        .filter(|s| !s.is_empty());
    let pub_date = pending
        .meta
        .as_ref()
        .map(|m| m.pub_date.trim().to_string())
        .filter(|s| !s.is_empty());

    UpdateStatusPayload {
        state: "ready".to_string(),
        current_version: CURRENT_APP_VERSION.to_string(),
        latest_version: Some(pending.version.clone()),
        notes,
        pub_date,
        progress_pct: 100,
        downloaded_bytes: size,
        total_bytes: size,
        error: None,
        staged_path: Some(pending.exe_path.to_string_lossy().to_string()),
        checked_at_ms: None,
    }
}

/// Cleans up any `.exe.old` leftover from a previous hot-replacement restart, stale `.part`/`.tmp`
/// downloads, replacement scripts, apply locks, and already-applied `pending_<ver>.exe`/`.json`
/// files (`ver <= current`).
pub fn cleanup_previous_update_artifacts(data_dir: &Path) {
    if let Ok(cur_exe) = std::env::current_exe() {
        let old_exe = cur_exe.with_extension("exe.old");
        if old_exe.is_file() {
            let _ = fs::remove_file(&old_exe);
        }
    }
    let dir = updates_dir(data_dir);
    if let Ok(entries) = fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            let Some(raw_name) = p.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            let name = raw_name.to_ascii_lowercase();
            let is_stale_pending_exe = extract_pending_version(raw_name, ".exe")
                .map(|ver| !is_newer_version(ver, CURRENT_APP_VERSION))
                .unwrap_or(false);
            let is_stale_or_orphan_meta = extract_pending_version(raw_name, ".json")
                .map(|ver| {
                    !is_newer_version(ver, CURRENT_APP_VERSION)
                        || !p.with_extension("exe").is_file()
                })
                .unwrap_or(false);
            if name.ends_with(".part")
                || name.ends_with(".tmp")
                || name == "apply_update.cmd"
                || name == APPLY_LOCK_FILE_NAME
                || is_stale_pending_exe
                || is_stale_or_orphan_meta
            {
                let _ = fs::remove_file(&p);
            }
        }
    }
}

/// Downloads and verifies the target `.exe` into `data_dir/updates/pending_<version>.exe`,
/// trying domestic-direct mirrors first, then system-proxy fallback, with progress callbacks.
pub async fn download_and_verify_update<F>(
    data_dir: &Path,
    manifest: &UpdateManifest,
    mut on_progress: F,
) -> Result<PathBuf, String>
where
    F: FnMut(u64, u64, u8),
{
    let dest = staged_exe_path(data_dir, &manifest.version);
    if dest.is_file() && verify_staged_executable(&dest, &manifest.sha256).is_ok() {
        let sz = fs::metadata(&dest).map(|m| m.len()).unwrap_or(manifest.size);
        write_staged_meta(data_dir, manifest, sz);
        prune_older_staged_updates(data_dir, &manifest.version);
        on_progress(sz, sz, 100);
        return Ok(dest);
    }

    let dir = updates_dir(data_dir);
    fs::create_dir_all(&dir).map_err(|e| format!("创建更新缓存目录失败: {}", e))?;

    let candidates = build_download_candidates(manifest);
    if candidates.is_empty() {
        return Err("更新清单缺少可用下载地址".to_string());
    }

    let (direct, system) = build_dual_http_clients(6, 180)?;
    let part_path = dest.with_extension("exe.part");
    let mut last_err = String::from("所有更新线路均不可用");

    // Try direct domestic mirrors first, then system proxy fallback
    let mut attempts: Vec<(&reqwest::Client, &str)> = Vec::with_capacity(candidates.len() * 2);
    for u in &candidates {
        attempts.push((&direct, u.as_str()));
    }
    for u in &candidates {
        attempts.push((&system, u.as_str()));
    }

    for (client, url) in attempts {
        let _ = fs::remove_file(&part_path);
        match stream_download_single(client, url, &part_path, manifest.size, &mut on_progress).await
        {
            Ok(()) => match verify_staged_executable(&part_path, &manifest.sha256) {
                Ok(()) => {
                    let sz = fs::metadata(&part_path)
                        .map(|m| m.len())
                        .unwrap_or(manifest.size);
                    // Persist SHA-256 sidecar before committing `pending_<ver>.exe` so a sudden exit
                    // never leaves an unindexed staged binary.
                    write_staged_meta(data_dir, manifest, sz);
                    if dest.is_file() {
                        let _ = fs::remove_file(&dest);
                    }
                    fs::rename(&part_path, &dest)
                        .map_err(|e| format!("保存已校验更新包失败: {}", e))?;
                    prune_older_staged_updates(data_dir, &manifest.version);
                    on_progress(sz, sz, 100);
                    return Ok(dest);
                }
                Err(ver_err) => {
                    let _ = fs::remove_file(&part_path);
                    last_err = ver_err;
                }
            },
            Err(dl_err) => {
                let _ = fs::remove_file(&part_path);
                last_err = dl_err;
            }
        }
    }

    Err(format!("自动下载更新失败：{}", last_err))
}

async fn stream_download_single<F>(
    client: &reqwest::Client,
    url: &str,
    part_path: &Path,
    expected_size: u64,
    on_progress: &mut F,
) -> Result<(), String>
where
    F: FnMut(u64, u64, u8),
{
    let mut resp = tokio::time::timeout(Duration::from_secs(12), client.get(url).send())
        .await
        .map_err(|_| "连接超时".to_string())?
        .map_err(|e| format!("连接失败: {}", e))?;

    if !resp.status().is_success() {
        return Err(format!("服务器返回 {}", resp.status()));
    }

    let total = resp.content_length().unwrap_or(expected_size);
    let mut file = fs::File::create(part_path).map_err(|e| format!("创建临时文件失败: {}", e))?;
    let mut downloaded: u64 = 0;
    let mut last_pct: u8 = 255;

    while let Some(chunk) = tokio::time::timeout(Duration::from_secs(20), resp.chunk())
        .await
        .map_err(|_| "下载数据超时".to_string())?
        .map_err(|e| format!("读取数据流失败: {}", e))?
    {
        if downloaded == 0 && chunk.len() >= 2 && &chunk[0..2] != b"MZ" {
            return Err("镜像返回非可执行文件（可能为 HTML 错误页）".to_string());
        }
        file.write_all(&chunk)
            .map_err(|e| format!("写入更新临时文件失败: {}", e))?;
        downloaded = downloaded.saturating_add(chunk.len() as u64);
        let pct = if total > 0 {
            ((downloaded.saturating_mul(100) / total).min(99)) as u8
        } else {
            0
        };
        if pct != last_pct {
            last_pct = pct;
            on_progress(downloaded, total, pct);
        }
    }
    file.flush()
        .map_err(|e| format!("刷新更新文件缓冲失败: {}", e))?;
    Ok(())
}

fn escape_cmd_var_value(path: &Path) -> String {
    path.to_string_lossy().replace('"', "").replace('%', "%%")
}

/// Builds a UTF-8 (`chcp 65001`) Windows batch script that retries atomic executable replacement
/// up to 20 times (~1s per retry via `ping -n 2 127.0.0.1`) until the exiting process releases
/// its file lock, rolls back cleanly if moving the new binary fails, and optionally relaunches.
pub fn build_replacement_batch_script(
    current_exe: &Path,
    backup_exe: &Path,
    staged_exe: &Path,
    relaunch: bool,
) -> String {
    build_replacement_batch_script_with_options(
        current_exe,
        backup_exe,
        staged_exe,
        None,
        None,
        relaunch,
        false,
    )
}

pub fn build_replacement_batch_script_with_options(
    current_exe: &Path,
    backup_exe: &Path,
    staged_exe: &Path,
    meta_file: Option<&Path>,
    lock_file: Option<&Path>,
    relaunch: bool,
    relaunch_on_fail: bool,
) -> String {
    let cur_str = escape_cmd_var_value(current_exe);
    let bak_str = escape_cmd_var_value(backup_exe);
    let new_str = escape_cmd_var_value(staged_exe);

    let (set_meta, del_meta) = match meta_file {
        Some(p) => (
            format!("set \"META={}\"\r\n", escape_cmd_var_value(p)),
            "if exist \"%META%\" del /F /Q \"%META%\" >nul 2>&1\r\n",
        ),
        None => (String::new(), ""),
    };
    let (set_lock, del_lock) = match lock_file {
        Some(p) => (
            format!("set \"LOCK={}\"\r\n", escape_cmd_var_value(p)),
            "if exist \"%LOCK%\" del /F /Q \"%LOCK%\" >nul 2>&1\r\n",
        ),
        None => (String::new(), ""),
    };
    let launch_ok = if relaunch {
        "start \"\" \"%CUR%\"\r\n"
    } else {
        ""
    };
    let launch_fail = if relaunch && relaunch_on_fail {
        format!("start \"\" \"%CUR%\" {}\r\n", SKIP_STARTUP_UPDATE_ARG)
    } else {
        String::new()
    };

    // Note: `ping -n 2 127.0.0.1` reliably sleeps ~1 second between echo 1 and echo 2 without
    // requiring a console handle (unlike `timeout /T`, which fails when stdin is redirected).
    // Do NOT self-delete `%~f0` inside the batch file (which causes cmd.exe to abort with
    // "The batch file cannot be found"); `cleanup_previous_update_artifacts` removes it on next boot.
    format!(
        "@echo off\r\nchcp 65001 >nul\r\nsetlocal\r\nset \"CUR={cur}\"\r\nset \"BAK={bak}\"\r\nset \"NEW={new}\"\r\n{set_meta}{set_lock}for /L %%i in (1,1,20) do (\r\n  if exist \"%BAK%\" del /F /Q \"%BAK%\" >nul 2>&1\r\n  move /Y \"%CUR%\" \"%BAK%\" >nul 2>&1\r\n  if not exist \"%CUR%\" goto :swap\r\n  ping -n 2 127.0.0.1 >nul\r\n)\r\ngoto :fail\r\n:swap\r\nmove /Y \"%NEW%\" \"%CUR%\" >nul 2>&1\r\nif errorlevel 1 goto :rollback\r\nif not exist \"%CUR%\" goto :rollback\r\n{del_meta}{del_lock}{launch_ok}goto :end\r\n:rollback\r\nif exist \"%BAK%\" if exist \"%CUR%\" del /F /Q \"%CUR%\" >nul 2>&1\r\nif exist \"%BAK%\" move /Y \"%BAK%\" \"%CUR%\" >nul 2>&1\r\n:fail\r\n{del_lock}{launch_fail}:end\r\nexit /b 0\r\n",
        cur = cur_str,
        bak = bak_str,
        new = new_str,
        set_meta = set_meta,
        set_lock = set_lock,
        del_meta = del_meta,
        del_lock = del_lock,
        launch_ok = launch_ok,
        launch_fail = launch_fail
    )
}

#[cfg(windows)]
fn is_dir_writable(dir: &Path) -> bool {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let probe = dir.join(format!(".sp_upd_probe_{}_{}.tmp", std::process::id(), nonce));
    match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
    {
        Ok(f) => {
            drop(f);
            let _ = fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

#[cfg(windows)]
fn try_acquire_apply_lock(data_dir: &Path) -> Result<PathBuf, bool> {
    let dir = updates_dir(data_dir);
    if fs::create_dir_all(&dir).is_err() {
        return Err(false);
    }
    let lock_path = apply_lock_path(data_dir);
    if lock_path.is_file() {
        let is_fresh = fs::metadata(&lock_path)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|mtime| std::time::SystemTime::now().duration_since(mtime).ok())
            .map(|age| age < Duration::from_secs(APPLY_LOCK_TTL_SECS))
            .unwrap_or(false);
        if is_fresh {
            return Err(true);
        }
        let _ = fs::remove_file(&lock_path);
    }

    match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&lock_path)
    {
        Ok(mut f) => {
            let _ = write!(f, "{}", std::process::id());
            Ok(lock_path)
        }
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Err(true),
        Err(_) => Err(false),
    }
}

#[cfg(windows)]
fn spawn_replacement_script(
    data_dir: &Path,
    current_exe: &Path,
    staged_exe: &Path,
    meta_file: Option<&Path>,
    lock_file: Option<&Path>,
    relaunch: bool,
    relaunch_on_fail: bool,
) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let backup_exe = current_exe.with_extension("exe.old");
    let script_path = updates_dir(data_dir).join("apply_update.cmd");
    fs::create_dir_all(updates_dir(data_dir))
        .map_err(|e| format!("创建更新目录失败: {}", e))?;

    let script = build_replacement_batch_script_with_options(
        current_exe,
        &backup_exe,
        staged_exe,
        meta_file,
        lock_file,
        relaunch,
        relaunch_on_fail,
    );

    fs::write(&script_path, script.as_bytes())
        .map_err(|e| format!("写入自动更新脚本失败: {}", e))?;

    // Use cmd.exe's documented outer-quote rule (`/D /C ""path""`) so script paths containing
    // spaces together with `&`, `(`, `)`, `!`, or Chinese characters are never split by cmd.exe.
    let quoted_script = format!(
        "\"\"{}\"\"",
        script_path.to_string_lossy().replace('"', "")
    );
    std::process::Command::new("cmd.exe")
        .arg("/D")
        .arg("/C")
        .raw_arg(&quoted_script)
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("启动更新替换程序失败: {}", e))?;

    Ok(())
}

/// Checks if a verified newer staged update was left behind from a previous session and, if so,
/// immediately spawns the atomic replacement script before any UI/WebView2 initializes.
#[cfg(windows)]
pub fn try_apply_pending_update_on_startup(
    data_dir: &Path,
    current_version: &str,
) -> StartupUpdateOutcome {
    let Ok(current_exe) = std::env::current_exe() else {
        return StartupUpdateOutcome::SkippedNotApplicable;
    };
    try_apply_pending_update_on_startup_for_exe(data_dir, current_version, &current_exe, true)
}

#[cfg(windows)]
pub fn try_apply_pending_update_on_startup_for_exe(
    data_dir: &Path,
    current_version: &str,
    current_exe: &Path,
    relaunch: bool,
) -> StartupUpdateOutcome {
    let Some(pending) = find_pending_staged_update(data_dir, current_version) else {
        return StartupUpdateOutcome::NonePending;
    };
    let Some(parent_dir) = current_exe.parent() else {
        return StartupUpdateOutcome::SkippedNotApplicable;
    };
    if !is_dir_writable(parent_dir) {
        return StartupUpdateOutcome::SkippedNotApplicable;
    }

    let lock_path = match try_acquire_apply_lock(data_dir) {
        Ok(p) => p,
        Err(true) => return StartupUpdateOutcome::AlreadyInProgress,
        Err(false) => return StartupUpdateOutcome::SkippedNotApplicable,
    };

    if spawn_replacement_script(
        data_dir,
        current_exe,
        &pending.exe_path,
        pending.meta_path.as_deref(),
        Some(lock_path.as_path()),
        relaunch,
        relaunch,
    )
    .is_ok()
    {
        StartupUpdateOutcome::AppliedAndExiting
    } else {
        let _ = fs::remove_file(&lock_path);
        StartupUpdateOutcome::SkippedNotApplicable
    }
}

#[cfg(not(windows))]
pub fn try_apply_pending_update_on_startup(
    _data_dir: &Path,
    _current_version: &str,
) -> StartupUpdateOutcome {
    StartupUpdateOutcome::NonePending
}

/// Spawns a detached, windowless Windows replacement helper script (`apply_update.cmd`) that waits
/// until the current process exits and releases its `.exe` lock, atomically swaps the verified
/// new executable into place (preserving adjacent `pack-data/` and user saves), and relaunches it.
/// Strictly avoids any process-handle Win32 APIs to stay 100% compliant with anti-cheat auditing.
#[cfg(windows)]
pub fn launch_staged_update_installer(data_dir: &Path, staged_exe: &Path) -> Result<(), String> {
    if !staged_exe.is_file() {
        return Err("未找到已下载的更新文件，请重新检测更新".to_string());
    }
    let meta_candidate = staged_exe.with_extension("json");
    let expected_sha = if meta_candidate.is_file() {
        fs::read_to_string(&meta_candidate)
            .ok()
            .and_then(|raw| serde_json::from_str::<StagedUpdateMeta>(&raw).ok())
            .map(|m| m.sha256)
            .unwrap_or_default()
    } else {
        String::new()
    };
    verify_staged_executable(staged_exe, &expected_sha)?;

    let current_exe =
        std::env::current_exe().map_err(|e| format!("获取当前程序路径失败: {}", e))?;
    let meta_file = meta_candidate.is_file().then_some(meta_candidate);
    let lock_path = apply_lock_path(data_dir);
    let _ = fs::create_dir_all(updates_dir(data_dir));
    let _ = fs::write(&lock_path, format!("{}", std::process::id()));

    let res = spawn_replacement_script(
        data_dir,
        &current_exe,
        staged_exe,
        meta_file.as_deref(),
        Some(lock_path.as_path()),
        true,
        true,
    );
    if res.is_err() {
        let _ = fs::remove_file(&lock_path);
    }
    res
}

#[cfg(not(windows))]
pub fn launch_staged_update_installer(_data_dir: &Path, _staged_exe: &Path) -> Result<(), String> {
    Err("自动替换更新仅在 Windows 平台受支持".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison_handles_prefixes_and_prereleases() {
        assert_eq!(parse_semver_triplet("v1.2.3"), Some((1, 2, 3)));
        assert_eq!(parse_semver_triplet("1.10.0-rc.1"), Some((1, 10, 0)));
        assert_eq!(parse_semver_triplet("bad.ver"), None);

        assert!(is_newer_version("1.1.0", "1.0.1"));
        assert!(is_newer_version("v1.10.0", "1.2.9"));
        assert!(is_newer_version("2.0.0", "1.99.99"));
        assert!(!is_newer_version("1.1.0", "1.1.0"));
        assert!(!is_newer_version("1.0.1", "1.1.0"));
        assert!(!is_newer_version("invalid", "1.0.1"));
    }

    #[test]
    fn download_candidates_prioritize_mirrors_then_proxies_then_github_without_duplicates() {
        let m = UpdateManifest {
            version: "1.2.0".to_string(),
            pub_date: "2026-12-23".to_string(),
            notes: "test".to_string(),
            asset_name: "SilverPalaceMapCompanion.exe".to_string(),
            sha256: String::new(),
            size: 1024,
            github_url: "https://github.com/XinLinYu/silver-palace-map-companion/releases/download/v1.2.0/SilverPalaceMapCompanion.exe".to_string(),
            mirror_urls: vec![
                "https://cdn.example.cn/sp/v1.2.0.exe".to_string(),
                "https://cdn.example.cn/sp/v1.2.0.exe".to_string(),
            ],
            proxy_prefixes: vec!["https://gh-proxy.com".to_string()],
        };
        let cands = build_download_candidates(&m);
        assert_eq!(cands[0], "https://cdn.example.cn/sp/v1.2.0.exe");
        assert_eq!(
            cands[1],
            "https://gh-proxy.com/https://github.com/XinLinYu/silver-palace-map-companion/releases/download/v1.2.0/SilverPalaceMapCompanion.exe"
        );
        assert!(cands.last().unwrap().starts_with("https://github.com/"));
        let unique_count = cands.iter().collect::<std::collections::HashSet<_>>().len();
        assert_eq!(unique_count, cands.len());
    }

    #[test]
    fn staged_executable_verification_checks_pe_header_size_and_sha256() {
        let tmp = std::env::temp_dir().join(format!("sp_updater_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        let bad_html = tmp.join("bad.exe");
        fs::write(&bad_html, vec![b'<'; 100_000]).unwrap();
        assert!(verify_staged_executable(&bad_html, "").is_err());

        let too_small = tmp.join("tiny.exe");
        fs::write(&too_small, b"MZtiny").unwrap();
        assert!(verify_staged_executable(&too_small, "").is_err());

        let mut good_bytes = vec![0u8; 90_000];
        good_bytes[0] = b'M';
        good_bytes[1] = b'Z';
        let good_path = tmp.join("good.exe");
        fs::write(&good_path, &good_bytes).unwrap();
        let expected = sha256_hex_bytes(&good_bytes);
        assert!(verify_staged_executable(&good_path, &expected).is_ok());
        assert!(verify_staged_executable(&good_path, "0000000000000000").is_err());

        let _ = fs::remove_dir_all(&tmp);
    }

    #[cfg(windows)]
    #[test]
    fn batch_replacement_script_waits_for_file_lock_and_swaps_chinese_spaced_paths() {
        use std::os::windows::fs::OpenOptionsExt;
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;

        let tmp = std::env::temp_dir().join(format!("sp updater 测试目录 {}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        let cur_exe = tmp.join("白银之城全收集地图助手.exe");
        let bak_exe = cur_exe.with_extension("exe.old");
        let new_exe = tmp.join("pending_9.9.9.exe");
        let script_path = tmp.join("apply_update.cmd");

        fs::write(&cur_exe, b"MZ_OLD_VERSION_BYTES").unwrap();
        fs::write(&new_exe, b"MZ_NEW_VERSION_BYTES").unwrap();

        // Hold an exclusive lock (share_mode(0)) on cur_exe for 650ms to simulate an exiting app
        let locked_handle = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .share_mode(0)
            .open(&cur_exe)
            .expect("open exclusive handle");
        let unlock_thread = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(650));
            drop(locked_handle);
        });

        let script = build_replacement_batch_script(&cur_exe, &bak_exe, &new_exe, false);
        fs::write(&script_path, script.as_bytes()).unwrap();

        let status = std::process::Command::new("cmd.exe")
            .args(["/D", "/C", &script_path.to_string_lossy()])
            .creation_flags(CREATE_NO_WINDOW)
            .status()
            .expect("run batch swapper");
        unlock_thread.join().unwrap();

        assert!(status.success(), "batch swapper exited abnormally");
        assert_eq!(
            fs::read(&cur_exe).expect("read swapped exe"),
            b"MZ_NEW_VERSION_BYTES",
            "new binary must replace locked old binary after lock release"
        );
        assert_eq!(
            fs::read(&bak_exe).expect("read backup exe"),
            b"MZ_OLD_VERSION_BYTES",
            "backup file must retain previous version bytes"
        );
        assert!(!new_exe.exists(), "staged file should be moved into place");

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn cleanup_removes_stale_pending_exes_and_preserves_newer_staged_exes() {
        let tmp = std::env::temp_dir().join(format!("sp_upd_clean_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let udir = updates_dir(&tmp);
        fs::create_dir_all(&udir).unwrap();

        let stale = staged_exe_path(&tmp, CURRENT_APP_VERSION);
        let older = staged_exe_path(&tmp, "1.0.0");
        let newer = staged_exe_path(&tmp, "9.9.9");
        let part = udir.join("pending_9.9.9.exe.part");
        let cmd = udir.join("apply_update.cmd");

        fs::write(&stale, b"MZstale").unwrap();
        fs::write(&older, b"MZold").unwrap();
        fs::write(&newer, b"MZnew").unwrap();
        fs::write(&part, b"part").unwrap();
        fs::write(&cmd, b"@echo off").unwrap();

        cleanup_previous_update_artifacts(&tmp);

        assert!(!stale.exists(), "current-version pending exe must be cleaned up");
        assert!(!older.exists(), "older-version pending exe must be cleaned up");
        assert!(!part.exists(), ".part temp file must be cleaned up");
        assert!(!cmd.exists(), "apply_update.cmd must be cleaned up");
        assert!(newer.exists(), "newer pre-downloaded pending exe must be preserved");

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn jsdelivr_tags_parser_selects_highest_semver_tag() {
        let body = r#"{
            "type": "gh",
            "name": "XinLinYu/silver-palace-map-companion",
            "versions": [
                { "version": "1.0.0" },
                { "version": "1.2.1" },
                { "version": "1.1.0" },
                { "version": "1.2.0" },
                { "version": "invalid" }
            ]
        }"#;
        assert_eq!(
            parse_jsdelivr_latest_version_tag(body).as_deref(),
            Some("v1.2.1")
        );
        assert_eq!(parse_jsdelivr_latest_version_tag("{}"), None);
    }

    #[tokio::test]
    async fn stale_cdn_response_never_preempts_slower_fresh_newer_manifest() {
        let make_manifest = |ver: &str| UpdateManifest {
            version: ver.to_string(),
            pub_date: "2026-12-23".to_string(),
            notes: String::new(),
            asset_name: "SilverPalaceMapCompanion.exe".to_string(),
            sha256: String::new(),
            size: 100,
            github_url: String::new(),
            mirror_urls: Vec::new(),
            proxy_prefixes: Vec::new(),
        };

        // Case 1: Stale `@main` CDN returns current version 1.1.0 immediately (5ms),
        // while fresh proxy returns 1.2.1 later (90ms) — must NOT abort on stale 1.1.0!
        let mut set1: JoinSet<Option<ManifestProbeHit>> = JoinSet::new();
        let m_stale = make_manifest("1.1.0");
        let m_fresh = make_manifest("1.2.1");
        set1.spawn(async move {
            tokio::time::sleep(Duration::from_millis(5)).await;
            Some(ManifestProbeHit {
                manifest: m_stale,
                is_fresh: false,
            })
        });
        set1.spawn(async move {
            tokio::time::sleep(Duration::from_millis(90)).await;
            Some(ManifestProbeHit {
                manifest: m_fresh,
                is_fresh: true,
            })
        });
        let picked1 = collect_best_manifest(
            set1,
            "1.1.0",
            Duration::from_millis(40),
            Duration::from_millis(60),
            Duration::from_millis(120),
            Duration::from_millis(800),
        )
        .await
        .expect("should select fresh manifest");
        assert_eq!(picked1.version, "1.2.1");

        // Case 2: Stale CDN returns older newer-version 1.2.0 at 5ms, fresh source returns 1.2.1 at 50ms.
        let mut set2: JoinSet<Option<ManifestProbeHit>> = JoinSet::new();
        let m_120 = make_manifest("1.2.0");
        let m_121 = make_manifest("1.2.1");
        set2.spawn(async move {
            tokio::time::sleep(Duration::from_millis(5)).await;
            Some(ManifestProbeHit {
                manifest: m_120,
                is_fresh: false,
            })
        });
        set2.spawn(async move {
            tokio::time::sleep(Duration::from_millis(50)).await;
            Some(ManifestProbeHit {
                manifest: m_121,
                is_fresh: true,
            })
        });
        let picked2 = collect_best_manifest(
            set2,
            "1.1.0",
            Duration::from_millis(40),
            Duration::from_millis(60),
            Duration::from_millis(120),
            Duration::from_millis(800),
        )
        .await
        .expect("should pick highest semver");
        assert_eq!(picked2.version, "1.2.1");

        // Case 3: All fresh sources fail, fallback CDN still succeeds gracefully.
        let mut set3: JoinSet<Option<ManifestProbeHit>> = JoinSet::new();
        let m_fb = make_manifest("1.2.1");
        set3.spawn(async move {
            tokio::time::sleep(Duration::from_millis(10)).await;
            None
        });
        set3.spawn(async move {
            tokio::time::sleep(Duration::from_millis(20)).await;
            Some(ManifestProbeHit {
                manifest: m_fb,
                is_fresh: false,
            })
        });
        let picked3 = collect_best_manifest(
            set3,
            "1.2.1",
            Duration::from_millis(40),
            Duration::from_millis(60),
            Duration::from_millis(120),
            Duration::from_millis(200),
        )
        .await
        .expect("fallback should succeed when fresh probes fail");
        assert_eq!(picked3.version, "1.2.1");
    }

    fn make_valid_pe_bytes(fill: u8) -> Vec<u8> {
        let mut data = vec![fill; 80_000];
        data[0] = b'M';
        data[1] = b'Z';
        data
    }

    #[test]
    fn find_pending_staged_update_picks_highest_verified_and_cleans_corrupted() {
        let tmp = std::env::temp_dir().join(format!("sp_upd_find_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let udir = updates_dir(&tmp);
        fs::create_dir_all(&udir).unwrap();

        // Older / current version should be ignored
        fs::write(staged_exe_path(&tmp, "1.2.0"), make_valid_pe_bytes(1)).unwrap();

        // Valid 1.2.2 with matching SHA-256 sidecar
        let bytes_122 = make_valid_pe_bytes(2);
        fs::write(staged_exe_path(&tmp, "1.2.2"), &bytes_122).unwrap();
        let meta_122 = StagedUpdateMeta {
            version: "1.2.2".to_string(),
            sha256: sha256_hex_bytes(&bytes_122),
            size: bytes_122.len() as u64,
            notes: "v1.2.2".to_string(),
            pub_date: "2026-12-24".to_string(),
        };
        fs::write(
            staged_meta_path(&tmp, "1.2.2"),
            serde_json::to_vec(&meta_122).unwrap(),
        )
        .unwrap();

        // Valid 1.2.3 without sidecar (backwards compatibility)
        let bytes_123 = make_valid_pe_bytes(3);
        fs::write(staged_exe_path(&tmp, "1.2.3"), &bytes_123).unwrap();

        // Corrupted 1.2.4 (SHA mismatch with sidecar) -> must be deleted & skipped
        let bytes_124 = make_valid_pe_bytes(4);
        let path_124 = staged_exe_path(&tmp, "1.2.4");
        let meta_path_124 = staged_meta_path(&tmp, "1.2.4");
        fs::write(&path_124, &bytes_124).unwrap();
        let bad_meta_124 = StagedUpdateMeta {
            version: "1.2.4".to_string(),
            sha256: "0000000000000000000000000000000000000000000000000000000000000000".to_string(),
            size: bytes_124.len() as u64,
            notes: "bad".to_string(),
            pub_date: "2026-12-24".to_string(),
        };
        fs::write(&meta_path_124, serde_json::to_vec(&bad_meta_124).unwrap()).unwrap();

        let picked = find_pending_staged_update(&tmp, "1.2.1").expect("should find 1.2.3");
        assert_eq!(picked.version, "1.2.3");
        assert_eq!(picked.exe_path, staged_exe_path(&tmp, "1.2.3"));
        assert!(!path_124.exists(), "corrupted 1.2.4 exe must be pruned");
        assert!(!meta_path_124.exists(), "corrupted 1.2.4 meta must be pruned");

        // When current version is already >= 1.2.3, nothing is pending
        assert!(find_pending_staged_update(&tmp, "1.2.3").is_none());

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn cleanup_removes_orphan_meta_and_apply_lock_while_preserving_newer_pair() {
        let tmp = std::env::temp_dir().join(format!("sp_upd_clean_meta_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let udir = updates_dir(&tmp);
        fs::create_dir_all(&udir).unwrap();

        let newer_exe = staged_exe_path(&tmp, "9.9.9");
        let newer_meta = staged_meta_path(&tmp, "9.9.9");
        let orphan_meta = staged_meta_path(&tmp, "9.9.8");
        let stale_meta = staged_meta_path(&tmp, CURRENT_APP_VERSION);
        let lock_file = apply_lock_path(&tmp);

        fs::write(&newer_exe, make_valid_pe_bytes(9)).unwrap();
        fs::write(&newer_meta, b"{}").unwrap();
        fs::write(&orphan_meta, b"{}").unwrap();
        fs::write(&stale_meta, b"{}").unwrap();
        fs::write(&lock_file, b"1234").unwrap();

        cleanup_previous_update_artifacts(&tmp);

        assert!(newer_exe.exists(), "newer staged exe must be preserved");
        assert!(newer_meta.exists(), "matching newer meta must be preserved");
        assert!(!orphan_meta.exists(), "orphan meta without exe must be removed");
        assert!(!stale_meta.exists(), "stale current-version meta must be removed");
        assert!(!lock_file.exists(), "apply lock must be removed on normal startup");

        let _ = fs::remove_dir_all(&tmp);
    }

    #[cfg(windows)]
    #[test]
    fn startup_auto_apply_swaps_locked_exe_dedups_concurrent_launch_and_cleans_artifacts() {
        use std::os::windows::fs::OpenOptionsExt;

        let tmp = std::env::temp_dir().join(format!(
            "sp startup & auto (测试) !中文 {}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp);
        let data_dir = tmp.join("data");
        let app_dir = tmp.join("app (v1)");
        fs::create_dir_all(updates_dir(&data_dir)).unwrap();
        fs::create_dir_all(&app_dir).unwrap();

        let cur_exe = app_dir.join("白银之城全收集地图助手.exe");
        let bak_exe = cur_exe.with_extension("exe.old");
        let old_bytes = make_valid_pe_bytes(0x11);
        let new_bytes = make_valid_pe_bytes(0x22);
        fs::write(&cur_exe, &old_bytes).unwrap();

        let staged_exe = staged_exe_path(&data_dir, "9.9.9");
        let staged_meta = staged_meta_path(&data_dir, "9.9.9");
        fs::write(&staged_exe, &new_bytes).unwrap();
        let meta = StagedUpdateMeta {
            version: "9.9.9".to_string(),
            sha256: sha256_hex_bytes(&new_bytes),
            size: new_bytes.len() as u64,
            notes: "auto apply".to_string(),
            pub_date: "2026-12-24".to_string(),
        };
        fs::write(&staged_meta, serde_json::to_vec(&meta).unwrap()).unwrap();

        // Hold an exclusive lock on cur_exe to simulate the exiting old instance
        let locked = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .share_mode(0)
            .open(&cur_exe)
            .expect("lock cur_exe");

        let outcome1 = try_apply_pending_update_on_startup_for_exe(
            &data_dir,
            CURRENT_APP_VERSION,
            &cur_exe,
            false,
        );
        assert_eq!(outcome1, StartupUpdateOutcome::AppliedAndExiting);

        // Second concurrent launch while lock is active must deduplicate cleanly
        let outcome2 = try_apply_pending_update_on_startup_for_exe(
            &data_dir,
            CURRENT_APP_VERSION,
            &cur_exe,
            false,
        );
        assert_eq!(outcome2, StartupUpdateOutcome::AlreadyInProgress);

        // Simulate old process exiting after 300ms
        std::thread::sleep(Duration::from_millis(300));
        drop(locked);

        // Wait for background apply_update.cmd to finish swapping & cleaning up
        let deadline = std::time::Instant::now() + Duration::from_secs(8);
        while std::time::Instant::now() < deadline {
            if !staged_exe.exists() && !apply_lock_path(&data_dir).exists() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }

        assert_eq!(
            fs::read(&cur_exe).expect("read swapped exe"),
            new_bytes,
            "startup auto-apply must replace executable with staged binary"
        );
        assert_eq!(
            fs::read(&bak_exe).expect("read backup exe"),
            old_bytes,
            "backup must retain old binary"
        );
        assert!(!staged_exe.exists(), "staged exe must be moved into place");
        assert!(!staged_meta.exists(), "staged meta must be deleted on success");
        assert!(
            !apply_lock_path(&data_dir).exists(),
            "apply lock must be deleted on completion"
        );
        assert_eq!(
            try_apply_pending_update_on_startup_for_exe(
                &data_dir,
                CURRENT_APP_VERSION,
                &cur_exe,
                false,
            ),
            StartupUpdateOutcome::NonePending
        );

        let _ = fs::remove_dir_all(&tmp);
    }

    #[cfg(windows)]
    #[test]
    fn replacement_script_rolls_back_on_missing_new_file_and_includes_skip_flag() {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;

        let tmp = std::env::temp_dir().join(format!("sp_upd_rollback_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        let cur_exe = tmp.join("app.exe");
        let bak_exe = cur_exe.with_extension("exe.old");
        let missing_new = tmp.join("missing_pending.exe");
        let lock_file = tmp.join("apply_in_progress.lock");
        let script_path = tmp.join("apply_update.cmd");

        fs::write(&cur_exe, b"MZ_ORIGINAL").unwrap();
        fs::write(&lock_file, b"1").unwrap();

        // 1. Verify relaunch_on_fail script emits skip flag on fail path and clean launch on success
        let script_with_relaunch = build_replacement_batch_script_with_options(
            &cur_exe,
            &bak_exe,
            &missing_new,
            None,
            Some(&lock_file),
            true,
            true,
        );
        assert!(script_with_relaunch.contains("start \"\" \"%CUR%\"\r\n"));
        assert!(script_with_relaunch.contains(&format!(
            "start \"\" \"%CUR%\" {}\r\n",
            SKIP_STARTUP_UPDATE_ARG
        )));

        // 2. Execute rollback path (relaunch=false) when NEW file is missing
        let script_exec = build_replacement_batch_script_with_options(
            &cur_exe,
            &bak_exe,
            &missing_new,
            None,
            Some(&lock_file),
            false,
            false,
        );
        fs::write(&script_path, script_exec.as_bytes()).unwrap();
        let status = std::process::Command::new("cmd.exe")
            .args(["/D", "/C", &script_path.to_string_lossy()])
            .creation_flags(CREATE_NO_WINDOW)
            .status()
            .expect("run rollback batch");
        assert!(status.success());
        assert_eq!(
            fs::read(&cur_exe).expect("cur_exe restored"),
            b"MZ_ORIGINAL",
            "failed swap must roll back original executable cleanly"
        );
        assert!(!lock_file.exists(), "apply lock must be removed on failure");

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn pending_update_to_status_populates_ready_payload_from_sidecar() {
        let tmp = std::env::temp_dir().join(format!("sp_upd_status_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(updates_dir(&tmp)).unwrap();

        let bytes = make_valid_pe_bytes(0x55);
        let exe = staged_exe_path(&tmp, "9.9.9");
        let meta_path = staged_meta_path(&tmp, "9.9.9");
        fs::write(&exe, &bytes).unwrap();
        let meta = StagedUpdateMeta {
            version: "9.9.9".to_string(),
            sha256: sha256_hex_bytes(&bytes),
            size: bytes.len() as u64,
            notes: "1. 边缘呼吸光效\n2. 下次启动自动应用".to_string(),
            pub_date: "2026-12-24".to_string(),
        };
        fs::write(&meta_path, serde_json::to_vec(&meta).unwrap()).unwrap();

        let pending = find_pending_staged_update(&tmp, "1.2.1").expect("pending found");
        let payload = pending_update_to_status(&pending);
        assert_eq!(payload.state, "ready");
        assert_eq!(payload.latest_version.as_deref(), Some("9.9.9"));
        assert_eq!(payload.progress_pct, 100);
        assert_eq!(payload.downloaded_bytes, bytes.len() as u64);
        assert_eq!(payload.total_bytes, bytes.len() as u64);
        assert!(payload.notes.as_deref().unwrap_or("").contains("下次启动自动应用"));
        assert_eq!(payload.pub_date.as_deref(), Some("2026-12-24"));
        assert_eq!(
            payload.staged_path.as_deref(),
            Some(exe.to_string_lossy().as_ref())
        );

        let _ = fs::remove_dir_all(&tmp);
    }

    #[tokio::test]
    async fn download_and_verify_stages_exe_and_meta_prunes_older_and_hits_cache() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let tmp = std::env::temp_dir().join(format!("sp_upd_http_dl_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(updates_dir(&tmp)).unwrap();

        // Pre-populate an older staged version that must be pruned after newer download commits
        let old_exe = staged_exe_path(&tmp, "9.9.8");
        let old_meta = staged_meta_path(&tmp, "9.9.8");
        fs::write(&old_exe, make_valid_pe_bytes(0x01)).unwrap();
        fs::write(&old_meta, b"{}").unwrap();

        let payload = Arc::new(make_valid_pe_bytes(0x7A));
        let expected_sha = sha256_hex_bytes(&payload);
        let hits = Arc::new(AtomicUsize::new(0));

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server_payload = payload.clone();
        let server_hits = hits.clone();
        let server = tokio::spawn(async move {
            for _ in 0..2 {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                server_hits.fetch_add(1, Ordering::SeqCst);
                let mut req_buf = [0u8; 1024];
                let _ = sock.read(&mut req_buf).await;
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    server_payload.len()
                );
                let _ = sock.write_all(header.as_bytes()).await;
                let _ = sock.write_all(&server_payload).await;
                let _ = sock.shutdown().await;
            }
        });

        let manifest = UpdateManifest {
            version: "9.9.9".to_string(),
            pub_date: "2026-12-24".to_string(),
            notes: "本地 HTTP 端到端下载测试".to_string(),
            asset_name: "SilverPalaceMapCompanion.exe".to_string(),
            sha256: expected_sha.clone(),
            size: payload.len() as u64,
            github_url: String::new(),
            mirror_urls: vec![format!("http://{}/SilverPalaceMapCompanion.exe", addr)],
            proxy_prefixes: Vec::new(),
        };

        let mut last_pct = 0u8;
        let staged = download_and_verify_update(&tmp, &manifest, |_, _, pct| {
            last_pct = pct;
        })
        .await
        .expect("download should succeed");

        assert_eq!(last_pct, 100);
        assert_eq!(staged, staged_exe_path(&tmp, "9.9.9"));
        assert!(staged_meta_path(&tmp, "9.9.9").is_file(), "sidecar meta must be written");
        assert!(!old_exe.exists(), "older staged exe must be pruned");
        assert!(!old_meta.exists(), "older staged meta must be pruned");
        assert_eq!(hits.load(Ordering::SeqCst), 1);

        // Second call must hit verified local cache with zero extra HTTP requests
        let staged_again = download_and_verify_update(&tmp, &manifest, |_, _, _| {})
            .await
            .expect("cached hit should succeed");
        assert_eq!(staged_again, staged);
        assert_eq!(hits.load(Ordering::SeqCst), 1);

        // Next-startup scanner must find the freshly downloaded update with full SHA-256 metadata
        let found = find_pending_staged_update(&tmp, "1.2.1").expect("next startup must find update");
        assert_eq!(found.version, "9.9.9");
        assert_eq!(
            found.meta.as_ref().map(|m| m.sha256.as_str()),
            Some(expected_sha.as_str())
        );

        server.abort();
        let _ = fs::remove_dir_all(&tmp);
    }
}
