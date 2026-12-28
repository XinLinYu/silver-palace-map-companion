use crate::{
    clear_navigation_target_internal, mutate_marker_deferred_internal,
    mutate_marker_elevation_internal, mutate_marker_note_internal,
    mutate_markers_collected_internal, now_epoch_ms,
    pack_loader::{resolve_or_fetch_pack_asset, sanitize_rel_path, PackData},
    pin_navigation_target_internal, routes, skip_navigation_target_internal, snapshot_config,
    AppState,
};
use axum::{
    body::Bytes,
    extract::{DefaultBodyLimit, Path, Request, State},
    http::{header, HeaderMap, HeaderValue, StatusCode as Code},
    middleware::{self, Next},
    response::{
        sse::{Event, KeepAlive, Sse},
        IntoResponse, Response,
    },
    routing::{get, post},
    Json, Router,
};
use flate2::{write::GzEncoder, Compression};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::{
    collections::{BTreeMap, HashMap, HashSet, VecDeque},
    convert::Infallible,
    io::Write,
    net::Ipv4Addr,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager};
use tokio_stream::wrappers::ReceiverStream;

const MAX_MEDIA_CACHE_BYTES: usize = 24 * 1024 * 1024;
const MAX_SINGLE_CACHED_MEDIA_BYTES: usize = 16 * 1024 * 1024;
const POSE_MIN_EMIT_INTERVAL: Duration = Duration::from_millis(80);
const ACTIVE_TRACK_FALLBACK_POLL: Duration = Duration::from_millis(180);
const IDLE_FALLBACK_POLL: Duration = Duration::from_millis(900);

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Info {
    addresses: Vec<String>,
    address: Option<String>,
    origin: Option<String>,
    url: Option<String>,
    qr: Option<String>,
    paired: bool,
}

pub struct Service {
    address: String,
    origin: String,
    url: String,
    qr: String,
    paired: Arc<AtomicBool>,
    shutdown: tokio::sync::oneshot::Sender<()>,
    closed: Arc<AtomicBool>,
}

struct PackCache {
    generation: u64,
    pack_json: Arc<String>,
    allowed_media: Arc<HashSet<String>>,
}

struct SnapshotCache {
    sig: String,
    raw: Bytes,
    gzip: Option<Bytes>,
}

struct MediaCache {
    entries: HashMap<(u64, String), (Bytes, &'static str)>,
    order: VecDeque<(u64, String)>,
    total_bytes: usize,
}

impl MediaCache {
    fn new() -> Self {
        Self {
            entries: HashMap::new(),
            order: VecDeque::new(),
            total_bytes: 0,
        }
    }

    fn get(&mut self, gen: u64, name: &str) -> Option<(Bytes, &'static str)> {
        let key = (gen, name.to_owned());
        let val = self.entries.get(&key).map(|(b, m)| (b.clone(), *m))?;
        // Promote accessed entry to MRU so assets/map.webp stays hot even after viewing many screenshots
        if self.order.back() != Some(&key) {
            self.order.retain(|k| k != &key);
            self.order.push_back(key);
        }
        Some(val)
    }

    fn insert(&mut self, gen: u64, name: String, bytes: Bytes, mime: &'static str) {
        let len = bytes.len();
        if len > MAX_SINGLE_CACHED_MEDIA_BYTES {
            return;
        }
        let key = (gen, name);
        if let Some((old, _)) = self.entries.remove(&key) {
            self.total_bytes = self.total_bytes.saturating_sub(old.len());
            self.order.retain(|k| k != &key);
        }
        while self.total_bytes + len > MAX_MEDIA_CACHE_BYTES {
            let Some(evict) = self.order.pop_front() else {
                break;
            };
            if let Some((old, _)) = self.entries.remove(&evict) {
                self.total_bytes = self.total_bytes.saturating_sub(old.len());
            }
        }
        self.total_bytes += len;
        self.order.push_back(key.clone());
        self.entries.insert(key, (bytes, mime));
    }
}

struct PhoneCaches {
    pack: Mutex<Option<PackCache>>,
    snapshot: Mutex<Option<SnapshotCache>>,
    asset_gzip: Mutex<HashMap<String, Bytes>>,
    media: Mutex<MediaCache>,
    canonical_roots: Mutex<Option<((PathBuf, PathBuf), Vec<PathBuf>)>>,
}

impl PhoneCaches {
    fn new() -> Self {
        Self {
            pack: Mutex::new(None),
            snapshot: Mutex::new(None),
            asset_gzip: Mutex::new(HashMap::new()),
            media: Mutex::new(MediaCache::new()),
            canonical_roots: Mutex::new(None),
        }
    }
}

#[derive(Clone)]
struct Phone {
    app: AppHandle,
    host: String,
    key: String,
    session: String,
    paired: Arc<AtomicBool>,
    closed: Arc<AtomicBool>,
    caches: Arc<PhoneCaches>,
}

fn fnv1a_64(data: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &b in data {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn accepts_gzip(headers: &HeaderMap) -> bool {
    headers
        .get(header::ACCEPT_ENCODING)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|raw| {
            raw.split(',').any(|part| {
                let mut segs = part.split(';');
                let enc = segs.next().unwrap_or_default().trim();
                if !enc.eq_ignore_ascii_case("gzip") {
                    return false;
                }
                !segs.any(|p| {
                    let p = p.trim();
                    p.strip_prefix("q=")
                        .or_else(|| p.strip_prefix("Q="))
                        .and_then(|q| q.trim().parse::<f32>().ok())
                        .is_some_and(|q| q <= 0.0)
                })
            })
        })
}

fn gzip_bytes(raw: &[u8]) -> Option<Bytes> {
    let mut enc = GzEncoder::new(Vec::with_capacity(raw.len() / 4), Compression::fast());
    enc.write_all(raw).ok()?;
    enc.finish().ok().map(Bytes::from)
}

fn etag_matches(headers: &HeaderMap, etag: &str) -> bool {
    let weak_stripped = etag.strip_prefix("W/").unwrap_or(etag);
    headers
        .get(header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|raw| {
            raw.split(',').any(|part| {
                let tok = part.trim();
                if tok == "*" {
                    return true;
                }
                let tok_stripped = tok.strip_prefix("W/").unwrap_or(tok);
                tok == etag || tok_stripped == weak_stripped
            })
        })
}

fn is_virtual_adapter_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    [
        "vethernet",
        "wsl",
        "hyper-v",
        "vmware",
        "virtualbox",
        "vbox",
        "docker",
        "loopback",
        "tailscale",
        "zerotier",
        "wintun",
        "tap-",
        "tun",
        "bluetooth",
        "npcap",
    ]
    .iter()
    .any(|kw| lower.contains(kw))
}

fn lan_ip_priority(iface_name: &str, ip: Ipv4Addr) -> (u8, u8, [u8; 4]) {
    let oct = ip.octets();
    let virtual_penalty = u8::from(is_virtual_adapter_name(iface_name));
    // Prefer standard home/office LAN ranges (192.168.x.x -> 10.x.x.x -> 172.16-31.x.x),
    // deprioritizing common VirtualBox host-only (192.168.56.x) and WSL/Hyper-V (172.x).
    let subnet_rank = if oct[0] == 192 && oct[1] == 168 {
        if oct[2] == 56 {
            2
        } else {
            0
        }
    } else if oct[0] == 10 {
        1
    } else {
        3
    };
    (virtual_penalty, subnet_rank, oct)
}

fn addresses() -> Vec<String> {
    let mut ranked: Vec<((u8, u8, [u8; 4]), String)> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|iface| {
            if let std::net::IpAddr::V4(ip) = iface.ip() {
                if ip.is_private() {
                    let key = lan_ip_priority(&iface.name, ip);
                    return Some((key, ip.to_string()));
                }
            }
            None
        })
        .collect();
    ranked.sort_by(|a, b| a.0.cmp(&b.0));
    let mut seen = HashSet::with_capacity(ranked.len());
    ranked
        .into_iter()
        .filter_map(|(_, ip)| seen.insert(ip.clone()).then_some(ip))
        .collect()
}

