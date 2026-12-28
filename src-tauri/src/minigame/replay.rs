//! Feed timestamped observations through the production decision logic, not the desktop.
use super::coffee::{CoffeeFrameAnalysis, CoffeeItem, CoffeePage, CustomerOrder, RecognizedSlot};
use super::flow::{Action, CoffeeFlow};
use super::input_exec::StopReason;
use super::queue::{Queue, Ticket};
use CoffeeItem::*;
use CoffeePage::*;

fn ticket(face: u8, items: &[CoffeeItem]) -> Ticket {
    Ticket { portrait: [face; 75], items: items.to_vec(), patience: 62 }
}

fn order_a() -> Ticket {
    ticket(60, &[BeanWine, CupSmall])
}

fn order_b() -> Ticket {
    ticket(150, &[BeanWoody, BaseHotWater])
}

fn frame(page: CoffeePage, order: &Ticket, selected: &[CoffeeItem]) -> CoffeeFrameAnalysis {
    let order = CustomerOrder {
        slots: order.items.iter().enumerate().map(|(slot_index, &item)| RecognizedSlot {
            slot_index, item, score: 0.9, margin: 0.3,
        }).collect(),
        complete: true,
        visible_slots: order.items.len(),
        row_cy: super::coffee::CUSTOMER_ROW1_CY,
    };
    CoffeeFrameAnalysis {
        page,
        page_targets: order.items_for_page(page),
        order,
        selected_targets: selected.to_vec(),
        selection_unclear: false,
        next_enabled: page == Step2 || !selected.is_empty(),
        qte_telemetry: None,
        summary: String::new(),
    }
}

fn see(first: &Ticket) -> Queue {
    Queue { first: Some(first.clone()), ..Queue::default() }
}

fn queued(first: &Ticket, second: &Ticket) -> Queue {
    Queue { second: Some(second.clone()), ..see(first) }
}

fn submitted(order: &Ticket, next: Option<&Ticket>) -> CoffeeFlow {
    let mut flow = CoffeeFlow::default();
    let selection = order.items.iter().copied().filter(|i| i.page() == Step2).collect::<Vec<_>>();
    let a = frame(Step2, order, &selection);
    let q = || Queue { second: next.cloned(), ..see(order) };
    assert_eq!(flow.observe(0, &a, q()), Ok(Action::Wait));
    assert_eq!(flow.observe(70, &a, q()), Ok(Action::Next));
    flow
}

#[test]
#[ignore = "Set COFFEE_SECOND_ORDER_FRAME to the original fruity + milk screenshot"]
fn second_order_after_delivery_and_after_restart() {
    use super::coffee::CoffeeMatcher;
    use super::UiCanvasRect;
    use crate::screen_capture::ScreenRect;

    let path = std::env::var_os("COFFEE_SECOND_ORDER_FRAME").expect("missing 4K order frame");
    let original = image::open(path).unwrap().to_rgba8();
    assert_eq!(original.dimensions(), (3840, 2160));
    for w in [3840, 2560, 1920, 1280] {
        let h = w * 9 / 16;
        let canvas = UiCanvasRect::from_client_rect(ScreenRect { x: 0, y: 0, w, h });
        let resized;
        let img = if w == original.width() {
            &original
        } else {
            resized = image::imageops::resize(&original, w, h, image::imageops::FilterType::Triangle);
            &resized
        };
        let mut matcher = CoffeeMatcher::new();
        let a = matcher.analyze_full_frame(img, &canvas);
        let inspect = |waiting| Queue::read(img, &canvas, &matcher, &a, waiting);
        assert_eq!(a.page, Step1);
        assert_eq!(a.page_targets, [BeanFruity]);
        assert_eq!(a.order.items_for_page(Step2), [BaseMilk]);
        let first = inspect(false).first.expect("must recognize the lower first row on restart");
        assert!(inspect(true).first.is_some_and(|t| t.matches(&first)));
        for mut flow in [submitted(&order_a(), None), CoffeeFlow::default()] {
            let mut actions = vec![];
            for t in [400, 480, 560, 640] {
                let q = inspect(flow.awaiting_delivery());
                let action = flow.observe(t, &a, q).unwrap();
                if action != Action::Wait { actions.push(action); }
            }
            assert_eq!(actions, [Action::Select(BeanFruity)], "width={w}");
            let selected = frame(Step1, &first, &[BeanFruity]);
            assert_eq!(flow.observe(720, &selected, see(&first)), Ok(Action::Next));
            let milk = frame(Step2, &first, &[]);
            assert_eq!(flow.observe(800, &milk, see(&first)), Ok(Action::Wait));
            assert_eq!(flow.observe(880, &milk, see(&first)), Ok(Action::Select(BaseMilk)));
        }
        eprintln!("{w}x{h}: handoff and restart both selected fruity beans, no cup, then milk");
    }
}

#[test]
fn stale_top_does_not_click_new_tail_or_repeat_the_previous_order() {
    let old = order_a();
    let next = order_b();
    let mut flow = submitted(&old, Some(&next));
    let mut inputs = Vec::new();
    for t in (150..3000).step_by(75) {
        let (page, who) = match t {
            150..=450 => (Step2, &old),
            525 | 1200 | 1650 => (Unknown, &old),
            1875 => (Step1, &next), // one spurious frame mid-transition
            0..=2400 => (Step1, &old),
            _ => (Step1, &next),
        };
        let q = if page == Unknown { Queue::default() } else { queued(who, &next) };
        let action = flow.observe(t, &frame(page, who, &[]), q).unwrap();
        if action != Action::Wait { inputs.push((t, action)); }
    }
    assert_eq!(inputs, [(2625, Action::Select(BeanWoody))]);
}

#[test]
fn two_identical_tickets_need_actual_movement_or_a_new_timer() {
    let old = order_a();
    let page = frame(Step1, &old, &[]);
    for via_timer in [false, true] {
        let mut flow = submitted(&old, Some(&old));
        for t in (200..1400).step_by(100) {
            assert_eq!(flow.observe(t, &page, queued(&old, &old)), Ok(Action::Wait));
        }
        let mut next = old.clone();
        if via_timer {
            next.patience = 78;
            assert_eq!(flow.observe(1500, &page, see(&next)), Ok(Action::Wait));
            assert_eq!(flow.observe(1570, &page, see(&next)), Ok(Action::Wait));
            assert_eq!(flow.observe(1640, &page, see(&next)), Ok(Action::Select(BeanWine)));
        } else {
            // Once Row 2 actually starts rising, pipelining begins immediately while sliding up.
            let moving = Queue { rising: Some(old.portrait), ..Queue::default() };
            assert_eq!(flow.observe(1420, &page, moving), Ok(Action::Select(BeanWine)));
            assert!(flow.is_promoting());
            // Settling at Row 1 promotes seamlessly to Anchor::Top without double-clicking.
            let sel = frame(Step1, &next, &[BeanWine]);
            assert_eq!(flow.observe(1500, &sel, see(&next)), Ok(Action::Select(CupSmall)));
            assert!(!flow.is_promoting());
        }
    }
}

#[test]
fn blank_frames_are_not_a_handoff_and_never_reset_the_deadline() {
    let old = order_a();
    let mut flow = submitted(&old, None);
    let a = frame(Step1, &old, &[]);
    for t in (150..12000).step_by(75) {
        let q = if t < 900 || t % 750 == 0 {
            Queue { empty: true, ..Queue::default() }
        } else { see(&old) };
        assert_eq!(flow.observe(t, &a, q), Ok(Action::Wait));
    }
    assert_eq!(flow.observe(12070, &a, see(&old)), Err(StopReason::HandoffUnclear));
}

#[test]
fn one_customer_can_leave_then_be_replaced_with_no_second_row() {
    let old = order_a();
    let new = ticket(60, &[BeanFruity]);
    let mut flow = submitted(&old, None);
    for t in [200, 300, 400] {
        assert_eq!(flow.observe(t, &frame(Step1, &old, &[]),
            Queue { empty: true, ..Queue::default() }), Ok(Action::Wait));
    }
    for t in [900, 975, 1050] {
        let expected = if t == 1050 { Action::Select(BeanFruity) } else { Action::Wait };
        assert_eq!(flow.observe(t, &frame(Step1, &new, &[]), see(&new)), Ok(expected));
    }
}

