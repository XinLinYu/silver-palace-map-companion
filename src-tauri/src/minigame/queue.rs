//! Visual evidence for turnover. A recipe, a portrait or a missing frame alone
//! cannot reliably identify a customer.
use super::coffee::{
    CoffeeFrameAnalysis, CoffeeItem, CoffeeMatcher, CoffeePage, CustomerOrder, CUSTOMER_ROW1_CY,
};
use super::UiCanvasRect;
use image::RgbaImage;

#[derive(Clone, Debug)]
pub(super) struct Ticket {
    pub items: Vec<CoffeeItem>,
    pub portrait: [u8; 75],
    pub patience: u8,
}

impl Ticket {
    pub fn same_face(&self, other: &Self) -> bool {
        self.matches_face(&other.portrait)
    }

    pub fn matches_face(&self, face: &[u8; 75]) -> bool {
        self.portrait.iter().zip(face).map(|(a, b)| a.abs_diff(*b) as u32).sum::<u32>() < 18 * 75
    }

    pub fn matches(&self, other: &Self) -> bool {
        self.items == other.items && self.same_face(other)
    }

    pub fn items_for_page(&self, page: CoffeePage) -> Vec<CoffeeItem> {
        let mut out = Vec::new();
        for &item in &self.items {
            if item.page() == page && !out.contains(&item) {
                out.push(item);
            }
        }
        out
    }

    pub fn has_snow_topping(&self) -> bool {
        self.items.contains(&CoffeeItem::ToppingSnow)
    }

    pub fn has_milk_base(&self) -> bool {
        self.items.contains(&CoffeeItem::BaseMilk)
    }
}

#[derive(Default)]
pub(super) struct Queue {
    pub first: Option<Ticket>,
    pub second: Option<Ticket>,
    pub second_row_cy: Option<f32>,
    pub third: Option<Ticket>,
    pub third_row_cy: Option<f32>,
    pub fourth: Option<Ticket>,
    pub fourth_row_cy: Option<f32>,
    pub empty: bool,
    pub top_departing: bool,
    pub failed: bool,
    pub feedback: bool,
    pub second_feedback: bool,
    pub third_feedback: bool,
    pub rising: Option<[u8; 75]>,
    pub live_frame: bool,
}

const TOP_Y: f32 = 0.2355;
const SECOND_Y: f32 = 0.3805;
const SECOND_ROW_CY: f32 = 0.3965;
const THIRD_Y: f32 = 0.5255;
const THIRD_ROW_CY: f32 = 0.5415;
const FOURTH_Y: f32 = 0.6705;
const FOURTH_ROW_CY: f32 = 0.6865;

// The card can settle lower even on the beans page. Search only the resting
// positions, not the space between customers where the slide is still running.
// Row 2 can rest at ~0.381 (first customer), ~0.391 (normal turnover), or
// ~0.402..0.405 (freshly spawned underneath a Row-1 completion banner).
// Row 3 (~0.522..0.556) and Row 4 (~0.668..0.708) appear when fast back-to-back
// orders stack 2+ completion banners ("This is delicious!") above the active order.
fn row_offset_range(
    img: &RgbaImage,
    canvas: &UiCanvasRect,
    base_y: f32,
    range: std::ops::RangeInclusive<i32>,
) -> Option<f32> {
    range
        .filter_map(|i| {
            let offset = i as f32 * 0.001;
            ring(img, canvas, base_y + offset).map(|score| (score, offset))
        })
        .max_by_key(|&(score, _)| score)
        .map(|(_, offset)| offset)
}

pub(super) fn top_offset(img: &RgbaImage, canvas: &UiCanvasRect) -> Option<f32> {
    row_offset_range(img, canvas, TOP_Y, -4..=16)
}

fn second_offset(img: &RgbaImage, canvas: &UiCanvasRect) -> Option<f32> {
    row_offset_range(img, canvas, SECOND_Y, -4..=28)
}

fn third_offset(img: &RgbaImage, canvas: &UiCanvasRect) -> Option<f32> {
    row_offset_range(img, canvas, THIRD_Y, -10..=36)
}

fn fourth_offset(img: &RgbaImage, canvas: &UiCanvasRect) -> Option<f32> {
    row_offset_range(img, canvas, FOURTH_Y, -14..=44)
}

