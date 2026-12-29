use super::super::OverlayAnnotation;
use super::{
    memory::Library,
    observe::{Board, Layout},
    rules::*,
    strategy::{self, Advice},
    vision::View,
};
use std::collections::HashMap;

#[derive(Clone, Debug, Default, serde::Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RedvineContactSummary {
    pub name: String,
    pub growth: u32,
    pub extra: u8,
    pub needs_sync: bool,
}

#[derive(Clone, Debug, Default, serde::Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RedvineStateSnapshot {
    pub deck: usize,
    pub deck_name: String,
    pub levels: [u32; 9],
    pub known: [bool; 9],
    pub remaining: usize,
    pub total: usize,
    pub estimated: bool,
    pub round: u32,
    pub rounds: u32,
    pub contacts: Vec<RedvineContactSummary>,
}

/// Infers the starting deck on Round 1 when deck-specific starting conditions are unambiguous.
pub(super) fn infer_round1_deck(b: &Board) -> Option<usize> {
    if b.round != 1 || b.shop || !b.contacts.is_empty() || b.score != 0 {
        return None;
    }
    if b.total == 40 {
        return Some(2);
    }
    if b.capacity == 6 && b.hands == 3 {
        return Some(1);
    }
    if b.capacity == 4 && b.cards.len() >= 10 {
        return Some(4);
    }
    if b.total == 52
        && b.capacity == 5
        && b.hands == 4
        && b.money <= 10
        && b.cards.len() >= 8
        && b.cards.iter().all(|c| c.mark != 8 && c.suit >= 2)
    {
        return Some(5);
    }
    if b.total == 52 && b.capacity == 5 && b.hands == 4 && b.money >= 15 {
        return Some(0);
    }
    None
}

pub struct Pilot {
    pub game: Game,
    configured_deck: usize,
    pub board: Board,
    pub ui: Layout,
    pub library: Library,
    pending: Option<Board>,
    pending_selection: Option<(u32, u32, u32)>,
    run_contacts: HashMap<&'static str, (u32, u8, u32)>,
    shop_anchor: Option<Board>,
    shop_anchor_ui: Option<Layout>,
    unread_ticks: u8,
    applied: String,
    round_actions: Option<(u32, u32)>,
    tally: Option<u64>,
    observed: Option<u64>,
    advice: Advice,
}

fn purchases(
    before: &Board,
    before_ui: Option<&Layout>,
    b: &Board,
    b_ui: &Layout,
    gone: &[strategy::Offer],
    spent: Option<u32>,
) -> Option<Vec<strategy::Offer>> {
    let spent = spent?;
    if before.unread != 0 || b.unread != 0 {
        // Allow reconciling recognized purchases while an unrelated unread slot stays
        // visually identical in the same open shop; remain conservative if the shop
        // closed or any unread slot changed.
        if !b.shop || before.unread != b.unread {
            return None;
        }
        let Some(old_ui) = before_ui else {
            return None;
        };
        for slot in 0..4 {
            if before.unread & (1 << slot) != 0 {
                let old_icon = old_ui.goods.get(slot).map(|(f, _)| f.as_slice()).unwrap_or(&[]);
                let new_icon = b_ui.goods.get(slot).map(|(f, _)| f.as_slice()).unwrap_or(&[]);
                if old_icon.is_empty() || super::memory::distance(old_icon, new_icon) >= 10. {
                    return None;
                }
            }
        }
    }
    if !b.shop
        && spent == before.refresh
        && b.contacts.len() == before.contacts.len()
        && b.seals.len() == before.seals.len()
    {
        return None;
    }
    let find_matching = |strict_names: bool| -> Option<Vec<strategy::Offer>> {
        let mut result: Option<Vec<strategy::Offer>> = None;
        for mask in subsets(gone.len(), 4) {
            if b.shop && mask.count_ones() as usize != gone.len() {
                continue;
            }
            let mut items: Vec<_> = indices(mask).map(|i| gone[i]).collect();
            if items.iter().map(|o| o.price).sum::<u32>() != spent {
                continue;
            }
            let contacts = items.iter().filter(|o| CONTACTS.contains(&o.name)).count();
            let seals = items.iter().filter(|o| SEALS.contains(&o.name)).count();
            if before.contacts.len() + contacts != b.contacts.len()
                || before.seals.len() + seals != b.seals.len()
            {
                continue;
            }
            // If the user explicitly opened a popup on a newly added contact slot, respect that OCR name.
            if let Some((h_slot, _)) = b.hover {
                if h_slot >= before.contacts.len() {
                    if let Some(h_name) = b
                        .contacts
                        .get(h_slot)
                        .map(|c| c.name)
                        .filter(|s| !s.is_empty())
                    {
                        if !items.iter().any(|o| o.name == h_name) {
                            continue;
                        }
                    }
                }
            }
            if strict_names
                && items.iter().any(|o| {
                    let count = items.iter().filter(|p| p.name == o.name).count();
                    if CONTACTS.contains(&o.name) {
                        before.contacts.iter().filter(|j| j.name == o.name).count() + count
                            > b.contacts
                                .iter()
                                .filter(|j| j.name == o.name || j.name.is_empty())
                                .count()
                    } else if SEALS.contains(&o.name) {
                        before.seals.iter().filter(|&&s| s == o.name).count() + count
                            > b.seals
                                .iter()
                                .filter(|&&s| s == o.name || s.is_empty())
                                .count()
                    } else {
                        false
                    }
                })
            {
                continue;
            }
            items.sort_by_key(|o| (o.name, o.extra));
            if let Some(previous) = &result {
                // Identical offers in different slots imply the same upgrade when the shop has closed.
                if previous
                    .iter()
                    .map(|o| (o.name, o.extra))
                    .ne(items.iter().map(|o| (o.name, o.extra)))
                {
                    return None;
                }
            } else {
                result = Some(items);
            }
        }
        result
    };
    // Prefer exact template-consistent matches first, then fall back to shop OCR ground truth
    // (price + vanished tile + inventory slot count) so a false template match on a brand-new
    // crown/seal icon can never reject or hijack a real shop purchase.
    find_matching(true).or_else(|| find_matching(false))
}

