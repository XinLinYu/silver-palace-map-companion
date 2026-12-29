use crate::storage::MinimapRoiCalibration;
use crate::wgc_capture::{self, MonitorHdrInfo};
use image::{GrayImage, RgbaImage};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScreenRect {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
}

impl ScreenRect {
    #[inline]
    pub fn intersects(&self, other: &ScreenRect) -> bool {
        let ax1 = self.x.saturating_add(self.w as i32);
        let ay1 = self.y.saturating_add(self.h as i32);
        let bx1 = other.x.saturating_add(other.w as i32);
        let by1 = other.y.saturating_add(other.h as i32);
        self.x < bx1 && ax1 > other.x && self.y < by1 && ay1 > other.y
    }
}

/// Resolution-adaptive geometry for the top-left circular HUD minimap.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MinimapRoiSpec {
    pub capture_rect: ScreenRect,
    pub client_rect: ScreenRect,
    pub nominal_cx_local: f32,
    pub nominal_cy_local: f32,
    pub nominal_r_inner: f32,
}

impl MinimapRoiSpec {
    /// Core circular screen box covering the inner minimap area (used for occlusion intersection).
    pub fn core_screen_rect(&self) -> ScreenRect {
        let r = (self.nominal_r_inner * 0.80).round().max(12.0) as i32;
        let cx = self.capture_rect.x + self.nominal_cx_local.round() as i32;
        let cy = self.capture_rect.y + self.nominal_cy_local.round() as i32;
        ScreenRect {
            x: cx - r,
            y: cy - r,
            w: (r * 2) as u32,
            h: (r * 2) as u32,
        }
    }
}

/// Result of querying the game window & Z-order occlusion before taking a minimap snapshot.
#[derive(Debug, Clone, Copy)]
pub enum MinimapCaptureGate {
    Ready(MinimapRoiSpec),
    /// Game window is visible, but our own companion window overlaps its top-left minimap.
    OccludedBySelf(ScreenRect),
    /// Game is not running, minimized, or covered by another external window.
    OccludedOther(Option<ScreenRect>),
}

/// Computes the default normalized minimap calibration derived from the 16:9 Silver Palace HUD.
pub fn compute_default_roi_calibration(client: ScreenRect) -> MinimapRoiCalibration {
    let cw = client.w.max(1) as f32;
    let ch = client.h.max(1) as f32;
    let ui_h = ch.min(cw * (9.0 / 16.0)).max(240.0);
    let r_inner = (0.0711 * ui_h).max(18.0);
    let cx_client = 0.1769 * ui_h;
    let cy_client = 0.1316 * ui_h;
    let min_dim = cw.min(ch).max(1.0);
    MinimapRoiCalibration {
        cx_ratio: cx_client / cw,
        cy_ratio: cy_client / ch,
        r_ratio: r_inner / min_dim,
        manual: false,
        ref_resolution: format!("{}x{}", client.w, client.h),
    }
}

/// Computes the exact top-left circular minimap capture box and nominal circle geometry
/// from a game client rectangle, applying an optional normalized calibration override.
pub fn compute_minimap_roi_spec_with_calibration(
    client: ScreenRect,
    cal: Option<&MinimapRoiCalibration>,
) -> MinimapRoiSpec {
    let cw = client.w.max(1);
    let ch = client.h.max(1);
    let (cx_client, cy_client, r_inner) = if let Some(c) = cal.filter(|c| c.is_valid()) {
        let s = c.sanitized();
        let min_dim = (cw.min(ch) as f32).max(240.0);
        (
            (s.cx_ratio * cw as f32).clamp(20.0, (cw as f32 - 20.0).max(20.0)),
            (s.cy_ratio * ch as f32).clamp(20.0, (ch as f32 - 20.0).max(20.0)),
            (s.r_ratio * min_dim).max(18.0),
        )
    } else {
        let ui_h = (ch as f32).min(cw as f32 * (9.0 / 16.0)).max(240.0);
        let r = (0.0711 * ui_h).max(18.0);
        (0.1769 * ui_h, 0.1316 * ui_h, r)
    };

    let min_side = if cw >= 220 && ch >= 220 { 200u32 } else { 96u32 };
    let half_box = (r_inner * 1.44).ceil().max(min_side as f32 * 0.5);

    let mut x0 = (cx_client - half_box).floor().clamp(0.0, cw.saturating_sub(1) as f32) as u32;
    let mut y0 = (cy_client - half_box).floor().clamp(0.0, ch.saturating_sub(1) as f32) as u32;
    let mut x1 = (cx_client + half_box).ceil().clamp((x0 + 1) as f32, cw as f32) as u32;
    let mut y1 = (cy_client + half_box).ceil().clamp((y0 + 1) as f32, ch as f32) as u32;

    if x1 - x0 < min_side && cw >= min_side {
        x1 = (x0 + min_side).min(cw);
        x0 = x1.saturating_sub(min_side);
    }
    if y1 - y0 < min_side && ch >= min_side {
        y1 = (y0 + min_side).min(ch);
        y0 = y1.saturating_sub(min_side);
    }

    let capture_rect = ScreenRect {
        x: client.x + x0 as i32,
        y: client.y + y0 as i32,
        w: (x1 - x0).max(1),
        h: (y1 - y0).max(1),
    };

    MinimapRoiSpec {
        capture_rect,
        client_rect: client,
        nominal_cx_local: cx_client - x0 as f32,
        nominal_cy_local: cy_client - y0 as f32,
        nominal_r_inner: r_inner,
    }
}

/// Computes the default top-left circular minimap capture box and nominal circle geometry
/// from a game client rectangle (empirically calibrated on 16:9 Silver Palace HUD:
/// cx = 0.1769 * ui_h, cy = 0.1316 * ui_h, r_inner = 0.0711 * ui_h).
pub fn compute_minimap_roi_spec(client: ScreenRect) -> MinimapRoiSpec {
    compute_minimap_roi_spec_with_calibration(client, None)
}

/// Computes a wide top-left region of the game client covering standard 16:9, 16:10, 4:3,
/// and 21:9/32:9 pillarboxed safe-zone minimap positions for auto-detection and calibration preview.
pub fn compute_wide_minimap_search_rect(client: ScreenRect) -> ScreenRect {
    let cw = client.w.max(1);
    let ch = client.h.max(1);
    let wide_w = ((cw as f32 * 0.44).max(ch as f32 * 0.72).max(420.0)).round() as u32;
    let wide_h = ((ch as f32 * 0.44).max(360.0)).round() as u32;
    ScreenRect {
        x: client.x,
        y: client.y,
        w: wide_w.min(cw).max(1),
        h: wide_h.min(ch).max(1),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EffectiveCaptureBackend {
    Gdi,
    WgcSdr,
    WgcHdr,
}

impl EffectiveCaptureBackend {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Gdi => "gdi",
            Self::WgcSdr => "wgc_sdr",
            Self::WgcHdr => "wgc_hdr",
        }
    }

    pub fn is_wgc(self) -> bool {
        matches!(self, Self::WgcSdr | Self::WgcHdr)
    }
}

#[derive(Debug, Clone)]
pub struct ResolvedCaptureDecision {
    pub backend: EffectiveCaptureBackend,
    pub hdr_info: MonitorHdrInfo,
    pub fallback_reason: Option<String>,
}

/// Cached per-monitor HDR query (delegates to wgc_capture's 2s per-HMONITOR cache).
pub fn cached_monitor_hdr_info(rect: ScreenRect) -> MonitorHdrInfo {
    wgc_capture::detect_monitor_hdr_info(rect)
}

pub(crate) fn is_virtual_display_descriptor(device_string: &str, device_id: &str) -> bool {
    let s = device_string.to_ascii_lowercase();
    let id = device_id.to_ascii_lowercase();
    const PATTERNS: &[&str] = &[
        "gameviewer",
        "virtual display",
        "parsec",
        "indirect display",
        "idd",
        "sunshine",
        "moonlight",
        "todesk",
        "sunlogin",
        "oray",
        "spacedesk",
        "rdp",
        "remote display",
        "miracast",
        "citrix",
        "anydesk",
        "teamviewer",
        "mumu",
    ];
    PATTERNS.iter().any(|p| s.contains(p) || id.contains(p))
}