#[test]
fn slow_choices_no_extras_and_delayed_page_changes() {
    let old = order_a();
    let mut flow = CoffeeFlow::default();
    let mut inputs = Vec::new();
    for t in (0..2150).step_by(75) {
        let (page, selected): (_, &[CoffeeItem]) = match t {
            0..=450 => (Step1, &[]),
            451..=750 => (Step1, &[BeanWine]),
            751..=1425 => (Step1, &[BeanWine, CupSmall]),
            _ => (Step2, &[]),
        };
        let mut a = frame(page, &old, selected);
        if t <= 900 { a.next_enabled = false; }
        let action = flow.observe(t, &a, see(&old)).unwrap();
        if action != Action::Wait { inputs.push((t,action)); }
    }
    assert_eq!(inputs, [(75, Action::Select(BeanWine)), (525, Action::Select(CupSmall)),
        (975, Action::Next), (1575, Action::Next)]);
}

#[test]
fn no_repeat_if_wrong_choice_incomplete_ticket_or_unconfirmed_checkbox() {
    let old = order_b();
    let mut flow = CoffeeFlow::default();
    let a = frame(Step2, &old, &[]);
    assert_eq!(flow.observe(0, &a, see(&old)), Ok(Action::Wait));
    assert_eq!(flow.observe(60, &a, see(&old)), Ok(Action::Select(BaseHotWater)));
    for (i, selected) in [vec![BaseMilk], vec![BaseHotWater, BaseIce], vec![]].into_iter().enumerate() {
        let mut bad = frame(Step2, &old, &selected);
        bad.selection_unclear = i == 2;
        assert_eq!(flow.observe(600 + i as u64 * 100, &bad, see(&old)), Ok(Action::Wait));
    }
    assert_eq!(flow.observe(900, &a, Queue::default()), Ok(Action::Wait));
    assert_eq!(flow.observe(960, &a, see(&old)), Ok(Action::Wait));
    assert_eq!(flow.observe(1040, &a, see(&old)), Ok(Action::Wait));
    let mut live = old.clone();
    live.patience -= 1;
    assert_eq!(flow.observe(1090, &a, see(&live)), Ok(Action::Select(BaseHotWater)));
    assert_eq!(flow.observe(1700, &a, see(&old)), Err(StopReason::SelectionUnconfirmed));
}

#[test]
fn optional_meters_do_not_reopen_the_ticket() {
    for (heat,froth) in [(false,false),(false,true),(true,false),(true,true)] {
        let mut order = order_a();
        if froth { order.items.push(ToppingSnow); }
        let mut flow = submitted(&order, Some(&order_b()));
        let mut t = 100;
        for (active,page,action) in [(heat,Step3Heat,Action::Heat), (froth,Step4Qte,Action::Froth)] {
            if active {
                let a = frame(page, &order, &[]);
                assert_eq!(flow.observe(t, &a, see(&order)), Ok(Action::Wait));
                assert_eq!(flow.observe(t+75, &a, see(&order)), Ok(action));
                flow.meter_finished(t+1025);
                assert_eq!(flow.observe(t+1100, &a, see(&order)), Ok(Action::Wait));
                assert_eq!(flow.observe(t+1200, &a, see(&order)), Ok(Action::Wait));
                t += 1300;
            }
        }
        for dt in [150,250,350,450] {
            assert_eq!(flow.observe(t+dt, &frame(Step1,&order,&[]), see(&order)), Ok(Action::Wait));
        }
        for dt in [525,600,675] {
            let expected = if dt == 675 { Action::Select(BeanWoody) } else { Action::Wait };
            assert_eq!(flow.observe(t+dt, &frame(Step1,&order_b(),&[]), see(&order_b())), Ok(expected));
        }
    }
}

fn failure(flow: &mut CoffeeFlow, start: u64, order: &Ticket) -> Result<Action, StopReason> {
    for dt in [0, 75, 150, 225] {
        assert_eq!(flow.observe(start+dt, &frame(Unknown,order,&[]),
            Queue { failed: true, ..Queue::default() }), Ok(Action::Wait));
    }
    let a = frame(Step1,order,&[]);
    for dt in [300,375] {
        assert_eq!(flow.observe(start+dt,&a,see(order)), Ok(Action::Wait));
    }
    flow.observe(start+450,&a,see(order))
}

#[test]
fn real_failure_re_reads_recipe_and_allows_exactly_one_retry() {
    let mut flow = submitted(&order_a(), None);
    let corrected = ticket(60, &[BeanWine]);
    assert_eq!(failure(&mut flow, 300, &corrected), Ok(Action::Select(BeanWine)));
    let a = frame(Step1,&corrected,&[BeanWine]);
    assert_eq!(flow.observe(850, &a, see(&corrected)), Ok(Action::Next));
    let b = frame(Step2,&corrected,&[]);
    assert_eq!(flow.observe(950, &b, see(&corrected)), Ok(Action::Wait));
    assert_eq!(flow.observe(1025, &b, see(&corrected)), Ok(Action::Next));
    let failed = || Queue { failed: true, ..Queue::default() };
    let a = frame(Unknown, &corrected, &[]);
    assert_eq!(flow.observe(1450, &a, failed()), Ok(Action::Wait));
    assert_eq!(flow.observe(1525, &a, failed()), Err(StopReason::RetryFailed));
}

#[test]
fn a_flash_blocks_retry_but_only_fresh_evidence_opens_the_next_ticket() {
    let mut order = order_a();
    let mut flow = submitted(&order, None);
    let feedback = Queue { feedback: true, ..Queue::default() };
    assert_eq!(flow.observe(200, &frame(Unknown, &order, &[]), feedback), Ok(Action::Wait));
    assert_eq!(failure(&mut flow, 300, &order), Ok(Action::Wait));
    order.patience += 14;
    let page = frame(Step1, &order, &[]);
    assert_eq!(flow.observe(850, &page, see(&order)), Ok(Action::Wait));
    assert_eq!(flow.observe(950, &page, see(&order)), Ok(Action::Wait));
    assert_eq!(flow.observe(1050, &page, see(&order)), Ok(Action::Select(BeanWine)));
}

#[test]
fn failed_previous_but_changed_head_is_a_new_ticket() {
    let mut flow = submitted(&order_a(), Some(&order_b()));
    assert_eq!(failure(&mut flow, 250, &order_b()), Ok(Action::Select(BeanWoody)));
    assert_eq!(flow.waiting_label(), "正在确认选中结果");
}

#[test]
fn a_single_bad_frame_or_timer_spike_cannot_replay_the_old_ticket() {
    let old=order_a();
    let mut flow=submitted(&old,None);
    for t in (100..2600).step_by(80) {
        let mut same=old.clone();
        if t == 1300 { same.patience=80; }
        let q=Queue { failed: t == 900, ..see(&same) };
        assert_eq!(flow.observe(t,&frame(Step1,&old,&[]),q),Ok(Action::Wait));
    }
}

#[test]
fn late_second_customer_can_share_a_recipe_but_cannot_authorize_the_old_one() {
    let old = order_a();
    let next = ticket(145, &old.items);
    let mut flow = submitted(&old, None);
    for t in [300, 400, 500, 600] {
        assert_eq!(flow.observe(t, &frame(Step1, &old, &[]), queued(&old, &next)), Ok(Action::Wait));
    }
    for t in [700, 780, 860] {
        let expected = if t == 860 { Action::Select(BeanWine) } else { Action::Wait };
        assert_eq!(flow.observe(t, &frame(Step1, &next, &[]), see(&next)), Ok(expected));
    }
}

#[test]
fn no_input_on_stale_selections_or_an_unknown_order() {
    let order = order_b();
    let mut flow = CoffeeFlow::default();
    let a = frame(Step2, &order, &[]);
    assert_eq!(flow.observe(0, &a, see(&order)), Ok(Action::Wait));
    assert_eq!(flow.observe(80, &a, see(&order)), Ok(Action::Select(BaseHotWater)));
    for t in (160..5000).step_by(80) {
        assert_eq!(flow.observe(t, &a, see(&order)), Ok(Action::Wait));
    }
    assert_eq!(flow.observe(5100, &a, see(&order)), Err(StopReason::SelectionUnconfirmed));
    let mut flow = CoffeeFlow::default();
    for ms in (0..6000).step_by(80) {
        assert_eq!(flow.observe(ms, &a, Queue::default()), Ok(Action::Wait));
    }
    assert_eq!(flow.observe(6000, &a, Queue::default()), Err(StopReason::OrderUnclear));
}

#[test]
fn inconsistent_customer_or_unexpected_meters_never_continue_a_cup() {
    let old = order_a();
    let next = order_b();
    let mut flow = submitted(&old, Some(&next));
    for t in [300, 400, 500, 600] {
        assert_eq!(flow.observe(t, &frame(Step3Heat, &next, &[]), see(&next)), Ok(Action::Wait));
    }
    for t in [700, 800, 900] {
        assert_eq!(flow.observe(t, &frame(Step4Qte, &old, &[]), see(&old)), Ok(Action::Wait));
    }
}

