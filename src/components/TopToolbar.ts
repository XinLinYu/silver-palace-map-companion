import { getCurrentWindow } from '@tauri-apps/api/window';
import { formatElevationShortTag, resolveMarkerElevation } from '../elevation';
import { brandEmblemSvg, iconHtml, windowRestoreSvg } from '../icons';
import { renderNativeMedallionHtml } from '../markerVisuals';
import type {
  ActiveMapView,
  AppConfig,
  ElevationFilter,
  ElevationLevel,
  HudRadiusPreset,
  MarkerRecord,
  PackData,
  UpdateStatusPayload,
} from '../types';
import { CustomSelect, type CustomSelectGroup } from './CustomSelect';

export interface TopToolbarCallbacks {
  onToggleSidebar: () => void;
  onSelectView: (view: ActiveMapView) => void;
  onJumpDistrict: (districtName: string) => void;
  onSearchChange: (q: string) => void;
  onPickSearchMarker: (marker: MarkerRecord) => void;
  onInstallUpdate: () => void;
  onToggleFollowPlayer: () => void;
  onSyncNow: () => void;
  onToggleHideCollected: () => void;
  onToggleLiveTrack: () => void;
  onToggleShowTrail: () => void;
  onChangeTrailWindow: (minutes: number) => void;
  onToggleShowElevationBadges: () => void;
  onChangeElevationFilter: (filter: ElevationFilter) => void;
  onToggleHudEnabled: () => void;
  onChangeHudRadiusPreset: (preset: HudRadiusPreset) => void;
  onClearTrail: () => void;
  onOpenDiagnosticModal: () => void;
  onToggleAutoSync: () => void;
  onOpacityChange: (val: number) => void;
  onToggleThemeMode: () => void;
  onOpenSettings: () => void;
  onCollapseToPill: () => void;
  onHideToTray: () => void;
  onToggleMaximize: () => void;
  onMinimizeWindow: () => void;
}

export interface TopToolbarRenderOpts {
  config: AppConfig;
  pack: PackData | null;
  collectedIds: Set<string>;
  elevationOverrides: Record<string, ElevationLevel>;
  elevationFilter: ElevationFilter;
  activeView: ActiveMapView;
  searchQuery: string;
  searchMatches: MarkerRecord[];
  activeSearchIndex: number;
  visionReady: boolean;
  syncing: boolean;
  followLocked: boolean;
  hasPlayerPose: boolean;
  isMaximized: boolean;
  sidebarCollapsed: boolean;
  updateStatus: UpdateStatusPayload;
}

export class TopToolbar {
  private el: HTMLElement;
  private callbacks: TopToolbarCallbacks;

  private dropdownOpen = false;
  private highlightedIdx = 0;
  private displayPopoverOpen = false;
  private updatePopoverOpen = false;
  private lastOpts: TopToolbarRenderOpts | null = null;

  private searchComboEl: HTMLElement | null = null;
  private searchInputEl: HTMLInputElement | null = null;
  private searchDropdownEl: HTMLElement | null = null;
  private searchNavEl: HTMLElement | null = null;
  private displayPopoverEl: HTMLElement | null = null;
  private updateMenuWrapEl: HTMLElement | null = null;
  private updatePopoverEl: HTMLElement | null = null;
  private layerSelect!: CustomSelect;
  private districtSelect!: CustomSelect;
  private displayCloseTimer: number | null = null;
  private updateCloseTimer: number | null = null;
  private searchCloseTimer: number | null = null;
  private opacityDebounceTimer: number | null = null;
  private lastBtnFollowKey = '';
  private lastBtnSyncKey = '';
  private lastBtnHideKey = '';
  private lastBtnThemeKey = '';
  private lastBtnMaxKey = '';
  private lastBtnUpdateKey = '';
  private lastDropdownRenderKey = '';
  private renderedDropdownItems: MarkerRecord[] = [];
  private memoPackRef: PackData | null | undefined = undefined;
  private memoLayerGroups: CustomSelectGroup[] = [];
  private memoLayerKey = 'none';
  private memoDistrictGroups: CustomSelectGroup[] = [];
  private memoDistrictKey = 'none';

  constructor(container: HTMLElement, callbacks: TopToolbarCallbacks) {
    this.el = container;
    this.callbacks = callbacks;
    this.mountSkeleton();

    document.addEventListener('mousedown', (e) => {
      const target = e.target as HTMLElement | null;
      if (this.dropdownOpen && !target?.closest('.search-combo')) {
        this.closeSearchDropdown();
      }
      if (this.displayPopoverOpen && !target?.closest('.display-menu-wrap')) {
        this.closeDisplayPopover();
      }
      if (this.updatePopoverOpen && !target?.closest('.update-menu-wrap')) {
        this.closeUpdatePopover();
      }
    });

    window.addEventListener('resize', () => {
      if (this.displayPopoverOpen && this.displayPopoverEl) {
        this.clampFloatingPopover(this.displayPopoverEl, 680);
      }
      if (this.updatePopoverOpen && this.updatePopoverEl) {
        this.clampFloatingPopover(this.updatePopoverEl, 380);
      }
      if (this.dropdownOpen && this.searchDropdownEl) {
        this.clampFloatingPopover(this.searchDropdownEl, 390);
      }
    });
  }

  public dismissOpenPopovers(): boolean {
    let dismissed = false;
    if (this.layerSelect?.isOpen()) {
      this.layerSelect.close();
      dismissed = true;
    }
    if (this.districtSelect?.isOpen()) {
      this.districtSelect.close();
      dismissed = true;
    }
    if (this.displayPopoverOpen) {
      this.closeDisplayPopover();
      dismissed = true;
    }
    if (this.updatePopoverOpen) {
      this.closeUpdatePopover();
      dismissed = true;
    }
    if (this.dropdownOpen) {
      this.closeSearchDropdown();
      dismissed = true;
    }
    return dismissed;
  }

  private closeSelectMenus(except?: CustomSelect): void {
    if (this.layerSelect && this.layerSelect !== except && this.layerSelect.isOpen()) {
      this.layerSelect.close();
    }
    if (this.districtSelect && this.districtSelect !== except && this.districtSelect.isOpen()) {
      this.districtSelect.close();
    }
  }

