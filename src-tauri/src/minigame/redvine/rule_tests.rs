use super::rules::*;
use super::strategy::*;

fn table(ranks: &[u8], names: &[&'static str]) -> Game {
    let mut g = Game::new(0);
    g.cards = ranks
        .iter()
        .enumerate()
        .map(|(i, &rank)| Card {
            rank,
            suit: (i % 4) as u8,
            ..Default::default()
        })
        .collect();
    g.contacts = names
        .iter()
        .map(|&name| Contact {
            name,
            ..Default::default()
        })
        .collect();
    g.known.fill(true);
    g
}

#[test]
fn recording_scores_and_resource_choice() {
    let mut g = table(
        &[11, 10, 10, 8, 8, 7, 5, 5, 3],
        &["特权", "孪生之冠", "上流阶层", "偶合之冠"],
    );
    g.contacts[3].extra = 1;
    g.target = 1650;
    let a = play(&g, 0, None);
    assert_eq!(a.mask, 30);
    let s = a.score.unwrap();
    assert_eq!((s.chips, s.mult, s.points), (176, 18., 3168));
    let mut g = table(
        &[14, 13, 12, 11, 11, 10, 9, 8, 5],
        &["安可", "特权", "孪生之冠", "上流阶层", "偶合之冠"],
    );
    g.contacts[4].extra = 1;
    g.target = 2200;
    g.seals.push("矫饰");
    let a = play(&g, 0, None);
    assert_eq!((a.action, a.score.unwrap().points), ("play", 3324));
    assert_eq!(play(&g, 8, Some(0)).action, "cancel");
    change(&mut g, "矫饰", 8);
    g.seals.clear();
    assert_eq!(score(&g, 24, false).points, 6380);
    g.cards[6].rank = 10;
    let s = play(&g, 120, None).score.unwrap();
    assert_eq!((s.chips, s.mult, s.points), (320, 30., 9600));
}

#[test]
fn recorded_scoring_with_tolerance_and_recovered_marks() {
    let contacts = &["宽容", "同谋", "顺与从", "笼络", "高等教育"];
    // Only the score delta is known for the manually stamped hands. Exercise every
    // scoring position instead of inferring which card the player actually stamped.
    for (round, ranks, suits, growth, kind, scoring, plain, stamped) in [
        (11, [12, 5, 4, 3, 2], [0, 2, 0, 0, 0], 1, 5, 29, 7276, None),
        (12, [14, 13, 12, 11, 2], [1, 2, 0, 0, 0], 1, 4, 15, 21402, Some(24354)),
        (13, [9, 7, 6, 5, 4], [3, 3, 2, 2, 3], 2, 4, 30, 24099, Some(27423)),
        (14, [14, 5, 4, 3, 2], [2, 2, 2, 2, 1], 3, 8, 31, 40950, None),
    ] {
        let mut g = table(&ranks, contacts);
        g.contacts[0].extra = 2;
        g.contacts[3].extra = 1;
        g.contacts[3].growth = growth;
        g.levels[5] = 2;
        for (c, suit) in g.cards.iter_mut().zip(suits) {
            c.suit = suit;
        }
        for bit in std::iter::once(0).chain((0..5).map(|i| 1 << i)) {
            if bit != 0 && stamped.is_none() {
                continue;
            }
            let mut hand = g.clone();
            change(&mut hand, "赋权", bit);
            let expected = if scoring & bit == 0 { plain } else { stamped.unwrap() };
            let full = score(&hand, 31, false);
            let fast = score_fast(&hand, &ScoreContext::new(&hand, false), 31, false);
            assert_eq!((full.kind, full.scoring, full.points), (kind, scoring, expected), "round {round}");
            assert_eq!(fast.points, full.points);
        }
    }
}

#[test]
fn discard_keeps_upgraded_cards_without_protecting_plain_queens() {
    let mut g = table(&[2, 3, 4, 5, 12], &[]);
    g.hands = 1;
    g.target = 200;
    g.left = vec![Card { rank: 6, ..Default::default() }];
    let plain = play(&g, 0, None);
    assert_eq!((plain.action, plain.mask), ("discard", 16));
    for seal in ["威慑", "矫饰", "取悦", "赋权", "炼金"] {
        let mut enhanced = g.clone();
        change(&mut enhanced, seal, 16);
        let a = play(&enhanced, 0, None);
        assert!(a.action != "discard" || a.mask & 16 == 0, "{seal}");
    }
}

#[test]
fn classifications_and_non_scoring_cards() {
    for (kind, cards) in [
        (0, &[3, 8, 12][..]),
        (1, &[5, 5, 7]),
        (2, &[5, 5, 9, 9, 4]),
        (3, &[6, 6, 6, 7]),
        (4, &[14, 2, 3, 4, 5]),
        (6, &[5, 5, 7, 7, 7]),
        (7, &[6, 6, 6, 6, 9]),
    ] {
        let g = table(cards, &[]);
        assert_eq!(score(&g, (1 << cards.len()) - 1, false).kind, kind);
    }
    let mut g = table(&[2, 3, 4, 5, 7], &[]);
    g.cards.iter_mut().for_each(|c| c.suit = 1);
    assert_eq!(score(&g, 31, false).kind, 5);
    g.cards[4].rank = 6;
    assert_eq!(score(&g, 31, false).kind, 8);
    let mut g = table(&[2, 4, 6, 8], &["跳跃", "宽容"]);
    assert_eq!(score(&g, 15, true).kind, 4);
    g.cards[0].mark = 3;
    g.cards[1].suit = 2;
    g.cards[3].suit = 2;
    assert_eq!(score(&g, 15, true).kind, 8);
    let mut g = table(&[6, 6, 9], &["二进之冠"]);
    assert_eq!(score(&g, 7, true).points, 714);
    g.contacts.push(Contact {
        name: "辐射",
        ..Default::default()
    });
    assert_eq!(score(&g, 7, true).points, 102);

    // 互斥集: 2+ scoring cards with all distinct ranks (+60 chips), including alias normalization.
    assert_eq!(named("互斥集"), Some("互斥集"));
    assert_eq!(named("相冲突集"), Some("互斥集"));
    let mut g = table(&[12, 11, 10, 9, 9], &["互斥集", "宽容"]);
    for c in &mut g.cards[..4] {
        c.suit = 0;
    }
    g.cards[4].suit = 1;
    // 4-card Flush (Q, J, 10, 9) scores distinct ranks even though uncounted 5th card is another 9.
    let with_mutex = score(&g, 31, false);
    g.contacts.remove(0);
    let without_mutex = score(&g, 31, false);
    assert_eq!(with_mutex.chips, without_mutex.chips + 60);
}

#[test]
fn sorting_only_for_a_real_gain() {
    let mut g = table(&[2, 3, 4, 5, 6], &["顺与从", "流淌之冠"]);
    assert_eq!(score(&g, 31, false).mult, 24.);
    let s = score(&g, 31, true);
    assert_eq!(s.mult, 48.);
    assert_eq!(s.order, [1, 0]);
    g.contacts.reverse();
    assert!(score(&g, 31, true).order.is_empty());
    let mut g = table(&[13, 13], &["加冕", "首秀", "安可"]);
    let improved = score(&g, 3, true);
    assert!(improved.mult > score(&g, 3, false).mult);
    g.contacts = improved.order.iter().map(|&i| g.contacts[i]).collect();
    assert_eq!(improved.points, score(&g, 3, false).points);
    assert!(score(&g, 3, true).order.is_empty());
}

#[test]
fn catalogue_is_unique_and_all_items_can_be_evaluated() {
    let names = CONTACTS
        .into_iter()
        .chain(SEALS)
        .chain(SODAS)
        .collect::<std::collections::HashSet<_>>();
    assert_eq!(names.len(), 99);
    for n in names {
        assert_eq!(named(n), Some(n));
    }
    for name in CONTACTS {
        let g = table(&[13, 12, 11, 10, 9], &[name]);
        assert!(score(&g, 31, true).points > 0);
    }
    for name in SEALS {
        let mut g = table(&[11, 11, 10, 10, 8], &[]);
        let before = g.clone();
        let masks = seal_targets(name, g.cards.len());
        change(&mut g, name, if name == "结晶" { 2 } else { masks[0] });
        assert!(g.cards != before.cards || g.money != before.money, "{name}");
    }
    for k in 0..9 {
        let g = Game::new(0);
        let mut g = Game { money: 50, ..g };
        let o = Offer {
            name: SODAS[k],
            price: 3,
            extra: 0,
            slot: 0,
        };
        g.rounds = 12;
        let _ = shop(&g, &[o], 4);
    }
}

#[test]
fn six_decks_and_discard_economy() {
    assert_eq!(Game::new(0).money, 15);
    assert_eq!((Game::new(1).capacity, Game::new(1).hands), (6, 3));
    assert_eq!(Game::new(2).pack.len(), 40);
    assert_eq!(Game::new(3).income(25), 7);
    assert_eq!((Game::new(4).capacity, Game::new(4).hand_size()), (4, 10));
    assert_eq!(Game::new(5).pack.iter().filter(|c| c.suit == 3).count(), 26);
    let mut g = table(&[2, 3, 4, 5, 9], &[]);
    g.hands = 1;
    g.target = 200;
    g.left = vec![Card {
        rank: 6,
        ..Default::default()
    }];
    let a = play(&g, 0, None);
    assert_eq!((a.action, a.mask, a.odds), ("discard", 16, Some(100)));
    g.discards = 0;
    g.seals.push("矫饰");
    g.target = 150;
    assert_eq!(play(&g, 0, None).action, "seal");
}

#[test]
fn shop_respects_fate_and_budget() {
    let mut g = table(&[11, 11], &["特权"]);
    g.contacts[0].extra = 5;
    g.capacity = 1;
    g.money = 8;
    let offer = Offer {
        name: "加冕",
        price: 8,
        extra: 0,
        slot: 1,
    };
    assert_eq!(shop(&g, &[offer], 4).action, "next");
    g.contacts.clear();
    g.money = 7;
    assert_eq!(shop(&g, &[offer], 4).action, "next");
}

#[test]
fn saturated_set_growth_parse_and_real_late_game_scores() {
    // Parse live accumulated growth counters from OCR detail strings.
    assert_eq!(parse_growth("饱和集", "若打出的5张传闻均参与计分获得+4可信度 当前可信度+24"), Some(6));
    assert_eq!(parse_growth("火漆收藏家", "每使用1枚火漆印章，这名知情者获得x0.1可信度 当前可信度xl"), Some(0));
    assert_eq!(parse_growth("火漆收藏家", "当前可信度×1.3"), Some(3));
    assert_eq!(parse_growth("背叛者", "当前传闻+15"), Some(3));
    assert_eq!(parse_growth("节律之冠", "当前传闻+30"), Some(2));
    assert_eq!(parse_growth("苦修", "当前可信度×1.6"), Some(2));
    assert_eq!(parse_growth("默契之冠", "打出的传闻包含双发类型 +60传闻"), None);

    // Repro R4..R12 real live match hands with 默契之冠 + 饱和集 + 火漆收藏家 + 辐射.
    let mk = |name: &'static str, extra: u8, growth: u32| Contact {
        name,
        extra,
        growth,
        ..Default::default()
    };

    // R4: 双发 Q Q 9 4 4 (one 4 has 威慑 恐惧+50), 饱和集 k=0->+4, 火漆 k=1 (x1.1) => 187 * 6.6 = 1234
    let mut g = table(&[12, 12, 9, 4, 4], &[]);
    g.cards[4].extra = 1;
    g.contacts = vec![mk("默契之冠", 0, 0), mk("饱和集", 0, 0), mk("火漆收藏家", 0, 1), mk("辐射", 0, 0)];
    assert_eq!(score(&g, 31, false).points, 1234);

    // R5: 三二互证 K K 7 7 7, 饱和集 k=1->+8, 火漆 k=1 (x1.1) => 161 * 15.4 = 2479
    let mut g = table(&[13, 13, 7, 7, 7], &[]);
    g.contacts = vec![mk("默契之冠", 0, 0), mk("饱和集", 0, 1), mk("火漆收藏家", 0, 1), mk("辐射", 0, 0)];
    assert_eq!(score(&g, 31, false).points, 2479);

    // R6: 三二互证 A A A K K with held ❀Q (蛰伏 x1.5), 饱和集 k=2->+12, 火漆 k=2 (x1.2) => 173 * 25.2 = 4359
    let mut g = table(&[14, 14, 14, 13, 13, 12], &[]);
    g.cards[5].mark = 5;
    g.contacts = vec![mk("默契之冠", 0, 0), mk("饱和集", 0, 2), mk("火漆收藏家", 0, 2), mk("辐射", 0, 0)];
    assert_eq!(score(&g, 31, false).points, 4359);

    // R7: 双发 A A Q 7 7 + 镜中之冠(恐惧+50), 饱和集 k=3->+16, 火漆 k=2 (x1.2) => 196 * 33.6 = 6585
    let mut g = table(&[14, 14, 12, 7, 7], &[]);
    g.contacts = vec![
        mk("默契之冠", 0, 0),
        mk("饱和集", 0, 3),
        mk("镜中之冠", 1, 0),
        mk("火漆收藏家", 0, 2),
        mk("辐射", 0, 0),
    ];
    assert_eq!(score(&g, 31, false).points, 6585);

    // R8: 三二互证 A A A Q Q + 镜中之冠(恐惧+50), 饱和集 k=4->+20, 火漆 k=2 (x1.2) => 223 * 43.2 = 9633
    let mut g = table(&[14, 14, 14, 12, 12], &[]);
    g.contacts = vec![
        mk("默契之冠", 0, 0),
        mk("饱和集", 0, 4),
        mk("镜中之冠", 1, 0),
        mk("火漆收藏家", 0, 2),
        mk("辐射", 0, 0),
    ];
    assert_eq!(score(&g, 31, false).points, 9633);

    // R9: 三二互证 7 7 7 3 3, 饱和集 k=5->+24, 火漆 k=2 (x1.2) BEFORE 穷途之冠(+15) => 147 * 51 = 7497;
    // optimizing order moves 穷途之冠 before 火漆收藏家 => 147 * 54 = 7938.
    let mut g = table(&[7, 7, 7, 3, 3], &[]);
    g.discards = 3;
    g.contacts = vec![
        mk("默契之冠", 0, 0),
        mk("饱和集", 0, 5),
        mk("火漆收藏家", 0, 2),
        mk("辐射", 0, 0),
        mk("穷途之冠", 0, 0),
    ];
    assert_eq!(score(&g, 31, false).points, 7497);
    let opt = score(&g, 31, true);
    assert_eq!(opt.points, 7938);
    assert!(!opt.order.is_empty());

    // R12: 三二互证 J J 10 10 10 with held ❀Q (蛰伏 x1.5), 饱和集 k=9->+40, 火漆 k=3 (x1.3), 穷途 after => 170 * 78.7 = 13379
    let mut g = table(&[11, 11, 10, 10, 10, 12], &[]);
    g.cards[5].mark = 5;
    g.discards = 3;
    g.contacts = vec![
        mk("默契之冠", 0, 0),
        mk("饱和集", 0, 9),
        mk("火漆收藏家", 0, 3),
        mk("辐射", 0, 0),
        mk("穷途之冠", 0, 0),
    ];
    assert_eq!(score(&g, 31, false).points, 13379);
}