/// Detects whether `rect` sits on a virtual/remote display adapter (such as GameViewer,
/// Parsec, Sunshine/Moonlight, or indirect display drivers). On such adapters, Desktop
/// Duplication hides `WDA_EXCLUDEFROMCAPTURE` overlays from the remote viewer, whereas WGC
/// (`CreateForWindow`) captures only the game window directly so overlays stay visible.
#[cfg(windows)]
pub fn is_virtual_or_remote_monitor(rect: ScreenRect) -> bool {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    use std::time::{Duration, Instant};
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::Graphics::Gdi::{
        EnumDisplayDevicesW, GetMonitorInfoW, MonitorFromRect, DISPLAY_DEVICEW, MONITORINFOEXW,
        MONITOR_DEFAULTTONEAREST,
    };

    static CACHE: OnceLock<Mutex<HashMap<isize, (bool, Instant)>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));

    let wr = RECT {
        left: rect.x,
        top: rect.y,
        right: rect.x.saturating_add(rect.w.max(1) as i32),
        bottom: rect.y.saturating_add(rect.h.max(1) as i32),
    };
    let hmon = unsafe { MonitorFromRect(&wr, MONITOR_DEFAULTTONEAREST) };
    let key = hmon as isize;
    if let Ok(guard) = cache.lock() {
        if let Some(&(val, ts)) = guard.get(&key) {
            if ts.elapsed() < Duration::from_secs(5) {
                return val;
            }
        }
    }

    let detected = unsafe {
        let mut mi: MONITORINFOEXW = std::mem::zeroed();
        mi.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(hmon, &mut mi.monitorInfo as *mut _ as *mut _) == 0 {
            false
        } else {
            let dev_len = mi
                .szDevice
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(mi.szDevice.len());
            let target_dev = String::from_utf16_lossy(&mi.szDevice[..dev_len]);
            let mut found = false;
            for i in 0..32u32 {
                let mut dd: DISPLAY_DEVICEW = std::mem::zeroed();
                dd.cb = std::mem::size_of::<DISPLAY_DEVICEW>() as u32;
                if EnumDisplayDevicesW(std::ptr::null(), i, &mut dd, 0) == 0 {
                    break;
                }
                let nlen = dd
                    .DeviceName
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(dd.DeviceName.len());
                let name = String::from_utf16_lossy(&dd.DeviceName[..nlen]);
                if name.eq_ignore_ascii_case(&target_dev) {
                    let slen = dd
                        .DeviceString
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(dd.DeviceString.len());
                    let ilen = dd
                        .DeviceID
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(dd.DeviceID.len());
                    let desc = String::from_utf16_lossy(&dd.DeviceString[..slen]);
                    let did = String::from_utf16_lossy(&dd.DeviceID[..ilen]);
                    found = is_virtual_display_descriptor(&desc, &did);
                    break;
                }
            }
            found
        }
    };

    if let Ok(mut guard) = cache.lock() {
        guard.insert(key, (detected, Instant::now()));
    }
    detected
}

#[cfg(not(windows))]
pub fn is_virtual_or_remote_monitor(_rect: ScreenRect) -> bool {
    false
}

/// Resolves which capture backend to use given user preference (`auto | gdi | wgc`),
/// monitor HDR state, OS WGC support, and whether GDI previously produced abnormal frames.
pub fn resolve_capture_decision(
    mode: &str,
    target_rect: ScreenRect,
    gdi_anomaly_fallback: bool,
) -> ResolvedCaptureDecision {
    let hdr_info = cached_monitor_hdr_info(target_rect);
    let caps = wgc_capture::query_wgc_capabilities();
    let mode_norm = mode.trim().to_ascii_lowercase();

    match mode_norm.as_str() {
        "gdi" => ResolvedCaptureDecision {
            backend: EffectiveCaptureBackend::Gdi,
            hdr_info,
            fallback_reason: None,
        },
        "wgc" => {
            if caps.supported {
                ResolvedCaptureDecision {
                    backend: if hdr_info.hdr_enabled {
                        EffectiveCaptureBackend::WgcHdr
                    } else {
                        EffectiveCaptureBackend::WgcSdr
                    },
                    hdr_info,
                    fallback_reason: None,
                }
            } else {
                ResolvedCaptureDecision {
                    backend: EffectiveCaptureBackend::Gdi,
                    hdr_info,
                    fallback_reason: Some("当前系统不支持 WGC，已回退 GDI".to_string()),
                }
            }
        }
        _ => {
            // Automatic mode: stay on zero-latency GDI for physical SDR monitors, auto-switch
            // to WGC on HDR, GDI failure, or virtual/remote display adapters (so overlays remain
            // visible to remote viewers while WGC captures the game window directly).
            if hdr_info.hdr_enabled && caps.supported {
                ResolvedCaptureDecision {
                    backend: EffectiveCaptureBackend::WgcHdr,
                    hdr_info,
                    fallback_reason: Some(format!(
                        "检测到显示器已开启 HDR（SDR 亮度 {} nits），已自动切换 WGC 色调映射",
                        hdr_info.sdr_white_nits
                    )),
                }
            } else if gdi_anomaly_fallback && caps.supported {
                ResolvedCaptureDecision {
                    backend: EffectiveCaptureBackend::WgcSdr,
                    hdr_info,
                    fallback_reason: Some("检测到 GDI 抓帧异常（全黑/过曝），已自动切换 WGC".to_string()),
                }
            } else if is_virtual_or_remote_monitor(target_rect) && caps.supported {
                ResolvedCaptureDecision {
                    backend: EffectiveCaptureBackend::WgcSdr,
                    hdr_info,
                    fallback_reason: Some("检测到远程/虚拟显示器，已自动切换 WGC 以保持 HUD 与叠加层可见".to_string()),
                }
            } else {
                ResolvedCaptureDecision {
                    backend: EffectiveCaptureBackend::Gdi,
                    hdr_info,
                    fallback_reason: None,
                }
            }
        }
    }
}

/// Fast 16×16 sampled check for degenerate flat-black or blown-out white frames from GDI under HDR/exclusive surfaces.
pub fn is_abnormal_flat_rgba(img: &RgbaImage) -> bool {
    let w = img.width();
    let h = img.height();
    if w < 16 || h < 16 {
        return true;
    }
    let raw = img.as_raw();
    let stride = w as usize * 4;
    let mut min_l = 255u32;
    let mut max_l = 0u32;
    for sy in 0..16 {
        let y = (sy * (h as usize - 1)) / 15;
        let row = y * stride;
        for sx in 0..16 {
            let x = (sx * (w as usize - 1)) / 15;
            let off = row + x * 4;
            let l = (77 * raw[off] as u32 + 150 * raw[off + 1] as u32 + 29 * raw[off + 2] as u32) >> 8;
            min_l = min_l.min(l);
            max_l = max_l.max(l);
        }
    }
    max_l <= 6 || min_l >= 250
}

/// Unified rectangle capture honoring the resolved GDI/WGC backend.
/// When `allow_gdi_fallback` is `false` (e.g. our own companion window is visible over the target),
/// a WGC failure returns `Err` instead of silently screenshotting our own window via GDI.
pub fn capture_game_rect_rgba_unified_opts(
    hwnd: Option<isize>,
    rect: ScreenRect,
    decision: &ResolvedCaptureDecision,
    reuse: &mut Option<RgbaImage>,
    allow_gdi_fallback: bool,
) -> Result<(EffectiveCaptureBackend, Option<String>), String> {
    if decision.backend.is_wgc() {
        if let Some(h) = hwnd.filter(|&v| v != 0) {
            match wgc_capture::capture_window_screen_rect_rgba_reuse(
                h,
                rect,
                decision.hdr_info,
                reuse,
            ) {
                Ok(meta) => {
                    let eff = if meta.hdr_tonemapped {
                        EffectiveCaptureBackend::WgcHdr
                    } else {
                        EffectiveCaptureBackend::WgcSdr
                    };
                    return Ok((eff, decision.fallback_reason.clone()));
                }
                Err(wgc_err) => {
                    if !allow_gdi_fallback {
                        return Err(format!("WGC 捕获失败（{}）", wgc_err));
                    }
                    capture_rect_rgba_reuse(rect, reuse)?;
                    return Ok((
                        EffectiveCaptureBackend::Gdi,
                        Some(format!("WGC 临时回退 GDI（{}）", wgc_err)),
                    ));
                }
            }
        }
    } else {
        wgc_capture::release_wgc_session();
    }

    capture_rect_rgba_reuse(rect, reuse)?;
    Ok((EffectiveCaptureBackend::Gdi, decision.fallback_reason.clone()))
}

/// Unified rectangle capture honoring the resolved GDI/WGC backend.
/// Falls back cleanly to GDI if WGC fails transiently for a given HWND.
pub fn capture_game_rect_rgba_unified(
    hwnd: Option<isize>,
    rect: ScreenRect,
    decision: &ResolvedCaptureDecision,
    reuse: &mut Option<RgbaImage>,
) -> Result<(EffectiveCaptureBackend, Option<String>), String> {
    capture_game_rect_rgba_unified_opts(hwnd, rect, decision, reuse, true)
}