impl Pilot {
    pub fn invalidate(&mut self) {
        self.pending = None;
    }
    pub fn has_pending(&self) -> bool {
        self.pending.is_some()
    }
    pub fn state_snapshot(&self) -> RedvineStateSnapshot {
        let g = &self.game;
        RedvineStateSnapshot {
            deck: g.deck,
            deck_name: DECKS[g.deck.min(5)].to_owned(),
            levels: g.levels,
            known: g.known,
            remaining: g.left.len(),
            total: g.pack.len(),
            estimated: g.estimated,
            round: g.round,
            rounds: g.rounds,
            contacts: g
                .contacts
                .iter()
                .filter(|c| !c.name.is_empty())
                .map(|c| RedvineContactSummary {
                    name: c.name.to_owned(),
                    growth: c.growth,
                    extra: c.extra,
                    needs_sync: c.needs_sync,
                })
                .collect(),
        }
    }
    pub fn apply_level_override(&mut self, kind: usize, level: u32) -> bool {
        if kind >= 9 || !(1..=99).contains(&level) {
            return false;
        }
        let g = &mut self.game;
        g.levels[kind] = level;
        g.pending_levels[kind] = false;
        g.known[kind] = true;
        self.applied = format!("手动校准 {} Lv.{}", TYPES[kind], level);
        self.library
            .log(g.round, "manual-level", TYPES[kind], &level.to_string());
        if !self.board.cards.is_empty() || self.board.shop {
            let mut a = if self.board.shop {
                strategy::shop(g, &self.board.offers, self.board.refresh)
            } else {
                strategy::play(g, self.board.selected, self.board.using)
            };
            a.shop = self.board.shop;
            a.money = g.money;
            a.round = g.round;
            a.rounds = g.rounds;
            a.applied.clone_from(&self.applied);
            a.learned = self.library.learned();
            self.advice = a;
        }
        true
    }
    pub fn current_advice(&self, view: &View<'_>) -> (Advice, Vec<OverlayAnnotation>) {
        (self.advice.clone(), self.annotations(view))
    }
    pub fn current_advice_only(&self) -> Advice {
        self.advice.clone()
    }
    /// Fallback when AutoExecute selects all cards for `checkLevel` but the level preview OCR
    /// cannot be read after a timeout: clears `pending_levels[kind]` so play can continue cleanly.
    pub fn clear_pending_level_for_current(&mut self) -> bool {
        if self.advice.action != "checkLevel" || self.board.selected == 0 || self.game.cards.is_empty()
        {
            return false;
        }
        let kind = score(&self.game, self.board.selected, false).kind;
        if !self.game.pending_levels[kind] {
            return false;
        }
        self.game.pending_levels[kind] = false;
        self.game.estimated = true;
        let mut a = strategy::play(&self.game, self.board.selected, self.board.using);
        a.shop = self.board.shop;
        a.money = self.game.money;
        a.round = self.game.round;
        a.rounds = self.game.rounds;
        a.applied.clone_from(&self.applied);
        a.learned = self.library.learned();
        self.advice = a;
        true
    }
    pub fn new(deck: usize, library: Library) -> Self {
        let configured_deck = deck.min(5);
        library.log(0, "deck", DECKS[configured_deck], "");
        Self {
            game: Game::new(configured_deck),
            configured_deck,
            board: Board::default(),
            ui: Layout::default(),
            library,
            pending: None,
            pending_selection: None,
            run_contacts: HashMap::new(),
            shop_anchor: None,
            shop_anchor_ui: None,
            unread_ticks: 0,
            applied: String::new(),
            round_actions: None,
            tally: None,
            observed: None,
            advice: Advice::default(),
        }
    }