#[test]
fn over_16_contacts_out_of_range_mask_and_chaos_discard_never_panic_or_bias_suit0() {
    let mut g = table(&[13, 13, 12, 10, 9, 8, 7, 6], &[]);
    for s in 0..8 {
        g.cards[s].suit = 1;
    }
    // 18 contacts (> 16 cap) with 加冕 at slot 17 and 血蔷之冠 at slot 0
    g.contacts = vec![Contact { name: "血蔷之冠", ..Default::default() }; 17];
    g.contacts.push(Contact { name: "加冕", ..Default::default() });
    let s = score(&g, 0xFFFF_FFFF, true);
    assert!(s.points > 0);
    assert_eq!(score(&g, 0, true).points, 0);

    // Hand with Chaos card (mark=8, rank=0, suit=0) + 4 suit-2 cards + out-of-range selected bit
    let mut g2 = Game::new(0);
    g2.target = 5000;
    g2.hands = 2;
    g2.discards = 2;
    g2.cards = vec![
        Card { rank: 0, suit: 0, mark: 8, extra: 0 },
        Card { rank: 14, suit: 2, mark: 0, extra: 0 },
        Card { rank: 12, suit: 2, mark: 0, extra: 0 },
        Card { rank: 10, suit: 2, mark: 0, extra: 0 },
        Card { rank: 7, suit: 2, mark: 0, extra: 0 },
        Card { rank: 3, suit: 0, mark: 0, extra: 0 },
        Card { rank: 2, suit: 3, mark: 0, extra: 0 },
    ];
    let adv = crate::minigame::redvine::strategy::play(&g2, 0x8000_0001, None);
    assert!(!adv.action.is_empty());
}