fn ring_circle_lut() -> &'static [(f32, f32); 80] {
    static LUT: std::sync::OnceLock<[(f32, f32); 80]> = std::sync::OnceLock::new();
    LUT.get_or_init(|| {
        std::array::from_fn(|i| (i as f32 * std::f32::consts::TAU / 80.0).sin_cos())
    })
}

fn ring(img: &RgbaImage, canvas: &UiCanvasRect, y: f32) -> Option<(u8, u8)> {
    let (cx, cy) = canvas.top_norm_to_img_f32(0.052, y);
    let unit = canvas.ui_w / 2000.0;
    let mut patience = 0u8;
    let mut rail = 0u8;
    let mut gold_flags = [false; 80];
    for (i, &(dy, dx)) in ring_circle_lut().iter().enumerate() {
        let radial = |r: f32| {
            let ix = (cx + dx * r * unit).round() as i32;
            let iy = (cy + dy * r * unit).round() as i32;
            if ix < 0 || iy < 0 {
                return None;
            }
            img.get_pixel_checked(ix as u32, iy as u32)
        };
        let gold = |p: &image::Rgba<u8>| {
            p[0] > 172 && p[1] > 125 && p[0].saturating_sub(p[2]) > 45
        };
        let p = radial(46.0)?;
        // Warm scenery has no narrow ring with contrasting pixels on both sides.
        if gold(p) && !gold(radial(39.0)?) && !gold(radial(53.0)?) {
            patience += 1;
            rail += 1;
            gold_flags[i] = true;
        } else if p[0].max(p[1]).max(p[2]) < 70 {
            rail += 1;
        }
    }
    // Require a contiguous gold arc so dark backgrounds and fading completion teacups
    // (which can have 1..7 scattered warm specks) never false-match as an active ring.
    let mut max_run = 0u8;
    let mut cur = 0u8;
    for i in 0..160 {
        if gold_flags[i % 80] {
            cur = cur.saturating_add(1).min(80);
            if cur > max_run {
                max_run = cur;
            }
        } else {
            cur = 0;
        }
    }
    (rail >= 63 && patience >= 8 && max_run >= 8).then_some((patience, rail))
}

fn portrait(
    img: &RgbaImage,
    canvas: &UiCanvasRect,
    y: f32,
) -> Option<([u8; 75], u8)> {
    let (patience, _) = ring(img, canvas, y)?;
    let (cx, cy) = canvas.top_norm_to_img_f32(0.052, y);
    let unit = canvas.ui_w / 2000.0;
    // Compare the interior only. The timer and the animated rim are separate evidence.
    let mut face = [0; 75];
    for cell in 0..25 {
        let mut sums = [0u32; 3];
        for dy in -2..=2 {
            for dx in -2..=2 {
                let x = cx + ((cell % 5 - 2) * 11 + dx * 2) as f32 * unit;
                let y = cy + ((cell / 5 - 2) * 11 + dy * 2) as f32 * unit;
                let ix = x.round() as i32;
                let iy = y.round() as i32;
                if ix < 0 || iy < 0 {
                    return None;
                }
                let p = img.get_pixel_checked(ix as u32, iy as u32)?;
                for i in 0..3 { sums[i] += p[i] as u32; }
            }
        }
        for i in 0..3 { face[cell as usize * 3 + i] = (sums[i] / 25) as u8; }
    }
    Some((face, patience))
}

fn ticket(face: ([u8; 75], u8), order: &CustomerOrder) -> Option<Ticket> {
    order.complete.then(|| Ticket {
        items: order.slots.iter().map(|s| s.item).collect(),
        portrait: face.0,
        patience: face.1,
    })
}

