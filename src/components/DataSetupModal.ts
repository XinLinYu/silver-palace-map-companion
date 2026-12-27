import { invoke } from '@tauri-apps/api/core';
import { open, save } from '@tauri-apps/plugin-dialog';
import { activeBackendLabel, diagnosticStageLabel, roiSourceLabel } from '../diagnosticLabels';
import { getResolvedLocale, t, type MessageKey } from '../i18n';
import { githubMarkSvg, iconHtml, settingsSolidIconSvg, type SettingsSolidIconName } from '../icons';
import { CustomSelect, type CustomSelectOption } from './CustomSelect';
import type {
  AccentPreset,
  AppConfig,
  CaptureBackendMode,
  CollapseMode,
  DownloadProgress,
  ElevationFilter,
  HotkeyProbeResult,
  HudDeferredMode,
  HudHotkeyModifier,
  LocalePreference,
  PackData,
  PackUpdateStatusPayload,
  ProgressSummary,
  QuickPeekMode,
  ThemeMode,
  TrackingDiagnosticSnapshot,
  UpdateStatusPayload,
} from '../types';

export type SettingsTabId = 'overlay' | 'display' | 'tracking' | 'keys' | 'data';

export interface DataSetupModalCallbacks {
  onClose: () => void;
  onOpenFeatureGuide: () => void;
  onDownloadOnlinePack: () => Promise<void>;
  onCheckPackUpdate: () => Promise<void>;
  onInstallPackUpdate: () => Promise<void>;
  onSelectLocalPackDir: (dirPath: string) => Promise<void>;
  onCheckAppUpdate: () => Promise<void>;
  onInstallAppUpdate: () => Promise<void>;
  onChangeThemeMode: (mode: ThemeMode) => void;
  onChangeAccentPreset: (preset: AccentPreset) => void;
  onChangeUiScale: (scale: number) => void;
  onChangeCaptureBackend: (mode: CaptureBackendMode) => Promise<void>;
  onOpenDiagnosticModal: () => void;
  onSaveHotkeys: (
    hotkeyToggle: string,
    hotkeySync: string,
    hotkeyFindNearest: string,
    hotkeyQuickPeek: string,
    alwaysOnTop: boolean,
    hotkeyMinigameToggle?: string,
    hotkeyMinigameStop?: string,
  ) => Promise<void>;
  onChangeQuickPeekMode: (mode: QuickPeekMode) => void;
  onChangeLocale: (locale: LocalePreference) => void;
  onOpenProjectGithub: () => void;
  onToggleAlwaysOnTop: (alwaysOnTop: boolean) => void;
  onChangeCollapseMode: (mode: CollapseMode) => void;
  onToggleRadarRotate: (rotate: boolean) => void;
  onChangeRadarOpacity: (opacity: number) => void;
  onResetRadarGeometry: () => Promise<void>;
  onToggleHudEnabled: (enabled: boolean) => void;
  onChangeHudRadiusFrac: (frac: number) => void;
  onChangeHudMaxItems: (maxItems: number) => void;
  onToggleNavAutoNext: (enabled: boolean) => void;
  onChangeHudDeferredMode: (mode: HudDeferredMode) => void;
  onToggleHudDualScreen: (enabled: boolean) => void;
  onToggleHudHotkeyEnabled: (enabled: boolean) => void;
  onChangeHudHotkeyModifier: (modifier: HudHotkeyModifier) => void;
  onResetHudGeometry: () => Promise<void>;
  onToggleShowElevationBadges: (show: boolean) => void;
  onChangeElevationFilter: (filter: ElevationFilter) => void;
  onToggleLiveTrack: (enabled: boolean) => void;
  onToggleShowTrail: (show: boolean) => void;
  onChangeTrailWindow: (minutes: number) => void;
  onToggleAutoSync: (enabled: boolean) => void;
  onChangeWindowOpacity: (val: number) => void;
  onClearTrail: () => void;
  onHideToTray: () => void;
  onExportProgressToFile: (filePath: string) => Promise<void>;
  onImportProgressFromFile: (filePath: string) => Promise<void>;
  onRestoreBackup: (index: number) => Promise<void>;
  onResetProgress: () => Promise<void>;
}

export interface DataSetupModalRenderOpts {
  visible: boolean;
  config: AppConfig;
  pack: PackData | null;
  progress: ProgressSummary;
  elevationFilter: ElevationFilter;
  isUndergroundView: boolean;
  downloading: boolean;
  downloadProgress: DownloadProgress | null;
  packUpdateStatus: PackUpdateStatusPayload;
  updateStatus: UpdateStatusPayload;
  diagnostic: TrackingDiagnosticSnapshot | null;
  errorMessage: string | null;
  hotkeyWarning: string | null;
  hudHotkeyWarning: string | null;
  instant?: boolean;
}

type HotkeyRole = 'toggle' | 'sync' | 'findNearest' | 'quickPeek' | 'minigameToggle' | 'minigameStop';

const ACCENT_PRESETS: Array<{ id: AccentPreset; labelKey: MessageKey; swatch: string }> = [
  { id: 'cobalt', labelKey: 'settings.accentCobalt', swatch: '#3b82f6' },
  { id: 'silver-teal', labelKey: 'settings.accentSilverTeal', swatch: '#14b8a6' },
  { id: 'amber', labelKey: 'settings.accentAmber', swatch: '#c98a2c' },
  { id: 'emerald', labelKey: 'settings.accentEmerald', swatch: '#10a37f' },
  { id: 'violet', labelKey: 'settings.accentViolet', swatch: '#7c6df0' },
  { id: 'rose', labelKey: 'settings.accentRose', swatch: '#d95872' },
];

const SETTINGS_TABS: Array<{ id: SettingsTabId; labelKey: MessageKey; icon: SettingsSolidIconName; tone: string }> = [
  { id: 'overlay', labelKey: 'settings.tabOverlay', icon: 'overlay', tone: 'blue' },
  { id: 'display', labelKey: 'settings.tabDisplay', icon: 'display', tone: 'teal' },
  { id: 'tracking', labelKey: 'settings.tabTracking', icon: 'tracking', tone: 'emerald' },
  { id: 'keys', labelKey: 'settings.tabKeys', icon: 'keys', tone: 'violet' },
  { id: 'data', labelKey: 'settings.tabData', icon: 'data', tone: 'amber' },
];

export class DataSetupModal {
  private el: HTMLElement;
  private callbacks: DataSetupModalCallbacks;
  private activeTab: SettingsTabId = 'overlay';
  private confirmReset = false;
  private wasOpen = false;
  private closeTimer: number | null = null;
  private rangeDebounceTimer: number | null = null;
  private activeSliderId: string | null = null;
  private activeSliderCleanup: (() => void) | null = null;
  private pendingRenderAfterSlide = false;

  private lastOpts: DataSetupModalRenderOpts | null = null;
  private recordingRole: HotkeyRole | null = null;
  private recordingProbing = false;
  private recordingPreview: string | null = null;
  private recorderError: string | null = null;
  private recorderConflictRole: HotkeyRole | null = null;
  private recorderSuccessMsg: string | null = null;
  private hudInlineError: string | null = null;
  private keydownListener: ((e: KeyboardEvent) => void) | null = null;
  private blurListener: (() => void) | null = null;
  private selects: CustomSelect[] = [];

  constructor(container: HTMLElement, callbacks: DataSetupModalCallbacks) {
    this.el = container;
    this.callbacks = callbacks;
  }

  private destroySelects(): void {
    for (const sel of this.selects) {
      sel.destroy();
    }
    this.selects = [];
  }

  private mountSelect(
    id: string,
    title: string,
    options: CustomSelectOption[],
    value: string,
    onSelect: (val: string) => void,
    disabled = false,
  ): void {
    const el = this.el.querySelector<HTMLElement>(`#${id}`);
    if (!el) return;
    const sel = new CustomSelect(el, {
      ariaLabel: title,
      title,
      portal: true,
      align: 'end',
      matchTriggerWidth: true,
      menuMinWidth: 168,
      onSelect,
    });
    sel.setOptions(
      [{ options }],
      options.map((o) => `${o.value}:${o.label}:${o.disabled ? 1 : 0}`).join('|'),
    );
    sel.setValue(value);
    sel.setDisabled(disabled);
    this.selects.push(sel);
  }

  public setActiveTab(tab: SettingsTabId): void {
    this.activeTab = tab;
  }

  public isRecordingHotkey(): boolean {
    return this.recordingRole !== null;
  }

  public setHudInlineError(msg: string | null): void {
    this.hudInlineError = msg;
    if (this.lastOpts && this.wasOpen) {
      this.render(this.lastOpts);
    }
  }

  public cancelRecording(silent = false): void {
    if (this.recordingRole === null) return;
    this.recordingRole = null;
    this.recordingProbing = false;
    this.recordingPreview = null;
    this.detachRecorderListeners();
    void invoke('set_hotkey_recording_suspended', { suspended: false }).catch(() => {});
    if (!silent && this.lastOpts && this.wasOpen) {
      this.render(this.lastOpts);
    }
  }

