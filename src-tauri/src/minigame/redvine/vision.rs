use super::super::{detect_inner_content_bounds, HorizontalAnchor};
use super::{
    memory::{distance, Library},
    ocr::Ocr,
    rules::*,
};
use image::RgbaImage;
use std::sync::OnceLock;

pub type Rect = [u32; 4];

fn decoded_glyphs() -> &'static [(u8, f32, [f32; 80]); 13] {
    static CACHE: OnceLock<[(u8, f32, [f32; 80]); 13]> = OnceLock::new();
    CACHE.get_or_init(|| {
        std::array::from_fn(|idx| {
            let (rank, rw, pattern) = GLYPHS[idx];
            let mut vals = [0f32; 80];
            for (dst, ch) in vals.iter_mut().zip(pattern.chars()) {
                *dst = ch.to_digit(16).unwrap_or(0) as f32;
            }
            (rank, rw as f32, vals)
        })
    })
}

fn decoded_known() -> &'static [(&'static str, bool, [u8; 96]); 7] {
    static CACHE: OnceLock<[(&'static str, bool, [u8; 96]); 7]> = OnceLock::new();
    CACHE.get_or_init(|| {
        std::array::from_fn(|idx| {
            let (name, pattern) = KNOWN[idx];
            let mut vals = [0u8; 96];
            for (dst, ch) in vals.iter_mut().zip(pattern.chars()) {
                *dst = ch.to_digit(16).unwrap_or(0) as u8 * 16;
            }
            (name, SEALS.contains(&name), vals)
        })
    })
}

#[inline]
fn match_glyph_rank(feature: &[f32; 80], width: u32, std_w: u32) -> (f32, f32, u8) {
    let mut best = (f32::MAX, 0u8);
    let mut second = f32::MAX;
    let norm_w = width as f32 * 57. / std_w.max(1) as f32;
    for &(rank, rw, ref pattern) in decoded_glyphs() {
        let mut sum = 0f32;
        for i in 0..80 {
            sum += (pattern[i] - feature[i]).abs();
        }
        let error = sum * (1.0 / 80.0) + (norm_w - rw).abs() * 0.19;
        if error < best.0 {
            second = best.0;
            best = (error, rank);
        } else if error < second {
            second = error;
        }
    }
    (best.0, second, best.1)
}

pub struct View<'a> {
    pub score_pending: bool,
    pub inspecting: Option<usize>,
    pub img: &'a RgbaImage,
    pub ocr: &'a mut Ocr,
    pub horiz_anchor: HorizontalAnchor,
    pub viewport: [u32; 4],
}

impl<'a> View<'a> {
    pub fn new(img: &'a RgbaImage, ocr: &'a mut Ocr) -> Self {
        let (vx, vy, vw, vh) = detect_inner_content_bounds(img);
        Self {
            score_pending: false,
            inspecting: None,
            img,
            ocr,
            horiz_anchor: HorizontalAnchor::Pillarbox,
            viewport: [vx, vy, vw, vh],
        }
    }

    pub fn with_anchor(mut self, anchor: HorizontalAnchor) -> Self {
        self.horiz_anchor = anchor;
        self
    }

    #[inline]
    pub fn scale(&self) -> f32 {
        let cw = self.viewport[2].max(1) as f32;
        let ch = self.viewport[3].max(1) as f32;
        (cw / 2560.).min(ch / 1440.)
    }

    #[inline]
    pub fn is_ultrawide(&self) -> bool {
        let cw = self.viewport[2] as f32;
        let s = self.scale();
        cw > 2560. * s + 16.
    }

    #[inline]
    fn resolve_x(&self, x: u32, s: f32) -> f32 {
        let vx = self.viewport[0] as f32;
        let cw = self.viewport[2] as f32;
        let ox = (cw - 2560. * s) / 2.;
        match self.horiz_anchor {
            HorizontalAnchor::Pillarbox => vx + x as f32 * s + ox,
            HorizontalAnchor::EdgePinned => {
                if x < 900 {
                    vx + x as f32 * s
                } else if x > 1660 {
                    vx + cw - (2560. - x as f32) * s
                } else {
                    vx + x as f32 * s + ox
                }
            }
        }
    }

    // The game pins the table to the bottom, inventory to the top and store to the centre.
    pub fn rect(&self, [x, y, w, h]: Rect) -> Rect {
        let vy = self.viewport[1] as f32;
        let ch = self.viewport[3] as f32;
        let s = self.scale();
        let oy = (ch - 1600. * s)
            * if y < 410 {
                0.
            } else if y >= 1050 {
                1.
            } else {
                0.5
            };
        [
            self.resolve_x(x, s).round().max(0.0) as u32,
            (vy + y as f32 * s + oy).round().max(0.0) as u32,
            (w as f32 * s).round().max(1.0) as u32,
            (h as f32 * s).round().max(1.0) as u32,
        ]
    }
    pub fn line(&mut self, area: Rect) -> String {
        self.ocr.line(self.img, self.rect(area))
    }
    pub fn player_score(&mut self, minimum: u64) -> Option<u64> {
        let regions = [[2015, 190, 235, 33], [2090, 190, 147, 33], [2092, 188, 145, 38]]
            .map(|r| self.top(r));
        self.ocr.player_score(self.img, regions, minimum)
    }
    pub fn top(&self, [x, y, w, h]: Rect) -> Rect {
        let s = self.scale();
        let mut r = self.rect([x, 0, w, h]);
        r[1] = (self.viewport[1] as f32 + y as f32 * s).round().max(0.0) as u32;
        r
    }
    pub fn bottom(&self, [x, y, w, h]: Rect) -> Rect {
        let s = self.scale();
        let mut r = self.rect([x, 0, w, h]);
        let bottom_edge = self.viewport[1].saturating_add(self.viewport[3]);
        let from_bottom = (1600u32.saturating_sub(y) as f32 * s).round() as u32;
        r[1] = bottom_edge.saturating_sub(from_bottom);
        r
    }
    pub fn mid(&self, [x, y, w, h]: Rect) -> Rect {
        let s = self.scale();
        let mut r = self.top([x, y, w, h]);
        let ch = self.viewport[3] as i32;
        let ref_h = (1600. * s).round() as i32;
        r[1] = (r[1] as i32 + (ch - ref_h) / 2).max(0) as u32;
        r
    }

    pub fn feature(&self, [x, y, w, h]: Rect) -> Vec<u8> {
        if w == 0 || h < 8 || x + w > self.img.width() || y + h > self.img.height() {
            return vec![];
        }
        // Store 16x10 RGB color cells (480 bytes) so identically shaped crowns with distinct
        // gems/accent colors (e.g. 血蔷之冠 vs 霜雪之冠 vs 金月之冠 vs 三位之冠) stay cleanly separable.
        let mut v = Vec::with_capacity(480);
        for j in 0..10 {
            let top = j * h / 10;
            let bot = ((j + 1) * h / 10).max(top + 1).min(h);
            for i in 0..16 {
                let left = i * w / 16;
                let right = ((i + 1) * w / 16).max(left + 1).min(w);
                let (mut sr, mut sg, mut sb, mut count) = (0u32, 0u32, 0u32, 0u32);
                for sy in top..bot {
                    for sx in left..right {
                        let p = self.img.get_pixel(x + sx, y + sy);
                        sr += p[0] as u32;
                        sg += p[1] as u32;
                        sb += p[2] as u32;
                        count += 1;
                    }
                }
                v.push((sr / count) as u8);
                v.push((sg / count) as u8);
                v.push((sb / count) as u8);
            }
        }
        v
    }

    pub fn cards(&mut self, n: usize, using: bool) -> Option<(Vec<Card>, Vec<Rect>, u32)> {
        if !(1..=14).contains(&n) {
            return None;
        }
        let mut hand = Vec::new();
        let mut rects = Vec::new();
        let mut selected = 0;
        let y = if using { 1169 } else { 1234 };
        let mut step = (1045.0 / (n.max(2) - 1) as f32).min(152.);
        let mut start = 1290.5 - 76. - step * (n - 1) as f32 / 2.;
        // Spacing changes when the deck or a contact changes hand capacity.
        let [x0, y0, w, h] = self.bottom([432, y + 7, 1710, 138]);
        if w > 0 && h > 0 && x0 + w <= self.img.width() && y0 + h <= self.img.height() {
            let is_card = |x: u32| {
                (y0..y0 + h)
                    .step_by(3)
                    .filter(|&yy| {
                        let p = self.img.get_pixel(x, yy);
                        p[0].min(p[1]).min(p[2]) > 183
                    })
                    .count() as u32
                    * 5
                    > h
            };
            if let (Some(left), Some(right)) = (
                (x0..x0 + w).find(|&x| is_card(x)),
                (x0..x0 + w).rev().find(|&x| is_card(x)),
            ) {
                let unit = 1710. / w as f32;
                let first = 432. + (left - x0) as f32 * unit;
                let width = (right + 1 - left) as f32 * unit;
                if (first + width / 2. - 1290.).abs() < 24. && (first - start).abs() > 4. {
                    let spacing = (width - 152.) / (n.max(2) - 1) as f32;
                    if (78.0..=178.).contains(&spacing) && (spacing - step).abs() < 22. {
                        start = first;
                        step = spacing;
                    }
                }
            }
        }
        let mut dark: Vec<(u32, u32)> = Vec::with_capacity(256);
        for i in 0..n {
            let x = (start + i as f32 * step).round().max(0.0) as u32;
            let mut found = None;
            for dy in [90, 0, 23] {
                let cx = if dy > 0 { x.saturating_sub(9) } else { x };
                let cy = y - dy;
                let region = self.bottom([cx + 1, cy + 4, 62, 48]);
                let [px, py, w, h] = region;
                if w < 12 || h < 12 || px + w > self.img.width() || py + h > self.img.height() {
                    continue;
                }
                // Trim dark table/border columns on the left so slight x shifts do not poison glyph bounds.
                let mut x_start = 0;
                for a in 0..w / 2 {
                    let br = (0..h)
                        .filter(|&b| {
                            let p = self.img.get_pixel(px + a, py + b);
                            p[0].min(p[1]).min(p[2]) > 168
                        })
                        .count() as u32;
                    if br * 100 >= h * 75 {
                        x_start = a;
                        break;
                    }
                    x_start = a + 1;
                }
                let std_w = (w * 57 + 31) / 62;
                let ew = (w - x_start).min(std_w);
                if ew * 2 < w {
                    continue;
                }
                let mut y_start = 0;
                for b in 0..h / 4 {
                    let br = (x_start..x_start + ew)
                        .filter(|&a| {
                            let p = self.img.get_pixel(px + a, py + b);
                            p[0].min(p[1]).min(p[2]) > 168
                        })
                        .count() as u32;
                    if br * 100 >= ew * 75 {
                        y_start = b;
                        break;
                    }
                    y_start = b + 1;
                }
                let eh = h.saturating_sub(y_start);
                if eh * 2 < h {
                    continue;
                }
                dark.clear();
                let mut bright = 0;
                for a in x_start..x_start + ew {
                    for b in y_start..h {
                        let p = self.img.get_pixel(px + a, py + b);
                        if p[0].min(p[1]).min(p[2]) > 172 {
                            bright += 1
                        }
                        if p[0].max(p[1]).max(p[2]) < 133 {
                            dark.push((a - x_start, b - y_start))
                        }
                    }
                }
                if bright * 100 < ew * eh * 48 || dark.is_empty() {
                    continue;
                }
                let xmin = dark.iter().map(|p| p.0).min()?;
                let ymin = dark.iter().map(|p| p.1).min()?;
                let width = dark.iter().map(|p| p.0).max()? + 1 - xmin;
                let height = dark.iter().map(|p| p.1).max()? + 1 - ymin;
                if height * 100 < h * 50 || width * 10 < ew || height * 100 > h * 96 {
                    continue;
                }
                let mut feature = [0f32; 80];
                for &(a, b) in &dark {
                    let col = ((a - xmin + 1) * 8 - 1) / width;
                    let row = ((b - ymin + 1) * 10 - 1) / height;
                    let size = ((col + 1) * width / 8 - col * width / 8)
                        * ((row + 1) * height / 10 - row * height / 10);
                    feature[(row * 8 + col) as usize] += 16. / size.max(1) as f32;
                }
                let (best_err, second, best_rank) = match_glyph_rank(&feature, width, std_w);
                let rank = if width * 100 < ew * 27 && best_rank == 11 {
                    11
                } else if best_err < 3.3 && second - best_err > 0.4 {
                    best_rank
                } else {
                    let ocr_rect = [px + x_start, py + y_start, ew, eh];
                    let label = self.ocr.line(self.img, ocr_rect);
                    match label.as_str() {
                        "J" => 11,
                        "Q" => 12,
                        "K" => 13,
                        "A" => 14,
                        v => v.parse().unwrap_or(0),
                    }
                };
                if !(2..=14).contains(&rank) {
                    continue;
                }
                let [xx, yy, ww, hh] = self.bottom([cx + 40, cy + 76, 72, 78]);
                if ww == 0 || hh == 0 || xx + ww > self.img.width() || yy + hh > self.img.height() {
                    continue;
                }
                let mut votes = [0u32; 4];
                for a in xx..xx + ww {
                    for b in yy..yy + hh {
                        let p = self.img.get_pixel(a, b);
                        let (r, g, b) = (p[0] as i32, p[1] as i32, p[2] as i32);
                        if b - r > 24 && b - g > 10 {
                            votes[0] += 1
                        } else if r - g > 30 && r - b > 25 && g < 155 {
                            votes[1] += 1
                        } else if r - b > 42 && g - b > 28 && g > 118 {
                            votes[2] += 1
                        } else if g - r > 14 && g > b && r < 185 {
                            votes[3] += 1
                        }
                    }
                }
                let suit = (0..4).max_by_key(|&i| votes[i])?;
                if votes[suit] * 22 < ww * hh || votes[suit] * 2 < votes.iter().sum() {
                    continue;
                }
                if dy == 90 {
                    selected |= 1 << i
                }
                let mut card = Card {
                    rank,
                    suit: suit as u8,
                    ..Card::default()
                };
                if !using && self.inspecting.map_or(dy == 23, |slot| slot == i) {
                    self.hover_card_meta(cx, cy, &mut card);
                }
                found = Some((card, self.bottom([cx, cy, step as u32, 227])));
                break;
            }
            if found.is_none() {
                for dy in [90, 23, 0] {
                    let cx = if dy > 0 { x.saturating_sub(9) } else { x };
                    let cy = y - dy;
                    let mut card = if self.is_stone_card(cx, cy) {
                        Card {
                            rank: 0,
                            suit: 0,
                            mark: 8,
                            extra: 0,
                        }
                    } else if let Some(tinted) = self.read_tinted_ranked_card(cx, cy) {
                        tinted
                    } else {
                        continue;
                    };
                    if dy == 90 {
                        selected |= 1 << i
                    }
                    if !using && self.inspecting.map_or(dy == 23, |slot| slot == i) {
                        self.hover_card_meta(cx, cy, &mut card);
                    }
                    found = Some((card, self.bottom([cx, cy, step as u32, 227])));
                    break;
                }
            }
            let (card, rect) = found?;
            hand.push(card);
            rects.push(rect);
        }
        Some((hand, rects, selected))
    }

    fn hover_card_meta(&mut self, cx: u32, cy: u32, card: &mut Card) {
        let tip = self.bottom([cx.saturating_sub(123), cy.saturating_sub(305), 412, 293]);
        let [tx, ty, tw, th] = tip;
        if tw < 16 || th < 16 || tx + tw > self.img.width() || ty + th > self.img.height() {
            return;
        }
        // A hover tooltip may have several wrapped lines. Read only bright
        // text rows on its dark background, never the whole desktop.
        let mut start = None;
        for py in ty..ty + th {
            let mut letters = 0;
            let mut dark = 0;
            for px in tx..tx + tw {
                let p = self.img.get_pixel(px, py);
                if p[0].max(p[1]).max(p[2]) < 84 {
                    dark += 1
                }
                if p[0].max(p[1]).max(p[2]) > 170 {
                    letters += 1
                }
            }
            if letters > tw / 50 && dark * 2 > tw {
                start.get_or_insert(py);
                continue;
            }
            let Some(first) = start.take() else { continue };
            let height = py - first;
            if height * 20 < th || height * 6 > th {
                continue;
            }
            let pad = height / 3;
            let line = self.ocr.line(
                self.img,
                [tx, first.saturating_sub(pad), tw, height + 2 * pad],
            );
            let line = normalize_zh(&line);
            if let Some(k) = (1..MARKS.len()).find(|&k| line.contains(MARKS[k])) {
                card.mark = k as u8
            }
            if let Some(k) = (1..=3).find(|&k| line.contains(EXTRAS[k])) {
                card.extra = k as u8
            }
        }
    }

    fn is_stone_card(&self, cx: u32, cy: u32) -> bool {
        let sample = |rect: Rect| -> Option<(f32, f32, f32, f32, f32)> {
            let [x, y, w, h] = rect;
            if w < 16 || h < 6 || x + w > self.img.width() || y + h > self.img.height() {
                return None;
            }
            let sx = (w / 32).max(1) as usize;
            let sy = (h / 12).max(1) as usize;
            let (mut lum_s, mut lum_sq, mut sat_s) = (0f32, 0f32, 0f32);
            let (mut gray, mut white, mut cnt) = (0u32, 0u32, 0u32);
            for py in (y..y + h).step_by(sy) {
                for px in (x..x + w).step_by(sx) {
                    let p = self.img.get_pixel(px, py);
                    let mx = p[0].max(p[1]).max(p[2]);
                    let mn = p[0].min(p[1]).min(p[2]);
                    let sat = (mx - mn) as f32;
                    let lum = (p[0] as f32 + p[1] as f32 + p[2] as f32) / 3.0;
                    lum_s += lum;
                    lum_sq += lum * lum;
                    sat_s += sat;
                    if mx - mn <= 22 && (40.0..=220.0).contains(&lum) {
                        gray += 1;
                    }
                    if mn > 185 {
                        white += 1;
                    }
                    cnt += 1;
                }
            }
            if cnt == 0 {
                return None;
            }
            let n = cnt as f32;
            let mean = lum_s / n;
            let std = (lum_sq / n - mean * mean).max(0.0).sqrt();
            Some((mean, std, sat_s / n, gray as f32 / n, white as f32 / n))
        };
        let Some((tm, _, ts, tg, tw)) = sample(self.bottom([cx + 14, cy + 8, 100, 18])) else {
            return false;
        };
        let Some((bm, bstd, bs, bg, bw)) = sample(self.bottom([cx + 14, cy + 16, 100, 68])) else {
            return false;
        };
        (50.0..=200.0).contains(&tm)
            && ts <= 16.0
            && tg >= 0.65
            && tw < 0.25
            && (50.0..=200.0).contains(&bm)
            && bstd >= 12.0
            && bs <= 16.0
            && bg >= 0.72
            && bw < 0.25
    }

    fn read_tinted_ranked_card(&mut self, cx: u32, cy: u32) -> Option<Card> {
        let [px, py, w, h] = self.bottom([cx + 1, cy + 4, 62, 48]);
        if w < 12 || h < 12 || px + w > self.img.width() || py + h > self.img.height() {
            return None;
        }
        // Estimate local card-corner background brightness (max channel) so Gold/Glass/Wild/
        // Foil/Holo/Polychrome cards that drop one RGB channel still separate from dark ink.
        let mut hist = [0u32; 256];
        for b in 0..h {
            for a in 0..w {
                let p = self.img.get_pixel(px + a, py + b);
                hist[p[0].max(p[1]).max(p[2]) as usize] += 1;
            }
        }
        let target = (w * h * 3) / 4;
        let mut acc = 0u32;
        let mut bg_hi = 0u8;
        for (v, &c) in hist.iter().enumerate() {
            acc += c;
            if acc >= target {
                bg_hi = v as u8;
                break;
            }
        }
        if bg_hi < 130 {
            return None;
        }
        let bg_floor = bg_hi.saturating_sub(32);
        let mut x_start = 0;
        for a in 0..w / 2 {
            let br = (0..h)
                .filter(|&b| {
                    let p = self.img.get_pixel(px + a, py + b);
                    p[0].max(p[1]).max(p[2]) >= bg_floor
                })
                .count() as u32;
            if br * 100 >= h * 70 {
                x_start = a;
                break;
            }
            x_start = a + 1;
        }
        let std_w = (w * 57 + 31) / 62;
        let ew = (w - x_start).min(std_w);
        if ew * 2 < w {
            return None;
        }
        let mut y_start = 0;
        for b in 0..h / 4 {
            let br = (x_start..x_start + ew)
                .filter(|&a| {
                    let p = self.img.get_pixel(px + a, py + b);
                    p[0].max(p[1]).max(p[2]) >= bg_floor
                })
                .count() as u32;
            if br * 100 >= ew * 70 {
                y_start = b;
                break;
            }
            y_start = b + 1;
        }
        let eh = h.saturating_sub(y_start);
        if eh * 2 < h {
            return None;
        }
        let ink_cap = bg_hi.saturating_sub(45).min(128);
        let mut dark = vec![];
        let mut bright = 0u32;
        for a in x_start..x_start + ew {
            for b in y_start..h {
                let p = self.img.get_pixel(px + a, py + b);
                let hi = p[0].max(p[1]).max(p[2]);
                let lum = ((p[0] as u16 + p[1] as u16 + p[2] as u16) / 3) as u8;
                if hi >= bg_floor {
                    bright += 1;
                }
                if lum < ink_cap {
                    dark.push((a - x_start, b - y_start));
                }
            }
        }
        if bright * 100 < ew * eh * 42 || dark.is_empty() {
            return None;
        }
        let xmin = dark.iter().map(|p| p.0).min()?;
        let ymin = dark.iter().map(|p| p.1).min()?;
        let width = dark.iter().map(|p| p.0).max()? + 1 - xmin;
        let height = dark.iter().map(|p| p.1).max()? + 1 - ymin;
        if height * 100 < h * 50 || width * 10 < ew || height * 100 > h * 96 {
            return None;
        }
        let mut feature = [0f32; 80];
        for (a, b) in dark {
            let col = ((a - xmin + 1) * 8 - 1) / width;
            let row = ((b - ymin + 1) * 10 - 1) / height;
            let size = ((col + 1) * width / 8 - col * width / 8)
                * ((row + 1) * height / 10 - row * height / 10);
            feature[(row * 8 + col) as usize] += 16. / size.max(1) as f32;
        }
        let (best_err, second, best_rank) = match_glyph_rank(&feature, width, std_w);
        let rank = if width * 100 < ew * 27 && best_rank == 11 {
            11
        } else if best_err < 3.3 && second - best_err > 0.4 {
            best_rank
        } else {
            let ocr_rect = [px + x_start, py + y_start, ew, eh];
            let label = self.ocr.line(self.img, ocr_rect);
            match label.as_str() {
                "J" => 11,
                "Q" => 12,
                "K" => 13,
                "A" => 14,
                v => v.parse().unwrap_or(0),
            }
        };
        if !(2..=14).contains(&rank) {
            return None;
        }
        let vote_suit = |rect: Rect| -> ([u32; 4], u32) {
            let [xx, yy, ww, hh] = rect;
            if ww == 0 || hh == 0 || xx + ww > self.img.width() || yy + hh > self.img.height() {
                return ([0; 4], 1);
            }
            let mut votes = [0u32; 4];
            for a in xx..xx + ww {
                for b in yy..yy + hh {
                    let p = self.img.get_pixel(a, b);
                    let (r, g, b) = (p[0] as i32, p[1] as i32, p[2] as i32);
                    if b - r > 24 && b - g > 10 {
                        votes[0] += 1
                    } else if r - g > 30 && r - b > 25 && g < 155 {
                        votes[1] += 1
                    } else if r - b > 42 && g - b > 28 && g > 118 {
                        votes[2] += 1
                    } else if g - r > 14 && g > b && r < 185 {
                        votes[3] += 1
                    }
                }
            }
            (votes, ww * hh)
        };
        let (votes, area) = vote_suit(self.bottom([cx + 40, cy + 76, 72, 78]));
        let mut suit = (0..4).max_by_key(|&i| votes[i])?;
        if votes[suit] * 22 < area || votes[suit] * 2 < votes.iter().sum() {
            // Try the top-left mini suit pip (less affected by center watermark/shimmer/gold tint).
            let (pip, pip_area) = vote_suit(self.bottom([cx + 10, cy + 54, 34, 34]));
            let pip_suit = (0..4).max_by_key(|&i| pip[i])?;
            if pip[pip_suit] * 24 >= pip_area && pip[pip_suit] * 2 >= pip.iter().sum() {
                suit = pip_suit;
            } else if votes[suit] * 45 < area && pip[pip_suit] * 40 < pip_area {
                return None;
            }
        }
        Some(Card {
            rank,
            suit: suit as u8,
            ..Card::default()
        })
    }
}

#[test]
#[ignore = "Set REDVINE_TOOLTIP and REDVINE_OCR_DIR to the tooltip fixture and installed OCR directory"]
fn replay_recorded_tooltip() {
    let img = image::open(std::env::var_os("REDVINE_TOOLTIP").unwrap()).unwrap().to_rgba8();
    let dir = std::path::PathBuf::from(std::env::var_os("REDVINE_OCR_DIR").unwrap());
    let mut ocr = Ocr::open(&dir).unwrap();
    for width in [2560, 1920, 1280] {
        let scaled =
            image::imageops::resize(&img, width, width * 10 / 16, image::imageops::FilterType::Triangle);
        let mut view = View::new(&scaled, &mut ocr);
        for (x, expected) in [(800, (2, 2)), (1400, (0, 0))] {
            let mut card = Card { rank: 12, suit: 1, ..Default::default() };
            view.hover_card_meta(x, 1211, &mut card);
            assert_eq!((card.mark, card.extra), expected, "width {width} x {x}");
        }
    }
}

pub fn numbers(text: &str) -> Vec<u64> {
    text.replace([',', '，'], "")
        .split(|c: char| !c.is_ascii_digit())
        .filter_map(|s| s.parse().ok())
        .collect()
}

pub fn identify(lib: &Library, kind: &str, f: &[u8]) -> Option<&'static str> {
    if let Some(n) = lib.identify(kind, f) {
        return Some(n);
    }
    if f.len() != 96 && f.len() != 288 {
        return None;
    }
    let mut gray_buf = [0u8; 96];
    let gray: &[u8] = if f.len() == 288 {
        for (dst, c) in gray_buf.iter_mut().zip(f.chunks_exact(3)) {
            *dst = ((c[0] as u16 + c[1] as u16 + c[2] as u16) / 3) as u8;
        }
        &gray_buf
    } else {
        f
    };
    let want_seal = kind == "seal";
    let mut best = (f32::MAX, "");
    let mut second = f32::MAX;
    for &(n, is_seal, ref template) in decoded_known() {
        if want_seal != is_seal {
            continue;
        }
        let d = distance(template, gray);
        if d < best.0 {
            if best.1 != n {
                second = best.0
            }
            best = (d, n)
        } else if best.1 != n {
            second = second.min(d)
        }
    }
    (best.0 < 12. && second - best.0 > 3.).then_some(best.1)
}

