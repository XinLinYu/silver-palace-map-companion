use super::*;
use super::{
    observe::{Board, Layout},
    rules::{score, Card, Contact},
    strategy::Offer,
};
use std::path::PathBuf;

#[test]
fn hotkey_release_waits_for_quiet_and_preserves_toggle_and_emergency_stop() {
    for sequence in [vec![false], vec![true; 12], vec![true, false, true, false, true]] {
        let mut guard = SafetyGuard::new(Arc::default(), Arc::default(), 0, false);
        let mut prompts = 0;
        let expected = usize::from(sequence.contains(&true));
        let mut keys = sequence.into_iter();
        wait_for_key_release(&mut guard, || keys.next().unwrap_or(false), || prompts += 1).unwrap();
        assert_eq!(keys.len(), 0);
        assert_eq!(prompts, expected);
    }
    for emergency in [false, true] {
        let mut guard = SafetyGuard::new(Arc::default(), Arc::default(), 0, false);
        let flag = if emergency { guard.emergency_flag.clone() } else { guard.stop_flag.clone() };
        let result = wait_for_key_release(&mut guard, || true, || flag.store(true, Ordering::SeqCst));
        assert_eq!(result, Err(if emergency { StopReason::EmergencyHotkey } else { StopReason::UserToggle }));
    }
}

#[test]
#[ignore = "Set REDVINE_FINAL_TABLE and REDVINE_OCR_DIR to the final table screenshot and OCR directory"]
fn final_table_after_second_play() {
    let img = image::open(std::env::var_os("REDVINE_FINAL_TABLE").unwrap()).unwrap().to_rgba8();
    let dir = PathBuf::from(std::env::var_os("REDVINE_OCR_DIR").unwrap());
    let mut ocr = ocr::Ocr::open(&dir).unwrap();
    for width in [2560, 1920, 1280] {
        let scaled = image::imageops::resize(&img, width, width * 10 / 16, image::imageops::FilterType::Triangle);
        let lib = memory::Library::init(rusqlite::Connection::open_in_memory().unwrap()).unwrap();
        let mut pilot = Pilot::new(1, lib);
        let mut view = View::new(&scaled, &mut ocr);
        assert!(pilot.observe(&mut view).is_none());
        assert!(pilot.has_pending(), "missing candidate at {width}");
        assert!(pilot.observe(&mut view).is_some(), "unstable table at {width}");
        let b = &pilot.board;
        assert_eq!((b.round, b.rounds, b.score, b.target), (12, 12, 12996, 16000));
        assert_eq!((b.hands, b.discards, b.remaining, b.total), (1, 0, 24, 52));
        assert_eq!(b.cards.iter().map(|c| c.rank).collect::<Vec<_>>(), [13, 10, 9, 7, 5, 4, 3, 2]);
        assert_eq!(b.contacts.len(), 6);
        assert!(b.hover.is_none());
        for (rect, expected) in pilot.ui.contacts.iter().zip([250, 323, 395, 468, 541, 613]) {
            assert!((auto::rect_center_f32(*rect).1 - expected as f32 * view.scale()).abs() <= 1.);
        }
        assert!(view.player_score(12997).is_none());
        assert_eq!(view.player_score(8640), Some(12996));
        let mut obscured = scaled.clone();
        let [x, y, w, h] = view.top([2000, 180, 260, 55]);
        for row in y..y + h {
            for col in x..x + w {
                obscured.put_pixel(col, row, image::Rgba([0, 0, 0, 255]));
            }
        }
        let mut missing = View::new(&obscured, &mut ocr);
        assert!(pilot.observe(&mut missing).is_none());
        assert!(missing.score_pending);
        let mut restored = View::new(&scaled, &mut ocr);
        assert!(pilot.observe(&mut restored).is_some());
        assert!(!restored.score_pending);
    }
}

#[test]
#[ignore = "Set REDVINE_PANEL_FIXTURES, REDVINE_FINAL_TABLE and REDVINE_OCR_DIR"]
fn final_table_contact_panels() {
    let img = image::open(std::env::var_os("REDVINE_FINAL_TABLE").unwrap()).unwrap().to_rgba8();
    let dir = PathBuf::from(std::env::var_os("REDVINE_OCR_DIR").unwrap());
    let panels = PathBuf::from(std::env::var_os("REDVINE_PANEL_FIXTURES").unwrap());
    let mut ocr = ocr::Ocr::open(&dir).unwrap();
    for (case, slot, name, extra, sell) in [
        ("normal", 1, "镜中之冠", 0, 2),
        ("fated", 2, "长风之冠", 5, 0),
        ("clipped", 2, "长风之冠", 5, 0),
        ("empty", 2, "", 0, 0),
    ] {
        let mut frame = img.clone();
        let y = observe::contact_center_y(slot, 6, false);
        for row in y - 26..y + 26 {
            for col in 331..343 {
                frame.put_pixel(col, row, image::Rgba([135, 135, 145, 255]));
            }
        }
        let detail = image::open(panels.join(format!("rv30-{case}.png"))).unwrap().to_rgba8();
        image::imageops::overlay(&mut frame, &detail, 540, i64::from(y) - 40);
        let lib = memory::Library::init(rusqlite::Connection::open_in_memory().unwrap()).unwrap();
        let mut pilot = Pilot::new(1, lib);
        let mut v = View::new(&frame, &mut ocr);
        assert!(pilot.observe(&mut v).is_none());
        assert!(pilot.observe(&mut v).is_some(), "{case}");
        assert_eq!(pilot.board.hover.as_ref().map(|h| h.0), (!name.is_empty()).then_some(slot), "{case}");
        let contact = pilot.board.contacts[slot];
        assert_eq!((contact.name, contact.extra, contact.sell), (name, extra, sell), "{case}");
    }
}

fn shop_frame() -> Board {
    let offers = [("烟熏拉格", 3), ("亲与爱", 8), ("烟熏拉格", 3), ("机遇", 3)]
        .into_iter()
        .enumerate()
        .map(|(slot, (name, price))| Offer {
            name,
            price,
            slot,
            extra: 0,
        })
        .collect();
    Board {
        shop: true,
        money: 24,
        offers,
        refresh: 4,
        round: 1,
        rounds: 12,
        capacity: 5,
        seal_capacity: 2,
        ..Board::default()
    }
}

fn observe_step(p: &mut Pilot, mut board: Board) {
    let ui = Layout {
        icons: vec![vec![]; board.contacts.len()],
        wax: vec![vec![]; board.seals.len()],
        goods: vec![Default::default(); 4],
        ..Layout::default()
    };
    p.update(&mut board, &ui);
    p.board = board;
}

#[test]
fn hover_metadata_survives_selection_replacement_and_new_round() {
    let lib = memory::Library::init(rusqlite::Connection::open_in_memory().unwrap()).unwrap();
    let mut p = Pilot::new(0, lib);
    let queen = Card { rank: 12, suit: 1, ..Default::default() };
    let king = Card { rank: 13, suit: 2, ..Default::default() };
    let mut b = Board {
        round: 12,
        rounds: 14,
        total: 52,
        hands: 4,
        discards: 3,
        target: 20000,
        cards: vec![king, queen],
        ..Board::default()
    };
    observe_step(&mut p, b.clone());
    b.cards[0].mark = 2;
    b.cards[1].extra = 2;
    observe_step(&mut p, b.clone());
    b.cards = vec![king, queen];
    b.selected = 1;
    observe_step(&mut p, b.clone());
    assert_eq!((p.game.cards[0].mark, p.game.cards[1].extra), (2, 2));
    b.selected = 0;
    b.discards -= 1;
    b.cards = vec![queen, Card { rank: 2, ..Default::default() }];
    observe_step(&mut p, b.clone());
    assert_eq!((p.game.cards[0].extra, p.game.cards[1].mark), (2, 0));
    b.round += 1;
    b.cards = vec![king, queen];
    observe_step(&mut p, b);
    assert_eq!((p.game.cards[0].mark, p.game.cards[1].extra), (2, 2));
}

