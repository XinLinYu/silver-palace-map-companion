import 'leaflet/dist/leaflet.css';
import './styles.css';
import './collection.css';
import './mobile.css';
import { MapCanvas } from './MapCanvas';
import { AlertModal } from './components/AlertModal';
import { CustomSelect, type CustomSelectGroup } from './components/CustomSelect';
import { DetailPopover } from './components/DetailPopover';
import { html, total, breakdown } from './crystals';
import {
  getResolvedLocale,
  loadLocalePreference,
  localizeCategory,
  localizeDeferredReason,
  localizeDistrict,
  localizeFloor,
  localizeItem,
  localizeMarkerName,
  t,
} from './i18n';
import { iconHtml } from './icons';
import {
  CATEGORY_DISPLAY_ORDER,
  CATEGORY_ICON_NAMES,
  renderNativeMedallionHtml,
  setPackAssetRevision,
} from './markerVisuals';
import { getElevationShortLabel, resolveMarkerElevation } from './elevation';
import {
  buildMarkerSearchIndex,
  queryMarkerSearchIndex,
  type MarkerSearchIndexEntry,
} from './searchMatch';
import type {
  ActiveMapView,
  ElevationLevel,
  GameCategoryId,
  MarkerRecord,
  NavigationStatePayload,
  PackData,
  PlayerPosePayload,
  ProgressSummary,
  RouteOptions,
  RoutePlan,
} from './types';

interface LiveUpdate {
  generation?: number;
  pose?: Pick<PlayerPosePayload, 'targetKind' | 'sceneId' | 'floorId' | 'latLng' | 'headingDeg'> | null;
  collected?: string[];
  collectedAdd?: string[];
  collectedRemove?: string[];
  elevations?: ProgressSummary['elevationOverrides'];
  deferred?: Record<string, string> | string[];
  deferredSet?: Record<string, string>;
  deferredRemove?: string[];
  notes?: Record<string, string>;
  notesSet?: Record<string, string>;
  notesRemove?: string[];
  route?: RoutePlan | null;
  navigation?: NavigationStatePayload;
  theme?: string;
  accent?: string;
  locale?: string;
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

const status = document.querySelector<HTMLElement>('#phoneStatus')!;
const bar = document.querySelector<HTMLElement>('#phoneBar')!;
const tools = document.querySelector<HTMLElement>('#phoneTools')!;
const sheet = document.querySelector<HTMLElement>('.phone-sheet')!;
const detailSheet = document.querySelector<HTMLElement>('#phoneDetailSheet')!;
const toastEl = document.querySelector<HTMLElement>('#phoneToast')!;
const lightboxEl = document.querySelector<HTMLElement>('#phoneLightbox')!;
const alertModal = new AlertModal(document.body);

let stream: EventSource | undefined;
let map: MapCanvas;
let pack: PackData;
let generation = 0;
let lookup = new Map<string, MarkerRecord>();
let itemLabelById = new Map<string, string>();
let itemTotalById = new Map<string, number>();
let orderedCategories: PackData['categories'] = [];
let districtNames: string[] = [];
let searchIndex: MarkerSearchIndexEntry[] = [];
let searchMatches: MarkerRecord[] = [];
let collected = new Set<string>();
let remainingCrystalTotal = 0;
let deferred: Record<string, string> = {};
let notes: Record<string, string> = {};
let elevations: ProgressSummary['elevationOverrides'] = {};
let hidden = new Set<string>();
let hideCollected = true;
let selected: MarkerRecord | null = null;
let siblings: MarkerRecord[] = [];
let route: RoutePlan | null = null;
let routePreview: RoutePlan | null = null;
let routeEditing = false;
let routeScope: 'current' | 'pick' | 'world' = 'current';
let routeUserEditedDistricts = false;
let routeOptions: RouteOptions = {
  mode: 'shortest',
  current: true,
  districts: [],
  layer: 'both',
  filter: 'visible',
  limit: 20,
  excludePending: false,
};
let routeOffset = 0;
let routeBusy = '';
let routeError = '';
let routeRequestSeq = 0;
let nav: NavigationStatePayload | null = null;
let page = '';
let search = '';
let querySet: Set<string> | null = null;
let filtered = false;
let grouped = false;
let connected = false;
let activePose = false;
let views: ActiveMapView[] = [];
let booting = false;
let viewSelect: CustomSelect | null = null;
let sheetSelects: CustomSelect[] = [];
let routeDistrictsSelect: CustomSelect | null = null;
let lastToolsKey = '';
let searchTimer: number | null = null;
let reconnectTimer: number | null = null;
let sheetAnimTimer: number | null = null;
let toastTimer: number | null = null;
let lightboxCloseTimer: number | null = null;
const expandedCategories = new Set<string>(['chest']);

function title(m: MarkerRecord) {
  return html(localizeMarkerName(m.title || m.name, m.itemId, m.resolvedRegion, getResolvedLocale(), m.title));
}

function showPhoneToast(msg: string, undoAction?: () => Promise<void>) {
  if (toastTimer !== null) {
    window.clearTimeout(toastTimer);
    toastTimer = null;
  }
  toastEl.hidden = false;
  toastEl.classList.remove('is-open');
  void toastEl.offsetWidth;
  toastEl.innerHTML = undoAction
    ? `<span class="phone-toast-text">${html(msg)}</span><button type="button" class="tb-btn primary phone-toast-undo" id="btnPhoneUndo">${html(t('map.undoBtn'))}</button>`
    : `<span class="phone-toast-text">${html(msg)}</span>`;
  toastEl.classList.add('is-open');
  if (undoAction) {
    toastEl.querySelector('#btnPhoneUndo')?.addEventListener('click', () => {
      hidePhoneToast();
      void undoAction();
    });
  }
  toastTimer = window.setTimeout(() => {
    hidePhoneToast();
  }, undoAction ? 4800 : 2600);
}

function hidePhoneToast() {
  if (toastTimer !== null) {
    window.clearTimeout(toastTimer);
    toastTimer = null;
  }
  toastEl.classList.remove('is-open');
  toastEl.hidden = true;
  toastEl.innerHTML = '';
}

function openPhoneLightbox(imgUrl: string) {
  if (lightboxCloseTimer !== null) {
    window.clearTimeout(lightboxCloseTimer);
    lightboxCloseTimer = null;
  }
  lightboxEl.innerHTML = `<img src="${html(imgUrl)}" alt="${html(t('toast.lightboxAlt'))}" />`;
  lightboxEl.classList.remove('is-closing', 'is-open');
  lightboxEl.hidden = false;
  void lightboxEl.offsetWidth;
  lightboxEl.classList.add('is-open');
}

function closePhoneLightbox() {
  if (lightboxEl.hidden) return;
  if (lightboxCloseTimer !== null) {
    window.clearTimeout(lightboxCloseTimer);
    lightboxCloseTimer = null;
  }
  lightboxEl.classList.remove('is-open');
  lightboxEl.classList.add('is-closing');
  lightboxCloseTimer = window.setTimeout(() => {
    lightboxEl.classList.remove('is-closing');
    lightboxEl.hidden = true;
    lightboxEl.innerHTML = '';
    lightboxCloseTimer = null;
  }, 160);
}

lightboxEl.addEventListener('click', closePhoneLightbox);

async function postApi<T = { ok: boolean }>(path: string, body: unknown): Promise<T> {
  const res = await fetch(path, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(body),
  });
  if (res.status === 401 || res.status === 403) {
    status.textContent = t('run.invalid');
    throw new Error('unauthorized');
  }
  const data = await res.json().catch(() => ({}));
  if (!res.ok) {
    throw new Error((data && typeof data.error === 'string' && data.error) || 'error');
  }
  return data as T;
}

