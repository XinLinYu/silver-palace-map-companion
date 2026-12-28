mod memory;
mod observe;
pub mod ocr;
mod rules;
mod session;
mod strategy;
mod vision;

use super::*;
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

pub(super) fn drive(
    cfg: &MinigameSessionConfig,
    guard: &mut SafetyGuard,
    redvine_state: &Arc<Mutex<Option<RedvineStateSnapshot>>>,
    redvine_override: &Arc<Mutex<Option<(usize, u32)>>>,
    emit: &mut impl FnMut(MinigameOverlayPayload),
) -> Result<(), StopReason> {
    let hwnd = guard.game_hwnd;
    let mut ocr = ocr::Ocr::open(&cfg.redvine_dir).map_err(|e| {
        eprintln!("[redvine] {e}");
        StopReason::RecognitionFailed
    })?;
    let lib = memory::Library::open(&cfg.redvine_dir).map_err(|e| {
        eprintln!("[redvine] {e}");
        StopReason::RecognitionFailed
    })?;
    let mut pilot = Pilot::new(cfg.redvine_deck, lib);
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
    let mut was_fg = false;
    let mut last_unfocused_fg: isize = -1;
    loop {
        guard.check_stop_only()?;
        let rect = query_game_client_rect(hwnd).ok_or(StopReason::GameClosed)?;
        let tick = Instant::now();
        if last_size != Some(rect) {
            pilot.invalidate();
            last_stable = None;
            locked_anchor = None;
            last_size = Some(rect);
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
        let cur_fg = input_exec::foreground_hwnd();
        let game_fg = hwnd != 0 && cur_fg == hwnd;
        if !game_fg {
            // RedVine is 100% read-only VisualHint: never wipe tracked deck/growth/level state
            // when the player Alt-Tabs, Alt-drags the HUD, or calibrates hand levels in the sidebar.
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
        let mut payload = overlay(cfg, rect, "红藤秘弈", "wait".into());
        let mut advice = Advice {
            action: "wait",
            ..Default::default()
        };
        if frames.read(cfg, hwnd, rect, false, &mut buf)?.is_some() {
            let img = buf.as_ref().ok_or(StopReason::CaptureStalled)?;
            let anchor = locked_anchor.unwrap_or(HorizontalAnchor::Pillarbox);
            let mut v = View::new(img, &mut ocr).with_anchor(anchor);
            let is_uw = v.is_ultrawide();
            let mut obs = pilot.observe(&mut v);
            if obs.is_some() || pilot.has_pending() {
                if locked_anchor.is_none() {
                    locked_anchor = Some(anchor);
                }
            } else if is_uw && locked_anchor.is_none() {
                let mut v_edge = View::new(img, &mut ocr).with_anchor(HorizontalAnchor::EdgePinned);
                obs = pilot.observe(&mut v_edge);
                if obs.is_some() || pilot.has_pending() {
                    locked_anchor = Some(HorizontalAnchor::EdgePinned);
                }
            }
            if let Some((a, anns)) = obs {
                last_visible = Instant::now();
                payload.summary = a.action.into();
                payload.annotations = anns.clone();
                advice = a.clone();
                last_stable = Some((last_visible, a, anns));
                if let Ok(mut st) = redvine_state.lock() {
                    *st = Some(pilot.state_snapshot());
                }
            } else if override_applied {
                let v_now = View::new(img, &mut ocr)
                    .with_anchor(locked_anchor.unwrap_or(HorizontalAnchor::Pillarbox));
                let (a, anns) = pilot.current_advice(&v_now);
                last_visible = Instant::now();
                payload.summary = a.action.into();
                payload.annotations = anns.clone();
                advice = a.clone();
                last_stable = Some((last_visible, a, anns));
            } else if let Some((when, prev_a, prev_anns)) = &last_stable {
                // Keep the last confirmed advice/overlay during 1-frame stability debounce and
                // short card/shop animations (< 550ms) so clicks never flash to "wait".
                if when.elapsed() < Duration::from_millis(550) {
                    payload.summary = prev_a.action.into();
                    payload.annotations = prev_anns.clone();
                    advice = prev_a.clone();
                } else {
                    last_stable = None;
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
        guard.check_stop_only()?;
        if !is_window_foreground(hwnd) {
            continue;
        }
        payload.redvine = Some(advice);
        emit(payload);
        guard.interruptible_sleep(Duration::from_millis(96).saturating_sub(tick.elapsed()))?;
    }
}

#[cfg(test)]
mod rule_tests;
#[cfg(test)]
mod tests;