fn empty_order_frame(page: CoffeePage, selected: &[CoffeeItem], next_enabled: bool) -> CoffeeFrameAnalysis {
    CoffeeFrameAnalysis {
        page,
        order: CustomerOrder::default(),
        page_targets: Vec::new(),
        selected_targets: selected.to_vec(),
        selection_unclear: false,
        next_enabled,
        qte_telemetry: None,
        summary: String::new(),
    }
}

#[test]
fn pipelines_second_row_during_flash_and_teacup_through_slide_to_top() {
    // Matches the real game turnover: same portrait face on C1 and C2, C3 queued behind.
    let c1 = ticket(80, &[BeanFruity, CupMedium]);
    let c2 = ticket(80, &[BeanWine, CupLarge, SyrupHazelnut]);
    let c3 = ticket(160, &[BeanWoody, BaseMilk]);
    let mut flow = submitted(&c1, Some(&c2));

    // Step 1 opens while Row 1 shows gold flash / "This is delicious!" teacup (first = None, feedback = true).
    let flash_q = || Queue {
        first: None,
        second: Some(c2.clone()),
        second_row_cy: Some(0.4045),
        feedback: true,
        ..Queue::default()
    };
    let s1_empty = empty_order_frame(Step1, &[], false);
    assert_eq!(flow.observe(120, &s1_empty, flash_q()), Ok(Action::Wait));
    assert_eq!(flow.observe(165, &s1_empty, flash_q()), Ok(Action::Select(BeanWine)));
    assert!(flow.is_promoting());

    // Overlay should highlight Row 2 while C2 is still in Row 2.
    let mut ov = s1_empty.clone();
    flow.apply_active_overlay(&mut ov);
    assert_eq!(ov.page_targets, vec![BeanWine, CupLarge]);
    assert_eq!(ov.order.slots.len(), 3);
    assert!((ov.order.row_cy - 0.4045).abs() < 0.001);

    // Still during teacup banner: BeanWine confirmed -> select CupLarge.
    let s1_bean = empty_order_frame(Step1, &[BeanWine], true);
    assert_eq!(flow.observe(240, &s1_bean, flash_q()), Ok(Action::Select(CupLarge)));

    // Row 1 fades out and C2 slides up mid-air (`rising`, neither Row 1 nor Row 2 populated).
    let rising_q = Queue { rising: Some(c2.portrait), ..Queue::default() };
    let s1_both = empty_order_frame(Step1, &[BeanWine, CupLarge], true);
    assert_eq!(flow.observe(320, &s1_both, rising_q), Ok(Action::Next));
    assert!(flow.is_promoting());

    // Mid-slide overlay omits left card boxes while keeping right-panel click targets.
    let mut ov_mid = s1_both.clone();
    flow.apply_active_overlay(&mut ov_mid);
    assert_eq!(ov_mid.page_targets, vec![BeanWine, CupLarge]);
    assert!(ov_mid.order.slots.is_empty() && ov_mid.order.complete);

    // Step 2 opens while still finishing the slide (2 frames to confirm page), then selects SyrupHazelnut.
    let s2_empty = empty_order_frame(Step2, &[], true);
    assert_eq!(flow.observe(420, &s2_empty, Queue { top_departing: true, ..Queue::default() }), Ok(Action::Wait));
    assert_eq!(flow.observe(465, &s2_empty, Queue { top_departing: true, ..Queue::default() }), Ok(Action::Select(SyrupHazelnut)));

    // C2 lands at Row 1 and C3 settles at Row 2 -> seamlessly promotes to Anchor::Top and records C3!
    let landed_q = || Queue {
        first: Some(c2.clone()),
        second: Some(c3.clone()),
        second_row_cy: Some(0.4045),
        ..Queue::default()
    };
    let s2_done = frame(Step2, &c2, &[SyrupHazelnut]);
    assert_eq!(flow.observe(540, &s2_done, landed_q()), Ok(Action::Next));
    assert!(!flow.is_promoting());

    // Enter Step 3 Heat for C2 (C3 is confirmed at Row 2), finish Heat, then immediately pipeline C3!
    let heat_f = frame(Step3Heat, &c2, &[]);
    assert_eq!(flow.observe(650, &heat_f, landed_q()), Ok(Action::Wait));
    assert_eq!(flow.observe(700, &heat_f, landed_q()), Ok(Action::Heat));
    flow.meter_finished(3200);

    let c2_flash = || Queue {
        first: None,
        second: Some(c3.clone()),
        second_row_cy: Some(0.4045),
        feedback: true,
        ..Queue::default()
    };
    assert_eq!(flow.observe(3250, &s1_empty, c2_flash()), Ok(Action::Wait));
    assert_eq!(flow.observe(3295, &s1_empty, c2_flash()), Ok(Action::Select(BeanWoody)));
    assert!(flow.is_promoting());
}

#[test]
fn pipelines_late_arriving_second_row_during_completion_banner() {
    // Matches Turnovers #3 & #4 in real gameplay: Row 2 is empty when C1 finishes,
    // then C2 arrives at Row 2 halfway through C1's "This is delicious!" banner.
    let c1 = order_a();
    let c2 = ticket(120, &[BeanFruity, CupMedium, SyrupVanilla, ToppingSnow]);
    let mut flow = submitted(&c1, None);
    let s1_empty = empty_order_frame(Step1, &[], false);

    // First 300ms: gold flash & teacup banner, Row 2 still empty.
    for t in [120, 170, 220, 270] {
        let q = Queue { feedback: true, ..Queue::default() };
        assert_eq!(flow.observe(t, &s1_empty, q), Ok(Action::Wait));
    }

    // New customer C2 arrives at Row 2 while C1's teacup banner is still on Row 1.
    let q_with_c2 = || Queue {
        second: Some(c2.clone()),
        second_row_cy: Some(0.4045),
        feedback: true,
        ..Queue::default()
    };
    assert_eq!(flow.observe(320, &s1_empty, q_with_c2()), Ok(Action::Wait));
    assert_eq!(flow.observe(365, &s1_empty, q_with_c2()), Ok(Action::Select(BeanFruity)));
    assert!(flow.is_promoting());
}

#[test]
fn pipelined_cup_entering_step3_and_step4_before_slide_completes_still_pipelines_next() {
    // Fast cup enters Step 3 Heat before Row 1 finishes its teacup animation.
    let c1 = order_a();
    let c2 = ticket(130, &[BeanWoody, ToppingSnow]);
    let c3 = ticket(210, &[BeanFruity, BaseIce]);
    let mut flow = submitted(&c1, Some(&c2));

    let s1_empty = empty_order_frame(Step1, &[], false);
    let flash_q = || Queue { second: Some(c2.clone()), feedback: true, ..Queue::default() };
    assert_eq!(flow.observe(120, &s1_empty, flash_q()), Ok(Action::Wait));
    assert_eq!(flow.observe(165, &s1_empty, flash_q()), Ok(Action::Select(BeanWoody)));
    assert_eq!(flow.observe(230, &empty_order_frame(Step1, &[BeanWoody], true), flash_q()), Ok(Action::Next));

    // Step 2: select ToppingSnow and submit while C1's banner is still visible!
    let s2_empty = empty_order_frame(Step2, &[], true);
    assert_eq!(flow.observe(310, &s2_empty, flash_q()), Ok(Action::Wait));
    assert_eq!(flow.observe(355, &s2_empty, flash_q()), Ok(Action::Select(ToppingSnow)));
    assert_eq!(flow.observe(420, &empty_order_frame(Step2, &[ToppingSnow], true), flash_q()), Ok(Action::Next));

    // Step 3 Heat opens while C2 is STILL at Row 2 -> must launch Heat immediately!
    let s3 = empty_order_frame(Step3Heat, &[], false);
    assert_eq!(flow.observe(500, &s3, flash_q()), Ok(Action::Wait));
    assert_eq!(flow.observe(545, &s3, flash_q()), Ok(Action::Heat));
    // During 2.5s of Step 3 Heat, C2 slides up to Row 1 and C3 enters Row 2.
    flow.meter_finished(3050);
    assert!(!flow.is_promoting());

    // Step 4 Froth opens (C2 has ToppingSnow) -> must run Froth!
    let q_c2_c3 = || Queue { first: Some(c2.clone()), second: Some(c3.clone()), ..Queue::default() };
    let s4 = frame(Step4Qte, &c2, &[]);
    assert_eq!(flow.observe(3100, &s4, q_c2_c3()), Ok(Action::Wait));
    assert_eq!(flow.observe(3150, &s4, q_c2_c3()), Ok(Action::Froth));
    flow.meter_finished(6200);

    // C2 flashes gold -> immediately pipelines C3!
    let c2_flash = || Queue { second: Some(c3.clone()), feedback: true, ..Queue::default() };
    assert_eq!(flow.observe(6250, &s1_empty, c2_flash()), Ok(Action::Wait));
    assert_eq!(flow.observe(6295, &s1_empty, c2_flash()), Ok(Action::Select(BeanFruity)));
    assert!(flow.is_promoting());
}

