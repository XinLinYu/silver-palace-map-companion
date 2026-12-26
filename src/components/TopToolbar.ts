import { getCurrentWindow } from '@tauri-apps/api/window';
import { formatElevationShortTag, resolveMarkerElevation } from '../elevation';
import {
  getResolvedLocale,
  localizeDistrict,
  localizeFloor,
  localizeMarkerName,
  localizeSewerScene,
  localizeSewerShortName,
  t,
} from '../i18n';
import { brandEmblemSvg, iconHtml, windowRestoreSvg } from '../icons';
import { renderNativeMedallionHtml } from '../markerVisuals';
import type {
  ActiveMapView,
  AppConfig,
  ElevationLevel,
  MarkerRecord,
  PackData,
  PackUpdateStatusPayload,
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
  onInstallPackUpdate: () => void;
  onOpenProjectGithub: () => void;
  onFindNearest: () => void;
  onToggleFollowPlayer: () => void;
  onSyncNow: () => void;
  onToggleHideCollected: () => void;
  onToggleThemeMode: () => void;
  onOpenFeatureGuide: () => void;
  onOpenSettings: () => void;
  onCollapseToPill: () => void;
  onToggleMaximize: () => void;
  onMinimizeWindow: () => void;
}

export interface TopToolbarRenderOpts {
  config: AppConfig;
  pack: PackData | null;
  collectedIds: Set<string>;
  elevationOverrides: Record<string, ElevationLevel>;
  activeView: ActiveMapView;
  searchQuery: string;
  searchMatches: MarkerRecord[];
  activeSearchIndex: number;
  visionReady: boolean;
  syncing: boolean;
  followLocked: boolean;
  hasPlayerPose: boolean;
  hasActiveNav: boolean;
  isMaximized: boolean;
  sidebarCollapsed: boolean;
  updateStatus: UpdateStatusPayload;
  packUpdateStatus: PackUpdateStatusPayload;
  suppressAutoUpdatePopovers?: boolean;
}

export class TopToolbar {
  private el: HTMLElement;
  private callbacks: TopToolbarCallbacks;

  private dropdownOpen = false;
  private highlightedIdx = 0;
  private updatePopoverOpen = false;
  private packUpdatePopoverOpen = false;
  private autoShownUpdateKey = '';
  private autoShownPackUpdateKey = '';
  private lastOpts: TopToolbarRenderOpts | null = null;

