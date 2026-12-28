import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { breakdown, html, total } from '../crystals';
import { matchesElevationFilter, resolveMarkerElevation } from '../elevation';
import { getResolvedLocale, localizeDistrict, localizeMarkerName, t } from '../i18n';
import { iconHtml } from '../icons';
import type { MapCanvas } from '../MapCanvas';
import type {
  AppConfig,
  ConfigPatch,
  ElevationFilter,
  MarkerRecord,
  PackData,
  ProgressSummary,
  RouteOptions,
  RoutePlan,
} from '../types';
import { AlertModal } from './AlertModal';
import { CustomSelect } from './CustomSelect';
import { MinigamePanel } from './MinigamePanel';
import '../collection.css';

export interface MobileShareInfo {
  addresses: string[];
  address: string | null;
  origin: string | null;
  paired: boolean;
  url: string | null;
  qr: string | null;
}

function sameShareInfo(a: MobileShareInfo | null, b: MobileShareInfo | null): boolean {
  if (a === b) return true;
  if (!a || !b) return false;
  if (
    a.address !== b.address ||
    a.origin !== b.origin ||
    a.paired !== b.paired ||
    a.url !== b.url ||
    a.addresses.length !== b.addresses.length
  ) {
    return false;
  }
  for (let i = 0; i < a.addresses.length; i++) {
    if (a.addresses[i] !== b.addresses[i]) return false;
  }
  return a.qr === b.qr;
}

function pointInPolygon(lat: number, lng: number, poly: [number, number][]): boolean {
  const n = poly.length;
  if (n < 3) return false;
  let inside = false;
  let j = n - 1;
  for (let i = 0; i < n; i++) {
    const yi = poly[i][0];
    const xi = poly[i][1];
    const yj = poly[j][0];
    const xj = poly[j][1];
    if ((yi > lat) !== (yj > lat) && lng < ((xj - xi) * (lat - yi)) / (yj - yi + 1e-12) + xi) {
      inside = !inside;
    }
    j = i;
  }
  return inside;
}

export type CollectionGuideDemoMode = 'entry' | 'route-form' | 'phone-start' | 'phone-qr' | null;

const GUIDE_DEMO_QR_SVG =
  '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 29 29" shape-rendering="crispEdges">' +
  '<rect width="29" height="29" fill="#ffffff"/>' +
  '<path fill="#0f172a" d="M2 2h7v7H2zm1 1v5h5V3zm1 1h3v3H4zM20 2h7v7h-7zm1 1v5h5V3zm1 1h3v3h-3zM2 20h7v7H2zm1 1v5h5v-5zm1 1h3v3H4z' +
  'M11 2h2v2h-2zm4 0h3v1h-3zm-2 2h2v3h-2zm4 1h1v2h-1zm-6 2h2v2h-2zm3 1h3v2h-3zm-12 3h2v2H2zm3 0h2v1H5zm4 0h3v2H9zm5 0h2v3h-2zm4 0h3v1h-3zm5 0h4v2h-4z' +
  'M3 13h3v2H3zm4 1h2v3H7zm4-1h2v2h-2zm4 2h3v2h-3zm4-2h2v3h-2zm3 1h2v2h-2zm3 0h2v3h-2z' +
  'M2 16h3v2H2zm4 1h1v2H6zm4-1h4v2h-4zm5 2h2v2h-2zm4-1h3v2h-3zm4 1h4v1h-4z' +
  'M11 20h2v3h-2zm3 0h3v2h-3zm4 1h2v2h-2zm3-1h2v4h-2zm3 1h3v2h-3z' +
  'M11 24h3v3h-3zm4-1h2v2h-2zm2 2h3v2h-3zm4 0h2v2h-2zm3-1h3v3h-3z"/>' +
  '</svg>';

export class CollectionPanel {
  private bar = document.createElement('div');
  private panel = document.createElement('section');
  private alertModal: AlertModal;
  private selects: CustomSelect[] = [];
  private districtsSelect: CustomSelect | null = null;
  private page = '';
  private pack?: PackData;
  private byId = new Map<string, MarkerRecord>();
  private districtNames: string[] = [];
  private left: MarkerRecord[] = [];
  private filtered: MarkerRecord[] = [];
  private totalLeft = 0;
  private totalFiltered = 0;
  private filterView = false;
  private grouped = false;
  private route: RoutePlan | null = null;
  private preview: RoutePlan | null = null;
  private editing = false;
  private scope: 'current' | 'pick' | 'world' = 'current';
  private userEditedDistricts = false;
  private options: RouteOptions = {
    mode: 'shortest', current: true, districts: [], layer: 'both', filter: 'visible', limit: 20, excludePending: false,
  };
  private busy = '';
  private error = '';
  private request = 0;
  private phone: MobileShareInfo | null = null;
  private address = '';
  private poll = 0;
  private moved = false;
  private offset = 0;
  private lastProgress?: ProgressSummary;
  private lastCollected?: Set<string>;
  private lastCollectedKey = '';
  private lastDeferredElevKey = '';
  private lastFilter = '';
  private lastSearchRef: Set<string> | null = null;
  private lastLocale = '';
  private onlyDeferred = false;
  private empty: string[] = [];
  private panelAnimTimer: number | null = null;
  private scrollAnimTimer: number | null = null;
  private guideDemoMode: CollectionGuideDemoMode = null;
  private guideSavedState: {
    page: string;
    editing: boolean;
    scope: 'current' | 'pick' | 'world';
    mode: RouteOptions['mode'];
    preview: RoutePlan | null;
  } | null = null;