  private detachRecorderListeners(): void {
    if (this.keydownListener) {
      window.removeEventListener('keydown', this.keydownListener, true);
      this.keydownListener = null;
    }
    if (this.blurListener) {
      window.removeEventListener('blur', this.blurListener);
      this.blurListener = null;
    }
  }

  private startRecording(role: HotkeyRole): void {
    if (this.recordingRole === role) {
      this.cancelRecording();
      return;
    }
    if (this.recordingRole !== null) {
      this.detachRecorderListeners();
    } else {
      void invoke('set_hotkey_recording_suspended', { suspended: true }).catch(() => {});
    }
    this.recordingRole = role;
    this.recordingPreview = null;
    this.recorderError = null;
    this.recorderConflictRole = null;
    this.recorderSuccessMsg = null;

    this.keydownListener = (ev: KeyboardEvent) => {
      if (this.recordingRole === null) return;
      ev.preventDefault();
      ev.stopPropagation();
      ev.stopImmediatePropagation();

      if (ev.repeat || this.recordingProbing) return;

      if (ev.key === 'Escape') {
        this.cancelRecording();
        return;
      }

      if (ev.metaKey || ev.key === 'Meta' || ev.code === 'MetaLeft' || ev.code === 'MetaRight') {
        this.recorderError = t('settings.hkErrWin');
        this.recorderConflictRole = this.recordingRole;
        this.recordingPreview = null;
        if (this.lastOpts) this.render(this.lastOpts);
        return;
      }

      const modPrefix = buildModifierParts(ev);
      if (isModifierOnlyEvent(ev)) {
        this.recordingPreview = modPrefix.length > 0 ? `${modPrefix.join('+')}+...` : null;
        this.patchRecorderPreviewInPlace();
        return;
      }

      const mainKey = extractCanonicalMainKey(ev);
      if (!mainKey) {
        this.recorderError = t('settings.hkErrUnsupported');
        this.recorderConflictRole = this.recordingRole;
        if (this.lastOpts) this.render(this.lastOpts);
        return;
      }

      const isFnKey = /^F([1-9]|1[0-2])$/.test(mainKey);
      if (modPrefix.length === 0 && !isFnKey) {
        this.recorderError = t('settings.hkErrNeedMod');
        this.recorderConflictRole = this.recordingRole;
        this.recordingPreview = null;
        if (this.lastOpts) this.render(this.lastOpts);
        return;
      }

      const candidateSpec = modPrefix.length > 0 ? `${modPrefix.join('+')}+${mainKey}` : mainKey;
      if (
        candidateSpec === 'Alt+F4' ||
        candidateSpec === 'Alt+Tab' ||
        candidateSpec === 'Alt+Space' ||
        candidateSpec === 'Shift+Alt+Tab'
      ) {
        this.recorderError = t('settings.hkErrReserved');
        this.recorderConflictRole = this.recordingRole;
        this.recordingPreview = null;
        if (this.lastOpts) this.render(this.lastOpts);
        return;
      }

      const activeRole = this.recordingRole;
      void this.verifyAndCommitRecordedHotkey(activeRole, candidateSpec);
    };

    this.blurListener = () => {
      this.cancelRecording();
    };

    window.addEventListener('keydown', this.keydownListener, true);
    window.addEventListener('blur', this.blurListener);

    if (this.lastOpts) {
      this.render(this.lastOpts);
    }
  }

  private patchRecorderPreviewInPlace(): void {
    const role = this.recordingRole;
    if (!role) return;
    const btn = this.el.querySelector<HTMLElement>(`[data-hotkey-recorder="${role}"] .hk-rec-key`);
    if (btn) {
      btn.textContent = this.recordingPreview ?? t('settings.hkPressPrompt');
    }
  }

  private async verifyAndCommitRecordedHotkey(role: HotkeyRole, spec: string): Promise<void> {
    const opts = this.lastOpts;
    if (!opts || this.recordingProbing) return;
    this.recordingProbing = true;

    let probe: HotkeyProbeResult;
    try {
      probe = await invoke<HotkeyProbeResult>('probe_primary_hotkey', {
        spec,
        role,
        peerSpec: null,
      });
    } catch (err) {
      this.recordingProbing = false;
      if (!this.wasOpen || this.recordingRole !== role) return;
      this.recorderError = t('settings.hkErrProbe', { err: String(err) });
      this.recorderConflictRole = role;
      this.recordingPreview = null;
      this.render(this.lastOpts ?? opts);
      return;
    }

    if (!this.wasOpen || this.recordingRole !== role) {
      this.recordingProbing = false;
      return;
    }

    if (!probe.ok || !probe.canonical) {
      this.recordingProbing = false;
      this.recorderError = probe.error ?? t('settings.hkErrUnavailable');
      this.recorderConflictRole = role;
      this.recordingPreview = null;
      this.render(this.lastOpts ?? opts);
      return;
    }

    const canonical = probe.canonical;
    this.recordingRole = null;
    this.recordingProbing = false;
    this.recordingPreview = null;
    this.recorderError = null;
    this.recorderConflictRole = null;
    this.hudInlineError = null;
    this.detachRecorderListeners();

    const nextToggle = role === 'toggle' ? canonical : opts.config.hotkeyToggle;
    const nextSync = role === 'sync' ? canonical : opts.config.hotkeySync;
    const nextFind = role === 'findNearest' ? canonical : opts.config.hotkeyFindNearest;
    const nextPeek = role === 'quickPeek' ? canonical : (opts.config.hotkeyQuickPeek || 'Alt+Q');
    const nextMgToggle =
      role === 'minigameToggle' ? canonical : (opts.config.hotkeyMinigameToggle || 'Alt+G');
    const nextMgStop =
      role === 'minigameStop' ? canonical : (opts.config.hotkeyMinigameStop || 'Alt+F10');

    try {
      await this.callbacks.onSaveHotkeys(
        nextToggle,
        nextSync,
        nextFind,
        nextPeek,
        opts.config.alwaysOnTop,
        nextMgToggle,
        nextMgStop,
      );
      this.recorderSuccessMsg = t('settings.hkSaved', { key: canonical });
      if (this.lastOpts && this.wasOpen) {
        this.render(this.lastOpts);
      }
    } catch (err) {
      this.recorderError = String(err);
      this.recorderConflictRole = role;
      if (this.lastOpts && this.wasOpen) {
        this.render(this.lastOpts);
      }
    } finally {
      void invoke('set_hotkey_recording_suspended', { suspended: false }).catch(() => {});
    }
  }

  private async resetDefaultHotkeys(): Promise<void> {
    const opts = this.lastOpts;
    if (!opts) return;
    this.cancelRecording(true);
    this.recorderError = null;
    this.recorderConflictRole = null;
    try {
      await this.callbacks.onSaveHotkeys(
        'Alt+M',
        'Alt+S',
        'Alt+N',
        'Alt+Q',
        opts.config.alwaysOnTop,
        'Alt+G',
        'Alt+F10',
      );
      this.recorderSuccessMsg = t('settings.hkRestored');
      if (this.lastOpts && this.wasOpen) {
        this.render(this.lastOpts);
      }
    } catch (err) {
      this.recorderError = String(err);
      if (this.lastOpts && this.wasOpen) {
        this.render(this.lastOpts);
      }
    }
  }

  public updatePackProgressInPlace(progress: DownloadProgress | null): boolean {
    if (!this.wasOpen || this.el.hidden || !progress) return false;
    const textEl = this.el.querySelector<HTMLElement>('#packDlStageText');
    const pctEl = this.el.querySelector<HTMLElement>('#packDlPctText');
    const fillEl = this.el.querySelector<HTMLElement>('#packDlProgressFill');
    if (!textEl || !pctEl || !fillEl) return false;
    const pct = progress.total > 0 ? Math.round((progress.current / progress.total) * 100) : 0;
    textEl.textContent = `${progress.stage} · ${progress.file}`;
    pctEl.textContent = `${pct}%`;
    fillEl.style.width = `${pct}%`;
    return true;
  }

  public updateAppDownloadInPlace(status: UpdateStatusPayload): boolean {
    if (!this.wasOpen || this.el.hidden || status.state !== 'downloading') return false;
    const metaEl = this.el.querySelector<HTMLElement>('#appUpdDlText');
    const pctEl = this.el.querySelector<HTMLElement>('#appUpdDlPct');
    const fillEl = this.el.querySelector<HTMLElement>('#appUpdDlFill');
    if (!metaEl || !pctEl || !fillEl) return false;
    const ver = status.latestVersion ? `v${status.latestVersion.replace(/^v/i, '')}` : '';
    metaEl.textContent = t('settings.appVersionDownloading', {
      ver: ver || 'v1.3.3',
      pct: status.progressPct,
    });
    pctEl.textContent = `${status.progressPct}%`;
    fillEl.style.width = `${status.progressPct}%`;
    return true;
  }