#[test]
fn pipelined_execution_pauses_safely_on_late_failure_or_unexpected_row1_replacement() {
    let c1 = order_a();
    let c2 = order_b();
    let c3 = ticket(220, &[BeanFruity, CupLarge]);

    // Case 1: Single unexpected frame is ignored; 3 consecutive frames pause safely.
    let mut flow = submitted(&c1, Some(&c2));
    let s1_empty = empty_order_frame(Step1, &[], false);
    let flash_q = || Queue { second: Some(c2.clone()), feedback: true, ..Queue::default() };
    assert_eq!(flow.observe(120, &s1_empty, flash_q()), Ok(Action::Wait));
    assert_eq!(flow.observe(165, &s1_empty, flash_q()), Ok(Action::Select(BeanWoody)));
    assert_eq!(flow.observe(220, &s1_empty, see(&c3)), Ok(Action::Wait));
    assert_eq!(flow.observe(260, &s1_empty, see(&c3)), Ok(Action::Wait));
    assert_eq!(flow.observe(300, &s1_empty, see(&c3)), Err(StopReason::HandoffUnclear));

    // Case 2: Two consecutive failure frames during Promoting abort cleanly.
    let mut flow2 = submitted(&c1, Some(&c2));
    assert_eq!(flow2.observe(120, &s1_empty, flash_q()), Ok(Action::Wait));
    assert_eq!(flow2.observe(165, &s1_empty, flash_q()), Ok(Action::Select(BeanWoody)));
    let fail_q = || Queue { failed: true, ..Queue::default() };
    assert_eq!(flow2.observe(220, &s1_empty, fail_q()), Ok(Action::Wait));
    assert_eq!(flow2.observe(260, &s1_empty, fail_q()), Err(StopReason::HandoffUnclear));
}

#[test]
fn real_video_frames_turnover_verification_if_present() {
    let Some(base) = std::env::var_os("SP_TEST_VIDEO_FRAMES_DIR").map(std::path::PathBuf::from) else {
        return;
    };
    use super::coffee::CoffeeMatcher;
    use super::UiCanvasRect;
    use crate::screen_capture::ScreenRect;

    let mut matcher = CoffeeMatcher::new();
    let load = |rel: &str| {
        let img = image::open(base.join(rel)).unwrap().to_rgba8();
        let canvas = UiCanvasRect::from_client_rect(ScreenRect {
            x: 0,
            y: 0,
            w: img.width(),
            h: img.height(),
        });
        (img, canvas)
    };

    // 1. Verify 16:10 (2558x1598) single-frame recognition across key pages from the recording.
    let (img_gold, c) = load("full_peak_gold.png");
    let a_gold = matcher.analyze_full_frame(&img_gold, &c);
    let q_gold = Queue::read(&img_gold, &c, &matcher, &a_gold, true);
    assert_eq!(a_gold.page, Step1, "peak gold frame should detect Step1");
    assert!(q_gold.feedback && !q_gold.failed && q_gold.first.is_none(), "peak gold must set feedback");
    let c2_items: Vec<CoffeeItem> = q_gold.second.as_ref().expect("Row 2 must be readable on peak gold").items.clone();
    assert_eq!(c2_items, vec![BeanWine, CupLarge, SyrupHazelnut]);

    let (img_del, _) = load("full_steady_del.png");
    let a_del = matcher.analyze_full_frame(&img_del, &c);
    let q_del = Queue::read(&img_del, &c, &matcher, &a_del, true);
    assert_eq!(a_del.page, Step1);
    assert!(q_del.feedback && !q_del.failed && q_del.first.is_none(), "teacup banner must set feedback");
    assert_eq!(q_del.second.as_ref().map(|t| &t.items), Some(&c2_items));

    let (img_after, _) = load("full_after.png");
    let a_after = matcher.analyze_full_frame(&img_after, &c);
    let q_after = Queue::read(&img_after, &c, &matcher, &a_after, true);
    assert_eq!(a_after.page, Step1);
    assert!(!q_after.feedback && !q_after.failed);
    assert_eq!(q_after.first.as_ref().map(|t| &t.items), Some(&c2_items));

    let (img_s2, _) = load("full_step2.png");
    let a_s2 = matcher.analyze_full_frame(&img_s2, &c);
    assert_eq!(a_s2.page, Step2);
    assert_eq!(a_s2.page_targets, vec![SyrupHazelnut]);

    let (img_s4, _) = load("full_step4.png");
    let a_s4 = matcher.analyze_full_frame(&img_s4, &c);
    assert_eq!(a_s4.page, Step4Qte);
    assert_eq!(a_s4.order.slots.iter().map(|s| s.item).collect::<Vec<_>>(),
        vec![BeanFruity, CupMedium, SyrupVanilla, ToppingSnow]);

    // 2. Replay the real 22-frame Turnover #2 sequence (100ms per frame, 18.2s..20.3s)!
    // Seed flow at delivery of C1 (`seq_turn2/f_000.png` Row 1 = [BeanFruity, CupMedium], Row 2 = [BeanWine, CupLarge, SyrupHazelnut]).
    let (img_t2_0, c2) = load("seq_turn2/f_000.png");
    let a_t2_0 = matcher.analyze_full_frame(&img_t2_0, &c2);
    let q_t2_0 = Queue::read(&img_t2_0, &c2, &matcher, &a_t2_0, false);
    let c1_real = q_t2_0.first.clone().unwrap_or_else(|| {
        let mut t = ticket(100, &[BeanFruity, CupMedium]);
        if let Some(sec) = &q_t2_0.second { t.portrait = sec.portrait; }
        t
    });
    let mut flow = submitted(&c1_real, q_t2_0.second.as_ref());

    let mut first_select_idx = None;
    let mut second_select_idx = None;
    let mut next_idx = None;
    let mut promoted_top_idx = None;
    let mut saw_promoting = false;
    let mut sim_selected: Vec<CoffeeItem> = Vec::new();
    for i in 0..22 {
        let (img, canvas) = load(&format!("seq_turn2/f_{i:03}.png"));
        let mut a = matcher.analyze_full_frame(&img, &canvas);
        if a.page == Step1 && !sim_selected.is_empty() {
            a.selected_targets = sim_selected.clone();
            a.next_enabled = true;
        }
        let q = Queue::read(&img, &canvas, &matcher, &a, flow.watch_transition());
        let act = flow.observe(200 + i as u64 * 100, &a, q).unwrap();
        match act {
            Action::Select(item) => {
                sim_selected.push(item);
                if first_select_idx.is_none() {
                    first_select_idx = Some((i, item));
                } else if second_select_idx.is_none() {
                    second_select_idx = Some((i, item));
                }
            }
            Action::Next if next_idx.is_none() => next_idx = Some(i),
            _ => {}
        }
        if flow.is_promoting() {
            saw_promoting = true;
        } else if saw_promoting && promoted_top_idx.is_none() {
            promoted_top_idx = Some(i);
        }
    }
    eprintln!(
        "Turnover #2 real frames: first={first_select_idx:?} second={second_select_idx:?} next={next_idx:?} promoted_to_top={promoted_top_idx:?}"
    );
    assert_eq!(first_select_idx.map(|(_, it)| it), Some(BeanWine));
    assert_eq!(second_select_idx.map(|(_, it)| it), Some(CupLarge));
    assert!(first_select_idx.unwrap().0 <= 5, "Must start Row 2 during gold flash / teacup");
    assert!(next_idx.is_some_and(|i| i <= 8), "Must finish Step 1 BEFORE Row 1 even finishes fading out");
    assert!(promoted_top_idx.is_some_and(|i| i >= 15), "Must promote cleanly when Row 2 lands at Row 1");

    // 3. Replay the real 20-frame Turnover #3 sequence (Row 2 arrives late during teacup banner!).
    let mut flow3 = CoffeeFlow::default();
    let q_s2 = Queue::read(&img_s2, &c, &matcher, &a_s2, false);
    let mut a_s2_done = a_s2.clone();
    a_s2_done.selected_targets = vec![SyrupHazelnut];
    assert_eq!(flow3.observe(0, &a_s2_done, q_s2), Ok(Action::Wait));
    let q_s2b = Queue::read(&img_s2, &c, &matcher, &a_s2, false);
    assert_eq!(flow3.observe(60, &a_s2_done, q_s2b), Ok(Action::Next));

    let mut t3_select_idx = None;
    let mut t3_second_idx = None;
    let mut t3_top_idx = None;
    let mut t3_promoting = false;
    let mut t3_selected: Vec<CoffeeItem> = Vec::new();
    for i in 0..20 {
        let (img, canvas) = load(&format!("seq_turn3/f_{i:03}.png"));
        let mut a = matcher.analyze_full_frame(&img, &canvas);
        if a.page == Step1 && !t3_selected.is_empty() {
            a.selected_targets = t3_selected.clone();
            a.next_enabled = true;
        }
        let q = Queue::read(&img, &canvas, &matcher, &a, flow3.watch_transition());
        let act = flow3.observe(200 + i as u64 * 100, &a, q).unwrap();
        if let Action::Select(item) = act {
            t3_selected.push(item);
            if t3_select_idx.is_none() {
                t3_select_idx = Some((i, item));
            } else if t3_second_idx.is_none() {
                t3_second_idx = Some((i, item));
            }
        }
        if flow3.is_promoting() {
            t3_promoting = true;
        } else if t3_promoting && t3_top_idx.is_none() {
            t3_top_idx = Some(i);
        }
    }
    eprintln!(
        "Turnover #3 real frames: first={t3_select_idx:?} second={t3_second_idx:?} promoted_to_top={t3_top_idx:?}"
    );
    assert_eq!(t3_select_idx.map(|(_, it)| it), Some(BeanFruity));
    assert_eq!(t3_second_idx.map(|(_, it)| it), Some(CupMedium));
    assert!(t3_select_idx.unwrap().0 <= 11, "Must start late-arriving Row 2 during teacup banner");
    assert!(t3_top_idx.is_some_and(|i| i > t3_select_idx.unwrap().0), "Must promote cleanly when Row 2 slides to Row 1");
}

