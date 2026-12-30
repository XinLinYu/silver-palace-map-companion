use crate::updater::{sha256_hex_bytes, sha256_hex_file};
use image::{imageops, RgbaImage};
use ort::{session::Session, value::TensorRef};
use std::{
    collections::HashMap,
    fs,
    io::{Cursor, Read},
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
    time::{Duration, SystemTime},
};

const MODEL: &str = "https://huggingface.co/PaddlePaddle/PP-OCRv5_mobile_rec_onnx/resolve/ed152b8b495f84de93cda5709d768548a9127622";
const ORT: &str = "https://github.com/microsoft/onnxruntime/releases/download/v1.24.4/onnxruntime-win-x64-1.24.4.zip";
const ZIP_HASH: &str = "d2319fddfb6ea4db99ccc4b60c85c517bcd855721f5daa6a06d40d7cb2ee2357";
const FILES: [(&str, &str, usize); 3] = [
    (
        "inference.yml",
        "5dfeb2777f6d0db8177d8128a8acfcf6e6276dc4ac73ea3bf0dc06d6a5e85d8e",
        148345,
    ),
    (
        "inference.onnx",
        "da72dc72ca4dc220df0dfde68c1dedc31c58d3e76a25871122e5056227d50092",
        16534782,
    ),
    (
        "onnxruntime.dll",
        "b95efb2113b603bbbf3f191061c5516a871ed546893c820e4f3b7b6c358dbf2a",
        14203464,
    ),
];

type VerifiedStamps = [(u64, Option<SystemTime>); 3];

fn ready_cache() -> &'static Mutex<HashMap<PathBuf, VerifiedStamps>> {
    static CACHE: OnceLock<Mutex<HashMap<PathBuf, VerifiedStamps>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn read_file_stamps(dir: &Path) -> Option<VerifiedStamps> {
    let mut stamps = [(0u64, None); 3];
    for (idx, (file, _, size)) in FILES.iter().enumerate() {
        let meta = dir.join(file).metadata().ok()?;
        if meta.len() != *size as u64 {
            return None;
        }
        stamps[idx] = (meta.len(), meta.modified().ok());
    }
    Some(stamps)
}

pub fn ready(dir: &Path) -> bool {
    let Some(stamps) = read_file_stamps(dir) else {
        if let Ok(mut cache) = ready_cache().lock() {
            cache.remove(dir);
        }
        return false;
    };
    if let Ok(cache) = ready_cache().lock() {
        if cache.get(dir) == Some(&stamps) {
            return true;
        }
    }
    let verified = FILES
        .iter()
        .all(|(file, hash, _)| sha256_hex_file(&dir.join(file)).is_ok_and(|v| v == *hash));
    if let Ok(mut cache) = ready_cache().lock() {
        if verified {
            cache.insert(dir.to_path_buf(), stamps);
        } else {
            cache.remove(dir);
        }
    }
    verified
}

pub fn clear_cache(dir: &Path) -> Result<usize, String> {
    if let Ok(mut cache) = ready_cache().lock() {
        cache.remove(dir);
    }
    let mut removed = 0usize;
    let mut dll_locked = false;
    for (file, _, _) in FILES {
        let path = dir.join(file);
        if path.exists() {
            match fs::remove_file(&path) {
                Ok(()) => removed += 1,
                Err(e) if file.ends_with(".dll") && matches!(e.raw_os_error(), Some(5 | 32)) => {
                    dll_locked = true;
                }
                Err(e) => return Err(format!("无法删除 {file}: {e}")),
            }
        }
    }
    if dll_locked && removed == 0 {
        return Err("onnxruntime.dll 已被当前进程加载，请重启应用后再彻底清理".into());
    }
    Ok(removed)
}

async fn download(
    client: &reqwest::Client,
    url: &str,
    limit: usize,
    hash: &str,
    mut received: impl FnMut(usize),
) -> Result<Vec<u8>, String> {
    let mut response = tokio::time::timeout(Duration::from_secs(12), client.get(url).send())
        .await
        .map_err(|_| "connection timeout".to_owned())?
        .and_then(|r| r.error_for_status())
        .map_err(|e| e.without_url().to_string())?;
    if response.content_length().is_some_and(|n| n != limit as u64) {
        return Err("size mismatch".into());
    }
    let mut bytes = Vec::with_capacity(limit);
    while let Some(chunk) = tokio::time::timeout(Duration::from_secs(15), response.chunk())
        .await
        .map_err(|_| "download timeout".to_owned())?
        .map_err(|e| e.without_url().to_string())?
    {
        if bytes.len() + chunk.len() > limit {
            return Err("size mismatch".into());
        }
        bytes.extend_from_slice(&chunk);
        received(bytes.len());
    }
    if bytes.len() != limit || sha256_hex_bytes(&bytes) != hash {
        return Err("SHA-256 mismatch".into());
    }
    Ok(bytes)
}

