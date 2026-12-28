//! Step 3 and Step 4 use the same rail. Heating has a thin fixed notch and a
//! bottom-connected fill; frothing has a broad band and a moving pointer.
use super::input_exec::StopReason;
use super::UiCanvasRect;
use image::RgbaImage;

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Ring {
    Absent,
    Active,
    Full,
}

fn froth_circle_lut() -> &'static [(f32, f32); 48] {
    static LUT: std::sync::OnceLock<[(f32, f32); 48]> = std::sync::OnceLock::new();
    LUT.get_or_init(|| {
        std::array::from_fn(|i| (i as f32 * std::f32::consts::TAU / 48.0).sin_cos())
    })
}

/// Distinguish a gap between beats from a completed or vanished milk meter.
pub(super) fn froth_ring(img: &RgbaImage, canvas: &UiCanvasRect) -> Ring {
    let (cx, cy) = canvas.norm_to_img_f32(0.721, 0.739);
    let unit = canvas.ui_w / 2000.0;
    let (mut dark, mut filled, mut label) = (0, 0, 0);
    for &(dy, dx) in froth_circle_lut() {
        let sample = |r: f32| {
            let ix = (cx + r * dx * unit).round() as i32;
            let iy = (cy + r * dy * unit).round() as i32;
            if ix < 0 || iy < 0 {
                return None;
            }
            img.get_pixel_checked(ix as u32, iy as u32)
        };
        let lit = |r| sample(r).is_some_and(|p| p[0] > 175 && p[1] > 145 && p[2] > 75);
        if sample(43.0).is_some_and(|p| p[1] < 85) {
            dark += 1;
            if [49., 51., 53., 55.].into_iter().any(lit) {
                filled += 1;
            }
            if [12., 20., 29.].into_iter().any(lit) {
                label += 1;
            }
        }
    }
    if filled >= 45 {
        Ring::Full
    } else if dark >= 41 && label >= 9 {
        Ring::Active
    } else {
        Ring::Absent
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) struct HeatGauge {
    pub target: f32,
    pub level: f32,
}

/// Works with either the full frame or the cropped rail, using the same UI coordinates.
pub(super) fn heat_gauge(
    img: &RgbaImage,
    canvas: &UiCanvasRect,
    locked_target: Option<f32>,
) -> Option<HeatGauge> {
    let (x, y) = canvas.norm_to_img_f32(0.6655, 0.266);
    let height = canvas.ui_h;
    let y0_i = y.round() as i32;
    let y1_i = (canvas.ui_y + height * 0.722).round() as i32;
    let x_i = x.round() as i32;
    if y0_i < 0 || y1_i < 0 || x_i < 0 {
        return None;
    }
    let y0 = y0_i as u32;
    let y1 = y1_i as u32;
    let x = x_i as u32;
    let dx = (canvas.ui_w * 0.004).round().max(1.0) as u32;
    if y1 >= img.height() || y0 >= y1 || x < dx || x + dx >= img.width() {
        return None;
    }
    // A three-column median rejects isolated sparkles and the edge of the cursor.
    let intensity = |row| {
        let mut v = [x - dx, x, x + dx].map(|col| img.get_pixel(col, row)[1]);
        v.sort_unstable();
        v[1]
    };
    let norm = |row: u32| (row as f32 - canvas.ui_y) / height;
    let head = y0 + (0.04 * height) as u32;
    let dark = intensity(y0 + (head - y0) / 2);
    if dark > 49 || (y0..head).filter(|&row| intensity(row).abs_diff(dark) > 10).count() * 10
        > (head - y0) as usize {
        return None;
    }

    // Keep validating both rail edges while holding. A black transition frame
    // has a uniform dark centre too, but must release Space immediately.
    let edge = (canvas.ui_w * 0.0115).ceil() as u32;
    let inner = (canvas.ui_w * 0.0095) as u32;
    if x < edge || x + edge >= img.width() {
        return None;
    }
    for side in [-1, 1] {
        let edges = (0..12).filter(|&i| {
            let row = y0 + (y1 - y0) * (i + 1) / 13;
            (inner..=edge).any(|offset| {
                let col = (x as i32 + side * offset as i32) as u32;
                img.get_pixel(col, row)[1] > dark + 9
            })
        }).count();
        if edges < 7 {
            return None;
        }
    }

    let mut level = y1;
    for row in (y0..=y1).rev() {
        if intensity(row) < 103 {
            break;
        }
        level = row;
    }
    let target = if let Some(mark) = locked_target {
        // The rising liquid covers the notch, so retain its last unobstructed position.
        mark
    } else {
        // Do not start another hold on a partially filled or already finished gauge.
        if y1 - level > (height * 0.012) as u32 {
            return None;
        }
        let lo = y0 + (height * 0.04) as u32;
        let hi = y0 + (height * 0.38) as u32;
        let mut marks = (lo..hi).filter(|&row| intensity(row) > dark + 10);
        let first = marks.next()?;
        let last = marks.next_back()?;
        let thickness = (last - first + 1) as f32 / height;
        let band = first..=last;
        if !(0.004..=0.027).contains(&thickness)
            || band.clone().filter(|&row| intensity(row) > dark + 10).count() * 2 < band.count()
            || (y0..=y1).filter(|&row| intensity(row).abs_diff(dark) > 12).count() as f32 > 0.045 * height
        {
            return None;
        }
        (norm(first) + norm(last)) * 0.5
    };
    Some(HeatGauge { target, level: norm(level) })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum HeatAction {
    Hold,
    Wait,
    Release,
}

#[derive(Default)]
pub(super) struct Heating {
    pub target: Option<f32>,
    start: Option<f64>,
    last: Option<(f64, f32)>,
    speed: f32,
    pub released: bool,
}

impl Heating {
    pub fn update(&mut self, now: f64, gauge: HeatGauge, lead_ms: u32) -> Result<HeatAction, StopReason> {
        if self.released {
            return Ok(HeatAction::Wait);
        }
        let Some(start) = self.start else {
            self.target = Some(gauge.target);
            self.start = Some(now);
            self.last = Some((now, gauge.level));
            return Ok(HeatAction::Hold);
        };
        if now - start > 5.5 || (now - start > 0.75 && gauge.level > 0.714) {
            return Err(StopReason::MeterStalled);
        }
        if let Some((t, level)) = self.last {
            let dt = (now - t) as f32;
            if dt > 0.30 || gauge.level > level + 0.035 {
                return Err(StopReason::MeterStalled);
            }
            if dt > 0.0 {
                let velocity = ((level - gauge.level) / dt).clamp(0.0, 1.0);
                self.speed = self.speed * 0.6 + velocity * 0.4;
            }
        }
        self.last = Some((now, gauge.level));
        let projected = gauge.level - self.speed * (lead_ms.min(80) as f32 / 1000.0);
        if projected <= gauge.target {
            self.released = true;
            Ok(HeatAction::Release)
        } else {
            Ok(HeatAction::Wait)
        }
    }

    /// Passive tracker for VisualHint mode: tracks fill velocity and returns `true` when the
    /// player should release the heating key (using human-reaction lead time).
    pub fn update_visual(&mut self, now: f64, gauge: HeatGauge, lead_ms: u32) -> bool {
        if let Some((t, prev_level)) = self.last {
            // Reset cleanly when the player starts a new heat attempt from the bottom of the rail.
            if gauge.level > 0.708 && prev_level < 0.68 {
                self.target = Some(gauge.target);
                self.speed = 0.0;
                self.released = false;
                self.last = Some((now, gauge.level));
                return false;
            }
            let dt = (now - t) as f32;
            if dt > 0.0 && dt <= 0.35 && prev_level >= gauge.level {
                let velocity = ((prev_level - gauge.level) / dt).clamp(0.0, 1.0);
                self.speed = self.speed * 0.6 + velocity * 0.4;
            } else if dt > 0.35 {
                self.speed = 0.0;
            }
        } else {
            self.target = Some(gauge.target);
        }
        self.last = Some((now, gauge.level));
        let lead_s = lead_ms.clamp(0, 220) as f32 / 1000.0;
        let projected = gauge.level - self.speed * lead_s;
        projected <= gauge.target
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screen_capture::ScreenRect;
    use image::Rgba;

    fn frame(w: u32, fill: f32, marker_width: f32) -> (RgbaImage, UiCanvasRect) {
        let h = w * 9 / 16;
        let canvas = UiCanvasRect::from_client_rect(ScreenRect { x: 0, y: 0, w, h });
        let mut img = RgbaImage::from_pixel(w, h, Rgba([70, 78, 60, 255]));
        for y in h / 4..h * 3 / 4 {
            let ny = y as f32 / h as f32;
            let color = if ny >= fill {
                [215, 184, 138, 255]
            } else if (ny - 0.412).abs() < marker_width / 2.0 {
                [80, 79, 78, 255]
            } else {
                [26, 26, 26, 255]
            };
            for x in w * 656 / 1000..w * 675 / 1000 {
                img.put_pixel(x, y, Rgba(color));
            }
        }
        (img, canvas)
    }

    #[test]
    fn notch_and_fill_are_independent_at_multiple_resolutions() {
        for width in [1280, 1920, 3840] {
            let (img, canvas) = frame(width, 1.0, 0.014);
            let g = heat_gauge(&img, &canvas, None).unwrap();
            assert!((g.target - 0.412).abs() < 0.003);
            let rect = canvas.ui_norm_rect_to_screen_rect(crate::minigame::coffee::QTE_CROP_NORM);
            let crop = image::imageops::crop_imm(&img, rect.x as u32, rect.y as u32, rect.w, rect.h).to_image();
            let local = UiCanvasRect { ui_x: -rect.x as f32, ui_y: -rect.y as f32, ..canvas };
            let cropped = heat_gauge(&crop, &local, None).unwrap();
            assert!((g.target - cropped.target).abs() < 0.001);
            let blank = RgbaImage::new(rect.w, rect.h);
            assert!(heat_gauge(&blank, &local, Some(g.target)).is_none());
            let (filled, _) = frame(width, 0.409, 0.014);
            assert!(heat_gauge(&filled, &canvas, None).is_none());
            let near = heat_gauge(&filled, &canvas, Some(g.target)).unwrap();
            assert!((near.level - 0.409).abs() < 0.003);
            let (wide, _) = frame(width, 1.0, 0.086);
            assert!(heat_gauge(&wide, &canvas, None).is_none());
        }
    }

    #[test]
    fn only_a_filled_pitcher_ring_stops_the_last_tap() {
        let (mut img, canvas) = frame(1280, 1.0, 0.014);
        let (cx, cy) = canvas.norm_to_img_f32(0.721, 0.739);
        assert_eq!(froth_ring(&img, &canvas), Ring::Absent);
        for y in 480..580 {
            for x in 880..970 {
                let radius = (x as f32 - cx).hypot(y as f32 - cy) / 0.64;
                if (48.0..=55.0).contains(&radius) {
                    img.put_pixel(x, y, Rgba([222, 200, 135, 255]));
                }
            }
        }
        assert_eq!(froth_ring(&img, &canvas), Ring::Full);
    }

    #[test]
    fn releases_once_by_progress_not_duration_and_aborts_a_stall() {
        for speed in [0.15, 0.27, 0.55] {
            let mut state = Heating::default();
            let mut actions = Vec::new();
            for i in 0..175 {
                let t = i as f64 / 60.0;
                let g = HeatGauge { target: 0.413, level: 0.722 - t as f32 * speed };
                let action = state.update(t, g, 28).unwrap();
                if action == HeatAction::Release {
                    assert!((g.level - speed * 0.028 - g.target).abs() < 0.012);
                }
                if action != HeatAction::Wait { actions.push(action); }
            }
            assert_eq!(actions, [HeatAction::Hold, HeatAction::Release]);
        }
        let g = HeatGauge { target: 0.405, level: 0.722 };
        let mut state = Heating::default();
        assert_eq!(state.update(0.0, g, 28), Ok(HeatAction::Hold));
        assert_eq!(state.update(0.8, g, 28), Err(StopReason::MeterStalled));
    }

    #[test]
    fn expanded_heat_notch_range_and_visual_release_cue() {
        // Test notches near upper rail (ny=0.318) and lower mid rail (ny=0.585)
        for target_ny in [0.318f32, 0.585] {
            let w = 1280u32;
            let h = 720u32;
            let canvas = UiCanvasRect::from_client_rect(ScreenRect { x: 0, y: 0, w, h });
            let mut img = RgbaImage::from_pixel(w, h, Rgba([70, 78, 60, 255]));
            for y in h / 4..h * 3 / 4 {
                let ny = y as f32 / h as f32;
                let color = if (ny - target_ny).abs() < 0.007 {
                    [80, 79, 78, 255]
                } else {
                    [26, 26, 26, 255]
                };
                for x in w * 656 / 1000..w * 675 / 1000 {
                    img.put_pixel(x, y, Rgba(color));
                }
            }
            let g = heat_gauge(&img, &canvas, None).expect("expanded notch must detect");
            assert!((g.target - target_ny).abs() < 0.005);
        }

        // Visual hint triggers green release cue right before crossing target using human lead time
        let mut vis = Heating::default();
        let mut fired_at = None;
        for i in 0..80 {
            let t = i as f64 / 30.0;
            let g = HeatGauge { target: 0.420, level: 0.720 - t as f32 * 0.25 };
            if vis.update_visual(t, g, 140) {
                fired_at = Some(g.level);
                break;
            }
        }
        let lvl = fired_at.expect("visual cue must trigger");
        assert!(lvl > 0.420 && lvl < 0.470, "expected lead cue just above target, got {lvl}");
    }

    #[test]
    fn negative_offset_canvas_returns_none_safely() {
        let tiny = RgbaImage::new(8, 8);
        let base = UiCanvasRect::from_client_rect(ScreenRect { x: 0, y: 0, w: 1280, h: 720 });
        let off = UiCanvasRect {
            ui_x: -2000.0,
            ui_y: -2000.0,
            ..base
        };
        assert!(heat_gauge(&tiny, &off, None).is_none());
        assert_eq!(froth_ring(&tiny, &off), Ring::Absent);
    }
}
