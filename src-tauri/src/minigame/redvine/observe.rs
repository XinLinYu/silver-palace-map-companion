use super::{
    memory::{distance, Library},
    rules::*,
    strategy::Offer,
    vision::*,
};

#[derive(Default, Clone, Debug, PartialEq)]
pub struct Board {
    pub seal_text: String,
    pub round: u32,
    pub rounds: u32,
    pub hands: u32,
    pub discards: u32,
    pub money: u32,
    pub remaining: usize,
    pub total: usize,
    pub score: u64,
    pub target: u64,
    pub cards: Vec<Card>,
    pub selected: u32,
    pub level: Option<(usize, u32)>,
    pub contacts: Vec<Contact>,
    pub capacity: usize,
    pub seals: Vec<&'static str>,
    pub seal_capacity: usize,
    pub shop: bool,
    pub unread: u8,
    pub offers: Vec<Offer>,
    pub refresh: u32,
    pub using: Option<usize>,
    pub hover: Option<(usize, String)>,
    pub shop_ocr_mask: u8,
    pub seal_ocr_mask: u8,
    pub seal_menu: bool,
}

impl Board {
    /// Compares semantic board state while ignoring single-character OCR jitter inside
    /// raw detail text (`hover.1` / `seal_text`) once parsed fields match.
    pub fn same_state(&self, other: &Self) -> bool {
        self.round == other.round
            && self.rounds == other.rounds
            && self.hands == other.hands
            && self.discards == other.discards
            && self.money == other.money
            && self.remaining == other.remaining
            && self.total == other.total
            && self.score == other.score
            && self.target == other.target
            && self.cards == other.cards
            && self.selected == other.selected
            && self.level == other.level
            && self.contacts == other.contacts
            && self.capacity == other.capacity
            && self.seals == other.seals
            && self.seal_capacity == other.seal_capacity
            && self.shop == other.shop
            && self.unread == other.unread
            && self.offers == other.offers
            && self.refresh == other.refresh
            && self.using == other.using
            && self.hover.as_ref().map(|(i, _)| *i) == other.hover.as_ref().map(|(i, _)| *i)
    }
}

fn trim_bright_x(img: &image::RgbaImage, [x, y, w, h]: Rect) -> Rect {
    if w < 8 || h < 6 || x + w > img.width() || y + h > img.height() {
        return [x, y, w, h];
    }
    let mut lo = None;
    let mut hi = 0u32;
    for dx in 0..w {
        let mut bright = false;
        for dy in 0..h {
            let p = img.get_pixel(x + dx, y + dy);
            if p[0].max(p[1]).max(p[2]) > 105 {
                bright = true;
                break;
            }
        }
        if bright {
            lo.get_or_insert(dx);
            hi = dx;
        }
    }
    let Some(left) = lo else {
        return [x, y, w, h];
    };
    let pad = (h / 3).max(4);
    let nx = x + left.saturating_sub(pad);
    let right = (x + hi + 1 + pad).min(x + w);
    let nw = right.saturating_sub(nx).max(10).min(w);
    [nx, y, nw, h]
}

#[derive(Default, Clone)]
pub struct Layout {
    pub cards: Vec<Rect>,
    pub contacts: Vec<Rect>,
    pub seals: Vec<Rect>,
    pub buys: Vec<Rect>,
    pub icons: Vec<Vec<u8>>,
    pub wax: Vec<Vec<u8>>,
    pub goods: Vec<(Vec<u8>, String)>,
}

fn pair(s: &str) -> Option<(usize, usize)> {
    let n = numbers(s);
    if n.len() != 2 || !s.contains(['/', '／']) || n[0] > n[1] || n[1] > 999 {
        return None;
    }
    Some((n[0] as usize, n[1] as usize))
}
fn num(s: &str) -> Option<u64> {
    numbers(s).first().copied()
}

pub(super) fn contact_center_y(slot: usize, count: usize, shop: bool) -> u32 {
    // The six-contact roster fits into a 436px strip, including both end slots.
    let y = match count {
        6 => 214 + (2 * slot as u32 + 1) * 436 / 12,
        0..=5 => 250 + slot as u32 * 85,
        _ => 250 + slot as u32 * (510 / count as u32).clamp(60, 85),
    };
    y + if shop { 200 } else { 0 }
}

fn crown_from_detail(text: &str) -> Option<&'static str> {
    let text = normalize_zh(text);
    [
        ("羽毛花色传闻", "长风之冠"),
        ("蔷薇花色传闻", "血蔷之冠"),
        ("雪花花色传闻", "霜雪之冠"),
        ("月牙花色传闻", "金月之冠"),
    ]
    .into_iter()
    .find_map(|(phrase, name)| text.starts_with(phrase).then_some(name))
}

#[test]
fn contact_rows_and_clipped_fated_descriptions() {
    for (slot, y) in [250, 323, 395, 468, 541, 613].into_iter().enumerate() {
        assert_eq!(contact_center_y(slot, 6, false), y);
        assert_eq!(contact_center_y(slot, 6, true), y + 200);
    }
    assert_eq!(contact_center_y(2, 4, false), 420);
    assert_eq!(contact_center_y(4, 5, true), 790);
    for text in ["羽毛花色传闻计", "羽毛花色传闻i", "羽毛花色傳聞計分時+3可信度"] {
        assert_eq!(crown_from_detail(text), Some("长风之冠"));
    }
    for text in ["花色传闻计分时", "将最多3张选定传闻转换为羽毛花色", "2出售", ""] {
        assert_eq!(crown_from_detail(text), None);
    }
}