pub async fn install(dir: &Path, mut progress: impl FnMut(u8)) -> Result<(), String> {
    static LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _lock = LOCK.lock().await;
    let (direct, system) = crate::updater::build_dual_http_clients(6, 240)?;
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    const ZIP_SIZE: usize = 74_442_783;
    let missing: Vec<_> = FILES
        .into_iter()
        .filter(|(file, hash, _)| !sha256_hex_file(&dir.join(file)).is_ok_and(|s| s == *hash))
        .collect();
    let total: usize = missing
        .iter()
        .map(|(f, _, s)| if f.ends_with(".dll") { ZIP_SIZE } else { *s })
        .sum();
    let mut done = 0;
    let mut last = 0;
    progress(0);
    for (file, hash, size) in missing {
        let dll = file.ends_with(".dll");
        let limit = if dll { ZIP_SIZE } else { size };
        let primary = if dll {
            ORT.to_owned()
        } else {
            format!("{MODEL}/{file}")
        };
        let fallback = if dll {
            format!("{}{ORT}", crate::updater::DEFAULT_RELEASE_PROXY_PREFIXES[0])
        } else {
            format!("https://www.modelscope.cn/models/PaddlePaddle/PP-OCRv5_mobile_rec_onnx/resolve/master/{file}")
        };
        let mut result = Err(String::new());
        // Reuse the same pinned checksum for every route, including redirected mirrors.
        for (client, url) in [
            (&direct, &primary),
            (&direct, &fallback),
            (&system, &primary),
            (&system, &fallback),
        ] {
            result = download(client, url, limit, if dll { ZIP_HASH } else { hash }, |n| {
                let pct = ((done + n) * 100 / total).min(99) as u8;
                if pct != last {
                    last = pct;
                    progress(pct)
                }
            })
            .await;
            if result.is_ok() {
                break;
            }
        }
        let mut bytes = result.map_err(|e| format!("OCR {file} · {e}"))?;
        if dll {
            let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| e.to_string())?;
            bytes = Vec::new();
            zip.by_name("onnxruntime-win-x64-1.24.4/lib/onnxruntime.dll")
                .map_err(|e| e.to_string())?
                .take(size as u64 + 1)
                .read_to_end(&mut bytes)
                .map_err(|e| e.to_string())?;
            if bytes.len() != size || sha256_hex_bytes(&bytes) != hash {
                return Err("OCR runtime SHA-256".into());
            }
        }
        let tmp = dir.join(format!("{file}.{}.part", std::process::id()));
        let write_res = fs::write(&tmp, bytes).and_then(|_| fs::rename(&tmp, dir.join(file)));
        if let Err(e) = write_res {
            let _ = fs::remove_file(&tmp);
            return Err(e.to_string());
        }
        done += limit;
    }
    if !ready(dir) {
        return Err("OCR SHA-256".into());
    }
    progress(100);
    Ok(())
}

pub struct Ocr {
    model: Session,
    chars: Vec<String>,
    cache: HashMap<[u32; 4], (Vec<u8>, String)>,
    sig_buf: Vec<u8>,
    pixels_buf: Vec<f32>,
}

fn score_number(text: &str) -> Option<u64> {
    let digits = match text.split_once([':', '：']) {
        Some((label, _)) if label.chars().any(|c| c.is_ascii_digit()) => return None,
        Some((_, digits)) => digits,
        None => text.strip_prefix("我方").unwrap_or(text),
    };
    let mut groups = digits.split([',', '，', '.']);
    let first = groups.next()?;
    if first.is_empty() || !first.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let mut value = first.parse::<u64>().ok()?;
    for group in groups {
        if first.len() > 3 || group.len() != 3 || !group.bytes().all(|c| c.is_ascii_digit()) {
            return None;
        }
        value = value.checked_mul(1000)?.checked_add(group.parse().ok()?)?;
    }
    Some(value)
}

#[test]
fn score_rejects_partial_or_ambiguous_numbers() {
    for text in ["12996", "我方12996", "我方：12,996", "我方:12，996", "方：12.996"] {
        assert_eq!(score_number(text), Some(12996), "{text}");
    }
    assert_eq!(score_number("我方：0"), Some(0));
    for text in ["", "我方：", "12.99", "12996]", "1/12", "1-2", "12:996", "12:9:96", "12,3", "999999999999999999999"] {
        assert_eq!(score_number(text), None, "{text}");
    }
}