function destroySheetSelects() {
  for (const s of sheetSelects) s.destroy();
  sheetSelects = [];
  routeDistrictsSelect = null;
}

function recomputeRemainingCrystals() {
  if (!pack) {
    remainingCrystalTotal = 0;
    return;
  }
  let sum = 0;
  for (let i = 0; i < pack.markers.length; i++) {
    const m = pack.markers[i];
    if (!collected.has(m.id)) {
      sum += m.crystal?.value ?? 0;
    }
  }
  remainingCrystalTotal = sum;
}

function resolveCurrentDistrict(): string | null {
  if (!pack || !map) return null;
  const pose = map.getPlayerPose();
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
  if (candidate && districtNames.includes(candidate)) {
    return candidate;
  }
  return null;
}

function applyDefaultPickDistrict(): boolean {
  if (routeUserEditedDistricts && routeOptions.districts.length > 0) return false;
  const cur = resolveCurrentDistrict();
  if (!cur) return false;
  if (routeOptions.districts.length === 1 && routeOptions.districts[0] === cur) return false;
  routeOptions.districts = [cur];
  return true;
}

function syncRoutePreviewWithProgress() {
  if (!routePreview) return false;
  const isDefOnly = routePreview.options.filter === 'deferred';
  const nextRem = routePreview.ids.filter((id) => {
    if (collected.has(id)) return false;
    const isDef = id in deferred;
    return isDef === isDefOnly;
  });
  const changed =
    nextRem.length !== routePreview.remaining.length ||
    nextRem.some((id, idx) => id !== routePreview!.remaining[idx]);
  if (changed) {
    routePreview = {
      ...routePreview,
      remaining: nextRem,
      meters: nextRem.length === 0 ? 0 : routePreview.meters,
    };
  }
  return changed;
}

function syncMapRoute() {
  if (!map) return;
  const ids = routePreview?.remaining ?? (route?.running ? route.remaining : []);
  map.setRoute(ids, Boolean(routePreview));
}

function renderDetailSheet(instant = false) {
  const sel = selected;
  const selId = sel?.id ?? null;
  detailPopover.render({
    marker: sel,
    siblings,
    collectedSet: collected,
    elevationOverrides: elevations,
    isPinned: Boolean(nav?.active && selId && nav.markerId === selId),
    isDeferred: Boolean(selId && selId in deferred),
    deferredReason: selId ? (deferred[selId] ?? '') : '',
    customNote: selId ? notes[selId] : undefined,
    itemLabel: sel ? itemLabelById.get(sel.itemId) : undefined,
    instant,
  });
}

function closeDetailSheet(instant = false) {
  const prev = selected;
  selected = null;
  siblings = [];
  if (prev && hideCollected && collected.has(prev.id)) {
    updateMap(false);
  } else if (map) {
    map.setSelectedIdOnly(null);
  }
  renderDetailSheet(instant);
}

async function toggleMarkerCollected(marker: MarkerRecord, allowUndo: boolean) {
  const nextState = !collected.has(marker.id);
  const prevReason = deferred[marker.id];
  try {
    await postApi('/api/marker/collected', {
      id: marker.id,
      collected: nextState,
      restoreDeferredReason: null,
    });
    // Optimistic local update for zero-latency feel (SSE will reconcile cleanly)
    if (nextState) {
      if (!collected.has(marker.id)) {
        collected.add(marker.id);
        remainingCrystalTotal = Math.max(0, remainingCrystalTotal - (marker.crystal?.value ?? 0));
      }
      delete deferred[marker.id];
    } else if (collected.delete(marker.id)) {
      remainingCrystalTotal += marker.crystal?.value ?? 0;
    }
    syncRoutePreviewWithProgress();

    if (nextState && hideCollected && selected?.id === marker.id) {
      if (siblings.length <= 1) {
        selected = null;
        siblings = [];
      } else {
        const nextUncol = siblings.find((s) => !collected.has(s.id));
        if (nextUncol) {
          selected = nextUncol;
        } else {
          selected = null;
          siblings = [];
        }
      }
    }

    syncMapRoute();
    updateMap(true);
    renderDetailSheet();
    renderTools();

    if (allowUndo) {
      const displayName = localizeMarkerName(
        marker.name,
        marker.itemId,
        marker.resolvedRegion,
        getResolvedLocale(),
        marker.title,
      );
      showPhoneToast(
        nextState
          ? t('toast.markedCollected', { name: displayName })
          : t('toast.markedUncollected', { name: displayName }),
        async () => {
          try {
            await postApi('/api/marker/collected', {
              id: marker.id,
              collected: !nextState,
              restoreDeferredReason: nextState && prevReason !== undefined ? prevReason : null,
            });
          } catch (undoErr) {
            if (String(undoErr) !== 'Error: unauthorized') {
              showPhoneToast(t('run.error'));
            }
          }
        },
      );
    }
  } catch (err) {
    if (String(err) !== 'Error: unauthorized') {
      showPhoneToast(t('run.error'));
    }
  }
}

async function setMarkerDeferred(markerId: string, isDef: boolean, reason: string) {
  try {
    await postApi('/api/marker/deferred', {
      id: markerId,
      deferred: isDef,
      reason: isDef ? reason : null,
    });
    if (isDef) {
      deferred[markerId] = reason;
      if (collected.delete(markerId)) {
        remainingCrystalTotal += lookup.get(markerId)?.crystal?.value ?? 0;
      }
    } else {
      delete deferred[markerId];
    }
    if (syncRoutePreviewWithProgress()) {
      syncMapRoute();
    }
    updateMap(true);
    renderDetailSheet();
    renderTools();
    if (isDef) {
      const locReason = reason ? ` (${localizeDeferredReason(reason, getResolvedLocale())})` : '';
      showPhoneToast(t('toast.deferredSet', { reason: locReason }));
    } else {
      showPhoneToast(t('toast.deferredCleared'));
    }
  } catch {
    showPhoneToast(t('run.error'));
  }
}

async function saveMarkerNote(markerId: string, note: string) {
  try {
    await postApi('/api/marker/note', { id: markerId, note });
    if (note.trim()) notes[markerId] = note;
    else delete notes[markerId];
    updateMap(false);
    renderDetailSheet();
    showPhoneToast(note.trim() ? t('toast.noteSaved') : t('toast.noteCleared'));
  } catch {
    showPhoneToast(t('run.error'));
  }
}

async function saveMarkerElevation(markerId: string, level: ElevationLevel | null) {
  try {
    await postApi('/api/marker/elevation', { id: markerId, level });
    if (level) elevations[markerId] = level;
    else delete elevations[markerId];
    updateMap(true);
    renderDetailSheet();
    if (level) {
      const lbl = level === 'unknown' ? `${getElevationShortLabel(level)} (?)` : getElevationShortLabel(level);
      showPhoneToast(t('toast.elevSaved', { label: lbl }));
    } else {
      showPhoneToast(t('toast.elevReset'));
    }
  } catch {
    showPhoneToast(t('run.error'));
  }
}

async function pinNavigation(marker: MarkerRecord) {
  try {
    const nextNav = await postApi<NavigationStatePayload>('/api/navigation/pin', {
      markerId: marker.id,
    });
    nav = nextNav;
    map.setNavigationState(nav);
    renderDetailSheet();
    renderTools();
    const displayName = localizeMarkerName(
      marker.name,
      marker.itemId,
      marker.resolvedRegion,
      getResolvedLocale(),
      marker.title,
    );
    showPhoneToast(t('toast.navStarted', { name: displayName }));
  } catch {
    showPhoneToast(t('run.error'));
  }
}

