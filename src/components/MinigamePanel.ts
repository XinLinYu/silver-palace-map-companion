import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { getResolvedLocale, t, type MessageKey } from '../i18n';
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
  RedvineAdvice,
  RedvineLibraryEntry,
  RedvineStateSnapshot,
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

const COFFEE_ACTION_KEYS = ['Space', 'Enter', 'F', 'E', 'J', 'K'] as const;

function escapeHtml(raw: string): string {
  return raw
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;');
}

function redvineAdviceSig(a: RedvineAdvice | null): string {
  if (!a) return '';
  const s = a.score;
  return [
    a.action,
    a.item,
    a.slot,
    a.target,
    a.money,
    a.round,
    a.rounds,
    a.shop ? 1 : 0,
    a.reason,
    a.odds ?? '',
    a.cards,
    a.alternative,
    a.applied,
    a.cost ?? '',
    a.balance ?? '',
    a.learned,
    a.order.join(','),
    a.cardOrder?.join(',') ?? '',
    a.cardOrderPoints ?? '',
    s ? `${s.kind}:${s.chips}:${s.mult}:${s.points}:${s.estimated ? 1 : 0}` : '',
  ].join('|');
}

function statusSig(st: MinigameStatusPayload): string {
  const c = st.coffeeStats;
  return [
    st.active ? 1 : 0,
    st.game,
    st.mode,
    st.phaseLabel,
    st.summary,
    st.lastStopReason ?? '',
    st.privilege.gameFound ? 1 : 0,
    st.privilege.canSendInput ? 1 : 0,
    st.privilege.uipiBlocked ? 1 : 0,
    st.privilege.message,
    c ? `${c.ordersCompleted}:${c.heatsDone}:${c.frothTaps}:${c.retries}` : '',
  ].join('|');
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
  private library: RedvineLibraryEntry[] = [];
  private redvineAdvice: RedvineAdvice | null = null;
  private redvineState: RedvineStateSnapshot | null = null;
  private lastAdviceSig = '';
  private lastStateSig = '';
  private lastStatusSig = '';
  private lastStateFetchMs = 0;
  private statePanelOpen = false;
  private libraryOpen = false;
  private confirmResetLib = false;
  private confirmClearOcr = false;
  private errorMsg = '';

  constructor(
    private onPatchConfig: (patch: ConfigPatch) => Promise<void>,
    private notify: (text: string) => void,
    private onStatusActiveChange?: (active: boolean) => void,
  ) {
    void listen<MinigameStatusPayload>(
      'minigame-status-changed',
      (ev) => {
        const prevActive = this.status.active;
        const nextSig = statusSig(ev.payload);
        const hadError = this.errorMsg !== '';
        this.status = ev.payload;
        this.errorMsg = '';
        if (!this.status.active) {
          this.redvineAdvice = null;
          this.redvineState = null;
          this.lastAdviceSig = '';
          this.lastStateSig = '';
        }
        if (prevActive !== this.status.active) {
          this.onStatusActiveChange?.(this.status.active);
        }
        if (this.container && !this.status.active && prevActive && this.status.game === 'redvine') {
          void this.resources(false);
        }
        if (nextSig !== this.lastStatusSig || hadError) {
          this.lastStatusSig = nextSig;
          if (this.container) this.render();
        }
      },
      { target: 'main' },
    );
    void listen<RedvineAdvice | null>(
      'redvine-advice',
      (ev) => {
        const nextSig = redvineAdviceSig(ev.payload);
        if (nextSig === this.lastAdviceSig) return;
        this.lastAdviceSig = nextSig;
        this.redvineAdvice = ev.payload;
        if (!ev.payload) {
          this.redvineState = null;
          this.lastStateSig = '';
        } else if (this.container && this.config?.minigameSelected === 'redvine') {
          const now = Date.now();
          if (now - this.lastStateFetchMs >= 700 || !this.redvineState) {
            this.lastStateFetchMs = now;
            void this.fetchRedvineState();
          }
        }
        if (this.container && this.config?.minigameSelected === 'redvine') {
          const liveSlot = this.container.querySelector<HTMLElement>('[data-rv-live-host]');
          if (liveSlot) {
            liveSlot.innerHTML = this.renderRedvineLiveAdviceHtml();
          } else {
            this.render();
          }
        }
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
    if (config.minigameSelected === 'redvine') {
      void this.resources(false);
      if (this.status.active) void this.fetchRedvineState();
    }
  }

  private bindRedvineStateHost(stateHost: HTMLElement): void {
    const det = stateHost.querySelector<HTMLDetailsElement>('.rv-state-panel');
    det?.addEventListener('toggle', () => {
      this.statePanelOpen = det.open;
    });
    stateHost.querySelectorAll<HTMLButtonElement>('[data-rv-lv-kind]').forEach((btn) => {
      btn.addEventListener('click', () => {
        const kind = Number(btn.dataset.rvLvKind);
        const val = Number(btn.dataset.rvLvVal);
        if (Number.isInteger(kind) && Number.isInteger(val)) {
          void this.overrideRedvineLevel(kind, val);
        }
      });
    });
  }

  private async fetchRedvineState(): Promise<void> {
    try {
      const next = await invoke<RedvineStateSnapshot | null>('redvine_get_state');
      const sig = next
        ? `${next.deck}|${next.remaining}/${next.total}|${next.round}/${next.rounds}|${next.levels.join(',')}|${next.known.map(Number).join('')}`
        : '';
      if (sig === this.lastStateSig) return;
      this.lastStateSig = sig;
      this.redvineState = next;
      if (this.container && this.config?.minigameSelected === 'redvine') {
        const stateHost = this.container.querySelector<HTMLElement>('[data-rv-state-host]');
        if (stateHost) {
          stateHost.innerHTML = this.renderRedvineStatePanelHtml();
          this.bindRedvineStateHost(stateHost);
        } else {
          this.render();
        }
      }
    } catch {
      // Ignore when session already ended
    }
  }

  private async resources(install: boolean): Promise<void> {
    if (this.installing) return;
    const request = ++this.resourceRequest;
    this.downloadPercent = 0;
    this.installing = install;
    this.confirmResetLib = false;
    this.confirmClearOcr = false;
    this.errorMsg = '';
    this.render();
    let unsubscribe: (() => void) | undefined;
    try {
      if (install) {
        unsubscribe = await listen<number>(
          'redvine-download-progress',
          ({ payload }) => {
            this.downloadPercent = Math.min(100, Math.max(0, payload));
            const button = this.container?.querySelector<HTMLButtonElement>('[data-mg-act="install"]');
            if (!button) return;
            button.style.setProperty('--rv-progress', `${this.downloadPercent}%`);
            button.textContent = `${t(this.downloadPercent >= 99 ? 'minigame.rv.checking' : 'minigame.rv.installing')} ${this.downloadPercent}%`;
          },
          { target: 'main' },
        );
      }
      const ready = await invoke<boolean>('redvine_resources', { install });
      if (request !== this.resourceRequest) return;
      this.resourcesReady = ready;
      this.library = await invoke<RedvineLibraryEntry[]>('redvine_library').catch(() => []);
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

  private async resetRedvineLibrary(onlyBlocked: boolean): Promise<void> {
    if (this.status.active) return;
    this.confirmClearOcr = false;
    if (!onlyBlocked && !this.confirmResetLib) {
      this.confirmResetLib = true;
      this.render();
      return;
    }
    this.confirmResetLib = false;
    this.errorMsg = '';
    try {
      const removed = await invoke<number>('redvine_reset_library', { onlyBlocked });
      this.library = await invoke<RedvineLibraryEntry[]>('redvine_library').catch(() => []);
      this.notify(
        onlyBlocked
          ? t('minigame.rv.unblockedToast', { count: removed })
          : t('minigame.rv.resetLibToast'),
      );
    } catch (err) {
      this.errorMsg = String(err);
    } finally {
      this.render();
    }
  }

  private async clearRedvineOcr(): Promise<void> {
    if (this.status.active) return;
    this.confirmResetLib = false;
    if (!this.confirmClearOcr) {
      this.confirmClearOcr = true;
      this.render();
      return;
    }
    this.confirmClearOcr = false;
    this.errorMsg = '';
    try {
      await invoke<number>('redvine_clear_ocr');
      this.notify(t('minigame.rv.clearOcrToast'));
      await this.resources(false);
    } catch (err) {
      this.errorMsg = String(err);
      this.render();
    }
  }

  private async overrideRedvineLevel(kind: number, level: number): Promise<void> {
    if (!this.status.active) return;
    const clamped = Math.max(1, Math.min(99, level));
    try {
      await invoke('redvine_override_level', { kind, level: clamped });
      if (this.redvineState) {
        const nextLevels = [...this.redvineState.levels];
        const nextKnown = [...this.redvineState.known];
        nextLevels[kind] = clamped;
        nextKnown[kind] = true;
        this.redvineState = { ...this.redvineState, levels: nextLevels, known: nextKnown };
        this.render();
      }
    } catch (err) {
      this.errorMsg = String(err);
      this.render();
    }
  }

  public unmount(): void {
    this.container = null;
  }

  public async refreshStatus(): Promise<void> {
    try {
      this.status = await invoke<MinigameStatusPayload>('get_minigame_status');
      this.onStatusActiveChange?.(this.status.active);
      if (this.status.active && this.status.game === 'redvine') {
        void this.fetchRedvineState();
      }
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
    this.confirmResetLib = false;
    this.confirmClearOcr = false;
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
    this.confirmResetLib = false;
    this.confirmClearOcr = false;
    this.errorMsg = '';
    this.render();
    try {
      if (this.status.active) {
        this.status = await invoke<MinigameStatusPayload>('stop_minigame_session');
      } else {
        const game = this.config.minigameSelected ?? 'coffee';
        const mode =
          (this.config.minigameAutoRiskAccepted ?? true) && this.config.minigameMode === 'autoExecute'
            ? 'autoExecute'
            : 'visualHint';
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

  private renderRedvineLiveAdviceHtml(): string {
    const a = this.redvineAdvice;
    if (!this.status.active || this.status.game !== 'redvine' || !a || a.action === 'wait') {
      return '';
    }
    const label = (key: string) => escapeHtml(t(('minigame.rv.' + key) as MessageKey));
    const num = (n: number) => n.toLocaleString(getResolvedLocale(), { maximumFractionDigits: 3 });
    const isSell = a.action === 'sell' || a.action === 'sellSeal';
    const name = isSell ? a.alternative : a.item;
    const slot = ['wax', 'contact', 'sell', 'sellSeal'].includes(a.action) ? ` #${a.slot + 1}` : '';
    const s = a.score;
    const roundMeta = a.shop
      ? t('minigame.rv.shop')
      : a.round
        ? `${a.round} / ${a.rounds}`
        : '';
    const cardOrderHtml =
      a.cardOrder && a.cardOrder.length > 0 && a.cardOrderPoints != null
        ? `<div class="rv-panel-sub">${escapeHtml(t('minigame.rv.cardOrderHint', { points: num(a.cardOrderPoints) }))}</div>`
        : '';
    return `<div class="mg-status-card is-running rv-live-card">
      <div class="mg-status-head">
        <strong>${escapeHtml(t('minigame.rv.liveAdviceTitle'))}</strong>
        ${roundMeta ? `<span class="mg-badge">${escapeHtml(roundMeta)}</span>` : ''}
      </div>
      <div class="rv-panel-action"><strong>${label(a.action)}${slot} ${escapeHtml(name)}</strong></div>
      ${a.cards ? `<div class="rv-panel-cards">${escapeHtml(a.cards)}</div>` : ''}
      ${a.order.length ? `<div class="rv-panel-cards">${a.order.map((i) => i + 1).join(' → ')}</div>` : ''}
      ${cardOrderHtml}
      ${
        s
          ? `<div class="rv-panel-formula"><span>${escapeHtml(t('minigame.rv.type').split('|')[s.kind])} · ${num(s.chips)} × ${num(s.mult)}</span><strong>${s.estimated ? '≈' : ''}${num(s.points)}</strong></div>`
          : ''
      }
      ${a.target ? `<div class="rv-panel-sub">${label('remaining')} ${num(a.target)}</div>` : ''}
      ${a.reason ? `<div class="rv-panel-sub">${label(a.reason)} ${isSell ? escapeHtml(a.item) : ''}${a.odds != null ? ` ≈${a.odds}%` : ''}</div>` : ''}
      ${a.applied ? `<div class="rv-panel-sub">${label('updated')} · ${escapeHtml(a.applied)}</div>` : ''}
    </div>`;
  }

  private renderRedvineStatePanelHtml(): string {
    const st = this.redvineState;
    if (!this.status.active || this.status.game !== 'redvine' || !st) {
      return '';
    }
    const typeNames = t('minigame.rv.type').split('|');
    const deckNames = t('minigame.rv.decks').split('|');
    const deckLabel = deckNames[st.deck] ?? st.deckName;
    const rows = typeNames
      .map((name, idx) => {
        const lv = st.levels[idx] ?? 1;
        const known = st.known[idx] ?? false;
        return `<div class="rv-level-row">
          <span class="rv-level-name">${escapeHtml(name)}${known ? '' : ` <em>(${escapeHtml(t('minigame.rv.levelUnverified'))})</em>`}</span>
          <div class="rv-level-ctrl">
            <button type="button" class="rv-lv-btn" data-rv-lv-kind="${idx}" data-rv-lv-val="${Math.max(1, lv - 1)}" ${lv <= 1 ? 'disabled' : ''}>−</button>
            <span class="rv-lv-val">Lv.${lv}</span>
            <button type="button" class="rv-lv-btn" data-rv-lv-kind="${idx}" data-rv-lv-val="${Math.min(99, lv + 1)}">+</button>
          </div>
        </div>`;
      })
      .join('');
    return `<details class="rv-state-panel" ${this.statePanelOpen ? 'open' : ''}>
      <summary>${escapeHtml(t('minigame.rv.stateTitle'))} · ${escapeHtml(deckLabel)} · ${escapeHtml(t('minigame.rv.deckRemain', { remaining: st.remaining, total: st.total }))}</summary>
      <div class="rv-level-list">${rows}</div>
    </details>`;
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
    const actionKey = cfg.coffeeActionKey || 'Space';
    const autoSelect = cfg.coffeeAutoSelect ?? true;
    const autoHeat = cfg.coffeeAutoHeat ?? true;
    const autoFroth = cfg.coffeeAutoFroth ?? true;
    const hkToggle = cfg.hotkeyMinigameToggle || 'Alt+G';
    const hkStop = cfg.hotkeyMinigameStop || 'Alt+F10';
    const priv = this.status.privilege;
    const isRedVine = selectedGame === 'redvine';
    const paused = !this.status.active && this.status.phaseLabel === '已暂停';
    const blockedCount = this.library.filter((e) => e.blocked).length;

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

    const stats = this.status.game === 'coffee' ? this.status.coffeeStats : null;
    const statsHtml =
      stats &&
      (this.status.active ||
        stats.ordersCompleted > 0 ||
        stats.heatsDone > 0 ||
        stats.frothTaps > 0 ||
        stats.retries > 0)
        ? `<div class="mg-stats-line">${escapeHtml(
            t('minigame.coffee.statsLine', {
              orders: stats.ordersCompleted,
              heats: stats.heatsDone,
              froth: stats.frothTaps,
              retries: stats.retries,
            }),
          )}</div>`
        : '';

    const modeDescKey: MessageKey = isRedVine
      ? activeMode === 'autoExecute'
        ? 'minigame.rv.modeAutoDesc'
        : 'minigame.rv.modeHintDesc'
      : activeMode === 'autoExecute'
        ? 'minigame.modeAutoDesc'
        : 'minigame.modeHintDesc';

    const privHtml = `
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
    `;

    const rvSummaryText = this.status.active
      ? REDVINE_ACTION_KEYS.has(this.status.summary)
        ? t(('minigame.rv.' + this.status.summary) as MessageKey)
        : coffeeText(this.status.summary)
      : this.status.game === 'redvine' && this.status.lastStopReason
        ? coffeeText(this.status.lastStopReason)
        : this.resourcesReady
          ? t('minigame.rv.ready')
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
        <small class="mg-hint">${escapeHtml(t(modeDescKey))}</small>
      </div>

      ${riskBoxHtml}

      ${
        isRedVine
          ? `<div class="mg-section">
              <div class="mg-label">${escapeHtml(t('minigame.rv.deck'))}</div>
              <div class="rv-decks">${t('minigame.rv.decks')
                .split('|')
                .map(
                  (name, i) =>
                    `<button type="button" class="${(cfg.redvineDeck ?? 0) === i ? 'chosen' : ''}" data-rv-deck="${i}" ${this.status.active ? 'disabled' : ''}>${escapeHtml(name)}</button>`,
                )
                .join('')}</div>
              <div data-rv-live-host>${this.renderRedvineLiveAdviceHtml()}</div>
              <div data-rv-state-host>${this.renderRedvineStatePanelHtml()}</div>
              ${
                this.library.length
                  ? `<details class="rv-library" ${this.libraryOpen ? 'open' : ''}>
                <summary>${escapeHtml(t('minigame.rv.library'))} · ${this.library.filter((e) => e.confirmed).length} / ${this.library.length}</summary>
                <div class="rv-lib-actions sp-row">
                  ${
                    blockedCount > 0
                      ? `<button type="button" data-mg-act="rv-unblock" ${this.status.active ? 'disabled' : ''}>${iconHtml('rotateCcw', 13)}<span>${escapeHtml(t('minigame.rv.unblockBtn'))} (${blockedCount})</span></button>`
                      : ''
                  }
                  <button type="button" class="${this.confirmResetLib ? 'chosen' : ''}" data-mg-act="rv-reset-lib" ${this.status.active ? 'disabled' : ''}>${iconHtml('trash2', 13)}<span>${escapeHtml(t(this.confirmResetLib ? 'minigame.rv.resetLibConfirm' : 'minigame.rv.resetLibBtn'))}</span></button>
                </div>
                ${this.library
                  .map(
                    (entry) => `<div><strong>${entry.confirmed ? '✓' : '·'} ${escapeHtml(entry.name)}${entry.blocked ? ` <span class="rv-blocked-pill">${escapeHtml(t('minigame.rv.blockedTag'))}</span>` : ''}</strong>
                  <small>${escapeHtml(t('minigame.rv.uses'))} ${entry.uses}</small>
                  <p>${escapeHtml(entry.detail)}</p></div>`,
                  )
                  .join('')}
              </details>`
                  : ''
              }
              <div class="mg-status-card ${this.status.active ? 'is-running' : ''}" role="status">
                <div class="mg-status-head"><strong>${escapeHtml(t('minigame.gameRedVine'))}</strong>
                  <span class="mg-badge ${this.status.active ? 'is-running' : ''}">${escapeHtml(
                    this.status.active
                      ? t('minigame.runningBadge')
                      : paused
                        ? t('minigame.coffee.paused')
                        : t(activeMode === 'autoExecute' ? 'minigame.modeAutoShort' : 'minigame.modeHintShort'),
                  )}</span></div>
                ${escapeHtml(rvSummaryText)}
              </div>
              <div class="sp-row">
                ${
                  !this.resourcesReady && !this.status.active
                    ? `<button type="button" class="chosen rv-download" data-mg-act="install" aria-busy="${this.installing}" style="--rv-progress:${this.downloadPercent}%" ${this.installing ? 'disabled' : ''}>${this.installing ? escapeHtml(t(this.downloadPercent >= 99 ? 'minigame.rv.checking' : 'minigame.rv.installing')) + ' ' + this.downloadPercent + '%' : escapeHtml(t('minigame.rv.download'))}</button>`
                    : `<button type="button" class="${this.status.active ? '' : 'chosen'}" data-mg-act="toggle" ${this.toggleBusy ? 'disabled' : ''}>${escapeHtml(t(this.status.active ? 'minigame.stopBtn' : paused ? 'minigame.coffee.resume' : 'minigame.startBtn', { key: hkToggle }))}</button>
                     <button type="button" data-mg-act="diagnose" ${this.diagBusy || this.status.active ? 'disabled' : ''}>${escapeHtml(t(this.diagBusy ? 'minigame.diagnosingBtn' : 'minigame.diagnoseBtn'))}</button>`
                }
              </div>
              ${privHtml}
              ${
                this.resourcesReady && !this.status.active
                  ? `<div class="sp-row">
                      <button type="button" class="${this.confirmClearOcr ? 'chosen' : ''}" data-mg-act="rv-clear-ocr">${iconHtml('trash2', 13)}<span>${escapeHtml(t(this.confirmClearOcr ? 'minigame.rv.clearOcrConfirm' : 'minigame.rv.clearOcrBtn'))}</span></button>
                    </div>`
                  : ''
              }
              ${diagHtml}
              <div class="mg-hotkey-foot">${escapeHtml(t('minigame.hotkeyFoot', { toggle: hkToggle, stop: hkStop }))}</div>
            </div>`
          : `
      ${
        activeMode === 'autoExecute'
          ? `<div class="mg-section">
              <div class="mg-label">${escapeHtml(t('minigame.coffee.stagesLabel'))}</div>
              <div class="mg-stage-grid">
                <button type="button" class="${autoSelect ? 'chosen' : ''}" data-mg-stage="select" ${this.status.active ? 'disabled' : ''}>${escapeHtml(t('minigame.coffee.stageSelect'))}</button>
                <button type="button" class="${autoHeat ? 'chosen' : ''}" data-mg-stage="heat" ${this.status.active ? 'disabled' : ''}>${escapeHtml(t('minigame.coffee.stageHeat'))}</button>
                <button type="button" class="${autoFroth ? 'chosen' : ''}" data-mg-stage="froth" ${this.status.active ? 'disabled' : ''}>${escapeHtml(t('minigame.coffee.stageFroth'))}</button>
              </div>
              <small class="mg-hint">${escapeHtml(
                !autoSelect && !autoHeat && !autoFroth
                  ? t('minigame.coffee.allStagesOffWarn')
                  : t('minigame.coffee.stagesHint'),
              )}</small>
            </div>`
          : ''
      }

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
        ${statsHtml}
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

      <div class="mg-section">
        <div class="mg-label">${escapeHtml(t('minigame.coffee.actionKeyLabel'))}</div>
        <div class="mg-key-grid">${COFFEE_ACTION_KEYS.map(
          (k) =>
            `<button type="button" class="${actionKey === k ? 'chosen' : ''}" data-mg-key="${k}" ${this.status.active ? 'disabled' : ''}>${k}</button>`,
        ).join('')}</div>
        <small class="mg-hint">${escapeHtml(t('minigame.coffee.actionKeyDesc'))}</small>
      </div>

      ${privHtml}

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

    const stateHost = host.querySelector<HTMLElement>('[data-rv-state-host]');
    if (stateHost) {
      this.bindRedvineStateHost(stateHost);
    }
    host.querySelector<HTMLDetailsElement>('.rv-library')?.addEventListener('toggle', (ev) => {
      this.libraryOpen = (ev.currentTarget as HTMLDetailsElement).open;
    });

    host.querySelector('[data-mg-act="install"]')?.addEventListener('click', () => void this.resources(true));
    host.querySelector('[data-mg-act="rv-unblock"]')?.addEventListener('click', () => {
      void this.resetRedvineLibrary(true);
    });
    host.querySelector('[data-mg-act="rv-reset-lib"]')?.addEventListener('click', () => {
      void this.resetRedvineLibrary(false);
    });
    host.querySelector('[data-mg-act="rv-clear-ocr"]')?.addEventListener('click', () => {
      void this.clearRedvineOcr();
    });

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

    host.querySelectorAll<HTMLButtonElement>('[data-mg-stage]').forEach((btn) => {
      btn.addEventListener('click', async () => {
        if (this.status.active || !this.config) return;
        const stage = btn.dataset.mgStage;
        if (stage === 'select') {
          await this.onPatchConfig({ coffeeAutoSelect: !(this.config.coffeeAutoSelect ?? true) });
        } else if (stage === 'heat') {
          await this.onPatchConfig({ coffeeAutoHeat: !(this.config.coffeeAutoHeat ?? true) });
        } else if (stage === 'froth') {
          await this.onPatchConfig({ coffeeAutoFroth: !(this.config.coffeeAutoFroth ?? true) });
        }
      });
    });

    host.querySelectorAll<HTMLButtonElement>('[data-mg-key]').forEach((btn) => {
      btn.addEventListener('click', async () => {
        if (this.status.active) return;
        const key = btn.dataset.mgKey;
        if (key) {
          await this.onPatchConfig({ coffeeActionKey: key });
        }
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
