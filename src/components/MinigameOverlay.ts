import '../styles-minigame.css';

import { listen } from '@tauri-apps/api/event';
import { loadLocalePreference, t } from '../i18n';
import { coffeeText } from '../i18n/coffee';
import { invokeWithRetry } from '../ipcRetry';
import type {
  AccentPreset,
  MinigameOverlayBootstrapPayload,
  MinigameOverlayPayload,
  ThemeChangedPayload,
  ThemeMode,
} from '../types';

function escapeHtml(raw: string): string {
  return raw
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;');
}

export class MinigameOverlay {
  private host: HTMLElement;
  private rootEl!: HTMLElement;
  private statusBarEl!: HTMLElement;
  private annLayerEl!: HTMLElement;
  private payload: MinigameOverlayPayload = {
    active: false,
    game: 'coffee',
    mode: 'visualHint',
    phaseLabel: '',
    summary: '',
    hotkeyToggle: 'Alt+G',
    hotkeyStop: 'Alt+F10',
    stopReason: null,
    clientRect: [0, 0, 1280, 720],
    annotations: [],
    qteTelemetry: null,
  };

  constructor(container: HTMLElement) {
    this.host = container;
    document.documentElement.classList.add('minigame-window-mode');
    document.body.classList.add('minigame-window-mode');
    this.mountShell();
    void this.init();
  }

  private mountShell(): void {
    this.host.innerHTML = `
      <div class="mg-overlay-root" id="mgOverlayRoot" hidden>
        <div class="mg-status-bar" id="mgStatusBar"></div>
        <div class="mg-ann-layer" id="mgAnnLayer"></div>
      </div>
    `;
    this.rootEl = this.host.querySelector('#mgOverlayRoot') as HTMLElement;
    this.statusBarEl = this.host.querySelector('#mgStatusBar') as HTMLElement;
    this.annLayerEl = this.host.querySelector('#mgAnnLayer') as HTMLElement;
  }

  private async init(): Promise<void> {
    let receivedUpdate = false;
    await listen<MinigameOverlayPayload>('minigame-overlay-update', (ev) => {
      receivedUpdate = true;
      this.payload = ev.payload;
      this.render();
    });

    await listen<ThemeChangedPayload>('theme-changed', (ev) => {
      this.applyTheme(ev.payload.themeMode, ev.payload.accentPreset);
    });

    await listen<string>('locale-changed', async (ev) => {
      await loadLocalePreference(ev.payload);
      if (this.payload.active) {
        this.render();
      }
    });

    try {
      const boot = await invokeWithRetry<MinigameOverlayBootstrapPayload>(
        'get_minigame_overlay_initial_state',
      );
      this.applyTheme(boot.themeMode, boot.accentPreset);
      await loadLocalePreference(boot.locale);
      if (!receivedUpdate) {
        this.payload = boot.payload;
      }
      this.render();
    } catch (err) {
      console.error('[MinigameOverlay] bootstrap failed:', err);
    }
  }

  private applyTheme(mode: ThemeMode, preset: AccentPreset): void {
    document.documentElement.dataset.theme = mode;
    document.documentElement.dataset.accent = preset;
  }

  private render(): void {
    const p = this.payload;
    if (!p.active) {
      this.rootEl.hidden = true;
      this.annLayerEl.innerHTML = '';
      return;
    }

    this.rootEl.hidden = false;
    const isAlert = Boolean(p.stopReason);
    this.statusBarEl.hidden = p.game === 'redvine' && !isAlert;
    const isAuto = p.mode === 'autoExecute';
    const paused = isAlert && p.phaseLabel === '已暂停';
    const modeLabel = isAlert
      ? t(paused ? 'minigame.coffee.paused' : 'minigame.overlayAlertBadge')
      : isAuto
        ? t('minigame.modeAutoShort')
        : t('minigame.modeHintShort');
    const summaryText = isAlert ? (p.stopReason ?? p.summary) : p.summary;
    const stopHint = isAlert
      ? t('minigame.overlayAlertDismiss')
      : isAuto
        ? t('minigame.overlayStopHintAuto', {
            toggle: p.hotkeyToggle,
            stop: p.hotkeyStop,
          })
        : t('minigame.overlayStopHintVisual', { toggle: p.hotkeyToggle });

    this.statusBarEl.classList.toggle('is-alert', isAlert);
    this.statusBarEl.innerHTML = `
      <span class="mg-mode-pill ${isAlert ? 'is-alert' : isAuto ? 'is-auto' : 'is-hint'}">${escapeHtml(modeLabel)}</span>
      <span class="mg-phase-text">${escapeHtml(paused ? t('minigame.gameCoffee') : coffeeText(p.phaseLabel))}</span>
      <span class="mg-summary-text">${escapeHtml(coffeeText(summaryText))}</span>
      <span class="mg-stop-hint">${escapeHtml(stopHint)}</span>
    `;

    this.annLayerEl.innerHTML = p.annotations
      .map((ann) => {
        const [x, y, w, h] = ann.normRect;
        const left = `${(x * 100).toFixed(3)}%`;
        const top = `${(y * 100).toFixed(3)}%`;
        const width = `${(w * 100).toFixed(3)}%`;
        const height = `${(h * 100).toFixed(3)}%`;
        const badgeHtml = ann.badge
          ? `<span class="mg-ann-badge">${escapeHtml(coffeeText(ann.badge))}</span>`
          : '';
        return `<div class="mg-ann-box kind-${escapeHtml(ann.kind)} tone-${escapeHtml(ann.tone)}" style="left:${left};top:${top};width:${width};height:${height};">${badgeHtml}</div>`;
      })
      .join('');
  }
}
