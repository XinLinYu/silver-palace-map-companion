use serde::{Deserialize, Serialize};

pub const CONTACTS: [&str; 72] = [
    "霜雪之冠",
    "血蔷之冠",
    "金月之冠",
    "长风之冠",
    "双子之冠",
    "众者之冠",
    "镜中之冠",
    "流淌之冠",
    "同乐之冠",
    "孪生之冠",
    "三位之冠",
    "默契之冠",
    "承继之冠",
    "血亲之冠",
    "辐射",
    "白银生长",
    "节俭",
    "平民史观",
    "节律之冠",
    "上流阶层",
    "首秀",
    "穷途之冠",
    "同谋",
    "偶合之冠",
    "奇巧之冠",
    "特权",
    "挑剔",
    "衔尾之冠",
    "双射之冠",
    "两面派",
    "互斥集",
    "笼络",
    "饱和集",
    "二进之冠",
    "弃子之冠",
    "储君之冠",
    "火漆收藏家",
    "宽容",
    "同盟",
    "交易",
    "背叛者",
    "奇数至上",
    "偶数至上",
    "跳跃",
    "混沌之冠",
    "博爱",
    "混沌召唤",
    "幸运之冠",
    "最后一战",
    "职业酒客",
    "蛰伏者",
    "吞噬之冠",
    "公信之冠",
    "偏爱之冠",
    "初衷之冠",
    "高等教育",
    "强盗",
    "刺客",
    "投机者",
    "守财奴",
    "稳定结构",
    "亲与爱",
    "顺与从",
    "群像",
    "安可",
    "孤行之冠",
    "独角之冠",
    "全成就者",
    "苦修",
    "加冕",
    "好事之徒",
    "奸细",
];
pub const SEALS: [&str; 18] = [
    "赋权", "升格", "炼金", "溢流", "结晶", "振翅", "生息", "趋光", "嬗变", "熄迹", "献礼", "枷锁",
    "威慑", "矫饰", "取悦", "裂变", "机遇", "衰变",
];
pub const TYPES: [&str; 9] = [
    "散证",
    "成对",
    "双发",
    "三方",
    "连环",
    "同族",
    "三二互证",
    "四家族",
    "族中秘闻",
];
pub const SODAS: [&str; 9] = [
    "孤独拉格",
    "琥珀拉格",
    "双料拉格",
    "三花拉格",
    "五月拉格",
    "同心拉格",
    "烟熏拉格",
    "四彩拉格",
    "完美拉格",
];
pub const DECKS: [&str; 6] = ["孤棘", "求知", "无冕", "逢源", "会饮", "纯心"];
pub const MARKS: [&str; 9] = [
    "", "劫夺", "重啸", "形变", "献身", "蛰伏", "挟持", "契机", "混沌",
];
pub const EXTRAS: [&str; 6] = ["", "恐惧", "狡猾", "愉悦", "狂热", "宿命"];
const BASE: [(u32, u32, u32, u32); 9] = [
    (10, 1, 10, 2),
    (30, 2, 15, 2),
    (40, 2, 20, 2),
    (40, 3, 20, 2),
    (40, 4, 30, 3),
    (50, 6, 15, 3),
    (60, 6, 25, 3),
    (80, 8, 40, 4),
    (100, 10, 40, 5),
];

pub fn named(text: &str) -> Option<&'static str> {
    let s = text.trim_matches(|c: char| !('\u{4e00}'..='\u{9fff}').contains(&c));
    if matches!(s, "煙熏拉格" | "煙燻拉格" | "烟燻拉格") {
        return Some("烟熏拉格");
    }
    if s == "相冲突集" {
        return Some("互斥集");
    }
    CONTACTS
        .into_iter()
        .chain(SEALS)
        .chain(SODAS)
        .find(|&n| n == s)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Card {
    pub rank: u8,
    pub suit: u8,
    pub mark: u8,
    pub extra: u8,
}