async function clearNavigation() {
  try {
    const nextNav = await postApi<NavigationStatePayload>('/api/navigation/clear', {});
    nav = nextNav;
    map.setNavigationState(nav);
    renderDetailSheet();
    renderTools();
    showPhoneToast(t('toast.navCanceled'));
  } catch {
    showPhoneToast(t('run.error'));
  }
}

async function skipNavigation() {
  try {
    const nextNav = await postApi<NavigationStatePayload>('/api/navigation/skip', {});
    nav = nextNav;
    map.setNavigationState(nav);
    renderDetailSheet();
    renderTools();
    if (nav.active && nav.markerId) {
      const m = lookup.get(nav.markerId);
      if (m) map.flyToMarker(m);
      const displayName = localizeMarkerName(
        nav.name ?? nav.markerId,
        nav.itemId ?? '',
        nav.region ?? '',
        getResolvedLocale(),
        m?.title,
      );
      showPhoneToast(t('toast.navSwitched', { name: displayName }));
    } else {
      showPhoneToast(t('toast.navNoMore'));
    }
  } catch {
    showPhoneToast(t('run.error'));
  }
}

const detailPopover = new DetailPopover(detailSheet, {
  onClose: () => closeDetailSheet(),
  onSelectSibling: (marker) => {
    selected = marker;
    map.setSelectedIdOnly(marker.id);
    renderDetailSheet();
  },
  onToggleCollected: (marker) => {
    void toggleMarkerCollected(marker, true);
  },
  onPinNavigation: (marker) => {
    void pinNavigation(marker);
  },
  onClearNavigation: () => {
    void clearNavigation();
  },
  onSetDeferred: (markerId, isDef, reason) => {
    void setMarkerDeferred(markerId, isDef, reason);
  },
  onSaveNote: (markerId, note) => {
    void saveMarkerNote(markerId, note);
  },
  onSetElevation: (markerId, level) => {
    void saveMarkerElevation(markerId, level);
  },
  onOpenLightbox: (imgUrl) => {
    openPhoneLightbox(imgUrl);
  },
  onCopyFeedback: (msg) => {
    showPhoneToast(msg);
  },
});

function replaySheetEnter() {
  if (sheetAnimTimer !== null) {
    window.clearTimeout(sheetAnimTimer);
    sheetAnimTimer = null;
  }
  sheet.classList.remove('is-entering');
  void sheet.offsetWidth;
  sheet.classList.add('is-entering');
  sheetAnimTimer = window.setTimeout(() => {
    sheet.classList.remove('is-entering');
    sheetAnimTimer = null;
  }, 240);
}

function computeItemCollectedCounts(): Map<string, number> {
  const itemCollected = new Map<string, number>();
  for (const id of collected) {
    const m = lookup.get(id);
    if (m) {
      itemCollected.set(m.itemId, (itemCollected.get(m.itemId) ?? 0) + 1);
    }
  }
  return itemCollected;
}

function renderMobileFilterContent(): string {
  const loc = getResolvedLocale();
  const itemTotal = itemTotalById;
  const itemCollected = computeItemCollectedCounts();

  const groupsHtml = orderedCategories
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
        if (!hidden.has(id)) visibleCount += 1;
      }

      const allHidden = visibleCount === 0;
      const isExpanded = expandedCategories.has(cat.id);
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
          const isHidden = hidden.has(it.id);
          const isComplete = tot > 0 && done >= tot;
          const itemName = localizeItem(it.id, it.name, loc);
          return `
            <button type="button" class="item-chip ${isHidden ? 'hidden-item' : ''} ${isComplete ? 'is-complete' : ''}" data-item-toggle="${html(it.id)}" title="${html(t('sidebar.itemCollectedTip', { name: itemName, done, total: tot }))}">
              ${renderNativeMedallionHtml(it.id, 30, false)}
              <span class="item-chip-body">
                <span class="item-chip-name">${html(itemName)}</span>
                <span class="item-chip-num">${done} / ${tot}</span>
              </span>
            </button>
          `;
        })
        .join('');

      return `
        <div class="group-block ${isExpanded ? 'is-expanded' : ''} ${allHidden ? 'is-muted' : ''}" data-group-id="${html(cat.id)}">
          <div class="group-header" data-cat-accordion="${html(cat.id)}" role="button" aria-expanded="${isExpanded ? 'true' : 'false'}">
            <span class="group-chevron">${iconHtml('chevronRight', 15)}</span>
            <span class="cat-icon-badge is-${html(cat.id)}" aria-hidden="true">${iconHtml(catIconName, 15)}</span>
            <div class="group-title">
              <div class="group-name">${html(catName)}</div>
              <div class="group-sub">${html(catSubText)}</div>
            </div>
            <span class="group-count">${gDone}/${gTotal}</span>
            <button type="button" class="group-eye ${allHidden ? 'off' : ''}" data-group-eye="1" data-group-ids="${html(ids.join(','))}" data-show-all="${allHidden ? '1' : '0'}" title="${html(allHidden ? t('sidebar.groupShowAllTip', { name: catName }) : t('sidebar.groupHideAllTip', { name: catName }))}">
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
    <label class="dp-toggle-row phone-hide-toggle">
      <span>${html(t('run.hide'))}</span>
      <input type="checkbox" class="sp-switch" id="hide" ${hideCollected ? 'checked' : ''} />
    </label>
    <div class="sp-row">
      <button type="button" data-action="all">${html(t('run.selectAll'))}</button>
      <button type="button" data-action="none">${html(t('run.selectNone'))}</button>
    </div>
    <div class="phone-filter-groups">${groupsHtml}</div>
  `;
}