pub(super) fn edition(s: &str) -> u8 {
    let norm = normalize_zh(s);
    let s = norm.as_str();
    if let Some(i) = (1..EXTRAS.len()).find(|&i| s.contains(EXTRAS[i])) {
        return i as u8;
    }
    // Rainbow/glowing edition names (especially 狂热/愉悦) can drop their first glyph in OCR;
    // require the colon prefix (：/:) before effect text so growing-contact counters like
    // 当前传闻+50 / 当前可信度+10 / 当前可信度×1.5 never falsely trigger an edition.
    if s.contains("知情者上限+") {
        4
    } else if [
        "：可信度×1.5",
        ":可信度×1.5",
        "：可信度x1.5",
        ":可信度x1.5",
        "：可信度X1.5",
        ":可信度X1.5",
    ]
    .iter()
    .any(|k| s.contains(k))
    {
        3
    } else if s.contains("：可信度+10") || s.contains(":可信度+10") {
        2
    } else if s.contains("：传闻+50") || s.contains(":传闻+50") {
        1
    } else if s.contains("无法出售") || s.contains("无法被出售") || s.contains("无法卖出") {
        5
    } else {
        0
    }
}

fn read_money(view: &mut View<'_>, rect: Rect) -> Option<u32> {
    let r = view.rect(rect);
    let [x, y, w, h] = r;
    if w < 4 || h < 4 || x + w > view.img.width() || y + h > view.img.height() {
        return None;
    }
    // During purchase/payout animations, a red "-N" or colored "+N" replaces the white clue digits.
    let mut white = 0u32;
    let mut tinted = 0u32;
    for py in y..y + h {
        for px in x..x + w {
            let p = view.img.get_pixel(px, py);
            let (pr, pg, pb) = (p[0] as i32, p[1] as i32, p[2] as i32);
            if pr.min(pg).min(pb) > 155 {
                white += 1;
            } else if pr - pg > 45 && pr - pb > 45 && pr > 120 {
                tinted += 1;
            }
        }
    }
    let s = view.scale();
    let min_white = ((8.0 * s * s).round() as u32).max(3);
    if white < min_white || tinted > white * 2 {
        return None;
    }
    let text = view.ocr.line(view.img, r);
    if text.contains(['-', '−', '—', '+']) {
        return None;
    }
    num(&text)?.try_into().ok()
}

fn from_description(text: &str) -> Option<&'static str> {
    let norm = normalize_zh(text);
    let text = norm.as_str();
    if let Some(k) = TYPES
        .iter()
        .position(|&n| text.contains(&format!("提升{n}等级")))
    {
        return Some(SODAS[k]);
    }
    if text.contains("选定") {
        return seal_from_text(text);
    }
    None
}

fn seal_from_text(text: &str) -> Option<&'static str> {
    let norm = normalize_zh(text);
    let text = norm.as_str();
    for (i, &name) in MARKS.iter().enumerate().skip(1) {
        if text.contains(name) {
            return Some(
                [
                    "", "升格", "赋权", "炼金", "献礼", "熄迹", "枷锁", "机遇", "嬗变",
                ][i],
            );
        }
    }
    [
        ("恐惧", "威慑"),
        ("狡猾", "矫饰"),
        ("愉悦", "取悦"),
        ("复制", "裂变"),
        ("摧毁", "衰变"),
        ("雪花", "结晶"),
        ("蔷薇", "生息"),
        ("月牙", "趋光"),
        ("羽毛", "振翅"),
        ("翻倍", "溢流"),
    ]
    .into_iter()
    .find(|(s, _)| text.contains(s))
    .map(|(_, n)| n)
}

fn has_round_kw(text: &str) -> bool {
    let norm = normalize_zh(text);
    norm.contains("回合") || text.to_ascii_lowercase().contains("round")
}

fn has_shop_kw(text: &str) -> bool {
    let norm = normalize_zh(text);
    let lower = text.to_ascii_lowercase();
    norm.contains("桌边服务") || lower.contains("table") || lower.contains("service") || lower.contains("shop")
}

pub(super) fn has_next_round_kw(text: &str) -> bool {
    let norm = normalize_zh(text);
    let lower = text.to_ascii_lowercase();
    norm.contains("下一回合") || lower.contains("next round")
}

pub(super) fn has_contact_header_kw(text: &str) -> bool {
    let norm = normalize_zh(text);
    let lower = text.to_ascii_lowercase();
    norm.contains("知情者") || lower.contains("informant") || lower.contains("contact")
}

pub(super) fn has_sell_kw(text: &str) -> bool {
    let norm = normalize_zh(text);
    norm.contains("出售") || text.to_ascii_lowercase().contains("sell")
}

pub(super) fn has_use_kw(text: &str) -> bool {
    let norm = normalize_zh(text);
    norm.contains("使用") || text.to_ascii_lowercase().contains("use")
}

fn has_buy_kw(text: &str) -> bool {
    let norm = normalize_zh(text);
    norm.contains("购") || text.to_ascii_lowercase().contains("buy")
}

fn has_cancel_kw(text: &str) -> bool {
    let norm = normalize_zh(text);
    norm.contains("取消") || text.to_ascii_lowercase().contains("cancel")
}