impl Ocr {
    pub fn open(dir: &Path) -> Result<Self, String> {
        if !ready(dir) {
            return Err("OCR".into());
        }
        let path = dir
            .join("onnxruntime.dll")
            .canonicalize()
            .map_err(|e| e.to_string())?;
        ort::init_from(path).map_err(|e| e.to_string())?.commit();
        let model = Session::builder()
            .map_err(|e| e.to_string())?
            .with_intra_threads(2)
            .map_err(|e| e.to_string())?
            .commit_from_file(dir.join("inference.onnx"))
            .map_err(|e| e.to_string())?;
        let dict: serde_yaml_ng::Value = serde_yaml_ng::from_reader(
            fs::File::open(dir.join("inference.yml")).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
        let mut chars = vec![String::new()];
        for ch in dict["PostProcess"]["character_dict"]
            .as_sequence()
            .ok_or("OCR dictionary")?
        {
            chars.push(ch.as_str().ok_or("OCR character")?.to_string());
        }
        chars.push(" ".into());
        Ok(Self {
            model,
            chars,
            cache: HashMap::new(),
            sig_buf: Vec::with_capacity(2400),
            pixels_buf: Vec::with_capacity(3 * 48 * 320),
        })
    }

    pub(super) fn player_score(
        &mut self,
        img: &RgbaImage,
        regions: [[u32; 4]; 3],
        minimum: u64,
    ) -> Option<u64> {
        let read = |text: &str| score_number(text).filter(|&v| v >= minimum);
        if let Some(score) = read(&self.line(img, regions[0])) {
            return Some(score);
        }
        // The animated label can depress confidence even when every digit is legible.
        let digits = read(&self.line(img, regions[1]));
        if digits.is_some() && digits == read(&self.line(img, regions[2])) {
            return digits;
        }
        // A rejected value must not survive indefinitely on a stationary table.
        for rect in regions {
            self.cache.remove(&rect);
        }
        None
    }

    pub fn line(&mut self, img: &RgbaImage, rect: [u32; 4]) -> String {
        let [x, y, w, h] = rect;
        if w < 3 || h < 3 || x + w > img.width() || y + h > img.height() {
            return String::new();
        }
        let cols = (w * 12 / h).clamp(12, 200);
        let raw = img.as_raw();
        let stride = img.width() as usize * 4;
        self.sig_buf.clear();
        self.sig_buf.reserve((12 * cols) as usize);
        for j in 0..12 {
            let row_off = (y + j * h / 12) as usize * stride;
            for i in 0..cols {
                let col_off = (x + i * w / cols) as usize * 4;
                self.sig_buf.push(raw[row_off + col_off + 1]);
            }
        }
        if let Some((old, result)) = self.cache.get(&rect) {
            if old.len() == self.sig_buf.len()
                && old
                    .iter()
                    .zip(&self.sig_buf)
                    .filter(|(a, b)| a.abs_diff(**b) > 38)
                    .count()
                    <= self.sig_buf.len() / 180
            {
                return result.clone();
            }
        }
        let width = (w * 48 / h).clamp(16, 960) as usize;
        let padded = width.next_multiple_of(32).max(96);
        let crop = imageops::crop_imm(img, x, y, w, h);
        let data = imageops::resize(&*crop, width as u32, 48, imageops::FilterType::Triangle);
        let total_f32 = 3 * 48 * padded;
        self.pixels_buf.clear();
        self.pixels_buf.resize(total_f32, 0.0);
        let pixels = self.pixels_buf.as_mut_slice();
        let d_raw = data.as_raw();
        let d_w = width;
        const INV_127_5: f32 = 1.0 / 127.5;
        for yy in 0..48usize {
            let src_row = yy * d_w * 4;
            let dst_c0 = yy * padded;
            let dst_c1 = (48 + yy) * padded;
            let dst_c2 = (96 + yy) * padded;
            for xx in 0..d_w {
                let s = src_row + xx * 4;
                pixels[dst_c0 + xx] = d_raw[s + 2] as f32 * INV_127_5 - 1.0;
                pixels[dst_c1 + xx] = d_raw[s + 1] as f32 * INV_127_5 - 1.0;
                pixels[dst_c2 + xx] = d_raw[s] as f32 * INV_127_5 - 1.0;
            }
        }
        let Ok(input) = TensorRef::from_array_view(([1usize, 3, 48, padded], &*pixels)) else {
            return String::new();
        };
        let Ok(output) = self.model.run(ort::inputs![input]) else {
            return String::new();
        };
        let Ok((shape, logits)) = output[0].try_extract_tensor::<f32>() else {
            return String::new();
        };
        let classes = *shape.last().unwrap_or(&0) as usize;
        if classes == 0 || classes > self.chars.len() {
            return String::new();
        }
        let mut s = String::new();
        let mut prev = 0;
        let mut confidence = 0.;
        let mut len = 0;
        for step in logits.chunks_exact(classes) {
            let mut best = 0;
            for (i, v) in step.iter().enumerate() {
                if *v > step[best] {
                    best = i
                }
            }
            if best != 0 && best != prev {
                s.push_str(&self.chars[best]);
                len += 1;
                confidence += step[best];
            }
            prev = best;
        }
        if confidence < len as f32 * 0.76 {
            s.clear()
        }
        s.retain(|c| !c.is_whitespace());
        if self.cache.len() > 256 {
            self.cache.clear()
        }
        self.cache.insert(rect, (self.sig_buf.clone(), s.clone()));
        s
    }
}
