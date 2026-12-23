use image::{Rgba, RgbaImage};
use silver_palace_map_companion_lib::minimap_tracker::{
    MinimapTrackerCore, TrackingAvailabilityTracker, NO_HUD_UNAVAILABLE_STREAK,
};
use silver_palace_map_companion_lib::pack_loader::{parse_pack_from_dir, sanitize_rel_path};
use silver_palace_map_companion_lib::proximity_hud::{
    compute_relative_angle_deg, compute_world_bearing_deg, wrap_signed_180, ProximityEngine,
};
use silver_palace_map_companion_lib::screen_capture::{compute_minimap_roi_spec, ScreenRect};
use silver_palace_map_companion_lib::storage::{load_config, load_progress, AppConfig, ProgressStore};
use silver_palace_map_companion_lib::vision_sync::{
    extract_hud_minimap_patch, MapFeatureIndex, MinimapHint, CANONICAL_HUD_R_INNER,
    CANONICAL_INDOOR_MAP_PX_PER_HUD_PX, CANONICAL_MAP_PX_PER_HUD_PX,
};
use std::path::PathBuf;
use std::time::Instant;

fn cached_pack_paths() -> Option<(PathBuf, PathBuf)> {
    let appdata = std::env::var_os("APPDATA").map(PathBuf::from)?;
    let app_dir = appdata.join("com.silverpalace.mapcompanion");
    let pack_dir = app_dir.join("pack-cache");
    let cache_file = app_dir.join("feature_index_v3.bin");
    if pack_dir.join("data.js").is_file() && pack_dir.join("assets").join("map.webp").is_file() {
        Some((pack_dir, cache_file))
    } else {
        None
    }
}

fn sample_rgba_bilinear(img: &RgbaImage, x: f32, y: f32) -> [u8; 4] {
    let w = img.width() as i32;
    let h = img.height() as i32;
    if x < 0.0 || y < 0.0 || x >= (w - 1) as f32 || y >= (h - 1) as f32 {
        return [18, 18, 20, 255];
    }
    let x0 = x.floor() as u32;
    let y0 = y.floor() as u32;
    let fx = x - x0 as f32;
    let fy = y - y0 as f32;
    let p00 = img.get_pixel(x0, y0).0;
    let p10 = img.get_pixel(x0 + 1, y0).0;
    let p01 = img.get_pixel(x0, y0 + 1).0;
    let p11 = img.get_pixel(x0 + 1, y0 + 1).0;
    let mut out = [0u8; 4];
    for c in 0..4 {
        let top = p00[c] as f32 + (p10[c] as f32 - p00[c] as f32) * fx;
        let bot = p01[c] as f32 + (p11[c] as f32 - p01[c] as f32) * fx;
        out[c] = (top + (bot - top) * fy).round().clamp(0.0, 255.0) as u8;
    }
    out
}

/// Renders a realistic Silver Palace 3D HUD circular minimap crop directly from a real map image
/// (surface `map.webp` or any underground `floor_*.webp`) with bronze bezel, 4 compass medallions,
/// optional darkening/dimming, and warm-gold V-chevron player arrow.
fn render_hud_crop_from_real_map(
    map_rgba: &RgbaImage,
    is_indoor: bool,
    map_x: f32,
    map_y: f32,
    map_rot_deg: f32,
    world_heading_deg: f32,
    r_inner: f32,
    brightness_mul: f32,
) -> RgbaImage {
    let side = ((r_inner * 2.88).ceil() as u32).max(200);
    let mut img = RgbaImage::from_pixel(side, side, Rgba([44, 52, 60, 255]));
    let cx = side as f32 * 0.5;
    let cy = side as f32 * 0.5;

    let canonical_scale = if is_indoor {
        CANONICAL_INDOOR_MAP_PX_PER_HUD_PX
    } else {
        CANONICAL_MAP_PX_PER_HUD_PX
    };
    let map_px_per_hud = (canonical_scale * CANONICAL_HUD_R_INNER) / r_inner;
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
            let mut px = [44u8, 52, 60, 255];

            if dist <= r_inner * 0.98 {
                let mx = map_x + map_px_per_hud * (dx * ct - dy * st);
                let my = map_y + map_px_per_hud * (dx * st + dy * ct);
                let sampled = sample_rgba_bilinear(map_rgba, mx, my);
                if is_indoor && sampled[3] < 160 {
                    px = [18, 20, 24, 255];
                } else {
                    px = [sampled[0], sampled[1], sampled[2], 255];
                }
            } else if dist <= r_inner * 1.07 {
                let v = if dist < r_inner * 1.02 { 174 } else { 144 };
                px = [v, v.saturating_sub(8), v.saturating_sub(24), 255];
            } else if dist <= r_inner * 1.11 {
                px = [32, 32, 28, 255];
            }

            // 4 dark obsidian N/E/S/W compass medallions
            for k in 0..4 {
                let c_rad = (map_rot_deg + k as f32 * 90.0 - 90.0).to_radians();
                let bx = cx + c_rad.cos() * (r_inner * 1.03);
                let by = cy + c_rad.sin() * (r_inner * 1.03);
                if (x as f32 + 0.5 - bx).hypot(y as f32 + 0.5 - by) <= r_inner * 0.10 {
                    px = [22, 22, 20, 255];
                }
            }

            // Warm-gold centered player chevron
            let ux = (dx * ca + dy * sa) / arrow_s;
            let uy = (-dx * sa + dy * ca) / arrow_s;
            let in_v = uy >= -13.5
                && uy <= 8.5
                && ux.abs() <= (uy + 13.5) * 0.52
                && ux.abs() >= ((uy + 4.5).max(0.0)) * 0.56;
            let in_tail = (ux.abs() / 4.2 + (uy - 4.0).abs() / 4.6) <= 1.0;
            if in_v || in_tail {
                px = [248, 237, 190, 255];
            }

            if (brightness_mul - 1.0).abs() > 1e-3 {
                px[0] = (px[0] as f32 * brightness_mul).round().clamp(0.0, 255.0) as u8;
                px[1] = (px[1] as f32 * brightness_mul).round().clamp(0.0, 255.0) as u8;
                px[2] = (px[2] as f32 * brightness_mul).round().clamp(0.0, 255.0) as u8;
            }
            img.put_pixel(x, y, Rgba(px));
        }
    }
    img
}