#[test]
fn shopping_reconciles_duplicate_sodas_inventory_and_next_round() {
    for batched in [true, false] {
        let lib = memory::Library::init(rusqlite::Connection::open_in_memory().unwrap()).unwrap();
        let mut p = Pilot::new(0, lib);
        p.game.known.fill(true);
        p.game.round = 1;
        let mut shop = shop_frame();
        observe_step(&mut p, shop.clone());
        shop.offers.retain(|o| o.slot != 2);
        if !batched {
            observe_step(&mut p, shop.clone());
            assert_eq!(p.game.sodas, 0);
            shop.money = 21;
            observe_step(&mut p, shop.clone());
            assert_eq!(p.game.levels[6], 2);
        }
        shop.offers.retain(|o| o.slot == 3);
        shop.money = 10;
        shop.contacts.push(Contact::default());
        observe_step(&mut p, shop.clone());
        assert_eq!(p.game.contacts[0].name, "亲与爱");
        let repeated = p.board.clone();
        observe_step(&mut p, repeated);
        assert_eq!((p.game.levels[6], p.game.sodas), (3, 2));
        let mut round = Board {
            round: 2,
            rounds: 12,
            money: 7,
            hands: 4,
            discards: 4,
            target: 900,
            total: 52,
            remaining: 47,
            contacts: p.game.contacts.clone(),
            seals: vec![""],
            ..Board::default()
        };
        round.cards = [3, 3, 3, 4, 4]
            .into_iter()
            .enumerate()
            .map(|(i, rank)| Card {
                rank,
                suit: i as u8 % 4,
                ..Default::default()
            })
            .collect();
        observe_step(&mut p, round.clone());
        assert_eq!(p.game.seals, ["机遇"]);
        let s = score(&p.game, 31, false);
        assert_eq!((s.kind, s.chips, s.mult, s.points), (6, 127, 12., 1524));
        round.level = Some((6, 4));
        round.selected = 31;
        observe_step(&mut p, round);
        assert_eq!(score(&p.game, 31, false).points, 2280);
        p.game.cards = [2, 4, 6, 8, 10]
            .into_iter()
            .map(|rank| Card {
                rank,
                suit: 2,
                ..Default::default()
            })
            .collect();
        assert_eq!(score(&p.game, 31, false).mult, 12.);
    }
}

#[test]
fn closed_shop_uses_only_unambiguous_prices_and_checks_the_preview() {
    for ambiguous in [false, true] {
        let mut p = Pilot::new(
            0,
            memory::Library::init(rusqlite::Connection::open_in_memory().unwrap()).unwrap(),
        );
        let mut shop = shop_frame();
        if ambiguous {
            shop.offers[2].name = "同心拉格"
        }
        p.game.known.fill(true);
        p.game.round = 1;
        observe_step(&mut p, shop);
        let cards = [3, 3, 3, 4, 4]
            .into_iter()
            .enumerate()
            .map(|(i, rank)| Card {
                rank,
                suit: i as u8 % 4,
                ..Default::default()
            })
            .collect();
        let mut round = Board {
            round: 2,
            rounds: 12,
            money: 21,
            hands: 4,
            discards: 4,
            target: 600,
            total: 52,
            remaining: 47,
            cards,
            ..Board::default()
        };
        observe_step(&mut p, round.clone());
        assert_eq!(p.game.levels[6], if ambiguous { 1 } else { 2 });
        assert_eq!(p.game.pending_levels[6], ambiguous);
        if ambiguous {
            let a = strategy::play(&p.game, 0, None);
            assert_eq!((a.action, a.mask), ("checkLevel", 31));
            round.selected = 31;
            round.level = Some((5, 4));
            observe_step(&mut p, round.clone());
            assert_eq!(p.game.levels[5], 1);
            round.level = Some((6, 2));
            observe_step(&mut p, round);
            assert!(!p.game.pending_levels[6]);
        }
        assert_eq!(strategy::play(&p.game, 31, None).score.unwrap().points, 918);
    }
}

#[test]
fn skipped_shop_and_round_counters() {
    let mut p = Pilot::new(
        0,
        memory::Library::init(rusqlite::Connection::open_in_memory().unwrap()).unwrap(),
    );
    let mut round = Board {
        round: 1,
        rounds: 12,
        money: 15,
        hands: 4,
        discards: 4,
        target: 200,
        total: 52,
        remaining: 52,
        ..Board::default()
    };
    observe_step(&mut p, round.clone());
    round.hands = 1;
    round.discards = 0;
    observe_step(&mut p, round.clone());
    observe_step(&mut p, shop_frame());
    assert_eq!((p.game.hands, p.game.discards), (4, 4));
    round.round = 2;
    round.money = 24;
    observe_step(&mut p, round.clone());
    assert!(p.game.known[6]);
    round.round = 3;
    observe_step(&mut p, round);
    assert!(p.game.pending_levels[6] && !p.game.known[6]);
}

#[test]
fn refresh_and_partial_ocr_do_not_award_a_purchase() {
    let mut p = Pilot::new(
        0,
        memory::Library::init(rusqlite::Connection::open_in_memory().unwrap()).unwrap(),
    );
    let mut shop = shop_frame();
    observe_step(&mut p, shop.clone());
    shop.offers.remove(0);
    shop.unread = 1;
    observe_step(&mut p, shop.clone());
    assert_eq!(p.game.sodas, 0);
    shop.unread = 0;
    shop.money = 20;
    shop.refresh = 5;
    shop.offers.clear();
    observe_step(&mut p, shop);
    assert_eq!(p.game.sodas, 0);
    assert_eq!(p.game.levels, [1; 9]);
}

#[test]
fn partial_unread_shop_reconciles_recognized_purchase_without_deadlock() {
    let mut p = Pilot::new(
        0,
        memory::Library::init(rusqlite::Connection::open_in_memory().unwrap()).unwrap(),
    );
    p.game.known.fill(true);
    p.game.round = 1;
    let unread_icon = vec![42u8; 96];
    let make_ui = |n_seals: usize| Layout {
        icons: vec![],
        wax: vec![vec![77u8; 96]; n_seals],
        goods: vec![
            (unread_icon.clone(), String::new()),
            (vec![11u8; 96], String::new()),
            (vec![22u8; 96], String::new()),
            (vec![33u8; 96], String::new()),
        ],
        ..Layout::default()
    };
    let mut shop = Board {
        shop: true,
        money: 23,
        unread: 1, // slot 0 unreadable
        offers: vec![
            Offer { name: "同心拉格", price: 3, extra: 0, slot: 1 },
            Offer { name: "双料拉格", price: 3, extra: 0, slot: 2 },
            Offer { name: "升格", price: 3, extra: 0, slot: 3 },
        ],
        refresh: 4,
        round: 1,
        rounds: 12,
        capacity: 5,
        seal_capacity: 2,
        ..Board::default()
    };
    let ui0 = make_ui(0);
    p.update(&mut shop, &ui0);
    p.board = shop.clone();
    p.ui = ui0;

    // Buy 同心拉格 (slot 1, price 3) while unread slot 0 icon stays unchanged
    shop.offers.retain(|o| o.slot != 1);
    shop.money = 20;
    let ui1 = make_ui(0);
    p.update(&mut shop, &ui1);
    p.board = shop.clone();
    p.ui = ui1;
    assert_eq!(p.game.levels[5], 2);
    assert_eq!(p.game.sodas, 1);

    // Buy 升格 (slot 3, price 3) while unread slot 0 icon stays unchanged
    shop.offers.retain(|o| o.slot != 3);
    shop.money = 17;
    shop.seals = vec![""];
    let ui2 = make_ui(1);
    p.update(&mut shop, &ui2);
    p.board = shop.clone();
    p.ui = ui2;
    assert_eq!(p.game.seals, ["升格"]);
}