#[test]
fn chained_pipelining_handles_fast_delivery_and_twin_of_departing_without_freezing() {
    // Reproduces the exact back-to-back fast turnover where Order 2 finishes BEFORE
    // landing on Row 1, flashes gold on Row 2 (`second_feedback`), and Order 3 shares
    // the exact same face and recipe as Order 1 (`departing`).
    let c1 = ticket(75, &[BeanFruity]);
    let c2 = ticket(140, &[BeanFruity, SyrupCaramel]);
    let c3 = ticket(75, &[BeanFruity]); // identical face & recipe to c1!
    let mut flow = submitted(&c1, Some(&c2));

    let s1_empty = empty_order_frame(Step1, &[], false);
    let flash1 = || Queue { second: Some(c2.clone()), feedback: true, ..Queue::default() };
    assert_eq!(flow.observe(100, &s1_empty, flash1()), Ok(Action::Wait));
    assert_eq!(flow.observe(130, &s1_empty, flash1()), Ok(Action::Select(BeanFruity)));
    assert!(flow.is_promoting());

    assert_eq!(flow.observe(200, &empty_order_frame(Step1, &[BeanFruity], true), flash1()), Ok(Action::Next));

    // Step 2 completes while c1's teacup is STILL on Row 1 (c2 never landed at Row 1!).
    let s2_empty = empty_order_frame(Step2, &[], true);
    assert_eq!(flow.observe(300, &s2_empty, flash1()), Ok(Action::Wait));
    assert_eq!(flow.observe(330, &s2_empty, flash1()), Ok(Action::Select(SyrupCaramel)));
    assert_eq!(flow.observe(400, &empty_order_frame(Step2, &[SyrupCaramel], true), flash1()), Ok(Action::Next));
    assert!(flow.is_promoting() && flow.awaiting_delivery());

    // Page flips (`Unknown`) while c2 flashes gold directly on Row 2 (`second_feedback`).
    let r2_flash = || Queue { second_feedback: true, ..Queue::default() };
    assert_eq!(flow.observe(470, &empty_order_frame(Unknown, &[], false), r2_flash()), Ok(Action::Wait));
    assert_eq!(flow.observe(520, &s1_empty, r2_flash()), Ok(Action::Wait));

    // c2's teacup slides to Row 1 (`feedback = true`) and c3 (twin of c1!) slides to Row 2.
    let c2_teacup_c3_r2 = || Queue {
        second: Some(c3.clone()),
        second_row_cy: Some(0.418),
        feedback: true,
        ..Queue::default()
    };
    assert_eq!(flow.observe(560, &s1_empty, c2_teacup_c3_r2()), Ok(Action::Wait));
    assert_eq!(flow.observe(590, &s1_empty, c2_teacup_c3_r2()), Ok(Action::Select(BeanFruity)));
    assert!(flow.is_promoting());

    // c3 finishes Step 1, rises, and lands on Row 1 seamlessly!
    assert_eq!(
        flow.observe(640, &empty_order_frame(Step1, &[BeanFruity], true), Queue { rising: Some(c3.portrait), ..Queue::default() }),
        Ok(Action::Next)
    );
    assert_eq!(
        flow.observe(700, &frame(Step2, &c3, &[]), see(&c3)),
        Ok(Action::Wait)
    );
    assert!(!flow.is_promoting());
}

#[test]
fn chained_pipelining_handles_twin_of_current_and_fallback_row1_landing() {
    // Case A: Order 3 is an identical twin of Order 2 (same face + recipe).
    // Row 2 gold flash proves Order 2 completed, allowing immediate chaining onto Order 3.
    let c1 = ticket(50, &[BeanWine]);
    let c2 = ticket(120, &[BeanFruity, CupSmall]);
    let c3 = ticket(120, &[BeanFruity, CupSmall]);
    let mut flow = submitted(&c1, Some(&c2));
    let s1_empty = empty_order_frame(Step1, &[], false);
    let flash1 = || Queue { second: Some(c2.clone()), feedback: true, ..Queue::default() };
    assert_eq!(flow.observe(100, &s1_empty, flash1()), Ok(Action::Wait));
    assert_eq!(flow.observe(130, &s1_empty, flash1()), Ok(Action::Select(BeanFruity)));
    assert_eq!(flow.observe(190, &empty_order_frame(Step1, &[BeanFruity], true), flash1()), Ok(Action::Select(CupSmall)));
    assert_eq!(flow.observe(250, &empty_order_frame(Step1, &[BeanFruity, CupSmall], true), flash1()), Ok(Action::Next));
    let s2_empty = empty_order_frame(Step2, &[], true);
    assert_eq!(flow.observe(340, &s2_empty, flash1()), Ok(Action::Wait));
    assert_eq!(flow.observe(370, &s2_empty, flash1()), Ok(Action::Next));
    assert_eq!(flow.observe(440, &empty_order_frame(Unknown, &[], false), Queue { second_feedback: true, ..Queue::default() }), Ok(Action::Wait));
    let c3_r2 = || Queue { second: Some(c3.clone()), feedback: true, ..Queue::default() };
    assert_eq!(flow.observe(490, &s1_empty, c3_r2()), Ok(Action::Wait));
    assert_eq!(flow.observe(520, &s1_empty, c3_r2()), Ok(Action::Select(BeanFruity)));

    // Case B: Order 3 (twin of Order 1) ALREADY landed at Row 1 while Order 2 was in Promoting + Delivery.
    // Must NEVER freeze mistaking Order 3 for dead Order 1 (`departing`)!
    let mut flow_b = submitted(&c1, Some(&c2));
    assert_eq!(flow_b.observe(100, &s1_empty, flash1()), Ok(Action::Wait));
    assert_eq!(flow_b.observe(130, &s1_empty, flash1()), Ok(Action::Select(BeanFruity)));
    assert_eq!(flow_b.observe(190, &empty_order_frame(Step1, &[BeanFruity], true), flash1()), Ok(Action::Select(CupSmall)));
    assert_eq!(flow_b.observe(250, &empty_order_frame(Step1, &[BeanFruity, CupSmall], true), flash1()), Ok(Action::Next));
    assert_eq!(flow_b.observe(340, &s2_empty, flash1()), Ok(Action::Wait));
    assert_eq!(flow_b.observe(370, &s2_empty, flash1()), Ok(Action::Next));
    assert_eq!(flow_b.observe(440, &empty_order_frame(Unknown, &[], false), Queue::default()), Ok(Action::Wait));
    let c3_twin_c1 = ticket(50, &[BeanWine]);
    let s1_c3 = frame(Step1, &c3_twin_c1, &[]);
    assert_eq!(flow_b.observe(500, &s1_c3, see(&c3_twin_c1)), Ok(Action::Wait));
    assert_eq!(flow_b.observe(530, &s1_c3, see(&c3_twin_c1)), Ok(Action::Select(BeanWine)));
    assert!(!flow_b.is_promoting());
}