/// Picks a textured playable interior pixel on a real map (near an actual marker on that floor),
/// preferring chambers that are visually distinct from sibling floors when multiple floors share a scene.
fn find_anchor_on_floor(
    pack: &silver_palace_map_companion_lib::pack_loader::PackData,
    scene_id: &str,
    floor_id: &str,
    floor_rgba: &RgbaImage,
    sibling_imgs: &[(String, &RgbaImage)],
) -> (f32, f32) {
    let mut best = None;
    let mut best_score = -1.0f64;
    for m in &pack.markers {
        if let Some(ind) = &m.indoor {
            if ind.s == scene_id && ind.f == floor_id {
                let cx = ind.x as i32;
                let cy = ind.y as i32;
                let (mut s, mut s2, mut n) = (0.0f64, 0.0f64, 0usize);
                let mut min_sib_diff = if sibling_imgs.is_empty() { 100.0f64 } else { f64::INFINITY };
                for &(ref sfid, simg) in sibling_imgs {
                    if sfid == floor_id || simg.width() != floor_rgba.width() || simg.height() != floor_rgba.height() {
                        continue;
                    }
                    let mut diff_sum = 0.0f64;
                    let mut dn = 0usize;
                    for dy in (-48..=48).step_by(6) {
                        for dx in (-48..=48).step_by(6) {
                            let px = (cx + dx).clamp(0, floor_rgba.width() as i32 - 1) as u32;
                            let py = (cy + dy).clamp(0, floor_rgba.height() as i32 - 1) as u32;
                            let p = floor_rgba.get_pixel(px, py).0;
                            let q = simg.get_pixel(px, py).0;
                            let vp = if p[3] < 160 { 18.0 } else { 0.299 * p[0] as f64 + 0.587 * p[1] as f64 + 0.114 * p[2] as f64 };
                            let vq = if q[3] < 160 { 18.0 } else { 0.299 * q[0] as f64 + 0.587 * q[1] as f64 + 0.114 * q[2] as f64 };
                            diff_sum += (vp - vq).abs();
                            dn += 1;
                        }
                    }
                    if dn > 0 {
                        min_sib_diff = min_sib_diff.min(diff_sum / dn as f64);
                    }
                }
                if !min_sib_diff.is_finite() {
                    min_sib_diff = 100.0;
                }
                for dy in (-48..=48).step_by(4) {
                    for dx in (-48..=48).step_by(4) {
                        let px = (cx + dx).clamp(0, floor_rgba.width() as i32 - 1) as u32;
                        let py = (cy + dy).clamp(0, floor_rgba.height() as i32 - 1) as u32;
                        let p = floor_rgba.get_pixel(px, py).0;
                        let v = if p[3] < 160 {
                            18.0
                        } else {
                            0.299 * p[0] as f64 + 0.587 * p[1] as f64 + 0.114 * p[2] as f64
                        };
                        s += v;
                        s2 += v * v;
                        n += 1;
                    }
                }
                let mean = s / n as f64;
                let var = s2 / n as f64 - mean * mean;
                // Weight inter-floor distinctiveness strongly while keeping high texture contrast
                let score = var.sqrt() + min_sib_diff * 4.5;
                if var > 180.0 && score > best_score {
                    best_score = score;
                    best = Some((ind.x as f32, ind.y as f32));
                }
            }
        }
    }
    best.expect("expected at least one textured marker on floor")
}