function patchMobileFilterInPlace(): boolean {
  if (page !== 'filter') return false;
  const groupsRoot = sheet.querySelector<HTMLElement>('.phone-filter-groups');
  if (!groupsRoot) return false;
  const hideInput = sheet.querySelector<HTMLInputElement>('#hide');
  if (hideInput) hideInput.checked = hideCollected;

  const loc = getResolvedLocale();
  const itemTotal = itemTotalById;
  const itemCollected = computeItemCollectedCounts();

  const escAttr = (val: string) =>
    typeof CSS !== 'undefined' && typeof CSS.escape === 'function'
      ? CSS.escape(val)
      : val.replace(/["\\]/g, '\\$&');
  for (const cat of pack.categories) {
    const block = groupsRoot.querySelector<HTMLElement>(`[data-group-id="${escAttr(cat.id)}"]`);
    if (!block) continue;
    const activeItems = cat.items.filter((it) => (itemTotal.get(it.id) ?? 0) > 0);
    let gTotal = 0;
    let gDone = 0;
    let visibleCount = 0;
    for (const it of activeItems) {
      const tot = itemTotal.get(it.id) ?? 0;
      const done = itemCollected.get(it.id) ?? 0;
      gTotal += tot;
      gDone += done;
      const isHidden = hidden.has(it.id);
      if (!isHidden) visibleCount += 1;
      const chip = block.querySelector<HTMLButtonElement>(`[data-item-toggle="${escAttr(it.id)}"]`);
      if (chip) {
        chip.classList.toggle('hidden-item', isHidden);
        chip.classList.toggle('is-complete', tot > 0 && done >= tot);
        const numEl = chip.querySelector<HTMLElement>('.item-chip-num');
        const nextNum = `${done} / ${tot}`;
        if (numEl && numEl.textContent !== nextNum) numEl.textContent = nextNum;
      }
    }
    const allHidden = visibleCount === 0;
    block.classList.toggle('is-muted', allHidden);
    const subEl = block.querySelector<HTMLElement>('.group-sub');
    if (subEl) {
      subEl.textContent =
        cat.id === 'gather'
          ? t('sidebar.catGatherSub')
          : visibleCount === activeItems.length
            ? t('sidebar.catShowAll', { count: activeItems.length })
            : visibleCount === 0
              ? t('sidebar.catHidden', { count: activeItems.length })
              : t('sidebar.catPartial', { count: activeItems.length, visible: visibleCount });
    }
    const cntEl = block.querySelector<HTMLElement>('.group-count');
    if (cntEl) cntEl.textContent = `${gDone}/${gTotal}`;
    const eyeBtn = block.querySelector<HTMLButtonElement>('[data-group-eye]');
    if (eyeBtn) {
      const wasAllHidden = eyeBtn.dataset.showAll === '1';
      if (wasAllHidden !== allHidden) {
        const catName = localizeCategory(cat.id, cat.name, loc);
        eyeBtn.classList.toggle('off', allHidden);
        eyeBtn.dataset.showAll = allHidden ? '1' : '0';
        eyeBtn.title = allHidden
          ? t('sidebar.groupShowAllTip', { name: catName })
          : t('sidebar.groupHideAllTip', { name: catName });
        eyeBtn.innerHTML = iconHtml(allHidden ? 'eyeOff' : 'eye', 16);
      }
    }
  }
  return true;
}

function renderMobileRouteContent(): { html: string; isForm: boolean } {
  const btn = (
    key: Parameters<typeof t>[0] & `run.${string}`,
    active = false,
    act: string = key.slice(4),
    disabled = false,
  ) =>
    `<button type="button" data-route-act="${act}" class="${active ? 'chosen' : ''}"${disabled ? ' disabled' : ''}>${html(t(key))}</button>`;

  const errHtml = routeError ? `<p class="sp-error">${html(routeError)}</p>` : '';
  const isBusy = Boolean(routeBusy);
  const loc = getResolvedLocale();

  if (routePreview || (route && !routeEditing)) {
    const plan = (routePreview ?? route)!;
    const points = plan.remaining.flatMap((id) => lookup.get(id) ?? []);
    const amount = total(points);
    const pending = total(points.filter((m) => m.crystal?.status === 'pending'));
    if (routeOffset >= points.length) routeOffset = 0;
    const pageSize = 30;
    const totalPages = Math.max(1, Math.ceil(points.length / pageSize));
    const currentPage = Math.floor(routeOffset / pageSize) + 1;
    const rangeEnd = Math.min(points.length, routeOffset + pageSize);
    const distanceText = points.length === 0 ? '0 m' : `≈${plan.meters.toLocaleString()} m`;

    const body = `
      ${errHtml}
      <strong>${html(points.length ? t(`run.${plan.options.mode}`) : t('run.done'))}${!routePreview && !plan.running && points.length ? ' · ' + html(t('run.paused')) : ''}</strong>
      <div class="sp-balances">
        <div class="sp-balance-cell">
          <span class="sp-balance-label">${html(t('run.statStops'))}</span>
          <strong class="sp-balance-val">${points.length.toLocaleString()}</strong>
        </div>
        <div class="sp-balance-cell">
          <span class="sp-balance-label">${html(t('run.statCrystals'))}</span>
          <strong class="sp-balance-val is-gold">≈${amount.toLocaleString()}</strong>
        </div>
        <div class="sp-balance-cell">
          <span class="sp-balance-label">${html(t('run.statDistance'))}</span>
          <strong class="sp-balance-val">${distanceText}</strong>
        </div>
      </div>
      ${pending ? `<small>${html(t('run.pending'))} · ${pending}</small>` : ''}
      ${plan.partial && routePreview ? `<small>${html(t('run.partial'))}</small>` : ''}
      <div class="sp-row">${
        routePreview
          ? btn('run.back', false, 'back', isBusy) + btn(route ? 'run.replace' : 'run.start', true, 'start', isBusy)
          : points.length
            ? btn(plan.running ? 'run.pause' : 'run.resume', true, plan.running ? 'pause' : 'resume', isBusy) +
              btn('run.reorder', false, 'reorder', isBusy)
            : ''
      }</div>
      ${routePreview ? '' : `<div class="sp-row">${btn('run.new', false, 'new', isBusy)}${btn('run.end', false, 'end', isBusy)}</div>`}
      ${
        points.length > pageSize
          ? `<div class="sp-pager" role="navigation" aria-label="${html(t('run.route'))}">
               <span class="sp-pager-range"><span class="sp-pager-cur">${routeOffset + 1}–${rangeEnd}</span><span class="sp-pager-sep">/</span><span class="sp-pager-total">${points.length}</span></span>
               <div class="sp-pager-nav">
                 <button type="button" class="sp-pager-btn" data-route-act="prev" aria-label="${html(t('run.prevPage'))}" ${!routeOffset ? 'disabled' : ''}>${iconHtml('chevronLeft', 15)}</button>
                 <span class="sp-pager-page">${currentPage} / ${totalPages}</span>
                 <button type="button" class="sp-pager-btn" data-route-act="nextPage" aria-label="${html(t('run.nextPage'))}" ${rangeEnd >= points.length ? 'disabled' : ''}>${iconHtml('chevronRight', 15)}</button>
               </div>
             </div>`
          : ''
      }
      <div class="phone-route-stops">
        ${points
          .slice(routeOffset, rangeEnd)
          .map(
            (m, i) => `<button type="button" class="sp-stop" data-jump="${html(m.id)}">
              <em>${routeOffset + i + 1}</em>
              <span>${html(localizeMarkerName(m.title || m.name, m.itemId, m.resolvedRegion, loc, m.title))}<small>${html(m.id + ' · ' + localizeDistrict(m.resolvedRegion, loc))}</small></span>
              <b>${m.crystal?.value ?? '—'}</b>
            </button>`,
          )
          .join('')}
      </div>
    `;
    return { html: body, isForm: false };
  }

  const hasPendingLeft =
    routeOptions.mode !== 'shortest' &&
    pack.markers.some((m) => !collected.has(m.id) && m.crystal?.status === 'pending');
  const body = `
    ${errHtml}
    <div class="sp-select" data-sp-select="mode"></div>
    ${routeOptions.mode === 'shortest' ? '' : `<label class="phone-route-limit">${html(t('run.limit'))}<input type="number" name="limit" min="0" value="${routeOptions.limit}"></label>`}
    ${
      hasPendingLeft
        ? `<label class="phone-route-check"><input type="checkbox" name="exclude" ${routeOptions.excludePending ? 'checked' : ''}>${html(t('run.exclude'))}</label>`
        : ''
    }
    <div class="sp-row">${btn('run.current', routeScope === 'current')}${btn('run.pick', routeScope === 'pick')}${btn('run.world', routeScope === 'world')}</div>
    ${routeScope === 'pick' ? '<div class="sp-select" data-sp-select="districts"></div>' : ''}
    <div class="sp-select" data-sp-select="layer"></div>
    <div class="sp-select" data-sp-select="filter"></div>
    <small>${html(t('run.info'))}</small>
    <div class="sp-row">${route ? btn('run.back') : ''}${btn('run.preview', true, 'preview', isBusy)}</div>
  `;
  return { html: body, isForm: true };
}

function mountMobileRouteSelects() {
  const mountOne = (
    selector: string,
    label: string,
    opts: Array<{ value: string; label: string }>,
    value: string,
    onSelect: (val: string) => void,
  ) => {
    const el = sheet.querySelector<HTMLElement>(selector);
    if (!el) return;
    const sel = new CustomSelect(el, {
      ariaLabel: label,
      title: label,
      portal: true,
      matchTriggerWidth: true,
      menuMinWidth: 0,
      onSelect,
    });
    sel.setOptions([{ options: opts }], opts.map((o) => `${o.value}:${o.label}`).join('|'));
    sel.setValue(value);
    sheetSelects.push(sel);
  };

  mountOne(
    '[data-sp-select="mode"]',
    t('run.route'),
    (['shortest', 'value', 'efficiency'] as const).map((v) => ({ value: v, label: t(`run.${v}`) })),
    routeOptions.mode,
    (val) => {
      routeOptions.mode = val as RouteOptions['mode'];
      showSheet('route');
    },
  );

  if (routeScope === 'pick') {
    const distEl = sheet.querySelector<HTMLElement>('[data-sp-select="districts"]');
    if (distEl) {
      const loc = getResolvedLocale();
      const sep = loc === 'en-US' ? ', ' : '、';
      const distOpts = districtNames.map((d) => ({ value: d, label: localizeDistrict(d, loc) }));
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
          countLabel: (selCnt, totCnt) => t('run.pickCount', { selected: selCnt, total: totCnt }),
        },
        formatMultiLabel: (selOpts) =>
          selOpts.length <= 2
            ? selOpts.map((o) => o.label).join(sep)
            : t('run.pickSummaryMany', { first: selOpts[0].label, count: selOpts.length }),
        onSelectValues: (vals) => {
          routeUserEditedDistricts = true;
          routeOptions.districts = vals;
          if (vals.length > 0 && routeError === t('run.scope')) {
            routeError = '';
            sheet.querySelector('.sp-error')?.remove();
          }
        },
      });
      sel.setOptions([{ layout: 'grid-2', options: distOpts }], `${loc}:${distOpts.map((o) => o.value).join('|')}`);
      sel.setValues(routeOptions.districts);
      sheetSelects.push(sel);
      routeDistrictsSelect = sel;
    }
  }

  mountOne(
    '[data-sp-select="layer"]',
    t('run.route'),
    (['both', 'surface', 'indoor'] as const).map((v) => ({ value: v, label: t(`run.${v}`) })),
    routeOptions.layer,
    (val) => {
      routeOptions.layer = val as RouteOptions['layer'];
    },
  );

  mountOne(
    '[data-sp-select="filter"]',
    t('run.route'),
    (['visible', 'all', 'deferred'] as const).map((v) => ({ value: v, label: t(`run.${v}`) })),
    routeOptions.filter,
    (val) => {
      routeOptions.filter = val as RouteOptions['filter'];
    },
  );
}