#[test]
fn gosper_subsets_matches_bruteforce_and_solver_benchmarks_fast() {
    use std::collections::BTreeSet;
    for n in 0..=11 {
        for min_k in 0..=5u32 {
            for max_k in 0..=5u32 {
                let got: Vec<u32> = subsets_range(n, min_k, max_k).collect();
                let lo = min_k.max(1);
                let expected_set: BTreeSet<u32> = (1u32..(1u32 << n))
                    .filter(|m| {
                        let c = m.count_ones();
                        c >= lo && c <= max_k
                    })
                    .collect();
                let got_set: BTreeSet<u32> = got.iter().copied().collect();
                assert_eq!(got.len(), got_set.len(), "duplicate mask for n={n} {min_k}..={max_k}");
                assert_eq!(got_set, expected_set, "mismatch for n={n} {min_k}..={max_k}");
                // Verify non-decreasing popcount and strictly ascending mask within each popcount
                for w in got.windows(2) {
                    let (a, b) = (w[0], w[1]);
                    let (ca, cb) = (a.count_ones(), b.count_ones());
                    assert!(ca <= cb);
                    if ca == cb {
                        assert!(a < b);
                    }
                }
            }
        }
    }
    assert_eq!(subsets_range(16, 16, 16).collect::<Vec<_>>(), vec![0xFFFF]);

    // Benchmark RedVine play() + shop() on a rich 5-contact midgame state
    let mut g = Game::new(0);
    g.target = 6000;
    g.hands = 2;
    g.discards = 3;
    g.money = 18;
    g.round = 4;
    g.rounds = 8;
    g.contacts = vec![
        Contact { name: "默契之冠", sell: 3, ..Default::default() },
        Contact { name: "饱和集", growth: 3, sell: 4, ..Default::default() },
        Contact { name: "火漆收藏家", growth: 2, sell: 4, ..Default::default() },
        Contact { name: "辐射", sell: 3, ..Default::default() },
        Contact { name: "穷途之冠", sell: 3, ..Default::default() },
    ];
    g.seals = vec!["赋权", "结晶"];
    g.cards = g.pack[..8].to_vec();
    g.left = g.pack[8..].to_vec();

    let t_play = std::time::Instant::now();
    let adv_play = crate::minigame::redvine::strategy::play(&g, 0, None);
    let play_ms = t_play.elapsed().as_secs_f64() * 1000.0;
    assert!(!adv_play.action.is_empty());

    let offers = [
        Offer { name: "亲与爱", price: 6, extra: 0, slot: 0 },
        Offer { name: "顺与从", price: 6, extra: 0, slot: 1 },
        Offer { name: "双子之冠", price: 4, extra: 0, slot: 2 },
        Offer { name: "三花拉格", price: 3, extra: 0, slot: 3 },
        Offer { name: "赋权", price: 3, extra: 0, slot: 4 },
        Offer { name: "溢流", price: 4, extra: 0, slot: 5 },
    ];
    let t_shop = std::time::Instant::now();
    let adv_shop = crate::minigame::redvine::strategy::shop(&g, &offers, 5);
    let shop_ms = t_shop.elapsed().as_secs_f64() * 1000.0;
    assert!(!adv_shop.action.is_empty());
    println!(
        "BENCH RedVine solver: play(8 cards, 2 seals, 5 contacts)={:.2}ms (act={}), shop(6 offers full-replace)={:.2}ms (act={})",
        play_ms, adv_play.action, shop_ms, adv_shop.action
    );
}