/// Rich game-window inspection record used by both the live tracking loop and diagnostics.
#[derive(Debug, Clone)]
pub struct DetectedGameWindow {
    pub hwnd: isize,
    pub title: String,
    pub client_rect: ScreenRect,
    pub is_iconic: bool,
    pub occluded_by_self: bool,
    pub occluded_by_other: bool,
    pub is_fallback_fg: bool,
}

/// Computes the top-left minimap ROI rectangle from a game client rectangle.
pub fn compute_minimap_roi_from_client(client: ScreenRect) -> ScreenRect {
    compute_minimap_roi_spec(client).capture_rect
}

#[cfg(windows)]
mod gdi_surface {
    use super::ScreenRect;
    use std::cell::RefCell;
    use std::ffi::c_void;
    use std::ptr;
    use windows_sys::Win32::Graphics::Gdi::{
        BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GdiFlush, GetDC,
        ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP,
        HDC, HGDIOBJ, SRCCOPY,
    };

    struct CachedGdiSurface {
        mem_dc: HDC,
        dib: HBITMAP,
        old_obj: HGDIOBJ,
        bits_ptr: *mut u8,
        w: u32,
        h: u32,
    }

    impl CachedGdiSurface {
        fn release(&mut self) {
            unsafe {
                if !self.mem_dc.is_null() && !self.old_obj.is_null() {
                    SelectObject(self.mem_dc, self.old_obj);
                    self.old_obj = ptr::null_mut();
                }
                if !self.dib.is_null() {
                    DeleteObject(self.dib as HGDIOBJ);
                    self.dib = ptr::null_mut();
                }
                if !self.mem_dc.is_null() {
                    DeleteDC(self.mem_dc);
                    self.mem_dc = ptr::null_mut();
                }
                self.bits_ptr = ptr::null_mut();
                self.w = 0;
                self.h = 0;
            }
        }

        fn ensure(&mut self, screen_dc: HDC, w: u32, h: u32) -> Result<(), String> {
            if self.w == w && self.h == h && !self.mem_dc.is_null() && !self.bits_ptr.is_null() {
                return Ok(());
            }
            self.release();

            unsafe {
                let mem_dc = CreateCompatibleDC(screen_dc);
                if mem_dc.is_null() {
                    return Err("CreateCompatibleDC 失败".to_string());
                }

                let mut bmi: BITMAPINFO = std::mem::zeroed();
                bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
                bmi.bmiHeader.biWidth = w as i32;
                // Negative height requests a top-down 32-bit BGRA DIBSection.
                bmi.bmiHeader.biHeight = -(h as i32);
                bmi.bmiHeader.biPlanes = 1;
                bmi.bmiHeader.biBitCount = 32;
                bmi.bmiHeader.biCompression = BI_RGB;

                let mut bits: *mut c_void = ptr::null_mut();
                let dib = CreateDIBSection(
                    mem_dc,
                    &bmi,
                    DIB_RGB_COLORS,
                    &mut bits,
                    ptr::null_mut(),
                    0,
                );
                if dib.is_null() || bits.is_null() {
                    if !dib.is_null() {
                        DeleteObject(dib as HGDIOBJ);
                    }
                    DeleteDC(mem_dc);
                    return Err("CreateDIBSection 失败".to_string());
                }

                let old_obj = SelectObject(mem_dc, dib as HGDIOBJ);
                self.mem_dc = mem_dc;
                self.dib = dib;
                self.old_obj = old_obj;
                self.bits_ptr = bits as *mut u8;
                self.w = w;
                self.h = h;
                Ok(())
            }
        }
    }

    impl Drop for CachedGdiSurface {
        fn drop(&mut self) {
            self.release();
        }
    }

    thread_local! {
        static SURFACE: RefCell<CachedGdiSurface> = RefCell::new(CachedGdiSurface {
            mem_dc: ptr::null_mut(),
            dib: ptr::null_mut(),
            old_obj: ptr::null_mut(),
            bits_ptr: ptr::null_mut(),
            w: 0,
            h: 0,
        });
    }

    /// Captures a desktop rectangle into the thread-local persistent DIBSection and passes
    /// its top-down BGRA slice to `f` without intermediate copies or per-frame kernel allocations.
    pub fn with_captured_bgra_opts<R, F>(
        rect: ScreenRect,
        keep_large_surface: bool,
        f: F,
    ) -> Result<R, String>
    where
        F: FnOnce(&[u8]) -> R,
    {
        if rect.w == 0 || rect.h == 0 {
            return Err("截图区域尺寸无效".to_string());
        }

        unsafe {
            let screen_dc = GetDC(ptr::null_mut());
            if screen_dc.is_null() {
                return Err("获取桌面显示上下文 (GetDC) 失败".to_string());
            }

            let res = SURFACE.with(|cell| {
                let mut surf = cell.borrow_mut();
                surf.ensure(screen_dc, rect.w, rect.h)?;
                let ok = BitBlt(
                    surf.mem_dc,
                    0,
                    0,
                    rect.w as i32,
                    rect.h as i32,
                    screen_dc,
                    rect.x,
                    rect.y,
                    SRCCOPY,
                );
                if ok == 0 {
                    if !keep_large_surface && (rect.w as usize) * (rect.h as usize) > 512 * 512 {
                        surf.release();
                    }
                    return Err("桌面局部快照 BitBlt 失败".to_string());
                }
                let _ = GdiFlush();
                let byte_len = (rect.w as usize) * (rect.h as usize) * 4;
                let slice = std::slice::from_raw_parts(surf.bits_ptr as *const u8, byte_len);
                let out = f(slice);
                // Keep thread-local DIBSection cached for small minimap ROI captures (<= 512x512),
                // or on dedicated streaming threads (`keep_large_surface = true`, e.g. 60Hz minigame
                // loop which calls `release_thread_surface()` on exit) to eliminate 1 GB/s kernel
                // GDI allocation churn. Release large one-shot captures on tokio workers immediately.
                if !keep_large_surface && (rect.w as usize) * (rect.h as usize) > 512 * 512 {
                    surf.release();
                }
                Ok(out)
            });

            ReleaseDC(ptr::null_mut(), screen_dc);
            res
        }
    }

    pub fn with_captured_bgra<R, F>(rect: ScreenRect, f: F) -> Result<R, String>
    where
        F: FnOnce(&[u8]) -> R,
    {
        with_captured_bgra_opts(rect, false, f)
    }

    pub fn release_thread_surface() {
        SURFACE.with(|cell| cell.borrow_mut().release());
    }
}