  // Persistent DOM refs for the top .sp-collect bar so transitions stay smooth and zero-flicker
  private barBuilt = false;
  private barAccountBtn!: HTMLButtonElement;
  private barTitleEl!: HTMLElement;
  private barTotalLabelEl!: HTMLElement;
  private barTotalValEl!: HTMLElement;
  private barFilteredLabelEl!: HTMLElement;
  private barFilteredValEl!: HTMLElement;
  private barRouteBtn!: HTMLButtonElement;
  private barRouteTextEl!: HTMLElement;
  private barPhoneBtn!: HTMLButtonElement;
  private barPhoneTextEl!: HTMLElement;
  private barMinigameBtn!: HTMLButtonElement;
  private barMinigameTextEl!: HTMLElement;
  private minigamePanel: MinigamePanel | null = null;
  private getConfig?: () => AppConfig;

  constructor(
    private sidebar: HTMLElement,
    private map: MapCanvas,
    private notify: (text: string) => void,
    private onShareChange?: (info: MobileShareInfo | null) => void,
    private onRouteChange?: (route: RoutePlan | null) => void,
    getConfig?: () => AppConfig,
    onPatchConfig?: (patch: ConfigPatch) => Promise<void>,
  ) {
    this.getConfig = getConfig;
    if (onPatchConfig) {
      this.minigamePanel = new MinigamePanel(onPatchConfig, notify, () => {
        this.updateBarDom();
      });
    }
    this.alertModal = new AlertModal(sidebar.closest<HTMLElement>('#appShell') ?? document.body);
    this.bar.className = 'sp-collect';
    this.panel.className = 'sp-panel';
    this.panel.hidden = true;
    sidebar.querySelector('.sidebar-scroll')!.before(this.bar, this.panel);
    this.bar.addEventListener('click', this.click);
    this.panel.addEventListener('click', this.click);
    this.panel.addEventListener('change', this.change);
    sidebar.querySelector('.sidebar-tabs')!.addEventListener('click', () => this.close());
    void listen<RoutePlan | null>('route-updated', e => this.setRoute(e.payload), { target: 'main' })
      .then(() => invoke<RoutePlan | null>('route_state')).then(route => this.setRoute(route));
    void listen('route-teleport', () => this.teleport(), { target: 'main' });
    void listen('route-save-failed', () => this.notify(t('run.saveError')), { target: 'main' });
    void listen<MobileShareInfo>('mobile-share-updated', e => this.applyShareInfo(e.payload), { target: 'main' });
  }

  private ensureBarDom() {
    if (this.barBuilt) return;
    this.barBuilt = true;
    this.bar.innerHTML = `<button type="button" class="sp-account" data-act="title">
      <span class="sp-account-head">
        <span class="sp-account-title"></span>
        <span class="sp-account-chev" aria-hidden="true">${iconHtml('chevronRight', 15)}</span>
      </span>
      <span class="sp-account-grid">
        <span class="sp-account-cell">
          <span class="sp-account-label" data-role="total-label"></span>
          <strong class="is-gold" data-role="total-val">≈0</strong>
        </span>
        <span class="sp-account-cell">
          <span class="sp-account-label" data-role="filtered-label"></span>
          <strong data-role="filtered-val">≈0</strong>
        </span>
      </span>
    </button>
    <div class="sp-row">
      <button type="button" id="btnOpenRoutePanel" data-act="route">${iconHtml('route', 15)}<span data-role="route-text"></span></button>
      <button type="button" id="btnOpenPhonePanel" data-act="phone">${iconHtml('monitor', 15)}<span data-role="phone-text"></span></button>
      <button type="button" id="btnOpenMinigamePanel" data-act="minigame">${iconHtml('gamepad2', 15)}<span data-role="minigame-text"></span></button>
    </div>`;
    this.barAccountBtn = this.bar.querySelector('.sp-account')!;
    this.barTitleEl = this.bar.querySelector('.sp-account-title')!;
    this.barTotalLabelEl = this.bar.querySelector('[data-role="total-label"]')!;
    this.barTotalValEl = this.bar.querySelector('[data-role="total-val"]')!;
    this.barFilteredLabelEl = this.bar.querySelector('[data-role="filtered-label"]')!;
    this.barFilteredValEl = this.bar.querySelector('[data-role="filtered-val"]')!;
    this.barRouteBtn = this.bar.querySelector('button[data-act="route"]')!;
    this.barRouteTextEl = this.bar.querySelector('[data-role="route-text"]')!;
    this.barPhoneBtn = this.bar.querySelector('button[data-act="phone"]')!;
    this.barPhoneTextEl = this.bar.querySelector('[data-role="phone-text"]')!;
    this.barMinigameBtn = this.bar.querySelector('button[data-act="minigame"]')!;
    this.barMinigameTextEl = this.bar.querySelector('[data-role="minigame-text"]')!;
  }

  public syncConfig(cfg: AppConfig): void {
    this.minigamePanel?.syncConfig(cfg);
  }

