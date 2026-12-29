use super::rules::*;
use serde::Serialize;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Advice {
    pub action: &'static str,
    pub item: String,
    pub mask: u32,
    pub slot: usize,
    pub target: u64,
    pub money: u32,
    pub round: u32,
    pub rounds: u32,
    pub score: Option<Score>,
    pub odds: Option<u32>,
    pub cards: String,
    pub alternative: String,
    pub order: Vec<usize>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub card_order: Vec<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card_order_points: Option<u64>,
    pub reason: &'static str,
    pub learned: usize,
    pub shop: bool,
    pub cost: Option<u32>,
    pub balance: Option<u32>,
    pub applied: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Offer {
    pub name: &'static str,
    pub price: u32,
    pub extra: u8,
    pub slot: usize,
}

fn describe(cards: &[Card], mask: u32) -> String {
    indices(mask)
        .map(|i| cards[i].label())
        .collect::<Vec<_>>()
        .join(" ")
}

fn best_play_with_ctx(g: &Game, ctx: &ScoreContext) -> (u32, FastScore) {
    let mut best_mask = 0u32;
    let mut best_fast = FastScore::default();
    let goal = g.gap();
    let mut value = (false, 0, 0, 0u64, 0i32, 0i32);
    for m in subsets(g.cards.len(), 5) {
        let s = score_fast(g, ctx, m, true);
        let win = s.points >= goal;
        let risk = if win {
            indices(m).filter(|&i| g.cards[i].mark == 4).count() as i32
        } else {
            0
        };
        let v = (
            win,
            -risk,
            if win { s.coins as i32 } else { 0 },
            s.points,
            -(s.order_len as i32),
            -(m.count_ones() as i32),
        );
        if v > value {
            value = v;
            best_mask = m;
            best_fast = s;
        }
    }
    (best_mask, best_fast)
}

fn best_play(g: &Game) -> (u32, Score) {
    let ctx = ScoreContext::new(g, true);
    let (m, _) = best_play_with_ctx(g, &ctx);
    let full = if m == 0 {
        Score::default()
    } else {
        score_with_ctx(g, &ctx, m, true)
    };
    (m, full)
}

pub fn seal_targets(name: &str, n: usize) -> Vec<u32> {
    let (min, max) = match name {
        "溢流" => (0, 0),
        "赋权" | "升格" => (2u32.min(n as u32), 2),
        "结晶" | "振翅" | "生息" | "趋光" => (1, 3),
        "衰变" => (1, 2),
        _ => (1, 1),
    };
    if max == 0 {
        return vec![0];
    }
    subsets_range(n, min, max).collect()
}

/// Valid card masks accepted when reconciling a seal the player actually consumed
/// (allows applying 1 or 2 cards for 2-target seals like 赋权/升格).
pub fn valid_seal_targets(name: &str, n: usize) -> Vec<u32> {
    let (min, max) = match name {
        "溢流" => (0, 0),
        "赋权" | "升格" | "衰变" => (1, 2),
        "结晶" | "振翅" | "生息" | "趋光" => (1, 3),
        _ => (1, 1),
    };
    if max == 0 {
        return vec![0];
    }
    subsets_range(n, min, max).collect()
}

pub fn change(g: &mut Game, seal: &str, mask: u32) {
    for i in indices(mask).collect::<Vec<_>>().into_iter().rev() {
        let original = g.cards[i];
        let mut c = original;
        match seal {
            "升格" => c.mark = 1,
            "赋权" => c.mark = 2,
            "炼金" => c.mark = 3,
            "献礼" => c.mark = 4,
            "熄迹" => c.mark = 5,
            "枷锁" => c.mark = 6,
            "机遇" => c.mark = 7,
            "嬗变" => {
                c.mark = 8;
                c.rank = 0;
                c.suit = 0;
            }
            "威慑" => c.extra = 1,
            "矫饰" => c.extra = 2,
            "取悦" => c.extra = 3,
            "结晶" => c.suit = 0,
            "生息" => c.suit = 1,
            "趋光" => c.suit = 2,
            "振翅" => c.suit = 3,
            "裂变" => {
                g.pack.push(c);
                g.cards.push(c);
            }
            "衰变" => {
                g.cards.remove(i);
            }
            _ => (),
        }
        if seal != "裂变" {
            if let Some(k) = g.pack.iter().position(|&v| v == original) {
                if seal == "衰变" {
                    g.pack.remove(k);
                } else {
                    g.pack[k] = c;
                }
            }
            if seal != "衰变" {
                g.cards[i] = c;
            }
        }
        let face = g.face(original);
        for j in &mut g.contacts {
            if (seal == "裂变" && j.name == "博爱")
                || (seal == "衰变" && (j.name == "强盗" || j.name == "奸细" && face))
            {
                j.growth += 1
            }
        }
    }
    if seal == "溢流" {
        g.money += g.money.min(20)
    }
    for j in &mut g.contacts {
        if j.name == "火漆收藏家" {
            j.growth += 1
        }
    }
}

fn draw_into(deck: &[Card], count: usize, mut seed: u64, out: &mut Vec<Card>) {
    out.clear();
    out.extend_from_slice(deck);
    let take = count.min(out.len());
    for i in 0..take {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        let j = i + (seed >> 32) as usize % (out.len() - i);
        out.swap(i, j);
    }
    out.truncate(take);
}

pub fn play(g: &Game, selected: u32, using: Option<usize>) -> Advice {
    let started = Instant::now();
    let hand_mask = if g.cards.is_empty() {
        0
    } else {
        (1u32 << g.cards.len().min(16)) - 1
    };
    let selected = selected & hand_mask;
    let mut a = Advice {
        action: "play",
        target: g.gap(),
        money: g.money,
        round: g.round,
        rounds: g.rounds,
        ..Default::default()
    };
    let (mut m, mut base) = best_play(g);
    if selected != 0 && using.is_none() {
        let current = score(g, selected, false);
        if current.points >= g.gap()
            && current.coins >= base.coins
            && !indices(selected & !m).any(|i| g.cards[i].mark == 4)
        {
            a.alternative = format!(
                "{} · {}{}",
                describe(&g.cards, m),
                if base.estimated { "≈" } else { "" },
                base.points
            );
            if m == selected {
                a.alternative.clear()
            }
            m = selected;
            base = current;
        }
    }
    // When this play cannot clear the round yet and no discards remain, pad harmless
    // non-scoring junk cards into the play (up to 5 cards) to cycle the deck faster,
    // without breaking kept pairs or 3+ flush draws for the next hand.
    if using.is_none()
        && selected == 0
        && base.points < g.gap()
        && g.hands > 1
        && g.discards == 0
        && g.left.len() >= 2
        && m.count_ones() < 5
        && !g.has("二进之冠")
        && !g.has("稳定结构")
    {
        let mut unplayed_ranks = [0u8; 15];
        let mut unplayed_suits = [0u8; 4];
        for i in 0..g.cards.len().min(16) {
            if m & (1 << i) == 0 && g.cards[i].mark != 8 {
                let c = g.cards[i];
                if (c.rank as usize) < unplayed_ranks.len() {
                    unplayed_ranks[c.rank as usize] += 1;
                }
                if c.mark != 3 && (c.suit as usize) < unplayed_suits.len() {
                    unplayed_suits[c.suit as usize] += 1;
                }
            }
        }
        let mut padded = m;
        let mut junk: Vec<usize> = (0..g.cards.len().min(16))
            .filter(|&i| {
                let c = g.cards[i];
                padded & (1 << i) == 0
                    && c.mark == 0
                    && c.extra == 0
                    && c.rank <= 9
                    && unplayed_ranks.get(c.rank as usize).copied().unwrap_or(0) < 2
                    && unplayed_suits.get(c.suit as usize).copied().unwrap_or(0) < 3
            })
            .collect();
        junk.sort_by_key(|&i| g.cards[i].rank);
        for idx in junk {
            if padded.count_ones() >= 5 {
                break;
            }
            let cand = padded | (1 << idx);
            let sc = score(g, cand, true);
            if sc.scoring == base.scoring && sc.points >= base.points && sc.coins >= base.coins {
                padded = cand;
                base = sc;
            }
        }
        m = padded;
    }
    a.mask = m;
    a.cards = describe(&g.cards, m);
    a.order = base.order.clone();
    a.card_order = base.card_order.clone();
    a.card_order_points = base.card_order_points;
    a.score = Some(base.clone());
    if using.is_none() && g.pending_levels[base.kind] {
        a.action = "checkLevel";
        a.order.clear();
        a.card_order.clear();
        a.card_order_points = None;
        return a;
    }
    if selected != 0 && selected != m && using.is_none() {
        let s = score(g, selected, false);
        a.alternative = format!(
            "{} · {}{}",
            describe(&g.cards, selected),
            if s.estimated { "≈" } else { "" },
            s.points
        );
    }
    let overflow_worth = g.money >= 20
        || (g.money >= 10
            && ((g.rounds > 0 && g.round >= g.rounds.saturating_sub(1))
                || g.has("火漆收藏家")
                || g.seals.len() >= g.seal_capacity));
    if overflow_worth {
        let chosen_slot = using
            .filter(|&s| g.seals.get(s) == Some(&"溢流"))
            .or_else(|| {
                using
                    .is_none()
                    .then(|| g.seals.iter().position(|&s| s == "溢流"))
                    .flatten()
            });
        if let Some(slot) = chosen_slot {
            a.action = if using.is_some() { "target" } else { "seal" };
            a.item = g.seals[slot].into();
            a.mask = 0;
            a.slot = slot;
            a.cards.clear();
            a.score = None;
            a.order.clear();
            a.card_order.clear();
            a.card_order_points = None;
            if using.is_some() {
                a.reason = "boost";
            }
            return a;
        }
    }
    if base.points >= g.gap() {
        a.reason = if !g.seals.is_empty() {
            "saveSeal"
        } else {
            "enough"
        };
        if using.is_some() {
            a.action = "cancel";
            a.mask = 0;
            a.order.clear();
            a.card_order.clear();
            a.card_order_points = None;
            return a;
        }
    } else {
        let mut best_seal: Option<(usize, u32, Score)> = None;
        let mut candidates = Vec::new();
        let active_slots = if using.is_some() { 1 } else { g.seals.len().max(1) };
        let per_slot_budget = Duration::from_millis((290 / active_slots as u64).max(95));
        let seal_better = |cand: &Score, cur: &Score| {
            cand.points > cur.points
                || (cand.points == cur.points && cand.coins > cur.coins + 1e-6)
        };
        for (slot, &seal) in g.seals.iter().enumerate() {
            if using.is_some_and(|s| s != slot) {
                continue;
            }
            let slot_started = Instant::now();
            for targets in seal_targets(seal, g.cards.len()) {
                let mut next = g.clone();
                change(&mut next, seal, targets);
                if next.cards.is_empty() {
                    continue;
                }
                let (_, s) = best_play(&next);
                let value = s.points;
                if best_seal
                    .as_ref()
                    .is_none_or(|(_, _, b)| seal_better(&s, b))
                {
                    best_seal = Some((slot, targets, s));
                }
                if g.seals.len() >= 2 {
                    candidates.push((value, slot, targets, next));
                }
                if slot_started.elapsed() > per_slot_budget {
                    break;
                }
            }
        }
        if g.seals.len() >= 2
            && best_seal
                .as_ref()
                .is_some_and(|(_, _, s)| s.points < g.gap())
        {
            candidates.sort_by_key(|x| std::cmp::Reverse(x.0));
            let chain_limit = if using.is_some() { 8 } else { 6 };
            'chain: for (_, slot, first, next) in candidates.into_iter().take(chain_limit) {
                for second_slot in 0..g.seals.len() {
                    if second_slot == slot {
                        continue;
                    }
                    let seal = g.seals[second_slot];
                    for targets in seal_targets(seal, next.cards.len()) {
                        let mut after = next.clone();
                        change(&mut after, seal, targets);
                        let (_, s) = best_play(&after);
                        if s.points >= g.gap() {
                            best_seal = Some((slot, first, s));
                            a.reason = "chain";
                            break 'chain;
                        }
                        if started.elapsed() > Duration::from_millis(420) {
                            break 'chain;
                        }
                    }
                }
            }
        }
        if let Some((slot, targets, s)) = best_seal.filter(|(_, _, s)| {
            s.points > base.points || (s.points >= base.points && s.coins > base.coins + 0.01)
        }) {
            if s.points >= g.gap() || g.hands == 1 && g.discards == 0 || using.is_some() {
                a.action = if using.is_some() { "target" } else { "seal" };
                a.slot = slot;
                a.item = g.seals[slot].into();
                a.mask = targets;
                a.cards = describe(&g.cards, targets);
                a.order.clear();
                a.card_order.clear();
                a.card_order_points = None;
                if a.reason.is_empty() {
                    a.reason = "boost"
                }
                a.score = Some(s);
                return a;
            }
        }
        if using.is_some() {
            a.action = "cancel";
            a.mask = 0;
            a.order.clear();
            a.card_order.clear();
            a.card_order_points = None;
            return a;
        }
        if g.discards > 0 && !g.left.is_empty() {
            // Preserve useful partial hands, then compare draws from the same shuffled decks.
            let mut choices = Vec::new();
            let max_discard = 5u32.min(g.left.len() as u32);
            let mut editions = 0;
            let mut marks = 0u32;
            for (i, card) in g.cards.iter().take(16).enumerate() {
                if card.extra != 0 {
                    editions |= 1u32 << i;
                }
                if card.mark != 0 {
                    marks |= 1u32 << i;
                }
            }
            let can_trade_marks = g.has("平民史观");
            for mask in subsets_range(g.cards.len(), 1, max_discard) {
                let marked = (mask & marks).count_ones();
                if mask & editions != 0 || (marked > 0 && !(can_trade_marks && marked >= 2)) {
                    continue;
                }
                let kept = hand_mask ^ mask;
                let mut ranks = [0u8; 15];
                let mut suits = [0u8; 4];
                let mut wild = 0u32;
                for i in indices(kept) {
                    let c = g.cards[i];
                    if c.mark == 8 {
                        continue;
                    }
                    ranks[c.rank as usize] += 1;
                    if c.mark == 3 {
                        wild += 1;
                    } else if (c.suit as usize) < suits.len() {
                        suits[c.suit as usize] += 1;
                    }
                }
                ranks[1] = ranks[14];
                let pairs = ranks[2..]
                    .iter()
                    .map(|&c| c.saturating_sub(1) as u32)
                    .sum::<u32>();
                let run = ranks[1..]
                    .windows(5)
                    .map(|w| w.iter().filter(|&&c| c > 0).count() as u32)
                    .max()
                    .unwrap();
                let same = *suits.iter().max().unwrap() as u32 + wild;
                let priority = (5 * pairs).max(same * same).max(run * run)
                    + mask.count_ones()
                    + 3 * (kept & base.scoring).count_ones();
                choices.push((priority, mask));
            }
            choices.sort_by_key(|x| std::cmp::Reverse(x.0));
            let mut shortlist = Vec::new();
            for count in 1..=5 {
                shortlist.extend(
                    choices
                        .iter()
                        .filter(|(_, m)| m.count_ones() == count)
                        .take(4)
                        .map(|x| x.1),
                );
            }
            let mut top = (0f64, 0u32, 0u32);
            let mut draw_buf = Vec::with_capacity(g.left.len());
            for discard in shortlist {
                let mut next = g.clone();
                next.discards -= 1;
                let faces = indices(discard).filter(|&i| g.face(g.cards[i])).count() as u32;
                for j in &mut next.contacts {
                    if j.name == "背叛者" {
                        j.growth += faces
                    }
                }
                let next_ctx = ScoreContext::new(&next, true);
                let mut value = 0.;
                let mut wins = 0;
                for sample in 1..=24 {
                    draw_into(&g.left, discard.count_ones() as usize, sample * 721, &mut draw_buf);
                    for (i, &c) in indices(discard).zip(draw_buf.iter()) {
                        next.cards[i] = c
                    }
                    next.cards.sort_by_key(|c| std::cmp::Reverse(c.rank));
                    let s = best_play_with_ctx(&next, &next_ctx).1;
                    next.cards.clone_from(&g.cards);
                    wins += u32::from(s.points >= g.gap());
                    value += s.points.min(g.gap()) as f64 / g.gap().max(1) as f64;
                    if started.elapsed() > Duration::from_millis(680) {
                        break;
                    }
                }
                if started.elapsed() > Duration::from_millis(680) {
                    break;
                }
                value = value / 24. + wins as f64 / 24.
                    + if discard & marks != 0 { 0.04 } else { 0. };
                if value > top.0 {
                    top = (value, discard, wins)
                }
            }
            if top.1 != 0
                && (top.0 > base.points as f64 / g.gap().max(1) as f64 + 0.03 || g.hands == 1)
            {
                a.action = "discard";
                a.mask = top.1;
                a.cards = describe(&g.cards, top.1);
                a.reason = "draw";
                a.odds = Some((top.2 * 100 + 12) / 24);
                a.order.clear();
                a.score = None;
                a.alternative = format!(
                    "{} · {}{}",
                    describe(&g.cards, m),
                    if base.estimated { "≈" } else { "" },
                    base.points
                );
            }
        }
    }
    if !a.order.is_empty() {
        a.action = "sort";
        a.reason = "order";
    }
    if a.action != "play" {
        a.card_order.clear();
        a.card_order_points = None;
    }
    a
}