  public render(opts: DataSetupModalRenderOpts): void {
    this.lastOpts = opts;
    const {
      visible,
      config,
      pack,
      updateStatus,
      instant = false,
    } = opts;

    if (!visible) {
      this.destroySelects();
      this.confirmReset = false;
      if (this.activeSliderCleanup) {
        this.activeSliderCleanup();
        this.activeSliderCleanup = null;
      }
      this.activeSliderId = null;
      this.pendingRenderAfterSlide = false;
      this.cancelRecording(true);
      this.recorderError = null;
      this.recorderConflictRole = null;
      this.recorderSuccessMsg = null;
      this.hudInlineError = null;
      if (this.closeTimer !== null) {
        window.clearTimeout(this.closeTimer);
        this.closeTimer = null;
      }
      if (!this.wasOpen || this.el.hidden || instant) {
        this.wasOpen = false;
        this.el.hidden = true;
        this.el.innerHTML = '';
        return;
      }
      this.wasOpen = false;
      const backdrop = this.el.querySelector('.modal-backdrop');
      backdrop?.classList.remove('is-open');
      backdrop?.classList.add('is-closing');
      this.closeTimer = window.setTimeout(() => {
        this.el.hidden = true;
        this.el.innerHTML = '';
        this.closeTimer = null;
      }, 180);
      return;
    }

    if (this.closeTimer !== null) {
      window.clearTimeout(this.closeTimer);
      this.closeTimer = null;
    }
    const justOpened = !this.wasOpen || this.el.hidden;
    // Never destroy the DOM while the user is actively dragging a range slider; defer re-render until release!
    if (!justOpened && this.activeSliderId) {
      this.pendingRenderAfterSlide = true;
      return;
    }
    if (justOpened && !pack) {
      this.activeTab = 'data';
    }
    const savedScrollTop = justOpened
      ? 0
      : (this.el.querySelector('.ios-settings-pane')?.scrollTop ?? 0);

    this.wasOpen = true;
    this.el.hidden = false;

    const curVer = `v${updateStatus.currentVersion.replace(/^v/i, '')}`;
    const navHtml = SETTINGS_TABS.map((tab) => {
      const active = this.activeTab === tab.id;
      const lbl = t(tab.labelKey);
      return `
        <button type="button" class="ios-nav-item ${active ? 'active' : ''}" data-settings-tab="${tab.id}">
          <span class="ios-nav-icon is-${tab.tone}">${settingsSolidIconSvg(tab.icon, 18)}</span>
          <span class="ios-nav-label">${escapeHtml(lbl)}</span>
        </button>
      `;
    }).join('');

    const activeTabDef = SETTINGS_TABS.find((tab) => tab.id === this.activeTab);
    const activeTabTitle = activeTabDef ? t(activeTabDef.labelKey) : t('settings.title');
    const paneHtml = this.renderActiveTabPane(opts);
    this.destroySelects();

    this.el.innerHTML = `
      <div class="modal-backdrop ${justOpened ? 'is-open' : ''}" id="modalBackdrop">
        <div class="modal-card ios-settings-modal">
          <div class="ios-settings-body">
            <aside class="ios-settings-rail">
              <div class="ios-rail-head">
                <span class="ios-rail-title">${escapeHtml(pack ? t('settings.title') : t('settings.firstSetup'))}</span>
                <span class="ios-rail-ver">${escapeHtml(curVer)}</span>
              </div>
              <nav class="ios-rail-nav">${navHtml}</nav>
              ${
                pack
                  ? `<div class="ios-rail-actions">
                       <button type="button" class="ios-rail-guide-btn" id="btnSettingsRailGuide">
                         <span class="ios-rail-guide-icon">${settingsSolidIconSvg('guide', 17)}</span>
                         <span class="ios-rail-guide-label">${escapeHtml(t('toolbar.featureGuide'))}</span>
                       </button>
                     </div>`
                  : ''
              }
            </aside>
            <section class="ios-settings-main">
              <div class="ios-pane-topbar">
                <div class="ios-pane-title">${escapeHtml(activeTabTitle)}</div>
                <button type="button" class="tb-btn icon-only" id="btnCloseModal" title="${escapeHtml(t('app.close'))}">${iconHtml('x', 16)}</button>
              </div>
              <div class="ios-settings-pane" id="iosSettingsPane">
                ${paneHtml}
              </div>
            </section>
          </div>
          <footer class="ios-settings-footer">
            <div class="ios-footer-left">${escapeHtml(t('settings.footerLeft'))}</div>
            <div class="ios-footer-right">
              <span class="ios-footer-author">${escapeHtml(t('settings.footerMadeBy'))} <strong>XinLinYu</strong></span>
              <button type="button" class="ios-footer-gh-btn" id="btnOpenGithubRepo" title="${escapeHtml(t('settings.footerGithubTip'))}">
                ${githubMarkSvg(13)}
                <span>${escapeHtml(t('settings.footerGithub'))}</span>
                ${iconHtml('externalLink', 11)}
              </button>
            </div>
          </footer>
        </div>
      </div>
    `;

    this.bindEvents(opts, config, pack);

    if (!justOpened && savedScrollTop > 0) {
      const paneEl = this.el.querySelector('.ios-settings-pane');
      if (paneEl) paneEl.scrollTop = savedScrollTop;
    }
  }