impl Queue {
    pub fn read(
        img: &RgbaImage,
        canvas: &UiCanvasRect,
        matcher: &CoffeeMatcher,
        a: &CoffeeFrameAnalysis,
        watch_transition: bool,
    ) -> Self {
        let settling = watch_transition
            && matches!(a.page, CoffeePage::Step1 | CoffeePage::Step2 | CoffeePage::Unknown);
        let check_fail = watch_transition
            && matches!(a.page, CoffeePage::Step1 | CoffeePage::Unknown);
        let failed = check_fail && failure_label(img, canvas);
        let feedback = settling
            && !a.order.complete
            && !failed
            && (gold_card(img, canvas) || completion_cup(img, canvas));
        let sec_off = if a.page == CoffeePage::Unknown {
            None
        } else {
            second_offset(img, canvas)
        };
        let second_feedback = settling
            && !failed
            && (gold_card_second(img, canvas, sec_off)
                || (sec_off.is_none() && completion_cup_second(img, canvas)));
        // Track the timer ring between the top two slots. A later match at the
        // top can disambiguate even two identical orders and portraits.
        let rising = if watch_transition {
            (0..=21).filter_map(|i| portrait(img, canvas, 0.268 + i as f32 * 0.0045))
                .filter(|(_, gold)| *gold >= 24)
                .max_by_key(|(_, gold)| *gold).map(|(face, _)| face)
        } else {
            None
        };
        // Two overlapping cards can still yield a high-confidence read of
        // the old recipe. Discard that frame until the moving portrait settles.
        if a.page == CoffeePage::Unknown || rising.is_some() {
            let third_feedback = settling
                && !failed
                && (gold_card_third(img, canvas, None) || completion_cup_third(img, canvas));
            return Self {
                failed,
                feedback,
                second_feedback,
                third_feedback,
                rising,
                ..Self::default()
            };
        }
        let offset = a.order.row_cy - CUSTOMER_ROW1_CY;
        let face = portrait(img, canvas, TOP_Y + offset);
        let first = face.and_then(|p| ticket(p, &a.order));
        let empty = face.is_none() && a.order.visible_slots == 0;
        let top_departing = !failed && face.is_none();
        let (second, second_row_cy) = if second_feedback {
            (None, None)
        } else {
            match sec_off {
                Some(offset) => {
                    let row_cy = SECOND_ROW_CY + offset;
                    let sec = portrait(img, canvas, SECOND_Y + offset).and_then(|p| {
                        let order = matcher.parse_customer_row_order(img, canvas, row_cy);
                        ticket(p, &order)
                    });
                    let cy = sec.as_ref().map(|_| row_cy);
                    (sec, cy)
                }
                None => (None, None),
            }
        };

        // Scan Row 3 (and Row 4 if Row 3 is also completing) only when upper rows
        // are completing/absent during a fast chained turnover, adding zero steady-state cost.
        let need_lower = watch_transition && first.is_none() && second.is_none();
        let third_off = if need_lower {
            third_offset(img, canvas)
        } else {
            None
        };
        let third_feedback = need_lower
            && !failed
            && (gold_card_third(img, canvas, third_off)
                || (third_off.is_none() && completion_cup_third(img, canvas)));
        let (third, third_row_cy) = if !need_lower || third_feedback {
            (None, None)
        } else {
            match third_off {
                Some(offset) => {
                    let row_cy = THIRD_ROW_CY + offset;
                    let t = portrait(img, canvas, THIRD_Y + offset).and_then(|p| {
                        let order = matcher.parse_customer_row_order(img, canvas, row_cy);
                        ticket(p, &order)
                    });
                    let cy = t.as_ref().map(|_| row_cy);
                    (t, cy)
                }
                None => (None, None),
            }
        };

        let need_fourth = need_lower && third.is_none();
        let (fourth, fourth_row_cy) = if !need_fourth {
            (None, None)
        } else {
            match fourth_offset(img, canvas) {
                Some(offset) => {
                    let row_cy = FOURTH_ROW_CY + offset;
                    let f = portrait(img, canvas, FOURTH_Y + offset).and_then(|p| {
                        let order = matcher.parse_customer_row_order(img, canvas, row_cy);
                        ticket(p, &order)
                    });
                    let cy = f.as_ref().map(|_| row_cy);
                    (f, cy)
                }
                None => (None, None),
            }
        };

        Self {
            first,
            second,
            second_row_cy,
            third,
            third_row_cy,
            fourth,
            fourth_row_cy,
            empty,
            top_departing,
            failed,
            feedback,
            second_feedback,
            third_feedback,
            rising,
            live_frame: false,
        }
    }
}