  private mountSkeleton(): void {
    this.el.innerHTML = `
      <div class="toolbar-left" id="tbDragLeft">
        <button type="button" class="tb-btn icon-only" id="btnToggleSidebar" title="展开或收起左侧清单">${iconHtml('panelLeft', 17)}</button>
        <div class="brand-lockup" id="brandDragArea" title="拖动移动窗口 · 双击切换全屏">
          ${brandEmblemSvg(26)}
          <span class="brand-title">白银之城 · 寻迹图鉴</span>
        </div>
        <div class="sp-select" id="selMapLayer"></div>
        <div class="sp-select" id="selDistrictJump"></div>
        <div class="search-combo">
          <span class="search-lead-ic">${iconHtml('search', 15)}</span>
          <input class="tb-input search-input" id="tbSearchInput" type="text" placeholder="搜宝箱 / 密码 / 区域..." autocomplete="off" />
          <div class="search-nav-group" id="searchNavGroup" hidden>
            <span class="search-count" id="searchCountText">0/0</span>
            <button type="button" class="search-mini-btn" id="btnSearchPrev" title="上一处">${iconHtml('chevronLeft', 14)}</button>
            <button type="button" class="search-mini-btn" id="btnSearchNext" title="下一处">${iconHtml('chevronRight', 14)}</button>
            <button type="button" class="search-mini-btn" id="btnSearchClear" title="清除搜索">${iconHtml('x', 13)}</button>
          </div>
          <div class="search-dropdown" id="searchDropdown" hidden></div>
        </div>
      </div>
      <div class="toolbar-actions" id="tbDragRight">
        <div class="update-menu-wrap" id="updateMenuWrap" hidden>
          <button type="button" class="tb-btn icon-only update-ready-btn" id="btnUpdateReady" title="新版本已下载就绪，点击更新">
            ${iconHtml('arrowDownToLine', 16)}
          </button>
          <div class="update-popover" id="updatePopover" hidden></div>
        </div>
        <button type="button" class="tb-btn" id="btnFollowPlayer" title="自动居中并跟随人物位置"></button>
        <button type="button" class="tb-btn" id="btnSyncNow" title="对齐游戏内已打开的大地图"></button>
        <button type="button" class="tb-btn" id="btnHideCollected" title="显示或隐藏已收集点位"></button>
        <div class="display-menu-wrap">
          <button type="button" class="tb-btn" id="btnDisplayMenu" title="调整轨迹、高度与透明度">
            ${iconHtml('sliders', 15)}
            <span>轨迹与显示</span>
          </button>
          <div class="display-popover" id="displayPopover" hidden></div>
        </div>
        <button type="button" class="tb-btn icon-only" id="btnThemeMode" title="切换暗色 / 亮色模式"></button>
        <button type="button" class="tb-btn" id="btnSettings" title="更新、外观、数据与快捷键">
          ${iconHtml('settings', 15)}
          <span>设置</span>
        </button>
        <span class="tb-divider"></span>
        <button type="button" class="tb-btn gold-soft" id="btnPill" title="收起为罗盘小浮球">
          ${iconHtml('minimize2', 15)}
          <span>浮球</span>
        </button>
      </div>
      <div class="win-controls" id="winControls">
        <button type="button" class="win-btn" id="btnWinMin" title="最小化">${iconHtml('minus', 15)}</button>
        <button type="button" class="win-btn" id="btnWinMax" title="最大化 / 还原"></button>
        <button type="button" class="win-btn close" id="btnWinClose" title="关闭">${iconHtml('x', 16)}</button>
      </div>
    `;

    this.searchComboEl = this.el.querySelector('.search-combo');
    this.searchInputEl = this.el.querySelector('#tbSearchInput');
    this.searchDropdownEl = this.el.querySelector('#searchDropdown');
    this.searchNavEl = this.el.querySelector('#searchNavGroup');
    this.displayPopoverEl = this.el.querySelector('#displayPopover');
    this.updateMenuWrapEl = this.el.querySelector('#updateMenuWrap');
    this.updatePopoverEl = this.el.querySelector('#updatePopover');

    // Frameless window drag & animated double-click maximize on toolbar whitespace / brand
    this.el.addEventListener('mousedown', (e) => {
      if (e.button !== 0) return;
      const target = e.target as HTMLElement;
      if (
        target.closest(
          'button, input, select, .sp-select, .search-combo, .display-menu-wrap, .update-menu-wrap, .win-controls',
        )
      ) {
        return;
      }
      if (e.detail === 2) {
        this.callbacks.onToggleMaximize();
      } else {
        void getCurrentWindow().startDragging();
      }
    });

    this.el.querySelector('#btnToggleSidebar')?.addEventListener('click', () => {
      this.callbacks.onToggleSidebar();
    });

    this.layerSelect = new CustomSelect(this.el.querySelector('#selMapLayer')!, {
      ariaLabel: '切换地面与地下区域',
      title: '切换地面与地下区域',
      leadIcon: 'layers',
      placeholder: '白银城地面',
      stateful: true,
      menuMinWidth: 268,
      maxMenuHeight: 420,
      onBeforeOpen: () => {
        this.closeSelectMenus(this.layerSelect);
        if (this.displayPopoverOpen) this.closeDisplayPopover();
        if (this.updatePopoverOpen) this.closeUpdatePopover();
        if (this.dropdownOpen) this.closeSearchDropdown();
      },
      onSelect: (val) => {
        if (val === 'surface') {
          this.callbacks.onSelectView({ kind: 'surface' });
        } else {
          const [, sceneId, floorId] = val.split(':');
          if (sceneId && floorId) {
            this.callbacks.onSelectView({ kind: 'indoor', sceneId, floorId });
          }
        }
      },
    });

    this.districtSelect = new CustomSelect(this.el.querySelector('#selDistrictJump')!, {
      ariaLabel: '快速前往城区',
      title: '快速前往城区',
      leadIcon: 'compass',
      placeholder: '前往城区',
      stateful: false,
      menuMinWidth: 256,
      maxMenuHeight: 440,
      onBeforeOpen: () => {
        this.closeSelectMenus(this.districtSelect);
        if (this.displayPopoverOpen) this.closeDisplayPopover();
        if (this.updatePopoverOpen) this.closeUpdatePopover();
        if (this.dropdownOpen) this.closeSearchDropdown();
      },
      onSelect: (name) => {
        if (name) {
          this.callbacks.onJumpDistrict(name);
        }
      },
    });

    // Search input + autocomplete navigation
    this.searchInputEl?.addEventListener('input', () => {
      this.closeSelectMenus();
      const q = this.searchInputEl?.value ?? '';
      this.highlightedIdx = 0;
      this.dropdownOpen = q.trim().length > 0;
      this.callbacks.onSearchChange(q);
    });

    this.searchInputEl?.addEventListener('focus', () => {
      this.closeSelectMenus();
      if ((this.searchInputEl?.value ?? '').trim().length > 0) {
        this.dropdownOpen = true;
        this.renderSearchDropdown();
      }
    });

    this.searchInputEl?.addEventListener('keydown', (e) => {
      const matches = this.lastOpts?.searchMatches ?? [];
      if (e.key === 'ArrowDown') {
        e.preventDefault();
        if (matches.length > 0) {
          const wasOpen = this.dropdownOpen;
          this.dropdownOpen = true;
          const cap = Math.min(matches.length, 40);
          this.highlightedIdx = (this.highlightedIdx + 1) % cap;
          if (wasOpen && this.renderedDropdownItems.length === cap) {
            this.updateSearchHighlightInPlace();
          } else {
            this.renderSearchDropdown();
          }
        }
      } else if (e.key === 'ArrowUp') {
        e.preventDefault();
        if (matches.length > 0) {
          const wasOpen = this.dropdownOpen;
          this.dropdownOpen = true;
          const cap = Math.min(matches.length, 40);
          this.highlightedIdx = (this.highlightedIdx - 1 + cap) % cap;
          if (wasOpen && this.renderedDropdownItems.length === cap) {
            this.updateSearchHighlightInPlace();
          } else {
            this.renderSearchDropdown();
          }
        }
      } else if (e.key === 'Enter') {
        e.preventDefault();
        if (matches.length > 0) {
          const targetIdx = this.dropdownOpen
            ? Math.min(this.highlightedIdx, matches.length - 1)
            : ((this.lastOpts?.activeSearchIndex ?? -1) + 1) % matches.length;
          this.highlightedIdx = targetIdx;
          this.closeSearchDropdown();
          this.callbacks.onPickSearchMarker(matches[targetIdx]);
        }
      } else if (e.key === 'Escape') {
        this.closeSearchDropdown();
      }
    });

    // Single delegated listener on search dropdown (zero per-row closures on every keystroke)
    this.searchDropdownEl?.addEventListener('mousedown', (e) => {
      if ((e.target as HTMLElement | null)?.closest('[data-search-idx]')) {
        e.preventDefault();
      }
    });
    this.searchDropdownEl?.addEventListener('click', (e) => {
      const btn = (e.target as HTMLElement | null)?.closest<HTMLButtonElement>('[data-search-idx]');
      if (!btn) return;
      const idx = Number(btn.dataset.searchIdx);
      const picked = this.renderedDropdownItems[idx];
      if (picked) {
        this.highlightedIdx = idx;
        this.closeSearchDropdown();
        this.callbacks.onPickSearchMarker(picked);
      }
    });

    this.el.querySelector('#btnSearchPrev')?.addEventListener('click', () => {
      this.stepSearchResult(-1);
    });
    this.el.querySelector('#btnSearchNext')?.addEventListener('click', () => {
      this.stepSearchResult(1);
    });
    this.el.querySelector('#btnSearchClear')?.addEventListener('click', () => {
      if (this.searchInputEl) this.searchInputEl.value = '';
      this.highlightedIdx = 0;
      this.closeSearchDropdown(true);
      this.callbacks.onSearchChange('');
    });

    this.el.querySelector('#btnUpdateReady')?.addEventListener('click', () => {
      if (this.updatePopoverOpen) {
        this.closeUpdatePopover();
      } else {
        this.openUpdatePopover();
      }
    });
    this.el.querySelector('#btnFollowPlayer')?.addEventListener('click', () => {
      this.callbacks.onToggleFollowPlayer();
    });
    this.el.querySelector('#btnSyncNow')?.addEventListener('click', () => {
      this.callbacks.onSyncNow();
    });
    this.el.querySelector('#btnHideCollected')?.addEventListener('click', () => {
      this.callbacks.onToggleHideCollected();
    });
    this.el.querySelector('#btnDisplayMenu')?.addEventListener('click', () => {
      if (this.displayPopoverOpen) {
        this.closeDisplayPopover();
      } else {
        this.openDisplayPopover();
      }
    });
    this.el.querySelector('#btnThemeMode')?.addEventListener('click', () => {
      this.callbacks.onToggleThemeMode();
    });
    this.el.querySelector('#btnSettings')?.addEventListener('click', () => {
      this.callbacks.onOpenSettings();
    });
    this.el.querySelector('#btnPill')?.addEventListener('click', () => {
      this.callbacks.onCollapseToPill();
    });

    // In-app custom window control buttons with cubic-bezier window motion
    this.el.querySelector('#btnWinMin')?.addEventListener('click', () => {
      this.callbacks.onMinimizeWindow();
    });
    this.el.querySelector('#btnWinMax')?.addEventListener('click', () => {
      this.callbacks.onToggleMaximize();
    });
    this.el.querySelector('#btnWinClose')?.addEventListener('click', () => {
      void getCurrentWindow().close();
    });
  }

