import {
  getResolvedLocale,
  localizeCategory,
  localizeDeferredReason,
  localizeDistrict,
  localizeItem,
  localizeMarkerName,
  t,
} from '../i18n';
import { iconHtml } from '../icons';
import {
  CATEGORY_DISPLAY_ORDER,
  CATEGORY_ICON_NAMES,
  DEFAULT_HIDDEN_REFRESHABLE_ITEMS,
  getVisualSpec,
  renderNativeMedallionHtml,
} from '../markerVisuals';
import type {
  CustomFilterPreset,
  ElevationFilter,
  GameCategoryId,
  MarkerRecord,
  PackData,
} from '../types';

export type FilterPreset = 'recommended' | 'all' | 'chests_puzzles' | 'deferred';

export const MAX_CUSTOM_FILTER_PRESETS = 8;

export interface SidebarFilterCallbacks {
  onToggleItem: (itemId: string) => void;
  onToggleGroup: (itemIds: string[], showAll: boolean) => void;
  onApplyPreset: (preset: FilterPreset) => void;
  onSaveCustomPreset: (name: string) => void;
  onApplyCustomPreset: (presetId: string) => void;
  onDeleteCustomPreset: (presetId: string) => void;
  onJumpDistrict: (districtName: string) => void;
  onBatchMarkDistrict: (districtName: string, ids: string[]) => void;
  onSelectDeferredMarker: (marker: MarkerRecord) => void;
  onClearDeferredMarker: (markerId: string) => void;
}

export class SidebarFilter {
  private el: HTMLElement;
  private callbacks: SidebarFilterCallbacks;
  private activeTab: 'legend' | 'districts' = 'legend';
  private pendingDistrictConfirm: string | null = null;
  private addingPreset = false;
  // Accordion state: only 'chest' expanded by default to keep initial density clean
  private expandedCategories = new Set<string>(['chest']);

  // Persistent DOM containers so scrollTop NEVER jumps back to top on re-render (Bug #8 fix)
  private tabsEl!: HTMLElement;
  private tabIndicatorEl!: HTMLElement;
  private scrollEl!: HTMLElement;
  private lastOpts: {
    pack: PackData | null;
    collectedIds: Set<string>;
    hiddenItemIds: Set<string>;
    deferredMap: Record<string, string>;
    onlyDeferred: boolean;
    elevationFilter: ElevationFilter;
    onlyWithPassword: boolean;
    customPresets: CustomFilterPreset[];
  } | null = null;
  private lastDistrictUncollected = new Map<string, string[]>();
  private lastDeferredLookup = new Map<string, MarkerRecord>();
  private legendDomCache: {
    pack: PackData;
    locale: string;
    customPresetsKey: string;
    hasDeferredPill: boolean;
    summaryPctEl: HTMLElement;
    summaryFillEl: HTMLElement;
    summaryExploreEl: HTMLElement;
    summaryGatherEl: HTMLElement;
    presetBtns: Map<string, HTMLButtonElement>;
    deferredCountPillEl: HTMLElement | null;
    customPresetChips: Map<string, HTMLElement>;
    groups: Map<
      string,
      {
        blockEl: HTMLElement;
        subEl: HTMLElement;
        countEl: HTMLElement;
        eyeBtn: HTMLButtonElement;
        lastAllHidden: boolean;
        ids: string[];
        catId: string;
        catName: string;
      }
    >;
    items: Map<
      string,
      {
        btnEl: HTMLButtonElement;
        numEl: HTMLElement;
        itemName: string;
        total: number;
      }
    >;
  } | null = null;
  private cachedPackMeta: {
    pack: PackData;
    orderedCats: PackData['categories'];
    allItemIds: Set<string>;
    recHidden: Set<string>;
    cpHidden: Set<string>;
    itemTotal: Map<string, number>;
    regionProgressTotal: number;
    gatherTotal: number;
    markerCountsForRegion: Uint8Array;
  } | null = null;

  constructor(container: HTMLElement, callbacks: SidebarFilterCallbacks) {
    this.el = container;
    this.callbacks = callbacks;

    this.el.innerHTML = `
      <div class="sidebar-tabs" id="sidebarTabsHost">
        <button type="button" class="sidebar-tab active" data-tab="legend">
          ${iconHtml('layers', 15)}
          <span id="sidebarTabLegendLabel">${escapeHtml(t('sidebar.tabLegend'))}</span>
        </button>
        <button type="button" class="sidebar-tab" data-tab="districts">
          ${iconHtml('mapPin', 15)}
          <span id="sidebarTabDistrictsLabel">${escapeHtml(t('sidebar.tabDistricts'))}</span>
        </button>
        <span class="sidebar-tab-indicator" id="sidebarTabIndicator" aria-hidden="true"></span>
      </div>
      <div class="sidebar-scroll" id="sidebarScrollHost"></div>
    `;

    this.tabsEl = this.el.querySelector('#sidebarTabsHost')!;
    this.tabIndicatorEl = this.el.querySelector('#sidebarTabIndicator')!;
    this.scrollEl = this.el.querySelector('#sidebarScrollHost')!;
    this.bindDelegatedEvents();
  }

  public getActiveTab(): 'legend' | 'districts' {
    return this.activeTab;
  }