/// Captures a specific physical-pixel rectangle into a caller-owned reusable `RgbaImage` buffer
/// (zero per-frame heap allocations when ROI dimensions stay constant at 8 Hz).
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
#[inline]
fn screen_cpu_has_avx2() -> bool {
    static FLAG: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *FLAG.get_or_init(|| std::arch::is_x86_feature_detected!("avx2"))
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn swizzle_bgra_to_rgba_opaque_avx2(bgra: &[u8], dst: &mut [u8]) {
    use std::arch::x86_64::*;

    let byte_len = bgra.len().min(dst.len()) & !3;
    let shuffle = _mm256_setr_epi8(
        2, 1, 0, 3, 6, 5, 4, 7, 10, 9, 8, 11, 14, 13, 12, 15,
        2, 1, 0, 3, 6, 5, 4, 7, 10, 9, 8, 11, 14, 13, 12, 15,
    );
    let alpha_mask = _mm256_set1_epi32(0xFF00_0000u32 as i32);
    let sp = bgra.as_ptr();
    let dp = dst.as_mut_ptr();
    let mut i = 0usize;
    while i + 64 <= byte_len {
        let v0 = _mm256_loadu_si256(sp.add(i) as *const __m256i);
        let v1 = _mm256_loadu_si256(sp.add(i + 32) as *const __m256i);
        let r0 = _mm256_or_si256(_mm256_shuffle_epi8(v0, shuffle), alpha_mask);
        let r1 = _mm256_or_si256(_mm256_shuffle_epi8(v1, shuffle), alpha_mask);
        _mm256_storeu_si256(dp.add(i) as *mut __m256i, r0);
        _mm256_storeu_si256(dp.add(i + 32) as *mut __m256i, r1);
        i += 64;
    }
    while i + 32 <= byte_len {
        let v0 = _mm256_loadu_si256(sp.add(i) as *const __m256i);
        let r0 = _mm256_or_si256(_mm256_shuffle_epi8(v0, shuffle), alpha_mask);
        _mm256_storeu_si256(dp.add(i) as *mut __m256i, r0);
        i += 32;
    }
    while i < byte_len {
        *dp.add(i) = *sp.add(i + 2);
        *dp.add(i + 1) = *sp.add(i + 1);
        *dp.add(i + 2) = *sp.add(i);
        *dp.add(i + 3) = 255;
        i += 4;
    }
}

#[inline]
pub(crate) fn swizzle_bgra_to_rgba_opaque(bgra: &[u8], dst: &mut [u8]) {
    #[cfg(target_arch = "x86_64")]
    if screen_cpu_has_avx2() {
        unsafe {
            swizzle_bgra_to_rgba_opaque_avx2(bgra, dst);
        }
        return;
    }
    for (src, d) in bgra.chunks_exact(4).zip(dst.chunks_exact_mut(4)) {
        d[0] = src[2];
        d[1] = src[1];
        d[2] = src[0];
        d[3] = 255;
    }
}

#[cfg(windows)]
fn capture_rect_rgba_reuse_impl(
    rect: ScreenRect,
    reuse: &mut Option<RgbaImage>,
    keep_large_surface: bool,
) -> Result<(), String> {
    let pixel_count = (rect.w as usize) * (rect.h as usize);
    let need_realloc = reuse
        .as_ref()
        .map(|img| img.width() != rect.w || img.height() != rect.h)
        .unwrap_or(true);
    if need_realloc {
        *reuse = Some(RgbaImage::new(rect.w, rect.h));
    }
    let dst_buf = reuse
        .as_mut()
        .ok_or_else(|| "复用图像缓冲区不可用".to_string())?
        .as_mut();
    if dst_buf.len() < pixel_count * 4 {
        return Err("复用图像缓冲区尺寸不足".to_string());
    }
    gdi_surface::with_captured_bgra_opts(rect, keep_large_surface, |bgra| {
        swizzle_bgra_to_rgba_opaque(bgra, &mut dst_buf[..pixel_count * 4]);
    })
}

#[cfg(windows)]
pub fn capture_rect_rgba_reuse(rect: ScreenRect, reuse: &mut Option<RgbaImage>) -> Result<(), String> {
    capture_rect_rgba_reuse_impl(rect, reuse, false)
}

/// Captures into a reusable `RgbaImage` while keeping the calling thread's GDI DIBSection
/// cached across frames (even for full-window captures). Intended for dedicated streaming
/// worker threads that call `release_thread_gdi_surface()` when stopping.
#[cfg(windows)]
pub fn capture_rect_rgba_reuse_persistent(
    rect: ScreenRect,
    reuse: &mut Option<RgbaImage>,
) -> Result<(), String> {
    capture_rect_rgba_reuse_impl(rect, reuse, true)
}

#[cfg(windows)]
pub fn release_thread_gdi_surface() {
    gdi_surface::release_thread_surface();
}

#[cfg(not(windows))]
pub fn capture_rect_rgba_reuse(
    _rect: ScreenRect,
    _reuse: &mut Option<RgbaImage>,
) -> Result<(), String> {
    Err("桌面快照仅在 Windows 平台受支持".to_string())
}

#[cfg(not(windows))]
pub fn capture_rect_rgba_reuse_persistent(
    _rect: ScreenRect,
    _reuse: &mut Option<RgbaImage>,
) -> Result<(), String> {
    Err("桌面快照仅在 Windows 平台受支持".to_string())
}

#[cfg(not(windows))]
pub fn release_thread_gdi_surface() {}

/// Captures a specific physical-pixel rectangle from the desktop as RGB+opaque alpha (`RgbaImage`)
/// using a thread-local persistent Win32 GDI DIBSection (zero per-frame bitmap allocs, zero GDI leaks).
#[cfg(windows)]
pub fn capture_rect_rgba(rect: ScreenRect) -> Result<RgbaImage, String> {
    let mut img = None;
    capture_rect_rgba_reuse(rect, &mut img)?;
    img.ok_or_else(|| "构造彩色图失败".to_string())
}

#[cfg(not(windows))]
pub fn capture_rect_rgba(_rect: ScreenRect) -> Result<RgbaImage, String> {
    Err("桌面快照仅在 Windows 平台受支持".to_string())
}

/// Captures a specific physical-pixel rectangle from the desktop as grayscale (`GrayImage`)
/// using standard Win32 GDI.
#[cfg(windows)]
pub fn capture_rect_gray(rect: ScreenRect) -> Result<GrayImage, String> {
    let pixel_count = (rect.w as usize) * (rect.h as usize);
    let gray_buf = gdi_surface::with_captured_bgra(rect, |bgra| {
        let mut out = Vec::with_capacity(pixel_count);
        for chunk in bgra.chunks_exact(4) {
            let b = chunk[0] as u32;
            let g = chunk[1] as u32;
            let r = chunk[2] as u32;
            out.push(((77 * r + 150 * g + 29 * b) >> 8) as u8);
        }
        out
    })?;
    GrayImage::from_raw(rect.w, rect.h, gray_buf).ok_or_else(|| "构造灰度图失败".to_string())
}

#[cfg(not(windows))]
pub fn capture_rect_gray(_rect: ScreenRect) -> Result<GrayImage, String> {
    Err("桌面快照仅在 Windows 平台受支持".to_string())
}

#[cfg(windows)]
pub fn primary_desktop_rect() -> Result<ScreenRect, String> {
    use std::ptr;
    use windows_sys::Win32::Graphics::Gdi::{
        GetDC, GetDeviceCaps, ReleaseDC, DESKTOPHORZRES, DESKTOPVERTRES,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN,
    };

    unsafe {
        let screen_dc = GetDC(ptr::null_mut());
        if screen_dc.is_null() {
            return Err("获取桌面显示上下文 (GetDC) 失败".to_string());
        }
        let mut width = GetDeviceCaps(screen_dc, DESKTOPHORZRES as i32);
        let mut height = GetDeviceCaps(screen_dc, DESKTOPVERTRES as i32);
        ReleaseDC(ptr::null_mut(), screen_dc);
        if width <= 0 || height <= 0 {
            width = GetSystemMetrics(SM_CXSCREEN);
            height = GetSystemMetrics(SM_CYSCREEN);
        }
        if width <= 0 || height <= 0 {
            return Err("无法读取有效屏幕分辨率".to_string());
        }
        Ok(ScreenRect {
            x: 0,
            y: 0,
            w: width as u32,
            h: height as u32,
        })
    }
}

#[cfg(not(windows))]
pub fn primary_desktop_rect() -> Result<ScreenRect, String> {
    Err("桌面分辨率查询仅在 Windows 平台受支持".to_string())
}

/// Captures a single full frame of the primary desktop monitor in RGBA using standard Win32 GDI.
pub fn capture_primary_desktop_rgba() -> Result<RgbaImage, String> {
    let rect = primary_desktop_rect()?;
    capture_rect_rgba(rect)
}

/// Captures a single full frame of the primary desktop monitor in grayscale using standard Win32 GDI.
pub fn capture_primary_desktop_gray() -> Result<GrayImage, String> {
    let rect = primary_desktop_rect()?;
    capture_rect_gray(rect)
}

#[cfg(windows)]
pub fn is_self_window_title(title: &str) -> bool {
    is_self_title(title)
}

#[cfg(windows)]
fn is_self_title(title: &str) -> bool {
    let lower = title.to_ascii_lowercase();
    title.contains("寻迹图鉴")
        || title.contains("尋跡圖鑑")
        || title.contains("地图悬浮助手")
        || title.contains("悬浮小地图")
        || title.contains("懸浮小地圖")
        || title.contains("寻迹浮球")
        || title.contains("尋跡浮球")
        || title.contains("寻迹感应")
        || title.contains("尋跡感應")
        || title.contains("攻略大图快览")
        || title.contains("攻略大圖快覽")
        || title.contains("地图浮球")
        || lower.contains("silverpalacemapcompanion")
        || lower.contains("map companion")
        || lower.contains("silver palace companion")
        || lower.contains("floating minimap")
        || lower.contains("quick peek")
        || lower.contains("proximity hud")
}

#[cfg(windows)]
pub fn is_known_game_title(title: &str) -> bool {
    is_game_title(title)
}

#[cfg(windows)]
fn is_game_title(title: &str) -> bool {
    let lower = title.to_ascii_lowercase();
    if !title.contains("白银之城")
        && !title.contains("白銀之城")
        && !title.contains("シルバーパレス")
        && !title.contains("실버 팰리스")
        && !lower.contains("silver palace")
        && !lower.contains("silverpalace")
    {
        return false;
    }
    if is_self_title(title)
        || title.contains("启动器")
        || title.contains("啟動器")
        || title.contains("卸载")
        || title.contains("卸載")
        || lower.contains("launcher")
        || lower.contains("monitor")
        || lower.contains("crash")
        || lower.contains("uninst")
    {
        return false;
    }
    !is_desktop_app_title(&lower)
}

#[cfg(windows)]
fn is_game_window(hwnd: windows_sys::Win32::Foundation::HWND, title: &str) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::GetClassNameW;
    if title.is_empty() || !is_game_title(title) {
        return false;
    }
    // A browser tab or project directory can have the exact same title as the game.
    let mut buf = [0u16; 128];
    let len = unsafe { GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
    !is_desktop_app_class(&String::from_utf16_lossy(&buf[..len as usize]))
}

#[cfg(windows)]
fn is_ignored_helper_class(class_name: &str) -> bool {
    matches!(
        class_name,
        "IME"
            | "MSCTFIME UI"
            | "WorkerW"
            | "Progman"
            | "DummyDWMListenerWindow"
            | "EdgeUiInputTopWndClass"
            | "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
    )
}

#[cfg(windows)]
fn is_non_game_fallback_window(class_name: &str, title: &str) -> bool {
    is_desktop_app_class(class_name) || is_desktop_app_title(&title.to_ascii_lowercase())
}

#[cfg(windows)]
fn is_desktop_app_class(class_name: &str) -> bool {
    matches!(
        class_name,
        "Chrome_WidgetWin_0"
            | "Chrome_WidgetWin_1"
            | "MozillaWindowClass"
            | "CabinetWClass"
            | "ExploreWClass"
            | "ApplicationFrameWindow"
            | "CASCADIA_HOSTING_WINDOW_CLASS"
            | "Notepad"
            | "ConsoleWindowClass"
    )
}

#[cfg(windows)]
fn is_desktop_app_title(lower: &str) -> bool {
    lower.contains("google chrome")
        || lower.contains("microsoft edge")
        || lower.contains("firefox")
        || lower.contains("visual studio code")
        || lower.contains("windows powershell")
        || lower.contains("command prompt")
        || lower.contains("task manager")
        || lower.contains("任务管理器")
        || lower.contains("资源管理器")
}

#[cfg(windows)]
fn is_window_cloaked(hwnd: windows_sys::Win32::Foundation::HWND) -> bool {
    use std::ffi::c_void;
    use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
    let mut cloaked: u32 = 0;
    let hr = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED as u32,
            &mut cloaked as *mut u32 as *mut c_void,
            std::mem::size_of::<u32>() as u32,
        )
    };
    hr == 0 && cloaked != 0
}