#[test]
fn real_map_surface_underground_seamless_switching_and_benchmarks() {
    let Some((pack_dir, cache_file)) = cached_pack_paths() else {
        println!("Skipping real_map_surface_underground_seamless_switching_and_benchmarks (no cached pack)");
        return;
    };

    let t_load = Instant::now();
    let pack = parse_pack_from_dir(&pack_dir).expect("parse cached pack");
    let index = MapFeatureIndex::load_or_build(&pack, &cache_file).expect("load vision index");
    println!("Index reload time: {:.1}ms", t_load.elapsed().as_secs_f64() * 1000.0);

    let surface_rgba = image::open(pack_dir.join("assets").join("map.webp"))
        .expect("open map.webp")
        .to_rgba8();

    let mut floor_images = Vec::new();
    for sc in &pack.indoor.scenes {
        let mut raw_scene_floors = Vec::new();
        for fl in &sc.floors {
            let rel = fl.img.trim_start_matches("./");
            let img = image::open(pack_dir.join(rel))
                .expect("open floor webp")
                .to_rgba8();
            raw_scene_floors.push((fl.id.clone(), img));
        }
        for (fid, img) in &raw_scene_floors {
            let sib_refs: Vec<(String, &RgbaImage)> = raw_scene_floors
                .iter()
                .map(|(id, im)| (id.clone(), im))
                .collect();
            let (ax, ay) = find_anchor_on_floor(&pack, &sc.id, fid, img, &sib_refs);
            floor_images.push((sc.id.clone(), fid.clone(), img.clone(), ax, ay));
        }
    }
    assert_eq!(floor_images.len(), 7, "Expected all 7 underground sewer floors");

    // 1. Benchmark extract_hud_minimap_patch + local tracking + global acquisition on real surface
    let surf_x = 4080.0f32;
    let surf_y = 992.0f32;
    let r1080 = 76.79f32;
    let crop_surf = render_hud_crop_from_real_map(&surface_rgba, false, surf_x, surf_y, 0.0, 125.0, r1080, 1.0);
    let half = crop_surf.width() as f32 * 0.5;

    let t_ext = Instant::now();
    let mut patch_surf = None;
    for _ in 0..20 {
        patch_surf = Some(extract_hud_minimap_patch(&crop_surf, half, half, r1080).unwrap());
    }
    let ext_avg_ms = t_ext.elapsed().as_secs_f64() * 1000.0 / 20.0;
    let patch_surf = patch_surf.unwrap();

    let t_gs = Instant::now();
    let gs_res = index.match_hud_minimap(&patch_surf, None, false);
    let gs_ms = t_gs.elapsed().as_secs_f64() * 1000.0;
    assert!(gs_res.matched && gs_res.target_kind == "surface", "Surface global lock failed: {:?}", gs_res);
    let [gmx, gmy] = gs_res.map_pixel.unwrap();
    assert!((gmx - surf_x as f64).hypot(gmy - surf_y as f64) < 3.0);

    let hint_surf = MinimapHint {
        target_kind: "surface".to_string(),
        scene_id: None,
        floor_id: None,
        map_x: gmx + 6.0,
        map_y: gmy - 4.0,
        scale_map_per_screen: gs_res.scale_map_per_screen.unwrap_or(CANONICAL_MAP_PX_PER_HUD_PX),
        heading_rad: gs_res.heading_deg.to_radians(),
        map_rot_deg: gs_res.map_rot_deg,
        roi_center: None,
    };
    let t_ls = Instant::now();
    for _ in 0..30 {
        let lr = index.match_hud_minimap(&patch_surf, Some(&hint_surf), true);
        assert!(lr.matched);
    }
    let ls_avg_ms = t_ls.elapsed().as_secs_f64() * 1000.0 / 30.0;

    println!(
        "BENCH Surface -> extract={:.2}ms, global={:.2}ms (conf={:.3}), local={:.2}ms",
        ext_avg_ms, gs_ms, gs_res.confidence, ls_avg_ms
    );

    // 2. Verify ALL 7 real underground sewer floors lock globally AND locally + measure latency!
    let mut tracker = MinimapTrackerCore::new();
    let mut ts = 1_750_000_000_000u64;

    // Cold-start on surface + walk 6 steps smoothly
    for step in 0..6 {
        let x = surf_x + step as f32 * 4.5;
        let y = surf_y + step as f32 * 2.5;
        let crop = render_hud_crop_from_real_map(&surface_rgba, false, x, y, 0.0, 118.0, r1080, 1.0);
        let h = crop.width() as f32 * 0.5;
        let p = extract_hud_minimap_patch(&crop, h, h, r1080).unwrap();
        let hint = tracker.current_hint();
        let res = index.match_hud_minimap(&p, hint.as_ref(), tracker.is_north_up_confirmed());
        assert!(res.matched && res.target_kind == "surface");
        let updated = tracker.ingest_observation(&res, ts);
        assert!(updated, "Surface walk step {} must update pose smoothly", step);
        ts += 125;
    }
    assert_eq!(tracker.build_payload(true, 10, ts).segments.len(), 1);

    // Transition seamlessly (and via loading gap) into EVERY underground floor and back to surface!
    let mut expected_segments = 1usize;
    for (idx_fl, (sid, fid, fl_img, ax, ay)) in floor_images.iter().enumerate() {
        let use_occlusion_gap = idx_fl % 2 == 1;
        if use_occlusion_gap {
            // Simulate black loading screen between surface/floor transition
            tracker.mark_occluded_gap();
            tracker.mark_occluded_gap();
            ts += 1500;
        }

        // Test both North-Up and Rotated minimap (e.g., 35° on odd floors)
        let rot = if idx_fl % 2 == 1 { 35.0 } else { 0.0 };
        let crop_in = render_hud_crop_from_real_map(fl_img, true, *ax, *ay, rot, 210.0, r1080, 1.0);
        let h = crop_in.width() as f32 * 0.5;
        let p_in = extract_hud_minimap_patch(&crop_in, h, h, r1080)
            .unwrap_or_else(|e| panic!("HUD gate rejected real sewer floor {}: {:?}", fid, e));

        let t_gi = Instant::now();
        let g_in = index.match_hud_minimap(&p_in, None, false);
        let gi_ms = t_gi.elapsed().as_secs_f64() * 1000.0;
        assert!(
            g_in.matched && g_in.target_kind == "indoor" && g_in.scene_id.as_deref() == Some(sid.as_str()),
            "Global match failed for {}:{} (rot={}): {:?}",
            sid, fid, rot, g_in
        );
        let [imx, imy] = g_in.map_pixel.unwrap();
        let pos_err = (imx - *ax as f64).hypot(imy - *ay as f64);
        println!(
            "BENCH Indoor {} ({} rot={:.0}°) -> matched={:?}, err={:.2}px, conf={:.3}, global={:.2}ms",
            fid, sid, rot, g_in.floor_id, pos_err, g_in.confidence, gi_ms
        );
        // Exact floor ID match must succeed on floor-distinct chambers across all 7 floors!
        assert_eq!(
            g_in.floor_id.as_deref(),
            Some(fid.as_str()),
            "Exact floor disambiguation failed for {}:{} (got {:?})",
            sid,
            fid,
            g_in.floor_id
        );
        assert!(pos_err < 5.0, "Indoor {} position error {:.2}px too large", fid, pos_err);

        // Confirm transition frames through MinimapTrackerCore using pending_hint local fast path
        let needed_frames = if use_occlusion_gap { 2 } else { 3 };
        let mut confirmed = false;
        for f in 0..needed_frames {
            let sx = *ax + f as f32 * 2.0;
            let sy = *ay + f as f32 * 1.0;
            let c_step = render_hud_crop_from_real_map(fl_img, true, sx, sy, rot, 210.0, r1080, 1.0);
            let ch = c_step.width() as f32 * 0.5;
            let p_step = extract_hud_minimap_patch(&c_step, ch, ch, r1080).unwrap();
            let obs = if f == 0 {
                g_in.clone()
            } else {
                let ph = tracker.pending_hint().expect("pending_hint must exist for fast local confirm");
                let loc = index.match_hud_minimap(&p_step, Some(&ph), false);
                assert!(loc.matched, "Pending local confirm frame {} failed on {}", f, fid);
                loc
            };
            let changed = tracker.ingest_observation(&obs, ts);
            ts += 125;
            if f + 1 == needed_frames {
                confirmed = changed;
            }
        }
        assert!(confirmed, "Layer transition to {} must confirm cleanly", fid);
        expected_segments += 1;

        let payload = tracker.build_payload(true, 10, ts);
        assert_eq!(payload.target_kind, "indoor");
        assert_eq!(payload.scene_id.as_deref(), Some(sid.as_str()));
        assert_eq!(payload.segments.len(), expected_segments);
        // Verify latest segment has NO cross-layer contamination
        assert_eq!(payload.segments.last().unwrap().target_kind, "indoor");

        // Now walk 3 steps inside the sewer -> MUST stay continuous on same segment
        for w_step in 1..=3 {
            let wx = *ax + (needed_frames as f32 + w_step as f32) * 2.0;
            let wy = *ay + (needed_frames as f32 + w_step as f32) * 1.0;
            let cw = render_hud_crop_from_real_map(fl_img, true, wx, wy, rot, 215.0, r1080, 1.0);
            let ch = cw.width() as f32 * 0.5;
            let pw = extract_hud_minimap_patch(&cw, ch, ch, r1080).unwrap();
            let cur_h = tracker.current_hint().unwrap();
            let loc = index.match_hud_minimap(&pw, Some(&cur_h), false);
            assert!(loc.matched, "Local indoor walk step {} failed on {}", w_step, fid);
            assert!(tracker.ingest_observation(&loc, ts));
            ts += 125;
        }
        assert_eq!(
            tracker.build_payload(true, 10, ts).segments.len(),
            expected_segments,
            "Continuous walking in {} must NOT split segments",
            fid
        );
    }

    // 3. Return from underground back to surface across ALL 12 real sewer entrances!
    let mut ent_ok = 0usize;
    for sc in &pack.indoor.scenes {
        for ent in &sc.entries {
            let ex = ent.pos[1] as f32;
            let ey = (pack.map_height as f64 - ent.pos[0]) as f32;
            let crop_ent = render_hud_crop_from_real_map(&surface_rgba, false, ex, ey, 0.0, 45.0, r1080, 1.0);
            let he = crop_ent.width() as f32 * 0.5;
            let p_ent = extract_hud_minimap_patch(&crop_ent, he, he, r1080)
                .unwrap_or_else(|e| panic!("HUD gate rejected real sewer entrance {}: {:?}", ent.id, e));
            let t_ge = Instant::now();
            let g_ent = index.match_hud_minimap(&p_ent, None, false);
            let ge_ms = t_ge.elapsed().as_secs_f64() * 1000.0;
            println!(
                "BENCH Surface exit {} ({:.0},{:.0}) -> matched={} kind={} conf={:.3} err={:?} time={:.2}ms",
                ent.id,
                ex,
                ey,
                g_ent.matched,
                g_ent.target_kind,
                g_ent.confidence,
                g_ent.map_pixel.map(|[x, y]| (x - ex as f64).hypot(y - ey as f64)),
                ge_ms
            );
            assert!(
                g_ent.matched && g_ent.target_kind == "surface",
                "Surface exit {} failed global re-lock: {:?}",
                ent.id, g_ent
            );
            let [mx, my] = g_ent.map_pixel.unwrap();
            assert!((mx - ex as f64).hypot(my - ey as f64) < 5.0, "Surface exit {} error too large", ent.id);
            ent_ok += 1;
        }
    }
    assert_eq!(ent_ok, 12);

    tracker.mark_occluded_gap();
    tracker.mark_occluded_gap();
    ts += 1400;
    let first_ent = &pack.indoor.scenes[0].entries[0];
    let back_x = first_ent.pos[1] as f32;
    let back_y = (pack.map_height as f64 - first_ent.pos[0]) as f32;
    let crop_back = render_hud_crop_from_real_map(&surface_rgba, false, back_x, back_y, 0.0, 45.0, r1080, 1.0);
    let hb = crop_back.width() as f32 * 0.5;
    let p_back = extract_hud_minimap_patch(&crop_back, hb, hb, r1080).unwrap();
    let g_back = index.match_hud_minimap(&p_back, None, false);
    assert!(g_back.matched && g_back.target_kind == "surface", "g_back failed: {:?}", g_back);
    assert!(!tracker.ingest_observation(&g_back, ts)); // frame 1 of 2 after occlusion gap
    ts += 125;
    let ph_back = tracker.pending_hint().unwrap();
    let l_back = index.match_hud_minimap(&p_back, Some(&ph_back), false);
    assert!(l_back.matched && l_back.target_kind == "surface");
    assert!(tracker.ingest_observation(&l_back, ts)); // frame 2 confirms!
    expected_segments += 1;
    let final_payload = tracker.build_payload(true, 10, ts);
    assert_eq!(final_payload.target_kind, "surface");
    assert_eq!(final_payload.segments.len(), expected_segments);
    assert!((final_payload.lat_lng.unwrap()[1] - back_x as f64).abs() < 4.0);
}