// A broad gold or bright white-gold flash in a card signals completion.
// Exclude the portrait, patience ring and the outside scene.
// At peak flash intensity, the glow can wash out the portrait ring itself, so
// fall back to the resting offsets whenever the detected offset does not match.
fn gold_card_at(
    img: &RgbaImage,
    canvas: &UiCanvasRect,
    base_y: f32,
    detected_offset: Option<f32>,
    fallback_offsets: &[f32],
) -> bool {
    let check_offset = |offset: f32| -> bool {
        let mut warm_slots = 0;
        let mut peak_slots = 0;
        for i in 0..4 {
            let mut warm = 0;
            let mut peak = 0;
            for j in 0..12 {
                let (x, y) = canvas.top_norm_to_img_f32(
                    0.092 + i as f32 * 0.051 + (j % 3) as f32 * 0.012,
                    base_y + offset + (j / 3) as f32 * 0.029,
                );
                let ix = x.round() as i32;
                let iy = y.round() as i32;
                if ix < 0 || iy < 0 {
                    continue;
                }
                let Some(p) = img.get_pixel_checked(ix as u32, iy as u32) else {
                    continue;
                };
                let is_warm_gold =
                    p[0] > 158 && p[1] > 108 && p[0] >= p[1] && p[1].saturating_sub(p[2]) > 28;
                let is_bright_gold =
                    p[0] > 205 && p[1] > 185 && p[2] > 130 && p[0] >= p[2];
                if is_warm_gold || is_bright_gold {
                    warm += 1;
                }
                if is_bright_gold {
                    peak += 1;
                }
            }
            if warm >= 7 {
                warm_slots += 1;
            }
            if peak >= 7 {
                peak_slots += 1;
            }
        }
        warm_slots >= 3 || (warm_slots >= 2 && peak_slots >= 1)
    };
    if detected_offset.is_some_and(check_offset) {
        return true;
    }
    fallback_offsets.iter().copied().any(check_offset)
}

fn gold_card(img: &RgbaImage, canvas: &UiCanvasRect) -> bool {
    gold_card_at(img, canvas, 0.205, top_offset(img, canvas), &[0.0, 0.006, 0.011])
}

/// Detects a completion gold flash directly on Row 2 when a pipelined cup
/// finishes before Row 1's own completion banner has faded away.
fn gold_card_second(img: &RgbaImage, canvas: &UiCanvasRect, sec_off: Option<f32>) -> bool {
    gold_card_at(img, canvas, 0.350, sec_off, &[0.0, 0.010, 0.021])
}

/// Detects a completion gold flash directly on Row 3 when 2 completion banners
/// are already stacked above it.
fn gold_card_third(img: &RgbaImage, canvas: &UiCanvasRect, third_off: Option<f32>) -> bool {
    gold_card_at(img, canvas, 0.495, third_off, &[-0.003, 0.012, 0.023])
}

// After the brief gold flash, a completed card displays a bright white teacup
// and saucer in Slot 0 ("This is delicious!") while Slots 1..3 remain dark and empty.
fn completion_cup_at(
    img: &RgbaImage,
    canvas: &UiCanvasRect,
    base_row_cy: f32,
    detected_offset: Option<f32>,
    fallback_offsets: &[f32],
    fallback_slot0_min: f32,
) -> bool {
    let half = (0.017 * canvas.ui_w).max(6.0);
    let step = (half / 5.0).max(1.0);
    let check_offset = |offset: f32, slot0_min: f32| -> bool {
        let row_cy = base_row_cy + offset;
        let white_ratio = |slot_cx: f32| -> f32 {
            let (cx, cy) = canvas.top_norm_to_img_f32(slot_cx, row_cy);
            let mut bright = 0u32;
            let mut total = 0u32;
            let mut dy = -half;
            while dy <= half {
                let mut dx = -half;
                while dx <= half {
                    let ix = (cx + dx).round() as i32;
                    let iy = (cy + dy).round() as i32;
                    if ix >= 0 && iy >= 0 {
                        if let Some(p) = img.get_pixel_checked(ix as u32, iy as u32) {
                            if p[0] > 185 && p[1] > 180 && p[2] > 160 {
                                bright += 1;
                            }
                            total += 1;
                        }
                    }
                    dx += step;
                }
                dy += step;
            }
            if total == 0 { 0.0 } else { bright as f32 / total as f32 }
        };
        if white_ratio(super::coffee::CUSTOMER_SLOT_CX[0]) < slot0_min {
            return false;
        }
        super::coffee::CUSTOMER_SLOT_CX[1..]
            .iter()
            .all(|&cx| white_ratio(cx) < 0.06)
    };
    if detected_offset.is_some_and(|off| check_offset(off, 0.18)) {
        return true;
    }
    fallback_offsets
        .iter()
        .copied()
        .any(|off| check_offset(off, fallback_slot0_min))
}