  private openDisplayPopover(): void {
    if (!this.displayPopoverEl) return;
    this.closeSelectMenus();
    if (this.updatePopoverOpen) this.closeUpdatePopover();
    if (this.dropdownOpen) this.closeSearchDropdown();
    if (this.displayCloseTimer !== null) {
      window.clearTimeout(this.displayCloseTimer);
      this.displayCloseTimer = null;
    }
    this.displayPopoverOpen = true;
    this.el.querySelector('#btnDisplayMenu')?.classList.add('active');
    if (this.lastOpts) {
      this.renderDisplayPopover(
        this.lastOpts.config,
        this.lastOpts.elevationFilter,
        this.lastOpts.activeView.kind === 'indoor',
      );
    }
    this.displayPopoverEl.classList.remove('is-closing', 'is-open');
    this.displayPopoverEl.hidden = false;
    void this.displayPopoverEl.offsetWidth;
    this.displayPopoverEl.classList.add('is-open');
    this.clampFloatingPopover(this.displayPopoverEl, 680);
  }

  private openUpdatePopover(): void {
    if (!this.updatePopoverEl || !this.lastOpts) return;
    this.closeSelectMenus();
    if (this.displayPopoverOpen) this.closeDisplayPopover();
    if (this.dropdownOpen) this.closeSearchDropdown();
    if (this.updateCloseTimer !== null) {
      window.clearTimeout(this.updateCloseTimer);
      this.updateCloseTimer = null;
    }
    this.updatePopoverOpen = true;
    this.renderUpdatePopover(this.lastOpts.updateStatus);
    this.updatePopoverEl.classList.remove('is-closing', 'is-open');
    this.updatePopoverEl.hidden = false;
    void this.updatePopoverEl.offsetWidth;
    this.updatePopoverEl.classList.add('is-open');
    this.clampFloatingPopover(this.updatePopoverEl, 380);
  }