impl View<'_> {
    pub fn observe(
        &mut self,
        lib: &Library,
        previous: &Board,
        prev_ui: &Layout,
    ) -> Option<(Board, Layout)> {
        self.score_pending = false;
        if self.viewport[2] < 640 || self.viewport[3] < 360 {
            return None;
        }
        let mut b = Board::default();
        let mut ui = Layout::default();
        let round = self.line([2170, 88, 186, 50]);
        let seal_menu;
        let inventory =
            if let Some((r, total)) = pair(&round).filter(|_| has_round_kw(&round)) {
                b.round = r as u32;
                b.rounds = total as u32;
                b.target = num(&self.line([2320, 190, 210, 33])).filter(|&n| n > 0)?;
                let minimum = if !previous.shop && previous.round == b.round && previous.target == b.target {
                    previous.score
                } else {
                    0
                };
                let Some(score) = self.player_score(minimum) else {
                    self.score_pending = true;
                    return None;
                };
                b.score = score;
                if b.score >= b.target {
                    return None;
                }
                b.hands = num(&self.line([1543, 1050, 179, 56]))? as u32;
                b.discards = num(&self.line([828, 1050, 190, 56]))? as u32;
                if !(1..=20).contains(&b.hands) || b.discards > 40 {
                    return None;
                }
                b.money = read_money(self, [480, 55, 101, 45])
                    .or_else(|| read_money(self, [494, 55, 77, 45]))?;
                let (count, cap) = pair(&self.line([1230, 1483, 100, 33]))?;
                if count == 0 || cap > 16 {
                    return None;
                }
                (b.remaining, b.total) = pair(&self.line([2030, 1496, 220, 43]))?;
                (b.cards, ui.cards, b.selected) = self.cards(count, false)?;
                if b.selected.count_ones() > 5 || b.money > 999999 {
                    return None;
                }
                if b.selected != 0 {
                    let preview = normalize_zh(&self.line([1150, 116, 250, 56]));
                    if let Some(kind) = TYPES.iter().position(|&n| preview.contains(n)) {
                        b.level = num(&preview)
                            .filter(|v| *v > 0 && *v < 10000)
                            .map(|l| (kind, l as u32));
                    }
                }
                let counts = self.line([340, 166, 192, 46]);
                let wax = self.ocr.line(self.img, self.top([2034, 436, 226, 46]));
                let wax_pair = pair(&wax);
                seal_menu = has_sell_kw(&wax)
                    || (wax_pair.is_none()
                        && !previous.seals.is_empty()
                        && has_sell_kw(
                            &self.ocr.line(self.img, self.top([1990, 436, 310, 52])),
                        ));
                let seals = wax_pair.or_else(|| {
                    (seal_menu && !previous.seals.is_empty())
                        .then_some((previous.seals.len(), previous.seal_capacity))
                })?;
                (pair(&counts)?, seals)
            } else if {
                // When Contact #0's detail popup is open in the shop, its red "N | 出售" pill
                // overlaps the bottom of the "桌边服务" header. Fall back to a tightened top slice
                // and unobstructed shop-unique landmarks ("下一回合" + mid-anchored "知情者 X/Y").
                let title = self.ocr.line(self.img, self.mid([550, 369, 260, 78]));
                has_shop_kw(&title)
                    || has_shop_kw(&self.ocr.line(self.img, self.mid([550, 369, 260, 54])))
                    || (has_next_round_kw(&self.line([1430, 1415, 345, 69])) && {
                        let hdr = self.ocr.line(self.img, self.mid([340, 366, 192, 45]));
                        has_contact_header_kw(&hdr) && pair(&hdr).is_some()
                    })
            } {
                b.shop = true;
                b.round = previous.round;
                b.rounds = previous.rounds;
                b.money = read_money(self, [450, 61, 91, 45])?;
                if b.money > 999999 {
                    return None;
                }
                b.refresh = num(&self.line([775, 1415, 226, 75]))
                    .filter(|v| *v <= 999)
                    .unwrap_or(0) as u32;
                let counts = self.ocr.line(self.img, self.mid([340, 366, 192, 45]));
                let wax = self.ocr.line(self.img, self.mid([2020, 632, 238, 47]));
                let wax_pair = pair(&wax);
                seal_menu = has_sell_kw(&wax)
                    || (wax_pair.is_none()
                        && !previous.seals.is_empty()
                        && has_sell_kw(
                            &self.ocr.line(self.img, self.mid([1990, 630, 310, 54])),
                        ));
                let seals = wax_pair.or_else(|| {
                    (seal_menu && !previous.seals.is_empty())
                        .then_some((previous.seals.len(), previous.seal_capacity))
                })?;
                for slot in 0..4 {
                    let x = (slot % 2) as u32 * 724;
                    let y = (slot / 2) as u32 * 301;
                    let button = self.mid([1032 + x, 686 + y, 215, 55]);
                    ui.buys.push(button);
                    let label = self
                        .ocr
                        .line(self.img, self.mid([789 + x, 467 + y, 285, 49]));
                    let price = self.ocr.line(self.img, button);
                    let icon = self.feature(self.mid([638 + x, 524 + y, 96, 116]));
                    let mut detail = String::new();
                    let mut name = named(&label);
                    if name.is_none() && has_buy_kw(&price) {
                        let tight = self.mid([798 + x, 471 + y, 172, 42]);
                        name = named(&self.ocr.line(self.img, tight));
                    }
                    if has_buy_kw(&price) || name.is_some() || num(&price).is_some() {
                        // Detect actual bright text rows across the full description + edition block
                        // so wrapped lines and paragraph-spaced edition lines (恐惧/狡猾/愉悦/狂热/宿命)
                        // are read cleanly without slicing adjacent lines.
                        let [tx, ty, tw, th] = self.mid([795 + x, 512 + (slot / 2) as u32 * 296, 455, 165]);
                        if tw > 10
                            && th > 10
                            && tx + tw <= self.img.width()
                            && ty + th <= self.img.height()
                        {
                            let min_bright = (tw / 60).max(4);
                            let mut spans: Vec<(u32, u32)> = Vec::new();
                            let mut row_start = None;
                            for py in ty..ty + th {
                                let bright = (tx..tx + tw)
                                    .filter(|&px| {
                                        let p = self.img.get_pixel(px, py);
                                        p[0].max(p[1]).max(p[2]) > 140
                                    })
                                    .count() as u32;
                                if bright >= min_bright {
                                    row_start.get_or_insert(py);
                                } else if let Some(s) = row_start.take() {
                                    spans.push((s, py));
                                }
                            }
                            if let Some(s) = row_start {
                                spans.push((s, ty + th));
                            }
                            let gap_merge = (th / 45).max(2);
                            let mut merged: Vec<(u32, u32)> = Vec::new();
                            for (s, e) in spans {
                                if let Some(last) = merged.last_mut() {
                                    if s <= last.1 + gap_merge {
                                        last.1 = e;
                                        continue;
                                    }
                                }
                                merged.push((s, e));
                            }
                            let min_h = (th / 18).max(6);
                            let max_h = (th / 4).max(32);
                            let rows: Vec<_> = merged
                                .into_iter()
                                .filter(|&(s, e)| e - s >= min_h && e - s <= max_h)
                                .take(6)
                                .collect();
                            for (idx, &(r0, r1)) in rows.iter().enumerate() {
                                let pad = ((r1 - r0) / 3).max(2);
                                let lo = if idx > 0 {
                                    (rows[idx - 1].1 + r0) / 2
                                } else {
                                    ty
                                };
                                let hi = if idx + 1 < rows.len() {
                                    (r1 + rows[idx + 1].0) / 2
                                } else {
                                    ty + th
                                };
                                let top = r0.saturating_sub(pad).max(lo);
                                let bot = (r1 + pad).min(hi);
                                if bot > top + 4 {
                                    // Trim trailing/leading translucent background on short lines (e.g. 弃牌次数+1)
                                    let mut min_x = tw;
                                    let mut max_x = 0u32;
                                    for py in r0..r1 {
                                        for px in 0..tw {
                                            let p = self.img.get_pixel(tx + px, py);
                                            if p[0].max(p[1]).max(p[2]) > 140 {
                                                if px < min_x {
                                                    min_x = px;
                                                }
                                                if px > max_x {
                                                    max_x = px;
                                                }
                                            }
                                        }
                                    }
                                    let hpad = ((r1 - r0) / 2).max(6);
                                    let (crop_x, crop_w) = if max_x >= min_x {
                                        let lx = min_x.saturating_sub(hpad);
                                        let rx = (max_x + 1 + hpad).min(tw);
                                        (tx + lx, (rx - lx).max(12).min(tw - lx))
                                    } else {
                                        (tx, tw)
                                    };
                                    let text = self.ocr.line(self.img, [crop_x, top, crop_w, bot - top]);
                                    if !text.is_empty() {
                                        detail.push_str(&text);
                                    }
                                }
                            }
                        }
                        let description = from_description(&detail);
                        let ocr_name = name.or(description);
                        let resolved = ocr_name
                            .or_else(|| lib.identify("shop", &icon))
                            .or_else(|| {
                                previous
                                    .offers
                                    .iter()
                                    .find(|o| {
                                        o.slot == slot
                                            && prev_ui.goods.get(slot).is_some_and(
                                                |(old, _)| distance(old, &icon) < 10.,
                                            )
                                    })
                                    .map(|o| o.name)
                            });
                        let cost = num(&price).or_else(|| {
                            let r = self.mid([1096 + x, 694 + y, 48, 43]);
                            num(&self.ocr.line(self.img, r))
                        });
                        if let (Some(name), Some(price)) = (resolved, cost.filter(|v| *v <= 999)) {
                            if description.is_some_and(|id| id != name && SODAS.contains(&id)) {
                                b.unread |= 1 << slot;
                            } else {
                                if ocr_name.is_some() {
                                    b.shop_ocr_mask |= 1 << slot;
                                }
                                b.offers.push(Offer {
                                    name,
                                    price: price as u32,
                                    slot,
                                    extra: if CONTACTS.contains(&name) {
                                        edition(&detail)
                                    } else {
                                        0
                                    },
                                });
                            }
                        } else {
                            b.unread |= 1 << slot;
                        }
                    }
                    ui.goods.push((icon, detail));
                }
                if b.offers.is_empty()
                    && b.unread == 0
                    && !has_round_kw(&self.line([1430, 1415, 345, 69]))
                {
                    return None;
                }
                (pair(&counts)?, seals)
            } else {
                if previous.shop || previous.seals.is_empty() || previous.cards.is_empty() {
                    return None;
                }
                let text = self.line([740, 1430, 385, 90]);
                if !has_cancel_kw(&text) {
                    return None;
                }
                let (cards, rects, selected) = self.cards(previous.cards.len(), true)?;
                b = previous.clone();
                ui = prev_ui.clone();
                b.cards = cards;
                b.selected = selected;
                b.level = None;
                b.hover = None;
                b.seal_menu = false;
                b.shop_ocr_mask = 0;
                b.seal_ocr_mask = 0;
                ui.cards = rects;
                let detail = self.line([895, 955, 765, 60]);
                let effect = self.line([895, 1010, 765, 50]);
                let info = format!("{detail}{effect}");
                let text_name = seal_from_text(&info);
                b.using = if b.seals.len() == 1 {
                    Some(0)
                } else {
                    let by_text = text_name.and_then(|tn| {
                        b.seals
                            .iter()
                            .position(|&s| s == tn)
                            .or_else(|| b.seals.iter().position(|s| s.is_empty()))
                    });
                    by_text.or_else(|| {
                        let f = self.feature(self.mid([2090, 546, 105, 117]));
                        let id = identify(lib, "seal", &f);
                        b.seals.iter().position(|&s| Some(s) == id)
                    })
                };
                let slot = b.using?;
                if let Some(name) = text_name {
                    b.seals[slot] = name;
                    b.seal_ocr_mask |= 1 << slot;
                }
                b.seal_text = info;
                return Some((b, ui));
            };
        let ((nc, cap), (ns, sc)) = inventory;
        if cap > 16 || sc > 6 || cap == 0 {
            return None;
        }
        b.capacity = cap;
        b.seal_capacity = sc;
        b.seal_menu = seal_menu;
        let new_run = (!b.shop && previous.round > 0 && b.round < previous.round)
            || (!b.shop && b.round == 1 && previous.shop);
        let prev_nc = if new_run { 0 } else { previous.contacts.len() };
        let refreshed_shop = b.shop && previous.refresh > 0 && b.refresh > previous.refresh;
        let contact_offer_gone = !refreshed_shop
            && b.shop
            && b.money != previous.money
            && previous.offers.iter().any(|o| {
                CONTACTS.contains(&o.name)
                    && !b.offers.iter().any(|p| p.slot == o.slot && p.name == o.name)
            });
        let same_contact_roster = prev_nc == nc && prev_nc > 0 && !contact_offer_gone;
        let bought_one_contact = b.shop && prev_nc > 0 && nc == prev_nc + 1;
        for i in 0..nc {
            let y = contact_center_y(i, nc, b.shop);
            let area = |v: &View<'_>, r| if b.shop { v.mid(r) } else { v.top(r) };
            let rim = self.feature(area(self, [331, y - 26, 12, 52]));
            let rim_red = !rim.is_empty()
                && rim
                    .chunks_exact(3)
                    .filter(|c| c[0] > c[1].saturating_add(35) && c[0] > c[2].saturating_add(35))
                    .count()
                    * 3
                    >= rim.len() / 3;
            let hover = !rim.is_empty()
                && !rim_red
                && rim.iter().map(|&x| x as usize).sum::<usize>() > rim.len() * 48;
            let mut f = self.feature(area(self, [408, y - 27, 88, 54]));
            let mut name: Option<&'static str> = None;
            let mut c = Contact::default();
            if hover {
                // Verify an actual detail popup is open (出售 button or rarity badge), so
                // unclicked hover highlights or red "已满" overlays never misread shop slot 0.
                let sell = self.ocr.line(self.img, area(self, [547, y - 27, 195, 58]));
                let popup_open = has_sell_kw(&sell)
                    || {
                        let rar_rect = trim_bright_x(self.img, area(self, [620, y + 76, 165, 34]));
                        let rar = normalize_zh(&self.ocr.line(self.img, rar_rect));
                        ["普通", "罕见", "稀有", "传说"]
                            .iter()
                            .any(|r| rar.contains(r))
                    };
                let mut detail_y = y + 114;
                if !popup_open {
                    // Fated contacts have no sell row, so the title and description move up.
                    let width = if b.shop { 238 } else { 320 };
                    let title = trim_bright_x(self.img, area(self, [548, y - 9, width, 48]));
                    let label = normalize_zh(&self.ocr.line(self.img, title));
                    let narrow = trim_bright_x(self.img, area(self, [620, y + 101, 165, 34]));
                    name = CONTACTS.iter().copied().find(|&n| label.contains(n))
                        .or_else(|| crown_from_detail(&self.ocr.line(self.img, narrow)))
                        .or_else(|| {
                            let line = self.ocr.line(self.img, area(self, [544, y + 96, width, 41]));
                            crown_from_detail(&line)
                        });
                    if name.is_some() {
                        detail_y = y + 96;
                    }
                }
                if popup_open {
                    let tight_label = trim_bright_x(self.img, area(self, [548, y + 37, 290, 47]));
                    let label = normalize_zh(&self.ocr.line(self.img, tight_label));
                    name = CONTACTS.iter().copied().find(|&n| label.contains(n));
                    if name.is_none() {
                        let wide_w = if b.shop { 244 } else { 340 };
                        let wide = normalize_zh(&self.ocr.line(self.img, area(self, [548, y + 37, wide_w, 47])));
                        name = CONTACTS.iter().copied().find(|&n| wide.contains(n));
                    }
                }
                if popup_open || name.is_some() {
                    // In the shop, clip detail lines before x=789 so adjacent shop slot text
                    // (e.g. another item's name or edition) never leaks into the contact popup.
                    let line_w = if b.shop { 244 } else { 320 };
                    let mut lines = vec![];
                    let mut empty_run = 0u8;
                    for dy in [0, 35, 70, 105, 140, 175] {
                        let l = self.ocr.line(self.img, area(self, [544, detail_y + dy, line_w, 41]));
                        if l.is_empty() {
                            if !lines.is_empty() {
                                empty_run += 1;
                                if empty_run >= 2 {
                                    break;
                                }
                            }
                        } else {
                            empty_run = 0;
                            lines.push(l);
                        }
                    }
                    let txt = lines.join(" ");
                    name = name.or_else(|| crown_from_detail(&txt));
                    if let Some(old) = prev_ui.icons.get(i) {
                        if !new_run
                            && previous.contacts.len() == nc
                            && !old.is_empty()
                            && (distance(old, &f) < 22.0
                                || previous.contacts.get(i).is_some_and(|j| {
                                    name.is_none() || j.name.is_empty() || Some(j.name) == name
                                }))
                        {
                            f = old.clone();
                            name = name.or_else(|| previous.contacts.get(i).map(|j| j.name));
                        }
                    }
                    if let Some(resolved) = name.filter(|s| !s.is_empty()) {
                        c.extra = edition(&txt);
                        if !popup_open && c.extra == 0 && !b.shop {
                            c.extra = 5;
                        }
                        if let Some(g_val) = parse_growth(resolved, &txt) {
                            c.growth = g_val;
                        }
                        if has_sell_kw(&sell) {
                            c.sell = num(&sell).filter(|&v| v <= 99).unwrap_or(0) as u32;
                        }
                        b.hover = Some((i, txt));
                    }
                }
            }
            if name.is_none_or(|s| s.is_empty()) {
                // Priority A: keep a previously confirmed contact in the same slot unless another
                // slot's icon is a much closer match (indicating a drag-reorder).
                if (same_contact_roster || (bought_one_contact && i < prev_nc))
                    && previous.contacts.get(i).is_some_and(|j| !j.name.is_empty())
                {
                    if let Some(old_icon) = prev_ui.icons.get(i).filter(|v| !v.is_empty()) {
                        let d_same = distance(old_icon, &f);
                        let moved_here = prev_ui
                            .icons
                            .iter()
                            .enumerate()
                            .filter(|&(j, p)| {
                                j != i
                                    && !p.is_empty()
                                    && previous
                                        .contacts
                                        .get(j)
                                        .is_some_and(|pc| !pc.name.is_empty())
                            })
                            .map(|(_, p)| distance(p, &f))
                            .fold(f32::MAX, f32::min);
                        if d_same < 18.0 && moved_here + 4.0 >= d_same {
                            name = Some(previous.contacts[i].name);
                            if matches!(previous.contacts[i].extra, 1..=4) {
                                f = old_icon.clone();
                            }
                        }
                    }
                }
            }
            if name.is_none_or(|s| s.is_empty()) && !new_run && !(bought_one_contact && i >= prev_nc)
            {
                // Priority B: match against prior-frame roster icons (handles drag-reorder & sell shifts).
                let mut best = (f32::MAX, "");
                let mut second = f32::MAX;
                for (j, p) in prev_ui.icons.iter().enumerate() {
                    let Some(prev_name) = previous
                        .contacts
                        .get(j)
                        .map(|pc| pc.name)
                        .filter(|s| !s.is_empty())
                    else {
                        continue;
                    };
                    let d = distance(p, &f);
                    if d < best.0 {
                        if prev_name != best.1 {
                            second = best.0;
                        }
                        best = (d, prev_name);
                    } else if prev_name != best.1 {
                        second = second.min(d);
                    }
                }
                if best.0 < 14.0 && second - best.0 > 3.5 {
                    name = Some(best.1);
                }
            }
            if name.is_none_or(|s| s.is_empty()) {
                // Priority C: fall back to global pattern library only when prior continuity did not resolve.
                name = identify(lib, "contact", &f);
            }
            c.name = name.unwrap_or("");
            if let Some(old) = (!new_run && !c.name.is_empty())
                .then(|| {
                    previous
                        .contacts
                        .get(i)
                        .filter(|j| j.name == c.name)
                        .or_else(|| previous.contacts.iter().find(|j| j.name == c.name))
                })
                .flatten()
            {
                if c.extra == 0 {
                    c.extra = old.extra
                }
                if c.sell == 0 && c.extra != 5 {
                    c.sell = old.sell
                }
                if b.hover
                    .as_ref()
                    .and_then(|(s, txt)| (*s == i).then(|| parse_growth(c.name, txt)).flatten())
                    .is_none()
                {
                    c.growth = old.growth;
                }
                c.needs_sync = old.needs_sync
                    && !b.hover.as_ref().is_some_and(|(s, _)| *s == i);
            }
            ui.icons.push(f);
            ui.contacts.push(area(self, [337, y - 40, 192, 80]));
            b.contacts.push(c);
        }
        if b.shop
            && b.hover.is_some()
            && previous.shop
            && b.money == previous.money
            && b.refresh == previous.refresh
        {
            // A contact detail popup in the shop physically overlaps left-column shop slots (0 & 2),
            // which can drop those offers or truncate their edition/growth text. Preserve the clean
            // pre-hover offers and goods metadata from `previous` while hovering.
            for slot in [0usize, 2usize] {
                if let Some(&prev_offer) = previous.offers.iter().find(|o| o.slot == slot) {
                    b.unread &= !(1 << slot);
                    b.shop_ocr_mask &= !(1 << slot);
                    b.offers.retain(|o| o.slot != slot);
                    b.offers.push(prev_offer);
                    if let Some(prev_good) = prev_ui.goods.get(slot) {
                        if let Some(dst) = ui.goods.get_mut(slot) {
                            *dst = prev_good.clone();
                        }
                    }
                }
            }
            b.offers.sort_by_key(|o| o.slot);
        }
        if nc > 0
            && ui
                .icons
                .iter()
                .all(|f| f.iter().copied().max().unwrap_or(0) < 48)
        {
            return None;
        }
        dedup_contacts(&mut b, previous);
        reconcile_shimmer_contacts(&mut b, &mut ui, previous, prev_ui);
        let prev_ns = if new_run { 0 } else { previous.seals.len() };
        let same_seal_roster = prev_ns == ns && prev_ns > 0;
        let bought_one_seal = b.shop && prev_ns > 0 && ns == prev_ns + 1;
        let active_seal_slot: Option<usize> = if ns <= 1 {
            (ns == 1).then_some(0)
        } else {
            let y_base = 350 + if b.shop { 200 } else { 0 };
            let area_s = |r| if b.shop { self.mid(r) } else { self.top(r) };
            let mut chosen: Option<usize> = None;
            if seal_menu {
                // Locate the red "出售" pill horizontal centroid to tell which seal slot is open.
                let sell_y = if b.shop { 630 } else { 436 };
                let [rx, ry, rw, rh] = area_s([1960, sell_y, 380, 56]);
                if rw > 8 && rh > 8 && rx + rw <= self.img.width() && ry + rh <= self.img.height()
                {
                    let (mut sum_x, mut cnt) = (0f64, 0u64);
                    for py in ry..ry + rh {
                        for px in rx..rx + rw {
                            let p = self.img.get_pixel(px, py);
                            let (pr, pg, pb) = (p[0] as i32, p[1] as i32, p[2] as i32);
                            if pr > 105 && pr - pg > 30 && pr - pb > 30 {
                                sum_x += (px - rx) as f64;
                                cnt += 1;
                            }
                        }
                    }
                    let s = self.scale().max(0.1) as f64;
                    let min_red = ((24.0 * s * s).round() as u64).max(8);
                    if cnt >= min_red {
                        let cx_2560 = 1960.0 + (sum_x / cnt as f64) / s;
                        let mut dists: Vec<(f64, usize)> = (0..ns)
                            .map(|idx| {
                                let sx = (2146 + (2 * idx as i32 + 1 - ns as i32) * 52) as f64;
                                ((cx_2560 - sx).abs(), idx)
                            })
                            .collect();
                        dists.sort_by(|a, b| a.0.total_cmp(&b.0));
                        if dists.len() >= 2 && dists[1].0 - dists[0].0 >= 18.0 {
                            chosen = Some(dists[0].1);
                        }
                    }
                }
            }
            if chosen.is_none() {
                // Tie-breaker (handles tray-centered pills and pure hover): pick the seal slot
                // whose top/left frame rim is distinctly highlighted.
                let mut rims: Vec<(f32, usize)> = (0..ns)
                    .map(|idx| {
                        let sx = (2146 + (2 * idx as i32 + 1 - ns as i32) * 52) as u32;
                        let top_rim = self.feature(area_s([sx.saturating_sub(49), y_base - 75, 98, 16]));
                        let mean = if top_rim.is_empty() {
                            0.0
                        } else {
                            top_rim.iter().map(|&v| v as f32).sum::<f32>() / top_rim.len() as f32
                        };
                        (mean, idx)
                    })
                    .collect();
                rims.sort_by(|a, b| b.0.total_cmp(&a.0));
                if rims.len() >= 2 && rims[0].0 > 55.0 && rims[0].0 - rims[1].0 >= 14.0 {
                    chosen = Some(rims[0].1);
                }
            }
            if chosen.is_none() && seal_menu && previous.seals.len() == ns {
                let unknowns: Vec<usize> = (0..ns)
                    .filter(|&idx| previous.seals[idx].is_empty())
                    .collect();
                if unknowns.len() == 1 {
                    chosen = Some(unknowns[0]);
                }
            }
            chosen
        };
        for i in 0..ns {
            let x = 2146 + (2 * i as i32 + 1 - ns as i32) * 52;
            let y = 350 + if b.shop { 200 } else { 0 };
            let area = |v: &View<'_>, r| if b.shop { v.mid(r) } else { v.top(r) };
            let mut f = self.feature(area(self, [(x - 46) as u32, y - 53, 90, 104]));
            let mut name: Option<&'static str> = None;
            if (same_seal_roster || (bought_one_seal && i < prev_ns))
                && previous.seals.get(i).is_some_and(|s| !s.is_empty())
            {
                if let Some(old_wax) = prev_ui.wax.get(i).filter(|v| !v.is_empty()) {
                    if distance(old_wax, &f) < 16.0 {
                        name = Some(previous.seals[i]);
                    }
                }
            }
            if name.is_none_or(|s| s.is_empty()) && !new_run && !(bought_one_seal && i >= prev_ns) {
                name = prev_ui
                    .wax
                    .iter()
                    .position(|p| distance(p, &f) < 13.)
                    .and_then(|k| previous.seals.get(k).copied())
                    .filter(|s| !s.is_empty());
            }
            if name.is_none_or(|s| s.is_empty()) {
                name = identify(lib, "seal", &f);
            }
            if seal_menu && previous.seals.len() == ns {
                if !previous.seals[i].is_empty() {
                    name = Some(previous.seals[i]);
                }
                if let Some(icon) = prev_ui.wax.get(i) {
                    f = icon.clone()
                }
            }
            if name.is_none_or(|s| s.is_empty()) && active_seal_slot == Some(i) {
                let label = normalize_zh(
                    &self
                        .ocr
                        .line(self.img, area(self, [(x - 270) as u32, y + 111, 366, 48])),
                );
                let left = normalize_zh(
                    &self
                        .ocr
                        .line(self.img, area(self, [(x - 485) as u32, y + 103, 378, 52])),
                );
                let popup = if seal_menu {
                    normalize_zh(&self.ocr.line(self.img, area(self, [1680, y + 125, 320, 62])))
                } else {
                    String::new()
                };
                name = SEALS
                    .iter()
                    .copied()
                    .find(|&s| label.contains(s) || left.contains(s) || popup.contains(s));
                if name.is_some() {
                    b.seal_ocr_mask |= 1 << i;
                }
            }
            b.seals.push(name.unwrap_or(""));
            ui.seals
                .push(area(self, [(x - 49) as u32, y - 74, 98, 148]));
            ui.wax.push(f);
        }
        if !seal_menu
            && ns > 0
            && ui
                .wax
                .iter()
                .all(|f| f.iter().copied().max().unwrap_or(0) < 48)
        {
            return None;
        }
        reconcile_seals(&mut b, &mut ui, previous, prev_ui);
        Some((b, ui))
    }
}

