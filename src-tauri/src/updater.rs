use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::task::JoinSet;

/// Repository-hosted update manifest URLs ordered with domestic-accessible CDN mirrors first.
pub const UPDATE_MANIFEST_URLS: &[&str] = &[
    "https://gcore.jsdelivr.net/gh/XinLinYu/silver-palace-map-companion@main/update.json",
    "https://testingcf.jsdelivr.net/gh/XinLinYu/silver-palace-map-companion@main/update.json",
    "https://fastly.jsdelivr.net/gh/XinLinYu/silver-palace-map-companion@main/update.json",
    "https://cdn.jsdelivr.net/gh/XinLinYu/silver-palace-map-companion@main/update.json",
    "https://raw.githubusercontent.com/XinLinYu/silver-palace-map-companion/main/update.json",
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

fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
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

fn build_dual_http_clients(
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

/// Concurrently races domestic jsDelivr mirrors + upstream fallback (both direct & system proxy)
/// to fetch and parse `update.json` reliably from Mainland China without requiring a VPN.
pub async fn fetch_latest_manifest() -> Result<UpdateManifest, String> {
    let (direct, system) = build_dual_http_clients(5, 10)?;
    let cache_bust = now_epoch_ms() / 60_000;
    let mut set = JoinSet::new();

    for &base_url in UPDATE_MANIFEST_URLS {
        let url = format!("{}?t={}", base_url, cache_bust);
        for client in [direct.clone(), system.clone()] {
            let u = url.clone();
            set.spawn(async move {
                let resp = tokio::time::timeout(Duration::from_secs(7), client.get(&u).send())
                    .await
                    .ok()?
                    .ok()?;
                if !resp.status().is_success() {
                    return None;
                }
                let text = resp.text().await.ok()?;
                let parsed = serde_json::from_str::<UpdateManifest>(&text).ok()?;
                parse_semver_triplet(&parsed.version)?;
                Some(parsed)
            });
        }
    }

    while let Some(res) = set.join_next().await {
        if let Ok(Some(manifest)) = res {
            set.abort_all();
            return Ok(manifest);
        }
    }

    Err("暂时无法连接更新服务，请稍后重试".to_string())
}

pub fn updates_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("updates")
}

pub fn staged_exe_path(data_dir: &Path, version: &str) -> PathBuf {
    let safe_ver: String = version
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '.' || *c == '-' || *c == '_')
        .collect();
    updates_dir(data_dir).join(format!("pending_{}.exe", safe_ver))
}

/// Cleans up any `.exe.old` leftover from a previous hot-replacement restart, stale `.part`
/// downloads, replacement scripts, and already-applied `pending_<ver>.exe` files (`ver <= current`).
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
            let name = p
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let is_stale_pending = name
                .strip_prefix("pending_")
                .and_then(|rest| rest.strip_suffix(".exe"))
                .map(|ver| !is_newer_version(ver, CURRENT_APP_VERSION))
                .unwrap_or(false);
            if name.ends_with(".part") || name == "apply_update.cmd" || is_stale_pending {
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
                    if dest.is_file() {
                        let _ = fs::remove_file(&dest);
                    }
                    fs::rename(&part_path, &dest)
                        .map_err(|e| format!("保存已校验更新包失败: {}", e))?;
                    let sz = fs::metadata(&dest).map(|m| m.len()).unwrap_or(manifest.size);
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
    let cur_str = escape_cmd_var_value(current_exe);
    let bak_str = escape_cmd_var_value(backup_exe);
    let new_str = escape_cmd_var_value(staged_exe);
    let launch_line = if relaunch {
        "start \"\" \"%CUR%\"\r\n"
    } else {
        ""
    };

    // Note: `ping -n 2 127.0.0.1` reliably sleeps ~1 second between echo 1 and echo 2 without
    // requiring a console handle (unlike `timeout /T`, which fails when stdin is redirected).
    // Do NOT self-delete `%~f0` inside the batch file (which causes cmd.exe to abort with
    // "The batch file cannot be found"); `cleanup_previous_update_artifacts` removes it on next boot.
    format!(
        "@echo off\r\nchcp 65001 >nul\r\nsetlocal\r\nset \"CUR={cur}\"\r\nset \"BAK={bak}\"\r\nset \"NEW={new}\"\r\nfor /L %%i in (1,1,20) do (\r\n  if exist \"%BAK%\" del /F /Q \"%BAK%\" >nul 2>&1\r\n  move /Y \"%CUR%\" \"%BAK%\" >nul 2>&1\r\n  if not exist \"%CUR%\" goto :swap\r\n  ping -n 2 127.0.0.1 >nul\r\n)\r\ngoto :end\r\n:swap\r\nmove /Y \"%NEW%\" \"%CUR%\" >nul 2>&1\r\nif not exist \"%CUR%\" (\r\n  move /Y \"%BAK%\" \"%CUR%\" >nul 2>&1\r\n  goto :end\r\n)\r\n{launch}:end\r\nexit /b 0\r\n",
        cur = cur_str,
        bak = bak_str,
        new = new_str,
        launch = launch_line
    )
}

/// Spawns a detached, windowless Windows replacement helper script (`apply_update.cmd`) that waits
/// until the current process exits and releases its `.exe` lock, atomically swaps the verified
/// new executable into place (preserving adjacent `pack-data/` and user saves), and relaunches it.
/// Strictly avoids any process-handle Win32 APIs to stay 100% compliant with anti-cheat auditing.
#[cfg(windows)]
pub fn launch_staged_update_installer(data_dir: &Path, staged_exe: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    if !staged_exe.is_file() {
        return Err("未找到已下载的更新文件，请重新检测更新".to_string());
    }
    verify_staged_executable(staged_exe, "")?;

    let current_exe =
        std::env::current_exe().map_err(|e| format!("获取当前程序路径失败: {}", e))?;
    let backup_exe = current_exe.with_extension("exe.old");
    let script_path = updates_dir(data_dir).join("apply_update.cmd");
    fs::create_dir_all(updates_dir(data_dir))
        .map_err(|e| format!("创建更新目录失败: {}", e))?;

    let script = build_replacement_batch_script(&current_exe, &backup_exe, staged_exe, true);

    fs::write(&script_path, script.as_bytes())
        .map_err(|e| format!("写入自动更新脚本失败: {}", e))?;

    std::process::Command::new("cmd.exe")
        .args(["/D", "/C", &script_path.to_string_lossy()])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("启动更新替换程序失败: {}", e))?;

    Ok(())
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
}