#[test]
fn traditional_chinese_normalization_and_card_scoring_order_optimization() {
    // Traditional Chinese names & growth text normalize to canonical Simplified forms
    assert_eq!(named("雙射之冠"), Some("双射之冠"));
    assert_eq!(named("煙燻拉格"), Some("烟熏拉格"));
    assert_eq!(named("矯飾"), Some("矫饰"));
    assert_eq!(parse_growth("双射之冠", "當前可信度+24"), Some(3));
    assert_eq!(parse_growth("节律之冠", "當前傳聞+30"), Some(2));
    assert_eq!(parse_growth("偏爱之冠", "當前2次"), Some(2));

    // Card scoring order: placing a ×2 card (献身, mark=4) before a +10 mult card (狡猾, extra=2)
    // yields strictly fewer points than ordering +10 mult first then ×2!
    let mut g = Game::new(0);
    g.cards = vec![
        Card { rank: 14, suit: 0, mark: 4, extra: 0 }, // ×2 mult
        Card { rank: 14, suit: 1, mark: 0, extra: 2 }, // +10 mult
    ];
    let s = score(&g, 0b11, true);
    assert_eq!(s.card_order, vec![1, 0], "Must recommend moving +mult card left of ×mult card");
    let best_pts = s.card_order_points.expect("reordering must yield higher points");
    assert!(best_pts > s.points, "expected {best_pts} > {}", s.points);
}