#[test]
fn row2_gold_flash_never_triggers_premature_pipelining_of_flashing_card() {
    let c1 = order_a();
    let c2 = order_b();
    let mut flow = submitted(&c1, Some(&c2));
    let s1_empty = empty_order_frame(Step1, &[], false);
    // If Row 2 itself is currently flashing gold (`second_feedback = true`), do NOT
    // pipeline the cached `c2` from memory while `q.second` is None.
    let flashing_r2 = Queue { feedback: true, second_feedback: true, ..Queue::default() };
    assert_eq!(flow.observe(100, &s1_empty, flashing_r2), Ok(Action::Wait));
    assert_eq!(flow.observe(140, &s1_empty, Queue { feedback: true, second_feedback: true, ..Queue::default() }), Ok(Action::Wait));
    assert!(!flow.is_promoting());
}

#[test]
fn real_vid2_frames_chained_and_offset_verification_if_present() {
    let Some(base) = std::env::var_os("SP_TEST_VID2_FRAMES_DIR").map(std::path::PathBuf::from) else {
        return;
    };
    use super::coffee::CoffeeMatcher;
    use super::UiCanvasRect;
    use crate::screen_capture::ScreenRect;

    let mut matcher = CoffeeMatcher::new();
    let load = |rel: &str| {
        let img = image::open(base.join(rel)).unwrap().to_rgba8();
        let canvas = UiCanvasRect::from_client_rect(ScreenRect {
            x: 0,
            y: 0,
            w: img.width(),
            h: img.height(),
        });
        (img, canvas)
    };

    // 1. seg1 (0.00s..3.00s): Order 1 [BeanFruity] -> pipelined Order 2 [BeanFruity, SyrupCaramel]
    //    -> chained Order 3 [BeanFruity] (twin of Order 1!) MUST start immediately at f_038 (2.85s)
    //    instead of freezing for 12s!
    let mut flow1 = CoffeeFlow::default();
    let mut order2_start = None;
    let mut order3_start = None;
    let mut saw_r2_flash = false;
    for i in 0..42 {
        let (img, canvas) = load(&format!("seg1/f_{i:03}.png"));
        let a = matcher.analyze_full_frame(&img, &canvas);
        let q = Queue::read(&img, &canvas, &matcher, &a, flow1.watch_transition());
        saw_r2_flash |= q.second_feedback;
        let act = flow1.observe(i as u64 * 75, &a, q).unwrap();
        if i >= 19 && i <= 25 && act == Action::Select(BeanFruity) {
            order2_start = Some(i);
        }
        if i >= 35 && act == Action::Select(BeanFruity) {
            order3_start = Some(i);
            break;
        }
    }
    eprintln!("vid2 seg1: order2_start={order2_start:?} saw_r2_flash={saw_r2_flash} order3_start={order3_start:?}");
    assert_eq!(order2_start, Some(21));
    assert!(saw_r2_flash, "Must detect Row-2 gold flash on seg1 f_034..f_035");
    assert!(
        order3_start.is_some_and(|i| i <= 38),
        "Must chain-pipeline Order 3 (twin of Order 1) immediately (<= f_038), got {order3_start:?}"
    );

    // Verify Row 3 itself is parsed accurately on real stacked frames (seg1/f_035 and seg2/f_028)!
    let (img_r3_s1, c_r3_s1) = load("seg1/f_035.png");
    let a_r3_s1 = matcher.analyze_full_frame(&img_r3_s1, &c_r3_s1);
    let q_r3_s1 = Queue::read(&img_r3_s1, &c_r3_s1, &matcher, &a_r3_s1, true);
    assert!(q_r3_s1.second_feedback && q_r3_s1.first.is_none() && q_r3_s1.second.is_none());
    assert_eq!(
        q_r3_s1.third.as_ref().map(|t| &t.items),
        Some(&vec![BeanFruity]),
        "Row 3 must parse Order 3 [BeanFruity] while Row 2 flashes gold on seg1/f_035"
    );

    let (img_r3_s2, c_r3_s2) = load("seg2/f_028.png");
    let a_r3_s2 = matcher.analyze_full_frame(&img_r3_s2, &c_r3_s2);
    let q_r3_s2 = Queue::read(&img_r3_s2, &c_r3_s2, &matcher, &a_r3_s2, true);
    assert!(q_r3_s2.second_feedback && q_r3_s2.first.is_none() && q_r3_s2.second.is_none());
    assert_eq!(
        q_r3_s2.third.as_ref().map(|t| &t.items),
        Some(&vec![BeanWine, BaseIce]),
        "Row 3 must parse Order E [BeanWine, BaseIce] while Row 2 flashes gold on seg2/f_028"
    );

    // 2. seg2 (16.24s..20.40s): Verify Order D -> chained Order E [BeanWine, BaseIce] (Row 3 -> Row 2)
    //    and Order E -> pipelined Order F [BeanFruity, CupSmall] (y=0.403)!
    let (img_d0, c_d0) = load("seg2/f_000.png");
    let a_d0 = matcher.analyze_full_frame(&img_d0, &c_d0);
    let q_d0 = Queue::read(&img_d0, &c_d0, &matcher, &a_d0, false);
    let mut flow2 = submitted(q_d0.first.as_ref().unwrap(), q_d0.second.as_ref());
    // Replay Order D completion (f_014..f_034) with simulated clicks matching real video timing
    let mut order_e_start = None;
    let mut d_selected = Vec::new();
    let mut d_submitted = false;
    for i in 14..35 {
        let (img, canvas) = load(&format!("seg2/f_{i:03}.png"));
        let mut a = matcher.analyze_full_frame(&img, &canvas);
        if i <= 20 && a.page == Step1 {
            a.selected_targets = d_selected.clone();
            a.next_enabled = !d_selected.is_empty();
        }
        let q = Queue::read(&img, &canvas, &matcher, &a, flow2.watch_transition());
        let act = flow2.observe(100 + (i - 14) as u64 * 80, &a, q).unwrap();
        match act {
            Action::Select(it) if !d_submitted => d_selected.push(it),
            Action::Next if a.page == Step2 => d_submitted = true,
            Action::Select(BeanWine) if d_submitted => {
                order_e_start = Some(i);
                break;
            }
            _ => {}
        }
    }
    eprintln!("vid2 seg2 Order D->E: d_submitted={d_submitted} order_e_start={order_e_start:?}");
    assert!(d_submitted);
    assert!(
        order_e_start.is_some_and(|i| i <= 31),
        "Must chain-pipeline Order E immediately (<= f_031), got {order_e_start:?}"
    );

    // Verify Order E -> Order F [BeanFruity, CupSmall] at y=0.403 (f_054..f_065)
    let (img_e, c_e) = load("seg2/f_054.png");
    let a_e = matcher.analyze_full_frame(&img_e, &c_e);
    let q_e = Queue::read(&img_e, &c_e, &matcher, &a_e, false);
    let mut flow_ef = submitted(q_e.first.as_ref().unwrap(), None);
    let mut order_f_start = None;
    for i in 56..66 {
        let (img, canvas) = load(&format!("seg2/f_{i:03}.png"));
        let a = matcher.analyze_full_frame(&img, &canvas);
        let q = Queue::read(&img, &canvas, &matcher, &a, flow_ef.watch_transition());
        if i >= 59 {
            assert_eq!(
                q.second.as_ref().map(|t| &t.items),
                Some(&vec![BeanFruity, CupSmall]),
                "Order F must parse [BeanFruity, CupSmall] accurately at y=0.403 (f_{i:03})"
            );
        }
        if flow_ef.observe(100 + (i - 56) as u64 * 80, &a, q).unwrap() == Action::Select(BeanFruity) {
            order_f_start = Some(i);
            break;
        }
    }
    eprintln!("vid2 seg2 Order E->F: order_f_start={order_f_start:?}");
    assert_eq!(order_f_start, Some(60), "Must pipeline Order F right at f_060 (20.00s)");

    // 3. seg3 (24.60s..25.60s): Verify Order G -> Order H [BeanWoody, BaseHotWater] at y=0.401
    let (img_g, c_g) = load("seg3/f_001.png");
    let a_g = matcher.analyze_full_frame(&img_g, &c_g);
    let q_g = Queue::read(&img_g, &c_g, &matcher, &a_g, false);
    let mut flow_gh = submitted(q_g.first.as_ref().unwrap(), None);
    let mut order_h_start = None;
    for i in 4..12 {
        let (img, canvas) = load(&format!("seg3/f_{i:03}.png"));
        let a = matcher.analyze_full_frame(&img, &canvas);
        let q = Queue::read(&img, &canvas, &matcher, &a, flow_gh.watch_transition());
        if flow_gh.observe(100 + (i - 4) as u64 * 100, &a, q).unwrap() == Action::Select(BeanWoody) {
            order_h_start = Some(i);
            break;
        }
    }
    eprintln!("vid2 seg3 Order G->H: order_h_start={order_h_start:?}");
    assert_eq!(order_h_start, Some(6), "Must pipeline Order H at y=0.401 right at f_006 (25.10s)");
}