  private updateBarDom() {
    this.ensureBarDom();
    const statsTitle = t('run.statsTitle');
    this.barAccountBtn.title = statsTitle;
    this.barAccountBtn.setAttribute('aria-label', statsTitle);
    this.barAccountBtn.classList.toggle('chosen', this.page === 'title');
    this.barTitleEl.textContent = statsTitle;
    this.barTotalLabelEl.textContent = t('run.total');
    this.barTotalValEl.textContent = `≈${this.totalLeft.toLocaleString()}`;
    this.barFilteredLabelEl.textContent = t('run.filtered');
    this.barFilteredValEl.textContent = `≈${this.totalFiltered.toLocaleString()}`;

    const r = this.route;
    this.barRouteBtn.classList.toggle('chosen', Boolean(r?.running || this.page === 'route'));
    this.barRouteTextEl.textContent = r ? `${t('run.route')} · ${r.remaining.length}` : t('run.route');

    this.barPhoneBtn.classList.toggle('chosen', Boolean(this.phone?.address || this.page === 'phone'));
    this.barPhoneTextEl.textContent = t('run.phone');

    this.barMinigameBtn.classList.toggle(
      'chosen',
      Boolean(this.minigamePanel?.isActive() || this.page === 'minigame'),
    );
    this.barMinigameTextEl.textContent = t('run.minigame');
  }

  private replayPanelEnter() {
    if (this.panelAnimTimer !== null) {
      window.clearTimeout(this.panelAnimTimer);
      this.panelAnimTimer = null;
    }
    this.panel.classList.remove('is-entering');
    void this.panel.offsetWidth;
    this.panel.classList.add('is-entering');
    this.panelAnimTimer = window.setTimeout(() => {
      this.panel.classList.remove('is-entering');
      this.panelAnimTimer = null;
    }, 240);
  }

  private replaySidebarPaneEnter() {
    const pane = this.sidebar.querySelector<HTMLElement>('.sidebar-scroll > .sidebar-pane');
    if (!pane) return;
    if (this.scrollAnimTimer !== null) {
      window.clearTimeout(this.scrollAnimTimer);
      this.scrollAnimTimer = null;
    }
    pane.classList.remove('is-entering');
    void pane.offsetWidth;
    pane.classList.add('is-entering');
    this.scrollAnimTimer = window.setTimeout(() => {
      pane.classList.remove('is-entering');
      this.scrollAnimTimer = null;
    }, 240);
  }

  private resolveCurrentDistrict(): string | null {
    const pack = this.pack;
    if (!pack) return null;
    const pose = this.map.getPlayerPose();
    if (!pose || !pose.matched) return null;
    let candidate: string | null = null;
    if (pose.targetKind === 'indoor' && pose.sceneId) {
      const sc = pack.indoor.scenes.find((s) => s.id === pose.sceneId);
      if (sc) {
        candidate = sc.region ?? sc.name.replace(/·下水道$/, '');
      }
    } else if (pose.latLng) {
      const [lat, lng] = pose.latLng;
      const reg = pack.regions.find((r) => pointInPolygon(lat, lng, r.points));
      if (reg) candidate = reg.name;
    }
    if (candidate && this.districtNames.includes(candidate)) {
      return candidate;
    }
    return null;
  }

  private applyDefaultPickDistrict(): boolean {
    if (this.userEditedDistricts && this.options.districts.length > 0) return false;
    const cur = this.resolveCurrentDistrict();
    if (!cur) return false;
    if (this.options.districts.length === 1 && this.options.districts[0] === cur) return false;
    this.options.districts = [cur];
    return true;
  }

  public onPlayerPose(): void {
    if (this.page !== 'route' || !this.editing || this.preview || this.scope !== 'pick') return;
    if (this.userEditedDistricts) return;
    if (this.applyDefaultPickDistrict() && this.districtsSelect) {
      this.districtsSelect.setValues(this.options.districts);
    }
  }

  private applyShareInfo(info: MobileShareInfo) {
    if (sameShareInfo(info, this.phone)) return;
    this.phone = info;
    this.address = info.address ?? (info.addresses.includes(this.address) ? this.address : info.addresses[0] ?? '');
    this.onShareChange?.(this.phone);
    this.updateBarDom();
    if (this.page === 'phone') this.draw(false);
  }

  public openPhone() {
    if (this.page !== 'phone') {
      this.open('phone');
    } else {
      void this.share('status');
    }
  }

  public async stopShare(): Promise<void> {
    await this.share('stop');
  }

  public dismissModal(): boolean {
    return this.alertModal.close();
  }

  public getActiveRoute(): RoutePlan | null {
    return this.route;
  }

  public setGuideDemoMode(mode: CollectionGuideDemoMode): void {
    if (mode === this.guideDemoMode) return;
    if (mode !== null && this.guideDemoMode === null) {
      this.guideSavedState = {
        page: this.page,
        editing: this.editing,
        scope: this.scope,
        mode: this.options.mode,
        preview: this.preview,
      };
    }
    this.guideDemoMode = mode;
    if (mode === null) {
      const saved = this.guideSavedState;
      this.guideSavedState = null;
      this.destroySelects();
      window.clearInterval(this.poll);
      this.poll = 0;
      if (saved) {
        this.options.mode = saved.mode;
        this.scope = saved.scope;
        this.editing = saved.editing;
        this.preview = saved.preview;
        this.page = saved.page;
      } else {
        this.page = '';
      }
      this.panel.hidden = !this.page;
      this.sidebar.classList.toggle('sp-open', Boolean(this.page));
      this.draw(false);
      return;
    }

    this.destroySelects();
    window.clearInterval(this.poll);
    this.poll = 0;
    this.error = '';
    this.busy = '';
    this.preview = null;

    if (mode === 'entry') {
      this.page = '';
      this.panel.hidden = true;
      this.sidebar.classList.remove('sp-open');
      this.updateBarDom();
      return;
    }

    if (mode === 'route-form') {
      this.page = 'route';
      this.editing = true;
      this.scope = 'current';
      this.options.mode = 'shortest';
      this.panel.hidden = false;
      this.sidebar.classList.add('sp-open');
      this.draw(false);
      return;
    }

    // 'phone-start' or 'phone-qr'
    this.page = 'phone';
    this.panel.hidden = false;
    this.sidebar.classList.add('sp-open');
    this.draw(false);
  }

