//! Tracking diagnostics telemetry, preview JPEG encoding, and minimap ROI calibration helpers.

use crate::screen_capture::{
    compute_default_roi_calibration, EffectiveCaptureBackend, ScreenRect,
};
use crate::storage::{aspect_bucket_key, MinimapRoiCalibration};
use crate::vision_sync::{
    auto_detect_minimap_in_wide_crop, extract_hud_minimap_patch, HudGateReject, MapFeatureIndex,
};
use crate::wgc_capture::{self, MonitorHdrInfo};
use image::{imageops::FilterType, RgbImage, RgbaImage};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Cursor;
use std::sync::Arc;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackingDiagnosticSnapshot {
    pub capture_backend_config: String,
    pub active_backend: String,
    pub auto_fallback_reason: Option<String>,
    pub hdr_supported: bool,
    pub hdr_enabled: bool,
    pub sdr_white_nits: u32,
    pub wgc_supported: bool,
    pub wgc_borderless_supported: bool,
    pub game_detected: bool,
    pub game_title: Option<String>,
    pub client_width: u32,
    pub client_height: u32,
    pub aspect_bucket: String,
    /// `"default"` | `"auto"` | `"manual"`
    pub roi_source: String,
    pub active_roi: MinimapRoiCalibration,
    /// `"idle"` | `"tracking"` | `"in_room"` | `"occluded_self"` | `"occluded_other"`
    /// | `"no_game"` | `"no_chevron"` | `"no_bezel"` | `"unmatched"` | `"capture_error"` | `"index_building"`
    pub stage: String,
    pub stage_label: String,
    pub stage_detail: String,
    pub confidence: f32,
    pub capture_ms: f32,
    pub match_ms: f32,
    pub north_up: Option<bool>,
    pub target_kind: String,
    pub updated_at_ms: u64,
}