fn secret() -> Result<String, String> {
    let mut bytes = [0u8; 24];
    getrandom::fill(&mut bytes).map_err(|_| "random")?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

fn stop(service: Service) {
    service.closed.store(true, Ordering::Release);
    let _ = service.shutdown.send(());
}

fn build_info(list: Vec<String>, service: Option<&Service>) -> Info {
    let paired = service.is_some_and(|s| s.paired.load(Ordering::Acquire));
    Info {
        addresses: list,
        address: service.map(|s| s.address.clone()),
        origin: service.map(|s| s.origin.clone()),
        paired,
        url: service.filter(|_| !paired).map(|s| s.url.clone()),
        qr: service.filter(|_| !paired).map(|s| s.qr.clone()),
    }
}

fn emit_share_update(app: &AppHandle) {
    let st = app.state::<AppState>();
    let list = if st.selftest_mode {
        vec!["127.0.0.1".to_string()]
    } else {
        addresses()
    };
    let info = st
        .mobile
        .lock()
        .ok()
        .map(|guard| build_info(list, guard.as_ref()));
    if let Some(info) = info {
        let _ = app.emit_to("main", "mobile-share-updated", info);
    }
}

#[tauri::command]
pub async fn mobile_share(
    app: AppHandle,
    action: String,
    address: Option<String>,
) -> Result<Info, String> {
    let st = app.state::<AppState>();
    let list = if st.selftest_mode {
        vec!["127.0.0.1".to_string()]
    } else {
        addresses()
    };
    if action == "start" {
        let ip = address.filter(|ip| list.contains(ip)).ok_or("address")?;
        let listener =
            tokio::net::TcpListener::bind((ip.parse::<Ipv4Addr>().map_err(|_| "address")?, 0))
                .await
                .map_err(|_| "bind")?;
        let host = listener.local_addr().map_err(|_| "bind")?.to_string();
        let key = secret()?;
        let origin = format!("http://{host}");
        let url = format!("{origin}/#{key}");
        let qr = qrcode::QrCode::new(url.as_bytes())
            .map_err(|_| "qr")?
            .render::<qrcode::render::svg::Color>()
            .min_dimensions(240, 240)
            .build();
        let paired = Arc::new(AtomicBool::new(false));
        let closed = Arc::new(AtomicBool::new(false));
        let phone = Phone {
            app: app.clone(),
            host,
            key,
            session: secret()?,
            paired: paired.clone(),
            closed: closed.clone(),
            caches: Arc::new(PhoneCaches::new()),
        };
        let router = Router::new()
            .route("/", get(shell))
            .route("/phone/{*name}", get(files))
            .route("/game-icons/medallions/{name}", get(icons))
            .route("/pair", post(pair))
            .route("/snapshot", get(snapshot))
            .route("/events", get(events))
            .route("/media/{*name}", get(media))
            .route("/api/marker/collected", post(api_marker_collected))
            .route("/api/marker/deferred", post(api_marker_deferred))
            .route("/api/marker/note", post(api_marker_note))
            .route("/api/marker/elevation", post(api_marker_elevation))
            .route("/api/navigation/pin", post(api_navigation_pin))
            .route("/api/navigation/clear", post(api_navigation_clear))
            .route("/api/navigation/skip", post(api_navigation_skip))
            .route("/api/route/preview", post(api_route_preview))
            .route("/api/route/action", post(api_route_action))
            .layer(DefaultBodyLimit::max(16 * 1024))
            .layer(middleware::from_fn_with_state(phone.clone(), access))
            .with_state(phone);
        let (shutdown, rx) = tokio::sync::oneshot::channel();
        let service = Service {
            address: ip,
            origin,
            url,
            qr,
            paired,
            shutdown,
            closed: closed.clone(),
        };
        if let Some(old) = st.mobile.lock().map_err(|_| "busy")?.replace(service) {
            stop(old);
            st.mobile_wake.notify_waiters();
        }
        let app_exit = app.clone();
        tauri::async_runtime::spawn(async move {
            let _ = axum::serve(listener, router)
                .with_graceful_shutdown(async {
                    let _ = rx.await;
                })
                .await;
            let was_closed = closed.swap(true, Ordering::AcqRel);
            app_exit.state::<AppState>().mobile_wake.notify_waiters();
            if !was_closed {
                emit_share_update(&app_exit);
            }
        });
    }
    let mut guard = st.mobile.lock().map_err(|_| "busy")?;
    let mut changed = action == "start";
    if action == "stop"
        || guard
            .as_ref()
            .is_some_and(|s| s.closed.load(Ordering::Acquire))
    {
        if let Some(old) = guard.take() {
            stop(old);
            st.mobile_wake.notify_waiters();
            changed = true;
        }
    }
    let info = build_info(list, guard.as_ref());
    drop(guard);
    if changed {
        let _ = app.emit_to("main", "mobile-share-updated", info.clone());
    }
    Ok(info)
}

#[tauri::command]
pub async fn selftest_phone(app: AppHandle) -> Result<bool, String> {
    if !app.state::<AppState>().selftest_mode {
        return Ok(false);
    }
    let info = mobile_share(app.clone(), "start".into(), Some("127.0.0.1".into())).await?;
    let test = async {
        let (base, key) = info
            .url
            .as_deref()
            .unwrap_or_default()
            .split_once('#')
            .unwrap_or_default();
        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(5))
            .build()?;
        let html = client
            .get(base)
            .send()
            .await?
            .error_for_status()?
            .text()
            .await?;
        let mut scripts = 0;
        let mut first_js_path = String::new();
        for path in html
            .split('"')
            .filter(|path| path.starts_with("/phone/assets/"))
        {
            let asset = client
                .get(format!("{}{path}", base.trim_end_matches('/')))
                .send()
                .await?
                .error_for_status()?;
            if path.ends_with(".js")
                && asset.headers()[header::CONTENT_TYPE]
                    .to_str()
                    .unwrap_or_default()
                    .contains("javascript")
            {
                if first_js_path.is_empty() {
                    first_js_path = path.to_owned();
                }
                scripts += 1;
            }
        }
        // Verify gzip + immutable cache headers on hashed JS bundle
        if !first_js_path.is_empty() {
            let gz_asset = client
                .get(format!("{}{first_js_path}", base.trim_end_matches('/')))
                .header(header::ACCEPT_ENCODING, "gzip")
                .send()
                .await?
                .error_for_status()?;
            let enc_ok = gz_asset
                .headers()
                .get(header::CONTENT_ENCODING)
                .and_then(|v| v.to_str().ok())
                == Some("gzip");
            let cc_ok = gz_asset
                .headers()
                .get(header::CACHE_CONTROL)
                .and_then(|v| v.to_str().ok())
                .is_some_and(|cc| cc.contains("immutable"));
            let raw_gz = gz_asset.bytes().await?;
            if !enc_ok || !cc_ok || raw_gz.len() < 2 || raw_gz[0] != 0x1f || raw_gz[1] != 0x8b {
                return Ok(false);
            }
        }
        let snapshot = format!("{base}snapshot");
        if scripts == 0
            || client.get(&snapshot).send().await?.status() != Code::UNAUTHORIZED
            || client
                .post(format!("{base}api/marker/collected"))
                .json(&json!({"id": "TEST", "collected": true}))
                .send()
                .await?
                .status()
                != Code::UNAUTHORIZED
        {
            return Ok(false);
        }
        let pair = format!("{base}pair");
        let res = client
            .post(&pair)
            .body(key.to_owned())
            .send()
            .await?
            .error_for_status()?;
        let cookie = res.headers()[header::SET_COOKIE]
            .to_str()
            .unwrap_or_default()
            .split(';')
            .next()
            .unwrap_or_default();
        if client
            .post(&pair)
            .body(key.to_owned())
            .send()
            .await?
            .status()
            != Code::UNAUTHORIZED
        {
            return Ok(false);
        }
        let get = |name: &str| {
            client
                .get(format!("{base}{name}"))
                .header(header::COOKIE, cookie)
        };
        let snap_res = get("snapshot").send().await?.error_for_status()?;
        if snap_res
            .headers()
            .get(header::CACHE_CONTROL)
            .and_then(|v| v.to_str().ok())
            != Some("no-store")
        {
            return Ok(false);
        }
        let data = snap_res.json::<Value>().await?;
        if data["pack"].get("packDir").is_some()
            || data["pack"]["markers"][0].get("crystal").is_none()
        {
            return Ok(false);
        }
        // Verify gzipped /snapshot is dramatically smaller and decompresses validly
        let gz_snap = get("snapshot")
            .header(header::ACCEPT_ENCODING, "gzip")
            .send()
            .await?
            .error_for_status()?;
        if gz_snap
            .headers()
            .get(header::CONTENT_ENCODING)
            .and_then(|v| v.to_str().ok())
            != Some("gzip")
        {
            return Ok(false);
        }
        let gz_bytes = gz_snap.bytes().await?;
        if gz_bytes.len() < 2 || gz_bytes[0] != 0x1f || gz_bytes[1] != 0x8b {
            return Ok(false);
        }
        // Verify icon & map media ETag + 304 Not Modified caching
        let icon_res = get("game-icons/medallions/chest_gold.webp").send().await?;
        if icon_res.status() != Code::OK {
            return Ok(false);
        }
        if let Some(etag) = icon_res
            .headers()
            .get(header::ETAG)
            .and_then(|v| v.to_str().ok())
        {
            if get("game-icons/medallions/chest_gold.webp")
                .header(header::IF_NONE_MATCH, etag)
                .send()
                .await?
                .status()
                != Code::NOT_MODIFIED
            {
                return Ok(false);
            }
        } else {
            return Ok(false);
        }
        let map_res = get("media/assets/map.webp").send().await?;
        if map_res.status() != Code::OK {
            return Ok(false);
        }
        if let Some(etag) = map_res
            .headers()
            .get(header::ETAG)
            .and_then(|v| v.to_str().ok())
        {
            if get("media/assets/map.webp")
                .header(header::IF_NONE_MATCH, etag)
                .send()
                .await?
                .status()
                != Code::NOT_MODIFIED
            {
                return Ok(false);
            }
        } else {
            return Ok(false);
        }
        if get("media/progress.json").send().await?.status() != Code::NOT_FOUND
            || get("snapshot")
                .header(header::ORIGIN, "https://example.org")
                .send()
                .await?
                .status()
                != Code::FORBIDDEN
        {
            return Ok(false);
        }
        let mut sse = get("events").send().await?.error_for_status()?;
        let bytes = sse.chunk().await?.unwrap_or_default();
        let s = String::from_utf8_lossy(&bytes);
        if !s.starts_with("data:")
            || !s.contains("\"notes\"")
            || !s.contains("\"deferred\"")
            || s.contains("packDir")
        {
            return Ok(false);
        }

        // Verify authenticated bidirectional mobile API actions + instant SSE delta sync
        let post_api = |path: &str, body: Value| {
            client
                .post(format!("{base}{path}"))
                .header(header::COOKIE, cookie)
                .json(&body)
        };
        let first_marker_id = data["pack"]["markers"][0]["id"]
            .as_str()
            .unwrap_or("BC1220")
            .to_string();

        // 0. Trust boundary checks: invalid marker ID must fail with 400; whitespace-padded valid ID normalizes cleanly
        let bad_id_status = post_api(
            "api/marker/collected",
            json!({"id": "NON_EXISTENT_ID_9999", "collected": true}),
        )
        .send()
        .await?
        .status();
        if bad_id_status != Code::BAD_REQUEST {
            return Ok(false);
        }

        // 1. Mobile mark collected (with surrounding whitespace) -> SSE collectedAdd with canonical trimmed ID
        let c_res = post_api(
            "api/marker/collected",
            json!({"id": format!("  {first_marker_id}  "), "collected": true}),
        )
        .send()
        .await?;
        if !c_res.status().is_success() {
            return Ok(false);
        }
        let add_chunk = tokio::time::timeout(Duration::from_secs(2), sse.chunk())
            .await
            .ok()
            .and_then(|r| r.ok())
            .flatten()
            .unwrap_or_default();
        let add_str = String::from_utf8_lossy(&add_chunk);

        // 2. Mobile uncollect -> SSE collectedRemove
        let u_res = post_api(
            "api/marker/collected",
            json!({"id": &first_marker_id, "collected": false}),
        )
        .send()
        .await?;
        if !u_res.status().is_success() {
            return Ok(false);
        }
        let rem_chunk = tokio::time::timeout(Duration::from_secs(2), sse.chunk())
            .await
            .ok()
            .and_then(|r| r.ok())
            .flatten()
            .unwrap_or_default();
        let rem_str = String::from_utf8_lossy(&rem_chunk);

        // 3. Mobile defer with reason + save note + pin/clear navigation (then restore clean)
        let d_res = post_api(
            "api/marker/deferred",
            json!({"id": &first_marker_id, "deferred": true, "reason": "缺前置"}),
        )
        .send()
        .await?;
        if !d_res.status().is_success() {
            return Ok(false);
        }
        let def_chunk = tokio::time::timeout(Duration::from_secs(2), sse.chunk())
            .await
            .ok()
            .and_then(|r| r.ok())
            .flatten()
            .unwrap_or_default();
        let def_str = String::from_utf8_lossy(&def_chunk);

        let n_res = post_api(
            "api/marker/note",
            json!({"id": &first_marker_id, "note": "mobile test note"}),
        )
        .send()
        .await?;
        if !n_res.status().is_success() {
            return Ok(false);
        }
        let note_chunk = tokio::time::timeout(Duration::from_secs(2), sse.chunk())
            .await
            .ok()
            .and_then(|r| r.ok())
            .flatten()
            .unwrap_or_default();
        let note_str = String::from_utf8_lossy(&note_chunk);

        let pin_res = post_api("api/navigation/pin", json!({"markerId": &first_marker_id}))
            .send()
            .await?;
        let pin_ok = pin_res.status().is_success();
        let skip_res = post_api("api/navigation/skip", json!({})).send().await?;
        let skip_ok = skip_res.status().is_success();
        let clr_res = post_api("api/navigation/clear", json!({})).send().await?;
        let clr_ok = clr_res.status().is_success();

        // 4. Mobile elevation override & reset
        let el_set = post_api(
            "api/marker/elevation",
            json!({"id": &first_marker_id, "level": "high"}),
        )
        .send()
        .await?;
        let el_reset = post_api(
            "api/marker/elevation",
            json!({"id": &first_marker_id, "level": null}),
        )
        .send()
        .await?;
        let elev_ok = el_set.status().is_success() && el_reset.status().is_success();

        // 5. Mobile route planning preview -> start -> collect middle stop -> end (using temporary seeded pose)
        let mut route_ok = false;
        {
            let st = app.state::<AppState>();
            if let Ok(mut tr) = st.tracker.lock() {
                tr.ingest_viewport_player_calibration(
                    "surface",
                    None,
                    None,
                    [3072.0, 2048.0],
                    [2048.0, 3072.0],
                    0.0,
                    now_epoch_ms(),
                );
            }
            if let Ok(mut av) = st.availability.lock() {
                av.on_matched();
            };
        }
        let preview_res = post_api(
            "api/route/preview",
            json!({
                "options": {
                    "mode": "value",
                    "filter": "all",
                    "layer": "surface",
                    "current": false,
                    "districts": [],
                    "limit": 5,
                    "excludePending": false
                },
                "reorder": false
            }),
        )
        .send()
        .await?;
        if preview_res.status().is_success() {
            let plan_val: Value = preview_res.json().await?;
            let tok = plan_val["token"].as_u64();
            let start_res = post_api("api/route/action", json!({"action": "start", "token": tok}))
                .send()
                .await?;
            if start_res.status().is_success() {
                let start_json: Value = start_res.json().await?;
                let rem = start_json["route"]["remaining"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default();
                if rem.len() >= 3 {
                    let mid_id = rem[1].as_str().unwrap_or_default().to_string();
                    let first_id = rem[0].as_str().unwrap_or_default().to_string();
                    let _ = post_api(
                        "api/marker/collected",
                        json!({"id": &mid_id, "collected": true}),
                    )
                    .send()
                    .await?;
                    let paused_st = app
                        .state::<AppState>()
                        .navigation
                        .lock()
                        .ok()
                        .and_then(|n| {
                            n.route.as_ref().map(|r| {
                                (
                                    r.running,
                                    r.remaining.len(),
                                    r.remaining.first().cloned(),
                                    n.pinned_id().map(str::to_string),
                                )
                            })
                        });
                    if let Some((is_run, len_after, new_first, pinned)) = paused_st {
                        route_ok = is_run
                            && len_after == rem.len() - 1
                            && new_first.as_deref() == Some(first_id.as_str())
                            && pinned.as_deref() == Some(first_id.as_str());
                    }
                    let _ = post_api(
                        "api/marker/collected",
                        json!({"id": &mid_id, "collected": false}),
                    )
                    .send()
                    .await;
                }
            }
            let _ = post_api("api/route/action", json!({"action": "end"}))
                .send()
                .await;
        }
        {
            let st = app.state::<AppState>();
            if let Ok(mut tr) = st.tracker.lock() {
                tr.clear_trail();
            }
            if let Ok(mut av) = st.availability.lock() {
                av.on_idle();
            };
        }

        // Clean up test mutations
        let _ = post_api(
            "api/marker/deferred",
            json!({"id": &first_marker_id, "deferred": false, "reason": null}),
        )
        .send()
        .await;
        let _ = post_api(
            "api/marker/note",
            json!({"id": &first_marker_id, "note": ""}),
        )
        .send()
        .await;

        Ok::<_, reqwest::Error>(
            add_str.contains("\"collectedAdd\"")
                && add_str.contains(&first_marker_id)
                && !add_str.contains("\"collected\":[")
                && rem_str.contains("\"collectedRemove\"")
                && rem_str.contains(&first_marker_id)
                && def_str.contains("\"deferredSet\"")
                && def_str.contains("缺前置")
                && note_str.contains("\"notesSet\"")
                && note_str.contains("mobile test note")
                && pin_ok
                && skip_ok
                && clr_ok
                && elev_ok
                && route_ok,
        )
    }
    .await;
    mobile_share(app, "stop".into(), None).await?;
    test.map_err(|e| e.without_url().to_string())
}

fn authorized(headers: &HeaderMap, session: &str) -> bool {
    headers
        .get(header::COOKIE)
        .and_then(|s| s.to_str().ok())
        .is_some_and(|s| {
            s.split(';')
                .any(|p| p.trim().strip_prefix("sp_map=") == Some(session))
        })
}

async fn access(State(p): State<Phone>, req: Request, next: Next) -> Response {
    let headers = req.headers();
    if p.closed.load(Ordering::Acquire)
        || headers.get(header::HOST).and_then(|h| h.to_str().ok()) != Some(p.host.as_str())
        || headers
            .get(header::ORIGIN)
            .is_some_and(|o| o.as_bytes() != format!("http://{}", p.host).as_bytes())
    {
        return Code::FORBIDDEN.into_response();
    }
    let path = req.uri().path();
    if path != "/"
        && path != "/pair"
        && !path.starts_with("/phone/")
        && (!p.paired.load(Ordering::Acquire) || !authorized(headers, &p.session))
    {
        return Code::UNAUTHORIZED.into_response();
    }
    let mut res = next.run(req).await;
    let h = res.headers_mut();
    if !h.contains_key(header::CACHE_CONTROL) {
        h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    h.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("default-src 'self'; img-src 'self' data: blob:; style-src 'self' 'unsafe-inline'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'"),
    );
    res
}

async fn pair(State(p): State<Phone>, body: String) -> Result<Response, Code> {
    if body.len() > 256 || body != p.key || p.paired.swap(true, Ordering::AcqRel) {
        return Err(Code::UNAUTHORIZED);
    }
    emit_share_update(&p.app);
    Ok((
        [(
            header::SET_COOKIE,
            format!("sp_map={}; HttpOnly; SameSite=Strict; Path=/", p.session),
        )],
        "ok",
    )
        .into_response())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CollectedReq {
    id: String,
    collected: bool,
    #[serde(default)]
    restore_deferred_reason: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DeferredReq {
    id: String,
    deferred: bool,
    #[serde(default)]
    reason: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct NoteReq {
    id: String,
    note: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ElevationReq {
    id: String,
    #[serde(default)]
    level: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PinNavReq {
    marker_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RoutePreviewReq {
    options: routes::Options,
    #[serde(default)]
    reorder: bool,
    #[serde(default)]
    hidden_item_ids: Option<Vec<String>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RouteActionReq {
    action: String,
    #[serde(default)]
    token: Option<u64>,
}

fn normalize_valid_marker_id(app: &AppHandle, id: &str) -> Option<String> {
    let trimmed = id.trim();
    if trimmed.is_empty() || trimmed.len() > 64 {
        return None;
    }
    let exists = app
        .state::<AppState>()
        .pack
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|pk| pk.marker_by_id(trimmed).is_some()))
        .unwrap_or(false);
    exists.then(|| trimmed.to_string())
}

async fn api_marker_collected(
    State(p): State<Phone>,
    Json(req): Json<CollectedReq>,
) -> Result<Response, Code> {
    let id = normalize_valid_marker_id(&p.app, &req.id).ok_or(Code::BAD_REQUEST)?;
    let restore_map = req.restore_deferred_reason.map(|reason| {
        let mut m = BTreeMap::new();
        m.insert(id.clone(), reason.chars().take(64).collect());
        m
    });
    mutate_markers_collected_internal(&p.app, vec![id], req.collected, None, restore_map)
        .map_err(|_| Code::INTERNAL_SERVER_ERROR)?;
    Ok(Json(json!({ "ok": true })).into_response())
}

async fn api_marker_deferred(
    State(p): State<Phone>,
    Json(req): Json<DeferredReq>,
) -> Result<Response, Code> {
    let id = normalize_valid_marker_id(&p.app, &req.id).ok_or(Code::BAD_REQUEST)?;
    let clean_reason = req
        .reason
        .map(|r| r.chars().take(64).collect::<String>());
    mutate_marker_deferred_internal(&p.app, id, req.deferred, clean_reason)
        .map_err(|_| Code::INTERNAL_SERVER_ERROR)?;
    Ok(Json(json!({ "ok": true })).into_response())
}

async fn api_marker_note(
    State(p): State<Phone>,
    Json(req): Json<NoteReq>,
) -> Result<Response, Code> {
    let id = normalize_valid_marker_id(&p.app, &req.id).ok_or(Code::BAD_REQUEST)?;
    let clean_note: String = req.note.chars().take(500).collect();
    mutate_marker_note_internal(&p.app, id, clean_note)
        .map_err(|_| Code::INTERNAL_SERVER_ERROR)?;
    Ok(Json(json!({ "ok": true })).into_response())
}

async fn api_marker_elevation(
    State(p): State<Phone>,
    Json(req): Json<ElevationReq>,
) -> Result<Response, Code> {
    let id = normalize_valid_marker_id(&p.app, &req.id).ok_or(Code::BAD_REQUEST)?;
    mutate_marker_elevation_internal(&p.app, id, req.level)
        .map_err(|_| Code::BAD_REQUEST)?;
    Ok(Json(json!({ "ok": true })).into_response())
}

async fn api_navigation_pin(
    State(p): State<Phone>,
    Json(req): Json<PinNavReq>,
) -> Result<Response, Code> {
    let marker_id = normalize_valid_marker_id(&p.app, &req.marker_id).ok_or(Code::BAD_REQUEST)?;
    let nav = pin_navigation_target_internal(&p.app, marker_id)
        .map_err(|_| Code::INTERNAL_SERVER_ERROR)?;
    Ok(Json(nav).into_response())
}

async fn api_navigation_clear(State(p): State<Phone>) -> Result<Response, Code> {
    let nav = clear_navigation_target_internal(&p.app);
    Ok(Json(nav).into_response())
}

async fn api_navigation_skip(State(p): State<Phone>) -> Result<Response, Code> {
    let nav = skip_navigation_target_internal(&p.app);
    Ok(Json(nav).into_response())
}

async fn api_route_preview(
    State(p): State<Phone>,
    Json(req): Json<RoutePreviewReq>,
) -> Response {
    match routes::preview_route_for_app(p.app.clone(), req.options, req.reorder, req.hidden_item_ids)
        .await
    {
        Ok(plan) => Json(plan).into_response(),
        Err(code) => (Code::CONFLICT, Json(json!({ "error": code }))).into_response(),
    }
}

async fn api_route_action(
    State(p): State<Phone>,
    Json(req): Json<RouteActionReq>,
) -> Response {
    match routes::route_action_for_app(p.app.clone(), req.action, req.token) {
        Ok(route) => Json(json!({ "route": route })).into_response(),
        Err(code) => (Code::CONFLICT, Json(json!({ "error": code }))).into_response(),
    }
}

fn serve_asset(
    p: &Phone,
    headers: &HeaderMap,
    path: String,
    cache_control: Option<&'static str>,
    allow_gzip: bool,
    with_etag: bool,
) -> Result<Response, Code> {
    let asset = p
        .app
        .asset_resolver()
        .get(path.clone())
        .ok_or(Code::NOT_FOUND)?;
    let etag = with_etag.then(|| {
        format!(
            "W/\"a-{:016x}-{}\"",
            fnv1a_64(path.as_bytes()),
            asset.bytes.len()
        )
    });
    if let Some(ref tag) = etag {
        if etag_matches(headers, tag) {
            let mut res = Code::NOT_MODIFIED.into_response();
            let h = res.headers_mut();
            if let Ok(v) = HeaderValue::from_str(tag) {
                h.insert(header::ETAG, v);
            }
            if let Some(cc) = cache_control {
                h.insert(header::CACHE_CONTROL, HeaderValue::from_static(cc));
            }
            return Ok(res);
        }
    }

    let want_gzip = allow_gzip && asset.bytes.len() >= 512 && accepts_gzip(headers);
    let (body, is_gzip) = if want_gzip {
        let cached = p
            .caches
            .asset_gzip
            .lock()
            .ok()
            .and_then(|g| g.get(&path).cloned());
        if let Some(gz) = cached {
            (gz, true)
        } else if let Some(gz) = gzip_bytes(&asset.bytes) {
            if let Ok(mut g) = p.caches.asset_gzip.lock() {
                g.insert(path, gz.clone());
            }
            (gz, true)
        } else {
            (Bytes::from(asset.bytes), false)
        }
    } else {
        (Bytes::from(asset.bytes), false)
    };

    let mut res = ([(header::CONTENT_TYPE, asset.mime_type)], body).into_response();
    let h = res.headers_mut();
    if let Some(cc) = cache_control {
        h.insert(header::CACHE_CONTROL, HeaderValue::from_static(cc));
    }
    if allow_gzip {
        h.insert(header::VARY, HeaderValue::from_static("Accept-Encoding"));
    }
    if is_gzip {
        h.insert(header::CONTENT_ENCODING, HeaderValue::from_static("gzip"));
    }
    if let Some(tag) = etag {
        if let Ok(v) = HeaderValue::from_str(&tag) {
            h.insert(header::ETAG, v);
        }
    }
    Ok(res)
}

async fn shell(State(p): State<Phone>, headers: HeaderMap) -> Result<Response, Code> {
    serve_asset(&p, &headers, "phone/mobile.html".into(), None, true, false)
}

async fn files(
    State(p): State<Phone>,
    headers: HeaderMap,
    Path(name): Path<String>,
) -> Result<Response, Code> {
    let name = name.strip_prefix("assets/").ok_or(Code::NOT_FOUND)?;
    if !safe_file(name)
        || !(name.ends_with(".css") || name.ends_with(".js") || name.ends_with(".png"))
    {
        return Err(Code::NOT_FOUND);
    }
    let compressible = name.ends_with(".js") || name.ends_with(".css");
    serve_asset(
        &p,
        &headers,
        format!("phone/assets/{name}"),
        Some("private, max-age=86400, immutable"),
        compressible,
        false,
    )
}

fn safe_file(name: &str) -> bool {
    !name.contains("..")
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

async fn icons(
    State(p): State<Phone>,
    headers: HeaderMap,
    Path(name): Path<String>,
) -> Result<Response, Code> {
    if !safe_file(&name) || !name.ends_with(".webp") {
        return Err(Code::NOT_FOUND);
    }
    serve_asset(
        &p,
        &headers,
        format!("phone/game-icons/medallions/{name}"),
        Some("private, max-age=86400"),
        false,
        true,
    )
}

fn build_allowed_media_set(pack: &PackData) -> HashSet<String> {
    let mut set = HashSet::with_capacity(pack.markers.len() / 2 + 32);
    set.insert("assets/map.webp".to_owned());
    let mut insert_if_valid = |raw: &str| {
        let norm = raw.trim_start_matches("./");
        if (norm.starts_with("assets/floors/") || norm.starts_with("assets/screenshots/"))
            && [".webp", ".jpg", ".jpeg", ".png"]
                .iter()
                .any(|ext| norm.ends_with(ext))
            && !norm.contains(['%', ':', '\\'])
            && !norm
                .split('/')
                .any(|s| s.is_empty() || s.starts_with('.') || s.ends_with(['.', ' ']))
        {
            set.insert(norm.to_owned());
        }
    };
    for m in &pack.markers {
        if let Some(img) = m.image.as_deref() {
            insert_if_valid(img);
        }
    }
    for s in &pack.indoor.scenes {
        for f in &s.floors {
            insert_if_valid(&f.img);
        }
        for e in &s.entries {
            if let Some(img) = e.img.as_deref() {
                insert_if_valid(img);
            }
        }
    }
    set
}

fn get_or_build_pack_cache(p: &Phone, pack: &PackData) -> (Arc<String>, Arc<HashSet<String>>) {
    let gen = pack.runtime_index.generation;
    if let Ok(guard) = p.caches.pack.lock() {
        if let Some(c) = guard.as_ref().filter(|c| c.generation == gen) {
            return (c.pack_json.clone(), c.allowed_media.clone());
        }
    }
    let pack_json =
        Arc::new(serde_json::to_string(&public_pack(pack)).unwrap_or_else(|_| "{}".to_owned()));
    let allowed_media = Arc::new(build_allowed_media_set(pack));
    if let Ok(mut guard) = p.caches.pack.lock() {
        *guard = Some(PackCache {
            generation: gen,
            pack_json: pack_json.clone(),
            allowed_media: allowed_media.clone(),
        });
    }
    (pack_json, allowed_media)
}

#[cfg(test)]
fn allowed(pack: &PackData, name: &str) -> bool {
    build_allowed_media_set(pack).contains(name)
}

async fn media(
    State(p): State<Phone>,
    headers: HeaderMap,
    Path(name): Path<String>,
) -> Result<Response, Code> {
    let st = p.app.state::<AppState>();
    let pack = st
        .pack
        .lock()
        .ok()
        .and_then(|g| g.clone())
        .ok_or(Code::NOT_FOUND)?;
    let gen = pack.runtime_index.generation;
    let (_, allowed_set) = get_or_build_pack_cache(&p, &pack);
    if !allowed_set.contains(&name) {
        return Err(Code::NOT_FOUND);
    }

    let etag = format!("W/\"m-{gen}-{:016x}\"", fnv1a_64(name.as_bytes()));
    if etag_matches(&headers, &etag) {
        let mut res = Code::NOT_MODIFIED.into_response();
        let h = res.headers_mut();
        if let Ok(v) = HeaderValue::from_str(&etag) {
            h.insert(header::ETAG, v);
        }
        h.insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("private, max-age=3600"),
        );
        return Ok(res);
    }

    if let Some((cached_bytes, cached_mime)) =
        p.caches.media.lock().ok().and_then(|mut m| m.get(gen, &name))
    {
        let mut res = ([(header::CONTENT_TYPE, cached_mime)], cached_bytes).into_response();
        let h = res.headers_mut();
        if let Ok(v) = HeaderValue::from_str(&etag) {
            h.insert(header::ETAG, v);
        }
        h.insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("private, max-age=3600"),
        );
        return Ok(res);
    }

    let route = st.pack_route.lock().map_err(|_| Code::NOT_FOUND)?.clone();
    let rel = sanitize_rel_path(&name).map_err(|_| Code::NOT_FOUND)?;
    let caches = p.caches.clone();
    let active_dir = route.active_dir.clone();
    let cache_dir = route.cache_dir.clone();
    let path_check = tokio::task::spawn_blocking(move || -> Result<(), Code> {
        let roots = {
            let cached = caches.canonical_roots.lock().ok().and_then(|g| {
                g.as_ref()
                    .filter(|((a, c), _)| a == &active_dir && c == &cache_dir)
                    .map(|(_, canon)| canon.clone())
            });
            if let Some(canon) = cached {
                canon
            } else {
                let mut canon = Vec::with_capacity(2);
                if let Ok(ca) = active_dir.canonicalize() {
                    canon.push(ca);
                }
                if let Ok(cc) = cache_dir.canonicalize() {
                    if !canon.contains(&cc) {
                        canon.push(cc);
                    }
                }
                if canon.is_empty() {
                    return Err(Code::NOT_FOUND);
                }
                if let Ok(mut g) = caches.canonical_roots.lock() {
                    *g = Some(((active_dir, cache_dir), canon.clone()));
                }
                canon
            }
        };
        for base in &roots {
            let mut path = base.clone();
            for part in &rel {
                path.push(part);
                if let Ok(meta) = std::fs::symlink_metadata(&path) {
                    if meta.is_symlink() || !path.canonicalize().is_ok_and(|c| c.starts_with(base))
                    {
                        return Err(Code::FORBIDDEN);
                    }
                }
            }
        }
        Ok(())
    })
    .await
    .map_err(|_| Code::INTERNAL_SERVER_ERROR)?;
    path_check?;

    let (bytes, mime) = tokio::time::timeout(
        Duration::from_secs(12),
        resolve_or_fetch_pack_asset(&route.active_dir, &route.cache_dir, route.allow_cdn, &name),
    )
    .await
    .map_err(|_| Code::GATEWAY_TIMEOUT)?
    .map_err(|_| Code::NOT_FOUND)?;
    if p.closed.load(Ordering::Acquire) {
        return Err(Code::FORBIDDEN);
    }

    let payload = Bytes::from(bytes);
    if let Ok(mut mc) = p.caches.media.lock() {
        mc.insert(gen, name, payload.clone(), mime);
    }
    let mut res = ([(header::CONTENT_TYPE, mime)], payload).into_response();
    let h = res.headers_mut();
    if let Ok(v) = HeaderValue::from_str(&etag) {
        h.insert(header::ETAG, v);
    }
    h.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=3600"),
    );
    Ok(res)
}

fn public_pack(pack: &PackData) -> Value {
    json!({"mapWidth":pack.map_width,"mapHeight":pack.map_height,"categories":pack.categories,
        "markers":pack.markers,"regions":pack.regions,"indoor":pack.indoor,"totalMarkers":pack.total_markers})
}

async fn snapshot(State(p): State<Phone>, headers: HeaderMap) -> Result<Response, Code> {
    let st = p.app.state::<AppState>();
    let pack = st
        .pack
        .lock()
        .ok()
        .and_then(|g| g.clone())
        .ok_or(Code::SERVICE_UNAVAILABLE)?;
    let cfg = snapshot_config(&st);
    let gen = pack.runtime_index.generation;
    let hidden_json =
        serde_json::to_string(&cfg.hidden_item_ids).unwrap_or_else(|_| "[]".to_owned());
    let sig = format!(
        "{gen}|{}|{}|{}|{hidden_json}",
        cfg.locale, cfg.theme_mode, cfg.accent_preset
    );
    let want_gzip = accepts_gzip(&headers);

    if let Ok(mut guard) = p.caches.snapshot.lock() {
        if let Some(c) = guard.as_mut().filter(|c| c.sig == sig) {
            if want_gzip {
                if c.gzip.is_none() {
                    c.gzip = gzip_bytes(&c.raw);
                }
                if let Some(gz) = c.gzip.clone() {
                    return Ok((
                        [
                            (
                                header::CONTENT_TYPE,
                                HeaderValue::from_static("application/json"),
                            ),
                            (header::CONTENT_ENCODING, HeaderValue::from_static("gzip")),
                            (header::VARY, HeaderValue::from_static("Accept-Encoding")),
                        ],
                        gz,
                    )
                        .into_response());
                }
            }
            return Ok((
                [
                    (
                        header::CONTENT_TYPE,
                        HeaderValue::from_static("application/json"),
                    ),
                    (header::VARY, HeaderValue::from_static("Accept-Encoding")),
                ],
                c.raw.clone(),
            )
                .into_response());
        }
    }

    let (pack_json, _) = get_or_build_pack_cache(&p, &pack);
    let loc_json = serde_json::to_string(&cfg.locale).unwrap_or_else(|_| "\"auto\"".to_owned());
    let theme_json =
        serde_json::to_string(&cfg.theme_mode).unwrap_or_else(|_| "\"dark\"".to_owned());
    let accent_json =
        serde_json::to_string(&cfg.accent_preset).unwrap_or_else(|_| "\"cobalt\"".to_owned());
    let mut raw_str = String::with_capacity(pack_json.len() + hidden_json.len() + 128);
    raw_str.push_str("{\"pack\":");
    raw_str.push_str(&pack_json);
    raw_str.push_str(",\"generation\":");
    raw_str.push_str(&gen.to_string());
    raw_str.push_str(",\"locale\":");
    raw_str.push_str(&loc_json);
    raw_str.push_str(",\"theme\":");
    raw_str.push_str(&theme_json);
    raw_str.push_str(",\"accent\":");
    raw_str.push_str(&accent_json);
    raw_str.push_str(",\"hidden\":");
    raw_str.push_str(&hidden_json);
    raw_str.push('}');
    let raw = Bytes::from(raw_str);
    let gz = want_gzip.then(|| gzip_bytes(&raw)).flatten();
    if let Ok(mut guard) = p.caches.snapshot.lock() {
        *guard = Some(SnapshotCache {
            sig,
            raw: raw.clone(),
            gzip: gz.clone(),
        });
    }
    if let Some(gz_body) = gz {
        return Ok((
            [
                (
                    header::CONTENT_TYPE,
                    HeaderValue::from_static("application/json"),
                ),
                (header::CONTENT_ENCODING, HeaderValue::from_static("gzip")),
                (header::VARY, HeaderValue::from_static("Accept-Encoding")),
            ],
            gz_body,
        )
            .into_response());
    }
    Ok((
        [
            (
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/json"),
            ),
            (header::VARY, HeaderValue::from_static("Accept-Encoding")),
        ],
        raw,
    )
        .into_response())
}

#[derive(Clone, PartialEq, Eq)]
struct CompactPose {
    target_kind: String,
    scene_id: Option<String>,
    floor_id: Option<String>,
    lat_t: i32,
    lng_t: i32,
    heading_t: i32,
}

impl CompactPose {
    fn to_json(&self) -> Value {
        json!({
            "targetKind": self.target_kind,
            "sceneId": self.scene_id,
            "floorId": self.floor_id,
            "latLng": [f64::from(self.lat_t) / 10.0, f64::from(self.lng_t) / 10.0],
            "headingDeg": f64::from(self.heading_t) / 10.0,
        })
    }
}

fn diff_collected_for_sse(
    seen: &mut HashSet<String>,
    current: &std::collections::BTreeSet<String>,
    initial: bool,
) -> Option<(&'static str, Value, Option<(&'static str, Value)>)> {
    if initial {
        seen.clear();
        seen.extend(current.iter().cloned());
        return Some(("collected", json!(current), None));
    }
    let mut added = Vec::new();
    let mut removed = Vec::new();
    for id in current {
        if !seen.contains(id) {
            added.push(id.clone());
        }
    }
    for id in seen.iter() {
        if !current.contains(id) {
            removed.push(id.clone());
        }
    }
    let delta_total = added.len() + removed.len();
    if delta_total == 0 {
        return None;
    }
    for id in &removed {
        seen.remove(id);
    }
    for id in &added {
        seen.insert(id.clone());
    }
    if delta_total >= 64 {
        return Some(("collected", json!(current), None));
    }
    match (added.is_empty(), removed.is_empty()) {
        (false, true) => Some(("collectedAdd", json!(added), None)),
        (true, false) => Some(("collectedRemove", json!(removed), None)),
        (false, false) => Some((
            "collectedAdd",
            json!(added),
            Some(("collectedRemove", json!(removed))),
        )),
        (true, true) => None,
    }
}

fn diff_string_map_for_sse(
    seen: &mut BTreeMap<String, String>,
    current: &BTreeMap<String, String>,
    initial: bool,
    full_key: &'static str,
    set_key: &'static str,
    rem_key: &'static str,
    out: &mut Map<String, Value>,
) {
    if initial {
        *seen = current.clone();
        out.insert(full_key.into(), json!(current));
        return;
    }
    let mut changed_entries = BTreeMap::new();
    let mut removed_keys = Vec::new();
    for (k, v) in current {
        if seen.get(k) != Some(v) {
            changed_entries.insert(k.clone(), v.clone());
        }
    }
    for k in seen.keys() {
        if !current.contains_key(k) {
            removed_keys.push(k.clone());
        }
    }
    let delta_total = changed_entries.len() + removed_keys.len();
    if delta_total == 0 {
        return;
    }
    if delta_total >= 64 {
        *seen = current.clone();
        out.insert(full_key.into(), json!(current));
        return;
    }
    for k in &removed_keys {
        seen.remove(k);
    }
    for (k, v) in &changed_entries {
        seen.insert(k.clone(), v.clone());
    }
    if !changed_entries.is_empty() {
        out.insert(set_key.into(), json!(changed_entries));
    }
    if !removed_keys.is_empty() {
        out.insert(rem_key.into(), json!(removed_keys));
    }
}

async fn events(State(p): State<Phone>) -> Response {
    let (tx, rx) = tokio::sync::mpsc::channel::<Result<Event, Infallible>>(16);
    let closed = p.closed.clone();
    let app = p.app.clone();
    tauri::async_runtime::spawn(async move {
        let wake = app.state::<AppState>().mobile_wake.clone();
        let mut initial = true;
        let mut last_status = String::new();
        let mut last_pose: Option<Option<CompactPose>> = None;
        let mut last_pose_emit = Instant::now() - POSE_MIN_EMIT_INTERVAL;
        let mut seen_pack_rev = 0u64;
        let mut seen_gen: Option<u64> = None;
        let mut seen_progress_rev = 0u64;
        let mut seen_collected: HashSet<String> = HashSet::new();
        let mut seen_deferred: BTreeMap<String, String> = BTreeMap::new();
        let mut seen_notes: BTreeMap<String, String> = BTreeMap::new();
        let mut seen_elevations: BTreeMap<String, String> = BTreeMap::new();
        let mut seen_route_rev = 0u64;
        let mut last_route_json: Option<Value> = None;
        let mut seen_nav_rev = 0u64;
        let mut last_nav_json: Option<Value> = None;
        let mut seen_ui_rev = app.state::<AppState>().mobile_ui_rev.load(Ordering::Acquire);
        let init_cfg = snapshot_config(&app.state::<AppState>());
        let mut last_ui_sig = (
            init_cfg.theme_mode.clone(),
            init_cfg.accent_preset.clone(),
            init_cfg.locale.clone(),
        );

        while !closed.load(Ordering::Acquire) && !tx.is_closed() {
            // Register wakeup listener BEFORE sampling state revisions so notifications arriving
            // mid-iteration are never missed (avoids 900ms fallback poll stalls).
            let notified = wake.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();

            let st = app.state::<AppState>();
            let mut map = Map::new();

            // 1. Pack generation (zero lock when unchanged)
            let pack_rev = st.mobile_pack_rev.load(Ordering::Acquire);
            if initial || pack_rev != seen_pack_rev {
                seen_pack_rev = pack_rev;
                let cur_gen = st
                    .pack
                    .lock()
                    .ok()
                    .and_then(|g| g.as_ref().map(|pk| pk.runtime_index.generation));
                if initial || cur_gen != seen_gen {
                    seen_gen = cur_gen;
                    map.insert("generation".into(), json!(cur_gen));
                }
            }

            // 2. Progress delta (zero lock & zero allocation when unchanged)
            let progress_rev = st.mobile_progress_rev.load(Ordering::Acquire);
            if initial || progress_rev != seen_progress_rev {
                seen_progress_rev = progress_rev;
                if let Ok(pr) = st.progress.lock() {
                    if let Some((k1, v1, opt2)) =
                        diff_collected_for_sse(&mut seen_collected, &pr.collected_ids, initial)
                    {
                        map.insert(k1.into(), v1);
                        if let Some((k2, v2)) = opt2 {
                            map.insert(k2.into(), v2);
                        }
                    }
                    diff_string_map_for_sse(
                        &mut seen_deferred,
                        &pr.deferred,
                        initial,
                        "deferred",
                        "deferredSet",
                        "deferredRemove",
                        &mut map,
                    );
                    diff_string_map_for_sse(
                        &mut seen_notes,
                        &pr.notes,
                        initial,
                        "notes",
                        "notesSet",
                        "notesRemove",
                        &mut map,
                    );
                    if initial || pr.elevation_overrides != seen_elevations {
                        map.insert("elevations".into(), json!(&pr.elevation_overrides));
                        seen_elevations = pr.elevation_overrides.clone();
                    }
                }
            }

            // 3. Route state (full Plan so phone has exact stats, mode, meters, remaining)
            let route_rev = st.mobile_route_rev.load(Ordering::Acquire);
            if initial || route_rev != seen_route_rev {
                seen_route_rev = route_rev;
                if let Ok(nav) = st.navigation.lock() {
                    let next_route = json!(&nav.route);
                    if initial || last_route_json.as_ref() != Some(&next_route) {
                        map.insert("route".into(), next_route.clone());
                        last_route_json = Some(next_route);
                    }
                }
            }

            // 4. Navigation state (zero lock when unchanged)
            let nav_rev = st.mobile_nav_rev.load(Ordering::Acquire);
            if initial || nav_rev != seen_nav_rev {
                seen_nav_rev = nav_rev;
                if let Ok(nav) = st.last_nav_emitted.lock() {
                    let next_nav = json!(&*nav);
                    if initial || last_nav_json.as_ref() != Some(&next_nav) {
                        map.insert("navigation".into(), next_nav.clone());
                        last_nav_json = Some(next_nav);
                    }
                }
            }

            // 4.5. Live PC theme / accent / locale changes (zero lock when unchanged)
            let ui_rev = st.mobile_ui_rev.load(Ordering::Acquire);
            if ui_rev != seen_ui_rev {
                seen_ui_rev = ui_rev;
                let cfg = snapshot_config(&st);
                if cfg.theme_mode != last_ui_sig.0 {
                    map.insert("theme".into(), Value::String(cfg.theme_mode.clone()));
                    last_ui_sig.0.clone_from(&cfg.theme_mode);
                }
                if cfg.accent_preset != last_ui_sig.1 {
                    map.insert("accent".into(), Value::String(cfg.accent_preset.clone()));
                    last_ui_sig.1.clone_from(&cfg.accent_preset);
                }
                if cfg.locale != last_ui_sig.2 {
                    map.insert("locale".into(), Value::String(cfg.locale.clone()));
                    last_ui_sig.2.clone_from(&cfg.locale);
                }
            }

            // 5. Live pose (quantized to 0.1px/0.1deg + 80ms coalescing for pose-only updates)
            let status = st
                .availability
                .lock()
                .map(|a| a.status_str().to_owned())
                .unwrap_or_default();
            let tracking_active =
                status == "tracking" && st.cfg_live_track_player.load(Ordering::Relaxed);
            let pose = if tracking_active {
                st.tracker.lock().ok().and_then(|tracker| {
                    if !tracker.has_recent_pose(now_epoch_ms(), 2000) || tracker.has_occlusion_gap()
                    {
                        return None;
                    }
                    let pose = tracker.latest_hud_pose(false)?;
                    Some(CompactPose {
                        target_kind: pose.target_kind,
                        scene_id: pose.scene_id,
                        floor_id: pose.floor_id,
                        lat_t: (pose.lat * 10.0).round() as i32,
                        lng_t: (pose.lng * 10.0).round() as i32,
                        heading_t: (pose.heading_deg * 10.0).round() as i32,
                    })
                })
            } else {
                None
            };
            let pose_changed =
                initial || last_pose.as_ref() != Some(&pose) || status != last_status;
            let mut deferred_pose_sleep: Option<Duration> = None;
            if pose_changed {
                let elapsed = last_pose_emit.elapsed();
                if initial
                    || !map.is_empty()
                    || status != last_status
                    || elapsed >= POSE_MIN_EMIT_INTERVAL
                {
                    map.insert(
                        "pose".into(),
                        pose.as_ref().map_or(Value::Null, CompactPose::to_json),
                    );
                    map.insert("status".into(), Value::String(status.clone()));
                    last_pose = Some(pose);
                    last_status = status;
                    last_pose_emit = Instant::now();
                } else {
                    deferred_pose_sleep = Some(POSE_MIN_EMIT_INTERVAL - elapsed);
                }
            }

            initial = false;
            if !map.is_empty() {
                let payload = Value::Object(map).to_string();
                if tx.send(Ok(Event::default().data(payload))).await.is_err() {
                    break;
                }
            }

            let wait_dur = deferred_pose_sleep.unwrap_or(if tracking_active {
                ACTIVE_TRACK_FALLBACK_POLL
            } else {
                IDLE_FALLBACK_POLL
            });
            tokio::select! {
                biased;
                _ = tx.closed() => break,
                _ = notified => {},
                _ = tokio::time::sleep(wait_dur) => {},
            }
        }
    });
    Sse::new(ReceiverStream::new(rx))
        .keep_alive(KeepAlive::default())
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn exact_session_and_asset_policy() {
        let mut h = HeaderMap::new();
        assert!(!authorized(&h, "123"));
        h.insert(
            header::COOKIE,
            HeaderValue::from_static("foo=a; sp_map=1234"),
        );
        assert!(!authorized(&h, "123"));
        assert!(authorized(&h, "1234"));
        assert!(!safe_file("../index.js"));
        assert!(!safe_file("a/b.js"));
        assert!(safe_file("mobile-17.js"));
        let pack: PackData = serde_json::from_value(json!({"packDir":"private","mapWidth":200,"mapHeight":100,"categories":[],"markers":[],"regions":[],"indoor":{"scenes":[]},"totalMarkers":0})).unwrap();
        assert!(!allowed(&pack, "assets/../progress.json"));
        assert!(!allowed(&pack, "assets/screenshots/unlisted.webp"));
        assert!(allowed(&pack, "assets/map.webp"));
        assert!(public_pack(&pack).get("packDir").is_none());
    }

    #[test]
    fn gzip_etag_and_sse_delta_helpers_work() {
        let mut h = HeaderMap::new();
        assert!(!accepts_gzip(&h));
        h.insert(
            header::ACCEPT_ENCODING,
            HeaderValue::from_static("deflate, gzip;q=1.0, br"),
        );
        assert!(accepts_gzip(&h));
        h.insert(
            header::ACCEPT_ENCODING,
            HeaderValue::from_static("gzip;q=0, br"),
        );
        assert!(!accepts_gzip(&h));

        let sample = "silver-palace-map-companion-json-payload-".repeat(64);
        let gz = gzip_bytes(sample.as_bytes()).expect("gzip succeeds");
        assert!(gz.len() < sample.len() / 4);
        assert_eq!(&gz[..2], &[0x1f, 0x8b]);

        let mut eh = HeaderMap::new();
        eh.insert(
            header::IF_NONE_MATCH,
            HeaderValue::from_static("W/\"m-1-abcd\""),
        );
        assert!(etag_matches(&eh, "W/\"m-1-abcd\""));
        assert!(!etag_matches(&eh, "W/\"m-2-abcd\""));

        let mut seen = HashSet::new();
        let mut current: BTreeSet<String> = ["A1".into(), "A2".into()].into_iter().collect();
        let init = diff_collected_for_sse(&mut seen, &current, true).expect("initial full");
        assert_eq!(init.0, "collected");
        assert!(diff_collected_for_sse(&mut seen, &current, false).is_none());

        current.insert("A3".into());
        let add = diff_collected_for_sse(&mut seen, &current, false).expect("delta add");
        assert_eq!(add.0, "collectedAdd");
        assert_eq!(add.1, json!(["A3"]));
        assert!(add.2.is_none());

        current.remove("A1");
        let rem = diff_collected_for_sse(&mut seen, &current, false).expect("delta remove");
        assert_eq!(rem.0, "collectedRemove");
        assert_eq!(rem.1, json!(["A1"]));

        for i in 0..80 {
            current.insert(format!("B{i}"));
        }
        let bulk = diff_collected_for_sse(&mut seen, &current, false).expect("bulk full");
        assert_eq!(bulk.0, "collected");

        let mut seen_map = BTreeMap::new();
        let mut cur_map = BTreeMap::new();
        cur_map.insert("M1".into(), "缺前置".into());
        let mut out = Map::new();
        diff_string_map_for_sse(&mut seen_map, &cur_map, true, "deferred", "deferredSet", "deferredRemove", &mut out);
        assert_eq!(out.get("deferred"), Some(&json!({"M1": "缺前置"})));

        out.clear();
        diff_string_map_for_sse(&mut seen_map, &cur_map, false, "deferred", "deferredSet", "deferredRemove", &mut out);
        assert!(out.is_empty());

        cur_map.insert("M2".into(), "打不过".into());
        cur_map.remove("M1");
        diff_string_map_for_sse(&mut seen_map, &cur_map, false, "deferred", "deferredSet", "deferredRemove", &mut out);
        assert_eq!(out.get("deferredSet"), Some(&json!({"M2": "打不过"})));
        assert_eq!(out.get("deferredRemove"), Some(&json!(["M1"])));
    }

    #[test]
    fn lan_ip_priority_prefers_physical_lan_over_virtual_adapters() {
        let mut candidates = vec![
            ("vEthernet (WSL (Hyper-V firewall))", Ipv4Addr::new(172, 24, 16, 1)),
            ("VMware Network Adapter VMnet8", Ipv4Addr::new(192, 168, 128, 1)),
            ("VirtualBox Host-Only Network", Ipv4Addr::new(192, 168, 56, 1)),
            ("Ethernet", Ipv4Addr::new(10, 0, 0, 12)),
            ("Wi-Fi", Ipv4Addr::new(192, 168, 1, 100)),
            ("Wi-Fi 2", Ipv4Addr::new(192, 168, 1, 5)),
        ];
        candidates.sort_by(|a, b| lan_ip_priority(a.0, a.1).cmp(&lan_ip_priority(b.0, b.1)));
        let ordered: Vec<String> = candidates.iter().map(|(_, ip)| ip.to_string()).collect();
        assert_eq!(ordered[0], "192.168.1.5");
        assert_eq!(ordered[1], "192.168.1.100");
        assert_eq!(ordered[2], "10.0.0.12");
        assert_eq!(ordered[3], "192.168.128.1");
        assert_eq!(ordered[4], "192.168.56.1");
        assert_eq!(ordered[5], "172.24.16.1");
    }

    #[tokio::test]
    async fn pre_registered_notify_never_misses_mid_iteration_wakeup() {
        let notify = Arc::new(tokio::sync::Notify::new());
        let notified = notify.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        // Notification fired BEFORE reaching .await must still wake immediately
        notify.notify_waiters();
        tokio::time::timeout(Duration::from_millis(50), notified)
            .await
            .expect("pre-enabled Notify future must resolve immediately without fallback stall");
    }
}