#[cfg(windows)]
fn get_client_screen_rect(hwnd: windows_sys::Win32::Foundation::HWND) -> Option<ScreenRect> {
    use windows_sys::Win32::Foundation::{POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect;

    unsafe {
        let mut rc: RECT = std::mem::zeroed();
        let mut origin = POINT { x: 0, y: 0 };
        if GetClientRect(hwnd, &mut rc) == 0 || ClientToScreen(hwnd, &mut origin) == 0 {
            return None;
        }
        let cw = (rc.right - rc.left).max(0) as u32;
        let ch = (rc.bottom - rc.top).max(0) as u32;
        if cw >= 640 && ch >= 360 {
            Some(ScreenRect {
                x: origin.x,
                y: origin.y,
                w: cw,
                h: ch,
            })
        } else {
            None
        }
    }
}

/// Fast O(1) client-rect query for an already-located game `HWND` (avoids `EnumWindows`
/// desktop enumeration inside high-frequency 60Hz minigame worker loops).
#[cfg(windows)]
pub fn query_game_client_rect(hwnd_raw: isize) -> Option<ScreenRect> {
    if hwnd_raw == 0 {
        return None;
    }
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::{IsIconic, IsWindow, IsWindowVisible};
    unsafe {
        let hwnd = hwnd_raw as HWND;
        if IsWindow(hwnd) == 0 || IsIconic(hwnd) != 0 || IsWindowVisible(hwnd) == 0 {
            return None;
        }
        get_client_screen_rect(hwnd)
    }
}

#[cfg(not(windows))]
pub fn query_game_client_rect(_hwnd_raw: isize) -> Option<ScreenRect> {
    None
}

/// Locates the topmost visible game window along with exact Z-order occlusion flags
/// against the calibrated minimap core circle (zero process handles).
#[cfg(windows)]
pub fn inspect_game_window(
    own_main_covering_rect: Option<ScreenRect>,
    cal_lookup: impl Fn(u32, u32) -> Option<MinimapRoiCalibration>,
) -> Option<DetectedGameWindow> {
    use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM, RECT};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetClassNameW, GetForegroundWindow, GetLayeredWindowAttributes,
        GetWindowLongPtrW, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId, IsIconic,
        IsWindowVisible, GWL_EXSTYLE, LWA_ALPHA, WS_EX_LAYERED, WS_EX_TRANSPARENT,
    };

    struct ZOrderWindow {
        hwnd: HWND,
        title: String,
        rect: ScreenRect,
        is_game: bool,
        is_iconic: bool,
        occludes: bool,
    }

    struct EnumCtx {
        own_pid: u32,
        windows: Vec<ZOrderWindow>,
    }

    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = &mut *(lparam as *mut EnumCtx);

        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == ctx.own_pid {
            return 1;
        }

        let visible = IsWindowVisible(hwnd) != 0;
        let iconic = IsIconic(hwnd) != 0;
        // Skip hidden background/helper windows (note: minimized real windows remain IsWindowVisible != 0).
        if !visible && !iconic {
            return 1;
        }

        let mut title_buf = [0u16; 256];
        let tlen = GetWindowTextW(hwnd, title_buf.as_mut_ptr(), title_buf.len() as i32);
        let title = if tlen > 0 {
            String::from_utf16_lossy(&title_buf[..tlen as usize])
        } else {
            String::new()
        };

        let is_game = is_game_window(hwnd, &title);

        if is_game {
            if !iconic && is_window_cloaked(hwnd) {
                return 1;
            }
            let mut wr: RECT = std::mem::zeroed();
            let rect = if GetWindowRect(hwnd, &mut wr) != 0 {
                ScreenRect {
                    x: wr.left,
                    y: wr.top,
                    w: (wr.right - wr.left).max(0) as u32,
                    h: (wr.bottom - wr.top).max(0) as u32,
                }
            } else {
                ScreenRect { x: 0, y: 0, w: 0, h: 0 }
            };
            // Skip invisible/zero-area UE helper windows that happen to carry the game title
            if !iconic && (rect.w < 320 || rect.h < 200) {
                return 1;
            }
            ctx.windows.push(ZOrderWindow {
                hwnd,
                title,
                rect,
                is_game: true,
                is_iconic: iconic,
                occludes: false,
            });
            return 0;
        }

        if iconic || is_window_cloaked(hwnd) {
            return 1;
        }

        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        if (ex & (WS_EX_TRANSPARENT as isize)) != 0 {
            return 1;
        }
        if (ex & (WS_EX_LAYERED as isize)) != 0 {
            let mut alpha: u8 = 255;
            let mut flags: u32 = 0;
            if GetLayeredWindowAttributes(hwnd, std::ptr::null_mut(), &mut alpha, &mut flags) != 0
                && (flags & LWA_ALPHA) != 0
                && alpha < 24
            {
                return 1;
            }
        }

        let mut cls_buf = [0u16; 128];
        let clen = GetClassNameW(hwnd, cls_buf.as_mut_ptr(), cls_buf.len() as i32);
        if clen > 0 {
            let cls = String::from_utf16_lossy(&cls_buf[..clen as usize]);
            if is_ignored_helper_class(&cls) {
                return 1;
            }
        }

        let mut wr: RECT = std::mem::zeroed();
        if GetWindowRect(hwnd, &mut wr) == 0 {
            return 1;
        }
        let w = (wr.right - wr.left).max(0) as u32;
        let h = (wr.bottom - wr.top).max(0) as u32;
        if w < 16 || h < 16 {
            return 1;
        }

        ctx.windows.push(ZOrderWindow {
            hwnd,
            title,
            rect: ScreenRect { x: wr.left, y: wr.top, w, h },
            is_game: false,
            is_iconic: false,
            occludes: true,
        });
        1
    }

    let own_pid = std::process::id();
    let mut ctx = EnumCtx {
        own_pid,
        windows: Vec::with_capacity(48),
    };
    unsafe {
        EnumWindows(Some(enum_proc), &mut ctx as *mut EnumCtx as LPARAM);
    }

    if let Some(game_entry) = ctx.windows.iter().find(|w| w.is_game) {
        let client_rect = get_client_screen_rect(game_entry.hwnd).unwrap_or(game_entry.rect);
        if game_entry.is_iconic || client_rect.w < 640 || client_rect.h < 360 {
            return Some(DetectedGameWindow {
                hwnd: game_entry.hwnd as isize,
                title: game_entry.title.clone(),
                client_rect,
                is_iconic: true,
                occluded_by_self: false,
                occluded_by_other: true,
                is_fallback_fg: false,
            });
        }
        let cal = cal_lookup(client_rect.w, client_rect.h);
        let core_box = compute_minimap_roi_spec_with_calibration(client_rect, cal.as_ref())
            .core_screen_rect();
        let occluded_by_self = own_main_covering_rect
            .map(|r| r.intersects(&core_box))
            .unwrap_or(false);
        let mut occluded_by_other = false;
        let fg = unsafe { GetForegroundWindow() };
        if fg != game_entry.hwnd {
            for above in &ctx.windows {
                if above.is_game {
                    break;
                }
                if is_self_title(&above.title) {
                    continue;
                }
                if above.occludes && above.rect.intersects(&core_box) {
                    if let Some(own_r) = own_main_covering_rect {
                        if above.rect == own_r {
                            continue;
                        }
                    }
                    occluded_by_other = true;
                    break;
                }
            }
        }
        return Some(DetectedGameWindow {
            hwnd: game_entry.hwnd as isize,
            title: game_entry.title.clone(),
            client_rect,
            is_iconic: false,
            occluded_by_self,
            occluded_by_other,
            is_fallback_fg: false,
        });
    }

    // Fallback: large foreground non-browser window (localized / custom client title)
    unsafe {
        let fg = GetForegroundWindow();
        if !fg.is_null() && IsWindowVisible(fg) != 0 && IsIconic(fg) == 0 {
            let mut fg_pid: u32 = 0;
            GetWindowThreadProcessId(fg, &mut fg_pid);
            if fg_pid == own_pid {
                return None;
            }
            let mut title_buf = [0u16; 256];
            let len = GetWindowTextW(fg, title_buf.as_mut_ptr(), title_buf.len() as i32);
            let title = if len > 0 {
                String::from_utf16_lossy(&title_buf[..len as usize])
            } else {
                String::new()
            };
            if !is_self_title(&title) {
                let mut cls_buf = [0u16; 128];
                let clen = GetClassNameW(fg, cls_buf.as_mut_ptr(), cls_buf.len() as i32);
                let cls = if clen > 0 {
                    String::from_utf16_lossy(&cls_buf[..clen as usize])
                } else {
                    String::new()
                };
                if !is_non_game_fallback_window(&cls, &title) {
                    if let (Some(client_rect), Ok(desk)) =
                        (get_client_screen_rect(fg), primary_desktop_rect())
                    {
                        if client_rect.w >= (desk.w * 3 / 4) && client_rect.h >= (desk.h * 3 / 4) {
                            let cal = cal_lookup(client_rect.w, client_rect.h);
                            let core_box = compute_minimap_roi_spec_with_calibration(
                                client_rect,
                                cal.as_ref(),
                            )
                            .core_screen_rect();
                            let occluded_by_self = own_main_covering_rect
                                .map(|r| r.intersects(&core_box))
                                .unwrap_or(false);
                            return Some(DetectedGameWindow {
                                hwnd: fg as isize,
                                title,
                                client_rect,
                                is_iconic: false,
                                occluded_by_self,
                                occluded_by_other: false,
                                is_fallback_fg: true,
                            });
                        }
                    }
                }
            }
        }
    }

    None
}

