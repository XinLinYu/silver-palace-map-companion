import { invoke } from '@tauri-apps/api/core';
import { open, save } from '@tauri-apps/plugin-dialog';
import { iconHtml } from '../icons';
import type {
  AccentPreset,
  AppConfig,
  CaptureBackendMode,
  DownloadProgress,
  HotkeyProbeResult,
  HudHotkeyModifier,
  PackData,
  PackUpdateStatusPayload,
  ProgressSummary,
  ThemeMode,
  TrackingDiagnosticSnapshot,
  UpdateStatusPayload,
} from '../types';
import {
  activeBackendLabel,
  backendConfigLabel,
  roiSourceLabel,
} from './DiagnosticCalibrationModal';

export interface DataSetupModalCallbacks {
  onClose: () => void;
  onDownloadOnlinePack: () => Promise<void>;
  onCheckPackUpdate: () => Promise<void>;
  onSelectLocalPackDir: (dirPath: string) => Promise<void>;
  onCheckAppUpdate: () => Promise<void>;
  onInstallAppUpdate: () => Promise<void>;
  onChangeThemeMode: (mode: ThemeMode) => void;
  onChangeAccentPreset: (preset: AccentPreset) => void;
  onChangeCaptureBackend: (mode: CaptureBackendMode) => Promise<void>;
  onOpenDiagnosticModal: () => void;
  onSaveHotkeys: (hotkeyToggle: string, hotkeySync: string, alwaysOnTop: boolean) => Promise<void>;
  onToggleAlwaysOnTop: (alwaysOnTop: boolean) => void;
  onChangeHudMaxItems: (maxItems: number) => void;
  onToggleHudDualScreen: (enabled: boolean) => void;
  onToggleHudHotkeyEnabled: (enabled: boolean) => void;
  onChangeHudHotkeyModifier: (modifier: HudHotkeyModifier) => void;
  onResetHudGeometry: () => Promise<void>;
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

type HotkeyRole = 'toggle' | 'sync';

const ACCENT_PRESETS: Array<{ id: AccentPreset; label: string; swatch: string }> = [
  { id: 'cobalt', label: '冷钴蓝', swatch: '#3b82f6' },
  { id: 'silver-teal', label: '白银青', swatch: '#14b8a6' },
  { id: 'amber', label: '琥珀金', swatch: '#c98a2c' },
  { id: 'emerald', label: '翡翠绿', swatch: '#10a37f' },
  { id: 'violet', label: '暮光紫', swatch: '#7c6df0' },
  { id: 'rose', label: '绯樱红', swatch: '#d95872' },
];

export class DataSetupModal {
  private el: HTMLElement;
  private callbacks: DataSetupModalCallbacks;
  private confirmReset = false;
  private wasOpen = false;
  private closeTimer: number | null = null;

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
        this.recorderError = '普通按键需搭配 Ctrl / Alt / Shift 组合，或直接单按 F1~F12（防止误触游戏键位）';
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
        this.recorderError = '该快捷键为 Windows 系统保留组合键（如 Alt+F4 / Alt+Tab / Alt+Space），请改用其他组合';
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

    // 1. Probe validity, peer duplicate, HUD conflict, and live OS occupation before applying
    let probe: HotkeyProbeResult;
    try {
      const peerSpec = role === 'sync' ? opts.config.hotkeyToggle : opts.config.hotkeySync;
      probe = await invoke<HotkeyProbeResult>('probe_primary_hotkey', { spec, role, peerSpec });
    } catch (err) {
      this.recordingProbing = false;
      this.recorderError = `快捷键校验失败：${String(err)}`;
      this.recorderConflictRole = role;
      this.recordingPreview = null;
      this.render(opts);
      return;
    }

    if (!probe.ok || !probe.canonical) {
      this.recordingProbing = false;
      this.recorderError = probe.error ?? '该快捷键不可用，请更换其他组合键';
      this.recorderConflictRole = role;
      this.recordingPreview = null;
      // Keep recording armed so the player can immediately try another combo
      this.render(opts);
      return;
    }