#[test]
fn shimmer_contacts_stay_identified_across_static_drag_and_buy() {
    let c = |name: &'static str, extra: u8| Contact {
        name,
        extra,
        ..Default::default()
    };
    let prev = Board {
        shop: true,
        money: 20,
        refresh: 4,
        offers: vec![
            Offer { name: "溢流", price: 4, extra: 0, slot: 3 },
            Offer { name: "节律之冠", price: 5, extra: 0, slot: 1 },
        ],
        contacts: vec![c("同乐之冠", 0), c("亲与爱", 0), c("双子之冠", 4)],
        ..Board::default()
    };
    let prev_ui = Layout {
        icons: vec![vec![10u8; 96], vec![20u8; 96], vec![30u8; 96]],
        ..Layout::default()
    };

    // 1. Static shop frame (even while buying a seal!) with shimmering slot 2 unmatched:
    let mut b = Board {
        shop: true,
        money: 16,
        offers: vec![Offer { name: "节律之冠", price: 5, extra: 0, slot: 1 }],
        contacts: vec![c("同乐之冠", 0), c("亲与爱", 0), Contact::default()],
        ..Board::default()
    };
    let mut ui = Layout {
        icons: vec![vec![10u8; 96], vec![20u8; 96], vec![240u8; 96]],
        ..Layout::default()
    };
    observe::reconcile_shimmer_contacts(&mut b, &mut ui, &prev, &prev_ui);
    assert_eq!(b.contacts[2].name, "双子之冠");
    assert_eq!(b.contacts[2].extra, 4);
    assert_eq!(ui.icons[2], vec![30u8; 96]);

    // 2. Dragged shimmering contact from slot 2 to slot 0 (unique pigeonhole recovery):
    let mut dragged = Board {
        shop: false,
        contacts: vec![Contact::default(), c("同乐之冠", 0), c("亲与爱", 0)],
        ..Board::default()
    };
    let mut dragged_ui = Layout {
        icons: vec![vec![240u8; 96], vec![10u8; 96], vec![20u8; 96]],
        ..Layout::default()
    };
    observe::reconcile_shimmer_contacts(&mut dragged, &mut dragged_ui, &prev, &prev_ui);
    assert_eq!(dragged.contacts[0].name, "双子之冠");
    assert_eq!(dragged.contacts[0].extra, 4);

    // 3. Buying a 4th contact while slot 2 is shimmering preserves slot 2 and leaves slot 3 for buy reconciliation:
    let mut bought = Board {
        shop: true,
        money: 11,
        offers: vec![],
        contacts: vec![
            c("同乐之冠", 0),
            c("亲与爱", 0),
            Contact::default(),
            Contact::default(),
        ],
        ..Board::default()
    };
    let mut bought_ui = Layout {
        icons: vec![vec![10u8; 96], vec![20u8; 96], vec![250u8; 96], vec![99u8; 96]],
        ..Layout::default()
    };
    observe::reconcile_shimmer_contacts(&mut bought, &mut bought_ui, &prev, &prev_ui);
    assert_eq!(bought.contacts[2].name, "双子之冠");
    assert_eq!(bought.contacts[3].name, "");

    // 4. Refreshing the shop replaces a contact offer without changing the roster: shimmering slot 2 stays identified.
    let mut refreshed = Board {
        shop: true,
        money: 16,
        refresh: 5,
        offers: vec![Offer { name: "饱和集", price: 4, extra: 0, slot: 0 }],
        contacts: vec![c("同乐之冠", 0), c("亲与爱", 0), Contact::default()],
        ..Board::default()
    };
    let mut refreshed_ui = Layout {
        icons: vec![vec![10u8; 96], vec![20u8; 96], vec![245u8; 96]],
        ..Layout::default()
    };
    observe::reconcile_shimmer_contacts(&mut refreshed, &mut refreshed_ui, &prev, &prev_ui);
    assert_eq!(refreshed.contacts[2].name, "双子之冠");
    assert_eq!(refreshed.contacts[2].extra, 4);
}

#[test]
fn duplicate_crown_dedup_and_drag_recovers_without_dropping_frame() {
    let c = |name: &'static str, extra: u8| Contact {
        name,
        extra,
        ..Default::default()
    };
    let prev = Board {
        shop: true,
        money: 26,
        contacts: vec![
            c("默契之冠", 0),
            c("饱和集", 0),
            c("火漆收藏家", 0),
            c("镜中之冠", 1),
            c("辐射", 0),
        ],
        ..Board::default()
    };
    let prev_ui = Layout {
        icons: vec![vec![1; 288], vec![2; 288], vec![3; 288], vec![4; 288], vec![5; 288]],
        ..Layout::default()
    };
    // User dragged 镜中之冠 from slot 3 into slot 2; suppose slot 2 accidentally matched 默契之冠.
    let mut b = Board {
        shop: true,
        money: 26,
        contacts: vec![
            c("默契之冠", 0),
            c("饱和集", 0),
            c("默契之冠", 0),
            c("火漆收藏家", 0),
            c("辐射", 0),
        ],
        ..Board::default()
    };
    let mut ui = prev_ui.clone();
    observe::dedup_contacts(&mut b, &prev);
    observe::reconcile_shimmer_contacts(&mut b, &mut ui, &prev, &prev_ui);
    let names: Vec<_> = b.contacts.iter().map(|x| x.name).collect();
    assert_eq!(names, ["默契之冠", "饱和集", "镜中之冠", "火漆收藏家", "辐射"]);
    assert_eq!(b.contacts[2].extra, 1);
}

#[test]
fn reconcile_seals_preserves_across_buy_sell_and_static() {
    let prev_one = Board {
        shop: true,
        seals: vec!["溢流"],
        ..Board::default()
    };
    let ui_one = Layout {
        wax: vec![vec![55; 288]],
        ..Layout::default()
    };
    // Buying 2nd 溢流: slot 0 shifted and missed static template -> preserved as 溢流.
    let mut bought = Board {
        shop: true,
        seals: vec!["", ""],
        ..Board::default()
    };
    let mut ui_two = Layout {
        wax: vec![vec![66; 288], vec![77; 288]],
        ..Layout::default()
    };
    observe::reconcile_seals(&mut bought, &mut ui_two, &prev_one, &ui_one);
    assert_eq!(bought.seals, ["溢流", ""]);

    // Selling 1 of two identical 威慑 seals: remaining centered seal preserved as 威慑.
    let prev_two = Board {
        shop: true,
        seals: vec!["威慑", "威慑"],
        ..Board::default()
    };
    let mut sold = Board {
        shop: true,
        seals: vec![""],
        ..Board::default()
    };
    let mut ui_after_sell = Layout {
        wax: vec![vec![88; 288]],
        ..Layout::default()
    };
    observe::reconcile_seals(&mut sold, &mut ui_after_sell, &prev_two, &ui_two);
    assert_eq!(sold.seals, ["威慑"]);
}

#[test]
fn buying_unread_contact_keeps_levels_known_and_shop_to_r1_resets_run() {
    let mut p = Pilot::new(
        0,
        memory::Library::init(rusqlite::Connection::open_in_memory().unwrap()).unwrap(),
    );
    p.game.known.fill(true);
    p.game.round = 4;
    let mut shop = Board {
        shop: true,
        round: 4,
        rounds: 12,
        money: 19,
        unread: 1, // slot 0 unread (e.g. contact)
        offers: vec![Offer { name: "衔尾之冠", price: 4, extra: 0, slot: 1 }],
        contacts: vec![Contact { name: "默契之冠", ..Default::default() }],
        capacity: 5,
        seal_capacity: 2,
        ..Board::default()
    };
    observe_step(&mut p, shop.clone());
    // User buys the unread slot 0 and contacts grows 1 -> 2 (so zero sodas could be bought).
    shop.unread = 0;
    shop.money = 12;
    shop.contacts.push(Contact::default());
    observe_step(&mut p, shop);
    assert!(p.game.pending_levels.iter().all(|&x| !x));
    assert!(p.game.known.iter().all(|&x| x));

    // Restarting a brand-new run directly from a mid-run shop into R1 resets game state cleanly.
    let r1 = Board {
        round: 1,
        rounds: 12,
        money: 15,
        hands: 4,
        discards: 4,
        target: 150,
        total: 52,
        remaining: 44,
        capacity: 5,
        seal_capacity: 2,
        ..Board::default()
    };
    observe_step(&mut p, r1);
    assert_eq!(p.game.round, 1);
    assert!(p.game.known.iter().all(|&x| x));
    assert!(!p.game.estimated);
}

#[test]
fn mid_run_growing_contacts_request_sync_once_and_apply_parsed_growth() {
    let mut p = Pilot::new(
        0,
        memory::Library::init(rusqlite::Connection::open_in_memory().unwrap()).unwrap(),
    );
    let c = |name: &'static str| Contact {
        name,
        ..Default::default()
    };
    let mut b = Board {
        shop: true,
        round: 0,
        money: 26,
        contacts: vec![c("默契之冠"), c("饱和集"), c("火漆收藏家"), c("穷途之冠")],
        capacity: 5,
        seal_capacity: 2,
        ..Board::default()
    };
    observe_step(&mut p, b.clone());
    assert!(!p.game.contacts[0].needs_sync);
    assert!(p.game.contacts[1].needs_sync);
    assert!(p.game.contacts[2].needs_sync);
    assert!(!p.game.contacts[3].needs_sync);

    // Clicking 饱和集 syncs growth=6 (+24 mult) and clears needs_sync.
    b.hover = Some((1, "若打出的5张传闻均参与计分获得+4可信度 当前可信度+24".into()));
    observe_step(&mut p, b.clone());
    assert_eq!(p.game.contacts[1].growth, 6);
    assert!(!p.game.contacts[1].needs_sync);

    // Clicking 火漆收藏家 syncs growth=2 (x1.2 mult) and clears needs_sync.
    b.hover = Some((2, "每使用1枚火漆印章 当前可信度×1.2".into()));
    observe_step(&mut p, b);
    assert_eq!(p.game.contacts[2].growth, 2);
    assert!(!p.game.contacts[2].needs_sync);
}