    pub fn observe(&mut self, view: &mut View<'_>) -> Option<(Advice, Vec<OverlayAnnotation>)> {
        let Some((mut b, ui)) = view.observe(&self.library, &self.board, &self.ui) else {
            self.pending = None;
            if self.board.selected != 0
                && self.board.using.is_none()
                && !self.board.shop
                && self.observed.is_none()
            {
                let title_top = view.ocr.line(view.img, view.top([1030, 295, 500, 60]));
                let is_score_title = |t: &str| {
                    normalize_zh(t).contains("出牌得分") || t.to_ascii_lowercase().contains("score")
                };
                let score_anchor = if is_score_title(&title_top) {
                    Some(true)
                } else {
                    let title_mid = view.ocr.line(view.img, view.mid([1030, 295, 500, 60]));
                    is_score_title(&title_mid).then_some(false)
                };
                let result = if let Some(use_top) = score_anchor {
                    let pts_rect = if use_top {
                        view.top([1010, 350, 540, 77])
                    } else {
                        view.mid([1010, 350, 540, 77])
                    };
                    let points = view.ocr.line(view.img, pts_rect);
                    super::vision::numbers(&points)
                        .first()
                        .copied()
                        .filter(|v| *v > 0)
                } else {
                    // At 2.0x speed, the popup may drain quickly into 我方; confirm from settled score.
                    let settled = view.line([2015, 190, 235, 33]);
                    super::vision::numbers(&settled)
                        .first()
                        .copied()
                        .filter(|&v| v >= self.board.target && v > self.board.score)
                        .map(|v| v - self.board.score)
                };
                if self.tally == result {
                    self.observed = result
                }
                self.tally = result;
            }
            return None;
        };
        if !b.shop
            && b.using.is_none()
            && b.selected != 0
            && !self.board.shop
            && b.round == self.board.round
            && b.hands == self.board.hands
            && b.discards == self.board.discards
            && b.cards.len() == self.board.cards.len()
        {
            self.pending_selection = Some((b.round, b.hands, b.selected));
        }
        // Require 2 identical frames before applying a state transition, but immediately confirm
        // when the board still matches our already-confirmed state (prevents 1-frame cursor/shimmer
        // misses from bouncing the overlay back to "wait").
        if b.same_state(&self.board) {
            self.pending = Some(b.clone());
        } else if self.pending.as_ref().is_none_or(|p| !p.same_state(&b)) {
            self.pending = Some(b);
            return None;
        }
        let seal_menu_now = b.seal_menu;
        if !b.same_state(&self.board) {
            self.unread_ticks = 0;
            self.update(&mut b, &ui);
            self.tally = None;
            self.observed = None;
            let g = &self.game;
            let mut a = if b.using.is_some() {
                strategy::play(g, b.selected, b.using)
            } else if let Some(i) = g
                .contacts
                .iter()
                .position(|j| j.name.is_empty() || j.needs_sync)
            {
                Advice {
                    action: "contact",
                    slot: i,
                    ..Default::default()
                }
            } else if let Some(i) = g.seals.iter().position(|n| n.is_empty()) {
                Advice {
                    action: "wax",
                    slot: i,
                    ..Default::default()
                }
            } else if b.shop {
                strategy::shop(g, &b.offers, b.refresh)
            } else {
                strategy::play(g, b.selected, b.using)
            };
            if b.shop && b.unread != 0 && matches!(a.action, "next" | "refresh" | "sell" | "sellSeal") {
                a = Advice {
                    action: "checkShop",
                    slot: b.unread.trailing_zeros() as usize,
                    ..Default::default()
                };
            }
            if b.shop
                && self.shop_anchor.as_ref().is_some_and(|anchor| {
                    anchor.money != b.money || anchor.offers.len() > b.offers.len()
                })
            {
                a = Advice {
                    action: "checkShop",
                    slot: 4,
                    ..Default::default()
                };
            }
            a.shop = b.shop;
            a.money = g.money;
            a.round = g.round;
            a.rounds = g.rounds;
            a.applied.clone_from(&self.applied);
            a.learned = self.library.learned();
            self.advice = a;
            self.board = b;
        } else if b.shop && self.advice.action == "checkShop" {
            self.unread_ticks = self.unread_ticks.saturating_add(1);
            if self.unread_ticks == 15 {
                if b.unread != 0 {
                    let raw: Vec<_> = (0..4)
                        .filter(|s| b.unread & (1 << s) != 0)
                        .map(|s| {
                            let d = ui.goods.get(s).map(|(_, t)| t.as_str()).unwrap_or("");
                            format!("#{}:{d}", s + 1)
                        })
                        .collect();
                    self.library.log(
                        self.game.round,
                        "unread-shop",
                        &format!("{:b}", b.unread),
                        &raw.join(" | "),
                    );
                } else if let Some(anchor) = &self.shop_anchor {
                    if anchor.money > b.money {
                        for (k, &name) in SODAS.iter().enumerate() {
                            if anchor.offers.iter().any(|o| o.name == name) {
                                self.game.pending_levels[k] = true;
                                self.game.known[k] = false;
                            }
                        }
                        self.game.estimated = true;
                    }
                }
                self.shop_anchor = Some(b.clone());
                self.shop_anchor_ui = Some(ui.clone());
                let g = &self.game;
                let mut a = strategy::shop(g, &b.offers, b.refresh);
                a.shop = true;
                a.money = g.money;
                a.round = g.round;
                a.rounds = g.rounds;
                a.applied.clone_from(&self.applied);
                a.learned = self.library.learned();
                self.advice = a;
            }
        }
        self.board.seal_menu = seal_menu_now;
        self.ui = ui;
        let ann = self.annotations(view);
        Some((self.advice.clone(), ann))
    }

