import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { t, type MessageKey } from '../i18n';
import { coffeeText } from '../i18n/coffee';
import { iconHtml } from '../icons';
import type {
  AppConfig,
  ConfigPatch,
  InputPrivilegeStatus,
  MinigameDiagnosticResult,
  MinigameKind,
  MinigameRunMode,
  MinigameStatusPayload,
} from '../types';

function escapeHtml(raw: string): string {
  return raw
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;');
}

export class MinigamePanel {
  private container: HTMLElement | null = null;
  private config: AppConfig | null = null;
  private status: MinigameStatusPayload = {
    active: false,
    game: 'coffee',
    mode: 'visualHint',
    phaseLabel: '',
    summary: '',
    lastStopReason: null,
    privilege: {
      gameFound: false,
      canSendInput: false,
      uipiBlocked: false,
      message: '',
    },
  };
  private diagResult: MinigameDiagnosticResult | null = null;
  private diagBusy = false;
  private toggleBusy = false;
  private relaunchBusy = false;
  private confirmRiskOpen = false;
  private resourcesReady = false;
  private installing = false;
  private downloadPercent = 0;
  private resourceRequest = 0;
  private library: { name: string; detail: string; confirmed: boolean; uses: number }[] = [];
  private errorMsg = '';

  constructor(
    private onPatchConfig: (patch: ConfigPatch) => Promise<void>,
    private notify: (text: string) => void,
    private onStatusActiveChange?: (active: boolean) => void,
  ) {
    void listen<MinigameStatusPayload>(
      'minigame-status-changed',
      (ev) => {
        this.status = ev.payload;
        this.errorMsg = '';
        this.onStatusActiveChange?.(this.status.active);
        if (this.container && !this.status.active && this.status.game === 'redvine') void this.resources(false);
        this.render();
      },
      { target: 'main' },
    );
    void this.refreshStatus();
  }

  public isActive(): boolean {
    return this.status.active;
  }

  public syncConfig(config: AppConfig): void {
    this.config = config;
    if (this.container) {
      this.render();
    }
  }

  public mount(container: HTMLElement, config: AppConfig): void {
    this.container = container;
    this.config = config;
    this.render();
    void this.refreshStatus();
    if (config.minigameSelected === 'redvine') void this.resources(false);
  }

  private async resources(install: boolean): Promise<void> {
    if (this.installing) return;
    const request = ++this.resourceRequest;
    this.downloadPercent = 0;
    this.installing = install;
    this.errorMsg = '';
    this.render();
    let unsubscribe: (() => void) | undefined;
    try {
      if (install) {
        unsubscribe = await listen<number>('redvine-download-progress', ({ payload }) => {
          this.downloadPercent = Math.min(100, Math.max(0, payload));
          const button = this.container?.querySelector<HTMLButtonElement>('[data-mg-act="install"]');
          if (!button) return;
          button.style.setProperty('--rv-progress', `${this.downloadPercent}%`);
          button.textContent = `${t(this.downloadPercent >= 99 ? 'minigame.rv.checking' : 'minigame.rv.installing')} ${this.downloadPercent}%`;
        }, { target: 'main' });
      }
      const ready = await invoke<boolean>('redvine_resources', { install });
      if (request !== this.resourceRequest) return;
      this.resourcesReady = ready;
      this.library = await invoke<typeof this.library>('redvine_library').catch(() => []);
    } catch (err) {
      if (request !== this.resourceRequest) return;
      this.errorMsg = String(err);
      this.resourcesReady = false;
    } finally {
      unsubscribe?.();
      if (request === this.resourceRequest) {
        this.installing = false;
        this.render();
      }
    }
  }

  public unmount(): void {
    this.container = null;
  }

  public async refreshStatus(): Promise<void> {
    try {
      this.status = await invoke<MinigameStatusPayload>('get_minigame_status');
      this.onStatusActiveChange?.(this.status.active);
      this.render();
    } catch {
      // Ignore transient startup errors
    }
  }

