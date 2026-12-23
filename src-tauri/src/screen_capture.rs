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

/// Computes the exact top-left circular minimap capture box and nominal circle geometry
/// from a game client rectangle (empirically calibrated on 16:9 Silver Palace HUD:
/// cx = 0.1769 * ui_h, cy = 0.1316 * ui_h, r_inner = 0.0711 * ui_h).
pub fn compute_minimap_roi_spec(client: ScreenRect) -> MinimapRoiSpec {
    let cw = client.w.max(1);
    let ch = client.h.max(1);
    let ui_h = (ch as f32).min(cw as f32 * (9.0 / 16.0)).max(240.0);
    let r_inner = (0.0711 * ui_h).max(18.0);
    let cx_client = 0.1769 * ui_h;
    let cy_client = 0.1316 * ui_h;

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
    pub fn with_captured_bgra<R, F>(rect: ScreenRect, f: F) -> Result<R, String>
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
                    if (rect.w as usize) * (rect.h as usize) > 512 * 512 {
                        surf.release();
                    }
                    return Err("桌面局部快照 BitBlt 失败".to_string());
                }
                let _ = GdiFlush();
                let byte_len = (rect.w as usize) * (rect.h as usize) * 4;
                let slice = std::slice::from_raw_parts(surf.bits_ptr as *const u8, byte_len);
                let out = f(slice);
                // Keep thread-local DIBSection cached only for small minimap ROI captures (<= 512x512).
                // Release large full-desktop / full-window surfaces immediately so tokio worker threads
                // never retain 8-33 MB GDI bitmaps indefinitely under memory pressure.
                if (rect.w as usize) * (rect.h as usize) > 512 * 512 {
                    surf.release();
                }
                Ok(out)
            });

            ReleaseDC(ptr::null_mut(), screen_dc);
            res
        }
    }
}

/// Captures a specific physical-pixel rectangle into a caller-owned reusable `RgbaImage` buffer
/// (zero per-frame heap allocations when ROI dimensions stay constant at 8 Hz).
#[cfg(windows)]
pub fn capture_rect_rgba_reuse(rect: ScreenRect, reuse: &mut Option<RgbaImage>) -> Result<(), String> {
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
    gdi_surface::with_captured_bgra(rect, |bgra| {
        for (src, dst) in bgra.chunks_exact(4).zip(dst_buf.chunks_exact_mut(4)) {
            dst[0] = src[2];
            dst[1] = src[1];
            dst[2] = src[0];
            dst[3] = 255;
        }
    })
}

#[cfg(not(windows))]
pub fn capture_rect_rgba_reuse(
    _rect: ScreenRect,
    _reuse: &mut Option<RgbaImage>,
) -> Result<(), String> {
    Err("桌面快照仅在 Windows 平台受支持".to_string())
}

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
    title.contains("寻迹图鉴")
        || title.contains("地图悬浮助手")
        || title.contains("寻迹浮球")
        || title.contains("地图浮球")
        || title.contains("SilverPalaceMapCompanion")
}

#[cfg(windows)]
pub fn is_known_game_title(title: &str) -> bool {
    is_game_title(title)
}