#[test]
fn three_seal_chaining_and_full_seal_slot_replacement_in_shop() {
    // 1. With 3 seals held, solver should evaluate chains across slots (0, 2) even when slot 1 is filler
    let mut g = Game::new(0);
    g.target = 900;
    g.hands = 1;
    g.discards = 0;
    g.seal_capacity = 3;
    g.seals = vec!["取悦", "结晶", "献礼"];
    g.cards = vec![
        Card { rank: 14, suit: 0, mark: 0, extra: 0 },
        Card { rank: 14, suit: 1, mark: 0, extra: 0 },
        Card { rank: 2, suit: 2, mark: 0, extra: 0 },
    ];
    let adv = crate::minigame::redvine::strategy::play(&g, 0, None);
    assert_eq!(adv.action, "seal", "Should chain seals when needed to clear target");

    // 2. When seal slots are full with a low-value seal and a high-value seal is offered in shop,
    // solver recommends selling the weak seal ("sellSeal") to buy the stronger one.
    let mut gs = Game::new(0);
    gs.round = 3;
    gs.rounds = 8;
    gs.money = 30;
    gs.seal_capacity = 2;
    gs.seals = vec!["嬗变", "嬗变"];
    gs.contacts = vec![
        Contact { name: "安可", ..Default::default() },
        Contact { name: "霜雪之冠", ..Default::default() },
        Contact { name: "血蔷之冠", ..Default::default() },
        Contact { name: "金月之冠", ..Default::default() },
        Contact { name: "长风之冠", ..Default::default() },
    ];
    let offers = [Offer { name: "取悦", price: 3, extra: 0, slot: 0 }];
    let shop_adv = crate::minigame::redvine::strategy::shop(&gs, &offers, 0);
    assert_eq!(shop_adv.action, "sellSeal");
    assert_eq!(shop_adv.item, "取悦");
    assert_eq!(shop_adv.alternative, "嬗变");
}