  private async refreshPrivilege(): Promise<void> {
    try {
      const priv = await invoke<InputPrivilegeStatus>('check_minigame_input_privilege');
      this.status = { ...this.status, privilege: priv };
      this.render();
    } catch (err) {
      this.errorMsg = String(err);
      this.render();
    }
  }

  private async selectGame(game: MinigameKind): Promise<void> {
    if (this.status.active) return;
    this.errorMsg = '';
    this.diagResult = null;
    await this.onPatchConfig({ minigameSelected: game });
    if (game === 'redvine') void this.resources(false);
    this.render();
  }

  private async selectMode(mode: MinigameRunMode): Promise<void> {
    if (this.status.active || !this.config) return;
    this.errorMsg = '';
    if (mode === 'autoExecute' && !this.config.minigameAutoRiskAccepted) {
      this.confirmRiskOpen = true;
      this.render();
      return;
    }
    this.confirmRiskOpen = false;
    await this.onPatchConfig({ minigameMode: mode });
    this.render();
  }

  private async confirmAutoRisk(): Promise<void> {
    this.confirmRiskOpen = false;
    await this.onPatchConfig({
      minigameAutoRiskAccepted: true,
      minigameMode: 'autoExecute',
    });
    this.notify(t('minigame.riskAcceptedToast'));
    this.render();
  }

  private async toggleSession(): Promise<void> {
    if (this.toggleBusy || !this.config) return;
    this.toggleBusy = true;
    this.errorMsg = '';
    this.render();
    try {
      if (this.status.active) {
        this.status = await invoke<MinigameStatusPayload>('stop_minigame_session');
      } else {
        const game = this.config.minigameSelected ?? 'coffee';
        const mode =
          game === 'redvine' || this.config.minigameMode === 'visualHint' ? 'visualHint' : 'autoExecute';
        this.status = await invoke<MinigameStatusPayload>('toggle_minigame_session', {
          game,
          mode,
        });
      }
      this.onStatusActiveChange?.(this.status.active);
    } catch (err) {
      this.errorMsg = String(err);
    } finally {
      this.toggleBusy = false;
      this.render();
    }
  }

  private async runDiagnose(): Promise<void> {
    if (this.diagBusy) return;
    this.diagBusy = true;
    this.errorMsg = '';
    this.render();
    try {
      this.diagResult = await invoke<MinigameDiagnosticResult>('diagnose_minigame_snapshot');
    } catch (err) {
      this.errorMsg = String(err);
      this.diagResult = null;
    } finally {
      this.diagBusy = false;
      this.render();
    }
  }

  private async relaunchAsAdmin(): Promise<void> {
    if (this.relaunchBusy) return;
    this.relaunchBusy = true;
    this.errorMsg = '';
    this.render();
    try {
      await invoke('relaunch_as_admin');
    } catch (err) {
      this.errorMsg = String(err);
      this.relaunchBusy = false;
      this.render();
    }
  }