  private searchComboEl: HTMLElement | null = null;
  private searchInputEl: HTMLInputElement | null = null;
  private searchDropdownEl: HTMLElement | null = null;
  private searchNavEl: HTMLElement | null = null;
  private updateMenuWrapEl: HTMLElement | null = null;
  private updatePopoverEl: HTMLElement | null = null;
  private packUpdateMenuWrapEl: HTMLElement | null = null;
  private packUpdatePopoverEl: HTMLElement | null = null;
  private layerSelect!: CustomSelect;
  private districtSelect!: CustomSelect;
  private updateCloseTimer: number | null = null;
  private packUpdateCloseTimer: number | null = null;
  private searchCloseTimer: number | null = null;
  private lastBtnFindNearestKey = '';
  private lastBtnFollowKey = '';
  private lastBtnSyncKey = '';
  private lastBtnHideKey = '';
  private lastBtnThemeKey = '';
  private lastBtnPillKey = '';
  private lastBtnMaxKey = '';
  private lastBtnUpdateKey = '';
  private lastBtnPackUpdateKey = '';
  private lastDropdownRenderKey = '';
  private renderedDropdownItems: MarkerRecord[] = [];
  private memoPackRef: PackData | null | undefined = undefined;
  private memoLocale = '';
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
      const clickedToolbarControl = Boolean(
        target?.closest(
          '#btnSettings, #btnFeatureGuide, #btnPill, .sp-select, .search-combo, .win-controls',
        ),
      );
      if (this.updatePopoverOpen && !target?.closest('#updateMenuWrap')) {
        const switchingToPack = Boolean(target?.closest('#packUpdateMenuWrap'));
        this.closeUpdatePopover(switchingToPack, !switchingToPack && !clickedToolbarControl);
      }
      if (this.packUpdatePopoverOpen && !target?.closest('#packUpdateMenuWrap')) {
        const switchingToApp = Boolean(target?.closest('#updateMenuWrap'));
        this.closePackUpdatePopover(switchingToApp, !switchingToApp && !clickedToolbarControl);
      }
    });

    window.addEventListener('resize', () => {
      if (this.updatePopoverOpen && this.updatePopoverEl) {
        this.clampFloatingPopover(this.updatePopoverEl, 380);
      }
      if (this.packUpdatePopoverOpen && this.packUpdatePopoverEl) {
        this.clampFloatingPopover(this.packUpdatePopoverEl, 380);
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
    if (this.updatePopoverOpen || this.updateCloseTimer !== null) {
      this.closeUpdatePopover(true, false);
      dismissed = true;
    }
    if (this.packUpdatePopoverOpen || this.packUpdateCloseTimer !== null) {
      this.closePackUpdatePopover(true, false);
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
        <button type="button" class="tb-btn icon-only" id="btnToggleSidebar" title="${escapeHtml(t('toolbar.expandSidebar'))}">${iconHtml('panelLeft', 17)}</button>
        <div class="brand-lockup" id="brandDragArea" title="${escapeHtml(t('app.windowDragTitle'))}">
          ${brandEmblemSvg(26)}
          <span class="brand-title" id="tbBrandTitle">${escapeHtml(t('app.title'))}</span>
        </div>
        <div class="sp-select" id="selMapLayer"></div>
        <div class="sp-select" id="selDistrictJump"></div>
        <div class="search-combo">
          <span class="search-lead-ic">${iconHtml('search', 15)}</span>
          <input class="tb-input search-input" id="tbSearchInput" type="text" placeholder="${escapeHtml(t('toolbar.searchPlaceholder'))}" autocomplete="off" />
          <div class="search-nav-group" id="searchNavGroup" hidden>
            <span class="search-count" id="searchCountText">0/0</span>
            <button type="button" class="search-mini-btn" id="btnSearchPrev" title="${escapeHtml(t('toolbar.searchPrev'))}">${iconHtml('chevronLeft', 14)}</button>
            <button type="button" class="search-mini-btn" id="btnSearchNext" title="${escapeHtml(t('toolbar.searchNext'))}">${iconHtml('chevronRight', 14)}</button>
            <button type="button" class="search-mini-btn" id="btnSearchClear" title="${escapeHtml(t('toolbar.searchClear'))}">${iconHtml('x', 13)}</button>
          </div>
          <div class="search-dropdown" id="searchDropdown" hidden></div>
        </div>
      </div>
      <div class="toolbar-actions" id="tbDragRight">
        <div class="update-menu-wrap" id="packUpdateMenuWrap" hidden>
          <button type="button" class="tb-btn icon-only update-ready-btn pack-update-ready-btn" id="btnPackUpdateReady" title="${escapeHtml(t('toolbar.packUpdateReadyTitle', { rev: '' }))}">
            ${iconHtml('map', 16)}
          </button>
          <div class="update-popover" id="packUpdatePopover" hidden></div>
        </div>
        <div class="update-menu-wrap" id="updateMenuWrap" hidden>
          <button type="button" class="tb-btn icon-only update-ready-btn" id="btnUpdateReady" title="${escapeHtml(t('toolbar.updateReadyTitle', { ver: '' }))}">
            ${iconHtml('arrowDownToLine', 16)}
          </button>
          <div class="update-popover" id="updatePopover" hidden></div>
        </div>
        <button type="button" class="tb-btn" id="btnFindNearest" title="${escapeHtml(t('toolbar.findNearestFull'))}"></button>
        <button type="button" class="tb-btn" id="btnFollowPlayer" title="${escapeHtml(t('toolbar.followTip'))}"></button>
        <button type="button" class="tb-btn" id="btnSyncNow" title="${escapeHtml(t('toolbar.syncTip'))}"></button>
        <button type="button" class="tb-btn" id="btnHideCollected" title="${escapeHtml(t('toolbar.hideCollectedTip'))}"></button>
        <button type="button" class="tb-btn icon-only" id="btnThemeMode" title="${escapeHtml(t('toolbar.switchToLight'))}"></button>
        <button type="button" class="tb-btn icon-only" id="btnFeatureGuide" title="${escapeHtml(t('toolbar.featureGuide'))}">${iconHtml('helpCircle', 15)}</button>
        <button type="button" class="tb-btn" id="btnSettings" title="${escapeHtml(t('toolbar.settingsTip'))}">
          ${iconHtml('settings', 15)}
          <span id="tbSettingsLabel">${escapeHtml(t('toolbar.settings'))}</span>
        </button>
        <span class="tb-divider"></span>
        <button type="button" class="tb-btn gold-soft" id="btnPill"></button>
      </div>
      <div class="win-controls" id="winControls">
        <button type="button" class="win-btn" id="btnWinMin" title="${escapeHtml(t('app.minimize'))}">${iconHtml('minus', 15)}</button>
        <button type="button" class="win-btn" id="btnWinMax" title="${escapeHtml(t('app.maximize'))}"></button>
        <button type="button" class="win-btn close" id="btnWinClose" title="${escapeHtml(t('app.close'))}">${iconHtml('x', 16)}</button>
      </div>
    `;

    this.searchComboEl = this.el.querySelector('.search-combo');
    this.searchInputEl = this.el.querySelector('#tbSearchInput');
    this.searchDropdownEl = this.el.querySelector('#searchDropdown');
    this.searchNavEl = this.el.querySelector('#searchNavGroup');
    this.updateMenuWrapEl = this.el.querySelector('#updateMenuWrap');
    this.updatePopoverEl = this.el.querySelector('#updatePopover');
    this.packUpdateMenuWrapEl = this.el.querySelector('#packUpdateMenuWrap');
    this.packUpdatePopoverEl = this.el.querySelector('#packUpdatePopover');

    // Frameless window drag & animated double-click maximize on toolbar whitespace / brand
    this.el.addEventListener('mousedown', (e) => {
      if (e.button !== 0) return;
      const target = e.target as HTMLElement;
      if (
        target.closest(
          'button, input, select, .sp-select, .search-combo, .update-menu-wrap, .win-controls',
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
      ariaLabel: t('toolbar.layerAria'),
      title: t('toolbar.layerAria'),
      leadIcon: 'layers',
      placeholder: t('toolbar.surfaceMap'),
      stateful: true,
      menuMinWidth: 268,
      maxMenuHeight: 420,
      onBeforeOpen: () => {
        this.closeSelectMenus(this.layerSelect);
        if (this.updatePopoverOpen) this.closeUpdatePopover();
        if (this.packUpdatePopoverOpen) this.closePackUpdatePopover();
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
      ariaLabel: t('toolbar.districtAria'),
      title: t('toolbar.districtAria'),
      leadIcon: 'compass',
      placeholder: t('toolbar.jumpDistrict'),
      stateful: false,
      menuMinWidth: 256,
      maxMenuHeight: 440,
      onBeforeOpen: () => {
        this.closeSelectMenus(this.districtSelect);
        if (this.updatePopoverOpen) this.closeUpdatePopover();
        if (this.packUpdatePopoverOpen) this.closePackUpdatePopover();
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
    this.el.querySelector('#btnPackUpdateReady')?.addEventListener('click', () => {
      if (this.packUpdatePopoverOpen) {
        this.closePackUpdatePopover();
      } else {
        this.openPackUpdatePopover();
      }
    });
    this.el.querySelector('#btnFindNearest')?.addEventListener('click', () => {
      this.callbacks.onFindNearest();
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
    this.el.querySelector('#btnThemeMode')?.addEventListener('click', () => {
      this.callbacks.onToggleThemeMode();
    });
    this.el.querySelector('#btnFeatureGuide')?.addEventListener('click', () => {
      this.callbacks.onOpenFeatureGuide();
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

  private getUpdateVersionKey(st: UpdateStatusPayload): string {
    return st.state === 'ready' ? (st.latestVersion ?? 'ready') : '';
  }

  private getPackUpdateRefKey(st: PackUpdateStatusPayload): string {
    return st.state === 'ready' ? `${st.latestRef ?? 'ready'}:${st.totalMarkers ?? 0}` : '';
  }

  private canAutoShowUpdatePopovers(opts: TopToolbarRenderOpts | null): boolean {
    return Boolean(
      opts &&
        !opts.suppressAutoUpdatePopovers &&
        window.innerWidth > 100 &&
        window.innerHeight > 100,
    );
  }

  private maybeAutoShowQueuedUpdatePopover(): void {
    const opts = this.lastOpts;
    if (!this.canAutoShowUpdatePopovers(opts) || !opts) return;
    if (this.updatePopoverOpen || this.packUpdatePopoverOpen) return;

    const updKey = this.getUpdateVersionKey(opts.updateStatus);
    if (updKey && this.autoShownUpdateKey !== updKey) {
      this.autoShownUpdateKey = updKey;
      this.openUpdatePopover();
      return;
    }

    const packKey = this.getPackUpdateRefKey(opts.packUpdateStatus);
    if (packKey && this.autoShownPackUpdateKey !== packKey) {
      this.autoShownPackUpdateKey = packKey;
      this.openPackUpdatePopover();
    }
  }

  private openUpdatePopover(): void {
    if (!this.updatePopoverEl || !this.lastOpts) return;
    this.closeSelectMenus();
    if (this.packUpdatePopoverOpen) this.closePackUpdatePopover(true, false);
    if (this.dropdownOpen) this.closeSearchDropdown();
    if (this.updateCloseTimer !== null) {
      window.clearTimeout(this.updateCloseTimer);
      this.updateCloseTimer = null;
    }
    const verKey = this.getUpdateVersionKey(this.lastOpts.updateStatus);
    if (verKey) {
      this.autoShownUpdateKey = verKey;
    }
    this.updatePopoverOpen = true;
    this.renderUpdatePopover(this.lastOpts.updateStatus);
    this.updatePopoverEl.classList.remove('is-closing', 'is-open');
    this.updatePopoverEl.hidden = false;
    void this.updatePopoverEl.offsetWidth;
    this.updatePopoverEl.classList.add('is-open');
    this.clampFloatingPopover(this.updatePopoverEl, 380);
  }

  private openPackUpdatePopover(): void {
    if (!this.packUpdatePopoverEl || !this.lastOpts) return;
    this.closeSelectMenus();
    if (this.updatePopoverOpen) this.closeUpdatePopover(true, false);
    if (this.dropdownOpen) this.closeSearchDropdown();
    if (this.packUpdateCloseTimer !== null) {
      window.clearTimeout(this.packUpdateCloseTimer);
      this.packUpdateCloseTimer = null;
    }
    const refKey = this.getPackUpdateRefKey(this.lastOpts.packUpdateStatus);
    if (refKey) {
      this.autoShownPackUpdateKey = refKey;
    }
    this.packUpdatePopoverOpen = true;
    this.renderPackUpdatePopover(this.lastOpts.packUpdateStatus);
    this.packUpdatePopoverEl.classList.remove('is-closing', 'is-open');
    this.packUpdatePopoverEl.hidden = false;
    void this.packUpdatePopoverEl.offsetWidth;
    this.packUpdatePopoverEl.classList.add('is-open');
    this.clampFloatingPopover(this.packUpdatePopoverEl, 380);
  }

  private closePackUpdatePopover(immediate = false, chainQueued = false): void {
    this.packUpdatePopoverOpen = false;
    const pop = this.packUpdatePopoverEl;
    if (!pop || pop.hidden) return;
    if (this.packUpdateCloseTimer !== null) {
      window.clearTimeout(this.packUpdateCloseTimer);
      this.packUpdateCloseTimer = null;
    }
    if (immediate) {
      pop.classList.remove('is-open', 'is-closing');
      pop.hidden = true;
      if (chainQueued) this.maybeAutoShowQueuedUpdatePopover();
      return;
    }
    pop.classList.remove('is-open');
    pop.classList.add('is-closing');
    this.packUpdateCloseTimer = window.setTimeout(() => {
      pop.classList.remove('is-closing');
      pop.hidden = true;
      this.packUpdateCloseTimer = null;
      if (chainQueued) this.maybeAutoShowQueuedUpdatePopover();
    }, 150);
  }

  private renderPackUpdatePopover(st: PackUpdateStatusPayload): void {
    if (!this.packUpdatePopoverEl) return;
    const shortRev = st.latestRef ? st.latestRef.slice(0, 7) : '';
    const count = st.totalMarkers ?? this.lastOpts?.pack?.totalMarkers ?? 0;
    const prev = st.previousMarkers ?? this.lastOpts?.pack?.totalMarkers ?? 0;
    const noteLine =
      prev > 0 && prev !== count
        ? t('toolbar.packUpdatePopNoteDelta', { count, prev })
        : t('toolbar.packUpdatePopNote', { count });

    this.packUpdatePopoverEl.innerHTML = `
      <div class="upd-pop-head">
        <span class="upd-pop-title">${escapeHtml(t('toolbar.packUpdatePopTitle'))}</span>
        ${shortRev ? `<span class="upd-pop-meta">${escapeHtml(shortRev)}</span>` : ''}
      </div>
      <div class="upd-pop-notes">
        <div class="upd-note-line">${escapeHtml(noteLine)}</div>
      </div>
      <div class="upd-pop-foot">
        <span class="upd-pop-hint">${escapeHtml(t('toolbar.packUpdatePopHint'))}</span>
        <button type="button" class="tb-btn primary" id="btnPopoverInstallPackUpdate">${escapeHtml(t('toolbar.packUpdateInstallNow'))}</button>
      </div>
    `;
    this.packUpdatePopoverEl
      .querySelector('#btnPopoverInstallPackUpdate')
      ?.addEventListener('click', () => {
        this.closePackUpdatePopover(true);
        this.callbacks.onInstallPackUpdate();
      });
  }

  private closeUpdatePopover(immediate = false, chainQueued = false): void {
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
      if (chainQueued) this.maybeAutoShowQueuedUpdatePopover();
      return;
    }
    pop.classList.remove('is-open');
    pop.classList.add('is-closing');
    this.updateCloseTimer = window.setTimeout(() => {
      pop.classList.remove('is-closing');
      pop.hidden = true;
      this.updateCloseTimer = null;
      if (chainQueued) this.maybeAutoShowQueuedUpdatePopover();
    }, 150);
  }

  private renderUpdatePopover(st: UpdateStatusPayload): void {
    if (!this.updatePopoverEl) return;
    const ver = st.latestVersion ? `v${st.latestVersion.replace(/^v/i, '')}` : 'v1.3.3';
    const notesText = (st.notes ?? '').trim();
    const notesLines = notesText
      ? notesText
          .split(/\r?\n/)
          .map((l) => l.trim())
          .filter(Boolean)
          .map((l) => `<div class="upd-note-line">${escapeHtml(l)}</div>`)
          .join('')
      : `<div class="upd-note-line">${escapeHtml(t('toolbar.updateDefaultNotes'))}</div>`;

    this.updatePopoverEl.innerHTML = `
      <div class="upd-pop-head">
        <span class="upd-pop-title">${escapeHtml(t('toolbar.updatePopTitle', { ver }))}</span>
        <span class="upd-pop-meta">${escapeHtml(t('toolbar.updatePopCurrent', { ver: st.currentVersion }))}</span>
      </div>
      <div class="upd-pop-notes">${notesLines}</div>
      <div class="upd-pop-support">
        <button type="button" class="upd-pop-star-link" id="btnPopoverOpenGithub">
          <span class="upd-pop-star-icon">${iconHtml('star', 13)}</span>
          <span>${escapeHtml(t('toolbar.updatePopStar'))}</span>
          ${iconHtml('externalLink', 11)}
        </button>
      </div>
      <div class="upd-pop-foot">
        <span class="upd-pop-hint">${escapeHtml(t('toolbar.updatePopHint'))}</span>
        <button type="button" class="tb-btn primary" id="btnPopoverInstallUpdate">${escapeHtml(t('toolbar.updateInstallNow'))}</button>
      </div>
    `;
    this.updatePopoverEl
      .querySelector('#btnPopoverOpenGithub')
      ?.addEventListener('click', () => {
        this.callbacks.onOpenProjectGithub();
      });
    this.updatePopoverEl
      .querySelector('#btnPopoverInstallUpdate')
      ?.addEventListener('click', () => {
        this.closeUpdatePopover(true);
        this.callbacks.onInstallUpdate();
      });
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

    const loc = getResolvedLocale();
    const localeSwitched = this.memoLocale !== loc;
    if (localeSwitched) {
      const brandEl = this.el.querySelector('#tbBrandTitle');
      if (brandEl) brandEl.textContent = t('app.title');
      const dragEl = this.el.querySelector<HTMLElement>('#brandDragArea');
      if (dragEl) dragEl.title = t('app.windowDragTitle');
      if (this.searchInputEl) this.searchInputEl.placeholder = t('toolbar.searchPlaceholder');
      const setLbl = this.el.querySelector('#tbSettingsLabel');
      if (setLbl) setLbl.textContent = t('toolbar.settings');
      const setBtn = this.el.querySelector<HTMLElement>('#btnSettings');
      if (setBtn) setBtn.title = t('toolbar.settingsTip');
      const guideBtn = this.el.querySelector<HTMLElement>('#btnFeatureGuide');
      if (guideBtn) guideBtn.title = t('toolbar.featureGuide');
      const followBtn = this.el.querySelector<HTMLElement>('#btnFollowPlayer');
      if (followBtn) followBtn.title = t('toolbar.followTip');
      const syncBtn = this.el.querySelector<HTMLElement>('#btnSyncNow');
      if (syncBtn) syncBtn.title = t('toolbar.syncTip');
      const hideBtn = this.el.querySelector<HTMLElement>('#btnHideCollected');
      if (hideBtn) hideBtn.title = t('toolbar.hideCollectedTip');
      const minBtn = this.el.querySelector<HTMLElement>('#btnWinMin');
      if (minBtn) minBtn.title = t('app.minimize');
      const closeBtn = this.el.querySelector<HTMLElement>('#btnWinClose');
      if (closeBtn) closeBtn.title = t('app.close');
      const prevBtn = this.el.querySelector<HTMLElement>('#btnSearchPrev');
      if (prevBtn) prevBtn.title = t('toolbar.searchPrev');
      const nextBtn = this.el.querySelector<HTMLElement>('#btnSearchNext');
      if (nextBtn) nextBtn.title = t('toolbar.searchNext');
      const clearBtn = this.el.querySelector<HTMLElement>('#btnSearchClear');
      if (clearBtn) clearBtn.title = t('toolbar.searchClear');
      // Refresh CustomSelect labels & placeholders across both selects
      this.layerSelect.setLabels({
        ariaLabel: t('toolbar.layerAria'),
        title: t('toolbar.layerAria'),
      });
      this.districtSelect.setLabels({
        ariaLabel: t('toolbar.districtAria'),
        title: t('toolbar.districtAria'),
        placeholder: t('toolbar.jumpDistrict'),
      });
      if (this.updatePopoverOpen) {
        this.renderUpdatePopover(opts.updateStatus);
      }
      if (this.packUpdatePopoverOpen) {
        this.renderPackUpdatePopover(opts.packUpdateStatus);
      }
      this.lastBtnFindNearestKey = '';
      this.lastBtnFollowKey = '';
      this.lastBtnSyncKey = '';
      this.lastBtnHideKey = '';
      this.lastBtnThemeKey = '';
      this.lastBtnPillKey = '';
      this.lastBtnMaxKey = '';
      this.lastBtnUpdateKey = '';
      this.lastBtnPackUpdateKey = '';
      this.lastDropdownRenderKey = '';
    }

    // 0. Sidebar toggle active visual indicator
    const btnSidebar = this.el.querySelector('#btnToggleSidebar') as HTMLButtonElement | null;
    if (btnSidebar) {
      btnSidebar.classList.toggle('is-sidebar-open', !sidebarCollapsed);
      btnSidebar.title = sidebarCollapsed
        ? t('toolbar.expandSidebar')
        : t('toolbar.collapseSidebar');
    }

    // 1 & 2. Memoize Map Layer & District Jump options by pack reference + locale
    if (this.memoPackRef !== pack || localeSwitched) {
      this.memoPackRef = pack;
      this.memoLocale = loc;
      this.memoLayerKey = pack
        ? `${loc}::${pack.indoor.scenes.map((sc) => `${sc.id}:${sc.floors.map((f) => f.id).join(',')}`).join('|')}`
        : `${loc}::none`;
      const layerGroups: CustomSelectGroup[] = [
        {
          label: t('toolbar.surfaceGroup'),
          tone: 'default',
          options: [{ value: 'surface', label: t('toolbar.surfaceMap'), tone: 'default' }],
        },
      ];
      if (pack && pack.indoor.scenes.length > 0) {
        const undergroundOpts = pack.indoor.scenes.flatMap((sc) => {
          const fullScene = localizeSewerScene(sc.id, sc.name, loc);
          const shortScene = localizeSewerShortName(sc.id, sc.name, loc);
          return sc.floors.map((fl) => {
            const locFl = localizeFloor(fl.label, loc);
            return {
              value: `indoor:${sc.id}:${fl.id}`,
              label: fullScene,
              triggerLabel: `${shortScene} · ${locFl}`,
              tooltip: `${fullScene} · ${locFl}`,
              meta: locFl,
              tone: 'underground' as const,
            };
          });
        });
        if (undergroundOpts.length > 0) {
          layerGroups.push({
            label: t('toolbar.undergroundGroup'),
            tone: 'underground',
            options: undergroundOpts,
          });
        }
      }
      this.memoLayerGroups = layerGroups;

      this.memoDistrictKey = pack
        ? `${loc}::${pack.regions.map((r) => r.name).join('|')}::${pack.indoor.scenes.map((s) => s.name).join('|')}`
        : `${loc}::none`;
      const districtGroups: CustomSelectGroup[] = [];
      if (pack) {
        if (pack.regions.length > 0) {
          districtGroups.push({
            label: t('toolbar.districtsGroup'),
            tone: 'default',
            layout: 'grid-2',
            options: pack.regions.map((reg) => ({
              value: reg.name,
              label: localizeDistrict(reg.name, loc),
              tone: 'default',
            })),
          });
        }
        if (pack.indoor.scenes.length > 0) {
          districtGroups.push({
            label: t('toolbar.undergroundAreaGroup'),
            tone: 'underground',
            layout: 'list',
            options: pack.indoor.scenes.map((sc) => ({
              value: sc.name,
              label: localizeSewerScene(sc.id, sc.name, loc),
              meta:
                sc.floors.length > 1
                  ? t('toolbar.floorsCount', { count: sc.floors.length })
                  : localizeFloor(sc.floors[0]?.label ?? '', loc),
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
    const canAutoShowPopovers = this.canAutoShowUpdatePopovers(opts);

    const updStatus = opts.updateStatus;
    const updReady = updStatus.state === 'ready';
    const updVersionKey = this.getUpdateVersionKey(updStatus);
    const updKey = `${loc}:${updReady ? 1 : 0}:${updVersionKey}`;
    if (updKey !== this.lastBtnUpdateKey) {
      this.lastBtnUpdateKey = updKey;
      if (this.updateMenuWrapEl) {
        this.updateMenuWrapEl.hidden = !updReady;
      }
      const btnUpd = this.el.querySelector('#btnUpdateReady') as HTMLButtonElement | null;
      if (btnUpd && updReady) {
        const ver = updStatus.latestVersion ? `v${updStatus.latestVersion.replace(/^v/i, '')}` : '';
        btnUpd.title = t('toolbar.updateReadyTitle', { ver });
      }
      if (!updReady) {
        this.autoShownUpdateKey = '';
        if (this.updatePopoverOpen) {
          this.closeUpdatePopover(true, false);
        }
      } else if (this.updatePopoverOpen) {
        this.renderUpdatePopover(updStatus);
      }
    }
    if (
      updReady &&
      canAutoShowPopovers &&
      this.autoShownUpdateKey !== updVersionKey &&
      !this.updatePopoverOpen &&
      !this.packUpdatePopoverOpen
    ) {
      this.autoShownUpdateKey = updVersionKey;
      this.openUpdatePopover();
    }

    const packUpdStatus = opts.packUpdateStatus;
    const packUpdReady = packUpdStatus.state === 'ready';
    const packUpdRefKey = this.getPackUpdateRefKey(packUpdStatus);
    const packUpdKey = `${loc}:${packUpdReady ? 1 : 0}:${packUpdRefKey}`;
    if (packUpdKey !== this.lastBtnPackUpdateKey) {
      this.lastBtnPackUpdateKey = packUpdKey;
      if (this.packUpdateMenuWrapEl) {
        this.packUpdateMenuWrapEl.hidden = !packUpdReady;
      }
      const btnPackUpd = this.el.querySelector('#btnPackUpdateReady') as HTMLButtonElement | null;
      if (btnPackUpd && packUpdReady) {
        const shortRev = packUpdStatus.latestRef ? ` (${packUpdStatus.latestRef.slice(0, 7)})` : '';
        btnPackUpd.title = t('toolbar.packUpdateReadyTitle', { rev: shortRev });
      }
      if (!packUpdReady) {
        this.autoShownPackUpdateKey = '';
        if (this.packUpdatePopoverOpen) {
          this.closePackUpdatePopover(true, false);
        }
      } else if (this.packUpdatePopoverOpen) {
        this.renderPackUpdatePopover(packUpdStatus);
      }
    }
    if (
      packUpdReady &&
      canAutoShowPopovers &&
      this.autoShownPackUpdateKey !== packUpdRefKey &&
      !this.packUpdatePopoverOpen &&
      !this.updatePopoverOpen
    ) {
      this.autoShownPackUpdateKey = packUpdRefKey;
      this.openPackUpdatePopover();
    }

    const btnFind = this.el.querySelector('#btnFindNearest') as HTMLButtonElement | null;
    if (btnFind) {
      const findKey = `${loc}:${opts.hasActiveNav ? 1 : 0}:${config.hotkeyFindNearest}`;
      if (findKey !== this.lastBtnFindNearestKey) {
        this.lastBtnFindNearestKey = findKey;
        btnFind.className = `tb-btn ${opts.hasActiveNav ? 'active' : ''}`;
        btnFind.title = t('toolbar.findNearestTip', { hotkey: config.hotkeyFindNearest });
        btnFind.innerHTML = `${iconHtml('navigation', 14)}<span class="tb-label-full">${escapeHtml(t('toolbar.findNearestFull'))}</span><span class="tb-label-compact">${escapeHtml(t('toolbar.findNearestCompact'))}</span>`;
      }
    }

    const btnFollow = this.el.querySelector('#btnFollowPlayer') as HTMLButtonElement | null;
    if (btnFollow) {
      const activeFollow = config.liveTrackPlayer && followLocked;
      const followKey = `${loc}:${config.liveTrackPlayer ? 1 : 0}:${activeFollow ? 1 : 0}:${hasPlayerPose ? 1 : 0}`;
      if (followKey !== this.lastBtnFollowKey) {
        this.lastBtnFollowKey = followKey;
        btnFollow.className = `tb-btn ${activeFollow ? 'active is-tracking-live' : hasPlayerPose ? 'primary' : ''}`;
        const followLabel = !config.liveTrackPlayer
          ? t('toolbar.followOff')
          : activeFollow
            ? hasPlayerPose
              ? t('toolbar.followActive')
              : t('toolbar.followWaiting')
            : hasPlayerPose
              ? t('toolbar.followBack')
              : t('toolbar.followEnable');
        btnFollow.innerHTML = `${iconHtml('locateFixed', 15)}<span>${escapeHtml(followLabel)}</span>`;
      }
    }

    const btnSync = this.el.querySelector('#btnSyncNow') as HTMLButtonElement | null;
    if (btnSync) {
      const syncKey = `${loc}:${syncing ? '1' : '0'}`;
      if (syncKey !== this.lastBtnSyncKey) {
        this.lastBtnSyncKey = syncKey;
        btnSync.disabled = syncing;
        btnSync.className = `tb-btn primary ${syncing ? 'is-syncing' : ''}`;
        btnSync.innerHTML = `${iconHtml('crosshair', 15)}<span>${escapeHtml(syncing ? t('toolbar.syncMatching') : t('toolbar.syncNow'))}</span>`;
      }
    }

    const btnHide = this.el.querySelector('#btnHideCollected') as HTMLButtonElement | null;
    if (btnHide) {
      const hideKey = `${loc}:${config.hideCollected ? '1' : '0'}`;
      if (hideKey !== this.lastBtnHideKey) {
        this.lastBtnHideKey = hideKey;
        btnHide.className = `tb-btn ${config.hideCollected ? 'active' : ''}`;
        btnHide.innerHTML = `${iconHtml(config.hideCollected ? 'eyeOff' : 'eye', 15)}<span>${escapeHtml(
          config.hideCollected ? t('toolbar.hideCollectedOn') : t('toolbar.hideCollectedOff'),
        )}</span>`;
      }
    }

    const btnTheme = this.el.querySelector('#btnThemeMode') as HTMLButtonElement | null;
    if (btnTheme) {
      const themeKey = `${loc}:${config.themeMode === 'light' ? 'light' : 'dark'}`;
      if (themeKey !== this.lastBtnThemeKey) {
        this.lastBtnThemeKey = themeKey;
        btnTheme.title =
          config.themeMode === 'light' ? t('toolbar.switchToDark') : t('toolbar.switchToLight');
        btnTheme.innerHTML = iconHtml(config.themeMode === 'light' ? 'moon' : 'sun', 15);
      }
    }

    const btnPill = this.el.querySelector('#btnPill') as HTMLButtonElement | null;
    if (btnPill) {
      const isRadar = config.collapseMode === 'radar';
      const pillKey = `${loc}:${isRadar ? 'radar' : 'pill'}:${config.hotkeyToggle}`;
      if (pillKey !== this.lastBtnPillKey) {
        this.lastBtnPillKey = pillKey;
        btnPill.title = isRadar
          ? t('toolbar.collapseRadarTip', { hotkey: config.hotkeyToggle })
          : t('toolbar.collapsePillTip', { hotkey: config.hotkeyToggle });
        btnPill.innerHTML = isRadar
          ? `${iconHtml('map', 15)}<span>${escapeHtml(t('toolbar.collapseRadar'))}</span>`
          : `${iconHtml('minimize2', 15)}<span>${escapeHtml(t('toolbar.collapsePill'))}</span>`;
      }
    }

    // 5. Maximize/Restore icon
    const btnMax = this.el.querySelector('#btnWinMax') as HTMLButtonElement | null;
    if (btnMax) {
      const maxKey = `${loc}:${isMaximized ? '1' : '0'}`;
      if (maxKey !== this.lastBtnMaxKey) {
        this.lastBtnMaxKey = maxKey;
        btnMax.title = isMaximized ? t('app.restoreWindow') : t('app.maximize');
        btnMax.innerHTML = isMaximized ? windowRestoreSvg(14) : iconHtml('square', 13);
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

    const loc = getResolvedLocale();
    const matches = opts.searchMatches;
    if (matches.length === 0) {
      const emptyKey = `${loc}:empty:${q}`;
      if (emptyKey !== this.lastDropdownRenderKey) {
        this.lastDropdownRenderKey = emptyKey;
        this.renderedDropdownItems = [];
        this.searchDropdownEl.innerHTML = `<div class="search-empty">${escapeHtml(t('toolbar.searchEmpty', { query: q }))}</div>`;
      }
      this.clampFloatingPopover(this.searchDropdownEl, 390);
      return;
    }

    const shown = matches.slice(0, 40);
    if (this.highlightedIdx >= shown.length) {
      this.highlightedIdx = 0;
    }

    const sigParts: string[] = [loc, String(matches.length)];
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
        const rawFloor = m.indoor ? findFloorLabel(opts.pack, m.indoor.s, m.indoor.f) : '';
        const floorText = rawFloor ? ` · ${localizeFloor(rawFloor, loc)}` : '';
        const elevTag =
          elev.level !== 'ground'
            ? `<span class="search-elev-tag is-${elev.level}">${escapeHtml(formatElevationShortTag(elev))}</span>`
            : '';
        const pwdTag =
          m.passwords.length > 0
            ? `<span class="search-pwd-tag">${escapeHtml(t('quickFilter.pwdShort'))} ${escapeHtml(m.passwords[0])}</span>`
            : '';
        const doneTag = isDone
          ? `<span class="search-done-tag">${escapeHtml(t('toolbar.collectedTag'))}</span>`
          : '';
        const mainName = localizeMarkerName(
          m.title ? `${m.name} · ${m.title}` : m.name,
          m.itemId,
          m.resolvedRegion,
          loc,
          m.title,
        );
        const regLoc = localizeDistrict(m.resolvedRegion, loc);

        return `
          <button type="button" class="search-item ${isActive ? 'highlighted' : ''} ${isDone ? 'is-done' : ''}" data-search-idx="${idx}">
            ${renderNativeMedallionHtml(m.itemId, 30, isDone, elev.level)}
            <span class="search-item-body">
              <span class="search-item-title">${escapeHtml(mainName)}</span>
              <span class="search-item-sub">${escapeHtml(regLoc)}${escapeHtml(floorText)} · ${escapeHtml(elev.detailTag)} · #${escapeHtml(m.id)}</span>
            </span>
            <span class="search-item-tags">${elevTag}${pwdTag}${doneTag}</span>
          </button>
        `;
      })
      .join('');

    const extraMore =
      matches.length > 40
        ? ` · ${t('toolbar.searchMore', { count: matches.length - 40 })}`
        : '';
    this.searchDropdownEl.innerHTML = `
      <div class="search-dropdown-head">
        <span>${matches.length}${escapeHtml(extraMore)}</span>
        <span class="search-dropdown-tip">↑↓ · Enter</span>
      </div>
      <div class="search-dropdown-list">${rows}</div>
    `;

    this.clampFloatingPopover(this.searchDropdownEl, 390);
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