  private closeUpdatePopover(immediate = false): void {
    this.updatePopoverOpen = false;
    const pop = this.updatePopoverEl;
    if (!pop || pop.hidden) return;
    if (this.updateCloseTimer !== null) {
      window.clearTimeout(this.updateCloseTimer);
      this.updateCloseTimer = null;
    }
    if (immediate) {
      pop.classList.remove('is-open', 'is-closing');
      pop.hidden = true;
      return;
    }
    pop.classList.remove('is-open');
    pop.classList.add('is-closing');
    this.updateCloseTimer = window.setTimeout(() => {
      pop.classList.remove('is-closing');
      pop.hidden = true;
      this.updateCloseTimer = null;
    }, 150);
  }

  private renderUpdatePopover(st: UpdateStatusPayload): void {
    if (!this.updatePopoverEl) return;
    const ver = st.latestVersion ? `v${st.latestVersion.replace(/^v/i, '')}` : '新版本';
    const notesText = (st.notes ?? '').trim();
    const notesLines = notesText
      ? notesText
          .split(/\r?\n/)
          .map((l) => l.trim())
          .filter(Boolean)
          .map((l) => `<div class="upd-note-line">${escapeHtml(l)}</div>`)
          .join('')
      : '<div class="upd-note-line">包含功能优化与体验修复。</div>';

    this.updatePopoverEl.innerHTML = `
      <div class="upd-pop-head">
        <span class="upd-pop-title">新版本 ${escapeHtml(ver)} 已就绪</span>
        <span class="upd-pop-meta">当前 v${escapeHtml(st.currentVersion)}</span>
      </div>
      <div class="upd-pop-notes">${notesLines}</div>
      <div class="upd-pop-foot">
        <span class="upd-pop-hint">自动保留地图缓存与收集进度</span>
        <button type="button" class="tb-btn primary" id="btnPopoverInstallUpdate">立即重启更新</button>
      </div>
    `;
    this.updatePopoverEl
      .querySelector('#btnPopoverInstallUpdate')
      ?.addEventListener('click', () => {
        this.closeUpdatePopover(true);
        this.callbacks.onInstallUpdate();
      });
  }

  private closeDisplayPopover(immediate = false): void {
    this.displayPopoverOpen = false;
    const hasElevFilter = Boolean(this.lastOpts && this.lastOpts.elevationFilter !== 'all');
    this.el.querySelector('#btnDisplayMenu')?.classList.toggle('active', hasElevFilter);
    const pop = this.displayPopoverEl;
    if (!pop || pop.hidden) return;
    if (this.displayCloseTimer !== null) {
      window.clearTimeout(this.displayCloseTimer);
      this.displayCloseTimer = null;
    }
    if (immediate) {
      pop.classList.remove('is-open', 'is-closing');
      pop.hidden = true;
      return;
    }
    pop.classList.remove('is-open');
    pop.classList.add('is-closing');
    this.displayCloseTimer = window.setTimeout(() => {
      pop.classList.remove('is-closing');
      pop.hidden = true;
      this.displayCloseTimer = null;
    }, 160);
  }

  private closeSearchDropdown(immediate = false): void {
    this.dropdownOpen = false;
    const drop = this.searchDropdownEl;
    if (!drop || drop.hidden) return;
    if (this.searchCloseTimer !== null) {
      window.clearTimeout(this.searchCloseTimer);
      this.searchCloseTimer = null;
    }
    if (immediate) {
      drop.classList.remove('is-open', 'is-closing');
      drop.hidden = true;
      return;
    }
    drop.classList.remove('is-open');
    drop.classList.add('is-closing');
    this.searchCloseTimer = window.setTimeout(() => {
      drop.classList.remove('is-closing');
      drop.hidden = true;
      this.searchCloseTimer = null;
    }, 150);
  }

  /** Keeps floating popovers/dropdowns cleanly inside both horizontal and vertical viewport bounds. */
  private clampFloatingPopover(pop: HTMLElement, maxHCap: number): void {
    pop.style.left = '';
    pop.style.right = '';
    const parent = pop.parentElement;
    if (!parent) return;
    const pr = parent.getBoundingClientRect();
    // Measure untransformed layout width so entrance scale(0.975) never skews clamping
    const width = pop.offsetWidth || pop.getBoundingClientRect().width;
    if (width <= 0) return;

    const margin = 10;
    const vw = window.innerWidth;
    const vh = window.innerHeight;
    const alignRight = getComputedStyle(pop).right === '0px';
    let desiredLeft = alignRight ? pr.right - width : pr.left;
    if (desiredLeft + width > vw - margin) {
      desiredLeft = vw - margin - width;
    }
    if (desiredLeft < margin) {
      desiredLeft = margin;
    }
    pop.style.left = `${Math.round(desiredLeft - pr.left)}px`;
    pop.style.right = 'auto';

    const availH = Math.max(160, Math.floor(vh - pr.bottom - 18));
    pop.style.maxHeight = `${Math.min(maxHCap, availH)}px`;
  }

