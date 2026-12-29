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

/// Normalizes Traditional Chinese characters used across Red Vine items, hand types,
/// editions, and UI labels into their canonical Simplified Chinese forms.
pub fn normalize_zh(text: &str) -> String {
    text.chars()
        .map(|ch| match ch {
            '雙' => '双', '眾' => '众', '長' => '长', '風' => '风', '鏡' => '镜', '樂' => '乐',
            '攣' => '挛', '繼' => '继', '親' => '亲', '輻' => '辐', '銀' => '银', '節' => '节',
            '儉' => '俭', '觀' => '观', '階' => '阶', '層' => '层', '窮' => '穷', '謀' => '谋',
            '權' => '权', '銜' => '衔', '兩' => '两', '籠' => '笼', '絡' => '络', '飽' => '饱',
            '進' => '进', '棄' => '弃', '儲' => '储', '寬' => '宽', '數' => '数', '躍' => '跃',
            '愛' => '爱', '喚' => '唤', '運' => '运', '後' => '后', '戰' => '战', '職' => '职',
            '業' => '业', '蟄' => '蛰', '強' => '强', '盜' => '盗', '機' => '机', '財' => '财',
            '穩' => '稳', '構' => '构', '與' => '与', '順' => '顺', '從' => '从', '獨' => '独',
            '細' => '细', '賦' => '赋', '煉' => '炼', '結' => '结', '趨' => '趋', '變' => '变',
            '跡' => '迹', '獻' => '献', '禮' => '礼', '鎖' => '锁', '懾' => '慑', '矯' => '矫',
            '飾' => '饰', '悅' => '悦', '證' => '证', '對' => '对', '發' => '发', '連' => '连',
            '環' => '环', '聞' => '闻', '煙' => '烟', '燻' => '熏', '無' => '无', '會' => '会',
            '飲' => '饮', '純' => '纯', '奪' => '夺', '嘯' => '啸', '挾' => '挟', '懼' => '惧',
            '熱' => '热', '當' => '当', '傳' => '传', '邊' => '边', '務' => '务', '購' => '购',
            '選' => '选', '賣' => '卖', '見' => '见', '說' => '说', '級' => '级', '複' => '复',
            '製' => '制', '毀' => '毁', '獲' => '获', '這' => '这', '張' => '张', '計' => '计',
            '個' => '个', '線' => '线', '滿' => '满', '為' => '为', '開' => '开', '時' => '时',
            '擊' => '击', '敗' => '败', '點' => '点', '於' => '于', '還' => '还', '來' => '来',
            '將' => '将', '應' => '应', '過' => '过', '標' => '标', '記' => '记', '錄' => '录',
            '單' => '单', '總' => '总', '餘' => '余', '僅' => '仅', '裏' | '裡' => '里',
            '處' => '处', '續' => '续', '競' => '竞', '勝' => '胜', '盡' => '尽', '關' => '关',
            '遊' => '游', '戲' => '戏', '終' => '终', '確' => '确', '認' => '认', '換' => '换',
            _ => ch,
        })
        .collect()
}