  private destroySelects() {
    for (const sel of this.selects) sel.destroy();
    this.selects = [];
    this.districtsSelect = null;
  }

  private setRoute(route: RoutePlan | null) {
    const prevToken = this.route?.token;
    const prevRunning = Boolean(this.route?.running);
    this.route = route;
    // If another client (e.g. Phone Map) started or switched an active route while a local preview
    // was open, dismiss the stale preview so the live route displays immediately.
    if (
      route?.running &&
      this.preview &&
      (route.token !== prevToken || !prevRunning)
    ) {
      this.preview = null;
      this.editing = false;
      this.error = '';
    }
    if (route && !this.editing && !this.guideDemoMode) {
      this.options = { ...route.options };
      this.scope = route.options.current
        ? 'current'
        : route.options.districts.length > 0
          ? 'pick'
          : 'world';
    }
    if (!route?.running) this.moved = false;
    if (!route || this.offset >= route.remaining.length) this.offset = 0;
    this.onRouteChange?.(route);
    this.syncMapRoute();
    this.updateBarDom();
    if (this.page === 'route' && (!this.editing || Boolean(this.preview))) {
      this.draw(false);
    }
  }

  teleport() {
    if (!this.route?.running || this.moved) return;
    this.moved = true;
    this.notify(t('run.teleport'));
    if (this.page === 'route') this.draw(false);
  }

  update(pack: PackData | null, progress: ProgressSummary, collected: Set<string>, hidden: Set<string>,
    elevation: ElevationFilter, password: boolean, deferred: boolean, search: Set<string> | null) {
    this.bar.hidden = !pack;
    if (!pack) {
      this.close();
      this.pack = undefined;
      this.districtNames = [];
      this.map.setRoute(this.empty);
      return;
    }
    const loc = getResolvedLocale();
    const key = [elevation, password, deferred, ...hidden].join('|');
    const packChanged = this.pack !== pack;
    const progressRefChanged = progress !== this.lastProgress || collected !== this.lastCollected;
    const filterChanged = key !== this.lastFilter;
    const searchChanged = search !== this.lastSearchRef;
    const localeChanged = loc !== this.lastLocale;

    if (!packChanged && !progressRefChanged && !filterChanged && !searchChanged && !localeChanged) {
      return;
    }

    let collectedChanged = packChanged;
    let deferredOrElevChanged = packChanged;
    if (progressRefChanged || packChanged) {
      const colKey = `${progress.collectedIds.length}:${progress.collectedIds[0] ?? ''}:${progress.collectedIds[progress.collectedIds.length - 1] ?? ''}:${collected.size}`;
      const defKeys = Object.keys(progress.deferred);
      const elevKeys = Object.keys(progress.elevationOverrides);
      const deKey = `${defKeys.join(',')}|${elevKeys.map((k) => `${k}:${progress.elevationOverrides[k]}`).join(',')}`;
      if (
        !packChanged &&
        colKey === this.lastCollectedKey &&
        this.lastProgress &&
        this.lastProgress.collectedIds.length === progress.collectedIds.length &&
        this.lastProgress.collectedIds.every((id, idx) => id === progress.collectedIds[idx])
      ) {
        collectedChanged = false;
      } else {
        collectedChanged = true;
      }
      deferredOrElevChanged = packChanged || deKey !== this.lastDeferredElevKey;
      this.lastCollectedKey = colKey;
      this.lastDeferredElevKey = deKey;
      this.lastProgress = progress;
      this.lastCollected = collected;
    }
    const progressChanged = collectedChanged || deferredOrElevChanged;
    if (!packChanged && !progressChanged && !filterChanged && !searchChanged && !localeChanged) {
      return;
    }

    if (packChanged || progressChanged || filterChanged) {
      if (packChanged) {
        this.byId = new Map(pack.markers.map(m => [m.id, m]));
        this.districtNames = [
          ...new Set([
            ...pack.regions.map(reg => reg.name),
            ...pack.markers.filter(m => !m.indoor).map(m => m.resolvedRegion),
          ]),
        ];
        this.pack = pack;
      }
      if (this.page === 'route' && (this.preview || this.busy)) {
        const affectsVisibleFilter =
          filterChanged &&
          (this.preview
            ? this.preview.options.filter === 'visible'
            : this.options.filter === 'visible');
        if (packChanged || affectsVisibleFilter) {
          this.cancel();
          this.error = t('run.expired');
        } else if (this.preview && progressChanged) {
          const isDefOnly = this.preview.options.filter === 'deferred';
          const nextRem = this.preview.ids.filter((id) => {
            if (collected.has(id)) return false;
            const isDef = id in progress.deferred;
            return isDef === isDefOnly;
          });
          if (
            nextRem.length !== this.preview.remaining.length ||
            nextRem.some((id, idx) => id !== this.preview!.remaining[idx])
          ) {
            this.preview = {
              ...this.preview,
              remaining: nextRem,
              meters: nextRem.length === 0 ? 0 : this.preview.meters,
            };
          }
        }
      }
      this.lastFilter = key;
      if (this.onlyDeferred !== deferred) this.options.filter = deferred ? 'deferred' : 'visible';
      this.onlyDeferred = deferred;
    }
    this.lastSearchRef = search;
    this.lastLocale = loc;

    if (packChanged || collectedChanged) {
      this.left = pack.markers.filter(m => !collected.has(m.id));
      this.totalLeft = total(this.left);
    }
    if (packChanged || progressChanged || filterChanged || searchChanged) {
      this.filtered = this.left.filter(m => (!search || search.has(m.id)) && (deferred ? m.id in progress.deferred :
        (search || !hidden.has(m.itemId)) && (!password || m.passwords.length > 0)
        && (elevation === 'all' || matchesElevationFilter(resolveMarkerElevation(m, progress.elevationOverrides).level, elevation))));
      this.totalFiltered = total(this.filtered);
    }

    // Update map route & compact bar DOM in-place without tearing down open dropdowns in unrelated panels
    this.syncMapRoute();
    this.updateBarDom();

    if (!this.page) return;
    if (localeChanged || packChanged) {
      this.draw(false);
      return;
    }
    if (this.page === 'title') {
      this.draw(false);
    } else if (this.page === 'route' && (!this.editing || Boolean(this.preview) || Boolean(this.error))) {
      this.draw(false);
    }
  }

