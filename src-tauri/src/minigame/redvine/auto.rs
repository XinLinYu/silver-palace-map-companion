//! Full-automation controller for Red Vine (红藤秘弈): converts confirmed `Pilot` advice into
//! closed-loop clicks and drags, handles round-start / round-win cutscenes (`点击空白处继续`),
//! and automatically stops when a run ends (victory, endless prompt, or defeat).

use super::super::input_exec::StopReason;
use super::super::ScreenRect;
use super::{
    observe::{self, Board, Layout},
    rules::{indices, normalize_zh, Card},
    strategy::Advice,
    vision::{numbers, Rect, View},
};
use std::time::{Duration, Instant};

/// Neutral empty table spot (2560×1600 bottom-anchored): clear of cards, hand-count text,
/// play/discard/shop/confirm/cancel buttons, contacts, seals, and the deck pile across
/// 16:9, 16:10, and ultrawide screens.
const NEUTRAL_PARK_BOTTOM: Rect = [1960, 1130, 1, 1];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CutsceneKind {
    RoundStart,
    RoundWin { final_round: bool },
    Continue,
}

impl CutsceneKind {
    pub fn label_zh(self) -> &'static str {
        match self {
            Self::RoundStart => "回合开始过场",
            Self::RoundWin { .. } => "回合结算过场",
            Self::Continue => "过场动画",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Transition {
    Animating,
    ScorePending,
    BlockingPopup,
    Cutscene(CutsceneKind),
    RunEnded(&'static str),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct BoardSig {
    pub shop: bool,
    pub round: u32,
    pub rounds: u32,
    pub hands: u32,
    pub discards: u32,
    pub money: u32,
    pub selected: u32,
    pub cards: Vec<Card>,
    pub contact_names: Vec<&'static str>,
    pub contact_growth: Vec<u32>,
    pub seal_names: Vec<&'static str>,
    pub offer_slots: Vec<(usize, &'static str, u32)>,
    pub refresh: u32,
    pub using: Option<usize>,
    pub hover_slot: Option<usize>,
    pub unread: u8,
    pub seal_menu: bool,
}

impl BoardSig {
    pub fn from_board(b: &Board) -> Self {
        Self {
            shop: b.shop,
            round: b.round,
            rounds: b.rounds,
            hands: b.hands,
            discards: b.discards,
            money: b.money,
            selected: b.selected,
            cards: b.cards.clone(),
            contact_names: b.contacts.iter().map(|c| c.name).collect(),
            contact_growth: b.contacts.iter().map(|c| c.growth).collect(),
            seal_names: b.seals.clone(),
            offer_slots: b.offers.iter().map(|o| (o.slot, o.name, o.price)).collect(),
            refresh: b.refresh,
            using: b.using,
            hover_slot: b.hover.as_ref().map(|(s, _)| *s),
            unread: b.unread,
            seal_menu: b.seal_menu,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum StepKind {
    SelectCard(usize),
    DeselectCard(usize),
    Play,
    Discard,
    SealOpen(usize),
    SealUse(usize),
    SealConfirm,
    SealCancel,
    SealSell(usize),
    Buy(usize),
    Refresh,
    Next,
    ContactOpen(usize),
    ContactSell(usize),
    WaxOpen(usize),
    DismissPopup,
    InspectCard(usize),
    ParkForShop,
    DragContact { from: usize, to: usize },
    DragCard { from: usize, to: usize },
    Cutscene(CutsceneKind),
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum AutoCommand {
    Wait,
    ClearPendingLevel,
    Click {
        img_pt: (f32, f32),
        park_after: bool,
        summary: String,
        kind: StepKind,
    },
    ParkCursor {
        img_pt: (f32, f32),
        summary: String,
        kind: StepKind,
    },
    Drag {
        from: (f32, f32),
        to: (f32, f32),
        steps: usize,
        park_after: bool,
        summary: String,
        kind: StepKind,
    },
}

#[derive(Debug, Clone)]
struct PendingStep {
    kind: StepKind,
    before: Option<BoardSig>,
    sent_at: Instant,
    retries: u8,
    parked_tooltip: bool,
    dismissed_blocking: bool,
    summary: String,
}

#[derive(Debug, Clone, Copy, Default)]
pub(super) struct SealButtons {
    pub use_rect: Option<Rect>,
    pub sell_rect: Option<Rect>,
    pub contact_sell_rect: Option<Rect>,
}

pub(super) fn rect_center_f32(r: Rect) -> (f32, f32) {
    (r[0] as f32 + r[2] as f32 * 0.5, r[1] as f32 + r[3] as f32 * 0.5)
}

pub(super) fn card_click_point(r: Rect) -> (f32, f32) {
    // Click slightly below the upper rank/suit area inside the uncovered strip of the card.
    (r[0] as f32 + r[2] as f32 * 0.5, r[1] as f32 + r[3] as f32 * 0.55)
}

pub(super) fn neutral_park_point(view: &View<'_>) -> (f32, f32) {
    rect_center_f32(view.bottom(NEUTRAL_PARK_BOTTOM))
}

pub(super) fn img_point_to_screen(
    client: ScreenRect,
    img_w: u32,
    img_h: u32,
    pt: (f32, f32),
) -> (i32, i32) {
    let sx = client.w.max(1) as f32 / img_w.max(1) as f32;
    let sy = client.h.max(1) as f32 / img_h.max(1) as f32;
    (
        client.x + (pt.0 * sx).round() as i32,
        client.y + (pt.1 * sy).round() as i32,
    )
}

pub(super) fn has_tap_continue_kw(text: &str) -> bool {
    let norm = normalize_zh(text);
    let lower = text.to_ascii_lowercase();
    norm.contains("点击空白")
        || norm.contains("空白处继续")
        || norm.contains("点击继续")
        || norm.contains("任意处继续")
        || (lower.contains("click") && lower.contains("continue"))
        || (lower.contains("tap") && lower.contains("continue"))
}

fn has_defeat_kw(text: &str) -> bool {
    let norm = normalize_zh(text);
    let lower = text.to_ascii_lowercase();
    norm.contains("失败")
        || norm.contains("败北")
        || norm.contains("落败")
        || norm.contains("淘汰")
        || lower.contains("defeat")
        || lower.contains("failed")
        || lower.contains("game over")
}

fn has_run_complete_kw(text: &str) -> bool {
    let norm = normalize_zh(text);
    let lower = text.to_ascii_lowercase();
    [
        "通关",
        "大获全胜",
        "挑战成功",
        "对局胜利",
        "最终胜利",
        "无尽",
        "红藤尽头",
        "紅藤尽頭",
        "结束对局",
        "退出牌局",
        "返回大厅",
        "再来一局",
        "重新开始",
        "对局结束",
        "游戏结束",
        "牌局结束",
        "最终结算",
        "本局结算",
        "结束挑战",
    ]
    .iter()
    .any(|kw| norm.contains(kw))
        || [
            "endless",
            "play again",
            "game over",
            "final score",
            "match complete",
            "victory",
        ]
        .iter()
        .any(|kw| lower.contains(kw))
}

fn has_round_start_kw(text: &str) -> bool {
    let norm = normalize_zh(text);
    let lower = text.to_ascii_lowercase();
    norm.contains("回合开始") || lower.contains("round start")
}

fn has_round_win_kw(text: &str) -> bool {
    let norm = normalize_zh(text);
    let lower = text.to_ascii_lowercase();
    norm.contains("竞秘成功")
        || norm.contains("交易成功")
        || norm.contains("回合胜利")
        || lower.contains("round clear")
        || lower.contains("round won")
}

fn has_score_popup_kw(text: &str) -> bool {
    let norm = normalize_zh(text);
    let lower = text.to_ascii_lowercase();
    norm.contains("出牌得分") || lower.contains("hand score")
}

fn parse_round_pair(text: &str) -> Option<(u32, u32)> {
    let nums = numbers(text);
    if nums.len() >= 2 && text.contains(['/', '／']) && nums[1] > 0 && nums[1] <= 999 {
        return Some((nums[0] as u32, nums[1] as u32));
    }
    None
}

/// Pure text classifier for non-board screens (cutscenes, settlement banners, defeat/victory).
#[allow(clippy::too_many_arguments)]
pub(super) fn classify_transition_texts(
    left_title: &str,
    left_round: &str,
    bottom_tap: &str,
    extra_texts: &[&str],
    score_popup_text: &str,
    last_round: u32,
    last_rounds: u32,
    final_round_cleared: bool,
) -> Transition {
    if has_defeat_kw(left_title) || extra_texts.iter().any(|t| has_defeat_kw(t)) {
        return Transition::RunEnded("挑战失败");
    }
    if has_run_complete_kw(left_title) || extra_texts.iter().any(|t| has_run_complete_kw(t)) {
        return Transition::RunEnded("整局已结束");
    }

    let tap_continue = has_tap_continue_kw(bottom_tap)
        || ((has_round_start_kw(left_title) || has_round_win_kw(left_title))
            && matches!(
                normalize_zh(bottom_tap).as_str(),
                "点击空自处继续" | "点击空处继续" | "点击自处继续"
            ));
    if has_score_popup_kw(score_popup_text) {
        return Transition::Animating;
    }
    if has_round_start_kw(left_title) && tap_continue {
        return Transition::Cutscene(CutsceneKind::RoundStart);
    }
    if has_round_win_kw(left_title) {
        let pair = parse_round_pair(left_round);
        let is_final = match pair {
            Some((r, total)) => total > 0 && r >= total,
            None => last_rounds > 0 && last_round >= last_rounds,
        };
        if is_final && !tap_continue && pair.is_some() {
            return Transition::RunEnded("整局已通关");
        }
        if tap_continue {
            return Transition::Cutscene(CutsceneKind::RoundWin {
                final_round: is_final,
            });
        }
    }
    if tap_continue {
        if final_round_cleared {
            return Transition::RunEnded("整局已通关");
        }
        return Transition::Cutscene(CutsceneKind::Continue);
    }
    Transition::Animating
}

/// Inspects a non-board frame to classify mid-run cutscenes (`回合开始`, `竞秘成功`,
/// `点击空白处继续`) vs terminal end-of-run screens (victory / endless / defeat).
pub(super) fn detect_transition(
    view: &mut View<'_>,
    deep_scan: bool,
    last_round: u32,
    last_rounds: u32,
    final_round_cleared: bool,
) -> Transition {
    if view.viewport[2] < 640 || view.viewport[3] < 360 {
        return Transition::Animating;
    }
    let bottom_tap = view.ocr.line(view.img, view.bottom([1080, 1418, 400, 82]));
    let left_title = view.ocr.line(view.img, view.mid([440, 730, 360, 95]));
    let tap_visible = has_tap_continue_kw(&bottom_tap);

    let left_round = if has_round_start_kw(&left_title) || has_round_win_kw(&left_title) {
        view.ocr.line(view.img, view.mid([460, 820, 320, 62]))
    } else {
        String::new()
    };

    let mut extra_owned: Vec<String> = Vec::new();
    let mut score_popup = String::new();
    if deep_scan || tap_visible || normalize_zh(&bottom_tap).ends_with("继续") {
        // Scan central banners & bottom action buttons to guarantee we never click through
        // Victory / Endless / Defeat / Play-Again screens.
        for r in [
            view.mid([840, 340, 880, 110]),
            view.mid([840, 560, 880, 110]),
            view.mid([840, 720, 880, 110]),
            view.bottom([680, 1360, 500, 120]),
            view.bottom([1360, 1360, 500, 120]),
            view.bottom([960, 1260, 640, 110]),
        ] {
            let line = view.ocr.line(view.img, r);
            if !line.is_empty() {
                extra_owned.push(line);
            }
        }
        score_popup = view.ocr.line(view.img, view.top([1030, 295, 500, 60]));
    }
    let extra_refs: Vec<&str> = extra_owned.iter().map(String::as_str).collect();
    let tr = classify_transition_texts(
        &left_title,
        &left_round,
        &bottom_tap,
        &extra_refs,
        &score_popup,
        last_round,
        last_rounds,
        final_round_cleared,
    );
    if tr == Transition::Animating && deep_scan && !has_score_popup_kw(&score_popup) {
        // When resuming mid-run with an open seal menu covering the seal counter ("火漆印章 X/Y"),
        // observe() cannot infer the seal capacity without a prior frame. Detect that RedVine
        // landmark + red "出售" pill so AutoPilot can dismiss it once and resume cleanly.
        let shop_seal_open = observe::has_next_round_kw(&view.line([1430, 1415, 345, 69]))
            && observe::has_sell_kw(&view.ocr.line(view.img, view.mid([1990, 630, 310, 54])));
        let battle_seal_open = !shop_seal_open
            && normalize_zh(&view.line([2170, 88, 186, 50])).contains("回合")
            && observe::has_sell_kw(&view.ocr.line(view.img, view.top([1990, 436, 310, 52])));
        if shop_seal_open || battle_seal_open {
            return Transition::BlockingPopup;
        }
    }
    tr
}

/// Locates the visible `使用` or `出售` pill button below a clicked seal icon.
/// Checks both slot-centered and tray-centered positions so 1-seal and 2-seal trays both hit cleanly.
pub(super) fn find_seal_button(
    view: &mut View<'_>,
    slot: usize,
    ns: usize,
    shop: bool,
    want_use: bool,
) -> Option<Rect> {
    if want_use && shop {
        return None;
    }
    let ns_i = ns.max(1) as i32;
    let seal_cx = (2146 + (2 * slot as i32 + 1 - ns_i) * 52).max(120) as u32;
    let candidates: [Rect; 2] = if want_use {
        [
            view.top([seal_cx.saturating_sub(96), 510, 192, 62]),
            view.top([2046, 510, 200, 62]),
        ]
    } else if shop {
        [
            view.mid([seal_cx.saturating_sub(100), 630, 200, 56]),
            view.mid([2020, 630, 238, 56]),
        ]
    } else {
        [
            view.top([seal_cx.saturating_sub(100), 436, 200, 56]),
            view.top([2034, 436, 226, 56]),
        ]
    };
    for cand in candidates {
        let text = view.ocr.line(view.img, cand);
        let ok = if want_use {
            observe::has_use_kw(&text)
        } else {
            observe::has_sell_kw(&text)
        };
        if ok {
            return Some(cand);
        }
    }
    // In battle, if the mouse cursor happens to cover part of "使用" (turning the pill bright
    // cream/gold), the red "出售" pill directly above it is still unobstructed and confirms
    // the seal menu is open at the exact same horizontal center.
    if want_use {
        for (sell_cand, use_cand) in [
            (
                view.top([seal_cx.saturating_sub(100), 436, 200, 56]),
                view.top([seal_cx.saturating_sub(96), 510, 192, 62]),
            ),
            (
                view.top([2034, 436, 226, 56]),
                view.top([2046, 510, 200, 62]),
            ),
        ] {
            let sell_txt = view.ocr.line(view.img, sell_cand);
            if observe::has_sell_kw(&sell_txt) {
                return Some(use_cand);
            }
        }
    }
    None
}

/// Locates and OCR-verifies the red `出售` button next to an open contact detail popup.
pub(super) fn find_contact_sell_button(
    view: &mut View<'_>,
    slot: usize,
    nc: usize,
    shop: bool,
) -> Option<Rect> {
    if nc == 0 || slot >= nc {
        return None;
    }
    let y = observe::contact_center_y(slot, nc, shop);
    let ocr_rect = if shop {
        view.mid([547, y.saturating_sub(27), 195, 58])
    } else {
        view.top([547, y.saturating_sub(27), 195, 58])
    };
    let click_rect = if shop {
        view.mid([578, y.saturating_sub(24), 160, 44])
    } else {
        view.top([578, y.saturating_sub(24), 160, 44])
    };
    let ocr_text = view.ocr.line(view.img, ocr_rect);
    if observe::has_sell_kw(&ocr_text) {
        Some(click_rect)
    } else {
        None
    }
}

/// Probes only the popup button needed for the current advice action (zero overhead on normal frames).
pub(super) fn probe_popup_buttons(
    view: &mut View<'_>,
    advice: &Advice,
    board: &Board,
) -> SealButtons {
    let mut out = SealButtons::default();
    match advice.action {
        "seal" if !board.shop && !board.seals.is_empty() => {
            out.use_rect =
                find_seal_button(view, advice.slot, board.seals.len(), false, true);
        }
        "sellSeal" | "wax" if !board.seals.is_empty() => {
            out.sell_rect =
                find_seal_button(view, advice.slot, board.seals.len(), board.shop, false);
        }
        "sell"
            if board
                .hover
                .as_ref()
                .is_some_and(|(s, _)| *s == advice.slot) =>
        {
            out.contact_sell_rect = find_contact_sell_button(
                view,
                advice.slot,
                board.contacts.len(),
                board.shop,
            );
        }
        _ => {}
    }
    out
}

/// Computes the next single vertical drag `(from_slot, to_slot)` needed to move contacts toward `order`,
/// where `order[to] = from` (identical to `session.rs` annotation semantics).
pub(super) fn next_contact_drag(order: &[usize], nc: usize) -> Option<(usize, usize)> {
    if order.len() != nc || nc < 2 {
        return None;
    }
    for (to, &from) in order.iter().enumerate() {
        if from < nc && from != to {
            return Some((from, to));
        }
    }
    None
}

/// Computes the next single horizontal drag `(from_idx, to_idx)` needed to align scoring cards
/// left-to-right according to `card_order`.
pub(super) fn next_card_drag(card_order: &[usize], n_cards: usize) -> Option<(usize, usize)> {
    if card_order.len() < 2 || n_cards < 2 {
        return None;
    }
    let mut sorted = card_order.to_vec();
    sorted.sort_unstable();
    for (pos, &from) in card_order.iter().enumerate() {
        let to = sorted[pos];
        if from < n_cards && to < n_cards && from != to {
            return Some((from, to));
        }
    }
    None
}

/// Picks the next card index to click so `selected` converges to `target_mask`.
/// Always deselects stray cards FIRST to avoid hitting the 5-card selection limit.
pub(super) fn next_card_toggle(target_mask: u32, selected: u32, n_cards: usize) -> Option<(usize, bool)> {
    let valid_mask = if n_cards == 0 {
        0
    } else {
        (1u32 << n_cards.min(16)) - 1
    };
    let target = target_mask & valid_mask;
    let cur = selected & valid_mask;
    let stray = cur & !target;
    if stray != 0 {
        return indices(stray).next().map(|i| (i, true));
    }
    let missing = target & !cur;
    if missing != 0 {
        return indices(missing).next().map(|i| (i, false));
    }
    None
}

fn step_timeout(kind: StepKind) -> Duration {
    match kind {
        StepKind::SelectCard(_) | StepKind::DeselectCard(_) | StepKind::DismissPopup => {
            Duration::from_millis(750)
        }
        StepKind::ParkForShop => Duration::from_millis(900),
        StepKind::SealOpen(_) | StepKind::ContactOpen(_) | StepKind::WaxOpen(_) => {
            Duration::from_millis(850)
        }
        StepKind::DragContact { .. } | StepKind::DragCard { .. } => Duration::from_millis(1250),
        StepKind::Cutscene(_) => Duration::from_millis(1200),
        _ => Duration::from_millis(1200),
    }
}

fn step_min_gap(kind: StepKind) -> Duration {
    match kind {
        StepKind::SelectCard(_) | StepKind::DeselectCard(_) => Duration::from_millis(75),
        StepKind::DismissPopup | StepKind::ParkForShop => Duration::from_millis(110),
        StepKind::Cutscene(_) => Duration::from_millis(220),
        _ => Duration::from_millis(150),
    }
}

fn step_confirmed(
    kind: StepKind,
    before: &BoardSig,
    now: &BoardSig,
    buttons: SealButtons,
) -> bool {
    match kind {
        StepKind::SelectCard(i) => (now.selected & (1 << i)) != 0 || now.hands != before.hands,
        StepKind::DeselectCard(i) => (now.selected & (1 << i)) == 0 || now.hands != before.hands,
        StepKind::Play => {
            now.shop != before.shop || now.hands < before.hands || now.round != before.round
        }
        StepKind::Discard => {
            now.discards < before.discards
                || now.round != before.round
                || now.cards.iter().map(|c| (c.rank, c.suit))
                    .ne(before.cards.iter().map(|c| (c.rank, c.suit)))
        }
        StepKind::SealOpen(_) => {
            buttons.use_rect.is_some() || buttons.sell_rect.is_some() || now.using.is_some()
        }
        StepKind::SealUse(_) => now.using.is_some() || now.seal_names.len() < before.seal_names.len(),
        StepKind::SealConfirm => {
            now.using.is_none() || now.seal_names.len() < before.seal_names.len()
        }
        StepKind::SealCancel => now.using.is_none(),
        StepKind::SealSell(_) => {
            now.seal_names.len() < before.seal_names.len() || now.money > before.money
        }
        StepKind::Buy(slot) => {
            now.money != before.money
                || !now.offer_slots.iter().any(|(s, _, _)| *s == slot)
                || now.contact_names.len() != before.contact_names.len()
                || now.seal_names.len() != before.seal_names.len()
        }
        StepKind::Refresh => {
            now.refresh != before.refresh
                || now.money != before.money
                || now.offer_slots != before.offer_slots
        }
        StepKind::Next => !now.shop || now.round != before.round,
        StepKind::ContactOpen(slot) => {
            now.hover_slot == Some(slot)
                || now.contact_names != before.contact_names
                || now.contact_growth != before.contact_growth
        }
        StepKind::ContactSell(_) => {
            now.contact_names.len() < before.contact_names.len() || now.money > before.money
        }
        StepKind::WaxOpen(_) => {
            now.seal_names != before.seal_names || now.seal_menu || buttons.sell_rect.is_some()
        }
        StepKind::DismissPopup => now.hover_slot.is_none() && !now.seal_menu,
        StepKind::ParkForShop => now.unread != before.unread || now.offer_slots != before.offer_slots,
        StepKind::DragContact { .. } => now.contact_names != before.contact_names,
        StepKind::DragCard { .. } => now.cards != before.cards,
        StepKind::Cutscene(_) | StepKind::InspectCard(_) => true,
    }
}

pub(super) struct AutoPilot {
    pending: Option<PendingStep>,
    inspected: Vec<(u8, u8, usize)>,
    pub inspecting: Option<usize>,
    pub inspect_effects: bool,
    last_confirmed_at: Option<Instant>,
    last_step_kind: Option<StepKind>,
    last_action_summary: String,
    opened_seal_slot: Option<usize>,
    skipped_contact_sort: Option<Vec<&'static str>>,
    skipped_card_order: Option<(u32, u32, Vec<Card>)>,
    skipped_shop_park: Option<(u8, Vec<(usize, &'static str, u32)>)>,
    check_level_since: Option<Instant>,
    // Cutscene / End-of-run state
    last_round: u32,
    last_rounds: u32,
    final_round_cleared: bool,
    final_round_cleared_at: Option<Instant>,
    none_since: Option<Instant>,
    last_deep_scan: Option<Instant>,
    transition_streak: Option<(Transition, u8)>,
    popup_dismiss_at: Option<Instant>,
    popup_dismiss_tries: u8,
}

impl Default for AutoPilot {
    fn default() -> Self {
        Self::new()
    }
}

impl AutoPilot {
    pub fn new() -> Self {
        Self {
            pending: None,
            inspected: Vec::new(),
            inspecting: None,
            inspect_effects: false,
            last_confirmed_at: None,
            last_step_kind: None,
            last_action_summary: String::new(),
            opened_seal_slot: None,
            skipped_contact_sort: None,
            skipped_card_order: None,
            skipped_shop_park: None,
            check_level_since: None,
            last_round: 0,
            last_rounds: 0,
            final_round_cleared: false,
            final_round_cleared_at: None,
            none_since: None,
            last_deep_scan: None,
            transition_streak: None,
            popup_dismiss_at: None,
            popup_dismiss_tries: 0,
        }
    }

    pub fn invalidate(&mut self) {
        self.pending = None;
        self.inspecting = None;
        self.inspected.clear();
        self.opened_seal_slot = None;
        self.transition_streak = None;
        self.skipped_shop_park = None;
    }

    pub fn last_round_info(&self) -> (u32, u32, bool) {
        (self.last_round, self.last_rounds, self.final_round_cleared)
    }

    /// Human-readable live automation status for the Top HUD and Right HUD even during Wait frames.
    pub fn live_board_summary(&self, advice: &Advice, board: &Board) -> String {
        if let Some(i) = self.inspecting {
            return format!("核对手牌 #{} 的印记和效果", i + 1);
        }
        if let Some(p) = &self.pending {
            if !p.summary.is_empty() {
                return if p.retries > 0 {
                    format!("{}（重试 {}/2）", p.summary, p.retries)
                } else {
                    format!("{}（等待确认）", p.summary)
                };
            }
        }
        match advice.action {
            "play" => {
                let need = (advice.mask ^ board.selected).count_ones();
                if need > 0 {
                    format!("准备选牌出牌：{}", advice.cards)
                } else if !advice.card_order.is_empty() {
                    "准备调整手牌顺序".into()
                } else {
                    format!("正在出牌：{}", advice.cards)
                }
            }
            "discard" => format!("准备弃牌：{}", advice.cards),
            "checkLevel" => "正在选牌核对牌型等级".into(),
            "seal" => format!("准备使用印章：{}", advice.item),
            "target" => {
                if advice.item.is_empty() {
                    "正在选择用印目标".into()
                } else {
                    format!("正在选择用印目标：{}", advice.item)
                }
            }
            "cancel" => "正在取消使用火漆印章".into(),
            "buy" => format!("准备购买：{}", advice.item),
            "sell" => format!("准备出售知情者：{}", advice.alternative),
            "sellSeal" => format!("准备出售火漆印章：{}", advice.alternative),
            "sort" => "准备拖动知情者排序".into(),
            "refresh" => "准备更换桌边服务商品".into(),
            "next" => "准备进入下一回合".into(),
            "contact" => format!("准备查看知情者 #{}", advice.slot + 1),
            "wax" => format!("准备查看火漆印章 #{}", advice.slot + 1),
            "checkShop" => "正在重新识别桌边服务商品".into(),
            _ => {
                if !self.last_action_summary.is_empty() {
                    self.last_action_summary.clone()
                } else {
                    "等待稳定牌面".into()
                }
            }
        }
    }

    pub fn live_non_board_summary(&self, transition: Transition) -> String {
        match transition {
            Transition::ScorePending => "正在重读我方分数，确认前暂停操作".into(),
            Transition::Cutscene(kind) => format!("检测到{}，准备自动继续", kind.label_zh()),
            Transition::BlockingPopup => "检测到残留印章菜单，准备自动关闭".into(),
            Transition::RunEnded(_) => "检测到本局已结束，准备自动停止".into(),
            Transition::Animating => {
                if let Some(p) = &self.pending {
                    if !p.summary.is_empty() {
                        return format!("{}（等待画面更新）", p.summary);
                    }
                }
                if !self.last_action_summary.is_empty() {
                    format!("{}（等待结算动画）", self.last_action_summary)
                } else {
                    "等待牌面识别".into()
                }
            }
        }
    }

    pub fn should_deep_scan_transition(&mut self, now: Instant) -> bool {
        let elapsed_ok = self
            .none_since
            .is_some_and(|t| now.saturating_duration_since(t) >= Duration::from_millis(420));
        if !elapsed_ok {
            return false;
        }
        if self
            .last_deep_scan
            .is_some_and(|t| now.saturating_duration_since(t) < Duration::from_millis(280))
        {
            return false;
        }
        self.last_deep_scan = Some(now);
        true
    }

    /// Call whenever `Pilot::observe` returns `None` (transition/animation/cutscene/end-of-run).
    pub fn on_non_board(
        &mut self,
        now: Instant,
        transition: Transition,
        park_pt: (f32, f32),
    ) -> Result<AutoCommand, StopReason> {
        let none_start = *self.none_since.get_or_insert(now);
        self.check_level_since = None;
        if self.inspecting.is_some() && transition != Transition::ScorePending {
            if now.saturating_duration_since(none_start) < Duration::from_millis(420) {
                return Ok(AutoCommand::Wait);
            }
            self.inspecting = None;
            return Ok(AutoCommand::ParkCursor {
                img_pt: park_pt,
                summary: "移开鼠标，重新识别手牌".into(),
                kind: StepKind::ParkForShop,
            });
        }

        // Clear any pending play/discard/next/seal-confirm once the board disappears into animation.
        if let Some(p) = &self.pending {
            if matches!(transition, Transition::Cutscene(_) | Transition::RunEnded(_))
                && matches!(
                    p.kind,
                    StepKind::Play
                        | StepKind::Discard
                        | StepKind::Next
                        | StepKind::SealUse(_)
                        | StepKind::SealConfirm
                        | StepKind::SealCancel
                )
            {
                self.pending = None;
                self.last_confirmed_at = Some(now);
                self.opened_seal_slot = None;
            }
        }

        // If a non-transition click (card selection or detail popup open) caused the board to
        // vanish without triggering a transition, park the cursor first to clear hover tooltips,
        // and if still blocked after >2.2s click the neutral spot once to dismiss a blocking popup.
        if let Some(p) = &mut self.pending {
            let is_non_transition = matches!(
                p.kind,
                StepKind::SelectCard(_)
                    | StepKind::DeselectCard(_)
                    | StepKind::ContactOpen(_)
                    | StepKind::WaxOpen(_)
                    | StepKind::SealOpen(_)
            );
            if is_non_transition && transition == Transition::Animating {
                let elapsed = now.saturating_duration_since(p.sent_at);
                if !p.parked_tooltip && elapsed >= Duration::from_millis(420) {
                    p.parked_tooltip = true;
                    return Ok(AutoCommand::ParkCursor {
                        img_pt: park_pt,
                        summary: "移开鼠标以刷新牌面".into(),
                        kind: StepKind::ParkForShop,
                    });
                }
                if p.parked_tooltip
                    && !p.dismissed_blocking
                    && matches!(p.kind, StepKind::ContactOpen(_) | StepKind::WaxOpen(_) | StepKind::SealOpen(_))
                    && elapsed >= Duration::from_millis(2200)
                {
                    p.dismissed_blocking = true;
                    self.opened_seal_slot = None;
                    return Ok(AutoCommand::Click {
                        img_pt: park_pt,
                        park_after: false,
                        summary: "关闭遮挡弹窗以恢复识别".into(),
                        kind: StepKind::DismissPopup,
                    });
                }
            }
        }

        match transition {
            Transition::ScorePending => {
                // A visible round and target mark a live table even when the score is uncertain.
                self.none_since = None;
                self.transition_streak = None;
                Ok(AutoCommand::Wait)
            }
            Transition::BlockingPopup => {
                let count = match self.transition_streak {
                    Some((prev, n)) if prev == transition => n.saturating_add(1),
                    _ => 1,
                };
                self.transition_streak = Some((transition, count));
                if count < 2 {
                    return Ok(AutoCommand::Wait);
                }
                if self
                    .popup_dismiss_at
                    .is_some_and(|t| now.saturating_duration_since(t) < Duration::from_millis(1200))
                {
                    return Ok(AutoCommand::Wait);
                }
                if self.popup_dismiss_tries >= 2 {
                    return Err(StopReason::OrderUnclear);
                }
                self.popup_dismiss_at = Some(now);
                self.popup_dismiss_tries = self.popup_dismiss_tries.saturating_add(1);
                self.opened_seal_slot = None;
                self.pending = None;
                self.last_action_summary = "关闭残留印章菜单以恢复识别".into();
                Ok(AutoCommand::Click {
                    img_pt: park_pt,
                    park_after: false,
                    summary: "关闭残留印章菜单以恢复识别".into(),
                    kind: StepKind::DismissPopup,
                })
            }
            Transition::Animating => {
                self.transition_streak = None;
                if let Some(p) = &self.pending {
                    if matches!(p.kind, StepKind::Cutscene(_)) {
                        self.pending = None;
                        self.last_confirmed_at = Some(now);
                    }
                }
                if self.final_round_cleared
                    && self
                        .final_round_cleared_at
                        .is_some_and(|t| now.saturating_duration_since(t) >= Duration::from_secs(5))
                {
                    return Err(StopReason::RunEnded);
                }
                if now.saturating_duration_since(none_start) >= Duration::from_secs(25) {
                    return Err(StopReason::SceneExited);
                }
                Ok(AutoCommand::Wait)
            }
            Transition::RunEnded(_) => {
                let count = match self.transition_streak {
                    Some((prev, n)) if prev == transition => n.saturating_add(1),
                    _ => 1,
                };
                self.transition_streak = Some((transition, count));
                if count >= 2 {
                    return Err(StopReason::RunEnded);
                }
                Ok(AutoCommand::Wait)
            }
            Transition::Cutscene(kind) => {
                let count = match self.transition_streak {
                    Some((prev, n)) if prev == transition => n.saturating_add(1),
                    _ => 1,
                };
                self.transition_streak = Some((transition, count));
                let min_frames = if matches!(kind, CutsceneKind::Continue) {
                    3
                } else {
                    2
                };
                if count < min_frames {
                    return Ok(AutoCommand::Wait);
                }
                if let Some(p) = &self.pending {
                    if p.kind == StepKind::Cutscene(kind) {
                        if now.saturating_duration_since(p.sent_at) < step_timeout(p.kind) {
                            return Ok(AutoCommand::Wait);
                        }
                        if p.retries >= 3 {
                            if self.final_round_cleared {
                                return Err(StopReason::RunEnded);
                            }
                            return Err(StopReason::SelectionUnconfirmed);
                        }
                    }
                }
                let retries = self
                    .pending
                    .as_ref()
                    .filter(|p| p.kind == StepKind::Cutscene(kind))
                    .map(|p| p.retries + 1)
                    .unwrap_or(0);
                if matches!(kind, CutsceneKind::RoundWin { final_round: true }) {
                    self.final_round_cleared = true;
                    self.final_round_cleared_at.get_or_insert(now);
                }
                let summary = format!("过场自动点击继续（{}）", kind.label_zh());
                self.pending = Some(PendingStep {
                    kind: StepKind::Cutscene(kind),
                    before: None,
                    sent_at: now,
                    retries,
                    parked_tooltip: false,
                    dismissed_blocking: false,
                    summary: summary.clone(),
                });
                self.last_step_kind = Some(StepKind::Cutscene(kind));
                self.last_action_summary = summary.clone();
                Ok(AutoCommand::Click {
                    img_pt: park_pt,
                    park_after: false,
                    summary,
                    kind: StepKind::Cutscene(kind),
                })
            }
        }
    }

    /// Evaluates a freshly confirmed board & advice pair and returns the next atomic input action.
    #[allow(clippy::too_many_arguments)]
    pub fn on_board(
        &mut self,
        now: Instant,
        advice: &Advice,
        board: &Board,
        ui: &Layout,
        buttons: SealButtons,
        play_rect: Rect,
        discard_rect: Rect,
        confirm_rect: Rect,
        cancel_rect: Rect,
        refresh_rect: Rect,
        next_rect: Rect,
        park_pt: (f32, f32),
    ) -> Result<AutoCommand, StopReason> {
        self.none_since = None;
        self.transition_streak = None;
        self.popup_dismiss_at = None;
        self.popup_dismiss_tries = 0;

        // If a brand-new Round 1 begins, reset run-end flags cleanly.
        if board.round == 1 && self.last_round > 1 {
            self.final_round_cleared = false;
            self.final_round_cleared_at = None;
        }
        if board.shop || board.round != self.last_round {
            self.inspected.clear();
            self.inspecting = None;
        }
        if board.round > 0 {
            self.last_round = board.round;
        }
        if board.rounds > 0 {
            self.last_rounds = board.rounds;
        }

        let sig = BoardSig::from_board(board);

        // Clear skip guards as soon as the underlying roster/hand changes.
        if self
            .skipped_contact_sort
            .as_ref()
            .is_some_and(|r| r != &sig.contact_names)
        {
            self.skipped_contact_sort = None;
        }
        if self
            .skipped_card_order
            .as_ref()
            .is_some_and(|(r, h, c)| *r != sig.round || *h != sig.hands || c != &sig.cards)
        {
            self.skipped_card_order = None;
        }
        if self
            .skipped_shop_park
            .as_ref()
            .is_some_and(|(u, o)| *u != sig.unread || o != &sig.offer_slots)
        {
            self.skipped_shop_park = None;
        }

        // Check pending action confirmation / timeout / retry.
        let mut retry_count: u8 = 0;
        let mut retry_kind: Option<StepKind> = None;
        if let Some(p) = self.pending.clone() {
            let confirmed = match &p.before {
                Some(before) => step_confirmed(p.kind, before, &sig, buttons),
                None => true,
            };
            if confirmed {
                self.pending = None;
                self.last_confirmed_at = Some(now);
            } else if now.saturating_duration_since(p.sent_at) < step_timeout(p.kind) {
                return Ok(AutoCommand::Wait);
            } else if p.retries < 2 {
                retry_count = p.retries + 1;
                retry_kind = Some(p.kind);
                self.pending = None;
            } else {
                // Retries exhausted on this step.
                self.pending = None;
                match p.kind {
                    StepKind::DragContact { .. } => {
                        self.skipped_contact_sort = Some(sig.contact_names.clone());
                    }
                    StepKind::DragCard { .. } => {
                        self.skipped_card_order = Some((sig.round, sig.hands, sig.cards.clone()));
                    }
                    StepKind::ContactOpen(_) | StepKind::WaxOpen(_) => {
                        return Err(StopReason::OrderUnclear);
                    }
                    StepKind::ParkForShop => {
                        // Let Pilot's unread_ticks fallback resolve an unreadable shop slot
                        // without re-parking in a tight loop.
                        self.skipped_shop_park = Some((sig.unread, sig.offer_slots.clone()));
                        return Ok(AutoCommand::Wait);
                    }
                    _ => {
                        return Err(StopReason::SelectionUnconfirmed);
                    }
                }
            }
        }

        // Brief post-confirmation pacing gap so UE5 animations finish cleanly before the next input.
        if retry_kind.is_none() {
            if let (Some(done_at), Some(prev_kind)) = (self.last_confirmed_at, self.last_step_kind)
            {
                if now.saturating_duration_since(done_at) < step_min_gap(prev_kind) {
                    return Ok(AutoCommand::Wait);
                }
            }
        }

        // A resumed game can contain enhancements applied while the assistant was stopped.
        // Read each newly dealt card before selecting any targets or discards.
        if self.inspect_effects
            && !board.shop
            && board.using.is_none()
            && board.selected == 0
            && !board.seal_menu
            && matches!(advice.action, "play" | "discard" | "seal" | "checkLevel")
        {
            for (i, card) in board.cards.iter().enumerate() {
                let occurrence = board.cards[..i].iter()
                    .filter(|c| (c.rank, c.suit) == (card.rank, card.suit))
                    .count();
                let key = (card.rank, card.suit, occurrence);
                if card.mark == 8 || self.inspected.contains(&key) {
                    continue;
                }
                let Some(&rect) = ui.cards.get(i) else {
                    return Ok(AutoCommand::Wait);
                };
                self.inspected.push(key);
                self.inspecting = Some(i);
                return Ok(AutoCommand::ParkCursor {
                    img_pt: card_click_point(rect),
                    summary: format!("核对 {} 的印记和效果", card.label()),
                    kind: StepKind::InspectCard(i),
                });
            }
        }
        if self.inspecting.take().is_some() {
            return Ok(AutoCommand::ParkCursor {
                img_pt: park_pt,
                summary: "手牌核对完毕，等待牌面稳定".into(),
                kind: StepKind::ParkForShop,
            });
        }

        // Resolve effective action (fall through if contact drag was skipped after failed retries).
        let effective_action = if advice.action == "sort"
            && self.skipped_contact_sort.as_ref() == Some(&sig.contact_names)
        {
            if board.shop {
                "next"
            } else {
                "play"
            }
        } else {
            advice.action
        };

        if effective_action != "checkLevel" {
            self.check_level_since = None;
        }

        // Dismiss lingering popups before actions that they could overlap or interfere with.
        let need_dismiss_hover = board.hover.is_some()
            && !matches!(effective_action, "sell" | "contact" | "wait")
            && (board.shop || matches!(effective_action, "sort"));
        if need_dismiss_hover {
            return Ok(self.record_click(
                now,
                sig,
                StepKind::DismissPopup,
                retry_count,
                retry_kind,
                park_pt,
                false,
                "关闭详情弹窗".into(),
            ));
        }

        if board.using.is_some() {
            self.opened_seal_slot = None;
            if !matches!(effective_action, "target" | "cancel") {
                return Ok(AutoCommand::Wait);
            }
        } else if matches!(effective_action, "target" | "cancel") {
            return Ok(AutoCommand::Wait);
        }
        let need_dismiss_seal = board.using.is_none()
            && (self.opened_seal_slot.is_some() || board.seal_menu)
            && !matches!(effective_action, "seal" | "sellSeal" | "wax" | "wait");
        if need_dismiss_seal {
            self.opened_seal_slot = None;
            return Ok(self.record_click(
                now,
                sig,
                StepKind::DismissPopup,
                retry_count,
                retry_kind,
                park_pt,
                false,
                "关闭印章菜单".into(),
            ));
        }

        match effective_action {
            "wait" => Ok(AutoCommand::Wait),

            "checkLevel" => {
                if let Some((idx, is_deselect)) =
                    next_card_toggle(advice.mask, board.selected, board.cards.len())
                {
                    let Some(&rect) = ui.cards.get(idx) else {
                        return Ok(AutoCommand::Wait);
                    };
                    let remaining_diff = (advice.mask ^ board.selected).count_ones();
                    let kind = if is_deselect {
                        StepKind::DeselectCard(idx)
                    } else {
                        StepKind::SelectCard(idx)
                    };
                    let label = board
                        .cards
                        .get(idx)
                        .map(|c| c.label())
                        .unwrap_or_else(|| format!("#{}", idx + 1));
                    return Ok(self.record_click(
                        now,
                        sig,
                        kind,
                        retry_count,
                        retry_kind,
                        card_click_point(rect),
                        remaining_diff == 1,
                        format!("选牌核对等级：{label}"),
                    ));
                }
                let since = *self.check_level_since.get_or_insert(now);
                if now.saturating_duration_since(since) >= Duration::from_millis(1800) {
                    self.check_level_since = None;
                    return Ok(AutoCommand::ClearPendingLevel);
                }
                Ok(AutoCommand::Wait)
            }

            "play" | "discard" | "target" => {
                if matches!(effective_action, "play" | "discard") && advice.mask == 0 {
                    return Ok(AutoCommand::Wait);
                }
                if let Some((idx, is_deselect)) =
                    next_card_toggle(advice.mask, board.selected, board.cards.len())
                {
                    let Some(&rect) = ui.cards.get(idx) else {
                        return Ok(AutoCommand::Wait);
                    };
                    let kind = if is_deselect {
                        StepKind::DeselectCard(idx)
                    } else {
                        StepKind::SelectCard(idx)
                    };
                    let label = board
                        .cards
                        .get(idx)
                        .map(|c| c.label())
                        .unwrap_or_else(|| format!("#{}", idx + 1));
                    let summary = if is_deselect {
                        format!("取消选中：{label}")
                    } else {
                        match effective_action {
                            "discard" => format!("选择弃牌：{label}"),
                            "target" => format!("选择用印目标：{label}"),
                            _ => format!("选择出牌：{label}"),
                        }
                    };
                    return Ok(self.record_click(
                        now,
                        sig,
                        kind,
                        retry_count,
                        retry_kind,
                        card_click_point(rect),
                        false,
                        summary,
                    ));
                }

                // All target cards match. For "play", drag-reorder scoring cards left-to-right if beneficial.
                if effective_action == "play"
                    && !advice.card_order.is_empty()
                    && self.skipped_card_order.as_ref().is_none_or(|(r, h, c)| {
                        *r != sig.round || *h != sig.hands || c != &sig.cards
                    })
                {
                    if let Some((from, to)) = next_card_drag(&advice.card_order, board.cards.len())
                    {
                        if let (Some(&from_r), Some(&to_r)) =
                            (ui.cards.get(from), ui.cards.get(to))
                        {
                            let from_pt = card_click_point(from_r);
                            let to_x = if from > to {
                                to_r[0] as f32 + to_r[2] as f32 * 0.25
                            } else {
                                to_r[0] as f32 + to_r[2] as f32 * 0.75
                            };
                            let to_pt = (to_x, from_pt.1);
                            let kind = StepKind::DragCard { from, to };
                            return Ok(self.record_drag(
                                now,
                                sig,
                                kind,
                                retry_count,
                                retry_kind,
                                from_pt,
                                to_pt,
                                16,
                                true,
                                format!("拖动调整手牌顺序（#{} → #{}）", from + 1, to + 1),
                            ));
                        }
                    }
                }

                let (btn_rect, kind, summary) = match effective_action {
                    "play" => (play_rect, StepKind::Play, format!("正在出牌：{}", advice.cards)),
                    "discard" => (
                        discard_rect,
                        StepKind::Discard,
                        format!("正在弃牌：{}", advice.cards),
                    ),
                    _ => (
                        confirm_rect,
                        StepKind::SealConfirm,
                        if advice.item.is_empty() {
                            "确认使用火漆印章".to_string()
                        } else {
                            format!("确认使用印章：{}", advice.item)
                        },
                    ),
                };
                Ok(self.record_click(
                    now,
                    sig,
                    kind,
                    retry_count,
                    retry_kind,
                    rect_center_f32(btn_rect),
                    true,
                    summary,
                ))
            }

            "cancel" => Ok(self.record_click(
                now,
                sig,
                StepKind::SealCancel,
                retry_count,
                retry_kind,
                rect_center_f32(cancel_rect),
                true,
                "取消使用火漆印章".into(),
            )),

            "seal" => {
                if let Some(use_rect) = buttons.use_rect {
                    if self.opened_seal_slot == Some(advice.slot) || board.seals.len() == 1 {
                        self.opened_seal_slot = None;
                        return Ok(self.record_click(
                            now,
                            sig,
                            StepKind::SealUse(advice.slot),
                            retry_count,
                            retry_kind,
                            rect_center_f32(use_rect),
                            true,
                            format!("点击使用印章：{}", advice.item),
                        ));
                    }
                }
                let Some(&seal_rect) = ui.seals.get(advice.slot) else {
                    return Ok(AutoCommand::Wait);
                };
                self.opened_seal_slot = Some(advice.slot);
                Ok(self.record_click(
                    now,
                    sig,
                    StepKind::SealOpen(advice.slot),
                    retry_count,
                    retry_kind,
                    rect_center_f32(seal_rect),
                    false,
                    format!("展开火漆印章：{}", advice.item),
                ))
            }

            "sellSeal" => {
                if let Some(sell_rect) = buttons.sell_rect {
                    if self.opened_seal_slot == Some(advice.slot) || board.seals.len() == 1 {
                        self.opened_seal_slot = None;
                        return Ok(self.record_click(
                            now,
                            sig,
                            StepKind::SealSell(advice.slot),
                            retry_count,
                            retry_kind,
                            rect_center_f32(sell_rect),
                            true,
                            format!("出售火漆印章：{}", advice.alternative),
                        ));
                    }
                }
                let Some(&seal_rect) = ui.seals.get(advice.slot) else {
                    return Ok(AutoCommand::Wait);
                };
                self.opened_seal_slot = Some(advice.slot);
                Ok(self.record_click(
                    now,
                    sig,
                    StepKind::SealOpen(advice.slot),
                    retry_count,
                    retry_kind,
                    rect_center_f32(seal_rect),
                    false,
                    format!("展开印章准备出售：{}", advice.alternative),
                ))
            }

            "sell" => {
                if board
                    .hover
                    .as_ref()
                    .is_some_and(|(s, _)| *s == advice.slot)
                {
                    if let Some(sell_rect) = buttons.contact_sell_rect {
                        return Ok(self.record_click(
                            now,
                            sig,
                            StepKind::ContactSell(advice.slot),
                            retry_count,
                            retry_kind,
                            rect_center_f32(sell_rect),
                            true,
                            format!("出售知情者：{}", advice.alternative),
                        ));
                    }
                    // Hover open but 出售 pill wasn't OCR'd yet; retry clicking contact or pause.
                    if retry_count >= 2 {
                        return Err(StopReason::SelectionUnconfirmed);
                    }
                }
                let Some(&contact_rect) = ui.contacts.get(advice.slot) else {
                    return Ok(AutoCommand::Wait);
                };
                Ok(self.record_click(
                    now,
                    sig,
                    StepKind::ContactOpen(advice.slot),
                    retry_count,
                    retry_kind,
                    rect_center_f32(contact_rect),
                    false,
                    format!("展开知情者准备出售：{}", advice.alternative),
                ))
            }

            "contact" => {
                if board
                    .hover
                    .as_ref()
                    .is_some_and(|(s, _)| *s == advice.slot)
                {
                    // Popup already open on target slot; dismiss once so next tick re-opens cleanly.
                    return Ok(self.record_click(
                        now,
                        sig,
                        StepKind::DismissPopup,
                        retry_count,
                        retry_kind,
                        park_pt,
                        false,
                        format!("刷新知情者 #{} 详情", advice.slot + 1),
                    ));
                }
                let Some(&contact_rect) = ui.contacts.get(advice.slot) else {
                    return Ok(AutoCommand::Wait);
                };
                Ok(self.record_click(
                    now,
                    sig,
                    StepKind::ContactOpen(advice.slot),
                    retry_count,
                    retry_kind,
                    rect_center_f32(contact_rect),
                    false,
                    format!("自动查看知情者 #{}", advice.slot + 1),
                ))
            }

            "wax" => {
                if (board.seal_menu || buttons.sell_rect.is_some())
                    && self.opened_seal_slot == Some(advice.slot)
                {
                    // Seal menu is already open for this slot yet the name was not read;
                    // dismiss once so the next tick re-opens cleanly instead of toggling closed.
                    self.opened_seal_slot = None;
                    return Ok(self.record_click(
                        now,
                        sig,
                        StepKind::DismissPopup,
                        retry_count,
                        retry_kind,
                        park_pt,
                        false,
                        format!("刷新火漆印章 #{} 详情", advice.slot + 1),
                    ));
                }
                let Some(&seal_rect) = ui.seals.get(advice.slot) else {
                    return Ok(AutoCommand::Wait);
                };
                self.opened_seal_slot = Some(advice.slot);
                Ok(self.record_click(
                    now,
                    sig,
                    StepKind::WaxOpen(advice.slot),
                    retry_count,
                    retry_kind,
                    rect_center_f32(seal_rect),
                    false,
                    format!("自动查看火漆印章 #{}", advice.slot + 1),
                ))
            }

            "buy" => {
                let Some(&buy_rect) = ui.buys.get(advice.slot) else {
                    return Ok(AutoCommand::Wait);
                };
                Ok(self.record_click(
                    now,
                    sig,
                    StepKind::Buy(advice.slot),
                    retry_count,
                    retry_kind,
                    rect_center_f32(buy_rect),
                    true,
                    format!("正在购买：{}", advice.item),
                ))
            }

            "refresh" => Ok(self.record_click(
                now,
                sig,
                StepKind::Refresh,
                retry_count,
                retry_kind,
                rect_center_f32(refresh_rect),
                true,
                "正在更换桌边服务商品".into(),
            )),

            "next" => Ok(self.record_click(
                now,
                sig,
                StepKind::Next,
                retry_count,
                retry_kind,
                rect_center_f32(next_rect),
                true,
                "正在进入下一回合".into(),
            )),

            "checkShop" => {
                if board.hover.is_some() {
                    return Ok(self.record_click(
                        now,
                        sig,
                        StepKind::DismissPopup,
                        retry_count,
                        retry_kind,
                        park_pt,
                        false,
                        "关闭弹窗以重新扫描商店".into(),
                    ));
                }
                if self
                    .skipped_shop_park
                    .as_ref()
                    .is_some_and(|(u, o)| *u == sig.unread && o == &sig.offer_slots)
                {
                    return Ok(AutoCommand::Wait);
                }
                let r = if retry_kind == Some(StepKind::ParkForShop) {
                    retry_count
                } else {
                    0
                };
                let summary = "移开鼠标以识别商店商品".to_string();
                self.pending = Some(PendingStep {
                    kind: StepKind::ParkForShop,
                    before: Some(sig),
                    sent_at: now,
                    retries: r,
                    parked_tooltip: false,
                    dismissed_blocking: false,
                    summary: summary.clone(),
                });
                self.last_step_kind = Some(StepKind::ParkForShop);
                self.last_action_summary = summary.clone();
                Ok(AutoCommand::ParkCursor {
                    img_pt: park_pt,
                    summary,
                    kind: StepKind::ParkForShop,
                })
            }

            "sort" => {
                let Some((from, to)) = next_contact_drag(&advice.order, board.contacts.len())
                else {
                    return Ok(AutoCommand::Wait);
                };
                let (Some(&from_r), Some(&to_r)) =
                    (ui.contacts.get(from), ui.contacts.get(to))
                else {
                    return Ok(AutoCommand::Wait);
                };
                let from_pt = rect_center_f32(from_r);
                let to_center = rect_center_f32(to_r);
                // Slightly bias past target center in drag direction so the slot snaps cleanly.
                let dy_bias = if from > to {
                    -(to_r[3] as f32 * 0.18)
                } else {
                    to_r[3] as f32 * 0.18
                };
                let to_pt = (to_center.0, (to_center.1 + dy_bias).max(1.0));
                let kind = StepKind::DragContact { from, to };
                Ok(self.record_drag(
                    now,
                    sig,
                    kind,
                    retry_count,
                    retry_kind,
                    from_pt,
                    to_pt,
                    16,
                    true,
                    format!("拖动知情者排序（#{} → #{}）", from + 1, to + 1),
                ))
            }

            _ => Ok(AutoCommand::Wait),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn record_click(
        &mut self,
        now: Instant,
        sig: BoardSig,
        kind: StepKind,
        retry_count: u8,
        retry_kind: Option<StepKind>,
        img_pt: (f32, f32),
        park_after: bool,
        summary: String,
    ) -> AutoCommand {
        let retries = if retry_kind == Some(kind) {
            retry_count
        } else {
            0
        };
        self.pending = Some(PendingStep {
            kind,
            before: Some(sig),
            sent_at: now,
            retries,
            parked_tooltip: false,
            dismissed_blocking: false,
            summary: summary.clone(),
        });
        self.last_step_kind = Some(kind);
        self.last_action_summary = summary.clone();
        AutoCommand::Click {
            img_pt,
            park_after,
            summary,
            kind,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn record_drag(
        &mut self,
        now: Instant,
        sig: BoardSig,
        kind: StepKind,
        retry_count: u8,
        retry_kind: Option<StepKind>,
        from: (f32, f32),
        to: (f32, f32),
        steps: usize,
        park_after: bool,
        summary: String,
    ) -> AutoCommand {
        let retries = if retry_kind == Some(kind) {
            retry_count
        } else {
            0
        };
        self.pending = Some(PendingStep {
            kind,
            before: Some(sig),
            sent_at: now,
            retries,
            parked_tooltip: false,
            dismissed_blocking: false,
            summary: summary.clone(),
        });
        self.last_step_kind = Some(kind);
        self.last_action_summary = summary.clone();
        AutoCommand::Drag {
            from,
            to,
            steps,
            park_after,
            summary,
            kind,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::minigame::redvine::rules::Contact;
    use crate::minigame::redvine::strategy::Offer;

    fn sample_layout() -> Layout {
        Layout {
            cards: (0..6)
                .map(|i| [600 + i * 140, 1234, 130, 227])
                .collect(),
            contacts: (0..4)
                .map(|i| [337, 210 + i * 85, 192, 80])
                .collect(),
            seals: vec![[2097, 276, 98, 148], [2199, 276, 98, 148]],
            buys: (0..4)
                .map(|s| [1032 + (s % 2) * 724, 686 + (s / 2) * 301, 215, 55])
                .collect(),
            ..Layout::default()
        }
    }

    fn plan_once(
        ap: &mut AutoPilot,
        now: Instant,
        advice: &Advice,
        board: &Board,
        ui: &Layout,
        buttons: SealButtons,
    ) -> Result<AutoCommand, StopReason> {
        ap.on_board(
            now,
            advice,
            board,
            ui,
            buttons,
            [1420, 1040, 430, 80],
            [705, 1040, 430, 80],
            [1390, 1430, 425, 85],
            [744, 1430, 415, 85],
            [744, 1410, 424, 79],
            [1392, 1410, 424, 79],
            (1960.0, 1130.0),
        )
    }

    #[test]
    fn deselects_stray_cards_before_selecting_to_respect_5_card_cap() {
        // 5 cards already selected (bits 0..5), target wants bits 1..6 (drop 0, add 5).
        assert_eq!(next_card_toggle(0b111110, 0b011111, 8), Some((0, true)));
        // Once bit 0 is deselected, next toggle selects bit 5.
        assert_eq!(next_card_toggle(0b111110, 0b011110, 8), Some((5, false)));
        // Exact match -> None.
        assert_eq!(next_card_toggle(0b111110, 0b111110, 8), None);
    }

    #[test]
    fn play_selects_cards_drags_card_order_and_clicks_play() {
        let mut ap = AutoPilot::new();
        let ui = sample_layout();
        let t0 = Instant::now();
        let mut board = Board {
            round: 2,
            rounds: 12,
            hands: 4,
            discards: 3,
            cards: (0..6)
                .map(|i| Card {
                    rank: 14 - i as u8,
                    suit: 0,
                    ..Default::default()
                })
                .collect(),
            selected: 0b0001, // stray card 0 selected
            ..Board::default()
        };
        let advice = Advice {
            action: "play",
            mask: 0b0110, // wants cards 1 & 2
            card_order: vec![2, 1], // wants card 2 left of card 1
            cards: "❄K ❄Q".into(),
            ..Default::default()
        };

        // Step 1: Deselect stray card 0 first.
        let cmd1 = plan_once(&mut ap, t0, &advice, &board, &ui, SealButtons::default()).unwrap();
        assert!(matches!(cmd1, AutoCommand::Click { kind: StepKind::DeselectCard(0), .. }));

        // Before confirmation: Wait (no duplicate click).
        let wait1 = plan_once(&mut ap, t0 + Duration::from_millis(120), &advice, &board, &ui, SealButtons::default()).unwrap();
        assert_eq!(wait1, AutoCommand::Wait);

        // Board confirms card 0 deselected -> Step 2: Select card 1.
        board.selected = 0;
        let t1 = t0 + Duration::from_millis(200);
        let cmd2 = plan_once(&mut ap, t1, &advice, &board, &ui, SealButtons::default()).unwrap();
        // Post-confirmation pacing gate: brief Wait at t1, then SelectCard(1) after min_gap.
        assert_eq!(cmd2, AutoCommand::Wait);
        let cmd2b = plan_once(&mut ap, t1 + Duration::from_millis(90), &advice, &board, &ui, SealButtons::default()).unwrap();
        assert!(matches!(cmd2b, AutoCommand::Click { kind: StepKind::SelectCard(1), .. }));

        // Confirm card 1 -> Step 3: Select card 2.
        board.selected = 0b0010;
        let t2 = t1 + Duration::from_millis(220);
        assert_eq!(plan_once(&mut ap, t2, &advice, &board, &ui, SealButtons::default()).unwrap(), AutoCommand::Wait);
        let cmd3 = plan_once(&mut ap, t2 + Duration::from_millis(90), &advice, &board, &ui, SealButtons::default()).unwrap();
        assert!(matches!(cmd3, AutoCommand::Click { kind: StepKind::SelectCard(2), .. }));

        // Confirm card 2 -> Step 4: Drag card 2 left to card 1's slot.
        board.selected = 0b0110;
        let t3 = t2 + Duration::from_millis(220);
        assert_eq!(plan_once(&mut ap, t3, &advice, &board, &ui, SealButtons::default()).unwrap(), AutoCommand::Wait);
        let cmd4 = plan_once(&mut ap, t3 + Duration::from_millis(90), &advice, &board, &ui, SealButtons::default()).unwrap();
        assert!(matches!(
            cmd4,
            AutoCommand::Drag {
                kind: StepKind::DragCard { from: 2, to: 1 },
                park_after: true,
                ..
            }
        ));

        // Cards swapped -> card_order now empty -> Step 5: Click Play!
        board.cards.swap(1, 2);
        let mut advice_done = advice.clone();
        advice_done.card_order.clear();
        let t4 = t3 + Duration::from_millis(300);
        assert_eq!(plan_once(&mut ap, t4, &advice_done, &board, &ui, SealButtons::default()).unwrap(), AutoCommand::Wait);
        let cmd5 = plan_once(&mut ap, t4 + Duration::from_millis(180), &advice_done, &board, &ui, SealButtons::default()).unwrap();
        assert!(matches!(cmd5, AutoCommand::Click { kind: StepKind::Play, park_after: true, .. }));
    }

    #[test]
    fn seal_two_step_open_then_use_then_target_confirm() {
        let mut ap = AutoPilot::new();
        let ui = sample_layout();
        let t0 = Instant::now();
        let mut board = Board {
            round: 6,
            rounds: 12,
            hands: 4,
            seals: vec!["矫饰", "溢流"],
            cards: vec![Card { rank: 11, suit: 1, ..Default::default() }],
            ..Board::default()
        };
        let advice = Advice {
            action: "seal",
            slot: 0,
            item: "矫饰".into(),
            ..Default::default()
        };

        // Step 1: Click seal slot 0 to open seal menu.
        let c1 = plan_once(&mut ap, t0, &advice, &board, &ui, SealButtons::default()).unwrap();
        assert!(matches!(c1, AutoCommand::Click { kind: StepKind::SealOpen(0), park_after: false, .. }));

        // Step 2: Seal menu opens with 使用 button -> clicks 使用.
        let btns = SealButtons {
            use_rect: Some([2046, 514, 192, 58]),
            sell_rect: Some([2046, 440, 192, 52]),
            contact_sell_rect: None,
        };
        let t1 = t0 + Duration::from_millis(200);
        assert_eq!(plan_once(&mut ap, t1, &advice, &board, &ui, btns).unwrap(), AutoCommand::Wait);
        let c2 = plan_once(&mut ap, t1 + Duration::from_millis(180), &advice, &board, &ui, btns).unwrap();
        assert!(matches!(c2, AutoCommand::Click { kind: StepKind::SealUse(0), park_after: true, .. }));

        // Step 3: Entered targeting mode -> select card 0 -> click confirm.
        board.using = Some(0);
        board.seal_menu = true;
        let target_advice = Advice {
            action: "target",
            slot: 0,
            item: "矫饰".into(),
            mask: 0b1,
            ..Default::default()
        };
        let t2 = t1 + Duration::from_millis(400);
        assert_eq!(plan_once(&mut ap, t2, &target_advice, &board, &ui, SealButtons::default()).unwrap(), AutoCommand::Wait);
        let c3 = plan_once(&mut ap, t2 + Duration::from_millis(180), &target_advice, &board, &ui, SealButtons::default()).unwrap();
        assert!(matches!(c3, AutoCommand::Click { kind: StepKind::SelectCard(0), .. }));

        board.selected = 0b1;
        let t3 = t2 + Duration::from_millis(350);
        assert_eq!(plan_once(&mut ap, t3, &target_advice, &board, &ui, SealButtons::default()).unwrap(), AutoCommand::Wait);
        let c4 = plan_once(&mut ap, t3 + Duration::from_millis(100), &target_advice, &board, &ui, SealButtons::default()).unwrap();
        assert!(matches!(c4, AutoCommand::Click { kind: StepKind::SealConfirm, park_after: true, .. }));
    }

    #[test]
    #[ignore = "Set REDVINE_TRACE to a diagnostic JSONL with target selection and round transitions"]
    fn replay_recorded_targets_and_transitions() {
        use std::io::BufRead;
        let file = std::fs::File::open(std::env::var_os("REDVINE_TRACE").unwrap()).unwrap();
        let mut target_frames = 0;
        let mut rejected_stale = 0;
        let mut starts = 0;
        let mut title = String::new();
        let mut tap = String::new();
        let mut sessions = 0;
        for line in std::io::BufReader::new(file).lines() {
            let record: serde_json::Value = serde_json::from_str(&line.unwrap()).unwrap();
            let d = &record["data"];
            match record["event"].as_str().unwrap() {
                "session" => {
                    sessions += 1;
                    title.clear();
                    tap.clear();
                }
                "ocr" => {
                    let text = if d["rejected"] == true {
                        ""
                    } else {
                        d["text"].as_str().unwrap()
                    };
                    match (d["rect"][0].as_u64(), d["rect"][1].as_u64()) {
                        (Some(440), Some(730)) => title = text.into(),
                        (Some(1080), Some(1418)) => tap = text.into(),
                        _ => {}
                    }
                }
                "transition" if d["type"] == "Cutscene(RoundStart)" => {
                    let tr = classify_transition_texts(&title, "", &tap, &[], "", 0, 0, false);
                    if tap.chars().count() < 4 {
                        assert_eq!(tr, Transition::Animating);
                        rejected_stale += 1;
                    } else if tap.contains("继续") {
                        assert_eq!(tr, Transition::Cutscene(CutsceneKind::RoundStart));
                        starts += 1;
                    }
                }
                "board" if d["advice"]["action"] == "target" => {
                    let b = &d["board"];
                    let board = Board {
                        using: serde_json::from_value(b["using"].clone()).unwrap(),
                        seal_menu: b["seal_menu"].as_bool().unwrap(),
                        cards: serde_json::from_value(b["cards"].clone()).unwrap(),
                        selected: b["selected"].as_u64().unwrap() as u32,
                        ..Default::default()
                    };
                    let ui = Layout {
                        cards: serde_json::from_value(d["layout"]["cards"].clone()).unwrap(),
                        ..Default::default()
                    };
                    let advice = Advice {
                        action: "target",
                        mask: d["advice"]["mask"].as_u64().unwrap() as u32,
                        ..Default::default()
                    };
                    let cmd = plan_once(
                        &mut AutoPilot::new(),
                        Instant::now(),
                        &advice,
                        &board,
                        &ui,
                        SealButtons::default(),
                    )
                    .unwrap();
                    match cmd {
                        AutoCommand::Click {
                            kind: StepKind::SelectCard(i),
                            ..
                        } => assert_eq!(
                            next_card_toggle(advice.mask, board.selected, board.cards.len()),
                            Some((i, false))
                        ),
                        AutoCommand::Click {
                            kind: StepKind::SealConfirm,
                            ..
                        } => assert_eq!(advice.mask, board.selected),
                        AutoCommand::Click {
                            kind: StepKind::DeselectCard(i),
                            ..
                        } => assert_eq!(
                            next_card_toggle(advice.mask, board.selected, board.cards.len()),
                            Some((i, true))
                        ),
                        other => panic!("unexpected targeting command {other:?}"),
                    }
                    target_frames += 1;
                }
                _ => {}
            }
        }
        println!("{sessions} sessions, {target_frames} target frames, {rejected_stale} stale titles, {starts} start frames");
        assert!(target_frames > 0 && rejected_stale > 0 && starts > 0);
    }

    #[test]
    fn inspection_only_moves_cursor_once_per_new_card_before_discard() {
        let ui = sample_layout();
        let mut ap = AutoPilot::new();
        ap.inspect_effects = true;
        let mut b = Board {
            round: 11,
            discards: 3,
            cards: vec![
                Card { rank: 12, suit: 1, ..Default::default() },
                Card { rank: 10, suit: 1, ..Default::default() },
            ],
            ..Default::default()
        };
        let a = Advice { action: "discard", mask: 2, ..Default::default() };
        let t = Instant::now();
        for i in 0..2 {
            let cmd = plan_once(&mut ap, t, &a, &b, &ui, SealButtons::default()).unwrap();
            assert!(matches!(cmd, AutoCommand::ParkCursor {kind: StepKind::InspectCard(j), ..} if i == j));
            b.cards[0].extra = 2;
        }
        let cmd = plan_once(&mut ap, t, &a, &b, &ui, SealButtons::default()).unwrap();
        assert!(matches!(cmd, AutoCommand::ParkCursor { kind: StepKind::ParkForShop, .. }));
        let cmd = plan_once(&mut ap, t, &a, &b, &ui, SealButtons::default()).unwrap();
        assert!(matches!(cmd, AutoCommand::Click { kind: StepKind::SelectCard(1), .. }));
    }

    #[test]
    fn multi_target_seal_never_dismisses_or_plays_through_targeting() {
        let ui = sample_layout();
        let park = (1960., 1130.);
        let mut board = Board {
            cards: vec![Card::default(); 6],
            seals: vec!["矫饰", "赋权"],
            using: Some(1),
            seal_menu: true,
            ..Default::default()
        };
        for (name, mask) in [("矫饰", 2), ("赋权", 3), ("结晶", 21)] {
            board.seals[1] = name;
            board.selected = 0;
            let mut ap = AutoPilot::new();
            ap.inspect_effects = true;
            ap.opened_seal_slot = Some(1);
            let mut t = Instant::now();
            let mut advice = Advice { action: "target", item: name.into(), mask, slot: 1, ..Default::default() };
            for idx in indices(mask) {
                let command = plan_once(&mut ap, t, &advice, &board, &ui, SealButtons::default()).unwrap();
                assert!(matches!(command, AutoCommand::Click {kind: StepKind::SelectCard(i), ..} if i == idx));
                board.selected |= 1 << idx;
                t += Duration::from_millis(120);
                assert_eq!(ap.on_non_board(t, Transition::Animating, park).unwrap(), AutoCommand::Wait);
                assert_eq!(
                    plan_once(&mut ap, t, &advice, &board, &ui, SealButtons::default()).unwrap(),
                    AutoCommand::Wait
                );
                t += Duration::from_millis(100);
            }
            let cmd = plan_once(&mut ap, t, &advice, &board, &ui, SealButtons::default()).unwrap();
            assert!(matches!(cmd, AutoCommand::Click { kind: StepKind::SealConfirm, .. }));
            let mut ap = AutoPilot::new();
            advice.action = "play";
            assert_eq!(
                plan_once(&mut ap, t, &advice, &board, &ui, SealButtons::default()).unwrap(),
                AutoCommand::Wait
            );
            advice.action = "cancel";
            let cmd = plan_once(&mut ap, t, &advice, &board, &ui, SealButtons::default()).unwrap();
            assert!(matches!(cmd, AutoCommand::Click { kind: StepKind::SealCancel, .. }));
        }
    }

    #[test]
    fn no_target_seal_finishes_when_inventory_shrinks() {
        let mut ap = AutoPilot::new();
        let mut board =
            Board { seals: vec!["赋权", "溢流"], money: 37, seal_menu: true, ..Default::default() };
        let ui = sample_layout();
        let t = Instant::now();
        ap.opened_seal_slot = Some(1);
        let a = Advice { action: "seal", slot: 1, item: "溢流".into(), ..Default::default() };
        let btn = SealButtons { use_rect: Some([2100, 510, 190, 60]), ..Default::default() };
        assert!(matches!(
            plan_once(&mut ap, t, &a, &board, &ui, btn).unwrap(),
            AutoCommand::Click { kind: StepKind::SealUse(1), .. }
        ));
        board.seals.pop();
        board.seal_menu = false;
        board.money = 57;
        let next = Advice { action: "seal", item: "赋权".into(), ..Default::default() };
        assert_eq!(
            plan_once(&mut ap, t + Duration::from_millis(200), &next, &board, &ui, SealButtons::default())
                .unwrap(),
            AutoCommand::Wait
        );
        assert!(matches!(
            plan_once(&mut ap, t + Duration::from_millis(400), &next, &board, &ui, SealButtons::default())
                .unwrap(),
            AutoCommand::Click { kind: StepKind::SealOpen(0), .. }
        ));
    }

    #[test]
    fn stale_round_title_during_scoring_and_seal_animation_cannot_click() {
        for tap in ["", "229", "765", "i"] {
            assert_eq!(
                classify_transition_texts("回合开始", "回合6/14冷", tap, &[], "", 6, 14, false),
                Transition::Animating
            );
        }
        for tap in ["点击空自处继续", "点击空处继续", "点击自处继续", "點擊空白處繼續"]
        {
            assert_eq!(
                classify_transition_texts("回合开始饮", "", tap, &[], "", 6, 14, false),
                Transition::Cutscene(CutsceneKind::RoundStart)
            );
            assert_eq!(
                classify_transition_texts("回合开始", "", tap, &[], "本次出牌得分", 6, 14, false),
                Transition::Animating
            );
        }
    }

    #[test]
    fn transient_missing_board_does_not_repeat_discard() {
        let mut ap = AutoPilot::new();
        let ui = sample_layout();
        let t = Instant::now();
        let a = Advice { action: "discard", mask: 1, ..Default::default() };
        let mut b = Board { selected: 1, discards: 3, cards: vec![Card::default()], ..Default::default() };
        assert!(matches!(
            plan_once(&mut ap, t, &a, &b, &ui, SealButtons::default()).unwrap(),
            AutoCommand::Click { kind: StepKind::Discard, .. }
        ));
        assert_eq!(
            ap.on_non_board(t + Duration::from_millis(100), Transition::Animating, (0., 0.)).unwrap(),
            AutoCommand::Wait
        );
        assert_eq!(
            plan_once(&mut ap, t + Duration::from_millis(304), &a, &b, &ui, SealButtons::default()).unwrap(),
            AutoCommand::Wait
        );
        b.discards -= 1;
        b.selected = 0;
        assert_eq!(
            plan_once(&mut ap, t + Duration::from_millis(910), &a, &b, &ui, SealButtons::default()).unwrap(),
            AutoCommand::Wait
        );
        assert!(ap.pending.is_none());
    }

    #[test]
    fn contact_sort_drags_and_falls_through_after_repeated_drag_failure() {
        let mut ap = AutoPilot::new();
        let ui = sample_layout();
        let mut t = Instant::now();
        let board = Board {
            shop: true,
            round: 4,
            rounds: 12,
            money: 15,
            contacts: vec![
                Contact { name: "亲与爱", ..Default::default() },
                Contact { name: "同乐之冠", ..Default::default() },
            ],
            ..Board::default()
        };
        let advice = Advice {
            action: "sort",
            order: vec![1, 0],
            shop: true,
            ..Default::default()
        };

        // Attempt 0, 1, 2 fail to move contacts (timeout each time).
        for _ in 0..3 {
            let cmd = plan_once(&mut ap, t, &advice, &board, &ui, SealButtons::default()).unwrap();
            assert!(matches!(
                cmd,
                AutoCommand::Drag {
                    kind: StepKind::DragContact { from: 1, to: 0 },
                    ..
                }
            ));
            t += Duration::from_millis(1400);
        }
        // After 3 attempts, AutoPilot skips sort for this roster and clicks Next cleanly.
        let fallback = plan_once(&mut ap, t, &advice, &board, &ui, SealButtons::default()).unwrap();
        assert!(matches!(fallback, AutoCommand::Click { kind: StepKind::Next, .. }));
    }

    #[test]
    fn shop_dismisses_contact_hover_before_buying_and_sells_contact_in_two_steps() {
        let mut ap = AutoPilot::new();
        let ui = sample_layout();
        let t0 = Instant::now();
        let mut board = Board {
            shop: true,
            round: 5,
            rounds: 12,
            money: 30,
            contacts: vec![Contact { name: "同乐之冠", sell: 3, ..Default::default() }],
            offers: vec![Offer { name: "安可", price: 6, extra: 0, slot: 0 }],
            hover: Some((0, "detail".into())),
            ..Board::default()
        };
        let buy_advice = Advice {
            action: "buy",
            slot: 0,
            item: "安可".into(),
            shop: true,
            ..Default::default()
        };

        // Hover open in shop -> dismiss popup first before clicking buy slot 0.
        let c1 = plan_once(&mut ap, t0, &buy_advice, &board, &ui, SealButtons::default()).unwrap();
        assert!(matches!(c1, AutoCommand::Click { kind: StepKind::DismissPopup, .. }));

        // Popup dismissed -> click buy slot 0.
        board.hover = None;
        let t1 = t0 + Duration::from_millis(200);
        assert_eq!(plan_once(&mut ap, t1, &buy_advice, &board, &ui, SealButtons::default()).unwrap(), AutoCommand::Wait);
        let c2 = plan_once(&mut ap, t1 + Duration::from_millis(130), &buy_advice, &board, &ui, SealButtons::default()).unwrap();
        assert!(matches!(c2, AutoCommand::Click { kind: StepKind::Buy(0), park_after: true, .. }));

        // Sell contact flow: open slot 0, then click 出售 pill.
        let sell_advice = Advice {
            action: "sell",
            slot: 0,
            alternative: "同乐之冠".into(),
            shop: true,
            ..Default::default()
        };
        board.money = 24;
        board.offers.clear();
        let t2 = t1 + Duration::from_millis(400);
        assert_eq!(plan_once(&mut ap, t2, &sell_advice, &board, &ui, SealButtons::default()).unwrap(), AutoCommand::Wait);
        let c3 = plan_once(&mut ap, t2 + Duration::from_millis(180), &sell_advice, &board, &ui, SealButtons::default()).unwrap();
        assert!(matches!(c3, AutoCommand::Click { kind: StepKind::ContactOpen(0), .. }));

        board.hover = Some((0, "detail".into()));
        let btns = SealButtons {
            contact_sell_rect: Some([578, 426, 160, 44]),
            ..Default::default()
        };
        let t3 = t2 + Duration::from_millis(400);
        assert_eq!(plan_once(&mut ap, t3, &sell_advice, &board, &ui, btns).unwrap(), AutoCommand::Wait);
        let c4 = plan_once(&mut ap, t3 + Duration::from_millis(180), &sell_advice, &board, &ui, btns).unwrap();
        assert!(matches!(c4, AutoCommand::Click { kind: StepKind::ContactSell(0), park_after: true, .. }));
    }

    #[test]
    fn cutscene_and_end_of_run_classifier_handles_all_screens_safely() {
        // Mid-run Round Start (Simplified & Traditional)
        assert_eq!(
            classify_transition_texts("回合开始", "回合5/12", "点击空白处继续", &[], "", 5, 12, false),
            Transition::Cutscene(CutsceneKind::RoundStart)
        );
        assert_eq!(
            classify_transition_texts("回合開始", "回合6/12", "點擊空白處繼續", &[], "", 6, 12, false),
            Transition::Cutscene(CutsceneKind::RoundStart)
        );

        // Mid-run Round Win
        assert_eq!(
            classify_transition_texts("竞秘成功", "回合5/12", "点击空白处继续", &[], "", 5, 12, false),
            Transition::Cutscene(CutsceneKind::RoundWin { final_round: false })
        );

        // Final-round Win (12/12)
        assert_eq!(
            classify_transition_texts("竞秘成功", "回合12/12", "点击空白处继续", &[], "", 12, 12, false),
            Transition::Cutscene(CutsceneKind::RoundWin { final_round: true })
        );

        assert_eq!(
            classify_transition_texts("竞秘成功", "回合14/14茶", "", &[], "", 14, 14, false),
            Transition::RunEnded("整局已通关")
        );
        assert_eq!(
            classify_transition_texts("竞秘成功", "回合14/14", "", &["结算", "红藤尽头"], "", 14, 14, false),
            Transition::RunEnded("整局已结束")
        );
        // After final round cleared, generic 点击空白处继续 must stop the run, NOT click through!
        assert_eq!(
            classify_transition_texts("", "", "点击空白处继续", &[], "", 12, 12, true),
            Transition::RunEnded("整局已通关")
        );

        // Defeat banner must NEVER click
        assert_eq!(
            classify_transition_texts("竞秘失败", "回合7/12", "点击空白处继续", &[], "", 7, 12, false),
            Transition::RunEnded("挑战失败")
        );

        // Endless / Victory / Play-again button must stop cleanly
        assert_eq!(
            classify_transition_texts("", "", "", &["无尽模式", "结束对局"], "", 12, 12, false),
            Transition::RunEnded("整局已结束")
        );

        // Scoring animation popup must wait
        assert_eq!(
            classify_transition_texts("", "", "", &[], "本次出牌得分", 5, 12, false),
            Transition::Animating
        );
    }

    #[test]
    fn uncertain_score_never_clicks_or_exits_and_a_real_departure_times_out() {
        let mut ap = AutoPilot::new();
        let t = Instant::now();
        let park = (1960., 1130.);
        ap.inspecting = Some(2);
        for second in [0, 1, 25, 26, 61, 120] {
            assert_eq!(
                ap.on_non_board(t + Duration::from_secs(second), Transition::ScorePending, park),
                Ok(AutoCommand::Wait)
            );
        }
        assert!(ap.live_non_board_summary(Transition::ScorePending).contains("我方分数"));
        ap.inspecting = None;
        let left = t + Duration::from_secs(121);
        assert_eq!(ap.on_non_board(left, Transition::Animating, park), Ok(AutoCommand::Wait));
        assert_eq!(
            ap.on_non_board(left + Duration::from_secs(25), Transition::Animating, park),
            Err(StopReason::SceneExited)
        );
    }

    #[test]
    fn six_slot_roster_advances_after_an_unsellable_popup() {
        let mut ap = AutoPilot::new();
        let mut ui = sample_layout();
        ui.contacts = (0..6)
            .map(|i| [337, observe::contact_center_y(i, 6, false) - 40, 192, 80])
            .collect();
        let mut b = Board { contacts: vec![Contact::default(); 6], ..Default::default() };
        let mut a = Advice { action: "contact", slot: 2, ..Default::default() };
        let t = Instant::now();
        let cmd = plan_once(&mut ap, t, &a, &b, &ui, SealButtons::default()).unwrap();
        assert!(matches!(cmd, AutoCommand::Click { kind: StepKind::ContactOpen(2), img_pt: (433., 395.), .. }));
        b.contacts[2] = Contact { name: "长风之冠", extra: 5, ..Default::default() };
        b.hover = Some((2, "羽毛花色传闻计".into()));
        a.slot = 3;
        let seen = t + Duration::from_millis(120);
        assert_eq!(plan_once(&mut ap, seen, &a, &b, &ui, SealButtons::default()).unwrap(), AutoCommand::Wait);
        let cmd = plan_once(&mut ap, seen + Duration::from_millis(180), &a, &b, &ui, SealButtons::default()).unwrap();
        assert!(matches!(cmd, AutoCommand::Click { kind: StepKind::ContactOpen(3), img_pt: (433., 468.), .. }));
    }

    #[test]
    fn non_board_cutscene_debounces_two_frames_and_run_ended_stops() {
        let mut ap = AutoPilot::new();
        let t0 = Instant::now();
        let park = (1960.0, 1130.0);

        // Frame 1 of RoundStart -> Wait (debounce)
        assert_eq!(
            ap.on_non_board(t0, Transition::Cutscene(CutsceneKind::RoundStart), park).unwrap(),
            AutoCommand::Wait
        );
        // Frame 2 of RoundStart -> Click neutral blank!
        let cmd = ap
            .on_non_board(
                t0 + Duration::from_millis(80),
                Transition::Cutscene(CutsceneKind::RoundStart),
                park,
            )
            .unwrap();
        assert!(matches!(
            cmd,
            AutoCommand::Click {
                kind: StepKind::Cutscene(CutsceneKind::RoundStart),
                ..
            }
        ));

        // End of run: 2 consecutive frames -> Err(StopReason::RunEnded)
        assert_eq!(
            ap.on_non_board(t0 + Duration::from_millis(500), Transition::RunEnded("挑战失败"), park).unwrap(),
            AutoCommand::Wait
        );
        assert_eq!(
            ap.on_non_board(t0 + Duration::from_millis(580), Transition::RunEnded("挑战失败"), park),
            Err(StopReason::RunEnded)
        );
    }

    #[test]
    fn non_board_recovers_from_blocking_popup_and_lingering_seal_menu() {
        let mut ap = AutoPilot::new();
        let ui = sample_layout();
        let t0 = Instant::now();
        let park = (1960.0, 1130.0);

        // 1. Resuming when a lingering seal menu hides the seal counter -> dismiss after 2 frames.
        assert_eq!(
            ap.on_non_board(t0, Transition::BlockingPopup, park).unwrap(),
            AutoCommand::Wait
        );
        let dismiss = ap
            .on_non_board(t0 + Duration::from_millis(80), Transition::BlockingPopup, park)
            .unwrap();
        assert!(matches!(
            dismiss,
            AutoCommand::Click {
                kind: StepKind::DismissPopup,
                ..
            }
        ));

        // 2. ContactOpen causes board to vanish -> parks cursor at >420ms, then dismisses popup at >2.2s.
        let board = Board {
            shop: true,
            money: 6,
            contacts: vec![Contact::default()],
            ..Board::default()
        };
        let advice = Advice {
            action: "contact",
            slot: 0,
            shop: true,
            ..Default::default()
        };
        let t1 = t0 + Duration::from_secs(2);
        let open = plan_once(&mut ap, t1, &advice, &board, &ui, SealButtons::default()).unwrap();
        assert!(matches!(open, AutoCommand::Click { kind: StepKind::ContactOpen(0), .. }));
        assert!(ap.live_board_summary(&advice, &board).contains("等待确认"));

        let park_cmd = ap
            .on_non_board(t1 + Duration::from_millis(500), Transition::Animating, park)
            .unwrap();
        assert!(matches!(park_cmd, AutoCommand::ParkCursor { .. }));
        let recover_cmd = ap
            .on_non_board(t1 + Duration::from_millis(2400), Transition::Animating, park)
            .unwrap();
        assert!(matches!(
            recover_cmd,
            AutoCommand::Click {
                kind: StepKind::DismissPopup,
                ..
            }
        ));
    }

    #[test]
    fn check_shop_parks_once_then_waits_without_looping() {
        let mut ap = AutoPilot::new();
        let ui = sample_layout();
        let mut t = Instant::now();
        let board = Board {
            shop: true,
            money: 6,
            unread: 0b0001,
            offers: vec![Offer { name: "五月拉格", price: 3, extra: 0, slot: 1 }],
            ..Board::default()
        };
        let advice = Advice {
            action: "checkShop",
            slot: 0,
            shop: true,
            ..Default::default()
        };
        // Exhaust 3 park attempts (0, 1, 2) -> then Wait without looping forever.
        for _ in 0..3 {
            let cmd = plan_once(&mut ap, t, &advice, &board, &ui, SealButtons::default()).unwrap();
            assert!(matches!(cmd, AutoCommand::ParkCursor { kind: StepKind::ParkForShop, .. }));
            t += Duration::from_millis(1000);
        }
        assert_eq!(
            plan_once(&mut ap, t, &advice, &board, &ui, SealButtons::default()).unwrap(),
            AutoCommand::Wait
        );
        assert_eq!(
            plan_once(
                &mut ap,
                t + Duration::from_millis(500),
                &advice,
                &board,
                &ui,
                SealButtons::default(),
            )
            .unwrap(),
            AutoCommand::Wait
        );
    }

    #[test]
    fn wax_open_refreshes_when_seal_menu_already_open() {
        let mut ap = AutoPilot::new();
        let ui = sample_layout();
        let t0 = Instant::now();
        let mut board = Board {
            shop: true,
            money: 6,
            seals: vec!["", ""],
            ..Board::default()
        };
        let advice = Advice {
            action: "wax",
            slot: 0,
            shop: true,
            ..Default::default()
        };
        let c1 = plan_once(&mut ap, t0, &advice, &board, &ui, SealButtons::default()).unwrap();
        assert!(matches!(c1, AutoCommand::Click { kind: StepKind::WaxOpen(0), .. }));

        // Seal menu opened yet name stayed empty -> dismiss to refresh instead of toggling closed.
        board.seal_menu = true;
        let t1 = t0 + Duration::from_millis(200);
        assert_eq!(
            plan_once(&mut ap, t1, &advice, &board, &ui, SealButtons::default()).unwrap(),
            AutoCommand::Wait
        );
        let c2 = plan_once(
            &mut ap,
            t1 + Duration::from_millis(200),
            &advice,
            &board,
            &ui,
            SealButtons::default(),
        )
        .unwrap();
        assert!(matches!(c2, AutoCommand::Click { kind: StepKind::DismissPopup, .. }));
    }

    #[test]
    #[ignore = "Set REDVINE_AUTO_FRAMES to extracted video frames dir and REDVINE_OCR_DIR to OCR dir"]
    fn real_video_frames_verify_cutscenes_and_popup_buttons() {
        let frames_dir = std::path::PathBuf::from(std::env::var_os("REDVINE_AUTO_FRAMES").unwrap());
        let ocr_dir = std::path::PathBuf::from(std::env::var_os("REDVINE_OCR_DIR").unwrap());
        let mut ocr = crate::minigame::redvine::ocr::Ocr::open(&ocr_dir).unwrap();

        // 1. Round Start cutscene (t_01_5.png and t_45_2.png) at native 16:10 AND resized 16:9 1920x1080
        for file in ["t_01_5.png", "t_45_2.png"] {
            let img = image::open(frames_dir.join(file)).unwrap().to_rgba8();
            let mut v = View::new(&img, &mut ocr);
            assert_eq!(
                detect_transition(&mut v, true, 5, 12, false),
                Transition::Cutscene(CutsceneKind::RoundStart),
                "native {file}"
            );
            // Crop/resize to 1920x1080 (simulating 16:9 viewport)
            let resized = image::imageops::resize(&img, 1920, 1200, image::imageops::FilterType::Triangle);
            let mut v1610 = View::new(&resized, &mut ocr);
            assert_eq!(
                detect_transition(&mut v1610, true, 5, 12, false),
                Transition::Cutscene(CutsceneKind::RoundStart),
                "1920x1200 {file}"
            );
        }

        // 2. Round Win settlement cutscene (t_26_8.png and t_27_2.png)
        for file in ["t_26_8.png", "t_27_2.png"] {
            let img = image::open(frames_dir.join(file)).unwrap().to_rgba8();
            let mut v = View::new(&img, &mut ocr);
            assert_eq!(
                detect_transition(&mut v, true, 5, 12, false),
                Transition::Cutscene(CutsceneKind::RoundWin { final_round: false }),
                "native {file}"
            );
        }

        // 3. Scoring animation frame (t_19_5.png) must stay Animating (NEVER click!)
        {
            let img = image::open(frames_dir.join("t_19_5.png")).unwrap().to_rgba8();
            let mut v = View::new(&img, &mut ocr);
            assert_eq!(
                detect_transition(&mut v, true, 5, 12, false),
                Transition::Animating,
                "scoring frame must not trigger cutscene click"
            );
        }

        // 4. Seal menu frames (t_47_2.png unhovered AND t_47_5.png hovered): must detect BOTH 使用 and 出售!
        for file in ["t_47_2.png", "t_47_5.png"] {
            let img = image::open(frames_dir.join(file)).unwrap().to_rgba8();
            let mut v = View::new(&img, &mut ocr);
            let raw_use = v.ocr.line(v.img, v.top([2046, 510, 200, 62]));
            let raw_sell = v.ocr.line(v.img, v.top([2034, 436, 226, 56]));
            println!("{file}: raw_sell={raw_sell:?} raw_use={raw_use:?}");
            let use_btn = find_seal_button(&mut v, 0, 1, false, true);
            assert!(use_btn.is_some(), "{file} must detect seal 使用 button");
            let sell_btn = find_seal_button(&mut v, 0, 1, false, false);
            assert!(sell_btn.is_some(), "{file} must detect seal 出售 button");
            let ub = use_btn.unwrap();
            let sb = sell_btn.unwrap();
            assert!(ub[1] > sb[1], "{file}: 使用 button must sit below 出售 button");
        }

        // 5. Contact detail popup frame (t_09_5.png, slot 2 of 4 contacts): must detect 出售 pill!
        {
            let img = image::open(frames_dir.join("t_09_5.png")).unwrap().to_rgba8();
            let mut v = View::new(&img, &mut ocr);
            let sell_btn = find_contact_sell_button(&mut v, 2, 4, false);
            assert!(sell_btn.is_some(), "t_09_5.png must detect contact slot 2 出售 button");
        }
    }
}