fn completion_cup(img: &RgbaImage, canvas: &UiCanvasRect) -> bool {
    completion_cup_at(
        img,
        canvas,
        CUSTOMER_ROW1_CY,
        top_offset(img, canvas),
        &[0.0, 0.006, 0.011],
        0.30,
    )
}

fn completion_cup_second(img: &RgbaImage, canvas: &UiCanvasRect) -> bool {
    completion_cup_at(
        img,
        canvas,
        SECOND_ROW_CY,
        None,
        &[0.0, 0.010, 0.021],
        0.30,
    )
}

fn completion_cup_third(img: &RgbaImage, canvas: &UiCanvasRect) -> bool {
    completion_cup_at(
        img,
        canvas,
        THIRD_ROW_CY,
        None,
        &[-0.003, 0.012, 0.023],
        0.30,
    )
}

// 8 x 32 stroke densities of "制作失败" and "製作失敗" (Noto Sans SC).
// Match the whole single-cup message, never a generic failure or a red timer.
const FAILURE: [&[u8; 256]; 2] = [
    concat!(
        "33700242034240000527100046622400", "67872752071676631968764063445755",
        "75853752583672115417211065558153", "23731752573167724448444165578161",
        "57873752070061003449744165443570", "51743252070068830055810036320840",
        "51763152070061001670383026613771", "10610571060051006400027251136026"
    ).as_bytes().first_chunk().unwrap(),
    concat!(
        "45532150033230000517000046626200", "76754370071765521958553062539544",
        "46754370573682216428221065768383", "52571470674177715338333166788280",
        "45585551170070004469644162534850", "24746460170078820064810046612920",
        "56435820170070001660472044638682", "04630361060060007400037160163035"
    ).as_bytes().first_chunk().unwrap(),
];

fn failure_label(img: &RgbaImage, canvas: &UiCanvasRect) -> bool {
    let img_w = img.width();
    let img_h = img.height();
    if img_w < 8 || img_h < 8 {
        return false;
    }
    let raw = img.as_raw();
    let stride = (img_w as usize) * 4;
    let mut rows: Vec<bool> = Vec::new();
    let mut row_buf: Vec<bool> = Vec::new();
    let mut red_rows: Vec<bool> = Vec::new();
    let mut red_buf: Vec<bool> = Vec::new();
    // Bound the search to the ticket (top-anchored) and the central in-game notice area.
    for (top_anchored, [left, right, top, bottom]) in [
        (true, [0.083, 0.295, 0.18, 0.32]),
        (false, [0.36, 0.64, 0.13, 0.80]),
    ] {
        let (x0, y0) = if top_anchored {
            canvas.top_norm_to_img_f32(left, top)
        } else {
            canvas.norm_to_img_f32(left, top)
        };
        let (x1, y1) = if top_anchored {
            canvas.top_norm_to_img_f32(right, bottom)
        } else {
            canvas.norm_to_img_f32(right, bottom)
        };
        let ux0 = (x0.max(0.0) as u32).min(img_w);
        let ux1 = (x1.max(0.0) as u32).min(img_w);
        let uy0 = (y0.max(0.0) as u32).min(img_h);
        let uy1 = (y1.max(0.0) as u32).min(img_h);
        if ux0 >= ux1 || uy0 >= uy1 {
            continue;
        }
        let width = (ux1 - ux0) as usize;
        rows.clear();
        row_buf.resize(width, false);
        red_rows.clear();
        red_buf.resize(width, false);
        let max_band_h = ((0.064 * canvas.ui_h).ceil() as usize).saturating_add(4);
        let mut band_overflowed = false;
        for y in uy0..uy1 {
            let row_off = (y as usize) * stride + (ux0 as usize) * 4;
            let slice = &raw[row_off..row_off + width * 4];
            let mut ink = 0usize;
            for (i, px) in slice.chunks_exact(4).enumerate() {
                let r = px[0];
                let g = px[1];
                let b = px[2];
                let is_red = r > 173 && g < 128 && b < 125 && r.saturating_sub(g) > 80;
                let on = is_red || (r > 173 && g > 165 && b > 121);
                row_buf[i] = on;
                red_buf[i] = is_red;
                ink += usize::from(on);
            }
            if ink > 1 {
                if !band_overflowed {
                    if rows.len() / width < max_band_h {
                        rows.extend_from_slice(&row_buf);
                        red_rows.extend_from_slice(&red_buf);
                    } else {
                        rows.clear();
                        red_rows.clear();
                        band_overflowed = true;
                    }
                }
                continue;
            }
            if !band_overflowed && !rows.is_empty() {
                let h = rows.len() / width;
                if (0.012..=0.064).contains(&(h as f32 / canvas.ui_h))
                    && (matches_failure(&rows, width, h)
                        || matches_non_cjk_red_failure(&red_rows, width, h))
                {
                    return true;
                }
            }
            rows.clear();
            red_rows.clear();
            band_overflowed = false;
        }
        if !band_overflowed && !rows.is_empty() {
            let h = rows.len() / width;
            if (0.012..=0.064).contains(&(h as f32 / canvas.ui_h))
                && (matches_failure(&rows, width, h)
                    || matches_non_cjk_red_failure(&red_rows, width, h))
            {
                return true;
            }
        }
    }
    false
}