  close(): boolean {
    if (!this.page) return false;
    this.open('');
    return true;
  }

  private cancel() {
    this.request++;
    this.busy = '';
    this.error = '';
    this.preview = null;
  }

  private open(page: string) {
    const prevPage = this.page;
    this.destroySelects();
    this.minigamePanel?.unmount();
    this.cancel();
    window.clearInterval(this.poll);
    this.poll = 0;
    this.page = page;
    this.offset = 0;
    this.editing = !this.route;
    if (page === 'route' && this.editing && this.scope === 'pick') {
      this.applyDefaultPickDistrict();
    }
    this.panel.hidden = !page;
    this.sidebar.classList.toggle('sp-open', !!page);
    this.panel.scrollTop = 0;
    if (page === 'phone') {
      void this.share('status');
      // Primary updates arrive via `mobile-share-updated` push event; keep a light 15s fallback check.
      this.poll = window.setInterval(() => {
        if (this.phone?.address && !this.phone.paired && !this.busy) void this.share('status');
      }, 15000);
    }
    this.draw(false);
    if (page) {
      this.replayPanelEnter();
    } else if (prevPage) {
      this.replaySidebarPaneEnter();
    }
  }

  private click = (e: MouseEvent) => {
    const btn = (e.target as Element).closest<HTMLButtonElement>('button[data-act]');
    const a = btn?.dataset.act;
    if (!a) return;
    let animateBody = false;
    switch (a) {
      case 'title': case 'phone': case 'route': case 'minigame': this.open(this.page === a ? '' : a); return;
      case 'close': this.close(); return;
      case 'total': case 'filtered':
        if (this.filterView !== (a === 'filtered')) {
          this.filterView = a === 'filtered';
          animateBody = true;
        }
        break;
      case 'district': case 'type':
        if (this.grouped !== (a === 'district')) {
          this.grouped = a === 'district';
          animateBody = true;
        }
        break;
      case 'current': case 'world': case 'pick':
        this.scope = a;
        if (a === 'pick') {
          this.applyDefaultPickDistrict();
        }
        this.error = '';
        break;
      case 'share': case 'again': case 'stop': case 'retry':
        void this.share(a === 'stop' ? 'stop' : a === 'retry' ? 'status' : 'start'); return;
      case 'prev': case 'nextPage':
        this.offset = Math.max(0, this.offset + (a === 'prev' ? -30 : 30));
        this.panel.scrollTop = 0;
        animateBody = true;
        break;
      case 'new':
        this.editing = true;
        this.cancel();
        if (this.scope === 'pick') this.applyDefaultPickDistrict();
        animateBody = true;
        break;
      case 'back':
        this.cancel();
        this.editing = !this.route;
        if (this.editing && this.scope === 'pick') this.applyDefaultPickDistrict();
        animateBody = true;
        break;
      case 'locate': {
        const m = this.byId.get(btn!.dataset.id!);
        if (m) this.map.flyToMarker(m);
        return;
      }
      default: void this.run(a); return;
    }
    this.draw(animateBody);
  };

  private change = (e: Event) => {
    const el = e.target as HTMLInputElement;
    switch (el.name) {
      case 'limit':
        this.options.limit = Math.max(0, Math.min(this.pack!.markers.length, Math.trunc(Number(el.value) || 0)));
        el.value = String(this.options.limit);
        return;
      case 'exclude': this.options.excludePending = el.checked; return;
    }
    this.draw(false);
  };

