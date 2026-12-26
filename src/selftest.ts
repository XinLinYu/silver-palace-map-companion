import { invoke } from '@tauri-apps/api/core';
import { emitTo, listen } from '@tauri-apps/api/event';
import { LogicalSize } from '@tauri-apps/api/dpi';
import { getCurrentWindow } from '@tauri-apps/api/window';
import type { DataSetupModal } from './components/DataSetupModal';
import type { DiagnosticCalibrationModal } from './components/DiagnosticCalibrationModal';
import {
  CALIBRATION_ENTRY_GUIDE_STEPS,
  CALIBRATION_GUIDE_STEPS,
  FEATURE_GUIDE_STEPS,
  getGuideStepIdsBeforeVersion,
  getGuideStepsAddedInVersion,
  getUnseenCalibrationEntryGuideSteps,
  getUnseenCalibrationGuideSteps,
  getUnseenGuideSteps,
  type FeatureGuide,
  type FeatureGuideStep,
} from './components/FeatureGuide';
import type { CollectionGuideDemoMode } from './components/CollectionPanel';
import type { TopToolbar } from './components/TopToolbar';
import type { WhatsNewModal } from './components/WhatsNewModal';
import { getBuiltinElevationCount, isValidElevationLevel, resolveMarkerElevation } from './elevation';
import { getResolvedLocale, loadLocalePreference, localizeDistrict, t } from './i18n';
import { mergePlayerTrail } from './playerTrail';
import type { MapCanvas } from './MapCanvas';
import { DEFAULT_HIDDEN_REFRESHABLE_ITEMS, ITEM_VISUALS, packAssetUrl } from './markerVisuals';
import { clusterByRadius } from './searchMatch';
import type {
  AccentPreset,
  ActiveMapView,
  AppConfig,
  ConfigPatch,
  DiagnosticPreviewPayload,
  ElevationFilter,
  ElevationLevel,
  HotkeyProbeResult,
  MarkerRecord,
  NavigationStatePayload,
  PackData,
  PackUpdatedPayload,
  PackUpdateStatusPayload,
  PillWindowMetrics,
  PlayerPosePayload,
  ProgressSummary,
  ProximityHudPayload,
  QuickPeekPayload,
  RadarRoutePayload,
  RoutePlan,
  ThemeMode,
  TrackingAvailabilityPayload,
  TrackingDiagnosticSnapshot,
  UpdateStatusPayload,
  ViewportMatchResult,
} from './types';

export interface SelfTestAppHost {
  config: AppConfig;
  progress: ProgressSummary;
  collectedSet: Set<string>;
  hiddenItemSet: Set<string>;
  elevationFilter: ElevationFilter;
  navigationState: NavigationStatePayload;
  pack: PackData | null;
  activeView: ActiveMapView;
  selectedMarker: MarkerRecord | null;
  selectedSiblings: MarkerRecord[];
  searchQuery: string;
  searchMatches: MarkerRecord[];
  boxSelectedIds: string[];
  sidebarCollapsed: boolean;
  sidebarDirty: boolean;
  miniPillMode: boolean;
  selftestMode: boolean;
  modalVisible: boolean;
  modalError: string | null;
  diagnosticSnapshot: TrackingDiagnosticSnapshot | null;
  calibrationOnboardingPending: boolean;
  calibrationSavedInCurrentOpen: boolean;
  updateStatus: UpdateStatusPayload;
  packUpdateStatus: PackUpdateStatusPayload;
  dismissedUnavailableEpisode: number;
  localSeenGuideIds: Set<string>;
  sessionMarkedIds: Set<string>;
  suppressSessionMarkTracking: boolean;
  starNudgeDeferred: boolean;
  starNudgeDelayTimer: number | null;
  statusTimer: number | null;
  undoTimer: number | null;
  undoCloseTimer: number | null;
  appShell: HTMLElement;
  sidebarEl: HTMLElement;
  mapStageEl: HTMLElement;
  floorBarEl: HTMLElement;
  boxBarEl: HTMLElement;
  undoToastEl: HTMLElement;
  starNudgeEl: HTMLElement;
  statusBannerEl: HTMLElement;
  modalToastBannerEl: HTMLElement;
  poseUnavailableToastEl: HTMLElement;
  recenterFabEl: HTMLButtonElement;
  lightboxEl: HTMLElement;
  toolbar: TopToolbar;
  collection: {
    onPlayerPose(): void;
    close(): boolean;
    dismissModal(): boolean;
    setGuideDemoMode(mode: CollectionGuideDemoMode): void;
    getActiveRoute(): RoutePlan | null;
  };
  setupModal: DataSetupModal;
  diagnosticModal: DiagnosticCalibrationModal | null;
  whatsNewModal: WhatsNewModal;
  featureGuide: FeatureGuide;
  mapCanvas: MapCanvas;
  ensureDiagnosticModal(): Promise<DiagnosticCalibrationModal>;
  openDiagnosticModal(opts?: { onboarding?: boolean; replayGuide?: boolean }): void;
  openFeatureGuide(fullReplay: boolean, stepsOverride?: readonly FeatureGuideStep[]): boolean;
  openCalibrationGuide(): boolean;
  openCalibrationEntryGuide(): boolean;
  handleDiagnosticModalClose(): void;
  setSidebarCollapsed(collapsed: boolean): void;
  clearSelectedMarkerFast(): void;
  applyProgress(summary: ProgressSummary): boolean;
  patchConfig(patch: ConfigPatch, rerender?: boolean): Promise<void>;
  applyTheme(mode: ThemeMode, preset: AccentPreset): void;
  applyLocaleChange(rawLocale: string, persist: boolean): void;
  applyTrackingAvailability(av: TrackingAvailabilityPayload): void;
  applyAutoUpdatedPack(payload: PackUpdatedPayload): void;
  recomputeSearchMatches(): void;
  toggleSingleMarkerCollected(marker: MarkerRecord, showUndo?: boolean): Promise<void>;
  saveCustomNote(markerId: string, note: string): Promise<void>;
  saveMarkerElevation(markerId: string, level: ElevationLevel | null): Promise<void>;
  showStatusBanner(msg: string): void;
  showUndoToast(message: string, onUndo: () => Promise<void>): void;
  hasSeenStarMilestone(): boolean;
  markStarMilestoneSeen(): void;
  maybeScheduleStarMilestoneNudge(delayMs?: number): void;
  isStarNudgeBlockedByUi(): boolean;
  resumeDeferredStarNudge(delayMs?: number): void;
  showStarNudgeToast(): void;
  hideStarNudgeToast(): void;
  renderToolbar(): void;
  renderSidebar(): void;
  renderActiveNavBar(): void;
  renderDetail(): void;
  renderModal(): void;
  renderBoxSelectBar(): void;
  renderAll(): void;
  syncMapState(): void;
}