#[test]
fn card_order_property_matches_exact_reordered_scoring_and_never_leaks_to_non_play() {
    // 1. Property test over 240 diverse hands (marks, editions, retriggers, per-card & end-of-hand contacts, 加冕):
    // whenever score() reports card_order + card_order_points, physically reordering g.cards into
    // that exact order MUST produce the exact predicted points!
    let mut seed = 0x5EED_CAFE_1234_5678u64;
    let mut next_u64 = || {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        seed
    };
    let contact_pool = [
        "霜雪之冠", "首秀", "偶合之冠", "储君之冠", "加冕", "安可", "奇数至上", "偶数至上",
        "辐射", "亲与爱", "双射之冠", "饱和集", "稳定结构", "同盟",
    ];
    let mut verified_reorders = 0usize;
    for case in 0..1200usize {
        let mut g = Game::new(0);
        g.known.fill(true);
        let n_cards = 3 + (next_u64() as usize % 3); // 3..=5 cards
        let mut cards = Vec::with_capacity(n_cards);
        let base_rank = 11 + (case as u8 % 4); // J..A to hit face/加冕/pair frequently
        for i in 0..n_cards {
            let rank = if i < 2 { base_rank } else { 2 + (next_u64() as u8 % 13) };
            let suit = (next_u64() as u8) % 4;
            let mark = [0u8, 1, 2, 3, 4, 5, 7][next_u64() as usize % 7];
            let extra = (next_u64() as u8) % 4;
            cards.push(Card { rank, suit, mark, extra });
        }
        g.cards = cards;
        let n_contacts = next_u64() as usize % 4;
        for _ in 0..n_contacts {
            let name = contact_pool[next_u64() as usize % contact_pool.len()];
            g.contacts.push(Contact {
                name,
                growth: (next_u64() as u32) % 4,
                extra: (next_u64() as u8) % 4,
                ..Default::default()
            });
        }
        let mask = (1u32 << n_cards) - 1;
        let s = score(&g, mask, true);
        if let Some(pred_pts) = s.card_order_points {
            assert!(!s.card_order.is_empty());
            assert!(s.order.is_empty(), "card_order must not be emitted simultaneously with contact reorder");
            assert!(pred_pts > s.points);

            // Physically permute the scoring slots in g.cards according to s.card_order
            let mut sorted_slots = s.card_order.clone();
            sorted_slots.sort_unstable();
            let mut g_reordered = g.clone();
            for (&dst, &src) in sorted_slots.iter().zip(s.card_order.iter()) {
                g_reordered.cards[dst] = g.cards[src];
            }
            let actual = score(&g_reordered, mask, false);
            assert_eq!(
                actual.points, pred_pts,
                "case {case}: predicted card_order_points={pred_pts} != actual reordered score {}",
                actual.points
            );
            verified_reorders += 1;
        }
    }
    assert!(
        verified_reorders >= 20,
        "Property test must exercise at least 20 real card reorderings; got {verified_reorders}"
    );

    // 2. Non-play actions ("discard", "seal", "cancel", "sort") must NEVER leak stale card_order
    let mut g = Game::new(0);
    g.known.fill(true);
    g.target = 50000;
    g.hands = 1;
    g.discards = 2;
    g.seals = vec!["取悦"];
    g.cards = vec![
        Card { rank: 14, suit: 0, mark: 4, extra: 0 }, // ×2 mult
        Card { rank: 14, suit: 1, mark: 0, extra: 2 }, // +10 mult -> base play has card_order=[1,0]
        Card { rank: 3, suit: 2, mark: 0, extra: 0 },
        Card { rank: 5, suit: 3, mark: 0, extra: 0 },
    ];
    for using in [None, Some(0)] {
        let adv = crate::minigame::redvine::strategy::play(&g, 0, using);
        if adv.action != "play" {
            assert!(adv.card_order.is_empty(), "Leaked card_order on action={}", adv.action);
            assert!(adv.card_order_points.is_none(), "Leaked card_order_points on action={}", adv.action);
        }
    }

    // 3. Junk-card padding pads harmless off-suit singletons but NEVER breaks a kept 3-card flush or pair
    let mut gp = Game::new(0);
    gp.known.fill(true);
    gp.target = 2000;
    gp.hands = 2;
    gp.discards = 0;
    gp.cards = vec![
        Card { rank: 14, suit: 0, mark: 0, extra: 0 }, // Pair A
        Card { rank: 14, suit: 1, mark: 0, extra: 0 }, // Pair A (played)
        Card { rank: 4, suit: 2, mark: 0, extra: 0 },  // Kept 3-card suit 2 flush draw
        Card { rank: 6, suit: 2, mark: 0, extra: 0 },  // Kept 3-card suit 2 flush draw
        Card { rank: 8, suit: 2, mark: 0, extra: 0 },  // Kept 3-card suit 2 flush draw
        Card { rank: 2, suit: 3, mark: 0, extra: 0 },  // True off-suit junk -> SHOULD be padded!
    ];
    let adv_pad = crate::minigame::redvine::strategy::play(&gp, 0, None);
    assert_eq!(adv_pad.action, "play");
    assert!(adv_pad.mask & (1 << 5) != 0, "Harmless off-suit 2 must be padded to cycle deck");
    assert_eq!(
        adv_pad.mask & ((1 << 2) | (1 << 3) | (1 << 4)),
        0,
        "Kept 3-card flush draw must NOT be thrown away as junk padding"
    );

    // 4. Every Simplified Chinese catalogue entry round-trips identically through named() & normalize_zh()
    for &item in CONTACTS.iter().chain(SEALS.iter()).chain(SODAS.iter()) {
        assert_eq!(named(item), Some(item), "normalize_zh broke canonical entry {item}");
    }
}