#[cfg(not(windows))]
pub fn inspect_game_window(
    _own_main_covering_rect: Option<ScreenRect>,
    _cal_lookup: impl Fn(u32, u32) -> Option<MinimapRoiCalibration>,
) -> Option<DetectedGameWindow> {
    None
}

/// Inspects the current top-level window Z-order to locate the game client window and verify that
/// its top-left minimap core circle is NOT occluded by our own companion window or any opaque window.
/// Transparent click-through overlays (NVIDIA ShadowPlay, Discord, Game Bar, our pill) and cloaked
/// Windows UWP shell windows are strictly ignored so they never cause false occlusion.
#[cfg(windows)]
pub fn detect_unoccluded_game_minimap(
    own_main_covering_rect: Option<ScreenRect>,
    last_client_rect: Option<ScreenRect>,
) -> MinimapCaptureGate {
    use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM, RECT};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetClassNameW, GetForegroundWindow, GetLayeredWindowAttributes,
        GetWindowLongPtrW, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId, IsIconic,
        IsWindowVisible, GWL_EXSTYLE, LWA_ALPHA, WS_EX_LAYERED, WS_EX_TRANSPARENT,
    };

    struct ZOrderWindow {
        hwnd: HWND,
        rect: ScreenRect,
        is_game: bool,
        is_iconic: bool,
        occludes: bool,
    }

    struct EnumCtx {
        own_pid: u32,
        windows: Vec<ZOrderWindow>,
    }

    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = &mut *(lparam as *mut EnumCtx);

        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == ctx.own_pid {
            return 1;
        }

        let visible = IsWindowVisible(hwnd) != 0;
        let iconic = IsIconic(hwnd) != 0;
        if !visible && !iconic {
            return 1;
        }

        let mut title_buf = [0u16; 256];
        let tlen = GetWindowTextW(hwnd, title_buf.as_mut_ptr(), title_buf.len() as i32);
        let title = if tlen > 0 {
            String::from_utf16_lossy(&title_buf[..tlen as usize])
        } else {
            String::new()
        };

        let is_game = is_game_window(hwnd, &title);

        if is_game {
            if !iconic && is_window_cloaked(hwnd) {
                return 1;
            }
            let mut wr: RECT = std::mem::zeroed();
            let rect = if GetWindowRect(hwnd, &mut wr) != 0 {
                ScreenRect {
                    x: wr.left,
                    y: wr.top,
                    w: (wr.right - wr.left).max(0) as u32,
                    h: (wr.bottom - wr.top).max(0) as u32,
                }
            } else {
                ScreenRect {
                    x: 0,
                    y: 0,
                    w: 0,
                    h: 0,
                }
            };
            if !iconic && (rect.w < 320 || rect.h < 200) {
                return 1;
            }
            ctx.windows.push(ZOrderWindow {
                hwnd,
                rect,
                is_game: true,
                is_iconic: iconic,
                occludes: false,
            });
            // Stop enumerating windows below the topmost game window.
            return 0;
        }

        if iconic || is_window_cloaked(hwnd) {
            return 1;
        }

        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        // Click-through overlays (NVIDIA GeForce Overlay, Discord Overlay, Game Bar passive layer,
        // our floating pill) must never cause false occlusion.
        if (ex & (WS_EX_TRANSPARENT as isize)) != 0 {
            return 1;
        }
        if (ex & (WS_EX_LAYERED as isize)) != 0 {
            let mut alpha: u8 = 255;
            let mut flags: u32 = 0;
            if GetLayeredWindowAttributes(hwnd, std::ptr::null_mut(), &mut alpha, &mut flags) != 0
                && (flags & LWA_ALPHA) != 0
                && alpha < 24
            {
                return 1;
            }
        }

        let mut cls_buf = [0u16; 128];
        let clen = GetClassNameW(hwnd, cls_buf.as_mut_ptr(), cls_buf.len() as i32);
        if clen > 0 {
            let cls = String::from_utf16_lossy(&cls_buf[..clen as usize]);
            if is_ignored_helper_class(&cls) {
                return 1;
            }
        }

        let mut wr: RECT = std::mem::zeroed();
        if GetWindowRect(hwnd, &mut wr) == 0 {
            return 1;
        }
        let w = (wr.right - wr.left).max(0) as u32;
        let h = (wr.bottom - wr.top).max(0) as u32;
        if w < 16 || h < 16 {
            return 1;
        }

        ctx.windows.push(ZOrderWindow {
            hwnd,
            rect: ScreenRect {
                x: wr.left,
                y: wr.top,
                w,
                h,
            },
            is_game: false,
            is_iconic: false,
            occludes: true,
        });
        1
    }

    // Fast short-circuit: when our own main window already covers the previously detected game
    // minimap core circle (e.g. maximized companion open), skip EnumWindows completely!
    if let (Some(own_rect), Some(last_rc)) = (own_main_covering_rect, last_client_rect) {
        let core_box = compute_minimap_roi_spec(last_rc).core_screen_rect();
        if own_rect.intersects(&core_box) {
            return MinimapCaptureGate::OccludedBySelf(last_rc);
        }
    }

    let own_pid = std::process::id();
    let mut ctx = EnumCtx {
        own_pid,
        windows: Vec::with_capacity(48),
    };
    unsafe {
        EnumWindows(Some(enum_proc), &mut ctx as *mut EnumCtx as LPARAM);
    }

    if let Some(game_entry) = ctx.windows.iter().find(|w| w.is_game) {
        if game_entry.is_iconic {
            return MinimapCaptureGate::OccludedOther(last_client_rect);
        }
        let Some(client_rect) = get_client_screen_rect(game_entry.hwnd) else {
            return MinimapCaptureGate::OccludedOther(last_client_rect);
        };
        let spec = compute_minimap_roi_spec(client_rect);
        let core_box = spec.core_screen_rect();

        if let Some(own_rect) = own_main_covering_rect {
            if own_rect.intersects(&core_box) {
                return MinimapCaptureGate::OccludedBySelf(client_rect);
            }
        }

        let fg = unsafe { GetForegroundWindow() };
        if fg != game_entry.hwnd {
            for above in &ctx.windows {
                if above.is_game {
                    break;
                }
                if above.occludes && above.rect.intersects(&core_box) {
                    return MinimapCaptureGate::OccludedOther(Some(client_rect));
                }
            }
        }

        return MinimapCaptureGate::Ready(spec);
    }

    // Fallback when no window matched the known game title: only allow capture if the foreground
    // window is a non-self game-sized window (e.g. localized/custom client title) and our own
    // main window does not cover the minimap area. The visual HUD bezel+chevron gate still runs.
    unsafe {
        let fg = GetForegroundWindow();
        if !fg.is_null() && IsWindowVisible(fg) != 0 && IsIconic(fg) == 0 {
            let mut fg_pid: u32 = 0;
            GetWindowThreadProcessId(fg, &mut fg_pid);
            if fg_pid == own_pid {
                return MinimapCaptureGate::OccludedOther(last_client_rect);
            }
            let mut title_buf = [0u16; 256];
            let len = GetWindowTextW(fg, title_buf.as_mut_ptr(), title_buf.len() as i32);
            let title = if len > 0 {
                String::from_utf16_lossy(&title_buf[..len as usize])
            } else {
                String::new()
            };
            if !is_self_title(&title) {
                let mut cls_buf = [0u16; 128];
                let clen = GetClassNameW(fg, cls_buf.as_mut_ptr(), cls_buf.len() as i32);
                let cls = if clen > 0 {
                    String::from_utf16_lossy(&cls_buf[..clen as usize])
                } else {
                    String::new()
                };
                if !is_non_game_fallback_window(&cls, &title) {
                    if let (Some(client_rect), Ok(desk)) =
                        (get_client_screen_rect(fg), primary_desktop_rect())
                    {
                        // Require near-fullscreen / large client window so ordinary small dialogs don't poll
                        if client_rect.w >= (desk.w * 3 / 4) && client_rect.h >= (desk.h * 3 / 4) {
                            let spec = compute_minimap_roi_spec(client_rect);
                            let core_box = spec.core_screen_rect();
                            if let Some(own_rect) = own_main_covering_rect {
                                if own_rect.intersects(&core_box) {
                                    return MinimapCaptureGate::OccludedBySelf(client_rect);
                                }
                            }
                            return MinimapCaptureGate::Ready(spec);
                        }
                    }
                }
            }
        }
    }

    MinimapCaptureGate::OccludedOther(last_client_rect)
}