impl Default for TrackingDiagnosticSnapshot {
    fn default() -> Self {
        let caps = wgc_capture::query_wgc_capabilities();
        let def_client = ScreenRect {
            x: 0,
            y: 0,
            w: 1920,
            h: 1080,
        };
        Self {
            capture_backend_config: "auto".to_string(),
            active_backend: "gdi".to_string(),
            auto_fallback_reason: None,
            hdr_supported: false,
            hdr_enabled: false,
            sdr_white_nits: 240,
            wgc_supported: caps.supported,
            wgc_borderless_supported: caps.borderless_supported,
            game_detected: false,
            game_title: None,
            client_width: 0,
            client_height: 0,
            aspect_bucket: "16:9".to_string(),
            roi_source: "default".to_string(),
            active_roi: compute_default_roi_calibration(def_client),
            stage: "idle".to_string(),
            stage_label: "等待检测游戏".to_string(),
            stage_detail: "请先启动《白银之城》并设为无边框窗口化或窗口化。".to_string(),
            confidence: 0.0,
            capture_ms: 0.0,
            match_ms: 0.0,
            north_up: None,
            target_kind: "none".to_string(),
            updated_at_ms: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticPreviewPayload {
    pub ok: bool,
    pub message: String,
    pub occluded_by_self: bool,
    pub image_data_url: Option<String>,
    pub preview_width: u32,
    pub preview_height: u32,
    pub wide_rect: [i32; 4],
    pub client_rect: [i32; 4],
    pub aspect_bucket: String,
    pub roi_source: String,
    pub active_roi: MinimapRoiCalibration,
    pub default_roi: MinimapRoiCalibration,
    pub test_result: Option<RoiTestResult>,
    pub diagnostic: TrackingDiagnosticSnapshot,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoiTestResult {
    pub chevron_ok: bool,
    pub bezel_ok: bool,
    pub interior_ok: bool,
    pub map_matched: bool,
    pub confidence: f32,
    pub target_kind: String,
    pub stage: String,
    pub message: String,
    pub refined_cx_ratio: Option<f32>,
    pub refined_cy_ratio: Option<f32>,
    pub bezel_hit_ratio: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoCalibrateResult {
    pub found: bool,
    pub message: String,
    pub aspect_bucket: String,
    pub calibration: Option<MinimapRoiCalibration>,
    pub test_result: Option<RoiTestResult>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HotkeyProbeResult {
    pub ok: bool,
    pub canonical: Option<String>,
    pub error: Option<String>,
    pub conflict_kind: Option<String>,
}

pub struct CachedWideSnapshot {
    pub wide_rgba: RgbaImage,
    pub wide_rect: ScreenRect,
    pub client_rect: ScreenRect,
    pub aspect_bucket: String,
    pub active_backend: EffectiveCaptureBackend,
    pub hdr_info: MonitorHdrInfo,
    pub captured_at_ms: u64,
}

/// Resolves the active calibration for `(w, h)` from saved profiles + runtime auto-discovered cache.
pub fn resolve_roi_for_client(
    client: ScreenRect,
    saved_profiles: &BTreeMap<String, MinimapRoiCalibration>,
    runtime_auto: &BTreeMap<String, MinimapRoiCalibration>,
) -> (MinimapRoiCalibration, &'static str, String) {
    let bucket = aspect_bucket_key(client.w, client.h);
    if let Some(cal) = saved_profiles.get(&bucket).filter(|c| c.is_valid()) {
        let src = if cal.manual { "manual" } else { "auto" };
        return (cal.sanitized(), src, bucket);
    }
    if let Some(cal) = runtime_auto.get(&bucket).filter(|c| c.is_valid()) {
        return (cal.sanitized(), "auto", bucket);
    }
    (compute_default_roi_calibration(client), "default", bucket)
}

pub fn stage_label_and_detail(
    stage: &str,
    active_backend: &str,
    hdr_enabled: bool,
    aspect_bucket: &str,
) -> (&'static str, String) {
    match stage {
        "tracking" => (
            "定位正常",
            "已锁定小地图与人物朝向，实时更新位置与轨迹。".to_string(),
        ),
        "in_room" => (
            "室内无底图区域",
            "已检测到小地图边框与人物箭头，但当前处于室内房间或未收录底图区域。".to_string(),
        ),
        "occluded_self" => (
            "被助手主窗遮挡（GDI）",
            "当前为 GDI 截屏且助手主窗覆盖了游戏左上角小地图；收起为小浮球、移开主窗，或切换至 WGC 后端即可穿透捕获。".to_string(),
        ),
        "occluded_other" => (
            "游戏窗口被遮挡或最小化",
            "请确认《白银之城》未最小化且左上角小地图未被其他桌面窗口挡住。".to_string(),
        ),
        "no_game" => (
            "未检测到游戏窗口",
            "未找到运行中的《白银之城》窗口，请先启动游戏并设为无边框窗口化或窗口化。".to_string(),
        ),
        "no_chevron" => {
            if aspect_bucket != "16:9" {
                (
                    "未检出人物箭头",
                    format!(
                        "当前画面比例为 {}，若正处于正常跑图界面却未检出箭头，请点击「一键自动侦测」或拖拽圆环校准小地图位置。",
                        aspect_bucket
                    ),
                )
            } else if hdr_enabled && active_backend == "gdi" {
                (
                    "未检出人物箭头（HDR 异常）",
                    "检测到显示器已开启 HDR，GDI 截屏可能偏灰或过曝，请将截屏后端切为「自动」或「WGC」。".to_string(),
                )
            } else {
                (
                    "未检出小地图（菜单/剧情或偏移）",
                    "当前可能正处于游戏菜单、过场动画、大地图界面，或小地图位置发生偏移。".to_string(),
                )
            }
        }
        "no_bezel" => (
            "未检出小地图外圈",
            "已看到近似亮色区域，但小地图金属圆环尺寸或圆心不匹配；请微调校准圆环半径或点击「一键自动侦测」。".to_string(),
        ),
        "unmatched" => (
            "底图特征未匹配",
            "已锁定小地图圆环与人物箭头，但当前地图区域未匹配到已知地表/下水道底图（可能处于剧情场景或半径略有偏差）。".to_string(),
        ),
        "capture_error" => (
            "截屏失败",
            "当前捕获后端未能取得有效画面，可尝试在上方切换 GDI / WGC 截屏后端。".to_string(),
        ),
        "index_building" => (
            "正在构建定位索引",
            "首次启动或地图数据更新后需要约 5~10 秒生成本地视觉索引，请稍候。".to_string(),
        ),
        _ => (
            "待机中",
            "后台实时定位已暂停或正在等待进入游戏世界。".to_string(),
        ),
    }
}

/// Evaluates an arbitrary normalized ROI `(cx_ratio, cy_ratio, r_ratio)` directly on a wide capture frame.
pub fn evaluate_roi_on_wide_frame(
    wide_rgba: &RgbaImage,
    wide_rect: ScreenRect,
    client_rect: ScreenRect,
    cx_ratio: f32,
    cy_ratio: f32,
    r_ratio: f32,
    vision_index: Option<&Arc<MapFeatureIndex>>,
) -> RoiTestResult {
    let cw = client_rect.w.max(1) as f32;
    let ch = client_rect.h.max(1) as f32;
    let min_dim = cw.min(ch).max(240.0);
    let cx_client = cx_ratio.clamp(0.015, 0.58) * cw;
    let cy_client = cy_ratio.clamp(0.015, 0.58) * ch;
    let r_inner = (r_ratio.clamp(0.025, 0.22) * min_dim).max(18.0);

    let local_cx = cx_client - (wide_rect.x - client_rect.x) as f32;
    let local_cy = cy_client - (wide_rect.y - client_rect.y) as f32;

    match extract_hud_minimap_patch(wide_rgba, local_cx, local_cy, r_inner) {
        Ok(patch) => {
            let ref_cx = ((patch.refined_center[0] + (wide_rect.x - client_rect.x) as f32) / cw)
                .clamp(0.015, 0.58);
            let ref_cy = ((patch.refined_center[1] + (wide_rect.y - client_rect.y) as f32) / ch)
                .clamp(0.015, 0.58);
            if let Some(idx) = vision_index {
                let mm = idx.match_hud_minimap(&patch, None, false);
                if mm.matched {
                    let layer_name = if mm.target_kind == "indoor" {
                        "地下下水道"
                    } else {
                        "白银城地表"
                    };
                    return RoiTestResult {
                        chevron_ok: true,
                        bezel_ok: true,
                        interior_ok: true,
                        map_matched: true,
                        confidence: mm.confidence,
                        target_kind: mm.target_kind,
                        stage: "tracking".to_string(),
                        message: format!(
                            "校验通过：已识别小地图并匹配至{}（置信度 {:.0}%）",
                            layer_name,
                            mm.confidence * 100.0
                        ),
                        refined_cx_ratio: Some(ref_cx),
                        refined_cy_ratio: Some(ref_cy),
                        bezel_hit_ratio: patch.bezel_hit_ratio,
                    };
                }
                return RoiTestResult {
                    chevron_ok: true,
                    bezel_ok: true,
                    interior_ok: true,
                    map_matched: false,
                    confidence: mm.confidence,
                    target_kind: "none".to_string(),
                    stage: "unmatched".to_string(),
                    message: "已锁定人物箭头与小地图外圈，但底图暂未匹配（若在大世界跑图中，请微调圆环半径至紧贴内圈边缘）".to_string(),
                    refined_cx_ratio: Some(ref_cx),
                    refined_cy_ratio: Some(ref_cy),
                    bezel_hit_ratio: patch.bezel_hit_ratio,
                };
            }
            RoiTestResult {
                chevron_ok: true,
                bezel_ok: true,
                interior_ok: true,
                map_matched: false,
                confidence: 0.0,
                target_kind: "none".to_string(),
                stage: "index_building".to_string(),
                message: "已锁定人物箭头与小地图外圈（地图索引尚未就绪，就绪后即可自动定位）".to_string(),
                refined_cx_ratio: Some(ref_cx),
                refined_cy_ratio: Some(ref_cy),
                bezel_hit_ratio: patch.bezel_hit_ratio,
            }
        }
        Err(HudGateReject::LowTextureOrOccluded) => RoiTestResult {
            chevron_ok: true,
            bezel_ok: true,
            interior_ok: false,
            map_matched: false,
            confidence: 0.0,
            target_kind: "none".to_string(),
            stage: "in_room".to_string(),
            message: "已锁定小地图圆环与人物箭头，当前处于室内无底图区域".to_string(),
            refined_cx_ratio: None,
            refined_cy_ratio: None,
            bezel_hit_ratio: 0.5,
        },
        Err(HudGateReject::RoomOrDimHudBezel) => RoiTestResult {
            chevron_ok: true,
            bezel_ok: false,
            interior_ok: false,
            map_matched: false,
            confidence: 0.0,
            target_kind: "none".to_string(),
            stage: "in_room".to_string(),
            message: "已找到人物箭头，外圈对比度偏弱（可能位于高亮背景或房间内，也可略调半径）".to_string(),
            refined_cx_ratio: None,
            refined_cy_ratio: None,
            bezel_hit_ratio: 0.3,
        },
        Err(HudGateReject::NoCircularBezel) => RoiTestResult {
            chevron_ok: true,
            bezel_ok: false,
            interior_ok: false,
            map_matched: false,
            confidence: 0.0,
            target_kind: "none".to_string(),
            stage: "no_bezel".to_string(),
            message: "已找到圆心处人物箭头，但未贴合小地图外圈，请缩放调整圆环半径".to_string(),
            refined_cx_ratio: None,
            refined_cy_ratio: None,
            bezel_hit_ratio: 0.0,
        },
        Err(HudGateReject::NoPlayerChevron) => RoiTestResult {
            chevron_ok: false,
            bezel_ok: false,
            interior_ok: false,
            map_matched: false,
            confidence: 0.0,
            target_kind: "none".to_string(),
            stage: "no_chevron".to_string(),
            message: "圆环中心未检测到金色人物箭头，请将圆环拖到小地图中心或点击「一键自动侦测」".to_string(),
            refined_cx_ratio: None,
            refined_cy_ratio: None,
            bezel_hit_ratio: 0.0,
        },
        Err(HudGateReject::InvalidBounds) => RoiTestResult {
            chevron_ok: false,
            bezel_ok: false,
            interior_ok: false,
            map_matched: false,
            confidence: 0.0,
            target_kind: "none".to_string(),
            stage: "no_chevron".to_string(),
            message: "圆环范围超出预览区域边界，请将其移回画面内".to_string(),
            refined_cx_ratio: None,
            refined_cy_ratio: None,
            bezel_hit_ratio: 0.0,
        },
    }
}

/// Runs wide-region auto-detection on a captured frame and builds a full `AutoCalibrateResult`.
pub fn run_auto_calibrate_on_wide_frame(
    wide_rgba: &RgbaImage,
    wide_rect: ScreenRect,
    client_rect: ScreenRect,
    vision_index: Option<&Arc<MapFeatureIndex>>,
) -> AutoCalibrateResult {
    let bucket = aspect_bucket_key(client_rect.w, client_rect.h);
    let Some(det) = auto_detect_minimap_in_wide_crop(
        wide_rgba,
        wide_rect.x,
        wide_rect.y,
        client_rect.x,
        client_rect.y,
        client_rect.w,
        client_rect.h,
    ) else {
        return AutoCalibrateResult {
            found: false,
            message: "未在左上角区域自动识别到完整小地图，请确认游戏正处于大世界跑图画面（非菜单/剧情），或手动拖拽绿色圆环对齐。".to_string(),
            aspect_bucket: bucket,
            calibration: None,
            test_result: None,
        };
    };

    let cal = MinimapRoiCalibration {
        cx_ratio: det.cx_ratio,
        cy_ratio: det.cy_ratio,
        r_ratio: det.r_ratio,
        manual: true,
        ref_resolution: format!("{}x{}", client_rect.w, client_rect.h),
    };
    let test_res = evaluate_roi_on_wide_frame(
        wide_rgba,
        wide_rect,
        client_rect,
        cal.cx_ratio,
        cal.cy_ratio,
        cal.r_ratio,
        vision_index,
    );
    let msg = if test_res.map_matched {
        format!(
            "已自动定位 {} 小地图并验证匹配成功（置信度 {:.0}%），点击「保存校准」即可生效。",
            bucket,
            test_res.confidence * 100.0
        )
    } else {
        format!(
            "已自动锁定 {} 小地图圆环（圆心 {:.0},{:.0} · 半径 {:.0}px），可微调后保存校准。",
            bucket, det.cx_client, det.cy_client, det.r_inner
        )
    };
    AutoCalibrateResult {
        found: true,
        message: msg,
        aspect_bucket: bucket,
        calibration: Some(cal),
        test_result: Some(test_res),
    }
}

/// Encodes an `RgbaImage` (resized to at most `max_width`) as a compact `data:image/jpeg;base64,...` URL.
pub fn encode_preview_jpeg_data_url(
    img: &RgbaImage,
    max_width: u32,
) -> Result<(String, u32, u32), String> {
    let src_w = img.width().max(1);
    let src_h = img.height().max(1);
    let resized_owned;
    let target = if src_w > max_width {
        let new_h = ((src_h as f64 * max_width as f64) / src_w as f64)
            .round()
            .max(1.0) as u32;
        resized_owned = image::imageops::resize(img, max_width, new_h, FilterType::Triangle);
        &resized_owned
    } else {
        img
    };

    let w = target.width();
    let h = target.height();
    let mut rgb = RgbImage::new(w, h);
    for (src_px, dst_px) in target
        .as_raw()
        .chunks_exact(4)
        .zip(rgb.as_mut().chunks_exact_mut(3))
    {
        dst_px[0] = src_px[0];
        dst_px[1] = src_px[1];
        dst_px[2] = src_px[2];
    }

    let mut jpeg_bytes: Vec<u8> = Vec::with_capacity(24 * 1024);
    let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(Cursor::new(&mut jpeg_bytes), 85);
    enc.encode(rgb.as_raw(), w, h, image::ExtendedColorType::Rgb8)
        .map_err(|e| format!("编码预览图失败: {}", e))?;

    let b64 = encode_base64(&jpeg_bytes);
    Ok((format!("data:image/jpeg;base64,{}", b64), w, h))
}

fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    let mut chunks = input.chunks_exact(3);
    for c in &mut chunks {
        let n = ((c[0] as u32) << 16) | ((c[1] as u32) << 8) | (c[2] as u32);
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(TABLE[((n >> 6) & 63) as usize] as char);
        out.push(TABLE[(n & 63) as usize] as char);
    }
    let rem = chunks.remainder();
    if rem.len() == 1 {
        let n = (rem[0] as u32) << 16;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push('=');
        out.push('=');
    } else if rem.len() == 2 {
        let n = ((rem[0] as u32) << 16) | ((rem[1] as u32) << 8);
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(TABLE[((n >> 6) & 63) as usize] as char);
        out.push('=');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_and_jpeg_preview_encode_valid_data_url() {
        assert_eq!(encode_base64(b"hello"), "aGVsbG8=");
        assert_eq!(encode_base64(b"hi"), "aGk=");
        assert_eq!(encode_base64(b"abc"), "YWJj");

        let img = RgbaImage::from_pixel(320, 180, image::Rgba([42, 64, 98, 255]));
        let (url, w, h) = encode_preview_jpeg_data_url(&img, 160).expect("encode jpeg preview");
        assert!(url.starts_with("data:image/jpeg;base64,"));
        assert_eq!((w, h), (160, 90));
    }
}
