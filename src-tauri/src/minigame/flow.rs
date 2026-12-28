//! One order spans several pages. Once the top order shows completion or departure
//! evidence (gold flash, completion teacup, fade-out, or rising second card) and
//! Step 1 is clean, execution can pipeline directly onto the confirmed Row-2 order
//! and track its promotion up into Row 1 across the transition animation.
use super::coffee::{CoffeeFrameAnalysis, CoffeeItem, CoffeePage, CustomerOrder, RecognizedSlot};
use super::input_exec::StopReason;
use super::queue::{Queue, Ticket};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Action {
    Wait,
    Select(CoffeeItem),
    Deselect(CoffeeItem),
    Next,
    Heat,
    Froth,
}

#[derive(Default, PartialEq, Eq)]
enum Phase {
    #[default]
    Reading,
    Choosing(CoffeePage),
    Turning,
    Delivery,
}

#[derive(Default, Clone, Debug)]
enum Anchor {
    /// Active order (`current`) is settled in Row 1 (`q.first`).
    #[default]
    Top,
    /// Active order (`current`) started early from Row 2..4 while one or more completed
    /// orders above it are still playing their gold-flash / teacup / brush-away animations.
    Promoting {
        departing: Ticket,
        /// Queue rank where `current` is currently tracked (2 = Row 2, 3 = Row 3, 4 = Row 4).
        active_row: u8,
        saw_top_clear: bool,
        saw_rising: bool,
        second_vacated: bool,
        second_missing_frames: u8,
        landed_frames: u8,
        unexpected_top_frames: u8,
        started_ms: u64,
        /// Delivery tracking when `current` finishes Step 2 BEFORE landing at Row 1,
        /// enabling back-to-back chained pipelining across Rows 2 -> 3 -> 4 -> ...
        delivery_left_step2: bool,
        delivery_own_done: bool,
        delivery_second_vacated: bool,
        delivery_second_missing: u8,
    },
}

struct Candidate {
    page: CoffeePage,
    ticket: Ticket,
    first_ms: u64,
    frames: u32,
    reset_frames: u8,
}

struct SecondCandidate {
    ticket: Ticket,
    first_ms: u64,
    frames: u32,
}

struct PageStreak {
    page: CoffeePage,
    first_ms: u64,
    frames: u32,
}

struct Pending {
    item: CoffeeItem,
    sent_ms: u64,
    patience: u8,
    live_frames: u8,
    retried: bool,
    deselect: bool,
}

struct StrayCandidate {
    item: CoffeeItem,
    first_ms: u64,
    frames: u32,
}

struct NextPending {
    from_page: CoffeePage,
    sent_ms: u64,
    live_frames: u8,
    retried: bool,
}

#[derive(Default)]
pub(super) struct CoffeeFlow {
    phase: Phase,
    anchor: Anchor,
    current: Option<Ticket>,
    second: Option<Ticket>,
    second_cand: Option<SecondCandidate>,
    second_seen_ms: u64,
    candidate: Option<Candidate>,
    page_streak: Option<PageStreak>,
    pending: Option<Pending>,
    stray: Option<StrayCandidate>,
    stray_cleared: Vec<CoffeeItem>,
    next_pending: Option<NextPending>,
    orders_completed: u32,
    order_counted: bool,
    retries_total: u32,
    progress_ms: u64,
    retried: bool,
    heated: bool,
    frothed: bool,
    failed: bool,
    saw_any_failure: bool,
    feedback: bool,
    failure_frames: u8,
    rising: Option<[u8; 75]>,
    empty_frames: u8,
    top_gone_frames: u8,
    saw_departure: bool,
    active_row_cy: Option<f32>,
}

/// Returns the first active queued customer below Row 1 (Row 2 -> Row 3 -> Row 4),
/// together with its vertical center and 1-based row rank (`2`, `3`, or `4`).
fn first_queued_below_top(q: &Queue) -> Option<(&Ticket, Option<f32>, u8)> {
    if let Some(ref t) = q.second {
        return Some((t, q.second_row_cy, 2));
    }
    if let Some(ref t) = q.third {
        return Some((t, q.third_row_cy, 3));
    }
    if let Some(ref t) = q.fourth {
        return Some((t, q.fourth_row_cy, 4));
    }
    None
}

/// Searches Rows 2..4 for a live card matching `target`, returning `(ticket, row_cy, rank)`.
fn find_ticket_below_top<'a>(q: &'a Queue, target: &Ticket) -> Option<(&'a Ticket, Option<f32>, u8)> {
    if let Some(ref t) = q.second {
        if t.matches(target) {
            return Some((t, q.second_row_cy, 2));
        }
    }
    if let Some(ref t) = q.third {
        if t.matches(target) {
            return Some((t, q.third_row_cy, 3));
        }
    }
    if let Some(ref t) = q.fourth {
        if t.matches(target) {
            return Some((t, q.fourth_row_cy, 4));
        }
    }
    None
}

