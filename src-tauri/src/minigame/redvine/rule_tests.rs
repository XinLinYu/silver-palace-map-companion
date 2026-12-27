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