  public stepSearchResult(delta: number): void {
    const opts = this.lastOpts;
    if (!opts || opts.searchMatches.length === 0) return;
    const n = opts.searchMatches.length;
    const base = opts.activeSearchIndex < 0 ? (delta > 0 ? -1 : 0) : opts.activeSearchIndex;
    const next = (base + delta + n) % n;
    this.highlightedIdx = Math.min(next, 39);
    this.callbacks.onPickSearchMarker(opts.searchMatches[next]);
  }

  public setSearchInputProgrammatically(q: string): void {
    if (this.searchInputEl) {
      this.searchInputEl.value = q;
    }
    this.highlightedIdx = 0;
    this.dropdownOpen = q.trim().length > 0;
    this.callbacks.onSearchChange(q);
  }

  public render(opts: TopToolbarRenderOpts): void {
    this.lastOpts = opts;
    const {
      config,
      pack,
      activeView,
      searchQuery,
      syncing,
      followLocked,
      hasPlayerPose,
      isMaximized,
      sidebarCollapsed,
    } = opts;

    // 0. Sidebar toggle active visual indicator
    const btnSidebar = this.el.querySelector('#btnToggleSidebar') as HTMLButtonElement | null;
    if (btnSidebar) {
      btnSidebar.classList.toggle('is-sidebar-open', !sidebarCollapsed);
      btnSidebar.title = sidebarCollapsed ? '展开左侧清单' : '收起左侧清单';
    }

    // 1 & 2. Memoize Map Layer & District Jump options by pack reference (zero per-render rebuilds)
    if (this.memoPackRef !== pack) {
      this.memoPackRef = pack;
      this.memoLayerKey = pack
        ? pack.indoor.scenes.map((sc) => `${sc.id}:${sc.floors.map((f) => f.id).join(',')}`).join('|')
        : 'none';
      const layerGroups: CustomSelectGroup[] = [
        {
          label: '地表主图',
          tone: 'default',
          options: [{ value: 'surface', label: '白银城地面', tone: 'default' }],
        },
      ];
      if (pack && pack.indoor.scenes.length > 0) {
        const undergroundOpts = pack.indoor.scenes.flatMap((sc) => {
          const shortScene = sc.name.replace(/·下水道$/, '');
          return sc.floors.map((fl) => ({
            value: `indoor:${sc.id}:${fl.id}`,
            label: sc.name,
            triggerLabel: `${shortScene} · ${fl.label}`,
            tooltip: `${sc.name} · ${fl.label}`,
            meta: fl.label,
            tone: 'underground' as const,
          }));
        });
        if (undergroundOpts.length > 0) {
          layerGroups.push({
            label: '地下下水道',
            tone: 'underground',
            options: undergroundOpts,
          });
        }
      }
      this.memoLayerGroups = layerGroups;

      this.memoDistrictKey = pack
        ? `${pack.regions.map((r) => r.name).join('|')}::${pack.indoor.scenes.map((s) => s.name).join('|')}`
        : 'none';
      const districtGroups: CustomSelectGroup[] = [];
      if (pack) {
        if (pack.regions.length > 0) {
          districtGroups.push({
            label: '白银城城区',
            tone: 'default',
            layout: 'grid-2',
            options: pack.regions.map((reg) => ({
              value: reg.name,
              label: reg.name,
              tone: 'default',
            })),
          });
        }
        if (pack.indoor.scenes.length > 0) {
          districtGroups.push({
            label: '地下区域',
            tone: 'underground',
            layout: 'list',
            options: pack.indoor.scenes.map((sc) => ({
              value: sc.name,
              label: sc.name,
              meta: sc.floors.length > 1 ? `${sc.floors.length} 层` : sc.floors[0]?.label,
              tone: 'underground',
            })),
          });
        }
      }
      this.memoDistrictGroups = districtGroups;
    }
    this.layerSelect.setOptions(this.memoLayerGroups, this.memoLayerKey);
    const desiredLayerVal =
      activeView.kind === 'surface'
        ? 'surface'
        : `indoor:${activeView.sceneId}:${activeView.floorId}`;
    this.layerSelect.setValue(desiredLayerVal);
    this.districtSelect.setOptions(this.memoDistrictGroups, this.memoDistrictKey);

    // 3. Keep search input value synced without disturbing typing caret
    if (this.searchInputEl && document.activeElement !== this.searchInputEl) {
      this.searchInputEl.value = searchQuery;
    }
    this.renderSearchNav();
    this.renderSearchDropdown();

    // 4. Action buttons (diffed by state key so unchanged SVGs & DOM nodes are never rebuilt)
    const updStatus = opts.updateStatus;
    const updReady = updStatus.state === 'ready';
    const updKey = `${updReady ? 1 : 0}:${updStatus.latestVersion ?? ''}`;
    if (updKey !== this.lastBtnUpdateKey) {
      this.lastBtnUpdateKey = updKey;
      if (this.updateMenuWrapEl) {
        this.updateMenuWrapEl.hidden = !updReady;
      }
      const btnUpd = this.el.querySelector('#btnUpdateReady') as HTMLButtonElement | null;
      if (btnUpd && updReady) {
        const ver = updStatus.latestVersion ? `v${updStatus.latestVersion.replace(/^v/i, '')}` : '新版本';
        btnUpd.title = `${ver} 已下载就绪，点击更新`;
      }
      if (!updReady && this.updatePopoverOpen) {
        this.closeUpdatePopover(true);
      }
    }

    const btnFollow = this.el.querySelector('#btnFollowPlayer') as HTMLButtonElement | null;
    if (btnFollow) {
      const activeFollow = config.liveTrackPlayer && followLocked;
      const followKey = `${config.liveTrackPlayer ? 1 : 0}:${activeFollow ? 1 : 0}:${hasPlayerPose ? 1 : 0}`;
      if (followKey !== this.lastBtnFollowKey) {
        this.lastBtnFollowKey = followKey;
        btnFollow.className = `tb-btn ${activeFollow ? 'active is-tracking-live' : hasPlayerPose ? 'primary' : ''}`;
        const followLabel = !config.liveTrackPlayer
          ? '人物定位已关'
          : activeFollow
            ? hasPlayerPose
              ? '跟随人物'
              : '等待定位'
            : hasPlayerPose
              ? '回到人物'
              : '开启跟随';
        btnFollow.innerHTML = `${iconHtml('locateFixed', 15)}<span>${followLabel}</span>`;
      }
    }

    const btnSync = this.el.querySelector('#btnSyncNow') as HTMLButtonElement | null;
    if (btnSync) {
      const syncKey = syncing ? '1' : '0';
      if (syncKey !== this.lastBtnSyncKey) {
        this.lastBtnSyncKey = syncKey;
        btnSync.disabled = syncing;
        btnSync.className = `tb-btn primary ${syncing ? 'is-syncing' : ''}`;
        btnSync.innerHTML = `${iconHtml('crosshair', 15)}<span>${syncing ? '匹配中...' : '对齐大地图'}</span>`;
      }
    }

    const btnHide = this.el.querySelector('#btnHideCollected') as HTMLButtonElement | null;
    if (btnHide) {
      const hideKey = config.hideCollected ? '1' : '0';
      if (hideKey !== this.lastBtnHideKey) {
        this.lastBtnHideKey = hideKey;
        btnHide.className = `tb-btn ${config.hideCollected ? 'active' : ''}`;
        btnHide.innerHTML = `${iconHtml(config.hideCollected ? 'eyeOff' : 'eye', 15)}<span>${
          config.hideCollected ? '已隐藏收集' : '显示已收集'
        }</span>`;
      }
    }

    const isUnderground = activeView.kind === 'indoor';
    const btnDisplay = this.el.querySelector('#btnDisplayMenu') as HTMLButtonElement | null;
    if (btnDisplay) {
      const hasElevFilter = opts.elevationFilter !== 'all';
      btnDisplay.classList.toggle('active', this.displayPopoverOpen || hasElevFilter);
      const span = btnDisplay.querySelector('span');
      const nextText = hasElevFilter
        ? formatElevationFilterBtnLabel(opts.elevationFilter, isUnderground)
        : '轨迹与显示';
      if (span && span.textContent !== nextText) {
        span.textContent = nextText;
      }
    }

    const btnTheme = this.el.querySelector('#btnThemeMode') as HTMLButtonElement | null;
    if (btnTheme) {
      const themeKey = config.themeMode === 'light' ? 'light' : 'dark';
      if (themeKey !== this.lastBtnThemeKey) {
        this.lastBtnThemeKey = themeKey;
        btnTheme.title = themeKey === 'light' ? '切换暗色模式' : '切换亮色模式';
        btnTheme.innerHTML = iconHtml(themeKey === 'light' ? 'moon' : 'sun', 15);
      }
    }

    // 5. Maximize/Restore icon
    const btnMax = this.el.querySelector('#btnWinMax') as HTMLButtonElement | null;
    if (btnMax) {
      const maxKey = isMaximized ? '1' : '0';
      if (maxKey !== this.lastBtnMaxKey) {
        this.lastBtnMaxKey = maxKey;
        btnMax.title = isMaximized ? '向下还原（窗口化）' : '最大化';
        btnMax.innerHTML = isMaximized ? windowRestoreSvg(14) : iconHtml('square', 13);
      }
    }

    if (this.displayPopoverOpen) {
      const activeEl = document.activeElement;
      const draggingSlider = activeEl instanceof HTMLInputElement && activeEl.id === 'rngOpacity';
      if (!draggingSlider) {
        this.renderDisplayPopover(config, opts.elevationFilter, isUnderground);
      }
    }
  }