  private renderActiveTabPane(opts: DataSetupModalRenderOpts): string {
    const {
      config,
      pack,
      progress,
      downloading,
      downloadProgress,
      packUpdateStatus,
      updateStatus,
      diagnostic,
      errorMessage,
      hotkeyWarning,
      hudHotkeyWarning,
    } = opts;

    if (this.activeTab === 'overlay') {
      const hudPct = Math.round((config.hudRadiusFrac || 0.36) * 100);
      const radarOpacityPct = Math.round((config.radarOpacity || 0.92) * 100);
      const hudHkErrHtml = this.hudInlineError
        ? `<div class="modal-alert danger">${escapeHtml(this.hudInlineError)}</div>`
        : '';
      const hudHkWarnHtml =
        config.hudHotkeyEnabled && hudHotkeyWarning
          ? `<div class="modal-alert warn">${escapeHtml(hudHotkeyWarning)}</div>`
          : '';

      return `
        <div class="ios-group-block">
          <div class="ios-group-title">${escapeHtml(t('settings.collapseGroup'))}</div>
          <div class="ios-group-card">
            <div class="ios-row">
              <div class="ios-row-text">
                <div class="ios-row-label">${escapeHtml(t('settings.collapseModeLabel'))}</div>
              </div>
              <div class="ios-seg">
                <button type="button" class="ios-seg-btn ${config.collapseMode === 'radar' ? 'active' : ''}" data-collapse-mode="radar">${escapeHtml(t('settings.collapseModeRadar'))}</button>
                <button type="button" class="ios-seg-btn ${config.collapseMode === 'pill' ? 'active' : ''}" data-collapse-mode="pill">${escapeHtml(t('settings.collapseModePill'))}</button>
              </div>
            </div>
            <div class="ios-row">
              <div class="ios-row-text">
                <div class="ios-row-label">${escapeHtml(t('settings.radarOrientation'))}</div>
              </div>
              <div class="sp-select ios-select-wrap" id="selRadarRotate"></div>
            </div>
            <div class="ios-row">
              <div class="ios-row-text">
                <div class="ios-row-label">${escapeHtml(t('settings.radarOpacity'))}</div>
              </div>
              <div class="ios-slider-wrap">
                <input type="range" class="dp-range ios-range" id="rngRadarOpacity" min="45" max="100" value="${radarOpacityPct}" />
                <span class="ios-slider-val" id="txtRadarOpacity">${radarOpacityPct}%</span>
              </div>
            </div>
            <div class="ios-row">
              <div class="ios-row-text">
                <div class="ios-row-label">${escapeHtml(t('settings.radarGeom'))}</div>
              </div>
              <button type="button" class="tb-btn" id="btnResetRadarGeom">${escapeHtml(t('settings.resetDefaultGeom'))}</button>
            </div>
          </div>
        </div>

        <div class="ios-group-block">
          <div class="ios-group-title">${escapeHtml(t('settings.hudGroup'))}</div>
          <div class="ios-group-card">
            <label class="ios-row">
              <div class="ios-row-text">
                <div class="ios-row-label">${escapeHtml(t('settings.hudEnable'))}</div>
              </div>
              <input type="checkbox" class="sp-switch" id="chkHudEnabled" ${config.hudEnabled ? 'checked' : ''} />
            </label>
            <div class="ios-row">
              <div class="ios-row-text">
                <div class="ios-row-label">${escapeHtml(t('settings.hudRadius'))}</div>
              </div>
              <div class="ios-slider-wrap">
                <input type="range" class="dp-range ios-range" id="rngHudRadius" min="20" max="80" step="2" value="${hudPct}" />
                <span class="ios-slider-val is-wide" id="txtHudRadius">${escapeHtml(formatHudRadiusLabel(hudPct))}</span>
              </div>
            </div>
            <div class="ios-row">
              <div class="ios-row-text">
                <div class="ios-row-label">${escapeHtml(t('settings.hudMaxItems'))}</div>
              </div>
              <div class="sp-select ios-select-wrap" id="selHudMaxItems"></div>
            </div>
            <label class="ios-row">
              <div class="ios-row-text">
                <div class="ios-row-label">${escapeHtml(t('settings.navAutoNext'))}</div>
              </div>
              <input type="checkbox" class="sp-switch" id="chkNavAutoNext" ${config.navAutoNext ? 'checked' : ''} />
            </label>
            <div class="ios-row">
              <div class="ios-row-text">
                <div class="ios-row-label">${escapeHtml(t('settings.hudDeferredLabel'))}</div>
              </div>
              <div class="sp-select ios-select-wrap" id="selHudDeferredMode"></div>
            </div>
            <div class="ios-row">
              <div class="ios-row-text">
                <div class="ios-row-label">${escapeHtml(t('settings.quickPeekModeLabel'))}</div>
              </div>
              <div class="sp-select ios-select-wrap" id="selQuickPeekMode"></div>
            </div>
            <label class="ios-row">
              <div class="ios-row-text">
                <div class="ios-row-label">${escapeHtml(t('settings.hudHotkeyEnable'))}</div>
              </div>
              <input type="checkbox" class="sp-switch" id="chkHudHotkeyEnabled" ${config.hudHotkeyEnabled ? 'checked' : ''} />
            </label>
            <div class="ios-row">
              <div class="ios-row-text">
                <div class="ios-row-label">${escapeHtml(t('settings.hudHotkeyMod'))}</div>
              </div>
              <div class="sp-select ios-select-wrap" id="selHudHotkeyMod"></div>
            </div>
            <label class="ios-row">
              <div class="ios-row-text">
                <div class="ios-row-label">${escapeHtml(t('settings.hudDualScreen'))}</div>
              </div>
              <input type="checkbox" class="sp-switch" id="chkHudDualScreen" ${config.hudAlwaysShowDualScreen ? 'checked' : ''} />
            </label>
            <div class="ios-row">
              <div class="ios-row-text">
                <div class="ios-row-label">${escapeHtml(t('settings.hudGeom'))}</div>
              </div>
              <button type="button" class="tb-btn" id="btnResetHudGeom">${escapeHtml(t('settings.resetDefaultGeom'))}</button>
            </div>
          </div>
          ${hudHkErrHtml}
          ${hudHkWarnHtml}
        </div>
      `;
    }

    if (this.activeTab === 'display') {
      const winOpacityPct = Math.round(config.windowOpacity * 100);
      return `
        <div class="ios-group-block">
          <div class="ios-group-title">${escapeHtml(t('settings.displayGroup'))}</div>
          <div class="ios-group-card">
            <label class="ios-row">
              <div class="ios-row-text">
                <div class="ios-row-label">${escapeHtml(t('settings.showElevBadges'))}</div>
              </div>
              <input type="checkbox" class="sp-switch" id="chkShowElevBadges" ${config.showElevationBadges ? 'checked' : ''} />
            </label>
            <div class="ios-row">
              <div class="ios-row-text">
                <div class="ios-row-label">${escapeHtml(t('settings.elevFilterLabel'))}</div>
              </div>
              <div class="sp-select ios-select-wrap" id="selElevationFilter"></div>
            </div>
            <div class="ios-row">
              <div class="ios-row-text">
                <div class="ios-row-label">${escapeHtml(t('settings.windowOpacity'))}</div>
              </div>
              <div class="ios-slider-wrap">
                <input type="range" class="dp-range ios-range" id="rngWindowOpacity" min="35" max="100" value="${winOpacityPct}" />
                <span class="ios-slider-val" id="txtWindowOpacity">${winOpacityPct}%</span>
              </div>
            </div>
          </div>
        </div>

        <div class="ios-group-block">
          <div class="ios-group-title">${escapeHtml(t('settings.trailGroup'))}</div>
          <div class="ios-group-card">
            <label class="ios-row">
              <div class="ios-row-text">
                <div class="ios-row-label">${escapeHtml(t('settings.showTrail'))}</div>
              </div>
              <input type="checkbox" class="sp-switch" id="chkShowTrail" ${config.showPlayerTrail ? 'checked' : ''} />
            </label>
            <div class="ios-row">
              <div class="ios-row-text">
                <div class="ios-row-label">${escapeHtml(t('settings.trailDuration'))}</div>
              </div>
              <div class="sp-select ios-select-wrap" id="selTrailMinutes"></div>
            </div>
            <div class="ios-row">
              <div class="ios-row-text">
                <div class="ios-row-label">${escapeHtml(t('settings.clearTrail'))}</div>
              </div>
              <button type="button" class="tb-btn" id="btnClearTrail">${escapeHtml(t('settings.clearTrailBtn'))}</button>
            </div>
          </div>
        </div>

        <div class="ios-group-block">
          <div class="ios-group-title">${escapeHtml(t('settings.windowBehavior'))}</div>
          <div class="ios-group-card">
            <div class="ios-row">
              <div class="ios-row-text">
                <div class="ios-row-label">${escapeHtml(t('settings.hideToTray'))}</div>
              </div>
              <button type="button" class="tb-btn" id="btnHideToTray">${escapeHtml(t('settings.hideToTrayBtn'))}</button>
            </div>
          </div>
        </div>
      `;
    }

    if (this.activeTab === 'tracking') {
      const diagStageLabel = diagnosticStageLabel(diagnostic?.stage, diagnostic?.stageLabel);
      const diagTone =
        diagnostic?.stage === 'tracking'
          ? 'ok'
          : diagnostic?.stage === 'in_room' ||
              diagnostic?.stage === 'occluded_self' ||
              diagnostic?.stage === 'idle' ||
              diagnostic?.stage === 'index_building'
            ? 'warn'
            : diagnostic
              ? 'err'
              : 'warn';
      const diagBackendText = diagnostic
        ? activeBackendLabel(diagnostic.activeBackend)
        : activeBackendLabel('gdi');
      const diagHdrTag = diagnostic?.hdrEnabled
        ? `HDR (${diagnostic.sdrWhiteNits} nits)`
        : 'SDR';
      const diagResTag =
        diagnostic && diagnostic.clientWidth > 0
          ? `${diagnostic.aspectBucket} · ${diagnostic.clientWidth}×${diagnostic.clientHeight} · ${roiSourceLabel(diagnostic.roiSource)}`
          : Object.keys(config.minimapRoiProfiles ?? {}).length > 0
            ? t('settings.diagSavedProfiles', {
                count: Object.keys(config.minimapRoiProfiles).length,
              })
            : t('settings.diagDefault169');

      return `
        <div class="ios-group-block">
          <div class="ios-group-title">${escapeHtml(t('settings.trackingGroup'))}</div>
          <div class="ios-group-card">
            <label class="ios-row">
              <div class="ios-row-text">
                <div class="ios-row-label">${escapeHtml(t('settings.liveTrack'))}</div>
              </div>
              <input type="checkbox" class="sp-switch" id="chkLiveTrack" ${config.liveTrackPlayer ? 'checked' : ''} />
            </label>
            <label class="ios-row">
              <div class="ios-row-text">
                <div class="ios-row-label">${escapeHtml(t('settings.autoSync'))}</div>
              </div>
              <input type="checkbox" class="sp-switch" id="chkAutoSyncM" ${config.autoSyncViewport ? 'checked' : ''} />
            </label>
            <div class="ios-row">
              <div class="ios-row-text">
                <div class="ios-row-label">${escapeHtml(t('settings.captureBackend'))}</div>
              </div>
              <div class="sp-select ios-select-wrap" id="selCaptureBackend"></div>
            </div>
          </div>
        </div>

        <div class="ios-group-block">
          <div class="ios-group-title">${escapeHtml(t('settings.diagGroup'))}</div>
          <div class="ios-group-card">
            <div class="ios-row">
              <div class="ios-row-text">
                <div class="ios-row-label">${escapeHtml(t('settings.diagStatus'))}</div>
                <div class="ios-row-sub">${escapeHtml(diagResTag)} · ${escapeHtml(diagBackendText)} · ${escapeHtml(diagHdrTag)}</div>
              </div>
              <span class="diag-summary-badge is-${diagTone}" title="${escapeHtml(`${diagStageLabel} · ${diagBackendText} · ${diagHdrTag}`)}"><span class="diag-status-dot"></span><span>${escapeHtml(diagStageLabel)}</span></span>
            </div>
            <div class="ios-row">
              <div class="ios-row-text">
                <div class="ios-row-label">${escapeHtml(t('settings.diagOpenLabel'))}</div>
                <div class="ios-row-sub">${escapeHtml(t('settings.diagOpenSub'))}</div>
              </div>
              <button type="button" class="tb-btn primary" id="btnOpenDiagnosticModal">${escapeHtml(t('settings.diagOpenBtn'))}</button>
            </div>
          </div>
        </div>
      `;
    }

    if (this.activeTab === 'keys') {
      const curQuickPeekHk = config.hotkeyQuickPeek || 'Alt+Q';
      const curMgToggleHk = config.hotkeyMinigameToggle || 'Alt+G';
      const curMgStopHk = config.hotkeyMinigameStop || 'Alt+F10';
      const isDefaultHotkeys =
        config.hotkeyToggle === 'Alt+M' &&
        config.hotkeySync === 'Alt+S' &&
        config.hotkeyFindNearest === 'Alt+N' &&
        curQuickPeekHk === 'Alt+Q' &&
        curMgToggleHk === 'Alt+G' &&
        curMgStopHk === 'Alt+F10';
      const hkWarnHtml = hotkeyWarning
        ? `<div class="modal-alert warn">${escapeHtml(hotkeyWarning)}</div>`
        : '';
      const hkRecorderErrHtml = this.recorderError
        ? `<div class="modal-alert danger">${escapeHtml(this.recorderError)}</div>`
        : '';
      const hkRecorderOkHtml =
        !this.recorderError && this.recorderSuccessMsg
          ? `<div class="modal-alert ok">${escapeHtml(this.recorderSuccessMsg)}</div>`
          : '';

      const renderRecRow = (role: HotkeyRole, label: string, curVal: string) => {
        const isRec = this.recordingRole === role;
        const isErr = this.recorderConflictRole === role;
        const displayVal = isRec ? (this.recordingPreview ?? t('settings.hkPressPrompt')) : curVal;
        const recHint = isRec
          ? getResolvedLocale() === 'en-US'
            ? 'Esc'
            : 'Esc 取消'
          : getResolvedLocale() === 'en-US'
            ? 'Record'
            : getResolvedLocale() === 'zh-TW'
              ? '錄製'
              : '录制';
        return `
          <div class="ios-row">
            <div class="ios-row-text">
              <div class="ios-row-label">${escapeHtml(label)}</div>
            </div>
            <button type="button" class="ios-hk-btn ${isRec ? 'is-recording' : ''} ${isErr ? 'is-error' : ''}" data-hotkey-recorder="${role}">
              <span class="hk-rec-key">${escapeHtml(displayVal)}</span>
              <span class="hk-rec-hint">${escapeHtml(recHint)}</span>
            </button>
          </div>
        `;
      };

      const uiScalePct = Math.round((config.uiScale ?? 1.0) * 100);
      const accentDotsHtml = ACCENT_PRESETS.map((p) => {
        const active = config.accentPreset === p.id;
        return `
          <button type="button" class="ios-accent-dot ${active ? 'active' : ''}" data-accent-preset="${p.id}" title="${escapeHtml(t(p.labelKey))}" style="--dot-color:${p.swatch};"></button>
        `;
      }).join('');

      return `
        <div class="ios-group-block">
          <div class="ios-group-title-row">
            <span class="ios-group-title">${escapeHtml(t('settings.hotkeysGroup'))}</span>
            <button type="button" class="hk-reset-link" id="btnResetHotkeys" ${isDefaultHotkeys ? 'disabled' : ''}>${escapeHtml(t('settings.hkResetBtn'))}</button>
          </div>
          <div class="ios-group-card">
            ${renderRecRow('toggle', t('settings.hkToggleLabel'), config.hotkeyToggle)}
            ${renderRecRow('sync', t('settings.hkSyncLabel'), config.hotkeySync)}
            ${renderRecRow('findNearest', t('settings.hkFindNearestLabel'), config.hotkeyFindNearest)}
            ${renderRecRow('quickPeek', t('settings.hkQuickPeekLabel'), curQuickPeekHk)}
            ${renderRecRow('minigameToggle', t('settings.hkMinigameToggleLabel'), curMgToggleHk)}
            ${renderRecRow('minigameStop', t('settings.hkMinigameStopLabel'), curMgStopHk)}
            <label class="ios-row">
              <div class="ios-row-text">
                <div class="ios-row-label">${escapeHtml(t('settings.hkAlwaysOnTop'))}</div>
              </div>
              <input type="checkbox" class="sp-switch" id="chkAlwaysOnTop" ${config.alwaysOnTop ? 'checked' : ''} />
            </label>
          </div>
          ${hkWarnHtml}
          ${hkRecorderErrHtml}
          ${hkRecorderOkHtml}
        </div>

        <div class="ios-group-block">
          <div class="ios-group-title">${escapeHtml(t('settings.appearanceGroup'))}</div>
          <div class="ios-group-card">
            <div class="ios-row">
              <div class="ios-row-text">
                <div class="ios-row-label">${escapeHtml(t('settings.languageLabel'))}</div>
              </div>
              <div class="sp-select ios-select-wrap" id="selAppLocale"></div>
            </div>
            <div class="ios-row">
              <div class="ios-row-text">
                <div class="ios-row-label">${escapeHtml(t('settings.themeLabel'))}</div>
              </div>
              <div class="ios-seg">
                <button type="button" class="ios-seg-btn ${config.themeMode === 'dark' ? 'active' : ''}" data-theme-mode="dark">${escapeHtml(t('settings.themeDark'))}</button>
                <button type="button" class="ios-seg-btn ${config.themeMode === 'light' ? 'active' : ''}" data-theme-mode="light">${escapeHtml(t('settings.themeLight'))}</button>
              </div>
            </div>
            <div class="ios-row">
              <div class="ios-row-text">
                <div class="ios-row-label">${escapeHtml(t('settings.accentLabel'))}</div>
              </div>
              <div class="ios-accent-row">${accentDotsHtml}</div>
            </div>
            <div class="ios-row">
              <div class="ios-row-text">
                <div class="ios-row-label">${escapeHtml(t('settings.uiScaleLabel'))}</div>
              </div>
              <div class="ios-slider-wrap">
                <input type="range" class="dp-range ios-range" id="rngUiScale" min="50" max="150" step="5" value="${uiScalePct}" />
                <span class="ios-slider-val" id="txtUiScale">${uiScalePct}%</span>
                <button type="button" class="ios-scale-reset" id="btnResetUiScale" ${uiScalePct === 100 ? 'disabled' : ''}>${escapeHtml(t('settings.uiScaleReset'))}</button>
              </div>
            </div>
          </div>
        </div>
      `;
    }

    // Tab: 'data'
    const packBusy =
      downloading ||
      packUpdateStatus.state === 'checking' ||
      packUpdateStatus.state === 'downloading';
    const pct =
      downloadProgress && downloadProgress.total > 0
        ? Math.round((downloadProgress.current / downloadProgress.total) * 100)
        : packUpdateStatus.state === 'downloading'
          ? packUpdateStatus.progressPct
          : 0;
    const dlProgressHtml =
      downloading || downloadProgress || packUpdateStatus.state === 'downloading'
        ? `
        <div class="dl-progress-wrap ios-inline-prog">
          <div class="dl-progress-meta">
            <span id="packDlStageText">${escapeHtml(downloadProgress?.stage ?? packUpdateStatus.stage ?? t('settings.syncingBtn'))} · ${escapeHtml(downloadProgress?.file ?? packUpdateStatus.file ?? '')}</span>
            <span id="packDlPctText">${pct}%</span>
          </div>
          <div class="progress-track"><div class="progress-fill" id="packDlProgressFill" style="width:${pct}%"></div></div>
        </div>
      `
        : '';

    const hasValidPack = Boolean(pack && pack.totalMarkers > 0);
    const packShortRef = packUpdateStatus.currentRef ? packUpdateStatus.currentRef.slice(0, 7) : null;
    let packSub = hasValidPack
      ? `${t('settings.mapDataReady', { count: pack!.totalMarkers })}${packShortRef ? ` (${packShortRef})` : ''}`
      : t('settings.mapDataMissing');
    if (packUpdateStatus.state === 'checking') packSub = t('settings.packChecking');
    else if (downloading || packUpdateStatus.state === 'downloading')
      packSub = downloadProgress?.stage ?? packUpdateStatus.stage ?? t('settings.syncingBtn');
    else if (packUpdateStatus.state === 'upToDate' && hasValidPack)
      packSub = t('settings.packUpToDate', { count: pack!.totalMarkers });
    else if (packUpdateStatus.state === 'ready' && hasValidPack)
      packSub = t('settings.packReady', {
        count: packUpdateStatus.totalMarkers ?? pack!.totalMarkers,
        rev: packUpdateStatus.latestRef ? ` (${packUpdateStatus.latestRef.slice(0, 7)})` : '',
      });
    else if (packUpdateStatus.state === 'updated' && hasValidPack)
      packSub = t('settings.packUpdated', { count: pack!.totalMarkers });
    else if (packUpdateStatus.state === 'error')
      packSub = hasValidPack
        ? t('settings.packErrorFallback', { count: pack!.totalMarkers })
        : t('settings.packError', { err: packUpdateStatus.error ?? '' });

    const curVer = `v${updateStatus.currentVersion.replace(/^v/i, '')}`;
    const latestVer = updateStatus.latestVersion
      ? `v${updateStatus.latestVersion.replace(/^v/i, '')}`
      : '';
    const updBusy = updateStatus.state === 'checking' || updateStatus.state === 'downloading';
    let updSub = t('settings.appVersionIdle', { ver: curVer });
    if (updateStatus.state === 'checking') updSub = t('settings.appVersionChecking', { ver: curVer });
    else if (updateStatus.state === 'upToDate') updSub = t('settings.appVersionUpToDate', { ver: curVer });
    else if (updateStatus.state === 'downloading')
      updSub = t('settings.appVersionDownloading', { ver: latestVer, pct: updateStatus.progressPct });
    else if (updateStatus.state === 'ready') updSub = t('settings.appVersionReady', { ver: latestVer });
    else if (updateStatus.state === 'error')
      updSub = t('settings.appVersionError', { ver: curVer, err: updateStatus.error ?? '' });

    const updDlBarHtml =
      updateStatus.state === 'downloading'
        ? `
        <div class="dl-progress-wrap ios-inline-prog">
          <div class="dl-progress-meta">
            <span id="appUpdDlText">${escapeHtml(t('settings.appVersionDownloading', { ver: latestVer, pct: updateStatus.progressPct }))}</span>
            <span id="appUpdDlPct">${updateStatus.progressPct}%</span>
          </div>
          <div class="progress-track"><div class="progress-fill" id="appUpdDlFill" style="width:${updateStatus.progressPct}%"></div></div>
        </div>
      `
        : '';

    const effectivePackError =
      errorMessage ?? (packUpdateStatus.state === 'error' ? packUpdateStatus.error : null);
    const isPackUpdateFallbackAlert =
      hasValidPack &&
      packUpdateStatus.state === 'error' &&
      Boolean(packUpdateStatus.error) &&
      (!errorMessage || errorMessage === packUpdateStatus.error);
    const errHtml = effectivePackError
      ? `<div class="modal-alert ${isPackUpdateFallbackAlert ? 'warn' : 'danger'}"${
          isPackUpdateFallbackAlert ? ' style="margin-top:9px;margin-bottom:0"' : ''
        }>${escapeHtml(
          isPackUpdateFallbackAlert
            ? t('settings.packErrorFallbackDetail', { err: effectivePackError })
            : effectivePackError,
        )}</div>`
      : '';

    const dateLocale = getResolvedLocale();
    const historyRowsHtml =
      progress.history.length > 0
        ? progress.history
            .map((h) => {
              const dt = new Date(h.timestampMs).toLocaleString(dateLocale, {
                month: '2-digit',
                day: '2-digit',
                hour: '2-digit',
                minute: '2-digit',
              });
              return `
                <div class="ios-row">
                  <div class="ios-row-text">
                    <div class="ios-row-label">${escapeHtml(t('settings.backupCollected', { reason: reasonLabel(h.reason), count: h.count }))}</div>
                    <div class="ios-row-sub">${dt}</div>
                  </div>
                  <button type="button" class="tb-btn" data-restore-idx="${h.index}">${escapeHtml(t('settings.backupRestore'))}</button>
                </div>
              `;
            })
            .join('')
        : `<div class="ios-row"><div class="ios-row-sub">${escapeHtml(t('settings.backupEmpty'))}</div></div>`;

    return `
      <div class="ios-group-block">
        <div class="ios-group-title">${escapeHtml(t('settings.dataGroup'))}</div>
        <div class="ios-group-card">
          <div class="ios-row">
            <div class="ios-row-text">
              <div class="ios-row-label">${escapeHtml(t('settings.mapDataLabel'))}</div>
              <div class="ios-row-sub">${escapeHtml(packSub)}</div>
            </div>
            <div class="ios-btn-pair">
              <button type="button" class="tb-btn primary" id="btnDownloadOnline" ${packBusy ? 'disabled' : ''}>
                ${escapeHtml(
                  packBusy
                    ? t('settings.syncingBtn')
                    : packUpdateStatus.state === 'ready' && hasValidPack
                      ? t('toolbar.packUpdateInstallNow')
                      : hasValidPack
                        ? t('settings.checkUpdateBtn')
                        : t('settings.downloadDataBtn'),
                )}
              </button>
              <button type="button" class="tb-btn" id="btnPickLocalDir" ${packBusy ? 'disabled' : ''}>${escapeHtml(t('settings.localDirBtn'))}</button>
            </div>
          </div>
          ${dlProgressHtml}
          <div class="ios-row">
            <div class="ios-row-text">
              <div class="ios-row-label">${escapeHtml(t('settings.appVersionLabel'))}</div>
              <div class="ios-row-sub ${updateStatus.state === 'error' ? 'is-error-text' : ''}">${escapeHtml(updSub)}</div>
            </div>
            ${
              updateStatus.state === 'ready'
                ? `<button type="button" class="tb-btn primary" id="btnInstallAppUpdate">${escapeHtml(t('toolbar.updateInstallNow'))}</button>`
                : `<button type="button" class="tb-btn" id="btnCheckAppUpdate" ${updBusy ? 'disabled' : ''}>${escapeHtml(updBusy ? t('settings.appVersionBusy') : t('settings.checkUpdateBtn'))}</button>`
            }
          </div>
          ${updDlBarHtml}
        </div>
        ${errHtml}
      </div>

      <div class="ios-group-block">
        <div class="ios-group-title">${escapeHtml(t('settings.progressGroup'))}</div>
        <div class="ios-group-card">
          <div class="ios-row">
            <div class="ios-row-text">
              <div class="ios-row-label">${escapeHtml(t('settings.exportImportLabel'))}</div>
              <div class="ios-row-sub">${escapeHtml(t('settings.exportImportSub'))}</div>
            </div>
            <div class="ios-btn-pair">
              <button type="button" class="tb-btn" id="btnExportJson">${escapeHtml(t('settings.exportBtn'))}</button>
              <button type="button" class="tb-btn" id="btnImportJson">${escapeHtml(t('settings.importBtn'))}</button>
            </div>
          </div>
          <div class="ios-row">
            <div class="ios-row-text">
              <div class="ios-row-label">${escapeHtml(t('settings.resetProgressLabel'))}</div>
              <div class="ios-row-sub">${escapeHtml(t('settings.resetProgressSub'))}</div>
            </div>
            <button type="button" class="tb-btn danger-outline" id="btnResetProgress">
              ${escapeHtml(this.confirmReset ? t('settings.resetProgressConfirm') : t('settings.resetProgressBtn'))}
            </button>
          </div>
        </div>
      </div>

      <div class="ios-group-block">
        <div class="ios-group-title">${escapeHtml(t('settings.backupGroup'))}</div>
        <div class="ios-group-card">
          ${progress.storageStatus && progress.storageStatus !== 'normal'
            ? `<div class="ios-row"><div class="ios-row-sub">${escapeHtml(t(`progress.${progress.storageStatus}`))}</div></div>`
            : ''}
          ${historyRowsHtml}
        </div>
      </div>

      <div class="ios-group-block">
        <div class="ios-group-title">${escapeHtml(t('settings.helpGroup'))}</div>
        <div class="ios-group-card">
          ${
            pack
              ? `<div class="ios-row">
                   <div class="ios-row-text">
                     <div class="ios-row-label">${escapeHtml(t('toolbar.featureGuide'))}</div>
                     <div class="ios-row-sub">${escapeHtml(t('settings.helpGuideSub'))}</div>
                   </div>
                   <button type="button" class="tb-btn" id="btnSettingsDataGuide">${escapeHtml(t('settings.helpGuideBtn'))}</button>
                 </div>`
              : ''
          }
          <div class="ios-row">
            <div class="ios-row-text">
              <div class="ios-row-label">${escapeHtml(t('settings.supportLabel'))}</div>
              <div class="ios-row-sub">${escapeHtml(t('settings.supportSub'))}</div>
            </div>
            <button type="button" class="tb-btn ios-support-star-btn" id="btnSettingsSupportGithub">
              <span class="ios-support-star-icon">${iconHtml('star', 13)}</span>
              <span>${escapeHtml(t('settings.supportStarBtn'))}</span>
              ${iconHtml('externalLink', 11)}
            </button>
          </div>
        </div>
      </div>

      <div class="attribution-box">
        ${t('settings.attribution')}
      </div>
    `;
  }