#[cfg(not(windows))]
pub fn detect_unoccluded_game_minimap(
    _own_main_covering_rect: Option<ScreenRect>,
    last_client_rect: Option<ScreenRect>,
) -> MinimapCaptureGate {
    MinimapCaptureGate::OccludedOther(last_client_rect)
}

/// Finds the topmost visible, non-minimized game client window handle (`HWND` as `isize`).
/// Uses standard window enumeration and title/geometry checks only (zero process handles).
#[cfg(windows)]
pub fn find_game_window_hwnd() -> Option<isize> {
    use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
    };

    struct FindGameHwndCtx {
        own_pid: u32,
        found: Option<isize>,
    }

    unsafe extern "system" fn find_game_hwnd_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = &mut *(lparam as *mut FindGameHwndCtx);
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == ctx.own_pid {
            return 1;
        }
        if IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 || is_window_cloaked(hwnd) {
            return 1;
        }
        let mut title_buf = [0u16; 256];
        let tlen = GetWindowTextW(hwnd, title_buf.as_mut_ptr(), title_buf.len() as i32);
        if tlen <= 0 {
            return 1;
        }
        let title = String::from_utf16_lossy(&title_buf[..tlen as usize]);
        if is_game_window(hwnd, &title) {
            if let Some(rc) = get_client_screen_rect(hwnd) {
                if rc.x > -16000 && rc.y > -16000 {
                    ctx.found = Some(hwnd as isize);
                    return 0;
                }
            }
        }
        1
    }

    let mut ctx = FindGameHwndCtx {
        own_pid: std::process::id(),
        found: None,
    };
    unsafe {
        EnumWindows(
            Some(find_game_hwnd_proc),
            &mut ctx as *mut FindGameHwndCtx as LPARAM,
        );
    }
    ctx.found
}

#[cfg(not(windows))]
pub fn find_game_window_hwnd() -> Option<isize> {
    None
}

/// Locates the best full-screen / windowed game client capture rectangle (supporting windowed mode
/// and secondary monitors), falling back to `last_client_rect` or the primary desktop rect.
#[cfg(windows)]
pub fn detect_game_client_or_desktop_rect(
    last_client_rect: Option<ScreenRect>,
) -> Result<ScreenRect, String> {
    use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
    };

    struct FindGameCtx {
        own_pid: u32,
        found: Option<ScreenRect>,
    }

    unsafe extern "system" fn find_game_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = &mut *(lparam as *mut FindGameCtx);
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == ctx.own_pid {
            return 1;
        }
        if IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
            return 1;
        }
        let mut title_buf = [0u16; 256];
        let tlen = GetWindowTextW(hwnd, title_buf.as_mut_ptr(), title_buf.len() as i32);
        if tlen <= 0 {
            return 1;
        }
        let title = String::from_utf16_lossy(&title_buf[..tlen as usize]);
        if is_game_window(hwnd, &title) {
            if let Some(rc) = get_client_screen_rect(hwnd) {
                if rc.x > -16000 && rc.y > -16000 {
                    ctx.found = Some(rc);
                    return 0;
                }
            }
        }
        1
    }

    let mut ctx = FindGameCtx {
        own_pid: std::process::id(),
        found: None,
    };
    unsafe {
        EnumWindows(Some(find_game_proc), &mut ctx as *mut FindGameCtx as LPARAM);
    }
    if let Some(rc) = ctx.found {
        return Ok(rc);
    }
    if let Some(last) = last_client_rect {
        if last.w >= 640 && last.h >= 360 && last.x > -16000 && last.y > -16000 {
            return Ok(last);
        }
    }
    primary_desktop_rect()
}

#[cfg(not(windows))]
pub fn detect_game_client_or_desktop_rect(
    _last_client_rect: Option<ScreenRect>,
) -> Result<ScreenRect, String> {
    primary_desktop_rect()
}

/// Detects the game window's top-left minimap ROI using standard window geometry queries only.
/// Returns `(minimap_roi, updated_last_game_client_rect)`.
#[cfg(windows)]
pub fn detect_game_minimap_roi(
    last_client_rect: Option<ScreenRect>,
) -> Result<(ScreenRect, Option<ScreenRect>), String> {
    match detect_unoccluded_game_minimap(None, last_client_rect) {
        MinimapCaptureGate::Ready(spec) => Ok((spec.capture_rect, Some(spec.client_rect))),
        MinimapCaptureGate::OccludedBySelf(client) => {
            Ok((compute_minimap_roi_from_client(client), Some(client)))
        }
        MinimapCaptureGate::OccludedOther(tracked) => {
            let base_client = match tracked {
                Some(c) => c,
                None => primary_desktop_rect()?,
            };
            Ok((compute_minimap_roi_from_client(base_client), tracked))
        }
    }
}

#[cfg(not(windows))]
pub fn detect_game_minimap_roi(
    _last_client_rect: Option<ScreenRect>,
) -> Result<(ScreenRect, Option<ScreenRect>), String> {
    Err("小地图局部捕获仅在 Windows 平台受支持".to_string())
}

