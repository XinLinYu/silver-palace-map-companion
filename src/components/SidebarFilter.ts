import { iconHtml } from '../icons';
import {
  CATEGORY_DISPLAY_ORDER,
  CATEGORY_ICON_URLS,
  DEFAULT_HIDDEN_REFRESHABLE_ITEMS,
  getVisualSpec,
  renderNativeMedallionHtml,
} from '../markerVisuals';
import type { PackData } from '../types';

export type FilterPreset = 'recommended' | 'all' | 'chests_puzzles';

export interface SidebarFilterCallbacks {
  onToggleItem: (itemId: string) => void;
  onToggleGroup: (itemIds: string[], showAll: boolean) => void;
  onApplyPreset: (preset: FilterPreset) => void;
  onJumpDistrict: (districtName: string) => void;
  onBatchMarkDistrict: (districtName: string, ids: string[]) => void;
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
  }

  public render(
    opts: {
      pack: PackData | null;
      collectedIds: Set<string>;
      hiddenItemIds: Set<string>;
    },
    animateTabReveal = false,
  ): void {
    const { pack, collectedIds, hiddenItemIds } = opts;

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
      btn.onclick = () => {
        const nextTab = isLegend ? 'legend' : 'districts';
        if (nextTab !== this.activeTab) {
          this.activeTab = nextTab;
          this.pendingDistrictConfirm = null;
          this.scrollEl.scrollTop = 0;
          this.render(opts, true);
        }
      };
    });

    if (!pack) {
      this.scrollEl.innerHTML = `
        <div class="summary-card">
          <div class="modal-section-title">还没有加载地图数据</div>
          <div class="modal-desc">点击弹窗里的“一键下载地图数据”，国内直连几秒即可就绪。</div>
        </div>
      `;
      return;
    }

    const itemTotal = new Map<string, number>();
    const itemCollected = new Map<string, number>();
    let regionProgressTotal = 0;
    let regionProgressDone = 0;
    let gatherTotal = 0;
    let gatherDone = 0;

    const districtStats = new Map<
      string,
      { total: number; done: number; gatherTotal: number; uncollectedIds: string[] }
    >();

    for (const m of pack.markers) {
      itemTotal.set(m.itemId, (itemTotal.get(m.itemId) ?? 0) + 1);
      const isDone = collectedIds.has(m.id);
      if (isDone) {
        itemCollected.set(m.itemId, (itemCollected.get(m.itemId) ?? 0) + 1);
      }

      const vis = getVisualSpec(m.itemId);
      const d = districtStats.get(m.resolvedRegion) ?? {
        total: 0,
        done: 0,
        gatherTotal: 0,
        uncollectedIds: [],
      };
      if (vis.countsForRegionProgress) {
        regionProgressTotal += 1;
        d.total += 1;
        if (isDone) {
          regionProgressDone += 1;
          d.done += 1;
        } else {
          d.uncollectedIds.push(m.id);
        }
      } else {
        gatherTotal += 1;
        d.gatherTotal += 1;
        if (isDone) gatherDone += 1;
      }
      districtStats.set(m.resolvedRegion, d);
    }

    const overallPct =
      regionProgressTotal > 0 ? Math.round((regionProgressDone / regionProgressTotal) * 1000) / 10 : 0;

    const activePreset = detectActivePreset(pack, hiddenItemIds);

    const contentHtml =
      this.activeTab === 'legend'
        ? this.renderLegendTab(
            pack,
            itemTotal,
            itemCollected,
            hiddenItemIds,
            activePreset,
            overallPct,
            regionProgressDone,
            regionProgressTotal,
            gatherDone,
            gatherTotal,
          )
        : this.renderDistrictsTab(districtStats, overallPct, regionProgressDone, regionProgressTotal);

    this.scrollEl.innerHTML = `<div class="sidebar-pane ${animateTabReveal ? 'is-entering' : ''}">${contentHtml}</div>`;

    this.scrollEl.querySelectorAll<HTMLButtonElement>('[data-preset]').forEach((btn) => {
      btn.addEventListener('click', () => {
        this.callbacks.onApplyPreset(btn.dataset.preset as FilterPreset);
      });
    });

    // Smooth in-place CSS Grid accordion toggle (zero DOM rebuild, true cubic-bezier expand/collapse)
    this.scrollEl.querySelectorAll<HTMLElement>('[data-cat-accordion]').forEach((hdr) => {
      hdr.addEventListener('click', (e) => {
        if ((e.target as HTMLElement).closest('[data-group-eye]')) return;
        const cid = hdr.dataset.catAccordion;
        if (!cid) return;
        const block = hdr.closest<HTMLElement>('.group-block');
        const willExpand = !this.expandedCategories.has(cid);
        if (willExpand) {
          this.expandedCategories.add(cid);
        } else {
          this.expandedCategories.delete(cid);
        }
        if (block) {
          block.classList.toggle('is-expanded', willExpand);
          hdr.setAttribute('aria-expanded', willExpand ? 'true' : 'false');
        } else {
          this.render(opts);
        }
      });
    });

    this.scrollEl.querySelectorAll<HTMLButtonElement>('[data-item-toggle]').forEach((btn) => {
      btn.addEventListener('click', () => {
        const id = btn.dataset.itemToggle;
        if (id) this.callbacks.onToggleItem(id);
      });
    });

    this.scrollEl.querySelectorAll<HTMLButtonElement>('[data-group-eye]').forEach((btn) => {
      btn.addEventListener('click', (e) => {
        e.stopPropagation();
        const ids = (btn.dataset.groupIds ?? '').split(',').filter(Boolean);
        const showAll = btn.dataset.showAll === '1';
        this.callbacks.onToggleGroup(ids, showAll);
      });
    });

    this.scrollEl.querySelectorAll<HTMLButtonElement>('[data-jump-district]').forEach((btn) => {
      btn.addEventListener('click', () => {
        const name = btn.dataset.jumpDistrict;
        if (name) this.callbacks.onJumpDistrict(name);
      });
    });

    this.scrollEl.querySelectorAll<HTMLButtonElement>('[data-mark-district]').forEach((btn) => {
      btn.addEventListener('click', () => {
        const name = btn.dataset.markDistrict;
        if (!name) return;
        if (this.pendingDistrictConfirm === name) {
          this.pendingDistrictConfirm = null;
          const ids = districtStats.get(name)?.uncollectedIds ?? [];
          if (ids.length > 0) {
            this.callbacks.onBatchMarkDistrict(name, ids);
          }
        } else {
          this.pendingDistrictConfirm = name;
          this.render(opts);
        }
      });
    });

    // Restore scrollTop synchronously after DOM rebuild so scrolling never resets
    this.scrollEl.scrollTop = savedScrollTop;
  }

  private renderLegendTab(
    pack: PackData,
    itemTotal: Map<string, number>,
    itemCollected: Map<string, number>,
    hiddenItemIds: Set<string>,
    activePreset: FilterPreset | null,
    overallPct: number,
    regionDone: number,
    regionTotal: number,
    gatherDone: number,
    gatherTotal: number,
  ): string {
    const orderedCats = [...pack.categories].sort((a, b) => {
      const ia = CATEGORY_DISPLAY_ORDER.indexOf(a.id as (typeof CATEGORY_DISPLAY_ORDER)[number]);
      const ib = CATEGORY_DISPLAY_ORDER.indexOf(b.id as (typeof CATEGORY_DISPLAY_ORDER)[number]);
      return (ia === -1 ? 99 : ia) - (ib === -1 ? 99 : ib);
    });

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
        const catIconUrl = CATEGORY_ICON_URLS[cat.id];
        const catSubText =
          cat.id === 'gather'
            ? '可刷新材料 · 默认收起'
            : `${activeItems.length} 类 · ${visibleCount === ids.length ? '全部显示' : visibleCount === 0 ? '已隐藏' : `已显 ${visibleCount} 类`}`;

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
              ${
                catIconUrl
                  ? `<img class="cat-icon-img" src="${catIconUrl}" alt="" draggable="false" />`
                  : ''
              }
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
      <div class="preset-row">
        <button type="button" class="preset-btn ${activePreset === 'recommended' ? 'active' : ''}" data-preset="recommended">推荐视图</button>
        <button type="button" class="preset-btn ${activePreset === 'chests_puzzles' ? 'active' : ''}" data-preset="chests_puzzles">宝箱与解谜</button>
        <button type="button" class="preset-btn ${activePreset === 'all' ? 'active' : ''}" data-preset="all">显示全部</button>
      </div>
      ${groupsHtml}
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

function detectActivePreset(pack: PackData, hiddenItemIds: Set<string>): FilterPreset | null {
  const allItemIds = new Set<string>();
  for (const m of pack.markers) allItemIds.add(m.itemId);

  const visibleHidden = new Set<string>();
  for (const id of hiddenItemIds) {
    if (allItemIds.has(id)) visibleHidden.add(id);
  }

  if (visibleHidden.size === 0) return 'all';

  const recHidden = new Set<string>();
  for (const id of DEFAULT_HIDDEN_REFRESHABLE_ITEMS) {
    if (allItemIds.has(id)) recHidden.add(id);
  }
  if (setsEqual(visibleHidden, recHidden)) return 'recommended';

  const cpHidden = new Set<string>();
  for (const id of allItemIds) {
    const cat = getVisualSpec(id).categoryId;
    if (cat !== 'chest' && cat !== 'explore') cpHidden.add(id);
  }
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