  private bindEvents(
    opts: DataSetupModalRenderOpts,
    config: AppConfig,
    pack: PackData | null,
  ): void {
    this.el.querySelectorAll<HTMLButtonElement>('[data-settings-tab]').forEach((btn) => {
      btn.addEventListener('click', () => {
        const nextTab = btn.dataset.settingsTab as SettingsTabId | undefined;
        if (nextTab && nextTab !== this.activeTab) {
          this.cancelRecording(true);
          this.confirmReset = false;
          this.activeTab = nextTab;
          this.render(this.lastOpts ?? opts);
        }
      });
    });

    this.el.querySelector('#btnCloseModal')?.addEventListener('click', () => {
      this.confirmReset = false;
      this.cancelRecording(true);
      this.callbacks.onClose();
    });

    const openGuideFromSettings = () => {
      this.confirmReset = false;
      this.cancelRecording(true);
      this.callbacks.onOpenFeatureGuide();
    };
    this.el.querySelector('#btnSettingsRailGuide')?.addEventListener('click', openGuideFromSettings);
    this.el.querySelector('#btnSettingsDataGuide')?.addEventListener('click', openGuideFromSettings);

    this.el.querySelector('#modalBackdrop')?.addEventListener('click', (e) => {
      if (e.target === e.currentTarget) {
        this.confirmReset = false;
        this.cancelRecording(true);
        this.callbacks.onClose();
      }
    });

    // Tab: overlay
    this.el.querySelectorAll<HTMLButtonElement>('[data-collapse-mode]').forEach((btn) => {
      btn.addEventListener('click', () => {
        const mode = btn.dataset.collapseMode as CollapseMode | undefined;
        if (mode && mode !== config.collapseMode) {
          this.callbacks.onChangeCollapseMode(mode);
        }
      });
    });

    this.mountSelect(
      'selRadarRotate',
      t('settings.radarOrientation'),
      [
        { value: 'false', label: t('settings.radarNorthUp') },
        { value: 'true', label: t('settings.radarHeadingUp') },
      ],
      config.radarRotateWithHeading ? 'true' : 'false',
      (val) => {
        this.callbacks.onToggleRadarRotate(val === 'true');
      },
    );

    this.bindDebouncedSlider('#rngRadarOpacity', '#txtRadarOpacity', (v) => `${v}%`, (v) => {
      this.callbacks.onChangeRadarOpacity(v / 100);
    });

    this.el.querySelector('#btnResetRadarGeom')?.addEventListener('click', () => {
      void this.callbacks.onResetRadarGeometry();
    });

    this.el.querySelector('#chkHudEnabled')?.addEventListener('change', (e) => {
      this.callbacks.onToggleHudEnabled(Boolean((e.currentTarget as HTMLInputElement).checked));
    });

    this.bindDebouncedSlider(
      '#rngHudRadius',
      '#txtHudRadius',
      (v) => formatHudRadiusLabel(v),
      (v) => {
        this.callbacks.onChangeHudRadiusFrac(v / 100);
      },
    );

    this.mountSelect(
      'selHudMaxItems',
      t('settings.hudMaxItems'),
      [1, 2, 3, 4, 5].map((n) => ({ value: String(n), label: t('settings.hudItemsUnit', { n }) })),
      String(config.hudMaxItems),
      (val) => {
        const n = Number(val);
        if (Number.isFinite(n)) this.callbacks.onChangeHudMaxItems(n);
      },
    );

    this.el.querySelector('#chkNavAutoNext')?.addEventListener('change', (e) => {
      this.callbacks.onToggleNavAutoNext(Boolean((e.currentTarget as HTMLInputElement).checked));
    });

    this.mountSelect(
      'selHudDeferredMode',
      t('settings.hudDeferredLabel'),
      [
        { value: 'hide', label: t('settings.hudDeferredHide') },
        { value: 'demote', label: t('settings.hudDeferredDemote') },
      ],
      config.hudDeferredMode,
      (val) => {
        this.callbacks.onChangeHudDeferredMode(val as HudDeferredMode);
      },
    );

    this.el.querySelector('#chkHudHotkeyEnabled')?.addEventListener('change', (e) => {
      this.callbacks.onToggleHudHotkeyEnabled(Boolean((e.currentTarget as HTMLInputElement).checked));
    });

    this.el.querySelector('#btnOpenGithubRepo')?.addEventListener('click', () => {
      this.callbacks.onOpenProjectGithub();
    });

    this.el.querySelector('#btnSettingsSupportGithub')?.addEventListener('click', () => {
      this.callbacks.onOpenProjectGithub();
    });

    this.mountSelect(
      'selQuickPeekMode',
      t('settings.quickPeekModeLabel'),
      [
        { value: 'hold', label: t('settings.quickPeekHold') },
        { value: 'toggle', label: t('settings.quickPeekToggle') },
      ],
      config.quickPeekMode ?? 'hold',
      (val) => {
        this.callbacks.onChangeQuickPeekMode(val as QuickPeekMode);
      },
    );

    this.mountSelect(
      'selAppLocale',
      t('settings.languageLabel'),
      [
        { value: 'auto', label: t('settings.languageAuto') },
        { value: 'zh-CN', label: '简体中文' },
        { value: 'zh-TW', label: '繁體中文' },
        { value: 'en-US', label: 'English' },
      ],
      config.locale ?? 'auto',
      (val) => {
        this.callbacks.onChangeLocale(val as LocalePreference);
      },
    );

    this.mountSelect(
      'selHudHotkeyMod',
      t('settings.hudHotkeyMod'),
      [
        { value: 'Alt', label: 'Alt + 1~5 / X' },
        { value: 'Ctrl+Alt', label: 'Ctrl+Alt + 1~5 / X' },
        { value: 'Shift+Alt', label: 'Shift+Alt + 1~5 / X' },
      ],
      config.hudHotkeyModifier,
      (val) => {
        this.callbacks.onChangeHudHotkeyModifier(val as HudHotkeyModifier);
      },
      !config.hudHotkeyEnabled,
    );

    this.el.querySelector('#chkHudDualScreen')?.addEventListener('change', (e) => {
      this.callbacks.onToggleHudDualScreen(Boolean((e.currentTarget as HTMLInputElement).checked));
    });

    this.el.querySelector('#btnResetHudGeom')?.addEventListener('click', () => {
      void this.callbacks.onResetHudGeometry();
    });

    // Tab: display
    this.el.querySelector('#chkShowElevBadges')?.addEventListener('change', (e) => {
      this.callbacks.onToggleShowElevationBadges(Boolean((e.currentTarget as HTMLInputElement).checked));
    });

    this.mountSelect(
      'selElevationFilter',
      t('settings.elevFilterLabel'),
      [
        { value: 'all', label: t('settings.elevAll') },
        {
          value: 'elevated',
          label: opts.isUndergroundView ? t('settings.elevHighSewer') : t('settings.elevHighSurface'),
        },
        {
          value: 'indoor',
          label: opts.isUndergroundView
            ? t('settings.elevIndoorSewer')
            : t('settings.elevIndoorSurface'),
        },
        { value: 'ground', label: t('settings.elevGround') },
        {
          value: 'low',
          label: opts.isUndergroundView ? t('settings.elevLowSewer') : t('settings.elevLowSurface'),
        },
        { value: 'unknown', label: t('settings.elevUnknown') },
      ],
      opts.elevationFilter,
      (val) => {
        this.callbacks.onChangeElevationFilter(val as ElevationFilter);
      },
    );

    this.bindDebouncedSlider('#rngWindowOpacity', '#txtWindowOpacity', (v) => `${v}%`, (v) => {
      this.callbacks.onChangeWindowOpacity(v / 100);
    });

    this.el.querySelector('#chkShowTrail')?.addEventListener('change', (e) => {
      this.callbacks.onToggleShowTrail(Boolean((e.currentTarget as HTMLInputElement).checked));
    });

    this.mountSelect(
      'selTrailMinutes',
      t('settings.trailDuration'),
      [5, 8, 10, 15].map((m) => ({ value: String(m), label: t('settings.trailMinutes', { m }) })),
      String(config.trailWindowMinutes),
      (val) => {
        const mins = Number(val);
        if (Number.isFinite(mins)) this.callbacks.onChangeTrailWindow(mins);
      },
    );

    this.el.querySelector('#btnClearTrail')?.addEventListener('click', () => {
      this.callbacks.onClearTrail();
    });

    this.el.querySelector('#btnHideToTray')?.addEventListener('click', () => {
      this.callbacks.onHideToTray();
    });

    // Tab: tracking
    this.el.querySelector('#chkLiveTrack')?.addEventListener('change', (e) => {
      this.callbacks.onToggleLiveTrack(Boolean((e.currentTarget as HTMLInputElement).checked));
    });

    this.el.querySelector('#chkAutoSyncM')?.addEventListener('change', (e) => {
      this.callbacks.onToggleAutoSync(Boolean((e.currentTarget as HTMLInputElement).checked));
    });

    this.mountSelect(
      'selCaptureBackend',
      t('settings.captureBackend'),
      [
        { value: 'auto', label: t('settings.captureAuto') },
        { value: 'gdi', label: t('settings.captureGdi') },
        {
          value: 'wgc',
          label: t('settings.captureWgc'),
          disabled: opts.diagnostic !== null && !opts.diagnostic.wgcSupported,
        },
      ],
      config.captureBackend,
      (val) => {
        void this.callbacks.onChangeCaptureBackend(val as CaptureBackendMode);
      },
    );

    this.el.querySelector('#btnOpenDiagnosticModal')?.addEventListener('click', () => {
      this.cancelRecording(true);
      this.callbacks.onOpenDiagnosticModal();
    });

    // Tab: keys
    this.el.querySelectorAll<HTMLButtonElement>('[data-hotkey-recorder]').forEach((btn) => {
      btn.addEventListener('click', () => {
        const role = btn.dataset.hotkeyRecorder as HotkeyRole | undefined;
        if (role) this.startRecording(role);
      });
    });

    this.el.querySelector('#btnResetHotkeys')?.addEventListener('click', () => {
      void this.resetDefaultHotkeys();
    });

    this.el.querySelector('#chkAlwaysOnTop')?.addEventListener('change', (e) => {
      this.callbacks.onToggleAlwaysOnTop(Boolean((e.currentTarget as HTMLInputElement).checked));
    });

    this.el.querySelectorAll<HTMLButtonElement>('[data-theme-mode]').forEach((btn) => {
      btn.addEventListener('click', () => {
        const mode = btn.dataset.themeMode as ThemeMode | undefined;
        if (mode && mode !== config.themeMode) {
          this.callbacks.onChangeThemeMode(mode);
        }
      });
    });

    this.el.querySelectorAll<HTMLButtonElement>('[data-accent-preset]').forEach((btn) => {
      btn.addEventListener('click', () => {
        const preset = btn.dataset.accentPreset as AccentPreset | undefined;
        if (preset && preset !== config.accentPreset) {
          this.callbacks.onChangeAccentPreset(preset);
        }
      });
    });

    const rngUiScale = this.el.querySelector<HTMLInputElement>('#rngUiScale');
    const txtUiScale = this.el.querySelector<HTMLElement>('#txtUiScale');
    const btnResetUiScale = this.el.querySelector<HTMLButtonElement>('#btnResetUiScale');
    if (rngUiScale) {
      // Preview percentage live while dragging and commit zoom on release so the thumb never jumps under the pointer.
      rngUiScale.addEventListener('input', () => {
        const pct = Number(rngUiScale.value);
        if (txtUiScale) txtUiScale.textContent = `${pct}%`;
        if (btnResetUiScale) btnResetUiScale.disabled = pct === 100;
      });
      rngUiScale.addEventListener('change', () => {
        const pct = Number(rngUiScale.value);
        if (Number.isFinite(pct)) {
          this.callbacks.onChangeUiScale(pct / 100);
        }
      });
    }
    btnResetUiScale?.addEventListener('click', () => {
      if (rngUiScale) rngUiScale.value = '100';
      if (txtUiScale) txtUiScale.textContent = '100%';
      btnResetUiScale.disabled = true;
      this.callbacks.onChangeUiScale(1.0);
    });

    // Tab: data
    this.el.querySelector('#btnDownloadOnline')?.addEventListener('click', () => {
      if (pack && pack.totalMarkers > 0 && opts.packUpdateStatus.state === 'ready') {
        void this.callbacks.onInstallPackUpdate();
      } else if (pack && pack.totalMarkers > 0) {
        void this.callbacks.onCheckPackUpdate();
      } else {
        void this.callbacks.onDownloadOnlinePack();
      }
    });

    this.el.querySelector('#btnPickLocalDir')?.addEventListener('click', async () => {
      const selected = await open({
        directory: true,
        multiple: false,
        title: t('settings.dialogSelectPackDir'),
      });
      if (typeof selected === 'string' && selected.length > 0) {
        await this.callbacks.onSelectLocalPackDir(selected);
      }
    });

    this.el.querySelector('#btnCheckAppUpdate')?.addEventListener('click', () => {
      void this.callbacks.onCheckAppUpdate();
    });

    this.el.querySelector('#btnInstallAppUpdate')?.addEventListener('click', () => {
      void this.callbacks.onInstallAppUpdate();
    });

    this.el.querySelector('#btnExportJson')?.addEventListener('click', async () => {
      const target = await save({
        title: t('settings.dialogExportTitle'),
        defaultPath: `silver_palace_progress_${new Date().toISOString().slice(0, 19).replace(/[:T]/g, '-')}.json`,
        filters: [{ name: 'JSON', extensions: ['json'] }],
      });
      if (target) {
        await this.callbacks.onExportProgressToFile(target);
      }
    });

    this.el.querySelector('#btnImportJson')?.addEventListener('click', async () => {
      const selected = await open({
        multiple: false,
        title: t('settings.dialogImportTitle'),
        filters: [{ name: 'JSON', extensions: ['json'] }],
      });
      if (typeof selected === 'string' && selected.length > 0) {
        await this.callbacks.onImportProgressFromFile(selected);
      }
    });

    this.el.querySelector('#btnResetProgress')?.addEventListener('click', () => {
      if (this.confirmReset) {
        this.confirmReset = false;
        void this.callbacks.onResetProgress();
      } else {
        this.confirmReset = true;
        this.render(this.lastOpts ?? opts);
      }
    });

    this.el.querySelectorAll<HTMLButtonElement>('[data-restore-idx]').forEach((btn) => {
      btn.addEventListener('click', () => {
        const idx = Number(btn.dataset.restoreIdx);
        if (Number.isFinite(idx)) void this.callbacks.onRestoreBackup(idx);
      });
    });
  }