async function runMobileRouteAction(action: string) {
  if (routeBusy) return;
  const limitInput = sheet.querySelector<HTMLInputElement>('input[name="limit"]');
  if (limitInput && pack) {
    routeOptions.limit = Math.max(0, Math.min(pack.markers.length, Math.trunc(Number(limitInput.value) || 0)));
  }
  const opts: RouteOptions = {
    ...routeOptions,
    current: routeScope === 'current',
    districts: routeScope === 'pick' ? routeOptions.districts : [],
  };
  if (action === 'preview' && routeScope === 'pick' && opts.districts.length === 0) {
    routeError = t('run.scope');
    showSheet('route');
    return;
  }
  const reqId = ++routeRequestSeq;
  routeBusy = t('run.busy');
  routeError = '';
  showSheet('route');
  try {
    if (action === 'preview' || action === 'reorder') {
      const next = await postApi<RoutePlan>('/api/route/preview', {
        options: opts,
        reorder: action === 'reorder',
        hiddenItemIds: Array.from(hidden),
      });
      if (routeRequestSeq !== reqId) return;
      routeOffset = 0;
      routePreview = next;
    } else {
      const res = await postApi<{ route: RoutePlan | null }>('/api/route/action', {
        action,
        token: routePreview?.token ?? null,
      });
      if (routeRequestSeq !== reqId) return;
      route = res.route;
      routePreview = null;
      routeEditing = !route;
      if (!route || routeOffset >= route.remaining.length) routeOffset = 0;
    }
    syncMapRoute();
    renderTools();
  } catch (err) {
    if (routeRequestSeq !== reqId) return;
    const code = err instanceof Error ? err.message : String(err);
    if (code === 'waiting') {
      routeBusy = '';
      showSheet('route');
      alertModal.show(t('run.noPoseMessage'), t('run.ok'));
      return;
    }
    routeError = t(
      code === 'empty'
        ? 'run.empty'
        : code === 'district'
          ? 'run.outside'
          : code === 'expired'
            ? 'run.expired'
            : 'run.error',
    );
  }
  routeBusy = '';
  if (page === 'route') showSheet('route');
}

function showSheet(next: string, opts?: { keepRoutePreview?: boolean }) {
  const prevPage = page;
  const samePage = prevPage === next;
  const savedScroll = samePage ? sheet.scrollTop : 0;
  destroySheetSelects();
  if (prevPage === 'route' && next !== 'route') {
    routeRequestSeq++;
    routeBusy = '';
    routeError = '';
    if (!opts?.keepRoutePreview && routePreview) {
      routePreview = null;
      syncMapRoute();
    }
  }
  page = next;
  sheet.hidden = !page;
  if (page) {
    closeDetailSheet(true);
  }
  renderTools();
  if (!page) return;

  if (page === 'route' && !samePage) {
    routeError = '';
    routeOffset = 0;
    routeEditing = !route;
    if (routeEditing && routeScope === 'pick') {
      applyDefaultPickDistrict();
    }
  }

  let content = '';
  let heading = '';
  let isRouteForm = false;
  if (page === 'filter') {
    heading = t('run.types');
    content = renderMobileFilterContent();
  } else if (page === 'summary') {
    heading = t('run.statsTitle');
    const left = pack.markers.filter((m) => !collected.has(m.id));
    const list = filtered ? left.filter((m) => (querySet ? querySet.has(m.id) : !hidden.has(m.itemId))) : left;
    content = `<div class="sp-row"><button type="button" data-action="filterStats" class="${filtered ? 'chosen' : ''}">${html(t(filtered ? 'run.filtered' : 'run.total'))} · ${total(list).toLocaleString()}</button>
      <button type="button" data-action="group">${html(t(grouped ? 'run.district' : 'run.type'))}</button></div>${breakdown(pack, list, grouped)}`;
  } else if (page === 'search') {
    heading = t('toolbar.searchPlaceholder');
    content =
      searchMatches
        .filter((m) => !hideCollected || !collected.has(m.id))
        .slice(0, 50)
        .map((m) => `<button type="button" data-jump="${html(m.id)}">${title(m)} · ${html(m.id)}</button>`)
        .join('') || `<p>${html(t('run.empty'))}</p>`;
  } else if (page === 'route') {
    heading = t('run.route');
    const built = renderMobileRouteContent();
    content = built.html;
    isRouteForm = built.isForm;
  }

  sheet.innerHTML = `<header><strong>${html(heading)}</strong><button type="button" data-action="close" aria-label="${html(t('app.close'))}">${iconHtml('x', 18)}</button></header><div class="phone-sheet-body">${content}</div>`;

  if (page === 'route' && isRouteForm) {
    mountMobileRouteSelects();
  }

  sheet.scrollTop = savedScroll;
  if (!samePage) {
    replaySheetEnter();
  }
}

