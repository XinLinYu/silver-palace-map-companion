import { open, save } from '@tauri-apps/plugin-dialog';
import { iconHtml } from '../icons';
import type { AppConfig, DownloadProgress, PackData, ProgressSummary } from '../types';

export interface DataSetupModalCallbacks {
  onClose: () => void;
  onDownloadOnlinePack: () => Promise<void>;
  onSelectLocalPackDir: (dirPath: string) => Promise<void>;
  onSaveHotkeys: (hotkeyToggle: string, hotkeySync: string, alwaysOnTop: boolean) => Promise<void>;
  onExportProgressToFile: (filePath: string) => Promise<void>;
  onImportProgressFromFile: (filePath: string) => Promise<void>;
  onRestoreBackup: (index: number) => Promise<void>;
  onResetProgress: () => Promise<void>;
}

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

  public render(opts: {
    visible: boolean;
    config: AppConfig;
    pack: PackData | null;
    progress: ProgressSummary;
    downloading: boolean;
    downloadProgress: DownloadProgress | null;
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
            <span>${escapeHtml(downloadProgress?.stage ?? '正在更新数据...')} · ${escapeHtml(downloadProgress?.file ?? '')}</span>
            <span>${pct}%</span>
          </div>
          <div class="progress-track"><div class="progress-fill" style="width:${pct}%"></div></div>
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
                  <button type="button" class="tb-btn" data-restore-idx="${h.index}">恢复备份</button>
                </div>
              `;
            })
            .join('')}</div>`
        : '<div class="modal-desc compact">导入、重置或批量标完前会自动留存最近 5 份进度备份。</div>';

    const hkWarnHtml = hotkeyWarning
      ? `<div class="modal-alert warn">${escapeHtml(hotkeyWarning)}</div>`
      : '';

    this.el.innerHTML = `
      <div class="modal-backdrop ${justOpened ? 'is-open' : ''}" id="modalBackdrop">
        <div class="modal-card">
          <div class="modal-header">
            <div class="modal-title">${pack ? '地图数据与偏好设置' : '欢迎使用《白银之城 · 寻迹图鉴》'}</div>
            ${
              pack
                ? `<button type="button" class="tb-btn icon-only" id="btnCloseModal">${iconHtml('x', 16)}</button>`
                : ''
            }
          </div>

          <div class="modal-section">
            <div class="modal-section-title">地图数据包（支持国内直连更新）</div>
            <div class="modal-desc">
              ${
                pack
                  ? `已就绪：共 <b>${pack.totalMarkers}</b> 处收集物，覆盖 ${pack.regions.length} 个地面城区与 ${pack.indoor.scenes.length} 处地下区域。内置多条国内高速镜像，无需科学上网即可更新点位与按需加载实机截图。`
                  : '点击下方按钮即可通过国内高速线路一键下载《白银之城》全收集底图与点位（约 7 MB），也可直接加载本地解压的 Gucia Library 数据文件夹。'
              }
            </div>
            <div class="modal-actions">
              <button type="button" class="tb-btn primary" id="btnDownloadOnline" ${downloading ? 'disabled' : ''}>
                ${iconHtml('download', 15)}
                <span>${downloading ? '正在高速同步...' : pack ? '直连更新地图缓存' : '一键下载地图数据'}</span>
              </button>
              <button type="button" class="tb-btn" id="btnPickLocalDir" ${downloading ? 'disabled' : ''}>
                ${iconHtml('folderOpen', 15)}
                <span>选择本地数据文件夹</span>
              </button>
            </div>
            ${dlProgressHtml}
            ${errHtml}
          </div>

          <div class="modal-section">
            <div class="modal-section-title">快捷键与置顶设置</div>
            ${hkWarnHtml}
            <div class="hotkey-grid">
              <div class="hotkey-field">
                <label>呼出 / 收起地图快捷键</label>
                <input class="tb-input" id="inpHotkeyToggle" value="${escapeHtml(config.hotkeyToggle)}" placeholder="例如 Alt+M" />
              </div>
              <div class="hotkey-field">
                <label>快速对齐游戏大地图快捷键</label>
                <input class="tb-input" id="inpHotkeySync" value="${escapeHtml(config.hotkeySync)}" placeholder="例如 Alt+S" />
              </div>
            </div>
            <div class="modal-row-between">
              <label class="modal-check">
                <input type="checkbox" class="sp-switch" id="chkAlwaysOnTop" ${config.alwaysOnTop ? 'checked' : ''} />
                <span>置顶于游戏画面上方（推荐游戏使用无边框窗口化）</span>
              </label>
              <button type="button" class="tb-btn primary" id="btnSaveHotkeys">保存设置</button>
            </div>
          </div>

          <div class="modal-section">
            <div class="modal-section-title">收集进度存档与备份（与 Gucia Library 互通）</div>
            <div class="modal-actions">
              <button type="button" class="tb-btn" id="btnExportJson">${iconHtml('download', 15)}<span>导出进度</span></button>
              <button type="button" class="tb-btn" id="btnImportJson">${iconHtml('upload', 15)}<span>导入进度</span></button>
              <button type="button" class="tb-btn danger-outline" id="btnResetProgress">
                ${iconHtml('trash2', 15)}
                <span>${this.confirmReset ? '再点一次确认清空' : '重置全部进度'}</span>
              </button>
            </div>
            ${historyHtml}
          </div>

          <div class="modal-section last">
            <div class="modal-section-title with-icon">
              ${iconHtml('shieldCheck', 16)}
              <span>快捷操作与安全说明</span>
            </div>
            <div class="attribution-box">
              操作提示：滚轮定点缩放 · 左键查看密码与实机截图 · 右键标点秒标已收集 · Shift + 左键拖拽框选批量标完；收为小浮球时正常跑图自动鼠标穿透防误触，按住 Alt 或打开游戏菜单出现指针后即可点击浮球。<br/>
              账号安全：本工具纯外部画面识别运行，不触碰游戏进程与内存。收集物点位、底图与图标源自开源社区项目 <b>Gucia Library (Hyperlayer)</b>，遵循 MulanPSL-1.0 开源许可并永久免费。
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
  }
}

function reasonLabel(reason: string): string {
  switch (reason) {
    case 'import':
      return '导入前自动备份';
    case 'reset':
      return '重置前自动备份';
    case 'restore':
      return '恢复前自动备份';
    case 'batch_region':
      return '城区一键标完前备份';
    case 'batch_box':
      return '框选批量标完前备份';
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