  private bindDebouncedSlider(
    inputSel: string,
    textSel: string,
    formatText: (val: number) => string,
    onCommit: (val: number) => void,
  ): void {
    const rng = this.el.querySelector<HTMLInputElement>(inputSel);
    const txt = this.el.querySelector<HTMLElement>(textSel);
    if (!rng) return;

    const cleanupWindowListeners = () => {
      window.removeEventListener('pointerup', releaseSlider);
      window.removeEventListener('pointercancel', releaseSlider);
      window.removeEventListener('blur', releaseSlider);
    };

    const releaseSlider = () => {
      cleanupWindowListeners();
      if (this.activeSliderCleanup === cleanupWindowListeners) {
        this.activeSliderCleanup = null;
      }
      if (this.activeSliderId !== inputSel) return;
      this.activeSliderId = null;
      if (this.pendingRenderAfterSlide && this.lastOpts && this.wasOpen) {
        this.pendingRenderAfterSlide = false;
        this.render(this.lastOpts);
      }
    };

    const markActive = () => {
      if (this.activeSliderCleanup && this.activeSliderCleanup !== cleanupWindowListeners) {
        this.activeSliderCleanup();
      }
      this.activeSliderId = inputSel;
      this.activeSliderCleanup = cleanupWindowListeners;
      window.addEventListener('pointerup', releaseSlider);
      window.addEventListener('pointercancel', releaseSlider);
      window.addEventListener('blur', releaseSlider);
    };

    rng.addEventListener('pointerdown', markActive);
    rng.addEventListener('mousedown', markActive);

    rng.addEventListener('input', () => {
      const v = Number(rng.value);
      if (txt) txt.textContent = formatText(v);
      if (this.rangeDebounceTimer !== null) {
        window.clearTimeout(this.rangeDebounceTimer);
      }
      this.rangeDebounceTimer = window.setTimeout(() => {
        this.rangeDebounceTimer = null;
        onCommit(v);
      }, 90);
    });
    rng.addEventListener('change', () => {
      if (this.rangeDebounceTimer !== null) {
        window.clearTimeout(this.rangeDebounceTimer);
        this.rangeDebounceTimer = null;
      }
      onCommit(Number(rng.value));
      releaseSlider();
    });
  }
}