/// Detects non-CJK (e.g. English "Failed" / "Brew Failed" / "Order Failed") high-saturation
/// crimson alert text bands without ever colliding with 4-char CJK notices (ratio 3.5..=4.9)
/// or solid red scenery blocks.
fn matches_non_cjk_red_failure(rows: &[bool], width: usize, h: usize) -> bool {
    if h < 8 {
        return false;
    }
    let mut x0 = width;
    let mut x1 = 0usize;
    let mut red_px = 0usize;
    for row in rows.chunks_exact(width) {
        if let Some(x) = row.iter().position(|&v| v) {
            x0 = x0.min(x);
        }
        if let Some(x) = row.iter().rposition(|&v| v) {
            x1 = x1.max(x + 1);
        }
        red_px += row.iter().filter(|&&v| v).count();
    }
    let span_w = x1.saturating_sub(x0);
    if span_w < h * 5 {
        // 4-char CJK banners (aspect 3.5..=4.9) are validated strictly by `matches_failure`.
        return false;
    }
    let aspect = span_w as f32 / h as f32;
    if !(5.1..=15.0).contains(&aspect) {
        return false;
    }
    let density = red_px as f32 / (span_w * h) as f32;
    if !(0.12..=0.58).contains(&density) {
        return false;
    }
    // Count distinct vertical character columns (ink runs separated by blank gaps) to reject
    // solid red bars or warm cafe light streaks.
    let mut col_has_ink = vec![false; span_w];
    for row in rows.chunks_exact(width) {
        for (i, &on) in row[x0..x1].iter().enumerate() {
            if on {
                col_has_ink[i] = true;
            }
        }
    }
    let mut glyphs = 0usize;
    let mut in_glyph = false;
    for on in col_has_ink {
        if on && !in_glyph {
            glyphs += 1;
            in_glyph = true;
        } else if !on {
            in_glyph = false;
        }
    }
    glyphs >= 5
}