/// Resolves accidental duplicate contact matches (e.g. two similarly shaped crowns) by
/// keeping the slot confirmed by popup or prior position and clearing the duplicate so
/// `reconcile_shimmer_contacts` can recover the true contact instead of dropping the frame.
pub(super) fn dedup_contacts(b: &mut Board, previous: &Board) {
    if b.contacts.len() != previous.contacts.len() {
        return;
    }
    let hover_slot = b.hover.as_ref().map(|(s, _)| *s);
    for i in 0..b.contacts.len() {
        let name = b.contacts[i].name;
        if name.is_empty() {
            continue;
        }
        let allowed = previous
            .contacts
            .iter()
            .filter(|p| p.name == name)
            .count()
            .max(1);
        let slots: Vec<usize> = (0..b.contacts.len())
            .filter(|&k| b.contacts[k].name == name)
            .collect();
        if slots.len() <= allowed {
            continue;
        }
        let mut ranked = slots;
        ranked.sort_by_key(|&k| {
            let is_hover = usize::from(hover_slot == Some(k));
            let was_here = usize::from(previous.contacts.get(k).is_some_and(|p| p.name == name));
            std::cmp::Reverse((is_hover, was_here))
        });
        for &drop_slot in &ranked[allowed..] {
            b.contacts[drop_slot] = Contact::default();
        }
    }
}

