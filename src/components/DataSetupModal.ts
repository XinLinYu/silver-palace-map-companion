import { open, save } from '@tauri-apps/plugin-dialog';
import { iconHtml } from '../icons';
import type {
  AccentPreset,
  AppConfig,
  DownloadProgress,
  PackData,
  ProgressSummary,
  ThemeMode,
  UpdateStatusPayload,
} from '../types';

export interface DataSetupModalCallbacks {
  onClose: () => void;
  onDownloadOnlinePack: () => Promise<void>;
  onSelectLocalPackDir: (dirPath: string) => Promise<void>;
  onCheckAppUpdate: () => Promise<void>;
  onInstallAppUpdate: () => Promise<void>;
  onChangeThemeMode: (mode: ThemeMode) => void;
  onChangeAccentPreset: (preset: AccentPreset) => void;
  onSaveHotkeys: (hotkeyToggle: string, hotkeySync: string, alwaysOnTop: boolean) => Promise<void>;
  onExportProgressToFile: (filePath: string) => Promise<void>;
  onImportProgressFromFile: (filePath: string) => Promise<void>;
  onRestoreBackup: (index: number) => Promise<void>;
  onResetProgress: () => Promise<void>;
}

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

  constructor(container: HTMLElement, callbacks: DataSetupModalCallbacks) {
    this.el = container;
    this.callbacks = callbacks;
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

  public render(opts: {
    visible: boolean;
    config: AppConfig;
    pack: PackData | null;
    progress: ProgressSummary;
    downloading: boolean;
    downloadProgress: DownloadProgress | null;
    updateStatus: UpdateStatusPayload;
    errorMessage: string | null;
    hotkeyWarning: string | null;
    instant?: boolean;
  }): void {
    const {
      visible,
      config,
      pack,
      progress,
      downloading,
      downloadProgress,
      updateStatus,
      errorMessage,
      hotkeyWarning,
      instant = false,
    } = opts;
    if (!visible) {
      this.confirmReset = false;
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

    // Preserve unsaved hotkey/alwaysOnTop drafts & focus if a background update/theme event re-renders the open modal
    let draftToggle = config.hotkeyToggle;
    let draftSync = config.hotkeySync;
    let draftAot = config.alwaysOnTop;
    let focusedInputId: string | null = null;
    let focusedSelStart: number | null = null;
    let focusedSelEnd: number | null = null;
    if (!justOpened) {
      const prevToggle = this.el.querySelector<HTMLInputElement>('#inpHotkeyToggle');
      const prevSync = this.el.querySelector<HTMLInputElement>('#inpHotkeySync');
      const prevAot = this.el.querySelector<HTMLInputElement>('#chkAlwaysOnTop');
      if (prevToggle) {
        draftToggle = prevToggle.value;
        if (document.activeElement === prevToggle) {
          focusedInputId = 'inpHotkeyToggle';
          focusedSelStart = prevToggle.selectionStart;
          focusedSelEnd = prevToggle.selectionEnd;
        }
      }
      if (prevSync) {
        draftSync = prevSync.value;
        if (document.activeElement === prevSync) {
          focusedInputId = 'inpHotkeySync';
          focusedSelStart = prevSync.selectionStart;
          focusedSelEnd = prevSync.selectionEnd;
        }
      }
      if (prevAot) {
        draftAot = prevAot.checked;
      }
    }

    this.wasOpen = true;
    this.el.hidden = false;

    const pct =
      downloadProgress && downloadProgress.total > 0
        ? Math.round((downloadProgress.current / downloadProgress.total) * 100)
        : 0;

    const dlProgressHtml =
      downloading || downloadProgress
        ? `
        <div class="dl-progress-wrap">
          <div class="dl-progress-meta">
            <span id="packDlStageText">${escapeHtml(downloadProgress?.stage ?? '正在同步...')} · ${escapeHtml(downloadProgress?.file ?? '')}</span>
            <span id="packDlPctText">${pct}%</span>
          </div>
          <div class="progress-track"><div class="progress-fill" id="packDlProgressFill" style="width:${pct}%"></div></div>
        </div>
      `
        : '';

    const errHtml = errorMessage
      ? `<div class="modal-alert danger">${escapeHtml(errorMessage)}</div>`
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
                  ? `已载入 <b>${pack.totalMarkers}</b> 处点位（${pack.regions.length} 城区 · ${pack.indoor.scenes.length} 处地下），支持国内直连更新。`
                  : '一键直连下载全收集底图与点位（约 7 MB），或选用本地数据目录。'
              }
            </div>
            <div class="modal-actions">
              <button type="button" class="tb-btn primary" id="btnDownloadOnline" ${downloading ? 'disabled' : ''}>
                ${iconHtml('download', 15)}
                <span>${downloading ? '正在同步...' : pack ? '更新地图数据' : '下载地图数据'}</span>
              </button>
              <button type="button" class="tb-btn" id="btnPickLocalDir" ${downloading ? 'disabled' : ''}>
                ${iconHtml('folderOpen', 15)}
                <span>选择本地目录</span>
              </button>
            </div>
            ${dlProgressHtml}
            ${errHtml}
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
            <div class="hotkey-grid">
              <div class="hotkey-field">
                <label>呼出 / 收起地图</label>
                <input class="tb-input" id="inpHotkeyToggle" value="${escapeHtml(draftToggle)}" placeholder="Alt+M" />
              </div>
              <div class="hotkey-field">
                <label>对齐游戏大地图</label>
                <input class="tb-input" id="inpHotkeySync" value="${escapeHtml(draftSync)}" placeholder="Alt+S" />
              </div>
            </div>
            <div class="modal-row-between">
              <label class="modal-check">
                <input type="checkbox" class="sp-switch" id="chkAlwaysOnTop" ${draftAot ? 'checked' : ''} />
                <span>置顶于游戏上方（需无边框或窗口化）</span>
              </label>
              <button type="button" class="tb-btn primary" id="btnSaveHotkeys">保存设置</button>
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
              <div class="shortcut-item shortcut-wide"><kbd>小浮球</kbd><span>跑图自动穿透防误触，按 Alt 或出指针后可点</span></div>
            </div>
            <div class="attribution-box">
              纯画面识别运行，不触碰游戏进程与内存。数据源自开源项目 <b>Gucia Library (Hyperlayer)</b>（MulanPSL-1.0），永久免费。
            </div>
          </div>
        </div>
      </div>
    `;

    this.el.querySelector('#btnCloseModal')?.addEventListener('click', () => {
      this.confirmReset = false;
      this.callbacks.onClose();
    });

    this.el.querySelector('#modalBackdrop')?.addEventListener('click', (e) => {
      if (e.target === e.currentTarget && pack && !downloading) {
        this.confirmReset = false;
        this.callbacks.onClose();
      }
    });

    this.el.querySelector('#btnDownloadOnline')?.addEventListener('click', () => {
      void this.callbacks.onDownloadOnlinePack();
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

    this.el.querySelector('#btnSaveHotkeys')?.addEventListener('click', () => {
      const toggle =
        (this.el.querySelector('#inpHotkeyToggle') as HTMLInputElement | null)?.value.trim() ||
        'Alt+M';
      const sync =
        (this.el.querySelector('#inpHotkeySync') as HTMLInputElement | null)?.value.trim() ||
        'Alt+S';
      const aot = Boolean(
        (this.el.querySelector('#chkAlwaysOnTop') as HTMLInputElement | null)?.checked,
      );
      void this.callbacks.onSaveHotkeys(toggle, sync, aot);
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
    if (focusedInputId) {
      const nextInp = this.el.querySelector<HTMLInputElement>(`#${focusedInputId}`);
      if (nextInp) {
        nextInp.focus();
        if (focusedSelStart !== null && focusedSelEnd !== null) {
          try {
            nextInp.setSelectionRange(focusedSelStart, focusedSelEnd);
          } catch {
            // ignore
          }
        }
      }
    }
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