fn matches_failure(rows: &[bool], width: usize, h: usize) -> bool {
    let mut x0 = width;
    let mut x1 = 0;
    for row in rows.chunks_exact(width) {
        if let Some(x) = row.iter().position(|&v| v) { x0 = x0.min(x); }
        if let Some(x) = row.iter().rposition(|&v| v) { x1 = x1.max(x + 1); }
    }
    if !(3.5..=4.9).contains(&(x1.saturating_sub(x0) as f32 / h as f32)) {
        return false;
    }
    let mut bins = [0.0f32; 256];
    for (y, row) in rows.chunks_exact(width).enumerate() {
        for x in x0..x1 {
            if row[x] {
                bins[(y * 8 / h) * 32 + (x - x0) * 32 / (x1 - x0)] += 1.0;
            }
        }
    }
    // Score each character independently. Similar notices such as "制作完成"
    // or "操作失败" share too many strokes to use one whole-line score.
    FAILURE.iter().any(|reference| {
        let mut score = 0.0;
        for glyph in 0..4 {
            let (mut sx, mut sy, mut xx, mut yy, mut xy) = (0.0, 0.0, 0.0, 0.0, 0.0);
            for i in 0..64 {
                let k = (i / 8) * 32 + glyph * 8 + i % 8;
                let x = bins[k];
                let y = (reference[k] - b'0') as f32;
                sx += x;
                sy += y;
                xx += x * x;
                yy += y * y;
                xy += x * y;
            }
            let norm = ((64.0 * xx - sx * sx) * (64.0 * yy - sy * sy)).sqrt();
            let similarity = (64.0 * xy - sx * sy) / norm.max(1.0);
            if similarity < 0.43 {
                return false;
            }
            score += similarity;
        }
        score > 4.0 * 0.63
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screen_capture::ScreenRect;
    use image::Rgba;

    #[test]
    fn a_card_can_settle_lower_in_either_row_but_not_mid_slide() {
        let canvas = UiCanvasRect::from_client_rect(ScreenRect { x: 0, y: 0, w: 2000, h: 1125 });
        // Only the left strip of the canvas is needed for the portrait scan.
        for y in [265, 271, 277, 340, 428, 440, 452, 588, 616, 755] {
            let img = RgbaImage::from_fn(170, 860, |x, row| {
                let radius = (x as f32 - 104.).hypot(row as f32 - y as f32);
                if (43.0..=49.0).contains(&radius) {
                    Rgba([252, 215, 114, 255])
                } else {
                    Rgba([108, 104, 93, 255])
                }
            });
            let top_delta = y as f32 / canvas.ui_h - TOP_Y;
            let top_measured = top_offset(&img, &canvas);
            if (-0.005..=0.017).contains(&top_delta) {
                assert!((top_measured.unwrap() - top_delta).abs() < 0.003);
            } else {
                assert!(top_measured.is_none());
            }

            let sec_delta = y as f32 / canvas.ui_h - SECOND_Y;
            let sec_measured = second_offset(&img, &canvas);
            if (-0.005..=0.029).contains(&sec_delta) {
                assert!((sec_measured.unwrap() - sec_delta).abs() < 0.003);
            } else {
                assert!(sec_measured.is_none());
            }

            let third_delta = y as f32 / canvas.ui_h - THIRD_Y;
            let third_measured = third_offset(&img, &canvas);
            if (-0.011..=0.037).contains(&third_delta) {
                assert!((third_measured.unwrap() - third_delta).abs() < 0.003);
            } else {
                assert!(third_measured.is_none());
            }

            let fourth_delta = y as f32 / canvas.ui_h - FOURTH_Y;
            let fourth_measured = fourth_offset(&img, &canvas);
            if (-0.015..=0.045).contains(&fourth_delta) {
                assert!((fourth_measured.unwrap() - fourth_delta).abs() < 0.003);
            } else {
                assert!(fourth_measured.is_none());
            }
        }

        // Scattered warm specks on a dark background/teacup must NEVER pass ring().
        let mut dark = RgbaImage::from_pixel(170, 520, Rgba([28, 28, 28, 255]));
        for &(x, y) in &[(104, 219), (150, 265), (104, 311), (58, 265)] {
            dark.put_pixel(x, y, Rgba([245, 200, 100, 255]));
        }
        assert!(top_offset(&dark, &canvas).is_none());
    }

    #[test]
    fn cup_failure_is_distinct_from_completion_and_red_scenery() {
        // Independent 24px monochrome samples: 制作失败 / 制作完成.
        let failed: [u128; 24] = [
            0x0, 0xc000001840000080300190, 0xc7fc0018e00070c0300198, 0xc7fc0018600030c0330198,
            0x460c001860003860333ffc, 0x3fe66c1ffff07ff860333ffc, 0x3fe66c1ffff07ffc3033018c, 0x18266c00183800cc38330186,
            0x18366c00181800c63c333ffe, 0xc366c00181c00c73c337ffe, 0xc3e6c0018087fc3be330180, 0xc7e6c0018007fc036330180,
            0xc666c7ffffe00c030331ffc, 0x4c66c7ffffe00c030333ffc, 0x6c66c003c0000c03033318c, 0x7866c007e007fc03033318c,
            0x3866c0066007fc03030318c, 0x3803000c70000c03030318c, 0x781b001c38000c03030318c, 0xec3180781c000c030303d8c,
            0x1ce71c0f00f000c030301d8c, 0x387e0e7c007c00c0303e0180, 0x20100670001c00c0301e0180, 0x0,
        ];
        let completed: [u128; 24] = [
            0x1800000000000000, 0x26000001800000080300190, 0xe60000038000070c0300198, 0x1c60003ffffc0030c0330198,
            0x1060003ffffc003860333ffc, 0x7ffff830000c7ff860333ffc, 0x7ffff830000c7ffc3033018c, 0x601830000c00cc38330186,
            0x601837ffcc00c63c333ffe, 0x18e01807ffc000c73c337ffe, 0x18c7f80000007fc3be330180, 0x1cc7f80000007fc036330180,
            0xcc6187ffffe00c030331ffc, 0xec6187ffffe00c030333ffc, 0x7c61800c30000c03033318c, 0x7c61800c3007fc03033318c,
            0x3861800c3007fc03030318c, 0x61c61c00c30000c03030318c, 0x63e7cc60c18000c03030318c, 0x6373cc60c1c000c030303d8c,
            0x67380c60c0e000c030301d8c, 0x3e1c0e7fc07c00c0303e0180, 0x3c0c063f801e00c0301e0180, 0x0,
        ];
        let canvas = UiCanvasRect::from_client_rect(ScreenRect { x: 0, y: 0, w: 1280, h: 720 });
        for (sample, expected) in [(failed, true), (completed, false), ([u128::MAX; 24], false)] {
            let mut image = RgbaImage::new(1280, 720);
            for (y, bits) in sample.iter().enumerate() {
                for x in 0..96 {
                    if bits & (1u128 << x) != 0 {
                        image.put_pixel(592 + x, 310 + y as u32, Rgba([234, 80, 70, 255]));
                    }
                }
            }
            assert_eq!(failure_label(&image, &canvas), expected);
        }

        // Failure text touching the very bottom of the central ROI (y1 - 24..y1) must still be detected,
        // and tiny/mismatched images must never panic.
        let mut edge_img = RgbaImage::new(1280, 720);
        let y_bottom = (0.80 * 720.0) as u32;
        for (y, bits) in failed.iter().enumerate() {
            for x in 0..96 {
                if bits & (1u128 << x) != 0 {
                    edge_img.put_pixel(592 + x, y_bottom - 24 + y as u32, Rgba([234, 80, 70, 255]));
                }
            }
        }
        assert!(failure_label(&edge_img, &canvas));
        assert!(!failure_label(&RgbaImage::new(16, 16), &canvas));
        assert!(!failure_label(&RgbaImage::new(0, 0), &canvas));

        // Non-CJK red failure banner (e.g. "Brew Failed" — wide aspect ratio >= 5.1 with distinct letter gaps)
        let mut en_img = RgbaImage::new(1280, 720);
        for glyph in 0..7u32 {
            let gx = 540 + glyph * 24;
            for dy in 0..22u32 {
                for dx in 0..15u32 {
                    // Draw hollow letter-like strokes so ink density is text-like (~0.25..0.55)
                    if dx < 3 || dy < 3 || (dy == 10 && dx < 12) || (glyph % 2 == 0 && dx > 11) {
                        en_img.put_pixel(gx + dx, 310 + dy, Rgba([234, 72, 62, 255]));
                    }
                }
            }
        }
        assert!(failure_label(&en_img, &canvas));

        // Solid red horizontal bar of identical bounding box must NOT match
        let mut bar_img = RgbaImage::new(1280, 720);
        for dy in 0..22u32 {
            for dx in 0..160u32 {
                bar_img.put_pixel(540 + dx, 310 + dy, Rgba([234, 72, 62, 255]));
            }
        }
        assert!(!failure_label(&bar_img, &canvas));
    }
}