  private renderSearchNav(): void {
    const opts = this.lastOpts;
    if (!this.searchNavEl || !opts) return;
    const hasQuery = opts.searchQuery.trim().length > 0;
    this.searchNavEl.hidden = !hasQuery;
    this.searchComboEl?.classList.toggle('has-query', hasQuery);
    if (!hasQuery) return;

    const countEl = this.searchNavEl.querySelector('#searchCountText');
    const prevBtn = this.searchNavEl.querySelector('#btnSearchPrev') as HTMLButtonElement | null;
    const nextBtn = this.searchNavEl.querySelector('#btnSearchNext') as HTMLButtonElement | null;
    const total = opts.searchMatches.length;
    const cur = opts.activeSearchIndex >= 0 ? opts.activeSearchIndex + 1 : 0;
    if (countEl) {
      countEl.textContent = total > 0 ? `${cur > 0 ? cur : 1}/${total}` : '0';
    }
    if (prevBtn) prevBtn.disabled = total <= 1;
    if (nextBtn) nextBtn.disabled = total <= 1;
  }

  private updateSearchHighlightInPlace(): void {
    if (!this.searchDropdownEl) return;
    const items = this.searchDropdownEl.querySelectorAll<HTMLButtonElement>('[data-search-idx]');
    items.forEach((btn, idx) => {
      const active = idx === this.highlightedIdx;
      btn.classList.toggle('highlighted', active);
      if (active) {
        btn.scrollIntoView({ block: 'nearest' });
      }
    });
  }