fn forecast(g: &Game, samples: u64, need_order: bool) -> (f64, Vec<usize>) {
    let mut next = g.clone();
    let ctx = ScoreContext::new(&next, true);
    let mut total = 0.;
    let mut best_order = vec![];
    let mut gain = 0.;
    let hands = g.hand_size().min(12);
    let mut pool = Vec::with_capacity(g.pack.len());
    let mut replace = Vec::with_capacity(hands);
    for sample in 1..=samples {
        let attempts = g.discards.min(3);
        draw_into(&g.pack, hands + 5 * attempts as usize, sample * 811, &mut pool);
        let split_at = hands.min(pool.len());
        next.cards.clear();
        next.cards.extend_from_slice(&pool[..split_at]);
        let draws = &pool[split_at..];
        next.discards = g.discards;
        next.cards.sort_by_key(|c| std::cmp::Reverse(c.rank));
        let (mut final_mask, mut s) = best_play_with_ctx(&next, &ctx);
        // Compare a reachable redraw with the dealt hand. The same draws are used for each offer.
        let mut groups = [0; 4];
        let mut ranks = [0; 15];
        for c in &next.cards {
            if c.mark != 8 {
                ranks[c.rank as usize] += 1;
                if c.mark != 3 {
                    groups[c.suit as usize] += 1
                }
            }
        }
        let suit = (0..4).max_by_key(|&k| groups[k]).unwrap();
        let paired = next
            .cards
            .iter()
            .filter(|c| ranks[c.rank as usize] >= 2)
            .count();
        let flush = groups[suit] >= 3 && (paired < 4 || groups[suit] >= 4 || sample % 2 == 0);
        if flush || paired >= 4 {
            let wanted = |c: &Card| {
                c.mark != 8
                    && if flush {
                        c.suit as usize == suit || c.mark == 3
                    } else {
                        ranks[c.rank as usize] >= 2
                    }
            };
            let mut cursor = 0;
            for _ in 0..attempts {
                replace.clear();
                for (i, c) in next.cards.iter().enumerate() {
                    if !wanted(c) {
                        replace.push(i)
                    }
                }
                if next.cards.len() - replace.len() >= 5
                    || cursor >= draws.len()
                    || replace.is_empty()
                {
                    break;
                }
                for &i in replace.iter().rev().take(5.min(draws.len() - cursor)) {
                    next.cards[i] = draws[cursor];
                    cursor += 1;
                }
                next.discards -= 1;
                next.cards.sort_by_key(|c| std::cmp::Reverse(c.rank));
                let mut target = 0u32;
                for (i, c) in next.cards.iter().enumerate() {
                    if wanted(c) {
                        target |= 1 << i;
                        if target.count_ones() == 5 {
                            break;
                        }
                    }
                }
                if target.count_ones() == 5 {
                    let candidate = score_fast(&next, &ctx, target, true);
                    if candidate.points > s.points {
                        final_mask = target;
                        s = candidate;
                    }
                    break;
                }
            }
        }
        let value = (s.points as f64 + 1.).ln();
        total += value;
        if need_order && s.order_len > 0 {
            let original = score_fast(&next, &ctx, final_mask, false).points;
            let delta = value - (original as f64 + 1.).ln();
            if delta > gain {
                gain = delta;
                best_order = score_with_ctx(&next, &ctx, final_mask, true).order;
            }
        }
    }
    let economy = g.income(g.money) as f64 * 0.03;
    let horizon = if g.rounds > 0 {
        (g.rounds.saturating_sub(g.round) as f64 / 4.).min(1.)
    } else {
        1.
    };
    let marked_ratio =
        g.pack.iter().filter(|c| c.mark != 0).count() as f64 / g.pack.len().max(1) as f64;
    let growth =
        g.contacts
            .iter()
            .map(|j| match j.name {
                "苦修" | "两面派" | "节律之冠" | "双射之冠" | "博爱" | "火漆收藏家"
                | "幸运之冠" | "吞噬之冠" | "好事之徒" | "孤行之冠" | "偏爱之冠" | "独角之冠"
                | "混沌召唤" | "饱和集" | "笼络" => 0.15,
                "挑剔" | "交易" => 0.11,
                "衔尾之冠" => 0.10,
                "平民史观" => 0.06 + 0.25 * marked_ratio,
                "守财奴" => -0.10,
                _ => 0.,
            })
            .sum::<f64>();
    // A new retrigger also multiplies future enhancements on the same cards.
    let mut synergy = 0.;
    for j in &g.contacts {
        let count = match j.name {
            "安可" => g.pack.iter().filter(|&&c| g.face(c)).count(),
            "偶数至上" => g
                .pack
                .iter()
                .filter(|c| matches!(c.rank, 2 | 4 | 6 | 8 | 10))
                .count(),
            "奇数至上" => g
                .pack
                .iter()
                .filter(|c| matches!(c.rank, 3 | 5 | 7 | 9 | 14))
                .count(),
            _ => continue,
        };
        let paired = match j.name {
            "安可" => g.has("上流阶层") || g.has("首秀") || g.has("加冕"),
            "偶数至上" => g.has("偶合之冠"),
            _ => g.has("奇巧之冠"),
        };
        let probability = 1. - (1. - count as f64 / g.pack.len().max(1) as f64).powi(hands as i32);
        synergy += probability * if paired { 0.44 } else { 0.07 };
    }
    (
        total / samples as f64 + economy * horizon + growth * horizon + synergy,
        best_order,
    )
}

