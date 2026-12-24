import { invoke } from '@tauri-apps/api/core';
import { open, save } from '@tauri-apps/plugin-dialog';
import { iconHtml, type UiIconName } from '../icons';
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
  PackData,
  PackUpdateStatusPayload,
  ProgressSummary,
  ThemeMode,
  TrackingDiagnosticSnapshot,
  UpdateStatusPayload,
} from '../types';
import { activeBackendLabel, roiSourceLabel } from '../diagnosticLabels';

export type SettingsTabId = 'overlay' | 'display' | 'tracking' | 'keys' | 'data';

export interface DataSetupModalCallbacks {
  onClose: () => void;
  onOpenFeatureGuide: () => void;
  onDownloadOnlinePack: () => Promise<void>;
  onCheckPackUpdate: () => Promise<void>;
  onSelectLocalPackDir: (dirPath: string) => Promise<void>;
  onCheckAppUpdate: () => Promise<void>;
  onInstallAppUpdate: () => Promise<void>;
  onChangeThemeMode: (mode: ThemeMode) => void;
  onChangeAccentPreset: (preset: AccentPreset) => void;
  onChangeCaptureBackend: (mode: CaptureBackendMode) => Promise<void>;
  onOpenDiagnosticModal: () => void;
  onSaveHotkeys: (
    hotkeyToggle: string,
    hotkeySync: string,
    hotkeyFindNearest: string,
    alwaysOnTop: boolean,
  ) => Promise<void>;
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

type HotkeyRole = 'toggle' | 'sync' | 'findNearest';

const ACCENT_PRESETS: Array<{ id: AccentPreset; label: string; swatch: string }> = [
  { id: 'cobalt', label: '冷钴蓝', swatch: '#3b82f6' },
  { id: 'silver-teal', label: '白银青', swatch: '#14b8a6' },
  { id: 'amber', label: '琥珀金', swatch: '#c98a2c' },
  { id: 'emerald', label: '翡翠绿', swatch: '#10a37f' },
  { id: 'violet', label: '暮光紫', swatch: '#7c6df0' },
  { id: 'rose', label: '绯樱红', swatch: '#d95872' },
];

const SETTINGS_TABS: Array<{ id: SettingsTabId; label: string; icon: UiIconName; tone: string }> = [
  { id: 'overlay', label: '小地图与 HUD', icon: 'map', tone: 'blue' },
  { id: 'display', label: '显示与轨迹', icon: 'layers', tone: 'teal' },
  { id: 'tracking', label: '定位与校准', icon: 'crosshair', tone: 'emerald' },
  { id: 'keys', label: '快捷键与外观', icon: 'keyboard', tone: 'violet' },
  { id: 'data', label: '数据与更新', icon: 'download', tone: 'amber' },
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

  constructor(container: HTMLElement, callbacks: DataSetupModalCallbacks) {
    this.el = container;
    this.callbacks = callbacks;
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
        this.recorderError = '暂不支持 Win 键组合，请改用 Ctrl / Alt / Shift 或 F1~F12';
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
        this.recorderError = '暂不支持该按键，请使用字母、数字、F1~F12 或常用功能键';
        this.recorderConflictRole = this.recordingRole;
        if (this.lastOpts) this.render(this.lastOpts);
        return;
      }

      const isFnKey = /^F([1-9]|1[0-2])$/.test(mainKey);
      if (modPrefix.length === 0 && !isFnKey) {
        this.recorderError = '普通按键需搭配 Ctrl / Alt / Shift 组合，或直接单按 F1~F12';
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
        this.recorderError = '该组合键为 Windows 系统保留快捷键，请改用其他组合';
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
      btn.textContent = this.recordingPreview ?? '按下组合键...';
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
      this.recorderError = `快捷键校验失败：${String(err)}`;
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
      this.recorderError = probe.error ?? '该快捷键不可用，请更换其他组合键';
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

    try {
      await this.callbacks.onSaveHotkeys(nextToggle, nextSync, nextFind, opts.config.alwaysOnTop);
      const roleName =
        role === 'toggle'
          ? '展开 / 收起地图'
          : role === 'sync'
            ? '对齐游戏大地图'
            : '寻找最近收集品';
      this.recorderSuccessMsg = `已生效：${roleName} → ${canonical}`;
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
      await this.callbacks.onSaveHotkeys('Alt+M', 'Alt+S', 'Alt+N', opts.config.alwaysOnTop);
      this.recorderSuccessMsg = '已恢复默认快捷键（Alt+M / Alt+S / Alt+N）';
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
    const ver = status.latestVersion ? `v${status.latestVersion.replace(/^v/i, '')}` : '新版本';
    metaEl.textContent = `正在后台下载 ${ver}...`;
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
      downloading,
      updateStatus,
      instant = false,
    } = opts;

    if (!visible) {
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
    const navHtml = SETTINGS_TABS.map((t) => {
      const active = this.activeTab === t.id;
      return `
        <button type="button" class="ios-nav-item ${active ? 'active' : ''}" data-settings-tab="${t.id}">
          <span class="ios-nav-icon is-${t.tone}">${iconHtml(t.icon, 14)}</span>
          <span class="ios-nav-label">${t.label}</span>
        </button>
      `;
    }).join('');

    const paneHtml = this.renderActiveTabPane(opts);

    this.el.innerHTML = `
      <div class="modal-backdrop ${justOpened ? 'is-open' : ''}" id="modalBackdrop">
        <div class="modal-card ios-settings-modal">
          <aside class="ios-settings-rail">
            <div class="ios-rail-head">
              <span class="ios-rail-title">${pack ? '设置' : '首次配置'}</span>
              <span class="ios-rail-ver">${escapeHtml(curVer)}</span>
            </div>
            <nav class="ios-rail-nav">${navHtml}</nav>
            ${
              pack
                ? `<div class="ios-rail-actions">
                     <button type="button" class="ios-rail-guide-btn" id="btnSettingsRailGuide">
                       ${iconHtml('helpCircle', 14)}
                       <span>新功能引导</span>
                     </button>
                   </div>`
                : ''
            }
            <div class="ios-rail-foot">修改后自动保存</div>
          </aside>
          <section class="ios-settings-main">
            <div class="ios-pane-topbar">
              <div class="ios-pane-title">${escapeHtml(SETTINGS_TABS.find((t) => t.id === this.activeTab)?.label ?? '设置')}</div>
              ${
                pack
                  ? `<button type="button" class="tb-btn icon-only" id="btnCloseModal" title="关闭">${iconHtml('x', 16)}</button>`
                  : ''
              }
            </div>
            <div class="ios-settings-pane" id="iosSettingsPane">
              ${paneHtml}
            </div>
          </section>
        </div>
      </div>
    `;

    this.bindEvents(opts, config, pack, downloading);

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
      elevationFilter,
      isUndergroundView,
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
          <div class="ios-group-title">收起窗口后</div>
          <div class="ios-group-card">
            <div class="ios-row">
              <div class="ios-row-text">
                <div class="ios-row-label">收起形态</div>
              </div>
              <div class="ios-seg">
                <button type="button" class="ios-seg-btn ${config.collapseMode === 'radar' ? 'active' : ''}" data-collapse-mode="radar">悬浮小地图</button>
                <button type="button" class="ios-seg-btn ${config.collapseMode === 'pill' ? 'active' : ''}" data-collapse-mode="pill">小浮球</button>
              </div>
            </div>
            <div class="ios-row">
              <div class="ios-row-text">
                <div class="ios-row-label">小地图朝向</div>
              </div>
              <select class="ios-select" id="selRadarRotate">
                <option value="false" ${!config.radarRotateWithHeading ? 'selected' : ''}>固定朝北</option>
                <option value="true" ${config.radarRotateWithHeading ? 'selected' : ''}>随视角旋转（带指北针）</option>
              </select>
            </div>
            <div class="ios-row">
              <div class="ios-row-text">
                <div class="ios-row-label">小地图透明度</div>
              </div>
              <div class="ios-slider-wrap">
                <input type="range" class="dp-range ios-range" id="rngRadarOpacity" min="45" max="100" value="${radarOpacityPct}" />
                <span class="ios-slider-val" id="txtRadarOpacity">${radarOpacityPct}%</span>
              </div>
            </div>
            <div class="ios-row">
              <div class="ios-row-text">
                <div class="ios-row-label">小地图位置与大小</div>
              </div>
              <button type="button" class="tb-btn" id="btnResetRadarGeom">恢复默认位置</button>
            </div>
          </div>
          <div class="ios-group-foot">按 ${escapeHtml(config.hotkeyToggle)} 收起大地图时生效。悬浮小地图与靠近提醒 HUD 默认上下错位共存。</div>
        </div>

        <div class="ios-group-block">
          <div class="ios-group-title">靠近提醒（HUD）与追踪收集</div>
          <div class="ios-group-card">
            <label class="ios-row">
              <div class="ios-row-text">
                <div class="ios-row-label">靠近未收集时自动提醒</div>
              </div>
              <input type="checkbox" class="sp-switch" id="chkHudEnabled" ${config.hudEnabled ? 'checked' : ''} />
            </label>
            <div class="ios-row">
              <div class="ios-row-text">
                <div class="ios-row-label">提醒距离</div>
                <div class="ios-row-sub">向左贴近才提醒，向右提前更远提醒</div>
              </div>
              <div class="ios-slider-wrap">
                <input type="range" class="dp-range ios-range" id="rngHudRadius" min="20" max="80" step="2" value="${hudPct}" />
                <span class="ios-slider-val is-wide" id="txtHudRadius">${escapeHtml(formatHudRadiusLabel(hudPct))}</span>
              </div>
            </div>
            <div class="ios-row">
              <div class="ios-row-text">
                <div class="ios-row-label">最多同时显示条数</div>
              </div>
              <select class="ios-select" id="selHudMaxItems">
                ${[1, 2, 3, 4, 5]
                  .map(
                    (n) =>
                      `<option value="${n}" ${config.hudMaxItems === n ? 'selected' : ''}>${n} 条</option>`,
                  )
                  .join('')}
              </select>
            </div>
            <label class="ios-row">
              <div class="ios-row-text">
                <div class="ios-row-label">标完追踪目标后自动找下一个</div>
              </div>
              <input type="checkbox" class="sp-switch" id="chkNavAutoNext" ${config.navAutoNext ? 'checked' : ''} />
            </label>
            <div class="ios-row">
              <div class="ios-row-text">
                <div class="ios-row-label">「稍后再拿」点位在 HUD 中</div>
              </div>
              <select class="ios-select" id="selHudDeferredMode">
                <option value="hide" ${config.hudDeferredMode === 'hide' ? 'selected' : ''}>不提醒（推荐）</option>
                <option value="demote" ${config.hudDeferredMode === 'demote' ? 'selected' : ''}>排到最底部</option>
              </select>
            </div>
            <label class="ios-row">
              <div class="ios-row-text">
                <div class="ios-row-label">快捷标点热键</div>
              </div>
              <input type="checkbox" class="sp-switch" id="chkHudHotkeyEnabled" ${config.hudHotkeyEnabled ? 'checked' : ''} />
            </label>
            <div class="ios-row">
              <div class="ios-row-text">
                <div class="ios-row-label">快捷标点修饰键</div>
              </div>
              <select class="ios-select" id="selHudHotkeyMod" ${config.hudHotkeyEnabled ? '' : 'disabled'}>
                <option value="Alt" ${config.hudHotkeyModifier === 'Alt' ? 'selected' : ''}>Alt + 1~5 / X</option>
                <option value="Ctrl+Alt" ${config.hudHotkeyModifier === 'Ctrl+Alt' ? 'selected' : ''}>Ctrl+Alt + 1~5 / X</option>
                <option value="Shift+Alt" ${config.hudHotkeyModifier === 'Shift+Alt' ? 'selected' : ''}>Shift+Alt + 1~5 / X</option>
              </select>
            </div>
            <label class="ios-row">
              <div class="ios-row-text">
                <div class="ios-row-label">双屏展开主窗时保持 HUD 显示</div>
              </div>
              <input type="checkbox" class="sp-switch" id="chkHudDualScreen" ${config.hudAlwaysShowDualScreen ? 'checked' : ''} />
            </label>
            <div class="ios-row">
              <div class="ios-row-text">
                <div class="ios-row-label">HUD 位置与大小</div>
              </div>
              <button type="button" class="tb-btn" id="btnResetHudGeom">恢复默认位置</button>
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
          <div class="ios-group-title">地图显示</div>
          <div class="ios-group-card">
            <label class="ios-row">
              <div class="ios-row-text">
                <div class="ios-row-label">显示高度角标</div>
              </div>
              <input type="checkbox" class="sp-switch" id="chkShowElevBadges" ${config.showElevationBadges ? 'checked' : ''} />
            </label>
            <div class="ios-row">
              <div class="ios-row-text">
                <div class="ios-row-label">按高度筛选点位</div>
              </div>
              <select class="ios-select" id="selElevationFilter">
                <option value="all" ${elevationFilter === 'all' ? 'selected' : ''}>全部高度</option>
                <option value="elevated" ${elevationFilter === 'elevated' ? 'selected' : ''}>${isUndergroundView ? '只看上层 / 悬吊' : '只看高处 / 空中'}</option>
                <option value="indoor" ${elevationFilter === 'indoor' ? 'selected' : ''}>${isUndergroundView ? '只看独立密室' : '只看建筑室内'}</option>
                <option value="ground" ${elevationFilter === 'ground' ? 'selected' : ''}>只看本层平地</option>
                <option value="low" ${elevationFilter === 'low' ? 'selected' : ''}>${isUndergroundView ? '只看下层水渠' : '只看低处下沉'}</option>
                <option value="unknown" ${elevationFilter === 'unknown' ? 'selected' : ''}>只看高度存疑</option>
              </select>
            </div>
            <div class="ios-row">
              <div class="ios-row-text">
                <div class="ios-row-label">主窗口不透明度</div>
              </div>
              <div class="ios-slider-wrap">
                <input type="range" class="dp-range ios-range" id="rngWindowOpacity" min="35" max="100" value="${winOpacityPct}" />
                <span class="ios-slider-val" id="txtWindowOpacity">${winOpacityPct}%</span>
              </div>
            </div>
          </div>
        </div>

        <div class="ios-group-block">
          <div class="ios-group-title">走过轨迹</div>
          <div class="ios-group-card">
            <label class="ios-row">
              <div class="ios-row-text">
                <div class="ios-row-label">显示人物走过的轨迹</div>
              </div>
              <input type="checkbox" class="sp-switch" id="chkShowTrail" ${config.showPlayerTrail ? 'checked' : ''} />
            </label>
            <div class="ios-row">
              <div class="ios-row-text">
                <div class="ios-row-label">轨迹保留时长</div>
              </div>
              <select class="ios-select" id="selTrailMinutes">
                ${[5, 8, 10, 15]
                  .map(
                    (m) =>
                      `<option value="${m}" ${config.trailWindowMinutes === m ? 'selected' : ''}>最近 ${m} 分钟</option>`,
                  )
                  .join('')}
              </select>
            </div>
            <div class="ios-row">
              <div class="ios-row-text">
                <div class="ios-row-label">清除当前轨迹</div>
              </div>
              <button type="button" class="tb-btn" id="btnClearTrail">立即清空</button>
            </div>
          </div>
        </div>

        <div class="ios-group-block">
          <div class="ios-group-title">窗口行为</div>
          <div class="ios-group-card">
            <div class="ios-row">
              <div class="ios-row-text">
                <div class="ios-row-label">隐藏到系统托盘</div>
              </div>
              <button type="button" class="tb-btn" id="btnHideToTray">藏至托盘</button>
            </div>
          </div>
        </div>
      `;
    }

    if (this.activeTab === 'tracking') {
      const diagStageLabel = diagnostic?.stageLabel ?? '等待检测';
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
        : 'GDI（标准）';
      const diagHdrTag = diagnostic?.hdrEnabled
        ? `HDR (${diagnostic.sdrWhiteNits} nits)`
        : 'SDR';
      const diagResTag =
        diagnostic && diagnostic.clientWidth > 0
          ? `${diagnostic.aspectBucket} · ${diagnostic.clientWidth}×${diagnostic.clientHeight} · ${roiSourceLabel(diagnostic.roiSource)}`
          : Object.keys(config.minimapRoiProfiles ?? {}).length > 0
            ? `已保存 ${Object.keys(config.minimapRoiProfiles).length} 组异形屏校准`
            : '默认 16:9 适配';

      return `
        <div class="ios-group-block">
          <div class="ios-group-title">实时定位</div>
          <div class="ios-group-card">
            <label class="ios-row">
              <div class="ios-row-text">
                <div class="ios-row-label">后台自动定位人物</div>
              </div>
              <input type="checkbox" class="sp-switch" id="chkLiveTrack" ${config.liveTrackPlayer ? 'checked' : ''} />
            </label>
            <label class="ios-row">
              <div class="ios-row-text">
                <div class="ios-row-label">呼出时自动对齐游戏大地图</div>
              </div>
              <input type="checkbox" class="sp-switch" id="chkAutoSyncM" ${config.autoSyncViewport ? 'checked' : ''} />
            </label>
            <div class="ios-row">
              <div class="ios-row-text">
                <div class="ios-row-label">画面捕获方式</div>
              </div>
              <select class="ios-select" id="selCaptureBackend">
                <option value="auto" ${config.captureBackend === 'auto' ? 'selected' : ''}>自动（兼容 HDR）</option>
                <option value="gdi" ${config.captureBackend === 'gdi' ? 'selected' : ''}>仅 GDI（低开销）</option>
                <option value="wgc" ${config.captureBackend === 'wgc' ? 'selected' : ''} ${diagnostic !== null && !diagnostic.wgcSupported ? 'disabled' : ''}>强制 WGC（Win11 HDR）</option>
              </select>
            </div>
          </div>
        </div>

        <div class="ios-group-block">
          <div class="ios-group-title">诊断与小地图校准</div>
          <div class="ios-group-card">
            <div class="ios-row">
              <div class="ios-row-text">
                <div class="ios-row-label">当前状态</div>
                <div class="ios-row-sub">${escapeHtml(diagResTag)} · ${escapeHtml(diagBackendText)} · ${escapeHtml(diagHdrTag)}</div>
              </div>
              <span class="diag-summary-badge is-${diagTone}" title="${escapeHtml(`${diagStageLabel} · ${diagBackendText} · ${diagHdrTag}`)}"><span class="diag-status-dot"></span><span>${escapeHtml(diagStageLabel)}</span></span>
            </div>
            <div class="ios-row">
              <div class="ios-row-text">
                <div class="ios-row-label">异形屏与 HDR 诊断校准</div>
                <div class="ios-row-sub">21:9 / 16:10 宽屏或定位异常时实时预览微调</div>
              </div>
              <button type="button" class="tb-btn primary" id="btnOpenDiagnosticModal">打开校准界面</button>
            </div>
          </div>
        </div>
      `;
    }

    if (this.activeTab === 'keys') {
      const isDefaultHotkeys =
        config.hotkeyToggle === 'Alt+M' &&
        config.hotkeySync === 'Alt+S' &&
        config.hotkeyFindNearest === 'Alt+N';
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
        const displayVal = isRec ? (this.recordingPreview ?? '按下组合键...') : curVal;
        return `
          <div class="ios-row">
            <div class="ios-row-text">
              <div class="ios-row-label">${label}</div>
            </div>
            <button type="button" class="ios-hk-btn ${isRec ? 'is-recording' : ''} ${isErr ? 'is-error' : ''}" data-hotkey-recorder="${role}" title="点击后直接按下目标组合键">
              <span class="hk-rec-key">${escapeHtml(displayVal)}</span>
              <span class="hk-rec-hint">${isRec ? 'Esc 取消' : '录制'}</span>
            </button>
          </div>
        `;
      };

      const accentDotsHtml = ACCENT_PRESETS.map((p) => {
        const active = config.accentPreset === p.id;
        return `
          <button type="button" class="ios-accent-dot ${active ? 'active' : ''}" data-accent-preset="${p.id}" title="${p.label}" style="--dot-color:${p.swatch};"></button>
        `;
      }).join('');

      return `
        <div class="ios-group-block">
          <div class="ios-group-title-row">
            <span class="ios-group-title">全局快捷键</span>
            <button type="button" class="hk-reset-link" id="btnResetHotkeys" ${isDefaultHotkeys ? 'disabled' : ''}>恢复默认</button>
          </div>
          <div class="ios-group-card">
            ${renderRecRow('toggle', '展开 / 收起地图', config.hotkeyToggle)}
            ${renderRecRow('sync', '对齐游戏大地图', config.hotkeySync)}
            ${renderRecRow('findNearest', '寻找最近收集品', config.hotkeyFindNearest)}
            <label class="ios-row">
              <div class="ios-row-text">
                <div class="ios-row-label">置顶于游戏画面上方</div>
                <div class="ios-row-sub">游戏画面需设为无边框或窗口化</div>
              </div>
              <input type="checkbox" class="sp-switch" id="chkAlwaysOnTop" ${config.alwaysOnTop ? 'checked' : ''} />
            </label>
          </div>
          ${hkWarnHtml}
          ${hkRecorderErrHtml}
          ${hkRecorderOkHtml}
        </div>

        <div class="ios-group-block">
          <div class="ios-group-title">外观与配色</div>
          <div class="ios-group-card">
            <div class="ios-row">
              <div class="ios-row-text">
                <div class="ios-row-label">主题模式</div>
              </div>
              <div class="ios-seg">
                <button type="button" class="ios-seg-btn ${config.themeMode === 'dark' ? 'active' : ''}" data-theme-mode="dark">暗色</button>
                <button type="button" class="ios-seg-btn ${config.themeMode === 'light' ? 'active' : ''}" data-theme-mode="light">亮色</button>
              </div>
            </div>
            <div class="ios-row">
              <div class="ios-row-text">
                <div class="ios-row-label">界面强调色</div>
              </div>
              <div class="ios-accent-row">${accentDotsHtml}</div>
            </div>
          </div>
        </div>
      `;
    }

    // Tab: 'data' (地图数据、程序更新、进度存档与备份)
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
            <span id="packDlStageText">${escapeHtml(downloadProgress?.stage ?? packUpdateStatus.stage ?? '正在同步...')} · ${escapeHtml(downloadProgress?.file ?? packUpdateStatus.file ?? '')}</span>
            <span id="packDlPctText">${pct}%</span>
          </div>
          <div class="progress-track"><div class="progress-fill" id="packDlProgressFill" style="width:${pct}%"></div></div>
        </div>
      `
        : '';

    const packShortRef = packUpdateStatus.currentRef ? packUpdateStatus.currentRef.slice(0, 7) : null;
    let packSub = pack
      ? `已载入 ${pack.totalMarkers} 处点位${packShortRef ? `（${packShortRef}）` : ''}`
      : '首次使用请先下载离线地图数据（约 7 MB）';
    if (packUpdateStatus.state === 'checking') packSub = '正在检测地图数据更新...';
    else if (packUpdateStatus.state === 'upToDate') packSub = `已是最新地图数据（${pack?.totalMarkers ?? 0} 处）`;
    else if (packUpdateStatus.state === 'updated') packSub = '已自动更新至最新地图数据';
    else if (packUpdateStatus.state === 'error') packSub = packUpdateStatus.error ?? '检查更新失败';

    const curVer = `v${updateStatus.currentVersion.replace(/^v/i, '')}`;
    const latestVer = updateStatus.latestVersion
      ? `v${updateStatus.latestVersion.replace(/^v/i, '')}`
      : '';
    const updBusy = updateStatus.state === 'checking' || updateStatus.state === 'downloading';
    let updSub = `当前版本 ${curVer}`;
    if (updateStatus.state === 'checking') updSub = `当前版本 ${curVer} · 检测中...`;
    else if (updateStatus.state === 'upToDate') updSub = `当前版本 ${curVer} · 已是最新`;
    else if (updateStatus.state === 'downloading') updSub = `正在下载 ${latestVer}...`;
    else if (updateStatus.state === 'ready') updSub = `${latestVer} 已就绪，重启或下次打开自动升级`;
    else if (updateStatus.state === 'error') updSub = updateStatus.error ?? '检查更新失败';

    const updDlBarHtml =
      updateStatus.state === 'downloading'
        ? `
        <div class="dl-progress-wrap ios-inline-prog">
          <div class="dl-progress-meta">
            <span id="appUpdDlText">正在后台下载 ${escapeHtml(latestVer)}...</span>
            <span id="appUpdDlPct">${updateStatus.progressPct}%</span>
          </div>
          <div class="progress-track"><div class="progress-fill" id="appUpdDlFill" style="width:${updateStatus.progressPct}%"></div></div>
        </div>
      `
        : '';

    const effectivePackError =
      errorMessage ?? (packUpdateStatus.state === 'error' ? packUpdateStatus.error : null);
    const errHtml = effectivePackError
      ? `<div class="modal-alert danger">${escapeHtml(effectivePackError)}</div>`
      : '';

    const historyRowsHtml =
      progress.history.length > 0
        ? progress.history
            .map((h) => {
              const dt = new Date(h.timestampMs).toLocaleString('zh-CN', {
                month: '2-digit',
                day: '2-digit',
                hour: '2-digit',
                minute: '2-digit',
              });
              return `
                <div class="ios-row">
                  <div class="ios-row-text">
                    <div class="ios-row-label">${escapeHtml(reasonLabel(h.reason))} · 已收集 ${h.count} 项</div>
                    <div class="ios-row-sub">${dt}</div>
                  </div>
                  <button type="button" class="tb-btn" data-restore-idx="${h.index}">恢复</button>
                </div>
              `;
            })
            .join('')
        : `<div class="ios-row"><div class="ios-row-sub">导入、重置或批量操作前会自动保留最近 5 份备份。</div></div>`;

    return `
      <div class="ios-group-block">
        <div class="ios-group-title">地图数据与软件更新</div>
        <div class="ios-group-card">
          <div class="ios-row">
            <div class="ios-row-text">
              <div class="ios-row-label">地图数据</div>
              <div class="ios-row-sub">${escapeHtml(packSub)}</div>
            </div>
            <div class="ios-btn-pair">
              <button type="button" class="tb-btn primary" id="btnDownloadOnline" ${packBusy ? 'disabled' : ''}>
                ${packBusy ? '同步中...' : pack ? '检查更新' : '下载数据'}
              </button>
              <button type="button" class="tb-btn" id="btnPickLocalDir" ${packBusy ? 'disabled' : ''}>本地目录</button>
            </div>
          </div>
          ${dlProgressHtml}
          <div class="ios-row">
            <div class="ios-row-text">
              <div class="ios-row-label">程序版本</div>
              <div class="ios-row-sub ${updateStatus.state === 'error' ? 'is-error-text' : ''}">${escapeHtml(updSub)}</div>
            </div>
            ${
              updateStatus.state === 'ready'
                ? `<button type="button" class="tb-btn primary" id="btnInstallAppUpdate">立即重启更新</button>`
                : `<button type="button" class="tb-btn" id="btnCheckAppUpdate" ${updBusy ? 'disabled' : ''}>${updBusy ? '处理中...' : '检查更新'}</button>`
            }
          </div>
          ${updDlBarHtml}
        </div>
        ${errHtml}
      </div>

      <div class="ios-group-block">
        <div class="ios-group-title">进度存档（兼容 Gucia Library）</div>
        <div class="ios-group-card">
          <div class="ios-row">
            <div class="ios-row-text">
              <div class="ios-row-label">导出 / 导入进度</div>
              <div class="ios-row-sub">包含已收集、个人备忘、高度校准与「稍后再拿」</div>
            </div>
            <div class="ios-btn-pair">
              <button type="button" class="tb-btn" id="btnExportJson">导出</button>
              <button type="button" class="tb-btn" id="btnImportJson">导入</button>
            </div>
          </div>
          <div class="ios-row">
            <div class="ios-row-text">
              <div class="ios-row-label">清空收集进度</div>
              <div class="ios-row-sub">重置前自动留存历史备份</div>
            </div>
            <button type="button" class="tb-btn danger-outline" id="btnResetProgress">
              ${this.confirmReset ? '再点确认清空' : '重置进度'}
            </button>
          </div>
        </div>
      </div>

      <div class="ios-group-block">
        <div class="ios-group-title">自动备份</div>
        <div class="ios-group-card">${historyRowsHtml}</div>
      </div>

      ${
        pack
          ? `<div class="ios-group-block">
               <div class="ios-group-title">帮助</div>
               <div class="ios-group-card">
                 <div class="ios-row">
                   <div class="ios-row-text">
                     <div class="ios-row-label">新功能引导</div>
                     <div class="ios-row-sub">重新查看右键收集、高度标记、悬浮小地图与 HUD 等核心功能</div>
                   </div>
                   <button type="button" class="tb-btn" id="btnSettingsDataGuide">查看引导</button>
                 </div>
               </div>
             </div>`
          : ''
      }

      <div class="attribution-box">
        纯画面识别运行，0 注入 · 0 读内存。地图数据与攻略截图源自社区项目 <b>Gucia Library (Hyperlayer)</b>，本工具永久免费。
      </div>
    `;
  }

  private bindEvents(
    opts: DataSetupModalRenderOpts,
    config: AppConfig,
    pack: PackData | null,
    downloading: boolean,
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
      if (e.target === e.currentTarget && pack && !downloading) {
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

    this.el.querySelector('#selRadarRotate')?.addEventListener('change', (e) => {
      const val = (e.currentTarget as HTMLSelectElement).value === 'true';
      this.callbacks.onToggleRadarRotate(val);
    });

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

    this.el.querySelector('#selHudMaxItems')?.addEventListener('change', (e) => {
      const val = Number((e.currentTarget as HTMLSelectElement).value);
      if (Number.isFinite(val)) this.callbacks.onChangeHudMaxItems(val);
    });

    this.el.querySelector('#chkNavAutoNext')?.addEventListener('change', (e) => {
      this.callbacks.onToggleNavAutoNext(Boolean((e.currentTarget as HTMLInputElement).checked));
    });

    this.el.querySelector('#selHudDeferredMode')?.addEventListener('change', (e) => {
      const mode = (e.currentTarget as HTMLSelectElement).value as HudDeferredMode;
      this.callbacks.onChangeHudDeferredMode(mode);
    });

    this.el.querySelector('#chkHudHotkeyEnabled')?.addEventListener('change', (e) => {
      this.callbacks.onToggleHudHotkeyEnabled(Boolean((e.currentTarget as HTMLInputElement).checked));
    });

    this.el.querySelector('#selHudHotkeyMod')?.addEventListener('change', (e) => {
      const mod = (e.currentTarget as HTMLSelectElement).value as HudHotkeyModifier;
      this.callbacks.onChangeHudHotkeyModifier(mod);
    });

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

    this.el.querySelector('#selElevationFilter')?.addEventListener('change', (e) => {
      const filter = (e.currentTarget as HTMLSelectElement).value as ElevationFilter;
      this.callbacks.onChangeElevationFilter(filter);
    });

    this.bindDebouncedSlider('#rngWindowOpacity', '#txtWindowOpacity', (v) => `${v}%`, (v) => {
      this.callbacks.onChangeWindowOpacity(v / 100);
    });

    this.el.querySelector('#chkShowTrail')?.addEventListener('change', (e) => {
      this.callbacks.onToggleShowTrail(Boolean((e.currentTarget as HTMLInputElement).checked));
    });

    this.el.querySelector('#selTrailMinutes')?.addEventListener('change', (e) => {
      const mins = Number((e.currentTarget as HTMLSelectElement).value);
      if (Number.isFinite(mins)) this.callbacks.onChangeTrailWindow(mins);
    });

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

    this.el.querySelector('#selCaptureBackend')?.addEventListener('change', (e) => {
      const mode = (e.currentTarget as HTMLSelectElement).value as CaptureBackendMode;
      void this.callbacks.onChangeCaptureBackend(mode);
    });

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

    // Tab: data
    this.el.querySelector('#btnDownloadOnline')?.addEventListener('click', () => {
      if (pack) void this.callbacks.onCheckPackUpdate();
      else void this.callbacks.onDownloadOnlinePack();
    });

    this.el.querySelector('#btnPickLocalDir')?.addEventListener('click', async () => {
      const selected = await open({
        directory: true,
        multiple: false,
        title: '选择本地 Gucia Library 玩家包根目录',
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
        title: '导出《白银之城》收集进度 JSON',
        defaultPath: `silver_palace_progress_${new Date().toISOString().slice(0, 19).replace(/[:T]/g, '-')}.json`,
        filters: [{ name: 'JSON 进度文件', extensions: ['json'] }],
      });
      if (target) {
        await this.callbacks.onExportProgressToFile(target);
      }
    });

    this.el.querySelector('#btnImportJson')?.addEventListener('click', async () => {
      const selected = await open({
        multiple: false,
        title: '选择收集进度 JSON 文件',
        filters: [{ name: 'JSON 进度文件', extensions: ['json'] }],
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
  if (pct <= 28) return `${pct}% · 近`;
  if (pct <= 44) return `${pct}% · 适中`;
  if (pct <= 62) return `${pct}% · 远`;
  return `${pct}% · 超远`;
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
      return '导入前备份';
    case 'reset':
      return '重置前备份';
    case 'restore':
      return '恢复前备份';
    case 'batch_region':
      return '城区标完前备份';
    case 'batch_box':
      return '框选标完前备份';
    default:
      return '历史备份';
  }
}

function escapeHtml(text: string): string {
  return text
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');
}