  private renderSearchDropdown(): void {
    const opts = this.lastOpts;
    if (!this.searchDropdownEl || !opts) return;
    const q = opts.searchQuery.trim();
    if (!this.dropdownOpen || q.length === 0) {
      // Allow an active closing animation to finish smoothly unless the query was cleared
      if (q.length > 0 && this.searchDropdownEl.classList.contains('is-closing')) {
        return;
      }
      if (this.searchCloseTimer !== null) {
        window.clearTimeout(this.searchCloseTimer);
        this.searchCloseTimer = null;
      }
      this.searchDropdownEl.classList.remove('is-open', 'is-closing');
      this.searchDropdownEl.hidden = true;
      return;
    }

    if (this.searchCloseTimer !== null) {
      window.clearTimeout(this.searchCloseTimer);
      this.searchCloseTimer = null;
    }
    const wasHiddenOrClosing =
      this.searchDropdownEl.hidden || this.searchDropdownEl.classList.contains('is-closing');
    this.searchDropdownEl.classList.remove('is-closing');
    this.searchDropdownEl.hidden = false;
    if (wasHiddenOrClosing) {
      this.searchDropdownEl.classList.remove('is-open');
      void this.searchDropdownEl.offsetWidth;
      this.searchDropdownEl.classList.add('is-open');
    }

    const matches = opts.searchMatches;
    if (matches.length === 0) {
      const emptyKey = `empty:${q}`;
      if (emptyKey !== this.lastDropdownRenderKey) {
        this.lastDropdownRenderKey = emptyKey;
        this.renderedDropdownItems = [];
        this.searchDropdownEl.innerHTML = `<div class="search-empty">未找到与“${escapeHtml(q)}”相关的点位</div>`;
      }
      this.clampFloatingPopover(this.searchDropdownEl, 390);
      return;
    }

    const shown = matches.slice(0, 40);
    if (this.highlightedIdx >= shown.length) {
      this.highlightedIdx = 0;
    }

    const sigParts: string[] = [String(matches.length)];
    for (let i = 0; i < shown.length; i++) {
      const m = shown[i];
      sigParts.push(
        `${m.id}:${opts.collectedIds.has(m.id) ? 1 : 0}:${opts.elevationOverrides[m.id] ?? ''}`,
      );
    }
    const renderKey = sigParts.join('|');
    if (renderKey === this.lastDropdownRenderKey && !wasHiddenOrClosing) {
      this.updateSearchHighlightInPlace();
      return;
    }
    this.lastDropdownRenderKey = renderKey;
    this.renderedDropdownItems = shown;

    const rows = shown
      .map((m, idx) => {
        const isDone = opts.collectedIds.has(m.id);
        const isActive = idx === this.highlightedIdx;
        const elev = resolveMarkerElevation(m, opts.elevationOverrides);
        const floorText = m.indoor ? ` · ${findFloorLabel(opts.pack, m.indoor.s, m.indoor.f)}` : '';
        const elevTag =
          elev.level !== 'ground'
            ? `<span class="search-elev-tag is-${elev.level}">${escapeHtml(formatElevationShortTag(elev))}</span>`
            : '';
        const pwdTag =
          m.passwords.length > 0
            ? `<span class="search-pwd-tag">密码 ${escapeHtml(m.passwords[0])}</span>`
            : '';
        const doneTag = isDone ? '<span class="search-done-tag">已收集</span>' : '';
        const mainName = m.title ? `${m.name} · ${m.title}` : m.name;

        return `
          <button type="button" class="search-item ${isActive ? 'highlighted' : ''} ${isDone ? 'is-done' : ''}" data-search-idx="${idx}">
            ${renderNativeMedallionHtml(m.itemId, 30, isDone, elev.level)}
            <span class="search-item-body">
              <span class="search-item-title">${escapeHtml(mainName)}</span>
              <span class="search-item-sub">${escapeHtml(m.resolvedRegion)}${escapeHtml(floorText)} · ${escapeHtml(elev.detailTag)} · #${escapeHtml(m.id)}</span>
            </span>
            <span class="search-item-tags">${elevTag}${pwdTag}${doneTag}</span>
          </button>
        `;
      })
      .join('');

    this.searchDropdownEl.innerHTML = `
      <div class="search-dropdown-head">
        <span>共找到 ${matches.length} 处点位${matches.length > 40 ? '（展示前 40 项）' : ''}</span>
        <span class="search-dropdown-tip">↑↓ 切换 · 回车定位</span>
      </div>
      <div class="search-dropdown-list">${rows}</div>
    `;

    this.clampFloatingPopover(this.searchDropdownEl, 390);
  }