  private async run(action: string) {
    if (this.busy) return;
    const limitInput = this.panel.querySelector<HTMLInputElement>('input[name="limit"]');
    if (limitInput && this.pack) {
      this.options.limit = Math.max(0, Math.min(this.pack.markers.length, Math.trunc(Number(limitInput.value) || 0)));
    }
    const options = { ...this.options, current: this.scope === 'current', districts: this.scope === 'pick' ? this.options.districts : [] };
    if (action === 'preview' && this.scope === 'pick' && !options.districts.length) {
      this.error = t('run.scope'); this.draw(false); return;
    }
    const request = ++this.request;
    this.busy = t('run.busy');
    this.error = '';
    this.draw(false);
    let animateBody = false;
    try {
      if (action === 'preview' || action === 'reorder') {
        const next = await invoke<RoutePlan>('preview_route', { options, reorder: action === 'reorder' });
        if (this.request !== request) return;
        this.offset = 0;
        this.preview = next;
        animateBody = true;
      } else {
        const route = await invoke<RoutePlan | null>('route_action', { action, token: this.preview?.token });
        if (this.request !== request) return;
        this.route = route;
        this.preview = null;
        this.moved = false;
        this.editing = !route;
        this.onRouteChange?.(route);
        animateBody = action === 'start' || action === 'end';
      }
    } catch (err) {
      if (this.request !== request) return;
      if (String(err) === 'waiting') {
        this.busy = '';
        this.draw(false);
        this.alertModal.show(t('run.noPoseMessage'), t('run.ok'));
        return;
      }
      this.error = t(err === 'empty' ? 'run.empty' : err === 'district' ? 'run.outside' : err === 'expired' ? 'run.expired' : 'run.error');
    }
    this.busy = '';
    this.draw(animateBody);
  }

  private async share(action: string) {
    if (this.busy && action !== 'stop') return;
    const request = ++this.request;
    const hadError = Boolean(this.error);
    if (action !== 'status') this.busy = '…';
    this.error = '';
    try {
      const info = await invoke<MobileShareInfo>('mobile_share', { action, address: this.address });
      if (request !== this.request) return;
      if (action === 'status' && !hadError && sameShareInfo(info, this.phone)) {
        this.busy = '';
        return;
      }
      this.phone = info;
      this.address = info.address ?? (info.addresses.includes(this.address) ? this.address : info.addresses[0] ?? '');
      this.onShareChange?.(this.phone);
    } catch {
      if (request !== this.request) return;
      this.error = t('run.error');
    }
    this.busy = '';
    this.draw(false);
  }

  private mountSelect(
    selector: string,
    title: string,
    options: Array<{ value: string; label: string }>,
    value: string,
    onSelect: (val: string) => void,
    disabled = false,
  ) {
    const el = this.panel.querySelector<HTMLElement>(selector);
    if (!el) return;
    const sel = new CustomSelect(el, {
      ariaLabel: title,
      title,
      portal: true,
      matchTriggerWidth: true,
      menuMinWidth: 0,
      onSelect,
    });
    sel.setOptions([{ options }], options.map(o => `${o.value}:${o.label}`).join('|'));
    sel.setValue(value);
    sel.setDisabled(disabled);
    this.selects.push(sel);
  }

  private syncMapRoute() {
    const ids = this.preview?.remaining ?? (this.route?.running ? this.route.remaining : this.empty);
    this.map.setRoute(ids, !!this.preview);
  }

