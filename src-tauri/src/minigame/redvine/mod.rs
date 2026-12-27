mod memory;
mod observe;
pub mod ocr;
mod rules;
mod session;
mod strategy;
mod vision;

use super::*;
pub use memory::{entries, Entry};
use session::Pilot;
use std::path::Path;
pub use strategy::Advice;
use vision::View;

pub fn diagnose(backend: &str, dir: &Path) -> Result<MinigameDiagnosticResult, String> {
    let start = Instant::now();
    let info = inspect_game_window(None, |_, _| None)
        .filter(|w| !w.is_fallback_fg && !w.is_iconic)
        .ok_or("未检测到运行中的《白银之城》游戏窗口")?;
    let rect = info.client_rect;
    let decision = resolve_capture_decision(backend, rect, false);
    let mut buf = None;
    let (eff, _) = capture_game_rect_rgba_unified(Some(info.hwnd), rect, &decision, &mut buf)?;
    let mut ocr = ocr::Ocr::open(dir)?;
    let lib =
        memory::Library::init(rusqlite::Connection::open_in_memory().map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
    let mut v = View {
        img: buf.as_ref().ok_or("抓帧缓冲区为空")?,
        ocr: &mut ocr,
    };
    let shot = v.observe(&lib, &Default::default(), &Default::default());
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
    emit: &mut impl FnMut(MinigameOverlayPayload),
) -> Result<(), StopReason> {
    let hwnd = guard.game_hwnd;
    let start = Instant::now();
    while !is_window_foreground(hwnd) {
        if start.elapsed() > Duration::from_secs(6) {
            return Err(StopReason::FocusLost);
        }
        guard.interruptible_sleep(Duration::from_millis(40))?;
    }
    let mut ocr = ocr::Ocr::open(&cfg.redvine_dir).map_err(|e| {
        eprintln!("[redvine] {e}");
        StopReason::RecognitionFailed
    })?;
    let lib = memory::Library::open(&cfg.redvine_dir).map_err(|e| {
        eprintln!("[redvine] {e}");
        StopReason::RecognitionFailed
    })?;
    let mut pilot = Pilot::new(cfg.redvine_deck, lib);
    let mut frames = Frames {
        seq: 0,
        last_good: Instant::now(),
        use_gdi: false,
        last_was_gdi: false,
    };
    let mut buf = None;
    let mut last_visible = Instant::now();
    let mut last_size = None;
    loop {
        guard.check_stop_only()?;
        if !is_window_foreground(hwnd) {
            return Err(StopReason::FocusLost);
        }
        let rect = query_game_client_rect(hwnd).ok_or(StopReason::GameClosed)?;
        let tick = Instant::now();
        if last_size != Some(rect) {
            pilot.invalidate();
            last_size = Some(rect);
        }
        let mut payload = overlay(cfg, rect, "红藤秘弈", "wait".into());
        let mut advice = Advice {
            action: "wait",
            ..Default::default()
        };
        if frames.read(cfg, hwnd, rect, false, &mut buf)?.is_some() {
            let mut v = View {
                img: buf.as_ref().ok_or(StopReason::CaptureStalled)?,
                ocr: &mut ocr,
            };
            if let Some((a, anns)) = pilot.observe(&mut v) {
                last_visible = Instant::now();
                payload.summary = a.action.into();
                payload.annotations = anns;
                advice = a;
            }
        } else if frames.last_good.elapsed() < Duration::from_millis(250) {
            guard.interruptible_sleep(Duration::from_millis(15))?;
            continue;
        } else {
            pilot.invalidate()
        }
        if last_visible.elapsed() > Duration::from_secs(60) {
            return Err(StopReason::SceneExited);
        }
        guard.check_stop_only()?;
        if !is_window_foreground(hwnd) {
            return Err(StopReason::FocusLost);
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
