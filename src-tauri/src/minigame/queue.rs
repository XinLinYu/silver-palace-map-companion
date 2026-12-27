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
}

#[derive(Default)]
pub(super) struct Queue {
    pub first: Option<Ticket>,
    pub second: Option<Ticket>,
    pub empty: bool,
    pub failed: bool,
    pub feedback: bool,
    pub rising: Option<[u8; 75]>,
}

const TOP_Y: f32 = 0.2355;
const SECOND_Y: f32 = 0.3805;

// The card can settle lower even on the beans page. Search only the resting
// positions, not the space between customers where the slide is still running.
fn row_offset(img: &RgbaImage, canvas: &UiCanvasRect, base_y: f32) -> Option<f32> {
    (-2..=13)
        .filter_map(|i| {
            let offset = i as f32 * 0.001;
            ring(img, canvas, base_y + offset).map(|score| (score, offset))
        })
        .max_by_key(|&(score, _)| score)
        .map(|(_, offset)| offset)
}

pub(super) fn top_offset(img: &RgbaImage, canvas: &UiCanvasRect) -> Option<f32> {
    row_offset(img, canvas, TOP_Y)
}

fn ring(img: &RgbaImage, canvas: &UiCanvasRect, y: f32) -> Option<(u8, u8)> {
    let (cx, cy) = canvas.norm_to_img_f32(0.052, y);
    let unit = canvas.ui_w / 2000.0;
    let mut patience = 0;
    let mut rail = 0;
    for i in 0..80 {
        let (dy, dx) = (i as f32 * std::f32::consts::TAU / 80.0).sin_cos();
        let radial = |r: f32| img.get_pixel_checked(
            (cx + dx * r * unit).round() as u32,
            (cy + dy * r * unit).round() as u32,
        );
        let gold = |p: &image::Rgba<u8>| {
            p[0] > 172 && p[1] > 125 && p[0].saturating_sub(p[2]) > 45
        };
        let p = radial(46.0)?;
        // Warm scenery has no narrow ring with contrasting pixels on both sides.
        if gold(p) && !gold(radial(39.0)?) && !gold(radial(53.0)?) {
            patience += 1;
            rail += 1;
        } else if p[0].max(p[1]).max(p[2]) < 70 {
            rail += 1;
        }
    }
    (rail >= 63 && patience > 0).then_some((patience, rail))
}

fn portrait(
    img: &RgbaImage,
    canvas: &UiCanvasRect,
    y: f32,
) -> Option<([u8; 75], u8)> {
    let (patience, _) = ring(img, canvas, y)?;
    let (cx, cy) = canvas.norm_to_img_f32(0.052, y);
    let unit = canvas.ui_w / 2000.0;
    // Compare the interior only. The timer and the animated rim are separate evidence.
    let mut face = [0; 75];
    for cell in 0..25 {
        let mut sums = [0u32; 3];
        for dy in -2..=2 {
            for dx in -2..=2 {
                let x = cx + ((cell % 5 - 2) * 11 + dx * 2) as f32 * unit;
                let y = cy + ((cell / 5 - 2) * 11 + dy * 2) as f32 * unit;
                let p = img.get_pixel_checked(x.round() as u32, y.round() as u32)?;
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
        awaiting_delivery: bool,
    ) -> Self {
        let settling = awaiting_delivery && matches!(a.page, CoffeePage::Step1 | CoffeePage::Unknown);
        let failed = settling && failure_label(img, canvas);
        let feedback = settling && !a.order.complete && !failed && gold_card(img, canvas);
        // Track the timer ring between the two slots. A later match at the
        // top can disambiguate even two identical orders and portraits.
        let rising = if settling {
            (0..=18).filter_map(|i| portrait(img, canvas, 0.268 + i as f32 * 0.0045))
                .filter(|(_, gold)| *gold >= 36)
                .max_by_key(|(_, gold)| *gold).map(|(face, _)| face)
        } else {
            None
        };
        // Two overlapping cards can still yield a high-confidence read of
        // the old recipe. Discard that frame until the moving portrait settles.
        if a.page == CoffeePage::Unknown || rising.is_some() {
            return Self { failed, feedback, rising, ..Self::default() };
        }
        let offset = a.order.row_cy - CUSTOMER_ROW1_CY;
        let face = portrait(img, canvas, TOP_Y + offset);
        let first = face.and_then(|p| ticket(p, &a.order));
        let empty = face.is_none() && a.order.visible_slots == 0;
        let second = row_offset(img, canvas, SECOND_Y).and_then(|offset| {
            let p = portrait(img, canvas, SECOND_Y + offset)?;
            let order = matcher.parse_customer_row_order(img, canvas, 0.3945 + offset);
            ticket(p, &order)
        });
        Self { first, second, empty, failed, feedback, rising }
    }
}

// A broad gold flash in the top card is supporting evidence, never a release
// signal on its own. Exclude the portrait, patience ring and the outside scene.
fn gold_card(img: &RgbaImage, canvas: &UiCanvasRect) -> bool {
    let Some(offset) = top_offset(img, canvas) else {
        return false;
    };
    (0..4).filter(|&i| {
        (0..12).filter(|&j| {
            let (x, y) = canvas.norm_to_img_f32(0.092 + i as f32 * 0.051 + (j % 3) as f32 * 0.012,
                                                0.205 + offset + (j / 3) as f32 * 0.029);
            let p = img.get_pixel(x as u32, y as u32);
            p[0] > 158 && p[1] > 108 && p[0] >= p[1] && p[1].saturating_sub(p[2]) > 28
        }).count() >= 7
    }).count() >= 3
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
    // Bound the search to the ticket and the central in-game notice area.
    for [left, right, top, bottom] in [[0.083, 0.295, 0.18, 0.32], [0.36, 0.64, 0.13, 0.80]] {
        let (x0, y0) = canvas.norm_to_img_f32(left, top);
        let (x1, y1) = canvas.norm_to_img_f32(right, bottom);
        let mut rows = Vec::new();
        for y in y0 as u32..y1 as u32 {
            let mut ink = 0;
            for x in x0 as u32..x1 as u32 {
                let p = img.get_pixel(x, y);
                let on = p[0] > 173 && ((p[1] > 165 && p[2] > 121)
                    || (p[1] < 128 && p[2] < 125 && p[0] - p[1] > 80));
                ink += on as usize;
                rows.push(on);
            }
            let width = x1 as usize - x0 as usize;
            if ink > 1 {
                continue;
            }
            let h = rows.len() / width - 1;
            if (0.012..=0.064).contains(&(h as f32 / canvas.ui_h))
                && matches_failure(&rows[..h * width], width, h) {
                return true;
            }
            rows.clear();
        }
    }
    false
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
        for y in [265, 271, 277, 340, 428, 440] {
            let img = RgbaImage::from_fn(170, 520, |x, row| {
                let radius = (x as f32 - 104.).hypot(row as f32 - y as f32);
                if (43.0..=49.0).contains(&radius) {
                    Rgba([252, 215, 114, 255])
                } else {
                    Rgba([108, 104, 93, 255])
                }
            });
            for base in [TOP_Y, SECOND_Y] {
                let delta = y as f32 / canvas.ui_h - base;
                let measured = row_offset(&img, &canvas, base);
                if delta.abs() < 0.015 {
                    assert!((measured.unwrap() - delta).abs() < 0.003);
                } else {
                    assert!(measured.is_none());
                }
            }
        }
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
    }
}