#[test]
fn in_game_non_map_pages_never_corrupt_tracking_or_trail() {
    let Some((pack_dir, cache_file)) = cached_pack_paths() else {
        println!("Skipping in_game_non_map_pages_never_corrupt_tracking_or_trail (no cached pack)");
        return;
    };
    let pack = parse_pack_from_dir(&pack_dir).expect("parse cached pack");
    let index = MapFeatureIndex::load_or_build(&pack, &cache_file).expect("load vision index");
    let surface_rgba = image::open(pack_dir.join("assets").join("map.webp"))
        .expect("open map.webp")
        .to_rgba8();

    let r1080 = 76.79f32;
    let mut tracker = MinimapTrackerCore::new();
    let mut ts = 1_750_100_000_000u64;

    // 1. Lock player smoothly walking on surface
    for step in 0..5 {
        let crop = render_hud_crop_from_real_map(
            &surface_rgba,
            false,
            3400.0 + step as f32 * 3.0,
            1600.0,
            0.0,
            90.0,
            r1080,
            1.0,
        );
        let h = crop.width() as f32 * 0.5;
        let p = extract_hud_minimap_patch(&crop, h, h, r1080).unwrap();
        let hint = tracker.current_hint();
        let res = index.match_hud_minimap(&p, hint.as_ref(), tracker.is_north_up_confirmed());
        assert!(res.matched);
        assert!(tracker.ingest_observation(&res, ts));
        ts += 125;
    }
    let pose_before = tracker.build_payload(true, 10, ts);
    assert_eq!(pose_before.segments.len(), 1);
    let pts_before = pose_before.segments[0].points.len();

    // 2. Synthesize realistic in-game non-map UI screens in the minimap ROI:
    let side = 224u32;
    let half = side as f32 * 0.5;

    // (a) Black loading screen
    let black_screen = RgbaImage::from_pixel(side, side, Rgba([8, 9, 12, 255]));
    // (b) Bright white flash / teleport transition
    let white_flash = RgbaImage::from_pixel(side, side, Rgba([248, 246, 240, 255]));
    // (c) Pause/Menu dimmed overlay (50% brightness over live minimap)
    let dimmed_pause = render_hud_crop_from_real_map(&surface_rgba, false, 3412.0, 1600.0, 0.0, 90.0, r1080, 0.52);
    // (d) Inventory / Equipment grid with golden rarity frames & warm badges
    let mut inventory_ui = RgbaImage::from_pixel(side, side, Rgba([24, 28, 38, 255]));
    for gy in 0..4u32 {
        for gx in 0..4u32 {
            let x0 = 12 + gx * 50;
            let y0 = 12 + gy * 50;
            for dy in 0..42u32 {
                for dx in 0..42u32 {
                    let border = dx < 2 || dy < 2 || dx >= 40 || dy >= 40;
                    let px = if border { [228, 198, 120, 255] } else { [38, 44, 58, 255] };
                    inventory_ui.put_pixel(x0 + dx, y0 + dy, Rgba(px));
                }
            }
        }
    }
    // (e) Character / Dialogue portrait UI with circular avatar + gold ring
    let mut dialogue_ui = RgbaImage::from_pixel(side, side, Rgba([18, 20, 26, 255]));
    for y in 0..side {
        for x in 0..side {
            let d = (x as f32 - half).hypot(y as f32 - half);
            if d < r1080 * 0.95 {
                let tone = ((x * 3 + y * 5) % 120 + 60) as u8;
                dialogue_ui.put_pixel(x, y, Rgba([tone, tone.saturating_sub(15), tone.saturating_sub(20), 255]));
            } else if d < r1080 * 1.06 {
                dialogue_ui.put_pixel(x, y, Rgba([210, 185, 130, 255]));
            }
        }
    }
    // (f) Unmapped indoor shop (real bezel + chevron, flat dark void inside minimap)
    let void_map = RgbaImage::from_pixel(256, 256, Rgba([18, 19, 22, 255]));
    let unmapped_shop = render_hud_crop_from_real_map(&void_map, false, 128.0, 128.0, 0.0, 45.0, r1080, 1.0);

    for (name, screen) in [
        ("black_loading", &black_screen),
        ("white_flash", &white_flash),
        ("dimmed_pause_menu", &dimmed_pause),
        ("inventory_grid_ui", &inventory_ui),
        ("dialogue_portrait_ui", &dialogue_ui),
        ("unmapped_void_shop", &unmapped_shop),
    ] {
        let h = screen.width() as f32 * 0.5;
        let gate = extract_hud_minimap_patch(screen, h, h, r1080);
        assert!(
            gate.is_err(),
            "In-game non-map page '{}' MUST be rejected by HUD gate!",
            name
        );
        // Simulate 3 occluded ticks for each menu screen
        for _ in 0..3 {
            tracker.mark_occluded_gap();
            ts += 260;
        }
    }

    // Verify zero corruption of pose or trail while in menus
    let pose_during = tracker.build_payload(true, 10, ts);
    assert_eq!(pose_during.segments.len(), 1);
    assert_eq!(pose_during.segments[0].points.len(), pts_before);

    // 3. Close menu at the SAME location (walked 3px) -> MUST resume seamlessly on the SAME segment!
    let crop_resume = render_hud_crop_from_real_map(&surface_rgba, false, 3415.0, 1602.0, 0.0, 95.0, r1080, 1.0);
    let hr = crop_resume.width() as f32 * 0.5;
    let p_resume = extract_hud_minimap_patch(&crop_resume, hr, hr, r1080).unwrap();
    let hint_after_menu = tracker.current_hint().unwrap();
    let loc_resume = index.match_hud_minimap(&p_resume, Some(&hint_after_menu), true);
    assert!(loc_resume.matched);
    assert!(tracker.ingest_observation(&loc_resume, ts));
    let pose_resumed = tracker.build_payload(true, 10, ts);
    assert_eq!(
        pose_resumed.segments.len(),
        1,
        "Closing menu at same location MUST continue existing trail segment seamlessly"
    );
    assert!(pose_resumed.segments[0].points.len() >= pts_before + 1);
}