  public setActiveTab(tab: 'legend' | 'districts'): void {
    if (this.activeTab === tab) return;
    this.activeTab = tab;
    this.pendingDistrictConfirm = null;
    this.scrollEl.scrollTop = 0;
    if (this.lastOpts) {
      this.render(this.lastOpts, false);
    }
  }

  private bindDelegatedEvents(): void {
    this.tabsEl.addEventListener('click', (e) => {
      const btn = (e.target as HTMLElement | null)?.closest<HTMLButtonElement>('.sidebar-tab');
      if (!btn || !this.lastOpts) return;
      const nextTab = btn.dataset.tab === 'legend' ? 'legend' : 'districts';
      if (nextTab !== this.activeTab) {
        this.activeTab = nextTab;
        this.pendingDistrictConfirm = null;
        this.scrollEl.scrollTop = 0;
        this.render(this.lastOpts, true);
      }
    });

    // Single delegated click listener replaces 60+ per-render closures
    this.scrollEl.addEventListener('click', (e) => {
      const target = e.target as HTMLElement | null;
      if (!target) return;

      const eyeBtn = target.closest<HTMLButtonElement>('[data-group-eye]');
      if (eyeBtn) {
        e.stopPropagation();
        const ids = (eyeBtn.dataset.groupIds ?? '').split(',').filter(Boolean);
        const showAll = eyeBtn.dataset.showAll === '1';
        this.callbacks.onToggleGroup(ids, showAll);
        return;
      }

      const accordionHdr = target.closest<HTMLElement>('[data-cat-accordion]');
      if (accordionHdr) {
        const cid = accordionHdr.dataset.catAccordion;
        if (!cid) return;
        const block = accordionHdr.closest<HTMLElement>('.group-block');
        const willExpand = !this.expandedCategories.has(cid);
        if (willExpand) {
          this.expandedCategories.add(cid);
        } else {
          this.expandedCategories.delete(cid);
        }
        if (block) {
          block.classList.toggle('is-expanded', willExpand);
          accordionHdr.setAttribute('aria-expanded', willExpand ? 'true' : 'false');
        } else if (this.lastOpts) {
          this.render(this.lastOpts);
        }
        return;
      }

      const itemBtn = target.closest<HTMLButtonElement>('[data-item-toggle]');
      if (itemBtn) {
        const id = itemBtn.dataset.itemToggle;
        if (id) this.callbacks.onToggleItem(id);
        return;
      }

      const presetBtn = target.closest<HTMLButtonElement>('[data-preset]');
      if (presetBtn) {
        this.callbacks.onApplyPreset(presetBtn.dataset.preset as FilterPreset);
        return;
      }

      if (target.closest('#btnStartSavePreset')) {
        this.addingPreset = true;
        if (this.lastOpts) {
          this.render(this.lastOpts);
          const inp = this.scrollEl.querySelector<HTMLInputElement>('#inpNewPresetName');
          inp?.focus();
        }
        return;
      }

      if (target.closest('#btnCancelSavePreset')) {
        this.addingPreset = false;
        if (this.lastOpts) this.render(this.lastOpts);
        return;
      }

      if (target.closest('#btnConfirmSavePreset')) {
        this.commitNewPresetInput();
        return;
      }

      const delPresetBtn = target.closest<HTMLButtonElement>('[data-delete-custom-preset]');
      if (delPresetBtn) {
        e.stopPropagation();
        const pid = delPresetBtn.dataset.deleteCustomPreset;
        if (pid) this.callbacks.onDeleteCustomPreset(pid);
        return;
      }

      const applyCustomBtn = target.closest<HTMLButtonElement>('[data-apply-custom-preset]');
      if (applyCustomBtn) {
        const pid = applyCustomBtn.dataset.applyCustomPreset;
        if (pid) this.callbacks.onApplyCustomPreset(pid);
        return;
      }

      const clearDefBtn = target.closest<HTMLButtonElement>('[data-clear-deferred]');
      if (clearDefBtn) {
        e.stopPropagation();
        const id = clearDefBtn.dataset.clearDeferred;
        if (id) this.callbacks.onClearDeferredMarker(id);
        return;
      }

      const defRow = target.closest<HTMLElement>('[data-deferred-jump]');
      if (defRow) {
        const id = defRow.dataset.deferredJump;
        const m = id ? this.lastDeferredLookup.get(id) : undefined;
        if (m) this.callbacks.onSelectDeferredMarker(m);
        return;
      }

      const jumpBtn = target.closest<HTMLButtonElement>('[data-jump-district]');
      if (jumpBtn) {
        const name = jumpBtn.dataset.jumpDistrict;
        if (name) this.callbacks.onJumpDistrict(name);
        return;
      }

      const markBtn = target.closest<HTMLButtonElement>('[data-mark-district]');
      if (markBtn) {
        const name = markBtn.dataset.markDistrict;
        if (!name) return;
        if (this.pendingDistrictConfirm === name) {
          this.pendingDistrictConfirm = null;
          const ids = this.lastDistrictUncollected.get(name) ?? [];
          if (ids.length > 0) {
            this.callbacks.onBatchMarkDistrict(name, ids);
          }
        } else if (this.lastOpts) {
          this.pendingDistrictConfirm = name;
          this.render(this.lastOpts);
        }
      }
    });

    this.scrollEl.addEventListener('keydown', (e) => {
      const target = e.target as HTMLElement | null;
      if (!target || target.id !== 'inpNewPresetName') return;
      if (e.key === 'Enter') {
        e.preventDefault();
        this.commitNewPresetInput();
      } else if (e.key === 'Escape') {
        e.preventDefault();
        this.addingPreset = false;
        if (this.lastOpts) this.render(this.lastOpts);
      }
    });
  }

