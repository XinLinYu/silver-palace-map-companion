use image::{imageops::FilterType, GrayImage, Luma, Rgba, RgbaImage};
use silver_palace_map_companion_lib::minimap_tracker::MinimapTrackerCore;
use silver_palace_map_companion_lib::pack_loader::{
    check_latest_upstream_sha, download_core_pack_direct_no_proxy, download_core_pack_for_ref,
    is_valid_git_sha, parse_pack_from_dir, read_installed_pack_ref,
};
use silver_palace_map_companion_lib::vision_sync::{
    extract_hud_minimap_patch, MapFeatureIndex, CANONICAL_HUD_R_INNER,
    CANONICAL_INDOOR_MAP_PX_PER_HUD_PX, CANONICAL_MAP_PX_PER_HUD_PX,
};
use std::collections::HashSet;
use std::path::PathBuf;

fn simulate_real_game_map_screen(
    base: &GrayImage,
    crop_x: u32,
    crop_y: u32,
    crop_w: u32,
    crop_h: u32,
    scr_w: u32,
    scr_h: u32,
) -> GrayImage {
    let sub = image::imageops::crop_imm(base, crop_x, crop_y, crop_w, crop_h).to_image();
    let mut scr = image::imageops::resize(&sub, scr_w, scr_h, FilterType::Triangle);

    let bx = (scr_w as f32 * 0.08) as u32;
    let by = (scr_h as f32 * 0.08) as u32;
    for y in 0..scr_h {
        for x in 0..scr_w {
            if x < bx || x >= scr_w - bx || y < by || y >= scr_h - by {
                scr.put_pixel(x, y, Luma([18]));
            }
        }
    }

    let mut seed: u64 = 0x517E_AA55_1234_9876;
    for _ in 0..12 {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        let cx = bx + 40 + ((seed >> 16) as u32 % (scr_w - bx * 2 - 80));
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        let cy = by + 40 + ((seed >> 16) as u32 % (scr_h - by * 2 - 80));
        for dy in -10i32..=10 {
            for dx in -10i32..=10 {
                if dx * dx + dy * dy <= 100 {
                    scr.put_pixel((cx as i32 + dx) as u32, (cy as i32 + dy) as u32, Luma([240]));
                }
            }
        }
    }
    scr
}

/// Simulates opening the in-game M map while underground in a sewer:
/// Dimmed real surface city streets fill the entire 1920x1080 screen, with the RGBA sewer
/// floor map alpha-composited on top (so >60% of the screen shows real surface streets!).
fn simulate_underground_over_surface_m_map(
    surface_gray: &GrayImage,
    surf_x: u32,
    surf_y: u32,
    surf_w: u32,
    surf_h: u32,
    floor_rgba: &RgbaImage,
    fl_x: u32,
    fl_y: u32,
    fl_w: u32,
    fl_h: u32,
    scr_w: u32,
    scr_h: u32,
) -> GrayImage {
    let surf_sub = image::imageops::crop_imm(surface_gray, surf_x, surf_y, surf_w, surf_h).to_image();
    let surf_resized = image::imageops::resize(&surf_sub, scr_w, scr_h, FilterType::Triangle);

    let fl_sub = image::imageops::crop_imm(floor_rgba, fl_x, fl_y, fl_w, fl_h).to_image();
    let fl_resized = image::imageops::resize(&fl_sub, scr_w, scr_h, FilterType::Triangle);

    let mut out = GrayImage::new(scr_w, scr_h);
    let bx = (scr_w as f32 * 0.07) as u32;
    let by = (scr_h as f32 * 0.07) as u32;

    for y in 0..scr_h {
        for x in 0..scr_w {
            if x < bx || x >= scr_w - bx || y < by || y >= scr_h - by {
                out.put_pixel(x, y, Luma([18]));
                continue;
            }
            // Dimmed surface street background (~55% brightness, just like underground map mode)
            let bg = (surf_resized.get_pixel(x, y).0[0] as f32) * 0.58;
            let fp = fl_resized.get_pixel(x, y).0;
            let alpha = fp[3] as f32 / 255.0;
            let fl_luma = (77.0 * fp[0] as f32 + 150.0 * fp[1] as f32 + 29.0 * fp[2] as f32) / 256.0;
            let mixed = (fl_luma * alpha + bg * (1.0 - alpha)).clamp(0.0, 255.0) as u8;
            out.put_pixel(x, y, Luma([mixed]));
        }
    }
    out
}

fn simulate_rotated_minimap(
    base: &GrayImage,
    center_x: f32,
    center_y: f32,
    map_px_per_mm_px: f32,
    heading_deg: f32,
    mm_size: u32,
) -> GrayImage {
    let mut out = GrayImage::from_pixel(mm_size, mm_size, Luma([16]));
    let half = mm_size as f32 * 0.5;
    let rad = heading_deg.to_radians();
    let cos_a = rad.cos();
    let sin_a = rad.sin();
    let r_max = half * 0.92;
    let bw = base.width() as i32;
    let bh = base.height() as i32;

    for y in 0..mm_size {
        let dy = y as f32 - half;
        for x in 0..mm_size {
            let dx = x as f32 - half;
            let dist = dx.hypot(dy);
            if dist > r_max {
                continue;
            }
            if dist < mm_size as f32 * 0.08 {
                out.put_pixel(x, y, Luma([245]));
                continue;
            }
            let mx = center_x + map_px_per_mm_px * (dx * cos_a - dy * sin_a);
            let my = center_y + map_px_per_mm_px * (dx * sin_a + dy * cos_a);
            let ix = mx.round() as i32;
            let iy = my.round() as i32;
            if ix >= 0 && iy >= 0 && ix < bw && iy < bh {
                out.put_pixel(x, y, *base.get_pixel(ix as u32, iy as u32));
            }
        }
    }
    out
}