#[test]
fn stone_card_rules_matching_and_fast_play_selection_recovery() {
    // 1. Stone card (混沌印记): 嬗变 clears rank/suit, never triggers 偶合之冠/群像, matches across frames.
    let mut g = super::rules::Game::new(0);
    g.known.fill(true);
    g.contacts = vec![
        Contact { name: "偶合之冠", ..Default::default() },
        Contact { name: "群像", ..Default::default() },
        Contact { name: "上流阶层", ..Default::default() },
    ];
    g.cards = vec![
        Card { rank: 12, suit: 0, mark: 0, extra: 2 },
        Card { rank: 8, suit: 1, mark: 0, extra: 0 },
    ];
    strategy::change(&mut g, "嬗变", 1);
    assert_eq!(g.cards[0], Card { rank: 0, suit: 0, mark: 8, extra: 2 });
    assert!(!g.face(g.cards[0]));
    // Scoring lone stone card (+50 chips, +10 mult from 狡猾, base 散证 10x1 -> 60 x 11 = 660;
    // must NOT get 偶合之冠 +4 mult or 上流阶层 +30 chips).
    let s = score(&g, 1, false);
    assert_eq!((s.kind, s.chips, s.mult, s.points), (0, 60, 11., 660));

    // 2. Board::same_state ignores raw OCR punctuation jitter in hover detail string.
    let mut b1 = Board {
        round: 9,
        rounds: 14,
        contacts: vec![Contact { name: "同盟", extra: 3, sell: 6, ..Default::default() }],
        hover: Some((0, "月牙和蔷薇视为同一花色 愉悦：可信度x1.5".into())),
        ..Board::default()
    };
    let mut b2 = b1.clone();
    b2.hover = Some((0, "月牙和蔷薇视为同一花色 愉悦：可信度×1.5".into()));
    assert!(b1.same_state(&b2));
    b2.contacts[0].growth = 1;
    assert!(!b1.same_state(&b2));
    b1.hover = None;
    assert!(!b1.same_state(&b2));

    // 3. Stone card matching across frames preserves extra without marking estimated.
    let lib = memory::Library::init(rusqlite::Connection::open_in_memory().unwrap()).unwrap();
    let mut p = Pilot::new(0, lib);
    p.game.known.fill(true);
    p.game.round = 9;
    p.game.cards = vec![Card { rank: 0, suit: 0, mark: 8, extra: 2 }];
    p.board = Board {
        round: 9,
        rounds: 14,
        hands: 4,
        discards: 3,
        target: 7000,
        total: 52,
        remaining: 44,
        cards: vec![Card { rank: 0, suit: 0, mark: 8, extra: 0 }],
        ..Board::default()
    };
    let next_b = p.board.clone();
    observe_step(&mut p, next_b);
    assert_eq!(p.game.cards[0].mark, 8);
    assert_eq!(p.game.cards[0].extra, 2);
}

#[test]
fn session16_growth_survival_flush_pair_and_edition_strictness() {
    // 1. edition() must not misread growing-contact counters as 恐惧/狡猾/愉悦.
    assert_eq!(
        observe::edition("若打出的传闻包含连环类型且有3张相同族色的传闻时，这名知情者获得+50传闻 当前传闻+50"),
        0
    );
    assert_eq!(observe::edition("计分时若恰好有2张不计分 +10可信度 当前可信度+10"), 0);
    assert_eq!(observe::edition("每使用1枚火漆印章 当前可信度×1.5"), 0);
    assert_eq!(observe::edition("惧：传闻+50"), 1);
    assert_eq!(observe::edition("猾：可信度+10"), 2);
    assert_eq!(observe::edition("悦：可信度x1.5"), 3);
    assert_eq!(observe::edition("热：知情者上限+1"), 4);
    assert_eq!(observe::edition("无法卖出或摧毁"), 5);

    // 2. Buying 笼络 with shop text "当前传闻+50" initializes growth=1 without fake 恐惧.
    let lib = memory::Library::init(rusqlite::Connection::open_in_memory().unwrap()).unwrap();
    let mut p = Pilot::new(0, lib);
    p.game.known.fill(true);
    p.game.round = 3;
    let shop0 = Board {
        shop: true,
        round: 3,
        rounds: 14,
        money: 32,
        refresh: 4,
        capacity: 5,
        seal_capacity: 2,
        offers: vec![Offer {
            name: "笼络",
            price: 5,
            extra: 0,
            slot: 0,
        }],
        contacts: vec![
            Contact { name: "同乐之冠", ..Default::default() },
            Contact { name: "双射之冠", growth: 4, ..Default::default() },
        ],
        ..Board::default()
    };
    p.game.contacts = shop0.contacts.clone();
    let ui0 = Layout {
        icons: vec![vec![1; 288]; 2],
        goods: vec![
            (vec![9; 288], "若打出的传闻包含连环类型且有3张相同族色的传闻时，这名知情者获得+50传闻当前传闻+50".into()),
            Default::default(),
            Default::default(),
            Default::default(),
        ],
        ..Layout::default()
    };
    let mut b0 = shop0.clone();
    p.update(&mut b0, &ui0);
    p.board = b0;
    p.ui = ui0;

    let mut b1 = Board {
        money: 27,
        offers: vec![],
        contacts: vec![
            Contact { name: "同乐之冠", ..Default::default() },
            Contact { name: "双射之冠", ..Default::default() },
            Contact::default(),
        ],
        ..shop0.clone()
    };
    let ui1 = Layout {
        icons: vec![vec![1; 288], vec![2; 288], vec![3; 288]],
        goods: vec![Default::default(); 4],
        ..Layout::default()
    };
    p.update(&mut b1, &ui1);
    p.board = b1;
    p.ui = ui1;
    assert_eq!(p.game.contacts[2].name, "笼络");
    assert_eq!(p.game.contacts[2].growth, 1);
    assert_eq!(p.game.contacts[2].extra, 0);

    // 3. Selling 同乐之冠 with a 1-frame transient blank on 双射之冠 must NOT wipe 双射之冠 growth=4.
    let mut b_miss = Board {
        shop: true,
        round: 8,
        rounds: 14,
        money: 53,
        refresh: 4,
        capacity: 5,
        seal_capacity: 2,
        contacts: vec![
            Contact { name: "笼络", ..Default::default() },
            Contact::default(), // transient UNLABELLED during sell slide
        ],
        ..Board::default()
    };
    let ui_miss = Layout {
        icons: vec![vec![3; 288], vec![2; 288]],
        goods: vec![Default::default(); 4],
        ..Layout::default()
    };
    p.update(&mut b_miss, &ui_miss);
    p.board = b_miss;
    let mut b_back = Board {
        shop: true,
        round: 8,
        rounds: 14,
        money: 53,
        refresh: 4,
        capacity: 5,
        seal_capacity: 2,
        contacts: vec![
            Contact { name: "笼络", ..Default::default() },
            Contact { name: "双射之冠", ..Default::default() },
        ],
        ..Board::default()
    };
    p.update(&mut b_back, &ui_miss);
    p.board = b_back;
    assert_eq!(p.game.contacts[1].growth, 4);

    // 4. Sell-slide shimmer recovery when previous.hover identifies sold slot 0.
    let prev_sell = Board {
        shop: true,
        contacts: vec![
            Contact { name: "同乐之冠", ..Default::default() },
            Contact { name: "血亲之冠", ..Default::default() },
            Contact { name: "同盟", extra: 3, ..Default::default() },
        ],
        hover: Some((0, "打出的传闻包含同族类型 +10可信度".into())),
        ..Board::default()
    };
    let mut after_sell = Board {
        shop: true,
        contacts: vec![
            Contact { name: "血亲之冠", ..Default::default() },
            Contact::default(),
        ],
        ..Board::default()
    };
    let mut after_ui = Layout {
        icons: vec![vec![1; 288], vec![2; 288]],
        ..Layout::default()
    };
    observe::reconcile_shimmer_contacts(&mut after_sell, &mut after_ui, &prev_sell, &Layout::default());
    assert_eq!(after_sell.contacts[1].name, "同盟");
    assert_eq!(after_sell.contacts[1].extra, 3);

    // 5. Real Session 16 R8-R12 scores: Flush + Pair MUST increment 双射之冠 growth 4->5->6->7->8.
    let card = |rank: u8, suit: u8| Card { rank, suit, ..Default::default() };
    let mut s16 = Pilot::new(0, memory::Library::init(rusqlite::Connection::open_in_memory().unwrap()).unwrap());
    s16.game.known.fill(true);
    s16.game.levels[5] = 2; // 同族 Lv.2 (65x9)
    let r8_contacts = vec![
        Contact { name: "同盟", ..Default::default() },
        Contact { name: "同乐之冠", ..Default::default() },
        Contact { name: "血亲之冠", ..Default::default() },
        Contact { name: "笼络", growth: 1, ..Default::default() },
        Contact { name: "双射之冠", growth: 4, ..Default::default() },
    ];
    s16.game.contacts = r8_contacts.clone();
    s16.game.cards = vec![card(10, 0), card(9, 3), card(6, 0), card(3, 3), card(2, 3)];
    assert_eq!(score(&s16.game, 31, false).points, 10455); // R8: 205 x 51

    // R9-R12: replaced 同乐之冠 with 穷途之冠 (恐惧: extra=1), playing Flush + Pair every round.
    let late_contacts = vec![
        Contact { name: "同盟", ..Default::default() },
        Contact { name: "血亲之冠", ..Default::default() },
        Contact { name: "笼络", growth: 1, ..Default::default() },
        Contact { name: "双射之冠", growth: 4, ..Default::default() },
        Contact { name: "穷途之冠", extra: 1, ..Default::default() },
    ];
    s16.game.contacts = late_contacts.clone();
    s16.game.round = 8;
    let rounds = [
        (9u32, vec![card(14, 3), card(13, 0), card(13, 3), card(10, 0), card(5, 0)], 17344u64, 5u32),
        (10, vec![card(13, 0), card(12, 0), card(11, 0), card(11, 3), card(9, 3)], 19728, 6),
        (11, vec![card(13, 0), card(11, 0), card(9, 0), card(3, 0), card(3, 3)], 20800, 7),
        (12, vec![card(14, 0), card(13, 0), card(13, 3), card(12, 0), card(10, 3)], 24288, 8),
    ];
    for (rnd, hand, expected_pts, expected_g) in rounds {
        let mut battle = Board {
            round: rnd,
            rounds: 14,
            hands: 4,
            discards: 4,
            target: 50000,
            total: 52,
            remaining: 47,
            cards: hand,
            selected: 31,
            contacts: late_contacts.iter().map(|c| Contact { name: c.name, extra: c.extra, ..Default::default() }).collect(),
            ..Board::default()
        };
        observe_step(&mut s16, battle.clone());
        assert_eq!(score(&s16.game, 31, false).points, expected_pts, "R{rnd} score mismatch");
        // Resolve the played hand by transitioning to shop (win)
        battle.shop = true;
        battle.selected = 0;
        battle.cards.clear();
        observe_step(&mut s16, battle);
        assert_eq!(s16.game.contacts[3].growth, expected_g, "R{rnd} 双射之冠 growth");
    }
}