function displayView(view: ActiveMapView) {
  const idx = views.findIndex(
    (v) =>
      v.kind === view.kind &&
      (v.kind === 'surface' || (view.kind === 'indoor' && v.sceneId === view.sceneId && v.floorId === view.floorId)),
  );
  if (idx >= 0) viewSelect?.setValue(String(idx));
}

function updateMap(refreshSheet = true) {
  map.setDeferredState(deferred, false);
  map.updateState({
    collectedIds: collected,
    hiddenItemIds: hidden,
    hideCollected,
    elevationOverrides: elevations,
    customNotes: notes,
    showElevationBadges: true,
    elevationFilter: 'all',
    searchQuery: search,
    searchMatchIdSet: querySet,
    selectedId: selected?.id ?? null,
  });
  if (!refreshSheet || !page) return;
  if (page === 'filter' && patchMobileFilterInPlace()) return;
  if (page === 'route' && routeEditing && !routePreview && !routeError) return;
  showSheet(page);
}

function renderTools() {
  const target = nav?.active && nav.markerId ? lookup.get(nav.markerId) : undefined;
  const stage =
    nav?.stageSubtext === '返回地表后继续追踪'
      ? t('hud.stageReturnSurface')
      : nav?.stage === 'to_sewer_entry'
        ? t('run.entry')
        : nav?.stage === 'switch_floor'
          ? t('run.layer')
          : t('run.next');
  const routeLen = route?.remaining.length ?? 0;
  const routeActive = Boolean(route?.running && routeLen > 0);
  const routeMeters = route?.meters ?? 0;
  const pwd0 = nav?.passwords?.[0] ?? '';
  const follow = map ? map.isFollowLocked() : false;
  const nextKey = `${target?.id ?? ''}|${stage}|${pwd0}|${remainingCrystalTotal}|${routeLen}|${routeActive ? 1 : 0}|${routeMeters}|${page}|${follow ? 1 : 0}`;
  if (nextKey === lastToolsKey) return;
  lastToolsKey = nextKey;

  const routeBadge = routeActive
    ? `<span class="phone-nav-route-pill">${iconHtml('route', 11)}<span>${html(t('hud.routeRemain', { count: routeLen }))}</span></span>`
    : '';
  const pwdBadge = pwd0
    ? `<span class="phone-nav-pwd">${iconHtml('keyRound', 11)}<span>${html(pwd0)}</span></span>`
    : '';

  const navStripHtml = target
    ? `<div class="phone-nav-strip">
         <button type="button" class="phone-nav-main" data-jump="${html(target.id)}">
           ${routeBadge}
           <span class="phone-nav-stage">${html(stage)}</span>
           <span class="phone-nav-name">${title(target)}</span>
           ${pwdBadge}
         </button>
         <button type="button" class="phone-nav-act" data-action="navSkip" aria-label="${html(t('map.skipNext'))}" title="${html(t('map.skipNext'))}">${iconHtml('skipForward', 15)}</button>
         <button type="button" class="phone-nav-act" data-action="navClear" aria-label="${html(t('map.cancelTrack'))}" title="${html(t('map.cancelTrack'))}">${iconHtml('x', 15)}</button>
       </div>`
    : '';

  tools.innerHTML = `${navStripHtml}
    <div class="sp-row">
      <button type="button" data-action="summary" class="${page === 'summary' ? 'chosen' : ''}" aria-label="${html(t('run.total'))}">${iconHtml('gem', 16)} ≈${remainingCrystalTotal.toLocaleString()}</button>
      <button type="button" data-action="filter" class="${page === 'filter' ? 'chosen' : ''}" aria-label="${html(t('run.types'))}">${iconHtml('filter', 17)}</button>
      <button type="button" data-action="route" class="${routeActive || page === 'route' ? 'chosen' : ''}" aria-label="${html(t('run.route'))}">${iconHtml('route', 16)}${routeLen ? ` ${routeLen}` : ''}</button>
      <button type="button" data-action="follow" class="${follow ? 'chosen' : ''}" aria-label="${html(t('run.follow'))}">${iconHtml('locateFixed', 18)}</button>
    </div>`;
}

document.addEventListener('visibilitychange', () => {
  if (!map) return;
  const hiddenDoc = document.visibilityState === 'hidden';
  map.setPaused(hiddenDoc);
  if (!hiddenDoc && (!connected || !stream || stream.readyState === EventSource.CLOSED)) {
    void boot();
  }
});

window.addEventListener('pagehide', () => {
  if (reconnectTimer !== null) {
    window.clearTimeout(reconnectTimer);
    reconnectTimer = null;
  }
  stream?.close();
  stream = undefined;
});

function scheduleReconnect(delayMs: number) {
  if (reconnectTimer !== null) return;
  reconnectTimer = window.setTimeout(() => {
    reconnectTimer = null;
    void boot();
  }, delayMs);
}

function runMobileSearch(rawVal: string) {
  search = rawVal.trim().toLowerCase();
  if (search) {
    const res = queryMarkerSearchIndex(searchIndex, search, collected, notes, (m) =>
      resolveMarkerElevation(m, elevations),
    );
    searchMatches = res.matches;
    querySet = res.matchIdSet;
  } else {
    searchMatches = [];
    querySet = null;
  }
}

function rebuildTopBar(preserveSearchValue = false) {
  const loc = getResolvedLocale();
  const prevInputVal = preserveSearchValue
    ? (bar.querySelector<HTMLInputElement>('input')?.value ?? '')
    : '';
  const undergroundOpts: Array<{ value: string; label: string; tone: 'underground' }> = [];
  views = [{ kind: 'surface' }];
  for (const sc of pack.indoor.scenes) {
    for (const fl of sc.floors) {
      const idx = views.length;
      views.push({ kind: 'indoor', sceneId: sc.id, floorId: fl.id });
      undergroundOpts.push({
        value: String(idx),
        label: localizeDistrict(sc.name, loc) + ' · ' + localizeFloor(fl.label, loc),
        tone: 'underground',
      });
    }
  }
  const groups: CustomSelectGroup[] = [
    {
      label: t('toolbar.surfaceGroup'),
      options: [{ value: '0', label: t('toolbar.surfaceMap') }],
    },
  ];
  if (undergroundOpts.length > 0) {
    groups.push({
      label: t('toolbar.undergroundGroup'),
      tone: 'underground',
      options: undergroundOpts,
    });
  }

  viewSelect?.destroy();
  viewSelect = null;
  bar.innerHTML = `<input type="search" placeholder="${html(t('toolbar.searchPlaceholder'))}"><div class="sp-select phone-view-select" id="phoneViewSelect"></div>`;
  const inputEl = bar.querySelector<HTMLInputElement>('input')!;
  if (prevInputVal) inputEl.value = prevInputVal;
  const viewHost = bar.querySelector<HTMLElement>('#phoneViewSelect')!;
  viewSelect = new CustomSelect(viewHost, {
    ariaLabel: t('toolbar.layerAria'),
    title: t('toolbar.layerAria'),
    portal: true,
    align: 'end',
    matchTriggerWidth: true,
    menuMinWidth: 210,
    onSelect: (val) => {
      const idx = Number(val);
      if (Number.isFinite(idx) && views[idx]) {
        map.setView(views[idx], true, true);
        showSheet('');
        closeDetailSheet(true);
      }
    },
  });
  viewSelect.setOptions(groups, `${generation}:${loc}:${views.length}`);
  if (map) {
    displayView(map.getView());
  } else {
    viewSelect.setValue('0');
  }

  inputEl.oninput = (e) => {
    const rawVal = (e.target as HTMLInputElement).value;
    if (searchTimer !== null) window.clearTimeout(searchTimer);
    searchTimer = window.setTimeout(() => {
      searchTimer = null;
      runMobileSearch(rawVal);
      showSheet(search ? 'search' : '');
      updateMap(false);
    }, 100);
  };
}

