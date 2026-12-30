mod auto;
mod memory;
mod observe;
pub mod ocr;
mod rules;
mod session;
mod strategy;
mod vision;

use super::*;
use auto::{AutoCommand, AutoPilot, Transition};
pub use memory::{clear_blocked, entries, reset_library, Entry};
pub use ocr::clear_cache as clear_ocr_cache;
pub use session::{RedvineContactSummary, RedvineStateSnapshot};
use session::Pilot;
use std::path::Path;
pub use strategy::Advice;
use vision::View;

pub fn diagnose(
    backend: &str,
    dir: &Path,
    own_main_rect: Option<ScreenRect>,
) -> Result<MinigameDiagnosticResult, String> {
    let start = Instant::now();
    let (rect, img, eff) = capture_minigame_diagnostic_frame(backend, own_main_rect)?;
    let mut ocr = ocr::Ocr::open(dir)?;
    let lib =
        memory::Library::init(rusqlite::Connection::open_in_memory().map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
    let mut v = View::new(&img, &mut ocr);
    let mut shot = v.observe(&lib, &Default::default(), &Default::default());
    if shot.is_none() && v.is_ultrawide() {
        let mut v_edge = View::new(&img, &mut ocr).with_anchor(HorizontalAnchor::EdgePinned);
        shot = v_edge.observe(&lib, &Default::default(), &Default::default());
    }
    let mut items = vec![];
    if let Some((b, _)) = &shot {
        items.extend(b.cards.iter().map(|c| c.label()));
        items.extend(b.contacts.iter().map(|j| j.name.to_owned()));
        items.extend(b.offers.iter().map(|o| o.name.to_owned()));
        items.extend(b.seals.iter().map(|s| s.to_string()));
    }
    Ok(MinigameDiagnosticResult {
        ok: shot.is_some(),
        game: MinigameKind::RedVine,
        phase_label: "红藤秘弈".into(),
        summary: if shot.is_none() { "wait" } else { "ready" }.into(),
        detected_items: items,
        client_size: [rect.w, rect.h],
        capture_backend: eff.as_str().to_owned(),
        elapsed_ms: start.elapsed().as_millis() as u64,
    })
}

fn redvine_phase_label(advice: &Advice, board: &observe::Board) -> String {
    let round = if advice.round > 0 { advice.round } else { board.round };
    let rounds = if advice.rounds > 0 { advice.rounds } else { board.rounds };
    if advice.shop || board.shop {
        if round > 0 && rounds > 0 {
            format!("红藤秘弈 · 第 {round}/{rounds} 回合 · 桌边服务")
        } else {
            "红藤秘弈 · 桌边服务".to_string()
        }
    } else if round > 0 && rounds > 0 {
        format!("红藤秘弈 · 第 {round}/{rounds} 回合")
    } else {
        "红藤秘弈".to_string()
    }
}

fn execute_auto_command(
    cmd: AutoCommand,
    rect: ScreenRect,
    img_w: u32,
    img_h: u32,
    park_pt: (f32, f32),
    guard: &mut SafetyGuard,
    exec: &mut InputExecutor,
    frames: &mut Frames,
    payload: &mut MinigameOverlayPayload,
    emit: &mut impl FnMut(MinigameOverlayPayload),
) -> Result<bool, StopReason> {
    match cmd {
        AutoCommand::Wait | AutoCommand::ClearPendingLevel => Ok(false),
        AutoCommand::Click {
            img_pt,
            park_after,
            summary,
            kind,
        } => {
            payload.summary = summary;
            emit(payload.clone());
            let (sx, sy) = auto::img_point_to_screen(rect, img_w, img_h, img_pt);
            let recenter = matches!(kind, auto::StepKind::Next | auto::StepKind::Cutscene(_))
                .then_some((rect.x + rect.w as i32 / 2, rect.y + rect.h as i32 / 2));
            // Give the game a render frame to hit-test the new pointer position before pressing.
            exec.move_and_click(sx, sy, recenter, Duration::from_millis(42), guard)?;
            if park_after && !any_modifier_key_down() {
                let (px, py) = auto::img_point_to_screen(rect, img_w, img_h, park_pt);
                exec.move_cursor(px, py, guard)?;
            }
            frames.last_good = Instant::now();
            Ok(true)
        }
        AutoCommand::ParkCursor {
            img_pt, summary, kind
        } => {
            payload.summary = summary;
            emit(payload.clone());
            let (sx, sy) = auto::img_point_to_screen(rect, img_w, img_h, img_pt);
            exec.move_cursor(sx, sy, guard)?;
            if matches!(kind, auto::StepKind::InspectCard(_)) {
                guard.interruptible_sleep(Duration::from_millis(300))?;
            }
            frames.last_good = Instant::now();
            Ok(true)
        }
        AutoCommand::Drag {
            from,
            to,
            steps,
            park_after,
            summary,
            ..
        } => {
            payload.summary = summary;
            emit(payload.clone());
            let (fx, fy) = auto::img_point_to_screen(rect, img_w, img_h, from);
            let (tx, ty) = auto::img_point_to_screen(rect, img_w, img_h, to);
            exec.drag(fx, fy, tx, ty, steps, guard)?;
            if park_after && !any_modifier_key_down() {
                let (px, py) = auto::img_point_to_screen(rect, img_w, img_h, park_pt);
                exec.move_cursor(px, py, guard)?;
            }
            frames.last_good = Instant::now();
            Ok(true)
        }
    }
}

fn wait_for_key_release(
    guard: &mut SafetyGuard,
    mut held: impl FnMut() -> bool,
    mut on_hold: impl FnMut(),
) -> Result<(), StopReason> {
    // A single key-up sample can fall between two presses of the toggle.
    let mut released = Instant::now();
    let mut prompted = false;
    loop {
        guard.check()?;
        if held() {
            if !prompted {
                on_hold();
                prompted = true;
            }
            released = Instant::now();
        } else if released.elapsed() >= Duration::from_millis(120) {
            return Ok(());
        }
        guard.interruptible_sleep(Duration::from_millis(16))?;
    }
}

pub(super) fn drive(
    cfg: &MinigameSessionConfig,
    guard: &mut SafetyGuard,
    exec: &mut InputExecutor,
    redvine_state: &Arc<Mutex<Option<RedvineStateSnapshot>>>,
    redvine_override: &Arc<Mutex<Option<(usize, u32)>>>,
    emit: &mut impl FnMut(MinigameOverlayPayload),
) -> Result<(), StopReason> {
    let hwnd = guard.game_hwnd;
    let auto = cfg.mode == MinigameRunMode::AutoExecute;

    guard.check_stop_only()?;
    let mut ocr = ocr::Ocr::open(&cfg.redvine_dir).map_err(|e| {
        eprintln!("[redvine] {e}");
        StopReason::RecognitionFailed
    })?;
    let lib = memory::Library::open(&cfg.redvine_dir).map_err(|e| {
        eprintln!("[redvine] {e}");
        StopReason::RecognitionFailed
    })?;

    if auto {
        let start = Instant::now();
        while !is_window_foreground(hwnd) {
            if start.elapsed() >= Duration::from_secs(6) {
                return Err(StopReason::FocusLost);
            }
            guard.interruptible_sleep(Duration::from_millis(50))?;
        }
        guard.enforce_foreground = true;
        guard.enforce_mouse = true;
        let init_rect = query_game_client_rect(hwnd).ok_or(StopReason::GameClosed)?;
        wait_for_key_release(guard, any_modifier_key_down, || {
            let mut init_payload = overlay(
                cfg,
                init_rect,
                "等待松开快捷键",
                format!("松开 {} 后开始自动执行", cfg.hotkey_toggle),
            );
            init_payload.redvine = Some(Advice {
                action: "wait",
                ..Default::default()
            });
            emit(init_payload);
        })?;
    }

    let mut pilot = Pilot::new(cfg.redvine_deck, lib);
    let mut auto_pilot = AutoPilot::new();
    auto_pilot.inspect_effects = auto;
    if let Ok(mut st) = redvine_state.lock() {
        *st = Some(pilot.state_snapshot());
    }
    if let Ok(mut ov) = redvine_override.lock() {
        *ov = None;
    }
    let mut frames = Frames::new(Instant::now());
    let mut buf = None;
    let mut last_visible = Instant::now();
    let mut last_size = None;
    let mut locked_anchor: Option<HorizontalAnchor> = None;
    let mut last_stable: Option<(Instant, Advice, Vec<OverlayAnnotation>)> = None;
    let mut was_fg = auto;
    let mut last_unfocused_fg: isize = -1;
    let loop_period = Duration::from_millis(if auto { 68 } else { 96 });

    loop {
        if auto {
            guard.check()?;
            if !is_window_foreground(hwnd) {
                return Err(StopReason::FocusLost);
            }
            if any_modifier_key_down() {
                let rect = query_game_client_rect(hwnd).ok_or(StopReason::GameClosed)?;
                let mut held = overlay(cfg, rect, "等待松开快捷键", "检测到修饰键，正在等待松开".into());
                held.redvine = Some(Advice { action: "wait", ..Default::default() });
                emit(held);
                let start = Instant::now();
                while any_modifier_key_down() {
                    guard.interruptible_sleep(Duration::from_millis(16))?;
                    if start.elapsed() > Duration::from_secs(1) {
                        return Err(StopReason::ModifierHeld);
                    }
                }
                frames.last_good = Instant::now();
                continue;
            }
        } else {
            guard.check_stop_only()?;
        }
        let rect = query_game_client_rect(hwnd).ok_or(StopReason::GameClosed)?;
        let tick = Instant::now();
        if last_size != Some(rect) {
            pilot.invalidate();
            auto_pilot.invalidate();
            last_stable = None;
            locked_anchor = None;
            last_size = Some(rect);
            if auto {
                *guard = guard.clone().with_client_width(rect.w);
            }
        }
        let pending_ov = redvine_override.lock().ok().and_then(|mut g| g.take());
        let mut override_applied = false;
        if let Some((kind, level)) = pending_ov {
            if pilot.apply_level_override(kind, level) {
                override_applied = true;
                if let Ok(mut st) = redvine_state.lock() {
                    *st = Some(pilot.state_snapshot());
                }
            }
        }
        if !auto {
            let cur_fg = input_exec::foreground_hwnd();
            let game_fg = hwnd != 0 && cur_fg == hwnd;
            if !game_fg {
                // In VisualHint mode, never wipe tracked deck/growth/level state when the player
                // Alt-Tabs, Alt-drags the HUD, or calibrates hand levels in the sidebar.
                last_visible = Instant::now();
                frames.last_good = Instant::now();
                if was_fg || override_applied || cur_fg != last_unfocused_fg {
                    let advice = if override_applied {
                        let a = pilot.current_advice_only();
                        if let Some((when, prev_a, _)) = &mut last_stable {
                            *when = Instant::now();
                            *prev_a = a.clone();
                        }
                        a
                    } else {
                        last_stable
                            .as_ref()
                            .map(|(_, a, _)| a.clone())
                            .unwrap_or_else(|| Advice {
                                action: "wait",
                                ..Default::default()
                            })
                    };
                    let mut paused_payload = overlay(cfg, rect, "红藤秘弈", advice.action.into());
                    paused_payload.active = false;
                    paused_payload.redvine = Some(advice);
                    emit(paused_payload);
                    was_fg = false;
                    last_unfocused_fg = cur_fg;
                }
                guard.interruptible_sleep(Duration::from_millis(80))?;
                continue;
            }
            if !was_fg {
                was_fg = true;
                last_unfocused_fg = -1;
                frames.last_good = Instant::now();
                last_visible = Instant::now();
            }
        }

        let mut payload = overlay(cfg, rect, "红藤秘弈", "wait".into());
        let mut advice = Advice {
            action: "wait",
            ..Default::default()
        };
        let mut acted = false;
        if frames.read(cfg, hwnd, rect, false, &mut buf)?.is_some() {
            payload.exclude_overlays_from_capture = frames.last_was_gdi;
            let img = buf.as_ref().ok_or(StopReason::CaptureStalled)?;
            let (img_w, img_h) = (img.width(), img.height());
            let anchor = locked_anchor.unwrap_or(HorizontalAnchor::Pillarbox);
            let mut v = View::new(img, &mut ocr).with_anchor(anchor);
            v.inspecting = auto_pilot.inspecting;
            let is_uw = v.is_ultrawide();
            let mut active_anchor = anchor;
            let mut obs = pilot.observe(&mut v);
            let mut score_pending = v.score_pending;
            if obs.is_some() || pilot.has_pending() {
                if locked_anchor.is_none() {
                    locked_anchor = Some(anchor);
                }
            } else if is_uw && locked_anchor.is_none() {
                let mut v_edge = View::new(img, &mut ocr).with_anchor(HorizontalAnchor::EdgePinned);
                obs = pilot.observe(&mut v_edge);
                score_pending |= v_edge.score_pending;
                if obs.is_some() || pilot.has_pending() {
                    locked_anchor = Some(HorizontalAnchor::EdgePinned);
                    active_anchor = HorizontalAnchor::EdgePinned;
                }
            }
            if let Some((a, anns)) = obs {
                last_visible = Instant::now();
                payload.phase_label = redvine_phase_label(&a, &pilot.board);
                payload.summary = a.action.into();
                payload.annotations = anns.clone();
                advice = a.clone();
                last_stable = Some((last_visible, a, anns));
                if let Ok(mut st) = redvine_state.lock() {
                    *st = Some(pilot.state_snapshot());
                }

                if auto {
                    let mut v_act = View::new(img, &mut ocr).with_anchor(active_anchor);
                    let buttons = auto::probe_popup_buttons(&mut v_act, &advice, &pilot.board);
                    let park_pt = auto::neutral_park_point(&v_act);
                    let play_rect = v_act.bottom([1420, 1040, 430, 80]);
                    let discard_rect = v_act.bottom([705, 1040, 430, 80]);
                    let confirm_rect = v_act.bottom([1390, 1430, 425, 85]);
                    let cancel_rect = v_act.bottom([744, 1430, 415, 85]);
                    let refresh_rect = v_act.bottom([744, 1410, 424, 79]);
                    let next_rect = v_act.bottom([1392, 1410, 424, 79]);
                    let cmd = auto_pilot.on_board(
                        Instant::now(),
                        &advice,
                        &pilot.board,
                        &pilot.ui,
                        buttons,
                        play_rect,
                        discard_rect,
                        confirm_rect,
                        cancel_rect,
                        refresh_rect,
                        next_rect,
                        park_pt,
                    )?;
                    if cmd == AutoCommand::ClearPendingLevel {
                        if pilot.clear_pending_level_for_current() {
                            let (new_a, new_anns) = pilot.current_advice(&v_act);
                            payload.phase_label = redvine_phase_label(&new_a, &pilot.board);
                            payload.summary = auto_pilot.live_board_summary(&new_a, &pilot.board);
                            payload.annotations = new_anns.clone();
                            advice = new_a.clone();
                            last_stable = Some((Instant::now(), new_a, new_anns));
                        }
                    } else {
                        payload.redvine = Some(advice.clone());
                        acted = execute_auto_command(
                            cmd,
                            rect,
                            img_w,
                            img_h,
                            park_pt,
                            guard,
                            exec,
                            &mut frames,
                            &mut payload,
                            emit,
                        )?;
                        if !acted {
                            payload.summary = auto_pilot.live_board_summary(&advice, &pilot.board);
                        }
                    }
                }
            } else if override_applied && !score_pending {
                let v_now = View::new(img, &mut ocr)
                    .with_anchor(locked_anchor.unwrap_or(HorizontalAnchor::Pillarbox));
                let (a, anns) = pilot.current_advice(&v_now);
                last_visible = Instant::now();
                payload.phase_label = redvine_phase_label(&a, &pilot.board);
                payload.summary = a.action.into();
                payload.annotations = anns.clone();
                advice = a.clone();
                last_stable = Some((last_visible, a, anns));
            } else {
                let mut non_board_summary: Option<String> = None;
                if (auto || score_pending) && !pilot.has_pending() {
                    let now = Instant::now();
                    let deep_scan = auto_pilot.should_deep_scan_transition(now);
                    let (lr, lrs, fin) = auto_pilot.last_round_info();
                    let mut v_tr = View::new(img, &mut ocr).with_anchor(active_anchor);
                    let transition = if score_pending {
                        last_stable = None;
                        last_visible = now;
                        Transition::ScorePending
                    } else {
                        auto::detect_transition(&mut v_tr, deep_scan, lr, lrs, fin)
                    };
                    let park_pt = auto::neutral_park_point(&v_tr);
                    if matches!(transition, Transition::Cutscene(_) | Transition::BlockingPopup) {
                        last_visible = now;
                    }
                    if lr > 0 && lrs > 0 {
                        advice.round = lr;
                        advice.rounds = lrs;
                        payload.phase_label = format!("红藤秘弈 · 第 {lr}/{lrs} 回合");
                    }
                    let cmd = auto_pilot.on_non_board(now, transition, park_pt)?;
                    if !matches!(cmd, AutoCommand::Wait | AutoCommand::ClearPendingLevel) {
                        payload.redvine = Some(advice.clone());
                        acted = execute_auto_command(
                            cmd,
                            rect,
                            img_w,
                            img_h,
                            park_pt,
                            guard,
                            exec,
                            &mut frames,
                            &mut payload,
                            emit,
                        )?;
                    } else {
                        non_board_summary = Some(auto_pilot.live_non_board_summary(transition));
                    }
                }
                if !acted {
                    if let Some((when, prev_a, prev_anns)) = &last_stable {
                        // Keep the last confirmed advice/overlay during 1-frame stability debounce and
                        // short card/shop/seal-lift animations (< 850ms) so clicks never flash to "wait".
                        if when.elapsed() < Duration::from_millis(850) {
                            payload.phase_label = redvine_phase_label(prev_a, &pilot.board);
                            if auto {
                                payload.summary = non_board_summary
                                    .unwrap_or_else(|| auto_pilot.live_board_summary(prev_a, &pilot.board));
                            } else if payload.summary == "wait" {
                                payload.summary = prev_a.action.into();
                            }
                            payload.annotations = prev_anns.clone();
                            advice = prev_a.clone();
                        } else {
                            if let Some(s) = non_board_summary {
                                payload.summary = s;
                            }
                            last_stable = None;
                        }
                    } else if let Some(s) = non_board_summary {
                        payload.summary = s;
                    }
                }
            }
        } else if frames.last_good.elapsed() < Duration::from_millis(250) {
            guard.interruptible_sleep(Duration::from_millis(15))?;
            continue;
        } else {
            pilot.invalidate();
            last_stable = None;
        }
        if last_visible.elapsed() > Duration::from_secs(60) {
            return Err(StopReason::SceneExited);
        }
        if auto {
            guard.check()?;
        } else {
            guard.check_stop_only()?;
        }
        if !is_window_foreground(hwnd) {
            if auto {
                return Err(StopReason::FocusLost);
            }
            continue;
        }
        if !acted {
            payload.redvine = Some(advice);
            emit(payload);
        }
        let sleep_dur = if acted {
            Duration::from_millis(24)
        } else {
            loop_period.saturating_sub(tick.elapsed())
        };
        if !sleep_dur.is_zero() {
            guard.interruptible_sleep(sleep_dur)?;
        }
    }
}

#[cfg(test)]
mod rule_tests;
#[cfg(test)]
mod tests;