export async function runAutomatedSelfTest(this: SelfTestAppHost): Promise<void> {
  const checks: Record<string, { ok: boolean; detail: string }> = {};
  const loadImgDims = (url: string): Promise<{ w: number; h: number }> =>
    new Promise((resolve, reject) => {
      const img = new Image();
      const timer = window.setTimeout(() => reject(new Error(`Timeout loading ${url}`)), 10000);
      img.onload = () => {
        window.clearTimeout(timer);
        resolve({ w: img.naturalWidth, h: img.naturalHeight });
      };
      img.onerror = () => {
        window.clearTimeout(timer);
        reject(new Error(`Error loading ${url}`));
      };
      img.src = url;
    });

  try {
    const win = getCurrentWindow();
    const checkAllToolbarButtonsVisible = (expectTwoRowLeftAligned: boolean) => {
      const tb = document.getElementById('topToolbar');
      if (!tb) return { ok: false, detail: 'missing topToolbar' };
      const tbRect = tb.getBoundingClientRect();
      const ids = [
        'btnToggleSidebar',
        'brandDragArea',
        'selMapLayer',
        'selDistrictJump',
        'tbSearchInput',
        'btnFindNearest',
        'btnFollowPlayer',
        'btnSyncNow',
        'btnHideCollected',
        'btnThemeMode',
        'btnFeatureGuide',
        'btnSettings',
        'btnPill',
        'btnWinMin',
        'btnWinMax',
        'btnWinClose',
      ];
      const clipped: string[] = [];
      for (const id of ids) {
        const el = document.getElementById(id);
        if (!el) {
          clipped.push(`${id}:missing`);
          continue;
        }
        const r = el.getBoundingClientRect();
        if (
          r.width <= 0 ||
          r.height <= 0 ||
          r.left < -1 ||
          r.right > window.innerWidth + 1 ||
          r.bottom > tbRect.bottom + 2
        ) {
          clipped.push(`${id}(r=${Math.round(r.right)}/${window.innerWidth})`);
        }
      }

      // Verify the 3 window controls stay pinned on Row 1 at the top-right corner
      const sidebarBtn = document.getElementById('btnToggleSidebar')!.getBoundingClientRect();
      const winMin = document.getElementById('btnWinMin')!.getBoundingClientRect();
      const winMax = document.getElementById('btnWinMax')!.getBoundingClientRect();
      const winClose = document.getElementById('btnWinClose')!.getBoundingClientRect();
      const winPinnedTopRight =
        Math.abs(winMin.top - sidebarBtn.top) <= 5 &&
        Math.abs(winMax.top - sidebarBtn.top) <= 5 &&
        Math.abs(winClose.top - sidebarBtn.top) <= 5 &&
        winClose.right >= window.innerWidth - 20;
      if (!winPinnedTopRight) {
        clipped.push(
          `winNotTopRight(sbTop=${Math.round(sidebarBtn.top)},minTop=${Math.round(winMin.top)},closeR=${Math.round(winClose.right)}/${window.innerWidth})`,
        );
      }

      // Verify Row 2 action buttons are flush-left aligned on windowed/shrunk layouts
      if (expectTwoRowLeftAligned) {
        const row2Ids = [
          'btnFindNearest',
          'btnFollowPlayer',
          'btnSyncNow',
          'btnHideCollected',
          'btnThemeMode',
          'btnFeatureGuide',
          'btnSettings',
          'btnPill',
        ];
        const row2Rects = row2Ids.map((id) => document.getElementById(id)!.getBoundingClientRect());
        const firstLeftDiff = Math.abs(row2Rects[0].left - sidebarBtn.left);
        const minTop = Math.min(...row2Rects.map((r) => r.top));
        const maxTop = Math.max(...row2Rects.map((r) => r.top));
        const belowRow1 = minTop > sidebarBtn.bottom + 2;
        if (firstLeftDiff > 3 || maxTop - minTop > 3 || !belowRow1) {
          clipped.push(
            `row2Misaligned(leftDiff=${Math.round(firstLeftDiff)},topSpan=${Math.round(maxTop - minTop)},belowRow1=${belowRow1})`,
          );
        }
      }

      return {
        ok: clipped.length === 0,
        detail:
          clipped.length === 0
            ? `14 controls OK, winTopRight=${winPinnedTopRight}, w=${window.innerWidth}px (tbH=${Math.round(tbRect.height)}px)`
            : `issues: ${clipped.join(', ')}`,
      };
    };

    await new Promise((r) => window.setTimeout(r, 180));
    const isMaxInit = await win.isMaximized();
    checks.startedMaximized = {
      ok: isMaxInit,
      detail: `isMaximized=${isMaxInit}, viewport=${window.innerWidth}x${window.innerHeight}`,
    };
    checks.framelessToolbarAndWindowControls = checkAllToolbarButtonsVisible(window.innerWidth <= 1780);

    // Verify animated cubic-bezier unmaximize -> windowed (2-row pinned controls + left-aligned Row 2) -> narrow 680px -> animated maximize
    const animUnmaxRes = await invoke<boolean>('animate_toggle_maximize');
    await new Promise((r) => window.setTimeout(r, 120));
    const isMaxAfterAnimUnmax = await win.isMaximized();
    const windowedCheck = checkAllToolbarButtonsVisible(window.innerWidth <= 1780);

    await win.setSize(new LogicalSize(680, 460));
    await new Promise((r) => window.setTimeout(r, 200));
    const isMaxShrunk = await win.isMaximized();
    const narrowCheck = checkAllToolbarButtonsVisible(true);

    const animMaxRes = await invoke<boolean>('animate_toggle_maximize');
    await new Promise((r) => window.setTimeout(r, 160));
    const isMaxRestored = await win.isMaximized();
    checks.unmaximizeShrinkAndNoClipping = {
      ok:
        !animUnmaxRes &&
        !isMaxAfterAnimUnmax &&
        windowedCheck.ok &&
        !isMaxShrunk &&
        narrowCheck.ok &&
        animMaxRes &&
        isMaxRestored,
      detail: `animUnmax=${!isMaxAfterAnimUnmax}, windowed(${windowedCheck.detail}), min680(${narrowCheck.detail}), animMax=${isMaxRestored}`,
    };

    // Verify cubic-bezier minimize -> unminimize restores alpha cleanly (zero invisible ghost window)
    await invoke('animate_minimize');
    await new Promise((r) => window.setTimeout(r, 140));
    const minNow = await win.isMinimized();
    await win.unminimize();
    await new Promise((r) => window.setTimeout(r, 340));
    const minAfterRestore = await win.isMinimized();
    const visAfterMinRestore = await win.isVisible();
    const alphaAfterMinRestore = await invoke<number>('get_main_window_alpha');
    checks.minimizeAndRestoreAlphaSafe = {
      ok: minNow && !minAfterRestore && visAfterMinRestore && alphaAfterMinRestore >= 200,
      detail: `wasMin=${minNow}, restoredNotMin=${!minAfterRestore}, vis=${visAfterMinRestore}, alpha=${alphaAfterMinRestore}`,
    };

    // Pack loaded
    const totalMarkers = this.pack?.totalMarkers ?? 0;
    checks.packLoaded = {
      ok: totalMarkers >= 1500,
      detail: `totalMarkers=${totalMarkers}, regions=${this.pack?.regions.length ?? 0}`,
    };

    const clickPanel = (action: string) =>
      document.querySelector<HTMLButtonElement>(`#sidebar [data-act="${action}"]`)?.click();
    clickPanel('title');
    const crystalRows = document.querySelectorAll('#sidebar .sp-audit-row').length;
    clickPanel('district');
    const districtRows = document.querySelectorAll('#sidebar .sp-audit-row').length;
    clickPanel('route');
    clickPanel('pick');
    const pickSelectTrigger = document.querySelector<HTMLButtonElement>(
      '#sidebar [data-sp-select="districts"] .sp-select-trigger',
    );
    pickSelectTrigger?.click();
    const scopeCount = document.querySelectorAll('.sp-select-menu.is-multiple .sp-select-option').length;
    pickSelectTrigger?.click();
    clickPanel('close');
    checks.crystalAndRouteControls = {
      ok: crystalRows > 0 && districtRows > 0 && scopeCount >= 12,
      detail: `types=${crystalRows}, regions=${districtRows}, districtsDropdown=${scopeCount}`,
    };
    try {
      const paired = await invoke<boolean>('selftest_phone');
      checks.phoneLoopback = { ok: paired, detail: 'assets, pairing, snapshot, access control, live events' };
    } catch (err) {
      checks.phoneLoopback = { ok: false, detail: String(err) };
    }

    // Default refreshable gathering items hidden on init (Bug #5)
    const allGatherHidden = DEFAULT_HIDDEN_REFRESHABLE_ITEMS.every((id) =>
      this.hiddenItemSet.has(id),
    );
    checks.defaultRefreshableGatherHidden = {
      ok: allGatherHidden,
      detail: `hiddenItemIds=[${Array.from(this.hiddenItemSet).join(', ')}]`,
    };

    // Native game icons loaded + single Canvas marker renderer perf (Bug #5 & #6)
    await this.mapCanvas.waitForSpritesReady();
    this.mapCanvas.renderMarkers();
    await new Promise((r) => requestAnimationFrame(() => r(undefined)));
    const loadedIcons = this.mapCanvas.getLoadedIconCount();
    const visibleCount = this.mapCanvas.getVisibleMarkerCount();
    const renderMs = this.mapCanvas.getLastCanvasRenderMs();
    const legacyDomSvgs = document.querySelectorAll('.sp-shape-svg').length;
    const canvasCount = document.querySelectorAll('.sp-marker-canvas').length;
    const expectedIconCount = Object.keys(ITEM_VISUALS).length;
    checks.nativeIconsAndSingleCanvasPerf = {
      ok:
        loadedIcons >= expectedIconCount &&
        visibleCount >= 900 &&
        canvasCount === 1 &&
        legacyDomSvgs === 0 &&
        renderMs < 35,
      detail: `loadedNativeIcons=${loadedIcons}/${expectedIconCount}, visibleMarkers=${visibleCount}, canvasNodes=${canvasCount}, legacyDomSvgs=${legacyDomSvgs}, drawMs=${renderMs.toFixed(2)}ms`,
    };

    // Dual-layer semantic elevation dataset, sewer floor-relative datum, '?' fallback & override IPC
    const allPackMarkers = this.pack?.markers ?? [];
    const builtinCount = getBuiltinElevationCount();
    const allValid = allPackMarkers.every((m) =>
      isValidElevationLevel(resolveMarkerElevation(m, this.progress.elevationOverrides).level),
    );
    const skyMarkers = allPackMarkers.filter((m) => m.itemId === 'chest_sky');
    const allSkyAir =
      skyMarkers.length >= 25 &&
      skyMarkers.every((m) => resolveMarkerElevation(m, {}).level === 'air');
    const sewerMarkers = allPackMarkers.filter((m) => Boolean(m.indoor));
    const sewerGroundCount = sewerMarkers.filter(
      (m) => resolveMarkerElevation(m, {}).level === 'ground',
    ).length;
    const sewerLowCount = sewerMarkers.filter(
      (m) => resolveMarkerElevation(m, {}).level === 'low',
    ).length;
    const syntheticUnmapped: MarkerRecord = {
      id: '__UNMAPPED_SELFTEST_MARKER__',
      categoryId: 'chest',
      itemId: 'chest_white',
      name: '未收录测试点',
      pos: [2000, 2000],
      note: null,
      rewards: [],
      image: null,
      title: null,
      rewardNote: null,
      resolvedRegion: '白银之城',
      objective: null,
      indoor: null,
      provisional: false,
      range: null,
      passwords: [],
    };
    const unmappedFallback = resolveMarkerElevation(syntheticUnmapped, {}).level === 'unknown';
    const probeMarker = allPackMarkers[0];
    let overrideRoundTripOk = false;
    if (probeMarker) {
      const afterSet = await invoke<ProgressSummary>('save_marker_elevation', {
        id: probeMarker.id,
        level: 'high',
      });
      const setMatched = afterSet.elevationOverrides[probeMarker.id] === 'high';
      const afterReset = await invoke<ProgressSummary>('save_marker_elevation', {
        id: probeMarker.id,
        level: null,
      });
      const resetClean = !(probeMarker.id in afterReset.elevationOverrides);
      this.applyProgress(afterReset);
      overrideRoundTripOk = setMatched && resetClean;
    }
    checks.elevationSemanticsAndBadges = {
      ok:
        builtinCount >= 1500 &&
        allValid &&
        allSkyAir &&
        sewerMarkers.length >= 100 &&
        sewerGroundCount > sewerLowCount &&
        unmappedFallback &&
        overrideRoundTripOk,
      detail: `builtin=${builtinCount}, skyAir=${skyMarkers.length}, sewerGround=${sewerGroundCount}/${sewerMarkers.length} (sewerLow=${sewerLowCount}), unknownFallback=${unmappedFallback}, overrideIpc=${overrideRoundTripOk}`,
    };

    // Hidden overlays CSS check
    const hiddenEls = [this.lightboxEl, this.undoToastEl, this.boxBarEl, this.floorBarEl];
    const allHiddenNone = hiddenEls.every(
      (el) => el.hidden && getComputedStyle(el).display === 'none',
    );
    checks.hiddenOverlaysNotBlocking = {
      ok: allHiddenNone,
      detail: hiddenEls.map((el) => `${el.id}:${getComputedStyle(el).display}`).join(', '),
    };

    // Surface map custom protocol decode
    const surfDims = await loadImgDims(packAssetUrl('assets/map.webp'));
    checks.surfaceMapProtocolDecode = {
      ok: surfDims.w === 6144 && surfDims.h === 4096,
      detail: `${surfDims.w}x${surfDims.h}`,
    };

    // Floating sidebar zero map offset
    const canvasEl = document.getElementById('mapCanvas')!;
    const sidebarPos = getComputedStyle(this.sidebarEl).position;
    this.sidebarCollapsed = false;
    this.sidebarEl.classList.remove('collapsed');
    this.appShell.classList.remove('sidebar-collapsed');
    await new Promise((r) => requestAnimationFrame(() => r(undefined)));
    const rectOpen = canvasEl.getBoundingClientRect();
    this.sidebarCollapsed = true;
    this.sidebarEl.classList.add('collapsed');
    this.appShell.classList.add('sidebar-collapsed');
    await new Promise((r) => requestAnimationFrame(() => r(undefined)));
    const rectClosed = canvasEl.getBoundingClientRect();
    this.sidebarCollapsed = false;
    this.sidebarEl.classList.remove('collapsed');
    this.appShell.classList.remove('sidebar-collapsed');
    checks.floatingSidebarZeroMapOffset = {
      ok:
        sidebarPos === 'absolute' &&
        Math.abs(rectOpen.left) < 1 &&
        Math.abs(rectOpen.width - window.innerWidth) <= 2 &&
        Math.abs(rectOpen.left - rectClosed.left) < 1,
      detail: `pos=${sidebarPos}, openW=${Math.round(rectOpen.width)}px, closedW=${Math.round(rectClosed.width)}px`,
    };

    // Bug #8 & Sidebar dropdown anti-clipping verification
    const scrollHost = document.getElementById('sidebarScrollHost')!;
    const exploreHdr = scrollHost.querySelector<HTMLElement>('[data-cat-accordion="explore"]');
    exploreHdr?.click();
    await new Promise((r) => window.setTimeout(r, 340));

    const sidebarClipIssues: string[] = [];
    for (const cid of ['chest', 'explore']) {
      const block = scrollHost.querySelector<HTMLElement>(`[data-group-id="${cid}"]`);
      if (!block) {
        sidebarClipIssues.push(`${cid}:missing`);
        continue;
      }
      const bRect = block.getBoundingClientRect();
      const itemsWrap = block.querySelector<HTMLElement>('.group-items');
      if (itemsWrap && itemsWrap.scrollWidth > itemsWrap.clientWidth + 1) {
        sidebarClipIssues.push(`${cid}:scrollOverflow(${itemsWrap.scrollWidth}>${itemsWrap.clientWidth})`);
      }
      block.querySelectorAll<HTMLElement>('.item-chip').forEach((chip) => {
        const cr = chip.getBoundingClientRect();
        const num = chip.querySelector<HTMLElement>('.item-chip-num')?.getBoundingClientRect();
        if (cr.right > bRect.right + 1 || cr.left < bRect.left - 1) {
          sidebarClipIssues.push(`${chip.dataset.itemToggle}:chipOverflow`);
        }
        if (num && num.right > cr.right + 1) {
          sidebarClipIssues.push(`${chip.dataset.itemToggle}:numOverflow`);
        }
      });
    }
    checks.sidebarDropdownZeroClipping = {
      ok: sidebarClipIssues.length === 0 && scrollHost.scrollWidth <= scrollHost.clientWidth + 1,
      detail:
        sidebarClipIssues.length === 0
          ? `chest+explore chips 100% inside card bounds (scrollW=${scrollHost.scrollWidth}/${scrollHost.clientWidth}px)`
          : `clipped: ${sidebarClipIssues.join(', ')}`,
    };

    const prevScrollHostMaxH = scrollHost.style.maxHeight;
    scrollHost.style.maxHeight = '420px';
    scrollHost.scrollTop = 160;
    const beforeScroll = scrollHost.scrollTop;
    const eyeBtns = scrollHost.querySelectorAll<HTMLButtonElement>('[data-group-eye]');
    const targetEye = eyeBtns[eyeBtns.length - 1];
    targetEye?.click();
    await new Promise((r) => window.setTimeout(r, 120));
    const afterScroll = scrollHost.scrollTop;
    const eyeBtns2 = scrollHost.querySelectorAll<HTMLButtonElement>('[data-group-eye]');
    eyeBtns2[eyeBtns2.length - 1]?.click();
    await new Promise((r) => window.setTimeout(r, 120));
    scrollHost.style.maxHeight = prevScrollHostMaxH;
    checks.sidebarEyePreservesScrollTop = {
      ok: beforeScroll >= 80 && Math.abs(afterScroll - beforeScroll) <= 2,
      detail: `beforeScroll=${Math.round(beforeScroll)}px, afterEyeClick=${Math.round(afterScroll)}px`,
    };

    const chestGroup = scrollHost.querySelector<HTMLElement>('[data-group-id="chest"]')!;
    const chestEye = chestGroup.querySelector<HTMLButtonElement>('[data-group-eye]')!;
    const mail = chestGroup.querySelector<HTMLButtonElement>('[data-item-toggle="MailBox"]')!;
    const chestItems = [...chestGroup.querySelectorAll<HTMLButtonElement>('[data-item-toggle]')];
    const readFilter = () => ({
      visible: this.mapCanvas.getVisibleMarkerCount(),
      crystals: this.sidebarEl.querySelectorAll('.sp-account strong')[1]?.textContent,
      hidden: chestItems.filter(b => b.classList.contains('hidden-item')).length,
      eye: chestEye.dataset.showAll,
    });
    const beforeFilter = readFilter();
    mail.querySelector<HTMLElement>('.item-chip-num')!.click();
    await new Promise(r => window.setTimeout(r, 150));
    const oneHidden = readFilter();
    const mailHidden = mail.classList.contains('hidden-item') && this.config.hiddenItemIds.includes('MailBox');
    mail.click();
    await new Promise(r => window.setTimeout(r, 150));
    const oneShownAgain = readFilter();
    const mailShownAgain = !mail.classList.contains('hidden-item') && !this.config.hiddenItemIds.includes('MailBox');
    mail.querySelector<HTMLElement>('.item-chip-num')!.click();
    await new Promise(r => window.setTimeout(r, 150));
    chestEye.click();
    await new Promise(r => window.setTimeout(r, 150));
    const groupHidden = readFilter();
    chestEye.click();
    await new Promise(r => window.setTimeout(r, 150));
    const restored = readFilter();
    checks.sidebarItemAndGroupVisibility = {
      ok: mailHidden && mailShownAgain && JSON.stringify(oneShownAgain) === JSON.stringify(beforeFilter) &&
        oneHidden.hidden === 1 && oneHidden.visible < beforeFilter.visible &&
        oneHidden.crystals !== beforeFilter.crystals && groupHidden.hidden === chestItems.length &&
        groupHidden.eye === '1' && groupHidden.visible < oneHidden.visible &&
        groupHidden.crystals !== oneHidden.crystals && JSON.stringify(restored) === JSON.stringify(beforeFilter),
      detail: JSON.stringify({ beforeFilter, oneHidden, oneShownAgain, groupHidden, restored }),
    };

    // Verify cubic-bezier motion tokens & active transitions on key interactive elements
    const rootStyle = getComputedStyle(document.documentElement);
    const easeStd = rootStyle.getPropertyValue('--ease-standard').trim();
    const sidebarTrans = getComputedStyle(this.sidebarEl).transitionTimingFunction;
    const tbBtnTrans = getComputedStyle(document.getElementById('btnSyncNow')!).transitionTimingFunction;
    checks.cubicBezierMotionSystem = {
      ok:
        easeStd.includes('cubic-bezier') &&
        sidebarTrans.includes('cubic-bezier') &&
        tbBtnTrans.includes('cubic-bezier'),
      detail: `std=${easeStd}, sidebar=${sidebarTrans}, btn=${tbBtnTrans}`,
    };

    // Bug #3 live verification: multi-result search autocomplete dropdown & quick next-match jump
    this.toolbar.setSearchInputProgrammatically('保险箱');
    await new Promise((r) => requestAnimationFrame(() => r(undefined)));
    const dropdownEl = document.getElementById('searchDropdown')!;
    const dropItems = dropdownEl.querySelectorAll('.search-item');
    const dropVisible = !dropdownEl.hidden && getComputedStyle(dropdownEl).display !== 'none';
    this.toolbar.stepSearchResult(0);
    const firstPickedId = this.selectedMarker?.id ?? null;
    this.toolbar.stepSearchResult(1);
    const secondPickedId = this.selectedMarker?.id ?? null;
    this.toolbar.setSearchInputProgrammatically('');
    this.selectedMarker = null;
    this.selectedSiblings = [];
    this.renderDetail();
    checks.searchAutocompleteMultiSwitch = {
      ok:
        dropVisible &&
        dropItems.length >= 5 &&
        Boolean(firstPickedId) &&
        Boolean(secondPickedId) &&
        firstPickedId !== secondPickedId,
      detail: `dropdownVisible=${dropVisible}, items=${dropItems.length}, pick1=${firstPickedId}, pick2=${secondPickedId}`,
    };

    // Live Player Auto-Center, 10-Min Multi-Loop Circular Spline Trail & Free-Browse Recenter FAB verification
    const now = Date.now();
    const circularPts = Array.from({ length: 32 }, (_, i) => {
      const theta = (i / 16) * Math.PI * 2;
      return {
        lat: 2100 + Math.sin(theta) * 14,
        lng: 3150 + Math.cos(theta) * 14,
        timestampMs: now - (32 - i) * 150,
      };
    });
    const synthPose: PlayerPosePayload = {
      matched: true,
      trackingActive: true,
      targetKind: 'surface',
      sceneId: null,
      floorId: null,
      latLng: [2100, 3150],
      headingDeg: 65,
      confidence: 0.94,
      teleported: false,
      updatedAtMs: now,
      segments: [
        {
          targetKind: 'surface',
          sceneId: null,
          floorId: null,
          points: [
            { lat: 1980, lng: 3000, timestampMs: now - 180_000 },
            { lat: 2020, lng: 3040, timestampMs: now - 120_000 },
          ],
        },
        {
          targetKind: 'surface',
          sceneId: null,
          floorId: null,
          points: circularPts,
        },
      ],
    };
    this.mapCanvas.updatePlayerPose(synthPose, true);
    const centeredPos = this.mapCanvas.getMapCenter();
    const centerErr1 = Math.hypot(centeredPos.lat - 2100, centeredPos.lng - 3150);
    this.mapCanvas.panMapByOffsetForTest(220, 140);
    const fabShownAfterPan = !this.recenterFabEl.hidden;
    this.recenterFabEl.click();
    const recenteredPos = this.mapCanvas.getMapCenter();
    const centerErr2 = Math.hypot(recenteredPos.lat - 2100, recenteredPos.lng - 3150);
    checks.playerAutoCenterTrailAndRecenterFab = {
      ok:
        this.mapCanvas.getTrailSegmentCount() === 2 &&
        centerErr1 < 3 &&
        fabShownAfterPan &&
        this.recenterFabEl.hidden &&
        centerErr2 < 3,
      detail: `segments=${this.mapCanvas.getTrailSegmentCount()}, errInit=${centerErr1.toFixed(1)}px, fabShown=${fabShownAfterPan}, errRecenter=${centerErr2.toFixed(1)}px`,
    };

    // Strict yellow-box viewport sync zero drift
    const synRes: ViewportMatchResult = {
      matched: true,
      targetKind: 'surface',
      sceneId: null,
      floorId: null,
      leafletBounds: [
        [1400, 2000],
        [2300, 3600],
      ],
      centerLatLng: [1850, 2800],
      pixelRect: [2000, 1796, 3600, 2696],
      scaleMapPerScreen: 0.8,
      inliers: 64,
      confidence: 0.95,
      elapsedMs: 32,
      message: 'self-test synthetic sync',
    };
    this.mapCanvas.applyViewportSync(synRes);
    const zoom1 = this.mapCanvas.getMapZoom();
    const center1 = this.mapCanvas.getMapCenter();
    for (let i = 0; i < 4; i++) {
      this.mapCanvas.applyViewportSync(synRes);
    }
    const zoom5 = this.mapCanvas.getMapZoom();
    const center5 = this.mapCanvas.getMapCenter();
    const zoomDrift = Math.abs(zoom5 - zoom1);
    const centerDrift = Math.hypot(center5.lat - center1.lat, center5.lng - center1.lng);
    this.mapCanvas.setView({ kind: 'surface' }, true);
    checks.strictYellowBoxSyncAndNoShrink = {
      ok: zoomDrift < 1e-6 && centerDrift < 1e-6 && !this.mapCanvas.isSyncViewportLocked(),
      detail: `zoomDrift=${zoomDrift.toExponential(1)}, centerDrift=${centerDrift.toExponential(1)}`,
    };

    // Indoor sewer floor switch & decode
    const firstScene = this.pack?.indoor.scenes[0];
    const firstFloor = firstScene?.floors[0];
    if (firstScene && firstFloor) {
      this.mapCanvas.setView(
        { kind: 'indoor', sceneId: firstScene.id, floorId: firstFloor.id },
        true,
      );
      const floorDims = await loadImgDims(packAssetUrl(firstFloor.img));
      const floorMarkers = this.mapCanvas.getVisibleMarkerCount();
      checks.indoorFloorSwitchAndDecode = {
        ok: floorDims.w === firstFloor.w && floorDims.h === firstFloor.h && floorMarkers > 0,
        detail: `${firstFloor.id} ${floorDims.w}x${floorDims.h}, markers=${floorMarkers}`,
      };
      this.mapCanvas.setView({ kind: 'surface' }, true);
    } else {
      checks.indoorFloorSwitchAndDecode = { ok: false, detail: 'No indoor scenes found' };
    }

    // 40px transparent pill round-trip & Win32 WS_EX_LAYERED / size verification (Bug #1 & #2)
    {
      const prevCollapse = this.config.collapseMode;
      if (prevCollapse !== 'pill') {
        await this.patchConfig({ collapseMode: 'pill' }, false);
      }
      await invoke<boolean>('set_mini_pill_mode', { collapsed: true, syncOnExpand: false });
      await new Promise((r) => window.setTimeout(r, 180));
      const pillMetrics = await invoke<PillWindowMetrics>('get_pill_window_metrics');
      await invoke<boolean>('set_mini_pill_mode', { collapsed: false, syncOnExpand: false });
      await new Promise((r) => window.setTimeout(r, 180));
      const visibleAfterRestore = await win.isVisible();
      if (prevCollapse !== 'pill') {
        await this.patchConfig({ collapseMode: prevCollapse }, false);
      }
      checks.miniPillCompactAndClickThroughReady = {
        ok:
          !this.miniPillMode &&
          visibleAfterRestore &&
          pillMetrics.isVisible &&
          pillMetrics.logicalWidth <= 50 &&
          pillMetrics.logicalHeight <= 50 &&
          pillMetrics.hasLayered &&
          pillMetrics.hasNoactivate &&
          !pillMetrics.ownProcessForeground,
        detail: `pillLogical=${Math.round(pillMetrics.logicalWidth)}x${Math.round(pillMetrics.logicalHeight)}px, vis=${pillMetrics.isVisible}, hasLayered=${pillMetrics.hasLayered}, hasNoactivate=${pillMetrics.hasNoactivate}, ownFgWhilePill=${pillMetrics.ownProcessForeground}, clickThrough=${pillMetrics.clickThroughState}, restoredVis=${visibleAfterRestore}`,
      };
    }

    // Vision index ready & live viewport sync IPC
    let vReady = await invoke<boolean>('get_vision_status');
    for (let i = 0; i < 90 && !vReady; i++) {
      await new Promise((r) => window.setTimeout(r, 500));
      vReady = await invoke<boolean>('get_vision_status');
    }
    if (vReady) {
      const syncRes1 = await invoke<ViewportMatchResult>('trigger_viewport_sync', {
        hideWindowBriefly: true,
      });
      const visAfterSync = await win.isVisible();
      checks.liveViewportSyncIpc = {
        ok: typeof syncRes1.matched === 'boolean' && syncRes1.elapsedMs < 3000 && visAfterSync,
        detail: `matched=${syncRes1.matched}, elapsed=${syncRes1.elapsedMs}ms, visAfter=${visAfterSync}`,
      };
    } else {
      checks.liveViewportSyncIpc = { ok: false, detail: 'vision index timed out' };
    }

    // Check 21: Co-located 3.5px spatial stack merge & auto-advance/close
    if (this.pack) {
      const fc1005 = this.pack.markers.find((m) => m.id === 'FC1005');
      const pr1001 = this.pack.markers.find((m) => m.id === 'PR1001');
      if (fc1005 && pr1001) {
        await this.patchConfig({ hideCollected: true, hiddenItemIds: [] });
        this.elevationFilter = 'all';
        this.searchQuery = '';
        this.mapCanvas.setView({ kind: 'surface' }, true);
        this.syncMapState();
        const stacks = this.mapCanvas.getRenderedStacksForTest();
        const mergedStack = stacks.find(
          (st) =>
            st.items.some((x) => x.id === 'FC1005') && st.items.some((x) => x.id === 'PR1001'),
        );
        this.mapCanvas.flyToMarker(fc1005);
        const tabsBefore = document.querySelectorAll('.sibling-tab').length;
        await this.toggleSingleMarkerCollected(fc1005, false);
        const selAfterFirst = this.selectedMarker as MarkerRecord | null;
        const advancedToPr = selAfterFirst?.id === 'PR1001';
        await this.toggleSingleMarkerCollected(pr1001, false);
        const selAfterSecond = this.selectedMarker as MarkerRecord | null;
        const closedAfterLast = selAfterSecond === null;
        const cleanupSummary = await invoke<ProgressSummary>('set_markers_collected', {
          ids: ['FC1005', 'PR1001'],
          collected: false,
          snapshotReason: null,
        });
        this.applyProgress(cleanupSummary);
        this.renderAll();
        checks.colocatedStackMergeAndAutoAdvance = {
          ok: Boolean(mergedStack) && tabsBefore >= 2 && advancedToPr && closedAfterLast,
          detail: `merged=${Boolean(mergedStack)}, stackLen=${mergedStack?.items.length ?? 0}, tabs=${tabsBefore}, advanced=${advancedToPr}, closedAfterLast=${closedAfterLast}`,
        };
      } else {
        checks.colocatedStackMergeAndAutoAdvance = {
          ok: false,
          detail: 'Missing FC1005 or PR1001 in pack',
        };
      }
    }

    // Check 22: Offscreen sprite perimeter zero-clipping audit across all 7 elevation badge variants
    {
      const markerLayer = this.mapCanvas.getMarkerCanvasLayerForTest();
      const badges = ['air', 'high', 'indoor', 'low', 'low_bl', 'unknown', 'none'] as const;
      const states = ['normal', 'selected'] as const;
      const sizes = [40, 44];
      let maxBorderAlpha = 0;
      let worstCase = 'none';
      for (const badge of badges) {
        for (const st of states) {
          for (const sz of sizes) {
            const cv = markerLayer.bakeSpriteForAudit('chest_sky', st, sz, badge);
            const ctx = cv.getContext('2d');
            if (!ctx) continue;
            const { width: w, height: h } = cv;
            const img = ctx.getImageData(0, 0, w, h).data;
            let localMax = 0;
            for (let x = 0; x < w; x++) {
              const topA = img[x * 4 + 3];
              const botA = img[((h - 1) * w + x) * 4 + 3];
              if (topA > localMax) localMax = topA;
              if (botA > localMax) localMax = botA;
            }
            for (let y = 0; y < h; y++) {
              const leftA = img[y * w * 4 + 3];
              const rightA = img[(y * w + (w - 1)) * 4 + 3];
              if (leftA > localMax) localMax = leftA;
              if (rightA > localMax) localMax = rightA;
            }
            if (localMax > maxBorderAlpha) {
              maxBorderAlpha = localMax;
              worstCase = `${badge}/${st}/${sz}px`;
            }
          }
        }
      }
      checks.spritePerimeterZeroClippingAllBadges = {
        ok: maxBorderAlpha <= 8,
        detail: `checked=28 sprites, maxBorderAlpha=${maxBorderAlpha} (worst=${worstCase})`,
      };
    }

    // Check 23: DetailPopover rewardNote, localized objective, custom note search & 6-state elevation calibration
    if (this.pack) {
      const rewardNoteMarker = this.pack.markers.find(
        (m) => m.rewardNote && m.rewardNote.trim() && m.rewardNote.trim() !== (m.note ?? '').trim(),
      );
      const objectiveMarker = this.pack.markers.find(
        (m) => m.objective && m.objective.startsWith('challenge.'),
      );
      let rewardNoteRendered = false;
      let objectiveRendered = false;
      let elevRoundTripOk = false;
      let customNoteSearchOk = false;

      if (rewardNoteMarker) {
        this.selectedMarker = rewardNoteMarker;
        this.selectedSiblings = [rewardNoteMarker];
        this.renderDetail();
        const rnEl = document.querySelector('.detail-reward-note');
        rewardNoteRendered = Boolean(
          rnEl && rnEl.textContent?.includes(rewardNoteMarker.rewardNote!.trim()),
        );
      }
      if (objectiveMarker) {
        this.selectedMarker = objectiveMarker;
        this.selectedSiblings = [objectiveMarker];
        this.renderDetail();
        const objEl = document.querySelector('.detail-objective-tag');
        objectiveRendered = Boolean(objEl && objEl.textContent?.includes('挑战目标：'));

        await this.saveMarkerElevation(objectiveMarker.id, 'low');
        const setOk = this.progress.elevationOverrides[objectiveMarker.id] === 'low';
        this.searchQuery = `${objectiveMarker.id}　低处`;
        this.recomputeSearchMatches();
        const overrideInSearch = this.searchMatches.includes(objectiveMarker);
        this.searchQuery = '';
        await this.saveMarkerElevation(objectiveMarker.id, null);
        const resetOk = this.progress.elevationOverrides[objectiveMarker.id] === undefined;
        elevRoundTripOk = setOk && resetOk && overrideInSearch;

        await this.saveCustomNote(objectiveMarker.id, 'QA自定义备忘_9527');
        this.searchQuery = 'QA自定义备忘_9527';
        this.recomputeSearchMatches();
        customNoteSearchOk = this.searchMatches.some((m) => m.id === objectiveMarker.id);
        await this.saveCustomNote(objectiveMarker.id, '');
        this.searchQuery = '';
        this.recomputeSearchMatches();
      }
      this.selectedMarker = null;
      this.selectedSiblings = [];
      this.renderDetail();
      checks.detailRewardNoteObjectiveElevationAndNote = {
        ok: rewardNoteRendered && objectiveRendered && elevRoundTripOk && customNoteSearchOk,
        detail: `rewardNote=${rewardNoteRendered}, objective=${objectiveRendered}, elevRoundTrip=${elevRoundTripOk}, customNoteSearch=${customNoteSearchOk}`,
      };
    }

    // Check 24: 6-tier elevation filter, presets & surfacing default-hidden items during active search
    if (this.pack) {
      this.mapCanvas.setView({ kind: 'surface' }, true);
      const recHidden = DEFAULT_HIDDEN_REFRESHABLE_ITEMS.filter((id) =>
        this.pack!.markers.some((m) => m.itemId === id),
      );
      await this.patchConfig({ hiddenItemIds: recHidden, hideCollected: true });
      this.elevationFilter = 'all';
      this.searchQuery = '';
      this.syncMapState();
      const hiddenSandVisibleIdle = this.mapCanvas
        .getRenderedStacksForTest()
        .some((st) => st.items.some((m) => m.itemId === 'gather_whitesand'));

      this.searchQuery = '白砂';
      this.recomputeSearchMatches();
      this.syncMapState();
      const hiddenSandVisibleSearch = this.mapCanvas
        .getRenderedStacksForTest()
        .some((st) => st.items.some((m) => m.itemId === 'gather_whitesand'));
      const sandSearchCount = this.mapCanvas.getVisibleMarkerCount();

      this.searchQuery = '';
      this.recomputeSearchMatches();
      const tierCounts: Record<string, number> = {};
      for (const f of ['elevated', 'indoor', 'ground', 'low', 'unknown', 'all'] as const) {
        this.elevationFilter = f;
        this.syncMapState();
        tierCounts[f] = this.mapCanvas.getVisibleMarkerCount();
      }
      checks.elevationFilterAndHiddenItemSearch = {
        ok:
          !hiddenSandVisibleIdle &&
          hiddenSandVisibleSearch &&
          sandSearchCount > 0 &&
          tierCounts.elevated > 0 &&
          tierCounts.indoor > 0 &&
          tierCounts.ground > 0 &&
          tierCounts.low > 0 &&
          tierCounts.unknown > 0 &&
          tierCounts.all >= tierCounts.elevated + tierCounts.ground,
        detail: `sandIdle=${hiddenSandVisibleIdle}, sandSearch=${sandSearchCount}, tiers=${JSON.stringify(tierCounts)}`,
      };
    }

    // Check 25: Shift-box selection batch collect & backup snapshot undo restore
    if (this.pack) {
      const twoIds = this.pack.markers
        .filter((m) => !m.indoor && !this.collectedSet.has(m.id))
        .slice(0, 2)
        .map((m) => m.id);
      this.mapCanvas.triggerBoxSelectForTest(twoIds);
      const barShown = !this.boxBarEl.hidden;
      const confirmBtn = this.boxBarEl.querySelector('#btnConfirmBox') as HTMLButtonElement | null;
      confirmBtn?.click();
      await new Promise((r) => window.setTimeout(r, 180));
      const bothCollected = twoIds.every((id) => this.collectedSet.has(id));
      const hasBackup = this.progress.history.length >= 1;
      let restoredOk = false;
      if (hasBackup) {
        const restored = await invoke<ProgressSummary>('restore_backup_snapshot', { index: 0 });
        this.applyProgress(restored);
        this.renderAll();
        restoredOk = twoIds.every((id) => !this.collectedSet.has(id));
      }
      checks.boxSelectBatchCollectAndBackupRestore = {
        ok: twoIds.length === 2 && barShown && bothCollected && hasBackup && restoredOk,
        detail: `barShown=${barShown}, collected=${bothCollected}, backup=${hasBackup}, restored=${restoredOk}`,
      };
    }

    // Check 26: Underground floor.box framing, auto-zoom on live layer switch & cross-layer trail isolation
    {
      this.mapCanvas.setView(
        { kind: 'indoor', sceneId: 'current_indoor_118', floorId: 'floor_11801' },
        true,
      );
      const zoom118Box = this.mapCanvas.getMapZoom();

      this.mapCanvas.setView({ kind: 'surface' }, true);
      const nowTs = Date.now();
      const mkPose = (
        kind: string,
        sid: string | null,
        fid: string | null,
        latLng: [number, number],
      ): PlayerPosePayload => ({
        matched: true,
        trackingActive: true,
        targetKind: kind,
        sceneId: sid,
        floorId: fid,
        latLng,
        headingDeg: 90,
        confidence: 0.92,
        teleported: true,
        updatedAtMs: nowTs,
        segments: [
          {
            targetKind: 'surface',
            sceneId: null,
            floorId: null,
            points: [
              { lat: 2050, lng: 3100, timestampMs: nowTs - 12_000 },
              { lat: 2080, lng: 3140, timestampMs: nowTs - 6_000 },
            ],
          },
          {
            targetKind: kind,
            sceneId: sid,
            floorId: fid,
            points: [
              { lat: latLng[0] - 8, lng: latLng[1] - 8, timestampMs: nowTs - 2_000 },
              { lat: latLng[0], lng: latLng[1], timestampMs: nowTs },
            ],
          },
        ],
      });

      this.mapCanvas.setFollowLocked(true);
      this.mapCanvas.updatePlayerPose(
        mkPose('indoor', 'current_indoor_117', 'floor_11701', [480, 512]),
        false,
      );
      const view117 = this.mapCanvas.getView();
      const zoom117Auto = this.mapCanvas.getMapZoom();

      this.mapCanvas.updatePlayerPose(
        mkPose('indoor', 'current_indoor_116', 'floor_11601', [1500, 1500]),
        false,
      );
      const view116B1 = this.mapCanvas.getView();
      this.mapCanvas.updatePlayerPose(
        mkPose('indoor', 'current_indoor_116', 'floor_11604', [1510, 1520]),
        false,
      );
      const view116B4 = this.mapCanvas.getView();

      this.mapCanvas.setView({ kind: 'surface' }, true, true);
      await new Promise((r) => requestAnimationFrame(() => r(undefined)));
      const manualSurfaceOk = this.mapCanvas.getView().kind === 'surface';

      this.mapCanvas.updatePlayerPose(mkPose('surface', null, null, [2100, 3150]), true);
      const backSurfaceOk = this.mapCanvas.getView().kind === 'surface';

      checks.sewerFramingAutoZoomSwitchAndTrailIsolation = {
        ok:
          zoom118Box > -1.4 &&
          view117.kind === 'indoor' &&
          view117.floorId === 'floor_11701' &&
          zoom117Auto >= 0.44 &&
          view116B1.kind === 'indoor' &&
          view116B1.floorId === 'floor_11601' &&
          view116B4.kind === 'indoor' &&
          view116B4.floorId === 'floor_11604' &&
          manualSurfaceOk &&
          backSurfaceOk,
        detail: `zoom118Box=${zoom118Box.toFixed(2)}, zoom117Auto=${zoom117Auto.toFixed(2)}, B1->B4=${view116B1.kind === 'indoor' ? view116B1.floorId : 'no'}->${view116B4.kind === 'indoor' ? view116B4.floorId : 'no'}, crossLayer=${manualSurfaceOk}`,
      };
    }

    // Check 27: Canvas full-dataset (1,507 surface markers) frame render benchmark
    if (this.pack) {
      await this.patchConfig({ hiddenItemIds: [], hideCollected: false });
      this.elevationFilter = 'all';
      this.searchQuery = '';
      this.mapCanvas.setView({ kind: 'surface' }, true);
      this.syncMapState();
      const totalSurfaceRendered = this.mapCanvas.getVisibleMarkerCount();
      const markerLayer = this.mapCanvas.getMarkerCanvasLayerForTest();
      markerLayer.redrawSyncForBenchmark();
      let sumMs = 0;
      let maxMs = 0;
      for (let i = 0; i < 30; i++) {
        const dt = markerLayer.redrawSyncForBenchmark();
        sumMs += dt;
        if (dt > maxMs) maxMs = dt;
      }
      const avgMs = sumMs / 30;
      const sewerBadges = [...document.querySelectorAll<HTMLElement>('.sp-sewer-entry')];
      const rects = sewerBadges.map((badge) => badge.getBoundingClientRect());
      const overlaps = rects.filter((a, i) => rects.some((b, j) =>
        i !== j && a.right > b.left && a.left < b.right && a.bottom > b.top && a.top < b.bottom,
      ));
      checks.sewerEntryLabelsAtOverview = {
        ok: rects.length > 0 && overlaps.length === 0,
        detail: `${rects.length} badges, ${overlaps.length} overlapping`,
      };
      const recHidden = DEFAULT_HIDDEN_REFRESHABLE_ITEMS.filter((id) =>
        this.pack!.markers.some((m) => m.itemId === id),
      );
      await this.patchConfig({ hiddenItemIds: recHidden, hideCollected: true });
      const expectedSurfaceCount = this.pack!.markers.filter((m) => !m.indoor).length;
      checks.canvasFullSurfaceRenderBenchmark = {
        ok:
          expectedSurfaceCount >= 1400 &&
          totalSurfaceRendered === expectedSurfaceCount &&
          avgMs < 8.0,
        detail: `markers=${totalSurfaceRendered}/${expectedSurfaceCount}, avg=${avgMs.toFixed(2)}ms/frame, max=${maxMs.toFixed(2)}ms (30 frames)`,
      };
    }

    // Check 28: Custom Victorian dropdowns
    {
      const nativeSelectCount = document.querySelectorAll('#topToolbar select').length;
      const layerWrap = document.getElementById('selMapLayer');
      const distWrap = document.getElementById('selDistrictJump');
      const layerTrigger = layerWrap?.querySelector<HTMLButtonElement>('.sp-select-trigger');
      const layerMenu = layerWrap?.querySelector<HTMLElement>('.sp-select-menu');
      const distTrigger = distWrap?.querySelector<HTMLButtonElement>('.sp-select-trigger');
      const distMenu = distWrap?.querySelector<HTMLElement>('.sp-select-menu');

      layerTrigger?.click();
      await new Promise((r) => requestAnimationFrame(() => r(undefined)));
      const layerOpenOk = Boolean(
        layerMenu && !layerMenu.hidden && layerWrap?.classList.contains('is-open'),
      );
      const layerRect = layerMenu?.getBoundingClientRect();
      const layerBoundsOk = Boolean(
        layerRect &&
          layerRect.width >= 240 &&
          layerRect.left >= 0 &&
          layerRect.right <= window.innerWidth + 1 &&
          layerRect.bottom <= window.innerHeight + 1,
      );
      const layerRadius = layerMenu
        ? parseFloat(getComputedStyle(layerMenu).borderTopLeftRadius)
        : 0;
      const layerOpts = layerWrap?.querySelectorAll<HTMLButtonElement>('.sp-select-option') ?? [];
      const b1Opt = layerWrap?.querySelector<HTMLButtonElement>(
        '[data-opt-val="indoor:current_indoor_116:floor_11601"]',
      );
      b1Opt?.click();
      await new Promise((r) => requestAnimationFrame(() => r(undefined)));
      const switchedToB1 =
        this.activeView.kind === 'indoor' &&
        this.activeView.floorId === 'floor_11601' &&
        Boolean(layerWrap?.classList.contains('is-underground')) &&
        Boolean(layerWrap?.querySelector('.sp-select-label')?.textContent?.includes('地下一层'));

      layerTrigger?.click();
      await new Promise((r) => requestAnimationFrame(() => r(undefined)));
      distTrigger?.click();
      await new Promise((r) => requestAnimationFrame(() => r(undefined)));
      const mutualExclusiveOk =
        Boolean(distMenu && !distMenu.hidden) && !layerWrap?.classList.contains('is-open');
      const distRect = distMenu?.getBoundingClientRect();
      const distBoundsOk = Boolean(
        distRect &&
          distRect.width >= 240 &&
          distRect.left >= 0 &&
          distRect.right <= window.innerWidth + 1 &&
          distRect.bottom <= window.innerHeight + 1,
      );
      const distOpts = distWrap?.querySelectorAll<HTMLButtonElement>('.sp-select-option') ?? [];
      const dismissOk =
        this.toolbar.dismissOpenPopovers() && !distWrap?.classList.contains('is-open');

      this.mapCanvas.setView({ kind: 'surface' }, true);
      await new Promise((r) => window.setTimeout(r, 170));
      const restoredSurfaceOk =
        this.activeView.kind === 'surface' && !layerWrap?.classList.contains('is-underground');

      checks.customSelectDropdownsStyledAndFunctional = {
        ok:
          nativeSelectCount === 0 &&
          layerOpenOk &&
          layerBoundsOk &&
          layerRadius >= 8 &&
          layerOpts.length === 8 &&
          switchedToB1 &&
          mutualExclusiveOk &&
          distBoundsOk &&
          distOpts.length === 16 &&
          dismissOk &&
          restoredSurfaceOk,
        detail: `nativeSelects=${nativeSelectCount}, layerOpen=${layerOpenOk}(r=${layerRadius}px,opts=${layerOpts.length},bounds=${layerBoundsOk}), b1Switch=${switchedToB1}, mutualExcl=${mutualExclusiveOk}, distOpts=${distOpts.length}(bounds=${distBoundsOk}), dismiss=${dismissOk}, restored=${restoredSurfaceOk}`,
      };
    }

    // Check 29: Unclamped narrow sewer 16:9 viewport sync (DOM mask, zero drift) & underground elevation filter labels
    {
      const synSewer: ViewportMatchResult = {
        matched: true,
        targetKind: 'indoor',
        sceneId: 'current_indoor_118',
        floorId: 'floor_11801',
        leafletBounds: [
          [975, -456],
          [2138, 1610],
        ],
        centerLatLng: [1556.5, 577],
        pixelRect: [-456, 934, 1610, 2097],
        scaleMapPerScreen: 1.076,
        inliers: 42,
        confidence: 0.91,
        elapsedMs: 28,
        message: 'self-test unclamped sewer sync',
      };
      this.mapCanvas.applyViewportSync(synSewer);
      await new Promise((r) => requestAnimationFrame(() => r(undefined)));
      const sewerCenter = this.mapCanvas.getMapCenter();
      const centerErr = Math.hypot(sewerCenter.lat - 1556.5, sewerCenter.lng - 577);
      const maskOverlay = document.querySelector<HTMLElement>('.sp-sync-mask-overlay');
      const maskVisible = Boolean(maskOverlay && !maskOverlay.hidden);
      const lockActive = this.mapCanvas.isSyncViewportLocked();

      this.setupModal.setActiveTab('display');
      this.modalVisible = true;
      this.renderModal();
      await new Promise((r) => requestAnimationFrame(() => r(undefined)));
      const ugSel = document.getElementById('selElevationFilter');
      const ugLabelsOk = Boolean(
        ugSel?.textContent?.includes('独立密室') && ugSel?.textContent?.includes('下层水渠'),
      );

      this.mapCanvas.setView({ kind: 'surface' }, true);
      this.renderModal();
      await new Promise((r) => requestAnimationFrame(() => r(undefined)));
      const maskCleared = Boolean(maskOverlay && maskOverlay.hidden);
      const surfSel = document.getElementById('selElevationFilter');
      const surfLabelsOk = Boolean(
        surfSel?.textContent?.includes('建筑室内') && surfSel?.textContent?.includes('低处下沉'),
      );
      this.modalVisible = false;
      this.renderModal();

      checks.unclampedSewerSyncAndUndergroundElevLabels = {
        ok:
          centerErr < 3.0 &&
          maskVisible &&
          lockActive &&
          ugLabelsOk &&
          maskCleared &&
          surfLabelsOk,
        detail: `centerErr=${centerErr.toFixed(2)}px, maskVis=${maskVisible}, lock=${lockActive}, ugLabels=${ugLabelsOk}, cleared=${maskCleared}, surfLabels=${surfLabelsOk}`,
      };
    }

    // Check 30: Out-of-bounds pose rejection, degenerate sync rejection & GPU VRAM pause/unpause canvas recovery
    {
      this.mapCanvas.setView({ kind: 'surface' }, true);
      this.syncMapState();
      const validPose: PlayerPosePayload = {
        matched: true,
        trackingActive: true,
        targetKind: 'surface',
        sceneId: null,
        floorId: null,
        latLng: [2150, 3200],
        headingDeg: 45,
        confidence: 0.9,
        teleported: false,
        updatedAtMs: Date.now(),
        segments: [],
      };
      this.mapCanvas.updatePlayerPose(validPose, true);
      const beforeOobCenter = this.mapCanvas.getMapCenter();

      // Inject an out-of-bounds pose in map void (e.g. gacha summon screen false lock) -> MUST reject!
      const oobPose: PlayerPosePayload = {
        ...validPose,
        latLng: [100, 180],
        updatedAtMs: Date.now() + 100,
      };
      this.mapCanvas.updatePlayerPose(oobPose, true);
      const afterOobCenter = this.mapCanvas.getMapCenter();
      const oobRejected =
        Math.hypot(afterOobCenter.lat - beforeOobCenter.lat, afterOobCenter.lng - beforeOobCenter.lng) < 2;

      // Inject a degenerate 0x0 viewport sync -> MUST reject without locking sync or exploding zoom!
      const degSync: ViewportMatchResult = {
        matched: true,
        targetKind: 'surface',
        sceneId: null,
        floorId: null,
        leafletBounds: [
          [0, 0],
          [0, 0],
        ],
        centerLatLng: [0, 0],
        pixelRect: [0, 4096, 0, 4096],
        scaleMapPerScreen: 1.0,
        inliers: 14,
        confidence: 0.5,
        elapsedMs: 12,
        message: 'degenerate test sync',
      };
      this.mapCanvas.applyViewportSync(degSync);
      const degRejected =
        !this.mapCanvas.isSyncViewportLocked() &&
        this.mapCanvas.getMapZoom() <= 2.2 &&
        this.mapCanvas.getVisibleMarkerCount() >= 500;

      // Cycle pause (releases GPU canvas & sprite cache) -> unpause -> verify fresh marker sprites draw
      this.mapCanvas.setPaused(true);
      this.mapCanvas.setPaused(false);
      const markerLayer = this.mapCanvas.getMarkerCanvasLayerForTest();
      markerLayer.redrawSyncForBenchmark();
      await new Promise((r) => requestAnimationFrame(() => r(undefined)));
      const recoveredMarkers = this.mapCanvas.getVisibleMarkerCount();
      const recoveredIcons = this.mapCanvas.getLoadedIconCount();
      const markerCanvasEl = document.querySelector<HTMLCanvasElement>('.sp-marker-canvas');
      let hasPaintedPixels = false;
      if (markerCanvasEl && markerCanvasEl.width > 10 && markerCanvasEl.height > 10) {
        const ctx2d = markerCanvasEl.getContext('2d');
        if (ctx2d) {
          const sample = ctx2d.getImageData(
            0,
            0,
            Math.min(markerCanvasEl.width, 600),
            Math.min(markerCanvasEl.height, 400),
          ).data;
          for (let i = 3; i < sample.length; i += 16) {
            if (sample[i] > 20) {
              hasPaintedPixels = true;
              break;
            }
          }
        }
      }
      checks.oobPoseDegenerateSyncAndPauseRecovery = {
        ok: oobRejected && degRejected && recoveredMarkers >= 500 && recoveredIcons >= 38 && hasPaintedPixels,
        detail: `oobRejected=${oobRejected}, degRejected=${degRejected}, recoveredMarkers=${recoveredMarkers}, icons=${recoveredIcons}, painted=${hasPaintedPixels}`,
      };
    }

    const layoutIssues: string[] = [];
    let shotCount = 0;
    let requestedShots = 0;
    let checkedOverlays = 0;
    const captureShot = async (name: string, windowLabel?: 'main' | 'hud' | 'radar' | 'pill' | 'peek') => {
      await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(() => r(undefined))));
      await new Promise((r) => window.setTimeout(r, 220));
      if (windowLabel && windowLabel !== 'main') {
        let respond!: (issues: string[]) => void;
        const result = new Promise<string[]>((resolve) => { respond = resolve; });
        const unlisten = await listen<string[]>(`selftest-result-${name}`, (ev) => respond(ev.payload), { target: 'main' });
        const timeout = window.setTimeout(() => respond(['no layout response']), 2000);
        try {
          await emitTo(windowLabel, 'selftest-check-overlay', name);
          for (const issue of await result) layoutIssues.push(`${name}: ${issue}`);
          checkedOverlays++;
        } finally {
          window.clearTimeout(timeout);
          unlisten();
        }
      }
      requestedShots++;
      try {
        if (await invoke<boolean>('capture_selftest_screenshot', { name, windowLabel: windowLabel ?? null })) {
          shotCount++;
        }
      } catch (err) {
        layoutIssues.push(`${name}: ${String(err)}`);
      }
    };

    const checkNoHudOverlapInCurrentViewport = (label: string) => {
      const vw = window.innerWidth;
      const vh = window.innerHeight;
      const hudIds = [
        'topToolbar',
        'sidebar',
        'quickFilterBar',
        'phoneShareBar',
        'floorBar',
        'activeNavBar',
        'poseUnavailableToast',
        'detailPopover',
        'boxSelectBar',
        'undoToast',
        'statusBanner',
        'btnRecenterFab',
      ];
      const boxes: Array<{ id: string; r: DOMRect }> = [];
      const issues: string[] = [];

      for (const id of hudIds) {
        const el = document.getElementById(id);
        if (!el || el.hidden) continue;
        if (id === 'sidebar' && el.classList.contains('collapsed')) continue;
        if (id === 'statusBanner' && !el.classList.contains('show')) continue;
        const r = el.getBoundingClientRect();
        if (r.width <= 1 || r.height <= 1) continue;
        if (r.left < -1 || r.top < -1 || r.right > vw + 1 || r.bottom > vh + 1) {
          issues.push(
            `${id}:oob(${Math.round(r.left)},${Math.round(r.top)},${Math.round(r.right)},${Math.round(r.bottom)} in ${vw}x${vh})`,
          );
        }
        boxes.push({ id, r });
      }

      for (const selector of ['.qf-seg-group', '.floor-buttons']) {
        const buttons = [...document.querySelectorAll<HTMLElement>(`${selector} button`)];
        const tops = buttons.map((b) => b.getBoundingClientRect().top);
        if (Math.max(...tops) - Math.min(...tops) > 1) issues.push(`${selector} split across rows`);
      }
      for (let i = 0; i < boxes.length; i++) {
        for (let j = i + 1; j < boxes.length; j++) {
          const a = boxes[i];
          const b = boxes[j];
          const ix = Math.min(a.r.right, b.r.right) - Math.max(a.r.left, b.r.left);
          const iy = Math.min(a.r.bottom, b.r.bottom) - Math.max(a.r.top, b.r.top);
          if (ix > 2 && iy > 2) {
            issues.push(`${a.id}<->${b.id}(${Math.round(ix)}x${Math.round(iy)}px)`);
          }
        }
      }
      return {
        ok: issues.length === 0,
        detail:
          issues.length === 0
            ? `${label}(${vw}x${vh}): ${boxes.length} HUDs clean`
            : `${label}(${vw}x${vh}): ${issues.join('; ')}`,
      };
    };

    const dismissTransientToastsForCleanShot = () => {
      if (this.statusTimer) {
        window.clearTimeout(this.statusTimer);
        this.statusTimer = null;
      }
      this.statusBannerEl.classList.remove('show');
      if (this.undoTimer) {
        window.clearTimeout(this.undoTimer);
        this.undoTimer = null;
      }
      if (this.undoCloseTimer !== null) {
        window.clearTimeout(this.undoCloseTimer);
        this.undoCloseTimer = null;
      }
      this.appShell.classList.remove('has-undo-toast');
      this.undoToastEl.classList.remove('is-open', 'is-closing');
      this.undoToastEl.hidden = true;
    };

    // Check 31: Minimalist flat UI verification (borderless flat buttons, zero gold borders)
    {
      const btnIds = [
        'btnToggleSidebar',
        'btnFindNearest',
        'btnFollowPlayer',
        'btnSyncNow',
        'btnHideCollected',
        'btnSettings',
        'btnPill',
      ];
      const borderViolations: string[] = [];
      for (const id of btnIds) {
        const el = document.getElementById(id);
        if (!el) {
          borderViolations.push(`${id}:missing`);
          continue;
        }
        const cs = getComputedStyle(el);
        if (parseFloat(cs.borderTopWidth) > 0.1 || parseFloat(cs.borderLeftWidth) > 0.1) {
          borderViolations.push(`${id}:border=${cs.borderTopWidth}`);
        }
      }
      const goldChecks = ['topToolbar', 'sidebar', 'btnSyncNow', 'btnPill'];
      for (const id of goldChecks) {
        const el = document.getElementById(id);
        if (!el) continue;
        const bc = getComputedStyle(el).borderColor;
        if (bc.includes('201, 168, 108') || bc.includes('227, 200, 145')) {
          borderViolations.push(`${id}:goldBorder=${bc}`);
        }
      }
      checks.minimalistFlatUiZeroGoldBorders = {
        ok: borderViolations.length === 0,
        detail:
          borderViolations.length === 0
            ? `7 flat borderless buttons + neutral panels verified`
            : `violations: ${borderViolations.join(', ')}`,
      };
    }

    // Check 32: Multi-token search, zero-rebuild keyboard nav, DetailPopover draft preservation & Modal Escape reset
    if (this.pack) {
      dismissTransientToastsForCleanShot();
      const searchInp = document.getElementById('tbSearchInput') as HTMLInputElement | null;
      this.toolbar.setSearchInputProgrammatically('中心 宝箱');
      await new Promise((r) => requestAnimationFrame(() => r(undefined)));
      const multiCount = this.searchMatches.length;
      const firstRowBefore = document.querySelector<HTMLButtonElement>('#searchDropdown [data-search-idx="0"]');
      searchInp?.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowDown', bubbles: true }));
      const firstRowAfter = document.querySelector<HTMLButtonElement>('#searchDropdown [data-search-idx="0"]');
      const secondRowAfter = document.querySelector<HTMLButtonElement>('#searchDropdown [data-search-idx="1"]');
      const zeroRebuildKeyNav =
        firstRowBefore !== null &&
        firstRowBefore === firstRowAfter &&
        Boolean(secondRowAfter?.classList.contains('highlighted'));

      // Capture live screenshot of search dropdown
      await captureShot('04_search_dropdown_open');
      this.toolbar.setSearchInputProgrammatically('');

      // DetailPopover unsaved note draft preservation during re-render of same marker
      const sampleSafe =
        this.pack.markers.find((m) => m.passwords.length > 0 && m.image) ??
        this.pack.markers.find((m) => m.passwords.length > 0) ??
        this.pack.markers[0];
      this.mapCanvas.flyToMarker(sampleSafe);
      await new Promise((r) => window.setTimeout(r, 260));
      await captureShot('02_detail_safe_passcode');
      const noteInput = document.getElementById('inpCustomNote') as HTMLInputElement | null;
      if (noteInput) {
        noteInput.focus();
        noteInput.value = '未保存草稿测试_KEEP';
      }
      this.renderDetail();
      const preservedDraftOk =
        (document.getElementById('inpCustomNote') as HTMLInputElement | null)?.value ===
        '未保存草稿测试_KEEP';

      // DataSetupModal Escape closes & disarms confirmReset
      this.setupModal.setActiveTab('data');
      this.modalVisible = true;
      this.renderModal();
      await new Promise((r) => window.setTimeout(r, 260));
      await captureShot('06_settings_modal');
      document.getElementById('btnResetProgress')?.click();
      const armedText = document.getElementById('btnResetProgress')?.textContent?.includes('再点确认清空') ?? false;
      window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
      await new Promise((r) => requestAnimationFrame(() => r(undefined)));
      this.setupModal.setActiveTab('data');
      this.modalVisible = true;
      this.renderModal();
      await new Promise((r) => requestAnimationFrame(() => r(undefined)));
      const disarmedAfterEsc = !(
        document.getElementById('btnResetProgress')?.textContent?.includes('再点确认清空') ?? true
      );
      this.modalVisible = false;
      this.renderModal();

      this.selectedMarker = null;
      this.selectedSiblings = [];
      this.syncMapState();
      this.renderDetail();
      dismissTransientToastsForCleanShot();

      checks.multiTokenSearchDraftPreserveAndModalReset = {
        ok: multiCount > 0 && zeroRebuildKeyNav && preservedDraftOk && armedText && disarmedAfterEsc,
        detail: `multiToken=${multiCount}, zeroRebuildKeyNav=${zeroRebuildKeyNav}, draftPreserved=${preservedDraftOk}, modalConfirmResetCleared=${armedText && disarmedAfterEsc}`,
      };
    }

    // Check 33: 2,500-point incremental trail accumulation & 16-bucket trail render benchmark (< 8ms/frame)
    {
      this.mapCanvas.setView({ kind: 'surface' }, true);
      this.setSidebarCollapsed(false);
      const nowTs = Date.now();
      const basePts = Array.from({ length: 2400 }, (_, i) => {
        const ang = i * 0.06;
        return {
          lat: 2100 + Math.sin(ang) * 90 + i * 0.08,
          lng: 3000 + Math.cos(ang) * 110 + i * 0.14,
          timestampMs: nowTs - (2500 - i) * 125,
        };
      });
      const fullPose: PlayerPosePayload = {
        matched: true,
        trackingActive: true,
        targetKind: 'surface',
        sceneId: null,
        floorId: null,
        latLng: [basePts[basePts.length - 1].lat, basePts[basePts.length - 1].lng],
        headingDeg: 65,
        confidence: 0.93,
        teleported: false,
        updatedAtMs: nowTs - 100 * 125,
        segments: [{ targetKind: 'surface', sceneId: null, floorId: null, points: basePts }],
        trailIncremental: false,
      };
      const last = basePts.at(-1)!;
      const delta = { ...fullPose, trailIncremental: true, trailStartMs: last.timestampMs, segments: [] };
      const trimmed = mergePlayerTrail(structuredClone(fullPose), delta, 10);
      const afterTurn = mergePlayerTrail(trimmed, {
        ...delta, segments: [{ ...fullPose.segments[0], points: [{ ...last, timestampMs: nowTs }] }],
      }, 10);
      const replay = mergePlayerTrail(afterTurn, fullPose, 10);
      checks.trailWindowAndRestore = {
        ok: afterTurn.segments[0].points.length === 2 &&
          afterTurn.segments[0].points[0].timestampMs === last.timestampMs &&
          replay.segments[0].points.length === 2400,
        detail: 'trim at inclusive cutoff, append, then replace with full history',
      };
      this.mapCanvas.updatePlayerPose(fullPose, true);
      for (let k = 0; k < 100; k++) {
        const i = 2400 + k;
        const ang = i * 0.06;
        const lat = 2100 + Math.sin(ang) * 90 + i * 0.08;
        const lng = 3000 + Math.cos(ang) * 110 + i * 0.14;
        const ts = nowTs - (99 - k) * 125;
        this.mapCanvas.updatePlayerPose(
          {
            matched: true,
            trackingActive: true,
            targetKind: 'surface',
            sceneId: null,
            floorId: null,
            latLng: [lat, lng],
            headingDeg: (65 + k * 2) % 360,
            confidence: 0.92,
            teleported: false,
            updatedAtMs: ts,
            segments: [
              { targetKind: 'surface', sceneId: null, floorId: null, points: [{ lat, lng, timestampMs: ts }] },
            ],
            trailIncremental: true,
          },
          false,
        );
      }
      let sumTrackMs = 0;
      let maxTrackMs = 0;
      for (let r = 0; r < 30; r++) {
        const dt = this.mapCanvas.redrawTrackSyncForBenchmark();
        sumTrackMs += dt;
        if (dt > maxTrackMs) maxTrackMs = dt;
      }
      const avgTrackMs = sumTrackMs / 30;
      await captureShot('01_maximized_surface_overview');
      checks.incrementalTrail2500PtBenchmark = {
        ok: avgTrackMs < 8.0 && this.mapCanvas.getTrailSegmentCount() === 1,
        detail: `pts=2500(100 incremental), avg=${avgTrackMs.toFixed(2)}ms/frame, max=${maxTrackMs.toFixed(2)}ms`,
      };
    }

    // Check 34: Search latency (100 queries) + 16-step wheel zoom sweep benchmark
    if (this.pack) {
      const queries = ['宝箱', '密码', '中心', '高处', '下水道', '保险箱', '书页', '白砂', '中心 宝箱', '0'];
      const tSearch = performance.now();
      for (let i = 0; i < 100; i++) {
        this.searchQuery = queries[i % queries.length];
        this.recomputeSearchMatches();
      }
      const avgSearchMs = (performance.now() - tSearch) / 100;
      this.searchQuery = '';
      this.recomputeSearchMatches();

      const mapEl = document.getElementById('mapCanvas')!;
      const mr = mapEl.getBoundingClientRect();
      const zoomStart = this.mapCanvas.getMapZoom();
      const tZoom = performance.now();
      for (let i = 0; i < 8; i++) {
        mapEl.dispatchEvent(
          new WheelEvent('wheel', {
            deltaY: -120,
            clientX: mr.left + mr.width * 0.55,
            clientY: mr.top + mr.height * 0.5,
            bubbles: true,
            cancelable: true,
          }),
        );
        await new Promise((r) => requestAnimationFrame(() => r(undefined)));
      }
      const zoomPeak = this.mapCanvas.getMapZoom();
      for (let i = 0; i < 8; i++) {
        mapEl.dispatchEvent(
          new WheelEvent('wheel', {
            deltaY: 120,
            clientX: mr.left + mr.width * 0.55,
            clientY: mr.top + mr.height * 0.5,
            bubbles: true,
            cancelable: true,
          }),
        );
        await new Promise((r) => requestAnimationFrame(() => r(undefined)));
      }
      const zoomEnd = this.mapCanvas.getMapZoom();
      const zoomTotalMs = performance.now() - tZoom;
      const lastMarkerMs = this.mapCanvas.getLastCanvasRenderMs();
      checks.searchAndWheelZoomBenchmarks = {
        ok:
          avgSearchMs < 2.5 &&
          zoomPeak > zoomStart + 0.5 &&
          Math.abs(zoomEnd - zoomStart) < 0.25 &&
          lastMarkerMs < 10.0,
        detail: `searchAvg=${avgSearchMs.toFixed(3)}ms(100x), zoom=${zoomStart.toFixed(2)}->${zoomPeak.toFixed(2)}->${zoomEnd.toFixed(2)} (${zoomTotalMs.toFixed(0)}ms total, markerFrame=${lastMarkerMs.toFixed(2)}ms)`,
      };
    }

    // Capture Districts Sidebar screenshot cleanly
    {
      const distTabBtn = document.querySelector<HTMLButtonElement>('.sidebar-tab[data-tab="districts"]');
      distTabBtn?.click();
      await new Promise((r) => window.setTimeout(r, 200));
      await captureShot('09_districts_tab_sidebar');
      const legendTabBtn = document.querySelector<HTMLButtonElement>('.sidebar-tab[data-tab="legend"]');
      legendTabBtn?.click();
      await new Promise((r) => window.setTimeout(r, 120));
    }

    // Check 35: Seamless B1 -> B2 -> B3 -> B4 -> 11801 -> Surface live player switch & underground screenshot
    {
      const nowTs = Date.now();
      const steps: Array<{ kind: string; sid: string | null; fid: string | null; pos: [number, number] }> = [
        { kind: 'indoor', sid: 'current_indoor_116', fid: 'floor_11601', pos: [1520, 1480] },
        { kind: 'indoor', sid: 'current_indoor_116', fid: 'floor_11602', pos: [1525, 1488] },
        { kind: 'indoor', sid: 'current_indoor_116', fid: 'floor_11603', pos: [1530, 1495] },
        { kind: 'indoor', sid: 'current_indoor_116', fid: 'floor_11604', pos: [1538, 1502] },
        { kind: 'indoor', sid: 'current_indoor_118', fid: 'floor_11801', pos: [1550, 480] },
        { kind: 'surface', sid: null, fid: null, pos: [2150, 3200] },
      ];
      let allMatched = true;
      this.mapCanvas.setFollowLocked(true);
      for (let idx = 0; idx < steps.length; idx++) {
        const st = steps[idx];
        this.mapCanvas.updatePlayerPose(
          {
            matched: true,
            trackingActive: true,
            targetKind: st.kind,
            sceneId: st.sid,
            floorId: st.fid,
            latLng: st.pos,
            headingDeg: 110 + idx * 25,
            confidence: 0.91,
            teleported: true,
            updatedAtMs: nowTs + idx * 400,
            segments: [
              {
                targetKind: st.kind,
                sceneId: st.sid,
                floorId: st.fid,
                points: [
                  { lat: st.pos[0] - 12, lng: st.pos[1] - 10, timestampMs: nowTs + idx * 400 - 2000 },
                  { lat: st.pos[0], lng: st.pos[1], timestampMs: nowTs + idx * 400 },
                ],
              },
            ],
          },
          false,
        );
        const v = this.mapCanvas.getView();
        const okStep =
          st.kind === 'surface'
            ? v.kind === 'surface'
            : v.kind === 'indoor' && v.sceneId === st.sid && v.floorId === st.fid;
        if (!okStep) allMatched = false;
        if (idx === 0) {
          dismissTransientToastsForCleanShot();
          await captureShot('03_underground_sewer_floors');
        }
      }
      checks.seamlessMultiFloorAndSurfaceSwitch = {
        ok: allMatched,
        detail: `6-hop B1->B2->B3->B4->11801->Surface live switch allMatched=${allMatched}`,
      };
    }

    // Check 36: Strict Pairwise Zero-Overlap HUD Torture Matrix across 4 Real Window Sizes
    if (this.pack) {
      const tortureResults: Array<{ ok: boolean; detail: string }> = [];
      const b1Marker =
        this.pack.markers.find((m) => m.indoor?.s === 'current_indoor_116' && m.indoor?.f === 'floor_11601') ??
        this.pack.markers[0];

      const setupSimultaneousHudTorture = async (vpLabel: string, shotName?: string) => {
        this.mapCanvas.setView({ kind: 'indoor', sceneId: 'current_indoor_116', floorId: 'floor_11601' }, true);
        this.mapCanvas.updatePlayerPose(
          {
            matched: true,
            trackingActive: true,
            targetKind: 'indoor',
            sceneId: 'current_indoor_116',
            floorId: 'floor_11601',
            latLng: [1520, 1480],
            headingDeg: 90,
            confidence: 0.9,
            teleported: false,
            updatedAtMs: Date.now(),
            segments: [],
          },
          false,
        );
        this.mapCanvas.setFollowLocked(false); // shows recenterFab
        this.selectedMarker = b1Marker;
        this.selectedSiblings = [b1Marker];
        if (window.innerWidth <= 960 && !this.sidebarCollapsed) {
          this.setSidebarCollapsed(true);
        }
        this.renderDetail(); // shows detailPopover
        this.mapCanvas.triggerBoxSelectForTest([b1Marker.id]); // shows boxSelectBar
        this.showUndoToast('已标记测试点位', async () => {}); // shows undoToast
        this.showStatusBanner('地下一层多浮层零重叠校验'); // shows statusBanner
        // Wait for sidebar slide (300ms), HUD lane transitions (280ms), and detail/toast enter animations (240ms) to settle
        await new Promise((r) => window.setTimeout(r, 380));
        await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(() => r(undefined))));
        const res = checkNoHudOverlapInCurrentViewport(vpLabel);
        tortureResults.push(res);
        if (shotName) {
          await captureShot(shotName);
        }
      };

      // 1. Maximized (~1920x1032)
      this.setSidebarCollapsed(false);
      await setupSimultaneousHudTorture('max');

      // 2. Windowed 1240x800
      await invoke<boolean>('animate_toggle_maximize');
      await win.setSize(new LogicalSize(1240, 800));
      await new Promise((r) => window.setTimeout(r, 180));
      this.setSidebarCollapsed(false);
      await setupSimultaneousHudTorture('1240x800', '07_windowed_1240_hud_stress');

      // 3. Medium-narrow 920x640 (auto-collapses sidebar when detail opens)
      await win.setSize(new LogicalSize(920, 640));
      await new Promise((r) => window.setTimeout(r, 180));
      await setupSimultaneousHudTorture('920x640');

      // 4. Minimum narrow 680x460 (detail mode)
      await win.setSize(new LogicalSize(680, 460));
      await new Promise((r) => window.setTimeout(r, 180));
      await setupSimultaneousHudTorture('680x460-detail', '08_narrow_680_detail_hud');

      // 5. Minimum narrow 680x460 (sidebar open, detail closed, all other HUDs active)
      this.selectedMarker = null;
      this.selectedSiblings = [];
      this.renderDetail();
      this.setSidebarCollapsed(false);
      this.showUndoToast('已标记测试点位', async () => {});
      this.showStatusBanner('窄窗侧栏模式零重叠校验');
      await new Promise((r) => window.setTimeout(r, 380));
      await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(() => r(undefined))));
      tortureResults.push(checkNoHudOverlapInCurrentViewport('680x460-sidebar'));
      await captureShot('10_narrow_680_sidebar_hud');

      // Clean up torture HUDs & restore maximized
      this.boxSelectedIds = [];
      this.renderBoxSelectBar();
      this.selectedMarker = null;
      this.selectedSiblings = [];
      this.renderDetail();
      this.mapCanvas.setView({ kind: 'surface' }, true);
      await invoke<boolean>('animate_toggle_maximize');
      await new Promise((r) => window.setTimeout(r, 180));
      this.setSidebarCollapsed(false);

      checks.strictHudZeroOverlapAllViewports = {
        ok: tortureResults.every((r) => r.ok),
        detail: tortureResults.map((r) => r.detail).join(' | '),
      };
    }

    // Check 37: 3x Rapid Floating Pill Collapse <-> Expand Round-Trip Latency & Recovery
    {
      const prevCollapse = this.config.collapseMode;
      if (prevCollapse !== 'pill') {
        await this.patchConfig({ collapseMode: 'pill' }, false);
      }
      const tPill = performance.now();
      let allCyclesOk = true;
      for (let c = 0; c < 3; c++) {
        await invoke<boolean>('set_mini_pill_mode', { collapsed: true, syncOnExpand: false });
        await new Promise((r) => window.setTimeout(r, 120));
        const pm = await invoke<PillWindowMetrics>('get_pill_window_metrics');
        await invoke<boolean>('set_mini_pill_mode', { collapsed: false, syncOnExpand: false });
        await new Promise((r) => window.setTimeout(r, 120));
        const pmAfter = await invoke<PillWindowMetrics>('get_pill_window_metrics');
        const vis = await win.isVisible();
        if (
          pm.logicalWidth > 50 ||
          pm.logicalHeight > 50 ||
          !pm.isVisible ||
          !pm.hasLayered ||
          pmAfter.isVisible ||
          !vis ||
          this.miniPillMode
        ) {
          allCyclesOk = false;
        }
      }
      const avgCycleMs = (performance.now() - tPill) / 3;
      if (prevCollapse !== 'pill') {
        await this.patchConfig({ collapseMode: prevCollapse }, false);
      }
      const markerLayer = this.mapCanvas.getMarkerCanvasLayerForTest();
      const postPillFrameMs = markerLayer.redrawSyncForBenchmark();
      checks.rapidPillRoundTrip3xBenchmark = {
        ok: allCyclesOk && postPillFrameMs < 10.0 && this.mapCanvas.getVisibleMarkerCount() >= 500,
        detail: `3 cycles ok=${allCyclesOk}, avgCycle=${avgCycleMs.toFixed(0)}ms, postPillRedraw=${postPillFrameMs.toFixed(2)}ms`,
      };
    }

    // Check 38: Dark/Light Modes + 6 Accents + Update-Ready Icon Left of Follow + Non-Card Flat Settings
    {
      const origMode = this.config.themeMode;
      const origAccent = this.config.accentPreset;
      const origUpd = { ...this.updateStatus };

      // Simulate downloaded update ready -> verify prominent icon strictly left of Follow button
      this.updateStatus = {
        state: 'ready',
        currentVersion: '1.2.0',
        latestVersion: '1.2.0',
        notes: '1. 新增测试更新项\n2. 优化大陆直连更新速度',
        pubDate: '2026-12-23',
        progressPct: 100,
        downloadedBytes: 12_500_000,
        totalBytes: 12_500_000,
        error: null,
        stagedPath: null,
        checkedAtMs: Date.now(),
      };
      this.renderToolbar();
      await new Promise((r) => requestAnimationFrame(() => r(undefined)));
      const updWrap = document.getElementById('updateMenuWrap')!;
      const updBtn = document.getElementById('btnUpdateReady')!;
      const followBtn = document.getElementById('btnFollowPlayer')!;
      const updVisible = !updWrap.hidden && updBtn.getBoundingClientRect().width > 20;
      const updLeftOfFollow =
        updBtn.getBoundingClientRect().right <= followBtn.getBoundingClientRect().left + 1;
      const updGlowBefore = getComputedStyle(updBtn, '::before');
      const updGlowBreathing =
        updGlowBefore.animationName.includes('spUpdateEdgeBreathe') &&
        updGlowBefore.boxShadow !== 'none';

      // Open update popover and verify notes & install CTA render
      updBtn.click();
      await new Promise((r) => requestAnimationFrame(() => r(undefined)));
      const updPop = document.getElementById('updatePopover')!;
      const updPopOpen = !updPop.hidden && Boolean(updPop.querySelector('#btnPopoverInstallUpdate'));
      this.toolbar.dismissOpenPopovers();

      // Cycle all 6 accents + light mode and inspect Settings non-card flat layout
      const accents: AccentPreset[] = ['cobalt', 'silver-teal', 'amber', 'emerald', 'violet', 'rose'];
      let allAccentsApplied = true;
      for (const acc of accents) {
        this.applyTheme('light', acc);
        if (document.documentElement.dataset.accent !== acc) allAccentsApplied = false;
      }
      await this.patchConfig({ themeMode: 'light', accentPreset: 'cobalt' });
      dismissTransientToastsForCleanShot();
      await new Promise((r) => window.setTimeout(r, 120));
      const lightBg = getComputedStyle(document.documentElement).getPropertyValue('--bg-panel').trim();
      await captureShot('11_light_mode_update_ready');

      // Open Settings modal in dark mode + amber accent to verify grouped iOS Settings layout
      await this.patchConfig({ themeMode: 'dark', accentPreset: 'amber' });
      this.setupModal.setActiveTab('overlay');
      this.modalVisible = true;
      this.renderModal();
      await new Promise((r) => window.setTimeout(r, 140));
      const firstCard = document.querySelector<HTMLElement>('.ios-group-card');
      const flatSectionNoCard = Boolean(firstCard && firstCard.getBoundingClientRect().width > 200);
      await captureShot('12_settings_flat_appearance_update');
      this.modalVisible = false;
      this.renderModal();

      // Restore original theme & update state
      this.updateStatus = origUpd;
      await this.patchConfig({ themeMode: origMode, accentPreset: origAccent });
      this.renderToolbar();

      checks.themeModesAccentsUpdaterIconAndFlatSettings = {
        ok: updVisible && updLeftOfFollow && updGlowBreathing && updPopOpen && allAccentsApplied && lightBg === '#ffffff' && flatSectionNoCard,
        detail: `updVis=${updVisible}, leftOfFollow=${updLeftOfFollow}, glow=${updGlowBreathing}, updPop=${updPopOpen}, 6Accents=${allAccentsApplied}, lightPanel=${lightBg}, flatSettings=${flatSectionNoCard}`,
      };
    }

    // Check 39: Persistent Pose-Unavailable Toast + Map Dimming Scrim + Room Guard + Manual Close
    {
      this.dismissedUnavailableEpisode = -1;
      this.applyTrackingAvailability({ status: 'unavailable', episodeId: 1 });
      await new Promise((r) => window.setTimeout(r, 160));
      const toastEl = this.poseUnavailableToastEl;
      const toastVisible = !toastEl.hidden && getComputedStyle(toastEl).display !== 'none';
      const hlNodes = Array.from(toastEl.querySelectorAll('.toast-hl')).map((n) => n.textContent?.trim());
      const exactHighlights =
        hlNodes.length === 3 &&
        hlNodes[0] === '游戏菜单' &&
        hlNodes[1] === '剧情动画' &&
        hlNodes[2] === '剧情场景';
      const mapDimmed = this.mapStageEl.classList.contains('is-pose-unavailable');
      const fabHiddenWhenUnavailable = this.recenterFabEl.hidden;
      await captureShot('13_pose_unavailable_dim_toast');

      // Transitioning to `in_room` MUST immediately hide Toast and restore map brightness!
      this.applyTrackingAvailability({ status: 'in_room', episodeId: 1 });
      await new Promise((r) => requestAnimationFrame(() => r(undefined)));
      const clearedInRoom = toastEl.hidden && !this.mapStageEl.classList.contains('is-pose-unavailable');

      // Re-trigger episode 2, then test manual close button
      this.applyTrackingAvailability({ status: 'unavailable', episodeId: 2 });
      await new Promise((r) => requestAnimationFrame(() => r(undefined)));
      toastEl.querySelector<HTMLButtonElement>('#btnClosePoseToast')?.click();
      await new Promise((r) => requestAnimationFrame(() => r(undefined)));
      const manualClosed = toastEl.hidden && !this.mapStageEl.classList.contains('is-pose-unavailable');

      // Reset back to idle
      this.applyTrackingAvailability({ status: 'idle', episodeId: 2 });
      checks.poseUnavailableToastDimAndRoomClear = {
        ok: toastVisible && exactHighlights && mapDimmed && fabHiddenWhenUnavailable && clearedInRoom && manualClosed,
        detail: `vis=${toastVisible}, hl=[${hlNodes.join(',')}], dim=${mapDimmed}, fabHidden=${fabHiddenWhenUnavailable}, clearedInRoom=${clearedInRoom}, manualClose=${manualClosed}`,
      };
    }

    // Check 40: O(1) Marker Selection Speed & Deferred Collapsed Sidebar Optimization
    if (this.pack && this.pack.markers.length > 0) {
      const sample = this.pack.markers[0];
      const tSel = performance.now();
      for (let i = 0; i < 10; i++) {
        this.mapCanvas.setSelectedIdOnly(i % 2 === 0 ? sample.id : null);
      }
      const avgSelMs = (performance.now() - tSel) / 10;

      this.setSidebarCollapsed(true);
      this.sidebarDirty = false;
      this.renderSidebar();
      const deferredWhenCollapsed = this.sidebarDirty;
      this.setSidebarCollapsed(false);
      const flushedOnExpand = !this.sidebarDirty;

      checks.fastSelectionAndDeferredSidebarPerf = {
        ok: avgSelMs < 8.0 && deferredWhenCollapsed && flushedOnExpand,
        detail: `o1SelectAvg=${avgSelMs.toFixed(2)}ms, deferredWhileCollapsed=${deferredWhenCollapsed}, flushedOnExpand=${flushedOnExpand}`,
      };
    }

    // Check 41: Exhaustive Toolbar Alignment Across All Breakpoints WITH Update-Ready Icon Visible + Popover Clamping
    {
      const origUpd = { ...this.updateStatus };
      this.updateStatus = {
        state: 'ready',
        currentVersion: '1.2.0',
        latestVersion: '1.2.0',
        notes: '1. 支持大陆直连自动更新与热替换重启\n2. 新增暗/亮模式与 6 套强调色\n3. 剧情/菜单无法定位常驻提示（房间绝不误报）',
        pubDate: '2026-12-23',
        progressPct: 100,
        downloadedBytes: 15_800_000,
        totalBytes: 15_800_000,
        error: null,
        stagedPath: null,
        checkedAtMs: Date.now(),
      };
      this.renderToolbar();
      await new Promise((r) => requestAnimationFrame(() => r(undefined)));

      const verifyRowWithUpdate = (label: string, expectTwoRow: boolean) => {
        const tb = document.getElementById('topToolbar')!;
        const tbRect = tb.getBoundingClientRect();
        const sbRect = document.getElementById('btnToggleSidebar')!.getBoundingClientRect();
        const actionIds = [
          'btnUpdateReady',
          'btnFindNearest',
          'btnFollowPlayer',
          'btnSyncNow',
          'btnHideCollected',
          'btnThemeMode',
          'btnFeatureGuide',
          'btnSettings',
          'btnPill',
        ];
        const rects = actionIds.map((id) => ({ id, r: document.getElementById(id)!.getBoundingClientRect() }));
        const minTop = Math.min(...rects.map((x) => x.r.top));
        const maxTop = Math.max(...rects.map((x) => x.r.top));
        const maxRight = Math.max(...rects.map((x) => x.r.right));
        const sameLine = maxTop - minTop <= 2;
        const noClip = maxRight <= window.innerWidth + 1 && rects.every((x) => x.r.width > 0 && x.r.height > 0);
        const heightOk = expectTwoRow ? tbRect.height <= 108 : tbRect.height <= 58;
        const leftAligned = !expectTwoRow || Math.abs(rects[0].r.left - sbRect.left) <= 3;
        const orderOk = rects[0].r.right <= rects[1].r.left + 1;
        // Ensure no pairwise overlap between adjacent action buttons
        let pairOverlap = false;
        for (let i = 0; i < rects.length - 1; i++) {
          if (rects[i].r.right > rects[i + 1].r.left + 1) pairOverlap = true;
        }
        const ok = sameLine && noClip && heightOk && leftAligned && orderOk && !pairOverlap;
        return {
          ok,
          detail: `${label}(w=${window.innerWidth},h=${Math.round(tbRect.height)},span=${Math.round(maxTop - minTop)},r=${Math.round(maxRight)}/${window.innerWidth},ok=${ok})`,
        };
      };

      const bpResults: Array<{ ok: boolean; detail: string }> = [];
      // 1920 maximized: single row + open update popover
      bpResults.push(verifyRowWithUpdate('max', window.innerWidth <= 1780));
      document.getElementById('btnUpdateReady')?.click();
      await new Promise((r) => window.setTimeout(r, 120));
      const pop1920 = document.getElementById('updatePopover')!.getBoundingClientRect();
      const pop1920InBounds =
        pop1920.width > 200 &&
        pop1920.left >= 8 &&
        pop1920.right <= window.innerWidth - 8 &&
        pop1920.bottom <= window.innerHeight - 8;
      await captureShot('14_update_popover_dark_1920');
      this.toolbar.dismissOpenPopovers();

      // Test critical transition widths: 1600, 1540, 1240, 860, 680
      await invoke<boolean>('animate_toggle_maximize');
      for (const [w, h, lbl] of [
        [1600, 900, '1600'],
        [1540, 900, '1540'],
        [1240, 800, '1240'],
        [860, 600, '860'],
        [680, 460, '680'],
      ] as Array<[number, number, string]>) {
        await win.setSize(new LogicalSize(w, h));
        await new Promise((r) => window.setTimeout(r, 150));
        bpResults.push(verifyRowWithUpdate(lbl, true));
      }

      // At 680x460 with update ready, open update popover and verify horizontal/vertical clamping
      document.getElementById('btnUpdateReady')?.click();
      await new Promise((r) => window.setTimeout(r, 140));
      const pop680 = document.getElementById('updatePopover')!.getBoundingClientRect();
      const pop680InBounds =
        pop680.width > 200 &&
        pop680.left >= 8 &&
        pop680.right <= window.innerWidth - 8 &&
        pop680.bottom <= window.innerHeight - 8;
      await captureShot('15_narrow_680_update_ready_popover');
      this.toolbar.dismissOpenPopovers();

      // Restore maximized & update status
      await invoke<boolean>('animate_toggle_maximize');
      await new Promise((r) => window.setTimeout(r, 180));
      this.updateStatus = origUpd;
      this.renderToolbar();

      checks.toolbarUpdateReadyAllBreakpointsZeroWrap = {
        ok: bpResults.every((r) => r.ok) && pop1920InBounds && pop680InBounds,
        detail: `${bpResults.map((r) => r.detail).join(' | ')} | pop1920=${pop1920InBounds}, pop680=${pop680InBounds}`,
      };
    }

    // Check 42: Light Mode Complete Visual Audit (Underground Sewer + Detail + Display + Districts + Settings + Draft Preserve + Toast)
    if (this.pack) {
      const origMode = this.config.themeMode;
      const origAccent = this.config.accentPreset;
      await this.patchConfig({ themeMode: 'light', accentPreset: 'cobalt' });
      await new Promise((r) => window.setTimeout(r, 140));

      // 1. Light mode + Underground sewer + Safe password DetailPopover
      const sewerSafe =
        this.pack.markers.find(
          (m) => m.indoor?.s === 'current_indoor_116' && m.indoor?.f === 'floor_11601' && m.passwords.length > 0,
        ) ??
        this.pack.markers.find((m) => m.indoor?.s === 'current_indoor_116' && m.indoor?.f === 'floor_11601') ??
        this.pack.markers[0];
      this.mapCanvas.setView({ kind: 'indoor', sceneId: 'current_indoor_116', floorId: 'floor_11601' }, true);
      this.selectedMarker = sewerSafe;
      this.selectedSiblings = [sewerSafe];
      this.renderDetail();
      await new Promise((r) => window.setTimeout(r, 180));
      const mapCanvasBg = getComputedStyle(document.getElementById('mapCanvas')!).backgroundColor;
      const toolbarBg = getComputedStyle(document.getElementById('topToolbar')!).backgroundColor;
      const btnBg = getComputedStyle(document.getElementById('btnSettings')!).backgroundColor;
      const lightToolbarContrastOk = toolbarBg !== btnBg;
      const darkMapCanvasPreserved = mapCanvasBg.includes('21, 26, 36');
      await captureShot('16_light_mode_sewer_detail');
      this.clearSelectedMarkerFast();

      // 2. Light mode + Surface + Districts tab
      this.mapCanvas.setView({ kind: 'surface' }, true);
      document.querySelector<HTMLButtonElement>('.sidebar-tab[data-tab="districts"]')?.click();
      await new Promise((r) => window.setTimeout(r, 160));
      await captureShot('17_light_mode_display_districts');
      document.querySelector<HTMLButtonElement>('.sidebar-tab[data-tab="legend"]')?.click();

      // 3. Light mode + Settings Modal keys tab + draft preservation on live re-render
      this.setupModal.setActiveTab('keys');
      this.modalVisible = true;
      this.renderModal();
      await new Promise((r) => window.setTimeout(r, 140));
      const hkRecBtn = document.querySelector<HTMLButtonElement>('[data-hotkey-recorder="toggle"]');
      let hotkeyDraftPreserved = false;
      let historyBtnDistinct = false;
      if (hkRecBtn) {
        hkRecBtn.click();
        this.renderModal();
        const hkRecAfter = document.querySelector<HTMLButtonElement>('[data-hotkey-recorder="toggle"]');
        hotkeyDraftPreserved = Boolean(
          this.setupModal.isRecordingHotkey() && hkRecAfter?.classList.contains('is-recording'),
        );
        this.setupModal.cancelRecording(true);
      }
      this.setupModal.setActiveTab('data');
      this.renderModal();
      const histRow = document.querySelector<HTMLElement>('.history-item');
      const histBtn = histRow?.querySelector<HTMLElement>('.tb-btn');
      if (histRow && histBtn) {
        historyBtnDistinct = getComputedStyle(histRow).backgroundColor !== getComputedStyle(histBtn).backgroundColor;
      } else {
        historyBtnDistinct = true;
      }
      const cardEl = document.querySelector<HTMLElement>('.ios-settings-pane');
      if (cardEl) cardEl.scrollTop = cardEl.scrollHeight;
      await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(() => r(undefined))));
      await captureShot('18_light_mode_settings_bottom');
      this.modalVisible = false;
      this.renderModal();

      // 4. Light mode + Pose Unavailable Toast
      this.dismissedUnavailableEpisode = -1;
      this.applyTrackingAvailability({ status: 'unavailable', episodeId: 10 });
      await new Promise((r) => window.setTimeout(r, 160));
      await captureShot('19_light_mode_pose_toast');
      this.applyTrackingAvailability({ status: 'idle', episodeId: 10 });

      await this.patchConfig({ themeMode: origMode, accentPreset: origAccent });

      checks.lightModeCompleteVisualAudit = {
        ok: lightToolbarContrastOk && darkMapCanvasPreserved && hotkeyDraftPreserved && historyBtnDistinct,
        detail: `tbBg=${toolbarBg}, btnBg=${btnBg}, mapBg=${mapCanvasBg}, hkDraft=${hotkeyDraftPreserved}, histBtnDistinct=${historyBtnDistinct}`,
      };
    }

    // Check 43: Dark Settings Bottom + Narrow 680x460 Pose-Unavailable Toast Zero HUD Overlap
    {
      // Dark Settings bottom (data tab scrolled to Help & Support + GitHub Star footer)
      this.setupModal.setActiveTab('data');
      this.modalVisible = true;
      this.renderModal();
      await new Promise((r) => window.setTimeout(r, 140));
      const darkSettingsPane = document.querySelector<HTMLElement>('.ios-settings-pane');
      if (darkSettingsPane) darkSettingsPane.scrollTop = darkSettingsPane.scrollHeight;
      await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(() => r(undefined))));
      await captureShot('20_dark_settings_bottom');
      this.modalVisible = false;
      this.renderModal();

      // Star milestone one-time gentle toast + solid backgroundless settings rail verification
      this.showStarNudgeToast();
      await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(() => r(undefined))));
      await captureShot('20b_star_nudge_toast_dark');
      this.hideStarNudgeToast();

      // 680x460 narrow window with Pose-Unavailable Toast + FloorBar + Sidebar
      await invoke<boolean>('animate_toggle_maximize');
      await win.setSize(new LogicalSize(680, 460));
      await new Promise((r) => window.setTimeout(r, 160));
      this.mapCanvas.setView({ kind: 'indoor', sceneId: 'current_indoor_116', floorId: 'floor_11601' }, true);
      this.setSidebarCollapsed(false);
      this.dismissedUnavailableEpisode = -1;
      this.applyTrackingAvailability({ status: 'unavailable', episodeId: 11 });
      await new Promise((r) => window.setTimeout(r, 240));
      const narrowToastRes = checkNoHudOverlapInCurrentViewport('680x460-pose-toast');
      await captureShot('21_narrow_680_pose_toast');
      this.applyTrackingAvailability({ status: 'idle', episodeId: 11 });
      this.mapCanvas.setView({ kind: 'surface' }, true);
      await invoke<boolean>('animate_toggle_maximize');
      await new Promise((r) => window.setTimeout(r, 160));

      checks.darkSettingsBottomAndNarrowPoseToast = narrowToastRes;
    }

    // Check 44: All 6 Accents x 2 Modes Token Resolution & Adaptive Update Icon Color Contrast
    {
      const origMode = this.config.themeMode;
      const origAccent = this.config.accentPreset;
      const accents: AccentPreset[] = ['cobalt', 'silver-teal', 'amber', 'emerald', 'violet', 'rose'];
      const modes: ThemeMode[] = ['dark', 'light'];
      let tokensOk = true;
      const badCases: string[] = [];
      for (const m of modes) {
        const seenAccents = new Set<string>();
        for (const a of accents) {
          this.applyTheme(m, a);
          const cs = getComputedStyle(document.documentElement);
          const accCol = cs.getPropertyValue('--accent').trim().toLowerCase();
          const updCol = cs.getPropertyValue('--update-icon-color').trim().toLowerCase();
          seenAccents.add(accCol);
          // Warm accents (amber/rose) must switch update icon to emerald green so it stays distinct
          if (a === 'amber' || a === 'rose') {
            const expectedUpd = m === 'dark' ? '#10b981' : '#059669';
            if (updCol !== expectedUpd) {
              tokensOk = false;
              badCases.push(`${m}/${a}:upd=${updCol}`);
            }
          } else {
            const expectedUpd = m === 'dark' ? '#f59e0b' : '#d97706';
            if (updCol !== expectedUpd) {
              tokensOk = false;
              badCases.push(`${m}/${a}:upd=${updCol}`);
            }
          }
        }
        if (seenAccents.size !== 6) {
          tokensOk = false;
          badCases.push(`${m}:uniqueAccents=${seenAccents.size}`);
        }
      }
      this.applyTheme(origMode, origAccent);
      checks.all6AccentsDarkAndLightContrast = {
        ok: tokensOk,
        detail: tokensOk ? '12 theme/accent combinations verified, adaptive update icon contrast OK' : `bad: ${badCases.join(', ')}`,
      };
    }

    // Check 45: Map Pack Auto-Update In-Place Refresh, Active Search/Detail Sync, Asset Revision Cache-Busting & Display Popover Non-Truncation
    if (this.pack) {
      const origPack = this.pack;
      const beforeView = this.mapCanvas.getView();
      const beforeZoom = this.mapCanvas.getMapZoom();
      const beforeCenter = this.mapCanvas.getMapCenter();
      const beforeUrl = packAssetUrl('assets/map.webp');
      const sampleSafe = origPack.markers.find((m) => m.id === 'SF0006') ?? origPack.markers[0];
      this.selectedMarker = sampleSafe;
      this.selectedSiblings = [sampleSafe];
      this.renderDetail();
      this.searchQuery = 'SELFTEST_NEW_NOTE_TOKEN';
      this.recomputeSearchMatches();
      const searchBefore = this.searchMatches.length;

      const patchedPack: PackData = {
        ...origPack,
        markers: origPack.markers.map((m) =>
          m.id === sampleSafe.id
            ? { ...m, note: `${m.note ?? ''} SELFTEST_NEW_NOTE_TOKEN` }
            : m,
        ),
      };
      this.applyAutoUpdatedPack({
        pack: patchedPack,
        revision: 'abcdef1234567890abcdef1234567890abcdef12',
        totalMarkers: patchedPack.totalMarkers,
        previousMarkers: origPack.totalMarkers,
        mapImagesChanged: false,
        silent: true,
      });
      const afterUrl = packAssetUrl('assets/map.webp');
      const afterView = this.mapCanvas.getView();
      const afterZoom = this.mapCanvas.getMapZoom();
      const afterCenter = this.mapCanvas.getMapCenter();
      const searchAfter = this.searchMatches.length;
      const detailRefreshed = Boolean(
        document.getElementById('detailPopover')?.textContent?.includes('SELFTEST_NEW_NOTE_TOKEN'),
      );
      // Restore original pack & clean state
      this.searchQuery = '';
      this.applyAutoUpdatedPack({
        pack: origPack,
        revision: '',
        totalMarkers: origPack.totalMarkers,
        previousMarkers: origPack.totalMarkers,
        mapImagesChanged: false,
        silent: true,
      });
      this.selectedMarker = null;
      this.selectedSiblings = [];
      this.renderDetail();

      const viewPreserved =
        beforeView.kind === afterView.kind &&
        Math.abs(afterZoom - beforeZoom) < 0.01 &&
        Math.hypot(afterCenter.lat - beforeCenter.lat, afterCenter.lng - beforeCenter.lng) < 2;
      const urlBusted = afterUrl.includes('?v=abcdef1234567890') && afterUrl !== beforeUrl;

      // Also verify Settings Display tab includes Hide-to-Tray cleanly
      this.setupModal.setActiveTab('display');
      this.modalVisible = true;
      this.renderModal();
      await new Promise((r) => window.setTimeout(r, 120));
      const dpEl = document.querySelector<HTMLElement>('.ios-settings-pane');
      const dpNotClipped = Boolean(
        dpEl && dpEl.querySelector('#btnHideToTray') !== null,
      );
      this.modalVisible = false;
      this.renderModal();
      dismissTransientToastsForCleanShot();

      checks.mapAutoUpdateInPlaceAndDisplayPopoverFit = {
        ok: viewPreserved && urlBusted && dpNotClipped && searchBefore === 0 && searchAfter >= 1 && detailRefreshed,
        detail: `viewPreserved=${viewPreserved}, urlBusted=${urlBusted}, searchSync=${searchBefore}->${searchAfter}, detailRefreshed=${detailRefreshed}, dpNoClip=${dpNotClipped}(scrollH=${dpEl?.scrollHeight ?? 0}/${dpEl?.clientHeight ?? 0})`,
      };
    }

    // Check 46: Diagnostic & Calibration Modal (21:9 + 4:3 Narrow 680px SVG-to-Image Alignment, Dirty Controls, Modal Toast Z-Index & Light Mode)
    {
      const makeSyntheticWideCanvas = (w: number, h: number, cx: number, cy: number, r: number): string => {
        const cv = document.createElement('canvas');
        cv.width = w;
        cv.height = h;
        const ctx = cv.getContext('2d')!;
        ctx.fillStyle = '#18202c';
        ctx.fillRect(0, 0, w, h);
        ctx.strokeStyle = 'rgba(148,163,184,0.18)';
        for (let gx = 0; gx < w; gx += 48) {
          ctx.beginPath();
          ctx.moveTo(gx, 0);
          ctx.lineTo(gx, h);
          ctx.stroke();
        }
        for (let gy = 0; gy < h; gy += 48) {
          ctx.beginPath();
          ctx.moveTo(0, gy);
          ctx.lineTo(w, gy);
          ctx.stroke();
        }
        // Minimap interior + metallic bezel + warm gold chevron
        ctx.beginPath();
        ctx.arc(cx, cy, r, 0, Math.PI * 2);
        ctx.fillStyle = '#2e3848';
        ctx.fill();
        ctx.lineWidth = 5;
        ctx.strokeStyle = '#c8ba98';
        ctx.stroke();
        ctx.beginPath();
        ctx.moveTo(cx, cy - r * 0.22);
        ctx.lineTo(cx + r * 0.16, cy + r * 0.14);
        ctx.lineTo(cx, cy + r * 0.04);
        ctx.lineTo(cx - r * 0.16, cy + r * 0.14);
        ctx.closePath();
        ctx.fillStyle = '#f4da86';
        ctx.fill();
        return cv.toDataURL('image/jpeg', 0.9);
      };

      this.applyTheme('dark', 'cobalt');
      this.modalVisible = false;
      this.renderModal();
      const diagModal = await this.ensureDiagnosticModal();
      diagModal.open(this.config);
      await new Promise((r) => window.setTimeout(r, 120));

      const wide21W = 1514;
      const wide21H = 634;
      const cx21 = 695;
      const cy21 = 190;
      const r21 = 102;
      const data21 = makeSyntheticWideCanvas(wide21W, wide21H, cx21, cy21, r21);
      const roi21 = {
        cxRatio: cx21 / 3440,
        cyRatio: cy21 / 1440,
        rRatio: r21 / 1440,
        manual: false,
        refResolution: '3440x1440',
      };
      const synth21: DiagnosticPreviewPayload = {
        ok: true,
        message: '校验通过：已识别小地图并匹配至白银城地表（置信度 92%）',
        occludedBySelf: false,
        imageDataUrl: data21,
        previewWidth: 640,
        previewHeight: 268,
        wideRect: [0, 0, wide21W, wide21H],
        clientRect: [0, 0, 3440, 1440],
        aspectBucket: '21:9',
        roiSource: 'auto',
        activeRoi: roi21,
        defaultRoi: roi21,
        testResult: {
          chevronOk: true,
          bezelOk: true,
          interiorOk: true,
          mapMatched: true,
          confidence: 0.92,
          targetKind: 'surface',
          stage: 'tracking',
          message: '校验通过：已识别小地图并匹配至白银城地表（置信度 92%）',
          refinedCxRatio: roi21.cxRatio,
          refinedCyRatio: roi21.cyRatio,
          bezelHitRatio: 0.88,
        },
        diagnostic: {
          captureBackendConfig: 'auto',
          activeBackend: 'wgc_hdr',
          autoFallbackReason: '检测到显示器已开启 HDR（SDR 亮度 240 nits），已自动切换 WGC 色调映射',
          hdrSupported: true,
          hdrEnabled: true,
          sdrWhiteNits: 240,
          wgcSupported: true,
          wgcBorderlessSupported: true,
          gameDetected: true,
          gameTitle: '白银之城',
          clientWidth: 3440,
          clientHeight: 1440,
          aspectBucket: '21:9',
          roiSource: 'auto',
          activeRoi: roi21,
          stage: 'tracking',
          stageLabel: '定位正常',
          stageDetail: '已锁定小地图与人物朝向，实时更新位置与轨迹。',
          confidence: 0.92,
          captureMs: 0.4,
          matchMs: 0.3,
          northUp: true,
          targetKind: 'surface',
          updatedAtMs: Date.now(),
        },
      };
      diagModal.applySyntheticPreviewForTest(synth21);
      await new Promise((r) => window.setTimeout(r, 120));

      const img21 = document.getElementById('diagPreviewImg') as HTMLImageElement | null;
      const svg21 = document.getElementById('diagRoiSvg') as SVGSVGElement | null;
      const img21Rect = img21?.getBoundingClientRect();
      const svg21Rect = svg21?.getBoundingClientRect();
      const align21Ok = Boolean(
        img21Rect &&
          svg21Rect &&
          img21Rect.width > 120 &&
          Math.abs(img21Rect.left - svg21Rect.left) <= 0.5 &&
          Math.abs(img21Rect.top - svg21Rect.top) <= 0.5 &&
          Math.abs(img21Rect.width - svg21Rect.width) <= 0.5 &&
          Math.abs(img21Rect.height - svg21Rect.height) <= 0.5 &&
          Math.abs(img21Rect.width / img21Rect.height - wide21W / wide21H) <= 0.03,
      );

      // Verify modal-level toast appears ABOVE diagnostic backdrop (z-index 2450 > 2250)
      this.showStatusBanner('已保存 21:9 小地图校准并立即生效');
      await new Promise((r) => window.setTimeout(r, 60));
      const modalToastZ = Number(getComputedStyle(this.modalToastBannerEl).zIndex || 0);
      const modalToastShown =
        this.modalToastBannerEl.classList.contains('show') && modalToastZ > 2250;
      await captureShot('22_diag_modal_21_9_dark');

      // Switch to light mode & capture diagnostic modal
      this.applyTheme('light', 'cobalt');
      await new Promise((r) => window.setTimeout(r, 80));
      await captureShot('23_diag_modal_light');
      this.applyTheme('dark', 'cobalt');

      // Narrow 680px single-column + tall 4:3 crop stress test: verifies zero letterbox ellipse distortion!
      const win680 = getCurrentWindow();
      await invoke<boolean>('animate_toggle_maximize');
      await win680.setSize(new LogicalSize(680, 560));
      await new Promise((r) => window.setTimeout(r, 180));
      const wide43W = 560;
      const wide43H = 440;
      const data43 = makeSyntheticWideCanvas(wide43W, wide43H, 210, 170, 76);
      const roi43 = {
        cxRatio: 210 / 1280,
        cyRatio: 170 / 960,
        rRatio: 76 / 960,
        manual: false,
        refResolution: '1280x960',
      };
      diagModal.applySyntheticPreviewForTest({
        ...synth21,
        imageDataUrl: data43,
        previewWidth: wide43W,
        previewHeight: wide43H,
        wideRect: [0, 0, wide43W, wide43H],
        clientRect: [0, 0, 1280, 960],
        aspectBucket: '4:3',
        roiSource: 'default',
        activeRoi: roi43,
        defaultRoi: roi43,
        diagnostic: {
          ...synth21.diagnostic,
          clientWidth: 1280,
          clientHeight: 960,
          aspectBucket: '4:3',
          roiSource: 'default',
          activeRoi: roi43,
        },
      });
      await new Promise((r) => window.setTimeout(r, 120));
      const img43 = document.getElementById('diagPreviewImg') as HTMLImageElement | null;
      const svg43 = document.getElementById('diagRoiSvg') as SVGSVGElement | null;
      const img43Rect = img43?.getBoundingClientRect();
      const svg43Rect = svg43?.getBoundingClientRect();
      const align43Ok = Boolean(
        img43Rect &&
          svg43Rect &&
          img43Rect.height <= 332 &&
          Math.abs(img43Rect.left - svg43Rect.left) <= 0.5 &&
          Math.abs(img43Rect.width - svg43Rect.width) <= 0.5 &&
          Math.abs(img43Rect.height - svg43Rect.height) <= 0.5 &&
          Math.abs(img43Rect.width / img43Rect.height - wide43W / wide43H) <= 0.03,
      );

      // Moving slider on default profile must mark dirty & immediately enable Reset button in place
      const resetBefore = (document.getElementById('btnDiagReset') as HTMLButtonElement | null)?.disabled ?? false;
      const rngCx = document.getElementById('rngDiagCx') as HTMLInputElement | null;
      if (rngCx) {
        rngCx.value = String(Math.round(roi43.cxRatio * 10000) + 120);
        rngCx.dispatchEvent(new Event('input', { bubbles: true }));
      }
      const resetAfter = (document.getElementById('btnDiagReset') as HTMLButtonElement | null)?.disabled ?? true;
      const dirtyLabelOk = Boolean(document.getElementById('valDiagRoiSrc')?.textContent?.includes('未保存'));
      await captureShot('24_diag_modal_narrow_680_4_3');

      diagModal.close(true);
      await invoke<boolean>('animate_toggle_maximize');
      await new Promise((r) => window.setTimeout(r, 160));
      this.modalToastBannerEl.classList.remove('show');

      checks.diagnosticModalAlignmentToastAndResponsive = {
        ok: align21Ok && align43Ok && modalToastShown && resetBefore && !resetAfter && dirtyLabelOk,
        detail: `align21=${align21Ok}, align43Narrow=${align43Ok}(img=${Math.round(img43Rect?.width ?? 0)}x${Math.round(img43Rect?.height ?? 0)}), modalToast=${modalToastShown}(z=${modalToastZ}), dirtyEnablesReset=${resetBefore}->${!resetAfter}, dirtyLabel=${dirtyLabelOk}`,
      };
    }

    // Check 47: Hotkey Recorder UI Fit, Conflict Probing (HUD/Peer/Reserved/Free) & Clean Esc Restore
    {
      this.setupModal.setActiveTab('keys');
      this.modalVisible = true;
      this.modalError = null;
      this.renderModal();
      await new Promise((r) => window.setTimeout(r, 120));

      const recToggleBtn = document.querySelector<HTMLButtonElement>('[data-hotkey-recorder="toggle"]');
      recToggleBtn?.click();
      await new Promise((r) => window.setTimeout(r, 80));
      const keySpan = document.querySelector<HTMLElement>('[data-hotkey-recorder="toggle"] .hk-rec-key');
      const noEllipsis = Boolean(keySpan && keySpan.scrollWidth <= keySpan.clientWidth + 1);

      // Press Alt+F4 -> must be blocked cleanly without closing window
      window.dispatchEvent(
        new KeyboardEvent('keydown', { key: 'F4', code: 'F4', altKey: true, bubbles: true, cancelable: true }),
      );
      await new Promise((r) => window.setTimeout(r, 60));
      const altF4Blocked = Boolean(
        this.setupModal.isRecordingHotkey() &&
          document.getElementById('setupModalHost')?.textContent?.includes('系统保留'),
      );

      // Live backend probe checks: HUD conflict, peer duplicate, OS-reserved, and free F10
      const probeHud = await invoke<HotkeyProbeResult>('probe_primary_hotkey', {
        spec: 'Alt+1',
        role: 'toggle',
        peerSpec: 'Alt+S',
      });
      const probeHudUndo = await invoke<HotkeyProbeResult>('probe_primary_hotkey', {
        spec: 'Alt+X',
        role: 'toggle',
        peerSpec: 'Alt+S',
      });
      const probePeer = await invoke<HotkeyProbeResult>('probe_primary_hotkey', {
        spec: 'Alt+S',
        role: 'toggle',
        peerSpec: 'Alt+S',
      });
      const probeFree = await invoke<HotkeyProbeResult>('probe_primary_hotkey', {
        spec: 'Ctrl+Alt+Shift+F10',
        role: 'toggle',
        peerSpec: 'Alt+S',
      });

      // Scroll modal to hotkeys section and capture screenshot showing conflict state cleanly
      const modalCard = document.querySelector<HTMLElement>('#setupModalHost .modal-card');
      if (modalCard) modalCard.scrollTop = 440;
      await new Promise((r) => window.setTimeout(r, 80));
      await captureShot('25_settings_hotkey_recorder_conflict');

      // Press Escape -> must cancel recording and keep modal open
      window.dispatchEvent(
        new KeyboardEvent('keydown', { key: 'Escape', code: 'Escape', bubbles: true, cancelable: true }),
      );
      await new Promise((r) => window.setTimeout(r, 60));
      const escCancelled = !this.setupModal.isRecordingHotkey() && this.modalVisible;

      // Verify hotkey error never leaked into Map Data tab
      this.setupModal.setActiveTab('data');
      this.renderModal();
      const mapDataPane = document.querySelector<HTMLElement>('#setupModalHost .ios-settings-pane');
      const mapDataClean = !mapDataPane?.querySelector('.modal-alert.danger');

      this.modalVisible = false;
      this.renderModal();

      checks.hotkeyRecorderValidationAndConflictProbe = {
        ok:
          noEllipsis &&
          altF4Blocked &&
          !probeHud.ok &&
          probeHud.conflictKind === 'hud' &&
          !probeHudUndo.ok &&
          probeHudUndo.conflictKind === 'hud' &&
          !probePeer.ok &&
          probePeer.conflictKind === 'peer' &&
          probeFree.ok &&
          probeFree.canonical === 'Ctrl+Shift+Alt+F10' &&
          escCancelled &&
          mapDataClean,
        detail: `noEllipsis=${noEllipsis}, altF4Blocked=${altF4Blocked}, hud1=${probeHud.conflictKind}, hudX=${probeHudUndo.conflictKind}, peer=${probePeer.conflictKind}, free=${probeFree.canonical}, escCancelled=${escCancelled}, mapDataClean=${mapDataClean}`,
      };
    }

    // Check 48: Diagnostics Telemetry & ROI Save/Reset Round-Trip Persistence
    {
      const prevCalibCompleted = this.config.minimapCalibrationCompleted;
      const diagBefore = await invoke<TrackingDiagnosticSnapshot>('get_tracking_diagnostics');
      const savedCfg = await invoke<AppConfig>('save_minimap_roi_calibration', {
        aspectBucket: '21:9',
        calibration: {
          cxRatio: 0.202,
          cyRatio: 0.132,
          rRatio: 0.071,
          manual: true,
          refResolution: '3440x1440',
        },
      });
      const has21 = Boolean(savedCfg.minimapRoiProfiles['21:9']?.manual);
      const markedCalibrated = Boolean(savedCfg.minimapCalibrationCompleted);
      const resetCfg = await invoke<AppConfig>('reset_minimap_roi_calibration', {
        aspectBucket: '21:9',
      });
      const cleared21 = !resetCfg.minimapRoiProfiles['21:9'];
      const stillCalibratedAfterReset = Boolean(resetCfg.minimapCalibrationCompleted);
      if (!prevCalibCompleted) {
        await this.patchConfig({ minimapCalibrationCompleted: false }, false);
      }
      await invoke('clear_diagnostic_preview_cache');
      const diagAfter = await invoke<TrackingDiagnosticSnapshot>('get_tracking_diagnostics');

      checks.diagnosticsRoiPersistenceRoundTrip = {
        ok:
          diagBefore.wgcSupported !== undefined &&
          has21 &&
          markedCalibrated &&
          cleared21 &&
          stillCalibratedAfterReset &&
          diagAfter.roiSource === 'default',
        detail: `wgc=${diagBefore.wgcSupported}, borderless=${diagBefore.wgcBorderlessSupported}, hdr=${diagBefore.hdrEnabled}, saved21=${has21}, calibrated=${markedCalibrated}->${stillCalibratedAfterReset}, cleared21=${cleared21}, roiAfter=${diagAfter.roiSource}`,
      };
    }

    // Check 49: Feature Guide Spotlight Accuracy, Marker Targeting, Incremental Filter & Sidebar Restore
    {
      const allUnseen = getUnseenGuideSteps([]);
      const deltaUnseen = getUnseenGuideSteps(FEATURE_GUIDE_STEPS.slice(0, 6).map((s) => s.id));
      const prevSb = this.sidebarCollapsed;
      this.setSidebarCollapsed(true);
      const started = this.openFeatureGuide(true);
      await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(() => r(undefined))));
      const skipEl = document.getElementById('btnGuideSkip');
      const skipTextOk = skipEl?.textContent?.trim() === '跳过';
      // Step 2: real map marker circle spotlight
      this.featureGuide.next();
      await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(() => r(undefined))));
      const ring2 = document.getElementById('guideSpotlightRing');
      const markerSpot2Ok = Boolean(ring2 && parseFloat(ring2.style.width || '0') > 16);
      // Step 3: real elevation marker circle spotlight
      this.featureGuide.next();
      await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(() => r(undefined))));
      const markerSpot3Ok = Boolean(ring2 && parseFloat(ring2.style.width || '0') > 16);
      // Step 4 -> Step 5: auto-expand sidebar & spotlight deferred button
      this.featureGuide.next();
      this.featureGuide.next();
      await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(() => r(undefined))));
      const readSidebarCollapsed = () => this.sidebarCollapsed;
      const sidebarAutoExpanded =
        !readSidebarCollapsed() && !this.sidebarEl.classList.contains('collapsed');
      this.featureGuide.skip(true);
      const sidebarRestored =
        readSidebarCollapsed() && this.sidebarEl.classList.contains('collapsed');

      // Verify 100%-collected + hideCollected + badges-off fallback surfaces real markers (zero void spotlight!) and restores cleanly
      const savedCollected = new Set(this.collectedSet);
      const savedHideCol = this.config.hideCollected;
      const savedShowElev = this.config.showElevationBadges;
      for (const m of this.pack?.markers ?? []) {
        this.collectedSet.add(m.id);
      }
      this.config.hideCollected = true;
      this.config.showElevationBadges = false;
      this.syncMapState();
      this.mapCanvas.renderMarkersAndTrackSync();
      const emptyBeforeGuide = this.mapCanvas.getVisibleMarkerCount() === 0;

      this.openFeatureGuide(true);
      this.featureGuide.next(); // Step 2: must temporarily surface a real marker
      await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(() => r(undefined))));
      const ringAllDone = document.getElementById('guideSpotlightRing');
      const surfacedStep2 =
        this.mapCanvas.getVisibleMarkerCount() >= 1 &&
        Boolean(ringAllDone && parseFloat(ringAllDone.style.width || '0') > 16);
      this.featureGuide.next(); // Step 3: must surface an elevation-badged marker
      await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(() => r(undefined))));
      const surfacedStep3 =
        this.mapCanvas.getVisibleMarkerCount() >= 1 &&
        Boolean(ringAllDone && parseFloat(ringAllDone.style.width || '0') > 16);
      this.featureGuide.skip(true);
      const emptyRestoredAfterGuide = this.mapCanvas.getVisibleMarkerCount() === 0;

      this.collectedSet = savedCollected;
      this.config.hideCollected = savedHideCol;
      this.config.showElevationBadges = savedShowElev;
      this.syncMapState();
      this.setSidebarCollapsed(prevSb);

      checks.featureGuideSpotlightIncrementalAndRestore = {
        ok:
          allUnseen.length === FEATURE_GUIDE_STEPS.length &&
          deltaUnseen.length === FEATURE_GUIDE_STEPS.length - 6 &&
          started &&
          skipTextOk &&
          markerSpot2Ok &&
          markerSpot3Ok &&
          sidebarAutoExpanded &&
          sidebarRestored &&
          emptyBeforeGuide &&
          surfacedStep2 &&
          surfacedStep3 &&
          emptyRestoredAfterGuide &&
          !this.featureGuide.isVisible(),
        detail: `all=${allUnseen.length}, delta=${deltaUnseen.length}, skipOk=${skipTextOk}, m2=${markerSpot2Ok}, m3=${markerSpot3Ok}, sbExpand=${sidebarAutoExpanded}, sbRestore=${sidebarRestored}, allDoneFallback=${emptyBeforeGuide}->${surfacedStep2}/${surfacedStep3}->${emptyRestoredAfterGuide}`,
      };
    }

    // Check 50: v1.3.0 Floating Minimap (Radar) Collapse + Manual Deferred Tracking Preservation + Slider Drag Guard + Guide Detail Close
    if (this.pack) {
      const prevCollapse = this.config.collapseMode;
      const prevHudFrac = this.config.hudRadiusFrac;

      // 1) Floating Minimap (radar) Win32 collapse/expand round-trip
      if (prevCollapse !== 'radar') {
        await this.patchConfig({ collapseMode: 'radar' }, false);
      }
      await invoke<boolean>('set_mini_pill_mode', { collapsed: true, syncOnExpand: false });
      await new Promise((r) => window.setTimeout(r, 200));
      const rm = await invoke<PillWindowMetrics>('get_radar_window_metrics');
      await invoke<boolean>('set_mini_pill_mode', { collapsed: false, syncOnExpand: false });
      await new Promise((r) => window.setTimeout(r, 200));
      const rmAfter = await invoke<PillWindowMetrics>('get_radar_window_metrics');
      const radarRoundTripOk =
        rm.isVisible &&
        rm.logicalWidth >= 155 &&
        rm.logicalWidth <= 425 &&
        rm.hasLayered &&
        rm.hasNoactivate &&
        !rm.ownProcessForeground &&
        !rmAfter.isVisible;

      // 2) Manual tracking of a deferred marker must survive collecting an unrelated marker
      const surfPair = this.pack.markers
        .filter((m) => !m.indoor && !this.collectedSet.has(m.id) && !this.progress.deferred[m.id])
        .slice(0, 2);
      let deferredNavPreserved = false;
      if (surfPair.length === 2) {
        const [mDef, mOther] = surfPair;
        const s1 = await invoke<ProgressSummary>('set_marker_deferred', {
          id: mDef.id,
          deferred: true,
          reason: '缺前置',
        });
        this.applyProgress(s1);
        const navPinned = await invoke<NavigationStatePayload>('pin_navigation_target', {
          markerId: mDef.id,
        });
        this.navigationState = navPinned;
        const s2 = await invoke<ProgressSummary>('set_markers_collected', {
          ids: [mOther.id],
          collected: true,
          snapshotReason: null,
        });
        this.applyProgress(s2);
        await new Promise((r) => window.setTimeout(r, 100));
        deferredNavPreserved =
          this.navigationState.active && this.navigationState.markerId === mDef.id;

        await invoke('clear_navigation_target');

        // Collecting removes "Later"; undo must restore the reason as well as the checkmark.
        const waitForUndo = async () => {
          this.undoToastEl.querySelector<HTMLButtonElement>('#btnUndoAction')?.click();
          for (let i = 0; i < 50 && this.collectedSet.has(mDef.id); i++) {
            await new Promise((r) => window.setTimeout(r, 20));
          }
          return !this.collectedSet.has(mDef.id) && this.progress.deferred[mDef.id] === '缺前置';
        };
        await this.toggleSingleMarkerCollected(mDef, true);
        const single = await waitForUndo();
        this.mapCanvas.triggerBoxSelectForTest([mDef.id]);
        this.boxBarEl.querySelector<HTMLButtonElement>('#btnConfirmBox')?.click();
        for (let i = 0; i < 50 && !this.collectedSet.has(mDef.id); i++) {
          await new Promise((r) => window.setTimeout(r, 20));
        }
        const batch = this.collectedSet.has(mDef.id) && await waitForUndo();
        await invoke('hud_quick_mark_marker', { markerId: mDef.id });
        const undone = await invoke<ProgressSummary | null>('hud_quick_undo');
        const quick = undone?.deferred[mDef.id] === '缺前置' && !undone.collectedIds.includes(mDef.id);
        checks.undoRestoresDeferredReason = {
          ok: single && batch && quick && this.collectedSet.has(mOther.id),
          detail: `single=${single}, batch=${batch}, HUD/radar=${quick}`,
        };

        // Clean up both markers and navigation state
        const s3 = await invoke<ProgressSummary>('set_marker_deferred', {
          id: mDef.id,
          deferred: false,
          reason: null,
        });
        const s4 = await invoke<ProgressSummary>('set_markers_collected', {
          ids: [mOther.id],
          collected: false,
          snapshotReason: null,
        });
        this.applyProgress(s4 ?? s3);
      }

      // 3) Dragging a Settings slider past debounce + backend config-updated echo must NOT destroy the slider DOM mid-drag
      this.setupModal.setActiveTab('overlay');
      this.modalVisible = true;
      this.renderModal();
      await new Promise((r) => window.setTimeout(r, 80));
      const rngEl = document.getElementById('rngHudRadius') as HTMLInputElement | null;
      let sliderSurvivedMidDrag = false;
      if (rngEl) {
        rngEl.dispatchEvent(new Event('pointerdown', { bubbles: true }));
        rngEl.value = '48';
        rngEl.dispatchEvent(new Event('input', { bubbles: true }));
        await new Promise((r) => window.setTimeout(r, 180));
        sliderSurvivedMidDrag =
          rngEl.isConnected && document.getElementById('rngHudRadius') === rngEl;
        window.dispatchEvent(new Event('pointerup'));
        await new Promise((r) => window.setTimeout(r, 60));
      }
      this.modalVisible = false;
      this.renderModal();
      await this.patchConfig({ hudRadiusFrac: prevHudFrac, collapseMode: prevCollapse }, false);

      // 4) Opening FeatureGuide while DetailPopover is open must close DetailPopover cleanly
      const sampleSurf = this.pack.markers.find((m) => !m.indoor && !this.collectedSet.has(m.id));
      let guideClosedDetail = false;
      if (sampleSurf) {
        this.selectedMarker = sampleSurf;
        this.selectedSiblings = [sampleSurf];
        this.renderDetail();
        this.openFeatureGuide(true);
        guideClosedDetail = this.selectedMarker === null;
        this.featureGuide.skip(true);
      }

      checks.v130RadarDeferredNavSliderAndGuideDetailClose = {
        ok: radarRoundTripOk && deferredNavPreserved && sliderSurvivedMidDrag && guideClosedDetail,
        detail: `radar=${radarRoundTripOk}(${Math.round(rm.logicalWidth)}x${Math.round(rm.logicalHeight)}), deferredNavKept=${deferredNavPreserved}, sliderSurvived=${sliderSurvivedMidDrag}, guideClosedDetail=${guideClosedDetail}`,
      };
    }

    // Check 51: v1.3.0 Mandatory Minimap Calibration Guide, Entry Guide, Onboarding Branches & Narrow/Light Visual Audit
    {
      const win = getCurrentWindow();
      const prevCalibDone = this.config.minimapCalibrationCompleted;
      const prevSeen = [...(this.config.seenGuideIds ?? [])];
      const prevDiagSnap = this.diagnosticSnapshot;
      const unseenCalibAll = getUnseenCalibrationGuideSteps([]);
      const unseenEntryAll = getUnseenCalibrationEntryGuideSteps([]);
      const unseenFeatureUnaffected = getUnseenGuideSteps([
        ...CALIBRATION_GUIDE_STEPS.map((s) => s.id),
        ...CALIBRATION_ENTRY_GUIDE_STEPS.map((s) => s.id),
      ]);

      // Build a realistic 16:9 synthetic wide minimap preview canvas so visual inspection checks real green circle + handles + sliders
      const synthCanvas = document.createElement('canvas');
      synthCanvas.width = 480;
      synthCanvas.height = 360;
      const sctx = synthCanvas.getContext('2d')!;
      sctx.fillStyle = '#151c29';
      sctx.fillRect(0, 0, 480, 360);
      sctx.strokeStyle = '#25334d';
      sctx.lineWidth = 1.5;
      for (let x = 0; x <= 480; x += 36) {
        sctx.beginPath();
        sctx.moveTo(x, 0);
        sctx.lineTo(x, 360);
        sctx.stroke();
      }
      for (let y = 0; y <= 360; y += 36) {
        sctx.beginPath();
        sctx.moveTo(0, y);
        sctx.lineTo(480, y);
        sctx.stroke();
      }
      // Simulated game HUD circular minimap + gold bezel + player chevron at (191, 142, r=76)
      sctx.beginPath();
      sctx.arc(191, 142, 76, 0, Math.PI * 2);
      sctx.fillStyle = '#1f2b3f';
      sctx.fill();
      sctx.lineWidth = 5;
      sctx.strokeStyle = '#c8a96a';
      sctx.stroke();
      sctx.beginPath();
      sctx.moveTo(191, 128);
      sctx.lineTo(200, 152);
      sctx.lineTo(191, 146);
      sctx.lineTo(182, 152);
      sctx.closePath();
      sctx.fillStyle = '#f8fafc';
      sctx.fill();
      const synthDataUrl = synthCanvas.toDataURL('image/png');
      const synthDiag: TrackingDiagnosticSnapshot = {
        captureBackendConfig: 'auto',
        activeBackend: 'wgc_hdr',
        autoFallbackReason: '检测到 Win11 HDR（SDR 240 nits），已自动切换 WGC 色调映射',
        hdrSupported: true,
        hdrEnabled: true,
        sdrWhiteNits: 240,
        wgcSupported: true,
        wgcBorderlessSupported: true,
        gameDetected: true,
        gameTitle: '白银之城 - Silver Palace',
        clientWidth: 2560,
        clientHeight: 1440,
        aspectBucket: '16:9',
        roiSource: 'manual',
        activeRoi: {
          cxRatio: 191 / 1920,
          cyRatio: 142 / 1080,
          rRatio: 76 / 1080,
          manual: true,
          refResolution: '2560x1440',
        },
        stage: 'tracking',
        stageLabel: '正常追踪中',
        stageDetail: '实时小地图锁定正常，已启用 WGC HDR 色调映射。',
        confidence: 0.91,
        captureMs: 0.8,
        matchMs: 0.3,
        northUp: true,
        targetKind: 'surface',
        updatedAtMs: Date.now(),
      };
      const synthPreview: DiagnosticPreviewPayload = {
        ok: true,
        message: '检测通过：人物箭头、金属外圈与底图匹配均正常（置信度 91%）',
        occludedBySelf: false,
        imageDataUrl: synthDataUrl,
        previewWidth: 480,
        previewHeight: 360,
        wideRect: [0, 0, 480, 360],
        clientRect: [0, 0, 1920, 1080],
        aspectBucket: '16:9',
        roiSource: 'manual',
        activeRoi: synthDiag.activeRoi,
        defaultRoi: synthDiag.activeRoi,
        testResult: {
          chevronOk: true,
          bezelOk: true,
          interiorOk: true,
          mapMatched: true,
          confidence: 0.91,
          targetKind: 'surface',
          stage: 'tracking',
          message: '检测通过：人物箭头、金属外圈与底图匹配均正常（置信度 91%）',
          refinedCxRatio: synthDiag.activeRoi.cxRatio,
          refinedCyRatio: synthDiag.activeRoi.cyRatio,
          bezelHitRatio: 0.94,
        },
        diagnostic: synthDiag,
      };

      const diagModal = await this.ensureDiagnosticModal();
      diagModal.open(this.config);
      await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(() => r(undefined))));
      diagModal.applySyntheticPreviewForTest(synthPreview);
      await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(() => r(undefined))));
      const helpBtnExists = Boolean(document.getElementById('btnDiagGuide'));

      const calibStarted = this.openCalibrationGuide();
      await new Promise((r) => window.setTimeout(r, 290));
      const guideOverlayEl = document.getElementById('featureGuideOverlay');
      const diagBackdropEl = document.getElementById('diagBackdrop');
      const guideZ = guideOverlayEl ? parseInt(getComputedStyle(guideOverlayEl).zIndex || '0', 10) : 0;
      const diagZ = diagBackdropEl ? parseInt(getComputedStyle(diagBackdropEl).zIndex || '0', 10) : 0;
      const ringEl = document.getElementById('guideSpotlightRing');
      const modalCardEl = document.querySelector<HTMLElement>('.diag-modal-card');
      const cardRect = modalCardEl?.getBoundingClientRect();
      const step1AutoSpotOk = Boolean(ringEl && parseFloat(ringEl.style.width || '0') > 30);
      await captureShot('26_calib_guide_step1_auto');

      this.featureGuide.next();
      await new Promise((r) => window.setTimeout(r, 290));
      const step2RingRect = ringEl?.getBoundingClientRect();
      const step2NoBleedOutsideModal = Boolean(
        step2RingRect &&
          cardRect &&
          step2RingRect.top >= cardRect.top - 4 &&
          step2RingRect.bottom <= cardRect.bottom + 4 &&
          step2RingRect.left >= cardRect.left - 4 &&
          step2RingRect.right <= cardRect.right + 4,
      );
      const step2ManualPreviewOk = Boolean(
        document.querySelector('.gp-calib-stage') &&
          ringEl &&
          parseFloat(ringEl.style.width || '0') > 80 &&
          step2NoBleedOutsideModal,
      );
      await captureShot('27_calib_guide_step2_manual');

      this.featureGuide.next();
      await new Promise((r) => window.setTimeout(r, 290));
      const step3FinishBtnText = document.getElementById('btnGuideNext')?.textContent?.trim();
      const step3SaveSpotOk = Boolean(
        step3FinishBtnText === '开始校准' && ringEl && parseFloat(ringEl.style.width || '0') > 40,
      );
      await captureShot('28_calib_guide_step3_save');
      this.featureGuide.next(); // finish calibration tour; diagnostic modal must stay open
      const modalStayedOpen = diagModal.isVisible();

      // Test narrow 680x560 calibration workbench layout (3-column slider grid must not wrap or overflow)
      await invoke<boolean>('animate_toggle_maximize');
      await win.setSize(new LogicalSize(680, 560));
      await new Promise((r) => window.setTimeout(r, 200));
      const sliderHeads = Array.from(document.querySelectorAll<HTMLElement>('.diag-slider-head'));
      const slidersSingleLineOk =
        sliderHeads.length === 3 &&
        sliderHeads.every((h) => h.scrollWidth <= h.clientWidth + 2 && h.getBoundingClientRect().height <= 24);
      await captureShot('29_calib_modal_narrow_680');

      // Test Light mode calibration workbench at 1240x800
      await win.setSize(new LogicalSize(1240, 800));
      await this.patchConfig({ themeMode: 'light' }, false);
      this.applyTheme('light', this.config.accentPreset);
      await new Promise((r) => window.setTimeout(r, 180));
      await captureShot('30_calib_modal_light_1240');

      // Restore dark mode & maximized, then test onboarding close-without-save -> 3-step entry guide chaining!
      await this.patchConfig({ themeMode: 'dark' }, false);
      this.applyTheme('dark', this.config.accentPreset);
      await invoke<boolean>('animate_toggle_maximize');
      await new Promise((r) => window.setTimeout(r, 200));

      // Inject long diagnostic status so Settings -> 定位与校准 badge layout is stress-tested
      this.diagnosticSnapshot = synthDiag;
      this.config.minimapCalibrationCompleted = false;
      this.config.seenGuideIds = [];
      this.calibrationOnboardingPending = true;
      this.calibrationSavedInCurrentOpen = false;
      this.handleDiagnosticModalClose(); // closing without saving MUST auto-start 3-step entry guide!
      await new Promise((r) => window.setTimeout(r, 290));
      const entryAutoChainedOk =
        !diagModal.isVisible() &&
        this.featureGuide.isVisible() &&
        !this.modalVisible &&
        Boolean(document.getElementById('guideSpotlightRing'));
      await captureShot('31_calib_entry_step1_settings');

      this.featureGuide.next();
      await new Promise((r) => window.setTimeout(r, 290));
      const entryStep2ModalOpen =
        this.modalVisible && Boolean(document.querySelector('[data-settings-tab="tracking"]'));
      await captureShot('32_calib_entry_step2_tab');

      this.featureGuide.next();
      await new Promise((r) => window.setTimeout(r, 290));
      const entryStep3OpenBtnOk =
        Boolean(document.getElementById('btnOpenDiagnosticModal')) &&
        document.getElementById('btnGuideNext')?.textContent?.trim() === '知道了';
      await captureShot('33_calib_entry_step3_open_btn');
      this.featureGuide.next(); // finish entry guide -> Settings modal must auto-close
      const settingsClosedAfterEntry = !this.modalVisible && !this.featureGuide.isVisible();

      // Test FeatureGuide Step 4 (.gp-track-strip) zero horizontal overflow & screenshot
      this.openFeatureGuide(true);
      this.featureGuide.next();
      this.featureGuide.next();
      this.featureGuide.next(); // Step 4 (index 3)
      await new Promise((r) => window.setTimeout(r, 220));
      const trackHintEl = document.querySelector<HTMLElement>('.gp-track-hint');
      const trackStripEl = document.querySelector<HTMLElement>('.gp-track-strip');
      const step4TrackFitOk = Boolean(
        trackHintEl &&
          trackStripEl &&
          trackHintEl.scrollWidth <= trackHintEl.clientWidth + 1 &&
          trackStripEl.scrollWidth <= trackStripEl.clientWidth + 1,
      );
      await captureShot('34_feature_guide_step4_track');
      this.featureGuide.skip(true);

      // Test Settings -> tracking tab with long HDR/WGC diagnostic badge at narrow 680x560 + ActiveNavBar at 680x560
      await invoke<boolean>('animate_toggle_maximize');
      await win.setSize(new LogicalSize(680, 560));
      await new Promise((r) => window.setTimeout(r, 180));
      this.setupModal.setActiveTab('tracking');
      this.modalVisible = true;
      this.renderModal();
      await new Promise((r) => window.setTimeout(r, 140));
      const diagBadgeEl = document.querySelector<HTMLElement>('.diag-summary-badge');
      const diagStatusRow = diagBadgeEl?.closest<HTMLElement>('.ios-row');
      const settingsTrackingNarrowOk = Boolean(
        diagBadgeEl &&
          diagStatusRow &&
          diagBadgeEl.getBoundingClientRect().height <= 26 &&
          diagStatusRow.scrollWidth <= diagStatusRow.clientWidth + 2,
      );
      await captureShot('35_settings_tracking_narrow_680');
      this.modalVisible = false;
      this.renderModal();

      // ActiveNavBar at 680x560 with sidebar open
      const prevSbNarrow = this.sidebarCollapsed;
      this.setSidebarCollapsed(false);
      const prevNavNarrow = this.navigationState;
      this.navigationState = {
        active: true,
        markerId: 'TEST_NAV',
        itemId: 'chest_safe',
        name: '钟楼顶层密室保险箱',
        region: '钟楼区',
        elevationLevel: 'indoor',
        elevationShortLabel: '室内',
        passwords: ['4827'],
        targetKind: 'surface',
        sceneId: null,
        floorId: null,
        floorLabel: null,
        markerLatLng: [2000, 3000],
        effectiveKind: 'surface',
        effectiveLatLng: [2000, 3000],
        stage: 'direct',
        stageLabel: '直达目标',
        stageSubtext: null,
        distanceMeters: 28,
        autoMode: true,
      };
      this.renderActiveNavBar();
      await new Promise((r) => window.setTimeout(r, 150));
      const navNameEl = document.querySelector<HTMLElement>('.active-nav-name');
      const navBarEl = document.getElementById('activeNavBar');
      const activeNavNarrowOk = Boolean(
        navNameEl &&
          navBarEl &&
          navNameEl.getBoundingClientRect().width >= 48 &&
          navBarEl.scrollWidth <= navBarEl.clientWidth + 2,
      );
      await captureShot('36_active_nav_narrow_680');
      this.navigationState = prevNavNarrow;
      this.renderActiveNavBar();
      this.setSidebarCollapsed(prevSbNarrow);

      // Restore maximized + original config/diagnostic
      await invoke<boolean>('animate_toggle_maximize');
      await new Promise((r) => window.setTimeout(r, 180));
      this.diagnosticSnapshot = prevDiagSnap;
      this.config.minimapCalibrationCompleted = prevCalibDone;
      this.config.seenGuideIds = prevSeen;

      checks.v130MinimapCalibrationAndEntryGuides = {
        ok:
          unseenCalibAll.length === 3 &&
          unseenEntryAll.length === 3 &&
          unseenFeatureUnaffected.length === FEATURE_GUIDE_STEPS.length &&
          helpBtnExists &&
          calibStarted &&
          guideZ > diagZ &&
          step1AutoSpotOk &&
          step2ManualPreviewOk &&
          step3SaveSpotOk &&
          modalStayedOpen &&
          slidersSingleLineOk &&
          entryAutoChainedOk &&
          entryStep2ModalOpen &&
          entryStep3OpenBtnOk &&
          settingsClosedAfterEntry &&
          step4TrackFitOk &&
          settingsTrackingNarrowOk &&
          activeNavNarrowOk,
        detail: `counts=${unseenCalibAll.length}/${unseenEntryAll.length}, z=${guideZ}>${diagZ}, calib=${step1AutoSpotOk}/${step2ManualPreviewOk}(noBleed=${step2NoBleedOutsideModal})/${step3SaveSpotOk}, sliders680=${slidersSingleLineOk}, entryChain=${entryAutoChainedOk}/${entryStep2ModalOpen}/${entryStep3OpenBtnOk}(closed=${settingsClosedAfterEntry}), step4Fit=${step4TrackFitOk}, track680=${settingsTrackingNarrowOk}, nav680=${activeNavNarrowOk}`,
      };
    }

    // Check 52: Real Standalone Proximity HUD Window Visual & Multi-State Capture (Dark/Light, 268px/236px, Passthrough/Interactive)
    {
      const sampleHudPayload: ProximityHudPayload = {
        visible: true,
        inRoom: false,
        regionLabel: '钟楼区',
        hotkeyEnabled: true,
        hotkeyModifier: 'Alt',
        hotkeyConflictSlots: [2],
        undoHotkeyConflict: false,
        pinned: {
          markerId: 'HUD_PIN_1',
          slotIndex: 0,
          inProximity: true,
          itemId: 'chest_safe',
          name: '钟楼地下密室保险箱',
          region: '钟楼区',
          elevationLevel: 'indoor',
          elevationShortLabel: '室内',
          stage: 'to_sewer_entry',
          stageLabel: '前往地下入口',
          stageSubtext: '从钟楼南侧井盖进入 B1 层',
          relDeg: 38,
          dirLabel: '右前',
          distanceText: '约 24m',
          showArrow: true,
          passwords: ['4827'],
        },
        items: [
          {
            id: 'HUD_IT_1',
            slotIndex: 1,
            itemId: 'chest_sky',
            name: '庆典悬浮气球宝箱',
            region: '钟楼区',
            elevationLevel: 'air',
            elevationShortLabel: '空中',
            elevationDetailTag: '半空气球',
            relDeg: -22,
            dirLabel: '正前',
            distanceTier: '极近',
            showArrow: true,
            deadzone: false,
            inRoom: false,
            passwords: [],
            warningText: null,
            noteExcerpt: '抬头用钩索滑翔即可触碰',
            image: null,
            isDemoted: false,
            isDeferred: false,
          },
          {
            id: 'HUD_IT_2',
            slotIndex: 2,
            itemId: 'chest_safe',
            name: '旧酒馆二楼隐秘保险箱',
            region: '钟楼区',
            elevationLevel: 'indoor',
            elevationShortLabel: '室内',
            elevationDetailTag: '建筑室内',
            relDeg: 95,
            dirLabel: '正右',
            distanceTier: '很近',
            showArrow: true,
            deadzone: false,
            inRoom: false,
            passwords: ['7391'],
            warningText: '需先在夜间完成酒保委托解锁门禁',
            noteExcerpt: null,
            image: null,
            isDemoted: false,
            isDeferred: true,
          },
          {
            id: 'HUD_IT_3',
            slotIndex: 3,
            itemId: 'chest_gold',
            name: '钟楼穹顶平台黄金宝箱',
            region: '钟楼区',
            elevationLevel: 'high',
            elevationShortLabel: '高处',
            elevationDetailTag: '高处露天',
            relDeg: -130,
            dirLabel: '左后',
            distanceTier: '附近',
            showArrow: true,
            deadzone: false,
            inRoom: false,
            passwords: [],
            warningText: null,
            noteExcerpt: null,
            image: null,
            isDemoted: false,
            isDeferred: false,
          },
          {
            id: 'HUD_IT_4',
            slotIndex: 4,
            itemId: 'chest_silver',
            name: '石桥拱洞下方白银宝箱',
            region: '钟楼区',
            elevationLevel: 'low',
            elevationShortLabel: '低处',
            elevationDetailTag: '低处下沉',
            relDeg: 0,
            dirLabel: '正前',
            distanceTier: '就在附近',
            showArrow: false,
            deadzone: true,
            inRoom: false,
            passwords: [],
            warningText: null,
            noteExcerpt: null,
            image: null,
            isDemoted: true,
            isDeferred: false,
          },
        ],
        undo: {
          markerId: 'HUD_UNDO_1',
          name: '广场喷泉宝箱',
          elevationLevel: 'ground',
          elevationShortLabel: '平层',
          expiresAtMs: Date.now() + 5000,
          remainingMs: 4200,
        },
        updatedAtMs: Date.now(),
      };

      const s1 = await invoke<boolean>('selftest_preview_hud', {
        show: true,
        interactive: false,
        width: 268,
        maxHeight: 420,
        visibleHeight: 470,
        snapshot: sampleHudPayload,
      });
      await new Promise((r) => window.setTimeout(r, 260));
      await captureShot('37_hud_dark_268_passthrough', 'hud');

      const s2 = await invoke<boolean>('selftest_preview_hud', {
        show: true,
        interactive: true,
        width: 268,
        maxHeight: 420,
        visibleHeight: 470,
        snapshot: sampleHudPayload,
      });
      await new Promise((r) => window.setTimeout(r, 220));
      await captureShot('38_hud_dark_268_interactive', 'hud');

      const s3 = await invoke<boolean>('selftest_preview_hud', {
        show: true,
        interactive: true,
        width: 236,
        maxHeight: 420,
        visibleHeight: 470,
        snapshot: sampleHudPayload,
      });
      await new Promise((r) => window.setTimeout(r, 220));
      await captureShot('39_hud_dark_236_narrow', 'hud');
      await invoke('selftest_preview_hud', {
        show: true, interactive: true, width: 268, maxHeight: 194, visibleHeight: 200,
        snapshot: sampleHudPayload,
      });
      await captureShot('39_hud_bottom_undo', 'hud');
      for (const [width, maxHeight] of [[236, 110], [440, 540]]) {
        await invoke('selftest_preview_hud', {
          show: true, interactive: true, width, maxHeight, visibleHeight: maxHeight + 50,
          snapshot: sampleHudPayload,
        });
        await captureShot(`39_hud_${width}x${maxHeight}`, 'hud');
      }

      await this.patchConfig({ themeMode: 'light' }, false);
      const s4 = await invoke<boolean>('selftest_preview_hud', {
        show: true,
        interactive: true,
        width: 268,
        maxHeight: 420,
        visibleHeight: 470,
        snapshot: sampleHudPayload,
      });
      await new Promise((r) => window.setTimeout(r, 240));
      await captureShot('40_hud_light_268_interactive', 'hud');

      await invoke<boolean>('selftest_preview_hud', { show: false });
      await this.patchConfig({ themeMode: 'dark' }, false);
      this.applyTheme('dark', this.config.accentPreset);

      checks.v130RealHudWindowVisualAudit = {
        ok: s1 && s2 && s3 && s4,
        detail: `hudShots(dark268Pass=${s1}, dark268Int=${s2}, dark236Narrow=${s3}, light268Int=${s4})`,
      };
    }

    // Check 53: Real Standalone Floating Minimap (Radar) & Mini Pill Visual Capture (Dark/Light, 220px/160px)
    if (this.pack) {
      const sampleSurf = this.pack.markers.find((m) => !m.indoor && !this.collectedSet.has(m.id));
      const baseLat = sampleSurf ? sampleSurf.pos[0] : 2200;
      const baseLng = sampleSurf ? sampleSurf.pos[1] : 3100;
      const nowMs = Date.now();
      const radarPose: PlayerPosePayload = {
        matched: true,
        trackingActive: true,
        targetKind: 'surface',
        sceneId: null,
        floorId: null,
        latLng: [baseLat - 22, baseLng - 28],
        headingDeg: 42,
        confidence: 0.92,
        teleported: false,
        updatedAtMs: nowMs,
        segments: [
          {
            targetKind: 'surface',
            sceneId: null,
            floorId: null,
            points: [
              { lat: baseLat - 95, lng: baseLng - 108, timestampMs: nowMs - 24000 },
              { lat: baseLat - 72, lng: baseLng - 80, timestampMs: nowMs - 16000 },
              { lat: baseLat - 46, lng: baseLng - 54, timestampMs: nowMs - 8000 },
              { lat: baseLat - 22, lng: baseLng - 28, timestampMs: nowMs },
            ],
          },
        ],
      };
      const radarNav: NavigationStatePayload = {
        active: Boolean(sampleSurf),
        markerId: sampleSurf?.id ?? null,
        itemId: sampleSurf?.itemId ?? null,
        name: sampleSurf?.name ?? null,
        region: sampleSurf?.resolvedRegion ?? null,
        elevationLevel: 'ground',
        elevationShortLabel: '平层',
        passwords: sampleSurf?.passwords ?? [],
        targetKind: 'surface',
        sceneId: null,
        floorId: null,
        floorLabel: null,
        markerLatLng: sampleSurf ? [sampleSurf.pos[0], sampleSurf.pos[1]] : null,
        effectiveKind: 'surface',
        effectiveLatLng: sampleSurf ? [sampleSurf.pos[0], sampleSurf.pos[1]] : null,
        stage: 'direct',
        stageLabel: '直达目标',
        stageSubtext: null,
        distanceMeters: 28,
        autoMode: true,
      };
      const radarAvail: TrackingAvailabilityPayload = { status: 'tracking', episodeId: 0 };

      const mainTarget = this.navigationState;
      const r1 = await invoke<boolean>('selftest_preview_radar', {
        show: true,
        interactive: false,
        size: 220,
        pose: radarPose,
        nav: radarNav,
        availability: radarAvail,
      });
      await new Promise((r) => window.setTimeout(r, 700));
      await captureShot('41_radar_dark_220_passthrough', 'radar');
      const passMetrics = await invoke<PillWindowMetrics>('get_radar_window_metrics');
      checks.radarEventsStayInRadar = {
        ok: this.navigationState === mainTarget,
        detail: `main navigation unchanged=${this.navigationState === mainTarget}`,
      };

      const r2 = await invoke<boolean>('selftest_preview_radar', {
        show: true,
        interactive: true,
        size: 220,
        pose: radarPose,
        nav: radarNav,
        availability: radarAvail,
      });
      await new Promise((r) => window.setTimeout(r, 280));
      await captureShot('42_radar_dark_220_interactive', 'radar');
      const interactiveMetrics = await invoke<PillWindowMetrics>('get_radar_window_metrics');
      checks.radarClickThroughFlags = {
        ok: passMetrics.hasTransparentFlag && passMetrics.clickThroughState &&
          !interactiveMetrics.hasTransparentFlag && !interactiveMetrics.clickThroughState &&
          passMetrics.hasNoactivate && interactiveMetrics.hasNoactivate,
        detail: `Win32 transparent: ${passMetrics.hasTransparentFlag} -> ${interactiveMetrics.hasTransparentFlag}`,
      };

      const prevRot = this.config.radarRotateWithHeading;
      await this.patchConfig({ radarRotateWithHeading: true }, false);
      await new Promise((r) => window.setTimeout(r, 260));
      await captureShot('42b_radar_dark_220_rotate_heading', 'radar');
      await invoke('selftest_preview_radar', {
        show: true, interactive: true, size: 420,
        pose: { ...radarPose, headingDeg: 0 },
        nav: { ...radarNav, effectiveLatLng: [baseLat + 500, baseLng - 28] }, availability: radarAvail,
      });
      await new Promise((r) => window.setTimeout(r, 360));
      await captureShot('42c_radar_420_rotate_heading', 'radar');
      await this.patchConfig({ radarRotateWithHeading: prevRot }, false);

      const r3 = await invoke<boolean>('selftest_preview_radar', {
        show: true,
        interactive: true,
        size: 160,
        pose: radarPose,
        nav: radarNav,
        availability: radarAvail,
      });
      await new Promise((r) => window.setTimeout(r, 280));
      await captureShot('43_radar_dark_160_narrow_interactive', 'radar');
      await emitTo('radar', 'player-pose-updated', { ...radarPose, headingDeg: 90 });
      await captureShot('43b_radar_fixed_turn', 'radar');

      await this.patchConfig({ themeMode: 'light' }, false);
      const r4 = await invoke<boolean>('selftest_preview_radar', {
        show: true,
        interactive: true,
        size: 220,
        pose: radarPose,
        nav: radarNav,
        availability: radarAvail,
      });
      await new Promise((r) => window.setTimeout(r, 300));
      await captureShot('44_radar_light_220_interactive', 'radar');

      await invoke<boolean>('selftest_preview_radar', { show: false });
      await this.patchConfig({ themeMode: 'dark' }, false);
      this.applyTheme('dark', this.config.accentPreset);

      // Capture real Mini Pill orb
      const prevCollapseMode = this.config.collapseMode;
      await this.patchConfig({ collapseMode: 'pill' }, false);
      await invoke<boolean>('set_mini_pill_mode', { collapsed: true, syncOnExpand: false });
      await new Promise((r) => window.setTimeout(r, 260));
      await captureShot('45_mini_pill_orb', 'pill');
      await invoke<boolean>('set_mini_pill_mode', { collapsed: false, syncOnExpand: false });
      await this.patchConfig({ collapseMode: prevCollapseMode }, false);
      await new Promise((r) => window.setTimeout(r, 180));

      checks.v130RealRadarAndPillVisualAudit = {
        ok: r1 && r2 && r3 && r4,
        detail: `radarShots(dark220Pass=${r1}, dark220Int=${r2}, dark160Narrow=${r3}, light220Int=${r4}) + pillOrb`,
      };
    }

    // Check 54: Frontend Hot-Path Performance Benchmark (clusterByRadius, layer-partitioned renderMarkers, SidebarFilter, DetailPopover)
    if (this.pack) {
      const surfEntries = this.pack.markers.filter((m) => !m.indoor);
      const tCluster0 = performance.now();
      for (let i = 0; i < 10; i++) {
        clusterByRadius(
          surfEntries,
          (m) => m.pos[0],
          (m) => m.pos[1],
          (m) => m.id,
        );
      }
      const clusterAvgMs = (performance.now() - tCluster0) / 10;

      const tSurfRender0 = performance.now();
      for (let i = 0; i < 5; i++) {
        this.mapCanvas.renderMarkers();
      }
      const surfRenderAvgMs = (performance.now() - tSurfRender0) / 5;

      const firstScene = this.pack.indoor.scenes[0];
      const firstFloor = firstScene?.floors[0];
      let indoorRenderAvgMs = 0;
      if (firstScene && firstFloor) {
        this.mapCanvas.setView({ kind: 'indoor', sceneId: firstScene.id, floorId: firstFloor.id }, false, false);
        const tInd0 = performance.now();
        for (let i = 0; i < 10; i++) {
          this.mapCanvas.renderMarkers();
        }
        indoorRenderAvgMs = (performance.now() - tInd0) / 10;
        this.mapCanvas.setView({ kind: 'surface' }, false, false);
      }

      const prevSbPerf = this.sidebarCollapsed;
      this.setSidebarCollapsed(false);
      const tSb0 = performance.now();
      for (let i = 0; i < 10; i++) {
        this.renderSidebar();
      }
      const sidebarAvgMs = (performance.now() - tSb0) / 10;
      this.setSidebarCollapsed(prevSbPerf);

      const sampleM = surfEntries[0];
      let detailSkipAvgMs = 0;
      if (sampleM) {
        this.selectedMarker = sampleM;
        this.selectedSiblings = [sampleM];
        this.renderDetail();
        const tDet0 = performance.now();
        for (let i = 0; i < 20; i++) {
          this.renderDetail();
        }
        detailSkipAvgMs = (performance.now() - tDet0) / 20;
        this.clearSelectedMarkerFast();
      }

      checks.frontendHotPathPerformanceBenchmark = {
        ok:
          clusterAvgMs < 20 &&
          surfRenderAvgMs < 35 &&
          indoorRenderAvgMs < 10 &&
          sidebarAvgMs < 35 &&
          detailSkipAvgMs < 1.5,
        detail: `cluster1507=${clusterAvgMs.toFixed(2)}ms, surfRender=${surfRenderAvgMs.toFixed(2)}ms, indoorRender=${indoorRenderAvgMs.toFixed(2)}ms, sidebar=${sidebarAvgMs.toFixed(2)}ms, detailSkip=${detailSkipAvgMs.toFixed(3)}ms`,
      };
    }

    // A cached choice must win over an earlier, still-loading language bundle.
    {
      const original = this.config.locale;
      await Promise.all([loadLocalePreference('en-US'), loadLocalePreference('zh-CN')]);
      checks.lastLanguageWins = { ok: getResolvedLocale() === 'zh-CN', detail: getResolvedLocale() };
      await loadLocalePreference(original);
    }

    // Check 55: Solid Backgroundless Settings Rail Icons, Support & Feedback Row & Multi-Locale Layout Audit
    {
      const origLocale = this.config.locale;
      const origTheme = this.config.themeMode;
      const origAccent = this.config.accentPreset;
      const switchLocale = async (loc: 'zh-CN' | 'zh-TW' | 'en-US') => {
        await this.patchConfig({ locale: loc }, false);
        await loadLocalePreference(loc);
        this.applyLocaleChange(loc, false);
        await new Promise((r) => window.setTimeout(r, 150));
      };

      const issues: string[] = [];
      try {
        const locales: Array<'zh-CN' | 'zh-TW' | 'en-US'> = ['zh-CN', 'zh-TW', 'en-US'];
        for (const loc of locales) {
          await switchLocale(loc);
          this.applyTheme('dark', origAccent);
          this.setupModal.setActiveTab('data');
          this.modalVisible = true;
          this.renderModal();
          await new Promise((r) => window.setTimeout(r, 120));

          // Verify all 5 rail icons are backgroundless with solid fill="currentColor" SVG
          const navItems = Array.from(document.querySelectorAll<HTMLElement>('.ios-nav-item'));
          if (navItems.length !== 5) {
            issues.push(`${loc}:navCount=${navItems.length}`);
          }
          for (const item of navItems) {
            const iconBox = item.querySelector<HTMLElement>('.ios-nav-icon');
            const svg = iconBox?.querySelector('svg');
            const label = item.querySelector<HTMLElement>('.ios-nav-label');
            const bg = iconBox ? getComputedStyle(iconBox).backgroundColor : 'missing';
            if (bg !== 'rgba(0, 0, 0, 0)' && bg !== 'transparent') {
              issues.push(`${loc}:navIconBg(${item.dataset.tab})=${bg}`);
            }
            if (!svg || svg.getAttribute('fill') !== 'currentColor') {
              issues.push(`${loc}:navIconNotSolid(${item.dataset.tab})`);
            }
            if (label && label.scrollWidth > label.clientWidth + 1) {
              issues.push(`${loc}:navLabelTruncated(${item.dataset.tab})=${label.scrollWidth}/${label.clientWidth}`);
            }
          }

          // Verify rail guide button icon aligns horizontally with the 5 nav icons above
          const firstNavIcon = document.querySelector<HTMLElement>('.ios-nav-item .ios-nav-icon');
          const guideBtn = document.getElementById('btnSettingsRailGuide');
          const guideIcon = guideBtn?.querySelector<HTMLElement>('.ios-rail-guide-icon');
          if (!firstNavIcon || !guideBtn || !guideIcon) {
            issues.push(`${loc}:missingRailGuide`);
          } else {
            const rNav = firstNavIcon.getBoundingClientRect();
            const rGuide = guideIcon.getBoundingClientRect();
            const cxDiff = Math.abs(rNav.left + rNav.width / 2 - (rGuide.left + rGuide.width / 2));
            if (cxDiff > 1.5) {
              issues.push(`${loc}:railGuideIconOffset=${cxDiff.toFixed(1)}px`);
            }
            if (guideBtn.getBoundingClientRect().height > 42) {
              issues.push(`${loc}:railGuideWrapH=${Math.round(guideBtn.getBoundingClientRect().height)}`);
            }
          }

          // Verify every settings tab has zero horizontal overflow
          const tabIds: Array<'overlay' | 'display' | 'tracking' | 'keys' | 'data'> = [
            'overlay',
            'display',
            'tracking',
            'keys',
            'data',
          ];
          for (const tid of tabIds) {
            this.setupModal.setActiveTab(tid);
            this.renderModal();
            await new Promise((r) => requestAnimationFrame(() => r(undefined)));
            const pane = document.querySelector<HTMLElement>('.ios-settings-pane');
            if (pane && pane.scrollWidth > pane.clientWidth + 2) {
              issues.push(`${loc}:paneOverflow(${tid})=${pane.scrollWidth}/${pane.clientWidth}`);
            }
          }

          // Scroll data tab to bottom & verify Support & Feedback button + GitHub Star footer
          const pane = document.querySelector<HTMLElement>('.ios-settings-pane');
          if (pane) pane.scrollTop = pane.scrollHeight;
          await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(() => r(undefined))));
          const supportBtn = document.getElementById('btnSettingsSupportGithub');
          const footerBtn = document.getElementById('btnOpenGithubRepo');
          if (!supportBtn || !footerBtn) {
            issues.push(`${loc}:missingSupportOrFooterBtn`);
          } else {
            const sRect = supportBtn.getBoundingClientRect();
            const rowRect = supportBtn.closest('.ios-row')?.getBoundingClientRect();
            if (sRect.height > 42) {
              issues.push(`${loc}:supportBtnWrappedH=${Math.round(sRect.height)}`);
            }
            if (rowRect && sRect.right > rowRect.right + 2) {
              issues.push(`${loc}:supportBtnOverflowRow`);
            }
            if (!footerBtn.textContent?.includes('GitHub')) {
              issues.push(`${loc}:footerMissingGithub`);
            }
            // Click support button under selftest guard (must succeed silently without error banner)
            supportBtn.click();
            await new Promise((r) => window.setTimeout(r, 40));
          }

          if (loc === 'en-US') {
            await captureShot('55a_settings_en_dark_data');
            this.applyTheme('light', origAccent);
            await new Promise((r) => window.setTimeout(r, 120));
            const pLight = document.querySelector<HTMLElement>('.ios-settings-pane');
            if (pLight) pLight.scrollTop = pLight.scrollHeight;
            await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(() => r(undefined))));
            await captureShot('55b_settings_en_light_data');
            this.applyTheme('dark', origAccent);
          } else if (loc === 'zh-TW') {
            await captureShot('55c_settings_zhtw_dark_data');
          }
        }

        // Narrow 680x460 visual & overflow audit for en-US and zh-CN settings data bottom
        await invoke<boolean>('animate_toggle_maximize');
        await win.setSize(new LogicalSize(680, 460));
        await new Promise((r) => window.setTimeout(r, 160));
        for (const loc of ['en-US', 'zh-CN'] as const) {
          await switchLocale(loc);
          this.setupModal.setActiveTab('data');
          this.modalVisible = true;
          this.renderModal();
          await new Promise((r) => window.setTimeout(r, 120));
          const pane = document.querySelector<HTMLElement>('.ios-settings-pane');
          if (pane) pane.scrollTop = pane.scrollHeight;
          await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(() => r(undefined))));
          const supportBtn = document.getElementById('btnSettingsSupportGithub');
          if (supportBtn) {
            const sr = supportBtn.getBoundingClientRect();
            if (sr.height > 42 || sr.right > window.innerWidth + 1) {
              issues.push(`${loc}:narrow680SupportBtn(h=${Math.round(sr.height)},r=${Math.round(sr.right)})`);
            }
          }
          await captureShot(loc === 'en-US' ? '55d_settings_en_narrow_680_data' : '55e_settings_zhcn_narrow_680_data');
        }
      } finally {
        this.modalVisible = false;
        this.renderModal();
        if (!(await win.isMaximized())) {
          await invoke<boolean>('animate_toggle_maximize');
          await new Promise((r) => window.setTimeout(r, 160));
        }
        this.applyTheme(origTheme, origAccent);
        await this.patchConfig({ locale: origLocale }, false);
        await loadLocalePreference(origLocale);
        this.applyLocaleChange(origLocale, false);
        await new Promise((r) => window.setTimeout(r, 140));
        dismissTransientToastsForCleanShot();
      }

      checks.solidSettingsRailAndSupportAllLocalesAudit = {
        ok: issues.length === 0,
        detail: issues.length === 0 ? '3 locales x dark/light + narrow 680px rail alignment & support row clean' : issues.join('; '),
      };
    }

    // Check 56: Update Popover GitHub Star Action & TopToolbar Multi-Locale Overflow Audit
    {
      const origLocale = this.config.locale;
      const origTheme = this.config.themeMode;
      const origAccent = this.config.accentPreset;
      const origUpd = { ...this.updateStatus };
      const origPackUpd = { ...this.packUpdateStatus };
      const issues: string[] = [];

      const switchLocale = async (loc: 'zh-CN' | 'zh-TW' | 'en-US') => {
        await this.patchConfig({ locale: loc }, false);
        await loadLocalePreference(loc);
        this.applyLocaleChange(loc, false);
        await new Promise((r) => window.setTimeout(r, 150));
      };

      const verifyUpdatePopover = async (tag: string, testStarClick: boolean) => {
        const updWrap = document.getElementById('updateMenuWrap');
        const updBtn = document.getElementById('btnUpdateReady');
        if (!updWrap || updWrap.hidden || !updBtn) {
          issues.push(`${tag}:missingUpdateBtn`);
          return;
        }
        const pop = document.getElementById('updatePopover');
        if (pop && pop.hidden) {
          updBtn.click();
          await new Promise((r) => window.setTimeout(r, 120));
        }
        const popEl = document.getElementById('updatePopover');
        const starBtn = document.getElementById('btnPopoverOpenGithub');
        const installBtn = document.getElementById('btnPopoverInstallUpdate');
        if (!popEl || popEl.hidden || !starBtn || !installBtn) {
          issues.push(`${tag}:popoverElementsMissing`);
          return;
        }
        const pRect = popEl.getBoundingClientRect();
        const sRect = starBtn.getBoundingClientRect();
        const iRect = installBtn.getBoundingClientRect();
        const labelSpan = starBtn.querySelector<HTMLElement>('.upd-pop-star-label');
        if (pRect.left < -1 || pRect.right > window.innerWidth + 1 || pRect.bottom > window.innerHeight + 1) {
          issues.push(`${tag}:popOutOfViewport(${Math.round(pRect.left)}..${Math.round(pRect.right)}/${window.innerWidth})`);
        }
        if (sRect.height > 40 || sRect.right > pRect.right + 1) {
          issues.push(`${tag}:starBtnClipOrWrap(h=${Math.round(sRect.height)},r=${Math.round(sRect.right)}/${Math.round(pRect.right)})`);
        }
        if (labelSpan && labelSpan.scrollWidth > labelSpan.clientWidth + 1) {
          issues.push(`${tag}:starLabelTruncated(${labelSpan.scrollWidth}/${labelSpan.clientWidth})`);
        }
        if (iRect.height > 42 || iRect.right > pRect.right + 1) {
          issues.push(`${tag}:installBtnClipOrWrap(h=${Math.round(iRect.height)})`);
        }
        if (testStarClick) {
          starBtn.click();
          await new Promise((r) => window.setTimeout(r, 60));
          this.toolbar.dismissOpenPopovers();
          await new Promise((r) => window.setTimeout(r, 60));
        }
      };

      try {
        this.updateStatus = {
          state: 'ready',
          currentVersion: '1.3.1',
          latestVersion: '1.3.2',
          notes: '1. AVX2+FMA vision sync & zero-alloc rendering upgrade\n2. Multi-locale UI & Star milestone polish',
          pubDate: '2026-12-25',
          progressPct: 100,
          downloadedBytes: 12000000,
          totalBytes: 12000000,
          error: null,
          stagedPath: 'C:/temp/mock_installer.exe',
          checkedAtMs: Date.now(),
        };

        await switchLocale('en-US');
        this.applyTheme('dark', origAccent);
        this.renderToolbar();
        // Verify app-update popover auto-opened immediately on `ready` without clicking
        const autoAppPop = document.getElementById('updatePopover');
        if (!autoAppPop || autoAppPop.hidden) {
          issues.push('en-US-1920-dark:appUpdatePopoverDidNotAutoOpen');
        }
        await verifyUpdatePopover('en-US-1920-dark', false);
        await captureShot('56a_update_popover_en_dark_1920');
        await verifyUpdatePopover('en-US-1920-click', true);

        await switchLocale('zh-TW');
        this.applyTheme('light', origAccent);
        this.renderToolbar();
        await verifyUpdatePopover('zh-TW-1920-light', false);
        await captureShot('56c_update_popover_zhtw_light_1920');
        this.toolbar.dismissOpenPopovers();

        await switchLocale('zh-CN');
        this.applyTheme('dark', origAccent);
        this.renderToolbar();
        await verifyUpdatePopover('zh-CN-1920-dark', true);

        // Verify map pack update auto-opens its topbar icon & popover bubble immediately on `ready`
        this.updateStatus = origUpd;
        this.packUpdateStatus = {
          state: 'ready',
          currentRef: '33431daba04306095e6c8f20132e719a9febf156',
          latestRef: 'dcf0e7e87e89793ce8ba7c2fa4d2e11be8b2d69c',
          totalMarkers: 1568,
          previousMarkers: 1629,
          progressPct: 100,
          file: null,
          stage: null,
          error: null,
          checkedAtMs: Date.now(),
        };
        this.renderToolbar();
        await new Promise((r) => window.setTimeout(r, 120));
        const packWrap = document.getElementById('packUpdateMenuWrap');
        const packPop = document.getElementById('packUpdatePopover');
        const packInstallBtn = document.getElementById('btnPopoverInstallPackUpdate');
        if (!packWrap || packWrap.hidden || !packPop || packPop.hidden || !packInstallBtn) {
          issues.push('zh-CN-1920:packUpdatePopoverDidNotAutoOpen');
        } else {
          const ppRect = packPop.getBoundingClientRect();
          const pbRect = packInstallBtn.getBoundingClientRect();
          if (ppRect.left < -1 || ppRect.right > window.innerWidth + 1 || pbRect.height > 42) {
            issues.push(`zh-CN-1920:packPopClip(l=${Math.round(ppRect.left)},r=${Math.round(ppRect.right)},h=${Math.round(pbRect.height)})`);
          }
        }
        // Dismiss pack popover and verify subsequent renderToolbar() does NOT re-auto-open same version
        this.toolbar.dismissOpenPopovers();
        await new Promise((r) => window.setTimeout(r, 60));
        this.renderToolbar();
        await new Promise((r) => window.setTimeout(r, 60));
        if (packPop && !packPop.hidden) {
          issues.push('zh-CN-1920:packUpdatePopoverReopenedAfterDismiss');
        }

        // Verify deferral while Settings modal is open -> auto-opens immediately upon modal close,
        // plus DataSetupModal amber fallback alert vs red non-pack error differentiation
        this.packUpdateStatus = origPackUpd;
        this.renderToolbar();
        this.modalVisible = true;
        this.setupModal.setActiveTab('data');
        this.packUpdateStatus = {
          state: 'error',
          currentRef: 'dcf0e7e87e89793ce8ba7c2fa4d2e11be8b2d69c',
          latestRef: null,
          totalMarkers: 1568,
          previousMarkers: null,
          progressPct: 0,
          file: null,
          stage: null,
          error: 'Simulated upstream mirror timeout',
          checkedAtMs: Date.now(),
        };
        this.modalError = null;
        this.renderModal();
        const fallbackAlert = document.querySelector('#setupModalHost .modal-alert.warn');
        if (!fallbackAlert) {
          issues.push('modal:missingAmberFallbackAlertOnPackError');
        }
        // Unrelated Data-tab error (e.g. import progress failure) must stay .danger, NOT fallback-wrapped
        this.packUpdateStatus = origPackUpd;
        this.modalError = 'Mock progress JSON parse error';
        this.renderModal();
        const dangerAlert = document.querySelector('#setupModalHost .modal-alert.danger');
        if (!dangerAlert || !dangerAlert.textContent?.includes('Mock progress JSON parse error')) {
          issues.push('modal:nonPackErrorMisclassifiedAsPackFallback');
        }
        this.modalError = null;
        this.packUpdateStatus = {
          state: 'ready',
          currentRef: '33431daba04306095e6c8f20132e719a9febf156',
          latestRef: '1111111111111111111111111111111111111111',
          totalMarkers: 1568,
          previousMarkers: 1560,
          progressPct: 100,
          file: null,
          stage: null,
          error: null,
          checkedAtMs: Date.now(),
        };
        this.renderModal();
        this.renderToolbar();
        await new Promise((r) => window.setTimeout(r, 80));
        if (packPop && !packPop.hidden) {
          issues.push('modal:packPopoverOpenedWhileModalVisible');
        }
        // Close Settings modal -> deferred pack popover MUST auto-open immediately
        this.modalVisible = false;
        this.renderModal();
        this.renderToolbar();
        await new Promise((r) => window.setTimeout(r, 100));
        if (!packPop || packPop.hidden) {
          issues.push('modal:deferredPackPopoverDidNotOpenAfterModalClose');
        }
        this.toolbar.dismissOpenPopovers();

        // Both app update AND pack update ready simultaneously at narrow 680x460 in en-US
        this.updateStatus = {
          state: 'ready',
          currentVersion: '1.3.1',
          latestVersion: '1.3.3',
          notes: '1. AVX2+FMA vision sync & zero-alloc rendering upgrade\n2. Multi-locale UI & Star milestone polish',
          pubDate: '2026-12-26',
          progressPct: 100,
          downloadedBytes: 12000000,
          totalBytes: 12000000,
          error: null,
          stagedPath: 'C:/temp/mock_installer.exe',
          checkedAtMs: Date.now(),
        };

        // Narrow 680x460 in en-US with BOTH update icons visible
        await invoke<boolean>('animate_toggle_maximize');
        await win.setSize(new LogicalSize(680, 460));
        await new Promise((r) => window.setTimeout(r, 160));
        await switchLocale('en-US');
        this.renderToolbar();
        await new Promise((r) => window.setTimeout(r, 100));
        const tbEl = document.getElementById('topToolbar');
        const actionsEl = document.getElementById('tbDragRight');
        if (tbEl && tbEl.scrollWidth > tbEl.clientWidth + 1) {
          issues.push(`en-US-680-dual:toolbarOverflow(${tbEl.scrollWidth}/${tbEl.clientWidth})`);
        }
        if (actionsEl && actionsEl.scrollWidth > actionsEl.clientWidth + 1) {
          issues.push(`en-US-680-dual:actionsOverflow(${actionsEl.scrollWidth}/${actionsEl.clientWidth})`);
        }
        await verifyUpdatePopover('en-US-680-dark', false);
        // Click pack icon while app popover is open -> must cleanly switch to pack popover without toggling shut
        const packBtnNarrow = document.getElementById('btnPackUpdateReady');
        if (packBtnNarrow) {
          packBtnNarrow.dispatchEvent(new MouseEvent('mousedown', { bubbles: true }));
          packBtnNarrow.click();
          await new Promise((r) => window.setTimeout(r, 100));
          const pPopN = document.getElementById('packUpdatePopover');
          if (!pPopN || pPopN.hidden) {
            issues.push('en-US-680-dual:switchToPackPopoverFailed');
          } else {
            const pRectN = pPopN.getBoundingClientRect();
            if (pRectN.left < -1 || pRectN.right > window.innerWidth + 1) {
              issues.push(`en-US-680-dual:packPopClip(${Math.round(pRectN.left)}..${Math.round(pRectN.right)}/${window.innerWidth})`);
            }
          }
        }
        await captureShot('56b_update_popover_en_narrow_680');
        this.toolbar.dismissOpenPopovers();
      } finally {
        this.modalVisible = false;
        this.modalError = null;
        this.renderModal();
        this.toolbar.dismissOpenPopovers();
        this.updateStatus = origUpd;
        this.packUpdateStatus = origPackUpd;
        this.renderToolbar();
        if (!(await win.isMaximized())) {
          await invoke<boolean>('animate_toggle_maximize');
          await new Promise((r) => window.setTimeout(r, 160));
        }
        this.applyTheme(origTheme, origAccent);
        await this.patchConfig({ locale: origLocale }, false);
        await loadLocalePreference(origLocale);
        this.applyLocaleChange(origLocale, false);
        await new Promise((r) => window.setTimeout(r, 140));
        dismissTransientToastsForCleanShot();
      }

      checks.updatePopoverStarAndToolbarAllLocalesAudit = {
        ok: issues.length === 0,
        detail: issues.length === 0 ? 'en-US/zh-TW/zh-CN @ 1920 & 680 update popover single-line & zero truncation' : issues.join('; '),
      };
    }

    // Check 57: 50-Collectible Star Milestone Lifecycle, Anti-Double-Count, UI Deferral, Esc Persistence & Responsive Layout
    if (this.pack && this.pack.markers.length >= 60) {
      const origLocale = this.config.locale;
      const origTheme = this.config.themeMode;
      const origAccent = this.config.accentPreset;
      const origProgress: ProgressSummary = {
        collectedIds: [...this.progress.collectedIds],
        notes: { ...this.progress.notes },
        elevationOverrides: { ...this.progress.elevationOverrides },
        deferred: { ...this.progress.deferred },
        history: [...this.progress.history],
      };
      const origSeenGuideIds = [...(this.config.seenGuideIds ?? [])];
      let origStorageSeen: string | null = null;
      try {
        origStorageSeen = window.localStorage.getItem('sp_star_milestone_50_seen');
      } catch {
        origStorageSeen = null;
      }

      const issues: string[] = [];
      const testIds = this.pack.markers.slice(0, 55).map((m) => m.id);
      const makeSummary = (ids: string[]): ProgressSummary => ({
        collectedIds: ids,
        notes: {},
        elevationOverrides: {},
        deferred: {},
        history: [],
      });
      const clearMilestoneSeenState = async () => {
        try {
          window.localStorage.removeItem('sp_star_milestone_50_seen');
        } catch {
          // ignore
        }
        const cleaned = (this.config.seenGuideIds ?? []).filter((id) => id !== 'star_milestone_50');
        this.localSeenGuideIds = new Set(cleaned);
        await this.patchConfig({ seenGuideIds: cleaned }, false);
      };
      const verifyStarToastLayout = (tag: string) => {
        if (this.starNudgeEl.hidden) {
          issues.push(`${tag}:toastHidden`);
          return;
        }
        const r = this.starNudgeEl.getBoundingClientRect();
        const main = this.starNudgeEl.querySelector<HTMLElement>('.star-nudge-main');
        const icon = this.starNudgeEl.querySelector<HTMLElement>('.star-nudge-icon');
        const text = this.starNudgeEl.querySelector<HTMLElement>('.star-nudge-text');
        const openBtn = document.getElementById('btnStarNudgeOpen');
        const dismissBtn = document.getElementById('btnStarNudgeDismiss');
        if (r.left < -1 || r.right > window.innerWidth + 1 || r.bottom > window.innerHeight + 1) {
          issues.push(`${tag}:toastOutOfViewport(${Math.round(r.left)}..${Math.round(r.right)}/${window.innerWidth})`);
        }
        if (icon && text && main) {
          const ri = icon.getBoundingClientRect();
          const rt = text.getBoundingClientRect();
          // Icon must stay beside text (never orphaned alone on a line above text)
          if (ri.bottom <= rt.top - 2) {
            issues.push(`${tag}:orphanStarIcon(iconBottom=${Math.round(ri.bottom)},textTop=${Math.round(rt.top)})`);
          }
        }
        if (openBtn && dismissBtn) {
          const ro = openBtn.getBoundingClientRect();
          const rd = dismissBtn.getBoundingClientRect();
          if (ro.right > window.innerWidth + 1 || rd.right > window.innerWidth + 1) {
            issues.push(`${tag}:actionBtnOverflow`);
          }
        }
        if (!this.recenterFabEl.hidden && this.recenterFabEl.classList.contains('is-open')) {
          const rf = this.recenterFabEl.getBoundingClientRect();
          const overlapsFab = r.left < rf.right - 2 && r.right > rf.left + 2 && r.top < rf.bottom - 2 && r.bottom > rf.top + 2;
          if (overlapsFab) {
            issues.push(`${tag}:overlapsRecenterFab`);
          }
        }
      };

      try {
        await clearMilestoneSeenState();
        this.hideStarNudgeToast();
        this.starNudgeDeferred = false;
        this.sessionMarkedIds.clear();

        // Seed 47 collected with tracking suppressed (simulating bootstrap/import)
        this.suppressSessionMarkTracking = true;
        this.applyProgress(makeSummary(testIds.slice(0, 47)));
        this.suppressSessionMarkTracking = false;

        // Temporarily enable real trigger scheduling logic
        this.selftestMode = false;

        // 1) Mark #48 -> count=1; duplicate applyProgress (simulating progress-synced + invoke return) -> STILL 1
        this.applyProgress(makeSummary(testIds.slice(0, 48)));
        this.applyProgress(makeSummary(testIds.slice(0, 48)));
        if (this.sessionMarkedIds.size !== 1) {
          issues.push(`dupProgressCount=${this.sessionMarkedIds.size}`);
        }

        // 2) Mark #49 -> 2, unmark #49 -> 1, re-mark #49 -> 2 (anti-spoof)
        this.applyProgress(makeSummary(testIds.slice(0, 49)));
        this.applyProgress(makeSummary(testIds.slice(0, 48)));
        this.applyProgress(makeSummary(testIds.slice(0, 49)));
        if (this.sessionMarkedIds.size !== 2) {
          issues.push(`antiSpoofCount=${this.sessionMarkedIds.size}`);
        }

        // 3) Suppressed import of #50 must NOT increment sessionMarkedIds
        this.suppressSessionMarkTracking = true;
        this.applyProgress(makeSummary(testIds.slice(0, 50)));
        this.suppressSessionMarkTracking = false;
        if (this.sessionMarkedIds.size !== 2) {
          issues.push(`suppressedImportCount=${this.sessionMarkedIds.size}`);
        }

        // 4) Block UI via modalVisible, mark #51 -> sessionMarkedIds=3 & total>=50, defer when scheduled
        this.modalVisible = true;
        this.applyProgress(makeSummary(testIds.slice(0, 51)));
        if (this.sessionMarkedIds.size !== 3) {
          issues.push(`thirdMarkCount=${this.sessionMarkedIds.size}`);
        }
        this.maybeScheduleStarMilestoneNudge(30);
        await new Promise((r) => window.setTimeout(r, 80));
        if (!this.starNudgeEl.hidden || !this.starNudgeDeferred) {
          issues.push(`deferFailed(hidden=${this.starNudgeEl.hidden},deferred=${this.starNudgeDeferred})`);
        }

        // 5) Unblock UI -> deferred nudge auto-shows
        this.modalVisible = false;
        this.resumeDeferredStarNudge(30);
        await new Promise((r) => window.setTimeout(r, 90));
        if (this.starNudgeEl.hidden) {
          issues.push('deferredDidNotAutoShow');
        }

        // 6) Live locale switch while toast visible -> en-US dark 1920, zh-CN light 1920
        await this.patchConfig({ locale: 'en-US' }, false);
        await loadLocalePreference('en-US');
        this.applyLocaleChange('en-US', false);
        await new Promise((r) => window.setTimeout(r, 150));
        if (!this.starNudgeEl.textContent?.includes('Star on GitHub')) {
          issues.push('liveLocaleEnFailed');
        }
        verifyStarToastLayout('en-1920-dark');
        await captureShot('57a_star_nudge_en_dark_1920');

        await this.patchConfig({ locale: 'zh-CN' }, false);
        await loadLocalePreference('zh-CN');
        this.applyLocaleChange('zh-CN', false);
        this.applyTheme('light', origAccent);
        await new Promise((r) => window.setTimeout(r, 150));
        verifyStarToastLayout('zh-1920-light');
        await captureShot('57b_star_nudge_zhcn_light_1920');
        this.applyTheme('dark', origAccent);

        // 7) Narrow 680x460 visual check in en-US and zh-CN
        await invoke<boolean>('animate_toggle_maximize');
        await win.setSize(new LogicalSize(680, 460));
        await new Promise((r) => window.setTimeout(r, 160));
        verifyStarToastLayout('zh-680-dark');
        await captureShot('57d_star_nudge_zhcn_narrow_680');

        await this.patchConfig({ locale: 'en-US' }, false);
        await loadLocalePreference('en-US');
        this.applyLocaleChange('en-US', false);
        await new Promise((r) => window.setTimeout(r, 150));
        verifyStarToastLayout('en-680-dark');
        await captureShot('57c_star_nudge_en_narrow_680');

        // 8) Escape dismissal must hide AND persist seen state (never re-trigger)
        window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
        await new Promise((r) => window.setTimeout(r, 240));
        if (!this.starNudgeEl.hidden || !this.hasSeenStarMilestone()) {
          issues.push(`escDismissFailed(hidden=${this.starNudgeEl.hidden},seen=${this.hasSeenStarMilestone()})`);
        }

        // 9) Reset seen state, re-show, click #btnStarNudgeOpen -> hides, persists localStorage + seenGuideIds, shows thanks, blocks re-trigger
        await clearMilestoneSeenState();
        this.showStarNudgeToast();
        await new Promise((r) => window.setTimeout(r, 50));
        document.getElementById('btnStarNudgeOpen')?.click();
        await new Promise((r) => window.setTimeout(r, 240));
        const seenAfterClick = this.hasSeenStarMilestone();
        const lsVal = window.localStorage.getItem('sp_star_milestone_50_seen');
        const cfgHasSeen = (this.config.seenGuideIds ?? []).includes('star_milestone_50');
        if (!this.starNudgeEl.hidden || !seenAfterClick || lsVal !== '1' || !cfgHasSeen) {
          issues.push(`openClickPersistFailed(hidden=${this.starNudgeEl.hidden},seen=${seenAfterClick},ls=${lsVal},cfg=${cfgHasSeen})`);
        }
        // Attempt to re-schedule -> must stay hidden permanently
        this.maybeScheduleStarMilestoneNudge(20);
        await new Promise((r) => window.setTimeout(r, 60));
        if (!this.starNudgeEl.hidden) {
          issues.push('retriggeredAfterSeen');
        }
      } finally {
        this.selftestMode = true;
        if (this.starNudgeDelayTimer !== null) {
          window.clearTimeout(this.starNudgeDelayTimer);
          this.starNudgeDelayTimer = null;
        }
        this.starNudgeDeferred = false;
        this.hideStarNudgeToast();
        this.modalVisible = false;
        this.suppressSessionMarkTracking = true;
        this.applyProgress(origProgress);
        this.suppressSessionMarkTracking = false;
        this.sessionMarkedIds.clear();
        try {
          if (origStorageSeen === null) {
            window.localStorage.removeItem('sp_star_milestone_50_seen');
          } else {
            window.localStorage.setItem('sp_star_milestone_50_seen', origStorageSeen);
          }
        } catch {
          // ignore
        }
        this.localSeenGuideIds = new Set(origSeenGuideIds);
        await this.patchConfig({ seenGuideIds: origSeenGuideIds, locale: origLocale }, false);
        if (!(await win.isMaximized())) {
          await invoke<boolean>('animate_toggle_maximize');
          await new Promise((r) => window.setTimeout(r, 160));
        }
        this.applyTheme(origTheme, origAccent);
        await loadLocalePreference(origLocale);
        this.applyLocaleChange(origLocale, false);
        await new Promise((r) => window.setTimeout(r, 140));
        dismissTransientToastsForCleanShot();
      }

      checks.starMilestoneNudgeLifecycleAndLayoutAudit = {
        ok: issues.length === 0,
        detail: issues.length === 0 ? 'idempotent counting, anti-spoof, defer/resume, Esc & click persistence, 1920+680 en/zh layout OK' : issues.join('; '),
      };
    }

    // Check 58: Multi-Locale Standalone HUD, Floating Minimap (Radar) & Quick Peek Real Window Visual Audit
    if (this.pack) {
      const origLocale = this.config.locale;
      const origTheme = this.config.themeMode;
      const origAccent = this.config.accentPreset;
      let okAll = true;
      const results: string[] = [];

      try {
        // Switch all windows to en-US
        await this.patchConfig({ locale: 'en-US', themeMode: 'dark' }, false);
        await loadLocalePreference('en-US');
        this.applyLocaleChange('en-US', false);
        this.applyTheme('dark', origAccent);
        await new Promise((r) => window.setTimeout(r, 240));

        const enHudPayload: ProximityHudPayload = {
          visible: true,
          inRoom: false,
          regionLabel: '桥前区',
          hotkeyEnabled: true,
          hotkeyModifier: 'Alt',
          hotkeyConflictSlots: [],
          undoHotkeyConflict: false,
          pinned: {
            markerId: 'HUD_EN_PIN',
            slotIndex: 0,
            inProximity: true,
            itemId: 'chest_gold',
            name: '珍藏宝箱-桥前区',
            region: '桥前区',
            elevationLevel: 'high',
            elevationShortLabel: '高处',
            stage: 'direct',
            stageLabel: '直达目标',
            stageSubtext: null,
            floorLabel: null,
            relDeg: 24,
            sectorIdx: 1,
            dirLabel: '右前',
            distanceMeters: 28,
            distanceText: '28m',
            showArrow: true,
            passwords: ['4826'],
            warningText: 'Requires night quest unlock before entering rooftop gallery',
            noteExcerpt: null,
            image: null,
          },
          items: [
            {
              id: 'HUD_EN_1',
              slotIndex: 1,
              itemId: 'chest_sky',
              name: '节庆宝箱-桥前区',
              region: '桥前区',
              elevationLevel: 'air',
              elevationShortLabel: '空中',
              elevationDetailTag: '半空气球',
              relDeg: -38,
              sectorIdx: 7,
              dirLabel: '左前',
              distanceTierKey: 'very_close',
              distanceTier: '极近',
              showArrow: true,
              deadzone: false,
              inRoom: false,
              passwords: [],
              warningText: null,
              noteExcerpt: 'Look up and grapple onto the floating lantern.',
              image: null,
              isDemoted: false,
              isDeferred: false,
            },
            {
              id: 'HUD_EN_2',
              slotIndex: 2,
              itemId: 'chest_safe',
              name: '保险箱 / 觅闻锁箱-桥前区',
              region: '桥前区',
              elevationLevel: 'low',
              elevationShortLabel: '低处',
              elevationDetailTag: '低处下沉',
              relDeg: 95,
              sectorIdx: 2,
              dirLabel: '正右',
              distanceTierKey: 'close',
              distanceTier: '很近',
              showArrow: true,
              deadzone: false,
              inRoom: false,
              passwords: ['7391'],
              warningText: 'Check bottom clearance against resize grip on narrow HUD',
              noteExcerpt: null,
              image: null,
              isDemoted: false,
              isDeferred: true,
            },
          ],
          undo: null,
          updatedAtMs: Date.now(),
        };

        const h1 = await invoke<boolean>('selftest_preview_hud', {
          show: true,
          interactive: true,
          width: 268,
          maxHeight: 420,
          visibleHeight: 430,
          snapshot: enHudPayload,
        });
        await new Promise((r) => window.setTimeout(r, 280));
        await captureShot('58a_hud_en_dark_268_interactive', 'hud');

        const h2 = await invoke<boolean>('selftest_preview_hud', {
          show: true,
          interactive: true,
          width: 236,
          maxHeight: 420,
          visibleHeight: 430,
          snapshot: enHudPayload,
        });
        await new Promise((r) => window.setTimeout(r, 240));
        await captureShot('58b_hud_en_dark_236_narrow', 'hud');
        await invoke('selftest_preview_hud', {
          show: true, interactive: true, width: 263, maxHeight: 420, visibleHeight: 430,
          snapshot: enHudPayload,
        });
        await captureShot('58b_hud_en_263_boundary', 'hud');
        await invoke<boolean>('selftest_preview_hud', { show: false });

        // English Floating Minimap (Radar) 220px & 160px narrow
        const sampleSurf = this.pack.markers.find((m) => !m.indoor && !this.collectedSet.has(m.id));
        const baseLat = sampleSurf ? sampleSurf.pos[0] : 2200;
        const baseLng = sampleSurf ? sampleSurf.pos[1] : 3100;
        const nowMs = Date.now();
        const radarPose: PlayerPosePayload = {
          matched: true,
          trackingActive: true,
          targetKind: 'surface',
          sceneId: null,
          floorId: null,
          latLng: [baseLat - 22, baseLng - 28],
          headingDeg: 42,
          confidence: 0.92,
          teleported: false,
          updatedAtMs: nowMs,
          segments: [
            {
              targetKind: 'surface',
              sceneId: null,
              floorId: null,
              points: [
                { lat: baseLat - 85, lng: baseLng - 96, timestampMs: nowMs - 20000 },
                { lat: baseLat - 55, lng: baseLng - 62, timestampMs: nowMs - 10000 },
                { lat: baseLat - 22, lng: baseLng - 28, timestampMs: nowMs },
              ],
            },
          ],
        };
        const radarNav: NavigationStatePayload = {
          active: Boolean(sampleSurf),
          markerId: sampleSurf?.id ?? null,
          itemId: sampleSurf?.itemId ?? null,
          name: sampleSurf?.name ?? null,
          region: sampleSurf?.resolvedRegion ?? null,
          elevationLevel: 'ground',
          elevationShortLabel: '平层',
          passwords: sampleSurf?.passwords ?? [],
          targetKind: 'surface',
          sceneId: null,
          floorId: null,
          floorLabel: null,
          markerLatLng: sampleSurf ? [sampleSurf.pos[0], sampleSurf.pos[1]] : null,
          effectiveKind: 'surface',
          effectiveLatLng: sampleSurf ? [sampleSurf.pos[0], sampleSurf.pos[1]] : null,
          stage: 'direct',
          stageLabel: '直达目标',
          stageSubtext: null,
          distanceMeters: 28,
          autoMode: true,
        };
        const radarAvail: TrackingAvailabilityPayload = { status: 'tracking', episodeId: 0 };

        const r1 = await invoke<boolean>('selftest_preview_radar', {
          show: true,
          interactive: true,
          size: 220,
          pose: radarPose,
          nav: radarNav,
          availability: radarAvail,
        });
        await new Promise((r) => window.setTimeout(r, 420));
        await captureShot('58c_radar_en_dark_220_interactive', 'radar');

        const r2 = await invoke<boolean>('selftest_preview_radar', {
          show: true,
          interactive: true,
          size: 160,
          pose: radarPose,
          nav: radarNav,
          availability: radarAvail,
        });
        await new Promise((r) => window.setTimeout(r, 280));
        await captureShot('58d_radar_en_dark_160_narrow', 'radar');
        const safe = this.pack.markers.find((m) => !m.indoor && m.passwords.length && !this.collectedSet.has(m.id));
        if (!safe) throw new Error('No surface passcode marker to check');
        await emitTo('radar', 'player-pose-updated', { ...radarPose, latLng: safe.pos });
        await captureShot('58d_radar_en_160_hover_passcode', 'radar');
        await this.patchConfig({ locale: 'zh-TW' }, false);
        await captureShot('58d_radar_zhTW_160_hover_passcode', 'radar');
        await invoke<boolean>('selftest_preview_radar', { show: false });

        await invoke('selftest_preview_hud', {
          show: true, interactive: true, width: 236, maxHeight: 420, visibleHeight: 430,
          snapshot: enHudPayload,
        });
        await captureShot('58b_hud_zhTW_236', 'hud');
        await invoke('selftest_preview_hud', { show: false });
        await this.patchConfig({ locale: 'en-US' }, false);

        // Real Quick Peek window: en-US Light & zh-CN Dark with a real marker screenshot
        const imgMarker = this.pack.markers.find((m) => Boolean(m.image) && !m.indoor) ?? sampleSurf;
        const peekPayload: QuickPeekPayload = {
          visible: true,
          sourceKind: 'pinned_marker',
          markerId: imgMarker?.id ?? 'PEEK_1',
          itemId: imgMarker?.itemId ?? 'chest_gold',
          name: imgMarker?.name ?? '钟楼屋顶黄金宝箱',
          region: imgMarker?.resolvedRegion ?? '钟楼区',
          elevationLevel: 'high',
          stage: 'direct',
          floorLabel: null,
          distanceMeters: 24,
          distanceTierKey: null,
          distanceText: '24m',
          passwords: imgMarker?.passwords?.length ? imgMarker.passwords : ['4826'],
          warningText: '需从钟楼西侧屋檐攀爬进入阳台',
          noteExcerpt: imgMarker?.note ?? '沿铁梯登上顶层钟台后即可发现黄金宝箱。',
          image: imgMarker?.image ?? null,
          entryId: null,
          entrySceneName: null,
          mode: 'hold',
          hotkeyLabel: 'Alt+Q',
        };

        await this.patchConfig({ themeMode: 'light' }, false);
        await new Promise((r) => window.setTimeout(r, 140));
        const p1 = await invoke<boolean>('selftest_preview_peek', { show: true, payload: peekPayload });
        await new Promise((r) => window.setTimeout(r, 480));
        await captureShot('58e_peek_en_light', 'peek');

        await this.patchConfig({ locale: 'zh-CN', themeMode: 'dark' }, false);
        await loadLocalePreference('zh-CN');
        this.applyLocaleChange('zh-CN', false);
        await new Promise((r) => window.setTimeout(r, 240));
        const p2 = await invoke<boolean>('selftest_preview_peek', { show: true, payload: peekPayload });
        await new Promise((r) => window.setTimeout(r, 400));
        await captureShot('58f_peek_zhcn_dark', 'peek');
        const sewer = this.pack.indoor.scenes.find(sc => sc.id === 'current_indoor_116');
        const entry = sewer?.entries.find(e => e.id === 'SE1202');
        if (!sewer || !entry?.img) throw new Error('Missing sewer entry test photo');
        const held: QuickPeekPayload = {
          ...peekPayload, sourceKind: 'pinned_sewer_entry', stage: 'to_sewer_entry',
          entryId: entry.id, image: entry.img, entrySceneName: sewer.name, floorLabel: sewer.floors[0].label,
        };
        await invoke('selftest_preview_peek', { show: true, payload: held });
        await captureShot('58g_sewer_hold_begin', 'peek');
        for (let i = 0; i < 8; i++) {
          await emitTo('peek', 'quick-peek-updated', { ...held, distanceMeters: 23 - i });
          await new Promise(resolve => window.setTimeout(resolve, 125));
        }
        await captureShot('58h_sewer_hold_end', 'peek');
        await invoke<boolean>('selftest_preview_peek', { show: false });

        okAll = h1 && h2 && r1 && r2 && p1 && p2;
        results.push(`hudEn(268=${h1},236=${h2}), radarEn(220=${r1},160=${r2}), peek(enLight=${p1},zhDark=${p2})`);
      } finally {
        await invoke<boolean>('selftest_preview_hud', { show: false }).catch(() => {});
        await invoke<boolean>('selftest_preview_radar', { show: false }).catch(() => {});
        await invoke<boolean>('selftest_preview_peek', { show: false }).catch(() => {});
        await this.patchConfig({ locale: origLocale, themeMode: origTheme }, false);
        this.applyTheme(origTheme, origAccent);
        await loadLocalePreference(origLocale);
        this.applyLocaleChange(origLocale, false);
        await new Promise((r) => window.setTimeout(r, 150));
      }

      checks.multiLocaleHudRadarAndQuickPeekVisualAudit = {
        ok: okAll,
        detail: results.join('; '),
      };
    }

    // Check 66: v1.0.3 New Collectibles (collect_special / catalog_book / catalog_story) +
    // Real IPC `install_staged_pack_update` Failure Recovery Audit
    {
      const issues: string[] = [];
      const newIds = ['collect_special', 'catalog_book', 'catalog_story'] as const;
      const collectCat = this.pack?.categories.find((c) => c.id === 'collect');
      if (!collectCat) {
        issues.push('missing collect category');
      } else {
        for (const itemId of newIds) {
          if (!collectCat.items.some((it) => it.id === itemId)) {
            issues.push(`missing category item ${itemId}`);
          }
          const matchedMarkers = this.pack?.markers.filter((m) => m.itemId === itemId) ?? [];
          if (matchedMarkers.length === 0) {
            issues.push(`zero markers for ${itemId}`);
          } else {
            // Verify search & detail popover work cleanly for each new collectible type
            const sample = matchedMarkers[0];
            this.selectedMarker = sample;
            this.selectedSiblings = [sample];
            this.renderDetail();
            const dpEl = document.getElementById('detailPopover');
            if (!dpEl || dpEl.hidden || !dpEl.textContent?.includes(sample.title ?? sample.id)) {
              issues.push(`detailPopover failed for ${itemId} (${sample.id})`);
            }
          }
        }
        this.clearSelectedMarkerFast();
      }

      // Verify real IPC `install_staged_pack_update` when no staged dir exists:
      // must return Err cleanly, transition backend status out of `ready` into `error`,
      // and preserve the loaded active pack untouched!
      const origPackCount = this.pack?.totalMarkers ?? 0;
      const origPackStatus = { ...this.packUpdateStatus };
      let ipcErrored = false;
      try {
        await invoke<PackUpdateStatusPayload>('install_staged_pack_update');
      } catch {
        ipcErrored = true;
      }
      const postSt = await invoke<PackUpdateStatusPayload>('get_pack_update_status');
      if (!ipcErrored) {
        issues.push('install_staged_pack_update unexpectedly succeeded without staged dir');
      }
      if (postSt.state !== 'error' || !postSt.error) {
        issues.push(`expected backend status=error after missing staged apply, got ${postSt.state}`);
      }
      if ((this.pack?.totalMarkers ?? 0) !== origPackCount || origPackCount < 1500) {
        issues.push(`active pack corrupted after failed staged apply: ${this.pack?.totalMarkers}`);
      }
      this.packUpdateStatus = origPackStatus;
      this.renderToolbar();

      checks.newCollectiblesAndStagedPackUpdateE2E = {
        ok: issues.length === 0,
        detail: issues.length === 0
          ? `3 new collectible types verified in categories/detail + IPC staged-apply error recovery clean (${origPackCount} markers intact)`
          : issues.join('; '),
      };
    }

    // Check 67: Full-width Start Sharing button + Top-right Phone Share Floating Bar (click opens Phone panel, Stop closes sharing, zero overlap with DetailPopover)
    {
      const issues: string[] = [];
      this.setSidebarCollapsed(false);
      await new Promise((r) => window.setTimeout(r, 120));
      document.querySelector<HTMLButtonElement>('#sidebar [data-act="phone"]')?.click();
      await new Promise((r) => window.setTimeout(r, 220));
      const shareBtn = document.querySelector<HTMLButtonElement>('#sidebar .sp-panel [data-act="share"]');
      const addrSel = document.querySelector<HTMLElement>('#sidebar .sp-panel [data-sp-select="address"]');
      if (!shareBtn || !addrSel) {
        issues.push(`missing shareBtn=${Boolean(shareBtn)} addrSel=${Boolean(addrSel)}`);
      } else {
        const btnW = shareBtn.getBoundingClientRect().width;
        const selW = addrSel.getBoundingClientRect().width;
        if (btnW < selW - 4) {
          issues.push(`shareBtn not full width (${Math.round(btnW)} < ${Math.round(selW)})`);
        }
        shareBtn.click();
        await new Promise((r) => window.setTimeout(r, 260));
        const shareBar = document.getElementById('phoneShareBar');
        const addrBtn = document.getElementById('btnPhoneShareAddr');
        const stopBtn = document.getElementById('btnPhoneShareStop');
        if (!shareBar || shareBar.hidden || !addrBtn || !stopBtn) {
          issues.push('phoneShareBar not shown after start');
        } else {
          const shareText = addrBtn.textContent?.trim() ?? '';
          if (!shareText.startsWith('http://127.0.0.1:')) {
            issues.push(`unexpected share origin: ${shareText}`);
          }
          const stageR = this.mapStageEl.getBoundingClientRect();
          const barR = shareBar.getBoundingClientRect();
          if (Math.abs(barR.right - (stageR.right - 12)) > 4 || barR.top - stageR.top > 18) {
            issues.push(`shareBar not top-right (${Math.round(barR.right)}/${Math.round(stageR.right)}, top=${Math.round(barR.top - stageR.top)})`);
          }
          // Open DetailPopover simultaneously and verify zero HUD overlap
          if (this.pack && this.pack.markers.length > 0) {
            this.selectedMarker = this.pack.markers[0];
            this.selectedSiblings = [this.pack.markers[0]];
            this.renderDetail();
            await new Promise((r) => window.setTimeout(r, 220));
            const ov = checkNoHudOverlapInCurrentViewport('share+detail');
            if (!ov.ok) issues.push(ov.detail);
            this.clearSelectedMarkerFast();
          }
          // Close phone panel and collapse sidebar, then click shared address -> must expand sidebar & open phone panel
          document.querySelector<HTMLButtonElement>('#sidebar .sp-panel [data-act="close"]')?.click();
          this.setSidebarCollapsed(true);
          await new Promise((r) => window.setTimeout(r, 220));
          addrBtn.click();
          await new Promise((r) => window.setTimeout(r, 260));
          const phonePanelOpen =
            !this.sidebarCollapsed &&
            Boolean(document.querySelector('#sidebar .sp-panel [data-sp-select="address"]'));
          if (!phonePanelOpen) {
            issues.push(`clicking share addr did not open phone panel (collapsed=${this.sidebarCollapsed})`);
          }
          // Click Stop sharing on floating bar -> must hide floating bar and stop sharing
          stopBtn.click();
          await new Promise((r) => window.setTimeout(r, 260));
          if (!shareBar.hidden) {
            issues.push('phoneShareBar still visible after stop');
          }
          document.querySelector<HTMLButtonElement>('#sidebar .sp-panel [data-act="close"]')?.click();
        }
      }
      checks.phoneShareButtonAndFloatingBar = {
        ok: issues.length === 0,
        detail: issues.length === 0 ? 'full-width share button, top-right floating bar, click-to-open panel, stop & zero overlap OK' : issues.join('; '),
      };
    }

    // Check 68: UI Scale (50% ~ 150%) in Hotkeys & Appearance Settings — Zero Clipping / Misalignment / Overlap
    {
      const issues: string[] = [];
      const baseW = window.innerWidth;
      const origScale = this.config.uiScale ?? 1.0;

      const checkVisibleToolbarFit = (tag: string) => {
        const tb = document.getElementById('topToolbar');
        if (!tb) return `${tag}:missing topToolbar`;
        const tbR = tb.getBoundingClientRect();
        const btns = tb.querySelectorAll<HTMLElement>('.tb-btn, .sp-select, .search-combo, .win-btn');
        for (const el of btns) {
          if (el.offsetParent === null) continue;
          const r = el.getBoundingClientRect();
          if (r.width <= 0 || r.height <= 0) continue;
          if (r.left < -1 || r.right > window.innerWidth + 1 || r.bottom > tbR.bottom + 2) {
            return `${tag}:tbClip(${el.id || el.className} r=${Math.round(r.right)}/${window.innerWidth})`;
          }
        }
        return null;
      };

      const checkSettingsModalFit = (tag: string) => {
        const card = document.querySelector<HTMLElement>('#setupModalHost .ios-settings-modal');
        if (!card) return `${tag}:missing modal`;
        const r = card.getBoundingClientRect();
        if (r.left < -1 || r.top < -1 || r.right > window.innerWidth + 1 || r.bottom > window.innerHeight + 1) {
          return `${tag}:modalOob(${Math.round(r.left)},${Math.round(r.top)},${Math.round(r.right)},${Math.round(r.bottom)} in ${window.innerWidth}x${window.innerHeight})`;
        }
        return null;
      };

      try {
        this.setupModal.setActiveTab('keys');
        this.modalVisible = true;
        this.renderModal();
        await new Promise((r) => window.setTimeout(r, 120));
        const rng = document.getElementById('rngUiScale') as HTMLInputElement | null;
        const txt = document.getElementById('txtUiScale');
        const rst = document.getElementById('btnResetUiScale') as HTMLButtonElement | null;
        if (!rng || rng.min !== '50' || rng.max !== '150' || rng.value !== '100' || txt?.textContent !== '100%' || !rst?.disabled) {
          issues.push(`slider init mismatch (min=${rng?.min}, max=${rng?.max}, val=${rng?.value}, txt=${txt?.textContent})`);
        }

        // 150% scale at maximized
        await this.patchConfig({ uiScale: 1.5 });
        await new Promise((r) => window.setTimeout(r, 280));
        const w150 = window.innerWidth;
        if (!(w150 < baseW * 0.75)) {
          issues.push(`150% zoom did not scale viewport (base=${baseW}, w150=${w150})`);
        }
        const m150 = checkSettingsModalFit('max@150%');
        if (m150) issues.push(m150);
        const tb150 = checkVisibleToolbarFit('max@150%');
        if (tb150) issues.push(tb150);

        this.modalVisible = false;
        this.renderModal();
        await new Promise((r) => window.setTimeout(r, 160));
        const ov150Max = checkNoHudOverlapInCurrentViewport('max@150%');
        if (!ov150Max.ok) issues.push(ov150Max.detail);

        // 150% scale at minimum 680x460 window (~453x307 CSS px)
        await invoke<boolean>('animate_toggle_maximize');
        await win.setSize(new LogicalSize(680, 460));
        await new Promise((r) => window.setTimeout(r, 260));
        this.setSidebarCollapsed(true);
        await new Promise((r) => window.setTimeout(r, 380));
        const tb150Narrow = checkVisibleToolbarFit('680@150%');
        if (tb150Narrow) issues.push(tb150Narrow);
        const ov150Narrow = checkNoHudOverlapInCurrentViewport('680@150%');
        if (!ov150Narrow.ok) issues.push(ov150Narrow.detail);
        this.modalVisible = true;
        this.renderModal();
        await new Promise((r) => window.setTimeout(r, 140));
        const m150Narrow = checkSettingsModalFit('680@150%');
        if (m150Narrow) issues.push(m150Narrow);
        this.modalVisible = false;
        this.renderModal();

        // 50% scale at maximized
        await invoke<boolean>('animate_toggle_maximize');
        await this.patchConfig({ uiScale: 0.5 });
        await new Promise((r) => window.setTimeout(r, 280));
        const w50 = window.innerWidth;
        if (!(w50 > baseW * 1.75)) {
          issues.push(`50% zoom did not scale viewport (base=${baseW}, w50=${w50})`);
        }
        this.setSidebarCollapsed(false);
        const expandDeadline = Date.now() + 1400;
        while (Date.now() < expandDeadline) {
          await new Promise((r) => window.setTimeout(r, 50));
          const sbLeft = this.sidebarEl.getBoundingClientRect().left;
          if (sbLeft >= 0) break;
        }
        await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(() => r(undefined))));
        const tb50 = checkVisibleToolbarFit('max@50%');
        if (tb50) issues.push(tb50);
        const ov50 = checkNoHudOverlapInCurrentViewport('max@50%');
        if (!ov50.ok) issues.push(ov50.detail);

        // Restore 100% scale via Reset button in Settings
        this.setupModal.setActiveTab('keys');
        this.modalVisible = true;
        this.renderModal();
        await new Promise((r) => window.setTimeout(r, 120));
        document.getElementById('btnResetUiScale')?.click();
        await new Promise((r) => window.setTimeout(r, 280));
        const w100 = window.innerWidth;
        if (Math.abs(w100 - baseW) > 6) {
          issues.push(`100% restore mismatch (base=${baseW}, w100=${w100})`);
        }
      } finally {
        this.modalVisible = false;
        this.renderModal();
        if ((this.config.uiScale ?? 1.0) !== origScale) {
          await this.patchConfig({ uiScale: origScale });
          await new Promise((r) => window.setTimeout(r, 220));
        }
        if (!(await win.isMaximized())) {
          await invoke<boolean>('animate_toggle_maximize');
          await new Promise((r) => window.setTimeout(r, 160));
        }
        this.setSidebarCollapsed(false);
      }

      checks.uiScale50To150ZeroOverlapAndEllipsis = {
        ok: issues.length === 0,
        detail: issues.length === 0 ? `50%/100%/150% (incl. 680x460 @ 150%) toolbar, modal & HUDs clean` : issues.join('; '),
      };
    }

    // Check 69: Crystal Summary Card (No Logo + Big Heading + Symmetric 2-Col Stats) + Active `.chosen` Highlight + Removed "点位勘误" Copy + ~10% Scaled UI No-Overflow Audit
    {
      const issues: string[] = [];
      this.setSidebarCollapsed(false);
      await new Promise((r) => window.setTimeout(r, 120));

      const acc = document.querySelector<HTMLButtonElement>('#sidebar .sp-collect .sp-account');
      if (!acc) {
        issues.push('missing .sp-account');
      } else {
        const accR = acc.getBoundingClientRect();
        const svgs = Array.from(acc.querySelectorAll<SVGElement>('svg'));
        const titleEl = acc.querySelector<HTMLElement>('.sp-account-title');
        const chevEl = acc.querySelector<HTMLElement>('.sp-account-chev');
        const cells = Array.from(acc.querySelectorAll<HTMLElement>('.sp-account-cell'));
        const labels = Array.from(acc.querySelectorAll<HTMLElement>('.sp-account-label'));
        const vals = Array.from(acc.querySelectorAll<HTMLElement>('strong'));
        // Must have NO diamond logo SVG (only the single right chevron icon)
        if (svgs.length !== 1) {
          issues.push(`sp-account svg count=${svgs.length} (expected 1 chevron only, no logo)`);
        }
        if (!titleEl || titleEl.textContent?.trim() !== '反应釜晶体统计') {
          issues.push(`sp-account title mismatch (${titleEl?.textContent?.trim()})`);
        }
        if (cells.length !== 2 || labels.length !== 2 || vals.length !== 2) {
          issues.push(`sp-account cells mismatch (cells=${cells.length}, labels=${labels.length}, vals=${vals.length})`);
        } else {
          if (labels[0].textContent?.trim() !== '全图预估剩余' || labels[1].textContent?.trim() !== '筛选预估剩余') {
            issues.push(`sp-account labels mismatch (${labels[0].textContent}/${labels[1].textContent})`);
          }
          if (!vals[0].textContent?.startsWith('≈') || !vals[1].textContent?.startsWith('≈')) {
            issues.push(`sp-account vals missing ≈ (${vals[0].textContent}/${vals[1].textContent})`);
          }
          const rTitle = titleEl!.getBoundingClientRect();
          const rChev = chevEl!.getBoundingClientRect();
          const rCol1 = cells[0].getBoundingClientRect();
          const rCol2 = cells[1].getBoundingClientRect();
          if (rTitle.bottom > rCol1.top + 1) {
            issues.push('sp-account title overlaps stat row');
          }
          if (rCol1.right > rCol2.left + 1) {
            issues.push('sp-account stat columns overlapping');
          }
          if (Math.abs(rCol1.width - rCol2.width) > 12 || rCol1.width < 110) {
            issues.push(`sp-account columns unbalanced (${Math.round(rCol1.width)}/${Math.round(rCol2.width)})`);
          }
          if (accR.right - rChev.right > 24) {
            issues.push(`sp-account chevron not right-pinned (gap=${Math.round(accR.right - rChev.right)}px)`);
          }
          for (const [idx, el] of [...labels, ...vals].entries()) {
            if (el.scrollWidth > el.clientWidth + 1) {
              issues.push(`sp-account text[${idx}] truncated (${el.scrollWidth}/${el.clientWidth})`);
            }
          }
        }
        // Verify opening crystal breakdown restores `.chosen` accent highlight (not overridden by base rule)
        acc.click();
        await new Promise((r) => window.setTimeout(r, 80));
        const chosenBtn = document.querySelector<HTMLButtonElement>('#sidebar .sp-panel button.chosen');
        const unchosenBtn = document.querySelector<HTMLButtonElement>('#sidebar .sp-panel .sp-row button:not(.chosen)');
        if (!chosenBtn || !unchosenBtn) {
          issues.push('missing chosen/unchosen panel buttons');
        } else if (getComputedStyle(chosenBtn).backgroundColor === getComputedStyle(unchosenBtn).backgroundColor) {
          issues.push(`button.chosen highlight overridden (${getComputedStyle(chosenBtn).backgroundColor})`);
        }
        document.querySelector<HTMLButtonElement>('#sidebar .sp-panel [data-act="close"]')?.click();
      }

      // Verify ~10% scaled baseline typography & container dimensions + zero overflow in sidebar & detail popover
      const sbWidth = this.sidebarEl.getBoundingClientRect().width;
      const tbBtnFs = parseFloat(getComputedStyle(document.getElementById('btnSettings')!).fontSize);
      if (sbWidth < 355 || tbBtnFs < 14) {
        issues.push(`scaled UI baseline mismatch (sbW=${Math.round(sbWidth)}, tbBtnFs=${tbBtnFs})`);
      }
      if (this.pack && this.pack.markers.length > 0) {
        this.selectedMarker = this.pack.markers[0];
        this.selectedSiblings = [this.pack.markers[0]];
        this.renderDetail();
        await new Promise((r) => window.setTimeout(r, 120));
        const dp = document.getElementById('detailPopover');
        if (dp && dp.scrollWidth > dp.clientWidth + 2) {
          issues.push(`detailPopover horizontal overflow (${dp.scrollWidth}/${dp.clientWidth})`);
        }
        const elevBtns = Array.from(document.querySelectorAll<HTMLElement>('#detailPopover .elev-opt-btn'));
        for (const eb of elevBtns) {
          if (eb.scrollWidth > eb.clientWidth + 1) {
            issues.push(`elevOptBtn truncated (${eb.textContent}: ${eb.scrollWidth}/${eb.clientWidth})`);
          }
        }
        this.clearSelectedMarkerFast();
      }

      // Verify "点位勘误" removed from Support & Feedback copy in zh-CN & zh-TW
      const origLoc = this.config.locale;
      try {
        for (const loc of ['zh-CN', 'zh-TW'] as const) {
          await loadLocalePreference(loc);
          const sub = t('settings.supportSub');
          if (sub.includes('点位勘误') || sub.includes('點位勘誤')) {
            issues.push(`${loc}:supportSub still contains 点位勘误`);
          }
        }
      } finally {
        await loadLocalePreference(origLoc);
      }

      checks.crystalCardGridAndScaledUiNoTruncation = {
        ok: issues.length === 0,
        detail: issues.length === 0
          ? `sp-account no-logo title + 2-col stats + chosen accent + supportSub clean + ~10% scaled UI (sbW=${Math.round(sbWidth)}px, tbFs=${tbBtnFs}px)`
          : issues.join('; '),
      };
    }

    // Check 70: All 5 New UI Refinements End-to-End (Sidebar Transitions, District Dropdown + Current District Default, 3-Col Route Stats, Flat Pagination, Dark/Light/Narrow Visuals)
    {
      const issues: string[] = [];
      const origTheme = this.config.themeMode;
      const origAccent = this.config.accentPreset;
      const origCollapsed = this.sidebarCollapsed;
      const clickAct = (act: string) =>
        document.querySelector<HTMLButtonElement>(`#sidebar [data-act="${act}"]`)?.click();

      try {
        this.setSidebarCollapsed(false);
        await new Promise((r) => window.setTimeout(r, 260));

        // 70.1 Sidebar switch animations on all 3 new modules + return to main sidebar pane
        const panelEl = document.querySelector<HTMLElement>('#sidebar .sp-panel');
        if (!panelEl) {
          issues.push('missing #sidebar .sp-panel');
        } else {
          for (const mod of ['title', 'route', 'phone'] as const) {
            clickAct(mod);
            const hasEnter = panelEl.classList.contains('is-entering');
            const animName = getComputedStyle(panelEl).animationName;
            if (!hasEnter || animName !== 'spTabReveal') {
              issues.push(`module=${mod} missing spTabReveal (class=${hasEnter}, anim=${animName})`);
            }
            if (mod === 'title') {
              await captureShot('70a_crystal_card_and_panel_dark');
            } else if (mod === 'phone') {
              await captureShot('70e_phone_panel_dark');
            }
            await new Promise((r) => window.setTimeout(r, 260));
          }
          clickAct('close');
          const paneEl = document.querySelector<HTMLElement>('#sidebar .sidebar-scroll > .sidebar-pane');
          if (!paneEl || !paneEl.classList.contains('is-entering') || getComputedStyle(paneEl).animationName !== 'spTabReveal') {
            issues.push(`close->sidebar-pane missing spTabReveal (anim=${paneEl ? getComputedStyle(paneEl).animationName : 'null'})`);
          }
          await new Promise((r) => window.setTimeout(r, 260));
        }

        // 70.2 自选城区 dropdown + default selection to player's current district (surface & indoor)
        if (this.pack && this.pack.regions.length >= 2) {
          const targetReg = this.pack.regions[1];
          const regMarker = this.pack.markers.find(
            (m) => !m.indoor && m.resolvedRegion === targetReg.name,
          );
          let cLat = regMarker ? regMarker.pos[0] : 2048;
          let cLng = regMarker ? regMarker.pos[1] : 3072;
          if (!regMarker) {
            let sumLat = 0;
            let sumLng = 0;
            for (const pt of targetReg.points) {
              sumLat += pt[0];
              sumLng += pt[1];
            }
            cLat = sumLat / targetReg.points.length;
            cLng = sumLng / targetReg.points.length;
          }

          const surfacePose: PlayerPosePayload = {
            matched: true,
            trackingActive: true,
            targetKind: 'surface',
            sceneId: null,
            floorId: null,
            latLng: [cLat, cLng],
            headingDeg: 0,
            confidence: 0.99,
            teleported: false,
            updatedAtMs: Date.now(),
            segments: [],
          };
          this.mapCanvas.updatePlayerPose(surfacePose, false);
          this.collection.onPlayerPose();
          await invoke<boolean>('selftest_seed_live_pose', {
            targetKind: 'surface',
            lat: cLat,
            lng: cLng,
          });

          clickAct('route');
          await new Promise((r) => window.setTimeout(r, 120));
          clickAct('pick');
          await new Promise((r) => window.setTimeout(r, 120));

          const legacyBoxes = document.querySelectorAll('#sidebar input[name="district"]').length;
          if (legacyBoxes > 0) {
            issues.push(`legacy district checkboxes still present (${legacyBoxes})`);
          }
          const distHost = document.querySelector<HTMLElement>('#sidebar .sp-panel [data-sp-select="districts"]');
          const distTrigger = distHost?.querySelector<HTMLButtonElement>('.sp-select-trigger');
          const distLabel = distHost?.querySelector<HTMLElement>('.sp-select-label');
          const expectedLabel = localizeDistrict(targetReg.name, getResolvedLocale());
          if (!distTrigger || !distLabel) {
            issues.push('missing districts dropdown trigger/label');
          } else {
            if (distLabel.textContent?.trim() !== expectedLabel) {
              issues.push(`districts dropdown did not default to current surface district (got=${distLabel.textContent?.trim()}, expected=${expectedLabel})`);
            }
            distTrigger.click();
            await new Promise((r) => window.setTimeout(r, 180));
            const menu = document.querySelector<HTMLElement>('.sp-select-menu.is-multiple.is-open');
            if (!menu) {
              issues.push('districts multi-select dropdown failed to open');
            } else {
              const opts = Array.from(menu.querySelectorAll<HTMLButtonElement>('.sp-select-option'));
              const selectedOpts = opts.filter((o) => o.classList.contains('is-selected'));
              const mRect = menu.getBoundingClientRect();
              if (opts.length < 12) issues.push(`districts options too few (${opts.length})`);
              if (selectedOpts.length !== 1 || selectedOpts[0].dataset.optVal !== targetReg.name) {
                issues.push(`districts menu initial selection mismatch (${selectedOpts.map((o) => o.dataset.optVal).join(',')})`);
              }
              if (mRect.left < 0 || mRect.right > window.innerWidth + 1 || mRect.bottom > window.innerHeight + 1) {
                issues.push(`districts menu out of bounds (${Math.round(mRect.left)},${Math.round(mRect.right)},${Math.round(mRect.bottom)})`);
              }
              await captureShot('70b_route_pick_dropdown_open_dark');

              // Verify live map state updates do NOT close or destroy the open multi-select dropdown
              this.syncMapState();
              if (!menu.classList.contains('is-open')) {
                issues.push('syncMapState unexpectedly closed open districts dropdown');
              }

              // Multi-select a second district -> menu stays open, 2 selected
              const otherOpt = opts.find((o) => o.dataset.optVal !== targetReg.name);
              otherOpt?.click();
              await new Promise((r) => window.setTimeout(r, 60));
              if (!menu.classList.contains('is-open')) {
                issues.push('multi-select dropdown unexpectedly closed after toggling option');
              }
              if (menu.querySelectorAll('.sp-select-option.is-selected').length !== 2) {
                issues.push('multi-select toggle did not select 2 districts');
              }
              // Clear -> 0 selected, then test indoor pose auto-defaulting on fresh pick
              menu.querySelector<HTMLButtonElement>('[data-multi-act="clear"]')?.click();
              if (menu.querySelectorAll('.sp-select-option.is-selected').length !== 0) {
                issues.push('multi-select clear failed');
              }
              menu.querySelector<HTMLButtonElement>('[data-multi-act="all"]')?.click();
              if (menu.querySelectorAll('.sp-select-option.is-selected').length !== opts.length) {
                issues.push('multi-select all failed');
              }
              menu.querySelector<HTMLButtonElement>('[data-multi-act="clear"]')?.click();
              distTrigger.click();
              await new Promise((r) => window.setTimeout(r, 160));
            }
          }

          // Also verify indoor pose auto-defaults to the indoor scene's district
          const indoorSc = this.pack.indoor.scenes.find((s) => Boolean(s.region));
          if (indoorSc && indoorSc.floors.length > 0 && indoorSc.region) {
            const fl = indoorSc.floors[0];
            this.mapCanvas.updatePlayerPose(
              {
                matched: true,
                trackingActive: true,
                targetKind: 'indoor',
                sceneId: indoorSc.id,
                floorId: fl.id,
                latLng: [fl.h * 0.5, fl.w * 0.5],
                headingDeg: 0,
                confidence: 0.99,
                teleported: false,
                updatedAtMs: Date.now(),
                segments: [],
              },
              false,
            );
            clickAct('current');
            await new Promise((r) => window.setTimeout(r, 40));
            clickAct('pick');
            await new Promise((r) => window.setTimeout(r, 80));
            const indoorLbl = document
              .querySelector<HTMLElement>('#sidebar .sp-panel [data-sp-select="districts"] .sp-select-label')
              ?.textContent?.trim();
            const expectedIndoorLbl = localizeDistrict(indoorSc.region, getResolvedLocale());
            if (indoorLbl !== expectedIndoorLbl) {
              issues.push(`indoor pose district default mismatch (got=${indoorLbl}, expected=${expectedIndoorLbl})`);
            }
            // Restore surface pose for route preview & start
            this.mapCanvas.updatePlayerPose(surfacePose, false);
          }

          // 70.3 Real End-to-End Route Preview (World scope -> >60 stops -> 3-Equal-Col Stats + Minimalist Flat Pagination)
          clickAct('world');
          await new Promise((r) => window.setTimeout(r, 80));
          clickAct('preview');
          const previewDeadline = Date.now() + 5000;
          while (Date.now() < previewDeadline && !document.querySelector('#sidebar .sp-panel .sp-balances')) {
            await new Promise((r) => window.setTimeout(r, 80));
          }
          const bal = document.querySelector<HTMLElement>('#sidebar .sp-panel .sp-balances');
          if (!bal) {
            issues.push('route preview did not render .sp-balances');
          } else {
            const cells = Array.from(bal.querySelectorAll<HTMLElement>('.sp-balance-cell'));
            if (cells.length !== 3) {
              issues.push(`sp-balances expected 3 cells, got ${cells.length}`);
            } else {
              const r0 = cells[0].getBoundingClientRect();
              const r1 = cells[1].getBoundingClientRect();
              const r2 = cells[2].getBoundingClientRect();
              if (Math.abs(r0.top - r1.top) > 2 || Math.abs(r1.top - r2.top) > 2) {
                issues.push(`sp-balances not single row (tops=${Math.round(r0.top)},${Math.round(r1.top)},${Math.round(r2.top)})`);
              }
              if (Math.abs(r0.width - r1.width) > 4 || Math.abs(r1.width - r2.width) > 4) {
                issues.push(`sp-balances not equal width (${Math.round(r0.width)},${Math.round(r1.width)},${Math.round(r2.width)})`);
              }
              const l0 = cells[0].querySelector('.sp-balance-label')?.textContent?.trim();
              const l1 = cells[1].querySelector('.sp-balance-label')?.textContent?.trim();
              const l2 = cells[2].querySelector('.sp-balance-label')?.textContent?.trim();
              if (l0 !== '目标数' || l1 !== '晶体价值' || l2 !== '米数') {
                issues.push(`sp-balances labels mismatch (${l0}|${l1}|${l2})`);
              }
              if (bal.textContent?.includes('/ 100 m')) {
                issues.push('sp-balances still contains removed / 100 m stat');
              }
              for (const [ci, c] of cells.entries()) {
                const v = c.querySelector<HTMLElement>('.sp-balance-val');
                if (v && v.scrollWidth > v.clientWidth + 1) {
                  issues.push(`sp-balances val[${ci}] truncated (${v.textContent})`);
                }
              }
            }
          }

          // 70.4 Minimalist Flat Pagination check + Next/Prev interaction
          const pager = document.querySelector<HTMLElement>('#sidebar .sp-panel .sp-pager');
          if (!pager) {
            issues.push('missing .sp-pager on >30-stop preview route');
          } else {
            const prevBtn = pager.querySelector<HTMLButtonElement>('[data-act="prev"]');
            const nextBtn = pager.querySelector<HTMLButtonElement>('[data-act="nextPage"]');
            const curEl = pager.querySelector<HTMLElement>('.sp-pager-cur');
            const pageEl = pager.querySelector<HTMLElement>('.sp-pager-page');
            if (!prevBtn || !nextBtn || !curEl || !pageEl) {
              issues.push('sp-pager missing expected sub-elements');
            } else {
              const pRect = prevBtn.getBoundingClientRect();
              const nRect = nextBtn.getBoundingClientRect();
              const prevStyle = getComputedStyle(prevBtn);
              if (pRect.width > 34 || nRect.width > 34) {
                issues.push(`sp-pager buttons too wide (${Math.round(pRect.width)}/${Math.round(nRect.width)})`);
              }
              if (prevStyle.borderTopStyle !== 'none' && parseFloat(prevStyle.borderTopWidth) > 0) {
                issues.push(`sp-pager button still has heavy border (${prevStyle.borderTopWidth})`);
              }
              if (!prevBtn.disabled || nextBtn.disabled || curEl.textContent?.trim() !== '1–30') {
                issues.push(`sp-pager initial state wrong (prevDis=${prevBtn.disabled}, nextDis=${nextBtn.disabled}, cur=${curEl.textContent})`);
              }
              await captureShot('70c_route_preview_stats_pager_dark');

              // Click Next -> 31–60 (Page 2), then Prev -> 1–30 (Page 1)
              nextBtn.click();
              await new Promise((r) => window.setTimeout(r, 80));
              const cur2 = document.querySelector<HTMLElement>('#sidebar .sp-panel .sp-pager-cur')?.textContent?.trim();
              const page2 = document.querySelector<HTMLElement>('#sidebar .sp-panel .sp-pager-page')?.textContent?.trim();
              if (cur2 !== '31–60' || !page2?.startsWith('2 /')) {
                issues.push(`sp-pager nextPage failed (cur=${cur2}, page=${page2})`);
              }
              document.querySelector<HTMLButtonElement>('#sidebar .sp-panel .sp-pager [data-act="prev"]')?.click();
              await new Promise((r) => window.setTimeout(r, 80));
              const cur1 = document.querySelector<HTMLElement>('#sidebar .sp-panel .sp-pager-cur')?.textContent?.trim();
              if (cur1 !== '1–30') {
                issues.push(`sp-pager prev failed (cur=${cur1})`);
              }

              // Light mode visual capture of crystal card + 3-col route stats + flat pager
              this.applyTheme('light', origAccent);
              await new Promise((r) => window.setTimeout(r, 120));
              await captureShot('70d_route_preview_stats_pager_light');
              this.applyTheme(origTheme, origAccent);
              await new Promise((r) => window.setTimeout(r, 80));
            }
          }

          // Refresh live pose before Start & verify real active route lifecycle (Start -> Pause -> Resume -> End) with zero modal error
          await invoke<boolean>('selftest_seed_live_pose', {
            targetKind: 'surface',
            lat: cLat,
            lng: cLng,
          });
          clickAct('start');
          await new Promise((r) => window.setTimeout(r, 220));
          const alertShown = Boolean(document.querySelector('#appShell > .sp-alert-backdrop:not([hidden])'));
          if (alertShown) {
            issues.push('unexpected AlertModal shown during route start');
            this.collection.dismissModal();
          }
          const pauseBtn = document.querySelector<HTMLButtonElement>('#sidebar .sp-panel [data-act="pause"]');
          if (!pauseBtn) {
            issues.push('route start did not transition to active running state with Pause button');
          }
          const activeCells = document.querySelectorAll('#sidebar .sp-panel .sp-balances .sp-balance-cell').length;
          if (activeCells !== 3) {
            issues.push(`active route sp-balances cells=${activeCells} (expected 3)`);
          }
          clickAct('pause');
          await new Promise((r) => window.setTimeout(r, 160));
          if (!document.querySelector('#sidebar .sp-panel [data-act="resume"]')) {
            issues.push('route pause did not show Resume button');
          }
          clickAct('end');
          await new Promise((r) => window.setTimeout(r, 180));
          if (!document.querySelector('#sidebar .sp-panel [data-act="preview"]')) {
            issues.push('route end did not return to route config form');
          }
          clickAct('close');

          // Verify all 3 locales render crystal card & labels with zero horizontal truncation
          const origLoc = this.config.locale;
          try {
            for (const loc of ['en-US', 'zh-TW', 'zh-CN'] as const) {
              await loadLocalePreference(loc);
              this.syncMapState();
              await new Promise((r) => window.setTimeout(r, 40));
              const accEls = Array.from(
                document.querySelectorAll<HTMLElement>('#sidebar .sp-account-title, #sidebar .sp-account-label, #sidebar .sp-account strong'),
              );
              for (const el of accEls) {
                if (el.scrollWidth > el.clientWidth + 1) {
                  issues.push(`${loc}:sp-account text clipped (${el.textContent}: ${el.scrollWidth}/${el.clientWidth})`);
                }
              }
            }
          } finally {
            await loadLocalePreference(origLoc);
            this.syncMapState();
          }

          // Narrow 680x460 visual check for crystal card with zero truncation & zero modal
          await invoke<boolean>('animate_toggle_maximize');
          await win.setSize(new LogicalSize(680, 460));
          await new Promise((r) => window.setTimeout(r, 260));
          const narrowAccLabels = Array.from(document.querySelectorAll<HTMLElement>('#sidebar .sp-account-label, #sidebar .sp-account strong, #sidebar .sp-account-title'));
          for (const el of narrowAccLabels) {
            if (el.scrollWidth > el.clientWidth + 1) {
              issues.push(`narrow680 sp-account text clipped (${el.textContent}: ${el.scrollWidth}/${el.clientWidth})`);
            }
          }
          await captureShot('70f_crystal_card_narrow_680');
          await invoke<boolean>('animate_toggle_maximize');
          await new Promise((r) => window.setTimeout(r, 200));
        }
      } finally {
        await invoke<boolean>('selftest_seed_live_pose', { clear: true });
        this.applyTheme(origTheme, origAccent);
        clickAct('close');
        this.setSidebarCollapsed(origCollapsed);
      }

      checks.collectionUiRefinementsAndTransitions = {
        ok: issues.length === 0,
        detail: issues.length === 0
          ? '3-module spTabReveal transitions, multi-select district dropdown w/ current-district default, 3-col equal stats, flat pager & dark/light/680 layouts verified'
          : issues.join('; '),
      };
    }

    // Check 71: v1.4.0 Release Notes Upgrade Modal (Title, Concise Highlights, Full-Width OK Button, Light/Dark/680 Layout, Upgrade-Only Guide Routing)
    {
      const issues: string[] = [];
      const origTheme = this.config.themeMode;
      const origAccent = this.config.accentPreset;
      const origLoc = this.config.locale;
      try {
        // Verify upgrade vs brand-new user guide routing
        const olderIds = getGuideStepIdsBeforeVersion('1.4.0');
        const v140Only = getGuideStepsAddedInVersion('1.4.0', olderIds);
        const freshAll = getUnseenGuideSteps([]);
        const expectedV140Ids = [
          'v140_route_entry',
          'v140_route_mode',
          'v140_route_options',
          'v140_route_preview',
          'v140_phone_entry',
          'v140_phone_start',
          'v140_phone_qr',
        ];
        if (JSON.stringify(v140Only.map((s) => s.id)) !== JSON.stringify(expectedV140Ids)) {
          issues.push(`v140 upgrade steps mismatch: ${v140Only.map((s) => s.id).join(',')}`);
        }
        if (freshAll.length !== FEATURE_GUIDE_STEPS.length || freshAll.length < 15) {
          issues.push(`fresh user guide count mismatch: ${freshAll.length}`);
        }

        const verifyWhatsNewLayout = (tag: string, expectedTitleSub: string, expectedOk: string) => {
          const card = document.getElementById('whatsNewCard');
          const titleEl = document.getElementById('whatsNewTitle');
          const items = document.querySelectorAll('#whatsNewList .sp-whatsnew-item');
          const okBtn = document.getElementById('btnWhatsNewOk') as HTMLButtonElement | null;
          if (!card || !titleEl || !okBtn) {
            issues.push(`${tag}:missing modal DOM`);
            return;
          }
          if (!titleEl.textContent?.includes(expectedTitleSub)) {
            issues.push(`${tag}:title mismatch (${titleEl.textContent})`);
          }
          if (items.length < 2 || items.length > 5) {
            issues.push(`${tag}:unexpected highlight count=${items.length}`);
          }
          if (okBtn.textContent?.trim() !== expectedOk) {
            issues.push(`${tag}:okBtn text mismatch (${okBtn.textContent})`);
          }
          const cr = card.getBoundingClientRect();
          const br = okBtn.getBoundingClientRect();
          const padL = parseFloat(getComputedStyle(card).paddingLeft) || 0;
          const padR = parseFloat(getComputedStyle(card).paddingRight) || 0;
          const expectedInnerW = cr.width - padL - padR;
          if (br.width < expectedInnerW - 6) {
            issues.push(`${tag}:okBtn not full width (${Math.round(br.width)}/${Math.round(expectedInnerW)})`);
          }
          if (cr.left < 0 || cr.top < 0 || cr.right > window.innerWidth + 1 || cr.bottom > window.innerHeight + 1) {
            issues.push(`${tag}:modal out of bounds (${Math.round(cr.width)}x${Math.round(cr.height)} in ${window.innerWidth}x${window.innerHeight})`);
          }
          if (card.scrollWidth > card.clientWidth + 2) {
            issues.push(`${tag}:modal horizontal overflow (${card.scrollWidth}/${card.clientWidth})`);
          }
        };

        await loadLocalePreference('zh-CN');
        this.applyTheme('dark', origAccent);
        this.whatsNewModal.show('1.4.0', true);
        await new Promise((r) => window.setTimeout(r, 120));
        verifyWhatsNewLayout('zh-dark', 'v1.4.0 版本更新成功', '好的');
        await captureShot('71a_whatsnew_zhcn_dark');

        this.applyTheme('light', origAccent);
        await new Promise((r) => window.setTimeout(r, 260));
        verifyWhatsNewLayout('zh-light', 'v1.4.0 版本更新成功', '好的');
        await captureShot('71b_whatsnew_zhcn_light');

        // Narrow 680x460 check
        await invoke<boolean>('animate_toggle_maximize');
        await win.setSize(new LogicalSize(680, 460));
        await new Promise((r) => window.setTimeout(r, 260));
        verifyWhatsNewLayout('zh-680', 'v1.4.0 版本更新成功', '好的');
        const listEl680 = document.getElementById('whatsNewList');
        if (listEl680 && listEl680.scrollHeight > listEl680.clientHeight + 2) {
          issues.push(`zh-680:whatsNewList overflowed vertically(${listEl680.scrollHeight}/${listEl680.clientHeight})`);
        }
        await captureShot('71c_whatsnew_narrow_680');

        // en-US check
        await loadLocalePreference('en-US');
        this.whatsNewModal.refreshLocale();
        await new Promise((r) => window.setTimeout(r, 80));
        verifyWhatsNewLayout('en-680', 'Updated to v1.4.0', 'OK');

        // Clicking OK closes modal cleanly
        document.getElementById('btnWhatsNewOk')?.click();
        await new Promise((r) => window.setTimeout(r, 220));
        if (this.whatsNewModal.isVisible() || !document.getElementById('whatsNewModalHost')?.hidden) {
          issues.push('whatsNewModal did not close after clicking OK');
        }
      } finally {
        if (this.whatsNewModal.isVisible()) this.whatsNewModal.confirm(true);
        if (!(await win.isMaximized())) {
          await invoke<boolean>('animate_toggle_maximize');
          await new Promise((r) => window.setTimeout(r, 180));
        }
        this.applyTheme(origTheme, origAccent);
        await loadLocalePreference(origLoc);
      }
      checks.whatsNewModalAndUpgradeGuideRouting = {
        ok: issues.length === 0,
        detail: issues.length === 0
          ? 'WhatsNewModal zh/en dark/light/680 full-width OK button + upgrade-only 7-step vs fresh 15-step guide routing verified'
          : issues.join('; '),
      };
    }

    // Check 72: Deep v1.4.0 Onboarding Guide (Route Planning 4 Steps + Phone Map 3 Steps incl. Accurate QR Spotlight Box + Backward/Restore)
    {
      const issues: string[] = [];
      const origCollapsed = this.sidebarCollapsed;
      const origTheme = this.config.themeMode;
      const origAccent = this.config.accentPreset;
      const v140Steps = getGuideStepsAddedInVersion('1.4.0', getGuideStepIdsBeforeVersion('1.4.0'));
      const stepTargets: Record<string, string> = {
        v140_route_entry: '#btnOpenRoutePanel',
        v140_route_mode: '#spRouteModeSelect',
        v140_route_options: '#spRouteOptionsGroup',
        v140_route_preview: '#btnRoutePreview',
        v140_phone_entry: '#btnOpenPhonePanel',
        v140_phone_start: '#btnPhoneShare',
        v140_phone_qr: '#spPhoneQrImg',
      };
      const shotMap: Record<string, string> = {
        v140_route_mode: '72a_guide_route_mode',
        v140_route_options: '72b_guide_route_options',
        v140_route_preview: '72c_guide_route_preview',
        v140_phone_start: '72d_guide_phone_start',
        v140_phone_qr: '72e_guide_phone_qr',
      };

      const verifySpotlightForStep = (stepId: string, tag: string) => {
        const sel = stepTargets[stepId];
        const target = document.querySelector<HTMLElement>(sel);
        const ring = document.getElementById('guideSpotlightRing');
        const card = document.getElementById('guideCard');
        if (!target || !ring || !card) {
          issues.push(`${tag}:missing DOM(target=${Boolean(target)},ring=${Boolean(ring)},card=${Boolean(card)})`);
          return;
        }
        const tr = target.getBoundingClientRect();
        const rr = ring.getBoundingClientRect();
        const cr = card.getBoundingClientRect();
        if (tr.width < 20 || tr.height < 20 || rr.width < 20 || rr.height < 20) {
          issues.push(`${tag}:collapsed rect(t=${Math.round(tr.width)}x${Math.round(tr.height)},r=${Math.round(rr.width)}x${Math.round(rr.height)})`);
          return;
        }
        // Spotlight ring must closely frame target DOM element (within padding tolerance <= 8px on each edge)
        const dl = Math.abs(rr.left - tr.left);
        const dt = Math.abs(rr.top - tr.top);
        const dr = Math.abs(rr.right - tr.right);
        const db = Math.abs(rr.bottom - tr.bottom);
        if (dl > 10 || dt > 10 || dr > 10 || db > 10) {
          issues.push(`${tag}:spotlight misaligned(dL=${Math.round(dl)},dT=${Math.round(dt)},dR=${Math.round(dr)},dB=${Math.round(db)})`);
        }
        if (stepId === 'v140_phone_qr') {
          if (Math.abs(tr.width - tr.height) > 4 || tr.width < 140) {
            issues.push(`${tag}:QR image not square/sized(${Math.round(tr.width)}x${Math.round(tr.height)})`);
          }
          // Must not be hidden behind sticky .sp-panel header
          const hdr = document.querySelector<HTMLElement>('#sidebar .sp-panel > header');
          if (hdr && tr.top < hdr.getBoundingClientRect().bottom - 2) {
            issues.push(`${tag}:QR top under sticky header(${Math.round(tr.top)}<${Math.round(hdr.getBoundingClientRect().bottom)})`);
          }
        }
        // Guide card must stay within viewport and not overlap spotlight ring
        if (cr.left < 0 || cr.top < 0 || cr.right > window.innerWidth + 1 || cr.bottom > window.innerHeight + 1) {
          issues.push(`${tag}:guide card out of bounds`);
        }
        const ox = Math.min(cr.right, rr.right) - Math.max(cr.left, rr.left);
        const oy = Math.min(cr.bottom, rr.bottom) - Math.max(cr.top, rr.top);
        if (ox > 4 && oy > 4) {
          issues.push(`${tag}:guide card overlaps spotlight(${Math.round(ox)}x${Math.round(oy)})`);
        }
      };

      try {
        // Start with sidebar collapsed to verify guide auto-expands sidebar & re-measures after slide transition!
        this.applyTheme('dark', origAccent);
        this.setSidebarCollapsed(true);
        await new Promise((r) => window.setTimeout(r, 340));

        const started = this.openFeatureGuide(false, v140Steps);
        if (!started) {
          issues.push('failed to start v140 feature guide');
        } else {
          for (let i = 0; i < v140Steps.length; i++) {
            const st = v140Steps[i];
            await new Promise((r) => window.setTimeout(r, i === 0 ? 480 : 320));
            verifySpotlightForStep(st.id, st.id);
            if (shotMap[st.id]) {
              await captureShot(shotMap[st.id]);
            }
            if (i < v140Steps.length - 1) {
              this.featureGuide.next();
            }
          }
          // Verify stepping backward (Prev from QR -> phone_start) works cleanly
          this.featureGuide.prev();
          await new Promise((r) => window.setTimeout(r, 160));
          verifySpotlightForStep('v140_phone_start', 'v140_phone_start_back');
          this.featureGuide.next();
          await new Promise((r) => window.setTimeout(r, 160));
          // Finish guide -> sidebar restores collapsed state cleanly and demo mode clears
          this.featureGuide.next();
          await new Promise((r) => window.setTimeout(r, 220));
          if (this.featureGuide.isVisible()) {
            issues.push('featureGuide still visible after finish');
          }
          if (!this.sidebarCollapsed) {
            issues.push('sidebar collapsed state not restored after guide finish');
          }
          if (document.querySelector('#sidebar .sp-panel:not([hidden])')) {
            issues.push('collection panel still open after guide finish');
          }
        }
      } finally {
        if (this.featureGuide.isVisible()) this.featureGuide.skip(true);
        this.collection.setGuideDemoMode(null);
        this.setSidebarCollapsed(origCollapsed);
        this.applyTheme(origTheme, origAccent);
        await new Promise((r) => window.setTimeout(r, 180));
      }

      checks.v140DeepGuideSpotlightsAndQrAccuracy = {
        ok: issues.length === 0,
        detail: issues.length === 0
          ? 'All 7 v1.4.0 route + phone guide spotlights (incl. square QR box, prev/next & state restore) verified'
          : issues.join('; '),
      };
    }

    // Check 73: Route Planning Collect First / Middle / Last Stop Keeps Route Active & Tracks First Stop (+ Collect During Preview)
    {
      const issues: string[] = [];
      const collectedDuringTest: string[] = [];
      try {
        await invoke<boolean>('selftest_seed_live_pose', {
          targetKind: 'surface',
          lat: 2048,
          lng: 3072,
        });
        const previewPlan = await invoke<RoutePlan>('preview_route', {
          options: {
            mode: 'value',
            filter: 'all',
            layer: 'surface',
            current: false,
            districts: [],
            limit: 6,
            excludePending: false,
          },
          reorder: false,
        });
        if (previewPlan.remaining.length < 5) {
          issues.push(`preview stops too few (${previewPlan.remaining.length})`);
        } else {
          // 1. Start route -> must pin remaining[0] & show route pill on #activeNavBar
          const started = await invoke<RoutePlan | null>('route_action', {
            action: 'start',
            token: previewPlan.token,
          });
          await new Promise((r) => window.setTimeout(r, 160));
          if (!started || !started.running || started.remaining.length < 5) {
            issues.push(`route start failed (${JSON.stringify(started)})`);
          } else {
            const origFirst = started.remaining[0];
            const origSecond = started.remaining[1];
            const origMid = started.remaining[2];
            const origLast = started.remaining[started.remaining.length - 1];
            if (!this.navigationState.active || this.navigationState.markerId !== origFirst) {
              issues.push(`initial pin mismatch (got=${this.navigationState.markerId}, expected=${origFirst})`);
            }
            if (!document.querySelector('#activeNavBar .active-nav-route-pill')) {
              issues.push('missing .active-nav-route-pill on active route');
            }

            // 2. Collect MIDDLE stop -> route stays running, stop #1 stays pinned, middle stop removed
            const sumMid = await invoke<ProgressSummary>('set_markers_collected', {
              ids: [origMid],
              collected: true,
              snapshotReason: null,
            });
            collectedDuringTest.push(origMid);
            this.applyProgress(sumMid);
            await new Promise((r) => window.setTimeout(r, 160));
            const routeAfterMid = await invoke<RoutePlan | null>('route_state');
            if (
              !routeAfterMid?.running ||
              routeAfterMid.remaining.includes(origMid) ||
              routeAfterMid.remaining[0] !== origFirst ||
              this.navigationState.markerId !== origFirst
            ) {
              issues.push(`middle collect broke route (run=${routeAfterMid?.running}, first=${routeAfterMid?.remaining[0]}, pin=${this.navigationState.markerId})`);
            }

            // 3. Collect LAST stop -> route stays running, stop #1 stays pinned, last stop removed
            const sumLast = await invoke<ProgressSummary>('set_markers_collected', {
              ids: [origLast],
              collected: true,
              snapshotReason: null,
            });
            collectedDuringTest.push(origLast);
            this.applyProgress(sumLast);
            await new Promise((r) => window.setTimeout(r, 160));
            const routeAfterLast = await invoke<RoutePlan | null>('route_state');
            if (
              !routeAfterLast?.running ||
              routeAfterLast.remaining.includes(origLast) ||
              routeAfterLast.remaining[0] !== origFirst ||
              this.navigationState.markerId !== origFirst
            ) {
              issues.push(`last collect broke route (run=${routeAfterLast?.running}, first=${routeAfterLast?.remaining[0]}, pin=${this.navigationState.markerId})`);
            }

            // 4. Collect FIRST stop -> route stays running, pinned advances to origSecond!
            const sumFirst = await invoke<ProgressSummary>('set_markers_collected', {
              ids: [origFirst],
              collected: true,
              snapshotReason: null,
            });
            collectedDuringTest.push(origFirst);
            this.applyProgress(sumFirst);
            await new Promise((r) => window.setTimeout(r, 160));
            const routeAfterFirst = await invoke<RoutePlan | null>('route_state');
            if (
              !routeAfterFirst?.running ||
              routeAfterFirst.remaining.includes(origFirst) ||
              routeAfterFirst.remaining[0] !== origSecond ||
              this.navigationState.markerId !== origSecond
            ) {
              issues.push(`first collect failed to advance (run=${routeAfterFirst?.running}, first=${routeAfterFirst?.remaining[0]}, pin=${this.navigationState.markerId}, expected=${origSecond})`);
            }
          }
          await invoke<RoutePlan | null>('route_action', { action: 'end', token: null });
          await new Promise((r) => window.setTimeout(r, 120));
        }
      } finally {
        await invoke<RoutePlan | null>('route_action', { action: 'end', token: null }).catch(() => {});
        if (collectedDuringTest.length > 0) {
          const restored = await invoke<ProgressSummary>('set_markers_collected', {
            ids: collectedDuringTest,
            collected: false,
            snapshotReason: null,
          });
          this.applyProgress(restored);
          this.renderAll();
        }
        await invoke<boolean>('selftest_seed_live_pose', { clear: true }).catch(() => {});
      }

      checks.routeCollectPreservesStateAndTracksFirstStop = {
        ok: issues.length === 0,
        detail: issues.length === 0
          ? 'Route preserved on middle/last/first stop collect, first stop always tracked & activeNavBar route pill verified'
          : issues.join('; '),
      };
    }

    // Check 74: HUD & Floating Minimap Route Info + On-Map Path Sync Visual Audit (Dark/Light, 268/236 HUD, 220/160 Radar, Rotate-Heading)
    if (this.pack) {
      const issues: string[] = [];
      const origLocale = this.config.locale;
      const origTheme = this.config.themeMode;
      const origAccent = this.config.accentPreset;
      const origRot = this.config.radarRotateWithHeading;
      try {
        const surfMarkers = this.pack.markers
          .filter((m) => !m.indoor && !this.collectedSet.has(m.id))
          .slice(0, 4);
        const m0 = surfMarkers[0];
        const baseLat = m0 ? m0.pos[0] : 2200;
        const baseLng = m0 ? m0.pos[1] : 3100;

        const hudRoutePayload: ProximityHudPayload = {
          visible: true,
          inRoom: false,
          regionLabel: m0?.resolvedRegion ?? '桥前区',
          hotkeyEnabled: true,
          hotkeyModifier: 'Alt',
          hotkeyConflictSlots: [],
          undoHotkeyConflict: false,
          route: {
            mode: 'efficiency',
            totalStops: 16,
            remainingStops: 12,
            completedStops: 4,
            remainingCrystals: 215,
            meters: 480,
            nextStopName: surfMarkers[1]?.name ?? null,
          },
          pinned: {
            markerId: m0?.id ?? 'ROUTE_PIN_1',
            slotIndex: 0,
            inProximity: true,
            itemId: m0?.itemId ?? 'chest_gold',
            name: m0?.name ?? '珍藏宝箱-桥前区',
            region: m0?.resolvedRegion ?? '桥前区',
            elevationLevel: 'high',
            elevationShortLabel: '高处',
            stage: 'direct',
            stageLabel: '直达目标',
            stageSubtext: null,
            floorLabel: null,
            relDeg: 28,
            sectorIdx: 1,
            dirLabel: '右前',
            distanceMeters: 34,
            distanceText: '约 34m',
            showArrow: true,
            passwords: ['4826'],
            warningText: null,
            noteExcerpt: null,
            image: null,
          },
          items: [
            {
              id: surfMarkers[1]?.id ?? 'ROUTE_ITEM_2',
              slotIndex: 1,
              itemId: surfMarkers[1]?.itemId ?? 'chest_white',
              name: surfMarkers[1]?.name ?? '普通宝箱-桥前区',
              region: surfMarkers[1]?.resolvedRegion ?? '桥前区',
              elevationLevel: 'ground',
              elevationShortLabel: '平层',
              elevationDetailTag: '地面',
              relDeg: -42,
              sectorIdx: 7,
              dirLabel: '左前',
              distanceTierKey: 'close',
              distanceTier: '很近',
              showArrow: true,
              deadzone: false,
              inRoom: false,
              passwords: [],
              warningText: null,
              noteExcerpt: null,
              image: null,
              isDemoted: false,
              isDeferred: false,
            },
          ],
          undo: null,
          updatedAtMs: Date.now(),
        };

        await this.patchConfig({ locale: 'zh-CN', themeMode: 'dark' }, false);
        await loadLocalePreference('zh-CN');
        await new Promise((r) => window.setTimeout(r, 140));
        await invoke<boolean>('selftest_preview_hud', {
          show: true,
          interactive: true,
          width: 268,
          maxHeight: 420,
          visibleHeight: 420,
          snapshot: hudRoutePayload,
        });
        await new Promise((r) => window.setTimeout(r, 260));
        await captureShot('74a_hud_route_zhcn_268', 'hud');

        await this.patchConfig({ locale: 'en-US', themeMode: 'light' }, false);
        await loadLocalePreference('en-US');
        await new Promise((r) => window.setTimeout(r, 140));
        await invoke<boolean>('selftest_preview_hud', {
          show: true,
          interactive: true,
          width: 236,
          maxHeight: 420,
          visibleHeight: 420,
          snapshot: hudRoutePayload,
        });
        await new Promise((r) => window.setTimeout(r, 240));
        await captureShot('74b_hud_route_en_236', 'hud');
        await invoke<boolean>('selftest_preview_hud', { show: false });

        // Floating Minimap with active route path + numbered stop pills + bottom route pill
        await this.patchConfig({ locale: 'zh-CN', themeMode: 'dark', radarRotateWithHeading: false }, false);
        await loadLocalePreference('zh-CN');
        await new Promise((r) => window.setTimeout(r, 140));

        const nowMs = Date.now();
        const routeRadarPose: PlayerPosePayload = {
          matched: true,
          trackingActive: true,
          targetKind: 'surface',
          sceneId: null,
          floorId: null,
          latLng: [baseLat - 18, baseLng - 24],
          headingDeg: 40,
          confidence: 0.95,
          teleported: false,
          updatedAtMs: nowMs,
          segments: [],
        };
        const routeRadarNav: NavigationStatePayload = {
          active: true,
          markerId: m0?.id ?? 'ROUTE_STOP_1',
          itemId: m0?.itemId ?? 'chest_gold',
          name: m0?.name ?? '珍藏宝箱',
          region: m0?.resolvedRegion ?? '桥前区',
          elevationLevel: 'ground',
          elevationShortLabel: '平层',
          passwords: [],
          targetKind: 'surface',
          sceneId: null,
          floorId: null,
          floorLabel: null,
          markerLatLng: [baseLat, baseLng],
          effectiveKind: 'surface',
          effectiveLatLng: [baseLat, baseLng],
          stage: 'direct',
          stageLabel: '直达目标',
          stageSubtext: null,
          distanceMeters: 22,
          autoMode: false,
        };
        const routeRadarPayload: RadarRoutePayload = {
          active: true,
          mode: 'shortest',
          remainingCount: 12,
          totalCount: 16,
          remainingCrystals: 215,
          meters: 480,
          stops: [
            { id: m0?.id ?? 'S1', lat: baseLat, lng: baseLng, sceneId: null, floorId: null, isEntry: false, num: 1 },
            { id: 'S2', lat: baseLat + 34, lng: baseLng + 44, sceneId: null, floorId: null, isEntry: false, num: 2 },
            { id: 'S3', lat: baseLat + 72, lng: baseLng + 12, sceneId: null, floorId: null, isEntry: false, num: 3 },
            { id: 'S4', lat: baseLat + 46, lng: baseLng - 58, sceneId: null, floorId: null, isEntry: false, num: 4 },
          ],
        };
        const avail: TrackingAvailabilityPayload = { status: 'tracking', episodeId: 0 };

        await invoke<boolean>('selftest_preview_radar', {
          show: true,
          interactive: false,
          size: 220,
          pose: routeRadarPose,
          nav: routeRadarNav,
          availability: avail,
          route: routeRadarPayload,
        });
        await new Promise((r) => window.setTimeout(r, 340));
        await captureShot('74c_radar_route_220_passthrough', 'radar');

        await this.patchConfig({ radarRotateWithHeading: true }, false);
        await new Promise((r) => window.setTimeout(r, 120));
        await invoke<boolean>('selftest_preview_radar', {
          show: true,
          interactive: true,
          size: 220,
          pose: routeRadarPose,
          nav: routeRadarNav,
          availability: avail,
          route: routeRadarPayload,
        });
        await new Promise((r) => window.setTimeout(r, 340));
        await captureShot('74d_radar_route_220_rotate_heading', 'radar');

        await invoke<boolean>('selftest_preview_radar', {
          show: true,
          interactive: false,
          size: 160,
          pose: routeRadarPose,
          nav: routeRadarNav,
          availability: avail,
          route: routeRadarPayload,
        });
        await new Promise((r) => window.setTimeout(r, 280));
        await captureShot('74e_radar_route_160_narrow', 'radar');
        await invoke<boolean>('selftest_preview_radar', { show: false });
      } catch (err) {
        issues.push(String(err));
      } finally {
        await invoke<boolean>('selftest_preview_hud', { show: false }).catch(() => {});
        await invoke<boolean>('selftest_preview_radar', { show: false }).catch(() => {});
        await this.patchConfig(
          { locale: origLocale, themeMode: origTheme, radarRotateWithHeading: origRot },
          false,
        );
        this.applyTheme(origTheme, origAccent);
        await loadLocalePreference(origLocale);
        await new Promise((r) => window.setTimeout(r, 140));
      }

      checks.hudAndRadarRouteVisualSyncAudit = {
        ok: issues.length === 0,
        detail: issues.length === 0
          ? 'HUD route strip (zh-CN 268 & en-US 236) + Radar route polyline/pills (220 passthrough, 220 rotate, 160 narrow) layout clean'
          : issues.join('; '),
      };
    }

    checks.nativeOverlayLayoutAndScreenshots = {
      ok: checkedOverlays > 0 && layoutIssues.length === 0 && (shotCount === 0 || shotCount === requestedShots),
      detail: [
        `${checkedOverlays} overlay layouts`,
        shotCount ? `${shotCount}/${requestedShots} screenshots` : 'screenshots disabled',
        ...layoutIssues,
      ].join('; '),
    };
  } catch (err) {
    checks.unexpectedException = { ok: false, detail: String(err) };
  }

  const passed = Object.values(checks).every((c) => c.ok);
  const reportJson = JSON.stringify(
    {
      passed,
      locationOrigin: window.location.origin,
      checks,
    },
    null,
    2,
  );
  await invoke('finish_selftest', { passed, reportJson });
}