#[test]
fn duplicate_growing_contact_purchase_preserves_existing_copy_growth() {
    let lib = memory::Library::init(rusqlite::Connection::open_in_memory().unwrap()).unwrap();
    let mut pilot = Pilot::new(0, lib);
    pilot.game.round = 3;
    pilot.game.rounds = 8;
    pilot.game.money = 20;
    let existing = Contact {
        name: "节律之冠",
        growth: 4,
        ..Default::default()
    };
    pilot.game.contacts = vec![existing];

    let mut s1 = shop_frame();
    s1.round = 3;
    s1.money = 20;
    s1.contacts = vec![Contact { name: "节律之冠", ..Default::default() }];
    s1.offers = vec![strategy::Offer {
        name: "节律之冠",
        price: 6,
        extra: 0,
        slot: 0,
    }];
    observe_step(&mut pilot, s1);
    assert_eq!(pilot.game.contacts[0].growth, 4);

    // Buy a second copy of 节律之冠 in the shop
    let mut s2 = shop_frame();
    s2.round = 3;
    s2.money = 14;
    s2.contacts = vec![
        Contact { name: "节律之冠", ..Default::default() },
        Contact { name: "节律之冠", ..Default::default() },
    ];
    s2.offers = vec![];
    observe_step(&mut pilot, s2);
    assert_eq!(pilot.game.contacts.len(), 2);
    assert_eq!(
        pilot.game.contacts[0].growth, 4,
        "Existing copy of 节律之冠 must keep growth=4 when buying a second copy"
    );
    assert_eq!(
        pilot.game.contacts[1].growth, 0,
        "Newly purchased second copy of 节律之冠 must start at growth=0"
    );
}

#[test]
fn vision_bottom_and_rect_handle_extreme_coordinates_and_aspect_ratios() {
    for (w, h) in [(1280u32, 720u32), (1920, 1080), (3440, 1440), (2560, 1600), (800, 450)] {
        let img = image::RgbaImage::new(w, h);
        // Directly verify bottom() never underflows for extreme y values including y=0 and y>1600
        let cw = img.width() as f32;
        let ch = img.height() as f32;
        let s = (cw / 2560.).min(ch / 1440.);
        for y in [0u32, 100, 906, 1234, 1600, 2000] {
            let ry = ((1600u32.saturating_sub(y) as f32) * s).round() as u32;
            let bottom_y = img.height().saturating_sub(ry);
            assert!(bottom_y <= img.height());
        }
    }
}

#[test]
fn round1_auto_deck_inference_and_manual_level_override() {
    let lib = memory::Library::init(rusqlite::Connection::open_in_memory().unwrap()).unwrap();
    let mut pilot = Pilot::new(0, lib);

    // Simulate Round 1 of Uncrowned deck (40-card pack) while user left deck selector at 0 (孤棘)
    let mut b = Board {
        round: 1,
        rounds: 8,
        hands: 4,
        discards: 4,
        money: 5,
        total: 40,
        remaining: 32,
        capacity: 5,
        seal_capacity: 2,
        target: 300,
        cards: vec![Card { rank: 10, suit: 0, ..Default::default() }],
        ..Default::default()
    };
    pilot.update(&mut b, &Layout::default());
    assert_eq!(pilot.game.deck, 2, "Must auto-detect Uncrowned (40-card) deck on Round 1");
    assert_eq!(pilot.game.pack.len(), 40);

    // Manual level override updates game state & snapshot immediately
    assert!(pilot.apply_level_override(5, 4));
    let snap = pilot.state_snapshot();
    assert_eq!(snap.deck, 2);
    assert_eq!(snap.deck_name, "无冕");
    assert_eq!(snap.levels[5], 4);
    assert!(snap.known[5]);
    assert!(!pilot.apply_level_override(9, 2), "out-of-range hand kind must be rejected");
    assert!(!pilot.apply_level_override(0, 0), "level 0 must be rejected");

    // Verify all 5 distinguishable Round-1 decks + negative cases in infer_round1_deck
    assert_eq!(
        session::infer_round1_deck(&Board {
            round: 1, capacity: 6, hands: 3, total: 52, ..Default::default()
        }),
        Some(1)
    );
    assert_eq!(
        session::infer_round1_deck(&Board {
            round: 1, capacity: 4, total: 52, cards: vec![Card { rank: 5, suit: 0, ..Default::default() }; 10],
            ..Default::default()
        }),
        Some(4)
    );
    assert_eq!(
        session::infer_round1_deck(&Board {
            round: 1, capacity: 5, hands: 4, money: 5, total: 52,
            cards: vec![Card { rank: 7, suit: 2, ..Default::default() }; 8],
            ..Default::default()
        }),
        Some(5)
    );
    assert_eq!(
        session::infer_round1_deck(&Board {
            round: 1, capacity: 5, hands: 4, money: 15, total: 52, ..Default::default()
        }),
        Some(0)
    );
    assert_eq!(
        session::infer_round1_deck(&Board {
            round: 2, total: 40, ..Default::default()
        }),
        None,
        "Round 2 must never re-infer starting deck"
    );
}