  public render(): void {
    const host = this.container;
    const cfg = this.config;
    if (!host || !cfg) return;

    const selectedGame: MinigameKind = cfg.minigameSelected ?? 'coffee';
    const riskAccepted = cfg.minigameAutoRiskAccepted ?? true;
    const activeMode: MinigameRunMode =
      riskAccepted && (cfg.minigameMode ?? 'autoExecute') === 'autoExecute'
        ? 'autoExecute'
        : 'visualHint';
    const leadMs = cfg.coffeeQteLeadMs ?? 28;
    const hkToggle = cfg.hotkeyMinigameToggle || 'Alt+G';
    const hkStop = cfg.hotkeyMinigameStop || 'Alt+F10';
    const priv = this.status.privilege;
    const isRedVine = selectedGame === 'redvine';
    const paused = !this.status.active && this.status.phaseLabel === '已暂停';

    const privTone = priv.uipiBlocked
      ? 'is-danger'
      : priv.canSendInput
        ? 'is-ok'
        : 'is-muted';

    const riskBoxHtml = this.confirmRiskOpen
      ? `<div class="mg-risk-box">
          <div class="mg-risk-head">${iconHtml('shieldAlert', 15)}<strong>${escapeHtml(t('minigame.riskTitle'))}</strong></div>
          <p>${escapeHtml(t('minigame.riskBody'))}</p>
          <div class="sp-row">
            <button type="button" data-mg-act="cancel-risk">${escapeHtml(t('sidebar.presetCancel'))}</button>
            <button type="button" class="chosen" data-mg-act="confirm-risk">${escapeHtml(t('minigame.riskConfirmBtn'))}</button>
          </div>
        </div>`
      : '';

    const diagHtml = this.diagResult
      ? `<div class="mg-diag-card ${this.diagResult.ok ? 'is-ok' : 'is-warn'}">
          <div class="mg-diag-line">
          <strong>${escapeHtml(isRedVine ? t('minigame.gameRedVine') : coffeeText(this.diagResult.phaseLabel))}</strong>
            <span>${escapeHtml(this.diagResult.captureBackend.toUpperCase())} · ${this.diagResult.elapsedMs}ms</span>
          </div>
          <div class="mg-diag-sub">${escapeHtml(isRedVine ? t(this.diagResult.ok ? 'minigame.rv.ready' : 'minigame.rv.wait') : coffeeText(this.diagResult.summary))}</div>
          ${
            this.diagResult.detectedItems.length > 0
              ? `<div class="mg-diag-items">${this.diagResult.detectedItems
                  .map((it) => `<span>${escapeHtml(coffeeText(it))}</span>`)
                  .join('')}</div>`
              : ''
          }
        </div>`
      : '';

    host.innerHTML = `
      ${this.errorMsg ? `<p role="alert" class="sp-error">${escapeHtml(coffeeText(this.errorMsg))}</p>` : ''}

      <div class="mg-section">
        <div class="mg-label">${escapeHtml(t('minigame.selectGame'))}</div>
        <div class="sp-row">
          <button type="button" class="${selectedGame === 'coffee' ? 'chosen' : ''}" data-mg-game="coffee" ${this.status.active ? 'disabled' : ''}>
            ${iconHtml('coffee', 14)}<span>${escapeHtml(t('minigame.gameCoffee'))}</span>
          </button>
          <button type="button" class="${selectedGame === 'redvine' ? 'chosen' : ''}" data-mg-game="redvine" ${this.status.active ? 'disabled' : ''}>
            ${iconHtml('spade', 14)}<span>${escapeHtml(t('minigame.gameRedVine'))}</span>
          </button>
        </div>
      </div>

      ${
        isRedVine
          ? `<div class="mg-section">
              <div class="mg-label">${escapeHtml(t('minigame.rv.deck'))}</div>
              <div class="rv-decks">${['孤棘','求知','无冕','逢源','会饮','纯心'].map((name,i) =>
                `<button type="button" class="${(cfg.redvineDeck ?? 0) === i ? 'chosen' : ''}" data-rv-deck="${i}" ${this.status.active ? 'disabled' : ''}>${name}</button>`
              ).join('')}</div>
              ${this.library.length ? `<details class="rv-library">
                <summary>${escapeHtml(t('minigame.rv.library'))} · ${this.library.filter(e=>e.confirmed).length} / ${this.library.length}</summary>
                ${this.library.map(entry=>`<div><strong>${entry.confirmed ? '✓' : '·'} ${escapeHtml(entry.name)}</strong>
                  <small>${escapeHtml(t('minigame.rv.uses'))} ${entry.uses}</small>
                  <p>${escapeHtml(entry.detail)}</p></div>`).join('')}
              </details>` : ''}
              <div class="mg-status-card ${this.status.active ? 'is-running' : ''}" role="status">
                <div class="mg-status-head"><strong>${escapeHtml(t('minigame.gameRedVine'))}</strong>
                  <span class="mg-badge">${escapeHtml(t('minigame.modeHintShort'))}</span></div>
                ${this.status.active ? escapeHtml(t(('minigame.rv.' + (/^[a-zA-Z]+$/.test(this.status.summary) ? this.status.summary : 'wait')) as MessageKey)) :
                  this.resourcesReady ? escapeHtml(t('minigame.rv.ready')) : ''}
              </div>
              <div class="sp-row">
                ${!this.resourcesReady && !this.status.active
                  ? `<button type="button" class="chosen rv-download" data-mg-act="install" aria-busy="${this.installing}" style="--rv-progress:${this.downloadPercent}%" ${this.installing ? 'disabled' : ''}>${this.installing ? escapeHtml(t(this.downloadPercent >= 99 ? 'minigame.rv.checking' : 'minigame.rv.installing')) + ' ' + this.downloadPercent + '%' : escapeHtml(t('minigame.rv.download'))}</button>`
                  : `<button type="button" class="chosen" data-mg-act="toggle" ${this.toggleBusy ? 'disabled' : ''}>${escapeHtml(t(this.status.active ? 'minigame.stopBtn' : 'minigame.startBtn', {key:hkToggle}))}</button>
                     <button type="button" data-mg-act="diagnose" ${this.diagBusy || this.status.active ? 'disabled' : ''}>${escapeHtml(t(this.diagBusy ? 'minigame.diagnosingBtn' : 'minigame.diagnoseBtn'))}</button>`}
              </div>
              ${diagHtml}
              <div class="mg-hotkey-foot">${escapeHtml(t('minigame.hotkeyFoot', {toggle: hkToggle, stop: hkStop}))}</div>
            </div>`
          : `
      <div class="mg-section">
        <div class="mg-label">${escapeHtml(t('minigame.selectMode'))}</div>
        <div class="sp-row">
          <button type="button" class="${activeMode === 'visualHint' ? 'chosen' : ''}" data-mg-mode="visualHint" ${this.status.active ? 'disabled' : ''}>
            ${iconHtml('eye', 14)}<span>${escapeHtml(t('minigame.modeHintShort'))}</span>
          </button>
          <button type="button" class="${activeMode === 'autoExecute' ? 'chosen' : ''}" data-mg-mode="autoExecute" ${this.status.active ? 'disabled' : ''}>
            ${iconHtml('play', 14)}<span>${escapeHtml(t('minigame.modeAutoShort'))}</span>
          </button>
        </div>
        <small class="mg-hint">${escapeHtml(
          activeMode === 'autoExecute' ? t('minigame.modeAutoDesc') : t('minigame.modeHintDesc'),
        )}</small>
      </div>

      ${riskBoxHtml}

      <div class="mg-status-card ${this.status.active ? 'is-running' : ''}">
        <div class="mg-status-head">
          <strong>${escapeHtml(this.status.active ? coffeeText(this.status.phaseLabel) : paused ? t('minigame.gameCoffee') : t('minigame.idleTitle'))}</strong>
          <span class="mg-badge ${this.status.active ? 'is-running' : ''}">${escapeHtml(
            this.status.active ? t('minigame.runningBadge') : paused ? t('minigame.coffee.paused') : t('minigame.idleBadge'),
          )}</span>
        </div>
        <div class="mg-status-summary" role="status">${escapeHtml(
          coffeeText(this.status.summary) || t('minigame.idleDesc', { toggle: hkToggle }),
        )}</div>
      </div>

      <div class="sp-row">
        <button type="button" class="${this.status.active ? '' : 'chosen'}" data-mg-act="toggle" ${this.toggleBusy ? 'disabled' : ''}>
          ${iconHtml(this.status.active ? 'square' : 'play', 14)}
          <span>${escapeHtml(
            this.status.active
              ? t('minigame.stopBtn', { key: hkToggle })
              : t(paused ? 'minigame.coffee.resume' : 'minigame.startBtn', { key: hkToggle }),
          )}</span>
        </button>
      </div>

      <div class="mg-section">
        <div class="mg-label-row">
          <span>${escapeHtml(t('minigame.qteLeadLabel'))}</span>
          <strong id="mgLeadVal">${leadMs} ms</strong>
        </div>
        <input type="range" aria-label="${escapeHtml(t('minigame.qteLeadLabel'))}" class="dp-range mg-range" id="rngCoffeeQteLead" min="0" max="80" step="2" value="${leadMs}" ${this.status.active ? 'disabled' : ''} />
        <small class="mg-hint">${escapeHtml(t('minigame.qteLeadDesc'))}</small>
      </div>

      <div class="mg-priv-row ${privTone}">
        <div class="mg-priv-text">
          <span>${escapeHtml(coffeeText(priv.message) || t('minigame.privChecking'))}</span>
        </div>
        <button type="button" class="mg-icon-btn" data-mg-act="refresh-priv" title="${escapeHtml(t('minigame.refreshPriv'))}">
          ${iconHtml('refreshCw', 13)}
        </button>
      </div>

      ${
        priv.uipiBlocked && !this.status.active
          ? `<div class="sp-row">
              <button type="button" class="chosen" data-mg-act="relaunch-admin" ${this.relaunchBusy ? 'disabled' : ''}>
                ${iconHtml('shieldAlert', 14)}<span>${escapeHtml(
                  this.relaunchBusy
                    ? t('minigame.relaunchAdminBusy')
                    : t('minigame.relaunchAdminBtn'),
                )}</span>
              </button>
            </div>`
          : ''
      }

      <div class="sp-row">
        <button type="button" data-mg-act="diagnose" ${this.diagBusy || this.status.active ? 'disabled' : ''}>
          ${iconHtml('scanEye', 14)}<span>${escapeHtml(
            this.diagBusy ? t('minigame.diagnosingBtn') : t('minigame.diagnoseBtn'),
          )}</span>
        </button>
      </div>

      ${diagHtml}

      <div class="mg-hotkey-foot">
        <span>${escapeHtml(t('minigame.hotkeyFoot', { toggle: hkToggle, stop: hkStop }))}</span>
      </div>
      `
      }
    `;

    host.querySelector('[data-mg-act="install"]')?.addEventListener('click', () => void this.resources(true));
    host.querySelectorAll<HTMLButtonElement>('[data-rv-deck]').forEach((btn) => {
      btn.addEventListener('click', async () => {
        if (this.status.active) return;
        await this.onPatchConfig({ redvineDeck: Number(btn.dataset.rvDeck) });
        this.render();
      });
    });
    host.querySelectorAll<HTMLButtonElement>('[data-mg-game]').forEach((btn) => {
      btn.addEventListener('click', () => {
        const g = btn.dataset.mgGame as MinigameKind | undefined;
        if (g) void this.selectGame(g);
      });
    });

    host.querySelectorAll<HTMLButtonElement>('[data-mg-mode]').forEach((btn) => {
      btn.addEventListener('click', () => {
        const m = btn.dataset.mgMode as MinigameRunMode | undefined;
        if (m) void this.selectMode(m);
      });
    });

    host.querySelector('[data-mg-act="confirm-risk"]')?.addEventListener('click', () => {
      void this.confirmAutoRisk();
    });
    host.querySelector('[data-mg-act="cancel-risk"]')?.addEventListener('click', () => {
      this.confirmRiskOpen = false;
      this.render();
    });
    host.querySelector('[data-mg-act="toggle"]')?.addEventListener('click', () => {
      void this.toggleSession();
    });
    host.querySelector('[data-mg-act="refresh-priv"]')?.addEventListener('click', () => {
      void this.refreshPrivilege();
    });
    host.querySelector('[data-mg-act="relaunch-admin"]')?.addEventListener('click', () => {
      void this.relaunchAsAdmin();
    });
    host.querySelector('[data-mg-act="diagnose"]')?.addEventListener('click', () => {
      void this.runDiagnose();
    });

    const rng = host.querySelector<HTMLInputElement>('#rngCoffeeQteLead');
    const valEl = host.querySelector<HTMLElement>('#mgLeadVal');
    if (rng) {
      rng.addEventListener('input', () => {
        if (valEl) valEl.textContent = `${rng.value} ms`;
      });
      rng.addEventListener('change', () => {
        const ms = Number(rng.value);
        if (Number.isFinite(ms)) {
          void this.onPatchConfig({ coffeeQteLeadMs: Math.round(ms) });
        }
      });
    }
  }
}