#[test]
fn manic_edition_contact_requires_empty_slot_when_full() {
    // Confirmed live rule: even 狂热 (知情者上限+1, extra == 4) cannot be bought when contacts are full.
    let mut g = table(
        &[14, 13, 12, 11, 10, 9, 8, 7],
        &["弃子之冠", "同谋", "顺与从", "三位之冠", "血蔷之冠"],
    );
    g.round = 7;
    g.rounds = 14;
    g.capacity = 5;
    g.money = 30;
    // All 5 contacts have sell == 0 (unverified/unsellable) -> cannot directly buy 狂热 节律之冠
    let manic_offer = Offer {
        name: "节律之冠",
        price: 10,
        extra: 4,
        slot: 0,
    };
    let adv_full_no_sell = shop(&g, &[manic_offer], 0);
    assert_ne!(
        adv_full_no_sell.action, "buy",
        "Full 5/5 contacts must NEVER recommend directly buying a 狂热 contact without freeing a slot first"
    );

    // If all 5 contacts are 宿命 (extra == 5), still cannot sell or buy
    for c in &mut g.contacts {
        c.extra = 5;
        c.sell = 3;
    }
    let adv_all_fate = shop(&g, &[manic_offer], 0);
    assert_ne!(adv_all_fate.action, "buy");
    assert_ne!(adv_all_fate.action, "sell");

    // If there IS an empty slot (4/5), buying 狂热 节律之冠 directly IS allowed
    g.contacts.pop();
    let adv_open = shop(&g, &[manic_offer], 0);
    assert_eq!(adv_open.action, "buy");
    assert_eq!(adv_open.item, "节律之冠");
}

#[test]
fn seal_targets_handle_single_card_and_coin_seals_when_using() {
    // 升格 / 赋权 still prefer 2 targets when >=2 cards exist, degrade to 1 on 1-card hand,
    // and valid_seal_targets accepts both 1-card and 2-card applications.
    assert!(seal_targets("升格", 4).iter().all(|m| m.count_ones() == 2));
    assert_eq!(seal_targets("升格", 1), vec![1]);
    assert!(valid_seal_targets("升格", 4).contains(&1));
    assert!(valid_seal_targets("升格", 4).contains(&3));

    // When the player clicks Use on 机遇 (expected coin seal), strategy suggests a target card
    // instead of bouncing to "cancel" even when base points tie.
    let mut g = table(&[14, 14, 8, 5, 3], &[]);
    g.target = 5000;
    g.hands = 2;
    g.discards = 0;
    g.seals = vec!["机遇"];
    let adv = play(&g, 0, Some(0));
    assert_eq!(adv.action, "target");
    assert_ne!(adv.mask, 0);
}