  private draw(animateBody = false) {
    const pack = this.pack;
    if (!pack) return;
    const r = this.route;
    const preview = this.preview;
    this.syncMapRoute();
    this.updateBarDom();
    if (!this.page) return;
    this.destroySelects();
    const scroll = this.panel.scrollTop;
    const btn = (key: Parameters<typeof t>[0] & `run.${string}`, active = false, act: string = key.slice(4), disabled = false, cls = '', id = '') =>
      `<button type="button"${id ? ` id="${id}"` : ''} data-act="${act}" class="${[active ? 'chosen' : '', cls].filter(Boolean).join(' ')}"${disabled ? ' disabled' : ''}>${t(key)}</button>`;
    let body = '';
    let isRouteForm = false;
    if (this.page === 'title') {
      body = `<div class="sp-row">${btn('run.total',!this.filterView)}${btn('run.filtered',this.filterView)}</div>
        <div class="sp-row">${btn('run.type',!this.grouped)}${btn('run.district',this.grouped)}</div>
        ${breakdown(pack, this.filterView ? this.filtered : this.left, this.grouped)}`;
    } else if (this.page === 'phone') {
      const info = this.phone;
      const demoStart = this.guideDemoMode === 'phone-start';
      const demoQr = this.guideDemoMode === 'phone-qr';
      if (demoStart) {
        body = `<p>${t('run.pair')}</p><div class="sp-select" data-sp-select="address"></div>
          ${btn('run.share', true, 'share', false, 'sp-full', 'btnPhoneShare')}
          <p>${t('run.security')}</p><small>${t('run.network')}</small>`;
      } else if (demoQr) {
        const hasRealQr = Boolean(info?.address && !info.paired && info.qr && info.url);
        const qrSvg = hasRealQr ? info!.qr! : GUIDE_DEMO_QR_SVG;
        const qrUrl = hasRealQr ? info!.url! : `http://${this.address || '192.168.1.100'}:52410/#demo`;
        body = `<p>${t('run.pair')}</p><div class="sp-select" data-sp-select="address"></div>
          <img class="sp-qr" id="spPhoneQrImg" alt="QR" src="data:image/svg+xml,${encodeURIComponent(qrSvg)}"><small class="sp-url">${html(qrUrl)}</small>
          <div class="sp-row">${btn('run.again')}${btn('run.stop', true)}</div>
          <p>${t('run.security')}</p><small>${t('run.network')}</small>`;
      } else {
        body = `<p>${t('run.pair')}</p><div class="sp-select" data-sp-select="address"></div>
          ${info?.address ? (info.paired ? `<p class="sp-connected">${t('run.paired')}</p>` :
            `<img class="sp-qr" id="spPhoneQrImg" alt="QR" src="data:image/svg+xml,${encodeURIComponent(info.qr!)}"><small class="sp-url">${html(info.url!)}</small>`)
            + '<div class="sp-row">' + btn('run.again') + btn('run.stop',true) + '</div>' :
            this.address ? btn('run.share',true,'share',false,'sp-full','btnPhoneShare') : `<p>${t('run.noIp')}</p>${btn('run.retry',false,'retry',false,'sp-full')}`}
          <p>${t('run.security')}</p><small>${t('run.network')}</small>`;
      }
    } else if (preview || (r && !this.editing)) {
      const plan = (preview ?? r)!;
      const points = plan.remaining.flatMap(id => this.byId.get(id) ?? []);
      const amount = total(points);
      const pending = total(points.filter(m => m.crystal?.status === 'pending'));
      if (this.offset >= points.length) this.offset = 0;
      const loc = getResolvedLocale();
      const isBusy = Boolean(this.busy);
      const pageSize = 30;
      const totalPages = Math.max(1, Math.ceil(points.length / pageSize));
      const currentPage = Math.floor(this.offset / pageSize) + 1;
      const rangeEnd = Math.min(points.length, this.offset + pageSize);
      const distanceText = points.length === 0 ? '0 m' : `≈${plan.meters.toLocaleString()} m`;
      body = `<strong>${points.length ? t(`run.${plan.options.mode}`) : t('run.done')}${!preview && !plan.running && points.length ? ' · ' + t('run.paused') : ''}</strong>
        <div class="sp-balances">
          <div class="sp-balance-cell">
            <span class="sp-balance-label">${t('run.statStops')}</span>
            <strong class="sp-balance-val">${points.length.toLocaleString()}</strong>
          </div>
          <div class="sp-balance-cell">
            <span class="sp-balance-label">${t('run.statCrystals')}</span>
            <strong class="sp-balance-val is-gold">≈${amount.toLocaleString()}</strong>
          </div>
          <div class="sp-balance-cell">
            <span class="sp-balance-label">${t('run.statDistance')}</span>
            <strong class="sp-balance-val">${distanceText}</strong>
          </div>
        </div>
        ${pending ? '<small>'+t('run.pending')+' · '+pending+'</small>' : ''}
        ${plan.partial && preview ? '<small>'+t('run.partial')+'</small>' : ''}
        ${this.moved && !preview ? '<p>'+t('run.teleport')+'</p>' : ''}
        <div class="sp-row">${preview ? btn('run.back', false, 'back', isBusy)+btn(r?'run.replace':'run.start',true,'start', isBusy) :
          points.length ? btn(plan.running ? 'run.pause' : 'run.resume',true, plan.running ? 'pause' : 'resume', isBusy)+btn('run.reorder', false, 'reorder', isBusy) : ''}</div>
        ${preview ? '' : '<div class="sp-row">'+btn('run.new', false, 'new', isBusy)+btn('run.end', false, 'end', isBusy)+'</div>'}
        ${points.length > pageSize ? `<div class="sp-pager" role="navigation" aria-label="${t('run.route')}">
          <span class="sp-pager-range"><span class="sp-pager-cur">${this.offset + 1}–${rangeEnd}</span><span class="sp-pager-sep">/</span><span class="sp-pager-total">${points.length}</span></span>
          <div class="sp-pager-nav">
            <button type="button" class="sp-pager-btn" data-act="prev" aria-label="${t('run.prevPage')}" ${!this.offset ? 'disabled' : ''}>${iconHtml('chevronLeft', 15)}</button>
            <span class="sp-pager-page">${currentPage} / ${totalPages}</span>
            <button type="button" class="sp-pager-btn" data-act="nextPage" aria-label="${t('run.nextPage')}" ${rangeEnd >= points.length ? 'disabled' : ''}>${iconHtml('chevronRight', 15)}</button>
          </div>
        </div>` : ''}
        ${points.slice(this.offset, rangeEnd).map((m,i) => `<button type="button" class="sp-stop" data-act="locate" data-id="${html(m.id)}">
          <em>${this.offset+i+1}</em><span>${html(localizeMarkerName(m.title || m.name,m.itemId,m.resolvedRegion,loc,m.title))}<small>${html(m.id+' · '+localizeDistrict(m.resolvedRegion,loc))}</small></span>
          <b>${m.crystal?.value ?? '—'}</b></button>`).join('')}`;
    } else {
      isRouteForm = true;
      const opt = this.options;
      const isBusy = Boolean(this.busy);
      body = `<div class="sp-select" id="spRouteModeSelect" data-sp-select="mode"></div>
        ${opt.mode==='shortest'?'':`<label>${t('run.limit')}<input type="number" name="limit" min="0" value="${opt.limit}"></label>`}
        ${opt.mode !== 'shortest' && this.left.some(m => m.crystal?.status === 'pending') ? `
          <label><input type="checkbox" name="exclude" ${opt.excludePending?'checked':''}>${t('run.exclude')}</label>` : ''}
        <div class="sp-route-options-group" id="spRouteOptionsGroup">
          <div class="sp-row">${btn('run.current',this.scope==='current')}${btn('run.pick',this.scope==='pick')}${btn('run.world',this.scope==='world')}</div>
          ${this.scope==='pick'?`<div class="sp-select" data-sp-select="districts"></div>`:''}
          <div class="sp-select" data-sp-select="layer"></div>
          <div class="sp-select" data-sp-select="filter"></div>
        </div>
        <small>${t('run.info')}</small><div class="sp-row">${r && !this.guideDemoMode ? btn('run.back') : ''}${btn('run.preview',true,'preview',isBusy,'','btnRoutePreview')}</div>`;
    }
    if (this.page === 'minigame') {
      this.panel.innerHTML = `<header><strong>${t('minigame.title')}</strong>
        <button type="button" data-act="close" aria-label="${t('app.close')}">${iconHtml('x', 16)}</button></header>
        <div class="sp-panel-body${animateBody ? ' is-entering' : ''}" id="spMinigameHost"></div>`;
      const host = this.panel.querySelector<HTMLElement>('#spMinigameHost');
      const cfg = this.getConfig?.();
      if (host && cfg && this.minigamePanel) {
        this.minigamePanel.mount(host, cfg);
      }
      this.panel.scrollTop = scroll;
      return;
    }
    const headerKey = this.page === 'title' ? 'run.statsTitle' : this.page === 'phone' ? 'run.phone' : 'run.route';
    this.panel.innerHTML = `<header><strong>${t(headerKey)}</strong>
      <button type="button" data-act="close" aria-label="${t('app.close')}">${iconHtml('x',16)}</button></header>
      <div class="sp-panel-body${animateBody ? ' is-entering' : ''}">${this.error?'<p class="sp-error">'+html(this.error)+'</p>':''}${body}</div>`;

    if (this.page === 'phone') {
      const info = this.phone;
      const ips = info?.addresses?.length ? info.addresses : this.guideDemoMode ? [this.address || '192.168.1.100'] : [];
      const curIp = this.address || ips[0] || '';
      const locked = this.guideDemoMode === 'phone-qr' || (!this.guideDemoMode && Boolean(info?.address));
      this.mountSelect(
        '[data-sp-select="address"]',
        t('run.phone'),
        ips.map(ip => ({ value: ip, label: ip })),
        curIp,
        val => { this.address = val; },
        locked,
      );
    } else if (isRouteForm) {
      const opt = this.options;
      this.mountSelect(
        '[data-sp-select="mode"]',
        t('run.route'),
        (['shortest', 'value', 'efficiency'] as const).map(value => ({ value, label: t(`run.${value}`) })),
        opt.mode,
        val => { this.options.mode = val as RouteOptions['mode']; this.draw(false); },
      );
      if (this.scope === 'pick') {
        const distEl = this.panel.querySelector<HTMLElement>('[data-sp-select="districts"]');
        if (distEl) {
          const loc = getResolvedLocale();
          const sep = loc === 'en-US' ? ', ' : '、';
          const distOpts = this.districtNames.map(d => ({
            value: d,
            label: localizeDistrict(d, loc),
          }));
          const sel = new CustomSelect(distEl, {
            ariaLabel: t('run.pick'),
            title: t('run.pick'),
            placeholder: t('run.pickPlaceholder'),
            multiple: true,
            portal: true,
            matchTriggerWidth: true,
            menuMinWidth: 0,
            multiToolbar: {
              selectAllLabel: t('run.pickSelectAll'),
              clearLabel: t('run.pickClear'),
              countLabel: (selected, totalCount) => t('run.pickCount', { selected, total: totalCount }),
            },
            formatMultiLabel: (selected) => {
              if (selected.length <= 2) {
                return selected.map(o => o.label).join(sep);
              }
              return t('run.pickSummaryMany', { first: selected[0].label, count: selected.length });
            },
            onSelectValues: (vals) => {
              this.userEditedDistricts = true;
              this.options.districts = vals;
              if (vals.length > 0 && this.error === t('run.scope')) {
                this.error = '';
                this.panel.querySelector('.sp-error')?.remove();
              }
            },
          });
          sel.setOptions([{ layout: 'grid-2', options: distOpts }], `${loc}:${distOpts.map(o => o.value).join('|')}`);
          sel.setValues(opt.districts);
          this.selects.push(sel);
          this.districtsSelect = sel;
        }
      }
      this.mountSelect(
        '[data-sp-select="layer"]',
        t('run.route'),
        (['both', 'surface', 'indoor'] as const).map(value => ({ value, label: t(`run.${value}`) })),
        opt.layer,
        val => { this.options.layer = val as RouteOptions['layer']; },
      );
      this.mountSelect(
        '[data-sp-select="filter"]',
        t('run.route'),
        (['visible', 'all', 'deferred'] as const).map(value => ({ value, label: t(`run.${value}`) })),
        opt.filter,
        val => { this.options.filter = val as RouteOptions['filter']; },
      );
    }
    this.panel.scrollTop = scroll;
  }
}