    // 2. Cleanly exit recording state & commit through onSaveHotkeys (which rebinds OS hotkeys)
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

    try {
      await this.callbacks.onSaveHotkeys(nextToggle, nextSync, opts.config.alwaysOnTop);
      this.recorderSuccessMsg = `已生效：${role === 'toggle' ? '呼出 / 收起地图' : '对齐游戏大地图'} → ${canonical}`;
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
      // Always guarantee OS global hotkeys are never left suspended after recording concludes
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
      await this.callbacks.onSaveHotkeys('Alt+M', 'Alt+S', opts.config.alwaysOnTop);
      this.recorderSuccessMsg = '已恢复默认快捷键（Alt+M / Alt+S）';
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

  /** Updates map-pack download progress bar in place without rebuilding the modal DOM. */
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

  /** Updates app-update download progress bar in place without rebuilding the modal DOM. */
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
      progress,
      downloading,
      downloadProgress,
      packUpdateStatus,
      updateStatus,
      diagnostic,
      errorMessage,
      hotkeyWarning,
      hudHotkeyWarning,
      instant = false,
    } = opts;
    if (!visible) {
      this.confirmReset = false;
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
    const savedScrollTop = justOpened ? 0 : (this.el.querySelector('.modal-card')?.scrollTop ?? 0);

    this.wasOpen = true;
    this.el.hidden = false;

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
        <div class="dl-progress-wrap">
          <div class="dl-progress-meta">
            <span id="packDlStageText">${escapeHtml(downloadProgress?.stage ?? packUpdateStatus.stage ?? '正在同步...')} · ${escapeHtml(downloadProgress?.file ?? packUpdateStatus.file ?? '')}</span>
            <span id="packDlPctText">${pct}%</span>
          </div>
          <div class="progress-track"><div class="progress-fill" id="packDlProgressFill" style="width:${pct}%"></div></div>
        </div>
      `
        : '';

    const packShortRef = packUpdateStatus.currentRef
      ? packUpdateStatus.currentRef.slice(0, 7)
      : null;
    let packStatusSuffix = config.onlineCacheMode
      ? '支持启动自动检测与静默刷新'
      : '当前为本地目录模式（点击「检查地图更新」可切回在线自动同步）';
    if (packUpdateStatus.state === 'checking') {
      packStatusSuffix = '正在检测地图数据更新...';
    } else if (packUpdateStatus.state === 'upToDate') {
      packStatusSuffix = packShortRef
        ? `已是最新地图数据（${packShortRef}）`
        : '已是最新地图数据';
    } else if (packUpdateStatus.state === 'downloading') {
      packStatusSuffix = '发现新版地图数据，正在自动同步并刷新...';
    } else if (packUpdateStatus.state === 'updated') {
      const delta =
        packUpdateStatus.totalMarkers !== null && packUpdateStatus.previousMarkers !== null
          ? packUpdateStatus.totalMarkers - packUpdateStatus.previousMarkers
          : 0;
      const deltaTxt = delta > 0 ? `，新增 ${delta} 处` : delta < 0 ? `，精简 ${-delta} 处` : '';
      packStatusSuffix = packShortRef
        ? `已自动更新至最新（${packShortRef}${deltaTxt}）`
        : `已自动更新至最新${deltaTxt}`;
    } else if (packUpdateStatus.state === 'error') {
      packStatusSuffix = packUpdateStatus.error ?? '检测地图更新失败，请稍后重试';
    }

    const effectivePackError =
      errorMessage ?? (packUpdateStatus.state === 'error' ? packUpdateStatus.error : null);
    const errHtml = effectivePackError
      ? `<div class="modal-alert danger">${escapeHtml(effectivePackError)}</div>`
      : '';

    const historyHtml =
      progress.history.length > 0
        ? `<div class="history-list">${progress.history
            .map((h) => {
              const dt = new Date(h.timestampMs).toLocaleString('zh-CN', {
                month: '2-digit',
                day: '2-digit',
                hour: '2-digit',
                minute: '2-digit',
              });
              return `
                <div class="history-item">
                  <span>${escapeHtml(reasonLabel(h.reason))} · ${dt} · 已收集 ${h.count} 项</span>
                  <button type="button" class="tb-btn" data-restore-idx="${h.index}">恢复</button>
                </div>
              `;
            })
            .join('')}</div>`
        : '<div class="modal-desc compact">导入、重置或批量标记前，自动保留最近 5 份备份。</div>';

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
    const hudHkErrHtml = this.hudInlineError
      ? `<div class="modal-alert danger">${escapeHtml(this.hudInlineError)}</div>`
      : '';
    const hudHkWarnHtml =
      config.hudHotkeyEnabled && hudHotkeyWarning
        ? `<div class="modal-alert warn">${escapeHtml(hudHotkeyWarning)}</div>`
        : '';

    const curVer = `v${updateStatus.currentVersion.replace(/^v/i, '')}`;
    const latestVer = updateStatus.latestVersion
      ? `v${updateStatus.latestVersion.replace(/^v/i, '')}`
      : '';
    const updBusy = updateStatus.state === 'checking' || updateStatus.state === 'downloading';
    let updSubText = `当前版本 ${curVer} · 支持大陆直连检测与后台静默更新`;
    if (updateStatus.state === 'checking') {
      updSubText = `当前版本 ${curVer} · 正在检测新版本...`;
    } else if (updateStatus.state === 'upToDate') {
      updSubText = `当前版本 ${curVer} · 已是最新版本`;
    } else if (updateStatus.state === 'downloading') {
      updSubText = `发现新版本 ${latestVer}，正在后台静默下载...`;
    } else if (updateStatus.state === 'ready') {
      updSubText = `新版本 ${latestVer} 已下载就绪，重启即可完成更新`;
    } else if (updateStatus.state === 'error') {
      updSubText = `当前版本 ${curVer} · ${updateStatus.error ?? '检测失败，请稍后重试'}`;
    }

    const updDlBarHtml =
      updateStatus.state === 'downloading'
        ? `
        <div class="dl-progress-wrap">
          <div class="dl-progress-meta">
            <span id="appUpdDlText">正在后台下载 ${escapeHtml(latestVer)}...</span>
            <span id="appUpdDlPct">${updateStatus.progressPct}%</span>
          </div>
          <div class="progress-track"><div class="progress-fill" id="appUpdDlFill" style="width:${updateStatus.progressPct}%"></div></div>
        </div>
      `
        : '';

    const accentSwatchesHtml = ACCENT_PRESETS.map((p) => {
      const active = config.accentPreset === p.id;
      return `
        <button type="button" class="accent-swatch-btn ${active ? 'active' : ''}" data-accent-preset="${p.id}" title="${p.label}">
          <span class="accent-dot" style="background:${p.swatch}"></span>
          <span>${p.label}</span>
        </button>
      `;
    }).join('');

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
      : 'GDI（标准极速）';
    const diagHdrTag = diagnostic?.hdrEnabled
      ? `HDR 已开启 (${diagnostic.sdrWhiteNits} nits)`
      : 'SDR';
    const diagResTag =
      diagnostic && diagnostic.clientWidth > 0
        ? `${diagnostic.aspectBucket} · ${diagnostic.clientWidth}×${diagnostic.clientHeight} · ${roiSourceLabel(diagnostic.roiSource)}`
        : `${Object.keys(config.minimapRoiProfiles ?? {}).length > 0 ? `已保存 ${Object.keys(config.minimapRoiProfiles).length} 组异形屏校准` : '默认 16:9 适配（异形屏自动侦测）'}`;

    const isDefaultHotkeys = config.hotkeyToggle === 'Alt+M' && config.hotkeySync === 'Alt+S';

    const renderRecorderBtn = (role: HotkeyRole, label: string, curVal: string) => {
      const isRec = this.recordingRole === role;
      const isErr = this.recorderConflictRole === role;
      const displayVal = isRec ? (this.recordingPreview ?? '按下组合键...') : curVal;
      const hint = isRec ? 'Esc 取消' : '点击录制';
      return `
        <div class="hotkey-field">
          <label>${label}</label>
          <button type="button" class="hk-recorder-btn ${isRec ? 'is-recording' : ''} ${isErr ? 'is-error' : ''}" data-hotkey-recorder="${role}" title="点击后直接按下目标组合键（支持 Ctrl/Alt/Shift+按键 或 F1~F12）">
            <span class="hk-rec-icon">${iconHtml('keyboard', 14)}</span>
            <span class="hk-rec-key">${escapeHtml(displayVal)}</span>
            <span class="hk-rec-hint">${hint}</span>
          </button>
        </div>
      `;
    };

    this.el.innerHTML = `
      <div class="modal-backdrop ${justOpened ? 'is-open' : ''}" id="modalBackdrop">
        <div class="modal-card">
          <div class="modal-header">
            <div class="modal-title">${pack ? '设置' : '欢迎使用《白银之城 · 寻迹图鉴》'}</div>
            ${
              pack
                ? `<button type="button" class="tb-btn icon-only" id="btnCloseModal">${iconHtml('x', 16)}</button>`
                : ''
            }
          </div>

          <div class="modal-section">
            <div class="modal-section-title">地图数据</div>
            <div class="modal-desc">
              ${
                pack
                  ? `已载入 <b>${pack.totalMarkers}</b> 处点位（${pack.regions.length} 城区 · ${pack.indoor.scenes.length} 处地下），${escapeHtml(packStatusSuffix)}。`
                  : '一键直连下载全收集底图与点位（约 7 MB），或选用本地数据目录。'
              }
            </div>
            <div class="modal-actions">
              <button type="button" class="tb-btn primary" id="btnDownloadOnline" ${packBusy ? 'disabled' : ''}>
                ${iconHtml(pack ? 'refreshCw' : 'download', 15)}
                <span>${
                  packUpdateStatus.state === 'checking'
                    ? '检测更新中...'
                    : packBusy
                      ? '正在同步...'
                      : pack
                        ? '检查地图更新'
                        : '下载地图数据'
                }</span>
              </button>
              <button type="button" class="tb-btn" id="btnPickLocalDir" ${packBusy ? 'disabled' : ''}>
                ${iconHtml('folderOpen', 15)}
                <span>选择本地目录</span>
              </button>
            </div>
            ${dlProgressHtml}
            ${errHtml}
          </div>

          <div class="modal-section">
            <div class="modal-section-title">捕获后端与定位校准</div>
            <div class="diag-summary-card">
              <div class="diag-summary-top">
                <span class="diag-summary-badge is-${diagTone}">
                  <span class="diag-status-dot"></span>
                  <span>${escapeHtml(diagStageLabel)}</span>
                </span>
                <span class="diag-summary-meta">${escapeHtml(diagBackendText)} · ${escapeHtml(diagHdrTag)}</span>
              </div>
              <div class="diag-summary-sub">${escapeHtml(diagResTag)}</div>
            </div>
            <div class="hud-setting-row">
              <span class="hud-setting-label">画面捕获模式（HDR 兼容）</span>
              <div class="hud-seg-group">
                ${(['auto', 'gdi', 'wgc'] as CaptureBackendMode[])
                  .map((mode) => {
                    const disabled = mode === 'wgc' && diagnostic !== null && !diagnostic.wgcSupported;
                    return `<button type="button" class="dp-seg-btn ${config.captureBackend === mode ? 'active' : ''}" data-capture-backend="${mode}" ${disabled ? 'disabled' : ''}>${backendConfigLabel(mode)}</button>`;
                  })
                  .join('')}
              </div>
            </div>
            <div class="modal-row-between">
              <span class="modal-desc compact-inline">21:9 / 16:10 宽屏或 HDR 异常时可实时预览校准小地图。</span>
              <button type="button" class="tb-btn primary" id="btnOpenDiagnosticModal">
                ${iconHtml('activity', 14)}
                <span>定位诊断与校准</span>
              </button>
            </div>
          </div>

          <div class="modal-section">
            <div class="modal-section-title">外观与配色</div>
            <div class="appearance-row">
              <span class="appearance-label">主题模式</span>
              <div class="theme-seg">
                <button type="button" class="dp-seg-btn ${config.themeMode === 'dark' ? 'active' : ''}" data-theme-mode="dark">
                  ${iconHtml('moon', 13)}<span>暗色</span>
                </button>
                <button type="button" class="dp-seg-btn ${config.themeMode === 'light' ? 'active' : ''}" data-theme-mode="light">
                  ${iconHtml('sun', 13)}<span>亮色</span>
                </button>
              </div>
            </div>
            <div class="appearance-block">
              <span class="appearance-label">界面强调色</span>
              <div class="accent-grid">${accentSwatchesHtml}</div>
            </div>
          </div>

          <div class="modal-section">
            <div class="modal-section-title">软件更新</div>
            <div class="update-setting-row">
              <span class="modal-desc compact-inline ${updateStatus.state === 'error' ? 'is-error-text' : ''}">${escapeHtml(updSubText)}</span>
              <div class="update-setting-actions">
                ${
                  updateStatus.state === 'ready'
                    ? `<button type="button" class="tb-btn primary" id="btnInstallAppUpdate">${iconHtml('arrowDownToLine', 15)}<span>立即重启更新</span></button>`
                    : `<button type="button" class="tb-btn" id="btnCheckAppUpdate" ${updBusy ? 'disabled' : ''}>${iconHtml('refreshCw', 14)}<span>${updateStatus.state === 'checking' ? '检测中...' : updateStatus.state === 'downloading' ? '下载中...' : '检查更新'}</span></button>`
                }
              </div>
            </div>
            ${updDlBarHtml}
          </div>

          <div class="modal-section">
            <div class="modal-section-title">快捷键与置顶</div>
            ${hkWarnHtml}
            ${hkRecorderErrHtml}
            ${hkRecorderOkHtml}
            <div class="hotkey-grid">
              ${renderRecorderBtn('toggle', '呼出 / 收起地图', config.hotkeyToggle)}
              ${renderRecorderBtn('sync', '对齐游戏大地图', config.hotkeySync)}
            </div>
            <div class="hk-recorder-footnote">
              <span>支持 Ctrl / Alt / Shift 组合键或单按 F1~F12；自动检测系统占用与 HUD 热键冲突。</span>
              <button type="button" class="hk-reset-link" id="btnResetHotkeys" ${isDefaultHotkeys ? 'disabled' : ''}>恢复默认</button>
            </div>
            <div class="modal-row-between">
              <label class="modal-check">
                <input type="checkbox" class="sp-switch" id="chkAlwaysOnTop" ${config.alwaysOnTop ? 'checked' : ''} />
                <span>置顶于游戏上方（需无边框或窗口化）</span>
              </label>
            </div>
          </div>

          <div class="modal-section">
            <div class="modal-section-title">靠近感应 HUD</div>
            <div class="hud-setting-row">
              <span class="hud-setting-label">显示条数上限</span>
              <div class="hud-seg-group">
                ${[1, 2, 3, 4, 5]
                  .map(
                    (n) =>
                      `<button type="button" class="dp-seg-btn ${config.hudMaxItems === n ? 'active' : ''}" data-hud-max="${n}">${n}</button>`,
                  )
                  .join('')}
              </div>
            </div>
            <div class="hud-setting-row">
              <label class="modal-check">
                <input type="checkbox" class="sp-switch" id="chkHudDualScreen" ${config.hudAlwaysShowDualScreen ? 'checked' : ''} />
                <span>双屏时展开主地图也保持 HUD 显示</span>
              </label>
            </div>
            <div class="hud-setting-row">
              <label class="modal-check">
                <input type="checkbox" class="sp-switch" id="chkHudHotkeyEnabled" ${config.hudHotkeyEnabled ? 'checked' : ''} />
                <span>启用 HUD 快捷标点热键（仅显示候选时按需生效）</span>
              </label>
            </div>
            <div class="hud-setting-row">
              <span class="hud-setting-label">快捷标点前缀</span>
              <div class="hud-seg-group">
                ${(['Alt', 'Ctrl+Alt', 'Shift+Alt'] as HudHotkeyModifier[])
                  .map(
                    (mod) =>
                      `<button type="button" class="dp-seg-btn ${config.hudHotkeyModifier === mod ? 'active' : ''}" data-hud-mod="${mod}" ${config.hudHotkeyEnabled ? '' : 'disabled'}>${mod}</button>`,
                  )
                  .join('')}
              </div>
            </div>
            ${hudHkErrHtml}
            ${hudHkWarnHtml}
            <div class="hud-setting-row">
              <span class="hud-setting-label">停靠位置与容器宽高</span>
              <button type="button" class="tb-btn" id="btnResetHudGeom">
                ${iconHtml('rotateCcw', 14)}
                <span>重置 HUD 位置与尺寸</span>
              </button>
            </div>
          </div>

          <div class="modal-section">
            <div class="modal-section-title">进度存档（与 Gucia Library 互通）</div>
            <div class="modal-actions">
              <button type="button" class="tb-btn" id="btnExportJson">${iconHtml('download', 15)}<span>导出进度</span></button>
              <button type="button" class="tb-btn" id="btnImportJson">${iconHtml('upload', 15)}<span>导入进度</span></button>
              <button type="button" class="tb-btn danger-outline" id="btnResetProgress">
                ${iconHtml('trash2', 15)}
                <span>${this.confirmReset ? '再点一次确认清空' : '重置进度'}</span>
              </button>
            </div>
            ${historyHtml}
          </div>

          <div class="modal-section last">
            <div class="modal-section-title with-icon">
              ${iconHtml('shieldCheck', 15)}
              <span>快捷操作与说明</span>
            </div>
            <div class="shortcut-grid">
              <div class="shortcut-item"><kbd>滚轮</kbd><span>定点缩放地图</span></div>
              <div class="shortcut-item"><kbd>左键</kbd><span>看密码与实机截图</span></div>
              <div class="shortcut-item"><kbd>右键</kbd><span>一秒标为已收集</span></div>
              <div class="shortcut-item"><kbd>Shift + 拖拽</kbd><span>框选批量标完</span></div>
              <div class="shortcut-item shortcut-wide"><kbd>${escapeHtml(config.hudHotkeyModifier)}+1~5 / X</kbd><span>感应 HUD 出现时秒标对应条目，5 秒内撤销</span></div>
              <div class="shortcut-item shortcut-wide"><kbd>小浮球与 HUD</kbd><span>跑图自动穿透防误触，按 Alt 或出指针后可交互与拖拽</span></div>
            </div>
            <div class="attribution-box">
              纯画面识别运行，不触碰游戏进程与内存。地图数据与攻略截图源自社区项目 <b>Gucia Library (Hyperlayer)</b>（不列入代码开源许可，底图与截图权利归各自权利人所有），本工具永久免费。
            </div>
          </div>
        </div>
      </div>
    `;

    this.el.querySelector('#btnCloseModal')?.addEventListener('click', () => {
      this.confirmReset = false;
      this.cancelRecording(true);
      this.callbacks.onClose();
    });

    this.el.querySelector('#modalBackdrop')?.addEventListener('click', (e) => {
      if (e.target === e.currentTarget && pack && !downloading) {
        this.confirmReset = false;
        this.cancelRecording(true);
        this.callbacks.onClose();
      }
    });

    this.el.querySelector('#btnDownloadOnline')?.addEventListener('click', () => {
      if (pack) {
        void this.callbacks.onCheckPackUpdate();
      } else {
        void this.callbacks.onDownloadOnlinePack();
      }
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

    this.el.querySelectorAll<HTMLButtonElement>('[data-capture-backend]').forEach((btn) => {
      btn.addEventListener('click', () => {
        const mode = btn.dataset.captureBackend as CaptureBackendMode | undefined;
        if (mode && mode !== config.captureBackend) {
          void this.callbacks.onChangeCaptureBackend(mode);
        }
      });
    });

    this.el.querySelector('#btnOpenDiagnosticModal')?.addEventListener('click', () => {
      this.cancelRecording(true);
      this.callbacks.onOpenDiagnosticModal();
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

    this.el.querySelector('#btnCheckAppUpdate')?.addEventListener('click', () => {
      void this.callbacks.onCheckAppUpdate();
    });

    this.el.querySelector('#btnInstallAppUpdate')?.addEventListener('click', () => {
      void this.callbacks.onInstallAppUpdate();
    });

    this.el.querySelectorAll<HTMLButtonElement>('[data-hotkey-recorder]').forEach((btn) => {
      btn.addEventListener('click', () => {
        const role = btn.dataset.hotkeyRecorder as HotkeyRole | undefined;
        if (role) {
          this.startRecording(role);
        }
      });
    });

    this.el.querySelector('#btnResetHotkeys')?.addEventListener('click', () => {
      void this.resetDefaultHotkeys();
    });

    this.el.querySelector('#chkAlwaysOnTop')?.addEventListener('change', (e) => {
      const checked = Boolean((e.currentTarget as HTMLInputElement | null)?.checked);
      this.callbacks.onToggleAlwaysOnTop(checked);
    });

    this.el.querySelectorAll<HTMLButtonElement>('[data-hud-max]').forEach((btn) => {
      btn.addEventListener('click', () => {
        const val = Number(btn.dataset.hudMax);
        if (Number.isFinite(val) && val >= 1 && val <= 5 && val !== config.hudMaxItems) {
          this.callbacks.onChangeHudMaxItems(val);
        }
      });
    });

    this.el.querySelector('#chkHudDualScreen')?.addEventListener('change', (e) => {
      const checked = Boolean((e.currentTarget as HTMLInputElement | null)?.checked);
      this.callbacks.onToggleHudDualScreen(checked);
    });

    this.el.querySelector('#chkHudHotkeyEnabled')?.addEventListener('change', (e) => {
      const checked = Boolean((e.currentTarget as HTMLInputElement | null)?.checked);
      this.callbacks.onToggleHudHotkeyEnabled(checked);
    });

    this.el.querySelectorAll<HTMLButtonElement>('[data-hud-mod]').forEach((btn) => {
      btn.addEventListener('click', () => {
        const mod = btn.dataset.hudMod as HudHotkeyModifier | undefined;
        if (mod && mod !== config.hudHotkeyModifier) {
          this.callbacks.onChangeHudHotkeyModifier(mod);
        }
      });
    });

    this.el.querySelector('#btnResetHudGeom')?.addEventListener('click', () => {
      void this.callbacks.onResetHudGeometry();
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
        this.render(opts);
      }
    });

    this.el.querySelectorAll<HTMLButtonElement>('[data-restore-idx]').forEach((btn) => {
      btn.addEventListener('click', () => {
        const idx = Number(btn.dataset.restoreIdx);
        if (Number.isFinite(idx)) {
          void this.callbacks.onRestoreBackup(idx);
        }
      });
    });

    if (!justOpened && savedScrollTop > 0) {
      const cardEl = this.el.querySelector('.modal-card');
      if (cardEl) cardEl.scrollTop = savedScrollTop;
    }
  }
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
  if (/^Key([A-Z])$/.test(code)) {
    return code.slice(3);
  }
  if (/^Digit([0-9])$/.test(code)) {
    return code.slice(5);
  }
  if (/^F([1-9]|1[0-2])$/.test(code)) {
    return code;
  }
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