  private commitNewPresetInput(): void {
    const inp = this.scrollEl.querySelector<HTMLInputElement>('#inpNewPresetName');
    const name = (inp?.value ?? '').trim();
    if (!name) {
      inp?.focus();
      return;
    }
    this.addingPreset = false;
    this.callbacks.onSaveCustomPreset(name);
  }

  public render(
    opts: {
      pack: PackData | null;
      collectedIds: Set<string>;
      hiddenItemIds: Set<string>;
      deferredMap: Record<string, string>;
      onlyDeferred: boolean;
      elevationFilter: ElevationFilter;
      onlyWithPassword: boolean;
      customPresets: CustomFilterPreset[];
    },
    animateTabReveal = false,
  ): void {
    this.lastOpts = opts;
    const {
      pack,
      collectedIds,
      hiddenItemIds,
      deferredMap,
      onlyDeferred,
      elevationFilter,
      onlyWithPassword,
      customPresets,
    } = opts;

    const legendLbl = this.tabsEl.querySelector('#sidebarTabLegendLabel');
    if (legendLbl) legendLbl.textContent = t('sidebar.tabLegend');
    const distLbl = this.tabsEl.querySelector('#sidebarTabDistrictsLabel');
    if (distLbl) distLbl.textContent = t('sidebar.tabDistricts');

    // Preserve scroll position synchronously across all updates (Bug #8)
    const savedScrollTop = this.scrollEl.scrollTop;

    this.tabIndicatorEl.style.transform =
      this.activeTab === 'legend' ? 'translateX(0%)' : 'translateX(100%)';

    this.tabsEl.querySelectorAll<HTMLButtonElement>('.sidebar-tab').forEach((btn) => {
      const isLegend = btn.dataset.tab === 'legend';
      btn.classList.toggle(
        'active',
        (isLegend && this.activeTab === 'legend') || (!isLegend && this.activeTab === 'districts'),
      );
    });

    if (!pack) {
      this.legendDomCache = null;
      this.scrollEl.innerHTML = `
        <div class="summary-card">
          <div class="modal-section-title">${escapeHtml(t('sidebar.noPackTitle'))}</div>
          <div class="modal-desc">${escapeHtml(t('sidebar.noPackDesc'))}</div>
        </div>
      `;
      return;
    }

    const meta = this.getOrBuildPackMeta(pack);
    const itemTotal = meta.itemTotal;
    const itemCollected = new Map<string, number>();
    const regionProgressTotal = meta.regionProgressTotal;
    const gatherTotal = meta.gatherTotal;
    let regionProgressDone = 0;
    let gatherDone = 0;

    const needDistrictStats = this.activeTab === 'districts';
    const districtStats = needDistrictStats
      ? new Map<
          string,
          { total: number; done: number; gatherTotal: number; uncollectedIds: string[] }
        >()
      : null;

    const deferredList: Array<{ marker: MarkerRecord; reason: string }> = [];
    this.lastDeferredLookup.clear();

    const markers = pack.markers;
    const regionFlags = meta.markerCountsForRegion;
    const hasDeferredEntries = Object.keys(deferredMap).length > 0;
    for (let i = 0; i < markers.length; i++) {
      const m = markers[i];
      const isDone = collectedIds.has(m.id);
      if (isDone) {
        itemCollected.set(m.itemId, (itemCollected.get(m.itemId) ?? 0) + 1);
      } else if (hasDeferredEntries && Object.prototype.hasOwnProperty.call(deferredMap, m.id)) {
        deferredList.push({ marker: m, reason: deferredMap[m.id] ?? '' });
        this.lastDeferredLookup.set(m.id, m);
      }

      if (regionFlags[i] === 1) {
        if (isDone) regionProgressDone += 1;
      } else if (isDone) {
        gatherDone += 1;
      }

      if (districtStats) {
        let d = districtStats.get(m.resolvedRegion);
        if (!d) {
          d = {
            total: 0,
            done: 0,
            gatherTotal: 0,
            uncollectedIds: [],
          };
          districtStats.set(m.resolvedRegion, d);
        }
        if (regionFlags[i] === 1) {
          d.total += 1;
          if (isDone) {
            d.done += 1;
          } else {
            d.uncollectedIds.push(m.id);
          }
        } else {
          d.gatherTotal += 1;
        }
      }
    }

    const overallPct =
      regionProgressTotal > 0 ? Math.round((regionProgressDone / regionProgressTotal) * 1000) / 10 : 0;

    const activePreset = onlyDeferred
      ? 'deferred'
      : elevationFilter === 'all' && !onlyWithPassword
        ? detectActivePresetCached(meta.allItemIds, meta.recHidden, meta.cpHidden, hiddenItemIds)
        : null;

    const activeCustomPresetId = onlyDeferred
      ? null
      : detectActiveCustomPresetId(
          meta.allItemIds,
          hiddenItemIds,
          elevationFilter,
          onlyWithPassword,
          customPresets,
        );

    if (districtStats) {
      this.lastDistrictUncollected.clear();
      for (const [dName, dStat] of districtStats) {
        this.lastDistrictUncollected.set(dName, dStat.uncollectedIds);
      }
    }

    const loc = getResolvedLocale();
    const customPresetsKey = customPresets.map((p) => `${p.id}\u0000${p.name}`).join('\u0001');
    const hasDeferredPill = deferredList.length > 0;
    if (
      this.activeTab === 'legend' &&
      !animateTabReveal &&
      !onlyDeferred &&
      !this.addingPreset &&
      this.tryPatchLegendInPlace({
        pack,
        locale: loc,
        customPresetsKey,
        hasDeferredPill,
        itemTotal,
        itemCollected,
        hiddenItemIds,
        activePreset,
        activeCustomPresetId,
        overallPct,
        regionDone: regionProgressDone,
        regionTotal: regionProgressTotal,
        gatherDone,
        gatherTotal,
        deferredCount: deferredList.length,
      })
    ) {
      return;
    }

    const contentHtml =
      this.activeTab === 'legend'
        ? this.renderLegendTab(
            meta.orderedCats,
            itemTotal,
            itemCollected,
            hiddenItemIds,
            activePreset,
            activeCustomPresetId,
            customPresets,
            overallPct,
            regionProgressDone,
            regionProgressTotal,
            gatherDone,
            gatherTotal,
            deferredList,
            onlyDeferred,
          )
        : this.renderDistrictsTab(districtStats!, overallPct, regionProgressDone, regionProgressTotal);

    this.scrollEl.innerHTML = `<div class="sidebar-pane ${animateTabReveal ? 'is-entering' : ''}">${contentHtml}</div>`;

    if (this.activeTab === 'legend' && !onlyDeferred && !this.addingPreset) {
      this.captureLegendDomCache(pack, loc, customPresetsKey, hasDeferredPill, meta.orderedCats, itemTotal);
    } else {
      this.legendDomCache = null;
    }

    // Restore scrollTop synchronously after DOM rebuild so scrolling never resets
    this.scrollEl.scrollTop = savedScrollTop;
  }

