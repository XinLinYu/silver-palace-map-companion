import { getResolvedLocale, t } from '../i18n';
import { iconHtml } from '../icons';
import type { ElevationFilter } from '../types';

export interface QuickFilterBarCallbacks {
  onChangeElevation: (filter: ElevationFilter) => void;
  onToggleOnlyPassword: (enabled: boolean) => void;
  onResetFilters: () => void;
  onToggleCollapsed: (collapsed: boolean) => void;
}

export interface QuickFilterBarRenderOpts {
  elevationFilter: ElevationFilter;
  onlyWithPassword: boolean;
  collapsed: boolean;
  isUnderground: boolean;
  passwordMarkerCount: number;
  visible: boolean;
}

const ELEV_OPTIONS: readonly ElevationFilter[] = [
  'all',
  'elevated',
  'indoor',
  'ground',
  'low',
  'unknown',
];

export class QuickFilterBar {
  private el: HTMLElement;
  private callbacks: QuickFilterBarCallbacks;
  private lastKey = '';
  private lastOpts: QuickFilterBarRenderOpts | null = null;

  constructor(container: HTMLElement, callbacks: QuickFilterBarCallbacks) {
    this.el = container;
    this.callbacks = callbacks;
    this.bindEvents();
  }

  private bindEvents(): void {
    this.el.addEventListener('click', (e) => {
      const target = e.target as HTMLElement | null;
      if (!target) return;

      if (target.closest('#btnQfFold')) {
        const cur = this.lastOpts?.collapsed ?? false;
        this.callbacks.onToggleCollapsed(!cur);
        return;
      }

      const elevBtn = target.closest<HTMLButtonElement>('[data-qf-elev]');
      if (elevBtn) {
        const val = elevBtn.dataset.qfElev as ElevationFilter | undefined;
        if (val && val !== this.lastOpts?.elevationFilter) {
          this.callbacks.onChangeElevation(val);
        }
        return;
      }

      if (target.closest('#btnQfPassword')) {
        const cur = this.lastOpts?.onlyWithPassword ?? false;
        this.callbacks.onToggleOnlyPassword(!cur);
        return;
      }

      if (target.closest('#btnQfReset')) {
        this.callbacks.onResetFilters();
      }
    });
  }

  public render(opts: QuickFilterBarRenderOpts): void {
    this.lastOpts = opts;
    if (!opts.visible) {
      if (!this.el.hidden) {
        this.el.hidden = true;
        this.el.innerHTML = '';
        this.lastKey = '';
      }
      return;
    }

    const locale = getResolvedLocale();
    const key = [
      locale,
      opts.elevationFilter,
      opts.onlyWithPassword ? '1' : '0',
      opts.collapsed ? '1' : '0',
      opts.isUnderground ? '1' : '0',
      opts.passwordMarkerCount,
    ].join('|');

    this.el.hidden = false;
    if (key === this.lastKey) return;
    this.lastKey = key;

    const hasActive = opts.elevationFilter !== 'all' || opts.onlyWithPassword;

    const labelForElev = (f: ElevationFilter): string => {
      switch (f) {
        case 'all':
          return t('quickFilter.all');
        case 'elevated':
          return opts.isUnderground
            ? t('quickFilter.elevatedSewer')
            : t('quickFilter.elevatedSurface');
        case 'indoor':
          return opts.isUnderground
            ? t('quickFilter.indoorSewer')
            : t('quickFilter.indoorSurface');
        case 'ground':
          return t('quickFilter.ground');
        case 'low':
          return opts.isUnderground ? t('quickFilter.lowSewer') : t('quickFilter.lowSurface');
        case 'unknown':
          return t('quickFilter.unknown');
      }
    };

    const summaryParts: string[] = [];
    if (opts.elevationFilter !== 'all') {
      summaryParts.push(labelForElev(opts.elevationFilter));
    }
    if (opts.onlyWithPassword) {
      summaryParts.push(t('quickFilter.pwdShort'));
    }
    const foldLabel =
      opts.collapsed && summaryParts.length > 0
        ? summaryParts.join(' · ')
        : t('quickFilter.btnLabel');

    const elevHtml = ELEV_OPTIONS.map((f) => {
      const active = opts.elevationFilter === f;
      return `<button type="button" class="qf-pill${active ? ' active' : ''}${f === 'unknown' ? ' is-warn-tone' : ''}" data-qf-elev="${f}">${escapeHtml(labelForElev(f))}</button>`;
    }).join('');

    const pwdCountHtml =
      opts.passwordMarkerCount > 0
        ? `<span class="qf-count">${opts.passwordMarkerCount}</span>`
        : '';

    const itemsHtml = opts.collapsed
      ? ''
      : `
        <div class="qf-items">
          <div class="qf-seg-group">${elevHtml}</div>
          <span class="qf-sep" aria-hidden="true"></span>
          <button type="button" class="qf-pill is-pwd${opts.onlyWithPassword ? ' active' : ''}" id="btnQfPassword" title="${escapeHtml(t('quickFilter.onlyPasswordTip'))}">
            ${iconHtml('keyRound', 12)}
            <span>${escapeHtml(t('quickFilter.onlyPassword'))}</span>
            ${pwdCountHtml}
          </button>
          ${
            hasActive
              ? `<button type="button" class="qf-reset-btn" id="btnQfReset" title="${escapeHtml(t('quickFilter.resetTip'))}">${iconHtml('rotateCcw', 12)}</button>`
              : ''
          }
        </div>
      `;

    this.el.classList.toggle('is-collapsed', opts.collapsed);
    this.el.classList.toggle('has-active', hasActive);
    this.el.innerHTML = `
      <button type="button" class="qf-fold-btn${hasActive ? ' has-active' : ''}" id="btnQfFold" title="${escapeHtml(opts.collapsed ? t('quickFilter.expandTip') : t('quickFilter.collapseTip'))}">
        ${iconHtml('filter', 13)}
        <span>${escapeHtml(foldLabel)}</span>
        <span class="qf-fold-chev">${iconHtml(opts.collapsed ? 'chevronRight' : 'chevronDown', 12)}</span>
      </button>
      ${itemsHtml}
    `;
  }
}

function escapeHtml(text: string): string {
  return text
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');
}
