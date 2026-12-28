//! Coffee Workshop (咖啡工坊) visual recognizer, self-calibrating 13-item template matcher,
//! Page classifier, adaptive heating gauge and velocity-predicted frothing solver.

use crate::minigame::coffee_templates::*;
use crate::minigame::{OverlayAnnotation, QteTelemetry, UiCanvasRect};
use image::RgbaImage;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

/// All 13 fixed Coffee Workshop items across Step 1 (Beans + Cups) and Step 2 (Base + Syrups + Snow).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CoffeeItem {
    BeanFruity,
    BeanWine,
    BeanWoody,
    CupSmall,
    CupMedium,
    CupLarge,
    BaseMilk,
    BaseIce,
    BaseHotWater,
    SyrupVanilla,
    SyrupHazelnut,
    SyrupCaramel,
    ToppingSnow,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoffeeCategory {
    Bean,
    Cup,
    Base,
    Syrup,
    Topping,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CoffeePage {
    Step1,
    Step2,
    Step3Heat,
    Step4Qte,
    Unknown,
}

impl CoffeePage {
    pub fn label_zh(self) -> &'static str {
        match self {
            Self::Step1 => "Step 1 · 咖啡豆 & 杯型",
            Self::Step2 => "Step 2 · 配料选择",
            Self::Step3Heat => "Step 3 · 控火",
            Self::Step4Qte => "Step 4 · 牛奶打发 QTE",
            Self::Unknown => "等待咖啡工坊界面",
        }
    }
}

impl CoffeeItem {
    pub const ALL: [CoffeeItem; 13] = [
        Self::BeanFruity,
        Self::BeanWine,
        Self::BeanWoody,
        Self::CupSmall,
        Self::CupMedium,
        Self::CupLarge,
        Self::BaseMilk,
        Self::BaseIce,
        Self::BaseHotWater,
        Self::SyrupVanilla,
        Self::SyrupHazelnut,
        Self::SyrupCaramel,
        Self::ToppingSnow,
    ];

    pub const STEP1_ITEMS: [CoffeeItem; 6] = [
        Self::BeanFruity,
        Self::BeanWine,
        Self::BeanWoody,
        Self::CupSmall,
        Self::CupMedium,
        Self::CupLarge,
    ];

    pub const STEP2_ITEMS: [CoffeeItem; 7] = [
        Self::BaseMilk,
        Self::BaseIce,
        Self::BaseHotWater,
        Self::SyrupVanilla,
        Self::SyrupHazelnut,
        Self::SyrupCaramel,
        Self::ToppingSnow,
    ];

    pub fn index(self) -> usize {
        match self {
            Self::BeanFruity => 0,
            Self::BeanWine => 1,
            Self::BeanWoody => 2,
            Self::CupSmall => 3,
            Self::CupMedium => 4,
            Self::CupLarge => 5,
            Self::BaseMilk => 6,
            Self::BaseIce => 7,
            Self::BaseHotWater => 8,
            Self::SyrupVanilla => 9,
            Self::SyrupHazelnut => 10,
            Self::SyrupCaramel => 11,
            Self::ToppingSnow => 12,
        }
    }

    pub fn category(self) -> CoffeeCategory {
        match self {
            Self::BeanFruity | Self::BeanWine | Self::BeanWoody => CoffeeCategory::Bean,
            Self::CupSmall | Self::CupMedium | Self::CupLarge => CoffeeCategory::Cup,
            Self::BaseMilk | Self::BaseIce | Self::BaseHotWater => CoffeeCategory::Base,
            Self::SyrupVanilla | Self::SyrupHazelnut | Self::SyrupCaramel => CoffeeCategory::Syrup,
            Self::ToppingSnow => CoffeeCategory::Topping,
        }
    }

    pub fn page(self) -> CoffeePage {
        match self {
            Self::BeanFruity
            | Self::BeanWine
            | Self::BeanWoody
            | Self::CupSmall
            | Self::CupMedium
            | Self::CupLarge => CoffeePage::Step1,
            _ => CoffeePage::Step2,
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::BeanFruity => "果香型",
            Self::BeanWine => "酒香型",
            Self::BeanWoody => "木香型",
            Self::CupSmall => "小杯",
            Self::CupMedium => "中杯",
            Self::CupLarge => "大杯",
            Self::BaseMilk => "牛奶",
            Self::BaseIce => "冰块",
            Self::BaseHotWater => "热水",
            Self::SyrupVanilla => "经典香草",
            Self::SyrupHazelnut => "馥郁榛果",
            Self::SyrupCaramel => "琥珀焦糖",
            Self::ToppingSnow => "雪顶",
        }
    }

    /// Returns `(col, row)` in the 3x3 right-side selection grid for this item's page.
    pub fn grid_pos(self) -> (usize, usize) {
        match self {
            Self::BeanFruity | Self::BaseMilk => (0, 0),
            Self::BeanWine | Self::BaseIce => (1, 0),
            Self::BeanWoody | Self::BaseHotWater => (2, 0),
            Self::CupSmall | Self::SyrupVanilla => (0, 1),
            Self::CupMedium | Self::SyrupHazelnut => (1, 1),
            Self::CupLarge | Self::SyrupCaramel => (2, 1),
            Self::ToppingSnow => (0, 2),
        }
    }

    /// Normalized `[x, y, w, h]` of this item's clickable tile on the 16:9 UI canvas.
    pub fn tile_norm_rect(self) -> [f32; 4] {
        let (col, row) = self.grid_pos();
        let x0 = TILE_COL_CENTERS[col] - TILE_HALF_W;
        let y0 = TILE_ROW_CENTERS[row] - TILE_HALF_H;
        [x0, y0, TILE_HALF_W * 2.0, TILE_HALF_H * 2.0 + 0.022]
    }

    /// Normalized `(cx, cy)` center of the icon artwork inside the tile.
    pub fn tile_icon_center(self) -> (f32, f32) {
        let (col, row) = self.grid_pos();
        (TILE_COL_CENTERS[col], TILE_ROW_CENTERS[row])
    }

    pub fn builtin_template(self) -> &'static [u8; TEMPLATE_LEN] {
        match self {
            Self::BeanFruity => &TPL_BEAN_FRUITY,
            Self::BeanWine => &TPL_BEAN_WINE,
            Self::BeanWoody => &TPL_BEAN_WOODY,
            Self::CupSmall => &TPL_CUP_SMALL,
            Self::CupMedium => &TPL_CUP_MEDIUM,
            Self::CupLarge => &TPL_CUP_LARGE,
            Self::BaseMilk => &TPL_BASE_MILK,
            Self::BaseIce => &TPL_BASE_ICE,
            Self::BaseHotWater => &TPL_BASE_HOT_WATER,
            Self::SyrupVanilla => &TPL_SYRUP_VANILLA,
            Self::SyrupHazelnut => &TPL_SYRUP_HAZELNUT,
            Self::SyrupCaramel => &TPL_SYRUP_CARAMEL,
            Self::ToppingSnow => &TPL_TOPPING_SNOW,
        }
    }
}

// Empirically calibrated 16:9 normalized coordinates on 2000x1125 real captures
pub const TILE_COL_CENTERS: [f32; 3] = [0.7840, 0.8592, 0.9345];
pub const TILE_ROW_CENTERS: [f32; 3] = [0.2507, 0.4596, 0.6684];
pub const TILE_HALF_W: f32 = 0.0315;
pub const TILE_HALF_H: f32 = 0.0560;

pub const WHITE_LABEL_ROW_Y: [f32; 3] = [0.3182, 0.5271, 0.7365];
pub const NEXT_BTN_NORM_RECT: [f32; 4] = [0.775, 0.892, 0.168, 0.052];

pub const CUSTOMER_SLOT_CX: [f32; 4] = [0.1073, 0.1592, 0.2095, 0.2620];
pub const CUSTOMER_ROW1_CY: f32 = 0.2515;
pub const CUSTOMER_SLOT_HALF_W: f32 = 0.022;
pub const CUSTOMER_SLOT_HALF_H: f32 = 0.039;