#[test]
fn overflow_seal_when_using_confirms_instead_of_cancel_loop() {
    let mut g = Game::new(0);
    g.known.fill(true);
    g.target = 300;
    g.hands = 4;
    g.discards = 3;
    g.money = 20;
    g.seals = vec!["取悦", "溢流"];
    g.cards = vec![
        Card { rank: 14, suit: 0, ..Default::default() },
        Card { rank: 14, suit: 1, ..Default::default() },
        Card { rank: 14, suit: 2, ..Default::default() },
        Card { rank: 13, suit: 0, ..Default::default() },
        Card { rank: 13, suit: 1, ..Default::default() },
    ];

    // Step 1: Not using yet -> advises using 溢流 at slot 1
    let a1 = crate::minigame::redvine::strategy::play(&g, 0, None);
    assert_eq!(a1.action, "seal");
    assert_eq!(a1.slot, 1);
    assert_eq!(a1.item, "溢流");

    // Step 2: Player clicked 溢流 (using = Some(1)) -> MUST advise confirming ("target", mask = 0), NEVER "cancel"
    let a2 = crate::minigame::redvine::strategy::play(&g, 0, Some(1));
    assert_eq!(a2.action, "target");
    assert_eq!(a2.slot, 1);
    assert_eq!(a2.mask, 0);
    assert_eq!(a2.item, "溢流");

    // Step 3: If money is too low (not worth using), clicking 溢流 accidentally advises cancel
    g.money = 4;
    let a3 = crate::minigame::redvine::strategy::play(&g, 0, Some(1));
    assert_eq!(a3.action, "cancel");
}

#[test]
fn score_fast_matches_full_score_exact_across_all_contacts_and_editions() {
    let sample_cards = vec![
        Card { rank: 14, suit: 0, mark: 4, extra: 3 },
        Card { rank: 13, suit: 0, mark: 2, extra: 2 },
        Card { rank: 12, suit: 0, mark: 1, extra: 1 },
        Card { rank: 11, suit: 1, mark: 3, extra: 0 },
        Card { rank: 10, suit: 0, mark: 7, extra: 0 },
        Card { rank: 8, suit: 2, mark: 5, extra: 0 },
        Card { rank: 5, suit: 3, mark: 6, extra: 0 },
        Card { rank: 0, suit: 0, mark: 8, extra: 0 },
    ];
    // Test every single contact in CONTACTS (in groups of 5, plus 加冕 combinations & editions)
    for (chunk_idx, chunk) in CONTACTS.chunks(5).enumerate() {
        let mut g = Game::new(chunk_idx % 6);
        g.known.fill(true);
        g.hands = if chunk_idx % 2 == 0 { 1 } else { 3 };
        g.discards = (chunk_idx % 4) as u32;
        g.last_kind = Some(0);
        g.cards = sample_cards.clone();
        g.contacts = chunk
            .iter()
            .enumerate()
            .map(|(i, &name)| Contact {
                name,
                growth: (i as u32 + 1) * 2,
                extra: ((chunk_idx + i) % 4) as u8,
                sell: 3,
                needs_sync: false,
            })
            .collect();
        if chunk_idx % 3 == 0 {
            g.contacts.push(Contact {
                name: "加冕",
                growth: 0,
                extra: 3,
                sell: 4,
                needs_sync: false,
            });
        }
        for optimize in [false, true] {
            let ctx = ScoreContext::new(&g, optimize);
            for m in subsets(g.cards.len(), 5).take(40) {
                let full = score(&g, m, optimize);
                let fast = score_fast(&g, &ctx, m, optimize);
                assert_eq!(
                    fast.points, full.points,
                    "points mismatch chunk={chunk_idx} opt={optimize} mask={m}"
                );
                assert!(
                    (fast.coins - full.coins).abs() < 1e-9,
                    "coins mismatch chunk={chunk_idx} opt={optimize} mask={m}"
                );
                assert_eq!(
                    fast.order_len,
                    full.order.len(),
                    "order_len mismatch chunk={chunk_idx} opt={optimize} mask={m}"
                );
            }
        }
    }
}