/// Preserves already-known seals across static frames, buying a 2nd seal (appended at end),
/// or selling 1 copy when all prior seals shared the same name.
pub(super) fn reconcile_seals(
    b: &mut Board,
    ui: &mut Layout,
    previous: &Board,
    prev_ui: &Layout,
) {
    let ns = b.seals.len();
    if ns == 0 || previous.seals.is_empty() {
        return;
    }
    if ns == previous.seals.len() {
        for i in 0..ns {
            if b.seals[i].is_empty() && !previous.seals[i].is_empty() {
                b.seals[i] = previous.seals[i];
                if let Some(old) = prev_ui.wax.get(i) {
                    if let Some(dst) = ui.wax.get_mut(i) {
                        *dst = old.clone();
                    }
                }
            }
        }
    } else if b.shop && ns == previous.seals.len() + 1 {
        for i in 0..previous.seals.len() {
            if b.seals[i].is_empty() && !previous.seals[i].is_empty() {
                b.seals[i] = previous.seals[i];
            }
        }
    } else if ns + 1 == previous.seals.len() {
        if let Some(used_slot) = previous.using.filter(|&u| u < previous.seals.len()) {
            let mut remaining = previous
                .seals
                .iter()
                .enumerate()
                .filter(|&(i, _)| i != used_slot)
                .map(|(_, &s)| s);
            for (dst, prev_s) in b.seals.iter_mut().zip(&mut remaining) {
                if dst.is_empty() && !prev_s.is_empty() {
                    *dst = prev_s;
                }
            }
            return;
        }
        let first = previous.seals[0];
        if !first.is_empty() && previous.seals.iter().all(|&s| s == first) {
            for s in &mut b.seals {
                if s.is_empty() {
                    *s = first;
                }
            }
        }
    }
}