  private captureLegendDomCache(
    pack: PackData,
    locale: string,
    customPresetsKey: string,
    hasDeferredPill: boolean,
    orderedCats: PackData['categories'],
    itemTotal: Map<string, number>,
  ): void {
    const summaryPctEl = this.scrollEl.querySelector<HTMLElement>('.summary-pct');
    const summaryFillEl = this.scrollEl.querySelector<HTMLElement>('.summary-card .progress-fill');
    const summaryMetaSpans = this.scrollEl.querySelectorAll<HTMLElement>('.summary-meta > span');
    if (!summaryPctEl || !summaryFillEl || summaryMetaSpans.length < 2) {
      this.legendDomCache = null;
      return;
    }
    const presetBtns = new Map<string, HTMLButtonElement>();
    this.scrollEl.querySelectorAll<HTMLButtonElement>('.preset-btn[data-preset]').forEach((btn) => {
      const key = btn.dataset.preset;
      if (key) presetBtns.set(key, btn);
    });
    const customPresetChips = new Map<string, HTMLElement>();
    this.scrollEl.querySelectorAll<HTMLButtonElement>('[data-apply-custom-preset]').forEach((btn) => {
      const pid = btn.dataset.applyCustomPreset;
      const chip = btn.closest<HTMLElement>('.custom-preset-chip');
      if (pid && chip) customPresetChips.set(pid, chip);
    });
    const groups = new Map<
      string,
      {
        blockEl: HTMLElement;
        subEl: HTMLElement;
        countEl: HTMLElement;
        eyeBtn: HTMLButtonElement;
        lastAllHidden: boolean;
        ids: string[];
        catId: string;
        catName: string;
      }
    >();
    const items = new Map<
      string,
      {
        btnEl: HTMLButtonElement;
        numEl: HTMLElement;
        itemName: string;
        total: number;
      }
    >();

    for (const cat of orderedCats) {
      const activeItems = cat.items.filter((it) => (itemTotal.get(it.id) ?? 0) > 0);
      if (activeItems.length === 0) continue;
      const blockEl = this.scrollEl.querySelector<HTMLElement>(
        `.group-block[data-group-id="${cat.id}"]`,
      );
      if (!blockEl) continue;
      const subEl = blockEl.querySelector<HTMLElement>('.group-sub');
      const countEl = blockEl.querySelector<HTMLElement>('.group-count');
      const eyeBtn = blockEl.querySelector<HTMLButtonElement>('[data-group-eye]');
      if (!subEl || !countEl || !eyeBtn) continue;
      groups.set(cat.id, {
        blockEl,
        subEl,
        countEl,
        eyeBtn,
        lastAllHidden: eyeBtn.dataset.showAll === '1',
        ids: activeItems.map((it) => it.id),
        catId: cat.id,
        catName: localizeCategory(cat.id, cat.name, locale as ReturnType<typeof getResolvedLocale>),
      });
      for (const it of activeItems) {
        const btnEl = blockEl.querySelector<HTMLButtonElement>(
          `button[data-item-toggle="${it.id}"]`,
        );
        const numEl = btnEl?.querySelector<HTMLElement>('.item-chip-num');
        if (!btnEl || !numEl) continue;
        items.set(it.id, {
          btnEl,
          numEl,
          itemName: localizeItem(it.id, it.name, locale as ReturnType<typeof getResolvedLocale>),
          total: itemTotal.get(it.id) ?? 0,
        });
      }
    }

    this.legendDomCache = {
      pack,
      locale,
      customPresetsKey,
      hasDeferredPill,
      summaryPctEl,
      summaryFillEl,
      summaryExploreEl: summaryMetaSpans[0],
      summaryGatherEl: summaryMetaSpans[1],
      presetBtns,
      deferredCountPillEl: this.scrollEl.querySelector<HTMLElement>('.preset-count-pill'),
      customPresetChips,
      groups,
      items,
    };
  }