impl Card {
    pub fn label(self) -> String {
        if self.mark == 8 {
            return "混沌".into();
        }
        let rank = match self.rank {
            11 => "J".into(),
            12 => "Q".into(),
            13 => "K".into(),
            14 => "A".into(),
            v => v.to_string(),
        };
        format!("{}{rank}", ["❄", "❀", "☾", "🪶"][self.suit as usize])
    }
    fn even(self) -> bool {
        self.mark != 8 && self.rank >= 2 && self.rank <= 10 && self.rank % 2 == 0
    }
    fn odd(self) -> bool {
        self.mark != 8 && (self.rank == 14 || self.rank <= 9 && self.rank % 2 == 1)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Contact {
    pub name: &'static str,
    pub extra: u8,
    pub growth: u32,
    pub sell: u32,
    pub needs_sync: bool,
}

pub fn is_growing_contact(name: &str) -> bool {
    matches!(
        name,
        "火漆收藏家"
            | "背叛者"
            | "苦修"
            | "节律之冠"
            | "博爱"
            | "吞噬之冠"
            | "双射之冠"
            | "两面派"
            | "孤行之冠"
            | "好事之徒"
            | "笼络"
            | "饱和集"
            | "强盗"
            | "奸细"
            | "投机者"
            | "稳定结构"
    )
}

fn parse_float_after(text: &str) -> Option<f64> {
    let mut s = String::new();
    let mut started = false;
    for ch in text.chars() {
        let mapped = match ch {
            '0'..='9' | '.' => Some(ch),
            'l' | 'I' | '|' if !started => Some('1'),
            ' ' | '\t' if !started => continue,
            _ => None,
        };
        if let Some(c) = mapped {
            if c == '.' && s.contains('.') {
                break;
            }
            started = true;
            s.push(c);
        } else if started {
            break;
        }
    }
    s.parse::<f64>().ok()
}

/// Parses live accumulated growth from a contact detail popup (e.g. `当前可信度+24`,
/// `当前可信度×1.3`, `当前传闻+45`).
pub fn parse_growth(name: &str, detail: &str) -> Option<u32> {
    if !is_growing_contact(name) {
        return None;
    }
    if let Some(rest) = detail.split("当前可信度").nth(1) {
        let trimmed = rest.trim_start();
        if let Some(after) = trimmed.strip_prefix('+').or_else(|| trimmed.strip_prefix('＋')) {
            let v = parse_float_after(after)?;
            let step = match name {
                "饱和集" | "孤行之冠" => 4.0,
                "双射之冠" => 8.0,
                "稳定结构" => 10.0,
                _ => return None,
            };
            return Some((v / step).round().max(0.0) as u32);
        }
        if let Some(after) = trimmed
            .strip_prefix('×')
            .or_else(|| trimmed.strip_prefix('x'))
            .or_else(|| trimmed.strip_prefix('X'))
            .or_else(|| trimmed.strip_prefix('*'))
        {
            let v = parse_float_after(after)?;
            let step = match name {
                "火漆收藏家" | "两面派" | "吞噬之冠" | "好事之徒" => 0.1,
                "博爱" | "投机者" => 0.2,
                "苦修" | "奸细" => 0.3,
                _ => return None,
            };
            return Some(((v - 1.0) / step).round().max(0.0) as u32);
        }
    }
    if let Some(rest) = detail.split("当前传闻").nth(1) {
        let trimmed = rest.trim_start();
        if let Some(after) = trimmed.strip_prefix('+').or_else(|| trimmed.strip_prefix('＋')) {
            let v = parse_float_after(after)?;
            let step = match name {
                "背叛者" => 5.0,
                "节律之冠" => 15.0,
                "强盗" | "好事之徒" => 20.0,
                "笼络" => 50.0,
                _ => return None,
            };
            return Some((v / step).round().max(0.0) as u32);
        }
    }
    None
}

#[derive(Clone, Debug)]
pub struct Game {
    pub deck: usize,
    pub cards: Vec<Card>,
    pub pack: Vec<Card>,
    pub left: Vec<Card>,
    pub levels: [u32; 9],
    pub known: [bool; 9],
    pub pending_levels: [bool; 9],
    pub contacts: Vec<Contact>,
    pub seals: Vec<&'static str>,
    pub target: u64,
    pub score: u64,
    pub hands: u32,
    pub discards: u32,
    pub money: u32,
    pub round: u32,
    pub rounds: u32,
    pub capacity: usize,
    pub seal_capacity: usize,
    pub estimated: bool,
    pub played: u32,
    pub marked: u32,
    pub sodas: u32,
    pub last_kind: Option<usize>,
}

impl Game {
    pub fn new(deck: usize) -> Self {
        let pack: Vec<_> = (0..4)
            .flat_map(|suit| {
                (2..=14)
                    .filter(move |r| deck != 2 || !(11..=13).contains(r))
                    .map(move |rank| Card {
                        rank,
                        suit: if deck == 5 { 2 + suit % 2 } else { suit },
                        ..Card::default()
                    })
            })
            .collect();
        Self {
            deck,
            cards: vec![],
            left: pack.clone(),
            pack,
            levels: [1; 9],
            known: [false; 9],
            pending_levels: [false; 9],
            contacts: vec![],
            seals: vec![],
            target: 0,
            score: 0,
            hands: if deck == 1 { 3 } else { 4 },
            discards: 4,
            money: if deck == 0 { 15 } else { 5 },
            round: 0,
            rounds: 0,
            capacity: match deck {
                1 => 6,
                4 => 4,
                _ => 5,
            },
            seal_capacity: 2,
            estimated: false,
            played: 0,
            marked: 0,
            sodas: 0,
            last_kind: None,
        }
    }
    pub fn has(&self, name: &str) -> bool {
        self.contacts.iter().any(|c| c.name == name)
    }
    pub fn remove_seen(&mut self, card: Card) {
        let match_kind = |c: &Card| {
            if card.mark == 8 {
                c.mark == 8
            } else {
                c.mark != 8 && c.rank == card.rank && c.suit == card.suit
            }
        };
        if let Some(i) = self.left.iter().position(|&c| c == card) {
            self.left.swap_remove(i);
        } else if let Some(i) = self.left.iter().position(match_kind) {
            self.left.swap_remove(i);
            self.estimated = true;
        } else if !self.pack.iter().any(match_kind) {
            self.estimated = true;
        }
    }
    pub fn gap(&self) -> u64 {
        self.target.saturating_sub(self.score)
    }
    pub fn face(&self, card: Card) -> bool {
        card.mark != 8 && ((11..=13).contains(&card.rank) || self.has("群像"))
    }
    pub fn hand_size(&self) -> usize {
        let mut h: usize = if self.deck == 4 { 10 } else { 8 };
        for j in &self.contacts {
            match j.name {
                "特权" => h += 1,
                "交易" => h = h.saturating_sub(1),
                "守财奴" => h += 2,
                _ => (),
            }
        }
        h
    }
    pub fn income(&self, balance: u32) -> u32 {
        if self.deck == 3 {
            return self.hands.saturating_sub(1) + self.discards;
        }
        self.hands.saturating_sub(1)
            + (balance / 5).min(5)
            + 4 * self.has("白银生长") as u32
            + self.sodas * self.has("职业酒客") as u32
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Score {
    pub kind: usize,
    pub chips: u32,
    pub mult: f64,
    pub points: u64,
    pub estimated: bool,
    pub scoring: u32,
    pub coins: f64,
    pub order: Vec<usize>,
    #[serde(skip)]
    pub has_pair: bool,
    #[serde(skip)]
    pub has_straight: bool,
    #[serde(skip)]
    pub flush_count: u32,
}

pub fn indices(mut mask: u32) -> impl Iterator<Item = usize> {
    std::iter::from_fn(move || {
        if mask == 0 {
            return None;
        }
        let bit = mask.trailing_zeros();
        mask &= mask - 1;
        Some(bit as usize)
    })
}

pub fn subsets(n: usize, limit: u32) -> impl Iterator<Item = u32> {
    (1..(1u32 << n.min(16))).filter(move |m| m.count_ones() <= limit)
}

fn extra(e: u8, chips: &mut u32, mult: &mut f64) {
    match e {
        1 => *chips += 50,
        2 => *mult += 10.,
        3 => *mult *= 1.5,
        _ => (),
    }
}

pub fn score(g: &Game, mask: u32, optimize: bool) -> Score {
    let mut ranks = [0u32; 15];
    let mut suits = [0u32; 4];
    let mut wild = 0;
    let mut chaos = 0;
    let alliance = g.has("同盟");
    let mut high = 0;
    let mut single = 0;
    for i in indices(mask) {
        let card = g.cards[i];
        let bit = 1 << i;
        if card.mark == 8 {
            chaos |= bit;
            continue;
        }
        let r = card.rank as usize;
        ranks[r] |= bit;
        if r > high {
            high = r;
            single = bit
        }
        if card.mark == 3 {
            wild |= bit
        } else {
            suits[card.suit as usize] |= bit
        }
    }
    if alliance {
        suits[0] |= suits[3];
        suits[3] = suits[0];
        suits[1] |= suits[2];
        suits[2] = suits[1]
    }
    for s in &mut suits {
        *s |= wild
    }
    let flush = *suits.iter().max_by_key(|s| s.count_ones()).unwrap();
    let mut pair = 0;
    let mut triple = 0;
    let mut four = 0;
    for &v in &ranks[2..] {
        let n = v.count_ones();
        if n >= 2 {
            pair |= v
        }
        if n >= 3 {
            triple = v
        }
        if n >= 4 {
            four = v
        }
    }
    let double = pair != triple && pair.count_ones() >= 4;
    let limit = if g.has("宽容") { 4 } else { 5 };
    let mut run = 0;
    if (mask & !chaos).count_ones() >= limit {
        let gap = if g.has("跳跃") { 2 } else { 1 };
        ranks[1] = ranks[14];
        let mut seq = 0u32;
        let mut last = 0;
        for (r, &v) in ranks.iter().enumerate() {
            if v == 0 {
                continue;
            }
            if r - last > gap {
                seq = 0
            }
            seq |= v & v.wrapping_neg();
            last = r;
            if seq.count_ones() >= limit {
                run = seq
            }
        }
    }
    let straight = run != 0;
    let same = flush.count_ones() >= limit;
    let (kind, mut scoring) = if straight && same {
        (8, run | flush)
    } else if four != 0 {
        (7, four)
    } else if triple != 0 && double {
        (6, pair)
    } else if same {
        (5, flush)
    } else if straight {
        (4, run)
    } else if triple != 0 {
        (3, triple)
    } else if double {
        (2, pair)
    } else if pair != 0 {
        (1, pair)
    } else {
        (0, single)
    };
    scoring |= chaos;
    if g.has("辐射") {
        scoring = mask
    }
    let (b, m, db, dm) = BASE[kind];
    let lvl = g.levels[kind].clamp(1, 10000);
    let mut chips = b + (lvl - 1) * db;
    let mut mult = (m + (lvl - 1) * dm) as f64;
    let mut uncertain = g.estimated || !g.known[kind];
    let mut coins = 0.;
    let n = scoring.count_ones();
    let unused = mask.count_ones() - n;
    let mut scoring_ranks = 0u32;
    let mut scoring_distinct = true;
    for i in indices(scoring) {
        let c = g.cards[i];
        if c.mark == 8 {
            continue;
        }
        let bit = 1u32 << c.rank;
        if scoring_ranks & bit != 0 {
            scoring_distinct = false;
        }
        scoring_ranks |= bit;
    }
    let mut marked = 0;
    let crown = if optimize {
        g.contacts.iter().position(|j| j.name == "加冕")
    } else {
        None
    };
    let mut early = [0.; 16];
    for i in indices(scoring) {
        let card = g.cards[i];
        let face = g.face(card);
        let repeats=1+g.contacts.iter().filter(|j|match j.name{
            "安可"=>face,"奇数至上"=>card.odd(),"偶数至上"=>card.even(),_=>false
        }&&card.mark!=8).count();
        if card.mark != 0 {
            marked += 1
        }
        for _ in 0..repeats {
            chips += if card.mark == 8 {
                0
            } else {
                match card.rank {
                    14 => 11,
                    r => r.min(10) as u32,
                }
            };
            match card.mark {
                1 => chips += 30,
                2 => mult += 4.,
                4 => mult *= 2.,
                7 => {
                    uncertain = true;
                    coins += 1.4
                }
                8 => chips += 50,
                _ => (),
            }
            extra(card.extra, &mut chips, &mut mult);
            let crowned = crown.is_some() && matches!(card.rank, 12 | 13) && card.mark != 8;
            if crown.is_some() {
                let scale = if card.mark == 4 { 2. } else { 1. }
                    * if card.extra == 3 { 1.5 } else { 1. }
                    * if crowned { 2. } else { 1. };
                for benefit in &mut early {
                    *benefit *= scale
                }
            }
            for (slot, j) in g.contacts.iter().enumerate() {
                let before = mult;
                match j.name {
                    "霜雪之冠" if suits[0] & (1 << i) != 0 => mult += 3.,
                    "血蔷之冠" if suits[1] & (1 << i) != 0 => mult += 3.,
                    "金月之冠" if suits[2] & (1 << i) != 0 => mult += 3.,
                    "长风之冠" if suits[3] & (1 << i) != 0 => mult += 3.,
                    "上流阶层" if face && card.mark != 8 => chips += 30,
                    "首秀" if face && card.mark != 8 => mult += 6.,
                    "偶合之冠" if card.even() && card.mark != 8 => mult += 4.,
                    "奇巧之冠" if card.odd() && card.mark != 8 => chips += 31,
                    "加冕" if matches!(card.rank, 12 | 13) && card.mark != 8 => mult *= 2.,
                    "储君之冠" if card.mark == 0 && card.extra == 0 => {
                        chips += 3;
                        mult += 2.
                    }
                    _ => (),
                }
                if crowned && Some(slot) != crown {
                    early[slot] += mult - before
                }
            }
        }
    }
    for (i, c) in g.cards.iter().enumerate() {
        if mask & (1 << i) == 0 {
            match c.mark {
                5 => {
                    mult *= 1.5;
                    for benefit in &mut early {
                        *benefit *= 1.5
                    }
                }
                6 => coins += 3.,
                _ => (),
            }
        }
    }
    // Each remaining trigger is affine. Pairwise exchange gives the optimal order without n! rescoring.
    let mut effects = [(0., 1.); 16];
    let mut order = [0usize; 16];
    for (i, j) in g.contacts.iter().take(16).enumerate() {
        let mut add = 0.;
        let mut factor = 1.;
        let k = j.growth;
        match j.name {
            "双子之冠" if pair != 0 => add = 8.,
            "众者之冠" if triple != 0 => add = 12.,
            "镜中之冠" if double => add = 10.,
            "流淌之冠" if straight => add = 12.,
            "同乐之冠" if same => add = 10.,
            "孪生之冠" if pair != 0 => chips += 50,
            "三位之冠" if triple != 0 => chips += 80,
            "默契之冠" if double => chips += 60,
            "承继之冠" if straight => chips += 60,
            "血亲之冠" if same => chips += 60,
            "节俭" => chips += 25 * g.discards,
            "节律之冠" => chips += 15 * (k + straight as u32),
            "穷途之冠" if g.discards >= 2 => add = 15.,
            "同谋" => add = 3. * g.contacts.len() as f64,
            "双射之冠" => add = 8. * (k + (pair != 0) as u32) as f64,
            "互斥集" if n >= 2 && scoring_distinct => chips += 60,
            "笼络" => chips += 50 * (k + (straight && flush.count_ones() >= 3) as u32),
            "饱和集" => add = 4. * (k + (n == 5) as u32) as f64,
            "二进之冠" if n == 2 => add = 15.,
            "弃子之冠" => chips += 20 * unused,
            "火漆收藏家" | "两面派" => factor += 0.1 * k as f64,
            "背叛者" => chips += 5 * k,
            "混沌之冠" => chips += 25 * g.pack.iter().filter(|c| c.mark == 8).count() as u32,
            "博爱" | "投机者" => factor += 0.2 * k as f64,
            "最后一战" if g.hands == 1 => factor = 3.,
            "蛰伏者" => {
                factor += 0.15 * (g.pack.iter().filter(|c| c.mark != 0).count() / 2) as f64
            }
            "吞噬之冠" => factor += 0.1 * (k + marked) as f64,
            "公信之冠" => {
                add = 2. * g.levels.iter().sum::<u32>() as f64;
                uncertain |= g.known.contains(&false)
            }
            "初衷之冠" if kind == 0 && g.last_kind == Some(0) => coins += 7.,
            "高等教育" => chips += lvl * 15,
            "强盗" => chips += k * 20,
            "刺客" => {
                add = 10.
                    * (if g.deck == 2 { 40usize } else { 52 }).saturating_sub(g.pack.len()) as f64
            }
            "稳定结构" => add = 10. * (k + (unused == 2) as u32) as f64,
            "亲与爱" if same => factor = 2.,
            "顺与从" if straight => factor = 3.,
            "孤行之冠" => add = 4. * (k + unused) as f64,
            "全成就者" => {
                factor += 0.3
                    * g.pack
                        .iter()
                        .fold(0u32, |a, c| a | ((1 << c.mark) & !1))
                        .count_ones() as f64
            }
            "苦修" | "奸细" => factor += 0.3 * k as f64,
            "好事之徒" => {
                chips += 20 * k;
                factor += 0.1 * k as f64
            }
            _ => (),
        }
        if j.extra == 1 {
            chips += 50
        }
        if j.extra == 2 {
            add += 10.
        }
        if j.extra == 3 {
            factor *= 1.5;
            add *= 1.5
        }
        effects[i] = (add, factor);
        order[i] = i;
    }
    let order = &mut order[..g.contacts.len().min(16)];
    let apply = |x: f64, i: usize| x * effects[i].1 + effects[i].0;
    let original = order.iter().copied().fold(mult, apply);
    if optimize {
        // Identity functions commute with everything, keep them in their slots.
        for i in 0..order.len() {
            for j in i + 1..order.len() {
                let (a, b) = (order[i], order[j]);
                if apply(apply(0., b), a) > apply(apply(0., a), b) + 1e-9 {
                    order.swap(i, j)
                }
            }
        }
    }
    let mut best = order.iter().copied().fold(mult, apply);
    if let Some(pivot) = crown.filter(|_| early.iter().any(|&v| v > 0.)) {
        // 加冕 doubles earlier, per-card additions. For each split around it the
        // remaining end-of-hand effects can be ordered independently on each side.
        let base = mult - early[..pivot].iter().sum::<f64>();
        let mut sorted = [0usize; 16];
        sorted[..order.len()].copy_from_slice(order);
        let mut candidate = [0; 16];
        best = original;
        for split in 0..(1usize << order.len().saturating_sub(1)) {
            let mut x = base;
            let mut pos = 0;
            for &i in &sorted[..order.len()] {
                if i != pivot && split & (1 << (i - usize::from(i > pivot))) != 0 {
                    x += early[i];
                    candidate[pos] = i;
                    pos += 1;
                }
            }
            candidate[pos] = pivot;
            pos += 1;
            for &i in &sorted[..order.len()] {
                if i != pivot && split & (1 << (i - usize::from(i > pivot))) == 0 {
                    candidate[pos] = i;
                    pos += 1;
                }
            }
            let value = candidate[..pos].iter().copied().fold(x, apply);
            if value > best + 1e-8 {
                best = value;
                order.copy_from_slice(&candidate[..pos])
            }
        }
    }
    let points = (chips as f64 * best + 1e-7).floor() as u64;
    Score {
        kind,
        chips,
        mult: best,
        points,
        estimated: uncertain,
        scoring,
        coins,
        order: if best > original + 1e-8 {
            order.to_vec()
        } else {
            vec![]
        },
        has_pair: pair != 0,
        has_straight: straight,
        flush_count: flush.count_ones(),
    }
}
