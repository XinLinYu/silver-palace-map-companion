use crate::pack_loader::PackData;
use image::{imageops::FilterType, GrayImage, RgbaImage};
use serde::{Deserialize, Serialize};
use std::f32::consts::TAU;
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

const INDEX_MAGIC: &[u8; 8] = b"SPVSYNC4";
const DENSE_CACHE_MAGIC: &[u8; 8] = b"SPDENSE1";
const BRIEF_RADIUS: i32 = 14;
const ORIENT_RADIUS: i32 = 11;
const ANGLE_BINS: usize = 64;
const QUERY_WORK_WIDTH: u32 = 768;
const MINIMAP_WORK_SIZE: u32 = 256;
const THUMB_MAX_DIM: u32 = 256;

pub const CANONICAL_HUD_SIZE: u32 = 160;
pub const CANONICAL_HUD_R_INNER: f32 = 80.0;
/// Empirically calibrated on real 6144x4096 map.webp vs 16:9 Silver Palace HUD:
/// inner minimap radius maps to 108.8 map.webp pixels (1.36 map_px per canonical_px at r=80).
pub const CANONICAL_MAP_PX_PER_HUD_PX: f32 = 1.36;
/// Empirically calibrated on real 3D sewer HUD minimap vs floor_11801.webp (ZNCC=0.7289)
/// and real M-map ORB alignment (25 inliers): 0.8800 img2_px/hud_px * 0.8155 floor_px/img2_px
/// * (76.79 / 80.0) = 0.689 ≈ 0.70 floor_px per canonical_hud_px (at r_canonical = 80).
pub const CANONICAL_INDOOR_MAP_PX_PER_HUD_PX: f32 = 0.70;

const SURFACE_SCALES: &[f32] = &[
    0.12, 0.15, 0.19, 0.24, 0.31, 0.39, 0.50, 0.63, 0.80, 1.00, 1.25,
];
const INDOOR_SCALES: &[f32] = &[0.24, 0.31, 0.39, 0.50, 0.63, 0.80, 1.00, 1.25, 1.60];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewportMatchResult {
    pub matched: bool,
    pub target_kind: String,
    pub scene_id: Option<String>,
    pub floor_id: Option<String>,
    pub leaflet_bounds: Option<[[f64; 2]; 2]>,
    pub center_lat_lng: Option<[f64; 2]>,
    pub pixel_rect: Option<[f64; 4]>,
    pub scale_map_per_screen: Option<f64>,
    pub inliers: usize,
    pub confidence: f32,
    pub elapsed_ms: u64,
    pub message: String,
    #[serde(default)]
    pub player_lat_lng: Option<[f64; 2]>,
    #[serde(default)]
    pub player_map_pixel: Option<[f64; 2]>,
    #[serde(default)]
    pub player_heading_deg: Option<f32>,
}