/// Animated editions (狂热/愉悦/狡猾/恐惧) continuously shift sidebar icon colors/brightness,
/// causing static template distance checks to miss on some animation phases. Recover them from
/// the prior roster whenever no contact buy/sell changed that slot.
pub(super) fn reconcile_shimmer_contacts(
    b: &mut Board,
    ui: &mut Layout,
    previous: &Board,
    prev_ui: &Layout,
) {
    let nc = b.contacts.len();
    if nc == 0 || previous.contacts.is_empty() {
        return;
    }
    let refreshed = b.shop && previous.refresh > 0 && b.refresh > previous.refresh;
    let contact_offer_gone = !refreshed
        && b.shop
        && b.money != previous.money
        && previous.offers.iter().any(|o| {
            CONTACTS.contains(&o.name)
                && !b.offers.iter().any(|p| p.slot == o.slot && p.name == o.name)
        });
    let same_roster = previous.contacts.len() == nc && !contact_offer_gone;
    let bought_one = b.shop && nc == previous.contacts.len() + 1;
    let sold_one = nc + 1 == previous.contacts.len()
        && previous
            .hover
            .as_ref()
            .is_some_and(|(slot, _)| *slot < previous.contacts.len());
    if !same_roster && !bought_one && !sold_one {
        return;
    }
    if sold_one {
        // Selling a contact requires opening its popup first (`previous.hover`); removing that
        // slot shifts subsequent contacts up by 1 without reordering them.
        let sold_slot = previous.hover.as_ref().unwrap().0;
        let expected: Vec<(usize, Contact)> = previous
            .contacts
            .iter()
            .copied()
            .enumerate()
            .filter(|(idx, _)| *idx != sold_slot)
            .collect();
        let aligned = b.contacts.iter().enumerate().all(|(i, c)| {
            c.name.is_empty() || expected.get(i).is_some_and(|(_, p)| p.name == c.name)
        });
        if aligned {
            for (i, &(_, prev_c)) in expected.iter().enumerate() {
                if b.contacts[i].name.is_empty() && !prev_c.name.is_empty() {
                    b.contacts[i] = prev_c;
                }
            }
        }
        return;
    }

    // Track remaining unmatched contacts from previous (preserving multiplicity).
    let mut remaining: Vec<(usize, Contact)> = previous
        .contacts
        .iter()
        .copied()
        .enumerate()
        .filter(|(_, c)| !c.name.is_empty())
        .collect();
    for c in &b.contacts {
        if !c.name.is_empty() {
            if let Some(pos) = remaining.iter().position(|(_, p)| p.name == c.name) {
                remaining.remove(pos);
            }
        }
    }
    if remaining.is_empty() {
        return;
    }

    if same_roster {
        let missing: Vec<usize> = b
            .contacts
            .iter()
            .enumerate()
            .filter(|(_, c)| c.name.is_empty())
            .map(|(i, _)| i)
            .collect();
        if missing.len() == 1 && remaining.len() == 1 {
            // Unique pigeonhole match: survives even after dragging an animated contact to a new slot.
            let idx = missing[0];
            let (prev_idx, prev_c) = remaining[0];
            b.contacts[idx] = prev_c;
            if idx == prev_idx {
                if let Some(old_icon) = prev_ui.icons.get(prev_idx) {
                    if let Some(dst) = ui.icons.get_mut(idx) {
                        *dst = old_icon.clone();
                    }
                }
            }
            return;
        }
        // Multiple animated contacts: preserve slots when all recognized contacts stayed in place
        // (including a slot that was previously unknown and just got identified via its hover popup).
        let hover_slot = b.hover.as_ref().map(|(s, _)| *s);
        let stationary = b.contacts.iter().enumerate().all(|(i, c)| {
            c.name.is_empty()
                || previous.contacts.get(i).is_some_and(|p| {
                    p.name == c.name || (p.name.is_empty() && hover_slot == Some(i))
                })
        });
        if stationary {
            for idx in missing {
                if let Some(pos) = remaining.iter().position(|(pi, _)| *pi == idx) {
                    let (_, prev_c) = remaining.remove(pos);
                    b.contacts[idx] = prev_c;
                    if let Some(old_icon) = prev_ui.icons.get(idx) {
                        if let Some(dst) = ui.icons.get_mut(idx) {
                            *dst = old_icon.clone();
                        }
                    }
                }
            }
        }
    } else if bought_one {
        // Newly purchased contacts append at slot nc - 1; existing slots 0..nc - 1 stay in place.
        let prev_n = previous.contacts.len();
        let stationary = b.contacts[..prev_n].iter().enumerate().all(|(i, c)| {
            c.name.is_empty() || previous.contacts.get(i).is_some_and(|p| p.name == c.name)
        });
        if stationary {
            for idx in 0..prev_n {
                if b.contacts[idx].name.is_empty() {
                    if let Some(pos) = remaining.iter().position(|(pi, _)| *pi == idx) {
                        let (_, prev_c) = remaining.remove(pos);
                        b.contacts[idx] = prev_c;
                        if let Some(old_icon) = prev_ui.icons.get(idx) {
                            if let Some(dst) = ui.icons.get_mut(idx) {
                                *dst = old_icon.clone();
                            }
                        }
                    }
                }
            }
        }
    }
}
