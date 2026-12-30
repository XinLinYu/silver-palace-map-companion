import '../styles-minigame.css';

import { listen } from '@tauri-apps/api/event';
import { loadLocalePreference, t, type MessageKey } from '../i18n';
import { coffeeText } from '../i18n/coffee';
import { invokeWithRetry } from '../ipcRetry';
import type {
  AccentPreset,
  MinigameOverlayBootstrapPayload,
  MinigameOverlayPayload,
  ThemeChangedPayload,
  ThemeMode,
} from '../types';

const REDVINE_ACTION_KEYS = new Set([
  'wait',
  'play',
  'discard',
  'seal',
  'target',
  'cancel',
  'buy',
  'sell',
  'sellSeal',
  'sort',
  'next',
  'refresh',
  'contact',
  'wax',
  'checkShop',
  'checkLevel',
]);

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
  private lastCompact: boolean | null = null;
  private lastStatusHtml = '';
  private lastAnnHtml = '';
  private lastIsAlert: boolean | null = null;
  private lastIsDone: boolean | null = null;
  private lastStatusHidden: boolean | null = null;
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
    window.addEventListener('resize', () => this.updateCompactClass());
    void this.init();
  }

  private updateCompactClass(): void {
    const [, , cw, ch] = this.payload.clientRect;
    const compact =
      window.innerWidth < 960 ||
      window.innerHeight < 560 ||
      (cw > 0 && cw < 1100) ||
      (ch > 0 && ch < 620);
    if (compact !== this.lastCompact) {
      this.lastCompact = compact;
      this.rootEl?.classList.toggle('is-compact', compact);
    }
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
      if (!this.rootEl.hidden) this.rootEl.hidden = true;
      if (this.lastAnnHtml !== '') {
        this.annLayerEl.innerHTML = '';
        this.lastAnnHtml = '';
      }
      return;
    }

    if (this.rootEl.hidden) this.rootEl.hidden = false;
    this.updateCompactClass();
    const isAlert = Boolean(p.stopReason);
    const isManual = isAlert && p.game === 'redvine' && p.phaseLabel === '已停止';
    const isDone = isAlert && p.phaseLabel === '红藤秘弈已结束';
    const statusHidden = false;
    if (statusHidden !== this.lastStatusHidden) {
      this.lastStatusHidden = statusHidden;
      this.statusBarEl.hidden = statusHidden;
    }
    if (!statusHidden) {
      const isAuto = p.mode === 'autoExecute';
      const paused = isAlert && p.phaseLabel === '已暂停';
      const modeLabel = isManual
        ? t('minigame.coffee.stoppedShort')
        : isDone
          ? t('minigame.overlayDoneBadge')
          : isAlert
            ? t(paused ? 'minigame.coffee.paused' : 'minigame.overlayAlertBadge')
            : isAuto
              ? t('minigame.modeAutoShort')
              : t('minigame.modeHintShort');
      const rawSummary = isAlert ? (p.stopReason ?? p.summary) : p.summary;
      const summaryText = (() => {
        if (p.game === 'redvine' && !isAlert && REDVINE_ACTION_KEYS.has(rawSummary)) {
          const base = t(('minigame.rv.' + rawSummary) as MessageKey);
          const rv = p.redvine;
          if (!rv) return base;
          const isSell = rv.action === 'sell' || rv.action === 'sellSeal';
          const detail = isSell ? rv.alternative : rv.item || rv.cards;
          const slotTag = ['wax', 'contact', 'sell', 'sellSeal'].includes(rv.action)
            ? ` #${rv.slot + 1}`
            : '';
          return detail ? `${base}${slotTag} · ${detail}` : `${base}${slotTag}`;
        }
        return coffeeText(rawSummary);
      })();
      const stopHint = isAlert
        ? t('minigame.overlayAlertDismiss')
        : isAuto
          ? t('minigame.overlayStopHintAuto', {
              toggle: p.hotkeyToggle,
              stop: p.hotkeyStop,
            })
          : t('minigame.overlayStopHintVisual', { toggle: p.hotkeyToggle });

      const alertStyle = isAlert && !isDone && !isManual;
      if (alertStyle !== this.lastIsAlert) {
        this.lastIsAlert = alertStyle;
        this.statusBarEl.classList.toggle('is-alert', alertStyle);
      }
      if (isDone !== this.lastIsDone) {
        this.lastIsDone = isDone;
        this.statusBarEl.classList.toggle('is-done', isDone);
      }
      const phaseText = paused || isManual
        ? t(p.game === 'redvine' ? 'minigame.gameRedVine' : 'minigame.gameCoffee')
        : coffeeText(p.phaseLabel);
      const pillClass = isManual ? 'is-hint' : isDone ? 'is-done' : isAlert ? 'is-alert' : isAuto ? 'is-auto' : 'is-hint';
      const nextStatusHtml = `
      <span class="mg-mode-pill ${pillClass}">${escapeHtml(modeLabel)}</span>
      <span class="mg-phase-text">${escapeHtml(phaseText)}</span>
      <span class="mg-summary-text">${escapeHtml(summaryText)}</span>
      <span class="mg-stop-hint">${escapeHtml(stopHint)}</span>
    `;
      if (nextStatusHtml !== this.lastStatusHtml) {
        this.lastStatusHtml = nextStatusHtml;
        this.statusBarEl.innerHTML = nextStatusHtml;
      }
    }

    let orderSlotIdx = 0;
    const nextAnnHtml = p.annotations
      .map((ann) => {
        const [x, y, w, h] = ann.normRect;
        const left = `${(x * 100).toFixed(3)}%`;
        const top = `${(y * 100).toFixed(3)}%`;
        const width = `${(w * 100).toFixed(3)}%`;
        const height = `${(h * 100).toFixed(3)}%`;
        const slotParity =
          ann.kind === 'order_slot'
            ? orderSlotIdx++ % 2 === 1
              ? ' slot-odd'
              : ' slot-even'
            : '';
        const badgeHtml = ann.badge
          ? `<span class="mg-ann-badge">${escapeHtml(coffeeText(ann.badge))}</span>`
          : '';
        return `<div class="mg-ann-box kind-${escapeHtml(ann.kind)} tone-${escapeHtml(ann.tone)}${slotParity}" style="left:${left};top:${top};width:${width};height:${height};">${badgeHtml}</div>`;
      })
      .join('');
    if (nextAnnHtml !== this.lastAnnHtml) {
      this.lastAnnHtml = nextAnnHtml;
      this.annLayerEl.innerHTML = nextAnnHtml;
    }
  }
}