function invalidateVisibleRoutePreviewIfNeeded() {
  if (routePreview && routePreview.options.filter === 'visible') {
    routePreview = null;
    routeError = t('run.expired');
    syncMapRoute();
  }
}

document.addEventListener('click', (e) => {
  if (!map) return;
  const target = e.target as Element | null;
  if (!target) return;

  // Let DetailPopover handle its own internal clicks cleanly
  if (detailSheet.contains(target)) return;

  const eyeBtn = target.closest<HTMLButtonElement>('[data-group-eye]');
  if (eyeBtn && sheet.contains(eyeBtn)) {
    e.stopPropagation();
    const ids = (eyeBtn.dataset.groupIds ?? '').split(',').filter(Boolean);
    const showAll = eyeBtn.dataset.showAll === '1';
    for (const id of ids) {
      if (showAll) hidden.delete(id);
      else hidden.add(id);
    }
    invalidateVisibleRoutePreviewIfNeeded();
    updateMap();
    return;
  }

  const accordionHdr = target.closest<HTMLElement>('[data-cat-accordion]');
  if (accordionHdr && sheet.contains(accordionHdr)) {
    const cid = accordionHdr.dataset.catAccordion;
    if (!cid) return;
    const block = accordionHdr.closest<HTMLElement>('.group-block');
    const willExpand = !expandedCategories.has(cid);
    if (willExpand) expandedCategories.add(cid);
    else expandedCategories.delete(cid);
    if (block) {
      block.classList.toggle('is-expanded', willExpand);
      accordionHdr.setAttribute('aria-expanded', willExpand ? 'true' : 'false');
    }
    return;
  }

  const itemBtn = target.closest<HTMLButtonElement>('[data-item-toggle]');
  if (itemBtn && sheet.contains(itemBtn)) {
    const id = itemBtn.dataset.itemToggle;
    if (!id) return;
    if (hidden.has(id)) hidden.delete(id);
    else hidden.add(id);
    invalidateVisibleRoutePreviewIfNeeded();
    updateMap();
    return;
  }

  const routeBtn = target.closest<HTMLButtonElement>('[data-route-act]');
  if (routeBtn && sheet.contains(routeBtn)) {
    const ra = routeBtn.dataset.routeAct;
    if (!ra) return;
    switch (ra) {
      case 'current':
      case 'pick':
      case 'world':
        routeScope = ra;
        if (ra === 'pick') applyDefaultPickDistrict();
        routeError = '';
        showSheet('route');
        return;
      case 'prev':
      case 'nextPage':
        routeOffset = Math.max(0, routeOffset + (ra === 'prev' ? -30 : 30));
        sheet.scrollTop = 0;
        showSheet('route');
        return;
      case 'new':
        routeEditing = true;
        routePreview = null;
        routeError = '';
        if (routeScope === 'pick') applyDefaultPickDistrict();
        syncMapRoute();
        showSheet('route');
        return;
      case 'back':
        routePreview = null;
        routeError = '';
        routeEditing = !route;
        if (routeEditing && routeScope === 'pick') applyDefaultPickDistrict();
        syncMapRoute();
        showSheet('route');
        return;
      default:
        void runMobileRouteAction(ra);
        return;
    }
  }

  const btn = target.closest<HTMLButtonElement>('button');
  if (!btn) return;
  const jump = lookup.get(btn.dataset.jump ?? '');
  if (jump) {
    showSheet('', { keepRoutePreview: page === 'route' && Boolean(routePreview) });
    map.flyToMarker(jump);
    return;
  }
  const a = btn.dataset.action;
  if (!a) return;
  if (a === 'navSkip') {
    void skipNavigation();
  } else if (a === 'navClear') {
    void clearNavigation();
  } else if (a === 'follow') {
    showSheet('');
    closeDetailSheet(true);
    const centered = map.centerOnPlayerNow(true, true, {
      surface: [0.35, 0.85],
      indoor: [0.5, 1.0],
    });
    if (!centered) {
      map.setFollowLocked(true);
      alertModal.show(t('run.noPoseMessage'), t('run.ok'));
    }
    renderTools();
  } else if (a === 'all' || a === 'none') {
    hidden = new Set(a === 'all' ? [] : pack.markers.map((m) => m.itemId));
    invalidateVisibleRoutePreviewIfNeeded();
    updateMap();
  } else if (a === 'group' || a === 'filterStats') {
    if (a === 'group') grouped = !grouped;
    else filtered = !filtered;
    showSheet('summary');
  } else {
    showSheet(a === 'close' || page === a ? '' : a);
  }
});

sheet.addEventListener('change', (e) => {
  const el = e.target as HTMLInputElement;
  if (el.id === 'hide') {
    hideCollected = el.checked;
    updateMap();
  } else if (el.name === 'limit') {
    routeOptions.limit = Math.max(0, Math.min(pack.markers.length, Math.trunc(Number(el.value) || 0)));
    el.value = String(routeOptions.limit);
  } else if (el.name === 'exclude') {
    routeOptions.excludePending = el.checked;
  }
});

