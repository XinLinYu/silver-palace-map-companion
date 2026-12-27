//! Pure external, zero-injection Windows.Graphics.Capture (WGC) & Win11 HDR detection backend.
//!
//! Uses only documented WinRT `Windows.Graphics.Capture` + Win32 `DisplayConfig` APIs.
//! Never accesses target process memory or installs system hooks, and requires zero admin rights.

#[cfg(not(windows))]
use crate::screen_capture::ScreenRect;
#[cfg(not(windows))]
use image::RgbaImage;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorHdrInfo {
    pub hdr_supported: bool,
    pub hdr_enabled: bool,
    /// Windows "SDR content brightness" white level in nits (typically 80..480, default 240).
    pub sdr_white_nits: u32,
}

impl Default for MonitorHdrInfo {
    fn default() -> Self {
        Self {
            hdr_supported: false,
            hdr_enabled: false,
            sdr_white_nits: 240,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WgcCapabilities {
    pub supported: bool,
    pub borderless_supported: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WgcCaptureMeta {
    pub hdr_tonemapped: bool,
    pub surface_width: u32,
    pub surface_height: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WgcStreamFrameMeta {
    pub seq: u64,
    pub captured_at: std::time::Instant,
    pub hdr_tonemapped: bool,
    pub surface_width: u32,
    pub surface_height: u32,
}

/// Pure IEEE 754 binary16 (half-float) to `f32` conversion (no extra crate required).
#[inline]
pub fn f16_to_f32(bits: u16) -> f32 {
    let sign = ((bits >> 15) as u32) << 31;
    let exp = ((bits >> 10) & 0x1f) as u32;
    let mant = (bits & 0x03ff) as u32;
    let out_bits = if exp == 0 {
        if mant == 0 {
            sign
        } else {
            // Subnormal half-float
            let mut m = mant;
            let mut e: i32 = -14;
            while (m & 0x0400) == 0 {
                m <<= 1;
                e -= 1;
            }
            m &= 0x03ff;
            let f_exp = ((e + 127) as u32) << 23;
            sign | f_exp | (m << 13)
        }
    } else if exp == 31 {
        // Inf / NaN
        sign | 0x7f80_0000 | (mant << 13)
    } else {
        let f_exp = (exp + (127 - 15)) << 23;
        sign | f_exp | (mant << 13)
    };
    f32::from_bits(out_bits)
}

/// Converts a single linear scRGB component (where 1.0 = 80 nits, SDR UI white = `sdr_white_nits / 80.0`)
/// into an sRGB `u8` pixel value with highlight-preserving soft roll-off above SDR white.
#[inline]
pub fn scrgb_channel_to_srgb_u8(linear_scrgb: f32, sdr_linear_white: f32) -> u8 {
    if !linear_scrgb.is_finite() || linear_scrgb <= 0.0 {
        return 0;
    }
    let scale = sdr_linear_white.max(0.5);
    let norm = linear_scrgb / scale;
    // Keep SDR UI [0.0 .. 0.92] exact so gold player chevron & metallic bezel colors match SDR!
    // Soft-knee roll-off only above 0.92 so HDR highlights stay smooth instead of hard-clipping.
    let mapped = if norm <= 0.92 {
        norm
    } else {
        let excess = norm - 0.92;
        0.92 + 0.08 * (excess / (excess + 0.08))
    };
    let clamped = mapped.clamp(0.0, 1.0);
    let srgb = if clamped <= 0.003_130_8 {
        clamped * 12.92
    } else {
        1.055 * clamped.powf(1.0 / 2.4) - 0.055
    };
    (srgb * 255.0 + 0.5).clamp(0.0, 255.0) as u8
}

/// Converts an `R16G16B16A16_FLOAT` linear scRGB pixel (8 bytes) to sRGB RGBA8.
#[inline]
pub fn tonemap_scrgb_f16_pixel(px8: &[u8], sdr_white_nits: u32) -> [u8; 4] {
    let sdr_linear_white = (sdr_white_nits.clamp(80, 600) as f32) / 80.0;
    let r = f16_to_f32(u16::from_le_bytes([px8[0], px8[1]]));
    let g = f16_to_f32(u16::from_le_bytes([px8[2], px8[3]]));
    let b = f16_to_f32(u16::from_le_bytes([px8[4], px8[5]]));
    [
        scrgb_channel_to_srgb_u8(r, sdr_linear_white),
        scrgb_channel_to_srgb_u8(g, sdr_linear_white),
        scrgb_channel_to_srgb_u8(b, sdr_linear_white),
        255,
    ]
}

static SCRGB_LUT_CACHE: Mutex<Option<(u32, Arc<[u8; 65536]>)>> = Mutex::new(None);

/// Returns a cached 64 KB direct `u16(f16) -> sRGB u8` lookup table for `sdr_white_nits`,
/// eliminating 3× `f32::powf` per pixel (~40× faster on 4K/2K HDR captures with bit-exact output).
pub fn get_scrgb_f16_srgb_lut(sdr_white_nits: u32) -> Arc<[u8; 65536]> {
    let nits = sdr_white_nits.clamp(80, 600);
    if let Ok(guard) = SCRGB_LUT_CACHE.lock() {
        if let Some((cached_nits, ref lut)) = *guard {
            if cached_nits == nits {
                return lut.clone();
            }
        }
    }
    let sdr_linear_white = (nits as f32) / 80.0;
    let mut table = Box::new([0u8; 65536]);
    for bits in 0u32..=65535u32 {
        table[bits as usize] = scrgb_channel_to_srgb_u8(f16_to_f32(bits as u16), sdr_linear_white);
    }
    let arc_lut: Arc<[u8; 65536]> = Arc::from(table);
    if let Ok(mut guard) = SCRGB_LUT_CACHE.lock() {
        *guard = Some((nits, arc_lut.clone()));
    }
    arc_lut
}

#[cfg(windows)]
mod win_impl {
    use super::{
        get_scrgb_f16_srgb_lut, MonitorHdrInfo, WgcCapabilities, WgcCaptureMeta,
        WgcStreamFrameMeta,
    };
    use crate::screen_capture::ScreenRect;
    use image::RgbaImage;
    use std::ffi::c_void;
    use std::mem::size_of;
    use std::sync::{Arc, Condvar, Mutex, OnceLock};
    use std::time::{Duration, Instant};

    use windows::core::{h, Interface};
    use windows::Foundation::Metadata::ApiInformation;
    use windows::Foundation::TypedEventHandler;
    use windows::Graphics::Capture::{
        Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureItem,
        GraphicsCaptureSession,
    };
    use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
    use windows::Graphics::DirectX::DirectXPixelFormat;
    use windows::Graphics::SizeInt32;
    use windows::Win32::Devices::Display::{
        DisplayConfigGetDeviceInfo, GetDisplayConfigBufferSizes, QueryDisplayConfig,
        DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO,
        DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL, DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
        DISPLAYCONFIG_DEVICE_INFO_HEADER, DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO,
        DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_PATH_INFO, DISPLAYCONFIG_SDR_WHITE_LEVEL,
        DISPLAYCONFIG_SOURCE_DEVICE_NAME, QDC_ONLY_ACTIVE_PATHS,
    };
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL_11_0};
    use windows::Win32::Graphics::Direct3D11::{
        D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D, D3D11_BOX,
        D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAPPED_SUBRESOURCE,
        D3D11_MAP_READ, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
    };
    use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
    use windows::Win32::Graphics::Dxgi::Common::{
        DXGI_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_SAMPLE_DESC,
    };
    use windows::Win32::Graphics::Dxgi::IDXGIDevice;
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromRect, MONITORINFOEXW, MONITOR_DEFAULTTOPRIMARY,
    };
    use windows::Win32::System::Com::CoIncrementMTAUsage;
    use windows::Win32::System::WinRT::Direct3D11::{
        CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess,
    };
    use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
    use windows::Win32::UI::WindowsAndMessaging::{GetWindowRect, IsIconic, IsWindow};

    /// Anchors the Windows COM Multi-Threaded Apartment (MTA) for the lifetime of the process so
    /// WinRT WGC background callbacks never hit an MTA teardown (`0xc0000005`) when ephemeral
    /// Tokio `spawn_blocking` or test threads exit.
    fn ensure_process_mta() {
        static MTA_ANCHOR: OnceLock<usize> = OnceLock::new();
        let _ = MTA_ANCHOR.get_or_init(|| {
            unsafe { CoIncrementMTAUsage() }
                .map(|cookie| cookie.0 as usize)
                .unwrap_or(0)
        });
    }

    /// Queries whether WGC is supported and whether the OS supports hiding the yellow capture border.
    pub fn query_wgc_capabilities() -> WgcCapabilities {
        static CAPS: OnceLock<WgcCapabilities> = OnceLock::new();
        *CAPS.get_or_init(|| {
            ensure_process_mta();
            let supported = GraphicsCaptureSession::IsSupported().unwrap_or(false);
            let borderless_supported = if supported {
                ApiInformation::IsPropertyPresent(
                    h!("Windows.Graphics.Capture.GraphicsCaptureSession"),
                    h!("IsBorderRequired"),
                )
                .unwrap_or(false)
            } else {
                false
            };
            WgcCapabilities {
                supported,
                borderless_supported,
            }
        })
    }

    /// Queries per-monitor Windows HDR state & SDR white level (nits) for the monitor containing `rect`.
    /// Pure Win32 `QueryDisplayConfig` + `DisplayConfigGetDeviceInfo` (no GPU device needed),
    /// cached per-monitor handle for 2s so 8Hz tracking avoids repeated kernel display queries
    /// while still reacting promptly to Win+Alt+B HDR toggles.
    pub fn detect_monitor_hdr_info(rect: ScreenRect) -> MonitorHdrInfo {
        struct HdrCacheEntry {
            hmon_raw: isize,
            info: MonitorHdrInfo,
            checked_at: Instant,
        }
        static HDR_CACHE: OnceLock<Mutex<Option<HdrCacheEntry>>> = OnceLock::new();

        unsafe {
            let win_rc = RECT {
                left: rect.x,
                top: rect.y,
                right: rect.x.saturating_add(rect.w as i32),
                bottom: rect.y.saturating_add(rect.h as i32),
            };
            let hmon = MonitorFromRect(&win_rc, MONITOR_DEFAULTTOPRIMARY);
            if hmon.is_invalid() {
                return MonitorHdrInfo::default();
            }
            let hmon_raw = hmon.0 as isize;
            let cache_mutex = HDR_CACHE.get_or_init(|| Mutex::new(None));
            if let Ok(guard) = cache_mutex.lock() {
                if let Some(entry) = guard.as_ref() {
                    if entry.hmon_raw == hmon_raw
                        && entry.checked_at.elapsed() < Duration::from_secs(2)
                    {
                        return entry.info;
                    }
                }
            }

            let info = detect_monitor_hdr_info_uncached(hmon);
            if let Ok(mut guard) = cache_mutex.lock() {
                *guard = Some(HdrCacheEntry {
                    hmon_raw,
                    info,
                    checked_at: Instant::now(),
                });
            }
            info
        }
    }

    unsafe fn detect_monitor_hdr_info_uncached(
        hmon: windows::Win32::Graphics::Gdi::HMONITOR,
    ) -> MonitorHdrInfo {
        {
            let mut mi: MONITORINFOEXW = std::mem::zeroed();
            mi.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
            if !GetMonitorInfoW(hmon, &mut mi.monitorInfo as *mut _ as *mut _).as_bool() {
                return MonitorHdrInfo::default();
            }
            let target_dev = utf16_slice_to_string(&mi.szDevice);
            if target_dev.is_empty() {
                return MonitorHdrInfo::default();
            }

            let mut path_count = 0u32;
            let mut mode_count = 0u32;
            if GetDisplayConfigBufferSizes(
                QDC_ONLY_ACTIVE_PATHS,
                &mut path_count,
                &mut mode_count,
            )
            .0 != 0
                || path_count == 0
            {
                return MonitorHdrInfo::default();
            }

            let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); path_count as usize];
            let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); mode_count as usize];
            if QueryDisplayConfig(
                QDC_ONLY_ACTIVE_PATHS,
                &mut path_count,
                paths.as_mut_ptr(),
                &mut mode_count,
                modes.as_mut_ptr(),
                None,
            )
            .0 != 0
            {
                return MonitorHdrInfo::default();
            }

            for path in paths.iter().take(path_count as usize) {
                let mut src_name = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
                    header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                        r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                        size: size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
                        adapterId: path.sourceInfo.adapterId,
                        id: path.sourceInfo.id,
                    },
                    ..Default::default()
                };
                if DisplayConfigGetDeviceInfo(&mut src_name.header) != 0 {
                    continue;
                }
                let dev_name = utf16_slice_to_string(&src_name.viewGdiDeviceName);
                if !dev_name.eq_ignore_ascii_case(&target_dev) {
                    continue;
                }