#[tokio::test]
async fn live_upstream_sha_check_and_idempotent_pack_resync() {
    let tmp_dir = std::env::temp_dir().join(format!(
        "silver_palace_map_update_matrix_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&tmp_dir);

    // 1. Live SHA check both with default dual clients and pure no-proxy direct mode
    let sha_dual = check_latest_upstream_sha(false)
        .await
        .expect("dual-client check_latest_upstream_sha should resolve 40-char SHA");
    let sha_direct = check_latest_upstream_sha(true)
        .await
        .expect("no-proxy direct check_latest_upstream_sha should resolve 40-char SHA in China");
    assert!(is_valid_git_sha(&sha_dual), "invalid dual SHA: {}", sha_dual);
    assert!(is_valid_git_sha(&sha_direct), "invalid direct SHA: {}", sha_direct);
    assert_eq!(sha_dual, sha_direct, "dual and direct SHA must agree on upstream HEAD");

    // 2. Fresh download pinned to resolved SHA
    let first = download_core_pack_for_ref(&tmp_dir, Some(&sha_dual), |_| {})
        .await
        .expect("initial SHA-pinned pack download should succeed");
    assert!(first.pack.total_markers >= 1500);
    assert!(first.any_file_changed);
    assert!(first.map_images_changed);
    assert_eq!(
        read_installed_pack_ref(&tmp_dir).as_deref(),
        Some(sha_dual.as_str())
    );

    // 3. Re-sync at identical SHA without `.pack_ref` (first-run migration from legacy v1.1.0 cache)
    std::fs::remove_file(tmp_dir.join(".pack_ref")).unwrap();
    let bootstrap = download_core_pack_for_ref(&tmp_dir, Some(&sha_dual), |_| {})
        .await
        .expect("legacy bootstrap sync should succeed");
    assert!(
        !bootstrap.any_file_changed && !bootstrap.map_images_changed,
        "identical files must report zero changes (any={}, img={})",
        bootstrap.any_file_changed,
        bootstrap.map_images_changed
    );
    assert_eq!(
        read_installed_pack_ref(&tmp_dir).as_deref(),
        Some(sha_dual.as_str())
    );

    // 4. Data-only update (tamper data.js + old .pack_ref, keep map.webp & floors untouched)
    let data_js_path = tmp_dir.join("data.js");
    let orig_data_js = std::fs::read_to_string(&data_js_path).unwrap();
    let older_data_js = orig_data_js.replace("密码是3748", "旧版占位备注");
    assert_ne!(orig_data_js, older_data_js);
    std::fs::write(&data_js_path, &older_data_js).unwrap();
    std::fs::write(
        tmp_dir.join(".pack_ref"),
        "0000000000000000000000000000000000000001",
    )
    .unwrap();

    let data_only = download_core_pack_for_ref(&tmp_dir, Some(&sha_dual), |_| {})
        .await
        .expect("data-only update sync should succeed");
    assert!(data_only.any_file_changed, "data.js change must be detected");
    assert!(
        !data_only.map_images_changed,
        "pure data.js update must NOT trigger map_images_changed or vision rebuild"
    );
    let refreshed_sf = data_only
        .pack
        .markers
        .iter()
        .find(|m| m.id == "SF0006")
        .expect("SF0006 must exist after update");
    assert!(
        refreshed_sf.passwords.contains(&"3748".to_string()),
        "SF0006 passcode must be restored from upstream data.js"
    );
    assert_eq!(
        read_installed_pack_ref(&tmp_dir).as_deref(),
        Some(sha_dual.as_str())
    );

    // 5. Image update (tamper floor_11701.webp + old .pack_ref) -> MUST detect map_images_changed
    let floor_path = tmp_dir.join("assets").join("floors").join("floor_11701.webp");
    std::fs::write(&floor_path, b"OLD_FLOOR_BYTES").unwrap();
    std::fs::write(
        tmp_dir.join(".pack_ref"),
        "0000000000000000000000000000000000000002",
    )
    .unwrap();

    let img_update = download_core_pack_for_ref(&tmp_dir, Some(&sha_dual), |_| {})
        .await
        .expect("floor image update sync should succeed");
    assert!(img_update.any_file_changed);
    assert!(
        img_update.map_images_changed,
        "changed floor_11701.webp MUST set map_images_changed=true"
    );
    let restored_floor = std::fs::read(&floor_path).unwrap();
    assert!(
        restored_floor.len() > 1024 && &restored_floor[..4] == b"RIFF",
        "floor_11701.webp must be restored to valid WebP bytes"
    );

    // 6. Non-existent/rebased SHA fallback -> MUST cleanly fall back to `main` without error
    let fallback = download_core_pack_for_ref(
        &tmp_dir,
        Some("deadbeefdeadbeefdeadbeefdeadbeefdeadbeef"),
        |_| {},
    )
    .await
    .expect("invalid SHA must gracefully fall back to main");
    assert_eq!(fallback.installed_ref, "main");
    assert!(fallback.pack.total_markers >= 1500);

    let _ = std::fs::remove_dir_all(&tmp_dir);
    println!(
        "Comprehensive 6-scenario map update matrix PASSED: sha={}, markers={}",
        &sha_dual[..7],
        first.pack.total_markers
    );
}

#[tokio::test]
async fn real_gucia_pack_no_proxy_download_composite_sewers_and_minimap_tracking() {
    let tmp_dir = std::env::temp_dir().join("silver_palace_real_pack_v020_verify");
    let t_dl = std::time::Instant::now();
    let pack = download_core_pack_direct_no_proxy(&tmp_dir, |_| {})
        .await
        .expect("no_proxy domestic mirror download_core_pack should succeed without VPN");

    println!(
        "Direct no_proxy download succeeded in {} ms: {} markers, {} categories, {} regions, {} indoor scenes",
        t_dl.elapsed().as_millis(),
        pack.total_markers,
        pack.categories.len(),
        pack.regions.len(),
        pack.indoor.scenes.len()
    );

    assert!(pack.total_markers >= 1500);
    assert!(pack.categories.len() >= 6);
    assert!(pack.regions.len() >= 10);
    assert!(pack.indoor.scenes.len() >= 4);

    let all_pwds: Vec<String> = pack
        .markers
        .iter()
        .flat_map(|m| m.passwords.iter().cloned())
        .collect();
    assert!(all_pwds.len() >= 20);
    assert!(pack.markers.iter().all(|m| !m.resolved_region.is_empty()));

    let idx_cache = tmp_dir.join("feature_index_v3_test.bin");
    let _ = std::fs::remove_file(&idx_cache);
    let t_idx = std::time::Instant::now();
    let index = MapFeatureIndex::load_or_build(&pack, &idx_cache)
        .expect("build real MapFeatureIndex v3");
    println!(
        "Built real 6144x4096 + 7-floor RGBA-masked ORB index in {} ms",
        t_idx.elapsed().as_millis()
    );

    let surface_gray = image::open(tmp_dir.join("assets").join("map.webp"))
        .expect("open real map.webp")
        .to_luma8();
    assert_eq!(surface_gray.width(), 6144);
    assert_eq!(surface_gray.height(), 4096);

    // 1. Pure surface maps must 100% match surface (zero false indoor positives!)
    let surface_cases = [
        ("街道放大视野 (0.85x)", 3050u32, 1150u32, 1632u32, 918u32),
        ("城区中距视野 (1.40x)", 1800u32, 950u32, 2688u32, 1512u32),
        ("全城广角视野 (2.40x)", 900u32, 650u32, 4608u32, 2592u32),
        ("中心环塔地面区", 1800u32, 2000u32, 2100u32, 1181u32),
    ];

    for (label, cx, cy, cw, ch) in surface_cases {
        let scr = simulate_real_game_map_screen(&surface_gray, cx, cy, cw, ch, 1920, 1080);
        let res = index.match_viewport(&scr);
        assert!(
            res.matched && res.target_kind == "surface",
            "Pure surface [{}] failed or falsely matched indoor: {:?}",
            label,
            res
        );
        let rect = res.pixel_rect.unwrap();
        let err_center = ((0.5 * (rect[0] + rect[2])) - (cx as f64 + cw as f64 * 0.5))
            .hypot((0.5 * (rect[1] + rect[3])) - (cy as f64 + ch as f64 * 0.5));
        println!(
            "Pure Surface [{}] -> inliers={}, err={:.2}px, time={}ms",
            label, res.inliers, err_center, res.elapsed_ms
        );
        assert!(err_center < 10.0);
    }

    // 2. Native 4K surface
    let scr_4k = simulate_real_game_map_screen(&surface_gray, 2200, 1100, 2560, 1440, 3840, 2160);
    let res_4k = index.match_viewport(&scr_4k);
    assert!(res_4k.matched && res_4k.target_kind == "surface");

    // 3. CRITICAL BUG #4 REGRESSION: Real underground M map composited over dimmed surface city streets!
    // Even though >60% of screen pixels are real dimmed surface streets, matcher MUST select indoor & exact B1/B2 floor!
    let composite_sewer_cases = [
        ("current_indoor_116", "floor_11601", "assets/floors/floor_11601.webp", 520u32, 650u32, 1920u32, 1080u32),
        ("current_indoor_116", "floor_11602", "assets/floors/floor_11602.webp", 520u32, 650u32, 1920u32, 1080u32),
        ("current_indoor_117", "floor_11701", "assets/floors/floor_11701.webp", 40u32, 160u32, 920u32, 518u32),
        ("current_indoor_119", "floor_11901", "assets/floors/floor_11901.webp", 480u32, 140u32, 1600u32, 900u32),
    ];

    for (exp_scene, exp_floor, rel_img, fx, fy, fw, fh) in composite_sewer_cases {
        let fl_rgba = image::open(tmp_dir.join(rel_img))
            .expect("open real sewer floor webp")
            .to_rgba8();
        let composite = simulate_underground_over_surface_m_map(
            &surface_gray,
            1900,
            1400,
            2400,
            1350,
            &fl_rgba,
            fx,
            fy,
            fw,
            fh,
            1920,
            1080,
        );
        let res_fl = index.match_viewport(&composite);
        println!(
            "Composite Underground [{}] over real surface -> matched={}, kind={}, scene={:?}, floor={:?}, inliers={}, time={}ms",
            exp_floor,
            res_fl.matched,
            res_fl.target_kind,
            res_fl.scene_id,
            res_fl.floor_id,
            res_fl.inliers,
            res_fl.elapsed_ms
        );
        assert!(
            res_fl.matched,
            "Composite underground sewer {} failed to match",
            exp_floor
        );
        assert_eq!(
            res_fl.target_kind, "indoor",
            "Bug #4 regression: underground {} mistakenly matched surface!",
            exp_floor
        );
        assert_eq!(res_fl.scene_id.as_deref(), Some(exp_scene));
        assert_eq!(
            res_fl.floor_id.as_deref(),
            Some(exp_floor),
            "Multi-floor disambiguation picked wrong floor for {}",
            exp_floor
        );
    }

    // 4. Real rotated minimap localization on real 6144x4096 surface map (0 deg & 132 deg camera rotation)
    for &hdg in &[0.0f32, 132.0] {
        let mm = simulate_rotated_minimap(&surface_gray, 3420.0, 1680.0, 1.45, hdg, 300);
        let mres = index.match_minimap(&mm, None);
        assert!(
            mres.matched && mres.target_kind == "surface",
            "Real surface minimap failed at {} deg: {:?}",
            hdg,
            mres
        );
        let [px, py] = mres.map_pixel.unwrap();
        let err = (px - 3420.0).hypot(py - 1680.0);
        println!(
            "Real Surface Minimap [{} deg] -> inliers={}, err={:.2}px, heading={:.1} deg, time={}ms",
            hdg, mres.inliers, err, mres.heading_deg, mres.elapsed_ms
        );
        assert!(err < 6.0, "Real surface minimap error {:.2}px too large", err);
    }

    // 5. Cached index reload speed check
    let t_reload = std::time::Instant::now();
    let _reloaded = MapFeatureIndex::load_or_build(&pack, &idx_cache).expect("reload cached index");
    println!(
        "Reloaded cached feature_index_v3_test.bin + edge maps in {} ms",
        t_reload.elapsed().as_millis()
    );
}

fn cached_pack_dir() -> PathBuf {
    let appdata = std::env::var("APPDATA").expect("APPDATA env var missing");
    let dir = PathBuf::from(appdata)
        .join("com.silverpalace.mapcompanion")
        .join("pack-cache");
    assert!(
        dir.join("data.js").is_file() && dir.join("assets").join("map.webp").is_file(),
        "Cached real pack not found at {}",
        dir.display()
    );
    dir
}

fn sample_rgba_bilinear(img: &RgbaImage, x: f32, y: f32) -> [f32; 4] {
    let w = img.width() as i32;
    let h = img.height() as i32;
    let x0 = x.floor() as i32;
    let y0 = y.floor() as i32;
    let fx = x - x0 as f32;
    let fy = y - y0 as f32;
    let get = |px: i32, py: i32| -> [f32; 4] {
        if px < 0 || py < 0 || px >= w || py >= h {
            return [0.0, 0.0, 0.0, 0.0];
        }
        let p = img.get_pixel(px as u32, py as u32).0;
        [p[0] as f32, p[1] as f32, p[2] as f32, p[3] as f32]
    };
    let c00 = get(x0, y0);
    let c10 = get(x0 + 1, y0);
    let c01 = get(x0, y0 + 1);
    let c11 = get(x0 + 1, y0 + 1);
    let mut out = [0.0f32; 4];
    for i in 0..4 {
        let top = c00[i] + (c10[i] - c00[i]) * fx;
        let bot = c01[i] + (c11[i] - c01[i]) * fx;
        out[i] = top + (bot - top) * fy;
    }
    out
}

/// Synthesizes a realistic 1080p circular HUD minimap crop (`224x224`) for an underground sewer
/// floor RGBA map at `scale_map_per_hud` (real game empirical indoor scale = 0.915), composited over
/// either dark void (`bg_surface = None`) or dimmed real surface city streets (`bg_surface = Some(...)`).
fn simulate_realistic_sewer_hud_rgba(
    floor_rgba: &RgbaImage,
    bg_surface: Option<(&GrayImage, f32, f32)>,
    map_x: f32,
    map_y: f32,
    scale_map_per_hud: f32,
    map_rot_deg: f32,
    world_heading_deg: f32,
    r_inner: f32,
) -> RgbaImage {
    let side = (r_inner * 2.88).ceil() as u32;
    let mut img = RgbaImage::from_pixel(side, side, Rgba([44, 48, 56, 255]));
    let cx = side as f32 * 0.5;
    let cy = side as f32 * 0.5;

    let map_px_per_hud = (scale_map_per_hud * CANONICAL_HUD_R_INNER) / r_inner;
    let surf_px_per_hud = (CANONICAL_MAP_PX_PER_HUD_PX * CANONICAL_HUD_R_INNER) / r_inner;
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
                let rdx = dx * ct - dy * st;
                let rdy = dx * st + dy * ct;
                let mx = map_x + map_px_per_hud * rdx;
                let my = map_y + map_px_per_hud * rdy;
                let fp = sample_rgba_bilinear(floor_rgba, mx, my);
                let alpha = (fp[3] / 255.0).clamp(0.0, 1.0);
                let bg_v = if let Some((sgray, sx0, sy0)) = bg_surface {
                    let sx = (sx0 + surf_px_per_hud * rdx).round() as i32;
                    let sy = (sy0 + surf_px_per_hud * rdy).round() as i32;
                    if sx >= 0 && sy >= 0 && sx < sgray.width() as i32 && sy < sgray.height() as i32 {
                        sgray.get_pixel(sx as u32, sy as u32).0[0] as f32 * 0.28
                    } else {
                        18.0
                    }
                } else {
                    18.0
                };
                let r = (fp[0] * alpha + bg_v * (1.0 - alpha)).clamp(0.0, 255.0) as u8;
                let g = (fp[1] * alpha + bg_v * (1.0 - alpha)).clamp(0.0, 255.0) as u8;
                let b = (fp[2] * alpha + bg_v * (1.0 - alpha)).clamp(0.0, 255.0) as u8;
                img.put_pixel(x, y, Rgba([r, g, b, 255]));
            } else if dist <= r_inner * 1.07 {
                let v = if dist < r_inner * 1.02 { 172 } else { 142 };
                img.put_pixel(x, y, Rgba([v, v.saturating_sub(8), v.saturating_sub(26), 255]));
            } else if dist <= r_inner * 1.11 {
                img.put_pixel(x, y, Rgba([34, 34, 30, 255]));
            }

            for k in 0..4 {
                let c_rad = (map_rot_deg + k as f32 * 90.0 - 90.0).to_radians();
                let bx = cx + c_rad.cos() * (r_inner * 1.03);
                let by = cy + c_rad.sin() * (r_inner * 1.03);
                if (x as f32 + 0.5 - bx).hypot(y as f32 + 0.5 - by) <= r_inner * 0.10 {
                    img.put_pixel(x, y, Rgba([22, 22, 20, 255]));
                }
            }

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

fn simulate_realistic_surface_hud_rgba(
    surface_gray: &GrayImage,
    map_x: f32,
    map_y: f32,
    map_rot_deg: f32,
    world_heading_deg: f32,
    r_inner: f32,
) -> RgbaImage {
    let side = (r_inner * 2.88).ceil() as u32;
    let mut img = RgbaImage::from_pixel(side, side, Rgba([58, 66, 52, 255]));
    let cx = side as f32 * 0.5;
    let cy = side as f32 * 0.5;
    let map_px_per_hud = (CANONICAL_MAP_PX_PER_HUD_PX * CANONICAL_HUD_R_INNER) / r_inner;
    let theta = (-map_rot_deg).to_radians();
    let (ct, st) = (theta.cos(), theta.sin());
    let arrow_screen_deg = (world_heading_deg + map_rot_deg).rem_euclid(360.0);
    let arad = arrow_screen_deg.to_radians();
    let (ca, sa) = (arad.cos(), arad.sin());
    let arrow_s = r_inner / 80.0;
    let sw = surface_gray.width() as i32;
    let sh = surface_gray.height() as i32;

    for y in 0..side {
        let dy = y as f32 + 0.5 - cy;
        for x in 0..side {
            let dx = x as f32 + 0.5 - cx;
            let dist = dx.hypot(dy);
            if dist <= r_inner * 0.98 {
                let mx = (map_x + map_px_per_hud * (dx * ct - dy * st)).round() as i32;
                let my = (map_y + map_px_per_hud * (dx * st + dy * ct)).round() as i32;
                let v = if mx >= 0 && my >= 0 && mx < sw && my < sh {
                    surface_gray.get_pixel(mx as u32, my as u32).0[0]
                } else {
                    24
                };
                img.put_pixel(x, y, Rgba([v, v, v.saturating_sub(4), 255]));
            } else if dist <= r_inner * 1.07 {
                let v = if dist < r_inner * 1.02 { 172 } else { 142 };
                img.put_pixel(x, y, Rgba([v, v.saturating_sub(8), v.saturating_sub(26), 255]));
            } else if dist <= r_inner * 1.11 {
                img.put_pixel(x, y, Rgba([34, 34, 30, 255]));
            }

            for k in 0..4 {
                let c_rad = (map_rot_deg + k as f32 * 90.0 - 90.0).to_radians();
                let bx = cx + c_rad.cos() * (r_inner * 1.03);
                let by = cy + c_rad.sin() * (r_inner * 1.03);
                if (x as f32 + 0.5 - bx).hypot(y as f32 + 0.5 - by) <= r_inner * 0.10 {
                    img.put_pixel(x, y, Rgba([22, 22, 20, 255]));
                }
            }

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
fn all_markers_position_pixel_corridor_and_region_audit() {
    let pack_dir = cached_pack_dir();
    let pack = parse_pack_from_dir(&pack_dir).expect("parse real cached pack");

    assert!(pack.total_markers >= 1500, "Expected >= 1500 markers, got {}", pack.total_markers);
    assert_eq!(pack.markers.len(), pack.total_markers);

    let mut seen_ids = HashSet::new();
    let mut region_set = HashSet::new();
    let mut surface_count = 0usize;
    let mut indoor_count = 0usize;

    let mut registered_item_ids = HashSet::new();
    for cat in &pack.categories {
        for it in &cat.items {
            registered_item_ids.insert(it.id.clone());
        }
    }

    for m in &pack.markers {
        assert!(seen_ids.insert(m.id.clone()), "Duplicate ID {}", m.id);
        assert!(
            registered_item_ids.contains(&m.item_id),
            "Marker {} has itemId {} missing from pack.categories",
            m.id,
            m.item_id
        );
        assert!(
            !m.resolved_region.is_empty() && m.resolved_region != "白银城",
            "Marker {} fell back to unmapped region: '{}'",
            m.id,
            m.resolved_region
        );
        region_set.insert(m.resolved_region.clone());

        if m.indoor.is_some() {
            indoor_count += 1;
        } else {
            surface_count += 1;
            assert!(
                m.pos[0] > 0.0
                    && m.pos[0] < pack.map_height as f64
                    && m.pos[1] > 0.0
                    && m.pos[1] < pack.map_width as f64,
                "Surface marker {} out of bounds: {:?}",
                m.id,
                m.pos
            );
        }
    }
    assert!(surface_count >= 1400, "Expected >= 1400 surface markers, got {}", surface_count);
    assert!(indoor_count >= 120, "Expected >= 120 indoor markers, got {}", indoor_count);
    assert_eq!(region_set.len(), 16, "Expected 12 districts + 4 sewer scenes");

    // Decode all 7 sewer floor RGBA images and verify EVERY SINGLE indoor marker sits on/within <= 6px of opaque corridor pixels!
    let mut floor_imgs = std::collections::HashMap::new();
    for sc in &pack.indoor.scenes {
        for fl in &sc.floors {
            assert!(
                fl.r#box.is_some(),
                "Floor {} missing bounding box metadata",
                fl.id
            );
            let rel = fl.img.trim_start_matches("./");
            let rgba = image::open(pack_dir.join(rel))
                .expect("decode sewer floor webp")
                .to_rgba8();
            assert_eq!(rgba.width(), fl.w);
            assert_eq!(rgba.height(), fl.h);
            floor_imgs.insert((sc.id.clone(), fl.id.clone()), rgba);
        }
    }
    assert_eq!(floor_imgs.len(), 7);

    let mut max_corridor_dist_px = 0.0f64;
    for m in pack.markers.iter().filter(|m| m.indoor.is_some()) {
        let ind = m.indoor.as_ref().unwrap();
        let rgba = floor_imgs
            .get(&(ind.s.clone(), ind.f.clone()))
            .expect("indoor marker floor image exists");
        let w = rgba.width() as i32;
        let h = rgba.height() as i32;
        let ix = ind.x.round() as i32;
        let iy = ind.y.round() as i32;
        assert!(ix >= 0 && iy >= 0 && ix < w && iy < h);

        let mut best_d = f64::INFINITY;
        for dy in -6i32..=6 {
            for dx in -6i32..=6 {
                let px = ix + dx;
                let py = iy + dy;
                if px >= 0 && py >= 0 && px < w && py < h {
                    if rgba.get_pixel(px as u32, py as u32).0[3] >= 48 {
                        let d = ((dx * dx + dy * dy) as f64).sqrt();
                        if d < best_d {
                            best_d = d;
                        }
                    }
                }
            }
        }
        assert!(
            best_d <= 6.0,
            "Indoor marker {} at ({:.1}, {:.1}) on {} is {:.1}px away from any opaque corridor pixel!",
            m.id,
            ind.x,
            ind.y,
            ind.f,
            best_d
        );
        if best_d > max_corridor_dist_px {
            max_corridor_dist_px = best_d;
        }
    }
    println!(
        "Pixel-level corridor audit PASSED across all {} indoor markers on 7 decoded floor_*.webp images (max distance to opaque corridor={:.2}px), {} surface markers & 16 regions verified.",
        indoor_count,
        max_corridor_dist_px,
        surface_count
    );
}

#[test]
fn real_pack_hud_minimap_locks_all_7_underground_sewer_floors_and_auto_switches_b1_to_b4() {
    let pack_dir = cached_pack_dir();
    let pack = parse_pack_from_dir(&pack_dir).expect("parse real pack");
    let cache_file = std::env::temp_dir().join("sp_sewer_hud_test_v4.bin");
    let _ = std::fs::remove_file(&cache_file);
    let _ = std::fs::remove_file(cache_file.with_extension("dense"));
    let index = MapFeatureIndex::load_or_build(&pack, &cache_file).expect("load vision index");
    let surface_gray = image::open(pack_dir.join("assets").join("map.webp"))
        .expect("open map.webp")
        .to_luma8();

    // Representative corridor/chamber coordinates on all 7 underground sewer floors (verified real markers)
    let floor_test_cases = [
        ("current_indoor_116", "floor_11601", "assets/floors/floor_11601.webp", "SF1201", false),
        ("current_indoor_116", "floor_11602", "assets/floors/floor_11602.webp", "BC1220", false),
        ("current_indoor_116", "floor_11603", "assets/floors/floor_11603.webp", "BC1204", false),
        ("current_indoor_116", "floor_11604", "assets/floors/floor_11604.webp", "BC1203", true),
        ("current_indoor_117", "floor_11701", "assets/floors/floor_11701.webp", "BC1304", true),
        ("current_indoor_118", "floor_11801", "assets/floors/floor_11801.webp", "LC1401", true),
        ("current_indoor_119", "floor_11901", "assets/floors/floor_11901.webp", "EG1503", true),
    ];

    for (exp_scene, exp_floor, rel_img, marker_id, test_dimmed_bg) in floor_test_cases {
        let marker = pack
            .markers
            .iter()
            .find(|m| m.id == marker_id)
            .unwrap_or_else(|| panic!("Missing test marker {}", marker_id));
        let ind = marker.indoor.as_ref().unwrap();
        let (tx, ty) = (ind.x as f32, ind.y as f32);
        let floor_rgba = image::open(pack_dir.join(rel_img))
            .expect("open floor webp")
            .to_rgba8();

        // Test both 0 deg North-Up (dark void exterior) AND rotated camera 37 deg (or dimmed surface bg)
        let variants: Vec<(&str, f32, f32, Option<(&GrayImage, f32, f32)>)> = if test_dimmed_bg {
            vec![
                ("0deg/void", 0.0, 125.0, None),
                ("37deg/dimmed-bg", 37.0, 210.0, Some((&surface_gray, 2600.0, 2100.0))),
            ]
        } else {
            vec![
                ("0deg/void", 0.0, 95.0, None),
                ("125deg/void", 125.0, 42.0, None),
            ]
        };

        for (tag, rot_deg, hdg_deg, bg_opt) in variants {
            let crop = simulate_realistic_sewer_hud_rgba(
                &floor_rgba,
                bg_opt,
                tx,
                ty,
                CANONICAL_INDOOR_MAP_PX_PER_HUD_PX,
                rot_deg,
                hdg_deg,
                77.0,
            );
            let half = crop.width() as f32 * 0.5;
            let patch = extract_hud_minimap_patch(&crop, half, half, 77.0)
                .unwrap_or_else(|e| panic!("HUD gate rejected {} {}: {:?}", exp_floor, tag, e));

            // Global cold-start lock
            let g_res = index.match_hud_minimap(&patch, None, rot_deg == 0.0);
            assert_eq!(g_res.floor_id.as_deref(), Some(exp_floor), "Cold start: {marker_id} {tag}");
            assert!(
                g_res.matched && g_res.target_kind == "indoor",
                "Global sewer HUD failed on {} ({}) at ({:.1},{:.1}): {:?}",
                exp_floor,
                tag,
                tx,
                ty,
                g_res
            );
            assert_eq!(
                g_res.scene_id.as_deref(),
                Some(exp_scene),
                "Wrong scene on {} ({})",
                exp_floor,
                tag
            );
            let [gx, gy] = g_res.map_pixel.unwrap();
            let g_err = (gx - tx as f64).hypot(gy - ty as f64);
            assert!(
                g_err <= 8.0,
                "Global sewer HUD error {:.2}px too large on {} ({}) [matched floor={:?}]",
                g_err,
                exp_floor,
                tag,
                g_res.floor_id
            );

            // Fast local tracking lock with slightly perturbed hint
            let hint = silver_palace_map_companion_lib::vision_sync::MinimapHint {
                target_kind: "indoor".to_string(),
                scene_id: Some(exp_scene.to_string()),
                floor_id: Some(exp_floor.to_string()),
                map_x: tx as f64 + 7.5,
                map_y: ty as f64 - 6.0,
                scale_map_per_screen: CANONICAL_INDOOR_MAP_PX_PER_HUD_PX,
                heading_rad: hdg_deg.to_radians(),
                map_rot_deg: rot_deg,
                roi_center: None,
            };
            let t_loc = std::time::Instant::now();
            let l_res = index.match_hud_minimap(&patch, Some(&hint), rot_deg == 0.0);
            let loc_ms = t_loc.elapsed().as_secs_f64() * 1000.0;
            assert_eq!(l_res.floor_id.as_deref(), Some(exp_floor), "Tracking: {marker_id} {tag}");
            assert!(
                l_res.matched && l_res.target_kind == "indoor",
                "Local sewer HUD failed on {} ({}): {:?}",
                exp_floor,
                tag,
                l_res
            );
            let [lx, ly] = l_res.map_pixel.unwrap();
            let l_err = (lx - tx as f64).hypot(ly - ty as f64);
            println!(
                "Sewer HUD [{} | {} | {}] -> global_err={:.2}px (floor={:?}, conf={:.3}, {}ms) | local_err={:.2}px ({:.2}ms)",
                exp_floor,
                marker_id,
                tag,
                g_err,
                g_res.floor_id,
                g_res.confidence,
                g_res.elapsed_ms,
                l_err,
                loc_ms
            );
            assert!(
                l_err <= 4.5,
                "Local sewer HUD error {:.2}px too large on {} ({})",
                l_err,
                exp_floor,
                tag
            );
        }
    }

    // Multi-floor local tracking B1 (floor_11601) -> B4 (floor_11604) auto-switch test!
    // Pick the real floor_11604 marker whose +/-200px HUD window differs most from B1/B2/B3.
    let b1_rgba = image::open(pack_dir.join("assets/floors/floor_11601.webp"))
        .expect("open floor_11601")
        .to_rgba8();
    let b2_rgba = image::open(pack_dir.join("assets/floors/floor_11602.webp"))
        .expect("open floor_11602")
        .to_rgba8();
    let b3_rgba = image::open(pack_dir.join("assets/floors/floor_11603.webp"))
        .expect("open floor_11603")
        .to_rgba8();
    let b4_rgba = image::open(pack_dir.join("assets/floors/floor_11604.webp"))
        .expect("open floor_11604")
        .to_rgba8();

    // Same coordinates, four different floors. Matching the scene and position
    // alone would accept a wrong floor in these shared corridors.
    for marker_id in ["SF1201", "BC1220"] {
        let marker = pack.marker_by_id(marker_id).unwrap().indoor.as_ref().unwrap();
        for (i, floor) in [&b1_rgba, &b2_rgba, &b3_rgba, &b4_rgba].into_iter().enumerate() {
            let crop = simulate_realistic_sewer_hud_rgba(
                floor, None, marker.x as f32, marker.y as f32,
                CANONICAL_INDOOR_MAP_PX_PER_HUD_PX, 0.0, 95.0, 77.0,
            );
            let half = crop.width() as f32 * 0.5;
            let patch = extract_hud_minimap_patch(&crop, half, half, 77.0).unwrap();
            let lock = index.match_hud_minimap(&patch, None, true);
            assert_eq!(lock.floor_id, Some(format!("floor_1160{}", i + 1)), "shared corridor {marker_id}");
        }
    }

    // Bright gameplay tint removes the small texture differences visible on the raw floor art.
    let safe = pack.marker_by_id("SF1201").unwrap().indoor.as_ref().unwrap();
    let mut crop = simulate_realistic_sewer_hud_rgba(
        &b1_rgba, None, safe.x as f32 + 5.0, safe.y as f32 - 2.0,
        CANONICAL_INDOOR_MAP_PX_PER_HUD_PX, 0.0, 259.0, 102.0,
    );
    let half = crop.width() as f32 * 0.5;
    for (x, y, p) in crop.enumerate_pixels_mut() {
        let r = (x as f32 - half).hypot(y as f32 - half);
        if (18.0..96.0).contains(&r) {
            for c in &mut p.0[..3] {
                *c = c.saturating_add(35);
            }
        }
    }
    let patch = extract_hud_minimap_patch(&crop, half, half, 102.0).unwrap();
    let b1 = index.match_hud_minimap(&patch, None, true);
    assert_eq!(b1.floor_id.as_deref(), Some("floor_11601"), "tinted SF1201 {b1:?}");
    let mut tracker = MinimapTrackerCore::new();
    let mut stale = b1.clone();
    stale.floor_id = Some("floor_11604".into());
    tracker.ingest_expand_snapshot_observation(&stale, 10_000);
    for ts in [10_125, 10_250, 10_375] {
        let hint = tracker.pending_hint().or_else(|| tracker.current_hint());
        let updated = index.match_hud_minimap(&patch, hint.as_ref(), true);
        tracker.ingest_observation(&updated, ts);
    }
    assert_eq!(tracker.current_hint().unwrap().floor_id.as_deref(), Some("floor_11601"));

    let (b4_marker_id, b4_x, b4_y, b4_min_diff) = pack
        .markers
        .iter()
        .filter_map(|m| {
            let ind = m.indoor.as_ref()?;
            if ind.f != "floor_11604" {
                return None;
            }
            let cx = ind.x.round() as i32;
            let cy = ind.y.round() as i32;
            let mut min_diff = u64::MAX;
            for other in [&b1_rgba, &b2_rgba, &b3_rgba] {
                let mut diff = 0u64;
                for dy in (-48i32..=48).step_by(4) {
                    for dx in (-48i32..=48).step_by(4) {
                        let r2 = dx * dx + dy * dy;
                        if !(15 * 15..=48 * 48).contains(&r2) {
                            continue;
                        }
                        let px = (cx + dx).clamp(0, b4_rgba.width() as i32 - 1) as u32;
                        let py = (cy + dy).clamp(0, b4_rgba.height() as i32 - 1) as u32;
                        let p4 = b4_rgba.get_pixel(px, py).0;
                        let po = other.get_pixel(px, py).0;
                        let l4 = if p4[3] >= 180 { p4[0] } else { 18 };
                        let lo = if po[3] >= 180 { po[0] } else { 18 };
                        diff += l4.abs_diff(lo) as u64;
                    }
                }
                if diff < min_diff {
                    min_diff = diff;
                }
            }
            Some((m.id.clone(), ind.x, ind.y, min_diff))
        })
        .max_by_key(|x| x.3)
        .expect("floor_11604 markers exist");
    println!(
        "Selected B4-unique chamber marker {} at ({:.1}, {:.1}), min_luma_diff vs B1/B2/B3 = {}",
        b4_marker_id, b4_x, b4_y, b4_min_diff
    );

    let mut tracker = MinimapTrackerCore::new();
    // Seed tracker currently locked on floor_11601 near the selected B4 chamber coordinates
    tracker.ingest_viewport_player_calibration(
        "indoor",
        Some("current_indoor_116".to_string()),
        Some("floor_11601".to_string()),
        [b4_x - 4.0, b4_y - 4.0],
        [3072.0 - (b4_y - 4.0), b4_x - 4.0],
        90.0,
        1_000_000,
    );
    assert_eq!(
        tracker.current_hint().unwrap().floor_id.as_deref(),
        Some("floor_11601")
    );

    let mut switched_to_b4 = false;
    let mut global_calls = 0usize;
    for step in 0..5u64 {
        let ts = 1_000_000 + (step + 1) * 125;
        let px = b4_x as f32 + step as f32 * 1.5;
        let py = b4_y as f32;
        let crop = simulate_realistic_sewer_hud_rgba(
            &b4_rgba,
            None,
            px,
            py,
            CANONICAL_INDOOR_MAP_PX_PER_HUD_PX,
            0.0,
            90.0,
            77.0,
        );
        let half = crop.width() as f32 * 0.5;
        let patch = extract_hud_minimap_patch(&crop, half, half, 77.0).unwrap();

        // Mirror exact lib.rs loop priority: pending_hint first, then current_hint (ZERO global searches!)
        let active_hint = tracker.pending_hint().or_else(|| tracker.current_hint());
        let res = index.match_hud_minimap(&patch, active_hint.as_ref(), true);
        if !res.matched {
            global_calls += 1;
        }
        assert!(res.matched, "Step {} local B1->B4 transition lost lock", step);
        assert_eq!(
            res.floor_id.as_deref(),
            Some("floor_11604"),
            "Sibling disambiguation must immediately prefer floor_11604 over floor_11601 at {}",
            b4_marker_id
        );
        tracker.ingest_observation(&res, ts);
        if tracker.current_hint().and_then(|h| h.floor_id).as_deref() == Some("floor_11604") {
            switched_to_b4 = true;
            println!(
                "Multi-floor B1 -> B4 auto-switched cleanly on frame {} ({} ms), global_calls={}",
                step + 1,
                (step + 1) * 125,
                global_calls
            );
            break;
        }
    }
    assert!(switched_to_b4, "Tracker failed to transition B1 -> B4 via sibling disambiguation");
    assert_eq!(global_calls, 0, "Multi-floor transition should require 0 global searches");

    // Pending-hint fast surface <-> sewer layer switch confirmation test (1 global + 2 local = 375ms)
    let f118_rgba = image::open(pack_dir.join("assets/floors/floor_11801.webp"))
        .expect("open floor_11801")
        .to_rgba8();
    let lc = pack.markers.iter().find(|m| m.id == "LC1401").unwrap();
    let lc_ind = lc.indoor.as_ref().unwrap();
    let mut layer_tracker = MinimapTrackerCore::new();
    layer_tracker.ingest_viewport_player_calibration(
        "surface",
        None,
        None,
        [3200.0, 1500.0],
        [4096.0 - 1500.0, 3200.0],
        45.0,
        2_000_000,
    );

    let crop118 = simulate_realistic_sewer_hud_rgba(
        &f118_rgba,
        None,
        lc_ind.x as f32,
        lc_ind.y as f32,
        CANONICAL_INDOOR_MAP_PX_PER_HUD_PX,
        0.0,
        45.0,
        77.0,
    );
    let half118 = crop118.width() as f32 * 0.5;
    let patch118 = extract_hud_minimap_patch(&crop118, half118, half118, 77.0).unwrap();

    // Frame 1: single global search finds floor_11801 -> queued in pending_jumps -> pending_hint() is Some!
    let g1 = index.match_hud_minimap(&patch118, None, true);
    assert!(g1.matched && g1.floor_id.as_deref() == Some("floor_11801"));
    layer_tracker.ingest_observation(&g1, 2_000_125);
    assert_eq!(
        layer_tracker.pending_hint().and_then(|h| h.floor_id).as_deref(),
        Some("floor_11801"),
        "pending_hint() must expose frame-1 jump candidate immediately"
    );

    // Frames 2 & 3 confirm locally in < 0.5ms using pending_hint() with ZERO extra global searches!
    for f in 2..=3u64 {
        let ph = layer_tracker.pending_hint().expect("pending_hint active");
        let loc = index.match_hud_minimap(&patch118, Some(&ph), true);
        assert!(loc.matched && loc.floor_id.as_deref() == Some("floor_11801"));
        layer_tracker.ingest_observation(&loc, 2_000_000 + f * 125);
    }
    assert_eq!(
        layer_tracker.current_hint().and_then(|h| h.floor_id).as_deref(),
        Some("floor_11801"),
        "Surface -> Sewer transition must commit after 3 frames (2 local confirmations)"
    );
    assert!(
        layer_tracker.pending_hint().is_none(),
        "pending_hint() must clear once jump commits"
    );
    let _ = std::fs::remove_file(&cache_file);
    let _ = std::fs::remove_file(cache_file.with_extension("dense"));
}

#[test]
fn performance_benchmarks_vision_and_index_sla() {
    let pack_dir = cached_pack_dir();
    let pack = parse_pack_from_dir(&pack_dir).expect("parse real pack");
    let cache_file = std::env::temp_dir().join("sp_perf_bench_v4.bin");
    let _ = std::fs::remove_file(&cache_file);
    let _ = std::fs::remove_file(cache_file.with_extension("dense"));

    // 0. Measure cold parallel build + compact binary cache size
    let t_cold = std::time::Instant::now();
    let _cold_idx = MapFeatureIndex::load_or_build(&pack, &cache_file).expect("cold build index");
    let cold_ms = t_cold.elapsed().as_secs_f64() * 1000.0;
    let cache_bytes = std::fs::metadata(&cache_file).expect("cache metadata").len();

    // 1. Measure cached binary deserialization + parallel dense pyramid reload latency
    let t_load = std::time::Instant::now();
    let index = MapFeatureIndex::load_or_build(&pack, &cache_file).expect("load cached index");
    let load_ms = t_load.elapsed().as_secs_f64() * 1000.0;

    let surface_gray = image::open(pack_dir.join("assets").join("map.webp"))
        .expect("open map.webp")
        .to_luma8();
    let b1_rgba = image::open(pack_dir.join("assets/floors/floor_11601.webp"))
        .expect("open floor_11601")
        .to_rgba8();

    // 2. Surface local HUD tracking latency (30 iterations)
    let s_crop = simulate_realistic_surface_hud_rgba(&surface_gray, 3420.0, 1680.0, 0.0, 90.0, 77.0);
    let s_half = s_crop.width() as f32 * 0.5;
    let s_patch = extract_hud_minimap_patch(&s_crop, s_half, s_half, 77.0).unwrap();
    let s_hint = silver_palace_map_companion_lib::vision_sync::MinimapHint {
        target_kind: "surface".to_string(),
        scene_id: None,
        floor_id: None,
        map_x: 3426.0,
        map_y: 1674.0,
        scale_map_per_screen: CANONICAL_MAP_PX_PER_HUD_PX,
        heading_rad: 90.0f32.to_radians(),
        map_rot_deg: 0.0,
        roi_center: None,
    };
    let t_surf_loc = std::time::Instant::now();
    for _ in 0..30 {
        let r = index.match_hud_minimap(&s_patch, Some(&s_hint), true);
        assert!(r.matched);
    }
    let surf_loc_avg_ms = t_surf_loc.elapsed().as_secs_f64() * 1000.0 / 30.0;

    // 3. Indoor multi-floor sewer local HUD tracking latency (incl. 3-sibling B1..B4 check, 30 iterations)
    let sf1201 = pack.markers.iter().find(|m| m.id == "SF1201").unwrap();
    let ind = sf1201.indoor.as_ref().unwrap();
    let i_crop = simulate_realistic_sewer_hud_rgba(
        &b1_rgba,
        None,
        ind.x as f32,
        ind.y as f32,
        CANONICAL_INDOOR_MAP_PX_PER_HUD_PX,
        0.0,
        90.0,
        77.0,
    );
    let i_half = i_crop.width() as f32 * 0.5;
    let i_patch = extract_hud_minimap_patch(&i_crop, i_half, i_half, 77.0).unwrap();
    let i_hint = silver_palace_map_companion_lib::vision_sync::MinimapHint {
        target_kind: "indoor".to_string(),
        scene_id: Some("current_indoor_116".to_string()),
        floor_id: Some("floor_11601".to_string()),
        map_x: ind.x + 5.0,
        map_y: ind.y - 4.0,
        scale_map_per_screen: CANONICAL_INDOOR_MAP_PX_PER_HUD_PX,
        heading_rad: 90.0f32.to_radians(),
        map_rot_deg: 0.0,
        roi_center: None,
    };
    let t_ind_loc = std::time::Instant::now();
    for _ in 0..30 {
        let r = index.match_hud_minimap(&i_patch, Some(&i_hint), true);
        assert!(r.matched);
    }
    let ind_loc_avg_ms = t_ind_loc.elapsed().as_secs_f64() * 1000.0 / 30.0;

    // 4. Global cold-start HUD search latency (surface & indoor)
    let t_surf_glob = std::time::Instant::now();
    let sg = index.match_hud_minimap(&s_patch, None, true);
    let surf_glob_ms = t_surf_glob.elapsed().as_secs_f64() * 1000.0;
    assert!(sg.matched && sg.target_kind == "surface");

    let t_ind_glob = std::time::Instant::now();
    let ig = index.match_hud_minimap(&i_patch, None, true);
    let ind_glob_ms = t_ind_glob.elapsed().as_secs_f64() * 1000.0;
    assert!(
        ig.matched && ig.target_kind == "indoor" && ig.scene_id.as_deref() == Some("current_indoor_116"),
        "Benchmark indoor global search mismatch: {:?}",
        ig
    );

    // 5. Big-map M viewport alignment latency (surface)
    let scr = simulate_real_game_map_screen(&surface_gray, 1800, 950, 2688, 1512, 1920, 1080);
    let t_vp = std::time::Instant::now();
    let vp = index.match_viewport(&scr);
    let vp_ms = t_vp.elapsed().as_secs_f64() * 1000.0;
    assert!(vp.matched && vp.target_kind == "surface");

    println!(
        "PERFORMANCE BENCHMARK SUMMARY:\n  - Cold parallel index build:    {:.1} ms\n  - Binary cache size (SPVSYNC4): {:.2} MB ({} bytes)\n  - Parallel cached index reload: {:.1} ms\n  - Surface local HUD tracking:   {:.3} ms/frame\n  - Sewer 4-floor local tracking: {:.3} ms/frame\n  - Surface global HUD search:    {:.1} ms\n  - Sewer global HUD search:      {:.1} ms\n  - M-map viewport alignment:     {:.1} ms",
        cold_ms,
        cache_bytes as f64 / (1024.0 * 1024.0),
        cache_bytes,
        load_ms,
        surf_loc_avg_ms,
        ind_loc_avg_ms,
        surf_glob_ms,
        ind_glob_ms,
        vp_ms
    );

    let _ = std::fs::remove_file(&cache_file);
    let _ = std::fs::remove_file(cache_file.with_extension("dense"));

    assert!(cache_bytes < 10_000_000, "Compact binary cache too large: {} bytes", cache_bytes);
    assert!(load_ms < 2200.0, "Cached index reload too slow: {:.1}ms", load_ms);
    assert!(surf_loc_avg_ms < 1.0, "Surface local tracking SLA exceeded: {:.3}ms", surf_loc_avg_ms);
    assert!(ind_loc_avg_ms < 1.5, "Indoor 4-floor local tracking SLA exceeded: {:.3}ms", ind_loc_avg_ms);
    assert!(vp_ms < 300.0, "M-map viewport alignment SLA exceeded: {:.1}ms", vp_ms);
}

#[test]
fn sewer_bright_walls_real_screenshots_and_surface_sewer_roundtrip_stress() {
    let pack_dir = cached_pack_dir();
    let pack = parse_pack_from_dir(&pack_dir).expect("parse real pack");
    let cache_file = std::env::temp_dir().join("sp_sewer_roundtrip_test_v4.bin");
    let _ = std::fs::remove_file(&cache_file);
    let _ = std::fs::remove_file(cache_file.with_extension("dense"));
    let index = MapFeatureIndex::load_or_build(&pack, &cache_file).expect("load vision index");

    let surface_gray = image::open(pack_dir.join("assets").join("map.webp"))
        .expect("open map.webp")
        .to_luma8();
    let f118_rgba = image::open(pack_dir.join("assets/floors/floor_11801.webp"))
        .expect("open floor_11801")
        .to_rgba8();
    let b1_rgba = image::open(pack_dir.join("assets/floors/floor_11601.webp"))
        .expect("open floor_11601")
        .to_rgba8();
    let b4_rgba = image::open(pack_dir.join("assets/floors/floor_11604.webp"))
        .expect("open floor_11604")
        .to_rgba8();

    // 1. Bright white sewer walls (boosted to RGB 235..250) MUST NOT be erased by compact POI masking
    let mut bright_f118 = f118_rgba.clone();
    for px in bright_f118.pixels_mut() {
        if px.0[3] >= 180 && px.0[0] >= 150 {
            px.0[0] = 242;
            px.0[1] = 244;
            px.0[2] = 242;
        }
    }
    let lc = pack.markers.iter().find(|m| m.id == "LC1401").unwrap();
    let lc_ind = lc.indoor.as_ref().unwrap();
    let bright_crop = simulate_realistic_sewer_hud_rgba(
        &bright_f118,
        None,
        lc_ind.x as f32,
        lc_ind.y as f32,
        CANONICAL_INDOOR_MAP_PX_PER_HUD_PX,
        0.0,
        180.0,
        77.0,
    );
    let half_b = bright_crop.width() as f32 * 0.5;
    let bright_patch = extract_hud_minimap_patch(&bright_crop, half_b, half_b, 77.0)
        .expect("Bright white sewer walls must pass HUD gate without wall erasure");
    let valid_px = bright_patch.valid_mask.iter().filter(|&&v| v > 0).count();
    assert!(
        valid_px >= 6000,
        "Compact POI filter must keep elongated white sewer walls intact (valid_px={})",
        valid_px
    );
    let bright_res = index.match_hud_minimap(&bright_patch, None, true);
    assert!(
        bright_res.matched && bright_res.floor_id.as_deref() == Some("floor_11801"),
        "Bright white wall sewer HUD failed to lock floor_11801: {:?}",
        bright_res
    );

    // 2. Real uploaded in-game sewer M-map screenshot regression test (if configured via env vars)
    if let Some(img2_path) = std::env::var_os("SP_TEST_SEWER_MMAP_IMG")
        .map(PathBuf::from)
        .filter(|p| p.is_file())
    {
        let img2 = image::open(&img2_path).expect("open real sewer M-map jpg").to_rgba8();
        let vp2 = index.match_viewport_rgba(&img2);
        println!(
            "Real Uploaded Sewer M-Map -> matched={}, kind={}, scene={:?}, floor={:?}, inliers={}, player_px={:?}, heading={:?}, bounds={:?}",
            vp2.matched,
            vp2.target_kind,
            vp2.scene_id,
            vp2.floor_id,
            vp2.inliers,
            vp2.player_map_pixel,
            vp2.player_heading_deg,
            vp2.leaflet_bounds
        );
        assert!(vp2.matched && vp2.target_kind == "indoor");
        assert_eq!(vp2.scene_id.as_deref(), Some("current_indoor_118"));
        assert_eq!(vp2.floor_id.as_deref(), Some("floor_11801"));
        let [pmx, pmy] = vp2
            .player_map_pixel
            .expect("Yellow player chevron MUST be detected on real underground M-map");
        assert!(
            (345.0..=385.0).contains(&pmx) && (1475.0..=1515.0).contains(&pmy),
            "Detected player pixel ({:.1}, {:.1}) outside expected T-junction corridor",
            pmx,
            pmy
        );
        let hdg = vp2.player_heading_deg.expect("Player heading must be present");
        assert!(
            (175.0..=205.0).contains(&hdg),
            "Expected South-ish heading ~190 deg, got {:.1}",
            hdg
        );
        let b = vp2.leaflet_bounds.expect("Unclamped leaflet bounds must exist");
        let aspect = (b[1][1] - b[0][1]) / (b[1][0] - b[0][0]);
        assert!(
            (aspect - 16.0 / 9.0).abs() <= 0.08,
            "Narrow indoor floor M-map bounds must preserve 16:9 aspect ratio, got {:.3}",
            aspect
        );
    }

    if let Some(img1_path) = std::env::var_os("SP_TEST_OVERLAY_IMG")
        .map(PathBuf::from)
        .filter(|p| p.is_file())
    {
        let img1 = image::open(&img1_path).expect("open companion overlay jpg").to_rgba8();
        let vp1 = index.match_viewport_rgba(&img1);
        assert!(
            vp1.player_map_pixel.is_none(),
            "Companion overlay screenshot must NOT falsely lock a bogus yellow player chevron: {:?}",
            vp1.player_map_pixel
        );
    }

    // 3. Multi-cycle Surface -> Sewer B1 (11801) -> Sewer B1 (11601) -> Sewer B4 (11604) -> Surface stress test
    let mut tracker = MinimapTrackerCore::new();
    let mut ts = 3_000_000u64;

    // Phase A: Walk 4 steps on surface
    for step in 0..4 {
        let crop = simulate_realistic_surface_hud_rgba(
            &surface_gray,
            3420.0 + step as f32 * 3.0,
            1680.0 - step as f32 * 2.0,
            0.0,
            60.0,
            77.0,
        );
        let h = crop.width() as f32 * 0.5;
        let patch = extract_hud_minimap_patch(&crop, h, h, 77.0).unwrap();
        let hint = tracker.current_hint();
        let res = index.match_hud_minimap(&patch, hint.as_ref(), true);
        assert!(res.matched && res.target_kind == "surface");
        if step == 0 {
            assert!(tracker.ingest_expand_snapshot_observation(&res, ts));
        } else {
            assert!(tracker.ingest_observation(&res, ts));
        }
        ts += 125;
    }

    // Phase B: Enter floor_11801 and expand immediately on 1 snapshot, then walk 3 local frames
    for step in 0..4 {
        let crop = simulate_realistic_sewer_hud_rgba(
            &f118_rgba,
            None,
            lc_ind.x as f32,
            lc_ind.y as f32 + step as f32 * 2.5,
            CANONICAL_INDOOR_MAP_PX_PER_HUD_PX,
            0.0,
            180.0,
            77.0,
        );
        let h = crop.width() as f32 * 0.5;
        let patch = extract_hud_minimap_patch(&crop, h, h, 77.0).unwrap();
        let res = if step == 0 {
            index.match_hud_minimap(&patch, None, true)
        } else {
            let hint = tracker.current_hint();
            index.match_hud_minimap(&patch, hint.as_ref(), true)
        };
        assert!(
            res.matched && res.floor_id.as_deref() == Some("floor_11801"),
            "Roundtrip Phase B step {} failed: {:?}",
            step,
            res
        );
        if step == 0 {
            assert!(tracker.ingest_expand_snapshot_observation(&res, ts));
        } else {
            assert!(tracker.ingest_observation(&res, ts));
        }
        ts += 125;
    }

    // Phase C: Transition to floor_11601 then floor_11604 via expand snapshot + local walking
    let sf1201 = pack.markers.iter().find(|m| m.id == "SF1201").unwrap().indoor.as_ref().unwrap();
    let bc1203 = pack.markers.iter().find(|m| m.id == "BC1203").unwrap().indoor.as_ref().unwrap();
    for &(fl_img, exp_fid, bx, by) in &[
        (&b1_rgba, "floor_11601", sf1201.x as f32, sf1201.y as f32),
        (&b4_rgba, "floor_11604", bc1203.x as f32, bc1203.y as f32),
    ] {
        let crop0 = simulate_realistic_sewer_hud_rgba(
            fl_img,
            None,
            bx,
            by,
            CANONICAL_INDOOR_MAP_PX_PER_HUD_PX,
            0.0,
            90.0,
            77.0,
        );
        let h0 = crop0.width() as f32 * 0.5;
        let patch0 = extract_hud_minimap_patch(&crop0, h0, h0, 77.0).unwrap();
        let res0 = index.match_hud_minimap(&patch0, None, true);
        assert!(res0.matched && res0.scene_id.as_deref() == Some("current_indoor_116"));
        assert!(tracker.ingest_expand_snapshot_observation(&res0, ts));
        ts += 125;

        for step in 1..=2 {
            let crop = simulate_realistic_sewer_hud_rgba(
                fl_img,
                None,
                bx + step as f32 * 2.0,
                by,
                CANONICAL_INDOOR_MAP_PX_PER_HUD_PX,
                0.0,
                90.0,
                77.0,
            );
            let h = crop.width() as f32 * 0.5;
            let patch = extract_hud_minimap_patch(&crop, h, h, 77.0).unwrap();
            let hint = tracker.current_hint();
            let res = index.match_hud_minimap(&patch, hint.as_ref(), true);
            assert!(res.matched && res.target_kind == "indoor", "Phase C {} step {} lost lock", exp_fid, step);
            assert!(tracker.ingest_observation(&res, ts));
            ts += 125;
        }
    }

    // Phase D: Return back to surface on 1 expand snapshot + walk 2 frames
    for step in 0..3 {
        let crop = simulate_realistic_surface_hud_rgba(
            &surface_gray,
            3180.0 + step as f32 * 2.5,
            1950.0,
            0.0,
            90.0,
            77.0,
        );
        let h = crop.width() as f32 * 0.5;
        let patch = extract_hud_minimap_patch(&crop, h, h, 77.0).unwrap();
        let res = if step == 0 {
            index.match_hud_minimap(&patch, None, true)
        } else {
            let hint = tracker.current_hint();
            index.match_hud_minimap(&patch, hint.as_ref(), true)
        };
        assert!(res.matched && res.target_kind == "surface");
        if step == 0 {
            assert!(tracker.ingest_expand_snapshot_observation(&res, ts));
        } else {
            assert!(tracker.ingest_observation(&res, ts));
        }
        ts += 125;
    }

    let final_payload = tracker.build_payload(true, 10, ts + 200);
    assert_eq!(final_payload.target_kind, "surface");
    assert!(
        final_payload.segments.len() >= 5,
        "Expected cleanly segmented trails across Surface -> 11801 -> 11601 -> 11604 -> Surface, got {}",
        final_payload.segments.len()
    );
    assert_eq!(final_payload.segments[0].target_kind, "surface");
    assert_eq!(final_payload.segments[1].floor_id.as_deref(), Some("floor_11801"));
    assert_eq!(final_payload.segments.last().unwrap().target_kind, "surface");

    let _ = std::fs::remove_file(&cache_file);
    let _ = std::fs::remove_file(cache_file.with_extension("dense"));
}