#[derive(Debug, Clone)]
pub struct MinimapHint {
    pub target_kind: String,
    pub scene_id: Option<String>,
    pub floor_id: Option<String>,
    pub map_x: f64,
    pub map_y: f64,
    pub scale_map_per_screen: f32,
    pub heading_rad: f32,
    pub map_rot_deg: f32,
    pub roi_center: Option<[f32; 2]>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MinimapMatchResult {
    pub matched: bool,
    pub occluded: bool,
    pub target_kind: String,
    pub scene_id: Option<String>,
    pub floor_id: Option<String>,
    pub map_pixel: Option<[f64; 2]>,
    pub leaflet_pos: Option<[f64; 2]>,
    pub scale_map_per_screen: Option<f32>,
    pub heading_deg: f32,
    #[serde(default)]
    pub map_rot_deg: f32,
    pub inliers: usize,
    pub confidence: f32,
    pub used_gradient_fallback: bool,
    pub elapsed_ms: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HudGateReject {
    InvalidBounds,
    NoPlayerChevron,
    NoCircularBezel,
    /// Player V-chevron confirmed and partial circular bezel present (e.g. dimly lit room or
    /// bright background clipping one bezel arc): never treat as cutscene/menu!
    RoomOrDimHudBezel,
    LowTextureOrOccluded,
}

impl HudGateReject {
    /// Returns `true` when the top-left HUD still shows an active in-game minimap frame & chevron
    /// (typical of unmapped rooms/shops/interiors), so we must NEVER emit an "unavailable" Toast.
    #[inline]
    pub fn indicates_in_room_hud(self) -> bool {
        matches!(self, Self::LowTextureOrOccluded | Self::RoomOrDimHudBezel)
    }
}

#[derive(Debug, Clone)]
pub struct HudMinimapPatch {
    pub canonical_luma: Vec<u8>,
    pub canonical_grad: Vec<u8>,
    pub valid_mask: Vec<u8>,
    pub arrow_screen_deg: f32,
    pub compass_phi_deg: f32,
    pub compass_contrast: f32,
    pub bezel_hit_ratio: f32,
    pub refined_center: [f32; 2],
    pub signature_64: [u8; 64],
}

impl HudMinimapPatch {
    /// Computes mean absolute difference between two 64-cell annular signatures (used only in
    /// unlocked cold-backoff mode to skip redundant global searches when standing in unmapped rooms).
    pub fn signature_l1_diff(&self, other: &[u8; 64]) -> f32 {
        let mut sum = 0u32;
        for i in 0..64 {
            sum += self.signature_64[i].abs_diff(other[i]) as u32;
        }
        sum as f32 / 64.0
    }
}

#[derive(Debug, Clone)]
struct DensePyramidMap {
    scale: f32,
    w: u32,
    h: u32,
    /// Interleaved `[grad, luma]` per pixel for single-cache-line ZNCC inner loops.
    gl: Vec<[u8; 2]>,
    center_mask: Vec<u8>,
    has_mask: bool,
    /// Pre-filtered `(x, y)` center coordinates at stride 2 where `center_mask != 0`
    /// so global coarse scans skip ~85% empty void pixels with zero per-pixel mask branches.
    scan_coords_step2: Vec<(i32, i32)>,
}

impl DensePyramidMap {
    fn rebuild_scan_coords(&mut self) {
        let wu = self.w as usize;
        let hu = self.h as usize;
        let mut coords = Vec::with_capacity((wu / 2) * (hu / 2) / 2);
        for y in (0..hu).step_by(2) {
            let row = y * wu;
            for x in (0..wu).step_by(2) {
                if !self.has_mask || self.center_mask[row + x] != 0 {
                    coords.push((x as i32, y as i32));
                }
            }
        }
        self.scan_coords_step2 = coords;
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Keypoint {
    x: f32,
    y: f32,
    desc: [u64; 4],
    angle_bin: u8,
    rot_desc: [u64; 4],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PyramidLevel {
    scale: f32,
    keypoints: Vec<Keypoint>,
}

#[derive(Debug, Clone)]
struct EdgeGradientMap {
    scale: f32,
    w: u32,
    h: u32,
    mag: Vec<u8>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct IndexedTarget {
    target_kind: String,
    scene_id: Option<String>,
    floor_id: Option<String>,
    img_w: u32,
    img_h: u32,
    file_len: u64,
    #[serde(default)]
    thumb_w: u32,
    #[serde(default)]
    thumb_h: u32,
    #[serde(default)]
    thumb_gray: Vec<u8>,
    #[serde(default)]
    thumb_mask: Vec<u8>,
    levels: Vec<PyramidLevel>,
    #[serde(skip)]
    coarse_dense: Option<DensePyramidMap>,
    #[serde(skip)]
    fine_dense: Option<DensePyramidMap>,
    #[serde(skip)]
    playable_rect: Option<[f32; 4]>,
    #[serde(skip)]
    playable_mask_coarse: Option<(u32, u32, f32, Vec<u8>)>,
    #[serde(skip)]
    floor_anchors: Vec<[f64; 2]>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MapFeatureIndex {
    pack_dir: String,
    targets: Vec<IndexedTarget>,
}

#[derive(Clone, Copy)]
struct BriefPair {
    dx1: i32,
    dy1: i32,
    dx2: i32,
    dy2: i32,
}

struct BriefTables {
    base: Vec<BriefPair>,
    steered: Vec<Vec<BriefPair>>,
}

fn splitmix64(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

fn brief_tables() -> &'static BriefTables {
    static TABLES: OnceLock<BriefTables> = OnceLock::new();
    TABLES.get_or_init(|| {
        let mut seed: u64 = 0x517E_2026_CAFE_BEEF;
        let span = (BRIEF_RADIUS * 2 + 1) as u64;
        let mut base = Vec::with_capacity(256);
        while base.len() < 256 {
            let dx1 = (splitmix64(&mut seed) % span) as i32 - BRIEF_RADIUS;
            let dy1 = (splitmix64(&mut seed) % span) as i32 - BRIEF_RADIUS;
            let dx2 = (splitmix64(&mut seed) % span) as i32 - BRIEF_RADIUS;
            let dy2 = (splitmix64(&mut seed) % span) as i32 - BRIEF_RADIUS;
            let d2 = (dx1 - dx2) * (dx1 - dx2) + (dy1 - dy2) * (dy1 - dy2);
            if d2 >= 9
                && (dx1 * dx1 + dy1 * dy1) <= BRIEF_RADIUS * BRIEF_RADIUS
                && (dx2 * dx2 + dy2 * dy2) <= BRIEF_RADIUS * BRIEF_RADIUS
            {
                base.push(BriefPair { dx1, dy1, dx2, dy2 });
            }
        }

        let mut steered = Vec::with_capacity(ANGLE_BINS);
        for bin in 0..ANGLE_BINS {
            let theta = (bin as f32) * TAU / (ANGLE_BINS as f32);
            let c = theta.cos();
            let s = theta.sin();
            let mut rot_pairs = Vec::with_capacity(256);
            for p in &base {
                let rdx1 = (p.dx1 as f32 * c - p.dy1 as f32 * s)
                    .round()
                    .clamp(-BRIEF_RADIUS as f32, BRIEF_RADIUS as f32)
                    as i32;
                let rdy1 = (p.dx1 as f32 * s + p.dy1 as f32 * c)
                    .round()
                    .clamp(-BRIEF_RADIUS as f32, BRIEF_RADIUS as f32)
                    as i32;
                let rdx2 = (p.dx2 as f32 * c - p.dy2 as f32 * s)
                    .round()
                    .clamp(-BRIEF_RADIUS as f32, BRIEF_RADIUS as f32)
                    as i32;
                let rdy2 = (p.dx2 as f32 * s + p.dy2 as f32 * c)
                    .round()
                    .clamp(-BRIEF_RADIUS as f32, BRIEF_RADIUS as f32)
                    as i32;
                rot_pairs.push(BriefPair {
                    dx1: rdx1,
                    dy1: rdy1,
                    dx2: rdx2,
                    dy2: rdy2,
                });
            }
            steered.push(rot_pairs);
        }

        BriefTables { base, steered }
    })
}

/// Converts top-left image pixel rect `[px_min, py_min, px_max, py_max]`
/// to Leaflet `L.CRS.Simple` bounds `[[south_lat, west_lng], [north_lat, east_lng]]`.
pub fn pixel_rect_to_leaflet_bounds(
    px_min: f64,
    py_min: f64,
    px_max: f64,
    py_max: f64,
    img_w: u32,
    img_h: u32,
) -> [[f64; 2]; 2] {
    let w = img_w as f64;
    let h = img_h as f64;
    let x0 = px_min.clamp(0.0, w);
    let x1 = px_max.clamp(0.0, w);
    let y0 = py_min.clamp(0.0, h);
    let y1 = py_max.clamp(0.0, h);

    let south_lat = (h - y1).min(h - y0);
    let north_lat = (h - y1).max(h - y0);
    let west_lng = x0.min(x1);
    let east_lng = x0.max(x1);
    [[south_lat, west_lng], [north_lat, east_lng]]
}

/// Converts an unclamped screen-projected pixel rect to Leaflet `L.CRS.Simple` bounds so
/// narrow/compact underground floor overlays preserve exact 16:9 screen aspect & 1:1 registration.
pub fn pixel_rect_to_leaflet_bounds_unclamped(
    px_min: f64,
    py_min: f64,
    px_max: f64,
    py_max: f64,
    img_h: u32,
) -> [[f64; 2]; 2] {
    let h = img_h as f64;
    let south_lat = (h - py_max).min(h - py_min);
    let north_lat = (h - py_max).max(h - py_min);
    let west_lng = px_min.min(px_max);
    let east_lng = px_min.max(px_max);
    [[south_lat, west_lng], [north_lat, east_lng]]
}

fn smooth_3x3_slice_into(src: &[u8], w: usize, h: usize, tmp: &mut Vec<u16>, out: &mut Vec<u8>) {
    let n = w * h;
    if tmp.len() != n {
        tmp.resize(n, 0);
    }
    if out.len() != n {
        out.resize(n, 0);
    }
    if n == 0 {
        return;
    }

    for y in 0..h {
        let row = y * w;
        tmp[row] = src[row] as u16 * 4;
        if w > 1 {
            tmp[row + w - 1] = src[row + w - 1] as u16 * 4;
        }
        for x in 1..w.saturating_sub(1) {
            tmp[row + x] =
                src[row + x - 1] as u16 + (src[row + x] as u16) * 2 + src[row + x + 1] as u16;
        }
    }

    for y in 0..h {
        let ym = y.saturating_sub(1) * w;
        let yc = y * w;
        let yp = (y + 1).min(h - 1) * w;
        for x in 0..w {
            let sum = tmp[ym + x] + tmp[yc + x] * 2 + tmp[yp + x];
            out[yc + x] = ((sum + 8) >> 4) as u8;
        }
    }
}

fn smooth_3x3_slice(src: &[u8], w: usize, h: usize) -> Vec<u8> {
    let mut tmp = Vec::with_capacity(w * h);
    let mut out = Vec::with_capacity(w * h);
    smooth_3x3_slice_into(src, w, h, &mut tmp, &mut out);
    out
}

/// Cache-friendly O(W*H) separable square erosion reusing caller scratch buffers (row-major vertical sweep).
fn erode_mask_square_into(
    mask: &[bool],
    w: usize,
    h: usize,
    r: usize,
    horiz: &mut Vec<bool>,
    prefix: &mut Vec<usize>,
    out: &mut Vec<bool>,
) {
    let n = w * h;
    if out.len() != n {
        out.resize(n, false);
    }
    if r == 0 || n == 0 {
        out.copy_from_slice(mask);
        return;
    }
    out.fill(false);
    let window = 2 * r + 1;
    if w < window || h < window {
        return;
    }
    if horiz.len() != n {
        horiz.resize(n, false);
    }
    let need_prefix = (w + 1).max(w);
    if prefix.len() < need_prefix {
        prefix.resize(need_prefix, 0);
    }

    for y in 0..h {
        let row = y * w;
        prefix[0] = 0;
        for x in 0..w {
            prefix[x + 1] = prefix[x] + (mask[row + x] as usize);
        }
        for x in r..(w - r) {
            horiz[row + x] = prefix[x + r + 1] - prefix[x - r] == window;
        }
    }

    let col_cnt = &mut prefix[..w];
    col_cnt.fill(0);
    for y in 0..window {
        let row = &horiz[y * w..(y + 1) * w];
        for x in r..(w - r) {
            col_cnt[x] += row[x] as usize;
        }
    }
    for y in r..(h - r) {
        let out_row = &mut out[y * w..(y + 1) * w];
        for x in r..(w - r) {
            out_row[x] = col_cnt[x] == window;
        }
        if y + r + 1 < h {
            let sub_row = &horiz[(y - r) * w..(y - r + 1) * w];
            let add_row = &horiz[(y + r + 1) * w..(y + r + 2) * w];
            for x in r..(w - r) {
                col_cnt[x] = col_cnt[x] + (add_row[x] as usize) - (sub_row[x] as usize);
            }
        }
    }
}

/// Fast O(W*H) separable square erosion of a binary mask by radius `r`.
fn erode_mask_square(mask: &[bool], w: usize, h: usize, r: usize) -> Vec<bool> {
    let mut horiz = Vec::new();
    let mut prefix = Vec::new();
    let mut out = Vec::new();
    erode_mask_square_into(mask, w, h, r, &mut horiz, &mut prefix, &mut out);
    out
}

fn rgba_to_luma_and_mask(rgba: &RgbaImage, enhance_contrast: bool) -> (GrayImage, Vec<bool>) {
    let w = rgba.width() as usize;
    let h = rgba.height() as usize;
    // Fill transparent exterior with dark slate void luma (18) instead of arbitrary RGB under alpha=0
    let mut luma = vec![18u8; w * h];
    let mut mask = vec![false; w * h];
    let mut hist = [0usize; 256];
    let mut opaque_count = 0usize;

    for (i, px) in rgba.pixels().enumerate() {
        let a = px.0[3];
        if a >= 180 {
            let y = ((77u32 * px.0[0] as u32 + 150u32 * px.0[1] as u32 + 29u32 * px.0[2] as u32)
                >> 8) as u8;
            luma[i] = y;
            mask[i] = true;
            hist[y as usize] += 1;
            opaque_count += 1;
        }
    }

    if enhance_contrast && opaque_count > 64 {
        let lo_target = (opaque_count as f32 * 0.03) as usize;
        let hi_target = (opaque_count as f32 * 0.97) as usize;
        let mut acc = 0usize;
        let mut p_lo = 0u8;
        let mut p_hi = 255u8;
        for (v, &c) in hist.iter().enumerate() {
            acc += c;
            if acc >= lo_target {
                p_lo = v as u8;
                break;
            }
        }
        acc = 0;
        for (v, &c) in hist.iter().enumerate() {
            acc += c;
            if acc >= hi_target {
                p_hi = v as u8;
                break;
            }
        }
        if p_hi > p_lo.saturating_add(10) {
            let span = (p_hi - p_lo) as f32;
            let mut lut = [0u8; 256];
            for (v, dst) in lut.iter_mut().enumerate() {
                let norm = (((v as u8).saturating_sub(p_lo) as f32) / span).clamp(0.0, 1.0);
                *dst = (26.0 + norm * 206.0).round() as u8;
            }
            for (px, &m) in luma.iter_mut().zip(mask.iter()) {
                if m {
                    *px = lut[*px as usize];
                }
            }
        }
    }

    let img = GrayImage::from_raw(rgba.width(), rgba.height(), luma).unwrap();
    (img, mask)
}

fn resize_mask(mask: &[bool], src_w: u32, src_h: u32, dst_w: u32, dst_h: u32) -> Vec<bool> {
    resize_mask_thresh(mask, src_w, src_h, dst_w, dst_h, 220)
}

fn resize_mask_thresh(
    mask: &[bool],
    src_w: u32,
    src_h: u32,
    dst_w: u32,
    dst_h: u32,
    thresh: u8,
) -> Vec<bool> {
    if dst_w == 0 || dst_h == 0 || src_w == 0 || src_h == 0 {
        return Vec::new();
    }
    if src_w == dst_w && src_h == dst_h {
        return mask.to_vec();
    }
    let sw = src_w as usize;
    let sh = src_h as usize;
    let dw = dst_w as usize;
    let dh = dst_h as usize;
    let scale_x = src_w as f32 / dst_w as f32;
    let scale_y = src_h as f32 / dst_h as f32;

    let mut x_taps = Vec::with_capacity(dw);
    for dx in 0..dw {
        let sx = ((dx as f32 + 0.5) * scale_x - 0.5).clamp(0.0, (sw - 1) as f32);
        let x0 = sx.floor() as usize;
        let x1 = (x0 + 1).min(sw - 1);
        let wx = ((sx - x0 as f32) * 256.0).round() as u32;
        x_taps.push((x0, x1, wx));
    }

    let thresh_fp = (thresh as u32) * 256;
    let mut out = vec![false; dw * dh];
    for dy in 0..dh {
        let sy = ((dy as f32 + 0.5) * scale_y - 0.5).clamp(0.0, (sh - 1) as f32);
        let y0 = sy.floor() as usize;
        let y1 = (y0 + 1).min(sh - 1);
        let wy = ((sy - y0 as f32) * 256.0).round() as u32;
        let inv_wy = 256 - wy;
        let r0 = y0 * sw;
        let r1 = y1 * sw;
        let dst_row = dy * dw;
        for dx in 0..dw {
            let (x0, x1, wx) = x_taps[dx];
            let inv_wx = 256 - wx;
            let v00 = if mask[r0 + x0] { 255u32 } else { 0 };
            let v10 = if mask[r0 + x1] { 255u32 } else { 0 };
            let v01 = if mask[r1 + x0] { 255u32 } else { 0 };
            let v11 = if mask[r1 + x1] { 255u32 } else { 0 };
            let top = v00 * inv_wx + v10 * wx;
            let bot = v01 * inv_wx + v11 * wx;
            let val = (top * inv_wy + bot * wy + 128) >> 8;
            out[dst_row + dx] = val >= thresh_fp;
        }
    }
    out
}

/// Exact integer `[1, 3, 3, 1] / 8` separable Triangle 0.5x downsampler (matches `FilterType::Triangle`
/// at 2:1 scale while running ~50x faster with zero floating-point per-pixel overhead).
fn downsample_gray_half_triangle(gray: &GrayImage) -> GrayImage {
    let sw = gray.width() as usize;
    let sh = gray.height() as usize;
    let dw = sw / 2;
    let dh = sh / 2;
    let src = gray.as_raw();
    let mut tmp = vec![0u16; dw * sh];

    for y in 0..sh {
        let srow = y * sw;
        let drow = y * dw;
        if dw > 0 {
            tmp[drow] = src[srow] as u16 * 4
                + src[srow + 1.min(sw - 1)] as u16 * 3
                + src[srow + 2.min(sw - 1)] as u16;
        }
        for dx in 1..dw.saturating_sub(1) {
            let sx = dx * 2;
            tmp[drow + dx] = src[srow + sx - 1] as u16
                + src[srow + sx] as u16 * 3
                + src[srow + sx + 1] as u16 * 3
                + src[srow + sx + 2] as u16;
        }
        if dw > 1 {
            let sx = (dw - 1) * 2;
            tmp[drow + dw - 1] = src[srow + sx - 1] as u16
                + src[srow + sx] as u16 * 3
                + src[srow + sx + 1] as u16 * 4;
        }
    }

    let mut out = vec![0u8; dw * dh];
    for dy in 0..dh {
        let sy = dy * 2;
        let r_m1 = sy.saturating_sub(1) * dw;
        let r_0 = sy * dw;
        let r_1 = (sy + 1).min(sh - 1) * dw;
        let r_2 = (sy + 2).min(sh - 1) * dw;
        let drow = dy * dw;
        for dx in 0..dw {
            let sum = tmp[r_m1 + dx] as u32
                + tmp[r_0 + dx] as u32 * 3
                + tmp[r_1 + dx] as u32 * 3
                + tmp[r_2 + dx] as u32;
            out[drow + dx] = ((sum + 32) >> 6) as u8;
        }
    }
    GrayImage::from_raw(dw as u32, dh as u32, out).unwrap()
}

struct FlatTriangleTaps {
    /// For each destination index `d`, `(start, end)` slice bounds inside `indices` / `weights`.
    ranges: Vec<(usize, usize)>,
    indices: Vec<usize>,
    weights: Vec<u16>,
}

fn build_triangle_1d_taps_flat(src_len: usize, dst_len: usize) -> FlatTriangleTaps {
    let scale = src_len as f32 / dst_len as f32;
    let est_taps = (scale.ceil() as usize * 2 + 2) * dst_len;
    let mut ranges = Vec::with_capacity(dst_len);
    let mut indices = Vec::with_capacity(est_taps);
    let mut weights = Vec::with_capacity(est_taps);
    let mut raw_taps: Vec<(usize, f32)> = Vec::with_capacity(16);

    for out_i in 0..dst_len {
        let start = indices.len();
        let center = (out_i as f32 + 0.5) * scale;
        let left = (center - scale).floor() as isize;
        let right = (center + scale).ceil() as isize;
        raw_taps.clear();
        let mut sum_w = 0.0f32;
        for in_i in left..=right {
            let dist = ((in_i as f32 + 0.5) - center).abs();
            let w = (1.0 - dist / scale).max(0.0);
            if w <= 1e-6 {
                continue;
            }
            let idx = in_i.clamp(0, (src_len - 1) as isize) as usize;
            if let Some(existing) = raw_taps.iter_mut().find(|t| t.0 == idx) {
                existing.1 += w;
            } else {
                raw_taps.push((idx, w));
            }
            sum_w += w;
        }
        if raw_taps.is_empty() || sum_w <= 1e-6 {
            let idx = center.floor().clamp(0.0, (src_len - 1) as f32) as usize;
            indices.push(idx);
            weights.push(1024u16);
            ranges.push((start, start + 1));
            continue;
        }
        let mut q_sum = 0i32;
        let mut max_pos = start;
        let mut max_w = 0u16;
        for &(idx, w) in &raw_taps {
            let qw = ((w / sum_w) * 1024.0).round() as u16;
            if qw == 0 {
                continue;
            }
            if qw >= max_w {
                max_w = qw;
                max_pos = weights.len();
            }
            q_sum += qw as i32;
            indices.push(idx);
            weights.push(qw);
        }
        if indices.len() == start {
            indices.push(raw_taps[0].0);
            weights.push(1024);
        } else if q_sum != 1024 {
            let adj = (weights[max_pos] as i32 + (1024 - q_sum)).max(1) as u16;
            weights[max_pos] = adj;
        }
        ranges.push((start, indices.len()));
    }
    FlatTriangleTaps {
        ranges,
        indices,
        weights,
    }
}

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
#[inline]
fn cpu_has_avx2_fma() -> bool {
    static FLAG: OnceLock<bool> = OnceLock::new();
    *FLAG.get_or_init(|| {
        std::arch::is_x86_feature_detected!("avx2") && std::arch::is_x86_feature_detected!("fma")
    })
}

#[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
#[inline]
fn cpu_has_avx2_fma() -> bool {
    false
}

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
#[target_feature(enable = "avx2")]
unsafe fn accumulate_weighted_u16_row_avx2(row_acc: &mut [u32], srow: &[u16], w32: u32) {
    #[cfg(target_arch = "x86")]
    use std::arch::x86::*;
    #[cfg(target_arch = "x86_64")]
    use std::arch::x86_64::*;

    let len = row_acc.len().min(srow.len());
    let w_vec = _mm256_set1_epi32(w32 as i32);
    let acc_ptr = row_acc.as_mut_ptr();
    let src_ptr = srow.as_ptr();
    let mut x = 0usize;
    while x + 16 <= len {
        let s0 = _mm_loadu_si128(src_ptr.add(x) as *const __m128i);
        let s1 = _mm_loadu_si128(src_ptr.add(x + 8) as *const __m128i);
        let v0 = _mm256_cvtepu16_epi32(s0);
        let v1 = _mm256_cvtepu16_epi32(s1);
        let a0 = _mm256_loadu_si256(acc_ptr.add(x) as *const __m256i);
        let a1 = _mm256_loadu_si256(acc_ptr.add(x + 8) as *const __m256i);
        let r0 = _mm256_add_epi32(a0, _mm256_mullo_epi32(v0, w_vec));
        let r1 = _mm256_add_epi32(a1, _mm256_mullo_epi32(v1, w_vec));
        _mm256_storeu_si256(acc_ptr.add(x) as *mut __m256i, r0);
        _mm256_storeu_si256(acc_ptr.add(x + 8) as *mut __m256i, r1);
        x += 16;
    }
    while x + 8 <= len {
        let s0 = _mm_loadu_si128(src_ptr.add(x) as *const __m128i);
        let v0 = _mm256_cvtepu16_epi32(s0);
        let a0 = _mm256_loadu_si256(acc_ptr.add(x) as *const __m256i);
        let r0 = _mm256_add_epi32(a0, _mm256_mullo_epi32(v0, w_vec));
        _mm256_storeu_si256(acc_ptr.add(x) as *mut __m256i, r0);
        x += 8;
    }
    while x < len {
        *acc_ptr.add(x) += *src_ptr.add(x) as u32 * w32;
        x += 1;
    }
}

/// Fast precomputed fixed-point separable Triangle downsampler (`sum(weights) == 1024`)
/// using flattened contiguous tap tables and AVX2 vertical accumulation.
fn resize_gray_triangle_fast(gray: &GrayImage, dst_w: u32, dst_h: u32) -> GrayImage {
    let src_w = gray.width();
    let src_h = gray.height();
    if src_w == dst_w && src_h == dst_h {
        return gray.clone();
    }
    if dst_w * 2 == src_w && dst_h * 2 == src_h {
        return downsample_gray_half_triangle(gray);
    }
    if dst_w > src_w || dst_h > src_h {
        return image::imageops::resize(gray, dst_w, dst_h, FilterType::Triangle);
    }

    let sw = src_w as usize;
    let sh = src_h as usize;
    let dw = dst_w as usize;
    let dh = dst_h as usize;
    let x_taps = build_triangle_1d_taps_flat(sw, dw);
    let y_taps = build_triangle_1d_taps_flat(sh, dh);
    let src = gray.as_raw();
    let x_idx = &x_taps.indices;
    let x_wt = &x_taps.weights;

    let mut tmp = vec![0u16; dw * sh];
    for y in 0..sh {
        let srow = &src[y * sw..(y + 1) * sw];
        let drow = &mut tmp[y * dw..(y + 1) * dw];
        for (dx, &(start, end)) in x_taps.ranges.iter().enumerate() {
            let mut acc = 0u32;
            for t in start..end {
                acc += srow[x_idx[t]] as u32 * x_wt[t] as u32;
            }
            drow[dx] = ((acc + 512) >> 10) as u16;
        }
    }

    let mut out = vec![0u8; dw * dh];
    let mut row_acc = vec![0u32; dw];
    let use_avx2 = cpu_has_avx2_fma();
    for (dy, &(start, end)) in y_taps.ranges.iter().enumerate() {
        row_acc.fill(0);
        for t in start..end {
            let sy = y_taps.indices[t];
            let w32 = y_taps.weights[t] as u32;
            let srow = &tmp[sy * dw..(sy + 1) * dw];
            #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
            if use_avx2 {
                unsafe {
                    accumulate_weighted_u16_row_avx2(&mut row_acc, srow, w32);
                }
                continue;
            }
            for (acc, &v) in row_acc.iter_mut().zip(srow.iter()) {
                *acc += v as u32 * w32;
            }
        }
        let drow = &mut out[dy * dw..(dy + 1) * dw];
        for (dst, &acc) in drow.iter_mut().zip(row_acc.iter()) {
            *dst = ((acc + 512) >> 10).min(255) as u8;
        }
    }

    GrayImage::from_raw(dst_w, dst_h, out).unwrap()
}

fn build_thumbnail(gray: &GrayImage, mask: Option<&[bool]>) -> (u32, u32, Vec<u8>, Vec<u8>) {
    let w = gray.width();
    let h = gray.height();
    let scale = (THUMB_MAX_DIM as f32 / w.max(h) as f32).min(1.0);
    let tw = ((w as f32 * scale).round() as u32).max(16);
    let th = ((h as f32 * scale).round() as u32).max(16);
    let thumb_img = resize_gray_triangle_fast(gray, tw, th);
    let thumb_mask = if let Some(m) = mask {
        let mask_img = GrayImage::from_raw(
            w,
            h,
            m.iter().map(|&b| if b { 255u8 } else { 0u8 }).collect(),
        )
        .unwrap();
        let rm = resize_gray_triangle_fast(&mask_img, tw, th);
        rm.as_raw()
            .iter()
            .map(|&v| if v >= 200 { 255u8 } else { 0u8 })
            .collect()
    } else {
        vec![255u8; (tw * th) as usize]
    };
    (tw, th, thumb_img.into_raw(), thumb_mask)
}

fn compute_sobel_edge_map(gray: &GrayImage, target_scale: f32) -> EdgeGradientMap {
    let w = ((gray.width() as f32 * target_scale).round() as u32).max(32);
    let h = ((gray.height() as f32 * target_scale).round() as u32).max(32);
    let actual_scale = w as f32 / gray.width() as f32;
    let resized = if (actual_scale - 1.0).abs() < 0.01 {
        gray.clone()
    } else {
        resize_gray_triangle_fast(gray, w, h)
    };
    let sm = smooth_3x3_slice(resized.as_raw(), w as usize, h as usize);
    let wu = w as usize;
    let hu = h as usize;
    let mut mag = vec![0u8; wu * hu];
    for y in 1..hu.saturating_sub(1) {
        let r0 = (y - 1) * wu;
        let r1 = y * wu;
        let r2 = (y + 1) * wu;
        for x in 1..wu.saturating_sub(1) {
            let gx = -(sm[r0 + x - 1] as i32)
                + (sm[r0 + x + 1] as i32)
                - 2 * (sm[r1 + x - 1] as i32)
                + 2 * (sm[r1 + x + 1] as i32)
                - (sm[r2 + x - 1] as i32)
                + (sm[r2 + x + 1] as i32);
            let gy = -(sm[r0 + x - 1] as i32)
                - 2 * (sm[r0 + x] as i32)
                - (sm[r0 + x + 1] as i32)
                + (sm[r2 + x - 1] as i32)
                + 2 * (sm[r2 + x] as i32)
                + (sm[r2 + x + 1] as i32);
            let m = (((gx * gx + gy * gy) as f32).sqrt() * 0.35).min(255.0) as u8;
            mag[r1 + x] = m;
        }
    }
    EdgeGradientMap {
        scale: actual_scale,
        w,
        h,
        mag,
    }
}

fn compute_dense_pyramid_from_resized(
    orig_w: u32,
    orig_h: u32,
    resized: &GrayImage,
    opaque_mask: Option<&[bool]>,
    apply_extra_grad_smooth: bool,
) -> DensePyramidMap {
    let w = resized.width();
    let h = resized.height();
    let actual_scale = w as f32 / orig_w as f32;
    let sm = smooth_3x3_slice(resized.as_raw(), w as usize, h as usize);
    let wu = w as usize;
    let hu = h as usize;
    let mut grad = vec![0u8; wu * hu];
    for y in 1..hu.saturating_sub(1) {
        let r0 = (y - 1) * wu;
        let r1 = y * wu;
        let r2 = (y + 1) * wu;
        for x in 1..wu.saturating_sub(1) {
            let gx = -(sm[r0 + x - 1] as i32)
                + (sm[r0 + x + 1] as i32)
                - 2 * (sm[r1 + x - 1] as i32)
                + 2 * (sm[r1 + x + 1] as i32)
                - (sm[r2 + x - 1] as i32)
                + (sm[r2 + x + 1] as i32);
            let gy = -(sm[r0 + x - 1] as i32)
                - 2 * (sm[r0 + x] as i32)
                - (sm[r0 + x + 1] as i32)
                + (sm[r2 + x - 1] as i32)
                + 2 * (sm[r2 + x] as i32)
                + (sm[r2 + x + 1] as i32);
            grad[r1 + x] = (((gx * gx + gy * gy) as f32).sqrt() * 0.35).min(255.0) as u8;
        }
    }

    if apply_extra_grad_smooth {
        grad = smooth_3x3_slice(&grad, wu, hu);
    }

    let (center_mask, has_mask) = if let Some(omask) = opaque_mask {
        let lvl_mask = if w == orig_w && h == orig_h {
            omask.to_vec()
        } else {
            resize_mask_thresh(omask, orig_w, orig_h, w, h, 96)
        };
        // Keep bright tunnel outer wall Sobel gradients within 4 pyramid px of opaque corridors,
        // zero any distant noise outside valid_band, and restrict center search to <= 2 px.
        let valid_band = dilate_mask_square(&lvl_mask, wu, hu, 4);
        let center_band = dilate_mask_square(&lvl_mask, wu, hu, 2);
        let mut out_center = vec![0u8; wu * hu];
        for i in 0..(wu * hu) {
            if !valid_band[i] {
                grad[i] = 0;
            }
            if center_band[i] {
                out_center[i] = 255;
            }
        }
        (out_center, true)
    } else {
        (Vec::new(), false)
    };

    let mut gl = Vec::with_capacity(wu * hu);
    for i in 0..(wu * hu) {
        gl.push([grad[i], sm[i]]);
    }

    let mut map = DensePyramidMap {
        scale: actual_scale,
        w,
        h,
        gl,
        center_mask,
        has_mask,
        scan_coords_step2: Vec::new(),
    };
    if actual_scale < 0.45 {
        map.rebuild_scan_coords();
    }
    map
}

fn build_dense_pair(
    gray: &GrayImage,
    opaque_mask: Option<&[bool]>,
    target_kind: &str,
) -> (DensePyramidMap, DensePyramidMap) {
    let orig_w = gray.width();
    let orig_h = gray.height();
    let (coarse_scale, fine_scale) = if target_kind == "surface" {
        (1.0 / 6.0, 0.50)
    } else if orig_w.min(orig_h) >= 2048 {
        // Large 3072x3072 multi-floor indoor scenes: 0.32 coarse keeps sharp wall detail
        // (1 coarse px = 3.1 map px) while trimming 29% coarse pixels vs 0.38.
        (0.32, 0.72)
    } else {
        (0.38, 0.72)
    };
    let fw = ((orig_w as f32 * fine_scale).round() as u32).max(32);
    let fh = ((orig_h as f32 * fine_scale).round() as u32).max(32);
    let cw = ((orig_w as f32 * coarse_scale).round() as u32).max(32);
    let ch = ((orig_h as f32 * coarse_scale).round() as u32).max(32);

    // Build fine pyramid first via fast integer separable Triangle downsampling,
    // then cascade fine -> coarse to cut full-resolution image passes by >3x.
    let fine_resized = if (fw as f32 / orig_w as f32 - 1.0).abs() < 0.01 {
        gray.clone()
    } else {
        resize_gray_triangle_fast(gray, fw, fh)
    };
    let coarse_resized = resize_gray_triangle_fast(&fine_resized, cw, ch);

    let fine = compute_dense_pyramid_from_resized(
        orig_w,
        orig_h,
        &fine_resized,
        opaque_mask,
        fine_scale < 0.45,
    );
    let coarse = compute_dense_pyramid_from_resized(
        orig_w,
        orig_h,
        &coarse_resized,
        opaque_mask,
        coarse_scale < 0.45,
    );
    (coarse, fine)
}

#[inline]
fn patch3_sum(img: &[u8], w: usize, x: usize, y: usize) -> u16 {
    let r0 = (y - 1) * w;
    let r1 = y * w;
    let r2 = (y + 1) * w;
    img[r0 + x - 1] as u16
        + img[r0 + x] as u16
        + img[r0 + x + 1] as u16
        + img[r1 + x - 1] as u16
        + img[r1 + x] as u16
        + img[r1 + x + 1] as u16
        + img[r2 + x - 1] as u16
        + img[r2 + x] as u16
        + img[r2 + x + 1] as u16
}

#[inline]
fn compute_orientation_bin(smooth: &[u8], w: usize, cx: usize, cy: usize) -> u8 {
    let mut m10 = 0.0f32;
    let mut m01 = 0.0f32;
    let r2 = ORIENT_RADIUS * ORIENT_RADIUS;
    for dy in -ORIENT_RADIUS..=ORIENT_RADIUS {
        let row = ((cy as isize + dy as isize) as usize) * w;
        let dy2 = dy * dy;
        for dx in -ORIENT_RADIUS..=ORIENT_RADIUS {
            if dx * dx + dy2 <= r2 {
                let v = smooth[row + (cx as isize + dx as isize) as usize] as f32;
                m10 += dx as f32 * v;
                m01 += dy as f32 * v;
            }
        }
    }
    let angle = m01.atan2(m10).rem_euclid(TAU);
    ((((angle / TAU) * ANGLE_BINS as f32).round() as usize) % ANGLE_BINS) as u8
}

fn extract_keypoints_in_region(
    img: &GrayImage,
    coord_scale_to_origin: f32,
    roi: (u32, u32, u32, u32),
    cell_px: usize,
    max_per_cell: usize,
    harris_thresh: f32,
    valid_mask: Option<&[bool]>,
    tables: &BriefTables,
) -> Vec<Keypoint> {
    let w = img.width() as usize;
    let h = img.height() as usize;
    let margin = (BRIEF_RADIUS + 3) as usize;
    if w <= margin * 2 + 4 || h <= margin * 2 + 4 {
        return Vec::new();
    }

    let smooth1 = smooth_3x3_slice(img.as_raw(), w, h);
    let smooth = smooth_3x3_slice(&smooth1, w, h);

    let x_start = (roi.0 as usize).max(margin);
    let y_start = (roi.1 as usize).max(margin);
    let x_end = (roi.2 as usize).min(w - margin);
    let y_end = (roi.3 as usize).min(h - margin);
    if x_end <= x_start + 4 || y_end <= y_start + 4 {
        return Vec::new();
    }

    let gx_w = w;
    let mut ixx = vec![0f32; w * h];
    let mut iyy = vec![0f32; w * h];
    let mut ixy = vec![0f32; w * h];

    for y in (y_start - 1)..=(y_end) {
        let row = y * gx_w;
        for x in (x_start - 1)..=(x_end) {
            let gx = (smooth1[row + x + 1] as f32) - (smooth1[row + x - 1] as f32);
            let gy = (smooth1[row + gx_w + x] as f32) - (smooth1[row - gx_w + x] as f32);
            ixx[row + x] = gx * gx;
            iyy[row + x] = gy * gy;
            ixy[row + x] = gx * gy;
        }
    }

    let mut response = vec![0f32; w * h];
    for y in y_start..y_end {
        let row = y * gx_w;
        for x in x_start..x_end {
            if let Some(mask) = valid_mask {
                if !mask[row + x] {
                    continue;
                }
            }
            let mut sxx = 0.0f32;
            let mut syy = 0.0f32;
            let mut sxy = 0.0f32;
            for dy in -1isize..=1 {
                let r = ((y as isize + dy) as usize) * gx_w;
                for dx in -1isize..=1 {
                    let idx = r + (x as isize + dx) as usize;
                    sxx += ixx[idx];
                    syy += iyy[idx];
                    sxy += ixy[idx];
                }
            }
            let det = sxx * syy - sxy * sxy;
            let tr = sxx + syy;
            let harris = det - 0.05 * tr * tr;
            if harris > harris_thresh {
                response[row + x] = harris;
            }
        }
    }

    let grid_cols = ((x_end - x_start) / cell_px).clamp(6, 96);
    let grid_rows = ((y_end - y_start) / cell_px).clamp(4, 64);
    let cell_w = ((x_end - x_start) as f32 / grid_cols as f32).max(1.0);
    let cell_h = ((y_end - y_start) as f32 / grid_rows as f32).max(1.0);
    let mut buckets: Vec<Vec<(f32, usize, usize)>> = vec![Vec::new(); grid_cols * grid_rows];

    for y in (y_start + 1)..(y_end - 1) {
        let row = y * gx_w;
        for x in (x_start + 1)..(x_end - 1) {
            let v = response[row + x];
            if v <= 0.0 {
                continue;
            }
            if v >= response[row - gx_w + x - 1]
                && v >= response[row - gx_w + x]
                && v >= response[row - gx_w + x + 1]
                && v >= response[row + x - 1]
                && v > response[row + x + 1]
                && v > response[row + gx_w + x - 1]
                && v > response[row + gx_w + x]
                && v > response[row + gx_w + x + 1]
            {
                let cx = (((x - x_start) as f32 / cell_w) as usize).min(grid_cols - 1);
                let cy = (((y - y_start) as f32 / cell_h) as usize).min(grid_rows - 1);
                buckets[cy * grid_cols + cx].push((v, x, y));
            }
        }
    }

    let inv_scale = 1.0 / coord_scale_to_origin;
    let mut keypoints = Vec::with_capacity(grid_cols * grid_rows * max_per_cell);

    for mut bucket in buckets {
        if bucket.is_empty() {
            continue;
        }
        bucket.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
        let mut kept: Vec<(usize, usize)> = Vec::with_capacity(max_per_cell);
        for &(_, x, y) in &bucket {
            if kept.iter().any(|&(kx, ky)| {
                (kx as isize - x as isize).abs() < 5 && (ky as isize - y as isize).abs() < 5
            }) {
                continue;
            }
            kept.push((x, y));
            if kept.len() >= max_per_cell {
                break;
            }
        }

        for (x, y) in kept {
            let mut desc = [0u64; 4];
            let xi = x as i32;
            let yi = y as i32;
            for (bit_idx, p) in tables.base.iter().enumerate() {
                let p1 = patch3_sum(&smooth, gx_w, (xi + p.dx1) as usize, (yi + p.dy1) as usize);
                let p2 = patch3_sum(&smooth, gx_w, (xi + p.dx2) as usize, (yi + p.dy2) as usize);
                if p1 > p2 {
                    desc[bit_idx >> 6] |= 1u64 << (bit_idx & 63);
                }
            }

            let angle_bin = compute_orientation_bin(&smooth, gx_w, x, y) as u8;
            let rot_pairs = &tables.steered[angle_bin as usize];
            let mut rot_desc = [0u64; 4];
            for (bit_idx, p) in rot_pairs.iter().enumerate() {
                let p1 = patch3_sum(&smooth, gx_w, (xi + p.dx1) as usize, (yi + p.dy1) as usize);
                let p2 = patch3_sum(&smooth, gx_w, (xi + p.dx2) as usize, (yi + p.dy2) as usize);
                if p1 > p2 {
                    rot_desc[bit_idx >> 6] |= 1u64 << (bit_idx & 63);
                }
            }

            keypoints.push(Keypoint {
                x: x as f32 * inv_scale,
                y: y as f32 * inv_scale,
                desc,
                angle_bin,
                rot_desc,
            });
        }
    }

    keypoints
}

fn build_target_index(
    gray: &GrayImage,
    dense_gray: &GrayImage,
    opaque_mask: Option<&[bool]>,
    target_kind: &str,
    scene_id: Option<String>,
    floor_id: Option<String>,
    file_len: u64,
    scales: &[f32],
    tables: &BriefTables,
) -> IndexedTarget {
    let img_w = gray.width();
    let img_h = gray.height();
    let is_indoor = target_kind == "indoor";
    let mut levels = Vec::with_capacity(scales.len());

    let (thumb_w, thumb_h, thumb_gray, thumb_mask) = build_thumbnail(gray, opaque_mask);

    for &sc in scales {
        let lw = ((img_w as f32 * sc).round() as u32).max(64);
        let lh = ((img_h as f32 * sc).round() as u32).max(64);
        if lw < 96 || lh < 96 || lw > 7800 || lh > 5500 {
            continue;
        }
        let actual_scale = lw as f32 / img_w as f32;
        let resized = if (actual_scale - 1.0).abs() < 0.005 {
            gray.clone()
        } else {
            resize_gray_triangle_fast(gray, lw, lh)
        };

        let cell_px = if is_indoor { 44 } else { 70 };
        let max_per_cell = if is_indoor { 4 } else { 3 };
        let harris_thresh = if is_indoor { 85.0 } else { 180.0 };

        let keypoints = if let Some(omask) = opaque_mask {
            let lvl_opaque = if (actual_scale - 1.0).abs() < 0.005 {
                omask.to_vec()
            } else {
                resize_mask(omask, img_w, img_h, lw, lh)
            };
            // Strictly erode opaque sewer region so BRIEF patches stay inside opaque tunnel walls
            let strict_eroded = erode_mask_square(
                &lvl_opaque,
                lw as usize,
                lh as usize,
                (BRIEF_RADIUS as usize).saturating_sub(2),
            );
            let kps_strict = extract_keypoints_in_region(
                &resized,
                actual_scale,
                (0, 0, lw, lh),
                cell_px,
                max_per_cell,
                harris_thresh,
                Some(&strict_eroded),
                tables,
            );
            if kps_strict.len() >= 28 {
                kps_strict
            } else {
                // On coarse/narrow sewer scales where 12px erosion leaves too few corridors, relax slightly
                let soft_eroded = erode_mask_square(&lvl_opaque, lw as usize, lh as usize, 5);
                extract_keypoints_in_region(
                    &resized,
                    actual_scale,
                    (0, 0, lw, lh),
                    cell_px,
                    max_per_cell,
                    harris_thresh * 0.75,
                    Some(&soft_eroded),
                    tables,
                )
            }
        } else {
            extract_keypoints_in_region(
                &resized,
                actual_scale,
                (0, 0, lw, lh),
                cell_px,
                max_per_cell,
                harris_thresh,
                None,
                tables,
            )
        };

        if keypoints.len() >= 16 {
            levels.push(PyramidLevel {
                scale: actual_scale,
                keypoints,
            });
        }
    }

    let (coarse_dense, fine_dense) = build_dense_pair(dense_gray, opaque_mask, target_kind);

    IndexedTarget {
        target_kind: target_kind.to_string(),
        scene_id,
        floor_id,
        img_w,
        img_h,
        file_len,
        thumb_w,
        thumb_h,
        thumb_gray,
        thumb_mask,
        levels,
        coarse_dense: Some(coarse_dense),
        fine_dense: Some(fine_dense),
        playable_rect: None,
        playable_mask_coarse: None,
        floor_anchors: Vec::new(),
    }
}

#[inline]
fn hamming_256(a: &[u64; 4], b: &[u64; 4]) -> u32 {
    (a[0] ^ b[0]).count_ones()
        + (a[1] ^ b[1]).count_ones()
        + (a[2] ^ b[2]).count_ones()
        + (a[3] ^ b[3]).count_ones()
}

#[inline]
fn circular_bin_diff(a: i32, b: i32) -> i32 {
    let d = (a - b).rem_euclid(ANGLE_BINS as i32);
    d.min(ANGLE_BINS as i32 - d)
}

struct CandidateMatch {
    qx: f32,
    qy: f32,
    mx: f32,
    my: f32,
}

struct CandidateRotMatch {
    qx: f32,
    qy: f32,
    q_bin: i32,
    mx: f32,
    my: f32,
    m_bin: i32,
}

#[derive(Clone)]
struct TargetMatchCand {
    t_idx: usize,
    inliers: usize,
    ratio: f32,
    s: f32,
    tx: f32,
    ty: f32,
    qx_min: f32,
    qy_min: f32,
    qx_max: f32,
    qy_max: f32,
}

fn sample_gray_bilinear(img: &GrayImage, x: f32, y: f32) -> Option<f32> {
    let w = img.width() as i32;
    let h = img.height() as i32;
    if x < 0.0 || y < 0.0 || x >= (w - 1) as f32 || y >= (h - 1) as f32 {
        return None;
    }
    let x0 = x.floor() as u32;
    let y0 = y.floor() as u32;
    let fx = x - x0 as f32;
    let fy = y - y0 as f32;
    let raw = img.as_raw();
    let stride = img.width() as usize;
    let r0 = y0 as usize * stride + x0 as usize;
    let r1 = r0 + stride;
    let v00 = raw[r0] as f32;
    let v10 = raw[r0 + 1] as f32;
    let v01 = raw[r1] as f32;
    let v11 = raw[r1 + 1] as f32;
    let top = v00 + (v10 - v00) * fx;
    let bot = v01 + (v11 - v01) * fx;
    Some(top + (bot - top) * fy)
}

fn point_in_region_polygon(px: f64, py: f64, points: &[[f64; 2]], img_h: f64) -> bool {
    let n = points.len();
    if n < 3 {
        return false;
    }
    let mut inside = false;
    let mut j = n - 1;
    for i in 0..n {
        let xi = points[i][1];
        let yi = img_h - points[i][0];
        let xj = points[j][1];
        let yj = img_h - points[j][0];
        let intersects = ((yi > py) != (yj > py))
            && (px < (xj - xi) * (py - yi) / ((yj - yi) + 1e-12) + xi);
        if intersects {
            inside = !inside;
        }
        j = i;
    }
    inside
}

fn is_playable_point_on_target(target: &IndexedTarget, mx: f64, my: f64) -> bool {
    if !mx.is_finite()
        || !my.is_finite()
        || mx < 0.0
        || mx > target.img_w as f64
        || my < 0.0
        || my > target.img_h as f64
    {
        return false;
    }
    if let Some([rx0, ry0, rx1, ry1]) = target.playable_rect {
        if mx < rx0 as f64 || mx > rx1 as f64 || my < ry0 as f64 || my > ry1 as f64 {
            return false;
        }
    }
    if let Some((mw, mh, scale, ref mask)) = target.playable_mask_coarse {
        let cx = ((mx as f32) * scale).floor().clamp(0.0, (mw - 1) as f32) as usize;
        let cy = ((my as f32) * scale).floor().clamp(0.0, (mh - 1) as f32) as usize;
        if mask[cy * mw as usize + cx] == 0 {
            return false;
        }
    }
    if target.target_kind == "indoor" {
        if let Some(fine) = target.fine_dense.as_ref() {
            if fine.has_mask {
                let fx = ((mx as f32) * fine.scale).round() as i32;
                let fy = ((my as f32) * fine.scale).round() as i32;
                let fw = fine.w as i32;
                let fh = fine.h as i32;
                let mut near_corridor = false;
                for dy in -4..=4 {
                    let yy = fy + dy;
                    if yy < 0 || yy >= fh {
                        continue;
                    }
                    let row = yy as usize * fine.w as usize;
                    for dx in -4..=4 {
                        let xx = fx + dx;
                        if xx >= 0 && xx < fw && fine.center_mask[row + xx as usize] != 0 {
                            near_corridor = true;
                            break;
                        }
                    }
                    if near_corridor {
                        break;
                    }
                }
                if !near_corridor {
                    return false;
                }
            }
        }
    }
    true
}

impl MapFeatureIndex {
    pub fn is_playable_point(
        &self,
        target_kind: &str,
        scene_id: Option<&str>,
        floor_id: Option<&str>,
        mx: f64,
        my: f64,
    ) -> bool {
        self.targets
            .iter()
            .find(|t| {
                t.target_kind == target_kind
                    && t.scene_id.as_deref() == scene_id
                    && t.floor_id.as_deref() == floor_id
            })
            .map(|t| is_playable_point_on_target(t, mx, my))
            .unwrap_or(false)
    }

    pub fn build_from_gray_for_test(gray: &GrayImage) -> Self {
        let tables = brief_tables();
        let target = build_target_index(
            gray,
            gray,
            None,
            "surface",
            None,
            None,
            0,
            SURFACE_SCALES,
            tables,
        );
        Self {
            pack_dir: "synthetic".to_string(),
            targets: vec![target],
        }
    }

    fn populate_edge_maps(&mut self, pack: &PackData) {
        let pack_path = Path::new(&pack.pack_dir);
        let jobs: Vec<(usize, std::path::PathBuf, bool)> = self
            .targets
            .iter()
            .enumerate()
            .filter_map(|(idx, target)| {
                if target.coarse_dense.is_some() && target.fine_dense.is_some() {
                    return None;
                }
                if target.target_kind == "surface" {
                    Some((idx, pack_path.join("assets").join("map.webp"), false))
                } else if let (Some(sid), Some(fid)) = (&target.scene_id, &target.floor_id) {
                    pack.indoor
                        .scenes
                        .iter()
                        .find(|s| &s.id == sid)
                        .and_then(|s| s.floors.iter().find(|f| &f.id == fid))
                        .map(|fl| {
                            let rel = fl.img.trim_start_matches("./");
                            (idx, pack_path.join(rel), true)
                        })
                } else {
                    None
                }
            })
            .collect();

        if jobs.is_empty() {
            return;
        }

        // Cap concurrent full-resolution image decodes to <= 6 threads (with Longest-Processing-Time
        // ordering and immediate drop of full-res RGBA buffers) so peak RAM stays modest while
        // keeping cached index reload well under the 2200ms SLA even under CPU contention.
        let mut jobs = jobs;
        jobs.sort_by_key(|(idx, _, is_indoor)| {
            let t = &self.targets[*idx];
            let area = (t.img_w as u64) * (t.img_h as u64);
            (if *is_indoor { 1u8 } else { 0u8 }, std::cmp::Reverse(area))
        });
        let worker_count = jobs.len().min(6);
        let next_idx = AtomicUsize::new(0);
        let out_mutex: Mutex<Vec<(usize, Option<(DensePyramidMap, DensePyramidMap)>)>> =
            Mutex::new(Vec::with_capacity(jobs.len()));

        std::thread::scope(|s| {
            for _ in 0..worker_count {
                s.spawn(|| loop {
                    let i = next_idx.fetch_add(1, Ordering::Relaxed);
                    if i >= jobs.len() {
                        break;
                    }
                    let (idx, ref path, is_indoor) = jobs[i];
                    let pair = image::open(path).ok().map(|img| {
                        if is_indoor {
                            let rgba = img.into_rgba8();
                            let (raw_gray, mask) = rgba_to_luma_and_mask(&rgba, false);
                            drop(rgba);
                            build_dense_pair(&raw_gray, Some(&mask), "indoor")
                        } else {
                            let gray = img.into_luma8();
                            build_dense_pair(&gray, None, "surface")
                        }
                    });
                    if let Ok(mut guard) = out_mutex.lock() {
                        guard.push((idx, pair));
                    }
                });
            }
        });

        let results = out_mutex.into_inner().unwrap_or_default();
        for (idx, pair_opt) in results {
            if let Some((coarse, fine)) = pair_opt {
                self.targets[idx].coarse_dense = Some(coarse);
                self.targets[idx].fine_dense = Some(fine);
            }
        }
    }

    // The same chamber is drawn on several floors. Only use local marker coverage
    // to break a visual tie when no other floor has points in the surrounding area.
    fn isolated_floor(&self, base: &IndexedTarget, mx: f64, my: f64) -> Option<usize> {
        let mut supported = None;
        let radius = f64::from(CANONICAL_HUD_R_INNER * CANONICAL_INDOOR_MAP_PX_PER_HUD_PX);
        for (i, target) in self.targets.iter().enumerate() {
            if target.scene_id != base.scene_id || target.img_w != base.img_w || target.img_h != base.img_h {
                continue;
            }
            let nearest = target.floor_anchors.iter()
                .map(|[x, y]| (x - mx).hypot(y - my))
                .fold(f64::INFINITY, f64::min);
            if nearest <= 3.5 * radius {
                if supported.is_some() || nearest > 2.5 * radius {
                    return None;
                }
                supported = Some(i);
            }
        }
        supported
    }

    fn populate_playable_bounds(&mut self, pack: &PackData) {
        for target in &mut self.targets {
            if target.target_kind == "surface" {
                let img_w = target.img_w;
                let img_h = target.img_h;
                if img_w == 0 || img_h == 0 {
                    continue;
                }
                let mw = ((img_w as f32 / 16.0).ceil() as u32).max(16);
                let mh = ((img_h as f32 / 16.0).ceil() as u32).max(16);
                let scale = mw as f32 / img_w as f32;
                let mwu = mw as usize;
                let mhu = mh as usize;
                let mut raw_mask = vec![false; mwu * mhu];
                let mut any_marked = false;

                if !pack.regions.is_empty() {
                    let ih_f = img_h as f64;
                    for cy in 0..mhu {
                        let py = ((cy as f32 + 0.5) / scale) as f64;
                        let row = cy * mwu;
                        for cx in 0..mwu {
                            let px = ((cx as f32 + 0.5) / scale) as f64;
                            if pack
                                .regions
                                .iter()
                                .any(|reg| point_in_region_polygon(px, py, &reg.points, ih_f))
                            {
                                raw_mask[row + cx] = true;
                                any_marked = true;
                            }
                        }
                    }
                }

                let mut mark_point = |lat: f64, lng: f64| {
                    let px = lng;
                    let py = img_h as f64 - lat;
                    if px >= 0.0 && px <= img_w as f64 && py >= 0.0 && py <= img_h as f64 {
                        let cx = ((px as f32) * scale).floor().clamp(0.0, (mw - 1) as f32) as i32;
                        let cy = ((py as f32) * scale).floor().clamp(0.0, (mh - 1) as f32) as i32;
                        for dy in -1..=1 {
                            let yy = cy + dy;
                            if yy < 0 || yy >= mh as i32 {
                                continue;
                            }
                            for dx in -1..=1 {
                                let xx = cx + dx;
                                if xx >= 0 && xx < mw as i32 {
                                    raw_mask[yy as usize * mwu + xx as usize] = true;
                                    any_marked = true;
                                }
                            }
                        }
                    }
                };

                for m in &pack.markers {
                    if m.indoor.is_none() {
                        mark_point(m.pos[0], m.pos[1]);
                    }
                }
                for sc in &pack.indoor.scenes {
                    for ent in &sc.entries {
                        mark_point(ent.pos[0], ent.pos[1]);
                    }
                }

                if any_marked {
                    // Dilate by 10 cells (~160 map px) to generously cover piers, outer roads & bridges
                    // while firmly blocking the vast unplayable left/bottom void of map.webp.
                    let dilated = dilate_mask_square(&raw_mask, mwu, mhu, 10);
                    let (mut min_cx, mut min_cy, mut max_cx, mut max_cy) = (mw, mh, 0u32, 0u32);
                    let mut mask_u8 = vec![0u8; mwu * mhu];
                    for cy in 0..mhu {
                        let row = cy * mwu;
                        for cx in 0..mwu {
                            if dilated[row + cx] {
                                mask_u8[row + cx] = 255;
                                min_cx = min_cx.min(cx as u32);
                                min_cy = min_cy.min(cy as u32);
                                max_cx = max_cx.max(cx as u32);
                                max_cy = max_cy.max(cy as u32);
                            }
                        }
                    }
                    let rx0 = (min_cx as f32 / scale).clamp(0.0, img_w as f32);
                    let ry0 = (min_cy as f32 / scale).clamp(0.0, img_h as f32);
                    let rx1 = (((max_cx + 1) as f32) / scale).clamp(rx0, img_w as f32);
                    let ry1 = (((max_cy + 1) as f32) / scale).clamp(ry0, img_h as f32);
                    target.playable_rect = Some([rx0, ry0, rx1, ry1]);
                    target.playable_mask_coarse = Some((mw, mh, scale, mask_u8));

                    // Apply dilated playable mask to surface dense pyramids via O(1) nearest upsampling
                    // so HUD ZNCC never locks onto decorative map margins with < 3ms overhead.
                    let project_mask = |dst_w: u32, dst_h: u32| -> Vec<u8> {
                        let dw = dst_w as usize;
                        let dh = dst_h as usize;
                        let mut out = vec![0u8; dw * dh];
                        for y in 0..dh {
                            let sy = ((y * mhu) / dh).min(mhu - 1);
                            let src_row = sy * mwu;
                            let dst_row = y * dw;
                            for x in 0..dw {
                                let sx = ((x * mwu) / dw).min(mwu - 1);
                                if dilated[src_row + sx] {
                                    out[dst_row + x] = 255;
                                }
                            }
                        }
                        out
                    };
                    if let Some(coarse) = target.coarse_dense.as_mut() {
                        coarse.center_mask = project_mask(coarse.w, coarse.h);
                        coarse.has_mask = true;
                        coarse.rebuild_scan_coords();
                    }
                    if let Some(fine) = target.fine_dense.as_mut() {
                        fine.center_mask = project_mask(fine.w, fine.h);
                        fine.has_mask = true;
                    }
                }
            } else if target.target_kind == "indoor" {
                if let (Some(sid), Some(fid)) = (&target.scene_id, &target.floor_id) {
                    target.floor_anchors = pack.markers.iter()
                        .filter(|m| !m.provisional)
                        .filter_map(|m| m.indoor.as_ref())
                        .filter(|p| &p.s == sid && &p.f == fid)
                        .map(|p| [p.x, p.y])
                        .collect();
                    let floor_box = pack
                        .indoor
                        .scenes
                        .iter()
                        .find(|s| &s.id == sid)
                        .and_then(|s| s.floors.iter().find(|f| &f.id == fid))
                        .and_then(|fl| fl.r#box);
                    if let Some([bx, by, bw, bh]) = floor_box {
                        let pad = 72.0f32;
                        let rx0 = (bx as f32 - pad).max(0.0);
                        let ry0 = (by as f32 - pad).max(0.0);
                        let rx1 = (bx as f32 + bw as f32 + pad).min(target.img_w as f32);
                        let ry1 = (by as f32 + bh as f32 + pad).min(target.img_h as f32);
                        target.playable_rect = Some([rx0, ry0, rx1, ry1]);
                    } else {
                        target.playable_rect =
                            Some([0.0, 0.0, target.img_w as f32, target.img_h as f32]);
                    }
                }
            }
        }
    }

    fn encode_binary(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(4 * 1024 * 1024);
        out.extend_from_slice(INDEX_MAGIC);
        let push_bytes = |buf: &mut Vec<u8>, b: &[u8]| {
            buf.extend_from_slice(&(b.len() as u32).to_le_bytes());
            buf.extend_from_slice(b);
        };
        let push_opt_str = |buf: &mut Vec<u8>, s: &Option<String>| match s {
            Some(v) => {
                buf.push(1);
                push_bytes(buf, v.as_bytes());
            }
            None => buf.push(0),
        };

        push_bytes(&mut out, self.pack_dir.as_bytes());
        out.extend_from_slice(&(self.targets.len() as u32).to_le_bytes());
        for t in &self.targets {
            push_bytes(&mut out, t.target_kind.as_bytes());
            push_opt_str(&mut out, &t.scene_id);
            push_opt_str(&mut out, &t.floor_id);
            out.extend_from_slice(&t.img_w.to_le_bytes());
            out.extend_from_slice(&t.img_h.to_le_bytes());
            out.extend_from_slice(&t.file_len.to_le_bytes());
            out.extend_from_slice(&t.thumb_w.to_le_bytes());
            out.extend_from_slice(&t.thumb_h.to_le_bytes());
            push_bytes(&mut out, &t.thumb_gray);
            push_bytes(&mut out, &t.thumb_mask);
            out.extend_from_slice(&(t.levels.len() as u32).to_le_bytes());
            for lv in &t.levels {
                out.extend_from_slice(&lv.scale.to_le_bytes());
                out.extend_from_slice(&(lv.keypoints.len() as u32).to_le_bytes());
                for kp in &lv.keypoints {
                    out.extend_from_slice(&kp.x.to_le_bytes());
                    out.extend_from_slice(&kp.y.to_le_bytes());
                    for w in &kp.desc {
                        out.extend_from_slice(&w.to_le_bytes());
                    }
                    out.push(kp.angle_bin);
                    for w in &kp.rot_desc {
                        out.extend_from_slice(&w.to_le_bytes());
                    }
                }
            }
        }
        out
    }

    fn encode_dense_sidecar(&self, surface_len: u64) -> Vec<u8> {
        let mut out = Vec::with_capacity(20 * 1024 * 1024);
        out.extend_from_slice(DENSE_CACHE_MAGIC);
        let dir_bytes = self.pack_dir.as_bytes();
        out.extend_from_slice(&(dir_bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(dir_bytes);
        out.extend_from_slice(&surface_len.to_le_bytes());
        out.extend_from_slice(&(self.targets.len() as u32).to_le_bytes());

        let push_dense = |buf: &mut Vec<u8>, dm_opt: &Option<DensePyramidMap>| match dm_opt {
            Some(dm) => {
                buf.push(1);
                buf.extend_from_slice(&dm.scale.to_le_bytes());
                buf.extend_from_slice(&dm.w.to_le_bytes());
                buf.extend_from_slice(&dm.h.to_le_bytes());
                buf.push(if dm.has_mask { 1 } else { 0 });
                if dm.has_mask {
                    // Sparse void-RLE for indoor pyramids (~85% pixels are [0, 18] empty void)
                    let len_pos = buf.len();
                    buf.extend_from_slice(&0u32.to_le_bytes());
                    let data_start = buf.len();
                    let gl = &dm.gl;
                    let mut i = 0usize;
                    while i < gl.len() {
                        if gl[i] == [0, 18] {
                            let mut run = 1usize;
                            while run < 128 && i + run < gl.len() && gl[i + run] == [0, 18] {
                                run += 1;
                            }
                            buf.push(0x80 | ((run - 1) as u8));
                            i += run;
                        } else {
                            let lit_start = i;
                            let mut run = 1usize;
                            while run < 128 && i + run < gl.len() && gl[i + run] != [0, 18] {
                                run += 1;
                            }
                            buf.push((run - 1) as u8);
                            for &[g, l] in &gl[lit_start..lit_start + run] {
                                buf.push(g);
                                buf.push(l);
                            }
                            i += run;
                        }
                    }
                    let encoded_len = (buf.len() - data_start) as u32;
                    buf[len_pos..len_pos + 4].copy_from_slice(&encoded_len.to_le_bytes());

                    let packed_len = (dm.center_mask.len() + 7) / 8;
                    buf.extend_from_slice(&(packed_len as u32).to_le_bytes());
                    let m_start = buf.len();
                    buf.resize(m_start + packed_len, 0u8);
                    for (idx, &v) in dm.center_mask.iter().enumerate() {
                        if v != 0 {
                            buf[m_start + (idx >> 3)] |= 1u8 << (idx & 7);
                        }
                    }
                } else {
                    let gl_len = (dm.gl.len() * 2) as u32;
                    buf.extend_from_slice(&gl_len.to_le_bytes());
                    buf.reserve(dm.gl.len() * 2);
                    for &[g, l] in &dm.gl {
                        buf.push(g);
                        buf.push(l);
                    }
                }
            }
            None => buf.push(0),
        };

        for t in &self.targets {
            out.extend_from_slice(&t.file_len.to_le_bytes());
            push_dense(&mut out, &t.coarse_dense);
            push_dense(&mut out, &t.fine_dense);
        }
        out
    }

    fn try_load_dense_sidecar(&mut self, sidecar_path: &Path, expected_surface_len: u64) -> bool {
        let Ok(raw) = fs::read(sidecar_path) else {
            return false;
        };
        if raw.len() < DENSE_CACHE_MAGIC.len() || &raw[..DENSE_CACHE_MAGIC.len()] != DENSE_CACHE_MAGIC
        {
            return false;
        }
        let mut pos = DENSE_CACHE_MAGIC.len();
        let take = |pos: &mut usize, n: usize| -> Option<&[u8]> {
            let end = pos.checked_add(n)?;
            if end > raw.len() {
                return None;
            }
            let sl = &raw[*pos..end];
            *pos = end;
            Some(sl)
        };
        let read_u8 = |pos: &mut usize| -> Option<u8> { Some(take(pos, 1)?[0]) };
        let read_u32 = |pos: &mut usize| -> Option<u32> {
            let b = take(pos, 4)?;
            Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        };
        let read_u64 = |pos: &mut usize| -> Option<u64> {
            let b = take(pos, 8)?;
            Some(u64::from_le_bytes([
                b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
            ]))
        };
        let read_f32 = |pos: &mut usize| -> Option<f32> {
            let b = take(pos, 4)?;
            Some(f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        };

        let Some(dir_len) = read_u32(&mut pos) else {
            return false;
        };
        let Some(dir_bytes) = take(&mut pos, dir_len as usize) else {
            return false;
        };
        if dir_bytes != self.pack_dir.as_bytes() {
            return false;
        }
        if read_u64(&mut pos) != Some(expected_surface_len) {
            return false;
        }
        if read_u32(&mut pos) != Some(self.targets.len() as u32) {
            return false;
        }

        let read_dense =
            |pos: &mut usize, build_scan_coords: bool| -> Option<Option<DensePyramidMap>> {
                match read_u8(pos)? {
                    0 => Some(None),
                    1 => {
                        let scale = read_f32(pos)?;
                        let w = read_u32(pos)?;
                        let h = read_u32(pos)?;
                        let has_mask = read_u8(pos)? != 0;
                        let pix_cnt = (w as usize).checked_mul(h as usize)?;
                        let (gl, center_mask) = if has_mask {
                            let enc_len = read_u32(pos)? as usize;
                            let enc = take(pos, enc_len)?;
                            let mut gl = Vec::with_capacity(pix_cnt);
                            let mut ep = 0usize;
                            while ep < enc.len() {
                                let tag = enc[ep];
                                ep += 1;
                                let cnt = ((tag & 0x7F) as usize) + 1;
                                if (tag & 0x80) != 0 {
                                    gl.resize(gl.len() + cnt, [0u8, 18u8]);
                                } else {
                                    let need = cnt * 2;
                                    if ep + need > enc.len() {
                                        return None;
                                    }
                                    for chunk in enc[ep..ep + need].chunks_exact(2) {
                                        gl.push([chunk[0], chunk[1]]);
                                    }
                                    ep += need;
                                }
                            }
                            if gl.len() != pix_cnt {
                                return None;
                            }
                            let packed_len = read_u32(pos)? as usize;
                            if packed_len != (pix_cnt + 7) / 8 {
                                return None;
                            }
                            let packed = take(pos, packed_len)?;
                            let mut mask = vec![0u8; pix_cnt];
                            for i in 0..pix_cnt {
                                if (packed[i >> 3] & (1u8 << (i & 7))) != 0 {
                                    mask[i] = 255;
                                }
                            }
                            (gl, mask)
                        } else {
                            let gl_byte_len = read_u32(pos)? as usize;
                            if gl_byte_len != pix_cnt.checked_mul(2)? {
                                return None;
                            }
                            let gl_raw = take(pos, gl_byte_len)?;
                            let mut gl = Vec::with_capacity(pix_cnt);
                            for chunk in gl_raw.chunks_exact(2) {
                                gl.push([chunk[0], chunk[1]]);
                            }
                            (gl, Vec::new())
                        };
                        let mut dm = DensePyramidMap {
                            scale,
                            w,
                            h,
                            gl,
                            center_mask,
                            has_mask,
                            scan_coords_step2: Vec::new(),
                        };
                        if build_scan_coords && scale < 0.45 {
                            dm.rebuild_scan_coords();
                        }
                        Some(Some(dm))
                    }
                    _ => None,
                }
            };

        let mut loaded: Vec<(Option<DensePyramidMap>, Option<DensePyramidMap>)> =
            Vec::with_capacity(self.targets.len());
        for t in &self.targets {
            if read_u64(&mut pos) != Some(t.file_len) {
                return false;
            }
            let (Some(c), Some(f)) = (read_dense(&mut pos, true), read_dense(&mut pos, false))
            else {
                return false;
            };
            if c.is_none() || f.is_none() {
                return false;
            }
            loaded.push((c, f));
        }

        for (t, (c, f)) in self.targets.iter_mut().zip(loaded.into_iter()) {
            t.coarse_dense = c;
            t.fine_dense = f;
        }
        true
    }

    fn decode_binary(raw: &[u8]) -> Option<Self> {
        if raw.len() < INDEX_MAGIC.len() || &raw[..INDEX_MAGIC.len()] != INDEX_MAGIC {
            return None;
        }
        let mut pos = INDEX_MAGIC.len();
        let take = |pos: &mut usize, n: usize| -> Option<&[u8]> {
            let end = pos.checked_add(n)?;
            if end > raw.len() {
                return None;
            }
            let sl = &raw[*pos..end];
            *pos = end;
            Some(sl)
        };
        let read_u8 = |pos: &mut usize| -> Option<u8> { Some(take(pos, 1)?[0]) };
        let read_u32 = |pos: &mut usize| -> Option<u32> {
            let b = take(pos, 4)?;
            Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        };
        let read_u64 = |pos: &mut usize| -> Option<u64> {
            let b = take(pos, 8)?;
            Some(u64::from_le_bytes([
                b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
            ]))
        };
        let read_f32 = |pos: &mut usize| -> Option<f32> {
            let b = take(pos, 4)?;
            Some(f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        };
        let read_bytes = |pos: &mut usize| -> Option<Vec<u8>> {
            let len = read_u32(pos)? as usize;
            Some(take(pos, len)?.to_vec())
        };
        let read_str = |pos: &mut usize| -> Option<String> {
            let bytes = read_bytes(pos)?;
            String::from_utf8(bytes).ok()
        };
        let read_opt_str = |pos: &mut usize| -> Option<Option<String>> {
            match read_u8(pos)? {
                0 => Some(None),
                1 => Some(Some(read_str(pos)?)),
                _ => None,
            }
        };

        let pack_dir = read_str(&mut pos)?;
        let target_count = read_u32(&mut pos)? as usize;
        if target_count > 64 {
            return None;
        }
        let mut targets = Vec::with_capacity(target_count);
        for _ in 0..target_count {
            let target_kind = read_str(&mut pos)?;
            let scene_id = read_opt_str(&mut pos)?;
            let floor_id = read_opt_str(&mut pos)?;
            let img_w = read_u32(&mut pos)?;
            let img_h = read_u32(&mut pos)?;
            let file_len = read_u64(&mut pos)?;
            let thumb_w = read_u32(&mut pos)?;
            let thumb_h = read_u32(&mut pos)?;
            let thumb_gray = read_bytes(&mut pos)?;
            let thumb_mask = read_bytes(&mut pos)?;
            let level_count = read_u32(&mut pos)? as usize;
            if level_count > 32 {
                return None;
            }
            let mut levels = Vec::with_capacity(level_count);
            for _ in 0..level_count {
                let scale = read_f32(&mut pos)?;
                let kp_count = read_u32(&mut pos)? as usize;
                let byte_needed = kp_count.checked_mul(73)?;
                if pos.checked_add(byte_needed)? > raw.len() {
                    return None;
                }
                let mut keypoints = Vec::with_capacity(kp_count);
                for _ in 0..kp_count {
                    let x = read_f32(&mut pos)?;
                    let y = read_f32(&mut pos)?;
                    let desc = [
                        read_u64(&mut pos)?,
                        read_u64(&mut pos)?,
                        read_u64(&mut pos)?,
                        read_u64(&mut pos)?,
                    ];
                    let angle_bin = read_u8(&mut pos)?;
                    let rot_desc = [
                        read_u64(&mut pos)?,
                        read_u64(&mut pos)?,
                        read_u64(&mut pos)?,
                        read_u64(&mut pos)?,
                    ];
                    keypoints.push(Keypoint {
                        x,
                        y,
                        desc,
                        angle_bin,
                        rot_desc,
                    });
                }
                levels.push(PyramidLevel { scale, keypoints });
            }
            targets.push(IndexedTarget {
                target_kind,
                scene_id,
                floor_id,
                img_w,
                img_h,
                file_len,
                thumb_w,
                thumb_h,
                thumb_gray,
                thumb_mask,
                levels,
                coarse_dense: None,
                fine_dense: None,
                playable_rect: None,
                playable_mask_coarse: None,
                floor_anchors: Vec::new(),
            });
        }
        Some(Self { pack_dir, targets })
    }

    pub fn load_or_build(pack: &PackData, cache_file: &Path) -> Result<Self, String> {
        let pack_path = Path::new(&pack.pack_dir);
        let surface_path = pack_path.join("assets").join("map.webp");
        let surface_len = fs::metadata(&surface_path)
            .map_err(|e| format!("无法读取底图元数据: {}", e))?
            .len();
        let dense_sidecar = cache_file.with_extension("dense");

        if let Ok(raw) = fs::read(cache_file) {
            if let Some(mut cached) = Self::decode_binary(&raw) {
                let surface_ok = cached
                    .targets
                    .first()
                    .map(|t| t.file_len == surface_len && t.target_kind == "surface")
                    .unwrap_or(false);
                if cached.pack_dir == pack.pack_dir && surface_ok {
                    if !cached.try_load_dense_sidecar(&dense_sidecar, surface_len) {
                        cached.populate_edge_maps(pack);
                        let dense_blob = cached.encode_dense_sidecar(surface_len);
                        let dtmp = dense_sidecar.with_extension("dense.tmp");
                        if fs::write(&dtmp, dense_blob).is_ok() {
                            let _ = fs::rename(&dtmp, &dense_sidecar);
                        }
                    }
                    cached.populate_playable_bounds(pack);
                    return Ok(cached);
                }
            }
        }

        let tables = brief_tables();
        let mut indoor_specs: Vec<(String, String, std::path::PathBuf, u64)> = Vec::new();
        for scene in &pack.indoor.scenes {
            for floor in &scene.floors {
                let rel = floor.img.trim_start_matches("./");
                let fl_path = pack_path.join(rel);
                if !fl_path.is_file() {
                    continue;
                }
                if let Ok(meta) = fs::metadata(&fl_path) {
                    indoor_specs.push((scene.id.clone(), floor.id.clone(), fl_path, meta.len()));
                }
            }
        }

        // Cap simultaneous WebP decodes to <= 3 threads (1 surface + up to 2 indoor workers)
        // so low-RAM machines do not OOM while loading the companion alongside the game.
        let indoor_slots: Mutex<Vec<Option<IndexedTarget>>> =
            Mutex::new(vec![None; indoor_specs.len()]);
        let next_indoor = AtomicUsize::new(0);
        let indoor_workers = indoor_specs.len().min(2);

        let surface_res: Result<IndexedTarget, String> = std::thread::scope(|s| {
            let sp = surface_path.clone();
            let surface_handle = s.spawn(move || {
                let surface_gray = image::open(&sp)
                    .map_err(|e| format!("解码地面底图失败: {}", e))?
                    .into_luma8();
                Ok(build_target_index(
                    &surface_gray,
                    &surface_gray,
                    None,
                    "surface",
                    None,
                    None,
                    surface_len,
                    SURFACE_SCALES,
                    tables,
                ))
            });

            for _ in 0..indoor_workers {
                s.spawn(|| loop {
                    let i = next_indoor.fetch_add(1, Ordering::Relaxed);
                    if i >= indoor_specs.len() {
                        break;
                    }
                    let (ref sid, ref fid, ref fl_path, fl_len) = indoor_specs[i];
                    let built = image::open(fl_path).ok().map(|img| {
                        let rgba = img.into_rgba8();
                        let (raw_gray, opaque_mask) = rgba_to_luma_and_mask(&rgba, false);
                        let (orb_gray, _) = rgba_to_luma_and_mask(&rgba, true);
                        drop(rgba);
                        build_target_index(
                            &orb_gray,
                            &raw_gray,
                            Some(&opaque_mask),
                            "indoor",
                            Some(sid.clone()),
                            Some(fid.clone()),
                            fl_len,
                            INDOOR_SCALES,
                            tables,
                        )
                    });
                    if let Ok(mut guard) = indoor_slots.lock() {
                        guard[i] = built;
                    }
                });
            }

            surface_handle
                .join()
                .unwrap_or_else(|_| Err("地面底图特征构建线程异常".to_string()))
        });

        let indoor_built = indoor_slots.into_inner().unwrap_or_default();

        let mut targets = Vec::with_capacity(1 + indoor_built.len());
        targets.push(surface_res?);
        for t_opt in indoor_built {
            if let Some(t) = t_opt {
                targets.push(t);
            }
        }

        let mut index = Self {
            pack_dir: pack.pack_dir.clone(),
            targets,
        };
        index.populate_playable_bounds(pack);

        if let Some(parent) = cache_file.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let blob = index.encode_binary();
        let tmp = cache_file.with_extension("tmp");
        if fs::write(&tmp, blob).is_ok() {
            let _ = fs::rename(&tmp, cache_file);
        }
        let dense_blob = index.encode_dense_sidecar(surface_len);
        let dtmp = dense_sidecar.with_extension("dense.tmp");
        if fs::write(&dtmp, dense_blob).is_ok() {
            let _ = fs::rename(&dtmp, &dense_sidecar);
        }

        Ok(index)
    }

    /// Disambiguates multi-floor indoor scenes (e.g. Central Toroid B1..B4) using ZNCC over
    /// inter-floor luminance-discriminative chambers after geometric alignment `(s, tx, ty)`.
    fn disambiguate_indoor_floor(
        &self,
        screenshot: &GrayImage,
        base_cand: &TargetMatchCand,
        all_indoor_cands: &[TargetMatchCand],
    ) -> usize {
        let base_target = &self.targets[base_cand.t_idx];
        let Some(scene_id) = base_target.scene_id.as_deref() else {
            return base_cand.t_idx;
        };

        let siblings: Vec<usize> = self
            .targets
            .iter()
            .enumerate()
            .filter(|(_, t)| {
                t.target_kind == "indoor"
                    && t.scene_id.as_deref() == Some(scene_id)
                    && t.img_w == base_target.img_w
                    && t.img_h == base_target.img_h
                    && t.thumb_w == base_target.thumb_w
                    && t.thumb_h == base_target.thumb_h
                    && !t.thumb_gray.is_empty()
            })
            .map(|(idx, _)| idx)
            .collect();

        if siblings.len() <= 1 {
            return base_cand.t_idx;
        }

        let tw = base_target.thumb_w as usize;
        let th = base_target.thumb_h as usize;
        let scale_to_orig_x = base_target.img_w as f32 / tw as f32;
        let scale_to_orig_y = base_target.img_h as f32 / th as f32;
        let scr_w = screenshot.width() as f32;
        let scr_h = screenshot.height() as f32;
        let inv_s = 1.0 / base_cand.s;

        // Find pixels that are opaque, inside the visible screenshot ROI, and differ across sibling floors.
        let mut disc_indices = Vec::new();
        let mut fallback_indices = Vec::new();

        for py in 0..th {
            for px in 0..tw {
                let p_idx = py * tw + px;
                let any_opaque = siblings
                    .iter()
                    .any(|&ti| self.targets[ti].thumb_mask.get(p_idx).copied().unwrap_or(0) > 128);
                if !any_opaque {
                    continue;
                }
                let mx = (px as f32 + 0.5) * scale_to_orig_x;
                let my = (py as f32 + 0.5) * scale_to_orig_y;
                let sx = (mx - base_cand.tx) * inv_s;
                let sy = (my - base_cand.ty) * inv_s;
                if sx < scr_w * 0.08 || sx > scr_w * 0.92 || sy < scr_h * 0.08 || sy > scr_h * 0.92 {
                    continue;
                }
                let mut mn = 255u8;
                let mut mx_v = 0u8;
                for &ti in &siblings {
                    let v = self.targets[ti].thumb_gray[p_idx];
                    mn = mn.min(v);
                    mx_v = mx_v.max(v);
                }
                if mx_v.saturating_sub(mn) >= 10 {
                    disc_indices.push((p_idx, sx, sy));
                } else {
                    fallback_indices.push((p_idx, sx, sy));
                }
            }
        }

        let sample_pts = if disc_indices.len() >= 25 {
            &disc_indices
        } else {
            &fallback_indices
        };
        if sample_pts.len() < 16 {
            return base_cand.t_idx;
        }

        let mut scr_vals = Vec::with_capacity(sample_pts.len());
        let mut valid_pts = Vec::with_capacity(sample_pts.len());
        for &(p_idx, sx, sy) in sample_pts {
            if let Some(sv) = sample_gray_bilinear(screenshot, sx, sy) {
                scr_vals.push(sv);
                valid_pts.push(p_idx);
            }
        }
        if scr_vals.len() < 16 {
            return base_cand.t_idx;
        }

        let n = scr_vals.len() as f32;
        let mean_s: f32 = scr_vals.iter().sum::<f32>() / n;
        let var_s: f32 = scr_vals.iter().map(|&v| (v - mean_s) * (v - mean_s)).sum();
        if var_s < 1e-2 {
            return base_cand.t_idx;
        }

        let mut best_ti = base_cand.t_idx;
        let mut best_score = f32::NEG_INFINITY;

        for &ti in &siblings {
            let t = &self.targets[ti];
            let mut mean_t = 0.0f32;
            for &p_idx in &valid_pts {
                mean_t += t.thumb_gray[p_idx] as f32;
            }
            mean_t /= n;

            let mut cov = 0.0f32;
            let mut var_t = 0.0f32;
            for (k, &p_idx) in valid_pts.iter().enumerate() {
                let ds = scr_vals[k] - mean_s;
                let dt = t.thumb_gray[p_idx] as f32 - mean_t;
                cov += ds * dt;
                var_t += dt * dt;
            }
            if var_t < 1e-2 {
                continue;
            }
            let zncc = cov / (var_s * var_t).sqrt();
            let inlier_bonus = all_indoor_cands
                .iter()
                .find(|c| c.t_idx == ti)
                .map(|c| (c.inliers as f32) * 0.004)
                .unwrap_or(0.0);
            let score = zncc + inlier_bonus;
            if score > best_score {
                best_score = score;
                best_ti = ti;
            }
        }

        best_ti
    }

    pub fn match_viewport(&self, screenshot: &GrayImage) -> ViewportMatchResult {
        self.match_viewport_internal(screenshot).0
    }

    /// Matches an open in-game `M` big map from an RGBA screenshot and, when aligned,
    /// extracts the warm-gold player chevron position & heading directly from the color image.
    pub fn match_viewport_rgba(&self, screenshot_rgba: &RgbaImage) -> ViewportMatchResult {
        let sw = screenshot_rgba.width();
        let sh = screenshot_rgba.height();
        let mut gray_raw = Vec::with_capacity((sw * sh) as usize);
        for px in screenshot_rgba.pixels() {
            let r = px.0[0] as u32;
            let g = px.0[1] as u32;
            let b = px.0[2] as u32;
            gray_raw.push(((77 * r + 150 * g + 29 * b) >> 8) as u8);
        }
        let gray = GrayImage::from_raw(sw, sh, gray_raw).unwrap();
        let (mut vp, geom) = self.match_viewport_internal(&gray);
        if vp.matched {
            if let Some((t_idx, s, tx, ty)) = geom {
                if let Some((sx, sy, heading_deg)) =
                    detect_player_chevron_on_viewport(screenshot_rgba)
                {
                    let target = &self.targets[t_idx];
                    let mx = (s as f64) * (sx as f64) + (tx as f64);
                    let my = (s as f64) * (sy as f64) + (ty as f64);
                    if is_playable_point_on_target(target, mx, my) {
                        vp.player_map_pixel = Some([mx, my]);
                        vp.player_lat_lng = Some([target.img_h as f64 - my, mx]);
                        vp.player_heading_deg = Some(heading_deg);
                    }
                }
            }
        }
        vp
    }

    fn match_viewport_internal(
        &self,
        screenshot: &GrayImage,
    ) -> (ViewportMatchResult, Option<(usize, f32, f32, f32)>) {
        let t0 = Instant::now();
        let scr_w = screenshot.width();
        let scr_h = screenshot.height();

        if scr_w < 200 || scr_h < 200 || self.targets.is_empty() {
            return (
                ViewportMatchResult {
                    matched: false,
                    target_kind: "none".to_string(),
                    scene_id: None,
                    floor_id: None,
                    leaflet_bounds: None,
                    center_lat_lng: None,
                    pixel_rect: None,
                    scale_map_per_screen: None,
                    inliers: 0,
                    confidence: 0.0,
                    elapsed_ms: t0.elapsed().as_millis() as u64,
                    message: "地图定位数据尚未就绪".to_string(),
                    player_lat_lng: None,
                    player_map_pixel: None,
                    player_heading_deg: None,
                },
                None,
            );
        }

        let tables = brief_tables();
        let work_w = scr_w.min(QUERY_WORK_WIDTH);
        let q_scale = work_w as f32 / scr_w as f32;
        let work_h = ((scr_h as f32 * q_scale).round() as u32).max(64);
        let work_img = if work_w == scr_w {
            screenshot.clone()
        } else {
            resize_gray_triangle_fast(screenshot, work_w, work_h)
        };

        // Ignore outer 10% border where game HUD bars, compass, and side buttons sit.
        let roi = (
            (work_w as f32 * 0.10) as u32,
            (work_h as f32 * 0.10) as u32,
            (work_w as f32 * 0.90) as u32,
            (work_h as f32 * 0.90) as u32,
        );
        let q_kps = extract_keypoints_in_region(&work_img, q_scale, roi, 32, 3, 90.0, None, tables);

        if q_kps.len() < 20 {
            return (
                ViewportMatchResult {
                    matched: false,
                    target_kind: "none".to_string(),
                    scene_id: None,
                    floor_id: None,
                    leaflet_bounds: None,
                    center_lat_lng: None,
                    pixel_rect: None,
                    scale_map_per_screen: None,
                    inliers: 0,
                    confidence: 0.0,
                    elapsed_ms: t0.elapsed().as_millis() as u64,
                    message: "未检测到打开的游戏内大地图".to_string(),
                    player_lat_lng: None,
                    player_map_pixel: None,
                    player_heading_deg: None,
                },
                None,
            );
        }

        let q_descs: Vec<[u64; 4]> = q_kps.iter().map(|q| q.desc).collect();
        let match_level = |t_idx: usize, l_idx: usize| -> Option<TargetMatchCand> {
            let target = &self.targets[t_idx];
            let level = &target.levels[l_idx];
            if level.keypoints.len() < 16 {
                return None;
            }
            let s_expected = q_scale / level.scale;
            let s_min = s_expected * 0.68;
            let s_max = s_expected * 1.45;
            let tol = (4.8 / level.scale).clamp(5.5, 24.0);
            let tol2 = tol * tol;

            // Pack 32-byte descriptors contiguously (vs 80-byte Keypoint) for L1/L2 cache density.
            let m_descs: Vec<[u64; 4]> = level.keypoints.iter().map(|m| m.desc).collect();
            let mut matches = Vec::with_capacity(256);
            for (qi, qd) in q_descs.iter().enumerate() {
                let mut d1 = u32::MAX;
                let mut d2 = u32::MAX;
                let mut best_k = 0usize;
                for (ki, md) in m_descs.iter().enumerate() {
                    let d = hamming_256(qd, md);
                    if d < d1 {
                        d2 = d1;
                        d1 = d;
                        best_k = ki;
                    } else if d < d2 {
                        d2 = d;
                    }
                }
                if d1 <= 68 && (d1 as f32) < 0.84 * (d2 as f32) {
                    let q = &q_kps[qi];
                    let m = &level.keypoints[best_k];
                    matches.push(CandidateMatch {
                        qx: q.x,
                        qy: q.y,
                        mx: m.x,
                        my: m.y,
                    });
                }
            }

            if matches.len() < 12 {
                return None;
            }

            let n = matches.len();
            let mut rng_state: u64 =
                0x1337_5A9E_4242_0001 ^ ((t_idx as u64) << 16) ^ (n as u64);
            let mut level_best_count = 0usize;
            let mut level_best_params = (s_expected, 0.0f32, 0.0f32);

            let iterations = 1500usize.min(n * n);
            for _ in 0..iterations {
                let i = (splitmix64(&mut rng_state) as usize) % n;
                let mut j = (splitmix64(&mut rng_state) as usize) % n;
                if i == j {
                    j = (j + 1) % n;
                }
                let a = &matches[i];
                let b = &matches[j];
                let dx_q = b.qx - a.qx;
                let dy_q = b.qy - a.qy;
                let denom = dx_q * dx_q + dy_q * dy_q;
                if denom < 1600.0 {
                    continue;
                }

                let dx_m = b.mx - a.mx;
                let dy_m = b.my - a.my;
                let s = (dx_m * dx_q + dy_m * dy_q) / denom;
                if !(s >= s_min && s <= s_max) {
                    continue;
                }
                let rx = dx_m - s * dx_q;
                let ry = dy_m - s * dy_q;
                if rx * rx + ry * ry > tol2 * 2.0 {
                    continue;
                }

                let tx = 0.5 * ((a.mx - s * a.qx) + (b.mx - s * b.qx));
                let ty = 0.5 * ((a.my - s * a.qy) + (b.my - s * b.qy));

                let mut count = 0usize;
                for m in &matches {
                    let ex = s * m.qx + tx - m.mx;
                    let ey = s * m.qy + ty - m.my;
                    if ex * ex + ey * ey <= tol2 {
                        count += 1;
                    }
                }

                if count > level_best_count {
                    level_best_count = count;
                    level_best_params = (s, tx, ty);
                }
            }

            if level_best_count < 11 {
                return None;
            }

            let (mut s, mut tx, mut ty) = level_best_params;
            let mut inlier_indices = Vec::with_capacity(level_best_count);
            for (idx, m) in matches.iter().enumerate() {
                let ex = s * m.qx + tx - m.mx;
                let ey = s * m.qy + ty - m.my;
                if ex * ex + ey * ey <= tol2 {
                    inlier_indices.push(idx);
                }
            }

            if inlier_indices.len() >= 11 {
                let inv_n = 1.0 / inlier_indices.len() as f32;
                let (mut qmx, mut qmy, mut mmx, mut mmy) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
                for &idx in &inlier_indices {
                    let m = &matches[idx];
                    qmx += m.qx;
                    qmy += m.qy;
                    mmx += m.mx;
                    mmy += m.my;
                }
                qmx *= inv_n;
                qmy *= inv_n;
                mmx *= inv_n;
                mmy *= inv_n;

                let mut num = 0.0f32;
                let mut den = 0.0f32;
                for &idx in &inlier_indices {
                    let m = &matches[idx];
                    let dqx = m.qx - qmx;
                    let dqy = m.qy - qmy;
                    num += (m.mx - mmx) * dqx + (m.my - mmy) * dqy;
                    den += dqx * dqx + dqy * dqy;
                }
                if den > 1e-3 {
                    let refined_s = num / den;
                    if refined_s >= s_min && refined_s <= s_max {
                        s = refined_s;
                        tx = mmx - s * qmx;
                        ty = mmy - s * qmy;
                    }
                }
            }

            let mut refined_count = 0usize;
            let (mut qx_min, mut qy_min, mut qx_max, mut qy_max) = (
                f32::INFINITY,
                f32::INFINITY,
                f32::NEG_INFINITY,
                f32::NEG_INFINITY,
            );
            for m in &matches {
                let ex = s * m.qx + tx - m.mx;
                let ey = s * m.qy + ty - m.my;
                if ex * ex + ey * ey <= tol2 {
                    refined_count += 1;
                    qx_min = qx_min.min(m.qx);
                    qy_min = qy_min.min(m.qy);
                    qx_max = qx_max.max(m.qx);
                    qy_max = qy_max.max(m.qy);
                }
            }
            let ratio = refined_count as f32 / matches.len() as f32;
            let inlier_span_w = (qx_max - qx_min).max(0.0);
            let inlier_span_h = (qy_max - qy_min).max(0.0);
            let spread_ok = if target.target_kind == "indoor" {
                inlier_span_w >= (scr_w as f32) * 0.08
                    && inlier_span_h >= (scr_h as f32) * 0.08
                    && inlier_span_w.max(inlier_span_h) >= (scr_w.min(scr_h) as f32) * 0.16
            } else {
                inlier_span_w >= (scr_w as f32) * 0.14 && inlier_span_h >= (scr_h as f32) * 0.14
            };
            if !spread_ok {
                return None;
            }

            Some(TargetMatchCand {
                t_idx,
                inliers: refined_count,
                ratio,
                s,
                tx,
                ty,
                qx_min,
                qy_min,
                qx_max,
                qy_max,
            })
        };

        let mut jobs: Vec<(usize, usize, usize)> = Vec::new();
        for (t_idx, target) in self.targets.iter().enumerate() {
            for (l_idx, level) in target.levels.iter().enumerate() {
                if level.keypoints.len() >= 16 {
                    jobs.push((t_idx, l_idx, level.keypoints.len()));
                }
            }
        }
        // Longest-Processing-Time order so the densest surface levels start immediately.
        jobs.sort_by_key(|&(_, _, klen)| std::cmp::Reverse(klen));

        let mut level_hits: Vec<(usize, usize, TargetMatchCand)> = if jobs.len() <= 2 {
            jobs.iter()
                .filter_map(|&(t_idx, l_idx, _)| {
                    match_level(t_idx, l_idx).map(|cand| (t_idx, l_idx, cand))
                })
                .collect()
        } else {
            let max_threads = std::thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(4)
                .clamp(2, 6);
            let worker_count = jobs.len().min(max_threads);
            let next_job = AtomicUsize::new(0);
            let hits_mutex: Mutex<Vec<(usize, usize, TargetMatchCand)>> =
                Mutex::new(Vec::with_capacity(16));

            std::thread::scope(|scope| {
                for _ in 0..worker_count {
                    scope.spawn(|| {
                        let mut local_hits = Vec::new();
                        loop {
                            let idx = next_job.fetch_add(1, Ordering::Relaxed);
                            if idx >= jobs.len() {
                                break;
                            }
                            let (t_idx, l_idx, _) = jobs[idx];
                            if let Some(cand) = match_level(t_idx, l_idx) {
                                local_hits.push((t_idx, l_idx, cand));
                            }
                        }
                        if !local_hits.is_empty() {
                            if let Ok(mut guard) = hits_mutex.lock() {
                                guard.extend(local_hits);
                            }
                        }
                    });
                }
            });
            hits_mutex.into_inner().unwrap_or_default()
        };

        // Fold in deterministic (t_idx, l_idx) order for bit-exact tie-breaking equivalence.
        level_hits.sort_by_key(|&(t_idx, l_idx, _)| (t_idx, l_idx));
        let mut per_target_best: Vec<Option<TargetMatchCand>> = vec![None; self.targets.len()];
        for (t_idx, _l_idx, cand) in level_hits {
            let replace = per_target_best[t_idx]
                .as_ref()
                .map(|b| {
                    cand.inliers > b.inliers
                        || (cand.inliers == b.inliers && cand.ratio > b.ratio)
                })
                .unwrap_or(true);
            if replace {
                per_target_best[t_idx] = Some(cand);
            }
        }

        let mut best_surface: Option<TargetMatchCand> = None;
        let mut indoor_cands: Vec<TargetMatchCand> = Vec::new();
        for (t_idx, cand_opt) in per_target_best.into_iter().enumerate() {
            if let Some(cand) = cand_opt {
                if self.targets[t_idx].target_kind == "surface" {
                    best_surface = Some(cand);
                } else {
                    indoor_cands.push(cand);
                }
            }
        }

        // Verify candidate geometry, playable-region overlap, and dense Sobel+luma ZNCC
        // so non-map fullscreen UIs (e.g. gacha summon screens, cutscenes, menus) can never
        // pass via coincidental sparse ORB matches or degenerate out-of-bounds projections.
        let mut work_grad_cache: Option<(Vec<u8>, Vec<u8>)> = None;
        let build_work_dense = || -> (Vec<u8>, Vec<u8>) {
            let wu = work_w as usize;
            let hu = work_h as usize;
            let sm = smooth_3x3_slice(work_img.as_raw(), wu, hu);
            let mut grad = vec![0u8; wu * hu];
            for y in 1..hu.saturating_sub(1) {
                let r0 = (y - 1) * wu;
                let r1 = y * wu;
                let r2 = (y + 1) * wu;
                for x in 1..wu.saturating_sub(1) {
                    let gx = -(sm[r0 + x - 1] as i32)
                        + (sm[r0 + x + 1] as i32)
                        - 2 * (sm[r1 + x - 1] as i32)
                        + 2 * (sm[r1 + x + 1] as i32)
                        - (sm[r2 + x - 1] as i32)
                        + (sm[r2 + x + 1] as i32);
                    let gy = -(sm[r0 + x - 1] as i32)
                        - 2 * (sm[r0 + x] as i32)
                        - (sm[r0 + x + 1] as i32)
                        + (sm[r2 + x - 1] as i32)
                        + 2 * (sm[r2 + x] as i32)
                        + (sm[r2 + x + 1] as i32);
                    grad[r1 + x] = (((gx * gx + gy * gy) as f32).sqrt() * 0.35).min(255.0) as u8;
                }
            }
            (sm, grad)
        };

        let compute_projected_screen_rect = |cand: &TargetMatchCand, target: &IndexedTarget| -> (f64, f64, f64, f64) {
            let span_w = (cand.qx_max - cand.qx_min).max(0.0);
            let span_h = (cand.qy_max - cand.qy_min).max(0.0);
            let (sx0, sy0, sx1, sy1) = if target.target_kind == "surface"
                && span_w > 100.0
                && span_h > 80.0
                && span_w < (scr_w as f32 * 0.58)
                && span_h < (scr_h as f32 * 0.58)
            {
                let pad_x = span_w * 0.14;
                let pad_y = span_h * 0.14;
                (
                    (cand.qx_min - pad_x).clamp(0.0, scr_w as f32),
                    (cand.qy_min - pad_y).clamp(0.0, scr_h as f32),
                    (cand.qx_max + pad_x).clamp(0.0, scr_w as f32),
                    (cand.qy_max + pad_y).clamp(0.0, scr_h as f32),
                )
            } else {
                (0.0f32, 0.0f32, scr_w as f32, scr_h as f32)
            };
            let raw_px_min = (cand.s as f64) * (sx0 as f64) + (cand.tx as f64);
            let raw_py_min = (cand.s as f64) * (sy0 as f64) + (cand.ty as f64);
            let raw_px_max = (cand.s as f64) * (sx1 as f64) + (cand.tx as f64);
            let raw_py_max = (cand.s as f64) * (sy1 as f64) + (cand.ty as f64);
            (raw_px_min, raw_py_min, raw_px_max, raw_py_max)
        };

        let verify_cand = |cand: &TargetMatchCand, work_dense: &(Vec<u8>, Vec<u8>)| -> bool {
            let target = &self.targets[cand.t_idx];
            if !cand.s.is_finite() || !cand.tx.is_finite() || !cand.ty.is_finite() || cand.s <= 0.05 {
                return false;
            }
            let (raw_x0, raw_y0, raw_x1, raw_y1) = compute_projected_screen_rect(cand, target);
            if !raw_x0.is_finite()
                || !raw_y0.is_finite()
                || !raw_x1.is_finite()
                || !raw_y1.is_finite()
                || raw_x1 <= raw_x0 + 16.0
                || raw_y1 <= raw_y0 + 16.0
            {
                return false;
            }
            let [pr_x0, pr_y0, pr_x1, pr_y1] = target
                .playable_rect
                .unwrap_or([0.0, 0.0, target.img_w as f32, target.img_h as f32]);
            let ov_w = (raw_x1.min(pr_x1 as f64) - raw_x0.max(pr_x0 as f64)).max(0.0);
            let ov_h = (raw_y1.min(pr_y1 as f64) - raw_y0.max(pr_y0 as f64)).max(0.0);

            if target.target_kind == "surface" {
                let cx0 = raw_x0.clamp(0.0, target.img_w as f64);
                let cy0 = raw_y0.clamp(0.0, target.img_h as f64);
                let cx1 = raw_x1.clamp(0.0, target.img_w as f64);
                let cy1 = raw_y1.clamp(0.0, target.img_h as f64);
                let min_w = (target.img_w as f64 * 0.15).min(220.0);
                let min_h = (target.img_h as f64 * 0.15).min(140.0);
                if (cx1 - cx0) < min_w || (cy1 - cy0) < min_h {
                    return false;
                }
                let proj_area = (raw_x1 - raw_x0) * (raw_y1 - raw_y0);
                if ov_w < min_w.min(180.0)
                    || ov_h < min_h.min(120.0)
                    || (ov_w * ov_h) < proj_area * 0.24
                {
                    return false;
                }
            } else {
                let play_w = (pr_x1 - pr_x0).max(1.0) as f64;
                let play_h = (pr_y1 - pr_y0).max(1.0) as f64;
                if ov_w < (play_w * 0.20).min(160.0) || ov_h < (play_h * 0.20).min(140.0) {
                    return false;
                }
            }

            let Some(coarse) = target.coarse_dense.as_ref() else {
                return true;
            };
            let (ref w_luma, ref w_grad) = work_dense;
            let wu = work_w as usize;
            let hu = work_h as usize;
            let cw = coarse.w as i32;
            let ch = coarse.h as i32;
            let cwu = coarse.w as usize;
            let is_indoor = target.target_kind == "indoor";

            let wx0 = ((work_w as f32 * 0.10) as usize).max(2);
            let wx1 = ((work_w as f32 * 0.90) as usize).min(wu.saturating_sub(2));
            let wy0 = ((work_h as f32 * 0.10) as usize).max(2);
            let wy1 = ((work_h as f32 * 0.90) as usize).min(hu.saturating_sub(2));
            let inv_qs = 1.0 / q_scale;

            let eval_dense = |step: usize| -> Option<(usize, f32, f32)> {
                let (mut sqg, mut smg, mut sqg2, mut smg2, mut dotg) =
                    (0.0f64, 0.0f64, 0.0f64, 0.0f64, 0.0f64);
                let (mut sql, mut sml, mut sql2, mut sml2, mut dotl) =
                    (0.0f64, 0.0f64, 0.0f64, 0.0f64, 0.0f64);
                let mut n = 0usize;

                for wy in (wy0..wy1).step_by(step) {
                    let sy = wy as f32 * inv_qs;
                    let my = cand.s * sy + cand.ty;
                    let cy = (my * coarse.scale).round() as i32;
                    if cy < 1 || cy >= ch - 1 {
                        continue;
                    }
                    let c_row = cy as usize * cwu;
                    let w_row = wy * wu;
                    for wx in (wx0..wx1).step_by(step) {
                        let sx = wx as f32 * inv_qs;
                        let mx = cand.s * sx + cand.tx;
                        let cx = (mx * coarse.scale).round() as i32;
                        if cx < 1 || cx >= cw - 1 {
                            continue;
                        }
                        let c_idx = c_row + cx as usize;
                        if coarse.has_mask && coarse.center_mask[c_idx] == 0 {
                            continue;
                        }
                        let w_idx = w_row + wx;
                        let qg = w_grad[w_idx] as f64;
                        let [mg_u8, ml_u8] = coarse.gl[c_idx];
                        let mg = mg_u8 as f64;
                        let ql = w_luma[w_idx] as f64;
                        let ml = ml_u8 as f64;
                        sqg += qg;
                        smg += mg;
                        sqg2 += qg * qg;
                        smg2 += mg * mg;
                        dotg += qg * mg;
                        sql += ql;
                        sml += ml;
                        sql2 += ql * ql;
                        sml2 += ml * ml;
                        dotl += ql * ml;
                        n += 1;
                    }
                }
                if n < 24 {
                    return None;
                }
                let nf = n as f64;
                let vqg = sqg2 - (sqg * sqg) / nf;
                let vmg = smg2 - (smg * smg) / nf;
                let vql = sql2 - (sql * sql) / nf;
                let vml = sml2 - (sml * sml) / nf;
                let zg = if vqg > 40.0 && vmg > 40.0 {
                    ((dotg - (sqg * smg) / nf) / (vqg * vmg).sqrt()) as f32
                } else {
                    0.0
                };
                let zl = if vql > 40.0 && vml > 40.0 {
                    ((dotl - (sql * sml) / nf) / (vql * vml).sqrt()) as f32
                } else {
                    0.0
                };
                Some((n, zg, zl))
            };

            let base_step = ((work_w as usize) / 64).clamp(6, 12);
            let res = eval_dense(base_step).or_else(|| {
                if is_indoor {
                    eval_dense(3)
                } else {
                    None
                }
            });
            let Some((n, zg, zl)) = res else {
                return false;
            };
            let min_samples = if is_indoor { 24 } else { 40 };
            if n < min_samples {
                return false;
            }
            let combined = 0.55 * zg + 0.45 * zl;
            combined >= 0.20 && (zg >= 0.14 || zl >= 0.22)
        };

        // Priority decision: In-game underground M map overlays sewer corridors on top of dimmed surface streets.
        // Therefore any strong geometrically-consistent indoor match takes priority over outer surface streets.
        let best_indoor = {
            let qualified_indoor: Vec<TargetMatchCand> = indoor_cands
                .iter()
                .filter(|c| {
                    (c.inliers >= 12 && c.ratio >= 0.16) || (c.inliers >= 16 && c.ratio >= 0.12)
                })
                .cloned()
                .collect();
            if qualified_indoor.is_empty() {
                None
            } else {
                let wd = work_grad_cache.get_or_insert_with(&build_work_dense);
                qualified_indoor
                    .into_iter()
                    .filter(|c| verify_cand(c, wd))
                    .max_by(|a, b| {
                        a.inliers
                            .cmp(&b.inliers)
                            .then_with(|| a.ratio.total_cmp(&b.ratio))
                    })
            }
        };

        let chosen = if let Some(mut ind) = best_indoor {
            let disambiguated_idx = self.disambiguate_indoor_floor(screenshot, &ind, &indoor_cands);
            if disambiguated_idx != ind.t_idx {
                if let Some(sibling_cand) =
                    indoor_cands.iter().find(|c| c.t_idx == disambiguated_idx)
                {
                    if sibling_cand.inliers >= 12 {
                        ind = sibling_cand.clone();
                    } else {
                        ind.t_idx = disambiguated_idx;
                    }
                } else {
                    ind.t_idx = disambiguated_idx;
                }
            }
            Some(ind)
        } else if let Some(surf) = best_surface.filter(|surf| {
            (surf.inliers >= 18 && surf.ratio >= 0.12) || (surf.inliers >= 14 && surf.ratio >= 0.28)
        }) {
            let wd = work_grad_cache.get_or_insert_with(&build_work_dense);
            if verify_cand(&surf, wd) {
                Some(surf)
            } else {
                None
            }
        } else {
            None
        };

        let elapsed_ms = t0.elapsed().as_millis() as u64;
        if let Some(cand) = chosen {
            let target = &self.targets[cand.t_idx];
            let span_w = (cand.qx_max - cand.qx_min).max(0.0);
            let span_h = (cand.qy_max - cand.qy_min).max(0.0);
            // For surface windowed mode, tight-crop around inlier cluster; for indoor, always project full screen
            let (sx0, sy0, sx1, sy1) = if target.target_kind == "surface"
                && span_w > 100.0
                && span_h > 80.0
                && span_w < (scr_w as f32 * 0.58)
                && span_h < (scr_h as f32 * 0.58)
            {
                let pad_x = span_w * 0.14;
                let pad_y = span_h * 0.14;
                (
                    (cand.qx_min - pad_x).clamp(0.0, scr_w as f32),
                    (cand.qy_min - pad_y).clamp(0.0, scr_h as f32),
                    (cand.qx_max + pad_x).clamp(0.0, scr_w as f32),
                    (cand.qy_max + pad_y).clamp(0.0, scr_h as f32),
                )
            } else {
                (0.0f32, 0.0f32, scr_w as f32, scr_h as f32)
            };

            let raw_px_min = (cand.s as f64) * (sx0 as f64) + (cand.tx as f64);
            let raw_py_min = (cand.s as f64) * (sy0 as f64) + (cand.ty as f64);
            let raw_px_max = (cand.s as f64) * (sx1 as f64) + (cand.tx as f64);
            let raw_py_max = (cand.s as f64) * (sy1 as f64) + (cand.ty as f64);

            let (px_min, py_min, px_max, py_max, bounds) = if target.target_kind == "indoor" {
                let lim_w = target.img_w as f64 + 4096.0;
                let lim_h = target.img_h as f64 + 4096.0;
                let x0 = raw_px_min.clamp(-4096.0, lim_w);
                let y0 = raw_py_min.clamp(-4096.0, lim_h);
                let x1 = raw_px_max.clamp(-4096.0, lim_w);
                let y1 = raw_py_max.clamp(-4096.0, lim_h);
                let b = pixel_rect_to_leaflet_bounds_unclamped(x0, y0, x1, y1, target.img_h);
                (x0, y0, x1, y1, b)
            } else {
                let x0 = raw_px_min.clamp(0.0, target.img_w as f64);
                let y0 = raw_py_min.clamp(0.0, target.img_h as f64);
                let x1 = raw_px_max.clamp(0.0, target.img_w as f64);
                let y1 = raw_py_max.clamp(0.0, target.img_h as f64);
                let b =
                    pixel_rect_to_leaflet_bounds(x0, y0, x1, y1, target.img_w, target.img_h);
                (x0, y0, x1, y1, b)
            };
            let center_lat = 0.5 * (bounds[0][0] + bounds[1][0]);
            let center_lng = 0.5 * (bounds[0][1] + bounds[1][1]);
            let confidence = ((cand.inliers as f32 / 60.0).min(1.0) * 0.65
                + cand.ratio.min(1.0) * 0.35)
                .clamp(0.0, 1.0);

            let friendly_msg = if target.target_kind == "indoor" {
                "已切换至当前地下区域视野".to_string()
            } else {
                "已同步至当前地图区域".to_string()
            };

            return (
                ViewportMatchResult {
                    matched: true,
                    target_kind: target.target_kind.clone(),
                    scene_id: target.scene_id.clone(),
                    floor_id: target.floor_id.clone(),
                    leaflet_bounds: Some(bounds),
                    center_lat_lng: Some([center_lat, center_lng]),
                    pixel_rect: Some([px_min, py_min, px_max, py_max]),
                    scale_map_per_screen: Some(cand.s as f64),
                    inliers: cand.inliers,
                    confidence,
                    elapsed_ms,
                    message: friendly_msg,
                    player_lat_lng: None,
                    player_map_pixel: None,
                    player_heading_deg: None,
                },
                Some((cand.t_idx, cand.s, cand.tx, cand.ty)),
            );
        }

        (
            ViewportMatchResult {
                matched: false,
                target_kind: "none".to_string(),
                scene_id: None,
                floor_id: None,
                leaflet_bounds: None,
                center_lat_lng: None,
                pixel_rect: None,
                scale_map_per_screen: None,
                inliers: 0,
                confidence: 0.0,
                elapsed_ms,
                message: "未检测到打开的游戏大地图".to_string(),
                player_lat_lng: None,
                player_map_pixel: None,
                player_heading_deg: None,
            },
            None,
        )
    }

    /// Rotation-invariant minimap localization:
    /// Stage 1: ORB rotated BRIEF + 2-point 2D similarity RANSAC (local neighborhood first, global fallback).
    /// Stage 2: Sobel edge-gradient ZNCC patch refinement for low-corner bridges/plazas/straight corridors.
    pub fn match_minimap(
        &self,
        minimap_img: &GrayImage,
        hint: Option<&MinimapHint>,
    ) -> MinimapMatchResult {
        let t0 = Instant::now();
        let w = minimap_img.width();
        let h = minimap_img.height();

        if w < 100 || h < 100 || self.targets.is_empty() {
            return MinimapMatchResult {
                matched: false,
                occluded: true,
                target_kind: "none".to_string(),
                scene_id: None,
                floor_id: None,
                map_pixel: None,
                leaflet_pos: None,
                scale_map_per_screen: None,
                heading_deg: 0.0,
                map_rot_deg: 0.0,
                inliers: 0,
                confidence: 0.0,
                used_gradient_fallback: false,
                elapsed_ms: t0.elapsed().as_millis() as u64,
            };
        }

        let work_side = w.min(h).min(MINIMAP_WORK_SIZE);
        let q_scale = work_side as f32 / w.min(h) as f32;
        let work_w = ((w as f32 * q_scale).round() as u32).max(64);
        let work_h = ((h as f32 * q_scale).round() as u32).max(64);
        let work_img = if work_w == w && work_h == h {
            minimap_img.clone()
        } else {
            resize_gray_triangle_fast(minimap_img, work_w, work_h)
        };

        let cx_work = work_w as f32 * 0.5;
        let cy_work = work_h as f32 * 0.5;
        let r_min = work_side as f32 * 0.11;
        let r_max = work_side as f32 * 0.44;
        let r_min2 = r_min * r_min;
        let r_max2 = r_max * r_max;

        // Build annular mask (excludes center player arrow icon and outer HUD bezel) and check occlusion
        let mut ring_mask = vec![false; (work_w * work_h) as usize];
        let mut sum = 0.0f64;
        let mut sum2 = 0.0f64;
        let mut cnt = 0usize;
        let raw = work_img.as_raw();
        for y in 0..work_h {
            let dy = y as f32 - cy_work;
            for x in 0..work_w {
                let dx = x as f32 - cx_work;
                let d2 = dx * dx + dy * dy;
                if d2 >= r_min2 && d2 <= r_max2 {
                    let idx = (y * work_w + x) as usize;
                    ring_mask[idx] = true;
                    let v = raw[idx] as f64;
                    sum += v;
                    sum2 += v * v;
                    cnt += 1;
                }
            }
        }
        if cnt < 200 {
            return MinimapMatchResult {
                matched: false,
                occluded: true,
                target_kind: "none".to_string(),
                scene_id: None,
                floor_id: None,
                map_pixel: None,
                leaflet_pos: None,
                scale_map_per_screen: None,
                heading_deg: 0.0,
                map_rot_deg: 0.0,
                inliers: 0,
                confidence: 0.0,
                used_gradient_fallback: false,
                elapsed_ms: t0.elapsed().as_millis() as u64,
            };
        }
        let mean = sum / cnt as f64;
        let var = (sum2 / cnt as f64) - mean * mean;
        if var < 28.0 {
            // Flat black loading screen / solid menu overlay
            return MinimapMatchResult {
                matched: false,
                occluded: true,
                target_kind: "none".to_string(),
                scene_id: None,
                floor_id: None,
                map_pixel: None,
                leaflet_pos: None,
                scale_map_per_screen: None,
                heading_deg: 0.0,
                map_rot_deg: 0.0,
                inliers: 0,
                confidence: 0.0,
                used_gradient_fallback: false,
                elapsed_ms: t0.elapsed().as_millis() as u64,
            };
        }

        let tables = brief_tables();
        let q_kps = extract_keypoints_in_region(
            &work_img,
            q_scale,
            (0, 0, work_w, work_h),
            20,
            3,
            75.0,
            Some(&ring_mask),
            tables,
        );

        let roi_center = hint
            .and_then(|h| h.roi_center)
            .unwrap_or([w as f32 * 0.5, h as f32 * 0.5]);

        // Helper closure to run rotated 2-point similarity RANSAC against a target & optional spatial window
        let run_target_rot_match = |t_idx: usize,
                                    local_win: Option<(f32, f32, f32)>|
         -> Option<(usize, f32, f32, f32, f32, f32)> {
            if q_kps.len() < 10 {
                return None;
            }
            let target = &self.targets[t_idx];
            let mut best: Option<(usize, f32, f32, f32, f32, f32)> = None;

            for level in &target.levels {
                if level.scale < 0.35 {
                    continue;
                }
                let s_expected = q_scale / level.scale;
                let s_min = s_expected * 0.62;
                let s_max = s_expected * 1.55;
                let tol = (6.0 / level.scale).max(5.5);
                let tol2 = tol * tol;

                let cand_map_kps: Vec<&Keypoint> = if let Some((hx, hy, rad)) = local_win {
                    level
                        .keypoints
                        .iter()
                        .filter(|kp| (kp.x - hx).abs() <= rad && (kp.y - hy).abs() <= rad)
                        .collect()
                } else {
                    level.keypoints.iter().collect()
                };
                if cand_map_kps.len() < 12 {
                    continue;
                }

                let mut matches = Vec::with_capacity(128);
                for q in &q_kps {
                    let mut d1 = u32::MAX;
                    let mut d2 = u32::MAX;
                    let mut best_k = 0usize;
                    for (ki, m) in cand_map_kps.iter().enumerate() {
                        let d = hamming_256(&q.rot_desc, &m.rot_desc);
                        if d < d1 {
                            d2 = d1;
                            d1 = d;
                            best_k = ki;
                        } else if d < d2 {
                            d2 = d;
                        }
                    }
                    if d1 <= 72 && (d1 as f32) < 0.86 * (d2 as f32) {
                        let m = cand_map_kps[best_k];
                        matches.push(CandidateRotMatch {
                            qx: q.x,
                            qy: q.y,
                            q_bin: q.angle_bin as i32,
                            mx: m.x,
                            my: m.y,
                            m_bin: m.angle_bin as i32,
                        });
                    }
                }

                if matches.len() < 8 {
                    continue;
                }

                let n = matches.len();
                let mut rng_state: u64 =
                    0x9988_7766_5544_3322 ^ ((t_idx as u64) << 12) ^ (n as u64);
                let mut lvl_best_cnt = 0usize;
                let mut lvl_best = (1.0f32, 0.0f32, 0.0f32, 0.0f32);

                let iterations = 1200usize.min(n * n);
                for _ in 0..iterations {
                    let i = (splitmix64(&mut rng_state) as usize) % n;
                    let mut j = (splitmix64(&mut rng_state) as usize) % n;
                    if i == j {
                        j = (j + 1) % n;
                    }
                    let a = &matches[i];
                    let b = &matches[j];
                    let dqx = b.qx - a.qx;
                    let dqy = b.qy - a.qy;
                    let denom = dqx * dqx + dqy * dqy;
                    if denom < 350.0 {
                        continue;
                    }
                    let dmx = b.mx - a.mx;
                    let dmy = b.my - a.my;

                    let u = (dmx * dqx + dmy * dqy) / denom;
                    let v = (dmy * dqx - dmx * dqy) / denom;
                    let s = (u * u + v * v).sqrt();
                    if !(s >= s_min && s <= s_max) {
                        continue;
                    }

                    let alpha = v.atan2(u).rem_euclid(TAU);
                    let alpha_bin = ((alpha / TAU) * ANGLE_BINS as f32).round() as i32
                        % ANGLE_BINS as i32;
                    if circular_bin_diff(a.m_bin - a.q_bin, alpha_bin) > 6
                        || circular_bin_diff(b.m_bin - b.q_bin, alpha_bin) > 6
                    {
                        continue;
                    }

                    let tx = 0.5
                        * ((a.mx - (u * a.qx - v * a.qy)) + (b.mx - (u * b.qx - v * b.qy)));
                    let ty = 0.5
                        * ((a.my - (v * a.qx + u * a.qy)) + (b.my - (v * b.qx + u * b.qy)));

                    let mut count = 0usize;
                    for m in &matches {
                        if circular_bin_diff(m.m_bin - m.q_bin, alpha_bin) > 6 {
                            continue;
                        }
                        let ex = (u * m.qx - v * m.qy + tx) - m.mx;
                        let ey = (v * m.qx + u * m.qy + ty) - m.my;
                        if ex * ex + ey * ey <= tol2 {
                            count += 1;
                        }
                    }

                    if count > lvl_best_cnt {
                        lvl_best_cnt = count;
                        lvl_best = (u, v, tx, ty);
                    }
                }

                let min_in = if local_win.is_some() { 7 } else { 10 };
                if lvl_best_cnt < min_in {
                    continue;
                }

                // Exact Umeyama 2D similarity least-squares refinement
                let (mut u, mut v, mut tx, mut ty) = lvl_best;
                let alpha = v.atan2(u).rem_euclid(TAU);
                let alpha_bin =
                    ((alpha / TAU) * ANGLE_BINS as f32).round() as i32 % ANGLE_BINS as i32;

                let mut inliers_idx = Vec::with_capacity(lvl_best_cnt);
                for (idx, m) in matches.iter().enumerate() {
                    if circular_bin_diff(m.m_bin - m.q_bin, alpha_bin) > 6 {
                        continue;
                    }
                    let ex = (u * m.qx - v * m.qy + tx) - m.mx;
                    let ey = (v * m.qx + u * m.qy + ty) - m.my;
                    if ex * ex + ey * ey <= tol2 {
                        inliers_idx.push(idx);
                    }
                }

                if inliers_idx.len() >= min_in {
                    let inv_n = 1.0 / inliers_idx.len() as f32;
                    let (mut qmx, mut qmy, mut mmx, mut mmy) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
                    for &idx in &inliers_idx {
                        let m = &matches[idx];
                        qmx += m.qx;
                        qmy += m.qy;
                        mmx += m.mx;
                        mmy += m.my;
                    }
                    qmx *= inv_n;
                    qmy *= inv_n;
                    mmx *= inv_n;
                    mmy *= inv_n;

                    let (mut num_u, mut num_v, mut den) = (0.0f32, 0.0f32, 0.0f32);
                    for &idx in &inliers_idx {
                        let m = &matches[idx];
                        let dqx = m.qx - qmx;
                        let dqy = m.qy - qmy;
                        let dmx = m.mx - mmx;
                        let dmy = m.my - mmy;
                        num_u += dmx * dqx + dmy * dqy;
                        num_v += dmy * dqx - dmx * dqy;
                        den += dqx * dqx + dqy * dqy;
                    }
                    if den > 1e-3 {
                        let ru = num_u / den;
                        let rv = num_v / den;
                        let rs = (ru * ru + rv * rv).sqrt();
                        if rs >= s_min && rs <= s_max {
                            u = ru;
                            v = rv;
                            tx = mmx - (u * qmx - v * qmy);
                            ty = mmy - (v * qmx + u * qmy);
                        }
                    }
                }

                let mut final_cnt = 0usize;
                for m in &matches {
                    let ex = (u * m.qx - v * m.qy + tx) - m.mx;
                    let ey = (v * m.qx + u * m.qy + ty) - m.my;
                    if ex * ex + ey * ey <= tol2 {
                        final_cnt += 1;
                    }
                }
                let ratio = final_cnt as f32 / matches.len() as f32;
                if final_cnt >= min_in
                    && ratio >= 0.16
                    && best.map(|b| final_cnt > b.0).unwrap_or(true)
                {
                    best = Some((final_cnt, ratio, u, v, tx, ty));
                }
            }

            best
        };

        // 1. Try fast local neighborhood around hint first (< 2 ms)
        let mut matched_target: Option<(usize, usize, f32, f32, f32, f32, f32)> = None;
        let hint_t_idx = hint.and_then(|h| {
            self.targets.iter().position(|t| {
                t.target_kind == h.target_kind
                    && t.scene_id == h.scene_id
                    && t.floor_id == h.floor_id
            })
        });

        if let (Some(h), Some(ti)) = (hint, hint_t_idx) {
            if let Some((cnt, ratio, u, v, tx, ty)) =
                run_target_rot_match(ti, Some((h.map_x as f32, h.map_y as f32, 360.0)))
            {
                matched_target = Some((ti, cnt, ratio, u, v, tx, ty));
            }
        }

        // 2. Stage 2: If local ORB failed on low-corner bridge/plaza/corridor, try Sobel edge-gradient ZNCC
        if matched_target.is_none() {
            if let (Some(h), Some(ti)) = (hint, hint_t_idx) {
                if let Some((gx, gy, zncc)) = self.refine_minimap_with_gradient_zncc(
                    &work_img,
                    q_scale,
                    roi_center,
                    ti,
                    h,
                ) {
                    let target = &self.targets[ti];
                    if is_playable_point_on_target(target, gx, gy) {
                        let lat = target.img_h as f64 - gy;
                        let lng = gx;
                        return MinimapMatchResult {
                            matched: true,
                            occluded: false,
                            target_kind: target.target_kind.clone(),
                            scene_id: target.scene_id.clone(),
                            floor_id: target.floor_id.clone(),
                            map_pixel: Some([gx, gy]),
                            leaflet_pos: Some([lat, lng]),
                            scale_map_per_screen: Some(h.scale_map_per_screen),
                            heading_deg: h.heading_rad.to_degrees().rem_euclid(360.0),
                            map_rot_deg: h.map_rot_deg,
                            inliers: 0,
                            confidence: zncc.clamp(0.0, 1.0),
                            used_gradient_fallback: true,
                            elapsed_ms: t0.elapsed().as_millis() as u64,
                        };
                    }
                }
            }
        }

        // 3. Global search fallback (indoor sewers first, then surface)
        if matched_target.is_none() {
            let mut best_ind: Option<(usize, usize, f32, f32, f32, f32, f32)> = None;
            let mut best_surf: Option<(usize, usize, f32, f32, f32, f32, f32)> = None;

            for ti in 0..self.targets.len() {
                if let Some((cnt, ratio, u, v, tx, ty)) = run_target_rot_match(ti, None) {
                    if self.targets[ti].target_kind == "indoor" {
                        if best_ind.map(|b| cnt > b.1).unwrap_or(true) {
                            best_ind = Some((ti, cnt, ratio, u, v, tx, ty));
                        }
                    } else if best_surf.map(|b| cnt > b.1).unwrap_or(true) {
                        best_surf = Some((ti, cnt, ratio, u, v, tx, ty));
                    }
                }
            }

            matched_target = match (best_ind, best_surf) {
                (Some(ind), Some(surf)) => {
                    if ind.1 >= 11 && ind.2 >= 0.20 && ind.1 * 2 >= surf.1 {
                        Some(ind)
                    } else {
                        Some(surf)
                    }
                }
                (Some(ind), None) => Some(ind),
                (None, Some(surf)) => Some(surf),
                (None, None) => None,
            };
        }

        let elapsed_ms = t0.elapsed().as_millis() as u64;
        if let Some((ti, cnt, ratio, u, v, tx, ty)) = matched_target {
            let target = &self.targets[ti];
            let mx = (u * roi_center[0] - v * roi_center[1] + tx) as f64;
            let my = (v * roi_center[0] + u * roi_center[1] + ty) as f64;
            if is_playable_point_on_target(target, mx, my) {
                let lat = target.img_h as f64 - my;
                let lng = mx;
                let s = (u * u + v * v).sqrt();
                let heading_deg = v.atan2(u).to_degrees().rem_euclid(360.0);
                let confidence =
                    ((cnt as f32 / 28.0).min(1.0) * 0.65 + ratio.min(1.0) * 0.35).clamp(0.0, 1.0);
                return MinimapMatchResult {
                    matched: true,
                    occluded: false,
                    target_kind: target.target_kind.clone(),
                    scene_id: target.scene_id.clone(),
                    floor_id: target.floor_id.clone(),
                    map_pixel: Some([mx, my]),
                    leaflet_pos: Some([lat, lng]),
                    scale_map_per_screen: Some(s),
                    heading_deg,
                    map_rot_deg: heading_deg,
                    inliers: cnt,
                    confidence,
                    used_gradient_fallback: false,
                    elapsed_ms,
                };
            }
        }

        MinimapMatchResult {
            matched: false,
            occluded: false,
            target_kind: "none".to_string(),
            scene_id: None,
            floor_id: None,
            map_pixel: None,
            leaflet_pos: None,
            scale_map_per_screen: None,
            heading_deg: 0.0,
            map_rot_deg: 0.0,
            inliers: 0,
            confidence: 0.0,
            used_gradient_fallback: false,
            elapsed_ms,
        }
    }

    /// Stage 2 dense Sobel edge-gradient ZNCC local translation tracker around `hint`
    /// to prevent dropouts on straight corridors, bridges, and smooth plazas.
    fn refine_minimap_with_gradient_zncc(
        &self,
        work_img: &GrayImage,
        q_scale: f32,
        roi_center: [f32; 2],
        t_idx: usize,
        hint: &MinimapHint,
    ) -> Option<(f64, f64, f32)> {
        let target = &self.targets[t_idx];
        let fine = target.fine_dense.as_ref()?;
        let q_edge = compute_sobel_edge_map(work_img, 0.5);
        let q_w = q_edge.w as f32;
        let q_h = q_edge.h as f32;
        let q_cx = roi_center[0] * q_scale * q_edge.scale;
        let q_cy = roi_center[1] * q_scale * q_edge.scale;

        let s_total = (hint.scale_map_per_screen / (q_scale * q_edge.scale)) * fine.scale;
        let cos_a = hint.heading_rad.cos();
        let sin_a = hint.heading_rad.sin();

        // Sample annular points in query edge map
        let r_min = q_w.min(q_h) * 0.14;
        let r_max = q_w.min(q_h) * 0.42;
        let mut samples: Vec<(f32, f32, f32)> = Vec::with_capacity(420);
        let step = 3usize;
        for y in (2..q_edge.h as usize - 2).step_by(step) {
            let dy = y as f32 - q_cy;
            for x in (2..q_edge.w as usize - 2).step_by(step) {
                let dx = x as f32 - q_cx;
                let r = dx.hypot(dy);
                if r >= r_min && r <= r_max {
                    let v = q_edge.mag[y * q_edge.w as usize + x] as f32;
                    // Rotate offset into map edge-space
                    let mdx = s_total * (dx * cos_a - dy * sin_a);
                    let mdy = s_total * (dx * sin_a + dy * cos_a);
                    samples.push((mdx, mdy, v));
                }
            }
        }
        if samples.len() < 80 {
            return None;
        }

        let n = samples.len() as f32;
        let mean_q: f32 = samples.iter().map(|s| s.2).sum::<f32>() / n;
        let var_q: f32 = samples
            .iter()
            .map(|s| (s.2 - mean_q) * (s.2 - mean_q))
            .sum();
        if var_q < 200.0 {
            return None;
        }

        let base_ex = (hint.map_x as f32) * fine.scale;
        let base_ey = (hint.map_y as f32) * fine.scale;
        let ew = fine.w as i32;
        let eh = fine.h as i32;

        let eval_zncc = |cx: f32, cy: f32| -> f32 {
            let mut sum_m = 0.0f32;
            let mut m_vals = Vec::with_capacity(samples.len());
            for &(mdx, mdy, _) in &samples {
                let ix = (cx + mdx).round() as i32;
                let iy = (cy + mdy).round() as i32;
                if ix < 0 || iy < 0 || ix >= ew || iy >= eh {
                    return -1.0;
                }
                let mv = fine.gl[iy as usize * fine.w as usize + ix as usize][0] as f32;
                sum_m += mv;
                m_vals.push(mv);
            }
            let mean_m = sum_m / n;
            let mut cov = 0.0f32;
            let mut var_m = 0.0f32;
            for (k, &mv) in m_vals.iter().enumerate() {
                let dq = samples[k].2 - mean_q;
                let dm = mv - mean_m;
                cov += dq * dm;
                var_m += dm * dm;
            }
            if var_m < 100.0 {
                return -1.0;
            }
            cov / (var_q * var_m).sqrt()
        };

        // Coarse search (±16 edge px = ±32 map px, step 2) then fine search (±2 edge px, step 1)
        let mut best_dx = 0i32;
        let mut best_dy = 0i32;
        let mut best_z = -1.0f32;
        for dy in (-16i32..=16).step_by(2) {
            for dx in (-16i32..=16).step_by(2) {
                let z = eval_zncc(base_ex + dx as f32, base_ey + dy as f32);
                if z > best_z {
                    best_z = z;
                    best_dx = dx;
                    best_dy = dy;
                }
            }
        }
        let c_dx = best_dx;
        let c_dy = best_dy;
        for dy in (c_dy - 2)..=(c_dy + 2) {
            for dx in (c_dx - 2)..=(c_dx + 2) {
                let z = eval_zncc(base_ex + dx as f32, base_ey + dy as f32);
                if z > best_z {
                    best_z = z;
                    best_dx = dx;
                    best_dy = dy;
                }
            }
        }

        if best_z >= 0.42 {
            let mx = ((base_ex + best_dx as f32) / fine.scale) as f64;
            let my = ((base_ey + best_dy as f32) / fine.scale) as f64;
            Some((mx, my, best_z))
        } else {
            None
        }
    }

    /// Two-stage coarse-to-fine multi-channel (Sobel gradient + smoothed luminance) ZNCC
    /// localization for real HUD minimap patches (`extract_hud_minimap_patch`).
    /// Supports both Fixed North-Up (`0°` fast path) and Rotating Minimap (`φ + k*90°` bezel lock).
    pub fn match_hud_minimap(
        &self,
        hud: &HudMinimapPatch,
        hint: Option<&MinimapHint>,
        north_up_confirmed: bool,
    ) -> MinimapMatchResult {
        let t0 = Instant::now();
        if self.targets.is_empty() {
            return empty_minimap_res(false, t0.elapsed().as_millis() as u64);
        }

        // Determine candidate map rotations (clockwise angle of `N` on bezel from 12 o'clock).
        let phi = hud.compass_phi_deg.rem_euclid(90.0);
        let phi_near_zero = phi <= 6.5 || phi >= 83.5;
        let compass_strong = hud.compass_contrast >= 18.0;

        let mut candidate_rots: Vec<(f32, f32)> = Vec::with_capacity(5); // (map_rot_deg, prior_bias)
        if phi_near_zero {
            candidate_rots.push((0.0, 0.0));
            if !north_up_confirmed {
                // Evaluate the exact measured bezel phase (e.g. 88°, 178°, 268°, 358°) rather than
                // rounded 90/180/270, while keeping strong North-Up priority on symmetric streets.
                for k in 0..4 {
                    let ang = (phi + (k as f32) * 90.0).rem_euclid(360.0);
                    let d0 = angle_diff_deg(ang, 0.0);
                    if d0 >= 0.8 {
                        let bias = if d0 <= 7.0 { -0.04 } else { -0.13 };
                        candidate_rots.push((ang, bias));
                    }
                }
            }
        } else if compass_strong {
            // Minimap is actively rotated: 4 bezel-locked candidates + 0° safety check
            for k in 0..4 {
                candidate_rots.push(((phi + (k as f32) * 90.0).rem_euclid(360.0), 0.0));
            }
            candidate_rots.push((0.0, -0.02));
        } else {
            candidate_rots.push((0.0, 0.0));
            if !north_up_confirmed {
                for k in 0..4 {
                    candidate_rots.push(((phi + (k as f32) * 90.0).rem_euclid(360.0), -0.05));
                }
            }
        }

        // Order candidate rotations closest to previous hint rotation when tracking continuously
        if let Some(h) = hint {
            let h_rot = h.map_rot_deg.rem_euclid(360.0);
            candidate_rots.sort_by(|a, b| {
                let da = angle_diff_deg(a.0, h_rot);
                let db = angle_diff_deg(b.0, h_rot);
                da.total_cmp(&db)
            });
            // Keep 0° at the front when phi is near 0°
            if phi_near_zero {
                if let Some(pos) = candidate_rots.iter().position(|r| r.0.abs() < 0.5) {
                    let z = candidate_rots.remove(pos);
                    candidate_rots.insert(0, z);
                }
            }
        }

        // 1. Local Tracking Fast Path (< 0.35 ms) when a valid hint exists
        if let Some(h) = hint {
            if let Some(ti) = self.targets.iter().position(|t| {
                t.target_kind == h.target_kind
                    && t.scene_id == h.scene_id
                    && t.floor_id == h.floor_id
            }) {
                let target = &self.targets[ti];
                if let Some(fine) = target.fine_dense.as_ref() {
                    let canonical_sc = if target.target_kind == "indoor" {
                        CANONICAL_INDOOR_MAP_PX_PER_HUD_PX
                    } else {
                        CANONICAL_MAP_PX_PER_HUD_PX
                    };
                    let base_scale = if (0.50..=3.35).contains(&h.scale_map_per_screen) {
                        h.scale_map_per_screen
                    } else {
                        canonical_sc
                    };
                    let mut scales = vec![base_scale];
                    if (base_scale - canonical_sc).abs() > 0.08 {
                        scales.push(canonical_sc);
                    }

                    let mut best_local: Option<(f32, f32, f32, f64, f64, f32, f32)> = None;
                    for &(rot_deg, bias) in &candidate_rots {
                        // In local mode, skip checking extra 90/180/270 if 0° already strongly locked
                        if let Some(ref b) = best_local {
                            if b.0 >= 0.56 && bias < -0.05 {
                                continue;
                            }
                        }
                        for &sc in &scales {
                            if let Some((raw_score, zg, zl, mx, my)) = local_dense_search(
                                hud,
                                fine,
                                h.map_x,
                                h.map_y,
                                sc,
                                rot_deg,
                                36,
                            ) {
                                let eff = raw_score + bias;
                                if best_local.map(|b| eff > b.0).unwrap_or(true) {
                                    best_local = Some((eff, raw_score, zg.min(zl), mx, my, sc, rot_deg));
                                }
                            }
                        }
                    }

                    // Multi-floor sewer sibling disambiguation (e.g. Central Toroid B1..B4 share ~85%
                    // outer corridors; probing sibling floors at +/- 6px costs < 0.04 ms and prevents floor-trap).
                    let mut chosen: Option<(usize, f32, f64, f64, f32, f32)> =
                        best_local.and_then(|(_eff, raw_score, min_ch, mx, my, sc, rot_deg)| {
                            if raw_score >= 0.40 && min_ch >= 0.24 {
                                Some((ti, raw_score, mx, my, sc, rot_deg))
                            } else {
                                None
                            }
                        });

                    if target.target_kind == "indoor" {
                        if let Some((cur_ti, cur_raw, cur_mx, cur_my, cur_sc, cur_rot)) = chosen {
                            let sib_eff = cur_sc * fine.scale;
                            let sib_c_tbl = build_dense_sample_table(
                                hud,
                                fine.w as usize,
                                sib_eff,
                                cur_rot,
                                6,
                            );
                            let sib_f_tbl = build_dense_sample_table(
                                hud,
                                fine.w as usize,
                                sib_eff,
                                cur_rot,
                                5,
                            );
                            let mut best_sib: Option<(usize, f32, f64, f64)> = None;
                            let mut tied_sib = None;
                            for (sib_ti, sib) in self.targets.iter().enumerate() {
                                if sib_ti == cur_ti
                                    || sib.target_kind != "indoor"
                                    || sib.scene_id != target.scene_id
                                    || sib.img_w != target.img_w
                                    || sib.img_h != target.img_h
                                {
                                    continue;
                                }
                                let Some(sib_fine) = sib.fine_dense.as_ref() else {
                                    continue;
                                };
                                let res_opt = if sib_fine.w == fine.w
                                    && (sib_fine.scale - fine.scale).abs() < 1e-5
                                {
                                    match (sib_c_tbl.as_ref(), sib_f_tbl.as_ref()) {
                                        (Some(ct), Some(ft)) => local_dense_search_with_tables(
                                            ct, ft, sib_fine, cur_mx, cur_my, 18,
                                        ),
                                        _ => None,
                                    }
                                } else {
                                    local_dense_search(
                                        hud, sib_fine, cur_mx, cur_my, cur_sc, cur_rot, 18,
                                    )
                                };
                                if let Some((s_raw, s_zg, s_zl, s_mx, s_my)) = res_opt {
                                    let s_min = s_zg.min(s_zl);
                                    if s_raw >= 0.46
                                        && s_min >= 0.26
                                        && s_raw >= cur_raw + 0.045
                                        && best_sib.map(|b| s_raw > b.1).unwrap_or(true)
                                    {
                                        best_sib = Some((sib_ti, s_raw, s_mx, s_my));
                                    } else if cur_raw >= 0.60 && s_min >= 0.36
                                        && (s_raw - cur_raw).abs() < 0.01
                                        && (s_mx - cur_mx).hypot(s_my - cur_my) <= 3.0
                                        && self.isolated_floor(target, cur_mx, cur_my) == Some(sib_ti)
                                        && indoor_texture_error(hud, fine, cur_mx, cur_my, cur_sc, cur_rot) >= 3.0
                                    {
                                        tied_sib = Some((sib_ti, s_raw, s_mx, s_my));
                                    }
                                }
                            }
                            if let Some((sib_ti, s_raw, s_mx, s_my)) = best_sib.or(tied_sib) {
                                chosen = Some((sib_ti, s_raw, s_mx, s_my, cur_sc, cur_rot));
                            }
                        } else {
                            // Current floor failed to lock (e.g. player entered a chamber unique to a sibling floor)
                            let mut best_sib: Option<(usize, f32, f32, f64, f64, f32, f32)> = None;
                            for (sib_ti, sib) in self.targets.iter().enumerate() {
                                if sib_ti == ti
                                    || sib.target_kind != "indoor"
                                    || sib.scene_id != target.scene_id
                                    || sib.img_w != target.img_w
                                    || sib.img_h != target.img_h
                                {
                                    continue;
                                }
                                let Some(sib_fine) = sib.fine_dense.as_ref() else {
                                    continue;
                                };
                                for &(rot_deg, bias) in &candidate_rots {
                                    for &sc in &scales {
                                        if let Some((s_raw, s_zg, s_zl, s_mx, s_my)) =
                                            local_dense_search(
                                                hud, sib_fine, h.map_x, h.map_y, sc, rot_deg, 28,
                                            )
                                        {
                                            let s_min = s_zg.min(s_zl);
                                            let s_eff = s_raw + bias;
                                            if s_raw >= 0.45
                                                && s_min >= 0.26
                                                && best_sib.map(|b| s_eff > b.1).unwrap_or(true)
                                            {
                                                best_sib = Some((
                                                    sib_ti, s_eff, s_raw, s_mx, s_my, sc, rot_deg,
                                                ));
                                            }
                                        }
                                    }
                                }
                            }
                            if let Some((sib_ti, _eff, s_raw, s_mx, s_my, sc, rot_deg)) = best_sib {
                                chosen = Some((sib_ti, s_raw, s_mx, s_my, sc, rot_deg));
                            }
                        }
                    }

                    if let Some((out_ti, raw_score, mx, my, sc, rot_deg)) = chosen {
                        let out_target = &self.targets[out_ti];
                        if !is_playable_point_on_target(out_target, mx, my) {
                            return empty_minimap_res(false, t0.elapsed().as_millis() as u64);
                        }
                        let lat = out_target.img_h as f64 - my;
                        let lng = mx;
                        let world_heading = (hud.arrow_screen_deg - rot_deg).rem_euclid(360.0);
                        return MinimapMatchResult {
                            matched: true,
                            occluded: false,
                            target_kind: out_target.target_kind.clone(),
                            scene_id: out_target.scene_id.clone(),
                            floor_id: out_target.floor_id.clone(),
                            map_pixel: Some([mx, my]),
                            leaflet_pos: Some([lat, lng]),
                            scale_map_per_screen: Some(sc),
                            heading_deg: world_heading,
                            map_rot_deg: rot_deg,
                            inliers: 0,
                            confidence: raw_score.clamp(0.0, 1.0),
                            used_gradient_fallback: false,
                            elapsed_ms: t0.elapsed().as_millis() as u64,
                        };
                    }
                }
            }
            // Local search did not lock; return unmatched so caller can decide when to run throttled global search
            return empty_minimap_res(false, t0.elapsed().as_millis() as u64);
        }

        // 2. Global Cold-Start / Re-Acquisition Path across coarse -> fine dense pyramids
        // Order canonical scale FIRST so standard 1.0x HUD locks in 1/3 the scan work while
        // still falling back to 0.88x / 1.14x whenever non-standard scales occur.
        let surface_scales = [
            CANONICAL_MAP_PX_PER_HUD_PX,
            CANONICAL_MAP_PX_PER_HUD_PX * 0.88,
            CANONICAL_MAP_PX_PER_HUD_PX * 1.14,
        ];
        let indoor_scales = [
            CANONICAL_INDOOR_MAP_PX_PER_HUD_PX,
            CANONICAL_INDOOR_MAP_PX_PER_HUD_PX * 0.88,
            CANONICAL_INDOOR_MAP_PX_PER_HUD_PX * 1.13,
        ];

        struct GlobalHit {
            t_idx: usize,
            eff_score: f32,
            raw_score: f32,
            zg: f32,
            zl: f32,
            second_distant: f32,
            mx: f64,
            my: f64,
            sc: f32,
            rot_deg: f32,
        }

        let search_target_rots = |ti: usize,
                                  rots: &[(f32, f32)],
                                  stop_flag: Option<&std::sync::atomic::AtomicBool>|
         -> Option<GlobalHit> {
            let target = &self.targets[ti];
            let (Some(coarse), Some(fine)) =
                (target.coarse_dense.as_ref(), target.fine_dense.as_ref())
            else {
                return None;
            };
            let is_indoor = target.target_kind == "indoor";
            let scales = if is_indoor {
                &indoor_scales[..]
            } else {
                &surface_scales[..]
            };
            let mut local_best: Option<GlobalHit> = None;
            for &(rot_deg, bias) in rots {
                if let Some(flag) = stop_flag {
                    if flag.load(Ordering::Relaxed) {
                        break;
                    }
                }
                // Early-exit remaining rotations once this target already has an unmistakable lock
                if let Some(ref b) = local_best {
                    let decisive_thresh = if is_indoor { 0.76 } else { 0.72 };
                    if b.raw_score >= decisive_thresh && (b.raw_score - b.second_distant) >= 0.08 {
                        break;
                    }
                }
                if let Some((raw_score, zg, zl, second_distant, mx, my, sc)) = global_dense_search(
                    hud,
                    coarse,
                    fine,
                    scales,
                    rot_deg,
                    is_indoor,
                ) {
                    let eff = raw_score + bias;
                    if local_best.as_ref().map(|b| eff > b.eff_score).unwrap_or(true) {
                        local_best = Some(GlobalHit {
                            t_idx: ti,
                            eff_score: eff,
                            raw_score,
                            zg,
                            zl,
                            second_distant,
                            mx,
                            my,
                            sc,
                            rot_deg,
                        });
                    }
                    if let Some(flag) = stop_flag {
                        if raw_score >= 0.78
                            && zg >= 0.65
                            && zl >= 0.65
                            && (raw_score - second_distant) >= 0.12
                        {
                            flag.store(true, Ordering::Relaxed);
                            break;
                        }
                    }
                }
            }
            local_best
        };

        // Fast path: probe surface at top-priority rotation (e.g. 0° North-Up) first (~16ms).
        // If surface locks decisively, skip all remaining surface rotations and all 7 indoor floors!
        let mut best_hit: Option<GlobalHit> = if !candidate_rots.is_empty() {
            search_target_rots(0, &candidate_rots[..1], None)
        } else {
            None
        };

        let surface_decisive = best_hit
            .as_ref()
            .map(|b| {
                self.targets[b.t_idx].target_kind == "surface"
                    && b.raw_score >= 0.62
                    && (b.raw_score - b.second_distant) >= 0.08
            })
            .unwrap_or(false);

        if !surface_decisive {
            // Breadth-first (rotation_idx -> targets, smaller/diverse indoor scenes first) job queue
            // across up to 4 threads so EVERY floor tests rot[0] immediately before any thread spends
            // time on rot[1..], stopping cleanly once a decisive lock is found.
            let mut indoor_order: Vec<usize> = (1..self.targets.len()).collect();
            indoor_order.sort_by_key(|&ti| {
                let t = &self.targets[ti];
                (t.img_w as u64) * (t.img_h as u64)
            });

            let mut jobs: Vec<(usize, usize, usize)> =
                Vec::with_capacity(candidate_rots.len() * self.targets.len());
            for r_idx in 0..candidate_rots.len() {
                for &ti in &indoor_order {
                    jobs.push((ti, r_idx, r_idx + 1));
                }
                if r_idx > 0 {
                    jobs.push((0, r_idx, r_idx + 1));
                }
            }

            if !jobs.is_empty() {
                let worker_count = jobs.len().min(4);
                let next_job = AtomicUsize::new(0);
                let decisive_found = std::sync::atomic::AtomicBool::new(false);
                let hits_mutex: Mutex<Vec<GlobalHit>> = Mutex::new(Vec::with_capacity(jobs.len()));

                std::thread::scope(|s| {
                    for _ in 0..worker_count {
                        s.spawn(|| loop {
                            if decisive_found.load(Ordering::Relaxed) {
                                break;
                            }
                            let slot = next_job.fetch_add(1, Ordering::Relaxed);
                            if slot >= jobs.len() {
                                break;
                            }
                            let (ti, r0, r1) = jobs[slot];
                            if let Some(hit) =
                                search_target_rots(ti, &candidate_rots[r0..r1], Some(&decisive_found))
                            {
                                if let Ok(mut guard) = hits_mutex.lock() {
                                    guard.push(hit);
                                }
                            }
                        });
                    }
                });

                if let Ok(hits) = hits_mutex.into_inner() {
                    for hit in hits {
                        if best_hit.as_ref().map(|b| hit.eff_score > b.eff_score).unwrap_or(true) {
                            best_hit = Some(hit);
                        }
                    }
                }
            }
        }

        // Exact sibling-floor fine disambiguation at the winning indoor coordinate (e.g. B1..B4)
        if let Some(mut hit) = best_hit {
            let win_target = &self.targets[hit.t_idx];
            if win_target.target_kind == "indoor" && hit.raw_score >= 0.45 {
                if let Some(win_fine) = win_target.fine_dense.as_ref() {
                    let eff = hit.sc * win_fine.scale;
                    let c_tbl = build_dense_sample_table(hud, win_fine.w as usize, eff, hit.rot_deg, 6);
                    let f_tbl = build_dense_sample_table(hud, win_fine.w as usize, eff, hit.rot_deg, 5);
                    let mut candidates = vec![(hit.t_idx, hit.raw_score, hit.zg, hit.zl, hit.mx, hit.my)];
                    for (sib_ti, sib) in self.targets.iter().enumerate() {
                        if sib_ti == hit.t_idx
                            || sib.target_kind != "indoor"
                            || sib.scene_id != win_target.scene_id
                            || sib.img_w != win_target.img_w
                            || sib.img_h != win_target.img_h
                        {
                            continue;
                        }
                        let Some(sib_fine) = sib.fine_dense.as_ref() else {
                            continue;
                        };
                        let probe = if sib_fine.w == win_fine.w
                            && (sib_fine.scale - win_fine.scale).abs() < 1e-5
                        {
                            match (c_tbl.as_ref(), f_tbl.as_ref()) {
                                (Some(ct), Some(ft)) => {
                                    local_dense_search_with_tables(ct, ft, sib_fine, hit.mx, hit.my, 8)
                                }
                                _ => None,
                            }
                        } else {
                            local_dense_search(hud, sib_fine, hit.mx, hit.my, hit.sc, hit.rot_deg, 8)
                        };
                        if let Some((sr, szg, szl, smx, smy)) = probe {
                            candidates.push((sib_ti, sr, szg, szl, smx, smy));
                        }
                    }
                    candidates.sort_by(|a, b| b.1.total_cmp(&a.1));
                    let best = candidates[0];
                    let mut selected = best;
                    // Shared corridors can give virtually equal sparse ZNCC peaks.
                    // Compare the same low-gradient pixels at the same subpixel pose
                    // only for ambiguous cold starts, never during routine tracking.
                    if best.1 >= 0.60 && candidates.get(1).is_some_and(|c| best.1 - c.1 < 0.01) {
                        let mut min_error = 3.0;
                        let supported = self.isolated_floor(win_target, best.4, best.5);
                        for &candidate in &candidates {
                            if best.1 - candidate.1 >= 0.01 || candidate.2 < 0.35 || candidate.3 < 0.36
                                || (best.4 - candidate.4).hypot(best.5 - candidate.5) > 3.0
                            {
                                continue;
                            }
                            let fine = self.targets[candidate.0].fine_dense.as_ref().unwrap();
                            let error = indoor_texture_error(hud, fine, best.4, best.5, hit.sc, hit.rot_deg);
                            if error < min_error || (min_error == 3.0 && supported == Some(candidate.0)) {
                                min_error = min_error.min(error);
                                selected = candidate;
                            }
                        }
                    }
                    (hit.t_idx, hit.raw_score, hit.zg, hit.zl, hit.mx, hit.my) = selected;
                }
            }
            best_hit = Some(hit);
        }

        let elapsed_ms = t0.elapsed().as_millis() as u64;
        if let Some(hit) = best_hit {
            let margin = hit.raw_score - hit.second_distant;
            let distinct_ok = margin >= 0.035 || hit.raw_score >= 0.64;
            if hit.raw_score >= 0.50 && hit.zg >= 0.35 && hit.zl >= 0.36 && distinct_ok {
                let target = &self.targets[hit.t_idx];
                if !is_playable_point_on_target(target, hit.mx, hit.my) {
                    return empty_minimap_res(false, elapsed_ms);
                }
                let lat = target.img_h as f64 - hit.my;
                let lng = hit.mx;
                let world_heading = (hud.arrow_screen_deg - hit.rot_deg).rem_euclid(360.0);
                return MinimapMatchResult {
                    matched: true,
                    occluded: false,
                    target_kind: target.target_kind.clone(),
                    scene_id: target.scene_id.clone(),
                    floor_id: target.floor_id.clone(),
                    map_pixel: Some([hit.mx, hit.my]),
                    leaflet_pos: Some([lat, lng]),
                    scale_map_per_screen: Some(hit.sc),
                    heading_deg: world_heading,
                    map_rot_deg: hit.rot_deg,
                    inliers: 0,
                    confidence: hit.raw_score.clamp(0.0, 1.0),
                    used_gradient_fallback: false,
                    elapsed_ms,
                };
            }
        }

        empty_minimap_res(false, elapsed_ms)
    }
}

fn indoor_texture_error(
    hud: &HudMinimapPatch,
    fine: &DensePyramidMap,
    mx: f64,
    my: f64,
    scale: f32,
    rotation: f32,
) -> f32 {
    let (sin, cos) = (-rotation).to_radians().sin_cos();
    let side = CANONICAL_HUD_SIZE as usize;
    let stride = fine.w as usize;
    let mut sum = 0.0;
    let mut count = 0;
    for i in 0..side * side {
        if hud.valid_mask[i] == 0 || hud.canonical_grad[i] > 20 {
            continue;
        }
        let dx = (i % side) as f32 + 0.5 - CANONICAL_HUD_R_INNER;
        let dy = (i / side) as f32 + 0.5 - CANONICAL_HUD_R_INNER;
        let x = (mx as f32 + scale * (dx * cos - dy * sin)) * fine.scale;
        let y = (my as f32 + scale * (dx * sin + dy * cos)) * fine.scale;
        if x < 0.0 || y < 0.0 || x >= (fine.w - 1) as f32 || y >= (fine.h - 1) as f32 {
            continue;
        }
        let idx = y as usize * stride + x as usize;
        let (fx, fy) = (x.fract(), y.fract());
        let row = |p: usize| {
            fine.gl[p][1] as f32 * (1.0 - fx) + fine.gl[p + 1][1] as f32 * fx
        };
        let luma = row(idx) * (1.0 - fy) + row(idx + stride) * fy;
        // Bound the influence of icon remnants and background visible through the map.
        sum += (luma - hud.canonical_luma[i] as f32).abs().min(10.0);
        count += 1;
    }
    if count < 64 { f32::INFINITY } else { sum / count as f32 }
}

fn empty_minimap_res(occluded: bool, elapsed_ms: u64) -> MinimapMatchResult {
    MinimapMatchResult {
        matched: false,
        occluded,
        target_kind: "none".to_string(),
        scene_id: None,
        floor_id: None,
        map_pixel: None,
        leaflet_pos: None,
        scale_map_per_screen: None,
        heading_deg: 0.0,
        map_rot_deg: 0.0,
        inliers: 0,
        confidence: 0.0,
        used_gradient_fallback: false,
        elapsed_ms,
    }
}

#[inline]
fn angle_diff_deg(a: f32, b: f32) -> f32 {
    ((a - b + 540.0).rem_euclid(360.0) - 180.0).abs()
}

/// Cache-friendly O(W*H) separable square dilation reusing caller scratch buffers (row-major vertical sweep).
fn dilate_mask_square_into(
    mask: &[bool],
    w: usize,
    h: usize,
    r: usize,
    horiz: &mut Vec<bool>,
    prefix: &mut Vec<usize>,
    out: &mut Vec<bool>,
) {
    let n = w * h;
    if out.len() != n {
        out.resize(n, false);
    }
    if r == 0 || n == 0 {
        out.copy_from_slice(mask);
        return;
    }
    if horiz.len() != n {
        horiz.resize(n, false);
    }
    let need_prefix = w + 1;
    if prefix.len() < need_prefix {
        prefix.resize(need_prefix, 0);
    }

    for y in 0..h {
        let row = y * w;
        prefix[0] = 0;
        for x in 0..w {
            prefix[x + 1] = prefix[x] + (mask[row + x] as usize);
        }
        for x in 0..w {
            let x0 = x.saturating_sub(r);
            let x1 = (x + r + 1).min(w);
            horiz[row + x] = prefix[x1] > prefix[x0];
        }
    }

    let col_cnt = &mut prefix[..w];
    col_cnt.fill(0);
    let init_rows = (r + 1).min(h);
    for y in 0..init_rows {
        let row = &horiz[y * w..(y + 1) * w];
        for x in 0..w {
            col_cnt[x] += row[x] as usize;
        }
    }
    for y in 0..h {
        let out_row = &mut out[y * w..(y + 1) * w];
        for x in 0..w {
            out_row[x] = col_cnt[x] > 0;
        }
        if y >= r {
            let sub_row = &horiz[(y - r) * w..(y - r + 1) * w];
            for x in 0..w {
                col_cnt[x] -= sub_row[x] as usize;
            }
        }
        if y + r + 1 < h {
            let add_row = &horiz[(y + r + 1) * w..(y + r + 2) * w];
            for x in 0..w {
                col_cnt[x] += add_row[x] as usize;
            }
        }
    }
}

fn dilate_mask_square(mask: &[bool], w: usize, h: usize, r: usize) -> Vec<bool> {
    let mut horiz = Vec::new();
    let mut prefix = Vec::new();
    let mut out = Vec::new();
    dilate_mask_square_into(mask, w, h, r, &mut horiz, &mut prefix, &mut out);
    out
}

#[inline]
fn sample_rgba_bilinear(img: &RgbaImage, x: f32, y: f32) -> Option<[f32; 3]> {
    let w = img.width() as i32;
    let h = img.height() as i32;
    if x < 0.0 || y < 0.0 || x >= (w - 1) as f32 || y >= (h - 1) as f32 {
        return None;
    }
    let x0 = x.floor() as usize;
    let y0 = y.floor() as usize;
    let fx = x - x0 as f32;
    let fy = y - y0 as f32;
    let raw = img.as_raw();
    let stride = img.width() as usize * 4;
    let i00 = y0 * stride + x0 * 4;
    let i10 = i00 + 4;
    let i01 = i00 + stride;
    let i11 = i01 + 4;
    let mut out = [0.0f32; 3];
    for c in 0..3 {
        let top = raw[i00 + c] as f32 + (raw[i10 + c] as f32 - raw[i00 + c] as f32) * fx;
        let bot = raw[i01 + c] as f32 + (raw[i11 + c] as f32 - raw[i01 + c] as f32) * fx;
        out[c] = top + (bot - top) * fy;
    }
    Some(out)
}

#[inline]
fn sample_rgba_luma_bilinear(img: &RgbaImage, x: f32, y: f32) -> Option<f32> {
    let rgb = sample_rgba_bilinear(img, x, y)?;
    Some(0.299 * rgb[0] + 0.587 * rgb[1] + 0.114 * rgb[2])
}

struct HudGeometryLuts {
    bezel_samples: Vec<(f32, f32, usize)>,
    compass_trig: [[(f32, f32); 4]; 90],
    /// Maps each pixel in the canonical 160x160 grid to its 0..63 annular signature cell,
    /// or `255` if outside the valid `(20.0..=71.0)` radius band.
    canonical_sig_cell: [u8; (CANONICAL_HUD_SIZE as usize) * (CANONICAL_HUD_SIZE as usize)],
}

fn hud_geometry_luts() -> &'static HudGeometryLuts {
    static LUTS: OnceLock<HudGeometryLuts> = OnceLock::new();
    LUTS.get_or_init(|| {
        let mut bezel_samples = Vec::with_capacity(56);
        for i in 0..72 {
            let deg = i as f32 * 5.0;
            let mod90 = deg % 90.0;
            let card_dist = mod90.min(90.0 - mod90);
            if card_dist < 14.0 {
                continue;
            }
            let rad = deg.to_radians();
            let q = ((deg / 90.0) as usize).min(3);
            bezel_samples.push((rad.cos(), rad.sin(), q));
        }

        let mut compass_trig = [[(0.0f32, 0.0f32); 4]; 90];
        for deg in 0..90 {
            for k in 0..4 {
                let rad = ((deg as f32) + (k as f32) * 90.0 - 90.0).to_radians();
                compass_trig[deg][k] = (rad.cos(), rad.sin());
            }
        }

        let side = CANONICAL_HUD_SIZE as usize;
        let half = CANONICAL_HUD_R_INNER;
        let mut canonical_sig_cell = [255u8; (CANONICAL_HUD_SIZE as usize) * (CANONICAL_HUD_SIZE as usize)];
        for y in 0..side {
            let dy = y as f32 + 0.5 - half;
            for x in 0..side {
                let dx = x as f32 + 0.5 - half;
                let r_can = dx.hypot(dy);
                if (20.0..=71.0).contains(&r_can) {
                    let ang = dy.atan2(dx).rem_euclid(TAU);
                    let abin = (((ang / TAU) * 16.0) as usize).min(15);
                    let rbin = ((((r_can - 20.0) / 51.0).clamp(0.0, 0.999)) * 4.0) as usize;
                    canonical_sig_cell[y * side + x] = (rbin * 16 + abin) as u8;
                }
            }
        }

        HudGeometryLuts {
            bezel_samples,
            compass_trig,
            canonical_sig_cell,
        }
    })
}

/// Validates that `crop_rgba` actually shows the 3D HUD circular minimap (rejecting M big map,
/// pause menus, companion overlay, and desktop clutter), refines circle center, extracts the
/// yellow player chevron screen heading, locks the 4-fold compass medallion phase, and produces
/// an icon-masked canonical `160x160` patch ready for two-stage dense ZNCC matching.
struct HudExtractScratch {
    gold_pts: Vec<(f32, f32)>,
    luma_raw: Vec<u8>,
    icon_hit: Vec<bool>,
    white_poi_raw: Vec<bool>,
    visited_white: Vec<bool>,
    comp_queue: Vec<usize>,
    raw_valid: Vec<bool>,
    morph_horiz: Vec<bool>,
    morph_out: Vec<bool>,
    morph_prefix: Vec<usize>,
    smooth_tmp: Vec<u16>,
}

impl HudExtractScratch {
    fn new(n_pixels: usize) -> Self {
        let side = (CANONICAL_HUD_SIZE as usize).max(1);
        Self {
            gold_pts: Vec::with_capacity(256),
            luma_raw: vec![0u8; n_pixels],
            icon_hit: vec![false; n_pixels],
            white_poi_raw: vec![false; n_pixels],
            visited_white: vec![false; n_pixels],
            comp_queue: Vec::with_capacity(256),
            raw_valid: vec![false; n_pixels],
            morph_horiz: vec![false; n_pixels],
            morph_out: vec![false; n_pixels],
            morph_prefix: vec![0usize; side + 1],
            smooth_tmp: vec![0u16; n_pixels],
        }
    }

    fn reset_stage_c(&mut self, n_pixels: usize) {
        if self.luma_raw.len() != n_pixels {
            self.luma_raw.resize(n_pixels, 0);
            self.icon_hit.resize(n_pixels, false);
            self.white_poi_raw.resize(n_pixels, false);
            self.visited_white.resize(n_pixels, false);
            self.raw_valid.resize(n_pixels, false);
        }
        self.luma_raw.fill(0);
        self.icon_hit.fill(false);
        self.white_poi_raw.fill(false);
        self.visited_white.fill(false);
        self.raw_valid.fill(false);
        self.comp_queue.clear();
    }
}

thread_local! {
    static HUD_EXTRACT_SCRATCH: std::cell::RefCell<HudExtractScratch> =
        std::cell::RefCell::new(HudExtractScratch::new(
            (CANONICAL_HUD_SIZE as usize) * (CANONICAL_HUD_SIZE as usize),
        ));
}

/// Validates and extracts a HUD circular minimap patch from a small desktop crop.
/// Uses thread-local scratch buffers to eliminate per-tick heap allocations at 8 Hz.
pub fn extract_hud_minimap_patch(
    crop_rgba: &RgbaImage,
    nominal_cx: f32,
    nominal_cy: f32,
    nominal_r_inner: f32,
) -> Result<HudMinimapPatch, HudGateReject> {
    HUD_EXTRACT_SCRATCH.with(|cell| {
        let mut scratch = cell.borrow_mut();
        extract_hud_minimap_patch_with_scratch(
            crop_rgba,
            nominal_cx,
            nominal_cy,
            nominal_r_inner,
            &mut scratch,
        )
    })
}

fn extract_hud_minimap_patch_with_scratch(
    crop_rgba: &RgbaImage,
    nominal_cx: f32,
    nominal_cy: f32,
    nominal_r_inner: f32,
    scratch: &mut HudExtractScratch,
) -> Result<HudMinimapPatch, HudGateReject> {
    let w = crop_rgba.width() as i32;
    let h = crop_rgba.height() as i32;
    if w < 64 || h < 64 || nominal_r_inner < 16.0 {
        return Err(HudGateReject::InvalidBounds);
    }

    // Stage A: Centered warm-gold player chevron verification + center refinement + heading
    let search_r = (nominal_r_inner * 0.30).round() as i32;
    let search_r2 = search_r * search_r;
    let ncx_i = nominal_cx.round() as i32;
    let ncy_i = nominal_cy.round() as i32;
    let raw = crop_rgba.as_raw();
    let stride = crop_rgba.width() as usize * 4;

    scratch.gold_pts.clear();
    let (mut min_gx, mut max_gx, mut min_gy, mut max_gy) = (i32::MAX, i32::MIN, i32::MAX, i32::MIN);

    for dy in -search_r..=search_r {
        let py = ncy_i + dy;
        if py < 0 || py >= h {
            continue;
        }
        let dy2 = dy * dy;
        let row = py as usize * stride;
        for dx in -search_r..=search_r {
            if dx * dx + dy2 > search_r2 {
                continue;
            }
            let px = ncx_i + dx;
            if px < 0 || px >= w {
                continue;
            }
            let off = row + px as usize * 4;
            let r = raw[off] as i32;
            let g = raw[off + 1] as i32;
            let b = raw[off + 2] as i32;
            if r >= 212 && g >= 196 && b >= 120 && b <= 226 && (r - b) >= 28 && (g - b) >= 16 {
                scratch.gold_pts.push((px as f32, py as f32));
                min_gx = min_gx.min(px);
                max_gx = max_gx.max(px);
                min_gy = min_gy.min(py);
                max_gy = max_gy.max(py);
            }
        }
    }

    let area_s = (nominal_r_inner / 80.0).powi(2);
    let min_gold = ((22.0 * area_s) as usize).max(12);
    let max_gold = ((520.0 * area_s) as usize).max(200);
    if scratch.gold_pts.len() < min_gold || scratch.gold_pts.len() > max_gold {
        return Err(HudGateReject::NoPlayerChevron);
    }
    let span_x = (max_gx - min_gx + 1) as f32;
    let span_y = (max_gy - min_gy + 1) as f32;
    if span_x > nominal_r_inner * 0.56 || span_y > nominal_r_inner * 0.56 {
        return Err(HudGateReject::NoPlayerChevron);
    }

    let inv_n = 1.0 / scratch.gold_pts.len() as f32;
    let (mut mx, mut my) = (0.0f32, 0.0f32);
    for &(px, py) in &scratch.gold_pts {
        mx += px;
        my += py;
    }
    mx *= inv_n;
    my *= inv_n;

    if (mx - nominal_cx).hypot(my - nominal_cy) > nominal_r_inner * 0.24 {
        return Err(HudGateReject::NoPlayerChevron);
    }

    let max_shift = nominal_r_inner * 0.22;
    let cx = (0.75 * mx + 0.25 * nominal_cx).clamp(nominal_cx - max_shift, nominal_cx + max_shift);
    let cy = (0.75 * my + 0.25 * nominal_cy).clamp(nominal_cy - max_shift, nominal_cy + max_shift);

    // Verify actual V-chevron + tail diamond shape via rotated template bank:
    // test canonical 1.0x span FIRST so high-confidence frames skip redundant scale passes (~3x faster).
    let base_span = nominal_r_inner * 0.42;
    let tpl_spans = [base_span, base_span * 0.88, base_span * 1.15];
    let Some((tpl_zncc, tpl_deg)) = score_chevron_template_at(crop_rgba, mx, my, &tpl_spans) else {
        return Err(HudGateReject::NoPlayerChevron);
    };
    if tpl_zncc < 0.44 {
        return Err(HudGateReject::NoPlayerChevron);
    }

    let arrow_screen_deg = if tpl_zncc >= 0.48 {
        tpl_deg
    } else {
        let (mut sxx, mut syy, mut sxy) = (0.0f32, 0.0f32, 0.0f32);
        for &(px, py) in &scratch.gold_pts {
            let ux = px - mx;
            let uy = py - my;
            sxx += ux * ux;
            syy += uy * uy;
            sxy += ux * uy;
        }
        let theta = 0.5 * (2.0 * sxy).atan2(sxx - syy);
        let (mut ax, mut ay) = (theta.cos(), theta.sin());
        let (mut skew, mut max_pos, mut max_neg) = (0.0f32, 0.0f32, 0.0f32);
        for &(px, py) in &scratch.gold_pts {
            let proj = (px - mx) * ax + (py - my) * ay;
            skew += proj * proj * proj;
            if proj > max_pos {
                max_pos = proj;
            }
            if -proj > max_neg {
                max_neg = -proj;
            }
        }
        if skew < 0.0 || (skew.abs() < 1e-2 && max_neg > max_pos) {
            ax = -ax;
            ay = -ay;
        }
        ax.atan2(-ay).to_degrees().rem_euclid(360.0)
    };

    // Stage B: Circular metallic bezel integrity & 4-fold compass medallion phase lock (precomputed LUTs)
    let luts = hud_geometry_luts();
    let mut bezel_hits = 0usize;
    let mut bezel_total = 0usize;
    let mut quad_hits = [0usize; 4];
    let mut quad_totals = [0usize; 4];
    for &(ca, sa, q) in &luts.bezel_samples {
        let (Some(li), Some(rgb_r), Some(lo)) = (
            sample_rgba_luma_bilinear(
                crop_rgba,
                cx + ca * (nominal_r_inner * 0.88),
                cy + sa * (nominal_r_inner * 0.88),
            ),
            sample_rgba_bilinear(
                crop_rgba,
                cx + ca * (nominal_r_inner * 1.03),
                cy + sa * (nominal_r_inner * 1.03),
            ),
            sample_rgba_luma_bilinear(
                crop_rgba,
                cx + ca * (nominal_r_inner * 1.09),
                cy + sa * (nominal_r_inner * 1.09),
            ),
        ) else {
            continue;
        };
        let lr = 0.299 * rgb_r[0] + 0.587 * rgb_r[1] + 0.114 * rgb_r[2];
        let chroma = rgb_r[0].max(rgb_r[1]).max(rgb_r[2]) - rgb_r[0].min(rgb_r[1]).min(rgb_r[2]);
        let lr_ring = sample_rgba_luma_bilinear(
            crop_rgba,
            cx + ca * (nominal_r_inner * 1.058),
            cy + sa * (nominal_r_inner * 1.058),
        )
        .unwrap_or(lr);
        bezel_total += 1;
        quad_totals[q] += 1;
        // Real metallic bronze/silver bezel has low-to-moderate chroma (reject vivid neon gacha VFX)
        // and forms a distinct circular rim contrasting with its outer shadow groove (not a single-sided interior edge).
        let outer_contrast = (lr - lo).abs() > 12.0 || (lr_ring - lo).abs() > 12.0;
        let inner_contrast = (lr - li).abs() > 12.0 || (lr_ring - li).abs() > 12.0;
        if chroma <= 130.0 && outer_contrast && (inner_contrast || lr > lo + 14.0 || lr_ring > lo + 14.0) {
            bezel_hits += 1;
            quad_hits[q] += 1;
        }
    }
    if bezel_total < 30 {
        return Err(HudGateReject::NoCircularBezel);
    }
    let bezel_hit_ratio = bezel_hits as f32 / bezel_total as f32;
    let all_quads_ok = (0..4).all(|q| quad_totals[q] > 0 && quad_hits[q] * 4 >= quad_totals[q]);

    // 4-fold obsidian compass medallion profile over deg in 0..90
    let mut raw_q = [128.0f32; 90];
    let mut valid_q_bins = 0usize;
    let r_c0 = nominal_r_inner * 1.005;
    let r_c1 = nominal_r_inner * 1.028;
    let r_c2 = nominal_r_inner * 1.050;
    for deg in 0..90 {
        let mut sum = 0.0f32;
        let mut cnt = 0usize;
        for &(ca, sa) in &luts.compass_trig[deg] {
            for r_cur in [r_c0, r_c1, r_c2] {
                if let Some(v) = sample_rgba_luma_bilinear(crop_rgba, cx + ca * r_cur, cy + sa * r_cur) {
                    sum += v;
                    cnt += 1;
                }
            }
        }
        if cnt >= 8 {
            raw_q[deg] = sum / cnt as f32;
            valid_q_bins += 1;
        }
    }
    let mut smooth_q = [128.0f32; 90];
    for deg in 0..90 {
        let mut s = 0.0f32;
        for d in -4i32..=4 {
            let idx = (deg as i32 + d).rem_euclid(90) as usize;
            s += raw_q[idx];
        }
        smooth_q[deg] = s / 9.0;
    }
    let mut best_phi = 0usize;
    let mut min_q = f32::INFINITY;
    let mut max_q = f32::NEG_INFINITY;
    for (deg, &v) in smooth_q.iter().enumerate() {
        if v < min_q {
            min_q = v;
            best_phi = deg;
        }
        if v > max_q {
            max_q = v;
        }
    }
    let compass_contrast = if valid_q_bins >= 60 {
        (max_q - min_q).max(0.0)
    } else {
        0.0
    };

    // Parabolic sub-degree refinement of phi
    let q_prev = smooth_q[(best_phi + 89) % 90];
    let q_mid = smooth_q[best_phi];
    let q_next = smooth_q[(best_phi + 1) % 90];
    let denom_q = q_prev - 2.0 * q_mid + q_next;
    let sub_phi = if denom_q.abs() > 1e-3 {
        (0.5 * (q_prev - q_next) / denom_q).clamp(-0.6, 0.6)
    } else {
        0.0
    };
    let compass_phi_deg = (best_phi as f32 + sub_phi).rem_euclid(90.0);

    if !(all_quads_ok
        && (bezel_hit_ratio >= 0.55 || compass_contrast >= 22.0)
        && bezel_hit_ratio >= 0.38)
    {
        // Stage A already verified the exact V-chevron template at the minimap center.
        // If at least 2 bezel quadrants still show a circular rim (e.g. brightly lit room window
        // or doorway washing out one bezel arc), report RoomOrDimHudBezel so the tracker never
        // falsely treats a real in-game room as a cutscene/menu!
        let quads_ok = (0..4)
            .filter(|&q| quad_totals[q] > 0 && quad_hits[q] * 4 >= quad_totals[q])
            .count();
        if bezel_hit_ratio >= 0.24 && quads_ok >= 2 {
            return Err(HudGateReject::RoomOrDimHudBezel);
        }
        return Err(HudGateReject::NoCircularBezel);
    }

    // Stage C: Resample into canonical 160x160 patch with dynamic HUD icon masking (reusing scratch buffers)
    let side = CANONICAL_HUD_SIZE as usize;
    let half = CANONICAL_HUD_R_INNER;
    let src_per_can = nominal_r_inner / CANONICAL_HUD_R_INNER;
    scratch.reset_stage_c(side * side);
    let luma_raw = &mut scratch.luma_raw;
    let icon_hit = &mut scratch.icon_hit;
    let white_poi_raw = &mut scratch.white_poi_raw;

    let active_r = half + 3.0;
    let active_r2 = active_r * active_r;
    let max_sx_valid = (w - 1) as f32;
    let max_sy_valid = (h - 1) as f32;
    for y in 0..side {
        let dy = y as f32 + 0.5 - half;
        let dy2 = dy * dy;
        let row = y * side;
        if dy2 > active_r2 {
            icon_hit[row..row + side].fill(true);
            continue;
        }
        let sy = cy + dy * src_per_can;
        if sy < 0.0 || sy >= max_sy_valid {
            icon_hit[row..row + side].fill(true);
            continue;
        }
        let y0 = sy.floor() as usize;
        let fy = sy - y0 as f32;
        let row0 = y0 * stride;
        let row1 = row0 + stride;
        let max_dx = (active_r2 - dy2).sqrt();
        let x_start = ((half - max_dx - 0.5).ceil().max(0.0) as usize).min(side);
        let x_end = (((half + max_dx - 0.5).floor() as isize + 1).clamp(0, side as isize)) as usize;
        if x_start > 0 {
            icon_hit[row..row + x_start].fill(true);
        }
        if x_end < side {
            icon_hit[row + x_end..row + side].fill(true);
        }
        for x in x_start..x_end {
            let dx = x as f32 + 0.5 - half;
            let idx = row + x;
            let sx = cx + dx * src_per_can;
            if sx < 0.0 || sx >= max_sx_valid {
                icon_hit[idx] = true;
                continue;
            }
            let x0 = sx.floor() as usize;
            let fx = sx - x0 as f32;
            let i00 = row0 + x0 * 4;
            let i10 = i00 + 4;
            let i01 = row1 + x0 * 4;
            let i11 = i01 + 4;

            let r_top = raw[i00] as f32 + (raw[i10] as f32 - raw[i00] as f32) * fx;
            let r_bot = raw[i01] as f32 + (raw[i11] as f32 - raw[i01] as f32) * fx;
            let r = r_top + (r_bot - r_top) * fy;

            let g_top = raw[i00 + 1] as f32 + (raw[i10 + 1] as f32 - raw[i00 + 1] as f32) * fx;
            let g_bot = raw[i01 + 1] as f32 + (raw[i11 + 1] as f32 - raw[i01 + 1] as f32) * fx;
            let g = g_top + (g_bot - g_top) * fy;

            let b_top = raw[i00 + 2] as f32 + (raw[i10 + 2] as f32 - raw[i00 + 2] as f32) * fx;
            let b_bot = raw[i01 + 2] as f32 + (raw[i11 + 2] as f32 - raw[i01 + 2] as f32) * fx;
            let b = b_top + (b_bot - b_top) * fy;

            let l = (0.299 * r + 0.587 * g + 0.114 * b).clamp(0.0, 255.0);
            luma_raw[idx] = l.round() as u8;
            let is_white_poi = r >= 220.0 && g >= 220.0 && b >= 216.0;
            let is_blue_beacon = b >= 172.0 && (b - r) >= 36.0;
            let is_gold_marker = r >= 218.0 && g >= 200.0 && (r - b) >= 32.0;
            if is_blue_beacon || is_gold_marker {
                icon_hit[idx] = true;
            } else if is_white_poi {
                white_poi_raw[idx] = true;
            }
        }
    }

    // Only mask compact neutral-white POI icons (area <= 260 px, bbox <= 26x26) so elongated
    // bright-white sewer corridor walls & structural outlines are preserved 100% intact.
    let visited_white = &mut scratch.visited_white;
    let comp_queue = &mut scratch.comp_queue;
    for start in 0..(side * side) {
        if !white_poi_raw[start] || visited_white[start] {
            continue;
        }
        visited_white[start] = true;
        comp_queue.clear();
        comp_queue.push(start);
        let mut head = 0usize;
        let (mut min_x, mut max_x, mut min_y, mut max_y) = (usize::MAX, 0usize, usize::MAX, 0usize);
        while head < comp_queue.len() {
            let cur = comp_queue[head];
            head += 1;
            let cy_i = cur / side;
            let cx_i = cur % side;
            min_x = min_x.min(cx_i);
            max_x = max_x.max(cx_i);
            min_y = min_y.min(cy_i);
            max_y = max_y.max(cy_i);
            if cx_i > 0 && white_poi_raw[cur - 1] && !visited_white[cur - 1] {
                visited_white[cur - 1] = true;
                comp_queue.push(cur - 1);
            }
            if cx_i + 1 < side && white_poi_raw[cur + 1] && !visited_white[cur + 1] {
                visited_white[cur + 1] = true;
                comp_queue.push(cur + 1);
            }
            if cy_i > 0 && white_poi_raw[cur - side] && !visited_white[cur - side] {
                visited_white[cur - side] = true;
                comp_queue.push(cur - side);
            }
            if cy_i + 1 < side && white_poi_raw[cur + side] && !visited_white[cur + side] {
                visited_white[cur + side] = true;
                comp_queue.push(cur + side);
            }
        }
        let bw = max_x.saturating_sub(min_x) + 1;
        let bh = max_y.saturating_sub(min_y) + 1;
        if comp_queue.len() <= 260 && bw <= 26 && bh <= 26 {
            for &idx in comp_queue.iter() {
                icon_hit[idx] = true;
            }
        }
    }

    dilate_mask_square_into(
        &scratch.icon_hit,
        side,
        side,
        3,
        &mut scratch.morph_horiz,
        &mut scratch.morph_prefix,
        &mut scratch.morph_out,
    );
    let raw_valid = &mut scratch.raw_valid;
    for idx in 0..(side * side) {
        if luts.canonical_sig_cell[idx] != 255 && !scratch.morph_out[idx] {
            raw_valid[idx] = true;
        }
    }

    let mut canonical_luma = Vec::with_capacity(side * side);
    smooth_3x3_slice_into(
        &scratch.luma_raw,
        side,
        side,
        &mut scratch.smooth_tmp,
        &mut canonical_luma,
    );
    let mut canonical_grad = vec![0u8; side * side];
    for y in 1..(side - 1) {
        let r0 = (y - 1) * side;
        let r1 = y * side;
        let r2 = (y + 1) * side;
        for x in 1..(side - 1) {
            let gx = -(canonical_luma[r0 + x - 1] as i32)
                + (canonical_luma[r0 + x + 1] as i32)
                - 2 * (canonical_luma[r1 + x - 1] as i32)
                + 2 * (canonical_luma[r1 + x + 1] as i32)
                - (canonical_luma[r2 + x - 1] as i32)
                + (canonical_luma[r2 + x + 1] as i32);
            let gy = -(canonical_luma[r0 + x - 1] as i32)
                - 2 * (canonical_luma[r0 + x] as i32)
                - (canonical_luma[r0 + x + 1] as i32)
                + (canonical_luma[r2 + x - 1] as i32)
                + 2 * (canonical_luma[r2 + x] as i32)
                + (canonical_luma[r2 + x + 1] as i32);
            canonical_grad[r1 + x] =
                (((gx * gx + gy * gy) as f32).sqrt() * 0.35).min(255.0) as u8;
        }
    }

    erode_mask_square_into(
        &scratch.raw_valid,
        side,
        side,
        2,
        &mut scratch.morph_horiz,
        &mut scratch.morph_prefix,
        &mut scratch.morph_out,
    );
    let eroded_valid = &scratch.morph_out;
    let mut valid_mask = vec![0u8; side * side];
    let mut valid_cnt = 0usize;
    let mut sum_l = 0.0f64;
    let mut sum_l2 = 0.0f64;
    let mut sig_sums = [0u32; 64];
    let mut sig_cnts = [0u32; 64];

    for y in 2..(side - 2) {
        let row = y * side;
        for x in 2..(side - 2) {
            let idx = row + x;
            if eroded_valid[idx] {
                valid_mask[idx] = 255;
                valid_cnt += 1;
                let lv = canonical_luma[idx];
                let v = lv as f64;
                sum_l += v;
                sum_l2 += v * v;
                let cell = luts.canonical_sig_cell[idx] as usize;
                if cell < 64 {
                    sig_sums[cell] += lv as u32;
                    sig_cnts[cell] += 1;
                }
            }
        }
    }

    if valid_cnt < 900 {
        return Err(HudGateReject::LowTextureOrOccluded);
    }
    let mean_l = sum_l / valid_cnt as f64;
    let var_l = (sum_l2 / valid_cnt as f64) - mean_l * mean_l;
    if var_l < 5.0 {
        return Err(HudGateReject::LowTextureOrOccluded);
    }

    let mut signature_64 = [0u8; 64];
    for i in 0..64 {
        signature_64[i] = if sig_cnts[i] > 0 {
            (sig_sums[i] / sig_cnts[i]) as u8
        } else {
            mean_l.round().clamp(0.0, 255.0) as u8
        };
    }

    Ok(HudMinimapPatch {
        canonical_luma,
        canonical_grad,
        valid_mask,
        arrow_screen_deg,
        compass_phi_deg,
        compass_contrast,
        bezel_hit_ratio,
        refined_center: [cx, cy],
        signature_64,
    })
}

/// Result of automatically locating the circular HUD minimap inside a wide top-left game capture
/// (supporting 21:9 ultrawide, 16:10, 32:9, and custom HUD scaling).
#[derive(Debug, Clone)]
pub struct MinimapAutoDetectResult {
    pub cx_client: f32,
    pub cy_client: f32,
    pub r_inner: f32,
    pub cx_ratio: f32,
    pub cy_ratio: f32,
    pub r_ratio: f32,
    pub chevron_score: f32,
    pub bezel_hit_ratio: f32,
    pub patch: Option<HudMinimapPatch>,
}

/// Scans a wide top-left crop of the game client to locate the circular HUD minimap center and
/// inner radius automatically across 16:9, 16:10, 21:9, 32:9, and non-standard UI scales.
pub fn auto_detect_minimap_in_wide_crop(
    wide_rgba: &RgbaImage,
    wide_x: i32,
    wide_y: i32,
    client_x: i32,
    client_y: i32,
    client_w: u32,
    client_h: u32,
) -> Option<MinimapAutoDetectResult> {
    let ww = wide_rgba.width() as i32;
    let wh = wide_rgba.height() as i32;
    if ww < 120 || wh < 120 || client_w < 320 || client_h < 240 {
        return None;
    }

    let cw_f = client_w as f32;
    let ch_f = client_h as f32;
    let ui_h = ch_f.min(cw_f * (9.0 / 16.0)).max(240.0);
    let nominal_r = (0.0711 * ui_h).max(20.0);
    let min_dim = cw_f.min(ch_f).max(240.0);
    let off_x = (wide_x - client_x) as f32;
    let off_y = (wide_y - client_y) as f32;

    // 1. Collect warm-gold chevron candidate pixels across the wide crop (2px stride)
    let raw = wide_rgba.as_raw();
    let stride = wide_rgba.width() as usize * 4;
    let margin = (nominal_r * 0.55).round() as i32;
    let x_lo = margin.clamp(8, ww.saturating_sub(9));
    let x_hi = (ww - margin).max(x_lo + 1);
    let y_lo = margin.clamp(8, wh.saturating_sub(9));
    let y_hi = (wh - margin).max(y_lo + 1);

    let cluster_r = (nominal_r * 0.34).clamp(14.0, 42.0);
    let cluster_r2 = cluster_r * cluster_r;

    struct GoldCluster {
        sum_x: f32,
        sum_y: f32,
        cnt: usize,
        min_x: i32,
        max_x: i32,
        min_y: i32,
        max_y: i32,
    }
    let mut clusters: Vec<GoldCluster> = Vec::with_capacity(64);

    let mut y = y_lo;
    while y < y_hi {
        let row = y as usize * stride;
        let mut x = x_lo;
        while x < x_hi {
            let off = row + x as usize * 4;
            let r = raw[off] as i32;
            let g = raw[off + 1] as i32;
            let b = raw[off + 2] as i32;
            if r >= 210 && g >= 192 && b >= 115 && b <= 228 && (r - b) >= 26 && (g - b) >= 14 {
                let xf = x as f32;
                let yf = y as f32;
                let mut merged = false;
                for cl in &mut clusters {
                    let cx = cl.sum_x / cl.cnt as f32;
                    let cy = cl.sum_y / cl.cnt as f32;
                    let dx = xf - cx;
                    let dy = yf - cy;
                    if dx * dx + dy * dy <= cluster_r2 {
                        cl.sum_x += xf;
                        cl.sum_y += yf;
                        cl.cnt += 1;
                        cl.min_x = cl.min_x.min(x);
                        cl.max_x = cl.max_x.max(x);
                        cl.min_y = cl.min_y.min(y);
                        cl.max_y = cl.max_y.max(y);
                        merged = true;
                        break;
                    }
                }
                if !merged && clusters.len() < 512 {
                    clusters.push(GoldCluster {
                        sum_x: xf,
                        sum_y: yf,
                        cnt: 1,
                        min_x: x,
                        max_x: x,
                        min_y: y,
                        max_y: y,
                    });
                }
            }
            x += 2;
        }
        y += 2;
    }

    let area_s = (nominal_r / 80.0).powi(2);
    let min_cnt = ((6.0 * area_s) as usize).max(4);
    let max_cnt = ((260.0 * area_s) as usize).max(120);
    let max_span = (nominal_r * 0.72).max(24.0);

    let mut candidates: Vec<(f32, f32, usize)> = clusters
        .into_iter()
        .filter(|cl| {
            let sx = (cl.max_x - cl.min_x + 1) as f32;
            let sy = (cl.max_y - cl.min_y + 1) as f32;
            cl.cnt >= min_cnt && cl.cnt <= max_cnt && sx <= max_span && sy <= max_span
        })
        .map(|cl| (cl.sum_x / cl.cnt as f32, cl.sum_y / cl.cnt as f32, cl.cnt))
        .collect();

    // Sort by proximity to typical chevron cluster pixel count (2px-strided ~ 22..70 pts)
    let target_cnt = (42.0 * area_s).max(12.0);
    candidates.sort_by(|a, b| {
        let da = (a.2 as f32 - target_cnt).abs();
        let db = (b.2 as f32 - target_cnt).abs();
        da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
    });
    candidates.truncate(14);

    // Also include deterministic 16:9 default & 16:9-safe-zone ultrawide anchors as fallbacks
    let mut seed_pts: Vec<(f32, f32)> = candidates.into_iter().map(|(x, y, _)| (x, y)).collect();
    let def_x = 0.1769 * ui_h - off_x;
    let def_y = 0.1316 * ui_h - off_y;
    if def_x > 20.0 && def_x < (ww - 20) as f32 && def_y > 20.0 && def_y < (wh - 20) as f32 {
        seed_pts.push((def_x, def_y));
    }
    if cw_f / ch_f > 1.85 {
        let safe_w = ch_f * (16.0 / 9.0);
        let safe_x = (cw_f - safe_w) * 0.5 + 0.1769 * ch_f - off_x;
        let safe_y = 0.1316 * ch_f - off_y;
        if safe_x > 20.0 && safe_x < (ww - 20) as f32 && safe_y > 20.0 && safe_y < (wh - 20) as f32
        {
            seed_pts.push((safe_x, safe_y));
        }
    }

    // 2. For each candidate center, test chevron template + multi-radius bezel gate
    let coarse_scales: [f32; 9] = [0.68, 0.78, 0.86, 0.93, 1.00, 1.07, 1.15, 1.25, 1.36];
    let probe_spans: Vec<f32> = coarse_scales
        .iter()
        .map(|&s| (nominal_r * s * 0.42).max(10.0))
        .collect();
    let mut best_full: Option<(f32, MinimapAutoDetectResult)> = None;
    let mut best_room: Option<(f32, MinimapAutoDetectResult)> = None;

    for (cand_x, cand_y) in seed_pts {
        let Some((chev_zncc, _)) = score_chevron_template_at(wide_rgba, cand_x, cand_y, &probe_spans)
        else {
            continue;
        };
        if chev_zncc < 0.44 {
            continue;
        }

        // Sweep candidate radii and pick the sharpest metallic bezel + valid interior
        let mut best_r_for_cand: Option<(f32, f32, f32, Option<HudMinimapPatch>)> = None;
        for &sc in &coarse_scales {
            let r_try = (nominal_r * sc).clamp(20.0, (min_dim * 0.22).max(24.0));
            if cand_x - r_try * 1.12 < 0.0
                || cand_y - r_try * 1.12 < 0.0
                || cand_x + r_try * 1.12 >= ww as f32
                || cand_y + r_try * 1.12 >= wh as f32
            {
                continue;
            }
            match extract_hud_minimap_patch(wide_rgba, cand_x, cand_y, r_try) {
                Ok(patch) => {
                    let score = chev_zncc + patch.bezel_hit_ratio * 0.85
                        + (patch.compass_contrast / 80.0).min(0.45);
                    if best_r_for_cand
                        .as_ref()
                        .map(|b| b.3.is_none() || score > b.0)
                        .unwrap_or(true)
                    {
                        best_r_for_cand = Some((score, r_try, patch.bezel_hit_ratio, Some(patch)));
                    }
                }
                Err(HudGateReject::LowTextureOrOccluded) => {
                    // Valid chevron + circular bezel confirmed inside a blank/dark room
                    let score = chev_zncc * 0.9;
                    if best_r_for_cand
                        .as_ref()
                        .map(|b| b.3.is_none() && score > b.0)
                        .unwrap_or(true)
                    {
                        best_r_for_cand = Some((score, r_try, 0.55, None));
                    }
                }
                Err(_) => {}
            }
        }

        // Fine +/- 4% radius refinement around best coarse radius
        if let Some((mut cur_score, mut cur_r, mut cur_bezel, mut cur_patch)) = best_r_for_cand {
            if cur_patch.is_some() {
                for delta in [-0.045f32, -0.022, 0.022, 0.045] {
                    let r_try = (cur_r * (1.0 + delta)).clamp(20.0, (min_dim * 0.22).max(24.0));
                    if let Ok(patch) = extract_hud_minimap_patch(wide_rgba, cand_x, cand_y, r_try) {
                        let score = chev_zncc + patch.bezel_hit_ratio * 0.85
                            + (patch.compass_contrast / 80.0).min(0.45);
                        if score > cur_score {
                            cur_score = score;
                            cur_r = r_try;
                            cur_bezel = patch.bezel_hit_ratio;
                            cur_patch = Some(patch);
                        }
                    }
                }
            }

            let (final_local_x, final_local_y) = cur_patch
                .as_ref()
                .map(|p| (p.refined_center[0], p.refined_center[1]))
                .unwrap_or((cand_x, cand_y));
            let cx_client = final_local_x + off_x;
            let cy_client = final_local_y + off_y;
            let det = MinimapAutoDetectResult {
                cx_client,
                cy_client,
                r_inner: cur_r,
                cx_ratio: (cx_client / cw_f).clamp(0.015, 0.58),
                cy_ratio: (cy_client / ch_f).clamp(0.015, 0.58),
                r_ratio: (cur_r / min_dim).clamp(0.025, 0.22),
                chevron_score: chev_zncc,
                bezel_hit_ratio: cur_bezel,
                patch: cur_patch,
            };

            if det.patch.is_some() {
                if best_full
                    .as_ref()
                    .map(|(bs, _)| cur_score > *bs)
                    .unwrap_or(true)
                {
                    best_full = Some((cur_score, det));
                }
            } else if best_room
                .as_ref()
                .map(|(bs, _)| cur_score > *bs)
                .unwrap_or(true)
            {
                best_room = Some((cur_score, det));
            }
        }
    }

    best_full.or(best_room).map(|(_, det)| det)
}

struct DenseSampleTable {
    offsets: Vec<isize>,
    dx: Vec<i32>,
    dy: Vec<i32>,
    qg: Vec<f32>,
    ql: Vec<f32>,
    inv_sqrt_vg: f32,
    inv_sqrt_vl: f32,
    margin_x: i32,
    margin_y: i32,
    min_offset: isize,
    max_offset: isize,
}

fn build_dense_sample_table(
    hud: &HudMinimapPatch,
    map_stride: usize,
    eff_scale: f32,
    map_rot_deg: f32,
    sample_step: usize,
) -> Option<DenseSampleTable> {
    let side = CANONICAL_HUD_SIZE as usize;
    let half = CANONICAL_HUD_R_INNER;
    // Rotation from screen vector to map vector: theta = -map_rot_deg
    let theta = (-map_rot_deg).to_radians();
    let (cos_t, sin_t) = (theta.cos(), theta.sin());

    let mut offsets = Vec::with_capacity(320);
    let mut dx_vec = Vec::with_capacity(320);
    let mut dy_vec = Vec::with_capacity(320);
    let mut qg_raw = Vec::with_capacity(320);
    let mut ql_raw = Vec::with_capacity(320);
    let mut max_dx = 0i32;
    let mut max_dy = 0i32;
    let mut min_offset = isize::MAX;
    let mut max_offset = isize::MIN;

    for y in (4..(side - 4)).step_by(sample_step) {
        let dy = y as f32 + 0.5 - half;
        for x in (4..(side - 4)).step_by(sample_step) {
            let idx = y * side + x;
            if hud.valid_mask[idx] == 0 {
                continue;
            }
            let dx = x as f32 + 0.5 - half;
            let mdx = (eff_scale * (dx * cos_t - dy * sin_t)).round() as i32;
            let mdy = (eff_scale * (dx * sin_t + dy * cos_t)).round() as i32;
            max_dx = max_dx.max(mdx.abs());
            max_dy = max_dy.max(mdy.abs());
            let off = mdy as isize * map_stride as isize + mdx as isize;
            min_offset = min_offset.min(off);
            max_offset = max_offset.max(off);
            offsets.push(off);
            dx_vec.push(mdx);
            dy_vec.push(mdy);
            qg_raw.push(hud.canonical_grad[idx] as f32);
            ql_raw.push(hud.canonical_luma[idx] as f32);
        }
    }

    let n = offsets.len();
    if n < 36 {
        return None;
    }
    let inv_n = 1.0 / n as f32;
    let mean_g: f32 = qg_raw.iter().sum::<f32>() * inv_n;
    let mean_l: f32 = ql_raw.iter().sum::<f32>() * inv_n;
    let mut vg = 0.0f32;
    let mut vl = 0.0f32;
    for k in 0..n {
        qg_raw[k] -= mean_g;
        ql_raw[k] -= mean_l;
        vg += qg_raw[k] * qg_raw[k];
        vl += ql_raw[k] * ql_raw[k];
    }
    if vg < 120.0 || vl < 120.0 {
        return None;
    }

    Some(DenseSampleTable {
        offsets,
        dx: dx_vec,
        dy: dy_vec,
        qg: qg_raw,
        ql: ql_raw,
        inv_sqrt_vg: 1.0 / vg.sqrt(),
        inv_sqrt_vl: 1.0 / vl.sqrt(),
        margin_x: max_dx + 2,
        margin_y: max_dy + 2,
        min_offset,
        max_offset,
    })
}

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
#[target_feature(enable = "avx2,fma")]
unsafe fn hsum256_ps(v: std::arch::x86_64::__m256) -> f32 {
    #[cfg(target_arch = "x86")]
    use std::arch::x86::*;
    #[cfg(target_arch = "x86_64")]
    use std::arch::x86_64::*;

    let lo = _mm256_castps256_ps128(v);
    let hi = _mm256_extractf128_ps(v, 1);
    let sum128 = _mm_add_ps(lo, hi);
    let shuf = _mm_movehdup_ps(sum128);
    let sums = _mm_add_ps(sum128, shuf);
    let shuf2 = _mm_movehl_ps(sums, sums);
    _mm_cvtss_f32(_mm_add_ss(sums, shuf2))
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
unsafe fn eval_dense_zncc_fast_avx2_fma(
    gl_base: *const [u8; 2],
    offsets: &[isize],
    qg: &[f32],
    ql: &[f32],
) -> (f32, f32, f32, f32, f32, f32) {
    use std::arch::x86_64::*;

    let n = offsets.len();
    let off_ptr = offsets.as_ptr();
    let qg_ptr = qg.as_ptr();
    let ql_ptr = ql.as_ptr();

    let mut v_sg = _mm256_setzero_ps();
    let mut v_sl = _mm256_setzero_ps();
    let mut v_sg2 = _mm256_setzero_ps();
    let mut v_sl2 = _mm256_setzero_ps();
    let mut v_dg = _mm256_setzero_ps();
    let mut v_dl = _mm256_setzero_ps();

    let mut k = 0usize;
    while k + 8 <= n {
        let p0 = *gl_base.offset(*off_ptr.add(k));
        let p1 = *gl_base.offset(*off_ptr.add(k + 1));
        let p2 = *gl_base.offset(*off_ptr.add(k + 2));
        let p3 = *gl_base.offset(*off_ptr.add(k + 3));
        let p4 = *gl_base.offset(*off_ptr.add(k + 4));
        let p5 = *gl_base.offset(*off_ptr.add(k + 5));
        let p6 = *gl_base.offset(*off_ptr.add(k + 6));
        let p7 = *gl_base.offset(*off_ptr.add(k + 7));

        let mg_i = _mm256_setr_epi32(
            p0[0] as i32,
            p1[0] as i32,
            p2[0] as i32,
            p3[0] as i32,
            p4[0] as i32,
            p5[0] as i32,
            p6[0] as i32,
            p7[0] as i32,
        );
        let ml_i = _mm256_setr_epi32(
            p0[1] as i32,
            p1[1] as i32,
            p2[1] as i32,
            p3[1] as i32,
            p4[1] as i32,
            p5[1] as i32,
            p6[1] as i32,
            p7[1] as i32,
        );
        let mg = _mm256_cvtepi32_ps(mg_i);
        let ml = _mm256_cvtepi32_ps(ml_i);
        let vqg = _mm256_loadu_ps(qg_ptr.add(k));
        let vql = _mm256_loadu_ps(ql_ptr.add(k));

        v_sg = _mm256_add_ps(v_sg, mg);
        v_sl = _mm256_add_ps(v_sl, ml);
        v_sg2 = _mm256_fmadd_ps(mg, mg, v_sg2);
        v_sl2 = _mm256_fmadd_ps(ml, ml, v_sl2);
        v_dg = _mm256_fmadd_ps(vqg, mg, v_dg);
        v_dl = _mm256_fmadd_ps(vql, ml, v_dl);
        k += 8;
    }

    let mut sum_g = hsum256_ps(v_sg);
    let mut sum_l = hsum256_ps(v_sl);
    let mut sum_g2 = hsum256_ps(v_sg2);
    let mut sum_l2 = hsum256_ps(v_sl2);
    let mut dot_g = hsum256_ps(v_dg);
    let mut dot_l = hsum256_ps(v_dl);

    while k < n {
        let [mg_u8, ml_u8] = *gl_base.offset(*off_ptr.add(k));
        let mg = mg_u8 as f32;
        let ml = ml_u8 as f32;
        sum_g += mg;
        sum_l += ml;
        sum_g2 += mg * mg;
        sum_l2 += ml * ml;
        dot_g += *qg_ptr.add(k) * mg;
        dot_l += *ql_ptr.add(k) * ml;
        k += 1;
    }

    (sum_g, sum_l, sum_g2, sum_l2, dot_g, dot_l)
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
unsafe fn dot_f32_avx2_fma(a: &[f32], b: &[f32]) -> f32 {
    use std::arch::x86_64::*;

    let n = a.len().min(b.len());
    let ap = a.as_ptr();
    let bp = b.as_ptr();
    let mut acc0 = _mm256_setzero_ps();
    let mut acc1 = _mm256_setzero_ps();
    let mut acc2 = _mm256_setzero_ps();
    let mut acc3 = _mm256_setzero_ps();
    let mut k = 0usize;
    while k + 32 <= n {
        acc0 = _mm256_fmadd_ps(_mm256_loadu_ps(ap.add(k)), _mm256_loadu_ps(bp.add(k)), acc0);
        acc1 = _mm256_fmadd_ps(
            _mm256_loadu_ps(ap.add(k + 8)),
            _mm256_loadu_ps(bp.add(k + 8)),
            acc1,
        );
        acc2 = _mm256_fmadd_ps(
            _mm256_loadu_ps(ap.add(k + 16)),
            _mm256_loadu_ps(bp.add(k + 16)),
            acc2,
        );
        acc3 = _mm256_fmadd_ps(
            _mm256_loadu_ps(ap.add(k + 24)),
            _mm256_loadu_ps(bp.add(k + 24)),
            acc3,
        );
        k += 32;
    }
    let mut acc = _mm256_add_ps(_mm256_add_ps(acc0, acc1), _mm256_add_ps(acc2, acc3));
    while k + 8 <= n {
        acc = _mm256_fmadd_ps(_mm256_loadu_ps(ap.add(k)), _mm256_loadu_ps(bp.add(k)), acc);
        k += 8;
    }
    let mut sum = hsum256_ps(acc);
    while k < n {
        sum += *ap.add(k) * *bp.add(k);
        k += 1;
    }
    sum
}

#[inline]
fn dot_f32_fast(a: &[f32], b: &[f32]) -> f32 {
    #[cfg(target_arch = "x86_64")]
    if cpu_has_avx2_fma() {
        return unsafe { dot_f32_avx2_fma(a, b) };
    }
    let n = a.len().min(b.len());
    let mut d0 = 0.0f32;
    let mut d1 = 0.0f32;
    let mut d2 = 0.0f32;
    let mut d3 = 0.0f32;
    let mut k = 0usize;
    while k + 4 <= n {
        d0 += a[k] * b[k];
        d1 += a[k + 1] * b[k + 1];
        d2 += a[k + 2] * b[k + 2];
        d3 += a[k + 3] * b[k + 3];
        k += 4;
    }
    let mut dot = (d0 + d1) + (d2 + d3);
    while k < n {
        dot += a[k] * b[k];
        k += 1;
    }
    dot
}

#[inline]
fn eval_dense_zncc_core(
    table: &DenseSampleTable,
    map: &DensePyramidMap,
    cx: i32,
    cy: i32,
) -> Option<(f32, f32, f32)> {
    let mw = map.w as i32;
    let mh = map.h as i32;
    let wu = map.w as usize;
    let n = table.offsets.len();
    let gl = &map.gl;
    let mut sum_g = 0.0f32;
    let mut sum_l = 0.0f32;
    let mut sum_g2 = 0.0f32;
    let mut sum_l2 = 0.0f32;
    let mut dot_g = 0.0f32;
    let mut dot_l = 0.0f32;

    if !map.has_mask
        || (cx >= table.margin_x
            && cx < mw - table.margin_x
            && cy >= table.margin_y
            && cy < mh - table.margin_y)
    {
        let base = (cy as usize * wu + cx as usize) as isize;
        let offsets = &table.offsets[..n];
        let qg = &table.qg[..n];
        let ql = &table.ql[..n];

        // O(1) bounds proof for zero-check AVX2+FMA fast path
        #[cfg(target_arch = "x86_64")]
        if cpu_has_avx2_fma()
            && base + table.min_offset >= 0
            && (base + table.max_offset) < gl.len() as isize
        {
            let (sg, sl, sg2, sl2, dg, dl) = unsafe {
                eval_dense_zncc_fast_avx2_fma(gl.as_ptr().offset(base), offsets, qg, ql)
            };
            let nf = n as f32;
            let var_g = sg2 - (sg * sg) / nf;
            let var_l = sl2 - (sl * sl) / nf;
            if var_g < 120.0 || var_l < 120.0 {
                return None;
            }
            let zg = dg * table.inv_sqrt_vg / var_g.sqrt();
            let zl = dl * table.inv_sqrt_vl / var_l.sqrt();
            return Some((0.60 * zg + 0.40 * zl, zg, zl));
        }

        // Branchless 4-way unrolled interleaved fallback path
        let mut sg0 = 0.0f32;
        let mut sg1 = 0.0f32;
        let mut sg2 = 0.0f32;
        let mut sg3 = 0.0f32;
        let mut sl0 = 0.0f32;
        let mut sl1 = 0.0f32;
        let mut sl2 = 0.0f32;
        let mut sl3 = 0.0f32;
        let mut sg20 = 0.0f32;
        let mut sg21 = 0.0f32;
        let mut sg22 = 0.0f32;
        let mut sg23 = 0.0f32;
        let mut sl20 = 0.0f32;
        let mut sl21 = 0.0f32;
        let mut sl22 = 0.0f32;
        let mut sl23 = 0.0f32;
        let mut dg0 = 0.0f32;
        let mut dg1 = 0.0f32;
        let mut dg2 = 0.0f32;
        let mut dg3 = 0.0f32;
        let mut dl0 = 0.0f32;
        let mut dl1 = 0.0f32;
        let mut dl2 = 0.0f32;
        let mut dl3 = 0.0f32;

        let chunks = n / 4;
        let mut k = 0usize;
        for _ in 0..chunks {
            let [mg0u, ml0u] = gl[(base + offsets[k]) as usize];
            let [mg1u, ml1u] = gl[(base + offsets[k + 1]) as usize];
            let [mg2u, ml2u] = gl[(base + offsets[k + 2]) as usize];
            let [mg3u, ml3u] = gl[(base + offsets[k + 3]) as usize];

            let mg0 = mg0u as f32;
            let ml0 = ml0u as f32;
            let mg1 = mg1u as f32;
            let ml1 = ml1u as f32;
            let mg2 = mg2u as f32;
            let ml2 = ml2u as f32;
            let mg3 = mg3u as f32;
            let ml3 = ml3u as f32;

            sg0 += mg0;
            sg1 += mg1;
            sg2 += mg2;
            sg3 += mg3;
            sl0 += ml0;
            sl1 += ml1;
            sl2 += ml2;
            sl3 += ml3;
            sg20 += mg0 * mg0;
            sg21 += mg1 * mg1;
            sg22 += mg2 * mg2;
            sg23 += mg3 * mg3;
            sl20 += ml0 * ml0;
            sl21 += ml1 * ml1;
            sl22 += ml2 * ml2;
            sl23 += ml3 * ml3;
            dg0 += qg[k] * mg0;
            dg1 += qg[k + 1] * mg1;
            dg2 += qg[k + 2] * mg2;
            dg3 += qg[k + 3] * mg3;
            dl0 += ql[k] * ml0;
            dl1 += ql[k + 1] * ml1;
            dl2 += ql[k + 2] * ml2;
            dl3 += ql[k + 3] * ml3;
            k += 4;
        }
        sum_g = (sg0 + sg1) + (sg2 + sg3);
        sum_l = (sl0 + sl1) + (sl2 + sl3);
        sum_g2 = (sg20 + sg21) + (sg22 + sg23);
        sum_l2 = (sl20 + sl21) + (sl22 + sl23);
        dot_g = (dg0 + dg1) + (dg2 + dg3);
        dot_l = (dl0 + dl1) + (dl2 + dl3);
        while k < n {
            let [mg_u8, ml_u8] = gl[(base + offsets[k]) as usize];
            let mg = mg_u8 as f32;
            let ml = ml_u8 as f32;
            sum_g += mg;
            sum_l += ml;
            sum_g2 += mg * mg;
            sum_l2 += ml * ml;
            dot_g += qg[k] * mg;
            dot_l += ql[k] * ml;
            k += 1;
        }
    } else {
        // Bounds-safe full-annulus path near compact sewer floor borders (out-of-image = dark void)
        for k in 0..n {
            let sx = cx + table.dx[k];
            let sy = cy + table.dy[k];
            let (mg, ml) = if sx >= 0 && sy >= 0 && sx < mw && sy < mh {
                let [mg_u8, ml_u8] = gl[sy as usize * wu + sx as usize];
                (mg_u8 as f32, ml_u8 as f32)
            } else {
                (0.0, 18.0)
            };
            sum_g += mg;
            sum_l += ml;
            sum_g2 += mg * mg;
            sum_l2 += ml * ml;
            dot_g += table.qg[k] * mg;
            dot_l += table.ql[k] * ml;
        }
    }

    let nf = n as f32;
    let var_g = sum_g2 - (sum_g * sum_g) / nf;
    let var_l = sum_l2 - (sum_l * sum_l) / nf;
    if var_g < 120.0 || var_l < 120.0 {
        return None;
    }
    // Because table.qg and table.ql are zero-mean over all n samples, Σ q_k*(m_k - mean_m) == Σ q_k*m_k!
    let zg = dot_g * table.inv_sqrt_vg / var_g.sqrt();
    let zl = dot_l * table.inv_sqrt_vl / var_l.sqrt();
    Some((0.60 * zg + 0.40 * zl, zg, zl))
}

#[inline]
fn eval_dense_zncc_at(
    table: &DenseSampleTable,
    map: &DensePyramidMap,
    cx: i32,
    cy: i32,
) -> Option<(f32, f32, f32)> {
    let mw = map.w as i32;
    let mh = map.h as i32;
    let wu = map.w as usize;

    if map.has_mask {
        if cx < 0 || cy < 0 || cx >= mw || cy >= mh {
            return None;
        }
        // O(1) rejection of empty rock void outside sewer corridors
        if map.center_mask[cy as usize * wu + cx as usize] == 0 {
            return None;
        }
    }

    eval_dense_zncc_core(table, map, cx, cy)
}

#[inline]
fn parabolic_subpixel(z_minus: f32, z_center: f32, z_plus: f32) -> f32 {
    let denom = z_minus - 2.0 * z_center + z_plus;
    if denom < -1e-4 {
        (0.5 * (z_minus - z_plus) / denom).clamp(-0.6, 0.6)
    } else {
        0.0
    }
}

fn local_dense_search_with_tables(
    table: &DenseSampleTable,
    fine_table: &DenseSampleTable,
    fine: &DensePyramidMap,
    hint_mx: f64,
    hint_my: f64,
    radius_fine_px: i32,
) -> Option<(f32, f32, f32, f64, f64)> {
    let fw = fine.w as i32;
    let fh = fine.h as i32;
    let cx0 = (hint_mx as f32 * fine.scale).round() as i32;
    let cy0 = (hint_my as f32 * fine.scale).round() as i32;

    let pad_x = if fine.has_mask { 1 } else { table.margin_x };
    let pad_y = if fine.has_mask { 1 } else { table.margin_y };
    let min_x = (cx0 - radius_fine_px).max(pad_x);
    let max_x = (cx0 + radius_fine_px).min(fw - 1 - pad_x);
    let min_y = (cy0 - radius_fine_px).max(pad_y);
    let max_y = (cy0 + radius_fine_px).min(fh - 1 - pad_y);
    if min_x > max_x || min_y > max_y {
        return None;
    }

    // Coarse sweep step 3, keep top-2 local peaks
    let mut top_peaks: [(f32, i32, i32); 2] = [(-2.0, cx0, cy0); 2];
    for y in (min_y..=max_y).step_by(3) {
        for x in (min_x..=max_x).step_by(3) {
            if let Some((sc, _, _)) = eval_dense_zncc_at(table, fine, x, y) {
                if sc > top_peaks[0].0 {
                    if (x - top_peaks[0].1).abs() > 4 || (y - top_peaks[0].2).abs() > 4 {
                        top_peaks[1] = top_peaks[0];
                    }
                    top_peaks[0] = (sc, x, y);
                } else if sc > top_peaks[1].0
                    && ((x - top_peaks[0].1).abs() > 4 || (y - top_peaks[0].2).abs() > 4)
                {
                    top_peaks[1] = (sc, x, y);
                }
            }
        }
    }

    // Fine sweep step 1 around top-2 peaks with denser sample table
    let fpad_x = if fine.has_mask { 1 } else { fine_table.margin_x };
    let fpad_y = if fine.has_mask { 1 } else { fine_table.margin_y };
    let mut best = (-2.0f32, -1.0f32, -1.0f32, cx0, cy0);
    for &(peak_s, px, py) in &top_peaks {
        if peak_s < -1.0 {
            continue;
        }
        let fx0 = (px - 3).max(fpad_x);
        let fx1 = (px + 3).min(fw - 1 - fpad_x);
        let fy0 = (py - 3).max(fpad_y);
        let fy1 = (py + 3).min(fh - 1 - fpad_y);
        for y in fy0..=fy1 {
            for x in fx0..=fx1 {
                if let Some((sc, zg, zl)) = eval_dense_zncc_at(fine_table, fine, x, y) {
                    if sc > best.0 {
                        best = (sc, zg, zl, x, y);
                    }
                }
            }
        }
    }

    if best.0 < -1.0 {
        return None;
    }

    // Parabolic sub-pixel interpolation around integer peak (best.3, best.4)
    let (bx, by) = (best.3, best.4);
    let sub_x = if bx > fpad_x && bx < fw - 1 - fpad_x {
        let zl = eval_dense_zncc_at(fine_table, fine, bx - 1, by)
            .map(|v| v.0)
            .unwrap_or(best.0);
        let zr = eval_dense_zncc_at(fine_table, fine, bx + 1, by)
            .map(|v| v.0)
            .unwrap_or(best.0);
        parabolic_subpixel(zl, best.0, zr)
    } else {
        0.0
    };
    let sub_y = if by > fpad_y && by < fh - 1 - fpad_y {
        let zu = eval_dense_zncc_at(fine_table, fine, bx, by - 1)
            .map(|v| v.0)
            .unwrap_or(best.0);
        let zd = eval_dense_zncc_at(fine_table, fine, bx, by + 1)
            .map(|v| v.0)
            .unwrap_or(best.0);
        parabolic_subpixel(zu, best.0, zd)
    } else {
        0.0
    };

    let mx = ((bx as f32 + sub_x) / fine.scale) as f64;
    let my = ((by as f32 + sub_y) / fine.scale) as f64;
    Some((best.0, best.1, best.2, mx, my))
}

fn local_dense_search(
    hud: &HudMinimapPatch,
    fine: &DensePyramidMap,
    hint_mx: f64,
    hint_my: f64,
    scale_map_per_hud: f32,
    map_rot_deg: f32,
    radius_fine_px: i32,
) -> Option<(f32, f32, f32, f64, f64)> {
    let eff = scale_map_per_hud * fine.scale;
    let table = build_dense_sample_table(hud, fine.w as usize, eff, map_rot_deg, 6)?;
    let fine_table = build_dense_sample_table(hud, fine.w as usize, eff, map_rot_deg, 5)?;
    local_dense_search_with_tables(&table, &fine_table, fine, hint_mx, hint_my, radius_fine_px)
}

fn global_dense_search(
    hud: &HudMinimapPatch,
    coarse: &DensePyramidMap,
    fine: &DensePyramidMap,
    scales: &[f32],
    map_rot_deg: f32,
    is_indoor: bool,
) -> Option<(f32, f32, f32, f32, f64, f64, f32)> {
    let cw = coarse.w as i32;
    let ch = coarse.h as i32;
    let sample_step = if is_indoor { 6usize } else { 8usize };
    let use_precomputed = !coarse.scan_coords_step2.is_empty();
    // Fine refinement radius MUST strictly exceed the coarse NMS suppression radius (4 coarse px)
    // so no neighboring coarse peak can ever suppress the true peak out of refinement reach.
    let rad = ((4.5 * (fine.scale / coarse.scale)).ceil() as i32).clamp(10, 18);

    let mut fine_table_cache: Vec<(f32, DenseSampleTable, DenseSampleTable)> =
        Vec::with_capacity(scales.len());

    let scan_and_refine = |sub_scales: &[f32],
                           fine_cache: &mut Vec<(f32, DenseSampleTable, DenseSampleTable)>|
     -> Vec<(f32, f32, f32, f64, f64, f32)> {
        let mut coarse_peaks: Vec<(f32, i32, i32, f32)> = Vec::with_capacity(22);

        for &sc in sub_scales {
            let eff_c = sc * coarse.scale;
            let Some(table) =
                build_dense_sample_table(hud, coarse.w as usize, eff_c, map_rot_deg, sample_step)
            else {
                continue;
            };
            let pad_x = if is_indoor { 1 } else { table.margin_x };
            let pad_y = if is_indoor { 1 } else { table.margin_y };
            let min_x = pad_x;
            let max_x = cw - 1 - pad_x;
            let min_y = pad_y;
            let max_y = ch - 1 - pad_y;
            if min_x > max_x || min_y > max_y {
                continue;
            }

            let mut push_peak = |score: f32, x: i32, y: i32| {
                if score < 0.24 {
                    return;
                }
                if let Some(existing) = coarse_peaks
                    .iter_mut()
                    .find(|p| (p.1 - x).abs() <= 4 && (p.2 - y).abs() <= 4)
                {
                    if score > existing.0 {
                        *existing = (score, x, y, sc);
                    }
                } else if coarse_peaks.len() < 20 {
                    coarse_peaks.push((score, x, y, sc));
                } else if let Some((min_idx, min_p)) = coarse_peaks
                    .iter()
                    .enumerate()
                    .min_by(|a, b| a.1 .0.total_cmp(&b.1 .0))
                {
                    if score > min_p.0 {
                        coarse_peaks[min_idx] = (score, x, y, sc);
                    }
                }
            };

            if use_precomputed {
                for &(x, y) in &coarse.scan_coords_step2 {
                    if x < min_x || x > max_x || y < min_y || y > max_y {
                        continue;
                    }
                    if let Some((score, _, _)) = eval_dense_zncc_core(&table, coarse, x, y) {
                        push_peak(score, x, y);
                    }
                }
            } else {
                for y in (min_y..=max_y).step_by(2) {
                    for x in (min_x..=max_x).step_by(2) {
                        if let Some((score, _, _)) = eval_dense_zncc_at(&table, coarse, x, y) {
                            push_peak(score, x, y);
                        }
                    }
                }
            }
        }

        if coarse_peaks.is_empty() {
            return Vec::new();
        }
        coarse_peaks.sort_by(|a, b| b.0.total_cmp(&a.0));

        let mut out: Vec<(f32, f32, f32, f64, f64, f32)> = Vec::with_capacity(14);
        for &(_, cx, cy, sc) in coarse_peaks.iter().take(14) {
            let approx_mx = (cx as f32 / coarse.scale) as f64;
            let approx_my = (cy as f32 / coarse.scale) as f64;
            let pair_idx = if let Some(pos) =
                fine_cache.iter().position(|e| (e.0 - sc).abs() < 1e-5)
            {
                Some(pos)
            } else {
                let eff_f = sc * fine.scale;
                if let (Some(ct), Some(ft)) = (
                    build_dense_sample_table(hud, fine.w as usize, eff_f, map_rot_deg, 6),
                    build_dense_sample_table(hud, fine.w as usize, eff_f, map_rot_deg, 5),
                ) {
                    fine_cache.push((sc, ct, ft));
                    Some(fine_cache.len() - 1)
                } else {
                    None
                }
            };
            if let Some(pidx) = pair_idx {
                let (_, ref ct, ref ft) = fine_cache[pidx];
                if let Some((score, zg, zl, mx, my)) =
                    local_dense_search_with_tables(ct, ft, fine, approx_mx, approx_my, rad)
                {
                    out.push((score, zg, zl, mx, my, sc));
                }
            }
        }
        out
    };

    if scales.is_empty() {
        return None;
    }

    // Try canonical scale first (`scales[0]`); if it produces an unmistakable lock, skip
    // off-nominal scales (`0.88x`, `1.14x`) for a 3x speedup with zero loss of recall.
    let mut refined = scan_and_refine(&scales[..1], &mut fine_table_cache);
    if !refined.is_empty() && scales.len() > 1 {
        refined.sort_by(|a, b| b.0.total_cmp(&a.0));
        let b0 = refined[0];
        let s0 = refined
            .iter()
            .skip(1)
            .filter(|r| (r.3 - b0.3).hypot(r.4 - b0.4) > 90.0)
            .map(|r| r.0)
            .next()
            .unwrap_or(0.0);
        if b0.0 >= 0.72 && (b0.0 - s0) >= 0.08 {
            return Some((b0.0, b0.1, b0.2, s0, b0.3, b0.4, b0.5));
        }
    }

    if scales.len() > 1 {
        let extra = scan_and_refine(&scales[1..], &mut fine_table_cache);
        refined.extend(extra);
    }

    if refined.is_empty() {
        return None;
    }
    refined.sort_by(|a, b| b.0.total_cmp(&a.0));
    let best = refined[0];
    let second_distant = refined
        .iter()
        .skip(1)
        .filter(|r| (r.3 - best.3).hypot(r.4 - best.4) > 90.0)
        .map(|r| r.0)
        .next()
        .unwrap_or(0.0);

    Some((
        best.0,
        best.1,
        best.2,
        second_distant,
        best.3,
        best.4,
        best.5,
    ))
}

struct ChevronTemplates {
    size: usize,
    angles_deg: Vec<f32>,
    templates: Vec<Vec<f32>>, // zero-mean unit-norm templates
}

fn chevron_template_bank() -> &'static ChevronTemplates {
    static BANK: OnceLock<ChevronTemplates> = OnceLock::new();
    BANK.get_or_init(|| {
        let size = 32usize;
        let half = size as f32 * 0.5;
        let mut angles_deg = Vec::with_capacity(72);
        let mut templates = Vec::with_capacity(72);

        for step in 0..72 {
            let deg = step as f32 * 5.0;
            angles_deg.push(deg);
            let rad = deg.to_radians();
            let (ca, sa) = (rad.cos(), rad.sin());
            let mut buf = vec![0.0f32; size * size];

            for y in 0..size {
                let py = y as f32 + 0.5 - half;
                for x in 0..size {
                    let px = x as f32 + 0.5 - half;
                    // Rotate screen point back into upright (0° = North / -Y tip) arrow frame
                    let ux = px * ca + py * sa;
                    let uy = -px * sa + py * ca;

                    // Analytical Silver Palace player arrow: sharp V-chevron + inner tail diamond
                    let in_outer_v = uy >= -10.5
                        && uy <= 6.8
                        && ux.abs() <= (uy + 10.5) * 0.54
                        && ux.abs() >= ((uy + 4.0).max(0.0)) * 0.56;
                    let in_diamond = (ux.abs() / 3.9 + (uy - 3.6).abs() / 4.3) <= 1.0;
                    let val = if in_outer_v || in_diamond {
                        1.0
                    } else if ux.abs() <= (uy + 12.2) * 0.58 && uy >= -12.2 && uy <= 8.5 {
                        -0.35
                    } else {
                        -0.15
                    };
                    buf[y * size + x] = val;
                }
            }

            let n = buf.len() as f32;
            let mean = buf.iter().sum::<f32>() / n;
            let mut norm2 = 0.0f32;
            for v in &mut buf {
                *v -= mean;
                norm2 += *v * *v;
            }
            let inv_norm = if norm2 > 1e-6 { 1.0 / norm2.sqrt() } else { 1.0 };
            for v in &mut buf {
                *v *= inv_norm;
            }
            templates.push(buf);
        }

        ChevronTemplates {
            size,
            angles_deg,
            templates,
        }
    })
}

/// Computes pure warm-gold prominence at an RGB pixel: high on cream/gold player chevron pixels,
/// strictly zero on bright white road lines, grey sidewalks, and dark outlines.
#[inline]
fn warm_gold_prominence(rgb: [f32; 3]) -> f32 {
    let luma = 0.299 * rgb[0] + 0.587 * rgb[1] + 0.114 * rgb[2];
    if luma < 145.0 || rgb[0] < 185.0 || rgb[1] < 170.0 {
        return 0.0;
    }
    let excess_rb = (rgb[0] - rgb[2]).max(0.0);
    let excess_gb = (rgb[1] - rgb[2]).max(0.0);
    let warm = excess_rb.min(excess_gb * 1.45);
    if warm < 18.0 {
        return 0.0;
    }
    let luma_boost = ((luma - 145.0) / 100.0).clamp(0.25, 1.15);
    (warm * luma_boost).min(120.0)
}

fn score_chevron_template_at(
    img: &RgbaImage,
    cx: f32,
    cy: f32,
    patch_spans: &[f32],
) -> Option<(f32, f32)> {
    let bank = chevron_template_bank();
    let t_size = bank.size;
    let t_half = t_size as f32 * 0.5;
    let n_pix = t_size * t_size;
    // Stack-allocated patch buffer for canonical 32x32 bank (zero heap allocation at 8 Hz)
    let mut stack_patch = [0.0f32; 1024];
    let mut heap_patch: Vec<f32> = if n_pix <= stack_patch.len() {
        Vec::new()
    } else {
        vec![0.0f32; n_pix]
    };
    let patch: &mut [f32] = if n_pix <= stack_patch.len() {
        &mut stack_patch[..n_pix]
    } else {
        &mut heap_patch[..n_pix]
    };
    let mut best_zncc = -1.0f32;
    let mut best_deg = 0.0f32;

    for (span_idx, &span) in patch_spans.iter().enumerate() {
        let src_per_tpl = span / t_size as f32;
        let mut sum = 0.0f32;
        let mut ok = true;
        for py in 0..t_size {
            let dy = (py as f32 + 0.5 - t_half) * src_per_tpl;
            let row = py * t_size;
            for px in 0..t_size {
                let dx = (px as f32 + 0.5 - t_half) * src_per_tpl;
                let Some(rgb) = sample_rgba_bilinear(img, cx + dx, cy + dy) else {
                    ok = false;
                    break;
                };
                let prom = warm_gold_prominence(rgb);
                patch[row + px] = prom;
                sum += prom;
            }
            if !ok {
                break;
            }
        }
        if !ok {
            continue;
        }
        let mean = sum / patch.len() as f32;
        let mut var = 0.0f32;
        for v in patch.iter_mut() {
            *v -= mean;
            var += *v * *v;
        }
        if var < 100.0 {
            continue;
        }
        let inv_norm = 1.0 / var.sqrt();

        let n_ang = bank.templates.len();
        let eval_tpl = |ti: usize| -> f32 {
            dot_f32_fast(patch, &bank.templates[ti][..n_pix]) * inv_norm
        };

        // Two-pass coarse-to-fine angle search: 15° coarse sweep (24 templates) -> ±10° fine refine
        // around top-2 peaks (~30 dot products total instead of 72 = 2.4x faster, identical precision).
        let mut top1 = (-2.0f32, 0usize);
        let mut top2 = (-2.0f32, 0usize);
        for ti in (0..n_ang).step_by(3) {
            let z = eval_tpl(ti);
            if z > top1.0 {
                top2 = top1;
                top1 = (z, ti);
            } else if z > top2.0 {
                top2 = (z, ti);
            }
        }

        let mut best_ti = top1.1;
        let mut span_best = top1.0;
        let mut scored = [f32::NEG_INFINITY; 72];
        scored[top1.1] = top1.0;
        scored[top2.1] = top2.0;

        for &(_, center_ti) in &[top1, top2] {
            for off in -2i32..=2 {
                let ti = (center_ti as i32 + off).rem_euclid(n_ang as i32) as usize;
                let z = if scored[ti] > -10.0 {
                    scored[ti]
                } else {
                    let v = eval_tpl(ti);
                    scored[ti] = v;
                    v
                };
                if z > span_best {
                    span_best = z;
                    best_ti = ti;
                }
            }
        }

        if span_best > best_zncc {
            best_zncc = span_best;
            let prev_ti = (best_ti + n_ang - 1) % n_ang;
            let next_ti = (best_ti + 1) % n_ang;
            let zp = if scored[prev_ti] > -10.0 {
                scored[prev_ti]
            } else {
                eval_tpl(prev_ti)
            };
            let zn = if scored[next_ti] > -10.0 {
                scored[next_ti]
            } else {
                eval_tpl(next_ti)
            };
            let sub = parabolic_subpixel(zp, span_best, zn);
            best_deg = (bank.angles_deg[best_ti] + sub * 5.0).rem_euclid(360.0);
        }
        // Confident canonical-scale lock: skip redundant +/-12% scale scans on steady 8 Hz frames
        if span_idx == 0 && best_zncc >= 0.72 {
            break;
        }
    }

    if best_zncc > 0.0 {
        Some((best_zncc, best_deg))
    } else {
        None
    }
}

/// Detects the warm-cream/gold player chevron (`➤`) on an open in-game `M` big map screenshot.
/// Rejects district text labels and dark plaques, and verifies via 2D rotated V-chevron template ZNCC.
/// Returns `None` cleanly when the player arrow is panned off-screen.
pub fn detect_player_chevron_on_viewport(screenshot_rgba: &RgbaImage) -> Option<(f32, f32, f32)> {
    let w = screenshot_rgba.width() as i32;
    let h = screenshot_rgba.height() as i32;
    if w < 320 || h < 200 {
        return None;
    }

    let s_ui = (h as f32 / 1080.0).clamp(0.5, 3.0);
    let x0 = (w as f32 * 0.06).round() as i32;
    let x1 = (w as f32 * 0.93).round() as i32;
    let y0 = (h as f32 * 0.12).round() as i32;
    let y1 = (h as f32 * 0.93).round() as i32;
    let roi_w = (x1 - x0) as usize;
    let roi_h = (y1 - y0) as usize;
    if roi_w < 64 || roi_h < 64 {
        return None;
    }

    let raw = screenshot_rgba.as_raw();
    let stride = w as usize * 4;
    let mut mask = vec![false; roi_w * roi_h];

    for ry in 0..roi_h {
        let row = (y0 as usize + ry) * stride;
        for rx in 0..roi_w {
            let off = row + (x0 as usize + rx) * 4;
            let r = raw[off] as i32;
            let g = raw[off + 1] as i32;
            let b = raw[off + 2] as i32;
            if r >= 235 && g >= 222 && b >= 145 && b <= 218 && (r - b) >= 35 && (g - b) >= 22 {
                mask[ry * roi_w + rx] = true;
            }
        }
    }

    // Bridge 2px gap between the V-chevron and inner tail diamond so they form one connected blob
    let bridged = dilate_mask_square(&mask, roi_w, roi_h, (2.0 * s_ui).round().clamp(1.0, 4.0) as usize);
    let mut visited = vec![false; roi_w * roi_h];
    let mut queue: Vec<usize> = Vec::with_capacity(512);

    let area_min = ((42.0 * s_ui * s_ui) as usize).max(16);
    let area_max = ((420.0 * s_ui * s_ui) as usize).max(160);
    let span_min = (12.0 * s_ui).max(7.0);
    let span_max = (46.0 * s_ui).max(24.0);

    let mut candidates: Vec<(f32, f32)> = Vec::new();

    for start in 0..(roi_w * roi_h) {
        if !bridged[start] || visited[start] {
            continue;
        }
        visited[start] = true;
        queue.clear();
        queue.push(start);
        let mut head = 0usize;

        let mut core_cnt = 0usize;
        let (mut sum_x, mut sum_y) = (0.0f32, 0.0f32);
        let (mut min_x, mut max_x, mut min_y, mut max_y) = (usize::MAX, 0usize, usize::MAX, 0usize);

        while head < queue.len() {
            let cur = queue[head];
            head += 1;
            let cy = cur / roi_w;
            let cx = cur % roi_w;
            if mask[cur] {
                core_cnt += 1;
                sum_x += cx as f32;
                sum_y += cy as f32;
                min_x = min_x.min(cx);
                max_x = max_x.max(cx);
                min_y = min_y.min(cy);
                max_y = max_y.max(cy);
            }
            if cx > 0 && bridged[cur - 1] && !visited[cur - 1] {
                visited[cur - 1] = true;
                queue.push(cur - 1);
            }
            if cx + 1 < roi_w && bridged[cur + 1] && !visited[cur + 1] {
                visited[cur + 1] = true;
                queue.push(cur + 1);
            }
            if cy > 0 && bridged[cur - roi_w] && !visited[cur - roi_w] {
                visited[cur - roi_w] = true;
                queue.push(cur - roi_w);
            }
            if cy + 1 < roi_h && bridged[cur + roi_w] && !visited[cur + roi_w] {
                visited[cur + roi_w] = true;
                queue.push(cur + roi_w);
            }
        }

        if core_cnt < area_min || core_cnt > area_max {
            continue;
        }
        let bw = (max_x - min_x + 1) as f32;
        let bh = (max_y - min_y + 1) as f32;
        if bw < span_min || bw > span_max || bh < span_min || bh > span_max {
            continue;
        }
        let aspect = bw.max(bh) / bw.min(bh).max(1.0);
        if aspect > 1.75 {
            continue;
        }

        let rcx = sum_x / core_cnt as f32;
        let rcy = sum_y / core_cnt as f32;

        // Horizontal text-row rejection (e.g. "斜角诊所", "教堂南区", "时尚步行街")
        let mut left_gold = 0usize;
        let mut right_gold = 0usize;
        let band_y0 = (rcy - 12.0 * s_ui).max(0.0) as usize;
        let band_y1 = (rcy + 12.0 * s_ui).min((roi_h - 1) as f32) as usize;
        let lx0 = (rcx - 58.0 * s_ui).max(0.0) as usize;
        let lx1 = (rcx - 18.0 * s_ui).max(0.0) as usize;
        let rx0 = (rcx + 18.0 * s_ui).min((roi_w - 1) as f32) as usize;
        let rx1 = (rcx + 58.0 * s_ui).min((roi_w - 1) as f32) as usize;
        for yy in band_y0..=band_y1 {
            let rbase = yy * roi_w;
            for xx in lx0..lx1 {
                if mask[rbase + xx] {
                    left_gold += 1;
                }
            }
            for xx in rx0..=rx1 {
                if mask[rbase + xx] {
                    right_gold += 1;
                }
            }
        }
        let text_thresh = ((14.0 * s_ui * s_ui) as usize).max(6);
        if left_gold >= text_thresh || right_gold >= text_thresh {
            continue;
        }

        let scx = x0 as f32 + rcx;
        let scy = y0 as f32 + rcy;

        // Dark-pill district plaque rejection
        let mut dark_ring = 0usize;
        let mut ring_total = 0usize;
        let ring_r = 18.0 * s_ui;
        for k in 0..16 {
            let a = (k as f32) * TAU / 16.0;
            if let Some(lv) =
                sample_rgba_luma_bilinear(screenshot_rgba, scx + a.cos() * ring_r, scy + a.sin() * ring_r)
            {
                ring_total += 1;
                if lv < 42.0 {
                    dark_ring += 1;
                }
            }
        }
        if ring_total >= 10 && dark_ring * 100 >= ring_total * 62 {
            continue;
        }

        candidates.push((scx, scy));
    }

    if candidates.is_empty() {
        return None;
    }

    // Verify each compact non-text candidate with 2D rotated V-chevron template ZNCC on pure warm-gold prominence
    let mut best_score = -1.0f32;
    let mut second_score = -1.0f32;
    let mut best_pose: Option<(f32, f32, f32)> = None;
    let spans = [
        24.0 * s_ui,
        29.0 * s_ui,
        35.0 * s_ui,
        41.0 * s_ui,
        47.0 * s_ui,
    ];

    for &(scx, scy) in &candidates {
        let Some((cand_best, cand_deg)) =
            score_chevron_template_at(screenshot_rgba, scx, scy, &spans)
        else {
            continue;
        };

        if cand_best > best_score {
            second_score = best_score;
            best_score = cand_best;
            best_pose = Some((scx, scy, cand_deg));
        } else if cand_best > second_score {
            second_score = cand_best;
        }
    }

    if best_score >= 0.56 && (second_score < 0.50 || best_score - second_score >= 0.06) {
        best_pose
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Luma, Rgba};

    fn generate_procedural_city_map(w: u32, h: u32) -> GrayImage {
        let mut img = GrayImage::from_pixel(w, h, Luma([22]));
        let mut seed: u64 = 0xDEAD_BEEF_9988_7766;

        for _ in 0..560 {
            let bw = 24 + (splitmix64(&mut seed) % 110) as u32;
            let bh = 20 + (splitmix64(&mut seed) % 95) as u32;
            let x0 = (splitmix64(&mut seed) % (w - bw - 10) as u64) as u32 + 5;
            let y0 = (splitmix64(&mut seed) % (h - bh - 10) as u64) as u32 + 5;
            let tone = (55 + (splitmix64(&mut seed) % 150)) as u8;
            let border = tone.saturating_add(40);
            for y in y0..(y0 + bh) {
                for x in x0..(x0 + bw) {
                    let is_edge = x == x0 || x == x0 + bw - 1 || y == y0 || y == y0 + bh - 1;
                    img.put_pixel(x, y, Luma([if is_edge { border } else { tone }]));
                }
            }
        }
        img
    }

    fn simulate_rotated_minimap(
        base: &GrayImage,
        center_x: f32,
        center_y: f32,
        map_px_per_mm_px: f32,
        heading_deg: f32,
        mm_size: u32,
    ) -> GrayImage {
        let mut out = GrayImage::from_pixel(mm_size, mm_size, Luma([15]));
        let half = mm_size as f32 * 0.5;
        let rad = heading_deg.to_radians();
        let cos_a = rad.cos();
        let sin_a = rad.sin();
        let r_max = half * 0.46 * 2.0;

        for y in 0..mm_size {
            let dy = y as f32 - half;
            for x in 0..mm_size {
                let dx = x as f32 - half;
                let dist = dx.hypot(dy);
                if dist > r_max {
                    continue;
                }
                if dist < mm_size as f32 * 0.08 {
                    // Simulated bright player arrow icon at center
                    out.put_pixel(x, y, Luma([245]));
                    continue;
                }
                let mx = center_x + map_px_per_mm_px * (dx * cos_a - dy * sin_a);
                let my = center_y + map_px_per_mm_px * (dx * sin_a + dy * cos_a);
                if let Some(v) = sample_gray_bilinear(base, mx, my) {
                    out.put_pixel(x, y, Luma([v.round().clamp(0.0, 255.0) as u8]));
                }
            }
        }
        out
    }

    /// Simulates a realistic 1080p-scale Silver Palace RGB circular HUD minimap crop (`224x224`)
    /// with metallic bronze bezel, 4 dark obsidian N/E/S/W compass medallions at `map_rot_deg`,
    /// and a centered warm-gold V-chevron arrow pointing at `world_heading_deg`.
    fn simulate_realistic_hud_minimap_rgba(
        base: &GrayImage,
        map_x: f32,
        map_y: f32,
        map_rot_deg: f32,
        world_heading_deg: f32,
        r_inner: f32,
    ) -> RgbaImage {
        let side = (r_inner * 2.88).ceil() as u32;
        let mut img = RgbaImage::from_pixel(side, side, Rgba([62, 74, 52, 255]));
        let cx = side as f32 * 0.5;
        let cy = side as f32 * 0.5;

        let map_px_per_hud = (CANONICAL_MAP_PX_PER_HUD_PX * CANONICAL_HUD_R_INNER) / r_inner;
        let theta = (-map_rot_deg).to_radians();
        let (ct, st) = (theta.cos(), theta.sin());

        let arrow_screen_deg = (world_heading_deg + map_rot_deg).rem_euclid(360.0);
        let arad = arrow_screen_deg.to_radians();
        let (ca, sa) = (arad.cos(), arad.sin());
        let arrow_s = r_inner / 80.0;

        for y in 0..side {
            let dy = y as f32 + 0.5 - cy;
            for x in 0..side {
                let dx = x as f32 + 0.5 - cx;
                let dist = dx.hypot(dy);
                if dist <= r_inner * 0.98 {
                    let mx = map_x + map_px_per_hud * (dx * ct - dy * st);
                    let my = map_y + map_px_per_hud * (dx * st + dy * ct);
                    let v = sample_gray_bilinear(base, mx, my)
                        .unwrap_or(40.0)
                        .round()
                        .clamp(0.0, 255.0) as u8;
                    img.put_pixel(x, y, Rgba([v, v, v.saturating_sub(4), 255]));
                } else if dist <= r_inner * 1.07 {
                    // Metallic bronze circular bezel
                    let v = if dist < r_inner * 1.02 { 172 } else { 142 };
                    img.put_pixel(x, y, Rgba([v, v.saturating_sub(8), v.saturating_sub(26), 255]));
                } else if dist <= r_inner * 1.11 {
                    // Outer dark shadow groove
                    img.put_pixel(x, y, Rgba([34, 34, 30, 255]));
                }

                // Draw 4 dark obsidian compass medallions at map_rot_deg + k*90°
                for k in 0..4 {
                    let c_rad = (map_rot_deg + k as f32 * 90.0 - 90.0).to_radians();
                    let bx = cx + c_rad.cos() * (r_inner * 1.03);
                    let by = cy + c_rad.sin() * (r_inner * 1.03);
                    if (x as f32 + 0.5 - bx).hypot(y as f32 + 0.5 - by) <= r_inner * 0.10 {
                        img.put_pixel(x, y, Rgba([22, 22, 20, 255]));
                    }
                }

                // Draw warm-gold centered player chevron arrow
                let ux = (dx * ca + dy * sa) / arrow_s;
                let uy = (-dx * sa + dy * ca) / arrow_s;
                let in_v = uy >= -13.5
                    && uy <= 8.5
                    && ux.abs() <= (uy + 13.5) * 0.52
                    && ux.abs() >= ((uy + 4.5).max(0.0)) * 0.56;
                let in_tail = (ux.abs() / 4.2 + (uy - 4.0).abs() / 4.6) <= 1.0;
                if in_v || in_tail {
                    img.put_pixel(x, y, Rgba([248, 237, 190, 255]));
                }
            }
        }
        img
    }

    #[test]
    fn pixel_rect_converts_to_leaflet_crs_simple_bounds() {
        let b = pixel_rect_to_leaflet_bounds(1000.0, 500.0, 2600.0, 1400.0, 6144, 4096);
        assert!((b[0][0] - (4096.0 - 1400.0)).abs() < 1e-6);
        assert!((b[0][1] - 1000.0).abs() < 1e-6);
        assert!((b[1][0] - (4096.0 - 500.0)).abs() < 1e-6);
        assert!((b[1][1] - 2600.0).abs() < 1e-6);
    }

    #[test]
    fn rotated_minimap_matches_accurately_across_0_to_360_degrees() {
        let base = generate_procedural_city_map(1800, 1200);
        let idx = MapFeatureIndex::build_from_gray_for_test(&base);

        for &angle in &[0.0f32, 35.0, 118.0, 245.0] {
            let mm = simulate_rotated_minimap(&base, 920.0, 610.0, 1.15, angle, 280);
            let res = idx.match_minimap(&mm, None);
            assert!(
                res.matched,
                "Minimap failed to match at heading {} deg: {:?}",
                angle, res
            );
            let [px, py] = res.map_pixel.unwrap();
            let err = (px - 920.0).hypot(py - 610.0);
            let ang_diff = ((res.heading_deg - angle + 540.0).rem_euclid(360.0) - 180.0).abs();
            println!(
                "Rotated minimap [{} deg] -> inliers={}, err={:.2}px, heading={:.1} (diff={:.1} deg), time={}ms",
                angle, res.inliers, err, res.heading_deg, ang_diff, res.elapsed_ms
            );
            assert!(err < 5.0, "Position error {:.2}px too large at {} deg", err, angle);
            assert!(ang_diff < 8.0, "Heading diff {:.1} deg too large", ang_diff);
        }
    }

    #[test]
    fn hud_dense_zncc_matches_north_up_and_rotated_real_scale_fast() {
        let base = generate_procedural_city_map(2400, 1600);
        let idx = MapFeatureIndex::build_from_gray_for_test(&base);

        for &(map_rot, world_hdg) in &[(0.0f32, 132.0f32), (37.0, 215.0), (142.0, 18.0), (268.0, 95.0)] {
            let crop = simulate_realistic_hud_minimap_rgba(&base, 1180.0, 810.0, map_rot, world_hdg, 77.0);
            let half = crop.width() as f32 * 0.5;
            let patch = extract_hud_minimap_patch(&crop, half, half, 77.0)
                .expect("simulated realistic HUD minimap should pass gate");

            let g_res = idx.match_hud_minimap(&patch, None, map_rot == 0.0);
            assert!(
                g_res.matched,
                "HUD global match failed at map_rot={} world_hdg={}: {:?}",
                map_rot, world_hdg, g_res
            );
            let [gx, gy] = g_res.map_pixel.unwrap();
            let g_err = (gx - 1180.0).hypot(gy - 810.0);
            let h_diff = angle_diff_deg(g_res.heading_deg, world_hdg);
            println!(
                "HUD Global [rot={}, hdg={}] -> conf={:.3}, err={:.2}px, hdg={:.1} (diff={:.1} deg), time={}ms",
                map_rot, world_hdg, g_res.confidence, g_err, g_res.heading_deg, h_diff, g_res.elapsed_ms
            );
            assert!(g_err < 2.5, "Global position error {:.2}px too large", g_err);
            assert!(h_diff < 8.0, "World heading diff {:.1} deg too large", h_diff);

            // Verify fast local tracking (< 2ms) with shifted position
            let crop2 = simulate_realistic_hud_minimap_rgba(&base, 1189.4, 814.7, map_rot, world_hdg, 77.0);
            let patch2 = extract_hud_minimap_patch(&crop2, half, half, 77.0).unwrap();
            let hint = MinimapHint {
                target_kind: "surface".to_string(),
                scene_id: None,
                floor_id: None,
                map_x: gx,
                map_y: gy,
                scale_map_per_screen: g_res.scale_map_per_screen.unwrap_or(CANONICAL_MAP_PX_PER_HUD_PX),
                heading_rad: g_res.heading_deg.to_radians(),
                map_rot_deg: g_res.map_rot_deg,
                roi_center: None,
            };
            let t_loc = Instant::now();
            let l_res = idx.match_hud_minimap(&patch2, Some(&hint), map_rot == 0.0);
            let loc_ms = t_loc.elapsed().as_secs_f64() * 1000.0;
            assert!(l_res.matched, "Local HUD tracking failed");
            let [lx, ly] = l_res.map_pixel.unwrap();
            let l_err = (lx - 1189.4).hypot(ly - 814.7);
            println!(
                "HUD Local  [rot={}] -> conf={:.3}, err={:.2}px, latency={:.2}ms",
                map_rot, l_res.confidence, l_err, loc_ms
            );
            assert!(l_err < 2.0, "Local error {:.2}px too large", l_err);
        }
    }

    #[test]
    fn flat_loading_screen_minimap_is_detected_as_occluded() {
        let base = generate_procedural_city_map(1200, 900);
        let idx = MapFeatureIndex::build_from_gray_for_test(&base);
        let black = GrayImage::from_pixel(260, 260, Luma([12]));
        let res = idx.match_minimap(&black, None);
        assert!(!res.matched);
        assert!(res.occluded);
    }

    #[test]
    fn central_toroid_b1_hud_replay() {
        use crate::screen_capture::{compute_minimap_roi_spec, ScreenRect};
        let Some(path) = std::env::var_os("SP_TEST_B1_IMG") else { return };
        let app_dir = std::path::PathBuf::from(std::env::var_os("APPDATA").unwrap())
            .join("com.silverpalace.mapcompanion");
        let pack = crate::pack_loader::parse_pack_from_dir(&app_dir.join("pack-cache")).unwrap();
        let index = MapFeatureIndex::load_or_build(&pack, &app_dir.join("feature_index_v3.bin")).unwrap();
        let shot = image::open(path).unwrap().to_rgba8();
        let spec = compute_minimap_roi_spec(ScreenRect { x: 0, y: 0, w: shot.width(), h: shot.height() });
        let r = spec.capture_rect;
        let crop = image::imageops::crop_imm(&shot, r.x as u32, r.y as u32, r.w, r.h).to_image();
        let patch = extract_hud_minimap_patch(&crop, spec.nominal_cx_local, spec.nominal_cy_local, spec.nominal_r_inner).unwrap();
        let result = index.match_hud_minimap(&patch, None, false);
        let safe = pack.marker_by_id("SF1201").unwrap().indoor.as_ref().unwrap();
        assert_eq!(result.floor_id.as_ref(), Some(&safe.f), "{result:?}");
        let [mx, my] = result.map_pixel.unwrap();
        assert!((mx - safe.x).hypot(my - safe.y) < 10.0);
        for t in &index.targets {
            if t.scene_id.as_ref() != Some(&safe.s) { continue; }
            let hint = MinimapHint {
                target_kind: "indoor".into(),
                scene_id: t.scene_id.clone(),
                floor_id: t.floor_id.clone(),
                map_x: mx,
                map_y: my,
                scale_map_per_screen: result.scale_map_per_screen.unwrap(),
                heading_rad: 0.0,
                map_rot_deg: result.map_rot_deg,
                roi_center: None,
            };
            let local = index.match_hud_minimap(&patch, Some(&hint), true);
            assert_eq!(local.floor_id.as_ref(), Some(&safe.f), "hint: {:?}", t.floor_id);
        }
    }

    #[test]
    fn real_user_screenshots_verify_hud_gate_minimap_lock_and_mmap_chevron() {
        use crate::screen_capture::{compute_minimap_roi_spec, ScreenRect};

        let (Some(hud_path), Some(mmap_path), Some(overlay_path)) = (
            std::env::var_os("SP_TEST_HUD_IMG").map(std::path::PathBuf::from),
            std::env::var_os("SP_TEST_MMAP_IMG").map(std::path::PathBuf::from),
            std::env::var_os("SP_TEST_OVERLAY_IMG").map(std::path::PathBuf::from),
        ) else {
            println!("Skipping local real-screenshot verification (SP_TEST_* env vars not set)");
            return;
        };
        let Some(appdata) = std::env::var_os("APPDATA").map(std::path::PathBuf::from) else {
            println!("Skipping local real-screenshot verification (APPDATA not set)");
            return;
        };
        let app_dir = appdata.join("com.silverpalace.mapcompanion");
        let pack_dir = app_dir.join("pack-cache");
        let cache_file = app_dir.join("feature_index_v3.bin");

        if !hud_path.is_file() || !mmap_path.is_file() || !overlay_path.is_file() || !pack_dir.join("data.js").is_file() {
            println!("Skipping local real-screenshot verification (fixture files not present)");
            return;
        }

        let pack = crate::pack_loader::parse_pack_from_dir(&pack_dir).expect("parse cached pack");
        let index = MapFeatureIndex::load_or_build(&pack, &cache_file).expect("load vision index");

        // 1. Real 3D HUD screenshot (2000x1125): MUST pass gate, extract heading ~132°, and lock (4080, 992)
        let hud_img = image::open(hud_path).expect("open real HUD").to_rgba8();
        let hud_spec = compute_minimap_roi_spec(ScreenRect {
            x: 0,
            y: 0,
            w: hud_img.width(),
            h: hud_img.height(),
        });
        let hud_crop = image::imageops::crop_imm(
            &hud_img,
            hud_spec.capture_rect.x as u32,
            hud_spec.capture_rect.y as u32,
            hud_spec.capture_rect.w,
            hud_spec.capture_rect.h,
        )
        .to_image();
        let patch = extract_hud_minimap_patch(
            &hud_crop,
            hud_spec.nominal_cx_local,
            hud_spec.nominal_cy_local,
            hud_spec.nominal_r_inner,
        )
        .expect("Real 3D HUD minimap MUST pass gate");
        assert!(
            angle_diff_deg(patch.arrow_screen_deg, 132.1) < 10.0,
            "Unexpected HUD arrow heading: {:.1}",
            patch.arrow_screen_deg
        );
        let t_g = Instant::now();
        let g_res = index.match_hud_minimap(&patch, None, false);
        let g_ms = t_g.elapsed().as_secs_f64() * 1000.0;
        assert!(g_res.matched && g_res.target_kind == "surface", "Real HUD failed global lock: {:?}", g_res);
        let [mx, my] = g_res.map_pixel.unwrap();
        let err = (mx - 4080.0).hypot(my - 992.0);
        println!(
            "Real 3D HUD Global Lock -> ({:.1}, {:.1}) err={:.2}px, hdg={:.1} deg, conf={:.3}, time={:.2}ms",
            mx, my, err, g_res.heading_deg, g_res.confidence, g_ms
        );
        assert!(err < 8.0, "Real HUD matched wrong location ({:.1}, {:.1})", mx, my);

        // Local re-lock latency check on real 6144x4096 map
        let hint = MinimapHint {
            target_kind: "surface".to_string(),
            scene_id: None,
            floor_id: None,
            map_x: mx + 12.0,
            map_y: my - 9.0,
            scale_map_per_screen: g_res.scale_map_per_screen.unwrap_or(CANONICAL_MAP_PX_PER_HUD_PX),
            heading_rad: g_res.heading_deg.to_radians(),
            map_rot_deg: g_res.map_rot_deg,
            roi_center: None,
        };
        let t_l = Instant::now();
        let l_res = index.match_hud_minimap(&patch, Some(&hint), true);
        let l_ms = t_l.elapsed().as_secs_f64() * 1000.0;
        let [lmx, lmy] = l_res.map_pixel.expect("Real HUD local re-lock must succeed");
        println!(
            "Real 3D HUD Local Lock -> ({:.1}, {:.1}), conf={:.3}, latency={:.2}ms",
            lmx, lmy, l_res.confidence, l_ms
        );
        assert!((lmx - mx).hypot(lmy - my) < 2.5);
        assert!(l_ms < 2.0, "Local tracking latency {:.2}ms exceeded 2.0ms budget", l_ms);

        // 2. Real M big map screenshot (1920x1080): HUD gate MUST reject top-left, AND match_viewport_rgba MUST extract yellow player chevron!
        let mmap_img = image::open(mmap_path).expect("open real M-map").to_rgba8();
        let mmap_spec = compute_minimap_roi_spec(ScreenRect {
            x: 0,
            y: 0,
            w: mmap_img.width(),
            h: mmap_img.height(),
        });
        let mmap_tl_crop = image::imageops::crop_imm(
            &mmap_img,
            mmap_spec.capture_rect.x as u32,
            mmap_spec.capture_rect.y as u32,
            mmap_spec.capture_rect.w,
            mmap_spec.capture_rect.h,
        )
        .to_image();
        assert!(
            extract_hud_minimap_patch(
                &mmap_tl_crop,
                mmap_spec.nominal_cx_local,
                mmap_spec.nominal_cy_local,
                mmap_spec.nominal_r_inner,
            )
            .is_err(),
            "M big map top-left MUST be rejected by HUD minimap gate!"
        );

        let vp = index.match_viewport_rgba(&mmap_img);
        assert!(vp.matched && vp.target_kind == "surface");
        let p_px = vp.player_map_pixel.expect("M big map MUST extract yellow player chevron");
        let p_hdg = vp.player_heading_deg.expect("M big map MUST extract player heading");
        println!(
            "Real M-Map Viewport + Chevron Calibration -> map_pixel=({:.1}, {:.1}), latLng={:?}, heading={:.1} deg",
            p_px[0], p_px[1], vp.player_lat_lng, p_hdg
        );
        // Should sit near 斜角诊所 / 教堂南区 (4390..4520, 2100..2260), NOT 布客区 (~3500, 1500)!
        assert!(
            (4360.0..=4540.0).contains(&p_px[0]) && (2080.0..=2280.0).contains(&p_px[1]),
            "M-map calibrated player pixel ({:.1}, {:.1}) outside expected 教堂南区/斜角诊所 area",
            p_px[0], p_px[1]
        );

        // Off-screen negative test: mask out the player chevron on M-map -> MUST return None (zero hallucinations!)
        let mut mmap_no_arrow = mmap_img.clone();
        for y in 515..570 {
            for x in 930..990 {
                mmap_no_arrow.put_pixel(x, y, Rgba([82, 78, 72, 255]));
            }
        }
        assert!(
            detect_player_chevron_on_viewport(&mmap_no_arrow).is_none(),
            "M-map with player chevron off-screen MUST NOT hallucinate a player arrow from district text!"
        );

        // 3. Real companion overlay screenshot (1920x1080): HUD gate MUST reject!
        let ov_img = image::open(overlay_path).expect("open real overlay").to_rgba8();
        let ov_tl_crop = image::imageops::crop_imm(
            &ov_img,
            mmap_spec.capture_rect.x as u32,
            mmap_spec.capture_rect.y as u32,
            mmap_spec.capture_rect.w,
            mmap_spec.capture_rect.h,
        )
        .to_image();
        assert!(
            extract_hud_minimap_patch(
                &ov_tl_crop,
                mmap_spec.nominal_cx_local,
                mmap_spec.nominal_cy_local,
                mmap_spec.nominal_r_inner,
            )
            .is_err(),
            "Companion overlay MUST be rejected by HUD minimap gate!"
        );

        // Non-map 3D HUD gameplay screenshot must also be rejected by match_viewport_rgba
        let hud_vp = index.match_viewport_rgba(&hud_img);
        assert!(
            !hud_vp.matched,
            "3D HUD gameplay screenshot must NOT falsely match M-map viewport: {:?}",
            hud_vp
        );
    }

    #[test]
    fn gacha_curtain_screens_and_playable_bounds_reject_out_of_bounds_hallucinations() {
        use crate::screen_capture::{compute_minimap_roi_spec, ScreenRect};

        let spec = compute_minimap_roi_spec(ScreenRect {
            x: 0,
            y: 0,
            w: 1920,
            h: 1080,
        });
        let abs_cx = spec.capture_rect.x as f32 + spec.nominal_cx_local;
        let abs_cy = spec.capture_rect.y as f32 + spec.nominal_cy_local;
        let r = spec.nominal_r_inner;

        // Synthesize 3 adversarial "破幕" gacha summon screens:
        // (1) Velvet stage drapes + golden stardust cloud near minimap ROI
        let mut gacha_drapes = RgbaImage::new(1920, 1080);
        for y in 0..1080u32 {
            for x in 0..1920u32 {
                let fold = (x as f32 * 0.045).sin() * 48.0 + (y as f32 * 0.012).cos() * 22.0;
                let mut rv = (62.0 + fold).clamp(12.0, 220.0) as u8;
                let mut gv = (28.0 + fold * 0.55).clamp(10.0, 180.0) as u8;
                let mut bv = (44.0 + fold * 0.7).clamp(14.0, 195.0) as u8;
                let d = (x as f32 - abs_cx).hypot(y as f32 - abs_cy);
                if d < 12.0 {
                    // Round golden sparkle blob (NOT a V-chevron)
                    rv = 248;
                    gv = 232;
                    bv = 165;
                } else if (d - r * 1.03).abs() < 4.5 {
                    // Vivid neon gold flare ring (high chroma > 130)
                    rv = 255;
                    gv = 215;
                    bv = 40;
                }
                gacha_drapes.put_pixel(x, y, Rgba([rv, gv, bv, 255]));
            }
        }

        // (2) High-contrast theatrical gold-on-noir banner with asymmetric half-arc trim
        let mut gacha_banner = RgbaImage::new(1920, 1080);
        let mut seed = 0x517E_9AC4_1122_3344u64;
        for y in 0..1080u32 {
            for x in 0..1920u32 {
                let grid = if ((x / 32) + (y / 32)) % 2 == 0 { 42u8 } else { 155u8 };
                let mut px = [grid, (grid as f32 * 0.88) as u8, (grid as f32 * 0.65) as u8, 255u8];
                let dx = x as f32 - abs_cx;
                let dy = y as f32 - abs_cy;
                let d = dx.hypot(dy);
                if d < 10.0 && dx > -4.0 {
                    px = [245, 228, 160, 255];
                } else if dx > 0.0 && (d - r * 1.03).abs() < 3.5 {
                    // Half-circle ornamental frame only on right side (fails 4-quadrant check)
                    px = [195, 185, 160, 255];
                }
                gacha_banner.put_pixel(x, y, Rgba(px));
            }
        }
        // Scatter geometric gold motifs to stress sparse ORB false matches
        for _ in 0..120 {
            let bx = (splitmix64(&mut seed) % 1800) as u32 + 60;
            let by = (splitmix64(&mut seed) % 960) as u32 + 60;
            for dy in 0..24u32 {
                for dx in 0..24u32 {
                    if dx == 0 || dy == 0 || dx == 23 || dy == 23 || dx == dy {
                        gacha_banner.put_pixel(bx + dx, by + dy, Rgba([242, 226, 168, 255]));
                    }
                }
            }
        }

        for (name, screen) in [("gacha_drapes", &gacha_drapes), ("gacha_banner", &gacha_banner)] {
            let crop = image::imageops::crop_imm(
                screen,
                spec.capture_rect.x as u32,
                spec.capture_rect.y as u32,
                spec.capture_rect.w,
                spec.capture_rect.h,
            )
            .to_image();
            let gate = extract_hud_minimap_patch(
                &crop,
                spec.nominal_cx_local,
                spec.nominal_cy_local,
                spec.nominal_r_inner,
            );
            assert!(
                gate.is_err(),
                "Synthetic {} screen MUST be rejected by HUD minimap gate!",
                name
            );
        }

        let Some(appdata) = std::env::var_os("APPDATA").map(std::path::PathBuf::from) else {
            println!("Skipping real pack playable-bounds check (APPDATA not set)");
            return;
        };
        let app_dir = appdata.join("com.silverpalace.mapcompanion");
        let pack_dir = app_dir.join("pack-cache");
        let cache_file = app_dir.join("feature_index_v3.bin");
        if !pack_dir.join("data.js").is_file() {
            println!("Skipping real pack playable-bounds check (pack-cache not present)");
            return;
        }
        let pack = crate::pack_loader::parse_pack_from_dir(&pack_dir).expect("parse cached pack");
        let index = MapFeatureIndex::load_or_build(&pack, &cache_file).expect("load vision index");

        for (name, screen) in [("gacha_drapes", &gacha_drapes), ("gacha_banner", &gacha_banner)] {
            let vp = index.match_viewport_rgba(screen);
            assert!(
                !vp.matched,
                "Synthetic {} screen MUST be rejected by match_viewport_rgba: {:?}",
                name,
                vp
            );
        }

        // Verify 100% of all 1,629 real markers + 12 sewer entries are accepted as playable
        let mut surface_ok = 0usize;
        let mut indoor_ok = 0usize;
        for m in &pack.markers {
            if let Some(ind) = &m.indoor {
                assert!(
                    index.is_playable_point("indoor", Some(&ind.s), Some(&ind.f), ind.x, ind.y),
                    "Real indoor marker {} ({}:{} @ {:.1},{:.1}) falsely rejected by playable bounds!",
                    m.id, ind.s, ind.f, ind.x, ind.y
                );
                indoor_ok += 1;
            } else {
                let mx = m.pos[1];
                let my = pack.map_height as f64 - m.pos[0];
                assert!(
                    index.is_playable_point("surface", None, None, mx, my),
                    "Real surface marker {} ({:.1},{:.1}) falsely rejected by playable bounds!",
                    m.id, mx, my
                );
                surface_ok += 1;
            }
        }
        for sc in &pack.indoor.scenes {
            for ent in &sc.entries {
                let mx = ent.pos[1];
                let my = pack.map_height as f64 - ent.pos[0];
                assert!(
                    index.is_playable_point("surface", None, None, mx, my),
                    "Real sewer entry {} falsely rejected!",
                    ent.id
                );
            }
        }

        // Verify unplayable map void coordinates are strictly rejected
        for &(ox, oy) in &[(100.0, 100.0), (600.0, 2000.0), (500.0, 3850.0), (3200.0, 3980.0), (-50.0, 1000.0)] {
            assert!(
                !index.is_playable_point("surface", None, None, ox, oy),
                "Unplayable surface void ({}, {}) should be rejected!",
                ox, oy
            );
        }
        assert!(
            !index.is_playable_point("indoor", Some("current_indoor_116"), Some("floor_11601"), 20.0, 20.0),
            "Indoor top-left void should be rejected"
        );
        assert!(
            !index.is_playable_point("indoor", Some("current_indoor_118"), Some("floor_11801"), 40.0, 100.0),
            "Indoor floor_11801 void should be rejected"
        );
        println!(
            "Playable bounds & gacha rejection PASSED: {}/{} real markers accepted (surface={}, indoor={}), void & gacha screens 100% rejected.",
            surface_ok + indoor_ok,
            pack.markers.len(),
            surface_ok,
            indoor_ok
        );
    }

    #[test]
    fn wide_crop_auto_detect_locates_ultrawide_shifted_minimap() {
        // Simulate a 3440x1440 (21:9) game client where the minimap sits in a pillarboxed 16:9
        // safe zone at (cx=695, cy=190, r=102) — far outside the default 16:9 search window!
        let wide_w = 1200u32;
        let wide_h = 520u32;
        let mut img = RgbaImage::from_pixel(wide_w, wide_h, image::Rgba([28, 34, 42, 255]));
        let cx = 695.0f32;
        let cy = 190.0f32;
        let r_inner = 102.0f32;

        // Paint textured minimap interior + metallic circular bezel + outer shadow groove
        for y in 0..wide_h {
            for x in 0..wide_w {
                let dx = x as f32 - cx;
                let dy = y as f32 - cy;
                let dist = dx.hypot(dy);
                if dist < r_inner * 0.96 {
                    // Street grid texture inside minimap
                    let grid = if ((x / 12) + (y / 12)) % 2 == 0 { 92 } else { 52 };
                    let road = if (dx.abs() < 6.0) || (dy.abs() < 6.0) { 145 } else { grid };
                    img.put_pixel(x, y, image::Rgba([road, road, road.saturating_add(8), 255]));
                } else if (r_inner * 0.98..=r_inner * 1.07).contains(&dist) {
                    // Metallic bronze-silver circular rim
                    img.put_pixel(x, y, image::Rgba([196, 184, 154, 255]));
                } else if (r_inner * 1.07..=r_inner * 1.13).contains(&dist) {
                    // Dark outer drop shadow groove
                    img.put_pixel(x, y, image::Rgba([16, 18, 22, 255]));
                }
            }
        }

        // Paint a crisp warm-gold V-chevron facing North at (cx, cy) using the exact template geometry
        let half_span = r_inner * 0.21;
        for dy in -(half_span as i32 + 2)..=(half_span as i32 + 2) {
            for dx in -(half_span as i32 + 2)..=(half_span as i32 + 2) {
                let u = dx as f32 / half_span;
                let v = -dy as f32 / half_span; // +v = North
                let in_body = v <= 0.92 - 1.25 * u.abs() && v >= -0.25 - 0.55 * u.abs();
                let in_notch = v < -0.05 && u.abs() < 0.30 * (1.0 - ((-v - 0.05) / 0.5).clamp(0.0, 1.0));
                if in_body && !in_notch {
                    let px = (cx + dx as f32).round() as u32;
                    let py = (cy + dy as f32).round() as u32;
                    if px < wide_w && py < wide_h {
                        img.put_pixel(px, py, image::Rgba([244, 218, 134, 255]));
                    }
                }
            }
        }

        // Add 220 golden sunlit distractor clusters along top rows to verify high-clutter scenes
        // never starve the real minimap chevron!
        for i in 0..220u32 {
            let gx = 10 + (i % 44) * 26;
            let gy = 8 + (i / 44) * 16;
            if (gx as f32 - cx).hypot(gy as f32 - cy) > r_inner * 1.35 {
                for dy in 0..4u32 {
                    for dx in 0..4u32 {
                        if gx + dx < wide_w && gy + dy < wide_h {
                            img.put_pixel(gx + dx, gy + dy, image::Rgba([240, 212, 130, 255]));
                        }
                    }
                }
            }
        }

        let det = auto_detect_minimap_in_wide_crop(&img, 0, 0, 0, 0, 3440, 1440)
            .expect("auto_detect_minimap_in_wide_crop should locate 21:9 shifted minimap");
        assert!(
            (det.cx_client - cx).abs() <= 6.0 && (det.cy_client - cy).abs() <= 6.0,
            "detected center ({:.1}, {:.1}) too far from ({:.1}, {:.1})",
            det.cx_client, det.cy_client, cx, cy
        );
        assert!(
            (det.r_inner - r_inner).abs() <= 10.0,
            "detected r={:.1} too far from {:.1}",
            det.r_inner, r_inner
        );
        assert!(det.patch.is_some(), "expected full valid patch");
    }

    #[test]
    fn perf_fast_resize_zncc_unroll_and_hud_extract_benchmark() {
        // 1. Verify resize_gray_triangle_fast accuracy & speedup vs image::imageops::resize
        let src_w = 2048u32;
        let src_h = 1365u32;
        let mut src_raw = vec![0u8; (src_w * src_h) as usize];
        for y in 0..src_h {
            let row = (y * src_w) as usize;
            for x in 0..src_w {
                src_raw[row + x as usize] =
                    (((x * 7 + y * 13) ^ ((x >> 3) * 29 + (y >> 3) * 41)) & 0xFF) as u8;
            }
        }
        let src_img = GrayImage::from_raw(src_w, src_h, src_raw).expect("src gray");
        let dst_w = 768u32;
        let dst_h = 512u32;

        let t_ref = Instant::now();
        let ref_img = image::imageops::resize(&src_img, dst_w, dst_h, FilterType::Triangle);
        let ref_ms = t_ref.elapsed().as_secs_f64() * 1000.0;

        let t_fast = Instant::now();
        let fast_img = resize_gray_triangle_fast(&src_img, dst_w, dst_h);
        let fast_ms = t_fast.elapsed().as_secs_f64() * 1000.0;

        let mut max_interior_diff = 0u8;
        let mut sum_abs_diff = 0u64;
        for y in 0..dst_h {
            let row = (y * dst_w) as usize;
            let is_interior_y = y > 0 && y + 1 < dst_h;
            for x in 0..dst_w {
                let idx = row + x as usize;
                let d = ref_img.as_raw()[idx].abs_diff(fast_img.as_raw()[idx]);
                if is_interior_y && x > 0 && x + 1 < dst_w && d > max_interior_diff {
                    max_interior_diff = d;
                }
                sum_abs_diff += d as u64;
            }
        }
        let mean_abs_diff = sum_abs_diff as f64 / (dst_w as f64 * dst_h as f64);
        println!(
            "BENCH resize_gray_triangle_fast ({}x{}->{}x{}): fast={:.2}ms vs imageops={:.2}ms (speedup={:.2}x, mean_diff={:.3}, max_interior_diff={})",
            src_w,
            src_h,
            dst_w,
            dst_h,
            fast_ms,
            ref_ms,
            ref_ms / fast_ms.max(0.001),
            mean_abs_diff,
            max_interior_diff
        );
        assert!(
            max_interior_diff <= 2 && mean_abs_diff < 0.35,
            "Fast triangle resize drifted too far from reference: mean={:.3}, max_interior={}",
            mean_abs_diff,
            max_interior_diff
        );

        // 2. Verify 4-way unrolled eval_dense_zncc_core matches scalar reference to < 1e-5
        let map_w = 320usize;
        let map_h = 240usize;
        let mut gl = vec![[0u8; 2]; map_w * map_h];
        for y in 0..map_h {
            for x in 0..map_w {
                let g = (((x * 11 + y * 5) ^ (x * y / 17)) & 0xFF) as u8;
                let l = (((x * 3 + y * 19 + 47) ^ ((x >> 2) * 13)) & 0xFF) as u8;
                gl[y * map_w + x] = [g, l];
            }
        }
        let dense = DensePyramidMap {
            scale: 0.5,
            w: map_w as u32,
            h: map_h as u32,
            gl,
            center_mask: Vec::new(),
            has_mask: false,
            scan_coords_step2: Vec::new(),
        };
        let n_samples = 213usize; // non-multiple of 4 to exercise both unrolled and tail loops
        let mut offsets = Vec::with_capacity(n_samples);
        let mut dx_vec = Vec::with_capacity(n_samples);
        let mut dy_vec = Vec::with_capacity(n_samples);
        let mut qg = Vec::with_capacity(n_samples);
        let mut ql = Vec::with_capacity(n_samples);
        for i in 0..n_samples {
            let dx = (i as i32 % 21) - 10;
            let dy = (i as i32 / 21) - 5;
            offsets.push(dy as isize * map_w as isize + dx as isize);
            dx_vec.push(dx);
            dy_vec.push(dy);
            qg.push(((i * 17) % 100) as f32);
            ql.push(((i * 23) % 100) as f32);
        }
        let inv_n = 1.0 / n_samples as f32;
        let mean_qg: f32 = qg.iter().sum::<f32>() * inv_n;
        let mean_ql: f32 = ql.iter().sum::<f32>() * inv_n;
        for i in 0..n_samples {
            qg[i] -= mean_qg;
            ql[i] -= mean_ql;
        }
        let vg_q: f32 = qg.iter().map(|v| v * v).sum();
        let vl_q: f32 = ql.iter().map(|v| v * v).sum();
        let min_offset = *offsets.iter().min().unwrap_or(&0);
        let max_offset = *offsets.iter().max().unwrap_or(&0);
        let tbl = DenseSampleTable {
            offsets,
            dx: dx_vec,
            dy: dy_vec,
            qg,
            ql,
            inv_sqrt_vg: 1.0 / vg_q.sqrt(),
            inv_sqrt_vl: 1.0 / vl_q.sqrt(),
            margin_x: 12,
            margin_y: 7,
            min_offset,
            max_offset,
        };
        let cx_t = 160i32;
        let cy_t = 120i32;
        let (_u_comb, ug, ul) =
            eval_dense_zncc_core(&tbl, &dense, cx_t, cy_t).expect("unrolled zncc");
        // Benchmark 50,000 dense ZNCC evaluations (equivalent to full global search workload)
        let zncc_iters = 50_000usize;
        let t_zncc = Instant::now();
        let mut zncc_sink = 0.0f32;
        for i in 0..zncc_iters {
            let ox = 20 + (i as i32 % 280);
            let oy = 12 + ((i as i32 / 280) % 210);
            if let Some((c, _, _)) = eval_dense_zncc_core(&tbl, &dense, ox, oy) {
                zncc_sink += c;
            }
        }
        let zncc_ms = t_zncc.elapsed().as_secs_f64() * 1000.0;
        std::hint::black_box(zncc_sink);
        println!(
            "BENCH eval_dense_zncc_core ({} evals, n={}, avx2_fma={}): total={:.2}ms ({:.3} us/eval)",
            zncc_iters,
            n_samples,
            cpu_has_avx2_fma(),
            zncc_ms,
            (zncc_ms * 1000.0) / zncc_iters as f64
        );
        // Naive scalar reference
        let base_idx = (cy_t as usize * map_w + cx_t as usize) as isize;
        let mut sg = 0.0f32;
        let mut sgg = 0.0f32;
        let mut cg = 0.0f32;
        let mut sl = 0.0f32;
        let mut sll = 0.0f32;
        let mut cl = 0.0f32;
        for i in 0..n_samples {
            let px = dense.gl[(base_idx + tbl.offsets[i]) as usize];
            let mg = px[0] as f32;
            let ml = px[1] as f32;
            sg += mg;
            sgg += mg * mg;
            cg += tbl.qg[i] * mg;
            sl += ml;
            sll += ml * ml;
            cl += tbl.ql[i] * ml;
        }
        let vg = sgg - sg * sg * inv_n;
        let vl = sll - sl * sl * inv_n;
        let ref_g = cg * tbl.inv_sqrt_vg / vg.sqrt();
        let ref_l = cl * tbl.inv_sqrt_vl / vl.sqrt();
        assert!((ug - ref_g).abs() < 1e-5, "zg mismatch: {} vs {}", ug, ref_g);
        assert!((ul - ref_l).abs() < 1e-5, "zl mismatch: {} vs {}", ul, ref_l);

        // 3. Benchmark extract_hud_minimap_patch steady-state throughput (reusing TLS buffers)
        let crop_w = 256u32;
        let crop_h = 256u32;
        let cx = 128.0f32;
        let cy = 128.0f32;
        let r_inner = 76.8f32;
        let mut hud_img = RgbaImage::from_pixel(crop_w, crop_h, image::Rgba([26, 32, 40, 255]));
        for y in 0..crop_h {
            for x in 0..crop_w {
                let dx = x as f32 - cx;
                let dy = y as f32 - cy;
                let dist = dx.hypot(dy);
                if dist < r_inner * 0.96 {
                    let grid = if ((x / 10) + (y / 10)) % 2 == 0 { 96 } else { 54 };
                    let road = if dx.abs() < 5.0 || dy.abs() < 5.0 { 148 } else { grid };
                    hud_img.put_pixel(x, y, image::Rgba([road, road, road.saturating_add(8), 255]));
                } else if (r_inner * 0.98..=r_inner * 1.07).contains(&dist) {
                    hud_img.put_pixel(x, y, image::Rgba([196, 184, 154, 255]));
                } else if (r_inner * 1.07..=r_inner * 1.13).contains(&dist) {
                    hud_img.put_pixel(x, y, image::Rgba([16, 18, 22, 255]));
                }
            }
        }
        // Paint the exact analytical Silver Palace V-chevron + tail diamond facing North (0°)
        let px_per_tpl = (r_inner * 0.42) / 32.0;
        let rad_px = (12.5 * px_per_tpl).ceil() as i32;
        for dy in -rad_px..=rad_px {
            for dx in -rad_px..=rad_px {
                let ux = dx as f32 / px_per_tpl;
                let uy = dy as f32 / px_per_tpl;
                let in_outer_v = uy >= -10.5
                    && uy <= 6.8
                    && ux.abs() <= (uy + 10.5) * 0.54
                    && ux.abs() >= ((uy + 4.0).max(0.0)) * 0.56;
                let in_diamond = (ux.abs() / 3.9 + (uy - 3.6).abs() / 4.3) <= 1.0;
                if in_outer_v || in_diamond {
                    let px = (cx + dx as f32).round() as u32;
                    let py = (cy + dy as f32).round() as u32;
                    hud_img.put_pixel(px, py, image::Rgba([244, 218, 134, 255]));
                }
            }
        }
        // Warm up TLS scratch buffers
        let first_patch = extract_hud_minimap_patch(&hud_img, cx, cy, r_inner)
            .expect("synthetic HUD crop should pass gate");
        assert!(first_patch.arrow_screen_deg < 10.0 || first_patch.arrow_screen_deg > 350.0);

        let iters = 100usize;
        let t_hud = Instant::now();
        for _ in 0..iters {
            let p = extract_hud_minimap_patch(&hud_img, cx, cy, r_inner).expect("hud extract");
            std::hint::black_box(p.arrow_screen_deg);
        }
        let avg_hud_ms = t_hud.elapsed().as_secs_f64() * 1000.0 / iters as f64;
        println!(
            "BENCH extract_hud_minimap_patch ({}x{}, {} iters): avg={:.3} ms/frame",
            crop_w, crop_h, iters, avg_hud_ms
        );
        assert!(
            avg_hud_ms < 2.5,
            "extract_hud_minimap_patch too slow: {:.3} ms/frame",
            avg_hud_ms
        );
    }

    #[test]
    fn row_major_morph_and_smooth_match_brute_force_bit_exact() {
        let mut seed: u64 = 0x1234_5678_9ABC_DEF0;
        for &(w, h, r) in &[(1usize, 1usize, 2usize), (5, 5, 2), (17, 13, 3), (64, 48, 2), (160, 160, 3)] {
            let mut mask = vec![false; w * h];
            let mut luma = vec![0u8; w * h];
            for i in 0..(w * h) {
                let rnd = splitmix64(&mut seed);
                mask[i] = (rnd & 3) != 0; // ~75% true so erosion has rich interior + boundaries
                luma[i] = (rnd >> 8) as u8;
            }

            let fast_dil = dilate_mask_square(&mask, w, h, r);
            let fast_ero = erode_mask_square(&mask, w, h, r);
            for y in 0..h {
                for x in 0..w {
                    let y0 = y.saturating_sub(r);
                    let y1 = (y + r + 1).min(h);
                    let x0 = x.saturating_sub(r);
                    let x1 = (x + r + 1).min(w);
                    let mut any_true = false;
                    let mut all_true = x >= r && x + r < w && y >= r && y + r < h;
                    for yy in y0..y1 {
                        for xx in x0..x1 {
                            if mask[yy * w + xx] {
                                any_true = true;
                            } else {
                                all_true = false;
                            }
                        }
                    }
                    assert_eq!(fast_dil[y * w + x], any_true, "dilate mismatch ({w}x{h} r={r} at {x},{y})");
                    assert_eq!(fast_ero[y * w + x], all_true, "erode mismatch ({w}x{h} r={r} at {x},{y})");
                }
            }

            // Reusing scratch buffers across repeated calls produces identical output
            let mut tmp = Vec::new();
            let mut out1 = Vec::new();
            smooth_3x3_slice_into(&luma, w, h, &mut tmp, &mut out1);
            let mut out2 = Vec::new();
            smooth_3x3_slice_into(&luma, w, h, &mut tmp, &mut out2);
            assert_eq!(out1, out2);
            assert_eq!(out1, smooth_3x3_slice(&luma, w, h));
        }
    }
}