                let mut color_info = DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO {
                    header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                        r#type: DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO,
                        size: size_of::<DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO>() as u32,
                        adapterId: path.targetInfo.adapterId,
                        id: path.targetInfo.id,
                    },
                    ..Default::default()
                };
                if DisplayConfigGetDeviceInfo(&mut color_info.header) != 0 {
                    return MonitorHdrInfo::default();
                }

                let flags = color_info.Anonymous.value;
                // Bit 0: advancedColorSupported, Bit 1: advancedColorEnabled,
                // Bit 2: wideColorEnforced (Win11 SDR Auto Color Management — NOT HDR!),
                // Bit 3: advancedColorForceDisabled.
                let wide_color_enforced = (flags & 0x04) != 0;
                let force_disabled = (flags & 0x08) != 0;
                let hdr_supported = (flags & 0x01) != 0 && !force_disabled;
                let hdr_enabled =
                    (flags & 0x02) != 0 && !wide_color_enforced && !force_disabled;

                let mut sdr_white_nits = 240u32;
                let mut sdr_info = DISPLAYCONFIG_SDR_WHITE_LEVEL {
                    header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                        r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL,
                        size: size_of::<DISPLAYCONFIG_SDR_WHITE_LEVEL>() as u32,
                        adapterId: path.targetInfo.adapterId,
                        id: path.targetInfo.id,
                    },
                    SDRWhiteLevel: 0,
                };
                if DisplayConfigGetDeviceInfo(&mut sdr_info.header) == 0
                    && sdr_info.SDRWhiteLevel >= 1000
                {
                    // SDRWhiteLevel is in 1/1000th multiples of 80 nits (1000 => 80 nits, 3000 => 240 nits)
                    sdr_white_nits = ((sdr_info.SDRWhiteLevel as u64 * 80) / 1000).clamp(80, 600) as u32;
                }

                return MonitorHdrInfo {
                    hdr_supported,
                    hdr_enabled,
                    sdr_white_nits,
                };
            }

            MonitorHdrInfo::default()
        }
    }

    fn utf16_slice_to_string(buf: &[u16]) -> String {
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        String::from_utf16_lossy(&buf[..len])
    }

    fn query_window_dwm_frame_rect(hwnd: HWND) -> Option<ScreenRect> {
        unsafe {
            let mut rc = RECT::default();
            let ok = DwmGetWindowAttribute(
                hwnd,
                DWMWA_EXTENDED_FRAME_BOUNDS,
                &mut rc as *mut RECT as *mut c_void,
                size_of::<RECT>() as u32,
            )
            .is_ok();
            if !ok && GetWindowRect(hwnd, &mut rc).is_err() {
                return None;
            }
            let w = (rc.right - rc.left).max(0) as u32;
            let h = (rc.bottom - rc.top).max(0) as u32;
            if w == 0 || h == 0 {
                return None;
            }
            Some(ScreenRect {
                x: rc.left,
                y: rc.top,
                w,
                h,
            })
        }
    }

    /// Reference-counted wrapper ensuring `Direct3D11CaptureFrame::Close()` runs ONLY after
    /// both the frame slot AND every active reader have released the frame (zero Use-After-Close).
    struct OwnedWgcFrame(Direct3D11CaptureFrame);

    impl Drop for OwnedWgcFrame {
        fn drop(&mut self) {
            let _ = self.0.Close();
        }
    }

    // Safety: COM is initialized MTA and Direct3D11CaptureFrame is an agile WinRT object.
    unsafe impl Send for OwnedWgcFrame {}
    unsafe impl Sync for OwnedWgcFrame {}

    struct FrameSlot {
        latest: Option<Arc<OwnedWgcFrame>>,
        seq: u64,
        arrived: Instant,
    }

    struct ActiveWgcSession {
        hwnd_raw: isize,
        use_hdr_format: bool,
        pool_size: SizeInt32,
        d3d_device: ID3D11Device,
        d3d_context: ID3D11DeviceContext,
        winrt_device: IDirect3DDevice,
        _item: GraphicsCaptureItem,
        frame_pool: Direct3D11CaptureFramePool,
        frame_arrived_token: i64,
        session: GraphicsCaptureSession,
        slot: Arc<(Mutex<FrameSlot>, Condvar)>,
        staging: Option<(ID3D11Texture2D, u32, u32, DXGI_FORMAT)>,
        last_used: Instant,
    }

    // Safety: COM is initialized MTA (COINIT_MULTITHREADED), the WinRT frame pool is created
    // free-threaded, and every D3D11/WGC access is serialized behind the single global Mutex.
    unsafe impl Send for ActiveWgcSession {}

    impl ActiveWgcSession {
        fn close_cleanly(&mut self) {
            // Strict Microsoft WGC teardown order: stop session -> detach callback -> release frames -> close pool
            let _ = self.session.Close();
            let _ = self.frame_pool.RemoveFrameArrived(self.frame_arrived_token);
            if let Ok(mut guard) = self.slot.0.lock() {
                guard.latest = None;
            }
            let _ = self.frame_pool.Close();
            self.staging = None;
        }

        fn ensure_staging(
            &mut self,
            w: u32,
            h: u32,
            fmt: DXGI_FORMAT,
        ) -> Result<ID3D11Texture2D, String> {
            if let Some((ref tex, sw, sh, sf)) = self.staging {
                if sw == w && sh == h && sf == fmt {
                    return Ok(tex.clone());
                }
            }
            let desc = D3D11_TEXTURE2D_DESC {
                Width: w,
                Height: h,
                MipLevels: 1,
                ArraySize: 1,
                Format: fmt,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Usage: D3D11_USAGE_STAGING,
                BindFlags: 0,
                CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                MiscFlags: 0,
            };
            let mut tex_out: Option<ID3D11Texture2D> = None;
            unsafe {
                self.d3d_device
                    .CreateTexture2D(&desc, None, Some(&mut tex_out))
                    .map_err(|e| format!("创建 WGC 暂存纹理失败: {}", e))?;
            }
            let tex = tex_out.ok_or_else(|| "创建 WGC 暂存纹理返回空".to_string())?;
            self.staging = Some((tex.clone(), w, h, fmt));
            Ok(tex)
        }
    }

    impl Drop for ActiveWgcSession {
        fn drop(&mut self) {
            self.close_cleanly();
        }
    }

    fn create_d3d_devices() -> Result<(ID3D11Device, ID3D11DeviceContext, IDirect3DDevice), String> {
        let mut device_opt: Option<ID3D11Device> = None;
        let mut ctx_opt: Option<ID3D11DeviceContext> = None;
        let feature_levels = [D3D_FEATURE_LEVEL_11_0];
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                windows::Win32::Foundation::HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&feature_levels),
                D3D11_SDK_VERSION,
                Some(&mut device_opt),
                None,
                Some(&mut ctx_opt),
            )
            .map_err(|e| format!("初始化 D3D11 设备失败: {}", e))?;
        }
        let d3d_device = device_opt.ok_or_else(|| "D3D11 设备为空".to_string())?;
        let d3d_context = ctx_opt.ok_or_else(|| "D3D11 上下文为空".to_string())?;
        let dxgi_device: IDXGIDevice = d3d_device
            .cast()
            .map_err(|e| format!("转换 IDXGIDevice 失败: {}", e))?;
        let inspectable = unsafe {
            CreateDirect3D11DeviceFromDXGIDevice(&dxgi_device)
                .map_err(|e| format!("创建 WinRT Direct3D 设备失败: {}", e))?
        };
        let winrt_device: IDirect3DDevice = inspectable
            .cast()
            .map_err(|e| format!("转换 IDirect3DDevice 失败: {}", e))?;
        Ok((d3d_device, d3d_context, winrt_device))
    }

    fn create_session_for_hwnd(
        hwnd_raw: isize,
        prefer_hdr_format: bool,
    ) -> Result<ActiveWgcSession, String> {
        let caps = query_wgc_capabilities();
        if !caps.supported {
            return Err("当前系统不支持 Windows.Graphics.Capture".to_string());
        }
        ensure_process_mta();

        let (d3d_device, d3d_context, winrt_device) = create_d3d_devices()?;
        let interop: IGraphicsCaptureItemInterop =
            windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()
                .map_err(|e| format!("获取 WGC Interop 工厂失败: {}", e))?;
        let hwnd = HWND(hwnd_raw as *mut c_void);
        let item: GraphicsCaptureItem = unsafe {
            interop
                .CreateForWindow(hwnd)
                .map_err(|e| format!("为目标窗口创建 WGC 捕获项失败: {}", e))?
        };
        let item_size = item
            .Size()
            .map_err(|e| format!("读取 WGC 窗口尺寸失败: {}", e))?;
        if item_size.Width <= 0 || item_size.Height <= 0 {
            return Err("目标窗口尺寸无效（可能已最小化）".to_string());
        }

        let (frame_pool, use_hdr_format) = if prefer_hdr_format {
            match Direct3D11CaptureFramePool::CreateFreeThreaded(
                &winrt_device,
                DirectXPixelFormat::R16G16B16A16Float,
                3,
                item_size,
            ) {
                Ok(p) => (p, true),
                Err(_) => {
                    let p = Direct3D11CaptureFramePool::CreateFreeThreaded(
                        &winrt_device,
                        DirectXPixelFormat::B8G8R8A8UIntNormalized,
                        3,
                        item_size,
                    )
                    .map_err(|e| format!("创建 WGC 帧池失败: {}", e))?;
                    (p, false)
                }
            }
        } else {
            let p = Direct3D11CaptureFramePool::CreateFreeThreaded(
                &winrt_device,
                DirectXPixelFormat::B8G8R8A8UIntNormalized,
                3,
                item_size,
            )
            .map_err(|e| format!("创建 WGC 帧池失败: {}", e))?;
            (p, false)
        };

        let slot = Arc::new((
            Mutex::new(FrameSlot {
                latest: None,
                seq: 0,
                arrived: Instant::now(),
            }),
            Condvar::new(),
        ));
        let slot_cb = slot.clone();
        let frame_arrived_token = frame_pool
            .FrameArrived(&TypedEventHandler::<Direct3D11CaptureFramePool, _>::new(
                move |pool_opt, _| {
                    if let Some(pool) = pool_opt.as_ref() {
                        let mut newest: Option<Direct3D11CaptureFrame> = None;
                        while let Ok(f) = pool.TryGetNextFrame() {
                            if let Some(prev) = newest.replace(f) {
                                let _ = prev.Close();
                            }
                        }
                        if let Some(frame) = newest {
                            let wrapped = Arc::new(OwnedWgcFrame(frame));
                            if let Ok(mut guard) = slot_cb.0.lock() {
                                guard.latest = Some(wrapped);
                                guard.arrived = Instant::now();
                                guard.seq = guard.seq.wrapping_add(1);
                                slot_cb.1.notify_all();
                            }
                        }
                    }
                    Ok(())
                },
            ))
            .map_err(|e| format!("绑定 WGC 帧回调失败: {}", e))?;

        let session = frame_pool
            .CreateCaptureSession(&item)
            .map_err(|e| format!("创建 WGC 捕获会话失败: {}", e))?;
        let _ = session.SetIsCursorCaptureEnabled(false);
        if caps.borderless_supported {
            let _ = session.SetIsBorderRequired(false);
        }
        session
            .StartCapture()
            .map_err(|e| format!("启动 WGC 捕获失败: {}", e))?;

        Ok(ActiveWgcSession {
            hwnd_raw,
            use_hdr_format,
            pool_size: item_size,
            d3d_device,
            d3d_context,
            winrt_device,
            _item: item,
            frame_pool,
            frame_arrived_token,
            session,
            slot,
            staging: None,
            last_used: Instant::now(),
        })
    }

    static WGC_SESSION: Mutex<Option<ActiveWgcSession>> = Mutex::new(None);

    /// Explicitly drops the shared WGC session from any thread so D3D11 textures and background
    /// `FrameArrived` callbacks stop immediately when tracking pauses or switches back to GDI.
    pub fn release_wgc_session() {
        if let Ok(mut guard) = WGC_SESSION.lock() {
            *guard = None;
        }
    }

    /// Alias kept for callers releasing WGC capture resources.
    pub fn release_thread_wgc_session() {
        release_wgc_session();
    }

    /// Captures a physical screen rectangle (`capture_rect`) directly from a target window's WGC
    /// surface (even if our own companion window overlays it), writing into `dst_buf`.
    pub fn capture_window_screen_rect_rgba_reuse(
        hwnd_raw: isize,
        capture_rect: ScreenRect,
        hdr_info: MonitorHdrInfo,
        dst_buf: &mut Option<RgbaImage>,
    ) -> Result<WgcCaptureMeta, String> {
        let meta = capture_window_screen_rect_internal(
            hwnd_raw,
            capture_rect,
            hdr_info,
            None,
            Duration::from_millis(260),
            dst_buf,
        )?
        .ok_or_else(|| "WGC 暂未产出新帧".to_string())?;
        Ok(WgcCaptureMeta {
            hdr_tonemapped: meta.hdr_tonemapped,
            surface_width: meta.surface_width,
            surface_height: meta.surface_height,
        })
    }

    /// Waits on the existing WGC frame-pool `Condvar` until a newer frame (`seq != last_seq`)
    /// arrives within `timeout`, then reads back only `capture_rect` (ideal for 60fps QTE loops).
    /// Returns `Ok(None)` when no fresh frame arrived before `timeout`.
    pub fn wait_next_wgc_crop_rgba(
        hwnd_raw: isize,
        capture_rect: ScreenRect,
        hdr_info: MonitorHdrInfo,
        last_seq: u64,
        timeout: Duration,
        dst_buf: &mut Option<RgbaImage>,
    ) -> Result<Option<WgcStreamFrameMeta>, String> {
        capture_window_screen_rect_internal(
            hwnd_raw,
            capture_rect,
            hdr_info,
            Some(last_seq),
            timeout,
            dst_buf,
        )
    }

    fn capture_window_screen_rect_internal(
        hwnd_raw: isize,
        capture_rect: ScreenRect,
        hdr_info: MonitorHdrInfo,
        wait_after_seq: Option<u64>,
        wait_timeout: Duration,
        dst_buf: &mut Option<RgbaImage>,
    ) -> Result<Option<WgcStreamFrameMeta>, String> {
        if hwnd_raw == 0 || capture_rect.w == 0 || capture_rect.h == 0 {
            return Err("无效的 WGC 捕获参数".to_string());
        }

        let hwnd = HWND(hwnd_raw as *mut c_void);
        if unsafe { !IsWindow(Some(hwnd)).as_bool() || IsIconic(hwnd).as_bool() } {
            release_wgc_session();
            return Err("目标游戏窗口已关闭或最小化".to_string());
        }
        let frame_rect = query_window_dwm_frame_rect(hwnd)
            .ok_or_else(|| "无法读取目标窗口边界".to_string())?;

        let mut opt = WGC_SESSION
            .lock()
            .map_err(|_| "WGC 会话锁异常".to_string())?;
        let want_hdr = hdr_info.hdr_enabled;

        let need_recreate = match opt.as_ref() {
            None => true,
            Some(s) => {
                s.hwnd_raw != hwnd_raw
                    || s.use_hdr_format != want_hdr
                    || s.last_used.elapsed() > Duration::from_secs(12)
            }
        };
        if need_recreate {
            *opt = None;
            *opt = Some(create_session_for_hwnd(hwnd_raw, want_hdr)?);
        }

        let session = opt.as_mut().unwrap();
        session.last_used = Instant::now();

        let (frame_opt, frame_seq, captured_at) = {
            let (ref lock, ref cvar) = *session.slot;
            let mut guard = lock
                .lock()
                .map_err(|_| "WGC 帧槽锁异常".to_string())?;
            let need_wait = |g: &FrameSlot| -> bool {
                match wait_after_seq {
                    Some(prev) => g.latest.is_none() || g.seq == prev,
                    None => g.latest.is_none(),
                }
            };
            if need_wait(&guard) {
                let deadline = Instant::now() + wait_timeout;
                while need_wait(&guard) {
                    let rem = deadline.saturating_duration_since(Instant::now());
                    if rem.is_zero() {
                        break;
                    }
                    let (g2, _) = cvar
                        .wait_timeout(guard, rem)
                        .map_err(|_| "等待 WGC 帧异常".to_string())?;
                    guard = g2;
                }
            }
            if wait_after_seq.is_some_and(|prev| guard.seq == prev) {
                (None, guard.seq, guard.arrived)
            } else {
                (guard.latest.clone(), guard.seq, guard.arrived)
            }
        };

        let Some(frame) = frame_opt else {
            if wait_after_seq.is_none() {
                *opt = None;
            }
            return Ok(None);
        };

        let content_size = frame
            .0
            .ContentSize()
            .map_err(|e| format!("读取 WGC 帧尺寸失败: {}", e))?;
        if content_size.Width <= 0 || content_size.Height <= 0 {
            return Err("WGC 帧尺寸为空".to_string());
        }

        let surface = frame
            .0
            .Surface()
            .map_err(|e| format!("读取 WGC 表面失败: {}", e))?;
        let access: IDirect3DDxgiInterfaceAccess = surface
            .cast()
            .map_err(|e| format!("获取 DXGI 表面接口失败: {}", e))?;
        let src_tex: ID3D11Texture2D = unsafe {
            access
                .GetInterface()
                .map_err(|e| format!("提取 D3D11 纹理失败: {}", e))?
        };

        let mut src_desc = D3D11_TEXTURE2D_DESC::default();
        unsafe {
            src_tex.GetDesc(&mut src_desc);
        }
        let surf_w = (content_size.Width as u32).min(src_desc.Width);
        let surf_h = (content_size.Height as u32).min(src_desc.Height);
        if surf_w == 0 || surf_h == 0 {
            return Err("WGC 表面有效尺寸为 0".to_string());
        }

        // Map screen-space capture_rect into window-frame surface coordinates, accounting for any
        // DWM DPI virtualization ratio when `surf_w/h` differs from `frame_rect.w/h`.
        let scale_x = surf_w as f64 / frame_rect.w.max(1) as f64;
        let scale_y = surf_h as f64 / frame_rect.h.max(1) as f64;
        let rel_x_raw = capture_rect.x - frame_rect.x;
        let rel_y_raw = capture_rect.y - frame_rect.y;
        let rel_x = (rel_x_raw as f64 * scale_x).round() as i32;
        let rel_y = (rel_y_raw as f64 * scale_y).round() as i32;
        let req_surf_w = ((capture_rect.w as f64 * scale_x).round() as i32).max(1);
        let req_surf_h = ((capture_rect.h as f64 * scale_y).round() as i32).max(1);

        let src_x0 = rel_x.max(0) as u32;
        let src_y0 = rel_y.max(0) as u32;
        let src_x1 = (rel_x + req_surf_w).clamp(0, surf_w as i32) as u32;
        let src_y1 = (rel_y + req_surf_h).clamp(0, surf_h as i32) as u32;
        let copy_w = src_x1.saturating_sub(src_x0);
        let copy_h = src_y1.saturating_sub(src_y0);
        if copy_w == 0 || copy_h == 0 {
            return Err("目标区域超出 WGC 窗口表面范围".to_string());
        }

        let actual_fmt = src_desc.Format;
        let is_f16 = actual_fmt == DXGI_FORMAT_R16G16B16A16_FLOAT;
        if !is_f16 && actual_fmt != DXGI_FORMAT_B8G8R8A8_UNORM {
            return Err(format!("不支持的 WGC 像素格式: {:?}", actual_fmt));
        }

        let staging = session.ensure_staging(copy_w, copy_h, actual_fmt)?;
        let src_box = D3D11_BOX {
            left: src_x0,
            top: src_y0,
            front: 0,
            right: src_x1,
            bottom: src_y1,
            back: 1,
        };

        unsafe {
            session.d3d_context.CopySubresourceRegion(
                &staging,
                0,
                0,
                0,
                0,
                &src_tex,
                0,
                Some(&src_box),
            );
        }

        let out_w = req_surf_w as u32;
        let out_h = req_surf_h as u32;
        let needs_dpi_resample = out_w != capture_rect.w || out_h != capture_rect.h;
        let mut temp_scaled_buf: Option<RgbaImage> = None;
        let target_buf: &mut Option<RgbaImage> = if needs_dpi_resample {
            &mut temp_scaled_buf
        } else {
            &mut *dst_buf
        };
        let need_alloc = target_buf
            .as_ref()
            .map(|img| img.width() != out_w || img.height() != out_h)
            .unwrap_or(true);
        if need_alloc {
            *target_buf = Some(RgbaImage::new(out_w, out_h));
        }
        let out_img = target_buf.as_mut().unwrap();
        let dst_raw = out_img.as_mut();
        let dst_off_x = (src_x0 as i32 - rel_x).max(0) as usize;
        let dst_off_y = (src_y0 as i32 - rel_y).max(0) as usize;
        if copy_w < out_w || copy_h < out_h {
            dst_raw.fill(0);
        }

        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        unsafe {
            session
                .d3d_context
                .Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                .map_err(|e| format!("映射 WGC 暂存纹理失败: {}", e))?;
        }

        let row_pitch = mapped.RowPitch as usize;
        let base_ptr = mapped.pData as *const u8;
        let dst_stride = out_w as usize * 4;

        if !base_ptr.is_null() {
            if is_f16 {
                let lut = get_scrgb_f16_srgb_lut(hdr_info.sdr_white_nits);
                for y in 0..copy_h as usize {
                    let src_row = unsafe {
                        std::slice::from_raw_parts(
                            base_ptr.add(y * row_pitch),
                            copy_w as usize * 8,
                        )
                    };
                    let dst_row_start = (dst_off_y + y) * dst_stride + dst_off_x * 4;
                    let dst_row =
                        &mut dst_raw[dst_row_start..dst_row_start + copy_w as usize * 4];
                    for (src_px, dst_px) in
                        src_row.chunks_exact(8).zip(dst_row.chunks_exact_mut(4))
                    {
                        let r_bits = u16::from_le_bytes([src_px[0], src_px[1]]) as usize;
                        let g_bits = u16::from_le_bytes([src_px[2], src_px[3]]) as usize;
                        let b_bits = u16::from_le_bytes([src_px[4], src_px[5]]) as usize;
                        dst_px[0] = lut[r_bits];
                        dst_px[1] = lut[g_bits];
                        dst_px[2] = lut[b_bits];
                        dst_px[3] = 255;
                    }
                }
            } else {
                for y in 0..copy_h as usize {
                    let src_row = unsafe {
                        std::slice::from_raw_parts(
                            base_ptr.add(y * row_pitch),
                            copy_w as usize * 4,
                        )
                    };
                    let dst_row_start = (dst_off_y + y) * dst_stride + dst_off_x * 4;
                    let dst_row =
                        &mut dst_raw[dst_row_start..dst_row_start + copy_w as usize * 4];
                    for (src_px, dst_px) in
                        src_row.chunks_exact(4).zip(dst_row.chunks_exact_mut(4))
                    {
                        // BGRA -> RGBA
                        dst_px[0] = src_px[2];
                        dst_px[1] = src_px[1];
                        dst_px[2] = src_px[0];
                        dst_px[3] = 255;
                    }
                }
            }
        }

        unsafe {
            session.d3d_context.Unmap(&staging, 0);
        }

        if let Some(raw_scaled) = temp_scaled_buf {
            let resampled = image::imageops::resize(
                &raw_scaled,
                capture_rect.w,
                capture_rect.h,
                image::imageops::FilterType::Triangle,
            );
            *dst_buf = Some(resampled);
        }

        // Release large one-shot staging textures (e.g. full-screen 4K Alt+S) so VRAM stays lean,
        // while keeping active streaming sessions (`wait_after_seq.is_some()`, e.g. minigame loop)
        // cached until `release_wgc_session()` tears down the session.
        if wait_after_seq.is_none() && (copy_w as usize) * (copy_h as usize) > 512 * 512 {
            session.staging = None;
        }

        drop(src_tex);
        drop(access);
        drop(surface);
        drop(frame);

        // Reconcile capture pool AFTER releasing our frame reference if target window resized
        if content_size.Width != session.pool_size.Width
            || content_size.Height != session.pool_size.Height
        {
            if let Ok(mut guard) = session.slot.0.lock() {
                guard.latest = None;
            }
            let px_fmt = if session.use_hdr_format {
                DirectXPixelFormat::R16G16B16A16Float
            } else {
                DirectXPixelFormat::B8G8R8A8UIntNormalized
            };
            if session
                .frame_pool
                .Recreate(&session.winrt_device, px_fmt, 3, content_size)
                .is_ok()
            {
                session.pool_size = content_size;
            }
        }

        Ok(Some(WgcStreamFrameMeta {
            seq: frame_seq,
            captured_at,
            hdr_tonemapped: is_f16,
            surface_width: surf_w,
            surface_height: surf_h,
        }))
    }
}