    pub(super) fn update(&mut self, b: &mut Board, ui: &Layout) {
        let prev = &self.board;
        let lib = &mut self.library;
        let g = &mut self.game;
        if b.round < g.round || !b.shop && b.round == 1 && prev.shop {
            *g = Game::new(self.configured_deck);
            self.shop_anchor = None;
            self.shop_anchor_ui = None;
            self.pending_selection = None;
            self.run_contacts.clear();
            self.unread_ticks = 0;
            self.applied.clear();
            self.round_actions = None;
        }
        let mid_run_first = g.round == 0 && prev.contacts.is_empty() && (b.shop || b.round > 1);
        let new_round = !b.shop && (prev.shop || g.round != b.round);
        let mut acquired = Vec::new();
        let mut confirmed_contact_slots: Vec<usize> = Vec::new();
        let mut confirmed_seal_slots: Vec<usize> = Vec::new();
        if !prev.shop {
            self.applied.clear()
        }
        if new_round && g.round != 0 && (!prev.shop || b.round > g.round + 1) {
            g.pending_levels.fill(true);
            g.estimated = true;
            g.known.fill(false);
        }
        let mut clear_anchor = false;
        if let Some(before) = &self.shop_anchor {
            let spent = before.money.checked_sub(b.money);
            let incomplete = before.unread != 0;
            let refreshed = b.shop
                && before.refresh > 0
                && (b.refresh > before.refresh
                    || b.offers.iter().any(|o| {
                        before.unread & (1 << o.slot) == 0
                            && !before
                                .offers
                                .iter()
                                .any(|p| p.slot == o.slot && p.name == o.name)
                    }));
            let gone: Vec<_> = before
                .offers
                .iter()
                .copied()
                .filter(|o| {
                    !b.offers
                        .iter()
                        .any(|p| p.slot == o.slot && p.name == o.name && p.price == o.price)
                })
                .collect();
            let mut uncertain = false;
            if refreshed {
                if spent == Some(before.refresh)
                    && before.contacts.len() == b.contacts.len()
                    && before.seals.len() == b.seals.len()
                {
                    for j in &mut g.contacts {
                        if j.name == "好事之徒" {
                            j.growth += 1
                        }
                    }
                    lib.log(g.round, "refresh", "", &before.refresh.to_string());
                } else {
                    uncertain = true;
                }
                self.applied.clear();
                clear_anchor = true;
            } else if spent.is_some_and(|d| d > 0) || !gone.is_empty() && b.shop {
                // A missing tile alone can be a tooltip, a sale animation or a refresh.
                // Accept only purchases that balance both the clues and the inventory.
                if let Some(items) = purchases(
                    before,
                    self.shop_anchor_ui.as_ref(),
                    b,
                    ui,
                    &gone,
                    spent,
                ) {
                    acquired = items;
                    let mut changes = Vec::new();
                    let mut next_new_contact = before.contacts.len();
                    let mut next_new_seal = before.seals.len();
                    for o in &acquired {
                        lib.log(
                            g.round,
                            "buy",
                            o.name,
                            &format!("#{} · {} → {}", o.slot + 1, before.money, b.money),
                        );
                        if let Some(k) = SODAS.iter().position(|&n| n == o.name) {
                            g.levels[k] += 1;
                            g.sodas += 1;
                            changes.push(if g.known[k] {
                                format!("{} Lv.{}", TYPES[k], g.levels[k])
                            } else {
                                format!("{} +1", TYPES[k])
                            });
                        } else if CONTACTS.contains(&o.name) {
                            let init_growth = self
                                .shop_anchor_ui
                                .as_ref()
                                .and_then(|u| u.goods.get(o.slot))
                                .and_then(|(_, text)| parse_growth(o.name, text))
                                .unwrap_or(0);
                            if next_new_contact < b.contacts.len() {
                                // Prefer a newly appended slot that already matches or is empty;
                                // otherwise unconditionally overwrite the newly appended slot with
                                // shop OCR ground truth (preventing crown template hijacks).
                                let target_slot = (before.contacts.len()..b.contacts.len())
                                    .find(|&idx| {
                                        !confirmed_contact_slots.contains(&idx)
                                            && b.contacts[idx].name == o.name
                                    })
                                    .or_else(|| {
                                        (before.contacts.len()..b.contacts.len()).find(|&idx| {
                                            !confirmed_contact_slots.contains(&idx)
                                                && b.contacts[idx].name.is_empty()
                                        })
                                    })
                                    .or_else(|| {
                                        (before.contacts.len()..b.contacts.len())
                                            .find(|&idx| !confirmed_contact_slots.contains(&idx))
                                    })
                                    .unwrap_or(next_new_contact);
                                let j = &mut b.contacts[target_slot];
                                j.name = o.name;
                                j.extra = o.extra;
                                j.growth = init_growth;
                                j.sell = 0;
                                j.needs_sync = false;
                                confirmed_contact_slots.push(target_slot);
                                next_new_contact += 1;
                            }
                            changes.push(o.name.to_string());
                        } else {
                            if next_new_seal < b.seals.len() {
                                let target_slot = (before.seals.len()..b.seals.len())
                                    .find(|&idx| {
                                        !confirmed_seal_slots.contains(&idx)
                                            && b.seals[idx] == o.name
                                    })
                                    .or_else(|| {
                                        (before.seals.len()..b.seals.len()).find(|&idx| {
                                            !confirmed_seal_slots.contains(&idx)
                                                && b.seals[idx].is_empty()
                                        })
                                    })
                                    .or_else(|| {
                                        (before.seals.len()..b.seals.len())
                                            .find(|&idx| !confirmed_seal_slots.contains(&idx))
                                    })
                                    .unwrap_or(next_new_seal);
                                b.seals[target_slot] = o.name;
                                confirmed_seal_slots.push(target_slot);
                                next_new_seal += 1;
                            }
                            changes.push(o.name.to_string());
                        }
                    }
                    self.applied = changes.join(" · ");
                    clear_anchor = true;
                } else if !b.shop
                    || spent.is_none()
                    || incomplete && b.unread == 0 && spent != Some(0)
                    || spent.is_some_and(|d| d > 0)
                        && (!gone.is_empty() || b.unread != before.unread)
                {
                    uncertain = true;
                }
            } else if b.unread == 0 || incomplete {
                clear_anchor = true;
            }
            if uncertain {
                // If every disappeared shop tile went into contacts/seals, no soda was bought.
                let before_slots = before.offers.len() + before.unread.count_ones() as usize;
                let now_slots = b.offers.len() + b.unread.count_ones() as usize;
                let slots_gone = before_slots.saturating_sub(now_slots);
                let inv_gain = b.contacts.len().saturating_sub(before.contacts.len())
                    + b.seals.len().saturating_sub(before.seals.len());
                let only_non_soda =
                    !refreshed && b.shop && slots_gone > 0 && slots_gone == inv_gain;
                if !only_non_soda {
                    for (k, &name) in SODAS.iter().enumerate() {
                        if incomplete || gone.iter().any(|o| o.name == name) {
                            g.pending_levels[k] = true;
                            g.known[k] = false;
                        }
                    }
                    g.estimated = true;
                }
                self.applied.clear();
                clear_anchor = true;
            }
        }
        if clear_anchor {
            self.shop_anchor = None;
            self.shop_anchor_ui = None;
        }
        if b.shop && self.shop_anchor.is_none() {
            self.shop_anchor = Some(b.clone());
            self.shop_anchor_ui = Some(ui.clone());
        }
        if !b.shop {
            self.shop_anchor = None;
            self.shop_anchor_ui = None;
        }
        let mut resolved_play_mask = prev.selected;
        if !prev.shop && b.shop || !prev.shop && !new_round && b.hands < prev.hands {
            let delta = if b.shop {
                self.observed
            } else {
                b.score.checked_sub(prev.score)
            };
            let mut played_mask = prev.selected;
            if !g.cards.is_empty() && prev.using.is_none() {
                if let Some((pr, ph, pm)) = self.pending_selection {
                    if pr == prev.round
                        && ph == prev.hands
                        && pm != 0
                        && pm != prev.selected
                        && (prev.selected == 0
                            || delta.is_some_and(|d| {
                                score(g, prev.selected, false).points != d
                                    && score(g, pm, false).points == d
                            }))
                    {
                        played_mask = pm;
                    }
                }
            }
            if !g.cards.is_empty() {
                played_mask &= (1u32 << g.cards.len().min(16)) - 1;
            } else {
                played_mask = 0;
            }
            resolved_play_mask = played_mask;
            if played_mask != 0 && prev.using.is_none() && !g.cards.is_empty() {
                let s = score(g, played_mask, false);
                let played = indices(played_mask)
                    .map(|i| g.cards[i].label())
                    .collect::<Vec<_>>()
                    .join(" ");
                let names = g.contacts.iter().map(|j| j.name).collect::<Vec<_>>();
                let details = serde_json::json!({
                    "cards": played,
                    "level": g.levels[s.kind],
                    "chips": s.chips,
                    "mult": s.mult,
                    "estimated": s.estimated,
                    "calculated": s.points,
                    "observed": delta,
                    "win": b.shop,
                    "contacts": names,
                });
                lib.log(g.round, "play", TYPES[s.kind], &details.to_string());
                for j in &g.contacts {
                    if !j.name.is_empty() {
                        lib.log(g.round, "trigger-context", j.name, &details.to_string())
                    }
                }
                if delta.is_some_and(|d| d != s.points) {
                    g.estimated = true;
                    for j in &mut g.contacts {
                        if j.name == "投机者" {
                            j.needs_sync = true;
                        }
                    }
                }
                g.played += 1;
                let extra = played_mask.count_ones() - s.scoring.count_ones();
                let marked = indices(s.scoring)
                    .filter(|&i| g.cards[i].mark != 0)
                    .count() as u32;
                g.marked += marked;
                let devour = g.has("吞噬之冠");
                if devour && marked > 0 {
                    for i in indices(s.scoring) {
                        if g.cards[i].mark != 0 {
                            let prior = g.cards[i];
                            g.cards[i].mark = 0;
                            if let Some(c) = g.pack.iter_mut().find(|c| **c == prior) {
                                c.mark = 0;
                            }
                        }
                    }
                }
                for j in &mut g.contacts {
                    match j.name {
                        "节律之冠" if s.has_straight => j.growth += 1,
                        "笼络" if s.has_straight && s.flush_count >= 3 => j.growth += 1,
                        "双射之冠" if s.has_pair => j.growth += 1,
                        "饱和集" if s.scoring.count_ones() == 5 => j.growth += 1,
                        "吞噬之冠" => j.growth += marked,
                        "偏爱之冠" if s.kind == 2 => {
                            j.growth += 1;
                            if j.growth % 4 == 0 {
                                g.levels[2] += 1
                            }
                        }
                        "稳定结构" if extra == 2 => j.growth += 1,
                        "孤行之冠" => j.growth += extra,
                        "两面派" if b.shop && g.played == 1 => j.growth += 1,
                        "苦修" if b.shop && prev.discards >= 3 => j.growth += 1,
                        _ => (),
                    }
                }
                g.last_kind = Some(s.kind);
            } else {
                g.estimated = true
            }
            self.pending_selection = None;
        }
        if !b.shop && !new_round && b.discards < prev.discards && prev.selected != 0 {
            let faces = indices(prev.selected)
                .filter(|&i| g.cards.get(i).is_some_and(|&c| g.face(c)))
                .count() as u32;
            for j in &mut g.contacts {
                if j.name == "背叛者" {
                    j.growth += faces
                }
            }
        }
        if let Some(slot) = prev
            .using
            .filter(|_| !b.shop && b.using.is_none() && prev.seals.len() == b.seals.len() + 1)
        {
            let name = prev.seals.get(slot).copied().unwrap_or("");
            let valid_selected = if g.cards.is_empty() {
                0
            } else {
                prev.selected & ((1u32 << g.cards.len().min(16)) - 1)
            };
            if !name.is_empty()
                && strategy::valid_seal_targets(name, g.cards.len()).contains(&valid_selected)
            {
                let targets = indices(valid_selected)
                    .map(|i| g.cards[i].label())
                    .collect::<Vec<_>>();
                lib.log(g.round, "use", name, &targets.join(" "));
                strategy::change(g, name, valid_selected);
            } else {
                g.estimated = true
            }
        }
        if new_round || b.shop {
            self.pending_selection = None;
        }
        if new_round {
            self.round_actions = Some((b.hands, b.discards));
            if g.round == 0 {
                if b.round == 1 {
                    if let Some(inferred) = infer_round1_deck(b) {
                        if inferred != g.deck {
                            *g = Game::new(inferred);
                            self.applied = format!("自动识别牌组：{}", DECKS[inferred]);
                            lib.log(1, "auto-deck", DECKS[inferred], "");
                        }
                    }
                    g.known.fill(true)
                } else {
                    g.estimated = true
                }
            }
            if g.has("混沌召唤") {
                g.pack.push(Card {
                    mark: 8,
                    ..Default::default()
                });
                for j in &mut g.contacts {
                    if j.name == "博爱" {
                        j.growth += 1
                    }
                }
            }
            g.round = b.round;
            g.rounds = b.rounds;
            g.left = g.pack.clone();
            g.cards.clear();
            g.played = 0;
            g.marked = 0;
        }
        g.money = b.money;
        g.capacity = b.capacity;
        g.seal_capacity = b.seal_capacity;
        let mut prev_counts: HashMap<&'static str, usize> = HashMap::new();
        for p in &g.contacts {
            if !p.name.is_empty() {
                *prev_counts.entry(p.name).or_insert(0) += 1;
            }
        }
        let mut bought_counts: HashMap<&'static str, usize> = HashMap::new();
        for o in &acquired {
            if CONTACTS.contains(&o.name) {
                *bought_counts.entry(o.name).or_insert(0) += 1;
            }
        }
        let mut seen_by_name: HashMap<&'static str, usize> = HashMap::new();
        for (i, j) in b.contacts.iter_mut().enumerate() {
            let detail = b
                .hover
                .as_ref()
                .filter(|(slot, _)| *slot == i)
                .map(|(_, s)| s.as_str());
            let parsed_growth = detail.and_then(|t| parse_growth(j.name, t));
            let occ_idx = if j.name.is_empty() {
                0
            } else {
                let entry = seen_by_name.entry(j.name).or_insert(0);
                let cur = *entry;
                *entry += 1;
                cur
            };
            let prev_n = prev_counts.get(j.name).copied().unwrap_or(0);
            let just_bought = confirmed_contact_slots.contains(&i)
                || (bought_counts.get(j.name).copied().unwrap_or(0) > 0 && occ_idx >= prev_n);
            if let Some(old) = (!j.name.is_empty() && !just_bought)
                .then(|| g.contacts.iter().filter(|p| p.name == j.name).nth(occ_idx))
                .flatten()
            {
                if parsed_growth.is_none() {
                    j.growth = old.growth;
                }
                if j.extra == 0 {
                    j.extra = old.extra
                }
                if j.sell == 0 {
                    j.sell = old.sell
                }
                j.needs_sync = old.needs_sync && detail.is_none();
            } else if !j.name.is_empty() && !just_bought {
                if let Some(&(rg, re, rs)) = self.run_contacts.get(j.name) {
                    // Recover growth/edition/sell after a transient 1-frame icon miss (e.g. sell slide).
                    if parsed_growth.is_none() {
                        j.growth = rg;
                    }
                    if j.extra == 0 {
                        j.extra = re;
                    }
                    if j.sell == 0 {
                        j.sell = rs;
                    }
                } else if mid_run_first && is_growing_contact(j.name) && detail.is_none() {
                    j.needs_sync = true;
                }
            }
            if let Some(k) = parsed_growth {
                j.growth = k;
                j.needs_sync = false;
            }
            if j.name.is_empty() {
                lib.unknown(g.round, "contact", &ui.icons[i]);
                continue;
            }
            if let Some(text) = detail {
                if !text.is_empty() {
                    lib.log(g.round, "details", j.name, text)
                }
            }
            let ocr_confirmed = detail.is_some() || confirmed_contact_slots.contains(&i);
            if ocr_confirmed {
                if !matches!(j.extra, 1..=4) {
                    if let Err(e) = lib.remember(
                        "contact",
                        j.name,
                        &ui.icons[i],
                        g.round,
                        detail.unwrap_or(EXTRAS[j.extra as usize]),
                    ) {
                        eprintln!("[redvine] {e}")
                    }
                } else if let Err(e) = lib.quarantine_conflicts("contact", j.name, &ui.icons[i]) {
                    eprintln!("[redvine] {e}")
                }
            }
        }
        if prev.contacts.len() == b.contacts.len()
            && prev
                .contacts
                .iter()
                .map(|j| j.name)
                .ne(b.contacts.iter().map(|j| j.name))
            && b.contacts.iter().all(|j| !j.name.is_empty())
        {
            lib.log(
                g.round,
                "order",
                "",
                &b.contacts
                    .iter()
                    .map(|j| j.name)
                    .collect::<Vec<_>>()
                    .join(" → "),
            );
        }
        g.contacts = b.contacts.clone();
        for j in &g.contacts {
            if !j.name.is_empty() {
                self.run_contacts
                    .insert(j.name, (j.growth, j.extra, j.sell));
            }
        }
        g.seals = b.seals.clone();
        for (i, &name) in g.seals.iter().enumerate() {
            if name.is_empty() {
                lib.unknown(g.round, "seal", &ui.wax[i]);
            } else {
                let seal_confirmed = confirmed_seal_slots.contains(&i)
                    || (b.seal_ocr_mask & (1 << i) != 0);
                if b.using == Some(i) && !b.seal_text.is_empty() && prev.seal_text != b.seal_text {
                    lib.log(g.round, "details", name, &b.seal_text);
                }
                if seal_confirmed {
                    if let Err(e) = lib.remember("seal", name, &ui.wax[i], g.round, &b.seal_text) {
                        eprintln!("[redvine] {e}")
                    }
                }
            }
        }
        if b.shop {
            if let Some((hands, discards)) = self.round_actions {
                g.hands = hands;
                g.discards = discards;
            }
            g.played = 0;
            g.marked = 0;
            g.target = 0;
            g.score = 0;
            if b.hover.is_none() {
                for o in &b.offers {
                    if b.shop_ocr_mask & (1 << o.slot) == 0 {
                        continue;
                    }
                    let (icon, text) = &ui.goods[o.slot];
                    if let Err(e) = lib.remember(
                        "shop",
                        o.name,
                        icon,
                        g.round,
                        &format!("{} · {text}", o.price),
                    ) {
                        eprintln!("[redvine] {e}")
                    }
                }
            }
            return;
        }
        if g.has("幸运之冠") || g.has("独角之冠") || g.has("投机者") {
            g.estimated = true;
        }
        let mut old = std::mem::take(&mut g.cards);
        if !new_round && (b.discards < prev.discards || b.hands < prev.hands) {
            let remove_mask = if b.hands < prev.hands {
                resolved_play_mask
            } else {
                prev.selected
            };
            for k in indices(remove_mask).collect::<Vec<_>>().into_iter().rev() {
                if k < old.len() {
                    old.remove(k);
                }
            }
        }
        for &card in &b.cards {
            let same = |c: &Card| {
                if card.mark == 8 {
                    c.mark == 8
                } else {
                    c.mark != 8 && c.rank == card.rank && c.suit == card.suit
                }
            };
            let mut current = if let Some(k) = old.iter().position(same) {
                old.remove(k)
            } else {
                let drawn = g.left.iter().copied().find(same).unwrap_or(card);
                g.remove_seen(drawn);
                drawn
            };
            if card.mark != 0 || card.extra != 0 {
                let prior = current;
                if card.mark != 0 {
                    current.mark = card.mark
                }
                if card.extra != 0 {
                    current.extra = card.extra
                }
                if let Some(c) = g.pack.iter_mut().find(|c| **c == prior) {
                    *c = current
                }
            }
            g.cards.push(current);
        }
        if let Some((kind, level)) = b
            .level
            .filter(|&(kind, _)| b.selected != 0 && score(g, b.selected, false).kind == kind)
        {
            if level != g.levels[kind] || g.pending_levels[kind] {
                self.applied = format!("{} Lv.{}", TYPES[kind], level);
                lib.log(g.round, "level", TYPES[kind], &level.to_string());
            }
            g.levels[kind] = level;
            g.pending_levels[kind] = false;
            g.known[kind] = true
        }
        if g.pack.len() != b.total {
            g.estimated = true
        }
        g.target = b.target;
        g.score = b.score;
        g.hands = b.hands;
        g.discards = b.discards;
    }