#[cfg(windows)]
fn is_game_title(title: &str) -> bool {
    if is_self_title(title) {
        return false;
    }
    let lower = title.to_ascii_lowercase();
    if title.contains("启动器")
        || title.contains("卸载")
        || lower.contains("launcher")
        || lower.contains("monitor")
        || lower.contains("crash")
        || lower.contains("uninst")
    {
        return false;
    }
    title.contains("白银之城")
        || lower.contains("silver palace")
        || lower.contains("silverpalace")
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
    if matches!(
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
    ) {
        return true;
    }
    let lower = title.to_ascii_lowercase();
    lower.contains("google chrome")
        || lower.contains("microsoft edge")
        || lower.contains("firefox")
        || lower.contains("visual studio code")
        || lower.contains("windows powershell")
        || lower.contains("command prompt")
        || lower.contains("task manager")
        || title.contains("任务管理器")
        || title.contains("文件资源管理器")
        || title.contains("资源管理器")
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
        GetWindowLongPtrW, GetWindowRect, GetWindowTextW, IsIconic, IsWindowVisible, GWL_EXSTYLE,
        LWA_ALPHA, WS_EX_LAYERED, WS_EX_TRANSPARENT,
    };

    struct ZOrderWindow {
        hwnd: HWND,
        rect: ScreenRect,
        is_game: bool,
        is_iconic: bool,
        occludes: bool,
    }

    struct EnumCtx {
        windows: Vec<ZOrderWindow>,
    }

    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = &mut *(lparam as *mut EnumCtx);

        let mut title_buf = [0u16; 256];
        let tlen = GetWindowTextW(hwnd, title_buf.as_mut_ptr(), title_buf.len() as i32);
        let title = if tlen > 0 {
            String::from_utf16_lossy(&title_buf[..tlen as usize])
        } else {
            String::new()
        };

        let is_game = !title.is_empty() && is_game_title(&title);
        let visible = IsWindowVisible(hwnd) != 0;
        let iconic = IsIconic(hwnd) != 0;

        if is_game {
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
            ctx.windows.push(ZOrderWindow {
                hwnd,
                rect,
                is_game: true,
                is_iconic: iconic || !visible,
                occludes: false,
            });
            // Stop enumerating windows below the topmost game window.
            return 0;
        }

        if !visible || iconic || is_window_cloaked(hwnd) {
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

    let mut ctx = EnumCtx {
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
        EnumWindows, GetWindowTextW, IsIconic, IsWindowVisible,
    };

    struct FindGameHwndCtx {
        found: Option<isize>,
    }

    unsafe extern "system" fn find_game_hwnd_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = &mut *(lparam as *mut FindGameHwndCtx);
        if IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 || is_window_cloaked(hwnd) {
            return 1;
        }
        let mut title_buf = [0u16; 256];
        let tlen = GetWindowTextW(hwnd, title_buf.as_mut_ptr(), title_buf.len() as i32);
        if tlen <= 0 {
            return 1;
        }
        let title = String::from_utf16_lossy(&title_buf[..tlen as usize]);
        if is_game_title(&title) {
            if let Some(rc) = get_client_screen_rect(hwnd) {
                if rc.x > -16000 && rc.y > -16000 {
                    ctx.found = Some(hwnd as isize);
                    return 0;
                }
            }
        }
        1
    }

    let mut ctx = FindGameHwndCtx { found: None };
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
        EnumWindows, GetWindowTextW, IsIconic, IsWindowVisible,
    };

    struct FindGameCtx {
        found: Option<ScreenRect>,
    }

    unsafe extern "system" fn find_game_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = &mut *(lparam as *mut FindGameCtx);
        if IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
            return 1;
        }
        let mut title_buf = [0u16; 256];
        let tlen = GetWindowTextW(hwnd, title_buf.as_mut_ptr(), title_buf.len() as i32);
        if tlen <= 0 {
            return 1;
        }
        let title = String::from_utf16_lossy(&title_buf[..tlen as usize]);
        if is_game_title(&title) {
            if let Some(rc) = get_client_screen_rect(hwnd) {
                if rc.x > -16000 && rc.y > -16000 {
                    ctx.found = Some(rc);
                    return 0;
                }
            }
        }
        1
    }

    let mut ctx = FindGameCtx { found: None };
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
    fn game_title_filter_rejects_launcher_monitor_and_self_windows() {
        assert!(is_game_title("白银之城"));
        assert!(is_game_title("Silver Palace"));
        assert!(is_game_title("SilverPalace-Win64-Shipping"));
        assert!(!is_game_title("白银之城启动器"));
        assert!(!is_game_title("SilverPalaceLauncherCN"));
        assert!(!is_game_title("SilverPalaceMonitorCN"));
        assert!(!is_game_title("SilverPalace Crash Reporter"));
        assert!(!is_game_title("白银之城 · 寻迹图鉴"));
        assert!(!is_game_title("白银之城寻迹浮球"));
    }
}