impl CoffeeFlow {
    pub fn awaiting_delivery(&self) -> bool {
        self.phase == Phase::Delivery
    }

    pub fn is_promoting(&self) -> bool {
        matches!(self.anchor, Anchor::Promoting { .. })
    }

    pub fn is_choosing(&self, page: CoffeePage) -> bool {
        self.phase == Phase::Choosing(page)
    }

    /// True whenever the left customer queue may be playing a completion flash,
    /// teacup banner, brush-away fade, or Row-2-to-Row-1 slide-up animation.
    pub fn watch_transition(&self) -> bool {
        self.awaiting_delivery() || self.is_promoting()
    }

    pub fn break_streak(&mut self) {
        self.candidate = None;
        self.page_streak = None;
        self.empty_frames = 0;
        self.top_gone_frames = 0;
        self.failure_frames = 0;
    }

    pub fn meter_finished(&mut self, now: u64) {
        self.progress_ms = now;
        self.next_pending = None;
        self.break_streak();
        // Step 3 Heat / Step 4 Froth lasts well beyond the ~1.4s Row-1 brush-away +
        // Row-2 slide-up animation. If we entered the meter while still Promoting,
        // `current` has already moved to Row 1 by the time the meter completes.
        if let Anchor::Promoting { started_ms, .. } = self.anchor {
            if now.saturating_sub(started_ms) >= 1400 {
                self.anchor = Anchor::Top;
            }
        }
    }

    pub fn retrying(&self) -> bool {
        self.retried && matches!(self.phase, Phase::Choosing(_))
    }

    pub fn orders_completed(&self) -> u32 {
        self.orders_completed
    }

    pub fn retries_total(&self) -> u32 {
        self.retries_total
    }