#[cfg(windows)]
pub use win_impl::{
    capture_window_screen_rect_rgba_reuse, detect_monitor_hdr_info, query_wgc_capabilities,
    release_thread_wgc_session, release_wgc_session, wait_next_wgc_crop_rgba,
};

#[cfg(not(windows))]
pub fn query_wgc_capabilities() -> WgcCapabilities {
    WgcCapabilities {
        supported: false,
        borderless_supported: false,
    }
}

#[cfg(not(windows))]
pub fn detect_monitor_hdr_info(_rect: ScreenRect) -> MonitorHdrInfo {
    MonitorHdrInfo::default()
}

#[cfg(not(windows))]
pub fn release_wgc_session() {}

#[cfg(not(windows))]
pub fn release_thread_wgc_session() {}

#[cfg(not(windows))]
pub fn capture_window_screen_rect_rgba_reuse(
    _hwnd_raw: isize,
    _capture_rect: ScreenRect,
    _hdr_info: MonitorHdrInfo,
    _dst_buf: &mut Option<RgbaImage>,
) -> Result<WgcCaptureMeta, String> {
    Err("WGC 捕获仅在 Windows 平台受支持".to_string())
}

#[cfg(not(windows))]
pub fn wait_next_wgc_crop_rgba(
    _hwnd_raw: isize,
    _capture_rect: ScreenRect,
    _hdr_info: MonitorHdrInfo,
    _last_seq: u64,
    _timeout: std::time::Duration,
    _dst_buf: &mut Option<RgbaImage>,
) -> Result<Option<WgcStreamFrameMeta>, String> {
    Err("WGC 捕获仅在 Windows 平台受支持".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(windows)]
    use crate::screen_capture::ScreenRect;

    #[test]
    fn f16_decoder_handles_common_and_subnormal_values() {
        assert_eq!(f16_to_f32(0x0000), 0.0);
        assert!((f16_to_f32(0x3C00) - 1.0).abs() < 1e-6);
        assert!((f16_to_f32(0x4000) - 2.0).abs() < 1e-6);
        assert!((f16_to_f32(0x4200) - 3.0).abs() < 1e-6);
        assert!((f16_to_f32(0x3800) - 0.5).abs() < 1e-6);
        assert!(f16_to_f32(0x0001) > 0.0 && f16_to_f32(0x0001) < 1e-6);
    }

    #[test]
    fn hdr_scrgb_tonemap_preserves_sdr_gold_chevron_color_at_240_nits() {
        // An SDR gold pixel (~240, 212, 130) encoded in Windows HDR at 240 nits (3.0 linear)
        let sdr_linear = |v: f32| -> f32 {
            let s = v / 255.0;
            if s <= 0.04045 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            }
        };
        let sdr_white_lin = 240.0 / 80.0; // 3.0
        let r = scrgb_channel_to_srgb_u8(sdr_linear(240.0) * sdr_white_lin, sdr_white_lin);
        let g = scrgb_channel_to_srgb_u8(sdr_linear(212.0) * sdr_white_lin, sdr_white_lin);
        let b = scrgb_channel_to_srgb_u8(sdr_linear(130.0) * sdr_white_lin, sdr_white_lin);
        assert!((r as i32 - 240).abs() <= 2, "got r={}", r);
        assert!((g as i32 - 212).abs() <= 2, "got g={}", g);
        assert!((b as i32 - 130).abs() <= 2, "got b={}", b);
        // Specular HDR highlight (e.g. 1000 nits = 12.5 linear) rolls off smoothly without overflow
        let bright = scrgb_channel_to_srgb_u8(12.5, sdr_white_lin);
        assert!(bright >= 245);
    }

    #[test]
    fn hdr_scrgb_lut_matches_scalar_tonemap_bit_exact_and_is_fast() {
        let lut = get_scrgb_f16_srgb_lut(240);
        let sdr_white_lin = 240.0 / 80.0;
        for bits in (0u32..=65535u32).step_by(17) {
            let expected = scrgb_channel_to_srgb_u8(f16_to_f32(bits as u16), sdr_white_lin);
            assert_eq!(lut[bits as usize], expected, "LUT mismatch at bits=0x{:04x}", bits);
        }

        // Benchmark 1920x1080 HDR f16 -> sRGB conversion using the LUT
        let pixels = 1920usize * 1080usize;
        let src: Vec<u16> = (0..pixels * 4).map(|i| ((i * 37) & 0x4bff) as u16).collect();
        let mut dst = vec![0u8; pixels * 4];
        let t0 = std::time::Instant::now();
        for (s, d) in src.chunks_exact(4).zip(dst.chunks_exact_mut(4)) {
            d[0] = lut[s[0] as usize];
            d[1] = lut[s[1] as usize];
            d[2] = lut[s[2] as usize];
            d[3] = 255;
        }
        let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
        println!("1080p HDR f16 LUT tonemap: {:.2}ms", elapsed_ms);
        assert!(elapsed_ms < 45.0, "1080p LUT tonemap too slow: {:.2}ms", elapsed_ms);
    }

    #[cfg(windows)]
    #[test]
    fn live_wgc_window_capture_aligns_with_gdi_and_sees_through_occlusion() {
        let _gui_guard = crate::screen_capture::test_gui_lock();
        use std::ffi::c_void;
        use std::ptr;
        use windows_sys::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
        use windows_sys::Win32::Graphics::Gdi::{
            BeginPaint, CreateSolidBrush, DeleteObject, EndPaint, FillRect, InvalidateRect,
            UpdateWindow, PAINTSTRUCT,
        };
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetWindowRect,
            PeekMessageW, RegisterClassW, ShowWindow, TranslateMessage, MSG, PM_REMOVE,
            SW_SHOWNOACTIVATE, WM_PAINT, WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
            WS_EX_TOPMOST, WS_POPUP,
        };

        let caps = query_wgc_capabilities();
        if !caps.supported {
            return;
        }

        // Paint a distinct crimson/teal checkerboard target popup window
        unsafe extern "system" fn target_proc(
            hwnd: HWND,
            msg: u32,
            wparam: WPARAM,
            lparam: LPARAM,
        ) -> LRESULT {
            if msg == WM_PAINT {
                let mut ps: PAINTSTRUCT = std::mem::zeroed();
                let hdc = BeginPaint(hwnd, &mut ps);
                let red = CreateSolidBrush(0x0028_30D8 as COLORREF); // BGR => R=216, G=48, B=40
                let teal = CreateSolidBrush(0x00C8_B420 as COLORREF); // BGR => R=32, G=180, B=200
                let left_rc = RECT { left: 0, top: 0, right: 120, bottom: 240 };
                let right_rc = RECT { left: 120, top: 0, right: 240, bottom: 240 };
                FillRect(hdc, &left_rc, red);
                FillRect(hdc, &right_rc, teal);
                DeleteObject(red as *mut c_void);
                DeleteObject(teal as *mut c_void);
                EndPaint(hwnd, &ps);
                return 0;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }

        unsafe extern "system" fn cover_proc(
            hwnd: HWND,
            msg: u32,
            wparam: WPARAM,
            lparam: LPARAM,
        ) -> LRESULT {
            if msg == WM_PAINT {
                let mut ps: PAINTSTRUCT = std::mem::zeroed();
                let hdc = BeginPaint(hwnd, &mut ps);
                let green = CreateSolidBrush(0x0030_DC30 as COLORREF); // BGR => R=48, G=220, B=48
                let full_rc = RECT { left: 0, top: 0, right: 260, bottom: 260 };
                FillRect(hdc, &full_rc, green);
                DeleteObject(green as *mut c_void);
                EndPaint(hwnd, &ps);
                return 0;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }

        let pump = || unsafe {
            let mut m: MSG = std::mem::zeroed();
            while PeekMessageW(&mut m, ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        };

        unsafe {
            let hinst: *mut c_void = ptr::null_mut();
            let cls_target: Vec<u16> = format!("SpWgcTargetTest_{}\0", std::process::id())
                .encode_utf16()
                .collect();
            let cls_cover: Vec<u16> = format!("SpWgcCoverTest_{}\0", std::process::id())
                .encode_utf16()
                .collect();

            let mut wc1: WNDCLASSW = std::mem::zeroed();
            wc1.lpfnWndProc = Some(target_proc);
            wc1.hInstance = hinst;
            wc1.lpszClassName = cls_target.as_ptr();
            RegisterClassW(&wc1);

            let mut wc2: WNDCLASSW = std::mem::zeroed();
            wc2.lpfnWndProc = Some(cover_proc);
            wc2.hInstance = hinst;
            wc2.lpszClassName = cls_cover.as_ptr();
            RegisterClassW(&wc2);

            let target = CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                cls_target.as_ptr(),
                cls_target.as_ptr(),
                WS_POPUP,
                60,
                60,
                240,
                240,
                ptr::null_mut(),
                ptr::null_mut(),
                hinst,
                ptr::null(),
            );
            assert!(!target.is_null(), "Failed to create WGC target test window");
            ShowWindow(target, SW_SHOWNOACTIVATE);
            InvalidateRect(target, ptr::null(), 1);
            UpdateWindow(target);

            // Place an opaque topmost green window completely ON TOP of target!
            let cover = CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                cls_cover.as_ptr(),
                cls_cover.as_ptr(),
                WS_POPUP,
                50,
                50,
                260,
                260,
                ptr::null_mut(),
                ptr::null_mut(),
                hinst,
                ptr::null(),
            );
            assert!(!cover.is_null(), "Failed to create cover window");
            ShowWindow(cover, SW_SHOWNOACTIVATE);
            InvalidateRect(cover, ptr::null(), 1);
            UpdateWindow(cover);
            for _ in 0..8 {
                pump();
                std::thread::sleep(std::time::Duration::from_millis(20));
            }

            let mut wr: RECT = std::mem::zeroed();
            assert_ne!(GetWindowRect(target, &mut wr), 0);
            let roi = ScreenRect {
                x: wr.left + 20,
                y: wr.top + 20,
                w: 200,
                h: 200,
            };

            // WGC MUST capture the occluded red/teal target underneath the topmost green cover!
            let mut wgc_buf = None;
            let meta = capture_window_screen_rect_rgba_reuse(
                target as isize,
                roi,
                MonitorHdrInfo::default(),
                &mut wgc_buf,
            )
            .expect("live WGC capture of occluded window must succeed");
            assert!(
                meta.surface_width >= 240 && meta.surface_height >= 240,
                "unexpected WGC surface size {}x{}",
                meta.surface_width,
                meta.surface_height
            );
            let img = wgc_buf.as_ref().unwrap();
            assert_eq!(img.width(), roi.w);
            assert_eq!(img.height(), roi.h);
            let left_px = img.get_pixel(30, 100); // left half => crimson
            let right_px = img.get_pixel(150, 100); // right half => teal
            println!(
                "WGC occluded capture ({}x{} -> {}x{}): left={:?}, right={:?}",
                meta.surface_width, meta.surface_height, img.width(), img.height(),
                left_px.0, right_px.0
            );
            assert!(
                left_px[0] > 180 && left_px[1] < 80 && left_px[2] < 80,
                "Expected crimson left half through occlusion, got {:?}",
                left_px.0
            );
            assert!(
                right_px[0] < 70 && right_px[1] > 150 && right_px[2] > 165,
                "Expected teal right half through occlusion, got {:?}",
                right_px.0
            );

            // Second capture reuses shared WGC session instantaneously (< 5ms)
            let t0 = std::time::Instant::now();
            for _ in 0..10 {
                capture_window_screen_rect_rgba_reuse(
                    target as isize,
                    roi,
                    MonitorHdrInfo::default(),
                    &mut wgc_buf,
                )
                .expect("cached WGC capture");
            }
            let avg_ms = t0.elapsed().as_secs_f64() * 1000.0 / 10.0;
            println!("WGC steady-state ROI capture avg={:.2}ms", avg_ms);
            assert!(avg_ms < 8.0, "WGC steady-state capture too slow: {:.2}ms", avg_ms);

            release_wgc_session();
            let _ = DestroyWindow(cover);
            let _ = DestroyWindow(target);
        }
    }

    #[cfg(windows)]
    #[test]
    fn display_config_hdr_query_and_wgc_capabilities_do_not_panic() {
        let caps = query_wgc_capabilities();
        let hdr = detect_monitor_hdr_info(ScreenRect {
            x: 0,
            y: 0,
            w: 1920,
            h: 1080,
        });
        println!("WGC caps={:?}, primary monitor HDR={:?}", caps, hdr);
        assert!(hdr.sdr_white_nits >= 80 && hdr.sdr_white_nits <= 600);
    }
}