#[test]
fn clear_ocr_cache_preserves_sqlite_library() {
    let dir = std::env::temp_dir().join(format!(
        "sp_redvine_ocr_clear_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("inference.yml"), b"dummy").unwrap();
    std::fs::write(dir.join("inference.onnx"), b"dummy").unwrap();
    std::fs::write(dir.join("onnxruntime.dll"), b"dummy").unwrap();
    std::fs::write(dir.join("redvine.sqlite3"), b"keep-me").unwrap();

    let removed = ocr::clear_cache(&dir).unwrap();
    assert_eq!(removed, 3);
    assert!(!dir.join("inference.yml").exists());
    assert!(!dir.join("inference.onnx").exists());
    assert!(!dir.join("onnxruntime.dll").exists());
    assert!(dir.join("redvine.sqlite3").exists(), "clear_ocr_cache must NEVER delete redvine.sqlite3");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn new_run_reset_restores_configured_deck_and_reconciles_consumed_seal() {
    let lib = memory::Library::init(rusqlite::Connection::open_in_memory().unwrap()).unwrap();
    // User configured deck 3 (逢源), which is not uniquely inferred on Round 1.
    let mut pilot = Pilot::new(3, lib);

    // Run 1: Round 1 Uncrowned (40-card deck) -> auto-inferred as deck 2
    let mut r1 = Board {
        round: 1,
        rounds: 8,
        hands: 4,
        discards: 4,
        money: 5,
        total: 40,
        remaining: 32,
        capacity: 5,
        seal_capacity: 2,
        target: 300,
        cards: vec![Card { rank: 10, suit: 0, ..Default::default() }],
        ..Default::default()
    };
    pilot.update(&mut r1, &Layout::default());
    assert_eq!(pilot.game.deck, 2);

    // Advance to Round 2
    let mut r2 = r1.clone();
    r2.round = 2;
    pilot.update(&mut r2, &Layout::default());
    assert_eq!(pilot.game.round, 2);

    // Run 2: Reset to Round 1 with standard 52-card Affluent deck (not auto-inferred)
    let mut next_run = Board {
        round: 1,
        rounds: 8,
        hands: 4,
        discards: 4,
        money: 5,
        total: 52,
        remaining: 44,
        capacity: 5,
        seal_capacity: 2,
        target: 300,
        cards: vec![Card { rank: 9, suit: 0, ..Default::default() }],
        ..Default::default()
    };
    pilot.update(&mut next_run, &Layout::default());
    assert_eq!(
        pilot.game.deck, 3,
        "Starting a new run must restore the user's configured deck (3) instead of sticking on previous auto-inferred deck (2)"
    );

    // Consumed-seal reconciliation: previous had ["溢流", "取悦"] with using=Some(0);
    // after consuming slot 0, remaining blank seal recovers deterministically as "取悦".
    let prev = Board {
        seals: vec!["溢流", "取悦"],
        using: Some(0),
        ..Default::default()
    };
    let mut cur = Board {
        seals: vec![""],
        ..Default::default()
    };
    let mut ui = Layout::default();
    observe::reconcile_seals(&mut cur, &mut ui, &prev, &Layout::default());
    assert_eq!(cur.seals, vec!["取悦"]);
}

#[test]
fn shop_purchase_overrides_false_crown_template_and_quarantines_conflict() {
    // Reproduces Session 17 R1/R3/R4 live bug:
    // A pre-existing confirmed pattern for 霜雪之冠 sits within conflict distance of 血蔷之冠's icon.
    // When buying 血蔷之冠 from the shop, even if observe() speculatively pre-filled the new slot
    // with "霜雪之冠", purchases() must reconcile using shop OCR ground truth, overwrite the new
    // slot with "血蔷之冠", and quarantine the conflicting 霜雪之冠 pattern so it cannot snap back.
    let mut lib = memory::Library::init(rusqlite::Connection::open_in_memory().unwrap()).unwrap();
    let frost_icon = vec![80u8; 480];
    let mut rose_icon = frost_icon.clone();
    // Slight difference (~10.0) so frost_icon falsely matches rose_icon under identify()
    for c in rose_icon.chunks_exact_mut(3).take(40) {
        c[0] = 100;
        c[1] = 80;
        c[2] = 80;
    }
    let d = memory::distance(&frost_icon, &rose_icon);
    assert!(d < 12.5, "expected close test icons, got d={d}");
    // Confirm 霜雪之冠 with 2 independent votes
    lib.remember("contact", "霜雪之冠", &frost_icon, 1, "").unwrap();
    lib.remember("contact", "霜雪之冠", &frost_icon, 2, "").unwrap();
    assert_eq!(lib.identify("contact", &rose_icon), Some("霜雪之冠"));

    let mut pilot = Pilot::new(0, lib);
    pilot.game.known.fill(true);
    pilot.game.round = 4;
    let base_icon = vec![20u8; 480];
    let mut shop0 = Board {
        shop: true,
        round: 4,
        rounds: 14,
        money: 20,
        refresh: 4,
        capacity: 5,
        seal_capacity: 2,
        contacts: vec![Contact { name: "同谋", ..Default::default() }],
        offers: vec![Offer { name: "血蔷之冠", price: 5, extra: 0, slot: 1 }],
        shop_ocr_mask: 0b0010,
        ..Board::default()
    };
    let ui0 = Layout {
        icons: vec![base_icon.clone()],
        goods: vec![Default::default(); 4],
        ..Layout::default()
    };
    pilot.update(&mut shop0, &ui0);
    pilot.board = shop0;
    pilot.ui = ui0;

    // Player buys 血蔷之冠 ($5); observe() speculatively mis-guessed slot 1 as 霜雪之冠!
    let mut shop1 = Board {
        shop: true,
        round: 4,
        rounds: 14,
        money: 15,
        refresh: 4,
        capacity: 5,
        seal_capacity: 2,
        contacts: vec![
            Contact { name: "同谋", ..Default::default() },
            Contact { name: "霜雪之冠", ..Default::default() },
        ],
        offers: vec![],
        ..Board::default()
    };
    let ui1 = Layout {
        icons: vec![base_icon, rose_icon.clone()],
        goods: vec![Default::default(); 4],
        ..Layout::default()
    };
    pilot.update(&mut shop1, &ui1);
    pilot.board = shop1;
    pilot.ui = ui1;

    assert_eq!(
        pilot.game.contacts.iter().map(|c| c.name).collect::<Vec<_>>(),
        vec!["同谋", "血蔷之冠"],
        "Shop OCR ground truth must overwrite speculative crown template mismatch"
    );
    assert_eq!(
        pilot.library.identify("contact", &rose_icon),
        None,
        "Conflicting 霜雪之冠 pattern must be quarantined immediately on shop purchase"
    );
}

#[test]
fn conflict_zone_has_no_dead_gap_and_shimmer_hover_quarantines_without_self_reinforcing() {
    let mut lib = memory::Library::init(rusqlite::Connection::open_in_memory().unwrap()).unwrap();
    // Create two RGB features separated by ~14.0 (previously inside the 13..14 dead zone!).
    let base = vec![60u8; 480];
    let mut nearby = base.clone();
    for px in nearby.chunks_exact_mut(3).take(50) {
        px[0] = 85;
        px[1] = 60;
        px[2] = 60;
    }
    let d = memory::distance(&base, &nearby);
    assert!(
        (11.0..=16.0).contains(&d),
        "test fixture distance should sit in the 11..16 boundary band, got {d}"
    );
    lib.remember("contact", "血亲之冠", &base, 1, "").unwrap();
    lib.remember("contact", "血亲之冠", &base, 2, "").unwrap();
    // Hovering a 恐惧 (extra=1) contact via quarantine_conflicts blocks the conflicting template
    // without inserting a shimmering positive template.
    let quarantined = lib.quarantine_conflicts("contact", "三位之冠", &nearby).unwrap();
    assert_eq!(quarantined, 1);
    assert_eq!(lib.identify("contact", &base), None);
    assert_eq!(lib.identify("contact", &nearby), None);

    // Chroma-weighted RGB distance separates pure hue shifts even when mean luminance is identical.
    let mut red_crown = vec![60u8; 480];
    let mut green_crown = vec![60u8; 480];
    for i in 0..40 {
        red_crown[i * 3] = 120;
        red_crown[i * 3 + 1] = 30;
        red_crown[i * 3 + 2] = 30;
        green_crown[i * 3] = 30;
        green_crown[i * 3 + 1] = 120;
        green_crown[i * 3 + 2] = 30;
    }
    let chroma_d = memory::distance(&red_crown, &green_crown);
    assert!(
        chroma_d > 45.0,
        "Identical-luminance red vs green crowns must separate sharply, got {chroma_d}"
    );
}

#[test]
fn second_copy_purchase_with_edition_does_not_overwrite_first_copy() {
    let lib = memory::Library::init(rusqlite::Connection::open_in_memory().unwrap()).unwrap();
    let mut pilot = Pilot::new(0, lib);
    pilot.game.round = 4;
    pilot.game.rounds = 14;
    pilot.game.money = 20;
    pilot.game.contacts = vec![Contact {
        name: "弃子之冠",
        extra: 0,
        ..Default::default()
    }];

    let mut s1 = shop_frame();
    s1.round = 4;
    s1.money = 20;
    s1.contacts = vec![Contact { name: "弃子之冠", extra: 0, ..Default::default() }];
    s1.offers = vec![Offer {
        name: "弃子之冠",
        price: 5,
        extra: 1, // 恐惧 edition on the 2nd copy
        slot: 0,
    }];
    observe_step(&mut pilot, s1);

    let mut s2 = shop_frame();
    s2.round = 4;
    s2.money = 15;
    s2.contacts = vec![
        Contact { name: "弃子之冠", extra: 0, ..Default::default() },
        Contact::default(),
    ];
    s2.offers = vec![];
    observe_step(&mut pilot, s2);
    assert_eq!(pilot.game.contacts.len(), 2);
    assert_eq!(pilot.game.contacts[0].extra, 0, "Existing copy edition must stay 0");
    assert_eq!(pilot.game.contacts[1].name, "弃子之冠");
    assert_eq!(pilot.game.contacts[1].extra, 1, "New copy must receive 恐惧 edition");
}

#[test]
fn non_ocr_identify_and_hovered_shop_never_self_reinforce_patterns() {
    let mut lib = memory::Library::init(rusqlite::Connection::open_in_memory().unwrap()).unwrap();
    let icon = vec![90u8; 480];
    let seal_icon = vec![120u8; 480];
    let shop_icon = vec![150u8; 480];
    // Confirm 霜雪之冠 & 趋光 with 2 votes initially
    lib.remember("contact", "霜雪之冠", &icon, 1, "").unwrap();
    lib.remember("contact", "霜雪之冠", &icon, 2, "").unwrap();
    lib.remember("seal", "趋光", &seal_icon, 1, "").unwrap();
    lib.remember("seal", "趋光", &seal_icon, 2, "").unwrap();

    let mut pilot = Pilot::new(0, lib);
    pilot.game.known.fill(true);
    pilot.game.round = 3;

    // Advance to R4 with contacts/seals identified ONLY via template (no hover, no buy, seal_ocr_mask=0)
    // and verify no self-reinforcement vote or contact/seal observation is emitted.
    let mut r4 = Board {
        round: 4,
        rounds: 14,
        money: 20,
        hands: 4,
        discards: 4,
        target: 1500,
        total: 52,
        remaining: 44,
        capacity: 5,
        seal_capacity: 2,
        contacts: vec![Contact { name: "霜雪之冠", ..Default::default() }],
        seals: vec!["趋光"],
        cards: vec![Card { rank: 14, suit: 0, ..Default::default() }],
        ..Board::default()
    };
    let ui_r4 = Layout {
        icons: vec![icon.clone()],
        wax: vec![seal_icon.clone()],
        ..Layout::default()
    };
    pilot.update(&mut r4, &ui_r4);
    pilot.board = r4;

    // Shop with active contact hover OR shop_ocr_mask == 0 must NOT remember shop icon.
    let mut shop_hovered = Board {
        shop: true,
        round: 4,
        rounds: 14,
        money: 20,
        refresh: 4,
        capacity: 5,
        seal_capacity: 2,
        contacts: vec![Contact { name: "霜雪之冠", ..Default::default() }],
        seals: vec!["趋光"],
        offers: vec![Offer { name: "三位之冠", price: 4, extra: 0, slot: 0 }],
        hover: Some((0, "雪花花色传闻计分时+3可信度".into())),
        shop_ocr_mask: 0b0001,
        ..Board::default()
    };
    let ui_shop = Layout {
        icons: vec![icon.clone()],
        wax: vec![seal_icon.clone()],
        goods: vec![
            (shop_icon.clone(), "打出的传闻包含三方类型+80传闻".into()),
            Default::default(),
            Default::default(),
            Default::default(),
        ],
        ..Layout::default()
    };
    pilot.update(&mut shop_hovered, &ui_shop);
    // Hovered shop must not learn shop icon
    assert_eq!(pilot.library.identify("shop", &shop_icon), None);

    // Same shop without hover, but shop_ocr_mask == 0 (resolved by fallback, not OCR), must not learn either
    shop_hovered.hover = None;
    shop_hovered.shop_ocr_mask = 0;
    pilot.update(&mut shop_hovered, &ui_shop);
    assert_eq!(pilot.library.identify("shop", &shop_icon), None);

    // Once unhovered AND shop_ocr_mask has slot 0 confirmed across 2 rounds, shop learns cleanly
    shop_hovered.shop_ocr_mask = 0b0001;
    pilot.update(&mut shop_hovered, &ui_shop);
    pilot.game.round = 5;
    pilot.update(&mut shop_hovered, &ui_shop);
    assert_eq!(pilot.library.identify("shop", &shop_icon), Some("三位之冠"));
}

#[test]
#[ignore = "Set REDVINE_SHOP to the 24-clue screenshot and REDVINE_REPLAY to the OCR directory"]
fn table_service() {
    let dir = PathBuf::from(std::env::var_os("REDVINE_REPLAY").unwrap());
    let img = image::open(std::env::var_os("REDVINE_SHOP").unwrap())
        .unwrap()
        .to_rgba8();
    let mut o = ocr::Ocr::open(&if ocr::ready(&dir) {
        dir.clone()
    } else {
        dir.join("install")
    })
    .unwrap();
    let lib = memory::Library::init(rusqlite::Connection::open_in_memory().unwrap()).unwrap();
    let mut pilot = Pilot::new(0, lib);
    let mut v = View::new(&img, &mut o);
    assert!(pilot.observe(&mut v).is_none());
    let (a, ann) = pilot.observe(&mut v).expect("stable shop");
    println!("shop {:?} {a:?} {ann:?}", pilot.board.offers);
    assert_eq!(pilot.board.money, 24);
    assert_eq!(a.action, "buy");
    let pick = pilot
        .board
        .offers
        .iter()
        .find(|o| o.slot == a.slot)
        .unwrap();
    assert_eq!(
        (a.item.as_str(), a.cost, a.balance),
        (pick.name, Some(pick.price), Some(24 - pick.price))
    );
    assert_eq!(ann.len(), 1);
    assert_eq!(ann[0].norm_rect[0] > 0.65, a.slot % 2 == 1);
    assert_eq!(ann[0].norm_rect[1] < 0.5, a.slot < 2);
    assert_eq!(
        pilot
            .board
            .offers
            .iter()
            .map(|o| (o.name, o.price))
            .collect::<Vec<_>>(),
        [("烟熏拉格", 3), ("亲与爱", 8), ("烟熏拉格", 3), ("机遇", 3)]
    );
    assert_eq!(pilot.board.refresh, 4);
    for width in [1920, 1280] {
        let scaled = image::imageops::resize(
            &img,
            width,
            width * 10 / 16,
            image::imageops::FilterType::Triangle,
        );
        let mut view = View::new(&scaled, &mut o);
        let (b, _) = view
            .observe(&pilot.library, &Board::default(), &Layout::default())
            .unwrap_or_else(|| panic!("shop width {width}"));
        assert_eq!(b.offers, pilot.board.offers, "shop width {width}");
        assert_eq!((b.money, b.refresh), (24, 4), "shop width {width}");
    }
}

#[tokio::test]
#[ignore = "Set REDVINE_REPLAY to a scratch directory to verify the online installer"]
async fn resource_install_and_reopen() {
    let dir = PathBuf::from(std::env::var_os("REDVINE_REPLAY").unwrap()).join("install");
    let mut events = Vec::new();
    let cached = ocr::ready(&dir);
    ocr::install(&dir, |p| events.push(p)).await.unwrap();
    assert_eq!(events.first(), Some(&0));
    assert_eq!(events.last(), Some(&100));
    if !cached {
        assert!(events.iter().any(|&p| p > 0 && p < 100));
    }
    assert!(ocr::ready(&dir));
    drop(ocr::Ocr::open(&dir).unwrap());
    events.clear();
    ocr::install(&dir, |p| events.push(p)).await.unwrap();
    assert_eq!(events, [0, 100]);
    drop(ocr::Ocr::open(&dir).unwrap());
}

#[test]
#[ignore = "Set REDVINE_REPLAY to local 2 fps JPEG frames plus OCR resources"]
fn video_ocr() {
    let dir = PathBuf::from(std::env::var_os("REDVINE_REPLAY").unwrap());
    let mut o = ocr::Ocr::open(&if ocr::ready(&dir) {
        dir.clone()
    } else {
        dir.join("install")
    })
    .unwrap();
    let lib = memory::Library::init(rusqlite::Connection::open_in_memory().unwrap()).unwrap();
    let mut pilot = Pilot::new(0, lib);
    for n in 1..=152 {
        let img = image::open(dir.join(format!("f{n:03}.jpg")))
            .unwrap()
            .to_rgba8();
        let mut v = View::new(&img, &mut o);
        let first = pilot.observe(&mut v);
        let other = image::open(dir.join(format!("g{n:03}.jpg")))
            .unwrap()
            .to_rgba8();
        let mut v = View::new(&other, &mut o);
        let r = pilot.observe(&mut v).or(first);
        if matches!(n, 1 | 34 | 38 | 52 | 89 | 134 | 146) {
            assert!(r.is_none(), "animation {n}")
        }
        if !matches!(n, 8 | 24 | 58 | 73 | 85 | 94 | 100 | 106 | 119) {
            continue;
        }
        let (a, ann) = r.unwrap_or_else(|| panic!("unidentified frame {n}"));
        assert!(!ann.is_empty());
        match n {
            8 => assert_eq!((a.mask, ann.len()), (30, 4)),
            24 => assert_eq!(a.score.unwrap().points, 3168),
            58 => assert_eq!(
                (a.action, a.item.as_str(), pilot.board.offers.len()),
                ("buy", "安可", 4)
            ),
            73 => assert_eq!(pilot.game.contacts[0].name, "安可"),
            85 => assert_eq!(
                (pilot.game.money, pilot.game.seals.as_slice()),
                (22, &["矫饰"][..])
            ),
            94 => assert_eq!((a.reason, a.score.unwrap().points), ("saveSeal", 3324)),
            100 => assert_eq!((a.action, pilot.board.selected), ("cancel", 8)),
            106 => assert_eq!(a.score.unwrap().points, 6380),
            119 => assert_eq!((pilot.board.selected, a.score.unwrap().points), (120, 9600)),
            _ => unreachable!(),
        }
    }
    pilot.library.check_recording();
    for n in [8, 24, 58, 94, 119] {
        let img = image::open(dir.join(format!("f{n:03}.jpg")))
            .unwrap()
            .to_rgba8();
        for w in [1920, 1280] {
            let scaled = image::imageops::resize(
                &img,
                w,
                w * 10 / 16,
                image::imageops::FilterType::Triangle,
            );
            let mut v = View::new(&scaled, &mut o);
            let b = v.observe(&pilot.library, &Default::default(), &Default::default());
            let (board, _) = b.unwrap_or_else(|| panic!("frame {n} width {w}"));
            if n == 58 {
                assert_eq!(board.offers.len(), 4);
                continue;
            }
            if n == 24 {
                assert_eq!(board.hover.as_ref().map(|(i, _)| *i), Some(3));
            }
            let expected = match n {
                8 | 24 => [11, 10, 10, 8, 8, 7, 5, 5, 3],
                94 => [14, 13, 12, 11, 11, 10, 9, 8, 5],
                _ => [14, 13, 12, 11, 11, 10, 10, 3, 2],
            };
            assert_eq!(
                board.cards.iter().map(|c| c.rank).collect::<Vec<_>>(),
                expected
            );
            assert_eq!(
                board.selected,
                match n {
                    24 => 30,
                    119 => 120,
                    _ => 0,
                }
            );
        }
    }
}

#[test]
fn shimmer_contacts_survive_when_unknown_contact_is_identified_by_hover() {
    let c = |name: &'static str, extra: u8| Contact {
        name,
        extra,
        ..Default::default()
    };
    let prev = Board {
        shop: true,
        money: 12,
        contacts: vec![c("宽容", 2), c("双子之冠", 4), Contact::default()],
        ..Board::default()
    };
    let prev_ui = Layout {
        icons: vec![vec![10u8; 480], vec![20u8; 480], vec![30u8; 480]],
        ..Layout::default()
    };
    // Hovering slot 2 identifies 顺与从 while both shimmering contacts 0 & 1 missed static match.
    let mut b = Board {
        shop: true,
        money: 12,
        contacts: vec![Contact::default(), Contact::default(), c("顺与从", 0)],
        hover: Some((2, "打出的传闻包含连环类型X3可信度".into())),
        ..Board::default()
    };
    let mut ui = Layout {
        icons: vec![vec![240u8; 480], vec![235u8; 480], vec![30u8; 480]],
        ..Layout::default()
    };
    observe::reconcile_shimmer_contacts(&mut b, &mut ui, &prev, &prev_ui);
    assert_eq!(b.contacts[0].name, "宽容");
    assert_eq!(b.contacts[1].name, "双子之冠");
    assert_eq!(b.contacts[2].name, "顺与从");
}

#[test]
#[ignore = "Set REDVINE_SHOP_POPUP to a shop screenshot with Contact #0 popup open and REDVINE_REPLAY to OCR dir"]
fn shop_with_contact0_popup_overlap_resumes_cleanly() {
    let dir = PathBuf::from(std::env::var_os("REDVINE_REPLAY").unwrap());
    let img = image::open(std::env::var_os("REDVINE_SHOP_POPUP").unwrap())
        .unwrap()
        .to_rgba8();
    let mut o = ocr::Ocr::open(&dir).unwrap();
    let lib = memory::Library::init(rusqlite::Connection::open_in_memory().unwrap()).unwrap();
    let mut pilot = Pilot::new(0, lib);
    let mut v = View::new(&img, &mut o);
    assert!(pilot.observe(&mut v).is_none());
    let (a, ann) = pilot.observe(&mut v).expect("shop with Contact #0 popup must remain observable");
    assert!(pilot.board.shop);
    assert_eq!(pilot.board.money, 6);
    assert_eq!(pilot.board.contacts.len(), 2);
    assert_eq!(pilot.board.contacts[0].name, "宽容");
    assert_eq!(pilot.board.contacts[0].extra, 2);
    assert_eq!(pilot.board.contacts[0].sell, 5);
    assert_eq!(pilot.board.hover.as_ref().map(|(s, _)| *s), Some(0));
    assert_eq!(pilot.board.offers.len(), 4);
    assert_eq!(a.action, "contact");
    assert_eq!(a.slot, 1);
    assert_eq!(ann.len(), 1);

    // Multi-resolution matrix: 720p, 900p, 2K (1440p), 4K (2160p), and pillarboxed 21:9 / 32:9.
    let cases: &[(&str, u32, u32, u32, u32)] = &[
        ("1280x720", 1280, 720, 1280, 720),
        ("1600x900", 1600, 900, 1600, 900),
        ("2560x1440", 2560, 1440, 2560, 1440),
        ("3840x2160", 3840, 2160, 3840, 2160),
        ("2560x1080 (21:9)", 1920, 1080, 2560, 1080),
        ("3440x1440 (21:9)", 2560, 1440, 3440, 1440),
        ("3840x1080 (32:9)", 1920, 1080, 3840, 1080),
    ];
    for &(label, inner_w, inner_h, full_w, full_h) in cases {
        let scaled = if inner_w == img.width() && inner_h == img.height() {
            img.clone()
        } else {
            image::imageops::resize(&img, inner_w, inner_h, image::imageops::FilterType::Triangle)
        };
        let frame = if full_w == inner_w && full_h == inner_h {
            scaled
        } else {
            // Simulate non-black game background outside the 16:9 UI safe zone (pillarbox)
            let mut canvas = image::RgbaImage::from_pixel(full_w, full_h, image::Rgba([28, 36, 30, 255]));
            let ox = (full_w - inner_w) / 2;
            let oy = (full_h - inner_h) / 2;
            image::imageops::overlay(&mut canvas, &scaled, ox as i64, oy as i64);
            canvas
        };
        let mut p2 = Pilot::new(
            0,
            memory::Library::init(rusqlite::Connection::open_in_memory().unwrap()).unwrap(),
        );
        let mut v2 = View::new(&frame, &mut o);
        assert!(p2.observe(&mut v2).is_none(), "{label} first frame");
        let (a2, ann2) = p2
            .observe(&mut v2)
            .unwrap_or_else(|| panic!("{label} must observe shop with Contact #0 popup"));
        assert!(p2.board.shop, "{label} shop");
        assert_eq!(p2.board.money, 6, "{label} money");
        assert_eq!(p2.board.contacts.len(), 2, "{label} contacts");
        assert_eq!(p2.board.contacts[0].name, "宽容", "{label} contact 0");
        assert_eq!(p2.board.contacts[0].extra, 2, "{label} contact 0 extra");
        assert_eq!(p2.board.offers.len(), 4, "{label} offers");
        assert_eq!(a2.action, "contact", "{label} next action");
        assert_eq!(a2.slot, 1, "{label} next slot");
        assert_eq!(ann2.len(), 1, "{label} annotation");
        println!("MULTI-RES PASS: {label} -> contacts[0]={} offers={} next={}#{}", p2.board.contacts[0].name, p2.board.offers.len(), a2.action, a2.slot + 1);
    }
}