    fn annotations(&self, v: &View<'_>) -> Vec<OverlayAnnotation> {
        let a = &self.advice;
        let ui = &self.ui;
        let (w, h) = (v.img.width() as f32, v.img.height() as f32);
        let mut out = Vec::new();
        let mut add = |r: Option<&[u32; 4]>, tone: &str, badge: String| {
            if let Some(&[x, y, rw, rh]) = r {
                out.push(OverlayAnnotation {
                    id: format!("rv{}", out.len()),
                    norm_rect: [x as f32 / w, y as f32 / h, rw as f32 / w, rh as f32 / h],
                    kind: "redvine".into(),
                    tone: tone.into(),
                    badge,
                    detail: None,
                })
            }
        };
        match a.action {
            "contact" | "sell" => add(ui.contacts.get(a.slot), "warn", String::new()),
            "sellSeal" => add(ui.seals.get(a.slot), "warn", String::new()),
            "seal" | "wax" => add(ui.seals.get(a.slot), "primary", String::new()),
            "checkShop" => add(ui.buys.get(a.slot), "warn", String::new()),
            "buy" => add(ui.buys.get(a.slot), "gold", String::new()),
            "refresh" | "next" => add(
                Some(&v.bottom([
                    if a.action == "refresh" { 744 } else { 1392 },
                    1410,
                    424,
                    79,
                ])),
                "gold",
                String::new(),
            ),
            "sort" => {
                for (to, &from) in a.order.iter().enumerate() {
                    if to != from {
                        add(ui.contacts.get(from), "primary", (to + 1).to_string())
                    }
                }
            }
            "cancel" => add(
                Some(&v.bottom([744, 1430, 415, 85])),
                "primary",
                String::new(),
            ),
            "play" | "discard" | "target" | "checkLevel" => {
                let tone = match a.action {
                    "play" => "success",
                    "discard" => "warn",
                    _ => "primary",
                };
                let diff = a.mask ^ self.board.selected;
                if diff == 0 && a.action != "checkLevel" {
                    add(
                        Some(&v.bottom(match a.action {
                            "play" => [1420, 1040, 430, 80],
                            "discard" => [705, 1040, 430, 80],
                            _ => [1390, 1430, 425, 85],
                        })),
                        tone,
                        String::new(),
                    );
                    if a.action == "play" && !a.card_order.is_empty() {
                        let mut sorted_selected = a.card_order.clone();
                        sorted_selected.sort_unstable();
                        for (pos, &card_idx) in a.card_order.iter().enumerate() {
                            if sorted_selected.get(pos) != Some(&card_idx) {
                                add(ui.cards.get(card_idx), "primary", (pos + 1).to_string());
                            }
                        }
                    }
                } else {
                    for i in indices(diff) {
                        let undo = self.board.selected & (1 << i) != 0;
                        add(
                            ui.cards.get(i),
                            if undo { "warn" } else { tone },
                            if undo { "−".into() } else { String::new() },
                        )
                    }
                }
            }
            _ => (),
        }
        out
    }
}