function formatHudRadiusLabel(pct: number): string {
  const meters = Math.round((pct / 100) * 90);
  return t('settings.hudRadiusVal', { pct, meters });
}

function buildModifierParts(e: KeyboardEvent): string[] {
  const mods: string[] = [];
  if (e.ctrlKey) mods.push('Ctrl');
  if (e.shiftKey) mods.push('Shift');
  if (e.altKey) mods.push('Alt');
  return mods;
}

function isModifierOnlyEvent(e: KeyboardEvent): boolean {
  return (
    e.key === 'Control' ||
    e.key === 'Alt' ||
    e.key === 'Shift' ||
    e.key === 'AltGraph' ||
    e.code === 'ControlLeft' ||
    e.code === 'ControlRight' ||
    e.code === 'AltLeft' ||
    e.code === 'AltRight' ||
    e.code === 'ShiftLeft' ||
    e.code === 'ShiftRight'
  );
}

function extractCanonicalMainKey(e: KeyboardEvent): string | null {
  const code = e.code;
  if (/^Key([A-Z])$/.test(code)) return code.slice(3);
  if (/^Digit([0-9])$/.test(code)) return code.slice(5);
  if (/^F([1-9]|1[0-2])$/.test(code)) return code;
  switch (code) {
    case 'Backquote':
      return '`';
    case 'Minus':
      return '-';
    case 'Equal':
      return '=';
    case 'BracketLeft':
      return '[';
    case 'BracketRight':
      return ']';
    case 'Tab':
      return 'Tab';
    case 'Space':
      return 'Space';
    case 'Insert':
      return 'Insert';
    case 'Home':
      return 'Home';
    case 'End':
      return 'End';
    case 'PageUp':
      return 'PageUp';
    case 'PageDown':
      return 'PageDown';
    default:
      return null;
  }
}

function reasonLabel(reason: string): string {
  switch (reason) {
    case 'import':
      return t('settings.reasonImport');
    case 'reset':
      return t('settings.reasonReset');
    case 'restore':
      return t('settings.reasonRestore');
    case 'batch_region':
      return t('settings.reasonDistrict');
    case 'batch_box':
      return t('settings.reasonBox');
    default:
      return t('settings.reasonOther');
  }
}

function escapeHtml(text: string): string {
  return text
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');
}
