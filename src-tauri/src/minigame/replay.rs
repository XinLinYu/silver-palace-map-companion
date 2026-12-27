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
        } else {
            let moving = Queue { rising: Some(old.portrait), ..Queue::default() };
            assert_eq!(flow.observe(1420, &page, moving), Ok(Action::Wait));
        }
        assert_eq!(flow.observe(1500, &page, see(&next)), Ok(Action::Wait));
        assert_eq!(flow.observe(1570, &page, see(&next)), Ok(Action::Wait));
        assert_eq!(flow.observe(1640, &page, see(&next)), Ok(Action::Select(BeanWine)));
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