// Quantized shape descriptors measured from live gameplay frames.
const GLYPHS: [(u8, u32, &str); 13] = [
    (
        11,
        12,
        "000dffff0008ffff0008ffff0008ffff0008ffff0008ffff0008ffff0008ffff000ffff548cc8600",
    ),
    (
        10,
        39,
        "0540ac605f68b0e40f6e60aa0f8f609d0f9f609f0f9f609f0f9f609e0f6f60ac0f6a90d52c72b980",
    ),
    (
        8,
        25,
        "007cc8100df11ce25ff00af82ff91cf30affff3006eeffe48f707ffdef5004ffaf7003fa19ca9a91",
    ),
    (
        7,
        22,
        "dffffffffffffffc644444d4000003c000000c6000005e000001f8000008f200001fd00000cf6000",
    ),
    (
        6,
        25,
        "0029f92004ff50002ef700008ff00000cfc2bfe4ffb007fbffb005ffbfe005ff4ff007fb07cc8db1",
    ),
    (
        5,
        20,
        "07aaaef50cfffff10c0000008a555300edcfffe400008ffe00000fff00002ffc0003fff369cec620",
    ),
    (
        4,
        26,
        "0000029000002eb00000bfb00009dfb000b4bfb00770bfb18fffffff0000bfc00000bfb00000cfd0",
    ),
    (
        3,
        21,
        "2858aa30f5008ff3a0005ff90000aff30026ff8000005ff800000fff00001ffe0000aff526aeda40",
    ),
    (
        14,
        30,
        "0005300000098000000ef000003ff6000099fc0000c1ff100290cf6009cacfc00d000ef18e000df8",
    ),
    (
        13,
        32,
        "8fa005c04f800c104f8066004f81a0004f89a0004f8ff4004f89fa004f81ff404f806fd08fb109ea",
    ),
    (
        12,
        35,
        "02acac201e9006f3af3000faff0000cfff0000cfff0000cfef0000ce9f4000f90dc00ae100689ee4",
    ),
    (
        9,
        24,
        "03afe8105fe01fe1ff800afcff500affef800aff5ffa3aff01530efc00002ff60000cfa0016dc600",
    ),
    (
        2,
        24,
        "7aacf810f300cfc080005ff400005ff50000cfd00007fe10001ee10001dc10161efffff8cffffff2",
    ),
];
const KNOWN:[(&str,&str);7]=[
("特权","854333334468413642212123222236622222222239a32222212235cc3121222232387222422122223123865544445568"),
("孪生之冠","8544333444583121244121232222788622222226687552222125abb94121222699a96222422245532123975443445578"),
("上流阶层","854433344458312222212122222254642222222246642222212235432221222236522222412147732124875443445578"),
("偶合之冠","854333334459312222422123223337852122323473464222214457784321224536653322422222222224876554455678"),
("安可","864333334458412136632123222576675222222644446222212556645121223737737322422456654223875543445568"),
("矫饰","87777777777a86544445567a74445654446a64466676445964555669644954555668b64964456655456a86544444457a"),
("矫饰","bcddccdddddcba8544569bccb5457985457b5569bac9655955788b9a754745699abb744a6458ab96548cc96547b968cc")
];