#[test]
fn continuous_twenty_order_burst_with_stacked_row3_and_row4_teacups_never_stalls() {
    // Full 60fps closed-loop simulator of a 20-order ultra-fast burst where each cup
    // completes in ~0.45s while completed teacup banners linger for 1.30s — stacking
    // 2 to 3 teacups above the active order (Rows 2, 3, and 4) plus repeated twins!
    #[derive(Clone)]
    struct Card {
        ticket: Ticket,
        done_at_ms: Option<u64>, // None = active, Some(t) = gold flash 0..160ms, teacup 160..1300ms, gone >=1300ms
    }

    let recipes: Vec<(u8, Vec<CoffeeItem>)> = vec![
        (75, vec![BeanFruity]),
        (140, vec![BeanFruity, SyrupCaramel]),
        (75, vec![BeanFruity]), // twin of #1
        (75, vec![BeanFruity]), // back-to-back identical twin!
        (190, vec![BeanWoody, CupMedium]),
        (120, vec![BeanWine, BaseIce]),
        (120, vec![BeanWine, CupLarge, SyrupVanilla]), // same face, diff recipe
        (210, vec![BeanFruity, CupSmall]),
        (75, vec![BeanWoody, BaseHotWater]),
        (140, vec![BeanWine, CupSmall, SyrupHazelnut]),
    ];

    let mut cards: Vec<Card> = vec![Card {
        ticket: Ticket { portrait: [recipes[0].0; 75], items: recipes[0].1.clone(), patience: 79 },
        done_at_ms: None,
    }];
    let mut next_spawn_idx = 1usize;
    let mut flow = CoffeeFlow::default();
    let mut page = Step1;
    let mut page_flip_until: u64 = 0;
    let mut page_next: CoffeePage = Step1;
    let mut selected: Vec<CoffeeItem> = Vec::new();
    let mut completed_count = 0usize;
    let mut last_completion_ms = 0u64;
    let mut max_gap_ms = 0u64;
    let mut saw_row3_pipeline = false;
    let mut saw_row4_pipeline = false;

    for step in 0..1800u64 {
        let now = step * 20; // 50Hz simulation
        // Evict completed cards whose 1.30s banner lifetime ended
        cards.retain(|c| c.done_at_ms.is_none_or(|t| now < t + 1300));
        // Decay patience smoothly (~1 per 900ms)
        for c in &mut cards {
            if c.done_at_ms.is_none() && step > 0 && step % 45 == 0 {
                c.ticket.patience = c.ticket.patience.saturating_sub(1).max(20);
            }
        }
        if page == Unknown && now >= page_flip_until {
            page = page_next;
            selected.clear();
        }

        // Build realistic Queue view across Rows 1..4
        let mut q = Queue { live_frame: true, ..Queue::default() };
        if page != Unknown {
            for (idx, c) in cards.iter().take(4).enumerate() {
                match c.done_at_ms {
                    None => match idx {
                        0 => q.first = Some(c.ticket.clone()),
                        1 => { q.second = Some(c.ticket.clone()); q.second_row_cy = Some(0.402); }
                        2 => { q.third = Some(c.ticket.clone()); q.third_row_cy = Some(0.548); }
                        3 => { q.fourth = Some(c.ticket.clone()); q.fourth_row_cy = Some(0.695); }
                        _ => {}
                    },
                    Some(_) => match idx {
                        0 => { q.feedback = true; q.top_departing = true; }
                        1 => q.second_feedback = true,
                        2 => q.third_feedback = true,
                        _ => {}
                    },
                }
            }
        } else {
            for (idx, c) in cards.iter().take(3).enumerate() {
                if c.done_at_ms.is_some() {
                    match idx {
                        0 => q.feedback = true,
                        1 => q.second_feedback = true,
                        2 => q.third_feedback = true,
                        _ => {}
                    }
                }
            }
        }

        let a = if let Some(ref f) = q.first {
            frame(page, f, &selected)
        } else {
            empty_order_frame(page, &selected, page == Step2 || !selected.is_empty())
        };

        let act = flow.observe(now, &a, q).unwrap_or_else(|e| {
            panic!("Unexpected stop {e:?} at t={now}ms after {completed_count} orders (cards={})", cards.len());
        });

        match act {
            Action::Select(it) => {
                // Verify we are clicking an item belonging to the first uncompleted order!
                let active_idx = cards.iter().position(|c| c.done_at_ms.is_none()).unwrap();
                if active_idx == 2 { saw_row3_pipeline = true; }
                if active_idx == 3 { saw_row4_pipeline = true; }
                assert!(
                    cards[active_idx].ticket.items.contains(&it),
                    "Clicked wrong item {it:?} for active card #{active_idx} {:?}",
                    cards[active_idx].ticket.items
                );
                if !selected.contains(&it) {
                    selected.push(it);
                }
            }
            Action::Next => {
                if page == Step1 {
                    page = Unknown;
                    page_next = Step2;
                    page_flip_until = now + 120;
                } else if page == Step2 {
                    let active_idx = cards.iter().position(|c| c.done_at_ms.is_none()).unwrap();
                    let expected_s2 = cards[active_idx].ticket.items_for_page(Step2);
                    assert_eq!(selected, expected_s2, "Submitted wrong Step2 items on order #{completed_count}");
                    cards[active_idx].done_at_ms = Some(now);
                    completed_count += 1;
                    if completed_count > 1 {
                        max_gap_ms = max_gap_ms.max(now - last_completion_ms);
                    }
                    last_completion_ms = now;
                    // Game immediately spawns the next customer at the bottom of the queue
                    let (face, ref items) = recipes[next_spawn_idx % recipes.len()];
                    next_spawn_idx += 1;
                    cards.push(Card {
                        ticket: Ticket { portrait: [face; 75], items: items.clone(), patience: 80 },
                        done_at_ms: None,
                    });
                    page = Unknown;
                    page_next = Step1;
                    page_flip_until = now + 120;
                    if completed_count >= 22 {
                        break;
                    }
                }
            }
            Action::Wait => {}
            other => panic!("Unexpected meter action {other:?}"),
        }
    }

    assert_eq!(completed_count, 22, "Must finish all 22 consecutive orders smoothly");
    assert!(saw_row3_pipeline, "Must actively pipeline directly from Row 3 while Rows 1-2 show teacups");
    assert!(saw_row4_pipeline, "Must actively pipeline directly from Row 4 when 3 teacups stack");
    assert!(
        max_gap_ms <= 750,
        "No multi-second stall allowed across 22 continuous orders; worst gap was {max_gap_ms}ms"
    );
}

#[test]
fn dropped_select_and_dropped_next_clicks_recover_quickly_on_live_frames() {
    // 1. Dropped Select on a live game recovers at ~340ms instead of stalling 1.5..3.0s for patience!
    let order = order_b();
    let mut flow = CoffeeFlow::default();
    let a = frame(Step2, &order, &[]);
    let live_q = || Queue { live_frame: true, ..see(&order) };
    assert_eq!(flow.observe(0, &a, live_q()), Ok(Action::Wait));
    assert_eq!(flow.observe(40, &a, live_q()), Ok(Action::Select(BaseHotWater)));
    // Simulate UE5 dropping the click: checkbox never highlights, patience unchanged, game still live.
    let mut retried_at = None;
    for t in (100..500).step_by(40) {
        if flow.observe(t, &a, live_q()).unwrap() == Action::Select(BaseHotWater) {
            retried_at = Some(t);
            break;
        }
    }
    assert!(
        retried_at.is_some_and(|t| t <= 420),
        "Live-frame dropped Select must retry within ~380ms, got {retried_at:?}"
    );

    // 2. Dropped Next on Step 1 recovers at ~480ms instead of hanging 5s!
    let a_s1_done = frame(Step1, &order, &[BeanWoody]);
    let mut flow_n = CoffeeFlow::default();
    assert_eq!(flow_n.observe(0, &a_s1_done, live_q()), Ok(Action::Wait));
    assert_eq!(flow_n.observe(40, &a_s1_done, live_q()), Ok(Action::Next));
    let mut next_retried_at = None;
    for t in (100..700).step_by(60) {
        if flow_n.observe(t, &a_s1_done, live_q()).unwrap() == Action::Next {
            next_retried_at = Some(t);
            break;
        }
    }
    assert!(
        next_retried_at.is_some_and(|t| t <= 580),
        "Live-frame dropped Next must retry within ~540ms, got {next_retried_at:?}"
    );
}