pub fn named(text: &str) -> Option<&'static str> {
    let norm = normalize_zh(text);
    let s = norm.trim_matches(|c: char| !('\u{4e00}'..='\u{9fff}').contains(&c));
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
            | "偏爱之冠"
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
    let norm = normalize_zh(detail);
    let detail = norm.as_str();
    if name == "偏爱之冠" {
        if let Some(rest) = detail.split("当前").nth(1) {
            if let Some(v) = parse_float_after(rest) {
                return Some(v.round().max(0.0) as u32);
            }
        }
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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub card_order: Vec<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card_order_points: Option<u64>,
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

/// Iterates all `n`-bit masks (with `n <= 16`) whose popcount lies in `min_k..=max_k`.
/// Uses Gosper's hack so each combination is generated in O(1) without scanning excluded masks.
/// Within each popcount `k`, masks are yielded in strictly ascending numeric order.
pub fn subsets_range(n: usize, min_k: u32, max_k: u32) -> impl Iterator<Item = u32> {
    let n = n.min(16);
    let hi = max_k.min(n as u32);
    let mut k = min_k.max(1);
    let limit_mask = 1u32 << n;
    let mut cur = if k <= hi && n > 0 {
        (1u32 << k) - 1
    } else {
        limit_mask
    };
    std::iter::from_fn(move || {
        while cur >= limit_mask {
            k += 1;
            if k > hi {
                return None;
            }
            cur = (1u32 << k) - 1;
        }
        let out = cur;
        let c = cur & cur.wrapping_neg();
        let r = cur + c;
        cur = (((r ^ cur) >> 2) / c) | r;
        Some(out)
    })
}

pub fn subsets(n: usize, limit: u32) -> impl Iterator<Item = u32> {
    subsets_range(n, 1, limit)
}

#[derive(Clone, Copy, Debug)]
#[repr(u8)]
enum CardOp {
    FrostSuit0,
    RoseSuit1,
    MoonSuit2,
    WindSuit3,
    HighSociety,
    Debut,
    EvenMult,
    OddChips,
    Crown,
    Heir,
}

#[derive(Clone, Copy, Debug)]
#[repr(u8)]
enum EndOp {
    Static,
    PairAdd8,
    TripleAdd12,
    DoubleAdd10,
    StraightAdd12,
    SameAdd10,
    PairChips50,
    TripleChips80,
    DoubleChips60,
    StraightChips60,
    SameChips60,
    Frugal,
    RhythmCrown,
    Desperate,
    BijectionCrown,
    DisjointSet,
    WinOver,
    SaturatedSet,
    BinaryCrown,
    DiscardCrown,
    DevourCrown,
    OriginalIntent,
    HigherEd,
    StableStruct,
    Kinship,
    Obedience,
    LoneCrown,
}

#[derive(Clone, Copy, Debug)]
struct EndContactPlan {
    op: EndOp,
    growth: u32,
    extra: u8,
    base_chips: u32,
    base_add: f64,
    base_factor: f64,
}

impl EndContactPlan {
    const EMPTY: Self = Self {
        op: EndOp::Static,
        growth: 0,
        extra: 0,
        base_chips: 0,
        base_add: 0.0,
        base_factor: 1.0,
    };
}

/// Precompiled, stack-only evaluation plan for a `Game`'s fixed contacts, pack, and levels.
/// Eliminates repeated UTF-8 contact name comparisons and O(|pack|) scans inside tight solver loops.
#[derive(Clone, Copy, Debug)]
pub struct ScoreContext {
    alliance: bool,
    tolerant: bool,
    shortcut: bool,
    splash: bool,
    group_portrait: bool,
    repeat_face: usize,
    repeat_odd: usize,
    repeat_even: usize,
    crown: Option<usize>,
    crown_scale: f64,
    n_contacts: usize,
    per_card_ops: [(u8, CardOp); 16],
    per_card_len: usize,
    end_plans: [EndContactPlan; 16],
    static_uncertain: bool,
}

impl ScoreContext {
    pub fn new(g: &Game, optimize: bool) -> Self {
        let mut alliance = false;
        let mut tolerant = false;
        let mut shortcut = false;
        let mut splash = false;
        let mut group_portrait = false;
        let mut repeat_face = 0usize;
        let mut repeat_odd = 0usize;
        let mut repeat_even = 0usize;
        let mut crown = None;
        let mut crown_count = 0u32;
        let mut per_card_ops = [(0u8, CardOp::Heir); 16];
        let mut per_card_len = 0usize;

        for (idx, j) in g.contacts.iter().enumerate() {
            match j.name {
                "同盟" => alliance = true,
                "宽容" => tolerant = true,
                "跳跃" => shortcut = true,
                "辐射" => splash = true,
                "群像" => group_portrait = true,
                _ => (),
            }
            if idx < 16 {
                match j.name {
                    "安可" => repeat_face += 1,
                    "奇数至上" => repeat_odd += 1,
                    "偶数至上" => repeat_even += 1,
                    "加冕" => {
                        crown_count += 1;
                        if optimize && crown.is_none() {
                            crown = Some(idx);
                        }
                        per_card_ops[per_card_len] = (idx as u8, CardOp::Crown);
                        per_card_len += 1;
                    }
                    "霜雪之冠" => {
                        per_card_ops[per_card_len] = (idx as u8, CardOp::FrostSuit0);
                        per_card_len += 1;
                    }
                    "血蔷之冠" => {
                        per_card_ops[per_card_len] = (idx as u8, CardOp::RoseSuit1);
                        per_card_len += 1;
                    }
                    "金月之冠" => {
                        per_card_ops[per_card_len] = (idx as u8, CardOp::MoonSuit2);
                        per_card_len += 1;
                    }
                    "长风之冠" => {
                        per_card_ops[per_card_len] = (idx as u8, CardOp::WindSuit3);
                        per_card_len += 1;
                    }
                    "上流阶层" => {
                        per_card_ops[per_card_len] = (idx as u8, CardOp::HighSociety);
                        per_card_len += 1;
                    }
                    "首秀" => {
                        per_card_ops[per_card_len] = (idx as u8, CardOp::Debut);
                        per_card_len += 1;
                    }
                    "偶合之冠" => {
                        per_card_ops[per_card_len] = (idx as u8, CardOp::EvenMult);
                        per_card_len += 1;
                    }
                    "奇巧之冠" => {
                        per_card_ops[per_card_len] = (idx as u8, CardOp::OddChips);
                        per_card_len += 1;
                    }
                    "储君之冠" => {
                        per_card_ops[per_card_len] = (idx as u8, CardOp::Heir);
                        per_card_len += 1;
                    }
                    _ => (),
                }
            }
        }

        let n_contacts = g.contacts.len().min(16);
        let mut end_plans = [EndContactPlan::EMPTY; 16];
        let mut static_uncertain = false;

        // Lazily compute pack stats at most once if any contact actually needs them.
        let mut pack_stats: Option<(u32, usize, u32)> = None;
        let mut get_pack_stats = || -> (u32, usize, u32) {
            *pack_stats.get_or_insert_with(|| {
                let mut chaos = 0u32;
                let mut marked = 0usize;
                let mut mark_bits = 0u32;
                for c in &g.pack {
                    if c.mark == 8 {
                        chaos += 1;
                    }
                    if c.mark != 0 {
                        marked += 1;
                        mark_bits |= (1u32 << c.mark) & !1;
                    }
                }
                (chaos, marked, mark_bits.count_ones())
            })
        };

        let levels_sum: u32 = g.levels.iter().sum();
        let has_unknown_level = g.known.contains(&false);
        let pack_missing =
            (if g.deck == 2 { 40usize } else { 52 }).saturating_sub(g.pack.len()) as f64;
        let total_contacts = g.contacts.len() as f64;

        for (i, j) in g.contacts[..n_contacts].iter().enumerate() {
            let k = j.growth;
            let mut base_chips = if j.extra == 1 { 50 } else { 0 };
            let mut base_add = 0.0;
            let mut base_factor = 1.0;
            let op = match j.name {
                "双子之冠" => EndOp::PairAdd8,
                "众者之冠" => EndOp::TripleAdd12,
                "镜中之冠" => EndOp::DoubleAdd10,
                "流淌之冠" => EndOp::StraightAdd12,
                "同乐之冠" => EndOp::SameAdd10,
                "孪生之冠" => EndOp::PairChips50,
                "三位之冠" => EndOp::TripleChips80,
                "默契之冠" => EndOp::DoubleChips60,
                "承继之冠" => EndOp::StraightChips60,
                "血亲之冠" => EndOp::SameChips60,
                "节俭" => EndOp::Frugal,
                "节律之冠" => EndOp::RhythmCrown,
                "穷途之冠" => EndOp::Desperate,
                "同谋" => {
                    base_add = 3.0 * total_contacts;
                    EndOp::Static
                }
                "双射之冠" => EndOp::BijectionCrown,
                "互斥集" => EndOp::DisjointSet,
                "笼络" => EndOp::WinOver,
                "饱和集" => EndOp::SaturatedSet,
                "二进之冠" => EndOp::BinaryCrown,
                "弃子之冠" => EndOp::DiscardCrown,
                "火漆收藏家" | "两面派" => {
                    base_factor += 0.1 * k as f64;
                    EndOp::Static
                }
                "背叛者" => {
                    base_chips += 5 * k;
                    EndOp::Static
                }
                "混沌之冠" => {
                    let (chaos, _, _) = get_pack_stats();
                    base_chips += 25 * chaos;
                    EndOp::Static
                }
                "博爱" | "投机者" => {
                    base_factor += 0.2 * k as f64;
                    EndOp::Static
                }
                "最后一战" => {
                    if g.hands == 1 {
                        base_factor = 3.0;
                    }
                    EndOp::Static
                }
                "蛰伏者" => {
                    let (_, marked, _) = get_pack_stats();
                    base_factor += 0.15 * (marked / 2) as f64;
                    EndOp::Static
                }
                "吞噬之冠" => EndOp::DevourCrown,
                "公信之冠" => {
                    base_add = 2.0 * levels_sum as f64;
                    static_uncertain |= has_unknown_level;
                    EndOp::Static
                }
                "初衷之冠" => EndOp::OriginalIntent,
                "高等教育" => EndOp::HigherEd,
                "强盗" => {
                    base_chips += k * 20;
                    EndOp::Static
                }
                "刺客" => {
                    base_add = 10.0 * pack_missing;
                    EndOp::Static
                }
                "稳定结构" => EndOp::StableStruct,
                "亲与爱" => EndOp::Kinship,
                "顺与从" => EndOp::Obedience,
                "孤行之冠" => EndOp::LoneCrown,
                "全成就者" => {
                    let (_, _, distinct_marks) = get_pack_stats();
                    base_factor += 0.3 * distinct_marks as f64;
                    EndOp::Static
                }
                "苦修" | "奸细" => {
                    base_factor += 0.3 * k as f64;
                    EndOp::Static
                }
                "好事之徒" => {
                    base_chips += 20 * k;
                    base_factor += 0.1 * k as f64;
                    EndOp::Static
                }
                _ => EndOp::Static,
            };
            if matches!(op, EndOp::Static) {
                if j.extra == 2 {
                    base_add += 10.0;
                }
                if j.extra == 3 {
                    base_factor *= 1.5;
                    base_add *= 1.5;
                }
            }
            end_plans[i] = EndContactPlan {
                op,
                growth: k,
                extra: j.extra,
                base_chips,
                base_add,
                base_factor,
            };
        }

        Self {
            alliance,
            tolerant,
            shortcut,
            splash,
            group_portrait,
            repeat_face,
            repeat_odd,
            repeat_even,
            crown,
            crown_scale: if crown.is_some() {
                2f64.powi(crown_count as i32)
            } else {
                1.0
            },
            n_contacts,
            per_card_ops,
            per_card_len,
            end_plans,
            static_uncertain,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct FastScore {
    pub points: u64,
    pub coins: f64,
    pub order_len: usize,
}

// With 宽容, two different four-card subsets can form a flush and a run.
// Only a shared scoring set qualifies for 族中秘闻 and the 连环 multipliers.
#[inline]
fn scoring_run(ranks: &[u32; 15], flush: u32, limit: u32, shortcut: bool) -> u32 {
    let gap = if shortcut { 2 } else { 1 };
    let mut seq = 0u32;
    let mut last = 0;
    let mut run = 0;
    for (rank, &bits) in ranks.iter().enumerate() {
        if bits == 0 {
            continue;
        }
        if rank - last > gap {
            seq = 0;
        }
        let suited = bits & flush;
        let candidates = if flush.count_ones() >= limit && suited != 0 { suited } else { bits };
        seq |= candidates & candidates.wrapping_neg();
        last = rank;
        if seq.count_ones() >= limit
            && (flush.count_ones() < limit || (seq & flush).count_ones() >= limit)
        {
            run = seq;
        }
    }
    run
}

#[inline]
pub fn score_fast(g: &Game, ctx: &ScoreContext, mask: u32, optimize: bool) -> FastScore {
    let valid_mask = if g.cards.is_empty() {
        0
    } else {
        mask & ((1u32 << g.cards.len().min(16)) - 1)
    };
    if valid_mask == 0 {
        return FastScore::default();
    }
    let mask = valid_mask;
    let n_contacts = ctx.n_contacts;
    let mut ranks = [0u32; 15];
    let mut suits = [0u32; 4];
    let mut wild = 0u32;
    let mut chaos = 0u32;
    let mut high = 0usize;
    let mut single = 0u32;
    for i in indices(mask) {
        let card = g.cards[i];
        let bit = 1u32 << i;
        if card.mark == 8 {
            chaos |= bit;
            continue;
        }
        let r = card.rank as usize;
        ranks[r] |= bit;
        if r > high {
            high = r;
            single = bit;
        }
        if card.mark == 3 {
            wild |= bit;
        } else {
            suits[card.suit as usize] |= bit;
        }
    }
    if ctx.alliance {
        suits[0] |= suits[3];
        suits[3] = suits[0];
        suits[1] |= suits[2];
        suits[2] = suits[1];
    }
    for s in &mut suits {
        *s |= wild;
    }
    let flush = *suits.iter().max_by_key(|s| s.count_ones()).unwrap();
    let mut pair = 0u32;
    let mut triple = 0u32;
    let mut four = 0u32;
    for &v in &ranks[2..] {
        let n = v.count_ones();
        if n >= 2 {
            pair |= v;
        }
        if n >= 3 {
            triple = v;
        }
        if n >= 4 {
            four = v;
        }
    }
    let double = pair != triple && pair.count_ones() >= 4;
    let limit = if ctx.tolerant { 4 } else { 5 };
    let mut run = 0u32;
    if (mask & !chaos).count_ones() >= limit {
        ranks[1] = ranks[14];
        run = scoring_run(&ranks, flush, limit, ctx.shortcut);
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
    if ctx.splash {
        scoring = mask;
    }
    let (b, m, db, dm) = BASE[kind];
    let lvl = g.levels[kind].clamp(1, 10000);
    let mut chips = b + (lvl - 1) * db;
    let mut mult = (m + (lvl - 1) * dm) as f64;
    let mut coins = 0.0;
    let n = scoring.count_ones();
    let unused = mask.count_ones() - n;
    let mut scoring_ranks = 0u32;
    let mut scoring_distinct = true;
    let mut marked = 0u32;
    let mut early = [0.0f64; 16];
    let mut any_early = false;
    let crown = if optimize { ctx.crown } else { None };
    let per_card_ops = &ctx.per_card_ops[..ctx.per_card_len];

    for i in indices(scoring) {
        let card = g.cards[i];
        let is_non_chaos = card.mark != 8;
        if is_non_chaos {
            let rbit = 1u32 << card.rank;
            if scoring_ranks & rbit != 0 {
                scoring_distinct = false;
            }
            scoring_ranks |= rbit;
        }
        let face = is_non_chaos && ((11..=13).contains(&card.rank) || ctx.group_portrait);
        let is_odd = card.odd();
        let is_even = card.even();
        let repeats = if is_non_chaos {
            1 + if face { ctx.repeat_face } else { 0 }
                + if is_odd { ctx.repeat_odd } else { 0 }
                + if is_even { ctx.repeat_even } else { 0 }
        } else {
            1
        };
        if card.mark != 0 {
            marked += 1;
        }
        let crowned = crown.is_some() && matches!(card.rank, 12 | 13) && is_non_chaos;
        let card_scale = if crown.is_some() {
            (if card.mark == 4 { 2.0 } else { 1.0 })
                * (if card.extra == 3 { 1.5 } else { 1.0 })
                * (if crowned { ctx.crown_scale } else { 1.0 })
        } else {
            1.0
        };
        let card_bit = 1u32 << i;
        let card_chips = if !is_non_chaos {
            0
        } else {
            match card.rank {
                14 => 11,
                r => r.min(10) as u32,
            }
        };
        for _ in 0..repeats {
            chips += card_chips;
            match card.mark {
                1 => chips += 30,
                2 => mult += 4.0,
                4 => mult *= 2.0,
                7 => coins += 1.4,
                8 => chips += 50,
                _ => (),
            }
            match card.extra {
                1 => chips += 50,
                2 => mult += 10.0,
                3 => mult *= 1.5,
                _ => (),
            }
            if any_early && card_scale != 1.0 {
                for benefit in &mut early[..n_contacts] {
                    *benefit *= card_scale;
                }
            }
            for &(slot_u8, op) in per_card_ops {
                let slot = slot_u8 as usize;
                let before = mult;
                match op {
                    CardOp::FrostSuit0 => {
                        if suits[0] & card_bit != 0 {
                            mult += 3.0;
                        }
                    }
                    CardOp::RoseSuit1 => {
                        if suits[1] & card_bit != 0 {
                            mult += 3.0;
                        }
                    }
                    CardOp::MoonSuit2 => {
                        if suits[2] & card_bit != 0 {
                            mult += 3.0;
                        }
                    }
                    CardOp::WindSuit3 => {
                        if suits[3] & card_bit != 0 {
                            mult += 3.0;
                        }
                    }
                    CardOp::HighSociety => {
                        if face {
                            chips += 30;
                        }
                    }
                    CardOp::Debut => {
                        if face {
                            mult += 6.0;
                        }
                    }
                    CardOp::EvenMult => {
                        if is_even {
                            mult += 4.0;
                        }
                    }
                    CardOp::OddChips => {
                        if is_odd {
                            chips += 31;
                        }
                    }
                    CardOp::Crown => {
                        if matches!(card.rank, 12 | 13) && is_non_chaos {
                            mult *= 2.0;
                        }
                    }
                    CardOp::Heir => {
                        if card.mark == 0 && card.extra == 0 {
                            chips += 3;
                            mult += 2.0;
                        }
                    }
                }
                if crowned && Some(slot) != crown {
                    let diff = mult - before;
                    if diff > 0.0 {
                        early[slot] += diff;
                        any_early = true;
                    }
                }
            }
        }
    }
    for (i, c) in g.cards.iter().enumerate() {
        if mask & (1u32 << i) == 0 {
            match c.mark {
                5 => {
                    mult *= 1.5;
                    if any_early {
                        for benefit in &mut early[..n_contacts] {
                            *benefit *= 1.5;
                        }
                    }
                }
                6 => coins += 3.0,
                _ => (),
            }
        }
    }
    if n_contacts == 0 {
        return FastScore {
            points: (chips as f64 * mult + 1e-7).floor() as u64,
            coins,
            order_len: 0,
        };
    }
    let mut effects = [(0.0f64, 1.0f64); 16];
    let mut order = [0usize; 16];
    let mut has_mult_factor = false;
    for i in 0..n_contacts {
        let p = ctx.end_plans[i];
        chips += p.base_chips;
        let (add, factor) = match p.op {
            EndOp::Static => (p.base_add, p.base_factor),
            op => {
                let mut add = 0.0;
                let mut factor = 1.0;
                let k = p.growth;
                match op {
                    EndOp::PairAdd8 if pair != 0 => add = 8.0,
                    EndOp::TripleAdd12 if triple != 0 => add = 12.0,
                    EndOp::DoubleAdd10 if double => add = 10.0,
                    EndOp::StraightAdd12 if straight => add = 12.0,
                    EndOp::SameAdd10 if same => add = 10.0,
                    EndOp::PairChips50 if pair != 0 => chips += 50,
                    EndOp::TripleChips80 if triple != 0 => chips += 80,
                    EndOp::DoubleChips60 if double => chips += 60,
                    EndOp::StraightChips60 if straight => chips += 60,
                    EndOp::SameChips60 if same => chips += 60,
                    EndOp::Frugal => chips += 25 * g.discards,
                    EndOp::RhythmCrown => chips += 15 * (k + straight as u32),
                    EndOp::Desperate if g.discards >= 2 => add = 15.0,
                    EndOp::BijectionCrown => add = 8.0 * (k + (pair != 0) as u32) as f64,
                    EndOp::DisjointSet if n >= 2 && scoring_distinct => chips += 60,
                    EndOp::WinOver => {
                        chips += 50 * (k + (straight && flush.count_ones() >= 3) as u32)
                    }
                    EndOp::SaturatedSet => add = 4.0 * (k + (n == 5) as u32) as f64,
                    EndOp::BinaryCrown if n == 2 => add = 15.0,
                    EndOp::DiscardCrown => chips += 20 * unused,
                    EndOp::DevourCrown => factor += 0.1 * (k + marked) as f64,
                    EndOp::OriginalIntent if kind == 0 && g.last_kind == Some(0) => coins += 7.0,
                    EndOp::HigherEd => chips += lvl * 15,
                    EndOp::StableStruct => add = 10.0 * (k + (unused == 2) as u32) as f64,
                    EndOp::Kinship if same => factor = 2.0,
                    EndOp::Obedience if straight => factor = 3.0,
                    EndOp::LoneCrown => add = 4.0 * (k + unused) as f64,
                    _ => (),
                }
                if p.extra == 2 {
                    add += 10.0;
                }
                if p.extra == 3 {
                    factor *= 1.5;
                    add *= 1.5;
                }
                (add, factor)
            }
        };
        if factor != 1.0 {
            has_mult_factor = true;
        }
        effects[i] = (add, factor);
        order[i] = i;
    }
    let order = &mut order[..n_contacts];
    let apply = |x: f64, i: usize| x * effects[i].1 + effects[i].0;
    let original = order.iter().copied().fold(mult, apply);
    let mut best = original;
    if optimize && has_mult_factor && order.len() >= 2 {
        for i in 0..order.len() {
            for j in i + 1..order.len() {
                let (a, b) = (order[i], order[j]);
                if apply(apply(0.0, b), a) > apply(apply(0.0, a), b) + 1e-9 {
                    order.swap(i, j);
                }
            }
        }
        best = order.iter().copied().fold(mult, apply);
    }
    if let Some(pivot) = crown.filter(|_| any_early) {
        let base = mult - early[..pivot].iter().sum::<f64>();
        let mut sorted = [0usize; 16];
        sorted[..order.len()].copy_from_slice(order);
        let mut candidate = [0usize; 16];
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
                order.copy_from_slice(&candidate[..pos]);
            }
        }
    }
    let points = (chips as f64 * best + 1e-7).floor() as u64;
    let contacts_reordered = best > original + 1e-8;
    FastScore {
        points,
        coins,
        order_len: if contacts_reordered { n_contacts } else { 0 },
    }
}

pub fn score(g: &Game, mask: u32, optimize: bool) -> Score {
    let ctx = ScoreContext::new(g, optimize);
    score_with_ctx(g, &ctx, mask, optimize)
}

pub fn score_with_ctx(g: &Game, ctx: &ScoreContext, mask: u32, optimize: bool) -> Score {
    let valid_mask = if g.cards.is_empty() {
        0
    } else {
        mask & ((1u32 << g.cards.len().min(16)) - 1)
    };
    if valid_mask == 0 {
        return Score::default();
    }
    let mask = valid_mask;
    let n_contacts = ctx.n_contacts;
    let crown = if optimize { ctx.crown } else { None };
    let per_card_ops = &ctx.per_card_ops[..ctx.per_card_len];
    let mut ranks = [0u32; 15];
    let mut suits = [0u32; 4];
    let mut wild = 0;
    let mut chaos = 0;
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
    if ctx.alliance {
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
    let limit = if ctx.tolerant { 4 } else { 5 };
    let mut run = 0;
    if (mask & !chaos).count_ones() >= limit {
        ranks[1] = ranks[14];
        run = scoring_run(&ranks, flush, limit, ctx.shortcut);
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
    if ctx.splash {
        scoring = mask
    }
    let (b, m, db, dm) = BASE[kind];
    let lvl = g.levels[kind].clamp(1, 10000);
    let mut chips = b + (lvl - 1) * db;
    let mut mult = (m + (lvl - 1) * dm) as f64;
    let mut uncertain = g.estimated || !g.known[kind] || ctx.static_uncertain;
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
    let base_mult = mult;
    let mut marked = 0;
    let mut early = [0.; 16];
    let mut any_early = false;
    let mut card_affines: [(usize, f64, f64); 16] = [(0, 1.0, 0.0); 16];
    let mut card_affine_len = 0usize;
    let mut any_card_mult_x = false;
    let mut any_card_mult_add = false;
    for i in indices(scoring) {
        let card = g.cards[i];
        let is_non_chaos = card.mark != 8;
        let face = is_non_chaos && ((11..=13).contains(&card.rank) || ctx.group_portrait);
        let is_odd = card.odd();
        let is_even = card.even();
        let repeats = if is_non_chaos {
            1 + if face { ctx.repeat_face } else { 0 }
                + if is_odd { ctx.repeat_odd } else { 0 }
                + if is_even { ctx.repeat_even } else { 0 }
        } else {
            1
        };
        if card.mark != 0 {
            marked += 1
        }
        let crowned = crown.is_some() && matches!(card.rank, 12 | 13) && is_non_chaos;
        let card_scale = if crown.is_some() {
            (if card.mark == 4 { 2. } else { 1. })
                * (if card.extra == 3 { 1.5 } else { 1. })
                * (if crowned { ctx.crown_scale } else { 1. })
        } else {
            1.
        };
        let card_bit = 1u32 << i;
        let card_chips = if !is_non_chaos {
            0
        } else {
            match card.rank {
                14 => 11,
                r => r.min(10) as u32,
            }
        };
        let mut aff_a = 1.0f64;
        let mut aff_b = 0.0f64;
        for _ in 0..repeats {
            chips += card_chips;
            match card.mark {
                1 => chips += 30,
                2 => {
                    mult += 4.;
                    aff_b += 4.;
                }
                4 => {
                    mult *= 2.;
                    aff_a *= 2.;
                    aff_b *= 2.;
                }
                7 => {
                    uncertain = true;
                    coins += 1.4
                }
                8 => chips += 50,
                _ => (),
            }
            match card.extra {
                1 => chips += 50,
                2 => {
                    mult += 10.;
                    aff_b += 10.;
                }
                3 => {
                    mult *= 1.5;
                    aff_a *= 1.5;
                    aff_b *= 1.5;
                }
                _ => (),
            }
            if any_early && card_scale != 1. {
                for benefit in &mut early[..n_contacts] {
                    *benefit *= card_scale
                }
            }
            for &(slot_u8, op) in per_card_ops {
                let slot = slot_u8 as usize;
                let before = mult;
                match op {
                    CardOp::FrostSuit0 if suits[0] & card_bit != 0 => {
                        mult += 3.;
                        aff_b += 3.;
                    }
                    CardOp::RoseSuit1 if suits[1] & card_bit != 0 => {
                        mult += 3.;
                        aff_b += 3.;
                    }
                    CardOp::MoonSuit2 if suits[2] & card_bit != 0 => {
                        mult += 3.;
                        aff_b += 3.;
                    }
                    CardOp::WindSuit3 if suits[3] & card_bit != 0 => {
                        mult += 3.;
                        aff_b += 3.;
                    }
                    CardOp::HighSociety if face => chips += 30,
                    CardOp::Debut if face => {
                        mult += 6.;
                        aff_b += 6.;
                    }
                    CardOp::EvenMult if is_even => {
                        mult += 4.;
                        aff_b += 4.;
                    }
                    CardOp::OddChips if is_odd => chips += 31,
                    CardOp::Crown if matches!(card.rank, 12 | 13) && is_non_chaos => {
                        mult *= 2.;
                        aff_a *= 2.;
                        aff_b *= 2.;
                    }
                    CardOp::Heir if card.mark == 0 && card.extra == 0 => {
                        chips += 3;
                        mult += 2.;
                        aff_b += 2.;
                    }
                    _ => (),
                }
                if crowned && Some(slot) != crown {
                    let diff = mult - before;
                    if diff > 0. {
                        early[slot] += diff;
                        any_early = true;
                    }
                }
            }
        }
        if aff_a > 1.0 + 1e-9 {
            any_card_mult_x = true;
        }
        if aff_b > 1e-9 {
            any_card_mult_add = true;
        }
        if card_affine_len < 16 {
            card_affines[card_affine_len] = (i, aff_a, aff_b);
            card_affine_len += 1;
        }
    }
    let mut held_mult_scale = 1.0f64;
    for (i, c) in g.cards.iter().enumerate() {
        if mask & (1 << i) == 0 {
            match c.mark {
                5 => {
                    mult *= 1.5;
                    held_mult_scale *= 1.5;
                    if any_early {
                        for benefit in &mut early[..n_contacts] {
                            *benefit *= 1.5
                        }
                    }
                }
                6 => coins += 3.,
                _ => (),
            }
        }
    }
    // Check whether dragging scoring cards left-to-right (putting +mult cards before x-mult cards)
    // yields strictly more multiplier before end-of-hand contacts execute.
    let mut opt_card_order: Vec<usize> = Vec::new();
    let mut opt_card_mult = mult;
    if optimize && any_card_mult_x && any_card_mult_add && card_affine_len >= 2 {
        let mut perm = card_affines[..card_affine_len].to_vec();
        for i in 0..perm.len() {
            for j in i + 1..perm.len() {
                let (_, aa, ba) = perm[i];
                let (_, ab, bb) = perm[j];
                // Compare applying j then i vs i then j:
                // (m*a1 + b1)*a2 + b2 = m*a1*a2 + b1*a2 + b2
                if bb * aa + ba > ba * ab + bb + 1e-9 {
                    perm.swap(i, j);
                }
            }
        }
        let reordered = perm
            .iter()
            .fold(base_mult, |m, &(_, a, b)| m * a + b)
            * held_mult_scale;
        if reordered > mult + 1e-8 {
            opt_card_mult = reordered;
            opt_card_order = perm.into_iter().map(|(idx, _, _)| idx).collect();
        }
    }
    // Each remaining trigger is affine. Pairwise exchange gives the optimal order without n! rescoring.
    if n_contacts == 0 {
        let points = (chips as f64 * mult + 1e-7).floor() as u64;
        let card_order_points = if !opt_card_order.is_empty() {
            let p = (chips as f64 * opt_card_mult + 1e-7).floor() as u64;
            (p > points).then_some(p)
        } else {
            None
        };
        return Score {
            kind,
            chips,
            mult,
            points,
            estimated: uncertain,
            scoring,
            coins,
            order: vec![],
            card_order: if card_order_points.is_some() {
                opt_card_order
            } else {
                vec![]
            },
            card_order_points,
            has_pair: pair != 0,
            has_straight: straight,
            flush_count: flush.count_ones(),
        };
    }
    let mut effects = [(0., 1.); 16];
    let mut order = [0usize; 16];
    let mut has_mult_factor = false;
    for i in 0..n_contacts {
        let p = ctx.end_plans[i];
        chips += p.base_chips;
        let (add, factor) = match p.op {
            EndOp::Static => (p.base_add, p.base_factor),
            op => {
                let mut add = 0.;
                let mut factor = 1.;
                let k = p.growth;
                match op {
                    EndOp::PairAdd8 if pair != 0 => add = 8.,
                    EndOp::TripleAdd12 if triple != 0 => add = 12.,
                    EndOp::DoubleAdd10 if double => add = 10.,
                    EndOp::StraightAdd12 if straight => add = 12.,
                    EndOp::SameAdd10 if same => add = 10.,
                    EndOp::PairChips50 if pair != 0 => chips += 50,
                    EndOp::TripleChips80 if triple != 0 => chips += 80,
                    EndOp::DoubleChips60 if double => chips += 60,
                    EndOp::StraightChips60 if straight => chips += 60,
                    EndOp::SameChips60 if same => chips += 60,
                    EndOp::Frugal => chips += 25 * g.discards,
                    EndOp::RhythmCrown => chips += 15 * (k + straight as u32),
                    EndOp::Desperate if g.discards >= 2 => add = 15.,
                    EndOp::BijectionCrown => add = 8. * (k + (pair != 0) as u32) as f64,
                    EndOp::DisjointSet if n >= 2 && scoring_distinct => chips += 60,
                    EndOp::WinOver => {
                        chips += 50 * (k + (straight && flush.count_ones() >= 3) as u32)
                    }
                    EndOp::SaturatedSet => add = 4. * (k + (n == 5) as u32) as f64,
                    EndOp::BinaryCrown if n == 2 => add = 15.,
                    EndOp::DiscardCrown => chips += 20 * unused,
                    EndOp::DevourCrown => factor += 0.1 * (k + marked) as f64,
                    EndOp::OriginalIntent if kind == 0 && g.last_kind == Some(0) => coins += 7.,
                    EndOp::HigherEd => chips += lvl * 15,
                    EndOp::StableStruct => add = 10. * (k + (unused == 2) as u32) as f64,
                    EndOp::Kinship if same => factor = 2.,
                    EndOp::Obedience if straight => factor = 3.,
                    EndOp::LoneCrown => add = 4. * (k + unused) as f64,
                    _ => (),
                }
                if p.extra == 2 {
                    add += 10.
                }
                if p.extra == 3 {
                    factor *= 1.5;
                    add *= 1.5
                }
                (add, factor)
            }
        };
        if factor != 1. {
            has_mult_factor = true;
        }
        effects[i] = (add, factor);
        order[i] = i;
    }
    let order = &mut order[..n_contacts];
    let apply = |x: f64, i: usize| x * effects[i].1 + effects[i].0;
    let original = order.iter().copied().fold(mult, apply);
    let mut best = original;
    if optimize && has_mult_factor && order.len() >= 2 {
        // Identity functions commute with everything, keep them in their slots.
        for i in 0..order.len() {
            for j in i + 1..order.len() {
                let (a, b) = (order[i], order[j]);
                if apply(apply(0., b), a) > apply(apply(0., a), b) + 1e-9 {
                    order.swap(i, j)
                }
            }
        }
        best = order.iter().copied().fold(mult, apply);
    }
    if let Some(pivot) = crown.filter(|_| any_early) {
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
    let contacts_reordered = best > original + 1e-8;
    let card_order_points = if !opt_card_order.is_empty() && !contacts_reordered {
        let reordered_final = order.iter().copied().fold(opt_card_mult, apply);
        let p = (chips as f64 * reordered_final + 1e-7).floor() as u64;
        (p > points).then_some(p)
    } else {
        None
    };
    Score {
        kind,
        chips,
        mult: best,
        points,
        estimated: uncertain,
        scoring,
        coins,
        order: if contacts_reordered {
            order.to_vec()
        } else {
            vec![]
        },
        card_order: if card_order_points.is_some() {
            opt_card_order
        } else {
            vec![]
        },
        card_order_points,
        has_pair: pair != 0,
        has_straight: straight,
        flush_count: flush.count_ones(),
    }
}