function ingest(data: LiveUpdate) {
  if (data.generation !== undefined && generation !== data.generation) {
    void boot();
    return;
  }
  const live = Boolean(data.pose);
  if (data.pose !== undefined && (!connected || live !== activePose)) {
    connected = true;
    activePose = live;
    status.textContent = t(live ? 'run.live' : 'run.lost');
    status.classList.toggle('live', live);
    map.setPoseUnavailable(!live);
  }
  if (data.pose) {
    map.updatePlayerPose({
      ...data.pose,
      matched: true,
      trackingActive: true,
      confidence: 1,
      teleported: false,
      segments: [],
      updatedAtMs: Date.now(),
    });
    if (page === 'route' && routeEditing && !routePreview && routeScope === 'pick' && !routeUserEditedDistricts) {
      if (applyDefaultPickDistrict() && routeDistrictsSelect) {
        routeDistrictsSelect.setValues(routeOptions.districts);
      }
    }
  }

  let collectedChanged = false;
  if (data.collected) {
    collected = new Set(data.collected);
    recomputeRemainingCrystals();
    collectedChanged = true;
  } else {
    if (data.collectedAdd?.length) {
      for (let i = 0; i < data.collectedAdd.length; i++) {
        const id = data.collectedAdd[i];
        if (!collected.has(id)) {
          collected.add(id);
          remainingCrystalTotal = Math.max(0, remainingCrystalTotal - (lookup.get(id)?.crystal?.value ?? 0));
          collectedChanged = true;
        }
      }
    }
    if (data.collectedRemove?.length) {
      for (let i = 0; i < data.collectedRemove.length; i++) {
        const id = data.collectedRemove[i];
        if (collected.delete(id)) {
          remainingCrystalTotal += lookup.get(id)?.crystal?.value ?? 0;
          collectedChanged = true;
        }
      }
    }
  }

  let deferredChanged = false;
  if (data.deferred) {
    deferred = Array.isArray(data.deferred)
      ? Object.fromEntries(data.deferred.map((id) => [id, '']))
      : { ...data.deferred };
    deferredChanged = true;
  } else {
    if (data.deferredSet) {
      Object.assign(deferred, data.deferredSet);
      deferredChanged = true;
    }
    if (data.deferredRemove?.length) {
      for (const id of data.deferredRemove) delete deferred[id];
      deferredChanged = true;
    }
  }

  if ((collectedChanged || deferredChanged) && syncRoutePreviewWithProgress()) {
    syncMapRoute();
  }

  let notesChanged = false;
  if (data.notes) {
    notes = { ...data.notes };
    notesChanged = true;
  } else {
    if (data.notesSet) {
      Object.assign(notes, data.notesSet);
      notesChanged = true;
    }
    if (data.notesRemove?.length) {
      for (const id of data.notesRemove) delete notes[id];
      notesChanged = true;
    }
  }

  if (data.elevations) elevations = data.elevations;

  if (data.route !== undefined) {
    const prevToken = route?.token;
    const prevRunning = Boolean(route?.running);
    route = data.route;
    if (route?.running && routePreview && (route.token !== prevToken || !prevRunning)) {
      routePreview = null;
      routeEditing = false;
      routeError = '';
    }
    if (route && !routeEditing) {
      routeOptions = { ...route.options };
      routeScope = route.options.current
        ? 'current'
        : route.options.districts.length > 0
          ? 'pick'
          : 'world';
    }
    if (!route || routeOffset >= route.remaining.length) routeOffset = 0;
    syncMapRoute();
    if (page === 'route' && (!routeEditing || Boolean(routePreview))) {
      showSheet('route');
    }
  }

  const navChanged = Boolean(
    data.navigation &&
      (nav?.active !== data.navigation.active ||
        nav?.markerId !== data.navigation.markerId ||
        nav?.stage !== data.navigation.stage ||
        nav?.stageSubtext !== data.navigation.stageSubtext ||
        (nav?.passwords?.[0] ?? '') !== (data.navigation.passwords?.[0] ?? '')),
  );
  if (data.navigation) {
    nav = data.navigation;
    map.setNavigationState(nav);
  }

  if (data.theme && document.documentElement.dataset.theme !== data.theme) {
    document.documentElement.dataset.theme = data.theme;
  }
  if (data.accent && document.documentElement.dataset.accent !== data.accent) {
    document.documentElement.dataset.accent = data.accent;
  }
  if (data.locale) {
    const prevLoc = getResolvedLocale();
    void loadLocalePreference(data.locale).then(() => {
      if (!pack || getResolvedLocale() === prevLoc) return;
      rebuildTopBar(true);
      status.textContent = t(activePose ? 'run.live' : 'run.lost');
      lastToolsKey = '';
      renderTools();
      if (selected) renderDetailSheet();
      if (page) showSheet(page);
    });
  }

  if (collectedChanged || deferredChanged || notesChanged || data.elevations) {
    if (search) runMobileSearch(search);
    updateMap(true);
  }
  if (collectedChanged || deferredChanged || notesChanged || data.elevations || navChanged) {
    if (selected) {
      renderDetailSheet();
    }
  }
  if (collectedChanged || data.route !== undefined || navChanged) {
    renderTools();
  }
}

async function boot() {
  if (booting) return;
  if (reconnectTimer !== null) {
    window.clearTimeout(reconnectTimer);
    reconnectTimer = null;
  }
  booting = true;
  stream?.close();
  connected = false;
  lastToolsKey = '';
  const key = location.hash.slice(1);
  try {
    if (key) {
      const auth = await fetch('/pair', { method: 'POST', body: key });
      history.replaceState(null, '', '/');
      if (!auth.ok) {
        status.textContent = t('run.invalid');
        return;
      }
    }
    const res = await fetch('/snapshot');
    if (res.status === 401 || res.status === 403) {
      status.textContent = t('run.invalid');
      return;
    }
    if (!res.ok) throw Error();
    const data = await res.json();
    const sameGenerationReconnect = Boolean(map && pack && generation === data.generation);
    const prevLoc = getResolvedLocale();
    await loadLocalePreference(data.locale);
    const locChanged = getResolvedLocale() !== prevLoc;
    document.documentElement.dataset.theme = data.theme;
    document.documentElement.dataset.accent = data.accent;

    if (!sameGenerationReconnect) {
      pack = data.pack;
      generation = data.generation;
      setPackAssetRevision(String(generation));
      lookup = new Map(pack.markers.map((m) => [m.id, m]));
      itemLabelById = new Map();
      for (const c of pack.categories) {
        for (const it of c.items) itemLabelById.set(it.id, it.name);
      }
      itemTotalById = new Map();
      for (let i = 0; i < pack.markers.length; i++) {
        const itemId = pack.markers[i].itemId;
        itemTotalById.set(itemId, (itemTotalById.get(itemId) ?? 0) + 1);
      }
      orderedCategories = [...pack.categories].sort((a, b) => {
        const ia = CATEGORY_DISPLAY_ORDER.indexOf(a.id as (typeof CATEGORY_DISPLAY_ORDER)[number]);
        const ib = CATEGORY_DISPLAY_ORDER.indexOf(b.id as (typeof CATEGORY_DISPLAY_ORDER)[number]);
        return (ia === -1 ? 99 : ia) - (ib === -1 ? 99 : ib);
      });
      districtNames = [
        ...new Set([
          ...pack.regions.map((r) => r.name),
          ...pack.markers.filter((m) => !m.indoor).map((m) => m.resolvedRegion),
        ]),
      ];
      searchIndex = buildMarkerSearchIndex(pack.markers);
      recomputeRemainingCrystals();
      rebuildTopBar(false);
    } else if (locChanged) {
      rebuildTopBar(true);
    }

    if (!map) {
      hidden = new Set(data.hidden);
      map = new MapCanvas(document.getElementById('mapCanvas')!, {
        onSelectMarker(m, group) {
          if (m) {
            showSheet('');
            selected = m;
            siblings = group;
            renderDetailSheet();
          } else {
            selected = null;
            siblings = [];
            renderDetailSheet();
          }
        },
        onViewChange: displayView,
        onFollowLockChange(locked) {
          lastToolsKey = '';
          tools.querySelector('[data-action="follow"]')?.classList.toggle('chosen', locked);
        },
        onQuickToggleCollected(m) {
          void toggleMarkerCollected(m, true);
        },
        onQuickToggleDeferred(m) {
          if (collected.has(m.id)) {
            showPhoneToast(t('toast.alreadyCollectedDefer'));
            return;
          }
          void setMarkerDeferred(m.id, !(m.id in deferred), '');
        },
        onBoxSelectMarkers() {},
        onOpenSewerEntryLightbox(imgUrl) {
          openPhoneLightbox(imgUrl);
        },
      });
      map.setFollowLocked(true);
    }

    if (!sameGenerationReconnect) {
      showSheet('');
      closeDetailSheet(true);
      routePreview = null;
      routeBusy = '';
      routeError = '';
      routeRequestSeq++;
      querySet = null;
      searchMatches = [];
      search = '';
      map.setPack(pack);
      syncMapRoute();
    } else if (locChanged) {
      if (selected) renderDetailSheet();
      if (page) showSheet(page);
    }
    map.setPoseUnavailable(true);
    renderTools();
    stream = new EventSource('/events');
    stream.onmessage = (e) => {
      try {
        ingest(JSON.parse(e.data));
      } catch {
        // Ignore malformed SSE chunks
      }
    };
    stream.onerror = () => {
      connected = false;
      status.textContent = t('run.offline');
      status.classList.remove('live');
      map.setPoseUnavailable(true);
      if (stream?.readyState === EventSource.CLOSED) scheduleReconnect(2000);
    };
  } catch {
    status.textContent = t('run.offline');
    scheduleReconnect(2500);
  } finally {
    booting = false;
  }
}
void boot();