#[cfg(all(test, windows))]
pub(crate) fn test_gui_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn minimap_roi_spec_matches_real_16_by_9_hud_geometry() {
        let client_1080 = ScreenRect {
            x: 0,
            y: 0,
            w: 1920,
            h: 1080,
        };
        let s1080 = compute_minimap_roi_spec(client_1080);
        let abs_cx = s1080.capture_rect.x as f32 + s1080.nominal_cx_local;
        let abs_cy = s1080.capture_rect.y as f32 + s1080.nominal_cy_local;
        assert!((abs_cx - 191.05).abs() < 1.0);
        assert!((abs_cy - 142.13).abs() < 1.0);
        assert!((s1080.nominal_r_inner - 76.79).abs() < 1.0);
        assert!(s1080.capture_rect.w >= 200 && s1080.capture_rect.h >= 200);
    }

    #[test]
    fn live_desktop_capture_succeeds_with_zero_gdi_handle_leak() {
        let _gui_guard = test_gui_lock();
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetGuiResources};

        let first = capture_primary_desktop_gray().expect("primary desktop GDI capture should work");
        assert!(first.width() >= 640 && first.height() >= 480);

        let min_v = *first.as_raw().iter().min().unwrap_or(&0);
        let max_v = *first.as_raw().iter().max().unwrap_or(&0);
        println!(
            "Live desktop capture: {}x{}, luminance range [{}..{}]",
            first.width(),
            first.height(),
            min_v,
            max_v
        );
        assert!(
            max_v > min_v,
            "Captured desktop frame should not be completely flat/blank"
        );

        let before_gdi = unsafe { GetGuiResources(GetCurrentProcess(), 0) };
        for _ in 0..10 {
            let img = capture_primary_desktop_gray().expect("repeated capture");
            assert_eq!(img.width(), first.width());
            assert_eq!(img.height(), first.height());
        }
        let after_gdi = unsafe { GetGuiResources(GetCurrentProcess(), 0) };
        println!("Full capture GDI handles before={} after={}", before_gdi, after_gdi);
        assert!(
            after_gdi <= before_gdi + 1,
            "Possible GDI handle leak detected: before={}, after={}",
            before_gdi,
            after_gdi
        );
    }

    #[test]
    fn local_minimap_roi_capture_is_fast_with_zero_gdi_leak() {
        let _gui_guard = test_gui_lock();
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetGuiResources};

        let (roi, _) = detect_game_minimap_roi(None).expect("detect minimap ROI");
        assert!(roi.w >= 200 && roi.h >= 200);
        let _warm = capture_rect_rgba(roi).expect("warmup ROI capture");

        let before_gdi = unsafe { GetGuiResources(GetCurrentProcess(), 0) };
        let t0 = Instant::now();
        for _ in 0..20 {
            let crop = capture_rect_rgba(roi).expect("ROI capture");
            assert_eq!(crop.width(), roi.w);
            assert_eq!(crop.height(), roi.h);
        }
        let avg_ms = t0.elapsed().as_secs_f64() * 1000.0 / 20.0;
        let after_gdi = unsafe { GetGuiResources(GetCurrentProcess(), 0) };
        println!(
            "ROI RGBA capture ({}x{}): avg={:.2}ms, GDI handles before={} after={}",
            roi.w, roi.h, avg_ms, before_gdi, after_gdi
        );
        assert!(
            after_gdi <= before_gdi + 1,
            "ROI capture GDI handle leak: before={}, after={}",
            before_gdi,
            after_gdi
        );
    }

    #[test]
    fn calibrated_minimap_roi_and_wide_search_support_ultrawide_and_16_10() {
        use crate::storage::aspect_bucket_key;

        assert_eq!(aspect_bucket_key(1920, 1080), "16:9");
        assert_eq!(aspect_bucket_key(2560, 1600), "16:10");
        assert_eq!(aspect_bucket_key(3440, 1440), "21:9");
        assert_eq!(aspect_bucket_key(3840, 1080), "32:9");

        let client_21_9 = ScreenRect {
            x: 0,
            y: 0,
            w: 3440,
            h: 1440,
        };
        let wide = compute_wide_minimap_search_rect(client_21_9);
        // Pillarboxed 16:9 safe zone center on 3440x1440 sits near x = 440 + 255 = 695, y = 190
        assert!(wide.w >= 1400 && wide.h >= 600, "wide={:?}", wide);

        let cal = MinimapRoiCalibration {
            cx_ratio: 695.0 / 3440.0,
            cy_ratio: 190.0 / 1440.0,
            r_ratio: 102.4 / 1440.0,
            manual: true,
            ref_resolution: "3440x1440".to_string(),
        };
        let spec = compute_minimap_roi_spec_with_calibration(client_21_9, Some(&cal));
        let abs_cx = spec.capture_rect.x as f32 + spec.nominal_cx_local;
        let abs_cy = spec.capture_rect.y as f32 + spec.nominal_cy_local;
        assert!((abs_cx - 695.0).abs() < 1.0);
        assert!((abs_cy - 190.0).abs() < 1.0);
        assert!((spec.nominal_r_inner - 102.4).abs() < 1.0);

        // Flat black & flat white frames must trigger GDI anomaly detector
        let black = RgbaImage::from_pixel(64, 64, image::Rgba([0, 0, 0, 255]));
        let white = RgbaImage::from_pixel(64, 64, image::Rgba([255, 255, 255, 255]));
        let mut varied = RgbaImage::from_pixel(64, 64, image::Rgba([40, 45, 50, 255]));
        varied.put_pixel(32, 32, image::Rgba([220, 200, 140, 255]));
        assert!(is_abnormal_flat_rgba(&black));
        assert!(is_abnormal_flat_rgba(&white));
        assert!(!is_abnormal_flat_rgba(&varied));
    }

    #[test]
    fn game_title_filter_rejects_launcher_monitor_and_self_windows() {
        assert!(is_game_title("白银之城"));
        assert!(is_game_title("Silver Palace"));
        assert!(is_game_title("SilverPalace-Win64-Shipping"));
        assert!(!is_game_title("白银之城全收集地图助手 | Silver Palace - Microsoft Edge"));
        assert!(!is_game_title("Silver Palace - Google Chrome"));
        assert!(!is_game_title("SilverPalace - Visual Studio Code"));
        assert!(is_non_game_fallback_window("Chrome_WidgetWin_1", "白银之城"));
        assert!(is_non_game_fallback_window("CabinetWClass", "SilverPalace"));
        assert!(!is_non_game_fallback_window("UnrealWindow", "Silver Palace"));
        assert!(!is_game_title("白银之城启动器"));
        assert!(!is_game_title("SilverPalaceLauncherCN"));
        assert!(!is_game_title("SilverPalaceMonitorCN"));
        assert!(!is_game_title("SilverPalace Crash Reporter"));
        assert!(!is_game_title("白银之城 · 寻迹图鉴"));
        assert!(!is_game_title("白银之城寻迹浮球"));
        assert!(!is_game_title("白银之城寻迹感应HUD"));
        assert!(!is_game_title("白银之城悬浮小地图"));
        assert!(is_self_window_title("白银之城悬浮小地图"));
        // zh-TW & en-US localized companion window titles must never be mistaken for the game
        assert!(is_game_title("白銀之城"));
        assert!(!is_game_title("白銀之城啟動器"));
        assert!(!is_game_title("白銀之城卸載"));
        for self_title in [
            "Silver Palace · Map Companion",
            "Silver Palace Quick Peek",
            "Silver Palace Floating Minimap",
            "Silver Palace Proximity HUD",
            "白銀之城 · 尋跡圖鑑",
            "白銀之城攻略大圖快覽",
            "白銀之城懸浮小地圖",
            "白銀之城尋跡感應",
            "白銀之城尋跡浮球",
            "白银之城攻略大图快览",
        ] {
            assert!(
                is_self_window_title(self_title),
                "Expected self window title to be recognized: {}",
                self_title
            );
            assert!(
                !is_game_title(self_title),
                "Self window title must never match is_game_title: {}",
                self_title
            );
        }
    }

    #[test]
    fn avx2_bgra_to_rgba_swizzle_matches_scalar_bit_exact() {
        // Test unaligned tail lengths (17 pixels = 68 bytes, 1080p = 1920*1080*4 bytes)
        for &pix_count in &[1usize, 7, 8, 15, 16, 17, 33, 256 * 256] {
            let mut bgra = vec![0u8; pix_count * 4];
            for i in 0..bgra.len() {
                bgra[i] = ((i.wrapping_mul(37).wrapping_add(13)) & 0xFF) as u8;
            }
            let mut dst = vec![0u8; pix_count * 4];
            swizzle_bgra_to_rgba_opaque(&bgra, &mut dst);
            for p in 0..pix_count {
                let o = p * 4;
                assert_eq!(dst[o], bgra[o + 2]);
                assert_eq!(dst[o + 1], bgra[o + 1]);
                assert_eq!(dst[o + 2], bgra[o]);
                assert_eq!(dst[o + 3], 255);
            }
        }
    }

    #[test]
    fn virtual_display_descriptor_detects_remote_adapters_only() {
        assert!(is_virtual_display_descriptor(
            "GameViewer Virtual Display Adapter",
            r"Root\GameViewerIddDriver"
        ));
        assert!(is_virtual_display_descriptor(
            "Parsec Virtual Display Adapter",
            r"ROOT\DISPLAY\0000"
        ));
        assert!(is_virtual_display_descriptor("Indirect Display", ""));
        assert!(!is_virtual_display_descriptor(
            "AMD Radeon RX 9070 XT",
            r"PCI\VEN_1002&DEV_7550"
        ));
        assert!(!is_virtual_display_descriptor(
            "NVIDIA GeForce RTX 4090",
            r"PCI\VEN_10DE&DEV_2684"
        ));
    }
}