fn evaluate_seal_value(g: &Game, name: &str) -> f64 {
    if name == "溢流" {
        return g.money.min(20) as f64 * 0.04;
    }
    let mut bonus = 0.0;
    let mut state = g.clone();
    let mut changed = g.clone();
    let base_ctx = ScoreContext::new(&state, true);
    let mut draw_buf = Vec::with_capacity(state.pack.len());
    let hand_sz = state.hand_size();
    let seal_changes_ctx = matches!(name, "裂变" | "衰变")
        || g.contacts.iter().any(|j| {
            matches!(
                j.name,
                "混沌之冠" | "蛰伏者" | "全成就者" | "火漆收藏家" | "博爱" | "强盗" | "奸细"
            )
        });
    for sample in 1..=3 {
        draw_into(&g.pack, hand_sz, sample * 811, &mut draw_buf);
        state.cards.clear();
        state.cards.extend_from_slice(&draw_buf);
        let (m, s) = best_play_with_ctx(&state, &base_ctx);
        let mut best_use = 0.;
        let targets = seal_targets(name, state.cards.len());
        for target in targets
            .into_iter()
            .filter(|&t| {
                t & m != 0
                    || matches!(
                        name,
                        "枷锁" | "熄迹" | "衰变" | "结晶" | "趋光" | "振翅" | "生息"
                    )
            })
            .take(12)
        {
            changed.clone_from(&state);
            change(&mut changed, name, target);
            let candidate = if seal_changes_ctx {
                let c_ctx = ScoreContext::new(&changed, true);
                best_play_with_ctx(&changed, &c_ctx).1
            } else {
                best_play_with_ctx(&changed, &base_ctx).1
            };
            let gain = ((candidate.points + 1) as f64 / (s.points + 1) as f64).ln()
                + candidate.coins * 0.03;
            if gain > best_use {
                best_use = gain
            }
        }
        bonus += best_use / 6.;
    }
    bonus
}