    pub fn waiting_label(&self) -> &'static str {
        match self.phase {
            Phase::Delivery if self.failed => "正在确认原订单是否可以重做",
            Phase::Delivery => "等待交付结果与下一位客人",
            Phase::Turning => "等待配料页",
            _ if self.pending.is_some() => "正在确认选中结果",
            _ if self.retried => "重新核对配方，重做一次",
            _ => "正在核对客人需求",
        }
    }

    /// Synchronizes overlay targets and highlighted customer slots with the active
    /// pipelined Row-2 order while Row 1 is brushing away or Row 2 is sliding up.
    pub fn apply_active_overlay(&self, a: &mut CoffeeFrameAnalysis) {
        if !self.is_promoting() || !matches!(a.page, CoffeePage::Step1 | CoffeePage::Step2) {
            return;
        }
        let Some(current) = &self.current else {
            return;
        };
        a.page_targets = current.items_for_page(a.page);
        if let Some(row_cy) = self.active_row_cy {
            a.order = CustomerOrder {
                slots: current
                    .items
                    .iter()
                    .enumerate()
                    .map(|(slot_index, &item)| RecognizedSlot {
                        slot_index,
                        item,
                        score: 1.0,
                        margin: 1.0,
                    })
                    .collect(),
                complete: true,
                visible_slots: current.items.len(),
                row_cy,
            };
        } else {
            // Mid-slide: omit left card boxes briefly while keeping right-panel click targets visible.
            a.order.slots.clear();
            a.order.complete = true;
        }
    }

    fn stable(&mut self, page: CoffeePage, first: &Ticket, now: u64, handoff: bool) -> bool {
        let reset = self.current.as_ref().is_some_and(|old| {
            first.patience > old.patience.saturating_add(5)
        });
        if let Some(c) = &mut self.candidate {
            if c.page == page && c.ticket.matches(first) {
                c.frames += 1;
                c.reset_frames = if reset { c.reset_frames.saturating_add(1) } else { 0 };
                return if handoff {
                    c.frames >= 3 && now - c.first_ms >= 125
                } else {
                    c.frames >= 2 && now - c.first_ms >= 25
                };
            }
        }
        self.candidate = Some(Candidate {
            page,
            ticket: first.clone(),
            first_ms: now,
            frames: 1,
            reset_frames: reset as u8,
        });
        false
    }

    fn page_ready(&mut self, page: CoffeePage, now: u64, min_frames: u32, min_ms: u64) -> bool {
        if let Some(s) = &mut self.page_streak {
            if s.page == page {
                s.frames += 1;
                return s.frames >= min_frames && now.saturating_sub(s.first_ms) >= min_ms;
            }
        }
        self.page_streak = Some(PageStreak {
            page,
            first_ms: now,
            frames: 1,
        });
        false
    }

    fn track_second(&mut self, now: u64, sec: Option<&Ticket>) {
        let Some(sec) = sec else {
            self.second_cand = None;
            return;
        };
        if let Some(confirmed) = &mut self.second {
            if confirmed.matches(sec) {
                confirmed.patience = sec.patience;
                self.second_seen_ms = now;
            }
        }
        if let Some(c) = &mut self.second_cand {
            if c.ticket.matches(sec) {
                c.frames += 1;
                c.ticket.patience = sec.patience;
                if c.frames >= 2 && now.saturating_sub(c.first_ms) >= 20 {
                    self.second = Some(sec.clone());
                    self.second_seen_ms = now;
                }
                return;
            }
        }
        self.second_cand = Some(SecondCandidate {
            ticket: sec.clone(),
            first_ms: now,
            frames: 1,
        });
    }

    fn mark_current_order_completed(&mut self) {
        if self.current.is_some() && !self.order_counted {
            self.orders_completed = self.orders_completed.saturating_add(1);
            self.order_counted = true;
        }
    }

    fn begin(&mut self, page: CoffeePage, first: Ticket, retry: bool, now: u64) {
        if retry {
            self.retries_total = self.retries_total.saturating_add(1);
        } else if self.current.is_some() && !self.order_counted {
            self.orders_completed = self.orders_completed.saturating_add(1);
        }
        self.order_counted = false;
        self.current = Some(first);
        self.anchor = Anchor::Top;
        self.phase = Phase::Choosing(page);
        self.pending = None;
        self.stray = None;
        self.stray_cleared.clear();
        self.next_pending = None;
        self.second = None;
        self.second_cand = None;
        self.second_seen_ms = 0;
        self.page_streak = None;
        self.retried = retry;
        self.failed = false;
        self.saw_any_failure = false;
        self.feedback = false;
        self.failure_frames = 0;
        self.rising = None;
        self.heated = false;
        self.frothed = false;
        self.saw_departure = false;
        self.empty_frames = 0;
        self.top_gone_frames = 0;
        self.active_row_cy = None;
        self.progress_ms = now;
    }

    #[allow(clippy::too_many_arguments)]
    fn begin_promoting(
        &mut self,
        next: Ticket,
        active_row: u8,
        saw_top_clear: bool,
        saw_rising: bool,
        second_vacated: bool,
        row_cy: Option<f32>,
        now: u64,
    ) {
        let departing = self.current.take().unwrap();
        if !self.order_counted {
            self.orders_completed = self.orders_completed.saturating_add(1);
        }
        self.order_counted = false;
        self.current = Some(next);
        self.anchor = Anchor::Promoting {
            departing,
            active_row: active_row.clamp(2, 4),
            saw_top_clear,
            saw_rising,
            second_vacated,
            second_missing_frames: u8::from(second_vacated),
            landed_frames: 0,
            unexpected_top_frames: 0,
            started_ms: now,
            delivery_left_step2: false,
            delivery_own_done: false,
            delivery_second_vacated: false,
            delivery_second_missing: 0,
        };
        self.phase = Phase::Choosing(CoffeePage::Step1);
        self.pending = None;
        self.stray = None;
        self.stray_cleared.clear();
        self.next_pending = None;
        self.second = None;
        self.second_cand = None;
        self.second_seen_ms = 0;
        self.candidate = None;
        self.page_streak = None;
        self.retried = false;
        self.failed = false;
        self.saw_any_failure = false;
        self.feedback = false;
        self.failure_frames = 0;
        self.rising = None;
        self.heated = false;
        self.frothed = false;
        self.saw_departure = false;
        self.empty_frames = 0;
        self.top_gone_frames = 0;
        self.active_row_cy = row_cy;
        self.progress_ms = now;
    }

    fn reset_delivery_evidence(&mut self) {
        self.feedback = false;
        self.failed = false;
        self.saw_any_failure = false;
        self.failure_frames = 0;
        self.rising = None;
        self.empty_frames = 0;
        self.top_gone_frames = 0;
        self.saw_departure = false;
        if let Anchor::Promoting {
            delivery_left_step2,
            delivery_own_done,
            delivery_second_vacated,
            delivery_second_missing,
            ..
        } = &mut self.anchor
        {
            *delivery_left_step2 = false;
            *delivery_own_done = false;
            *delivery_second_vacated = false;
            *delivery_second_missing = 0;
            self.second = None;
            self.second_cand = None;
            self.second_seen_ms = 0;
        }
    }

    fn maybe_retry_dropped_next(
        &mut self,
        now: u64,
        a: &CoffeeFrameAnalysis,
        q: &Queue,
    ) -> Option<Action> {
        let np = self.next_pending.as_mut()?;
        // Any page transition or delivery evidence proves the Next click took effect.
        let left_origin = a.page != np.from_page
            || q.failed
            || (np.from_page == CoffeePage::Step2
                && (q.feedback || q.second_feedback || q.third_feedback));
        if left_origin {
            self.next_pending = None;
            return None;
        }
        if q.live_frame {
            np.live_frames = np.live_frames.saturating_add(1);
        }
        if np.retried || !a.next_enabled || a.selection_unclear {
            return None;
        }
        let targets = self.current.as_ref()?.items_for_page(np.from_page);
        let selection_complete = targets.iter().all(|it| a.selected_targets.contains(it))
            && a.selected_targets.iter().all(|it| targets.contains(it));
        if !selection_complete {
            return None;
        }
        if now.saturating_sub(np.sent_ms) >= 480 && np.live_frames >= 4 {
            np.retried = true;
            np.sent_ms = now;
            np.live_frames = 0;
            self.progress_ms = now;
            return Some(Action::Next);
        }
        None
    }

    fn step_active_page(
        &mut self,
        now: u64,
        a: &CoffeeFrameAnalysis,
        patience: u8,
        live_frame: bool,
    ) -> Result<Action, StopReason> {
        use CoffeePage::*;
        if self.phase != Phase::Choosing(a.page)
            || !matches!(a.page, Step1 | Step2)
            || a.selection_unclear
        {
            return Ok(Action::Wait);
        }
        if !self.is_promoting() && !a.order.complete {
            return Ok(Action::Wait);
        }
        let targets = self.current.as_ref().unwrap().items_for_page(a.page);
        if let Some(pending) = &mut self.pending {
            if !pending.deselect && a.selected_targets.iter().any(|item| !targets.contains(item)) {
                return Ok(Action::Wait);
            }
            if live_frame {
                pending.live_frames = pending.live_frames.saturating_add(1);
            }
            let confirmed = if pending.deselect {
                !a.selected_targets.contains(&pending.item)
            } else {
                a.selected_targets.contains(&pending.item)
            };
            if confirmed {
                self.pending = None;
                self.stray = None;
                self.progress_ms = now;
            } else if pending.retried {
                if now.saturating_sub(pending.sent_ms) < 600 {
                    return Ok(Action::Wait);
                }
                return Err(StopReason::SelectionUnconfirmed);
            } else if now.saturating_sub(pending.sent_ms) >= 340 && pending.live_frames >= 3 {
                // Confirmed live rendering (scene/timer moving) with zero checkbox response:
                // the game dropped the click during UI animation; retry cleanly without stalling.
                pending.retried = true;
                pending.sent_ms = now;
                pending.live_frames = 0;
                return Ok(if pending.deselect {
                    Action::Deselect(pending.item)
                } else {
                    Action::Select(pending.item)
                });
            } else if now.saturating_sub(pending.sent_ms) < 600 {
                return Ok(Action::Wait);
            } else if patience >= pending.patience {
                // GDI can return fresh captures of a frozen game. A wall-clock
                // timeout alone is not permission to toggle a checkbox again.
                return Ok(Action::Wait);
            } else {
                pending.retried = true;
                pending.sent_ms = now;
                pending.live_frames = 0;
                return Ok(if pending.deselect {
                    Action::Deselect(pending.item)
                } else {
                    Action::Select(pending.item)
                });
            }
        }
        if let Some(&wrong) = a.selected_targets.iter().find(|item| !targets.contains(item)) {
            // Auto-deselect a persistent user pre-click mistake after confirming stability (>=3 frames & 350ms),
            // while never reacting to single-frame animation/recognition glitches.
            if !self.stray_cleared.contains(&wrong) {
                let ready = match &mut self.stray {
                    Some(s) if s.item == wrong => {
                        s.frames += 1;
                        s.frames >= 3 && now.saturating_sub(s.first_ms) >= 350
                    }
                    _ => {
                        self.stray = Some(StrayCandidate {
                            item: wrong,
                            first_ms: now,
                            frames: 1,
                        });
                        false
                    }
                };
                if ready {
                    self.stray = None;
                    self.stray_cleared.push(wrong);
                    self.pending = Some(Pending {
                        item: wrong,
                        sent_ms: now,
                        patience,
                        live_frames: 0,
                        retried: false,
                        deselect: true,
                    });
                    return Ok(Action::Deselect(wrong));
                }
            }
            return Ok(Action::Wait);
        }
        self.stray = None;
        if let Some(&item) = targets.iter().find(|it| !a.selected_targets.contains(it)) {
            self.pending = Some(Pending {
                item,
                sent_ms: now,
                patience,
                live_frames: 0,
                retried: false,
                deselect: false,
            });
            return Ok(Action::Select(item));
        }
        if !a.next_enabled {
            return Ok(Action::Wait);
        }
        if a.page == Step1 {
            self.phase = Phase::Turning;
        } else {
            self.phase = Phase::Delivery;
            self.reset_delivery_evidence();
        }
        self.next_pending = Some(NextPending {
            from_page: a.page,
            sent_ms: now,
            live_frames: 0,
            retried: false,
        });
        self.progress_ms = now;
        self.break_streak();
        Ok(Action::Next)
    }

    fn observe_promoting(
        &mut self,
        now: u64,
        a: &CoffeeFrameAnalysis,
        q: Queue,
    ) -> Result<Action, StopReason> {
        use CoffeePage::*;

        if q.failed {
            self.failure_frames = self.failure_frames.saturating_add(1);
            if self.failure_frames >= 2 {
                return Err(StopReason::HandoffUnclear);
            }
            return Ok(Action::Wait);
        }
        self.failure_frames = 0;

        let in_delivery = self.phase == Phase::Delivery;
        let mut promoted_to_top = false;
        let mut switch_to_unexpected: Option<Ticket> = None;
        let chain_left_step2;
        let chain_own_done;
        let mut cur_still_queued_below = false;
        {
            let current = self.current.as_mut().unwrap();
            let Anchor::Promoting {
                departing,
                active_row,
                saw_top_clear,
                saw_rising,
                second_vacated,
                second_missing_frames,
                landed_frames,
                unexpected_top_frames,
                delivery_left_step2,
                delivery_own_done,
                delivery_second_vacated,
                delivery_second_missing,
                ..
            } = &mut self.anchor
            else {
                unreachable!()
            };

            if q.first.is_none()
                || q.feedback
                || q.empty
                || q.top_departing
                || q.second_feedback
                || q.third_feedback
            {
                *saw_top_clear = true;
            }
            if let Some(ref face) = q.rising {
                *saw_top_clear = true;
                if !in_delivery && current.matches_face(face) {
                    *saw_rising = true;
                    *second_vacated = true;
                }
            }

            if in_delivery {
                // Direct completion flash/teacup on `current`'s own tracked row proves
                // `current` completed immediately — even on the final Step2 frame before Unknown!
                if (*active_row == 2 && q.second_feedback)
                    || (*active_row == 3 && q.third_feedback)
                {
                    *delivery_own_done = true;
                    *delivery_second_vacated = true;
                }
                if a.page != Step2 {
                    *delivery_left_step2 = true;
                }
                if *delivery_left_step2 {
                    if let Some((live_cur, _, rank)) = find_ticket_below_top(&q, current) {
                        let patience_jumped = live_cur.patience > current.patience.saturating_add(5);
                        if patience_jumped
                            && q.first.is_none()
                            && (q.feedback || q.second_feedback || q.third_feedback)
                        {
                            *delivery_own_done = true;
                            *delivery_second_vacated = true;
                        } else {
                            cur_still_queued_below = true;
                            if !*delivery_own_done {
                                *active_row = rank;
                                current.patience = live_cur.patience;
                                *delivery_second_missing = 0;
                            }
                        }
                    } else if let Some((_, _, rank)) = first_queued_below_top(&q) {
                        // A different active ticket now occupies `current`'s row or higher,
                        // or `current` vanished into a completion flash/teacup above it.
                        *delivery_second_vacated = true;
                        *delivery_second_missing = delivery_second_missing.saturating_add(1);
                        let upper_completing = q.first.is_none()
                            && (q.feedback
                                || q.second_feedback
                                || q.third_feedback
                                || q.top_departing);
                        if upper_completing && (rank <= *active_row || q.second_feedback || q.third_feedback) {
                            *delivery_own_done = true;
                        }
                    } else if a.page != Unknown {
                        *delivery_second_missing = delivery_second_missing.saturating_add(1);
                        if *delivery_second_missing >= 2 {
                            *delivery_second_vacated = true;
                        }
                    }
                    if *delivery_second_vacated
                        && q.first.is_none()
                        && (q.feedback || q.second_feedback || q.third_feedback || q.empty)
                    {
                        *delivery_own_done = true;
                    }
                }
                self.active_row_cy = None;
            } else if let Some((live_cur, cy, rank)) = find_ticket_below_top(&q, current) {
                *active_row = rank;
                current.patience = live_cur.patience;
                *second_missing_frames = 0;
                self.active_row_cy = cy;
            } else if let Some((_, _, rank)) = first_queued_below_top(&q) {
                if rank <= *active_row {
                    *second_vacated = true;
                }
                *second_missing_frames = second_missing_frames.saturating_add(1);
                self.active_row_cy = None;
            } else if a.page != Unknown {
                *second_missing_frames = second_missing_frames.saturating_add(1);
                if *second_missing_frames >= 2 {
                    *second_vacated = true;
                }
                self.active_row_cy = None;
            }

            if let Some(ref first) = q.first {
                let matches_current = first.matches(current);
                let matches_departing = first.matches(departing);
                if matches_current && !(in_delivery && *delivery_own_done) {
                    let is_twin = departing.matches(current);
                    let twin_proven = !is_twin
                        || *saw_top_clear
                        || *saw_rising
                        || *second_vacated
                        || first.patience > departing.patience.saturating_add(5);
                    if twin_proven {
                        *landed_frames = landed_frames.saturating_add(1);
                        *unexpected_top_frames = 0;
                        let ready_frames = if *saw_rising || *second_vacated { 1 } else { 2 };
                        if *landed_frames >= ready_frames {
                            // Never overwrite `current.patience` during delivery, so a twin
                            // landing at Row 1 preserves its patience-reset proof.
                            if !in_delivery {
                                current.patience = first.patience;
                            }
                            self.active_row_cy = Some(a.order.row_cy);
                            promoted_to_top = true;
                        }
                    } else {
                        *landed_frames = 0;
                    }
                } else if matches_departing && !*saw_top_clear && !in_delivery {
                    // Only ignore the departing Row-1 card before it has cleared.
                    // Once Row 1 cleared or `current` entered Delivery, a card matching
                    // `departing` is a NEW customer (twin of the old Row 1), never the old one.
                    *landed_frames = 0;
                    *unexpected_top_frames = 0;
                } else {
                    *landed_frames = 0;
                    *unexpected_top_frames = unexpected_top_frames.saturating_add(1);
                    let needed = if in_delivery && (*delivery_left_step2 || *delivery_own_done) {
                        2
                    } else {
                        3
                    };
                    if *unexpected_top_frames >= needed {
                        switch_to_unexpected = Some(first.clone());
                    }
                }
            } else {
                *landed_frames = 0;
                *unexpected_top_frames = 0;
            }

            chain_left_step2 = *delivery_left_step2;
            chain_own_done = *delivery_own_done;
        }

        if let Some(unexpected) = switch_to_unexpected {
            if self.phase == Phase::Choosing(Step1)
                && a.page == Step1
                && a.selected_targets.is_empty()
                && self.pending.is_none()
            {
                let patience = unexpected.patience;
                self.current = None;
                self.begin(Step1, unexpected, false, now);
                self.active_row_cy = Some(a.order.row_cy);
                return self.step_active_page(now, a, patience, q.live_frame);
            } else if self.phase == Phase::Delivery
                && a.page == Step1
                && a.selected_targets.is_empty()
                && !a.selection_unclear
            {
                let patience = unexpected.patience;
                self.begin(Step1, unexpected, false, now);
                self.active_row_cy = Some(a.order.row_cy);
                return self.step_active_page(now, a, patience, q.live_frame);
            }
            return Err(StopReason::HandoffUnclear);
        }

        if promoted_to_top {
            self.anchor = Anchor::Top;
            self.track_second(now, q.second.as_ref());
            if self.phase == Phase::Delivery && a.page == Step1 {
                return Ok(Action::Wait);
            }
        }

        if let Some(retry_next) = self.maybe_retry_dropped_next(now, a, &q) {
            return Ok(retry_next);
        }

        let special = matches!(a.page, Step3Heat | Step4Qte);
        if special {
            if !self.awaiting_delivery() && self.phase != Phase::Choosing(a.page) {
                return Ok(Action::Wait);
            }
            if !self.page_ready(a.page, now, 2, 20) {
                return Ok(Action::Wait);
            }
            let current = self.current.as_ref().unwrap();
            let action = match a.page {
                Step3Heat if !self.heated && !self.frothed => {
                    self.heated = true;
                    Action::Heat
                }
                Step4Qte if !self.frothed && (current.has_snow_topping() || current.has_milk_base()) => {
                    self.frothed = true;
                    Action::Froth
                }
                _ => return Ok(Action::Wait),
            };
            self.phase = Phase::Delivery;
            self.next_pending = None;
            self.progress_ms = now;
            self.break_streak();
            return Ok(action);
        }

        if self.phase == Phase::Turning && a.page == Step2 {
            if a.selection_unclear || !self.page_ready(Step2, now, 2, 25) {
                return Ok(Action::Wait);
            }
            self.phase = Phase::Choosing(Step2);
            self.stray = None;
            self.stray_cleared.clear();
            self.next_pending = None;
            self.progress_ms = now;
            self.page_streak = None;
        }

        if self.phase == Phase::Delivery {
            if chain_own_done && !self.failed && !self.saw_any_failure {
                self.mark_current_order_completed();
            }
            if chain_left_step2 {
                if chain_own_done {
                    self.feedback |= q.feedback || q.second_feedback || q.third_feedback;
                    if let Some(portrait) = q.rising {
                        self.rising = Some(portrait);
                    }
                }
                if a.page == Step1 && q.first.is_none() {
                    let live_next = first_queued_below_top(&q);
                    if let Some((next_cand, _, _)) = live_next {
                        if !cur_still_queued_below || chain_own_done {
                            self.track_second(now, Some(next_cand));
                        }
                    }
                    let step1_clean =
                        a.selected_targets.is_empty() && !a.selection_unclear && !a.next_enabled;
                    let ready = step1_clean && self.page_ready(Step1, now, 2, 25);
                    if !step1_clean {
                        self.page_streak = None;
                    }
                    if ready && chain_own_done && !self.failed && !self.saw_any_failure {
                        let live_match = self.second.as_ref().and_then(|sec| {
                            live_next
                                .filter(|(live, _, _)| live.matches(sec))
                                .map(|(_, cy, rank)| (cy, rank))
                        });
                        // If a live active card is visibly confirmed below the completing
                        // cards (Row 2, Row 3, or Row 4), start it immediately even while
                        // upper rows are still flashing gold or showing teacups!
                        // Memory fallback (no live card visible) remains blocked while Row 2/3 flashes.
                        let memory_fallback = live_match.is_none()
                            && !q.second_feedback
                            && !q.third_feedback
                            && self.second.as_ref().is_some_and(|sec| {
                                self.rising.as_ref().is_some_and(|face| sec.matches_face(face))
                                    || (q.first.is_none()
                                        && live_next.is_none()
                                        && now.saturating_sub(self.second_seen_ms) <= 1500)
                            });
                        if live_match.is_some() || memory_fallback {
                            let next = self.second.take().unwrap();
                            let saw_rising =
                                self.rising.as_ref().is_some_and(|face| next.matches_face(face));
                            let (row_cy, active_row, second_vacated) = match live_match {
                                Some((cy, rank)) => (cy, rank, false),
                                None => (None, 2, true),
                            };
                            let saw_top_clear =
                                q.first.is_none() || self.feedback || self.saw_departure;
                            let patience = next.patience;
                            self.begin_promoting(
                                next,
                                active_row,
                                saw_top_clear,
                                saw_rising,
                                second_vacated,
                                row_cy,
                                now,
                            );
                            return self.step_active_page(now, a, patience, q.live_frame);
                        }
                    }
                } else {
                    self.page_streak = None;
                }
            }
            return Ok(Action::Wait);
        }

        let patience = self.current.as_ref().unwrap().patience;
        self.step_active_page(now, a, patience, q.live_frame)
    }

    /// Called once per fresh capture. An action is consumed synchronously by the worker;
    /// a failed send always terminates the session rather than advancing the state again.
    pub fn observe(&mut self, now: u64, a: &CoffeeFrameAnalysis, q: Queue) -> Result<Action, StopReason> {
        use CoffeePage::*;
        let elapsed = now.saturating_sub(self.progress_ms);
        match self.phase {
            Phase::Reading if elapsed >= 6000 => return Err(StopReason::OrderUnclear),
            Phase::Turning | Phase::Choosing(_) if elapsed >= 5000 => {
                return Err(StopReason::SelectionUnconfirmed);
            }
            Phase::Delivery if elapsed >= 12000 => return Err(StopReason::HandoffUnclear),
            _ => {}
        }

        if self.is_promoting() {
            return self.observe_promoting(now, a, q);
        }

        if let Some(retry_next) = self.maybe_retry_dropped_next(now, a, &q) {
            return Ok(retry_next);
        }

        if self.awaiting_delivery() {
            self.feedback |= q.feedback;
            if let Some(portrait) = q.rising {
                self.rising = Some(portrait);
            }
            // A notice belongs to this delivery only. Wait for it to clear before
            // authorizing any input and never retry from a single ambiguous frame.
            if q.failed {
                self.saw_any_failure = true;
                self.failure_frames = self.failure_frames.saturating_add(1);
                self.failed |= self.failure_frames >= 2;
                if self.failed && self.retried && !self.feedback {
                    return Err(StopReason::RetryFailed);
                }
                self.candidate = None;
                self.page_streak = None;
                return Ok(Action::Wait);
            }
            self.failure_frames = 0;

            if a.page == Step1 && q.empty {
                self.empty_frames = self.empty_frames.saturating_add(1);
                self.saw_departure |= self.empty_frames >= 3;
            } else {
                self.empty_frames = 0;
            }

            if (self.feedback || self.saw_departure) && !self.failed && !self.saw_any_failure {
                self.mark_current_order_completed();
            }

            if a.page == Step1 && q.first.is_none() {
                self.top_gone_frames = self.top_gone_frames.saturating_add(1);
            } else {
                self.top_gone_frames = 0;
            }

            let old = self.current.as_ref().unwrap();
            let head_still_old_or_gone = q.first.as_ref().is_none_or(|f| f.matches(old));
            let live_next = first_queued_below_top(&q);
            if head_still_old_or_gone {
                if let Some((next_cand, _, _)) = live_next {
                    self.track_second(now, Some(next_cand));
                }
            }

            if a.page == Step1 {
                let step1_clean =
                    a.selected_targets.is_empty() && !a.selection_unclear && !a.next_enabled;
                let ready = step1_clean && self.page_ready(Step1, now, 2, 25);
                if !step1_clean {
                    self.page_streak = None;
                }
                let completion_proven = self.feedback
                    || self.rising.is_some()
                    || self.saw_departure
                    || (q.top_departing && self.top_gone_frames >= 2);
                if ready
                    && completion_proven
                    && !self.failed
                    && !self.saw_any_failure
                    && head_still_old_or_gone
                {
                    let live_match = self.second.as_ref().and_then(|sec| {
                        live_next
                            .filter(|(live, _, _)| live.matches(sec))
                            .map(|(_, cy, rank)| (cy, rank))
                    });
                    let memory_fallback = live_match.is_none()
                        && !q.second_feedback
                        && !q.third_feedback
                        && self.second.as_ref().is_some_and(|sec| {
                            self.rising.as_ref().is_some_and(|face| sec.matches_face(face))
                                || (q.first.is_none()
                                    && live_next.is_none()
                                    && now.saturating_sub(self.second_seen_ms) <= 1500)
                        });
                    if live_match.is_some() || memory_fallback {
                        let next = self.second.take().unwrap();
                        let saw_rising =
                            self.rising.as_ref().is_some_and(|face| next.matches_face(face));
                        let (row_cy, active_row, second_vacated) = match live_match {
                            Some((cy, rank)) => (cy, rank, false),
                            None => (None, 2, true),
                        };
                        let saw_top_clear = q.first.is_none() || self.feedback || self.saw_departure;
                        let patience = next.patience;
                        self.begin_promoting(
                            next,
                            active_row,
                            saw_top_clear,
                            saw_rising,
                            second_vacated,
                            row_cy,
                            now,
                        );
                        return self.step_active_page(now, a, patience, q.live_frame);
                    }
                }
            } else if !matches!(a.page, Step3Heat | Step4Qte) {
                self.page_streak = None;
            }
        }

        let special = matches!(a.page, Step3Heat | Step4Qte);
        if special && self.awaiting_delivery() && q.first.is_none() {
            if self.page_ready(a.page, now, 2, 20) {
                let current = self.current.as_ref().unwrap();
                let action = match a.page {
                    Step3Heat if !self.heated && !self.frothed => {
                        self.heated = true;
                        Action::Heat
                    }
                    Step4Qte
                        if !self.frothed && (current.has_snow_topping() || current.has_milk_base()) =>
                    {
                        self.frothed = true;
                        Action::Froth
                    }
                    _ => return Ok(Action::Wait),
                };
                self.phase = Phase::Delivery;
                self.next_pending = None;
                self.progress_ms = now;
                self.break_streak();
                return Ok(action);
            }
            return Ok(Action::Wait);
        }
        let Some(first) = q.first else {
            self.candidate = None;
            return Ok(Action::Wait);
        };
        let patience = first.patience;
        let handoff = self.awaiting_delivery() && a.page == Step1;
        if !self.stable(a.page, &first, now, handoff) {
            return Ok(Action::Wait);
        }

        if handoff {
            // Seeing a stable old card is not evidence of a new customer.
            let old = self.current.as_ref().unwrap();
            let moved_up = self.second.as_ref().is_some_and(|second| second.matches(&first));
            let tracked = self.rising.as_ref().is_some_and(|face| first.matches_face(face));
            let reset = self.candidate.as_ref().is_some_and(|c| c.reset_frames >= 3);
            let different_face = !old.same_face(&first);
            let recipe_changed = old.items != first.items;
            let meter_proven = (self.heated || self.frothed) && !self.failed && !self.saw_any_failure;
            let changed = (tracked && (moved_up || self.second.is_none()))
                || (different_face && recipe_changed)
                || (self.feedback && self.saw_departure)
                || ((different_face || recipe_changed)
                    && (moved_up || reset || self.saw_departure || self.feedback || meter_proven))
                || (reset && (moved_up || self.saw_departure || self.feedback));
            if elapsed < 240 || !a.selected_targets.is_empty() || a.selection_unclear {
                return Ok(Action::Wait);
            }
            if changed {
                self.begin(Step1, first, false, now);
            } else if self.failed
                && !self.feedback
                && !different_face
                && !reset
                && !self.saw_departure
                && !a.next_enabled
            {
                self.begin(Step1, first, true, now);
            } else {
                return Ok(Action::Wait);
            }
        } else if self.phase == Phase::Reading {
            self.begin(a.page, first, false, now);
        } else {
            let current = self.current.as_mut().unwrap();
            if !current.matches(&first) {
                return Ok(Action::Wait);
            }
            if self.phase != Phase::Delivery || special {
                current.patience = first.patience;
            }
        }
        if (self.phase != Phase::Delivery || special) && q.second.is_some() {
            self.track_second(now, q.second.as_ref());
        }

        if special {
            if !self.awaiting_delivery() && self.phase != Phase::Choosing(a.page) {
                return Ok(Action::Wait);
            }
            let current = self.current.as_ref().unwrap();
            let action = match a.page {
                Step3Heat if !self.heated && !self.frothed => {
                    self.heated = true;
                    Action::Heat
                }
                Step4Qte if !self.frothed && (current.has_snow_topping() || current.has_milk_base()) => {
                    self.frothed = true;
                    Action::Froth
                }
                _ => return Ok(Action::Wait),
            };
            self.phase = Phase::Delivery;
            self.next_pending = None;
            self.progress_ms = now;
            self.break_streak();
            return Ok(action);
        }
        if self.phase == Phase::Turning && a.page == Step2 {
            self.phase = Phase::Choosing(Step2);
            self.stray = None;
            self.stray_cleared.clear();
            self.next_pending = None;
            self.progress_ms = now;
        }
        self.step_active_page(now, a, patience, q.live_frame)
    }
}