  private tryPatchLegendInPlace(opts: {
    pack: PackData;
    locale: string;
    customPresetsKey: string;
    hasDeferredPill: boolean;
    itemTotal: Map<string, number>;
    itemCollected: Map<string, number>;
    hiddenItemIds: Set<string>;
    activePreset: FilterPreset | null;
    activeCustomPresetId: string | null;
    overallPct: number;
    regionDone: number;
    regionTotal: number;
    gatherDone: number;
    gatherTotal: number;
    deferredCount: number;
  }): boolean {
    const cache = this.legendDomCache;
    if (
      !cache ||
      cache.pack !== opts.pack ||
      cache.locale !== opts.locale ||
      cache.customPresetsKey !== opts.customPresetsKey ||
      cache.hasDeferredPill !== opts.hasDeferredPill ||
      !cache.summaryPctEl.isConnected
    ) {
      return false;
    }

    const setText = (el: HTMLElement, next: string) => {
      if (el.textContent !== next) el.textContent = next;
    };

    setText(cache.summaryPctEl, `${opts.overallPct.toFixed(1)}%`);
    const nextWidth = `${opts.overallPct}%`;
    if (cache.summaryFillEl.style.width !== nextWidth) {
      cache.summaryFillEl.style.width = nextWidth;
    }
    setText(
      cache.summaryExploreEl,
      t('sidebar.exploreDone', {
        done: opts.regionDone,
        total: opts.regionTotal,
      }),
    );
    setText(
      cache.summaryGatherEl,
      t('sidebar.gatherDone', {
        done: opts.gatherDone,
        total: opts.gatherTotal,
      }),
    );

    for (const [presetKey, btn] of cache.presetBtns) {
      btn.classList.toggle('active', opts.activePreset === presetKey);
    }
    if (cache.deferredCountPillEl) {
      setText(cache.deferredCountPillEl, String(opts.deferredCount));
    }
    for (const [pid, chip] of cache.customPresetChips) {
      chip.classList.toggle('active', opts.activeCustomPresetId === pid);
    }

    for (const g of cache.groups.values()) {
      let gTotal = 0;
      let gDone = 0;
      let visibleCount = 0;
      for (let i = 0; i < g.ids.length; i++) {
        const id = g.ids[i];
        gTotal += opts.itemTotal.get(id) ?? 0;
        gDone += opts.itemCollected.get(id) ?? 0;
        if (!opts.hiddenItemIds.has(id)) visibleCount += 1;
      }
      const allHidden = visibleCount === 0;
      g.blockEl.classList.toggle('is-muted', allHidden);
      setText(g.countEl, `${gDone}/${gTotal}`);
      setText(
        g.subEl,
        g.catId === 'gather'
          ? t('sidebar.catGatherSub')
          : visibleCount === g.ids.length
            ? t('sidebar.catShowAll', { count: g.ids.length })
            : visibleCount === 0
              ? t('sidebar.catHidden', { count: g.ids.length })
              : t('sidebar.catPartial', { count: g.ids.length, visible: visibleCount }),
      );
      if (g.lastAllHidden !== allHidden) {
        g.lastAllHidden = allHidden;
        g.eyeBtn.classList.toggle('off', allHidden);
        g.eyeBtn.dataset.showAll = allHidden ? '1' : '0';
        g.eyeBtn.title = allHidden
          ? t('sidebar.groupShowAllTip', { name: g.catName })
          : t('sidebar.groupHideAllTip', { name: g.catName });
        g.eyeBtn.innerHTML = iconHtml(allHidden ? 'eyeOff' : 'eye', 16);
      }
    }

    for (const [id, itemRef] of cache.items) {
      const done = opts.itemCollected.get(id) ?? 0;
      const tot = itemRef.total;
      const isHidden = opts.hiddenItemIds.has(id);
      const isComplete = tot > 0 && done >= tot;
      itemRef.btnEl.classList.toggle('hidden-item', isHidden);
      itemRef.btnEl.classList.toggle('is-complete', isComplete);
      const nextNum = `${done} / ${tot}`;
      if (itemRef.numEl.textContent !== nextNum) {
        itemRef.numEl.textContent = nextNum;
        itemRef.btnEl.title = t('sidebar.itemCollectedTip', {
          name: itemRef.itemName,
          done,
          total: tot,
        });
      }
    }

    return true;
  }