pub fn shop(g: &Game, offers: &[Offer], refresh: u32) -> Advice {
    let mut a = Advice {
        shop: true,
        action: "next",
        reason: "interest",
        money: g.money,
        round: g.round,
        rounds: g.rounds,
        ..Default::default()
    };
    let samples = if g.hand_size() > 9 { 12 } else { 32 };
    let (baseline, order) = forecast(g, samples, true);
    let mut best = 0.055;
    let held_seal_values: Vec<f64> = if g.seals.len() >= g.seal_capacity && !g.seals.is_empty() {
        g.seals
            .iter()
            .map(|&s| if s.is_empty() { f64::MAX } else { evaluate_seal_value(g, s) })
            .collect()
    } else {
        Vec::new()
    };
    for (index, o) in offers.iter().enumerate() {
        if offers[..index]
            .iter()
            .any(|p| p.name == o.name && p.price == o.price && p.extra == o.extra)
        {
            continue;
        }
        let info = CONTACTS.contains(&o.name);
        // In Red Vine, even 狂热 (知情者上限+1, extra == 4) requires an empty contact slot to buy.
        let full = info && g.contacts.len() >= g.capacity;
        let choices = if full { g.contacts.len() } else { 1 };
        for i in 0..choices {
            let mut next = g.clone();
            let mut sell = None;
            let mut sell_seal = None;
            if full {
                if g.contacts[i].extra == 5 || g.contacts[i].sell == 0 {
                    continue;
                }
                let old = next.contacts.remove(i);
                if old.extra == 4 {
                    continue;
                }
                sell = Some(i);
                next.money += old.sell;
            }
            if next.money < o.price {
                continue;
            }
            next.money -= o.price;
            let mut bonus = 0.;
            if info {
                if o.extra == 4 {
                    next.capacity += 1;
                    let horizon = if g.rounds > 0 {
                        (g.rounds.saturating_sub(g.round) as f64 / 4.).min(1.)
                    } else {
                        1.
                    };
                    bonus += 0.12 * horizon;
                }
                next.contacts.push(Contact {
                    name: o.name,
                    extra: o.extra,
                    ..Default::default()
                });
                if matches!(o.name, "安可" | "奇数至上" | "偶数至上")
                    && g.seals.len() < g.seal_capacity
                {
                    let can_enhance = offers.iter().any(|s| {
                        matches!(s.name, "赋权" | "矫饰" | "取悦" | "献礼" | "威慑")
                            && s.price <= next.money
                    });
                    if can_enhance && (o.name != "安可" || next.pack.iter().any(|&c| next.face(c)))
                    {
                        bonus = (2f64).ln() * 0.55;
                    }
                }
            } else if let Some(k) = SODAS.iter().position(|&s| s == o.name) {
                next.levels[k] += 1;
                next.sodas += 1;
            } else if SEALS.contains(&o.name) && g.seals.len() < g.seal_capacity {
                bonus = evaluate_seal_value(&next, o.name);
            } else if SEALS.contains(&o.name)
                && g.seals.len() >= g.seal_capacity
                && !held_seal_values.is_empty()
                && !g.seals.contains(&o.name)
            {
                if let Some((weak_idx, &weak_val)) = held_seal_values
                    .iter()
                    .enumerate()
                    .min_by(|a, b| a.1.total_cmp(b.1))
                {
                    let cand_val = evaluate_seal_value(&next, o.name);
                    if cand_val > weak_val + 0.14 {
                        bonus = cand_val - weak_val;
                        sell_seal = Some(weak_idx);
                    } else {
                        continue;
                    }
                } else {
                    continue;
                }
            } else {
                continue;
            }
            let gain = forecast(&next, samples, false).0 - baseline + bonus - o.price as f64 * 0.013;
            if gain > best {
                best = gain;
                a.action = if sell.is_some() {
                    "sell"
                } else if sell_seal.is_some() {
                    "sellSeal"
                } else {
                    "buy"
                };
                a.item = o.name.into();
                a.slot = sell.or(sell_seal).unwrap_or(o.slot);
                a.cost = Some(o.price);
                a.balance = Some(next.money);
                a.reason = if sell.is_some() || sell_seal.is_some() {
                    "replace"
                } else if o.name == "亲与爱" {
                    "flush"
                } else {
                    "build"
                };
                a.alternative = if let Some(k) = sell {
                    g.contacts[k].name.to_owned()
                } else if let Some(k) = sell_seal {
                    g.seals[k].to_owned()
                } else {
                    String::new()
                };
            }
        }
    }
    if a.action == "next" {
        if !order.is_empty() {
            a.action = "sort";
            a.order = order;
            a.reason = "order"
        } else if refresh > 0
            && (g.rounds == 0 || g.round < g.rounds)
            && ((g.contacts.len() < g.capacity
                && g.money >= refresh + if g.deck == 3 { 8 } else { 25 })
                || (g.contacts.len() >= g.capacity
                    && g.money
                        >= refresh
                            + if g.deck == 3 {
                                18
                            } else if g.has("好事之徒") {
                                25
                            } else {
                                35
                            }))
        {
            a.action = "refresh";
            a.cost = Some(refresh);
            a.balance = Some(g.money - refresh);
            a.reason = "search";
        }
    }
    a
}