// Step 4 vertical QTE bar (16:9 normalized)
pub const QTE_TRACK_X0: f32 = 0.6560;
pub const QTE_TRACK_X1: f32 = 0.6745;
pub const QTE_TRACK_Y0: f32 = 0.2460;
pub const QTE_TRACK_Y1: f32 = 0.7340;
// Include the pitcher progress ring in the same frame as the moving pointer.
pub const QTE_CROP_NORM: [f32; 4] = [0.6250, 0.2320, 0.1310, 0.5680];
pub const QTE_PTR_X0: f32 = 0.6340;
pub const QTE_PTR_X1: f32 = 0.6590;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecognizedSlot {
    pub slot_index: usize,
    pub item: CoffeeItem,
    pub score: f32,
    pub margin: f32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomerOrder {
    pub slots: Vec<RecognizedSlot>,
    pub complete: bool,
    pub visible_slots: usize,
    pub row_cy: f32,
}

impl CustomerOrder {
    pub fn items_for_page(&self, page: CoffeePage) -> Vec<CoffeeItem> {
        let mut out = Vec::new();
        for s in &self.slots {
            if s.item.page() == page && !out.contains(&s.item) {
                out.push(s.item);
            }
        }
        out
    }

    pub fn has_snow_topping(&self) -> bool {
        self.slots.iter().any(|s| s.item == CoffeeItem::ToppingSnow)
    }

    pub fn summary_text(&self) -> String {
        if self.slots.is_empty() {
            return "未检测到客人需求".to_string();
        }
        self.slots
            .iter()
            .map(|s| s.item.label_zh())
            .collect::<Vec<_>>()
            .join(" + ")
    }
}

#[derive(Debug, Clone, Copy)]
pub struct QteBarObservation {
    pub track_detected: bool,
    pub zone_top_norm: f32,
    pub zone_bot_norm: f32,
    pub pointer_y_norm: Option<f32>,
    pub pointer_strength: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CoffeeFrameAnalysis {
    pub page: CoffeePage,
    pub order: CustomerOrder,
    pub page_targets: Vec<CoffeeItem>,
    pub selected_targets: Vec<CoffeeItem>,
    pub selection_unclear: bool,
    pub next_enabled: bool,
    pub qte_telemetry: Option<QteTelemetry>,
    pub summary: String,
}

pub struct CoffeeMatcher {
    templates: [[u8; TEMPLATE_LEN]; 13],
    prepared: [PreparedPatch; 13],
    calibrated_step1: bool,
    calibrated_step2: bool,
}

impl Default for CoffeeMatcher {
    fn default() -> Self {
        Self::new()
    }
}

impl CoffeeMatcher {
    pub fn new() -> Self {
        let mut templates = [[0u8; TEMPLATE_LEN]; 13];
        let mut prepared = [PreparedPatch::EMPTY; 13];
        for item in CoffeeItem::ALL {
            let idx = item.index();
            templates[idx] = *item.builtin_template();
            prepared[idx] = PreparedPatch::from_patch(&templates[idx]);
        }
        Self {
            templates,
            prepared,
            calibrated_step1: false,
            calibrated_step2: false,
        }
    }

    /// Blends live right-panel tile thumbnails from the user's current monitor/HDR settings into
    /// the session's active templates so gamma/tone differences vanish automatically.
    pub fn maybe_self_calibrate(&mut self, img: &RgbaImage, canvas: &UiCanvasRect, page: CoffeePage) {
        let half_px = (0.025 * canvas.ui_w).max(8.0);
        match page {
            CoffeePage::Step1 if !self.calibrated_step1 => {
                if white_strip_ratio(img, canvas, WHITE_LABEL_ROW_Y[0], 0..3) < 0.58
                    || white_strip_ratio(img, canvas, WHITE_LABEL_ROW_Y[1], 0..3) < 0.58
                {
                    return;
                }
                let builtins = builtin_prepared_templates();
                for item in CoffeeItem::STEP1_ITEMS {
                    let (nx, ny) = item.tile_icon_center();
                    let (cx, cy) = canvas.top_norm_to_img_f32(nx, ny);
                    let live = sample_box_patch_rgb(img, cx, cy, half_px);
                    let live_prep = PreparedPatch::from_patch(&live);
                    let self_sc = score_prepared(&live_prep, &builtins[item.index()]);
                    let second_sc = CoffeeItem::ALL
                        .iter()
                        .filter(|&&c| c != item)
                        .map(|&c| score_prepared(&live_prep, &builtins[c.index()]))
                        .fold(-10.0f32, f32::max);
                    if self_sc >= 0.72 || (self_sc >= 0.60 && self_sc - second_sc >= 0.10) {
                        let idx = item.index();
                        let weight = if self_sc >= 0.72 { 0.50 } else { 0.65 };
                        blend_template(&mut self.templates[idx], &live, weight);
                        self.prepared[idx] = PreparedPatch::from_patch(&self.templates[idx]);
                    }
                }
                self.calibrated_step1 = true;
            }
            CoffeePage::Step2 if !self.calibrated_step2 => {
                if white_strip_ratio(img, canvas, WHITE_LABEL_ROW_Y[0], 0..3) < 0.58
                    || white_strip_ratio(img, canvas, WHITE_LABEL_ROW_Y[1], 0..3) < 0.48
                {
                    return;
                }
                let builtins = builtin_prepared_templates();
                for item in CoffeeItem::STEP2_ITEMS {
                    let (nx, ny) = item.tile_icon_center();
                    let (cx, cy) = canvas.top_norm_to_img_f32(nx, ny);
                    let live = sample_box_patch_rgb(img, cx, cy, half_px);
                    let live_prep = PreparedPatch::from_patch(&live);
                    let self_sc = score_prepared(&live_prep, &builtins[item.index()]);
                    let second_sc = CoffeeItem::ALL
                        .iter()
                        .filter(|&&c| c != item)
                        .map(|&c| score_prepared(&live_prep, &builtins[c.index()]))
                        .fold(-10.0f32, f32::max);
                    if self_sc >= 0.72 || (self_sc >= 0.60 && self_sc - second_sc >= 0.10) {
                        let idx = item.index();
                        let weight = if self_sc >= 0.72 { 0.50 } else { 0.65 };
                        blend_template(&mut self.templates[idx], &live, weight);
                        self.prepared[idx] = PreparedPatch::from_patch(&self.templates[idx]);
                    }
                }
                self.calibrated_step2 = true;
            }
            _ => {}
        }
    }

    pub fn detect_page(&self, img: &RgbaImage, canvas: &UiCanvasRect) -> CoffeePage {
        let row0_white = white_strip_ratio(img, canvas, WHITE_LABEL_ROW_Y[0], 0..3);
        let row1_white = white_strip_ratio(img, canvas, WHITE_LABEL_ROW_Y[1], 0..3);
        let row2_col0_white = white_strip_ratio(img, canvas, WHITE_LABEL_ROW_Y[2], 0..1);

        // Right-side selection panel has crisp white label strips below Row 0 and Row 1 tiles.
        if row0_white >= 0.42 && row1_white >= 0.42 {
            let half_px = (0.025 * canvas.ui_w).max(8.0);
            let mut s1_score = 0.0f32;
            let mut s2_score = 0.0f32;
            let builtins = builtin_prepared_templates();
            for col in 0..3 {
                let (cx, cy) = canvas.top_norm_to_img_f32(TILE_COL_CENTERS[col], TILE_ROW_CENTERS[0]);
                let live = sample_box_patch_rgb(img, cx, cy, half_px);
                let live_prep = PreparedPatch::from_patch(&live);
                s1_score += score_prepared(&live_prep, &builtins[CoffeeItem::STEP1_ITEMS[col].index()]);
                s2_score += score_prepared(&live_prep, &builtins[CoffeeItem::STEP2_ITEMS[col].index()]);
            }
            let s1_avg = s1_score / 3.0;
            let s2_avg = s2_score / 3.0;
            if s2_avg >= 0.45 && (row2_col0_white >= 0.35 || s2_avg > s1_avg + 0.06) {
                return CoffeePage::Step2;
            }
            if s1_avg >= 0.50 {
                return CoffeePage::Step1;
            }
        }

        // Both special steps share a vertical track, but only heating has a thin notch.
        if super::meter::heat_gauge(img, canvas, None).is_some() {
            return CoffeePage::Step3Heat;
        }
        let qte = inspect_qte_bar_full_frame(img, canvas, None);
        if qte.track_detected {
            return CoffeePage::Step4Qte;
        }

        CoffeePage::Unknown
    }

    pub fn parse_top_customer_order(&self, img: &RgbaImage, canvas: &UiCanvasRect) -> CustomerOrder {
        let offset = super::queue::top_offset(img, canvas).unwrap_or_default();
        self.parse_customer_row_order(img, canvas, CUSTOMER_ROW1_CY + offset)
    }

    /// Parses up to 4 requirement icon slots at normalized vertical center `row_cy`.
    pub fn parse_customer_row_order(
        &self,
        img: &RgbaImage,
        canvas: &UiCanvasRect,
        row_cy: f32,
    ) -> CustomerOrder {
        let mut order = CustomerOrder { row_cy, ..CustomerOrder::default() };
        let mut valid = true;
        let half_scales = [0.0170 * canvas.ui_w, 0.0200 * canvas.ui_w];
        let dx_offsets = [-0.0025 * canvas.ui_w, 0.0, 0.0025 * canvas.ui_w];
        let dy_offsets = [
            -0.0040 * canvas.ui_h,
            0.0,
            0.0040 * canvas.ui_h,
            0.0080 * canvas.ui_h,
        ];

        for (slot_idx, &slot_cx_norm) in CUSTOMER_SLOT_CX.iter().enumerate() {
            let (cx0, cy0) = canvas.top_norm_to_img_f32(slot_cx_norm, row_cy);
            // Read the hand-drawn rim independently of the artwork. An unreadable
            // icon still has a slot and must not silently shorten the recipe.
            let rim = slot_rim_samples(img, cx0, cy0, canvas.ui_w);
            if rim < 10 {
                let probe = sample_box_patch_rgb(img, cx0, cy0, 0.0185 * canvas.ui_w);
                if count_foreground_cells(&probe) < 10 {
                    continue;
                }
            }
            order.visible_slots += 1;
            let mut scores = [-1.0f32; 13];
            // Coarse-to-fine fast path: evaluate centered (dx=0, dy=0) at both scales first.
            // Unshifted clean frames resolve unambiguously in 2 evaluations instead of 24.
            for &half in &half_scales {
                let patch = sample_box_patch_rgb(img, cx0, cy0, half);
                let prep = PreparedPatch::from_patch(&patch);
                for i in 0..13 {
                    let s = score_prepared(&prep, &self.prepared[i]);
                    if s > scores[i] {
                        scores[i] = s;
                    }
                }
            }
            let (mut top1, mut top2) = (-1.0f32, -1.0f32);
            for &s in &scores {
                if s > top1 {
                    top2 = top1;
                    top1 = s;
                } else if s > top2 {
                    top2 = s;
                }
            }
            if !(top1 >= 0.88 && top1 - top2 >= 0.15) {
                for &half in &half_scales {
                    for &dy in &dy_offsets {
                        for &dx in &dx_offsets {
                            if dx == 0.0 && dy == 0.0 {
                                continue;
                            }
                            let patch = sample_box_patch_rgb(img, cx0 + dx, cy0 + dy, half);
                            let prep = PreparedPatch::from_patch(&patch);
                            for i in 0..13 {
                                let s = score_prepared(&prep, &self.prepared[i]);
                                if s > scores[i] {
                                    scores[i] = s;
                                }
                            }
                        }
                    }
                }
            }
            let mut ranked = CoffeeItem::ALL;
            ranked.sort_unstable_by(|a, b| scores[b.index()].total_cmp(&scores[a.index()]));
            let item = ranked[0];
            let score = scores[item.index()];
            let margin = score - scores[ranked[1].index()];
            if score < 0.62 || order.slots.iter().any(|s| {
                s.item == item || (item.category() != CoffeeCategory::Base && s.item.category() == item.category())
            }) {
                valid = false;
                continue;
            }
            valid &= margin >= 0.035 && rim >= 10 && slot_idx == order.slots.len();
            order.slots.push(RecognizedSlot { slot_index: slot_idx, item, score, margin });
        }
        let first_ok = order.slots.first().is_some_and(|s| {
            s.item.category() == CoffeeCategory::Bean || (s.score >= 0.68 && s.margin >= 0.06)
        });
        order.complete = valid && first_ok;
        order
    }

    pub fn analyze_full_frame(
        &mut self,
        img: &RgbaImage,
        canvas: &UiCanvasRect,
    ) -> CoffeeFrameAnalysis {
        let page = self.detect_page(img, canvas);
        self.maybe_self_calibrate(img, canvas, page);

        let order = match page {
            CoffeePage::Unknown => CustomerOrder::default(),
            _ => self.parse_top_customer_order(img, canvas),
        };

        let page_targets = order.items_for_page(page);
        let mut selected_targets = Vec::new();
        let mut selection_unclear = false;
        for item in CoffeeItem::ALL.into_iter().filter(|item| item.page() == page) {
            match tile_selection(img, canvas, item) {
                Some(true) => selected_targets.push(item),
                None => selection_unclear = true,
                _ => {}
            }
        }
        let next_enabled = matches!(page, CoffeePage::Step1 | CoffeePage::Step2)
            && next_button_enabled(img, canvas);

        let qte_telemetry = if page == CoffeePage::Step4Qte {
            let obs = inspect_qte_bar_full_frame(img, canvas, None);
            Some(QteTelemetry {
                zone_top_norm: obs.zone_top_norm,
                zone_bot_norm: obs.zone_bot_norm,
                pointer_y_norm: obs.pointer_y_norm,
                predicted_y_norm: obs.pointer_y_norm,
                velocity_norm_per_sec: 0.0,
                ready_to_hit: obs
                    .pointer_y_norm
                    .is_some_and(|p| p >= obs.zone_top_norm && p <= obs.zone_bot_norm),
            })
        } else {
            None
        };

        let summary = match page {
            CoffeePage::Step1 | CoffeePage::Step2 => {
                if order.visible_slots == 0 {
                    "等待左侧第一位客人订单".to_string()
                } else if !order.complete {
                    "正在核对完整配方".to_string()
                } else if page_targets.is_empty() {
                    format!("本页无需添加（{}），可以直接下一步", order.summary_text())
                } else {
                    let cur: Vec<&str> = page_targets.iter().map(|i| i.label_zh()).collect();
                    format!("本页应选：{} → 按空格下一步", cur.join(" + "))
                }
            }
            CoffeePage::Step3Heat => "按住空格升温，接近目标刻线时松开".to_string(),
            CoffeePage::Step4Qte => "牛奶打发中：指针进入亮黄核心时按空格".to_string(),
            CoffeePage::Unknown => "未检测到咖啡工坊页面，请进入制作界面".to_string(),
        };

        CoffeeFrameAnalysis {
            page,
            order,
            page_targets,
            selected_targets,
            selection_unclear,
            next_enabled,
            qte_telemetry,
            summary,
        }
    }
}

/// A narrow neutral white-to-dark bar remains above the counter during service,
/// including the camera transitions. Only used to end a prolonged unknown scene.
pub(super) fn timer_visible(img: &RgbaImage, canvas: &UiCanvasRect) -> bool {
    let mut total = 0;
    let mut lit = 0;
    for i in 0..48 {
        let (x, y) = canvas.top_norm_to_img_f32(0.404 + i as f32 * 0.004, 0.081);
        let (ix, iy) = (x.round() as i32, y.round() as i32);
        if ix < 0 || iy < 0 {
            continue;
        }
        let Some(p) = img.get_pixel_checked(ix as u32, iy as u32) else {
            continue;
        };
        let low = p[0].min(p[1]).min(p[2]);
        let high = p[0].max(p[1]).max(p[2]);
        if high - low <= 22 && (low >= 155 || high <= 65) {
            total += 1;
            if low >= 155 { lit += 1; }
        }
    }
    total >= 42 && lit > 0
}

/// Samples a compact 32-pixel RGB signature across the live top countdown bar and
/// center 3D cafe viewport to verify the game is actively rendering (not frozen GDI).
pub(super) fn scene_liveness_signature(img: &RgbaImage, canvas: &UiCanvasRect) -> [u8; 96] {
    let mut sig = [0u8; 96];
    let mut out = 0usize;
    for i in 0..16 {
        let (x, y) = canvas.top_norm_to_img_f32(0.408 + i as f32 * 0.012, 0.081);
        if let Some(p) = img.get_pixel_checked(x.round() as u32, y.round() as u32) {
            sig[out] = p[0];
            sig[out + 1] = p[1];
            sig[out + 2] = p[2];
        }
        out += 3;
    }
    for row in 0..4 {
        for col in 0..4 {
            let (x, y) = canvas.norm_to_img_f32(
                0.35 + col as f32 * 0.085,
                0.28 + row as f32 * 0.14,
            );
            if let Some(p) = img.get_pixel_checked(x.round() as u32, y.round() as u32) {
                sig[out] = p[0];
                sig[out + 1] = p[1];
                sig[out + 2] = p[2];
            }
            out += 3;
        }
    }
    sig
}

pub(super) fn scene_signature_changed(a: &[u8; 96], b: &[u8; 96]) -> bool {
    let sad: u32 = a.iter().zip(b).map(|(x, y)| x.abs_diff(*y) as u32).sum();
    sad >= 18
}

fn rim_circle_lut() -> &'static [(f32, f32); 64] {
    static LUT: std::sync::OnceLock<[(f32, f32); 64]> = std::sync::OnceLock::new();
    LUT.get_or_init(|| {
        std::array::from_fn(|i| (i as f32 * std::f32::consts::TAU / 64.0).sin_cos())
    })
}

// Sample the outline at several radii. This keeps an occluded small cup distinct from an empty slot.
fn slot_rim_samples(img: &RgbaImage, cx: f32, cy: f32, width: f32) -> usize {
    rim_circle_lut()
        .iter()
        .filter(|&&(sy, sx)| {
            (18..=24).any(|r| {
                let radius = width * r as f32 / 1000.0;
                let ix = (cx + sx * radius).round() as i32;
                let iy = (cy + sy * radius).round() as i32;
                ix >= 0
                    && iy >= 0
                    && img
                        .get_pixel_checked(ix as u32, iy as u32)
                        .is_some_and(|p| p[0].min(p[1]).min(p[2]) > 118)
            })
        })
        .count()
}

fn next_button_enabled(img: &RgbaImage, canvas: &UiCanvasRect) -> bool {
    // The Space icon stays lit when disabled. Check the two long gold edges instead.
    [0.890, 0.941].iter().all(|&ny| {
        let (left, y) = canvas.bottom_norm_to_img_f32(0.793, ny);
        let radius = (canvas.ui_h * 0.003).ceil() as i32;
        (0..30).filter(|&i| {
            let ix = (left + i as f32 * 0.0044 * canvas.ui_w).round() as i32;
            if ix < 0 {
                return false;
            }
            (-radius..=radius).any(|dy| {
                let iy = y.round() as i32 + dy;
                iy >= 0
                    && img
                        .get_pixel_checked(ix as u32, iy as u32)
                        .is_some_and(|p| p[0] > 115 && p[1] > 105 && p[2] > 65
                            && (p[0].saturating_sub(p[2]) >= 7 || p[0] > 170))
            })
        }).count() >= 24
    })
}

/// None denotes a partial highlight. Do not re-click a checkbox that is still animating.
fn tile_selection(img: &RgbaImage, canvas: &UiCanvasRect, item: CoffeeItem) -> Option<bool> {
    let (nx, ny) = item.tile_icon_center();
    let (cx, cy) = canvas.top_norm_to_img_f32(nx + 0.023, ny - 0.042);
    let r = (canvas.ui_w * 0.005).round().max(2.0) as i32;
    let mut bright = 0;
    let mut total = 0;
    for dy in -r..=r {
        for dx in -r..=r {
            if dx * dx + dy * dy > r * r {
                continue;
            }
            let px = cx.round() as i32 + dx;
            let py = cy.round() as i32 + dy;
            if px < 0 || py < 0 {
                continue;
            }
            let Some(p) = img.get_pixel_checked(px as u32, py as u32) else {
                continue;
            };
            if p[0] > 155 && p[1] > 135 && p[2] > 78 {
                bright += 1;
            }
            total += 1;
        }
    }
    if total == 0 {
        return None;
    }
    if bright * 100 >= total * 24 {
        Some(true)
    } else if bright * 100 <= total * 7 {
        Some(false)
    } else {
        None
    }
}

/// Builds transparent overlay annotations for both VisualHint and AutoExecute monitoring.
pub fn build_coffee_annotations(
    analysis: &CoffeeFrameAnalysis,
    canvas: &UiCanvasRect,
    full_w: u32,
    full_h: u32,
) -> Vec<OverlayAnnotation> {
    let mut out = Vec::new();
    let map_rect = |nr: [f32; 4]| -> [f32; 4] { canvas.ui_norm_rect_to_client_norm(nr, full_w, full_h) };
    let map_top_rect = |nr: [f32; 4]| -> [f32; 4] { canvas.top_ui_norm_rect_to_client_norm(nr, full_w, full_h) };
    let map_bottom_rect = |nr: [f32; 4]| -> [f32; 4] { canvas.bottom_ui_norm_rect_to_client_norm(nr, full_w, full_h) };

    match analysis.page {
        CoffeePage::Step1 | CoffeePage::Step2 => {
            if !analysis.order.complete {
                return out;
            }
            // Outline recognized slots on the active customer card
            for slot in &analysis.order.slots {
                let cx = CUSTOMER_SLOT_CX[slot.slot_index.min(3)];
                let r = [
                    cx - CUSTOMER_SLOT_HALF_W,
                    analysis.order.row_cy - CUSTOMER_SLOT_HALF_H,
                    CUSTOMER_SLOT_HALF_W * 2.0,
                    CUSTOMER_SLOT_HALF_H * 2.0,
                ];
                let active_here = slot.item.page() == analysis.page;
                out.push(OverlayAnnotation {
                    id: format!("order-slot-{}", slot.slot_index),
                    norm_rect: map_top_rect(r),
                    kind: "order_slot".to_string(),
                    badge: slot.item.label_zh().to_string(),
                    tone: if active_here { "primary" } else { "muted" }.to_string(),
                    detail: None,
                });
            }

            // Numbered target tiles on the right panel
            let mut step_num = 1usize;
            for &item in &analysis.page_targets {
                let already = analysis.selected_targets.contains(&item);
                out.push(OverlayAnnotation {
                    id: format!("tile-{:?}", item),
                    norm_rect: map_top_rect(item.tile_norm_rect()),
                    kind: "click".to_string(),
                    badge: if already {
                        format!("✓ {}", item.label_zh())
                    } else {
                        format!("{} · {}", step_num, item.label_zh())
                    },
                    tone: if already { "success" } else { "primary" }.to_string(),
                    detail: None,
                });
                step_num += 1;
            }

            if analysis.next_enabled
                && !analysis.selection_unclear
                && analysis.page_targets.len() == analysis.selected_targets.len()
                && analysis
                    .page_targets
                    .iter()
                    .all(|item| analysis.selected_targets.contains(item))
            {
                out.push(OverlayAnnotation {
                    id: "next-space".to_string(),
                    norm_rect: map_bottom_rect(NEXT_BTN_NORM_RECT),
                    kind: "space".to_string(),
                    badge: format!("{} · 空格下一步", step_num),
                    tone: "success".to_string(),
                    detail: None,
                });
            }
        }
        CoffeePage::Step3Heat => {}
        CoffeePage::Step4Qte => {
            if let Some(ref qte) = analysis.qte_telemetry {
                let zone_h = (qte.zone_bot_norm - qte.zone_top_norm).max(0.02);
                out.push(OverlayAnnotation {
                    id: "qte-zone".to_string(),
                    norm_rect: map_rect([
                        QTE_TRACK_X0 - 0.004,
                        qte.zone_top_norm,
                        (QTE_TRACK_X1 - QTE_TRACK_X0) + 0.008,
                        zone_h,
                    ]),
                    kind: "qte_zone".to_string(),
                    badge: if qte.ready_to_hit {
                        "按空格！".to_string()
                    } else {
                        "黄区目标".to_string()
                    },
                    tone: if qte.ready_to_hit { "success" } else { "warn" }.to_string(),
                    detail: None,
                });
                if let Some(py) = qte.pointer_y_norm {
                    out.push(OverlayAnnotation {
                        id: "qte-ptr".to_string(),
                        norm_rect: map_rect([QTE_PTR_X0, (py - 0.012).max(0.0), 0.044, 0.024]),
                        kind: "qte_pointer".to_string(),
                        badge: String::new(),
                        tone: if qte.ready_to_hit { "success" } else { "primary" }.to_string(),
                        detail: None,
                    });
                }
            }
        }
        CoffeePage::Unknown => {}
    }

    out
}

/// Inspects the Step 4 vertical QTE bar from a full-client capture.
pub fn inspect_qte_bar_full_frame(
    img: &RgbaImage,
    canvas: &UiCanvasRect,
    prev_img: Option<&RgbaImage>,
) -> QteBarObservation {
    let (tx0, ty0) = canvas.norm_to_img_f32(QTE_TRACK_X0, QTE_TRACK_Y0);
    let (tx1, ty1) = canvas.norm_to_img_f32(QTE_TRACK_X1, QTE_TRACK_Y1);
    let (px0, _) = canvas.norm_to_img_f32(QTE_PTR_X0, QTE_TRACK_Y0);
    let (px1, _) = canvas.norm_to_img_f32(QTE_PTR_X1, QTE_TRACK_Y0);
    inspect_qte_bar_pixels(
        img,
        prev_img,
        tx0,
        tx1,
        ty0,
        ty1,
        px0,
        px1,
        canvas.ui_y,
        canvas.ui_h,
    )
}

/// Inspects the Step 4 vertical QTE bar from a tight crop matching `QTE_CROP_NORM` (60fps WGC path).
pub fn inspect_qte_bar_crop(
    crop_img: &RgbaImage,
    prev_crop: Option<&RgbaImage>,
    crop_norm: [f32; 4],
) -> QteBarObservation {
    let cw = crop_img.width() as f32;
    let ch = crop_img.height() as f32;
    let map_x = |nx: f32| ((nx - crop_norm[0]) / crop_norm[2]) * cw;
    let map_y = |ny: f32| ((ny - crop_norm[1]) / crop_norm[3]) * ch;
    let ui_y_in_crop = -crop_norm[1] / crop_norm[3] * ch;
    let ui_h_in_crop = ch / crop_norm[3];

    inspect_qte_bar_pixels(
        crop_img,
        prev_crop,
        map_x(QTE_TRACK_X0),
        map_x(QTE_TRACK_X1),
        map_y(QTE_TRACK_Y0),
        map_y(QTE_TRACK_Y1),
        map_x(QTE_PTR_X0),
        map_x(QTE_PTR_X1),
        ui_y_in_crop,
        ui_h_in_crop,
    )
}

#[allow(clippy::too_many_arguments)]
fn inspect_qte_bar_pixels(
    img: &RgbaImage,
    prev_img: Option<&RgbaImage>,
    tx0_f: f32,
    tx1_f: f32,
    ty0_f: f32,
    ty1_f: f32,
    px0_f: f32,
    px1_f: f32,
    ui_y_origin: f32,
    ui_h: f32,
) -> QteBarObservation {
    let w = img.width() as i32;
    let h = img.height() as i32;
    if w < 16 || h < 32 || ui_h < 100.0 {
        return QteBarObservation {
            track_detected: false,
            zone_top_norm: 0.45,
            zone_bot_norm: 0.50,
            pointer_y_norm: None,
            pointer_strength: 0.0,
        };
    }

    let cx0 = ((tx0_f + (tx1_f - tx0_f) * 0.25).round() as i32).clamp(0, w - 1);
    let cx1 = ((tx0_f + (tx1_f - tx0_f) * 0.75).round() as i32).clamp(cx0, w - 1);
    let y0 = (ty0_f.round() as i32).clamp(0, h - 1);
    let y1 = (ty1_f.round() as i32).clamp(y0, h - 1);
    let span = (y1 - y0 + 1).max(1) as usize;

    let mut track_rows = 0usize;
    let mut bright_flags = vec![false; span];
    let mut outer_flags = vec![false; span];

    for (idx, y) in (y0..=y1).enumerate() {
        let mut r_sum = 0u32;
        let mut g_sum = 0u32;
        let mut b_sum = 0u32;
        let mut cnt = 0u32;
        for x in cx0..=cx1 {
            let p = img.get_pixel(x as u32, y as u32).0;
            r_sum += p[0] as u32;
            g_sum += p[1] as u32;
            b_sum += p[2] as u32;
            cnt += 1;
        }
        let r = (r_sum / cnt.max(1)) as u8;
        let g = (g_sum / cnt.max(1)) as u8;
        let b = (b_sum / cnt.max(1)) as u8;

        let is_dark = r < 58 && g < 58 && b < 58;
        let is_bright_yellow = r > 205 && g > 168 && b < 155 && r.saturating_sub(b) > 65;
        let is_outer_tan = r > 155 && g > 120 && b < 135 && r.saturating_sub(b) > 40;
        if is_dark || is_bright_yellow || is_outer_tan {
            track_rows += 1;
        }
        bright_flags[idx] = is_bright_yellow;
        outer_flags[idx] = is_bright_yellow || is_outer_tan;
    }

    let track_ratio = track_rows as f32 / span as f32;
    let bright_run = longest_true_run(&bright_flags);
    let outer_run = longest_true_run(&outer_flags);

    let chosen_run = if bright_run.1 >= ((0.018 * ui_h) as usize).max(4) {
        bright_run
    } else {
        outer_run
    };
    let zone_h_norm = chosen_run.1 as f32 / ui_h;
    // A growing temperature fill must not be mistaken for the frothing band.
    let track_detected = track_ratio >= 0.78 && (0.023..=0.082).contains(&zone_h_norm)
        && outer_run.1 as f32 / ui_h <= 0.14 && bright_run.1 > 0
        && outer_run.0 + outer_run.1 < span.saturating_sub((ui_h * 0.006) as usize);
    if !track_detected {
        return QteBarObservation {
            track_detected: false,
            zone_top_norm: 0.45,
            zone_bot_norm: 0.50,
            pointer_y_norm: None,
            pointer_strength: 0.0,
        };
    }

    let z_top = ((y0 as f32 + chosen_run.0 as f32) - ui_y_origin) / ui_h;
    let z_bot = ((y0 as f32 + (chosen_run.0 + chosen_run.1) as f32) - ui_y_origin) / ui_h;

    // Match the diamond and both arms of the chevron. The cafe lights can be
    // brighter than the pointer, but they also light up the gaps between its arms.
    let unit_x = (px1_f - px0_f) / 50.0;
    let unit_y = ui_h / 1125.0;
    let prev = prev_img.filter(|frame| frame.dimensions() == img.dimensions());
    let mut best_val = 0.0;
    let mut pointer_y_norm = None;
    for y in y0..=y1 {
        let gold = |dx: f32, dy: f32| {
            let col = (px0_f + dx * unit_x).round() as u32;
            let row = (y as f32 + dy * unit_y).round() as u32;
            img.get_pixel_checked(col, row).is_some_and(|p| {
                p[0] > 211 && p[1] > 195 && p[2] > 123 && p[0].saturating_sub(p[2]) > 11
            }) as u8
        };
        let center: u8 = [9., 14., 19., 24., 29.].iter().map(|&dx| gold(dx, 0.)).sum();
        if center < 3 {
            continue;
        }
        let arm = |sign: f32| -> u8 {
            [(25.,17.), (29.,13.), (34.,10.), (39.,7.), (43.,5.)].iter()
                .map(|&(x,dy)| gold(x, dy * sign)).sum()
        };
        let (top, bottom) = (arm(-1.), arm(1.));
        if top < 2 || bottom < 2 {
            continue;
        }
        let gaps = gold(15.,-9.) + gold(15.,9.) + gold(22.,-10.) + gold(22.,10.)
            + gold(36.,0.) + gold(40.,0.);
        let strength = (center + top + bottom) as f32 - 1.5 * gaps as f32;
        if strength < 9.0 {
            continue;
        }
        let center_x = (px0_f + 24.0 * unit_x).round() as u32;
        let moving = prev.is_some_and(|prev| {
            matches!(
                (
                    prev.get_pixel_checked(center_x, y as u32),
                    img.get_pixel_checked(center_x, y as u32),
                ),
                (Some(p0), Some(p1)) if p0[1].abs_diff(p1[1]) > 22
            )
        });
        let value = strength + if moving { 1.0 } else { 0.0 };
        if value > best_val {
            best_val = value;
            pointer_y_norm = Some((y as f32 - ui_y_origin) / ui_h);
        }
    }

    QteBarObservation {
        track_detected: true,
        zone_top_norm: z_top,
        zone_bot_norm: z_bot,
        pointer_y_norm,
        pointer_strength: best_val,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QteAction {
    Wait,
    TriggerSpace,
}

/// Velocity-tracking predictor that compensates for capture + SendInput + game-frame latency.
pub struct QtePredictor {
    samples: VecDeque<(f64, f32)>,
    last_trigger_t: f64,
    fired_zone: Option<f32>,
    outside_count: u8,
    pub lead_ms: u32,
}

impl QtePredictor {
    pub fn new(lead_ms: u32) -> Self {
        Self::new_with_cap(lead_ms, 80)
    }

    pub fn new_with_cap(lead_ms: u32, max_lead_ms: u32) -> Self {
        Self {
            samples: VecDeque::with_capacity(6),
            last_trigger_t: -10.0,
            fired_zone: None,
            outside_count: 0,
            lead_ms: lead_ms.clamp(0, max_lead_ms.max(80)),
        }
    }

    /// Only a successfully sent tap consumes the opportunity; hints never do.
    pub fn sent(&mut self, now_sec: f64, obs: &QteBarObservation) {
        self.last_trigger_t = now_sec;
        self.fired_zone = Some((obs.zone_top_norm + obs.zone_bot_norm) / 2.0);
        self.outside_count = 0;
    }

    pub fn update(
        &mut self,
        now_sec: f64,
        obs: &QteBarObservation,
    ) -> (QteAction, QteTelemetry) {
        let mut velocity = 0.0f32;
        let mut predicted_y = obs.pointer_y_norm;

        if obs.pointer_y_norm.is_none() || !obs.track_detected {
            self.samples.clear();
        } else if let Some(py) = obs.pointer_y_norm {
            // Reset history if stale (> 150ms) or large discontinuity (e.g. scene glitch)
            if let Some(&(prev_t, prev_y)) = self.samples.back() {
                let dt = now_sec - prev_t;
                if dt <= 0.0 || dt > 0.16 || (py - prev_y).abs() > 0.28 {
                    self.samples.clear();
                }
            }
            self.samples.push_back((now_sec, py));
            while self.samples.len() > 4 {
                self.samples.pop_front();
            }

            if self.samples.len() >= 2 {
                // Linear regression over recent samples for smooth low-jitter velocity
                let n = self.samples.len() as f64;
                let t0 = self.samples.front().unwrap().0;
                let mut st = 0.0;
                let mut sy = 0.0;
                let mut stt = 0.0;
                let mut sty = 0.0;
                for &(t, y) in &self.samples {
                    let dt = t - t0;
                    st += dt;
                    sy += y as f64;
                    stt += dt * dt;
                    sty += dt * (y as f64);
                }
                let denom = n * stt - st * st;
                if denom > 1e-8 {
                    velocity = ((n * sty - st * sy) / denom) as f32;
                }
                let raw_pred = py + velocity * (self.lead_ms as f32 / 1000.0);
                // Reflect at vertical track ends if pointer is about to bounce
                let reflected = if raw_pred < QTE_TRACK_Y0 {
                    QTE_TRACK_Y0 + (QTE_TRACK_Y0 - raw_pred)
                } else if raw_pred > QTE_TRACK_Y1 {
                    QTE_TRACK_Y1 - (raw_pred - QTE_TRACK_Y1)
                } else {
                    raw_pred
                };
                predicted_y = Some(reflected.clamp(QTE_TRACK_Y0, QTE_TRACK_Y1));
            }
        }

        let zone_h = (obs.zone_bot_norm - obs.zone_top_norm).max(0.01);
        let margin = (zone_h * 0.12).min(0.008);
        let inner_top = obs.zone_top_norm + margin;
        let inner_bot = obs.zone_bot_norm - margin;

        let in_target = predicted_y.is_some_and(|y| y >= inner_top && y <= inner_bot);
        if let Some(fired) = self.fired_zone {
            let center = (obs.zone_top_norm + obs.zone_bot_norm) / 2.0;
            if (center - fired).abs() > 0.018 || obs.pointer_y_norm.is_some_and(|y| {
                y < obs.zone_top_norm - 0.014 || y > obs.zone_bot_norm + 0.014
            }) {
                self.outside_count += 1;
                if self.outside_count >= 2 {
                    self.fired_zone = None;
                }
            } else {
                self.outside_count = 0;
            }
        }
        let ready = obs.track_detected && in_target && self.fired_zone.is_none()
            && self.samples.len() >= 2 && now_sec - self.last_trigger_t >= 0.22;
        let action = if ready {
            QteAction::TriggerSpace
        } else {
            QteAction::Wait
        };

        let telemetry = QteTelemetry {
            zone_top_norm: obs.zone_top_norm,
            zone_bot_norm: obs.zone_bot_norm,
            pointer_y_norm: obs.pointer_y_norm,
            predicted_y_norm: predicted_y,
            velocity_norm_per_sec: velocity,
            ready_to_hit: ready,
        };
        (action, telemetry)
    }
}

fn longest_true_run(flags: &[bool]) -> (usize, usize) {
    let mut best_start = 0usize;
    let mut best_len = 0usize;
    let mut cur_start = 0usize;
    let mut cur_len = 0usize;
    for (i, &f) in flags.iter().enumerate() {
        if f {
            if cur_len == 0 {
                cur_start = i;
            }
            cur_len += 1;
            if cur_len > best_len {
                best_len = cur_len;
                best_start = cur_start;
            }
        } else {
            cur_len = 0;
        }
    }
    (best_start, best_len)
}

fn white_strip_ratio(
    img: &RgbaImage,
    canvas: &UiCanvasRect,
    y_norm: f32,
    cols: std::ops::Range<usize>,
) -> f32 {
    let w = img.width() as i32;
    let h = img.height() as i32;
    if w <= 0 || h <= 0 {
        return 0.0;
    }
    let mut white = 0u32;
    let mut total = 0u32;
    for col in cols {
        let x0_n = TILE_COL_CENTERS[col] - TILE_HALF_W * 0.90;
        let x1_n = TILE_COL_CENTERS[col] + TILE_HALF_W * 0.90;
        let (x0, y0) = canvas.top_norm_to_img_f32(x0_n, y_norm - 0.004);
        let (x1, y1) = canvas.top_norm_to_img_f32(x1_n, y_norm + 0.004);
        let ix0 = (x0.round() as i32).clamp(0, w - 1);
        let ix1 = (x1.round() as i32).clamp(ix0, w - 1);
        let iy0 = (y0.round() as i32).clamp(0, h - 1);
        let iy1 = (y1.round() as i32).clamp(iy0, h - 1);
        let step_y = ((iy1 - iy0) / 4).max(1) as usize;
        let step_x = ((ix1 - ix0) / 14).max(1) as usize;
        for y in (iy0..=iy1).step_by(step_y) {
            for x in (ix0..=ix1).step_by(step_x) {
                let p = img.get_pixel(x as u32, y as u32).0;
                if p[0] > 185 && p[1] > 185 && p[2] > 185 {
                    white += 1;
                }
                total += 1;
            }
        }
    }
    if total == 0 {
        0.0
    } else {
        white as f32 / total as f32
    }
}

/// Area-averaged (box-filtered) 16x16 RGB sampling centered at `(cx, cy)` with half-extent `half`.
pub fn sample_box_patch_rgb(img: &RgbaImage, cx: f32, cy: f32, half: f32) -> [u8; TEMPLATE_LEN] {
    let mut out = [0u8; TEMPLATE_LEN];
    let w = img.width() as i32;
    let h = img.height() as i32;
    if w <= 0 || h <= 0 {
        return out;
    }
    let raw = img.as_raw();
    let stride = (w as usize) * 4;
    let x0 = cx - half;
    let y0 = cy - half;
    let cell = (2.0 * half) / TEMPLATE_DIM as f32;

    let mut px_ranges = [(0usize, 0usize); TEMPLATE_DIM];
    for ix in 0..TEMPLATE_DIM {
        let px0 = ((x0 + ix as f32 * cell).floor() as i32).clamp(0, w - 1) as usize;
        let px1 = (((x0 + (ix + 1) as f32 * cell).ceil() as i32) - 1).clamp(px0 as i32, w - 1) as usize;
        px_ranges[ix] = (px0, px1);
    }

    let mut idx = 0usize;
    for iy in 0..TEMPLATE_DIM {
        let py0 = ((y0 + iy as f32 * cell).floor() as i32).clamp(0, h - 1) as usize;
        let py1 = (((y0 + (iy + 1) as f32 * cell).ceil() as i32) - 1).clamp(py0 as i32, h - 1) as usize;
        let y_count = (py1 - py0 + 1) as u32;
        for &(px0, px1) in &px_ranges {
            let mut sr = 0u32;
            let mut sg = 0u32;
            let mut sb = 0u32;
            let x_count = (px1 - px0 + 1) as u32;
            for y in py0..=py1 {
                let row = &raw[y * stride + px0 * 4..y * stride + (px1 + 1) * 4];
                for p in row.chunks_exact(4) {
                    sr += p[0] as u32;
                    sg += p[1] as u32;
                    sb += p[2] as u32;
                }
            }
            let denom = (y_count * x_count).max(1);
            let half_d = denom >> 1;
            out[idx] = ((sr + half_d) / denom) as u8;
            out[idx + 1] = ((sg + half_d) / denom) as u8;
            out[idx + 2] = ((sb + half_d) / denom) as u8;
            idx += 3;
        }
    }
    out
}

const MASK_CELLS: usize = 164;
const MASK_CH: usize = MASK_CELLS * 3;

const fn build_mask_offsets() -> [usize; MASK_CELLS] {
    let mut offsets = [0usize; MASK_CELLS];
    let mut pos = 0usize;
    let mut iy = 0usize;
    while iy < TEMPLATE_DIM {
        let dy2 = (2 * iy as i32 - 15) * (2 * iy as i32 - 15);
        let mut ix = 0usize;
        while ix < TEMPLATE_DIM {
            let dx2 = (2 * ix as i32 - 15) * (2 * ix as i32 - 15);
            // Equivalent to dx^2 + dy^2 <= 0.21 where dx = (2*ix - 15)/32
            if dx2 + dy2 <= 215 {
                offsets[pos] = (iy * TEMPLATE_DIM + ix) * 3;
                pos += 1;
            }
            ix += 1;
        }
        iy += 1;
    }
    offsets
}

const MASK_OFFSETS: [usize; MASK_CELLS] = build_mask_offsets();

#[derive(Clone, Copy)]
struct PreparedPatch {
    raw: [u8; MASK_CH],
    unit: [f32; MASK_CH],
    has_norm: bool,
    ch_mean: [f32; 3],
    has_sat: bool,
}

impl PreparedPatch {
    const EMPTY: Self = Self {
        raw: [0u8; MASK_CH],
        unit: [0.0f32; MASK_CH],
        has_norm: false,
        ch_mean: [0.0f32; 3],
        has_sat: false,
    };

    #[inline]
    fn from_patch(patch: &[u8; TEMPLATE_LEN]) -> Self {
        let mut raw = [0u8; MASK_CH];
        let mut sum = 0u32;
        let mut ch = [0u32; 3];
        let mut sat_cnt = 0u32;

        for (i, &k) in MASK_OFFSETS.iter().enumerate() {
            let r = patch[k];
            let g = patch[k + 1];
            let b = patch[k + 2];
            let dst = i * 3;
            raw[dst] = r;
            raw[dst + 1] = g;
            raw[dst + 2] = b;
            sum += r as u32 + g as u32 + b as u32;
            let mx = r.max(g).max(b);
            let mn = r.min(g).min(b);
            if mx - mn > 28 {
                ch[0] += r as u32;
                ch[1] += g as u32;
                ch[2] += b as u32;
                sat_cnt += 1;
            }
        }

        let mean = sum as f32 / MASK_CH as f32;
        let mut unit = [0.0f32; MASK_CH];
        let mut norm_sq = 0.0f32;
        for i in 0..MASK_CH {
            let v = raw[i] as f32 - mean;
            unit[i] = v;
            norm_sq += v * v;
        }
        let has_norm = norm_sq > 1e-6;
        if has_norm {
            let inv_norm = 1.0 / norm_sq.sqrt();
            for v in &mut unit {
                *v *= inv_norm;
            }
        }
        let has_sat = sat_cnt >= 3;
        let ch_mean = if has_sat {
            let inv_s = 1.0 / sat_cnt as f32;
            [
                ch[0] as f32 * inv_s,
                ch[1] as f32 * inv_s,
                ch[2] as f32 * inv_s,
            ]
        } else {
            [0.0; 3]
        };

        Self {
            raw,
            unit,
            has_norm,
            ch_mean,
            has_sat,
        }
    }
}

fn builtin_prepared_templates() -> &'static [PreparedPatch; 13] {
    static CACHE: std::sync::OnceLock<[PreparedPatch; 13]> = std::sync::OnceLock::new();
    CACHE.get_or_init(|| {
        let mut arr = [PreparedPatch::EMPTY; 13];
        for item in CoffeeItem::ALL {
            arr[item.index()] = PreparedPatch::from_patch(item.builtin_template());
        }
        arr
    })
}

#[inline]
fn score_prepared(a: &PreparedPatch, b: &PreparedPatch) -> f32 {
    let zncc = if a.has_norm && b.has_norm {
        let mut s0 = 0.0f32;
        let mut s1 = 0.0f32;
        let mut s2 = 0.0f32;
        let mut s3 = 0.0f32;
        let mut i = 0usize;
        while i + 4 <= MASK_CH {
            s0 += a.unit[i] * b.unit[i];
            s1 += a.unit[i + 1] * b.unit[i + 1];
            s2 += a.unit[i + 2] * b.unit[i + 2];
            s3 += a.unit[i + 3] * b.unit[i + 3];
            i += 4;
        }
        (s0 + s1) + (s2 + s3)
    } else {
        0.0
    };

    let mut l1_u32 = 0u32;
    for i in 0..MASK_CH {
        l1_u32 += a.raw[i].abs_diff(b.raw[i]) as u32;
    }
    let l1_sim = 1.0 - (l1_u32 as f32 * (1.0 / (MASK_CH as f32 * 255.0)));

    let chroma_sim = if a.has_sat && b.has_sat {
        let d = ((a.ch_mean[0] - b.ch_mean[0]).abs()
            + (a.ch_mean[1] - b.ch_mean[1]).abs()
            + (a.ch_mean[2] - b.ch_mean[2]).abs())
            * (1.0 / (3.0 * 255.0));
        1.0 - 2.6 * d
    } else if !a.has_sat && !b.has_sat {
        0.90
    } else {
        0.0
    };

    0.50 * zncc + 0.18 * l1_sim + 0.32 * chroma_sim
}

fn count_foreground_cells(patch: &[u8; TEMPLATE_LEN]) -> u32 {
    let mut cnt = 0u32;
    for &k in &MASK_OFFSETS {
        let r = patch[k] as u32;
        let g = patch[k + 1] as u32;
        let b = patch[k + 2] as u32;
        let maxv = r.max(g).max(b);
        let minv = r.min(g).min(b);
        let sat = maxv - minv;
        let lum = (r + g + b) / 3;
        if sat > 32 || lum > 125 {
            cnt += 1;
        }
    }
    cnt
}

/// Circularly masked RGB ZNCC + L1 + saturated chromaticity distance matcher.
pub fn score_patch_combined(a: &[u8; TEMPLATE_LEN], b: &[u8; TEMPLATE_LEN]) -> f32 {
    let pa = PreparedPatch::from_patch(a);
    let pb = PreparedPatch::from_patch(b);
    score_prepared(&pa, &pb)
}

fn blend_template(dst: &mut [u8; TEMPLATE_LEN], live: &[u8; TEMPLATE_LEN], live_weight: f32) {
    let lw = live_weight.clamp(0.0, 1.0);
    let bw = 1.0 - lw;
    for i in 0..TEMPLATE_LEN {
        dst[i] = (dst[i] as f32 * bw + live[i] as f32 * lw).round().clamp(0.0, 255.0) as u8;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screen_capture::ScreenRect;

    #[test]
    fn qte_predictor_triggers_early_to_compensate_system_latency() {
        // Simulate 60fps pointer oscillating across track [0.25..0.73] with 30ms system latency
        let latency_s = 0.030f64;
        let zone_top = 0.465f32;
        let zone_bot = 0.513f32;
        let mut pred = QtePredictor::new(30);

        let mut triggered_at: Option<f64> = None;
        for frame in 0..80 {
            let t = frame as f64 / 60.0;
            // Smooth sinusoidal sweep at ~0.55 Hz across [0.26..0.72]
            let phase = (t * std::f64::consts::TAU * 0.55).sin();
            let ptr_y = (0.49 + 0.22 * phase) as f32;
            let obs = QteBarObservation {
                track_detected: true,
                zone_top_norm: zone_top,
                zone_bot_norm: zone_bot,
                pointer_y_norm: Some(ptr_y),
                pointer_strength: 18.0,
            };
            let (act, _) = pred.update(t, &obs);
            if act == QteAction::TriggerSpace {
                triggered_at = Some(t);
                // Check actual pointer position `latency_s` LATER when game receives the Space tap!
                let t_hit = t + latency_s;
                let hit_y = (0.49 + 0.22 * (t_hit * std::f64::consts::TAU * 0.55).sin()) as f32;
                assert!(
                    hit_y >= zone_top && hit_y <= zone_bot,
                    "Predicted hit landed outside yellow zone: hit_y={:.4} vs [{:.4}, {:.4}]",
                    hit_y,
                    zone_top,
                    zone_bot
                );
                break;
            }
        }
        assert!(triggered_at.is_some(), "QTE predictor must fire when sweeping through yellow zone");
    }

    #[test]
    fn a_long_dwell_is_one_tap_until_the_pointer_leaves_or_the_zone_changes() {
        let mut pred = QtePredictor::new(0);
        let mut bar = QteBarObservation { track_detected: true, zone_top_norm: 0.4,
            zone_bot_norm: 0.45, pointer_y_norm: Some(0.423), pointer_strength: 14.0 };
        pred.update(0.00, &bar);
        assert_eq!(pred.update(0.02, &bar).0, QteAction::TriggerSpace);
        assert_eq!(pred.update(0.04, &bar).0, QteAction::TriggerSpace);
        pred.sent(0.04, &bar);
        for n in 3..41 {
            assert_eq!(pred.update(n as f64 * 0.02, &bar).0, QteAction::Wait);
        }
        bar.pointer_y_norm = Some(0.5);
        pred.update(0.82, &bar);
        pred.update(0.84, &bar);
        bar.pointer_y_norm = Some(0.425);
        assert_eq!(pred.update(0.86, &bar).0, QteAction::TriggerSpace);
    }

    #[test]
    fn all_13_builtin_templates_self_discriminate_cleanly() {
        for item in CoffeeItem::ALL {
            let self_tpl = item.builtin_template();
            let mut best = item;
            let mut best_sc = -10.0f32;
            let mut second_sc = -10.0f32;
            for cand in CoffeeItem::ALL {
                let sc = score_patch_combined(self_tpl, cand.builtin_template());
                if sc > best_sc {
                    if cand != best {
                        second_sc = best_sc;
                    }
                    best_sc = sc;
                    best = cand;
                } else if cand != best && sc > second_sc {
                    second_sc = sc;
                }
            }
            assert_eq!(best, item);
            assert!(
                best_sc - second_sc > 0.08,
                "Item {:?} margin too small: self={:.3}, 2nd={:.3}",
                item,
                best_sc,
                second_sc
            );
        }
    }

    #[test]
    fn real_coffee_screenshots_end_to_end_regression_if_present() {
        let Some(base) = std::env::var_os("SP_TEST_COFFEE_DIR").map(std::path::PathBuf::from) else {
            eprintln!("SKIPPED: SP_TEST_COFFEE_DIR not set");
            return;
        };
        let p_step1 = base.join("media_1798341141973_298db92d.jpg");
        let p_step2 = base.join("media_1798341156169_c15eb639.jpg");
        let p_step4a = base.join("media_1798341944392_4d4835e6.jpg");
        let p_step4b = base.join("media_1798341952122_22eecf50.jpg");
        if !p_step1.exists() || !p_step2.exists() || !p_step4a.exists() || !p_step4b.exists() {
            eprintln!("SKIPPED: four local Coffee Workshop frames are not installed");
            return;
        }
        eprintln!("Reading four local Coffee Workshop frames (Step 1, Step 2, two Step 4)");

        let mut matcher = CoffeeMatcher::new();

        // 1. Step 1 real capture: Row 1 customer wants [BeanWine, CupSmall]
        let img1 = image::open(&p_step1).unwrap().to_rgba8();
        let canvas1 = UiCanvasRect::from_client_rect(ScreenRect {
            x: 0,
            y: 0,
            w: img1.width(),
            h: img1.height(),
        });
        let a1 = matcher.analyze_full_frame(&img1, &canvas1);
        assert_eq!(a1.page, CoffeePage::Step1);
        assert!(a1.order.complete && !a1.next_enabled && a1.selected_targets.is_empty(), "{a1:?}");
        assert_eq!(a1.page_targets, vec![CoffeeItem::BeanWine, CoffeeItem::CupSmall]);

        // 2. Step 2 real capture: Row 1 customer wants [BeanWine, CupSmall] -> 0 targets on Step 2!
        //    And Row 2 customer (cy ≈ 0.395) wants [BeanWoody, BaseHotWater]!
        let img2 = image::open(&p_step2).unwrap().to_rgba8();
        let a2 = matcher.analyze_full_frame(&img2, &canvas1);
        assert_eq!(a2.page, CoffeePage::Step2);
        assert!(a2.order.complete && a2.next_enabled && !a2.selection_unclear, "{a2:?}");
        let queue1 = crate::minigame::queue::Queue::read(&img1, &canvas1, &matcher, &a1, false);
        let queue2 = crate::minigame::queue::Queue::read(&img2, &canvas1, &matcher, &a2, true);
        assert!(queue1.first.unwrap().matches(queue2.first.as_ref().unwrap()));
        assert!(!queue2.failed);
        assert!(queue1.second.is_none());
        assert!(a2.page_targets.is_empty(), "Row 1 customer has no Step 2 items, got {:?}", a2.page_targets);
        let row2_order = matcher.parse_customer_row_order(&img2, &canvas1, 0.3945);
        let row2_items: Vec<CoffeeItem> = row2_order.slots.iter().map(|s| s.item).collect();
        assert_eq!(row2_items, vec![CoffeeItem::BeanWoody, CoffeeItem::BaseHotWater]);
        assert_eq!(queue2.second.as_ref().map(|t| &t.items), Some(&row2_items), "{row2_order:?}");
        // Replay the two real selection panels with scripted click feedback and a
        // row-shift animation. No actual input or desktop capture is used.
        use crate::minigame::{flow::{Action, CoffeeFlow}, queue::Queue};
        let mut flow = CoffeeFlow::default();
        let mut observe = |ms, image: &RgbaImage| {
            let a = matcher.analyze_full_frame(image, &canvas1);
            let q = Queue::read(image, &canvas1, &matcher, &a, flow.watch_transition());
            flow.observe(ms, &a, q).unwrap()
        };
        assert_eq!(observe(0, &img1), Action::Wait);
        assert_eq!(observe(90, &img1), Action::Select(CoffeeItem::BeanWine));
        let mut selected = img1.clone();
        for (x, y, ms, action) in [
            (1764, 234, 260, Action::Select(CoffeeItem::CupSmall)),
            (1614, 470, 420, Action::Next),
        ] {
            for ix in x-10..=x+10 {
                for iy in y-10..=y+10 {
                    selected.put_pixel(ix, iy, image::Rgba([241, 224, 181, 255]));
                }
            }
            if ms == 420 {
                let button = image::imageops::crop_imm(&img2, 1540, 980, 360, 90);
                image::imageops::replace(&mut selected, &*button, 1540, 980);
            }
            assert_eq!(observe(ms, &selected), action);
        }
        assert_eq!(observe(540, &img2), Action::Wait);
        assert_eq!(observe(620, &img2), Action::Next);
        for t in [780, 920, 1060, 1200, 1500, 1750] {
            assert_eq!(observe(t, &img1), Action::Wait, "stale card at {t}");
        }
        let row = image::imageops::crop_imm(&img2, 50, 373, 550, 148);
        let mut next = img1.clone();
        image::imageops::replace(&mut next, &*row, 50, 286);
        // Starts executing Row 2 immediately once the rising portrait confirms turnover.
        assert_eq!(observe(1790, &next), Action::Select(CoffeeItem::BeanWoody));
        image::imageops::replace(&mut next, &*row, 50, 210);
        assert_eq!(observe(1830, &next), Action::Wait);
        assert!(!flow.is_promoting());
        let mut moving = img1.clone();
        image::imageops::replace(&mut moving, &*row, 50, 286);
        let mid = matcher.analyze_full_frame(&moving, &canvas1);
        let mid_queue = Queue::read(&moving, &canvas1, &matcher, &mid, true);
        assert!(mid_queue.first.is_none());
        assert!(mid_queue.rising.is_some_and(|face| queue2.second.as_ref().unwrap().matches_face(&face)));

        let mut flash = img1.clone();
        for x in 165..580 {
            for y in 222..347 {
                flash.put_pixel(x, y, image::Rgba([244, 193, 85, 255]));
            }
        }
        let feedback = matcher.analyze_full_frame(&flash, &canvas1);
        let flashed = Queue::read(&flash, &canvas1, &matcher, &feedback, true);
        assert!(flashed.feedback && !flashed.failed && flashed.first.is_none());
        // An occupied slot whose icon has disappeared must not become an empty slot.
        let mut obscured = img1.clone();
        for x in 287..343 {
            for y in 244..306 {
                obscured.put_pixel(x, y, image::Rgba([44, 44, 44, 255]));
            }
        }
        assert!(!matcher.analyze_full_frame(&obscured, &canvas1).order.complete);
        for w in [1280, 1920, 3840] {
            let h = w * 9 / 16;
            let canvas = UiCanvasRect::from_client_rect(ScreenRect { x: 0, y: 0, w, h });
            let mut scaled = CoffeeMatcher::new();
            for (src, expected) in [(&img1, &a1), (&img2, &a2)] {
                let img = image::imageops::resize(src, w, h, image::imageops::FilterType::Triangle);
                let a = scaled.analyze_full_frame(&img, &canvas);
                let q = crate::minigame::queue::Queue::read(&img, &canvas, &scaled, &a, true);
                assert!(timer_visible(&img, &canvas));
                assert_eq!(a.page, expected.page);
                assert_eq!(a.page_targets, expected.page_targets);
                assert_eq!(a.next_enabled, expected.next_enabled, "width={w}");
                assert!(!a.selection_unclear && a.selected_targets.is_empty(), "width={w} {a:?}");
                assert!(!q.failed && q.rising.is_none(), "false outcome at {w}");
                assert!(q.first.is_some_and(|t| t.matches(queue2.first.as_ref().unwrap())), "width={w} {a:?}");
            }
        }

        // 3. Step 4a real capture: 4-icon order [BeanFruity, CupSmall, SyrupHazelnut, ToppingSnow]
        //    + vertical yellow zone near middle + pointer star near middle!
        let img4a = image::open(&p_step4a).unwrap().to_rgba8();
        let a4a = matcher.analyze_full_frame(&img4a, &canvas1);
        assert_eq!(a4a.page, CoffeePage::Step4Qte);
        let q4 = crate::minigame::queue::Queue::read(&img4a, &canvas1, &matcher, &a4a, true);
        assert!(a4a.order.complete && q4.first.is_some(), "{a4a:?}");
        assert!(q4.first.as_ref().unwrap().same_face(queue2.second.as_ref().unwrap()));
        let items4a: Vec<CoffeeItem> = a4a.order.slots.iter().map(|s| s.item).collect();
        assert_eq!(
            items4a,
            vec![
                CoffeeItem::BeanFruity,
                CoffeeItem::CupSmall,
                CoffeeItem::SyrupHazelnut,
                CoffeeItem::ToppingSnow,
            ]
        );
        let qte4a = a4a.qte_telemetry.expect("Step 4a must emit QTE telemetry");
        assert!(qte4a.zone_top_norm > 0.44 && qte4a.zone_bot_norm < 0.54);
        assert!(
            qte4a.pointer_y_norm.is_some_and(|p| p > 0.46 && p < 0.52),
            "Step 4a pointer expected near 0.488, got {:?}",
            qte4a.pointer_y_norm
        );

        // 4. Step 4b real capture: dynamic yellow zone shifted upward (~0.315..0.37) + pointer near top!
        let img4b = image::open(&p_step4b).unwrap().to_rgba8();
        let a4b = matcher.analyze_full_frame(&img4b, &canvas1);
        assert!(timer_visible(&img4b, &canvas1));
        for (src, expected) in [(&img4a, 0.486), (&img4b, 0.316)] {
            for w in [1280, 1920, 3840] {
                let h = w * 9 / 16;
                let scaled = image::imageops::resize(src, w, h, image::imageops::FilterType::Triangle);
                let canvas = UiCanvasRect::from_client_rect(ScreenRect {x: 0, y: 0, w, h});
                let a = matcher.analyze_full_frame(&scaled, &canvas);
                let q = Queue::read(&scaled, &canvas, &matcher, &a, true);
                assert_eq!(a.page, CoffeePage::Step4Qte, "width {w}");
                assert!(q.first.is_some(), "unreadable meter order at {w}: {a:?}");
                let r = canvas.ui_norm_rect_to_screen_rect(QTE_CROP_NORM);
                let crop = image::imageops::crop_imm(&scaled,r.x as u32,r.y as u32,r.w,r.h).to_image();
                let gauge = inspect_qte_bar_crop(&crop, None, QTE_CROP_NORM);
                let local = UiCanvasRect { ui_x: -r.x as f32, ui_y: -r.y as f32, ..canvas };
                use crate::minigame::meter::{froth_ring, Ring};
                assert_eq!(froth_ring(&crop, &local), Ring::Active);
                assert!(gauge.track_detected && gauge.pointer_y_norm.is_some_and(|y| (y-expected).abs() < 0.012),
                    "width {w}, expected {expected}, got {gauge:?}");
            }
        }
        assert_eq!(a4b.page, CoffeePage::Step4Qte);
        let qte4b = a4b.qte_telemetry.expect("Step 4b must emit QTE telemetry");
        assert!(qte4b.zone_top_norm > 0.30 && qte4b.zone_bot_norm < 0.39);
        assert!(
            qte4b.pointer_y_norm.is_some_and(|p| p > 0.29 && p < 0.36),
            "Step 4b pointer expected near 0.317, got {:?}",
            qte4b.pointer_y_norm
        );
    }

    #[test]
    fn annotations_show_next_space_independent_of_target_order_and_tiny_images_never_panic() {
        let canvas = UiCanvasRect::from_client_rect(ScreenRect {
            x: 0,
            y: 0,
            w: 1920,
            h: 1080,
        });
        let analysis = CoffeeFrameAnalysis {
            page: CoffeePage::Step2,
            order: CustomerOrder {
                slots: vec![
                    RecognizedSlot { slot_index: 0, item: CoffeeItem::BeanWine, score: 0.9, margin: 0.2 },
                    RecognizedSlot { slot_index: 1, item: CoffeeItem::ToppingSnow, score: 0.9, margin: 0.2 },
                    RecognizedSlot { slot_index: 2, item: CoffeeItem::BaseMilk, score: 0.9, margin: 0.2 },
                ],
                complete: true,
                visible_slots: 3,
                row_cy: CUSTOMER_ROW1_CY,
            },
            // Customer order has ToppingSnow before BaseMilk, while selected_targets is in CoffeeItem::ALL order
            page_targets: vec![CoffeeItem::ToppingSnow, CoffeeItem::BaseMilk],
            selected_targets: vec![CoffeeItem::BaseMilk, CoffeeItem::ToppingSnow],
            selection_unclear: false,
            next_enabled: true,
            qte_telemetry: None,
            summary: String::new(),
        };
        let anns = build_coffee_annotations(&analysis, &canvas, 1920, 1080);
        assert!(
            anns.iter().any(|a| a.id == "next-space"),
            "next-space annotation must appear when selected_targets matches page_targets regardless of order"
        );

        // Edge case: tiny or empty images with a 1080p canvas must NEVER panic
        for (w, h) in [(0u32, 0u32), (4, 4), (32, 32)] {
            let img = RgbaImage::new(w, h);
            assert!(!timer_visible(&img, &canvas));
            assert!(tile_selection(&img, &canvas, CoffeeItem::BeanFruity).is_none());
            assert_eq!(white_strip_ratio(&img, &canvas, WHITE_LABEL_ROW_Y[0], 0..3), 0.0);
            let qte = inspect_qte_bar_full_frame(&img, &canvas, Some(&img));
            assert!(!qte.track_detected);
        }
    }

    #[test]
    fn prepared_patch_matches_scalar_reference_and_benchmarks_fast() {
        fn scalar_ref(a: &[u8; TEMPLATE_LEN], b: &[u8; TEMPLATE_LEN]) -> f32 {
            let mut mean_a = 0.0f32;
            let mut mean_b = 0.0f32;
            let mut count = 0.0f32;
            let mut l1_sum = 0.0f32;
            let mut ra_s = 0.0f32;
            let mut ga_s = 0.0f32;
            let mut ba_s = 0.0f32;
            let mut cnt_a = 0.0f32;
            let mut rb_s = 0.0f32;
            let mut gb_s = 0.0f32;
            let mut bb_s = 0.0f32;
            let mut cnt_b = 0.0f32;
            for iy in 0..TEMPLATE_DIM {
                let dy = (iy as f32 + 0.5) / TEMPLATE_DIM as f32 - 0.5;
                for ix in 0..TEMPLATE_DIM {
                    let dx = (ix as f32 + 0.5) / TEMPLATE_DIM as f32 - 0.5;
                    if dx * dx + dy * dy > 0.21 {
                        continue;
                    }
                    let k = (iy * TEMPLATE_DIM + ix) * 3;
                    for c in 0..3 {
                        let va = a[k + c] as f32;
                        let vb = b[k + c] as f32;
                        mean_a += va;
                        mean_b += vb;
                        l1_sum += (va - vb).abs();
                        count += 1.0;
                    }
                    let max_a = a[k].max(a[k + 1]).max(a[k + 2]);
                    let min_a = a[k].min(a[k + 1]).min(a[k + 2]);
                    if max_a - min_a > 28 {
                        ra_s += a[k] as f32;
                        ga_s += a[k + 1] as f32;
                        ba_s += a[k + 2] as f32;
                        cnt_a += 1.0;
                    }
                    let max_b = b[k].max(b[k + 1]).max(b[k + 2]);
                    let min_b = b[k].min(b[k + 1]).min(b[k + 2]);
                    if max_b - min_b > 28 {
                        rb_s += b[k] as f32;
                        gb_s += b[k + 1] as f32;
                        bb_s += b[k + 2] as f32;
                        cnt_b += 1.0;
                    }
                }
            }
            mean_a /= count;
            mean_b /= count;
            let (mut num, mut da, mut db) = (0.0f32, 0.0f32, 0.0f32);
            for iy in 0..TEMPLATE_DIM {
                let dy = (iy as f32 + 0.5) / TEMPLATE_DIM as f32 - 0.5;
                for ix in 0..TEMPLATE_DIM {
                    let dx = (ix as f32 + 0.5) / TEMPLATE_DIM as f32 - 0.5;
                    if dx * dx + dy * dy > 0.21 {
                        continue;
                    }
                    let k = (iy * TEMPLATE_DIM + ix) * 3;
                    for c in 0..3 {
                        let xa = a[k + c] as f32 - mean_a;
                        let xb = b[k + c] as f32 - mean_b;
                        num += xa * xb;
                        da += xa * xa;
                        db += xb * xb;
                    }
                }
            }
            let zncc = if da > 1e-6 && db > 1e-6 {
                num / (da.sqrt() * db.sqrt())
            } else {
                0.0
            };
            let l1_sim = 1.0 - (l1_sum / (count * 255.0));
            let chroma_sim = if cnt_a >= 3.0 && cnt_b >= 3.0 {
                let d = ((ra_s / cnt_a - rb_s / cnt_b).abs()
                    + (ga_s / cnt_a - gb_s / cnt_b).abs()
                    + (ba_s / cnt_a - bb_s / cnt_b).abs())
                    / (3.0 * 255.0);
                1.0 - 2.6 * d
            } else if cnt_a < 3.0 && cnt_b < 3.0 {
                0.90
            } else {
                0.0
            };
            0.50 * zncc + 0.18 * l1_sim + 0.32 * chroma_sim
        }

        let prepped = builtin_prepared_templates();
        let mut max_diff = 0.0f32;
        for a in CoffeeItem::ALL {
            for b in CoffeeItem::ALL {
                let fast = score_prepared(&prepped[a.index()], &prepped[b.index()]);
                let exact = scalar_ref(a.builtin_template(), b.builtin_template());
                let diff = (fast - exact).abs();
                max_diff = max_diff.max(diff);
                assert!(diff < 1e-4, "Mismatch ({a:?}, {b:?}): fast={fast} exact={exact}");
            }
        }

        // Benchmark 20,000 prepared-patch comparisons
        let t0 = std::time::Instant::now();
        let mut acc = 0.0f32;
        for iter in 0..20_000usize {
            let a = &prepped[iter % 13];
            let b = &prepped[(iter * 7 + 3) % 13];
            acc += score_prepared(a, b);
        }
        let elapsed_us = t0.elapsed().as_micros();
        assert!(acc.is_finite());
        println!(
            "BENCH Coffee score_prepared: 20,000 evals in {} us ({:.3} us/eval, max_err={:.2e})",
            elapsed_us,
            elapsed_us as f64 / 20_000.0,
            max_diff
        );
    }

    #[test]
    fn low_res_white_strip_and_noisy_non_order_rejection() {
        let matcher = CoffeeMatcher::new();
        for (w, h) in [(640u32, 360u32), (960, 540), (1280, 720)] {
            let canvas = UiCanvasRect::from_client_rect(ScreenRect { x: 0, y: 0, w, h });
            let dark = RgbaImage::from_pixel(w, h, image::Rgba([30, 32, 38, 255]));
            assert!(white_strip_ratio(&dark, &canvas, WHITE_LABEL_ROW_Y[0], 0..3) < 0.05);
            let white = RgbaImage::from_pixel(w, h, image::Rgba([248, 248, 248, 255]));
            assert!(white_strip_ratio(&white, &canvas, WHITE_LABEL_ROW_Y[0], 0..3) > 0.95);

            // Pseudo-random textured noise must NEVER falsely pass parse_customer_row_order
            let noise = RgbaImage::from_fn(w, h, |x, y| {
                let v = (x.wrapping_mul(37) ^ y.wrapping_mul(91)) as u8;
                image::Rgba([v, v.wrapping_add(50), v.wrapping_add(110), 255])
            });
            let ord = matcher.parse_customer_row_order(&noise, &canvas, CUSTOMER_ROW1_CY);
            assert!(!ord.complete, "Noisy frame must never parse as complete order at {w}x{h}");
        }
    }
}
