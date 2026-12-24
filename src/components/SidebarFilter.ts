import { iconHtml } from '../icons';
import {
  CATEGORY_DISPLAY_ORDER,
  CATEGORY_ICON_NAMES,
  DEFAULT_HIDDEN_REFRESHABLE_ITEMS,
  getVisualSpec,
  renderNativeMedallionHtml,
} from '../markerVisuals';
import type { GameCategoryId, MarkerRecord, PackData } from '../types';

export type FilterPreset = 'recommended' | 'all' | 'chests_puzzles' | 'deferred';

export interface SidebarFilterCallbacks {
  onToggleItem: (itemId: string) => void;
  onToggleGroup: (itemIds: string[], showAll: boolean) => void;
  onApplyPreset: (preset: FilterPreset) => void;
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
  } | null = null;
  private lastDistrictUncollected = new Map<string, string[]>();
  private lastDeferredLookup = new Map<string, MarkerRecord>();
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
          <span>收集清单</span>
        </button>
        <button type="button" class="sidebar-tab" data-tab="districts">
          ${iconHtml('mapPin', 15)}
          <span>地区进度</span>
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
  }

  public render(
    opts: {
      pack: PackData | null;
      collectedIds: Set<string>;
      hiddenItemIds: Set<string>;
      deferredMap: Record<string, string>;
      onlyDeferred: boolean;
    },
    animateTabReveal = false,
  ): void {
    this.lastOpts = opts;
    const { pack, collectedIds, hiddenItemIds, deferredMap, onlyDeferred } = opts;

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
      this.scrollEl.innerHTML = `
        <div class="summary-card">
          <div class="modal-section-title">暂未加载地图数据</div>
          <div class="modal-desc">点击「下载地图数据」即可直连就绪。</div>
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

    const districtStats = new Map<
      string,
      { total: number; done: number; gatherTotal: number; uncollectedIds: string[] }
    >();

    const deferredList: Array<{ marker: MarkerRecord; reason: string }> = [];
    this.lastDeferredLookup.clear();

    const markers = pack.markers;
    const regionFlags = meta.markerCountsForRegion;
    for (let i = 0; i < markers.length; i++) {
      const m = markers[i];
      const isDone = collectedIds.has(m.id);
      if (isDone) {
        itemCollected.set(m.itemId, (itemCollected.get(m.itemId) ?? 0) + 1);
      } else if (Object.prototype.hasOwnProperty.call(deferredMap, m.id)) {
        deferredList.push({ marker: m, reason: deferredMap[m.id] ?? '' });
        this.lastDeferredLookup.set(m.id, m);
      }

      const d = districtStats.get(m.resolvedRegion) ?? {
        total: 0,
        done: 0,
        gatherTotal: 0,
        uncollectedIds: [],
      };
      if (regionFlags[i] === 1) {
        d.total += 1;
        if (isDone) {
          regionProgressDone += 1;
          d.done += 1;
        } else {
          d.uncollectedIds.push(m.id);
        }
      } else {
        d.gatherTotal += 1;
        if (isDone) gatherDone += 1;
      }
      districtStats.set(m.resolvedRegion, d);
    }

    const overallPct =
      regionProgressTotal > 0 ? Math.round((regionProgressDone / regionProgressTotal) * 1000) / 10 : 0;

    const activePreset = onlyDeferred
      ? 'deferred'
      : detectActivePresetCached(meta.allItemIds, meta.recHidden, meta.cpHidden, hiddenItemIds);

    const contentHtml =
      this.activeTab === 'legend'
        ? this.renderLegendTab(
            meta.orderedCats,
            itemTotal,
            itemCollected,
            hiddenItemIds,
            activePreset,
            overallPct,
            regionProgressDone,
            regionProgressTotal,
            gatherDone,
            gatherTotal,
            deferredList,
            onlyDeferred,
          )
        : this.renderDistrictsTab(districtStats, overallPct, regionProgressDone, regionProgressTotal);

    this.lastDistrictUncollected.clear();
    for (const [dName, dStat] of districtStats) {
      this.lastDistrictUncollected.set(dName, dStat.uncollectedIds);
    }

    this.scrollEl.innerHTML = `<div class="sidebar-pane ${animateTabReveal ? 'is-entering' : ''}">${contentHtml}</div>`;

    // Restore scrollTop synchronously after DOM rebuild so scrolling never resets
    this.scrollEl.scrollTop = savedScrollTop;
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
    overallPct: number,
    regionDone: number,
    regionTotal: number,
    gatherDone: number,
    gatherTotal: number,
    deferredList: Array<{ marker: MarkerRecord; reason: string }>,
    onlyDeferred: boolean,
  ): string {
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
        const catSubText =
          cat.id === 'gather'
            ? '可刷新 · 默认收起'
            : `${activeItems.length} 类 · ${visibleCount === ids.length ? '全显' : visibleCount === 0 ? '隐藏' : `显 ${visibleCount} 类`}`;

        const chipsHtml = activeItems
          .map((it) => {
            const tot = itemTotal.get(it.id) ?? 0;
            const done = itemCollected.get(it.id) ?? 0;
            const isHidden = hiddenItemIds.has(it.id);
            const isComplete = tot > 0 && done >= tot;
            return `
              <button type="button" class="item-chip ${isHidden ? 'hidden-item' : ''} ${isComplete ? 'is-complete' : ''}" data-item-toggle="${escapeHtml(it.id)}" title="${escapeHtml(it.name)} · 已收集 ${done}/${tot}">
                ${renderNativeMedallionHtml(it.id, 30, false)}
                <span class="item-chip-body">
                  <span class="item-chip-name">${escapeHtml(it.name)}</span>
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
                <div class="group-name">${escapeHtml(cat.name)}</div>
                <div class="group-sub">${escapeHtml(catSubText)}</div>
              </div>
              <span class="group-count">${gDone}/${gTotal}</span>
              <button type="button" class="group-eye ${allHidden ? 'off' : ''}" data-group-eye="1" data-group-ids="${escapeHtml(ids.join(','))}" data-show-all="${allHidden ? '1' : '0'}" title="${allHidden ? `显示全部${cat.name}` : `隐藏全部${cat.name}`}">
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

    const bodyHtml = onlyDeferred
      ? deferredList.length > 0
        ? `
          <div class="deferred-list-head">已标记「稍后再拿」（共 ${deferredList.length} 处 · 不计入完成度）</div>
          <div class="deferred-list">
            ${deferredList
              .map(({ marker, reason }) => {
                const titleText = marker.title ? `${marker.name} · ${marker.title}` : marker.name;
                return `
                  <div class="deferred-row" data-deferred-jump="${escapeHtml(marker.id)}" role="button">
                    ${renderNativeMedallionHtml(marker.itemId, 28, false)}
                    <div class="deferred-row-body">
                      <div class="deferred-row-title">${escapeHtml(titleText)}</div>
                      <div class="deferred-row-sub">${escapeHtml(marker.resolvedRegion)} · #${escapeHtml(marker.id)}</div>
                    </div>
                    ${reason ? `<span class="deferred-reason-chip">${escapeHtml(reason)}</span>` : ''}
                    <button type="button" class="deferred-clear-btn" data-clear-deferred="${escapeHtml(marker.id)}" title="取消稍后再拿">
                      ${iconHtml('x', 13)}
                    </button>
                  </div>
                `;
              })
              .join('')}
          </div>
        `
        : `<div class="deferred-empty">暂无标记「稍后再拿」的点位。<br/>可在点位详情、HUD 时钟按钮或按住 Alt+右键标记。</div>`
      : groupsHtml;

    return `
      <div class="summary-card">
        <div class="summary-row">
          <span class="summary-label">白银城总收集度</span>
          <span class="summary-pct">${overallPct.toFixed(1)}%</span>
        </div>
        <div class="progress-track"><div class="progress-fill" style="width:${overallPct}%"></div></div>
        <div class="summary-meta">
          <span>探索收集 ${regionDone} / ${regionTotal}</span>
          <span>采集材料 ${gatherDone} / ${gatherTotal}</span>
        </div>
      </div>
      <div class="preset-grid-2">
        <button type="button" class="preset-btn ${activePreset === 'recommended' ? 'active' : ''}" data-preset="recommended">推荐视图</button>
        <button type="button" class="preset-btn ${activePreset === 'chests_puzzles' ? 'active' : ''}" data-preset="chests_puzzles">宝箱与解谜</button>
        <button type="button" class="preset-btn ${activePreset === 'all' ? 'active' : ''}" data-preset="all">显示全部</button>
        <button type="button" class="preset-btn is-deferred-preset ${activePreset === 'deferred' ? 'active' : ''}" data-preset="deferred">
          ${iconHtml('clock', 13)}
          <span>稍后再拿</span>
          ${deferredList.length > 0 ? `<span class="preset-count-pill">${deferredList.length}</span>` : ''}
        </button>
      </div>
      ${bodyHtml}
    `;
  }

  private renderDistrictsTab(
    districtStats: Map<string, { total: number; done: number; gatherTotal: number; uncollectedIds: string[] }>,
    overallPct: number,
    regionDone: number,
    regionTotal: number,
  ): string {
    const entries = Array.from(districtStats.entries()).sort((a, b) => b[1].total - a[1].total);
    const cards = entries
      .map(([name, st]) => {
        const pct = st.total > 0 ? Math.round((st.done / st.total) * 1000) / 10 : 100;
        const rem = st.uncollectedIds.length;
        const confirming = this.pendingDistrictConfirm === name;
        return `
          <div class="district-card">
            <div class="district-top">
              <span class="district-name">${escapeHtml(name)}</span>
              <span class="district-meta">${st.done}/${st.total} (${pct.toFixed(1)}%)</span>
            </div>
            <div class="progress-track"><div class="progress-fill" style="width:${pct}%"></div></div>
            <div class="district-actions">
              <button type="button" class="mini-action" data-jump-district="${escapeHtml(name)}">前往该区</button>
              <button type="button" class="mini-action ${confirming ? 'warn' : ''}" data-mark-district="${escapeHtml(name)}" ${rem === 0 ? 'disabled' : ''}>
                ${rem === 0 ? '已全部收集' : confirming ? `再点确认标完 (${rem})` : `一键标完 (${rem})`}
              </button>
            </div>
          </div>
        `;
      })
      .join('');

    return `
      <div class="summary-card">
        <div class="summary-row">
          <span class="summary-label">全城探索收集度</span>
          <span class="summary-pct">${overallPct.toFixed(1)}%</span>
        </div>
        <div class="progress-track"><div class="progress-fill" style="width:${overallPct}%"></div></div>
        <div class="summary-meta">
          <span>已完成 ${regionDone} / ${regionTotal} 项</span>
          <span>Shift + 左键可框选标完</span>
        </div>
      </div>
      ${cards}
    `;
  }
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