#[test]
fn resolutions_aspect_ratios_storage_and_security_edge_cases() {
    // 1. Resolution & aspect ratio tests (including 4K, 21:9 ultrawide, 16:10, negative multi-monitor coords)
    let cases = [
        ScreenRect { x: 0, y: 0, w: 1280, h: 720 },
        ScreenRect { x: 0, y: 0, w: 1920, h: 1080 },
        ScreenRect { x: 0, y: 0, w: 2560, h: 1440 },
        ScreenRect { x: 0, y: 0, w: 3840, h: 2160 },
        ScreenRect { x: 0, y: 0, w: 2560, h: 1080 },
        ScreenRect { x: 0, y: 0, w: 3440, h: 1440 },
        ScreenRect { x: -1920, y: 0, w: 1920, h: 1080 },
        ScreenRect { x: 1920, y: -120, w: 1920, h: 1200 },
    ];
    for rc in cases {
        let spec = compute_minimap_roi_spec(rc);
        assert!(spec.capture_rect.w >= 200 && spec.capture_rect.h >= 200);
        assert!(spec.capture_rect.x >= rc.x && spec.capture_rect.y >= rc.y);
        assert!(spec.capture_rect.x + spec.capture_rect.w as i32 <= rc.x + rc.w as i32);
        assert!(spec.capture_rect.y + spec.capture_rect.h as i32 <= rc.y + rc.h as i32);
        assert!(spec.nominal_r_inner >= 45.0);
        let core = spec.core_screen_rect();
        assert!(core.intersects(&spec.capture_rect));
    }

    // 2. Path traversal sanitization in sppack://
    assert!(sanitize_rel_path("../secret.txt").is_err());
    assert!(sanitize_rel_path("assets/../../windows/win.ini").is_err());
    assert!(sanitize_rel_path("%2e%2e/config.json").is_err());
    assert!(sanitize_rel_path("").is_err());
    assert!(sanitize_rel_path("/assets/map.webp").is_ok());

    // 3. Corrupted config/progress recovery + bad Gucia import resilience
    let tmp = std::env::temp_dir().join(format!("sp_edge_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    std::fs::write(tmp.join("config.json"), "{broken json!!!").unwrap();
    std::fs::write(tmp.join("progress.json"), "not valid json").unwrap();
    let cfg = load_config(&tmp);
    assert_eq!(cfg.hotkey_toggle, AppConfig::default().hotkey_toggle);
    let prog = load_progress(&tmp);
    assert!(prog.collected_ids.is_empty());

    let mut store = ProgressStore::default();
    assert!(store.import_gucia_json("{}").is_ok());
    assert!(store.import_gucia_json("12345").is_err());
    assert!(store.import_gucia_json("{\"__idScheme\":\"wrong-scheme\"}").is_err());
    assert!(store.import_gucia_json("[123, 456]").is_err());
    assert!(store.restore_snapshot(99).is_err());
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn all_sewer_exits_rotated_and_incremental_trail_payload_equivalence() {
    let Some((pack_dir, cache_file)) = cached_pack_paths() else {
        return;
    };
    let pack = parse_pack_from_dir(&pack_dir).expect("parse cached pack");
    let index = MapFeatureIndex::load_or_build(&pack, &cache_file).expect("load vision index");
    let surface_rgba = image::open(pack_dir.join("assets").join("map.webp"))
        .expect("open map.webp")
        .to_rgba8();
    let r1080 = 76.79f32;

    // Verify rotated (37° and 142°) global surface re-lock at all 12 real sewer exits
    let mut tested = 0usize;
    for (idx_e, ent) in pack.indoor.scenes.iter().flat_map(|s| s.entries.iter()).enumerate() {
        let rot = if idx_e % 2 == 0 { 37.0 } else { 142.0 };
        let ex = ent.pos[1] as f32;
        let ey = (pack.map_height as f64 - ent.pos[0]) as f32;
        let crop_ent = render_hud_crop_from_real_map(&surface_rgba, false, ex, ey, rot, 125.0, r1080, 1.0);
        let he = crop_ent.width() as f32 * 0.5;
        let p_ent = extract_hud_minimap_patch(&crop_ent, he, he, r1080).unwrap();
        let glob = index.match_hud_minimap(&p_ent, None, false);
        assert!(
            glob.matched && glob.target_kind == "surface",
            "Rotated ({}°) global match failed at {} ({:.0},{:.0}): {:?}",
            rot, ent.id, ex, ey, glob
        );
        let [mx, my] = glob.map_pixel.unwrap();
        let err = (mx - ex as f64).hypot(my - ey as f64);
        assert!(err < 5.0, "Rotated ({}°) error {:.2}px too large at {}", rot, err, ent.id);
        tested += 1;
    }
    assert_eq!(tested, 12);

    // Verify incremental `build_live_payload` produces the EXACT same trail points as `build_payload`
    use silver_palace_map_companion_lib::vision_sync::MinimapMatchResult;
    let mut tr = MinimapTrackerCore::new();
    let base_t = 1_750_300_000_000u64;
    let mut reconstructed: Vec<Vec<(f64, f64, u64)>> = Vec::new();
    let mut inc_count = 0usize;

    for step in 0..40u64 {
        let mx = 2500.0 + step as f64 * 4.0;
        let my = 1800.0 + (step as f64 * 0.25).sin() * 8.0;
        let obs = MinimapMatchResult {
            matched: true,
            occluded: false,
            target_kind: "surface".to_string(),
            scene_id: None,
            floor_id: None,
            map_pixel: Some([mx, my]),
            leaflet_pos: Some([4096.0 - my, mx]),
            scale_map_per_screen: Some(CANONICAL_MAP_PX_PER_HUD_PX),
            heading_deg: 90.0,
            map_rot_deg: 0.0,
            inliers: 0,
            confidence: 0.90,
            used_gradient_fallback: false,
            elapsed_ms: 1,
        };
        assert!(tr.ingest_observation(&obs, base_t + step * 125));
        let p = tr.build_live_payload(true, 10, base_t + step * 125, false);
        if p.trail_incremental {
            inc_count += 1;
            if let Some(delta_seg) = p.segments.first() {
                let target_seg = reconstructed.last_mut().expect("must have initial full segment");
                for pt in &delta_seg.points {
                    target_seg.push((pt.lat, pt.lng, pt.timestamp_ms));
                }
            }
        } else {
            reconstructed = p
                .segments
                .iter()
                .map(|s| s.points.iter().map(|pt| (pt.lat, pt.lng, pt.timestamp_ms)).collect())
                .collect();
        }
    }
    assert!(inc_count >= 35, "Expected >= 35 incremental live deltas, got {}", inc_count);
    let full = tr.build_payload(true, 10, base_t + 40 * 125);
    assert_eq!(reconstructed.len(), full.segments.len());
    assert_eq!(reconstructed[0].len(), full.segments[0].points.len());
    for (a, b) in reconstructed[0].iter().zip(full.segments[0].points.iter()) {
        assert!((a.0 - b.lat).abs() < 1e-9 && (a.1 - b.lng).abs() < 1e-9 && a.2 == b.timestamp_ms);
    }
}

#[test]
fn trajectory_7200_point_stress_benchmark() {
    use silver_palace_map_companion_lib::vision_sync::MinimapMatchResult;
    let mut tracker = MinimapTrackerCore::new();
    let base_t = 1_750_200_000_000u64;

    let t_ing = Instant::now();
    for step in 0..8500u64 {
        let angle = (step as f64) * 0.05;
        let mx = 3000.0 + (step as f64) * 0.15 + angle.cos() * 45.0;
        let my = 2000.0 + angle.sin() * 45.0;
        let obs = MinimapMatchResult {
            matched: true,
            occluded: false,
            target_kind: "surface".to_string(),
            scene_id: None,
            floor_id: None,
            map_pixel: Some([mx, my]),
            leaflet_pos: Some([4096.0 - my, mx]),
            scale_map_per_screen: Some(CANONICAL_MAP_PX_PER_HUD_PX),
            heading_deg: ((angle.to_degrees() + 90.0).rem_euclid(360.0)) as f32,
            map_rot_deg: 0.0,
            inliers: 0,
            confidence: 0.88,
            used_gradient_fallback: false,
            elapsed_ms: 1,
        };
        tracker.ingest_observation(&obs, base_t + step * 125);
    }
    let ing_ms = t_ing.elapsed().as_secs_f64() * 1000.0;

    let t_build = Instant::now();
    let mut total_pts = 0usize;
    for _ in 0..100 {
        let p = tracker.build_payload(true, 15, base_t + 8500 * 125);
        total_pts = p.segments.iter().map(|s| s.points.len()).sum();
    }
    let build_avg_ms = t_build.elapsed().as_secs_f64() * 1000.0 / 100.0;
    println!(
        "BENCH Trail 8500 steps -> ingest_total={:.2}ms ({:.3}ms/step), build_payload_avg={:.3}ms, retained_pts={}",
        ing_ms,
        ing_ms / 8500.0,
        build_avg_ms,
        total_pts
    );
    assert!(total_pts <= 7200);
    assert!(total_pts >= 500);
}

#[test]
fn room_never_triggers_unavailable_while_menus_and_cutscenes_do() {
    let Some((pack_dir, cache_file)) = cached_pack_paths() else {
        println!("Skipping room_never_triggers_unavailable_while_menus_and_cutscenes_do (no cached pack)");
        return;
    };
    let pack = parse_pack_from_dir(&pack_dir).expect("parse cached pack");
    let t0 = Instant::now();
    let index = MapFeatureIndex::load_or_build(&pack, &cache_file).expect("load vision index");
    let t_first = t0.elapsed().as_secs_f64() * 1000.0;
    let t1 = Instant::now();
    let _index2 = MapFeatureIndex::load_or_build(&pack, &cache_file).expect("reload dense-cached index");
    let t_cached = t1.elapsed().as_secs_f64() * 1000.0;
    println!(
        "BENCH SPVSYNC5 dense-cached index reload: first={:.1}ms, warm_reload={:.1}ms",
        t_first, t_cached
    );

    let surface_rgba = image::open(pack_dir.join("assets").join("map.webp"))
        .expect("open map.webp")
        .to_rgba8();
    let r1080 = 76.79f32;
    let mut av = TrackingAvailabilityTracker::new();

    // Helper simulating one tracker tick on a minimap ROI crop + optional full-screen M-map check
    let run_tick = |av: &mut TrackingAvailabilityTracker,
                    crop: &RgbaImage,
                    full_screen_opt: Option<&RgbaImage>| {
        let h = crop.width() as f32 * 0.5;
        match extract_hud_minimap_patch(crop, h, h, r1080) {
            Ok(patch) => {
                let _ = av.on_hud_present_transient();
                let res = index.match_hud_minimap(&patch, None, false);
                if res.matched {
                    let _ = av.on_matched();
                } else {
                    let _ = av.on_in_room();
                }
            }
            Err(rej) if rej.indicates_in_room_hud() => {
                let _ = av.on_in_room();
            }
            Err(_) => {
                if av.record_no_hud_frame() {
                    let is_mmap = full_screen_opt
                        .map(|fs| index.match_viewport_rgba(fs).matched)
                        .unwrap_or(false);
                    if is_mmap {
                        let _ = av.on_matched();
                    } else {
                        let _ = av.confirm_unavailable();
                    }
                }
            }
        }
    };

    // 1. Start in overworld -> tracking
    let overworld = render_hud_crop_from_real_map(&surface_rgba, false, 3400.0, 1600.0, 0.0, 90.0, r1080, 1.0);
    run_tick(&mut av, &overworld, None);
    assert_eq!(av.payload().status, "tracking");

    // 2. Test 6 distinct indoor ROOM scenarios -> MUST NEVER trigger `unavailable`!
    // (a) Dark-void unmapped shop/apartment room (real bezel + chevron, dark blank interior)
    let void_map = RgbaImage::from_pixel(256, 256, Rgba([18, 19, 22, 255]));
    let room_void = render_hud_crop_from_real_map(&void_map, false, 128.0, 128.0, 0.0, 45.0, r1080, 1.0);

    // (b) Textured unmapped custom room floorplan (octagonal boutique interior with warm tiles
    //     and circular rug NOT matching map.webp or any sewer chamber)
    let mut custom_room_map = RgbaImage::from_pixel(256, 256, Rgba([22, 24, 28, 255]));
    for y in 0..256u32 {
        for x in 0..256u32 {
            let dx = (x as f32 - 128.0).abs();
            let dy = (y as f32 - 128.0).abs();
            let oct = dx.max(dy).max((dx + dy) * 0.72);
            if oct <= 76.0 {
                let d_rug = ((x as f32 - 128.0).hypot(y as f32 - 128.0) - 34.0).abs();
                let checker = ((x / 10 + y / 10) % 2) == 0;
                let px = if oct >= 71.0 {
                    [204, 194, 174, 255]
                } else if d_rug <= 4.5 {
                    [156, 98, 86, 255]
                } else if checker {
                    [92, 84, 72, 255]
                } else {
                    [68, 62, 54, 255]
                };
                custom_room_map.put_pixel(x, y, Rgba(px));
            }
        }
    }
    let room_custom_north = render_hud_crop_from_real_map(&custom_room_map, false, 128.0, 128.0, 0.0, 120.0, r1080, 1.0);
    let room_custom_rot = render_hud_crop_from_real_map(&custom_room_map, false, 128.0, 128.0, 42.0, 120.0, r1080, 1.0);

    // (c) Sunlit room where bright outdoor window washes out 1 quadrant of the bezel
    let mut room_bright_quad = room_void.clone();
    let half_u = room_bright_quad.width() / 2;
    for y in 0..half_u {
        for x in half_u..room_bright_quad.width() {
            let d = (x as f32 - half_u as f32).hypot(y as f32 - half_u as f32);
            if d > r1080 * 0.82 {
                room_bright_quad.put_pixel(x, y, Rgba([170, 166, 152, 255]));
            }
        }
    }

    // (d) Room with bright NPC/doorway POI markers filling much of interior
    let mut room_busy_poi = room_void.clone();
    let cx_i = room_busy_poi.width() as i32 / 2;
    let cy_i = room_busy_poi.height() as i32 / 2;
    for &(ox, oy) in &[(-28i32, -24i32), (28, -22), (-26, 26), (26, 28), (0, -34)] {
        for dy in -7..=7i32 {
            for dx in -7..=7i32 {
                let px = (cx_i + ox + dx) as u32;
                let py = (cy_i + oy + dy) as u32;
                room_busy_poi.put_pixel(px, py, Rgba([235, 236, 238, 255]));
            }
        }
    }

    for (name, crop) in [
        ("room_dark_void", &room_void),
        ("room_custom_floorplan_north", &room_custom_north),
        ("room_custom_floorplan_rotated", &room_custom_rot),
        ("room_bright_quadrant_bezel", &room_bright_quad),
        ("room_dense_poi_icons", &room_busy_poi),
    ] {
        for tick in 0..10 {
            run_tick(&mut av, crop, None);
            assert!(
                !av.is_unavailable(),
                "CRITICAL REGRESSION: room '{}' falsely triggered unavailable Toast on tick {}! (state={:?})",
                name,
                tick,
                av.payload()
            );
        }
        assert_eq!(
            av.payload().status,
            "in_room",
            "Room '{}' should settle cleanly in in_room state",
            name
        );
    }

    // 3. Test 5 real non-map cutscene/menu screens -> MUST trigger `unavailable` cleanly!
    let side = 224u32;
    let black_cutscene = RgbaImage::from_pixel(side, side, Rgba([8, 9, 12, 255]));
    let white_transition = RgbaImage::from_pixel(side, side, Rgba([248, 246, 240, 255]));
    let dimmed_pause_menu =
        render_hud_crop_from_real_map(&surface_rgba, false, 3400.0, 1600.0, 0.0, 90.0, r1080, 0.52);
    let mut dialogue_cutscene = RgbaImage::from_pixel(side, side, Rgba([18, 20, 26, 255]));
    for y in 0..side {
        for x in 0..side {
            let d = (x as f32 - side as f32 * 0.5).hypot(y as f32 - side as f32 * 0.5);
            if d < r1080 * 0.95 {
                let tone = ((x * 3 + y * 5) % 120 + 60) as u8;
                dialogue_cutscene.put_pixel(x, y, Rgba([tone, tone.saturating_sub(15), tone.saturating_sub(20), 255]));
            }
        }
    }

    for (name, crop) in [
        ("black_cutscene", &black_cutscene),
        ("white_transition", &white_transition),
        ("dimmed_pause_menu", &dimmed_pause_menu),
        ("dialogue_cutscene", &dialogue_cutscene),
    ] {
        // Start from overworld tracking
        run_tick(&mut av, &overworld, None);
        assert_eq!(av.payload().status, "tracking");

        for _ in 0..NO_HUD_UNAVAILABLE_STREAK {
            run_tick(&mut av, crop, None);
        }
        assert!(
            av.is_unavailable(),
            "Non-map screen '{}' MUST trigger unavailable Toast after {} frames!",
            name,
            NO_HUD_UNAVAILABLE_STREAK
        );

        // Returning to a room OR overworld MUST immediately clear unavailable Toast!
        run_tick(&mut av, &room_void, None);
        assert!(
            !av.is_unavailable(),
            "Entering room after '{}' must immediately clear unavailable Toast!",
            name
        );
    }

    // 4. Test in-game M big map -> must NOT trigger unavailable Toast!
    run_tick(&mut av, &overworld, None);
    let mut mmap_screen = RgbaImage::new(1280, 720);
    for y in 0..720u32 {
        for x in 0..1280u32 {
            let p = surface_rgba.get_pixel(2200 + x, 1300 + y);
            mmap_screen.put_pixel(x, y, *p);
        }
    }
    for _ in 0..NO_HUD_UNAVAILABLE_STREAK {
        run_tick(&mut av, &black_cutscene, Some(&mmap_screen));
    }
    assert!(
        !av.is_unavailable(),
        "In-game M big map must NOT trigger unavailable Toast!"
    );
    assert_eq!(av.payload().status, "tracking");
}

#[test]
fn real_map_proximity_hud_direction_end_to_end_surface_and_underground() {
    let Some((pack_dir, cache_file)) = cached_pack_paths() else {
        println!("Skipping real_map_proximity_hud_direction_end_to_end_surface_and_underground (no cached pack)");
        return;
    };

    let pack = parse_pack_from_dir(&pack_dir).expect("parse cached pack");
    let index = MapFeatureIndex::load_or_build(&pack, &cache_file).expect("load vision index");
    let surface_rgba = image::open(pack_dir.join("assets").join("map.webp"))
        .expect("open map.webp")
        .to_rgba8();

    let cfg = AppConfig::default();
    let progress = ProgressStore::default();
    let r1080 = 76.79f32;

    // 1. Surface end-to-end: pick a real visible surface marker near textured anchor (4080, 992)
    let surf_x = 4080.0f32;
    let surf_y = 992.0f32;
    let surf_lat = pack.map_height as f64 - surf_y as f64;
    let surf_lng = surf_x as f64;
    let surf_target = pack
        .markers
        .iter()
        .filter(|m| m.indoor.is_none() && !cfg.hidden_item_ids.contains(&m.item_id))
        .min_by(|a, b| {
            let da = (a.pos[0] - surf_lat).hypot(a.pos[1] - surf_lng);
            let db = (b.pos[0] - surf_lat).hypot(b.pos[1] - surf_lng);
            da.partial_cmp(&db).unwrap()
        })
        .expect("expected a nearby surface collectible")
        .clone();

    // Place player 22px south-west of target so distance is ~22px (well outside 4.6px deadzone & inside 39.2px medium radius)
    let p_surf_lat = surf_target.pos[0] - 15.0;
    let p_surf_lng = surf_target.pos[1] - 16.0;
    let p_surf_mx = p_surf_lng as f32;
    let p_surf_my = (pack.map_height as f64 - p_surf_lat) as f32;
    let expected_surf_world_bearing =
        compute_world_bearing_deg(p_surf_lat, p_surf_lng, surf_target.pos[0], surf_target.pos[1]);

    // Test fixed north-up (map_rot=0°) AND rotating minimap (map_rot=45°/135°/240°)
    let surface_cases: &[(f32, f32)] = &[
        (0.0, 25.0),
        (0.0, 145.0),
        (45.0, 315.0),
        (135.0, 225.0),
        (240.0, 120.0),
    ];

    for &(map_rot_deg, world_heading_deg) in surface_cases {
        let crop = render_hud_crop_from_real_map(
            &surface_rgba,
            false,
            p_surf_mx,
            p_surf_my,
            map_rot_deg,
            world_heading_deg,
            r1080,
            1.0,
        );
        let half = crop.width() as f32 * 0.5;
        let patch = extract_hud_minimap_patch(&crop, half, half, r1080)
            .expect("surface hud patch should extract");
        let hint = MinimapHint {
            target_kind: "surface".to_string(),
            scene_id: None,
            floor_id: None,
            map_x: p_surf_mx as f64 + 2.0,
            map_y: p_surf_my as f64 - 2.0,
            scale_map_per_screen: CANONICAL_MAP_PX_PER_HUD_PX,
            heading_rad: world_heading_deg.to_radians(),
            map_rot_deg,
            roi_center: None,
        };
        let matched = index.match_hud_minimap(&patch, Some(&hint), map_rot_deg == 0.0);
        assert!(
            matched.matched,
            "surface match failed for map_rot={} heading={}",
            map_rot_deg, world_heading_deg
        );

        let mut tracker = MinimapTrackerCore::new();
        tracker.ingest_expand_snapshot_observation(&matched, 10_000);
        let pose = tracker
            .latest_hud_pose(false)
            .expect("tracker should expose HUD pose");

        let mut engine = ProximityEngine::new();
        let (hud, _) = engine.evaluate(Some(&pose), &pack, &progress, &cfg, true, 10_000);
        assert!(hud.visible, "HUD must be visible near surface collectible");
        let found = hud
            .items
            .iter()
            .find(|it| it.id == surf_target.id)
            .unwrap_or_else(|| {
                panic!(
                    "Expected target {} in HUD items (got {:?})",
                    surf_target.id,
                    hud.items.iter().map(|i| &i.id).collect::<Vec<_>>()
                )
            });
        assert!(found.show_arrow, "Arrow must be visible at 22px distance");

        let expected_rel =
            compute_relative_angle_deg(expected_surf_world_bearing, world_heading_deg as f64);
        let err_deg = wrap_signed_180(found.rel_deg - expected_rel).abs();
        assert!(
            err_deg < 10.0,
            "Surface HUD arrow angle error too large for map_rot={} hdg={}: got rel={:.1}°, expected={:.1}° (err={:.1}°)",
            map_rot_deg,
            world_heading_deg,
            found.rel_deg,
            expected_rel,
            err_deg
        );
    }

    // 2. Underground sewer end-to-end: find a textured floor & real indoor collectible
    let sc = &pack.indoor.scenes[0];
    let fl = &sc.floors[0];
    let fl_rgba = image::open(pack_dir.join(fl.img.trim_start_matches("./")))
        .expect("open sewer floor webp")
        .to_rgba8();
    let (ax, ay) = find_anchor_on_floor(&pack, &sc.id, &fl.id, &fl_rgba, &[]);
    let ind_target = pack
        .markers
        .iter()
        .filter(|m| {
            m.indoor
                .as_ref()
                .map(|i| i.s == sc.id && i.f == fl.id)
                .unwrap_or(false)
                && !cfg.hidden_item_ids.contains(&m.item_id)
        })
        .min_by(|a, b| {
            let ia = a.indoor.as_ref().unwrap();
            let ib = b.indoor.as_ref().unwrap();
            let da = (ia.x - ax as f64).hypot(ia.y - ay as f64);
            let db = (ib.x - ax as f64).hypot(ib.y - ay as f64);
            da.partial_cmp(&db).unwrap()
        })
        .expect("expected a real underground marker")
        .clone();
    let ind_pos = ind_target.indoor.as_ref().unwrap();

    // Place player 12 floor_px away from the marker (outside 2.4px deadzone & inside 20.2px medium radius)
    let p_ind_mx = (ind_pos.x - 9.0) as f32;
    let p_ind_my = (ind_pos.y + 8.0) as f32;
    let p_ind_lat = fl.h as f64 - p_ind_my as f64;
    let p_ind_lng = p_ind_mx as f64;
    let m_ind_lat = fl.h as f64 - ind_pos.y;
    let m_ind_lng = ind_pos.x;
    let expected_ind_world_bearing =
        compute_world_bearing_deg(p_ind_lat, p_ind_lng, m_ind_lat, m_ind_lng);

    for &(map_rot_deg, world_heading_deg) in &[(0.0f32, 60.0f32), (135.0, 225.0)] {
        let crop = render_hud_crop_from_real_map(
            &fl_rgba,
            true,
            p_ind_mx,
            p_ind_my,
            map_rot_deg,
            world_heading_deg,
            r1080,
            1.0,
        );
        let half = crop.width() as f32 * 0.5;
        let patch = extract_hud_minimap_patch(&crop, half, half, r1080)
            .expect("indoor hud patch should extract");
        let hint = MinimapHint {
            target_kind: "indoor".to_string(),
            scene_id: Some(sc.id.clone()),
            floor_id: Some(fl.id.clone()),
            map_x: p_ind_mx as f64 + 1.5,
            map_y: p_ind_my as f64 - 1.5,
            scale_map_per_screen: CANONICAL_INDOOR_MAP_PX_PER_HUD_PX,
            heading_rad: world_heading_deg.to_radians(),
            map_rot_deg,
            roi_center: None,
        };
        let matched = index.match_hud_minimap(&patch, Some(&hint), map_rot_deg == 0.0);
        assert!(
            matched.matched,
            "indoor match failed for map_rot={} heading={}",
            map_rot_deg, world_heading_deg
        );

        let mut tracker = MinimapTrackerCore::new();
        tracker.ingest_expand_snapshot_observation(&matched, 20_000);
        let pose = tracker
            .latest_hud_pose(false)
            .expect("indoor tracker should expose HUD pose");

        let mut engine = ProximityEngine::new();
        let (hud, _) = engine.evaluate(Some(&pose), &pack, &progress, &cfg, true, 20_000);
        assert!(hud.visible, "HUD must be visible near underground collectible");
        let found = hud
            .items
            .iter()
            .find(|it| it.id == ind_target.id)
            .expect("Expected real underground target in HUD items");
        assert!(found.show_arrow, "Arrow must be visible at 12 floor_px");

        let expected_rel =
            compute_relative_angle_deg(expected_ind_world_bearing, world_heading_deg as f64);
        let err_deg = wrap_signed_180(found.rel_deg - expected_rel).abs();
        assert!(
            err_deg < 10.0,
            "Underground HUD arrow angle error too large for map_rot={} hdg={}: got rel={:.1}°, expected={:.1}° (err={:.1}°)",
            map_rot_deg,
            world_heading_deg,
            found.rel_deg,
            expected_rel,
            err_deg
        );
    }
}