  private getOrBuildPackMeta(pack: PackData) {
    if (this.cachedPackMeta && this.cachedPackMeta.pack === pack) {
      return this.cachedPackMeta;
    }
    const orderedCats = [...pack.categories].sort((a, b) => {
      const ia = CATEGORY_DISPLAY_ORDER.indexOf(a.id as (typeof CATEGORY_DISPLAY_ORDER)[number]);
      const ib = CATEGORY_DISPLAY_ORDER.indexOf(b.id as (typeof CATEGORY_DISPLAY_ORDER)[number]);
      return (ia === -1 ? 99 : ia) - (ib === -1 ? 99 : ib);
    });
    const allItemIds = new Set<string>();
    const itemTotal = new Map<string, number>();
    const markerCountsForRegion = new Uint8Array(pack.markers.length);
    let regionProgressTotal = 0;
    let gatherTotal = 0;
    for (let i = 0; i < pack.markers.length; i++) {
      const m = pack.markers[i];
      allItemIds.add(m.itemId);
      itemTotal.set(m.itemId, (itemTotal.get(m.itemId) ?? 0) + 1);
      if (getVisualSpec(m.itemId).countsForRegionProgress) {
        markerCountsForRegion[i] = 1;
        regionProgressTotal += 1;
      } else {
        gatherTotal += 1;
      }
    }
    const recHidden = new Set<string>();
    for (const id of DEFAULT_HIDDEN_REFRESHABLE_ITEMS) {
      if (allItemIds.has(id)) recHidden.add(id);
    }
    const cpHidden = new Set<string>();
    for (const id of allItemIds) {
      const cat = getVisualSpec(id).categoryId;
      if (cat !== 'chest' && cat !== 'explore') cpHidden.add(id);
    }
    this.cachedPackMeta = {
      pack,
      orderedCats,
      allItemIds,
      recHidden,
      cpHidden,
      itemTotal,
      regionProgressTotal,
      gatherTotal,
      markerCountsForRegion,
    };
    return this.cachedPackMeta;
  }

