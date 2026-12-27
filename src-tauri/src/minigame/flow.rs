//! One order spans several pages. Only an observed handoff or an explicit retry
//! can reopen the first page for input after the ingredients have been submitted.
use super::coffee::{CoffeeFrameAnalysis, CoffeeItem, CoffeePage};
use super::input_exec::StopReason;
use super::queue::{Queue, Ticket};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Action {
    Wait,
    Select(CoffeeItem),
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

struct Candidate {
    page: CoffeePage,
    ticket: Ticket,
    first_ms: u64,
    frames: u32,
    reset_frames: u8,
}

struct Pending {
    item: CoffeeItem,
    sent_ms: u64,
    patience: u8,
    retried: bool,
}

#[derive(Default)]
pub(super) struct CoffeeFlow {
    phase: Phase,
    current: Option<Ticket>,
    second: Option<Ticket>,
    candidate: Option<Candidate>,
    pending: Option<Pending>,
    progress_ms: u64,
    retried: bool,
    heated: bool,
    frothed: bool,
    failed: bool,
    feedback: bool,
    failure_frames: u8,
    rising: Option<[u8; 75]>,
    empty_frames: u8,
    saw_departure: bool,
}

impl CoffeeFlow {
    pub fn awaiting_delivery(&self) -> bool {
        self.phase == Phase::Delivery
    }

    pub fn break_streak(&mut self) {
        self.candidate = None;
        self.empty_frames = 0;
        self.failure_frames = 0;
    }

    pub fn meter_finished(&mut self, now: u64) {
        self.progress_ms = now;
        self.break_streak();
    }

    pub fn retrying(&self) -> bool {
        self.retried && matches!(self.phase, Phase::Choosing(_))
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
                    c.frames >= 2 && now - c.first_ms >= 45
                };
            }
        }
        self.candidate = Some(Candidate {
            page, ticket: first.clone(), first_ms: now, frames: 1, reset_frames: reset as u8,
        });
        false
    }

    fn begin(&mut self, page: CoffeePage, first: Ticket, retry: bool, now: u64) {
        self.current = Some(first);
        self.phase = Phase::Choosing(page);
        self.pending = None;
        self.second = None;
        self.retried = retry;
        self.failed = false;
        self.feedback = false;
        self.failure_frames = 0;
        self.rising = None;
        self.heated = false;
        self.frothed = false;
        self.saw_departure = false;
        self.progress_ms = now;
    }

    /// Called once per fresh capture. An action is consumed synchronously by the worker;
    /// a failed send always terminates the session rather than advancing the state again.
    pub fn observe(&mut self, now: u64, a: &CoffeeFrameAnalysis, q: Queue) -> Result<Action, StopReason> {
        use CoffeePage::*;
        let elapsed = now.saturating_sub(self.progress_ms);
        match self.phase {
            Phase::Reading if elapsed >= 6000 => return Err(StopReason::OrderUnclear),
            Phase::Turning | Phase::Choosing(_) if elapsed >= 5000 => return Err(StopReason::SelectionUnconfirmed),
            Phase::Delivery if elapsed >= 12000 => return Err(StopReason::HandoffUnclear),
            _ => {}
        }
        if self.awaiting_delivery() {
            self.feedback |= q.feedback;
            if let Some(portrait) = q.rising {
                self.rising = Some(portrait);
            }
            // A notice belongs to this delivery only. Wait for it to clear before
            // authorizing any input and never retry from a single ambiguous frame.
            if q.failed {
                self.failure_frames = self.failure_frames.saturating_add(1);
                self.failed |= self.failure_frames >= 2;
                if self.failed && self.retried && !self.feedback {
                    return Err(StopReason::RetryFailed);
                }
                self.candidate = None;
                return Ok(Action::Wait);
            }
            self.failure_frames = 0;
            if a.page == Step1 && q.empty {
                self.empty_frames = self.empty_frames.saturating_add(1);
                self.saw_departure |= self.empty_frames >= 3;
            } else {
                self.empty_frames = 0;
            }
        }
        let Some(first) = q.first else {
            self.candidate = None;
            return Ok(Action::Wait);
        };
        let patience = first.patience;
        let special = matches!(a.page, Step3Heat | Step4Qte);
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
            // The second guest may only have arrived during the serving animation.
            // Remember the row, but do not count its arrival as a handoff.
            if !different_face && !recipe_changed && !reset && !tracked && q.second.is_some() {
                self.second = q.second.clone();
            }
            let changed = (tracked && (moved_up || self.second.is_none()))
                || (different_face && recipe_changed)
                || ((different_face || recipe_changed) && (moved_up || reset || self.saw_departure || self.feedback))
                || (reset && (moved_up || self.saw_departure || self.feedback));
            if elapsed < 240 || !a.selected_targets.is_empty() || a.selection_unclear {
                return Ok(Action::Wait);
            }
            if changed {
                self.begin(Step1, first, false, now);
            } else if self.failed && !self.feedback && !different_face && !reset
                && !self.saw_departure && !a.next_enabled {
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
            self.second = q.second;
        }

        if special {
            if !self.awaiting_delivery() && self.phase != Phase::Choosing(a.page) {
                return Ok(Action::Wait);
            }
            let action = match a.page {
                Step3Heat if !self.heated && !self.frothed => {
                    self.heated = true;
                    Action::Heat
                }
                Step4Qte if !self.frothed && a.order.has_snow_topping() => {
                    self.frothed = true;
                    Action::Froth
                }
                _ => return Ok(Action::Wait),
            };
            self.phase = Phase::Delivery;
            self.progress_ms = now;
            self.break_streak();
            return Ok(action);
        }
        if self.phase == Phase::Turning && a.page == Step2 {
            self.phase = Phase::Choosing(Step2);
            self.progress_ms = now;
        }
        if self.phase != Phase::Choosing(a.page) || !matches!(a.page, Step1 | Step2)
            || a.selection_unclear || !a.order.complete {
            return Ok(Action::Wait);
        }
        if a.selected_targets.iter().any(|item| !a.page_targets.contains(item)) {
            return Ok(Action::Wait);
        }
        if let Some(pending) = &mut self.pending {
            if a.selected_targets.contains(&pending.item) {
                self.pending = None;
            } else if now - pending.sent_ms < 600 {
                return Ok(Action::Wait);
            } else if pending.retried {
                return Err(StopReason::SelectionUnconfirmed);
            } else if patience >= pending.patience {
                // GDI can return fresh captures of a frozen game. A wall-clock
                // timeout alone is not permission to toggle a checkbox again.
                return Ok(Action::Wait);
            } else {
                pending.retried = true;
                pending.sent_ms = now;
                return Ok(Action::Select(pending.item));
            }
        }
        if let Some(&item) = a.page_targets.iter().find(|it| !a.selected_targets.contains(it)) {
            self.pending = Some(Pending { item, sent_ms: now, patience, retried: false });
            return Ok(Action::Select(item));
        }
        if !a.next_enabled {
            return Ok(Action::Wait);
        }
        self.phase = if a.page == Step1 { Phase::Turning } else { Phase::Delivery };
        self.progress_ms = now;
        self.break_streak();
        Ok(Action::Next)
    }
}