#[test]
fn post_meter_handoff_accepts_same_face_or_same_recipe_without_12s_stall() {
    // After Step 3 Heat finishes, if the next customer already landed at Row 1 while
    // `run_meter` was exiting and shares the same face (different recipe) with nearly
    // identical patience, handoff must proceed immediately instead of waiting 12s!
    let old = Ticket { portrait: [60; 75], items: vec![BeanWoody, BaseHotWater], patience: 77 };
    let next_same_face = Ticket { portrait: [60; 75], items: vec![BeanFruity, CupSmall], patience: 79 };
    let mut flow = submitted(&old, None);
    let s3 = frame(Step3Heat, &old, &[]);
    assert_eq!(flow.observe(100, &s3, see(&old)), Ok(Action::Wait));
    assert_eq!(flow.observe(160, &s3, see(&old)), Ok(Action::Heat));
    flow.meter_finished(1700);

    // Next customer already at Row 1 (feedback/rising missed during meter exit)
    let a_next = frame(Step1, &next_same_face, &[]);
    let mut started = false;
    for t in [1800, 1900, 2000, 2060] {
        if flow.observe(t, &a_next, see(&next_same_face)).unwrap() == Action::Select(BeanFruity) {
            started = true;
            break;
        }
    }
    assert!(started, "Post-meter same-face next customer must start without stalling 12s");

    // Also verify identical twin spawning directly into Row 1 after feedback + empty departure
    // with high patience (80 vs old 78, delta <= 5) starts cleanly instead of stalling 12s.
    let fast_old = Ticket { portrait: [90; 75], items: vec![BeanFruity], patience: 78 };
    let fast_twin = Ticket { portrait: [90; 75], items: vec![BeanFruity], patience: 80 };
    let mut flow2 = submitted(&fast_old, None);
    let s1_empty = empty_order_frame(Step1, &[], false);
    assert_eq!(flow2.observe(100, &s1_empty, Queue { feedback: true, ..Queue::default() }), Ok(Action::Wait));
    for t in [200, 240, 280] {
        assert_eq!(flow2.observe(t, &s1_empty, Queue { empty: true, ..Queue::default() }), Ok(Action::Wait));
    }
    let a_twin = frame(Step1, &fast_twin, &[]);
    let mut twin_started = false;
    for t in [340, 410, 480] {
        if flow2.observe(t, &a_twin, see(&fast_twin)).unwrap() == Action::Select(BeanFruity) {
            twin_started = true;
            break;
        }
    }
    assert!(twin_started, "Identical twin after feedback + empty Row 1 must start immediately");
}

#[test]
fn multi_item_progress_refreshes_timeout_and_occluded_meters_execute_cleanly() {
    let four_item = Ticket {
        portrait: [33; 75],
        items: vec![BeanWine, BaseMilk, SyrupCaramel, ToppingSnow],
        patience: 80,
    };
    let mut flow = CoffeeFlow::default();
    // Enter directly on Step 2 with 3 items to select; each confirmation takes 1.8s (total 5.4s > 5s)
    assert_eq!(flow.observe(0, &frame(Step2, &four_item, &[]), see(&four_item)), Ok(Action::Wait));
    assert_eq!(flow.observe(60, &frame(Step2, &four_item, &[]), see(&four_item)), Ok(Action::Select(BaseMilk)));
    // Confirmed at 1860ms -> must refresh progress_ms so total > 5000ms does NOT trigger SelectionUnconfirmed
    assert_eq!(
        flow.observe(1860, &frame(Step2, &four_item, &[BaseMilk]), see(&four_item)),
        Ok(Action::Select(SyrupCaramel))
    );
    assert_eq!(
        flow.observe(3660, &frame(Step2, &four_item, &[BaseMilk, SyrupCaramel]), see(&four_item)),
        Ok(Action::Select(ToppingSnow))
    );
    let mut all_sel = frame(Step2, &four_item, &[BaseMilk, SyrupCaramel, ToppingSnow]);
    all_sel.next_enabled = true;
    assert_eq!(flow.observe(5460, &all_sel, see(&four_item)), Ok(Action::Next));

    // Step3Heat arrives while top customer portrait is temporarily occluded (q.first == None)
    let heat_f = empty_order_frame(Step3Heat, &[], false);
    assert_eq!(flow.observe(5600, &heat_f, Queue::default()), Ok(Action::Wait));
    assert_eq!(flow.observe(5640, &heat_f, Queue::default()), Ok(Action::Heat));
    flow.meter_finished(6500);

    // Step4Qte arrives while top customer portrait is still occluded -> ToppingSnow order executes Froth
    let froth_f = empty_order_frame(Step4Qte, &[], false);
    assert_eq!(flow.observe(6600, &froth_f, Queue::default()), Ok(Action::Wait));
    assert_eq!(flow.observe(6640, &froth_f, Queue::default()), Ok(Action::Froth));
}

#[test]
fn stray_preselection_auto_deselects_and_milk_base_authorizes_froth() {
    // Milk-only order (no snow topping) must authorize Step4Qte, and a stray pre-selected
    // ingredient (SyrupCaramel) must be safely deselected once stable for >= 350ms & >= 3 frames.
    let milk_order = Ticket {
        portrait: [55; 75],
        items: vec![BeanFruity, BaseMilk],
        patience: 80,
    };
    let mut flow = CoffeeFlow::default();
    assert_eq!(
        flow.observe(0, &frame(Step2, &milk_order, &[SyrupCaramel]), see(&milk_order)),
        Ok(Action::Wait)
    );
    assert_eq!(
        flow.observe(60, &frame(Step2, &milk_order, &[SyrupCaramel]), see(&milk_order)),
        Ok(Action::Wait)
    );
    // Still waiting for stray stability window before deselecting
    assert_eq!(
        flow.observe(220, &frame(Step2, &milk_order, &[SyrupCaramel]), see(&milk_order)),
        Ok(Action::Wait)
    );
    assert_eq!(
        flow.observe(460, &frame(Step2, &milk_order, &[SyrupCaramel]), see(&milk_order)),
        Ok(Action::Deselect(SyrupCaramel))
    );
    // Once stray clears, normal target selection proceeds and reaches Step4Qte
    assert_eq!(
        flow.observe(540, &frame(Step2, &milk_order, &[]), see(&milk_order)),
        Ok(Action::Select(BaseMilk))
    );
    let mut ready = frame(Step2, &milk_order, &[BaseMilk]);
    ready.next_enabled = true;
    assert_eq!(flow.observe(620, &ready, see(&milk_order)), Ok(Action::Next));

    let froth_f = empty_order_frame(Step4Qte, &[], false);
    assert_eq!(flow.observe(700, &froth_f, Queue::default()), Ok(Action::Wait));
    assert_eq!(flow.observe(740, &froth_f, Queue::default()), Ok(Action::Froth));
}

#[test]
fn final_cup_counted_on_delivery_without_double_count_or_failed_inflation() {
    let a = order_a();
    let b = order_b();
    // 1. Final cup (single customer, shift ends after gold flash) must count as 1 completed cup
    let mut flow = submitted(&a, None);
    assert_eq!(flow.orders_completed(), 0);
    let flash = Queue { feedback: true, ..Queue::default() };
    assert_eq!(flow.observe(180, &empty_order_frame(Step1, &[], false), flash), Ok(Action::Wait));
    assert_eq!(flow.orders_completed(), 1, "Gold flash completion must count the final cup immediately");

    // 2. When a second customer DOES arrive afterwards, Cup 1 must NOT be double-counted
    for t in [400, 480, 560] {
        let _ = flow.observe(t, &frame(Step1, &b, &[]), see(&b)).unwrap();
    }
    assert_eq!(flow.orders_completed(), 1, "Advancing to Cup 2 must not double-count Cup 1");

    // 3. A failed cup must NOT increment orders_completed even if feedback/departure occurs later on retry
    let mut fail_flow = submitted(&a, None);
    let fail_q = || Queue { failed: true, ..Queue::default() };
    assert_eq!(fail_flow.observe(150, &frame(Unknown, &a, &[]), fail_q()), Ok(Action::Wait));
    assert_eq!(fail_flow.observe(220, &frame(Unknown, &a, &[]), fail_q()), Ok(Action::Wait));
    assert_eq!(fail_flow.orders_completed(), 0);
}