  private renderLegendTab(
    orderedCats: PackData['categories'],
    itemTotal: Map<string, number>,
    itemCollected: Map<string, number>,
    hiddenItemIds: Set<string>,
    activePreset: FilterPreset | null,
    activeCustomPresetId: string | null,
    customPresets: CustomFilterPreset[],
    overallPct: number,
    regionDone: number,
    regionTotal: number,
    gatherDone: number,
    gatherTotal: number,
    deferredList: Array<{ marker: MarkerRecord; reason: string }>,
    onlyDeferred: boolean,
  ): string {
    const loc = getResolvedLocale();
    const groupsHtml = orderedCats
      .map((cat) => {
        const activeItems = cat.items.filter((it) => (itemTotal.get(it.id) ?? 0) > 0);
        if (activeItems.length === 0) return '';

        const ids = activeItems.map((it) => it.id);
        let gTotal = 0;
        let gDone = 0;
        let visibleCount = 0;
        for (const id of ids) {
          gTotal += itemTotal.get(id) ?? 0;
          gDone += itemCollected.get(id) ?? 0;
          if (!hiddenItemIds.has(id)) visibleCount += 1;
        }

        const allHidden = visibleCount === 0;
        const isExpanded = this.expandedCategories.has(cat.id);
        const catIconName = CATEGORY_ICON_NAMES[cat.id as GameCategoryId] ?? 'layers';
        const catName = localizeCategory(cat.id, cat.name, loc);
        const catSubText =
          cat.id === 'gather'
            ? t('sidebar.catGatherSub')
            : visibleCount === ids.length
              ? t('sidebar.catShowAll', { count: activeItems.length })
              : visibleCount === 0
                ? t('sidebar.catHidden', { count: activeItems.length })
                : t('sidebar.catPartial', { count: activeItems.length, visible: visibleCount });

        const chipsHtml = activeItems
          .map((it) => {
            const tot = itemTotal.get(it.id) ?? 0;
            const done = itemCollected.get(it.id) ?? 0;
            const isHidden = hiddenItemIds.has(it.id);
            const isComplete = tot > 0 && done >= tot;
            const itemName = localizeItem(it.id, it.name, loc);
            return `
              <button type="button" class="item-chip ${isHidden ? 'hidden-item' : ''} ${isComplete ? 'is-complete' : ''}" data-item-toggle="${escapeHtml(it.id)}" title="${escapeHtml(t('sidebar.itemCollectedTip', { name: itemName, done, total: tot }))}">
                ${renderNativeMedallionHtml(it.id, 30, false)}
                <span class="item-chip-body">
                  <span class="item-chip-name">${escapeHtml(itemName)}</span>
                  <span class="item-chip-num">${done} / ${tot}</span>
                </span>
              </button>
            `;
          })
          .join('');

        return `
          <div class="group-block ${isExpanded ? 'is-expanded' : ''} ${allHidden ? 'is-muted' : ''}" data-group-id="${escapeHtml(cat.id)}">
            <div class="group-header" data-cat-accordion="${escapeHtml(cat.id)}" role="button" aria-expanded="${isExpanded ? 'true' : 'false'}">
              <span class="group-chevron">${iconHtml('chevronRight', 15)}</span>
              <span class="cat-icon-badge is-${escapeHtml(cat.id)}" aria-hidden="true">${iconHtml(catIconName, 15)}</span>
              <div class="group-title">
                <div class="group-name">${escapeHtml(catName)}</div>
                <div class="group-sub">${escapeHtml(catSubText)}</div>
              </div>
              <span class="group-count">${gDone}/${gTotal}</span>
              <button type="button" class="group-eye ${allHidden ? 'off' : ''}" data-group-eye="1" data-group-ids="${escapeHtml(ids.join(','))}" data-show-all="${allHidden ? '1' : '0'}" title="${escapeHtml(allHidden ? t('sidebar.groupShowAllTip', { name: catName }) : t('sidebar.groupHideAllTip', { name: catName }))}">
                ${iconHtml(allHidden ? 'eyeOff' : 'eye', 16)}
              </button>
            </div>
            <div class="group-collapse">
              <div class="group-collapse-inner">
                <div class="group-items">${chipsHtml}</div>
              </div>
            </div>
          </div>
        `;
      })
      .join('');

    const customPresetChipsHtml = customPresets
      .map((p) => {
        const isAct = activeCustomPresetId === p.id;
        return `
          <div class="custom-preset-chip ${isAct ? 'active' : ''}">
            <button type="button" class="custom-preset-apply" data-apply-custom-preset="${escapeHtml(p.id)}" title="${escapeHtml(p.name)}">
              <span>${escapeHtml(p.name)}</span>
            </button>
            <button type="button" class="custom-preset-del" data-delete-custom-preset="${escapeHtml(p.id)}" title="${escapeHtml(t('sidebar.presetDeleteTip', { name: p.name }))}">
              ${iconHtml('x', 11)}
            </button>
          </div>
        `;
      })
      .join('');

    const canAddMore = customPresets.length < MAX_CUSTOM_FILTER_PRESETS;
    const addPresetRowHtml = this.addingPreset
      ? `
        <div class="custom-preset-editor">
          <input type="text" class="custom-preset-input" id="inpNewPresetName" maxlength="24" placeholder="${escapeHtml(t('sidebar.presetNamePlaceholder'))}" autocomplete="off" />
          <button type="button" class="custom-preset-act primary" id="btnConfirmSavePreset">${escapeHtml(t('sidebar.presetSave'))}</button>
          <button type="button" class="custom-preset-act" id="btnCancelSavePreset">${escapeHtml(t('sidebar.presetCancel'))}</button>
        </div>
      `
      : canAddMore
        ? `<button type="button" class="custom-preset-add-btn" id="btnStartSavePreset">${iconHtml('plus', 12)}<span>${escapeHtml(t('sidebar.saveCurrentPreset'))}</span></button>`
        : '';

    const customPresetsSectionHtml = `
      <div class="custom-presets-box">
        ${
          customPresets.length > 0
            ? `<div class="custom-presets-list">${customPresetChipsHtml}</div>`
            : ''
        }
        ${addPresetRowHtml}
      </div>
    `;

    const bodyHtml = onlyDeferred
      ? deferredList.length > 0
        ? `
          <div class="deferred-list-head">${escapeHtml(t('sidebar.deferredListHead', { count: deferredList.length }))}</div>
          <div class="deferred-list">
            ${deferredList
              .map(({ marker, reason }) => {
                const titleText = localizeMarkerName(
                  marker.title ? `${marker.name} · ${marker.title}` : marker.name,
                  marker.itemId,
                  marker.resolvedRegion,
                  loc,
                  marker.title,
                );
                const locRegion = localizeDistrict(marker.resolvedRegion, loc);
                const locReason = localizeDeferredReason(reason, loc);
                return `
                  <div class="deferred-row" data-deferred-jump="${escapeHtml(marker.id)}" role="button">
                    ${renderNativeMedallionHtml(marker.itemId, 28, false)}
                    <div class="deferred-row-body">
                      <div class="deferred-row-title">${escapeHtml(titleText)}</div>
                      <div class="deferred-row-sub">${escapeHtml(locRegion)} · #${escapeHtml(marker.id)}</div>
                    </div>
                    ${locReason ? `<span class="deferred-reason-chip">${escapeHtml(locReason)}</span>` : ''}
                    <button type="button" class="deferred-clear-btn" data-clear-deferred="${escapeHtml(marker.id)}" title="${escapeHtml(t('sidebar.clearDeferredTip'))}">
                      ${iconHtml('x', 13)}
                    </button>
                  </div>
                `;
              })
              .join('')}
          </div>
        `
        : `<div class="deferred-empty">${t('sidebar.deferredEmpty')}</div>`
      : groupsHtml;

    return `
      <div class="summary-card">
        <div class="summary-row">
          <span class="summary-label">${escapeHtml(t('sidebar.totalProgress'))}</span>
          <span class="summary-pct">${overallPct.toFixed(1)}%</span>
        </div>
        <div class="progress-track"><div class="progress-fill" style="width:${overallPct}%"></div></div>
        <div class="summary-meta">
          <span>${escapeHtml(t('sidebar.exploreDone', { done: regionDone, total: regionTotal }))}</span>
          <span>${escapeHtml(t('sidebar.gatherDone', { done: gatherDone, total: gatherTotal }))}</span>
        </div>
      </div>
      <div class="preset-grid-2">
        <button type="button" class="preset-btn ${activePreset === 'recommended' ? 'active' : ''}" data-preset="recommended">${escapeHtml(t('sidebar.presetRecommended'))}</button>
        <button type="button" class="preset-btn ${activePreset === 'chests_puzzles' ? 'active' : ''}" data-preset="chests_puzzles">${escapeHtml(t('sidebar.presetChestsPuzzles'))}</button>
        <button type="button" class="preset-btn ${activePreset === 'all' ? 'active' : ''}" data-preset="all">${escapeHtml(t('sidebar.presetAll'))}</button>
        <button type="button" class="preset-btn is-deferred-preset ${activePreset === 'deferred' ? 'active' : ''}" data-preset="deferred">
          ${iconHtml('clock', 13)}
          <span>${escapeHtml(t('sidebar.presetDeferred'))}</span>
          ${deferredList.length > 0 ? `<span class="preset-count-pill">${deferredList.length}</span>` : ''}
        </button>
      </div>
      ${customPresetsSectionHtml}
      ${bodyHtml}
    `;
  }