  private renderDisplayPopover(
    config: AppConfig,
    elevationFilter: ElevationFilter,
    isUnderground: boolean,
  ): void {
    if (!this.displayPopoverEl) return;
    const windows = [5, 8, 10, 15];
    const hudRadii: Array<{ id: HudRadiusPreset; label: string }> = [
      { id: 'near', label: '近' },
      { id: 'medium', label: '中' },
      { id: 'far', label: '远' },
    ];
    const elevFilters: Array<{ id: ElevationFilter; label: string }> = [
      { id: 'all', label: '全部高度' },
      { id: 'elevated', label: isUnderground ? '上层/悬吊' : '高处/空中' },
      { id: 'indoor', label: isUnderground ? '独立密室' : '建筑室内' },
      { id: 'ground', label: '本层平地' },
      { id: 'low', label: isUnderground ? '下层水渠' : '低处下沉' },
      { id: 'unknown', label: '高度存疑?' },
    ];
    this.displayPopoverEl.innerHTML = `
      <div class="dp-title">轨迹与显示</div>
      <label class="dp-toggle-row">
        <span>高度角标</span>
        <input type="checkbox" class="sp-switch" id="chkShowElevBadges" ${config.showElevationBadges ? 'checked' : ''} />
      </label>
      <div class="dp-block">
        <div class="dp-label">高度筛选</div>
        <div class="dp-seg-grid-3">
          ${elevFilters
            .map(
              (f) =>
                `<button type="button" class="dp-seg-btn ${elevationFilter === f.id ? 'active' : ''}" data-elev-filter="${f.id}">${f.label}</button>`,
            )
            .join('')}
        </div>
      </div>
      <label class="dp-toggle-row">
        <span>靠近自动感应 HUD</span>
        <input type="checkbox" class="sp-switch" id="chkHudEnabled" ${config.hudEnabled ? 'checked' : ''} />
      </label>
      <div class="dp-block">
        <div class="dp-label">HUD 感应距离</div>
        <div class="dp-seg-row">
          ${hudRadii
            .map(
              (r) =>
                `<button type="button" class="dp-seg-btn ${config.hudRadiusPreset === r.id ? 'active' : ''}" data-hud-radius="${r.id}">${r.label}</button>`,
            )
            .join('')}
        </div>
      </div>
      <label class="dp-toggle-row">
        <span>后台自动定位</span>
        <input type="checkbox" class="sp-switch" id="chkLiveTrack" ${config.liveTrackPlayer ? 'checked' : ''} />
      </label>
      <label class="dp-toggle-row">
        <span>显示走过轨迹</span>
        <input type="checkbox" class="sp-switch" id="chkShowTrail" ${config.showPlayerTrail ? 'checked' : ''} />
      </label>
      <div class="dp-block">
        <div class="dp-label">轨迹保留时长</div>
        <div class="dp-seg-row">
          ${windows
            .map(
              (m) =>
                `<button type="button" class="dp-seg-btn ${config.trailWindowMinutes === m ? 'active' : ''}" data-trail-min="${m}">${m} 分钟</button>`,
            )
            .join('')}
        </div>
      </div>
      <label class="dp-toggle-row">
        <span>呼出时识别大地图</span>
        <input type="checkbox" class="sp-switch" id="chkAutoSyncM" ${config.autoSyncViewport ? 'checked' : ''} />
      </label>
      <div class="dp-block">
        <div class="dp-label-row">
          <span>窗口不透明度</span>
          <span id="dpOpacityPct">${Math.round(config.windowOpacity * 100)}%</span>
        </div>
        <input type="range" class="dp-range" id="rngOpacity" min="35" max="100" value="${Math.round(config.windowOpacity * 100)}" />
      </div>
      <div class="dp-actions">
        <button type="button" class="tb-btn" id="btnOpenDiagnosticFromMenu">${iconHtml('activity', 14)}<span>定位诊断与校准</span></button>
        <button type="button" class="tb-btn" id="btnClearTrail">${iconHtml('trash2', 14)}<span>清空轨迹</span></button>
        <button type="button" class="tb-btn" id="btnHideTray">${iconHtml('eyeOff', 14)}<span>藏至托盘</span></button>
      </div>
    `;

    this.displayPopoverEl.querySelector('#chkShowElevBadges')?.addEventListener('change', () => {
      this.callbacks.onToggleShowElevationBadges();
    });
    this.displayPopoverEl.querySelectorAll<HTMLButtonElement>('[data-elev-filter]').forEach((btn) => {
      btn.addEventListener('click', () => {
        const f = btn.dataset.elevFilter as ElevationFilter | undefined;
        if (f) {
          this.callbacks.onChangeElevationFilter(f);
        }
      });
    });
    this.displayPopoverEl.querySelector('#chkHudEnabled')?.addEventListener('change', () => {
      this.callbacks.onToggleHudEnabled();
    });
    this.displayPopoverEl.querySelectorAll<HTMLButtonElement>('[data-hud-radius]').forEach((btn) => {
      btn.addEventListener('click', () => {
        const preset = btn.dataset.hudRadius as HudRadiusPreset | undefined;
        if (preset) {
          this.callbacks.onChangeHudRadiusPreset(preset);
        }
      });
    });
    this.displayPopoverEl.querySelector('#chkLiveTrack')?.addEventListener('change', () => {
      this.callbacks.onToggleLiveTrack();
    });
    this.displayPopoverEl.querySelector('#chkShowTrail')?.addEventListener('change', () => {
      this.callbacks.onToggleShowTrail();
    });
    this.displayPopoverEl.querySelector('#chkAutoSyncM')?.addEventListener('change', () => {
      this.callbacks.onToggleAutoSync();
    });
    this.displayPopoverEl.querySelectorAll<HTMLButtonElement>('[data-trail-min]').forEach((btn) => {
      btn.addEventListener('click', () => {
        const mins = Number(btn.dataset.trailMin);
        if (Number.isFinite(mins)) {
          this.callbacks.onChangeTrailWindow(mins);
        }
      });
    });
    const rng = this.displayPopoverEl.querySelector('#rngOpacity') as HTMLInputElement | null;
    const pctEl = this.displayPopoverEl.querySelector('#dpOpacityPct');
    const emitOpacity = (pct: number) => {
      this.callbacks.onOpacityChange(pct / 100);
    };
    rng?.addEventListener('input', () => {
      const pct = Number(rng.value);
      if (pctEl) pctEl.textContent = `${pct}%`;
      if (this.opacityDebounceTimer !== null) {
        window.clearTimeout(this.opacityDebounceTimer);
      }
      this.opacityDebounceTimer = window.setTimeout(() => {
        this.opacityDebounceTimer = null;
        emitOpacity(pct);
      }, 45);
    });
    rng?.addEventListener('change', () => {
      if (this.opacityDebounceTimer !== null) {
        window.clearTimeout(this.opacityDebounceTimer);
        this.opacityDebounceTimer = null;
      }
      emitOpacity(Number(rng.value));
    });
    this.displayPopoverEl.querySelector('#btnOpenDiagnosticFromMenu')?.addEventListener('click', () => {
      this.closeDisplayPopover(true);
      this.callbacks.onOpenDiagnosticModal();
    });
    this.displayPopoverEl.querySelector('#btnClearTrail')?.addEventListener('click', () => {
      this.callbacks.onClearTrail();
    });
    this.displayPopoverEl.querySelector('#btnHideTray')?.addEventListener('click', () => {
      this.closeDisplayPopover(true);
      this.callbacks.onHideToTray();
    });
  }
}

function formatElevationFilterBtnLabel(filter: ElevationFilter, isUnderground: boolean): string {
  switch (filter) {
    case 'elevated':
      return isUnderground ? '仅看上层' : '仅看高处';
    case 'indoor':
      return isUnderground ? '仅看密室' : '仅看室内';
    case 'ground':
      return '仅看平层';
    case 'low':
      return isUnderground ? '仅看下层' : '仅看低处';
    case 'unknown':
      return '仅看存疑';
    default:
      return '轨迹与显示';
  }
}

function findFloorLabel(pack: PackData | null, sceneId: string, floorId: string): string {
  const sc = pack?.indoor.scenes.find((s) => s.id === sceneId);
  const fl = sc?.floors.find((f) => f.id === floorId);
  return fl?.label ?? '';
}

function escapeHtml(text: string): string {
  return text
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');
}