  private renderDistrictsTab(
    districtStats: Map<string, { total: number; done: number; gatherTotal: number; uncollectedIds: string[] }>,
    overallPct: number,
    regionDone: number,
    regionTotal: number,
  ): string {
    const loc = getResolvedLocale();
    const entries = Array.from(districtStats.entries()).sort((a, b) => b[1].total - a[1].total);
    const cards = entries
      .map(([name, st]) => {
        const pct = st.total > 0 ? Math.round((st.done / st.total) * 1000) / 10 : 100;
        const rem = st.uncollectedIds.length;
        const confirming = this.pendingDistrictConfirm === name;
        const displayName = localizeDistrict(name, loc);
        return `
          <div class="district-card">
            <div class="district-top">
              <span class="district-name">${escapeHtml(displayName)}</span>
              <span class="district-meta">${st.done}/${st.total} (${pct.toFixed(1)}%)</span>
            </div>
            <div class="progress-track"><div class="progress-fill" style="width:${pct}%"></div></div>
            <div class="district-actions">
              <button type="button" class="mini-action" data-jump-district="${escapeHtml(name)}">${escapeHtml(t('sidebar.jumpToDistrict'))}</button>
              <button type="button" class="mini-action ${confirming ? 'warn' : ''}" data-mark-district="${escapeHtml(name)}" ${rem === 0 ? 'disabled' : ''}>
                ${
                  rem === 0
                    ? escapeHtml(t('sidebar.allCollected'))
                    : confirming
                      ? escapeHtml(t('sidebar.confirmBatchMark', { count: rem }))
                      : escapeHtml(t('sidebar.batchMark', { count: rem }))
                }
              </button>
            </div>
          </div>
        `;
      })
      .join('');

    return `
      <div class="summary-card">
        <div class="summary-row">
          <span class="summary-label">${escapeHtml(t('sidebar.cityExploreProgress'))}</span>
          <span class="summary-pct">${overallPct.toFixed(1)}%</span>
        </div>
        <div class="progress-track"><div class="progress-fill" style="width:${overallPct}%"></div></div>
        <div class="summary-meta">
          <span>${escapeHtml(t('sidebar.completedItems', { done: regionDone, total: regionTotal }))}</span>
          <span>${escapeHtml(t('sidebar.boxSelectHint'))}</span>
        </div>
      </div>
      ${cards}
    `;
  }
}

function detectActiveCustomPresetId(
  allItemIds: Set<string>,
  hiddenItemIds: Set<string>,
  elevationFilter: ElevationFilter,
  onlyWithPassword: boolean,
  customPresets: CustomFilterPreset[],
): string | null {
  const curHidden = new Set<string>();
  for (const id of hiddenItemIds) {
    if (allItemIds.has(id)) curHidden.add(id);
  }
  for (const preset of customPresets) {
    if (
      preset.elevationFilter !== elevationFilter ||
      Boolean(preset.onlyWithPassword) !== Boolean(onlyWithPassword)
    ) {
      continue;
    }
    const pHidden = new Set<string>();
    for (const id of preset.hiddenItemIds) {
      if (allItemIds.has(id)) pHidden.add(id);
    }
    if (setsEqual(curHidden, pHidden)) {
      return preset.id;
    }
  }
  return null;
}

function detectActivePresetCached(
  allItemIds: Set<string>,
  recHidden: Set<string>,
  cpHidden: Set<string>,
  hiddenItemIds: Set<string>,
): FilterPreset | null {
  const visibleHidden = new Set<string>();
  for (const id of hiddenItemIds) {
    if (allItemIds.has(id)) visibleHidden.add(id);
  }
  if (visibleHidden.size === 0) return 'all';
  if (setsEqual(visibleHidden, recHidden)) return 'recommended';
  if (setsEqual(visibleHidden, cpHidden)) return 'chests_puzzles';
  return null;
}

function setsEqual(a: Set<string>, b: Set<string>): boolean {
  if (a.size !== b.size) return false;
  for (const item of a) {
    if (!b.has(item)) return false;
  }
  return true;
}

function escapeHtml(text: string): string {
  return text
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');
}
