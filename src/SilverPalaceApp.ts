import 'leaflet/dist/leaflet.css';
import './styles.css';
import { CollectionPanel, type MobileShareInfo } from './components/CollectionPanel';

import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { DataSetupModal } from './components/DataSetupModal';
import { DetailPopover } from './components/DetailPopover';
import type { DiagnosticCalibrationModal } from './components/DiagnosticCalibrationModal';
import {
  CALIBRATION_ENTRY_GUIDE_STEPS,
  CALIBRATION_GUIDE_STEPS,
  FEATURE_GUIDE_STEPS,
  FeatureGuide,
  getGuideStepIdsBeforeVersion,
  getGuideStepsAddedInVersion,
  getUnseenCalibrationEntryGuideSteps,
  getUnseenCalibrationGuideSteps,
  getUnseenGuideSteps,
  type FeatureGuideStep,
  type SpotlightTargetRect,
} from './components/FeatureGuide';
import { WhatsNewModal } from './components/WhatsNewModal';
import { QuickFilterBar } from './components/QuickFilterBar';
import {
  MAX_CUSTOM_FILTER_PRESETS,
  SidebarFilter,
  type FilterPreset,
} from './components/SidebarFilter';
import { TopToolbar } from './components/TopToolbar';
import {
  getElevationShortLabel,
  resolveMarkerElevation,
} from './elevation';
import {
  getLocalePreference,
  getResolvedLocale,
  loadLocalePreference,
  localizeDeferredReason,
  localizeDistrict,
  localizeFloor,
  localizeMarkerName,
  localizeSewerScene,
  normalizeLocalePref,
  t,
} from './i18n';
import { iconHtml } from './icons';
import { invokeWithRetry } from './ipcRetry';
import { MapCanvas } from './MapCanvas';
import {
  DEFAULT_HIDDEN_REFRESHABLE_ITEMS,
  getVisualSpec,
  setPackAssetRevision,
} from './markerVisuals';
import {
  buildMarkerSearchIndex,
  queryMarkerSearchIndex,
  type MarkerSearchIndexEntry,
} from './searchMatch';
import type {
  AccentPreset,
  ActiveMapView,
  AppBootstrapPayload,
  AppConfig,
  CaptureBackendMode,
  ConfigPatch,
  CustomFilterPreset,
  DownloadProgress,
  ElevationFilter,
  ElevationLevel,
  ExpandPreparePayload,
  ImportSummary,
  LocalePreference,
  MarkerRecord,
  NavigationStatePayload,
  PackData,
  PackUpdatedPayload,
  PackUpdateStatusPayload,
  PlayerPosePayload,
  ProgressSummary,
  QuickPeekMode,
  RoutePlan,
  ThemeChangedPayload,
  ThemeMode,
  TrackingAvailabilityPayload,
  TrackingDiagnosticSnapshot,
  UpdateStatusPayload,
  ViewportMatchResult,
  WindowAnimEvent,
} from './types';

type ResizeDirection =
  | 'North'
  | 'South'
  | 'East'
  | 'West'
  | 'NorthEast'
  | 'NorthWest'
  | 'SouthEast'
  | 'SouthWest';

export class SilverPalaceApp {
  private config: AppConfig = {
    configVersion: 3,
    hotkeyToggle: 'Alt+M',
    hotkeySync: 'Alt+S',
    hotkeyFindNearest: 'Alt+N',
    hotkeyQuickPeek: 'Alt+Q',
    quickPeekMode: 'hold',
    locale: 'auto',
    onlyWithPassword: false,
    onlyDeferred: false,
    quickFilterCollapsed: false,
    customFilterPresets: [],
    autoSyncViewport: true,
    liveTrackPlayer: true,
    followPlayerCenter: true,
    showPlayerTrail: true,
    trailWindowMinutes: 10,
    hideCollected: true,
    showElevationBadges: true,
    alwaysOnTop: true,
    windowOpacity: 0.96,
    uiScale: 1.0,
    activePackDir: null,
    onlineCacheMode: true,
    hiddenItemIds: [...DEFAULT_HIDDEN_REFRESHABLE_ITEMS],
    expandedBounds: null,
    pillPosition: null,
    collapseMode: 'radar',
    radarBounds: null,
    radarRotateWithHeading: false,
    radarZoom: 1.0,
    radarOpacity: 0.92,
    themeMode: 'dark',
    accentPreset: 'cobalt',
    hudEnabled: true,
    hudAlwaysShowDualScreen: false,
    hudRadiusPreset: 'medium',
    hudRadiusFrac: 0.36,
    hudMaxItems: 5,
    hudDeferredMode: 'hide',
    navAutoNext: true,
    hudHotkeyEnabled: true,
    hudHotkeyModifier: 'Alt',
    hudBounds: null,
    elevationFilter: 'all',
    captureBackend: 'auto',
    minimapRoiProfiles: {},
    minimapCalibrationCompleted: false,
    onboardingCalibrationDismissed: false,
    seenGuideIds: [],
    hotkeyMinigameToggle: 'Alt+G',
    hotkeyMinigameStop: 'Alt+F10',
    minigameSelected: 'coffee',
    minigameMode: 'autoExecute',
    minigameAutoRiskAccepted: true,
    coffeeQteLeadMs: 28,
    coffeeActionKey: 'Space',
    coffeeAutoSelect: true,
    coffeeAutoHeat: true,
    coffeeAutoFroth: true,
  };
  private progress: ProgressSummary = {
    collectedIds: [],
    notes: {},
    elevationOverrides: {},
    deferred: {},
    history: [],
  };
  private collectedSet = new Set<string>();
  private hiddenItemSet = new Set<string>(DEFAULT_HIDDEN_REFRESHABLE_ITEMS);
  private elevationFilter: ElevationFilter = 'all';
  private onlyWithPassword = false;
  private navigationState: NavigationStatePayload = createEmptyNavigationState();
  private pack: PackData | null = null;
  private markerById = new Map<string, MarkerRecord>();
  private itemLabelById = new Map<string, string>();
  private passwordMarkers: MarkerRecord[] = [];
  private activeView: ActiveMapView = { kind: 'surface' };
  private selectedMarker: MarkerRecord | null = null;
  private selectedSiblings: MarkerRecord[] = [];
  private lastFloorBarKey = '';
  private lastActiveNavBarKey = '';
  private lastAppliedConfigSig = '';
  private lastAppliedProgressSig = '';
  private lastAppliedNavSig = '';
  private startupOnboardingAttempted = false;
  private localSeenGuideIds = new Set<string>();
  private searchQuery = '';
  private searchIndex: MarkerSearchIndexEntry[] = [];
  private searchMatches: MarkerRecord[] = [];
  private searchMatchIdSet = new Set<string>();
  private activeSearchIndex = -1;
  private sidebarCollapsed = false;
  private sidebarDirty = false;
  private visionReady = false;
  private syncing = false;
  private miniPillMode = false;
  private isMaximized = true;
  private windowAnimActive = false;
  private lastWindowAnimKind: WindowAnimEvent['kind'] = 'idle';
  private selftestMode = false;
  private followLocked = true;
  private hasPlayerPose = false;
  private trackingAvailability: TrackingAvailabilityPayload = { status: 'idle', episodeId: 0 };
  private dismissedUnavailableEpisode = -1;
  private updateStatus: UpdateStatusPayload = {
    state: 'idle',
    currentVersion: '1.4.0',
    latestVersion: null,
    notes: null,
    pubDate: null,
    progressPct: 0,
    downloadedBytes: 0,
    totalBytes: 0,
    error: null,
    stagedPath: null,
    checkedAtMs: null,
  };
  private currentAppVersion = '1.4.0';
  private pendingWhatsNewVersion: string | null = null;
  private activeRoute: RoutePlan | null = null;
  private packUpdateStatus: PackUpdateStatusPayload = {
    state: 'idle',
    currentRef: null,
    latestRef: null,
    totalMarkers: null,
    previousMarkers: null,
    progressPct: 0,
    file: null,
    stage: null,
    error: null,
    checkedAtMs: null,
  };
  private modalVisible = false;
  private autoOpenedModalForMissingPack = false;
  private downloading = false;
  private installingPackUpdate = false;
  private downloadProgress: DownloadProgress | null = null;
  private modalError: string | null = null;
  private hotkeyWarning: string | null = null;
  private hudHotkeyWarning: string | null = null;
  private diagnosticSnapshot: TrackingDiagnosticSnapshot | null = null;
  private mobileShareInfo: MobileShareInfo | null = null;
  private lastPhoneShareBarKey = '';
  private boxSelectedIds: string[] = [];

  private statusTimer: number | null = null;
  private poseToastCloseTimer: number | null = null;
  private undoTimer: number | null = null;
  private undoCloseTimer: number | null = null;
  private static readonly STAR_MILESTONE_COUNT = 50;
  private static readonly STAR_MILESTONE_SESSION_MIN = 3;
  private static readonly STAR_MILESTONE_GUIDE_ID = 'star_milestone_50';
  private static readonly STAR_MILESTONE_STORAGE_KEY = 'sp_star_milestone_50_seen';

  private sessionMarkedIds = new Set<string>();
  private suppressSessionMarkTracking = false;
  private starNudgeDeferred = false;
  private starNudgeDelayTimer: number | null = null;
  private starNudgeCloseTimer: number | null = null;
  private boxCloseTimer: number | null = null;
  private floorCloseTimer: number | null = null;
  private fabCloseTimer: number | null = null;
  private fabEnterTimer: number | null = null;
  private lightboxCloseTimer: number | null = null;
  private visionPollTimer: number | null = null;
  private guideAutoTimer: number | null = null;
  private guideChainTimer: number | null = null;
  private activeGuideKind: 'feature' | 'calibration' | 'calibration_entry' | null = null;
  private featureGuideTriggeredAuto = false;
  private calibrationOnboardingPending = false;
  private calibrationSavedInCurrentOpen = false;
  private guideRestoreState: {
    sidebarCollapsed: boolean;
    sidebarTab: 'legend' | 'districts';
  } | null = null;

  private appShell!: HTMLElement;
  private mapStageEl!: HTMLElement;
  private mapEmptyStateEl!: HTMLElement;
  private sidebarEl!: HTMLElement;
  private quickFilterBarEl!: HTMLElement;
  private phoneShareBarEl!: HTMLElement;
  private topHudStackEl!: HTMLElement;
  private statusBannerEl!: HTMLElement;
  private modalToastBannerEl!: HTMLElement;
  private poseUnavailableToastEl!: HTMLElement;
  private floorBarEl!: HTMLElement;
  private activeNavBarEl!: HTMLElement;
  private recenterFabEl!: HTMLButtonElement;
  private undoToastEl!: HTMLElement;
  private starNudgeEl!: HTMLElement;
  private boxBarEl!: HTMLElement;
  private lightboxEl!: HTMLElement;

  private mapCanvas!: MapCanvas;
  private toolbar!: TopToolbar;
  private sidebar!: SidebarFilter;
  private collection!: CollectionPanel;
  private quickFilterBar!: QuickFilterBar;
  private detailPopover!: DetailPopover;
  private setupModal!: DataSetupModal;
  private diagnosticModalHostEl!: HTMLElement;
  private diagnosticModal: DiagnosticCalibrationModal | null = null;
  private whatsNewModal!: WhatsNewModal;
  private featureGuide!: FeatureGuide;
  private topHudResizeObs: ResizeObserver | null = null;

  public async mount(): Promise<void> {
    const root = document.getElementById('app');
    if (!root) return;

    root.innerHTML = `
      <div class="app-shell is-maximized" id="appShell">
        <div class="resize-handle resize-n" data-resize="North"></div>
        <div class="resize-handle resize-s" data-resize="South"></div>
        <div class="resize-handle resize-e" data-resize="East"></div>
        <div class="resize-handle resize-w" data-resize="West"></div>
        <div class="resize-handle resize-nw" data-resize="NorthWest"></div>
        <div class="resize-handle resize-ne" data-resize="NorthEast"></div>
        <div class="resize-handle resize-sw" data-resize="SouthWest"></div>
        <div class="resize-handle resize-se" data-resize="SouthEast"></div>
        <header class="top-toolbar" id="topToolbar"></header>
        <div class="main-body">
          <aside class="sidebar" id="sidebar"></aside>
          <main class="map-stage" id="mapStage">
            <div id="mapCanvas"></div>
            <div class="map-empty-state" id="mapEmptyState" hidden></div>
            <div class="map-dim-scrim" id="mapDimScrim"></div>
            <div class="quick-filter-lane">
              <div class="quick-filter-bar" id="quickFilterBar" hidden></div>
            </div>
            <div class="phone-share-bar" id="phoneShareBar" hidden></div>
            <div class="top-hud-stack" id="topHudStack">
              <div class="floor-bar" id="floorBar" hidden></div>
              <div class="active-nav-bar" id="activeNavBar" hidden></div>
              <div class="pose-unavailable-toast" id="poseUnavailableToast" hidden></div>
              <div class="map-status-banner" id="statusBanner"></div>
            </div>
            <div class="detail-popover" id="detailPopover" hidden></div>
            <div class="bottom-hud-stack" id="bottomHudStack">
              <div class="undo-toast" id="undoToast" hidden></div>
              <div class="star-nudge-toast" id="starNudgeToast" hidden></div>
              <div class="box-select-bar" id="boxSelectBar" hidden></div>
            </div>
            <button type="button" class="recenter-fab" id="btnRecenterFab" hidden>
              ${iconHtml('locateFixed', 16)}
              <span id="btnRecenterFabLabel">${escapeHtml(t('map.recenterFab'))}</span>
            </button>
          </main>
        </div>
        <div id="setupModalHost" hidden></div>
        <div id="diagnosticModalHost" hidden></div>
        <div id="whatsNewModalHost" hidden></div>
        <div id="featureGuideHost" hidden></div>
        <div class="modal-toast-banner" id="modalToastBanner"></div>
      </div>
      <div class="lightbox" id="lightbox" hidden></div>
    `;

    this.appShell = root.querySelector('#appShell')!;
    this.mapStageEl = root.querySelector('#mapStage')!;
    this.mapEmptyStateEl = root.querySelector('#mapEmptyState')!;
    this.sidebarEl = root.querySelector('#sidebar')!;
    this.quickFilterBarEl = root.querySelector('#quickFilterBar')!;
    this.phoneShareBarEl = root.querySelector('#phoneShareBar')!;
    this.topHudStackEl = root.querySelector('#topHudStack')!;
    this.statusBannerEl = root.querySelector('#statusBanner')!;
    this.modalToastBannerEl = root.querySelector('#modalToastBanner')!;
    this.poseUnavailableToastEl = root.querySelector('#poseUnavailableToast')!;
    this.floorBarEl = root.querySelector('#floorBar')!;
    this.activeNavBarEl = root.querySelector('#activeNavBar')!;
    this.recenterFabEl = root.querySelector('#btnRecenterFab')!;
    this.undoToastEl = root.querySelector('#undoToast')!;
    this.starNudgeEl = root.querySelector('#starNudgeToast')!;
    this.boxBarEl = root.querySelector('#boxSelectBar')!;
    this.lightboxEl = root.querySelector('#lightbox')!;

    if (typeof ResizeObserver !== 'undefined') {
      this.topHudResizeObs = new ResizeObserver(() => {
        this.updateTopHudCollisionOffset();
      });
      this.topHudResizeObs.observe(this.quickFilterBarEl);
      this.topHudResizeObs.observe(this.phoneShareBarEl);
      this.topHudResizeObs.observe(this.topHudStackEl);
    }

    this.bindFramelessResizeHandles();

    const wakeVisibleMap = () => {
      if (window.innerWidth > 100 && window.innerHeight > 100) {
        this.miniPillMode = false;
        this.mapCanvas.setPaused(false);
        this.renderToolbar();
        this.maybeScheduleStarMilestoneNudge(1400);
      }
    };
    window.addEventListener('focus', wakeVisibleMap);
    document.addEventListener('visibilitychange', () => {
      if (document.visibilityState === 'visible') {
        wakeVisibleMap();
      }
    });

    window.addEventListener('resize', () => {
      if (!this.miniPillMode) {
        this.mapCanvas.invalidateSize();
      }
      if (!this.windowAnimActive) {
        void this.refreshMaximizedState();
      }
      // On narrow windows (<= 960px), auto-collapse sidebar if detail popover is open so HUD bars & detail never overlap
      if (window.innerWidth <= 960 && this.selectedMarker && !this.sidebarCollapsed) {
        this.setSidebarCollapsed(true);
      }
      this.updateTopHudCollisionOffset();
    });

    window.addEventListener('keydown', (e) => {
      if (this.setupModal?.isRecordingHotkey()) {
        return;
      }
      if (this.whatsNewModal?.isVisible()) {
        return;
      }
      if (this.featureGuide?.handleKeydown(e)) {
        return;
      }
      if (e.key !== 'Escape') return;
      if (!this.lightboxEl.hidden) {
        e.preventDefault();
        this.closeLightbox();
        return;
      }
      if (this.diagnosticModal?.isVisible()) {
        e.preventDefault();
        this.handleDiagnosticModalClose();
        return;
      }
      if (this.modalVisible) {
        e.preventDefault();
        this.modalVisible = false;
        this.autoOpenedModalForMissingPack = false;
        this.renderModal();
        this.renderEmptyState();
        this.renderToolbar();
        this.resumeDeferredStarNudge(1200);
        return;
      }
      if (this.collection?.dismissModal()) {
        e.preventDefault();
        return;
      }
      if (this.collection?.close()) {
        e.preventDefault();
        return;
      }
      if (this.toolbar.dismissOpenPopovers()) {
        e.preventDefault();
        return;
      }
      if (this.selectedMarker) {
        e.preventDefault();
        this.clearSelectedMarkerFast();
        return;
      }
      if (this.boxSelectedIds.length > 0) {
        e.preventDefault();
        this.boxSelectedIds = [];
        this.renderBoxSelectBar();
        return;
      }
      if (this.starNudgeEl && !this.starNudgeEl.hidden) {
        e.preventDefault();
        this.starNudgeDeferred = false;
        this.markStarMilestoneSeen();
        this.hideStarNudgeToast();
      }
    });

    this.recenterFabEl.addEventListener('click', () => {
      if (this.mapCanvas.centerOnPlayerNow(true, !this.selftestMode)) {
        this.showStatusBanner(t('toast.recentered'));
      }
    });

    this.lightboxEl.addEventListener('click', () => {
      this.closeLightbox();
    });

    this.quickFilterBar = new QuickFilterBar(this.quickFilterBarEl, {
      onChangeElevation: (filter) => {
        this.handleElevationFilterChange(filter);
      },
      onToggleOnlyPassword: (enabled) => {
        this.onlyWithPassword = enabled;
        this.config.onlyWithPassword = enabled;
        this.syncMapState();
        this.renderQuickFilterBar();
        this.renderSidebar();
        void this.patchConfig({ onlyWithPassword: enabled }, false);
        this.showStatusBanner(enabled ? t('toast.onlyPwdOn') : t('toast.onlyPwdOff'));
      },
      onResetFilters: () => {
        this.elevationFilter = 'all';
        this.onlyWithPassword = false;
        this.config.elevationFilter = 'all';
        this.config.onlyWithPassword = false;
        this.syncMapState();
        this.renderQuickFilterBar();
        this.renderSidebar();
        if (this.modalVisible) this.renderModal();
        void this.patchConfig({ elevationFilter: 'all', onlyWithPassword: false }, false);
        this.showStatusBanner(t('toast.quickFilterReset'));
      },
      onToggleCollapsed: (collapsed) => {
        this.config.quickFilterCollapsed = collapsed;
        this.renderQuickFilterBar();
        void this.patchConfig({ quickFilterCollapsed: collapsed }, false);
      },
    });

    this.mapCanvas = new MapCanvas(root.querySelector('#mapCanvas')!, {
      onSelectMarker: (marker, siblings) => {
        this.selectedMarker = marker;
        this.selectedSiblings = siblings;
        if (marker && window.innerWidth <= 960 && !this.sidebarCollapsed) {
          this.setSidebarCollapsed(true);
        }
        this.renderDetail();
      },
      onQuickToggleCollected: (marker) => {
        void this.toggleSingleMarkerCollected(marker, true);
      },
      onQuickToggleDeferred: (marker) => {
        void this.toggleSingleMarkerDeferred(marker);
      },
      onViewChange: (view) => {
        this.activeView = view;
        if (this.boxSelectedIds.length > 0) {
          this.boxSelectedIds = [];
          this.renderBoxSelectBar();
        }
        this.renderFloorBar();
        this.renderQuickFilterBar();
        this.renderToolbar();
      },
      onBoxSelectMarkers: (ids) => {
        this.boxSelectedIds = ids;
        this.renderBoxSelectBar();
        if (ids.length === 0) {
          this.showStatusBanner(t('toast.boxEmpty'));
        }
      },
      onFollowLockChange: (locked, hasPose) => {
        if (this.followLocked === locked && this.hasPlayerPose === hasPose) {
          return;
        }
        this.followLocked = locked;
        this.hasPlayerPose = hasPose;
        this.updateRecenterFab();
        this.renderToolbar();
      },
      onOpenSewerEntryLightbox: (imgUrl) => {
        this.openLightbox(imgUrl);
      },
    });

    this.toolbar = new TopToolbar(root.querySelector('#topToolbar')!, {
      onToggleSidebar: () => {
        const nextCollapsed = !this.sidebarCollapsed;
        this.setSidebarCollapsed(nextCollapsed);
        if (!nextCollapsed && window.innerWidth <= 960 && this.selectedMarker) {
          this.clearSelectedMarkerFast();
        }
      },
      onSelectView: (view) => {
        this.mapCanvas.setView(view, true, true);
      },
      onJumpDistrict: (name) => {
        this.mapCanvas.flyToDistrict(name);
      },
      onSearchChange: (q) => {
        this.searchQuery = q;
        this.recomputeSearchMatches();
        this.syncMapState();
        this.renderToolbar();
      },
      onPickSearchMarker: (marker) => {
        const idx = this.searchMatches.findIndex((m) => m.id === marker.id);
        this.activeSearchIndex = idx;
        this.mapCanvas.flyToMarker(marker);
        this.renderToolbar();
        const loc = getResolvedLocale();
        const region = localizeDistrict(marker.resolvedRegion, loc);
        const mName = stripTrailingRegionSuffix(
          localizeMarkerName(marker.name, marker.itemId, marker.resolvedRegion, loc, marker.title),
          region,
        );
        this.showStatusBanner(t('toast.locatedMarker', { label: mName, region }));
      },
      onInstallUpdate: () => {
        void this.installStagedAppUpdate();
      },
      onInstallPackUpdate: () => {
        void this.installStagedPackUpdate();
      },
      onOpenProjectGithub: () => {
        this.openProjectGithub(false);
      },
      onFindNearest: () => {
        void this.findNearestCollectible();
      },
      onToggleFollowPlayer: () => {
        if (!this.config.liveTrackPlayer) {
          void this.patchConfig({ liveTrackPlayer: true, followPlayerCenter: true });
          this.mapCanvas.setFollowLocked(true);
          if (this.hasPlayerPose) {
            this.mapCanvas.centerOnPlayerNow(true, !this.selftestMode);
          }
          this.showStatusBanner(t('toast.followEnabled'));
          return;
        }
        if (this.hasPlayerPose) {
          if (!this.followLocked) {
            this.mapCanvas.centerOnPlayerNow(true, !this.selftestMode);
            this.showStatusBanner(t('toast.recentered'));
          } else {
            this.mapCanvas.setFollowLocked(false);
            this.showStatusBanner(t('toast.followPaused'));
          }
        } else {
          this.mapCanvas.clearSyncViewportLock();
          const next = !this.followLocked;
          this.mapCanvas.setFollowLocked(next);
          this.showStatusBanner(next ? t('toast.followWaiting') : t('toast.followAutoPaused'));
        }
      },
      onSyncNow: () => {
        void this.triggerSyncNow();
      },
      onToggleHideCollected: () => {
        void this.patchConfig({ hideCollected: !this.config.hideCollected });
      },
      onToggleThemeMode: () => {
        const nextMode: ThemeMode = this.config.themeMode === 'dark' ? 'light' : 'dark';
        this.applyTheme(nextMode, this.config.accentPreset);
        void this.patchConfig({ themeMode: nextMode });
      },
      onOpenFeatureGuide: () => {
        this.openFeatureGuide(true);
      },
      onOpenSettings: () => {
        this.toolbar.dismissOpenPopovers();
        this.modalVisible = true;
        this.modalError = null;
        this.renderToolbar();
        this.renderModal();
        void this.refreshDiagnosticSummary();
      },
      onCollapseToPill: () => {
        void invoke<boolean>('set_mini_pill_mode', { collapsed: true, syncOnExpand: false });
      },
      onToggleMaximize: () => {
        void invoke<boolean>('animate_toggle_maximize').then((isMax) => {
          this.isMaximized = isMax;
          this.appShell.classList.toggle('is-maximized', isMax);
          this.renderToolbar();
        });
      },
      onMinimizeWindow: () => {
        void invoke('animate_minimize');
      },
    });

    this.sidebar = new SidebarFilter(this.sidebarEl, {
      onToggleItem: (itemId) => {
        if (this.hiddenItemSet.has(itemId)) {
          this.hiddenItemSet.delete(itemId);
        } else {
          this.hiddenItemSet.add(itemId);
        }
        void this.patchConfig({ hiddenItemIds: Array.from(this.hiddenItemSet) });
      },
      onToggleGroup: (itemIds, showAll) => {
        for (const id of itemIds) {
          if (showAll) this.hiddenItemSet.delete(id);
          else this.hiddenItemSet.add(id);
        }
        void this.patchConfig({ hiddenItemIds: Array.from(this.hiddenItemSet) });
      },
      onApplyPreset: (preset) => {
        this.applyFilterPreset(preset);
      },
      onSaveCustomPreset: (name) => {
        this.saveCustomFilterPreset(name);
      },
      onApplyCustomPreset: (presetId) => {
        this.applyCustomFilterPreset(presetId);
      },
      onDeleteCustomPreset: (presetId) => {
        this.deleteCustomFilterPreset(presetId);
      },
      onJumpDistrict: (name) => {
        this.mapCanvas.flyToDistrict(name);
      },
      onBatchMarkDistrict: (districtName, ids) => {
        const locName = localizeDistrict(districtName, getResolvedLocale());
        void this.batchMarkCollected(
          ids,
          t('toast.districtMarked', { name: locName, count: ids.length }),
          'batch_region',
        );
      },
      onSelectDeferredMarker: (marker) => {
        this.mapCanvas.flyToMarker(marker);
        const loc = getResolvedLocale();
        const region = localizeDistrict(marker.resolvedRegion, loc);
        const label = stripTrailingRegionSuffix(
          localizeMarkerName(marker.name, marker.itemId, marker.resolvedRegion, loc, marker.title),
          region,
        );
        this.showStatusBanner(t('toast.locatedDeferred', { label, region }));
      },
      onClearDeferredMarker: (markerId) => {
        void this.setMarkerDeferred(markerId, false, '');
      },
    });

    this.collection = new CollectionPanel(
      this.sidebarEl,
      this.mapCanvas,
      msg => this.showStatusBanner(msg),
      info => {
        this.mobileShareInfo = info;
        this.renderPhoneShareBar();
      },
      route => {
        this.activeRoute = route;
        this.renderActiveNavBar();
      },
      () => this.config,
      async patch => {
        await this.patchConfig(patch);
      },
    );
    this.detailPopover = new DetailPopover(root.querySelector('#detailPopover')!, {
      onClose: () => {
        this.clearSelectedMarkerFast();
      },
      onSelectSibling: (marker) => {
        this.selectedMarker = marker;
        this.mapCanvas.setSelectedIdOnly(marker.id);
        this.renderDetail();
      },
      onToggleCollected: (marker) => {
        void this.toggleSingleMarkerCollected(marker, true);
      },
      onPinNavigation: (marker) => {
        void this.pinNavigationTarget(marker);
      },
      onClearNavigation: () => {
        void this.clearNavigationTarget();
      },
      onSetDeferred: (markerId, deferred, reason) => {
        void this.setMarkerDeferred(markerId, deferred, reason);
      },
      onSaveNote: (markerId, note) => {
        void this.saveCustomNote(markerId, note);
      },
      onSetElevation: (markerId, level) => {
        void this.saveMarkerElevation(markerId, level);
      },
      onOpenLightbox: (imgUrl) => {
        this.openLightbox(imgUrl);
      },
      onCopyFeedback: (msg) => {
        this.showStatusBanner(msg);
      },
    });

    this.setupModal = new DataSetupModal(root.querySelector('#setupModalHost')!, {
      onClose: () => {
        this.modalVisible = false;
        this.autoOpenedModalForMissingPack = false;
        this.renderModal();
        this.renderEmptyState();
        this.renderToolbar();
        if (this.pendingWhatsNewVersion && this.pack && !this.selftestMode) {
          this.scheduleAutoFeatureGuide();
        } else if (!this.startupOnboardingAttempted && this.pack && !this.selftestMode) {
          this.scheduleAutoFeatureGuide();
        }
        this.resumeDeferredStarNudge(1200);
      },
      onOpenFeatureGuide: () => {
        this.modalVisible = false;
        this.renderModal();
        this.openFeatureGuide(true);
      },
      onDownloadOnlinePack: async () => {
        await this.downloadOnlinePack();
      },
      onCheckPackUpdate: async () => {
        await this.checkPackUpdateManually();
      },
      onInstallPackUpdate: async () => {
        await this.installStagedPackUpdate();
      },
      onSelectLocalPackDir: async (dirPath) => {
        await this.loadLocalPackDir(dirPath);
      },
      onCheckAppUpdate: async () => {
        await this.checkAppUpdateManually();
      },
      onInstallAppUpdate: async () => {
        await this.installStagedAppUpdate();
      },
      onChangeThemeMode: (mode) => {
        this.applyTheme(mode, this.config.accentPreset);
        void this.patchConfig({ themeMode: mode });
      },
      onChangeAccentPreset: (preset) => {
        this.applyTheme(this.config.themeMode, preset);
        void this.patchConfig({ accentPreset: preset });
      },
      onChangeUiScale: (uiScale) => {
        const clamped = Math.round(Math.min(1.5, Math.max(0.5, uiScale)) * 100) / 100;
        document.documentElement.style.setProperty('--ui-scale', String(clamped));
        void this.patchConfig({ uiScale: clamped });
      },
      onChangeCaptureBackend: async (mode) => {
        await this.changeCaptureBackend(mode);
      },
      onOpenDiagnosticModal: () => {
        this.openDiagnosticModal();
      },
      onSaveHotkeys: async (
        hotkeyToggle,
        hotkeySync,
        hotkeyFindNearest,
        hotkeyQuickPeek,
        alwaysOnTop,
        hotkeyMinigameToggle,
        hotkeyMinigameStop,
      ) => {
        try {
          await this.patchConfig({
            hotkeyToggle,
            hotkeySync,
            hotkeyFindNearest,
            hotkeyQuickPeek,
            alwaysOnTop,
            ...(hotkeyMinigameToggle ? { hotkeyMinigameToggle } : {}),
            ...(hotkeyMinigameStop ? { hotkeyMinigameStop } : {}),
          });
          this.hotkeyWarning = null;
          this.showStatusBanner(
            t('toast.hotkeysUpdated', {
              keys: `${hotkeyToggle} / ${hotkeySync} / ${hotkeyFindNearest} / ${hotkeyQuickPeek}`,
            }),
          );
          this.renderModal();
        } catch (err) {
          this.renderModal();
          throw err;
        }
      },
      onChangeQuickPeekMode: (quickPeekMode: QuickPeekMode) => {
        void this.patchConfig({ quickPeekMode });
        this.showStatusBanner(
          quickPeekMode === 'hold' ? t('toast.quickPeekModeHold') : t('toast.quickPeekModeToggle'),
        );
      },
      onChangeLocale: (locale: LocalePreference) => {
        this.applyLocaleChange(locale, true);
      },
      onOpenProjectGithub: () => {
        this.openProjectGithub(false);
      },
      onToggleAlwaysOnTop: (alwaysOnTop) => {
        void this.patchConfig({ alwaysOnTop });
        this.showStatusBanner(alwaysOnTop ? t('toast.alwaysOnTopOn') : t('toast.alwaysOnTopOff'));
      },
      onChangeCollapseMode: (collapseMode) => {
        void this.patchConfig({ collapseMode });
        this.showStatusBanner(
          collapseMode === 'radar' ? t('toast.collapseRadar') : t('toast.collapsePill'),
        );
      },
      onToggleRadarRotate: (radarRotateWithHeading) => {
        void this.patchConfig({ radarRotateWithHeading });
        this.showStatusBanner(
          radarRotateWithHeading ? t('toast.radarRotateOn') : t('toast.radarRotateOff'),
        );
      },
      onChangeRadarOpacity: (radarOpacity) => {
        this.config.radarOpacity = radarOpacity;
        void this.patchConfig({ radarOpacity }, false);
      },
      onResetRadarGeometry: async () => {
        try {
          await invoke('radar_reset_geometry');
          this.config.radarBounds = null;
          this.showStatusBanner(t('toast.radarGeomReset'));
        } catch (err) {
          this.showStatusBanner(String(err));
        }
      },
      onToggleHudEnabled: (hudEnabled) => {
        void this.patchConfig({ hudEnabled });
        this.showStatusBanner(hudEnabled ? t('toast.hudOn') : t('toast.hudOff'));
      },
      onChangeHudRadiusFrac: (hudRadiusFrac) => {
        this.config.hudRadiusFrac = hudRadiusFrac;
        void this.patchConfig({ hudRadiusFrac }, false);
      },
      onChangeHudMaxItems: (maxItems) => {
        void this.patchConfig({ hudMaxItems: maxItems });
        this.showStatusBanner(t('toast.hudMaxItems', { n: maxItems }));
      },
      onToggleNavAutoNext: (navAutoNext) => {
        void this.patchConfig({ navAutoNext });
        this.showStatusBanner(
          navAutoNext ? t('toast.navAutoNextOn') : t('toast.navAutoNextOff'),
        );
      },
      onChangeHudDeferredMode: (hudDeferredMode) => {
        void this.patchConfig({ hudDeferredMode });
        this.showStatusBanner(
          hudDeferredMode === 'hide' ? t('toast.hudDeferredHide') : t('toast.hudDeferredDemote'),
        );
      },
      onToggleHudDualScreen: (enabled) => {
        void this.patchConfig({ hudAlwaysShowDualScreen: enabled });
        this.showStatusBanner(enabled ? t('toast.hudDualOn') : t('toast.hudDualOff'));
      },
      onToggleHudHotkeyEnabled: (enabled) => {
        void this.patchConfig({ hudHotkeyEnabled: enabled })
          .then(() => {
            this.setupModal.setHudInlineError(null);
            this.showStatusBanner(
              enabled
                ? t('toast.hudHotkeyOn', {
                    mod: this.config.hudHotkeyModifier,
                    max: this.config.hudMaxItems,
                  })
                : t('toast.hudHotkeyOff'),
            );
          })
          .catch((err) => {
            this.setupModal.setHudInlineError(String(err));
            this.showStatusBanner(String(err));
          });
      },
      onChangeHudHotkeyModifier: (modifier) => {
        void this.patchConfig({ hudHotkeyModifier: modifier })
          .then(() => {
            this.setupModal.setHudInlineError(null);
            this.showStatusBanner(t('toast.hudHotkeyMod', { mod: modifier }));
          })
          .catch((err) => {
            this.setupModal.setHudInlineError(String(err));
            this.showStatusBanner(String(err));
          });
      },
      onResetHudGeometry: async () => {
        try {
          await invoke('hud_reset_geometry');
          this.config.hudBounds = null;
          this.showStatusBanner(t('toast.hudGeomReset'));
        } catch (err) {
          this.showStatusBanner(String(err));
        }
      },
      onToggleShowElevationBadges: (showElevationBadges) => {
        void this.patchConfig({ showElevationBadges });
        this.showStatusBanner(
          showElevationBadges ? t('toast.elevBadgesOn') : t('toast.elevBadgesOff'),
        );
      },
      onChangeElevationFilter: (filter) => {
        this.handleElevationFilterChange(filter);
      },
      onToggleLiveTrack: (liveTrackPlayer) => {
        void this.patchConfig({ liveTrackPlayer });
        this.showStatusBanner(liveTrackPlayer ? t('toast.liveTrackOn') : t('toast.liveTrackOff'));
      },
      onToggleShowTrail: (showPlayerTrail) => {
        void this.patchConfig({ showPlayerTrail });
        this.mapCanvas.setTrailDisplayOptions(showPlayerTrail, this.config.trailWindowMinutes);
      },
      onChangeTrailWindow: (trailWindowMinutes) => {
        void this.patchConfig({ trailWindowMinutes });
        this.mapCanvas.setTrailDisplayOptions(this.config.showPlayerTrail, trailWindowMinutes);
        this.showStatusBanner(t('toast.trailWindow', { m: trailWindowMinutes }));
      },
      onToggleAutoSync: (autoSyncViewport) => {
        void this.patchConfig({ autoSyncViewport });
        this.showStatusBanner(autoSyncViewport ? t('toast.autoSyncOn') : t('toast.autoSyncOff'));
      },
      onChangeWindowOpacity: (windowOpacity) => {
        this.config.windowOpacity = windowOpacity;
        document.documentElement.style.setProperty('--app-opacity', String(windowOpacity));
        void this.patchConfig({ windowOpacity }, false);
      },
      onClearTrail: () => {
        void this.clearPlayerTrail();
      },
      onHideToTray: () => {
        this.modalVisible = false;
        this.renderModal();
        void invoke('hide_to_tray');
      },
      onExportProgressToFile: async (filePath) => {
        try {
          await invoke('export_progress_to_file', { path: filePath });
          this.modalError = null;
          this.showStatusBanner(t('toast.exported'));
        } catch (err) {
          this.modalError = String(err);
          this.renderModal();
        }
      },
      onImportProgressFromFile: async (filePath) => {
        try {
          const res = await invoke<ImportSummary>('import_progress_from_file', { path: filePath });
          this.suppressSessionMarkTracking = true;
          let changed = false;
          try {
            changed = this.applyProgress(res.summary);
          } finally {
            this.suppressSessionMarkTracking = false;
          }
          this.modalError = null;
          this.showStatusBanner(t('toast.imported', { collected: res.importedCollected }));
          if (changed) this.renderAll();
        } catch (err) {
          this.modalError = String(err);
          this.renderModal();
        }
      },
      onRestoreBackup: async (index) => {
        try {
          const summary = await invoke<ProgressSummary>('restore_backup_snapshot', { index });
          this.suppressSessionMarkTracking = true;
          let changed = false;
          try {
            changed = this.applyProgress(summary);
          } finally {
            this.suppressSessionMarkTracking = false;
          }
          this.modalError = null;
          this.showStatusBanner(t('toast.restored'));
          if (changed) this.renderAll();
        } catch (err) {
          this.modalError = String(err);
          this.renderModal();
        }
      },
      onResetProgress: async () => {
        try {
          const summary = await invoke<ProgressSummary>('reset_all_progress');
          this.suppressSessionMarkTracking = true;
          let changed = false;
          try {
            changed = this.applyProgress(summary);
          } finally {
            this.suppressSessionMarkTracking = false;
          }
          this.sessionMarkedIds.clear();
          this.starNudgeDeferred = false;
          this.hideStarNudgeToast();
          this.boxSelectedIds = [];
          this.renderBoxSelectBar();
          this.modalError = null;
          this.showStatusBanner(t('toast.resetDone'));
          if (changed) this.renderAll();
        } catch (err) {
          this.modalError = String(err);
          this.renderModal();
        }
      },
    });

    this.diagnosticModalHostEl = root.querySelector('#diagnosticModalHost')!;

    this.whatsNewModal = new WhatsNewModal(root.querySelector('#whatsNewModalHost')!, {
      onConfirm: (confirmedVersion) => {
        this.pendingWhatsNewVersion = null;
        if (!this.selftestMode) {
          const olderIds = getGuideStepIdsBeforeVersion(confirmedVersion);
          for (const id of this.config.seenGuideIds ?? []) {
            this.localSeenGuideIds.add(id);
          }
          for (const id of olderIds) {
            this.localSeenGuideIds.add(id);
          }
          const mergedSeen = Array.from(this.localSeenGuideIds);
          this.config.lastSeenAppVersion = confirmedVersion;
          this.config.seenGuideIds = mergedSeen;
          void this.patchConfig(
            {
              lastSeenAppVersion: confirmedVersion,
              seenGuideIds: mergedSeen,
            },
            false,
          );

          const upgradeSteps = getGuideStepsAddedInVersion(confirmedVersion, mergedSeen);
          if (upgradeSteps.length > 0 && this.pack && !this.miniPillMode) {
            this.startupOnboardingAttempted = true;
            this.clearGuideChainTimer();
            this.guideChainTimer = window.setTimeout(() => {
              this.guideChainTimer = null;
              if (
                this.selftestMode ||
                !this.pack ||
                this.modalVisible ||
                this.miniPillMode ||
                this.diagnosticModal?.isVisible() ||
                this.whatsNewModal.isVisible() ||
                this.featureGuide.isVisible()
              ) {
                return;
              }
              this.openFeatureGuide(false, upgradeSteps, false);
            }, 190);
          } else {
            this.renderToolbar();
            this.resumeDeferredStarNudge(1200);
          }
        } else {
          this.renderToolbar();
        }
      },
    });

    this.featureGuide = new FeatureGuide(root.querySelector('#featureGuideHost')!, {
      getConfig: () => this.config,
      resolveMapMarkerTarget: (opts): SpotlightTargetRect | null => {
        const stageRect = this.mapStageEl.getBoundingClientRect();
        let avoidLeftPx = 0;
        if (!this.sidebarCollapsed) {
          const sbRect = this.sidebarEl.getBoundingClientRect();
          avoidLeftPx = Math.max(0, sbRect.right - stageRect.left);
        }
        const picked = this.mapCanvas.ensureGuideMarkerSpotlight({
          stepId: opts.stepId,
          preferElevationBadge: opts.preferElevationBadge,
          avoidLeftPx,
          excludeMarkerIds: opts.excludeMarkerIds,
        });
        if (!picked) return null;
        return {
          x: picked.x,
          y: picked.y,
          width: picked.width,
          height: picked.height,
          borderRadius: picked.borderRadius,
          shape: 'circle',
          markerId: picked.markerId,
        };
      },
      onBeforeStep: (step: FeatureGuideStep) => {
        if (!step.mapMarkerTarget) {
          this.mapCanvas.clearGuideMarkerShowcase();
        }
        if (this.activeGuideKind === 'calibration_entry') {
          if (step.id === 'v130_calib_entry_settings') {
            if (this.modalVisible) {
              this.modalVisible = false;
              this.renderModal();
            }
          } else if (step.id === 'v130_calib_entry_tab') {
            if (!this.modalVisible) {
              this.setupModal.setActiveTab('overlay');
              this.modalVisible = true;
              this.modalError = null;
              this.renderModal();
              void this.refreshDiagnosticSummary();
            }
          } else if (step.id === 'v130_calib_entry_open') {
            this.setupModal.setActiveTab('tracking');
            this.modalVisible = true;
            this.modalError = null;
            this.renderModal();
            void this.refreshDiagnosticSummary();
          }
          return;
        }
        if (step.collectionGuideMode) {
          if (this.guideRestoreState === null) {
            this.guideRestoreState = {
              sidebarCollapsed: this.sidebarCollapsed,
              sidebarTab: this.sidebar.getActiveTab(),
            };
          }
          if (this.sidebarCollapsed) {
            this.setSidebarCollapsed(false);
          }
          this.collection.setGuideDemoMode(step.collectionGuideMode);
          return;
        }
        this.collection.setGuideDemoMode(null);
        if (!step.requireSidebarLegend && !step.requireSidebarOpen) return;
        if (this.guideRestoreState === null) {
          this.guideRestoreState = {
            sidebarCollapsed: this.sidebarCollapsed,
            sidebarTab: this.sidebar.getActiveTab(),
          };
        }
        if (this.sidebarCollapsed) {
          this.setSidebarCollapsed(false);
        }
        if (step.requireSidebarLegend && this.sidebar.getActiveTab() !== 'legend') {
          this.sidebar.setActiveTab('legend');
        }
      },
      onFinish: (presentedIds, reason) => {
        const finishedKind = this.activeGuideKind;
        const wasAutoFeature = this.featureGuideTriggeredAuto;
        this.activeGuideKind = null;
        this.featureGuideTriggeredAuto = false;

        this.mapCanvas.clearGuideMarkerShowcase();
        this.collection.setGuideDemoMode(null);
        if (this.guideRestoreState) {
          const prev = this.guideRestoreState;
          this.guideRestoreState = null;
          if (this.sidebar.getActiveTab() !== prev.sidebarTab) {
            this.sidebar.setActiveTab(prev.sidebarTab);
          }
          if (this.sidebarCollapsed !== prev.sidebarCollapsed) {
            this.setSidebarCollapsed(prev.sidebarCollapsed);
          }
        }

        if (finishedKind === 'calibration_entry') {
          if (this.modalVisible) {
            this.modalVisible = false;
            this.renderModal();
          }
          if (!this.selftestMode) {
            if (reason === 'skip') {
              this.dismissAllOnboardingGuides();
            } else {
              this.persistSeenGuideIds(presentedIds);
              if (!this.config.onboardingCalibrationDismissed) {
                this.config.onboardingCalibrationDismissed = true;
                void this.patchConfig({ onboardingCalibrationDismissed: true }, false);
              }
            }
            this.showStatusBanner(t('toast.calibEntryDone'));
          }
          this.renderToolbar();
          return;
        }

        if (finishedKind === 'calibration') {
          if (!this.selftestMode) {
            if (reason === 'skip') {
              this.dismissAllOnboardingGuides();
            } else {
              this.persistSeenGuideIds(presentedIds);
            }
          }
          this.renderToolbar();
          return;
        }

        if (!this.selftestMode) {
          if (reason === 'skip') {
            this.dismissAllOnboardingGuides();
            this.showStatusBanner(t('toast.guideSkipped'));
            this.renderToolbar();
            return;
          }
          this.persistSeenGuideIds(presentedIds);
          const shouldChainCalibration =
            wasAutoFeature &&
            !this.config.minimapCalibrationCompleted &&
            !this.hasDismissedCalibrationOnboarding() &&
            Boolean(this.pack) &&
            !this.miniPillMode;
          if (shouldChainCalibration) {
            this.clearGuideChainTimer();
            this.guideChainTimer = window.setTimeout(() => {
              this.guideChainTimer = null;
              if (
                this.selftestMode ||
                !this.pack ||
                this.modalVisible ||
                this.miniPillMode ||
                this.config.minimapCalibrationCompleted ||
                this.hasDismissedCalibrationOnboarding() ||
                this.diagnosticModal?.isVisible() ||
                this.featureGuide.isVisible()
              ) {
                return;
              }
              this.openMandatoryCalibrationModal();
            }, 190);
          } else {
            this.showStatusBanner(t('toast.guideCompleted'));
            this.renderToolbar();
            this.resumeDeferredStarNudge(1200);
          }
        } else {
          this.renderToolbar();
        }
      },
    });

    await this.bindBackendEvents();
    const boot = await this.bootstrap();
    await this.refreshMaximizedState();
    if (boot.selftestMode) {
      await this.runAutomatedSelfTest();
    }
  }

  private setSidebarCollapsed(collapsed: boolean): void {
    this.sidebarCollapsed = collapsed;
    if (!collapsed && this.sidebarDirty) {
      this.sidebarDirty = false;
      this.renderSidebar();
    }
    this.sidebarEl.classList.toggle('collapsed', collapsed);
    this.appShell.classList.toggle('sidebar-collapsed', collapsed);
    this.renderToolbar();
    requestAnimationFrame(() => this.updateTopHudCollisionOffset());
  }

  private clearSelectedMarkerFast(): void {
    const prev = this.selectedMarker;
    this.selectedMarker = null;
    this.selectedSiblings = [];
    if (prev && this.config.hideCollected && this.collectedSet.has(prev.id)) {
      this.syncMapState();
    } else {
      this.mapCanvas.setSelectedIdOnly(null);
    }
    this.renderDetail();
  }

  private applyTheme(mode: ThemeMode, preset: AccentPreset): void {
    document.documentElement.dataset.theme = mode;
    document.documentElement.dataset.accent = preset;
  }

  private applyTrackingAvailability(next: TrackingAvailabilityPayload): void {
    this.trackingAvailability = next;
    const isUnavailable = next.status === 'unavailable';
    this.mapCanvas.setPoseUnavailable(isUnavailable);

    const showToast = isUnavailable && next.episodeId !== this.dismissedUnavailableEpisode;
    this.mapStageEl.classList.toggle('is-pose-unavailable', showToast);

    if (this.poseToastCloseTimer !== null) {
      window.clearTimeout(this.poseToastCloseTimer);
      this.poseToastCloseTimer = null;
    }

    if (showToast) {
      const wasHidden =
        this.poseUnavailableToastEl.hidden ||
        this.poseUnavailableToastEl.classList.contains('is-closing');
      this.poseUnavailableToastEl.classList.remove('is-closing');
      this.poseUnavailableToastEl.hidden = false;
      if (wasHidden || !this.poseUnavailableToastEl.firstElementChild) {
        this.renderPoseUnavailableToastContent();
      }
      if (wasHidden) {
        this.poseUnavailableToastEl.classList.remove('is-open');
        void this.poseUnavailableToastEl.offsetWidth;
        this.poseUnavailableToastEl.classList.add('is-open');
      }
      this.updateTopHudCollisionOffset();
      return;
    }

    if (this.poseUnavailableToastEl.hidden) return;
    if (this.selftestMode) {
      this.poseUnavailableToastEl.classList.remove('is-open', 'is-closing');
      this.poseUnavailableToastEl.hidden = true;
      return;
    }
    this.poseUnavailableToastEl.classList.remove('is-open');
    this.poseUnavailableToastEl.classList.add('is-closing');
    this.poseToastCloseTimer = window.setTimeout(() => {
      this.poseUnavailableToastEl.classList.remove('is-closing');
      this.poseUnavailableToastEl.hidden = true;
      this.poseToastCloseTimer = null;
    }, 160);
  }

  private handleExpandPrepare(ev: ExpandPreparePayload): void {
    this.miniPillMode = false;
    this.mapCanvas.setPaused(false);
    if (this.isMaximized !== ev.isMaximized) {
      this.isMaximized = ev.isMaximized;
      this.appShell.classList.toggle('is-maximized', ev.isMaximized);
    }
    this.renderToolbar();
    this.applyTrackingAvailability(ev.trackingAvailability);
    this.mapCanvas.updatePlayerPose(ev.playerPose, ev.centerOnPlayer);
    this.collection.onPlayerPose();
    this.mapCanvas.invalidateSize();
    this.mapCanvas.renderMarkersAndTrackSync();

    // Wait 2 rAFs so WebView2's GPU compositor commits the freshly centered & painted frame
    // BEFORE Rust raises LWA_ALPHA from 0 -> targetOpacity (zero flash / zero jump).
    requestAnimationFrame(() => {
      requestAnimationFrame(() => {
        void invoke('confirm_expand_frame_ready', { seq: ev.seq });
      });
    });
  }

  private bindFramelessResizeHandles(): void {
    this.appShell.querySelectorAll<HTMLElement>('[data-resize]').forEach((handle) => {
      handle.addEventListener('mousedown', (e) => {
        if (e.button !== 0 || this.isMaximized) return;
        const dir = handle.dataset.resize as ResizeDirection | undefined;
        if (dir) {
          void getCurrentWindow().startResizeDragging(dir);
        }
      });
    });
  }

  private async refreshMaximizedState(): Promise<void> {
    try {
      const next = await getCurrentWindow().isMaximized();
      if (next !== this.isMaximized) {
        this.isMaximized = next;
        this.appShell.classList.toggle('is-maximized', next);
        this.renderToolbar();
      }
    } catch {
      // ignore
    }
  }

  private openLightbox(imgUrl: string): void {
    if (this.lightboxCloseTimer !== null) {
      window.clearTimeout(this.lightboxCloseTimer);
      this.lightboxCloseTimer = null;
    }
    this.lightboxEl.innerHTML = `<img src="${imgUrl}" alt="${escapeHtml(t('toast.lightboxAlt'))}" />`;
    this.lightboxEl.classList.remove('is-closing');
    this.lightboxEl.hidden = false;
    this.lightboxEl.classList.remove('is-open');
    void this.lightboxEl.offsetWidth;
    this.lightboxEl.classList.add('is-open');
  }

  private closeLightbox(): void {
    if (this.lightboxEl.hidden) return;
    if (this.lightboxCloseTimer !== null) {
      window.clearTimeout(this.lightboxCloseTimer);
      this.lightboxCloseTimer = null;
    }
    if (this.selftestMode) {
      this.lightboxEl.classList.remove('is-open', 'is-closing');
      this.lightboxEl.hidden = true;
      this.lightboxEl.innerHTML = '';
      return;
    }
    this.lightboxEl.classList.remove('is-open');
    this.lightboxEl.classList.add('is-closing');
    this.lightboxCloseTimer = window.setTimeout(() => {
      this.lightboxEl.classList.remove('is-closing');
      this.lightboxEl.hidden = true;
      this.lightboxEl.innerHTML = '';
      this.lightboxCloseTimer = null;
      this.resumeDeferredStarNudge(1000);
    }, 170);
  }

  private applyWindowAnimState(ev: WindowAnimEvent): void {
    const animClasses = [
      'win-anim-maximizing',
      'win-anim-unmaximizing',
      'win-anim-minimizing',
      'win-anim-restoring',
      'win-anim-to-pill',
      'win-anim-from-pill',
      'win-anim-hiding',
    ];
    this.appShell.classList.remove(...animClasses);

    if (ev.kind === 'idle' || ev.kind === 'minimized') {
      const prevKind = this.lastWindowAnimKind;
      this.lastWindowAnimKind = ev.kind;
      this.windowAnimActive = false;
      const maxChanged = this.isMaximized !== ev.isMaximized;
      if (maxChanged) {
        this.isMaximized = ev.isMaximized;
        this.appShell.classList.toggle('is-maximized', ev.isMaximized);
        this.renderToolbar();
      }
      if (ev.kind === 'minimized' || prevKind === 'hiding' || prevKind === 'to-pill') {
        this.mapCanvas.setPaused(true);
      } else if (!this.miniPillMode) {
        this.mapCanvas.setPaused(false);
        if (maxChanged || prevKind === 'maximizing' || prevKind === 'unmaximizing') {
          requestAnimationFrame(() => {
            if (!this.miniPillMode) this.mapCanvas.invalidateSize();
          });
        }
      }
      return;
    }

    this.lastWindowAnimKind = ev.kind;
    if (ev.kind === 'restoring' || ev.kind === 'from-pill') {
      this.miniPillMode = false;
      this.mapCanvas.setPaused(false);
    }
    this.windowAnimActive = true;
    if (this.isMaximized !== ev.isMaximized) {
      this.isMaximized = ev.isMaximized;
      this.appShell.classList.toggle('is-maximized', ev.isMaximized);
      this.renderToolbar();
    }

    // Only trigger CSS keyframe settle on maximize/unmaximize; opacity fades run purely via Win32 LWA_ALPHA
    if (ev.kind === 'maximizing' || ev.kind === 'unmaximizing') {
      void this.appShell.offsetWidth;
      this.appShell.classList.add(`win-anim-${ev.kind}`);
    }
  }

  private updateRecenterFab(): void {
    const show = this.hasPlayerPose && !this.followLocked;
    this.appShell.classList.toggle('has-recenter-fab', show);
    if (this.fabCloseTimer !== null) {
      window.clearTimeout(this.fabCloseTimer);
      this.fabCloseTimer = null;
    }
    if (this.fabEnterTimer !== null) {
      window.clearTimeout(this.fabEnterTimer);
      this.fabEnterTimer = null;
    }
    if (show) {
      const wasHidden = this.recenterFabEl.hidden || this.recenterFabEl.classList.contains('is-closing');
      this.recenterFabEl.classList.remove('is-closing');
      this.recenterFabEl.hidden = false;
      if (wasHidden) {
        this.recenterFabEl.classList.remove('is-open');
        void this.recenterFabEl.offsetWidth;
        this.recenterFabEl.classList.add('is-open');
        const clearEnter = () => {
          this.recenterFabEl.classList.remove('is-open');
          if (this.fabEnterTimer !== null) {
            window.clearTimeout(this.fabEnterTimer);
            this.fabEnterTimer = null;
          }
        };
        this.recenterFabEl.addEventListener('animationend', clearEnter, { once: true });
        this.fabEnterTimer = window.setTimeout(clearEnter, 340);
      }
      return;
    }
    if (this.recenterFabEl.hidden) return;
    if (this.selftestMode) {
      this.recenterFabEl.classList.remove('is-open', 'is-closing');
      this.recenterFabEl.hidden = true;
      return;
    }
    this.recenterFabEl.classList.remove('is-open');
    this.recenterFabEl.classList.add('is-closing');
    this.fabCloseTimer = window.setTimeout(() => {
      this.recenterFabEl.classList.remove('is-closing');
      this.recenterFabEl.hidden = true;
      this.fabCloseTimer = null;
    }, 160);
  }

  private rebuildSearchIndex(): void {
    this.markerById.clear();
    this.itemLabelById.clear();
    this.passwordMarkers = [];
    if (this.pack) {
      for (const m of this.pack.markers) {
        this.markerById.set(m.id, m);
        if (m.passwords.length > 0) {
          this.passwordMarkers.push(m);
        }
      }
      for (const c of this.pack.categories) {
        for (const it of c.items) {
          this.itemLabelById.set(it.id, it.name);
        }
      }
      this.searchIndex = buildMarkerSearchIndex(this.pack.markers);
    } else {
      this.searchIndex = [];
    }
  }

  private recomputeSearchMatches(): void {
    const q = this.searchQuery.trim();
    if (!q || !this.pack) {
      this.searchMatches = [];
      this.searchMatchIdSet = new Set();
      this.activeSearchIndex = -1;
      return;
    }
    if (this.searchIndex.length !== this.pack.markers.length) {
      this.rebuildSearchIndex();
    }
    const res = queryMarkerSearchIndex(
      this.searchIndex,
      q,
      this.collectedSet,
      this.progress.notes,
      (m) => resolveMarkerElevation(m, this.progress.elevationOverrides),
    );
    this.searchMatches = res.matches;
    this.searchMatchIdSet = res.matchIdSet;
    this.activeSearchIndex = res.matches.length > 0 ? 0 : -1;
  }

  private async bindBackendEvents(): Promise<void> {
    await listen<DownloadProgress>('pack-download-progress', (ev) => {
      this.downloadProgress = ev.payload;
      if (!this.setupModal.updatePackProgressInPlace(ev.payload)) {
        if (this.modalVisible) {
          this.renderModal();
        }
      }
      if (!this.pack && !this.modalVisible) {
        if (!this.updateEmptyStateProgressInPlace(ev.payload)) {
          this.renderEmptyState();
        }
      }
    });

    await listen<PackUpdateStatusPayload>('pack-update-status', (ev) => {
      const prevState = this.packUpdateStatus.state;
      this.packUpdateStatus = ev.payload;
      if (ev.payload.state !== 'downloading') {
        this.downloadProgress = null;
      }
      if (
        ev.payload.state === 'downloading' &&
        prevState === 'downloading'
      ) {
        const fakeProg: DownloadProgress = {
          current: ev.payload.progressPct,
          total: 100,
          file: ev.payload.file ?? '',
          stage: ev.payload.stage ?? t('settings.packChecking'),
        };
        const modalUpdated = this.modalVisible && this.setupModal.updatePackProgressInPlace(fakeProg);
        const emptyUpdated = !this.pack && !this.modalVisible && this.updateEmptyStateProgressInPlace(fakeProg);
        if (modalUpdated || emptyUpdated) {
          return;
        }
      }
      this.renderToolbar();
      if (this.modalVisible) {
        this.renderModal();
      }
      if (!this.pack) {
        this.renderEmptyState();
      }
    });

    await listen<PackUpdatedPayload>('pack-updated', (ev) => {
      this.applyAutoUpdatedPack(ev.payload);
    });

    await listen<UpdateStatusPayload>('app-update-status', (ev) => {
      const prevState = this.updateStatus.state;
      this.updateStatus = ev.payload;
      if (
        ev.payload.state === 'downloading' &&
        prevState === 'downloading' &&
        this.setupModal.updateAppDownloadInPlace(ev.payload)
      ) {
        return;
      }
      this.renderToolbar();
      if (this.modalVisible) {
        this.renderModal();
      }
    });

    await listen<ThemeChangedPayload>('theme-changed', (ev) => {
      const unchanged =
        this.config.themeMode === ev.payload.themeMode &&
        this.config.accentPreset === ev.payload.accentPreset;
      this.config.themeMode = ev.payload.themeMode;
      this.config.accentPreset = ev.payload.accentPreset;
      this.applyTheme(ev.payload.themeMode, ev.payload.accentPreset);
      if (unchanged) return;
      this.renderToolbar();
      if (this.modalVisible) {
        this.renderModal();
      }
    });

    await listen<string>('locale-changed', (ev) => {
      this.applyLocaleChange(ev.payload, false);
    });

    // Tauri's default listener accepts every target, including updates sent only to the radar.
    await listen<TrackingAvailabilityPayload>('tracking-availability-changed', (ev) => {
      this.applyTrackingAvailability(ev.payload);
    }, { target: 'main' });

    await listen<ExpandPreparePayload>('expand-prepare', (ev) => {
      this.handleExpandPrepare(ev.payload);
    });

    await listen<boolean>('vision-index-ready', () => {
      this.visionReady = true;
      this.stopVisionPoll();
      this.renderToolbar();
      this.showStatusBanner(t('toast.visionReady'));
    });

    await listen<string>('vision-index-error', (ev) => {
      this.stopVisionPoll();
      this.showStatusBanner(t('toast.visionError', { err: ev.payload }));
    });

    await listen<ViewportMatchResult>('viewport-synced', (ev) => {
      this.syncing = false;
      this.renderToolbar();
      const res = ev.payload;
      if (res.matched) {
        this.mapCanvas.applyViewportSync(res);
      }
      this.showStatusBanner(res.message);
    });

    await listen<PlayerPosePayload>('player-pose-updated', (ev) => {
      if (ev.payload.teleported) this.collection.teleport();
      this.mapCanvas.updatePlayerPose(ev.payload, false);
      this.collection.onPlayerPose();
    }, { target: 'main' });

    await listen<PlayerPosePayload>('center-on-player', (ev) => {
      const pose = ev.payload;
      if (pose.matched && pose.latLng) {
        this.mapCanvas.updatePlayerPose(pose, true);
        this.collection.onPlayerPose();
        if (pose.targetKind === 'indoor' && pose.sceneId) {
          const loc = getResolvedLocale();
          const sc = this.pack?.indoor.scenes.find((s) => s.id === pose.sceneId);
          const fl = sc?.floors.find((f) => f.id === pose.floorId);
          const scName = sc ? localizeSewerScene(sc.id, sc.name, loc) : t('toolbar.undergroundAreaGroup');
          const flName = fl ? localizeFloor(fl.label, loc) : '';
          const locStr = flName ? `${scName} · ${flName}` : scName;
          this.showStatusBanner(t('toast.centeredAt', { loc: locStr }));
        } else {
          this.showStatusBanner(t('toast.centeredPlayer'));
        }
      }
    });

    await listen<boolean>('pill-mode-changed', (ev) => {
      this.miniPillMode = ev.payload;
      this.mapCanvas.setPaused(this.miniPillMode);
      if (!this.miniPillMode) {
        this.renderToolbar();
        requestAnimationFrame(() => {
          this.mapCanvas.invalidateSize();
          if (this.featureGuide?.isVisible()) {
            this.featureGuide.reposition();
          }
        });
        this.maybeScheduleStarMilestoneNudge(1400);
      }
    });

    await listen<WindowAnimEvent>('window-anim-state', (ev) => {
      this.applyWindowAnimState(ev.payload);
    });

    await listen<ProgressSummary>('progress-synced', (ev) => {
      if (!this.applyProgress(ev.payload)) {
        return;
      }
      if (!this.miniPillMode) {
        this.maybeScheduleStarMilestoneNudge(5600);
      }
      this.syncMapState();
      this.renderSidebar();
      this.renderQuickFilterBar();
      this.renderDetail();
      this.renderToolbar();
      if (this.modalVisible) {
        this.renderModal();
      }
    });

    await listen<string>('focus-marker-by-id', (ev) => {
      const markerId = ev.payload;
      const marker = this.markerById.get(markerId);
      if (!marker) return;
      this.mapCanvas.flyToMarker(marker);
      const loc = getResolvedLocale();
      const region = localizeDistrict(marker.resolvedRegion, loc);
      const label = stripTrailingRegionSuffix(
        localizeMarkerName(marker.name, marker.itemId, marker.resolvedRegion, loc, marker.title),
        region,
      );
      this.showStatusBanner(t('toast.locatedFromHud', { label, region }));
    });

    await listen<string | null>('hud-hotkey-warning-changed', (ev) => {
      const prev = this.hudHotkeyWarning;
      this.hudHotkeyWarning = ev.payload ?? null;
      if (this.modalVisible) {
        this.renderModal();
      }
      if (!this.selftestMode && this.hudHotkeyWarning && this.hudHotkeyWarning !== prev) {
        this.showStatusBanner(this.hudHotkeyWarning);
      }
    });

    await listen<NavigationStatePayload>('navigation-state-updated', (ev) => {
      this.applyNavigationState(ev.payload);
    }, { target: 'main' });

    await listen<AppConfig>('config-updated', (ev) => {
      const sig = JSON.stringify(ev.payload);
      if (sig === this.lastAppliedConfigSig) {
        return;
      }
      this.lastAppliedConfigSig = sig;
      const prev = this.config;
      const next = ev.payload;
      const mergedSeen = this.mergeSeenGuideIdsMonotonic(next.seenGuideIds);
      this.config = mergedSeen ? { ...next, seenGuideIds: mergedSeen } : next;
      this.collection?.syncConfig(this.config);
      // Sidebar clicks already changed hiddenItemSet when the config event arrives before the IPC response.
      const prevHidden = new Set(prev.hiddenItemIds);
      const nextHidden = new Set(next.hiddenItemIds);
      let hiddenChanged = prevHidden.size !== nextHidden.size;
      if (!hiddenChanged) {
        for (const id of nextHidden) {
          if (!prevHidden.has(id)) {
            hiddenChanged = true;
            break;
          }
        }
      }
      this.hiddenItemSet = nextHidden;
      const prevElev = prev.elevationFilter ?? 'all';
      this.elevationFilter = next.elevationFilter ?? 'all';
      const prevPwd = Boolean(prev.onlyWithPassword);
      this.onlyWithPassword = Boolean(next.onlyWithPassword);
      const localeChanged = prev.locale !== next.locale && Boolean(next.locale);
      if (localeChanged) {
        this.applyLocaleChange(next.locale, false);
      }

      if (prev.themeMode !== next.themeMode || prev.accentPreset !== next.accentPreset) {
        this.applyTheme(next.themeMode ?? 'dark', next.accentPreset ?? 'cobalt');
      }
      if (prev.windowOpacity !== next.windowOpacity) {
        document.documentElement.style.setProperty('--app-opacity', String(next.windowOpacity));
      }
      if (prev.uiScale !== next.uiScale) {
        document.documentElement.style.setProperty('--ui-scale', String(next.uiScale ?? 1.0));
        requestAnimationFrame(() => {
          this.mapCanvas.invalidateSize();
          this.updateTopHudCollisionOffset();
        });
      }
      if (
        prev.showPlayerTrail !== next.showPlayerTrail ||
        prev.trailWindowMinutes !== next.trailWindowMinutes
      ) {
        this.mapCanvas.setTrailDisplayOptions(next.showPlayerTrail, next.trailWindowMinutes);
      }

      const markersChanged =
        hiddenChanged ||
        prev.onlyDeferred !== next.onlyDeferred ||
        prev.hideCollected !== next.hideCollected ||
        prev.showElevationBadges !== next.showElevationBadges ||
        prevElev !== this.elevationFilter ||
        prevPwd !== this.onlyWithPassword;

      if (prev.collapseMode !== next.collapseMode || markersChanged) {
        this.renderToolbar();
      }
      const customPresetsChanged =
        JSON.stringify(prev.customFilterPresets ?? []) !==
        JSON.stringify(next.customFilterPresets ?? []);
      if (
        hiddenChanged ||
        prev.onlyDeferred !== next.onlyDeferred ||
        prevElev !== this.elevationFilter ||
        prevPwd !== this.onlyWithPassword ||
        customPresetsChanged
      ) {
        this.renderSidebar();
      }
      if (
        markersChanged ||
        prev.quickFilterCollapsed !== next.quickFilterCollapsed
      ) {
        this.renderQuickFilterBar();
      }
      if (markersChanged) {
        this.syncMapState();
        this.renderDetail();
      }
      if (this.modalVisible) {
        this.renderModal();
      }
    });
  }

  private startVisionReadyPoll(): void {
    this.stopVisionPoll();
    if (this.visionReady || !this.pack) return;
    let attempts = 0;
    this.visionPollTimer = window.setInterval(async () => {
      attempts += 1;
      try {
        const ready = await invoke<boolean>('get_vision_status');
        if (ready) {
          this.visionReady = true;
          this.stopVisionPoll();
          this.renderToolbar();
        } else if (attempts >= 60) {
          this.stopVisionPoll();
        }
      } catch {
        this.stopVisionPoll();
      }
    }, 1000);
  }

  private stopVisionPoll(): void {
    if (this.visionPollTimer !== null) {
      window.clearInterval(this.visionPollTimer);
      this.visionPollTimer = null;
    }
  }

  private async bootstrap(): Promise<AppBootstrapPayload> {
    const data = await invokeWithRetry<AppBootstrapPayload>('get_initial_state', undefined, 8, 80);
    this.config = data.config;
    this.collection?.syncConfig(this.config);
    this.lastAppliedConfigSig = JSON.stringify(data.config);
    await loadLocalePreference(data.config.locale ?? 'auto');
    const recenterLbl = this.recenterFabEl.querySelector('#btnRecenterFabLabel');
    if (recenterLbl) recenterLbl.textContent = t('map.recenterFab');
    this.localSeenGuideIds = new Set(data.config.seenGuideIds ?? []);
    this.hiddenItemSet = new Set(data.config.hiddenItemIds);
    this.elevationFilter = data.config.elevationFilter ?? 'all';
    this.onlyWithPassword = Boolean(data.config.onlyWithPassword);
    this.visionReady = data.visionReady;
    this.miniPillMode = data.miniPillMode;
    this.hotkeyWarning = data.hotkeyWarning;
    this.hudHotkeyWarning = data.hudHotkeyWarning ?? null;
    this.selftestMode = data.selftestMode;
    this.currentAppVersion = data.currentAppVersion || data.updateStatus?.currentVersion || '1.4.0';
    this.pendingWhatsNewVersion =
      !this.selftestMode && data.upgradedFromVersion ? this.currentAppVersion : null;
    if (data.updateStatus) {
      this.updateStatus = data.updateStatus;
    }
    if (data.packUpdateStatus) {
      this.packUpdateStatus = data.packUpdateStatus;
      if (data.packUpdateStatus.currentRef) {
        setPackAssetRevision(data.packUpdateStatus.currentRef);
      }
    }
    this.applyTheme(this.config.themeMode ?? 'dark', this.config.accentPreset ?? 'cobalt');
    this.suppressSessionMarkTracking = true;
    try {
      this.applyProgress(data.progress);
    } finally {
      this.suppressSessionMarkTracking = false;
    }
    document.documentElement.style.setProperty('--app-opacity', String(this.config.windowOpacity));
    document.documentElement.style.setProperty('--ui-scale', String(this.config.uiScale ?? 1.0));

    this.mapCanvas.setTrailDisplayOptions(
      this.config.showPlayerTrail,
      this.config.trailWindowMinutes,
    );
    this.mapCanvas.setFollowLocked(this.config.followPlayerCenter);

    if (data.pack && data.pack.totalMarkers > 0) {
      this.pack = data.pack;
      this.rebuildSearchIndex();
      this.mapCanvas.setPack(data.pack);
      this.modalVisible = false;
      this.autoOpenedModalForMissingPack = false;
      this.startVisionReadyPoll();
    } else {
      this.pack = null;
      this.modalVisible = true;
      this.autoOpenedModalForMissingPack = true;
    }

    if (data.trackingAvailability) {
      this.applyTrackingAvailability(data.trackingAvailability);
    }

    if (data.playerPose) {
      this.mapCanvas.updatePlayerPose(data.playerPose, false);
      this.collection.onPlayerPose();
    }

    if (data.navigationState) {
      this.navigationState = data.navigationState;
      this.lastAppliedNavSig = JSON.stringify(data.navigationState);
      this.mapCanvas.setNavigationState(data.navigationState);
    }

    this.renderAll();

    if (data.progress.storageStatus && data.progress.storageStatus !== 'normal') {
      this.showStatusBanner(t(`progress.${data.progress.storageStatus}`));
    } else if (this.hotkeyWarning) {
      this.showStatusBanner(this.hotkeyWarning);
    } else if (this.hudHotkeyWarning && this.config.hudHotkeyEnabled) {
      this.showStatusBanner(this.hudHotkeyWarning);
    }
    this.scheduleAutoFeatureGuide();
    return data;
  }

  private clearGuideChainTimer(): void {
    if (this.guideChainTimer !== null) {
      window.clearTimeout(this.guideChainTimer);
      this.guideChainTimer = null;
    }
  }

  private openFeatureGuide(
    fullReplay: boolean,
    stepsOverride?: readonly FeatureGuideStep[],
    autoTriggered = false,
  ): boolean {
    if (!this.pack) return false;
    this.clearGuideChainTimer();
    this.toolbar.dismissOpenPopovers();
    if (!this.lightboxEl.hidden) {
      this.closeLightbox();
    }
    if (this.diagnosticModal?.isVisible()) {
      this.calibrationOnboardingPending = false;
      this.calibrationSavedInCurrentOpen = false;
      this.diagnosticModal.close(true);
    }
    if (this.selectedMarker) {
      this.selectedMarker = null;
      this.selectedSiblings = [];
      this.renderDetail();
    }
    const steps =
      stepsOverride ??
      (fullReplay ? FEATURE_GUIDE_STEPS : getUnseenGuideSteps(this.config.seenGuideIds ?? []));
    if (steps.length === 0) return false;
    this.guideRestoreState = null;
    this.activeGuideKind = 'feature';
    this.featureGuideTriggeredAuto = autoTriggered;
    const started = this.featureGuide.start(steps, this.selftestMode, t('guide.done'));
    if (!started) {
      this.activeGuideKind = null;
      this.featureGuideTriggeredAuto = false;
    }
    return started;
  }

  private openCalibrationGuide(): boolean {
    if (!this.diagnosticModal?.isVisible()) return false;
    this.clearGuideChainTimer();
    this.guideRestoreState = null;
    this.activeGuideKind = 'calibration';
    this.featureGuideTriggeredAuto = false;
    const started = this.featureGuide.start(
      CALIBRATION_GUIDE_STEPS,
      this.selftestMode,
      t('guide.startCalib'),
    );
    if (!started) {
      this.activeGuideKind = null;
    }
    return started;
  }

  private openCalibrationEntryGuide(): boolean {
    if (!this.pack) return false;
    this.clearGuideChainTimer();
    this.toolbar.dismissOpenPopovers();
    if (!this.lightboxEl.hidden) {
      this.closeLightbox();
    }
    if (this.selectedMarker) {
      this.selectedMarker = null;
      this.selectedSiblings = [];
      this.renderDetail();
    }
    this.guideRestoreState = null;
    this.activeGuideKind = 'calibration_entry';
    this.featureGuideTriggeredAuto = false;
    const started = this.featureGuide.start(
      CALIBRATION_ENTRY_GUIDE_STEPS,
      this.selftestMode,
      t('guide.gotIt'),
    );
    if (!started) {
      this.activeGuideKind = null;
    }
    return started;
  }

  private openMandatoryCalibrationModal(): void {
    this.openDiagnosticModal({ onboarding: true });
  }

  private hasDismissedCalibrationOnboarding(): boolean {
    if (this.config.onboardingCalibrationDismissed) return true;
    const seen = this.config.seenGuideIds ?? [];
    return seen.includes('v130_calib_entry_open');
  }

  private dismissAllOnboardingGuides(): void {
    const allIds = [
      ...FEATURE_GUIDE_STEPS.map((s) => s.id),
      ...CALIBRATION_GUIDE_STEPS.map((s) => s.id),
      ...CALIBRATION_ENTRY_GUIDE_STEPS.map((s) => s.id),
    ];
    for (const id of this.config.seenGuideIds ?? []) {
      this.localSeenGuideIds.add(id);
    }
    for (const id of allIds) {
      this.localSeenGuideIds.add(id);
    }
    const merged = Array.from(this.localSeenGuideIds);
    this.config.seenGuideIds = merged;
    this.config.onboardingCalibrationDismissed = true;
    void this.patchConfig(
      { seenGuideIds: merged, onboardingCalibrationDismissed: true },
      false,
    );
  }

  private scheduleAutoFeatureGuide(): void {
    if (this.guideAutoTimer !== null) {
      window.clearTimeout(this.guideAutoTimer);
      this.guideAutoTimer = null;
    }
    if (
      this.selftestMode ||
      !this.pack ||
      this.modalVisible ||
      this.miniPillMode ||
      this.diagnosticModal?.isVisible() ||
      this.whatsNewModal?.isVisible() ||
      this.featureGuide?.isVisible()
    ) {
      return;
    }
    if (this.pendingWhatsNewVersion) {
      const ver = this.pendingWhatsNewVersion;
      this.guideAutoTimer = window.setTimeout(() => {
        this.guideAutoTimer = null;
        if (
          this.selftestMode ||
          !this.pack ||
          this.modalVisible ||
          this.miniPillMode ||
          this.diagnosticModal?.isVisible() ||
          this.whatsNewModal?.isVisible() ||
          this.featureGuide?.isVisible() ||
          !this.pendingWhatsNewVersion
        ) {
          return;
        }
        this.toolbar.dismissOpenPopovers();
        this.whatsNewModal.show(ver, false);
        this.renderToolbar();
      }, 260);
      return;
    }
    const unseen = getUnseenGuideSteps(this.config.seenGuideIds ?? []);
    const needsCalibration =
      !this.config.minimapCalibrationCompleted &&
      !this.hasDismissedCalibrationOnboarding();
    if (unseen.length === 0 && !needsCalibration) return;
    this.guideAutoTimer = window.setTimeout(() => {
      this.guideAutoTimer = null;
      if (
        this.selftestMode ||
        !this.pack ||
        this.modalVisible ||
        this.miniPillMode ||
        this.diagnosticModal?.isVisible() ||
        this.whatsNewModal?.isVisible() ||
        this.featureGuide?.isVisible()
      ) {
        return;
      }
      if (getUnseenGuideSteps(this.config.seenGuideIds ?? []).length > 0) {
        this.startupOnboardingAttempted = true;
        this.openFeatureGuide(false, undefined, true);
      } else if (
        !this.config.minimapCalibrationCompleted &&
        !this.hasDismissedCalibrationOnboarding()
      ) {
        this.startupOnboardingAttempted = true;
        this.openMandatoryCalibrationModal();
      } else {
        this.startupOnboardingAttempted = true;
      }
    }, 320);
  }

  private mergeSeenGuideIdsMonotonic(incoming?: readonly string[]): string[] | null {
    if (this.localSeenGuideIds.size === 0) return null;
    let changed = false;
    const merged = new Set(incoming ?? []);
    for (const id of this.localSeenGuideIds) {
      if (!merged.has(id)) {
        merged.add(id);
        changed = true;
      }
    }
    return changed ? Array.from(merged) : null;
  }

  private persistSeenGuideIds(presentedIds: string[]): void {
    if (presentedIds.length === 0) return;
    let changed = false;
    for (const id of this.config.seenGuideIds ?? []) {
      this.localSeenGuideIds.add(id);
    }
    for (const id of presentedIds) {
      if (!this.localSeenGuideIds.has(id)) {
        this.localSeenGuideIds.add(id);
        changed = true;
      }
    }
    if (!changed) return;
    const merged = Array.from(this.localSeenGuideIds);
    this.config.seenGuideIds = merged;
    void this.patchConfig({ seenGuideIds: merged }, false);
  }

  private async runAutomatedSelfTest(): Promise<void> {
    const { runAutomatedSelfTest } = await import('./selftest');
    await runAutomatedSelfTest.call(this as unknown as import('./selftest').SelfTestAppHost);
  }

  private applyProgress(summary: ProgressSummary): boolean {
    const sig = computeProgressSignature(summary);
    if (sig === this.lastAppliedProgressSig) {
      return false;
    }
    this.lastAppliedProgressSig = sig;
    const prevSet = this.collectedSet;
    const nextSet = new Set(summary.collectedIds);
    if (summary.storageStatus === 'backupFailed' && this.progress.storageStatus !== 'backupFailed') {
      this.showStatusBanner(t('progress.backupFailed'));
    }
    this.progress = summary;
    this.collectedSet = nextSet;

    // Single source of truth for session-marked collectible IDs (eliminates double-count races
    // between `set_markers_collected` invoke returns and `progress-synced` events, and excludes
    // unmark/re-mark cycles, imports, backup restores, and undo operations).
    if (!this.suppressSessionMarkTracking && !this.selftestMode) {
      let addedCount = 0;
      for (const id of nextSet) {
        if (!prevSet.has(id)) addedCount += 1;
      }
      if (addedCount > 0 && addedCount <= 50) {
        for (const id of nextSet) {
          if (!prevSet.has(id)) this.sessionMarkedIds.add(id);
        }
      }
      for (const id of prevSet) {
        if (!nextSet.has(id)) this.sessionMarkedIds.delete(id);
      }
    }
    if (
      this.starNudgeEl &&
      !this.starNudgeEl.hidden &&
      nextSet.size < SilverPalaceApp.STAR_MILESTONE_COUNT
    ) {
      this.hideStarNudgeToast();
    }

    this.recomputeSearchMatches();
    return true;
  }

  private async patchConfig(patch: ConfigPatch, rerender = true): Promise<void> {
    if (patch.seenGuideIds !== undefined) {
      this.localSeenGuideIds = new Set(patch.seenGuideIds);
    }
    const updated = await invoke<AppConfig>('update_config', { patch });
    const sig = JSON.stringify(updated);
    if (sig === this.lastAppliedConfigSig) {
      return;
    }
    this.lastAppliedConfigSig = sig;
    const mergedSeen =
      patch.seenGuideIds === undefined
        ? this.mergeSeenGuideIdsMonotonic(updated.seenGuideIds)
        : null;
    this.config = mergedSeen ? { ...updated, seenGuideIds: mergedSeen } : updated;
    this.hiddenItemSet = new Set(this.config.hiddenItemIds);
    this.elevationFilter = this.config.elevationFilter ?? 'all';
    this.onlyWithPassword = Boolean(this.config.onlyWithPassword);
    this.applyTheme(this.config.themeMode ?? 'dark', this.config.accentPreset ?? 'cobalt');
    this.collection?.syncConfig(this.config);
    document.documentElement.style.setProperty('--app-opacity', String(this.config.windowOpacity));
    document.documentElement.style.setProperty('--ui-scale', String(this.config.uiScale ?? 1.0));
    if (patch.uiScale !== undefined) {
      requestAnimationFrame(() => {
        this.mapCanvas.invalidateSize();
        this.updateTopHudCollisionOffset();
      });
    }
    if (!rerender) return;

    const affectsMarkers =
      patch.onlyDeferred !== undefined ||
      patch.hideCollected !== undefined ||
      patch.hiddenItemIds !== undefined ||
      patch.showElevationBadges !== undefined ||
      patch.elevationFilter !== undefined ||
      patch.onlyWithPassword !== undefined ||
      patch.activePackDir !== undefined;
    const affectsSidebar =
      patch.onlyDeferred !== undefined ||
      patch.hiddenItemIds !== undefined ||
      patch.elevationFilter !== undefined ||
      patch.onlyWithPassword !== undefined ||
      patch.customFilterPresets !== undefined ||
      patch.activePackDir !== undefined;
    const affectsQuickFilter =
      affectsMarkers || patch.quickFilterCollapsed !== undefined;
    const affectsTrail =
      patch.showPlayerTrail !== undefined || patch.trailWindowMinutes !== undefined;

    this.renderToolbar();
    if (affectsTrail) {
      this.mapCanvas.setTrailDisplayOptions(
        this.config.showPlayerTrail,
        this.config.trailWindowMinutes,
      );
    }
    if (affectsSidebar) {
      this.renderSidebar();
    }
    if (affectsQuickFilter) {
      this.renderQuickFilterBar();
    }
    if (affectsMarkers) {
      this.syncMapState();
      this.renderDetail();
    }
    if (this.modalVisible) {
      this.renderModal();
    }
  }

  private async checkAppUpdateManually(): Promise<void> {
    try {
      const st = await invoke<UpdateStatusPayload>('check_app_update');
      this.updateStatus = st;
      this.renderToolbar();
      if (this.modalVisible) {
        this.renderModal();
      }
      if (st.state === 'upToDate') {
        this.showStatusBanner(t('toast.appUpToDate', { ver: st.currentVersion }));
      } else if (st.state === 'ready' && st.latestVersion) {
        this.showStatusBanner(t('toast.appUpdateReady', { ver: st.latestVersion }));
      }
    } catch (err) {
      this.showStatusBanner(String(err));
    }
  }

  private async installStagedAppUpdate(): Promise<void> {
    try {
      this.showStatusBanner(t('toast.appUpdating'));
      await invoke('install_staged_update');
    } catch (err) {
      this.showStatusBanner(String(err));
    }
  }

  private async clearPlayerTrail(): Promise<void> {
    try {
      const pose = await invoke<PlayerPosePayload>('clear_player_trail');
      this.mapCanvas.updatePlayerPose(pose, false);
      this.showStatusBanner(t('toast.trailCleared'));
    } catch (err) {
      this.showStatusBanner(String(err));
    }
  }

  private applyAutoUpdatedPack(payload: PackUpdatedPayload): void {
    const hadPack = Boolean(this.pack && this.pack.totalMarkers > 0);
    setPackAssetRevision(payload.revision);
    this.pack = payload.pack;
    if (!payload.silent) {
      this.modalError = null;
    }
    this.rebuildSearchIndex();
    this.recomputeSearchMatches();

    if (this.boxSelectedIds.length > 0) {
      const pruned = this.boxSelectedIds.filter((id) => this.markerById.has(id));
      if (pruned.length !== this.boxSelectedIds.length) {
        this.boxSelectedIds = pruned;
        this.renderBoxSelectBar();
      }
    }

    if (this.selectedMarker) {
      const refreshed = payload.pack.markers.find((m) => m.id === this.selectedMarker!.id) ?? null;
      this.selectedMarker = refreshed;
      this.selectedSiblings = refreshed
        ? this.selectedSiblings
            .map((s) => payload.pack.markers.find((m) => m.id === s.id))
            .filter((m): m is MarkerRecord => Boolean(m))
        : [];
      if (refreshed && this.selectedSiblings.length === 0) {
        this.selectedSiblings = [refreshed];
      }
    }

    this.mapCanvas.refreshPackInPlace(payload.pack, payload.mapImagesChanged);
    if (payload.mapImagesChanged || !hadPack) {
      this.visionReady = false;
      this.startVisionReadyPoll();
    }

    if (!hadPack && this.autoOpenedModalForMissingPack) {
      this.modalVisible = false;
      this.autoOpenedModalForMissingPack = false;
    }

    this.renderToolbar();
    this.renderSidebar();
    this.renderQuickFilterBar();
    this.renderFloorBar();
    this.updateRecenterFab();
    this.syncMapState();
    this.renderDetail();
    this.renderEmptyState();
    this.renderModal();

    if (!payload.silent || this.packUpdateStatus.state !== 'error') {
      const shortRev = payload.revision ? ` (${payload.revision.slice(0, 7)})` : '';
      this.showStatusBanner(
        t('toast.packUpdated', { count: payload.totalMarkers }) + shortRev,
      );
    }
    if (!hadPack && !this.modalVisible) {
      this.scheduleAutoFeatureGuide();
    }
  }

  private async checkPackUpdateManually(): Promise<void> {
    if (
      this.downloading ||
      this.packUpdateStatus.state === 'checking' ||
      this.packUpdateStatus.state === 'downloading'
    ) {
      return;
    }
    this.modalError = null;
    try {
      const res = await invoke<PackUpdateStatusPayload>('check_pack_update');
      this.packUpdateStatus = res;
      if (res.state === 'upToDate') {
        const shortRev = res.currentRef ? ` (${res.currentRef.slice(0, 7)})` : '';
        this.showStatusBanner(t('toast.packUpToDate', { rev: shortRev }));
      } else if (res.state === 'ready') {
        this.showStatusBanner(t('toast.packUpdateReady'));
      } else if (res.state === 'error' && res.error) {
        if (this.pack && this.pack.totalMarkers > 0) {
          this.showStatusBanner(t('toast.packUpdateFallback', { count: this.pack.totalMarkers }));
        } else {
          this.showStatusBanner(res.error);
        }
      }
    } catch (err) {
      this.modalError = String(err);
      if (this.pack && this.pack.totalMarkers > 0) {
        this.showStatusBanner(t('toast.packUpdateFallback', { count: this.pack.totalMarkers }));
      } else {
        this.showStatusBanner(String(err));
      }
    } finally {
      this.downloadProgress = null;
      this.renderToolbar();
      if (this.modalVisible) {
        this.renderModal();
      }
    }
  }

  private async installStagedPackUpdate(): Promise<void> {
    if (this.installingPackUpdate || this.downloading) return;
    this.installingPackUpdate = true;
    this.modalError = null;
    if (this.modalVisible) {
      this.renderModal();
    }
    try {
      await invoke<PackUpdateStatusPayload>('install_staged_pack_update');
    } catch (err) {
      this.modalError = String(err);
      if (this.pack && this.pack.totalMarkers > 0) {
        this.showStatusBanner(t('toast.packUpdateFallback', { count: this.pack.totalMarkers }));
      } else {
        this.showStatusBanner(String(err));
      }
    } finally {
      this.installingPackUpdate = false;
      this.renderToolbar();
      if (this.modalVisible) {
        this.renderModal();
      }
    }
  }

  private async downloadOnlinePack(): Promise<void> {
    if (this.downloading || this.packUpdateStatus.state === 'downloading') return;
    this.downloading = true;
    this.modalError = null;
    this.downloadProgress = { current: 0, total: 12, file: '...', stage: t('settings.packChecking') };
    this.renderModal();
    this.renderEmptyState();

    try {
      const pack = await invoke<PackData>('download_online_pack');
      setPackAssetRevision(String(Date.now()));
      this.pack = pack;
      this.rebuildSearchIndex();
      this.recomputeSearchMatches();
      this.visionReady = false;
      this.mapCanvas.setPack(pack);
      this.startVisionReadyPoll();
      this.modalVisible = false;
      this.autoOpenedModalForMissingPack = false;
      this.showStatusBanner(t('toast.packUpdated', { count: pack.totalMarkers }));
    } catch (err) {
      this.modalError = String(err);
      if (this.pack && this.pack.totalMarkers > 0) {
        this.showStatusBanner(t('toast.packUpdateFallback', { count: this.pack.totalMarkers }));
      }
    } finally {
      this.downloading = false;
      this.downloadProgress = null;
      this.renderAll();
      if (this.pack && !this.modalVisible) {
        this.scheduleAutoFeatureGuide();
      }
    }
  }

  private async loadLocalPackDir(path: string): Promise<void> {
    this.modalError = null;
    try {
      const pack = await invoke<PackData>('select_local_pack_dir', { path });
      setPackAssetRevision(String(Date.now()));
      this.pack = pack;
      this.rebuildSearchIndex();
      this.recomputeSearchMatches();
      this.visionReady = false;
      this.mapCanvas.setPack(pack);
      this.startVisionReadyPoll();
      this.modalVisible = false;
      this.autoOpenedModalForMissingPack = false;
      this.showStatusBanner(t('toast.packLoadedLocal', { count: pack.totalMarkers }));
      this.renderAll();
      this.scheduleAutoFeatureGuide();
    } catch (err) {
      this.modalError = String(err);
      this.renderModal();
    }
  }

  private async triggerSyncNow(): Promise<void> {
    if (!this.pack) return;
    this.syncing = true;
    this.renderToolbar();
    try {
      await invoke<ViewportMatchResult>('trigger_viewport_sync', { hideWindowBriefly: true });
    } catch (err) {
      this.syncing = false;
      this.renderToolbar();
      this.showStatusBanner(String(err));
    }
  }

  private async saveCustomNote(markerId: string, note: string): Promise<void> {
    const summary = await invoke<ProgressSummary>('save_marker_note', { id: markerId, note });
    if (this.applyProgress(summary)) {
      this.renderDetail();
    }
    this.showStatusBanner(note.trim() ? t('toast.noteSaved') : t('toast.noteCleared'));
  }

  private async saveMarkerElevation(markerId: string, level: ElevationLevel | null): Promise<void> {
    try {
      const summary = await invoke<ProgressSummary>('save_marker_elevation', {
        id: markerId,
        level,
      });
      if (this.applyProgress(summary)) {
        this.renderAll();
      }
      if (level) {
        const lbl = level === 'unknown' ? `${getElevationShortLabel(level)} (?)` : getElevationShortLabel(level);
        this.showStatusBanner(t('toast.elevSaved', { label: lbl }));
      } else {
        this.showStatusBanner(t('toast.elevReset'));
      }
    } catch (err) {
      this.showStatusBanner(String(err));
    }
  }

  private async toggleSingleMarkerCollected(marker: MarkerRecord, allowUndo: boolean): Promise<void> {
    const nextState = !this.collectedSet.has(marker.id);
    const previousReason = this.progress.deferred[marker.id];
    const summary = await invoke<ProgressSummary>('set_markers_collected', {
      ids: [marker.id],
      collected: nextState,
      snapshotReason: null,
    });
    const progressChanged = this.applyProgress(summary);
    const prevSelectedId = this.selectedMarker?.id ?? null;
    if (
      nextState &&
      this.config.hideCollected &&
      this.selectedMarker?.id === marker.id
    ) {
      if (this.selectedSiblings.length <= 1) {
        this.selectedMarker = null;
        this.selectedSiblings = [];
      } else {
        const nextUncollected = this.selectedSiblings.find((s) => !this.collectedSet.has(s.id));
        if (nextUncollected) {
          this.selectedMarker = nextUncollected;
        } else {
          this.selectedMarker = null;
          this.selectedSiblings = [];
        }
      }
    }
    const selectionChanged = (this.selectedMarker?.id ?? null) !== prevSelectedId;
    if (progressChanged) {
      this.renderAll();
    } else if (selectionChanged) {
      this.syncMapState();
      this.renderDetail();
    }

    if (nextState) {
      this.maybeScheduleStarMilestoneNudge(allowUndo ? 5600 : 1200);
    }

    if (allowUndo) {
      const displayName = localizeMarkerName(
        marker.name,
        marker.itemId,
        marker.resolvedRegion,
        getResolvedLocale(),
        marker.title,
      );
      this.showUndoToast(
        nextState
          ? t('toast.markedCollected', { name: displayName })
          : t('toast.markedUncollected', { name: displayName }),
        async () => {
          this.suppressSessionMarkTracking = true;
          try {
            const rev = await invoke<ProgressSummary>('set_markers_collected', {
              ids: [marker.id],
              collected: !nextState,
              restoreDeferred: previousReason === undefined ? null : { [marker.id]: previousReason },
              snapshotReason: null,
            });
            if (nextState) {
              this.sessionMarkedIds.delete(marker.id);
            }
            if (this.applyProgress(rev)) {
              this.renderAll();
            }
          } finally {
            this.suppressSessionMarkTracking = false;
          }
        },
      );
    }
  }

  private async batchMarkCollected(ids: string[], msg: string, reason: string): Promise<void> {
    ids = ids.filter((id) => !this.collectedSet.has(id));
    if (ids.length === 0) return;
    const restoreDeferred = Object.fromEntries(
      ids.filter((id) => id in this.progress.deferred).map((id) => [id, this.progress.deferred[id]]),
    );
    const summary = await invoke<ProgressSummary>('set_markers_collected', {
      ids,
      collected: true,
      snapshotReason: reason,
    });
    const progressChanged = this.applyProgress(summary);
    this.boxSelectedIds = [];
    this.renderBoxSelectBar();
    if (progressChanged) {
      this.renderAll();
    }
    this.maybeScheduleStarMilestoneNudge(5600);

    this.showUndoToast(msg, async () => {
      this.suppressSessionMarkTracking = true;
      try {
        const rev = await invoke<ProgressSummary>('set_markers_collected', {
          ids,
          collected: false,
          restoreDeferred,
          snapshotReason: null,
        });
        for (const id of ids) {
          this.sessionMarkedIds.delete(id);
        }
        if (this.applyProgress(rev)) {
          this.renderAll();
        }
      } finally {
        this.suppressSessionMarkTracking = false;
      }
    });
  }

  private applyFilterPreset(preset: FilterPreset): void {
    if (!this.pack) return;
    if (preset === 'deferred') {
      const onlyDeferred = !this.config.onlyDeferred;
      void this.patchConfig({ onlyDeferred });
      const count = Object.keys(this.progress.deferred).length;
      this.showStatusBanner(
        onlyDeferred
          ? count > 0
            ? t('toast.onlyDeferredOn', { count })
            : t('toast.onlyDeferredEmpty')
          : t('toast.onlyDeferredOff'),
      );
      return;
    }

    const allItemIds = new Set<string>();
    for (const m of this.pack.markers) allItemIds.add(m.itemId);

    const hidden: string[] = [];
    if (preset === 'recommended') {
      for (const id of DEFAULT_HIDDEN_REFRESHABLE_ITEMS) {
        if (allItemIds.has(id)) hidden.push(id);
      }
    } else if (preset === 'chests_puzzles') {
      for (const id of allItemIds) {
        const cat = getVisualSpec(id).categoryId;
        if (cat !== 'chest' && cat !== 'explore') hidden.push(id);
      }
    }

    void this.patchConfig({ hiddenItemIds: hidden, onlyDeferred: false });
  }

  private saveCustomFilterPreset(rawName: string): void {
    const name = rawName.trim().slice(0, 24);
    if (!name) return;
    const existing = this.config.customFilterPresets ?? [];
    if (existing.length >= MAX_CUSTOM_FILTER_PRESETS) {
      this.showStatusBanner(t('sidebar.presetLimitReached', { max: MAX_CUSTOM_FILTER_PRESETS }));
      return;
    }
    const preset: CustomFilterPreset = {
      id: `cfp_${Date.now().toString(36)}_${Math.random().toString(36).slice(2, 6)}`,
      name,
      hiddenItemIds: Array.from(this.hiddenItemSet),
      elevationFilter: this.elevationFilter,
      onlyWithPassword: this.onlyWithPassword,
    };
    const nextList = [...existing, preset];
    void this.patchConfig({ customFilterPresets: nextList });
    this.showStatusBanner(t('sidebar.presetSavedToast', { name }));
  }

  private applyCustomFilterPreset(presetId: string): void {
    const preset = (this.config.customFilterPresets ?? []).find((p) => p.id === presetId);
    if (!preset) return;
    this.hiddenItemSet = new Set(preset.hiddenItemIds);
    this.elevationFilter = preset.elevationFilter;
    this.onlyWithPassword = Boolean(preset.onlyWithPassword);
    void this.patchConfig({
      onlyDeferred: false,
      hiddenItemIds: [...preset.hiddenItemIds],
      elevationFilter: preset.elevationFilter,
      onlyWithPassword: Boolean(preset.onlyWithPassword),
    });
    this.showStatusBanner(t('sidebar.presetAppliedToast', { name: preset.name }));
  }

  private deleteCustomFilterPreset(presetId: string): void {
    const existing = this.config.customFilterPresets ?? [];
    const target = existing.find((p) => p.id === presetId);
    if (!target) return;
    const nextList = existing.filter((p) => p.id !== presetId);
    void this.patchConfig({ customFilterPresets: nextList });
    this.showStatusBanner(t('sidebar.presetDeletedToast', { name: target.name }));
  }

  private handleElevationFilterChange(filter: ElevationFilter): void {
    this.elevationFilter = filter;
    this.config.elevationFilter = filter;
    this.syncMapState();
    this.renderQuickFilterBar();
    this.renderSidebar();
    void this.patchConfig({ elevationFilter: filter }, false);
    if (this.modalVisible) this.renderModal();
    const isUnderground = this.activeView.kind === 'indoor';
    const names: Record<ElevationFilter, string> = {
      all: t('settings.elevAll'),
      elevated: isUnderground ? t('settings.elevHighSewer') : t('settings.elevHighSurface'),
      indoor: isUnderground ? t('settings.elevIndoorSewer') : t('settings.elevIndoorSurface'),
      ground: t('settings.elevGround'),
      low: isUnderground ? t('settings.elevLowSewer') : t('settings.elevLowSurface'),
      unknown: t('settings.elevUnknown'),
    };
    this.showStatusBanner(t('toast.elevFilterChanged', { label: names[filter] }));
  }

  private applyLocaleChange(rawLocale: string, persist: boolean): void {
    void loadLocalePreference(rawLocale).then(() => {
      if (getLocalePreference() !== normalizeLocalePref(rawLocale)) return;
      this.recomputeSearchMatches();
      const recenterLbl = this.recenterFabEl?.querySelector('#btnRecenterFabLabel');
      if (recenterLbl) recenterLbl.textContent = t('map.recenterFab');
      this.lastFloorBarKey = '';
      this.lastActiveNavBarKey = '';
      if (this.poseUnavailableToastEl && !this.poseUnavailableToastEl.hidden) {
        this.renderPoseUnavailableToastContent();
      }
      if (this.starNudgeEl && !this.starNudgeEl.hidden) {
        this.renderStarNudgeContent();
      }
      this.mapCanvas?.refreshLocale();
      this.diagnosticModal?.refreshLocale();
      this.whatsNewModal?.refreshLocale();
      this.renderPhoneShareBar();
      this.renderAll();
      if (this.boxSelectedIds.length > 0) {
        this.renderBoxSelectBar();
      }
      if (persist) {
        void this.patchConfig({ locale: rawLocale as LocalePreference }, false);
        this.showStatusBanner(t('toast.localeChanged'));
      }
    });
  }

  private renderPoseUnavailableToastContent(): void {
    this.poseUnavailableToastEl.innerHTML = `
      <span class="pose-toast-icon">${iconHtml('alertTriangle', 16)}</span>
      <span class="pose-toast-text">${t('map.poseUnavailableFull')}</span>
      <button type="button" class="pose-toast-diag-btn" id="btnOpenDiagFromToast" title="${escapeHtml(t('map.poseUnavailableDiagTip'))}">${escapeHtml(t('map.poseUnavailableDiagBtn'))}</button>
      <button type="button" class="pose-toast-close" id="btnClosePoseToast" title="${escapeHtml(t('map.poseUnavailableCloseTip'))}">${iconHtml('x', 14)}</button>
    `;
    this.poseUnavailableToastEl
      .querySelector('#btnOpenDiagFromToast')
      ?.addEventListener('click', () => {
        this.openDiagnosticModal();
      });
    this.poseUnavailableToastEl
      .querySelector('#btnClosePoseToast')
      ?.addEventListener('click', () => {
        this.dismissedUnavailableEpisode = this.trackingAvailability.episodeId;
        this.applyTrackingAvailability(this.trackingAvailability);
      });
  }

  private renderQuickFilterBar(): void {
    if (!this.quickFilterBar) return;
    let passwordMarkerCount = 0;
    if (this.pack) {
      const view = this.activeView;
      const pwdList = this.passwordMarkers;
      for (let i = 0; i < pwdList.length; i++) {
        const m = pwdList[i];
        if (this.config.hideCollected && this.collectedSet.has(m.id)) continue;
        if (this.hiddenItemSet.has(m.itemId)) continue;
        if (view.kind === 'surface') {
          if (m.indoor) continue;
        } else {
          if (!m.indoor || m.indoor.s !== view.sceneId || m.indoor.f !== view.floorId) {
            continue;
          }
        }
        passwordMarkerCount += 1;
      }
    }
    this.quickFilterBar.render({
      elevationFilter: this.elevationFilter,
      onlyWithPassword: this.onlyWithPassword,
      collapsed: Boolean(this.config.quickFilterCollapsed),
      isUnderground: this.activeView.kind === 'indoor',
      passwordMarkerCount,
      visible: Boolean(this.pack),
    });
    requestAnimationFrame(() => this.updateTopHudCollisionOffset());
  }

  private renderPhoneShareBar(): void {
    if (!this.phoneShareBarEl) return;
    const info = this.mobileShareInfo;
    const origin = info?.address ? (info.origin ?? `http://${info.address}`) : null;
    if (!origin) {
      if (this.lastPhoneShareBarKey === '' && this.phoneShareBarEl.hidden) return;
      this.lastPhoneShareBarKey = '';
      this.phoneShareBarEl.hidden = true;
      this.phoneShareBarEl.innerHTML = '';
      this.updateTopHudCollisionOffset();
      return;
    }
    const barKey = `${origin}|${info?.paired ? 1 : 0}|${getResolvedLocale()}`;
    if (barKey === this.lastPhoneShareBarKey && !this.phoneShareBarEl.hidden) return;
    this.lastPhoneShareBarKey = barKey;
    const addrTip = `${origin} · ${t('run.shareBarTip')}`;
    this.phoneShareBarEl.hidden = false;
    this.phoneShareBarEl.innerHTML = `
      <button type="button" class="phone-share-addr" id="btnPhoneShareAddr" title="${escapeHtml(addrTip)}">
        <span class="phone-share-dot ${info?.paired ? 'is-paired' : ''}" aria-hidden="true"></span>
        ${iconHtml('monitor', 14)}
        <span class="phone-share-url">${escapeHtml(origin)}</span>
      </button>
      <button type="button" class="phone-share-stop" id="btnPhoneShareStop" title="${escapeHtml(t('run.stop'))}">${escapeHtml(t('run.stop'))}</button>
    `;
    this.phoneShareBarEl.querySelector('#btnPhoneShareAddr')?.addEventListener('click', () => {
      if (this.sidebarCollapsed) {
        this.setSidebarCollapsed(false);
      }
      this.collection.openPhone();
    });
    this.phoneShareBarEl.querySelector('#btnPhoneShareStop')?.addEventListener('click', () => {
      void this.collection.stopShare();
    });
    requestAnimationFrame(() => this.updateTopHudCollisionOffset());
  }

  private updateTopHudCollisionOffset(): void {
    if (!this.mapStageEl || !this.quickFilterBarEl || !this.topHudStackEl) return;
    const shareVisible = Boolean(this.phoneShareBarEl && !this.phoneShareBarEl.hidden);
    const shareRect = shareVisible ? this.phoneShareBarEl.getBoundingClientRect() : null;
    const hasShare = Boolean(shareRect && shareRect.width > 0 && shareRect.height > 0);
    const shareBlockH = hasShare ? Math.ceil(shareRect!.height + 8) : 0;
    this.mapStageEl.style.setProperty('--share-bar-h', `${shareBlockH}px`);

    const qfVisible = !this.quickFilterBarEl.hidden;
    const qfRect = qfVisible ? this.quickFilterBarEl.getBoundingClientRect() : null;
    const hasQf = Boolean(qfRect && qfRect.width > 0 && qfRect.height > 0);

    // If QuickFilterBar and top-right PhoneShareBar would overlap horizontally, drop QuickFilterBar below PhoneShareBar.
    const qfExtraY =
      hasShare && hasQf && qfRect!.right + 10 > shareRect!.left ? shareBlockH : 0;
    this.mapStageEl.style.setProperty('--qf-extra-y', `${qfExtraY}px`);

    const hudRect = this.topHudStackEl.getBoundingClientRect();
    if ((!hasQf && !hasShare) || hudRect.width <= 0) {
      this.mapStageEl.style.setProperty('--top-hud-extra-y', '0px');
      return;
    }
    // Check horizontal overlap between QuickFilterBar / PhoneShareBar and EVERY visible topHudStack child
    // (respecting left-aligned #floorBar vs centered #activeNavBar / #poseUnavailableToast / #statusBanner)
    let extraY = 0;
    let hasVisibleChild = false;
    const children = this.topHudStackEl.children;
    const checkOverlap = (childLeft: number, childRight: number) => {
      if (hasQf && qfRect!.right + 10 > childLeft && qfRect!.left < childRight + 10) {
        extraY = Math.max(extraY, Math.ceil(qfExtraY + qfRect!.height + 8));
      }
      if (hasShare && shareRect!.left - 10 < childRight && shareRect!.right + 10 > childLeft) {
        extraY = Math.max(extraY, shareBlockH);
      }
    };
    for (let i = 0; i < children.length; i++) {
      const el = children[i] as HTMLElement;
      if (el.hidden) continue;
      if (el.id === 'statusBanner' && !el.classList.contains('show')) continue;
      const r = el.getBoundingClientRect();
      if (r.width <= 0) continue;
      hasVisibleChild = true;
      const isLeftAligned = el.id === 'floorBar';
      const childLeft = isLeftAligned
        ? hudRect.left
        : hudRect.left + Math.max(0, (hudRect.width - r.width) / 2);
      checkOverlap(childLeft, childLeft + r.width);
    }
    if (!hasVisibleChild) {
      const defaultChildW = Math.min(360, hudRect.width);
      const centeredLeft = hudRect.left + Math.max(0, (hudRect.width - defaultChildW) / 2);
      checkOverlap(centeredLeft, centeredLeft + defaultChildW);
    }
    this.mapStageEl.style.setProperty('--top-hud-extra-y', `${extraY}px`);
  }

  private applyNavigationState(nav: NavigationStatePayload): void {
    const sig = JSON.stringify(nav);
    if (sig === this.lastAppliedNavSig) {
      return;
    }
    this.lastAppliedNavSig = sig;
    this.navigationState = nav;
    this.mapCanvas.setNavigationState(nav);
    this.renderActiveNavBar();
    this.renderToolbar();
    this.renderDetail();
  }

  private renderActiveNavBar(): void {
    const nav = this.navigationState;
    if (!nav.active || !nav.markerId || !nav.name) {
      if (this.lastActiveNavBarKey === 'none' && this.activeNavBarEl.hidden) {
        return;
      }
      this.lastActiveNavBarKey = 'none';
      this.appShell.classList.remove('has-active-nav-bar');
      this.activeNavBarEl.hidden = true;
      this.activeNavBarEl.innerHTML = '';
      this.updateTopHudCollisionOffset();
      return;
    }
    const loc = getResolvedLocale();
    const returning = nav.stageSubtext === '返回地表后继续追踪';
    const r = this.activeRoute && this.activeRoute.running && this.activeRoute.remaining.length > 0 ? this.activeRoute : null;
    const rKey = r ? `${r.remaining.length}:${r.meters}` : '';
    const navKey = `${loc}|${nav.markerId}|${nav.name}|${nav.stage}|${returning}|${nav.floorLabel ?? ''}|${nav.passwords[0] ?? ''}|${rKey}`;
    if (navKey === this.lastActiveNavBarKey && !this.activeNavBarEl.hidden) {
      return;
    }
    this.lastActiveNavBarKey = navKey;
    this.appShell.classList.add('has-active-nav-bar');
    this.activeNavBarEl.hidden = false;
    const localizedNavName = localizeMarkerName(
      nav.name,
      nav.itemId ?? '',
      nav.region ?? '',
      loc,
      null,
    );
    const locFloor = nav.floorLabel ? localizeFloor(nav.floorLabel, loc) : '';
    const stageText = returning ? t('hud.stageReturnSurface') :
      nav.stage === 'to_sewer_entry'
        ? t('hud.stageToSewer')
        : nav.stage === 'switch_floor'
          ? nav.targetKind === 'surface'
            ? t('hud.stageReturnSurface')
            : t('hud.stageSwitchFloor', { floor: locFloor || nav.stageLabel })
          : '';
    const routePill = r
      ? `<span class="active-nav-route-pill">${iconHtml('route', 12)}<span>${escapeHtml(t('hud.routeRemain', { count: r.remaining.length }))}</span></span>`
      : '';
    const stagePill =
      stageText
        ? `<span class="active-nav-stage">${escapeHtml(stageText)}</span>`
        : '';
    const pwdPill =
      nav.passwords.length > 0
        ? `<span class="active-nav-pwd">${iconHtml('keyRound', 12)}<span>${escapeHtml(nav.passwords[0])}</span></span>`
        : '';
    this.activeNavBarEl.innerHTML = `
      <button type="button" class="active-nav-main" id="btnJumpActiveNav" title="${escapeHtml(t('map.activeNavJumpTip'))}">
        <span class="active-nav-ico">${iconHtml('navigation', 14)}</span>
        ${routePill}
        <span class="active-nav-kicker">${escapeHtml(t('hud.stageDirect'))}</span>
        <span class="active-nav-name">${escapeHtml(localizedNavName)}</span>
        ${stagePill}
        ${pwdPill}
      </button>
      <div class="active-nav-actions">
        <button type="button" class="tb-btn active-nav-btn" id="btnSkipActiveNav" title="${escapeHtml(t('map.activeNavSkipTip'))}">
          ${iconHtml('skipForward', 13)}<span>${escapeHtml(t('map.skipNext'))}</span>
        </button>
        <button type="button" class="tb-btn active-nav-btn" id="btnCancelActiveNav" title="${escapeHtml(t('map.activeNavCancelTip'))}">
          ${iconHtml('x', 13)}<span>${escapeHtml(t('map.cancelTrack'))}</span>
        </button>
      </div>
    `;
    this.activeNavBarEl.querySelector('#btnJumpActiveNav')?.addEventListener('click', () => {
      if (!nav.markerId) return;
      const m = this.markerById.get(nav.markerId);
      if (m) {
        this.mapCanvas.flyToMarker(m);
      }
    });
    this.activeNavBarEl.querySelector('#btnSkipActiveNav')?.addEventListener('click', () => {
      void this.skipNavigationTarget();
    });
    requestAnimationFrame(() => this.updateTopHudCollisionOffset());
    this.activeNavBarEl.querySelector('#btnCancelActiveNav')?.addEventListener('click', () => {
      void this.clearNavigationTarget();
    });
    this.updateTopHudCollisionOffset();
  }

  private async findNearestCollectible(): Promise<void> {
    if (!this.pack) return;
    try {
      const nav = await invoke<NavigationStatePayload>('find_nearest_collectible');
      this.applyNavigationState(nav);
      if (nav.active && nav.markerId) {
        const m = this.markerById.get(nav.markerId);
        if (m) {
          this.mapCanvas.flyToMarker(m);
        }
        const loc = getResolvedLocale();
        const displayName = localizeMarkerName(
          nav.name ?? nav.markerId,
          nav.itemId ?? '',
          nav.region ?? '',
          loc,
          m?.title,
        );
        const locRegion = nav.region ? localizeDistrict(nav.region, loc) : '';
        const regionStr =
          locRegion && !displayName.includes(locRegion) ? ` (${locRegion})` : '';
        this.showStatusBanner(t('toast.pinnedNearest', { name: `${displayName}${regionStr}` }));
      } else {
        this.showStatusBanner(t('toast.noUncollected'));
      }
    } catch (err) {
      this.showStatusBanner(String(err));
    }
  }

  private async pinNavigationTarget(marker: MarkerRecord): Promise<void> {
    try {
      const nav = await invoke<NavigationStatePayload>('pin_navigation_target', {
        markerId: marker.id,
      });
      this.applyNavigationState(nav);
      const displayName = localizeMarkerName(
        marker.name,
        marker.itemId,
        marker.resolvedRegion,
        getResolvedLocale(),
        marker.title,
      );
      this.showStatusBanner(t('toast.navStarted', { name: displayName }));
    } catch (err) {
      this.showStatusBanner(String(err));
    }
  }

  private async skipNavigationTarget(): Promise<void> {
    try {
      const nav = await invoke<NavigationStatePayload>('skip_navigation_target');
      this.applyNavigationState(nav);
      if (nav.active && nav.markerId) {
        const m = this.markerById.get(nav.markerId);
        if (m) {
          this.mapCanvas.flyToMarker(m);
        }
        const displayName = localizeMarkerName(
          nav.name ?? nav.markerId,
          nav.itemId ?? '',
          nav.region ?? '',
          getResolvedLocale(),
          m?.title,
        );
        this.showStatusBanner(t('toast.navSwitched', { name: displayName }));
      } else {
        this.showStatusBanner(t('toast.navNoMore'));
      }
    } catch (err) {
      this.showStatusBanner(String(err));
    }
  }

  private async clearNavigationTarget(): Promise<void> {
    try {
      const nav = await invoke<NavigationStatePayload>('clear_navigation_target');
      this.applyNavigationState(nav);
      this.showStatusBanner(t('toast.navCanceled'));
    } catch (err) {
      this.showStatusBanner(String(err));
    }
  }

  private async setMarkerDeferred(markerId: string, deferred: boolean, reason: string): Promise<void> {
    try {
      const summary = await invoke<ProgressSummary>('set_marker_deferred', {
        id: markerId,
        deferred,
        reason: deferred ? reason : null,
      });
      const progressChanged = this.applyProgress(summary);
      if (!deferred && this.config.onlyDeferred && Object.keys(this.progress.deferred).length === 0) {
        await this.patchConfig({ onlyDeferred: false });
      }
      if (progressChanged) {
        this.renderAll();
      }
      if (deferred) {
        const locReason = reason ? ` (${localizeDeferredReason(reason, getResolvedLocale())})` : '';
        this.showStatusBanner(t('toast.deferredSet', { reason: locReason }));
      } else {
        this.showStatusBanner(t('toast.deferredCleared'));
      }
    } catch (err) {
      this.showStatusBanner(String(err));
    }
  }

  private async toggleSingleMarkerDeferred(marker: MarkerRecord): Promise<void> {
    if (this.collectedSet.has(marker.id)) {
      this.showStatusBanner(t('toast.alreadyCollectedDefer'));
      return;
    }
    const isDeferred = marker.id in this.progress.deferred;
    await this.setMarkerDeferred(marker.id, !isDeferred, '');
  }

  private showStatusBanner(msg: string): void {
    const overModal = this.modalVisible || this.diagnosticModal?.isVisible();
    if (overModal) {
      this.statusBannerEl.classList.remove('show');
      this.modalToastBannerEl.textContent = msg;
      this.modalToastBannerEl.classList.add('show');
    } else {
      this.modalToastBannerEl.classList.remove('show');
      this.statusBannerEl.textContent = msg;
      this.statusBannerEl.classList.add('show');
      this.updateTopHudCollisionOffset();
    }
    if (this.statusTimer) window.clearTimeout(this.statusTimer);
    this.statusTimer = window.setTimeout(() => {
      this.statusBannerEl.classList.remove('show');
      this.modalToastBannerEl.classList.remove('show');
    }, 3000);
  }

  private showUndoToast(text: string, onUndo: () => Promise<void>): void {
    if (this.undoCloseTimer !== null) {
      window.clearTimeout(this.undoCloseTimer);
      this.undoCloseTimer = null;
    }
    // Yield bottom HUD lane cleanly if star nudge is open so the two toasts never stack
    if (this.starNudgeEl && !this.starNudgeEl.hidden && !this.selftestMode) {
      this.starNudgeDeferred = true;
      this.hideStarNudgeToast();
    }
    this.undoToastEl.classList.remove('is-closing');
    this.undoToastEl.hidden = false;
    this.appShell.classList.add('has-undo-toast');
    this.undoToastEl.classList.remove('is-open');
    void this.undoToastEl.offsetWidth;
    this.undoToastEl.classList.add('is-open');
    this.undoToastEl.innerHTML = `
      <span>${escapeHtml(text)}</span>
      <button type="button" class="tb-btn primary" id="btnUndoAction">${escapeHtml(t('map.undoBtn'))}</button>
    `;
    const hideToast = () => {
      if (this.undoToastEl.hidden) return;
      this.appShell.classList.remove('has-undo-toast');
      if (this.selftestMode) {
        this.undoToastEl.classList.remove('is-open', 'is-closing');
        this.undoToastEl.hidden = true;
        return;
      }
      this.undoToastEl.classList.remove('is-open');
      this.undoToastEl.classList.add('is-closing');
      this.undoCloseTimer = window.setTimeout(() => {
        this.undoToastEl.classList.remove('is-closing');
        this.undoToastEl.hidden = true;
        this.undoCloseTimer = null;
        this.resumeDeferredStarNudge(600);
      }, 170);
    };
    this.undoToastEl.querySelector('#btnUndoAction')?.addEventListener('click', () => {
      hideToast();
      if (this.undoTimer) window.clearTimeout(this.undoTimer);
      void onUndo();
    });
    if (this.undoTimer) window.clearTimeout(this.undoTimer);
    this.undoTimer = window.setTimeout(() => {
      hideToast();
    }, 5200);
  }

  private openProjectGithub(showThanks: boolean): void {
    void invoke('open_project_github')
      .then(() => {
        if (showThanks) {
          this.showStatusBanner(t('toast.thanksForStar'));
        }
      })
      .catch((err) => {
        this.showStatusBanner(t('toast.openGithubFailed', { err: String(err) }));
      });
  }

  private hasSeenStarMilestone(): boolean {
    if (
      this.localSeenGuideIds.has(SilverPalaceApp.STAR_MILESTONE_GUIDE_ID) ||
      (this.config.seenGuideIds ?? []).includes(SilverPalaceApp.STAR_MILESTONE_GUIDE_ID)
    ) {
      return true;
    }
    try {
      return window.localStorage.getItem(SilverPalaceApp.STAR_MILESTONE_STORAGE_KEY) === '1';
    } catch {
      return false;
    }
  }

  private markStarMilestoneSeen(): void {
    try {
      window.localStorage.setItem(SilverPalaceApp.STAR_MILESTONE_STORAGE_KEY, '1');
    } catch {
      // ignore storage errors in restricted webviews
    }
    this.persistSeenGuideIds([SilverPalaceApp.STAR_MILESTONE_GUIDE_ID]);
  }

  private isStarNudgeBlockedByUi(): boolean {
    return (
      this.modalVisible ||
      this.miniPillMode ||
      Boolean(this.diagnosticModal?.isVisible()) ||
      Boolean(this.whatsNewModal?.isVisible()) ||
      Boolean(this.featureGuide?.isVisible()) ||
      !this.lightboxEl.hidden ||
      !this.undoToastEl.hidden ||
      !this.boxBarEl.hidden
    );
  }

  private resumeDeferredStarNudge(delayMs = 1000): void {
    if (!this.starNudgeDeferred) return;
    this.maybeScheduleStarMilestoneNudge(delayMs);
  }

  private maybeScheduleStarMilestoneNudge(delayMs = 5600): void {
    if (this.selftestMode || this.hasSeenStarMilestone()) {
      this.starNudgeDeferred = false;
      return;
    }
    if (
      this.collectedSet.size < SilverPalaceApp.STAR_MILESTONE_COUNT ||
      this.sessionMarkedIds.size < SilverPalaceApp.STAR_MILESTONE_SESSION_MIN
    ) {
      return;
    }
    if (!this.starNudgeEl || !this.starNudgeEl.hidden || this.starNudgeDelayTimer !== null) {
      return;
    }
    this.starNudgeDelayTimer = window.setTimeout(() => {
      this.starNudgeDelayTimer = null;
      if (
        this.selftestMode ||
        this.hasSeenStarMilestone() ||
        this.collectedSet.size < SilverPalaceApp.STAR_MILESTONE_COUNT ||
        this.sessionMarkedIds.size < SilverPalaceApp.STAR_MILESTONE_SESSION_MIN
      ) {
        this.starNudgeDeferred = false;
        return;
      }
      if (this.isStarNudgeBlockedByUi()) {
        this.starNudgeDeferred = true;
        return;
      }
      this.starNudgeDeferred = false;
      this.showStarNudgeToast();
    }, delayMs);
  }

  private showStarNudgeToast(): void {
    if (this.starNudgeCloseTimer !== null) {
      window.clearTimeout(this.starNudgeCloseTimer);
      this.starNudgeCloseTimer = null;
    }
    this.renderStarNudgeContent();
    this.starNudgeEl.classList.remove('is-closing', 'is-open');
    this.starNudgeEl.hidden = false;
    void this.starNudgeEl.offsetWidth;
    this.starNudgeEl.classList.add('is-open');
  }

  private renderStarNudgeContent(): void {
    const shownCount = Math.max(this.collectedSet.size, SilverPalaceApp.STAR_MILESTONE_COUNT);
    this.starNudgeEl.innerHTML = `
      <div class="star-nudge-main">
        <span class="star-nudge-icon">${iconHtml('star', 15)}</span>
        <span class="star-nudge-text">${escapeHtml(t('starNudge.message', { count: shownCount }))}</span>
      </div>
      <div class="star-nudge-actions">
        <button type="button" class="tb-btn primary" id="btnStarNudgeOpen">
          ${iconHtml('star', 13)}
          <span>${escapeHtml(t('starNudge.action'))}</span>
        </button>
        <button type="button" class="tb-btn" id="btnStarNudgeDismiss">${escapeHtml(t('starNudge.dismiss'))}</button>
      </div>
    `;
    this.starNudgeEl.querySelector('#btnStarNudgeOpen')?.addEventListener('click', () => {
      this.starNudgeDeferred = false;
      this.markStarMilestoneSeen();
      this.hideStarNudgeToast();
      this.openProjectGithub(true);
    });
    this.starNudgeEl.querySelector('#btnStarNudgeDismiss')?.addEventListener('click', () => {
      this.starNudgeDeferred = false;
      this.markStarMilestoneSeen();
      this.hideStarNudgeToast();
    });
  }

  private hideStarNudgeToast(): void {
    if (!this.starNudgeEl || this.starNudgeEl.hidden) return;
    if (this.starNudgeCloseTimer !== null) {
      window.clearTimeout(this.starNudgeCloseTimer);
      this.starNudgeCloseTimer = null;
    }
    if (this.selftestMode) {
      this.starNudgeEl.classList.remove('is-open', 'is-closing');
      this.starNudgeEl.hidden = true;
      return;
    }
    this.starNudgeEl.classList.remove('is-open');
    this.starNudgeEl.classList.add('is-closing');
    this.starNudgeCloseTimer = window.setTimeout(() => {
      this.starNudgeEl.classList.remove('is-closing');
      this.starNudgeEl.hidden = true;
      this.starNudgeCloseTimer = null;
    }, 170);
  }

  private renderBoxSelectBar(): void {
    if (this.boxCloseTimer !== null) {
      window.clearTimeout(this.boxCloseTimer);
      this.boxCloseTimer = null;
    }
    if (this.boxSelectedIds.length === 0) {
      this.appShell.classList.remove('has-box-bar');
      if (this.boxBarEl.hidden) {
        this.boxBarEl.innerHTML = '';
        return;
      }
      if (this.selftestMode) {
        this.boxBarEl.classList.remove('is-open', 'is-closing');
        this.boxBarEl.hidden = true;
        this.boxBarEl.innerHTML = '';
        return;
      }
      this.boxBarEl.classList.remove('is-open');
      this.boxBarEl.classList.add('is-closing');
      this.boxCloseTimer = window.setTimeout(() => {
        this.boxBarEl.classList.remove('is-closing');
        this.boxBarEl.hidden = true;
        this.boxBarEl.innerHTML = '';
        this.boxCloseTimer = null;
        this.resumeDeferredStarNudge(800);
      }, 160);
      return;
    }
    if (this.starNudgeEl && !this.starNudgeEl.hidden && !this.selftestMode) {
      this.starNudgeDeferred = true;
      this.hideStarNudgeToast();
    }
    const count = this.boxSelectedIds.length;
    this.appShell.classList.add('has-box-bar');
    const wasHidden = this.boxBarEl.hidden || this.boxBarEl.classList.contains('is-closing');
    this.boxBarEl.classList.remove('is-closing');
    this.boxBarEl.hidden = false;
    if (wasHidden) {
      this.boxBarEl.classList.remove('is-open');
      void this.boxBarEl.offsetWidth;
      this.boxBarEl.classList.add('is-open');
    }
    this.boxBarEl.innerHTML = `
      <span>${escapeHtml(t('map.boxSelectCount', { count }))}</span>
      <button type="button" class="tb-btn primary" id="btnConfirmBox">${escapeHtml(t('map.boxSelectMarkAll'))}</button>
      <button type="button" class="tb-btn" id="btnCancelBox">${escapeHtml(t('map.clearBoxSelect'))}</button>
    `;
    this.boxBarEl.querySelector('#btnConfirmBox')?.addEventListener('click', () => {
      void this.batchMarkCollected(
        [...this.boxSelectedIds],
        t('toast.batchMarked', { count }),
        'batch_box',
      );
    });
    this.boxBarEl.querySelector('#btnCancelBox')?.addEventListener('click', () => {
      this.boxSelectedIds = [];
      this.renderBoxSelectBar();
    });
  }

  private renderFloorBar(): void {
    if (this.floorCloseTimer !== null) {
      window.clearTimeout(this.floorCloseTimer);
      this.floorCloseTimer = null;
    }
    const hideFloorBar = () => {
      this.lastFloorBarKey = 'none';
      this.appShell.classList.remove('has-floor-bar');
      if (this.floorBarEl.hidden) {
        this.floorBarEl.innerHTML = '';
        return;
      }
      if (this.selftestMode) {
        this.floorBarEl.classList.remove('is-open', 'is-closing');
        this.floorBarEl.hidden = true;
        this.floorBarEl.innerHTML = '';
        return;
      }
      this.floorBarEl.classList.remove('is-open');
      this.floorBarEl.classList.add('is-closing');
      this.floorCloseTimer = window.setTimeout(() => {
        this.floorBarEl.classList.remove('is-closing');
        this.floorBarEl.hidden = true;
        this.floorBarEl.innerHTML = '';
        this.floorCloseTimer = null;
      }, 160);
    };

    if (!this.pack || this.activeView.kind !== 'indoor') {
      hideFloorBar();
      return;
    }
    const sc = this.pack.indoor.scenes.find(
      (s) => s.id === (this.activeView as { sceneId: string }).sceneId,
    );
    if (!sc) {
      hideFloorBar();
      return;
    }
    const loc = getResolvedLocale();
    const curFloorId = this.activeView.floorId;
    const floorBarKey = `${loc}|${sc.id}|${curFloorId}|${sc.floors.map((f) => f.id).join(',')}`;
    if (floorBarKey === this.lastFloorBarKey && !this.floorBarEl.hidden && !this.floorBarEl.classList.contains('is-closing')) {
      return;
    }
    this.lastFloorBarKey = floorBarKey;
    this.appShell.classList.add('has-floor-bar');
    const wasHidden = this.floorBarEl.hidden || this.floorBarEl.classList.contains('is-closing');
    this.floorBarEl.classList.remove('is-closing');
    this.floorBarEl.hidden = false;
    if (wasHidden) {
      this.floorBarEl.classList.remove('is-open');
      void this.floorBarEl.offsetWidth;
      this.floorBarEl.classList.add('is-open');
    }
    const scLabel = localizeSewerScene(sc.id, sc.name, loc);
    this.floorBarEl.innerHTML = `
      <button type="button" class="tb-btn" id="btnBackSurface">${escapeHtml(t('map.returnSurface'))}</button>
      <span class="floor-bar-title">${escapeHtml(scLabel)}</span>
      <div class="floor-buttons">${sc.floors
        .map(
          (f) =>
            `<button type="button" class="tb-btn ${f.id === curFloorId ? 'primary' : ''}" data-floor-id="${escapeHtml(f.id)}">${escapeHtml(localizeFloor(f.label, loc))}</button>`,
        )
        .join('')}</div>
    `;
    this.floorBarEl.querySelector('#btnBackSurface')?.addEventListener('click', () => {
      this.mapCanvas.setView({ kind: 'surface' }, true, true);
    });
    this.floorBarEl.querySelectorAll<HTMLButtonElement>('[data-floor-id]').forEach((btn) => {
      btn.addEventListener('click', () => {
        const fid = btn.dataset.floorId;
        if (fid) {
          this.mapCanvas.setView({ kind: 'indoor', sceneId: sc.id, floorId: fid }, true, true);
        }
      });
    });
    this.updateTopHudCollisionOffset();
  }

  private syncMapState(): void {
    this.collection?.update(this.pack, this.progress, this.collectedSet, this.hiddenItemSet,
      this.elevationFilter, this.onlyWithPassword, this.config.onlyDeferred, this.searchQuery.trim() ? this.searchMatchIdSet : null);
    this.mapCanvas.setDeferredState(this.progress.deferred, this.config.onlyDeferred);
    this.mapCanvas.updateState({
      collectedIds: this.collectedSet,
      hiddenItemIds: this.hiddenItemSet,
      hideCollected: this.config.hideCollected,
      elevationOverrides: this.progress.elevationOverrides,
      customNotes: this.progress.notes,
      showElevationBadges: this.config.showElevationBadges,
      elevationFilter: this.elevationFilter,
      onlyWithPassword: this.onlyWithPassword,
      searchQuery: this.searchQuery,
      searchMatchIdSet: this.searchQuery.trim() ? this.searchMatchIdSet : null,
      selectedId: this.selectedMarker?.id ?? null,
    });
  }

  private renderToolbar(): void {
    this.toolbar.render({
      config: this.config,
      pack: this.pack,
      collectedIds: this.collectedSet,
      elevationOverrides: this.progress.elevationOverrides,
      activeView: this.activeView,
      searchQuery: this.searchQuery,
      searchMatches: this.searchMatches,
      activeSearchIndex: this.activeSearchIndex,
      visionReady: this.visionReady,
      syncing: this.syncing,
      followLocked: this.followLocked,
      hasPlayerPose: this.hasPlayerPose,
      hasActiveNav: this.navigationState.active,
      isMaximized: this.isMaximized,
      sidebarCollapsed: this.sidebarCollapsed,
      updateStatus: this.updateStatus,
      packUpdateStatus: this.packUpdateStatus,
      suppressAutoUpdatePopovers:
        this.miniPillMode ||
        this.modalVisible ||
        Boolean(this.diagnosticModal?.isVisible()) ||
        Boolean(this.whatsNewModal?.isVisible()) ||
        this.featureGuide?.isVisible(),
    });
  }

  private renderSidebar(): void {
    if (this.sidebarCollapsed && this.pack) {
      this.sidebarDirty = true;
      return;
    }
    this.sidebarDirty = false;
    this.sidebar.render({
      pack: this.pack,
      collectedIds: this.collectedSet,
      hiddenItemIds: this.hiddenItemSet,
      deferredMap: this.progress.deferred,
      onlyDeferred: this.config.onlyDeferred,
      elevationFilter: this.elevationFilter,
      onlyWithPassword: this.onlyWithPassword,
      customPresets: this.config.customFilterPresets ?? [],
    });
  }

  private renderDetail(): void {
    this.appShell.classList.toggle('has-detail-open', Boolean(this.selectedMarker));
    const itemLabel = this.selectedMarker
      ? this.itemLabelById.get(this.selectedMarker.itemId)
      : undefined;
    const selId = this.selectedMarker?.id ?? null;
    this.detailPopover.render({
      marker: this.selectedMarker,
      siblings: this.selectedSiblings,
      collectedSet: this.collectedSet,
      elevationOverrides: this.progress.elevationOverrides,
      isPinned: Boolean(this.navigationState.active && selId && this.navigationState.markerId === selId),
      isDeferred: Boolean(selId && selId in this.progress.deferred),
      deferredReason: selId ? (this.progress.deferred[selId] ?? '') : '',
      customNote: selId ? this.progress.notes[selId] : undefined,
      itemLabel,
      instant: this.selftestMode,
    });
  }

  private async refreshDiagnosticSummary(): Promise<void> {
    try {
      this.diagnosticSnapshot = await invoke<TrackingDiagnosticSnapshot>('get_tracking_diagnostics');
      if (this.modalVisible) {
        this.renderModal();
        if (this.featureGuide.isVisible() && this.activeGuideKind === 'calibration_entry') {
          requestAnimationFrame(() => {
            if (this.featureGuide.isVisible() && this.activeGuideKind === 'calibration_entry') {
              this.featureGuide.reposition();
            }
          });
        }
      }
    } catch {
      // ignore
    }
  }

  private async ensureDiagnosticModal(): Promise<DiagnosticCalibrationModal> {
    if (this.diagnosticModal) return this.diagnosticModal;
    const { DiagnosticCalibrationModal } = await import('./components/DiagnosticCalibrationModal');
    if (!this.diagnosticModal) {
      this.diagnosticModal = new DiagnosticCalibrationModal(this.diagnosticModalHostEl, {
        onClose: () => {
          this.handleDiagnosticModalClose();
        },
        onChangeCaptureBackend: async (mode) => {
          await this.changeCaptureBackend(mode);
        },
        onConfigUpdated: (cfg) => {
          this.config = cfg;
          if (this.modalVisible) {
            this.renderModal();
          }
        },
        onCalibrationSaved: (cfg, bucket) => {
          this.config = cfg;
          this.calibrationSavedInCurrentOpen = true;
          if (this.modalVisible) {
            this.renderModal();
          }
          if (this.calibrationOnboardingPending) {
            this.calibrationOnboardingPending = false;
            this.clearGuideChainTimer();
            if (this.featureGuide.isVisible() && this.activeGuideKind === 'calibration') {
              this.featureGuide.skip(true);
            }
            this.diagnosticModal?.close(this.selftestMode);
            this.renderToolbar();
            this.showStatusBanner(t('toast.calibSavedOnboarding', { bucket }));
          } else {
            this.showStatusBanner(t('diag.savedNotice', { bucket }));
          }
        },
        onOpenGuide: () => {
          this.openCalibrationGuide();
        },
        onRendered: () => {
          if (this.featureGuide.isVisible() && this.activeGuideKind === 'calibration') {
            requestAnimationFrame(() => {
              if (this.featureGuide.isVisible() && this.activeGuideKind === 'calibration') {
                this.featureGuide.reposition();
              }
            });
          }
        },
        onNotice: (msg) => {
          this.showStatusBanner(msg);
        },
      });
    }
    return this.diagnosticModal;
  }

  private handleDiagnosticModalClose(): void {
    this.clearGuideChainTimer();
    if (this.featureGuide.isVisible() && this.activeGuideKind === 'calibration') {
      this.featureGuide.skip(true);
    }
    const wasOnboarding = this.calibrationOnboardingPending;
    const savedInOpen = this.calibrationSavedInCurrentOpen;
    this.calibrationOnboardingPending = false;
    this.calibrationSavedInCurrentOpen = false;
    this.diagnosticModal?.close(this.selftestMode);
    if (this.modalVisible) {
      void this.refreshDiagnosticSummary();
    } else {
      this.renderToolbar();
      this.resumeDeferredStarNudge(1200);
    }

    if (wasOnboarding && !savedInOpen && !this.config.minimapCalibrationCompleted) {
      if (this.selftestMode) {
        if (getUnseenCalibrationEntryGuideSteps(this.config.seenGuideIds ?? []).length > 0) {
          this.openCalibrationEntryGuide();
        }
      } else {
        this.dismissAllOnboardingGuides();
        this.showStatusBanner(t('toast.calibEntryDone'));
      }
    }
  }

  private openDiagnosticModal(opts?: { onboarding?: boolean; replayGuide?: boolean }): void {
    this.clearGuideChainTimer();
    if (this.guideAutoTimer !== null) {
      window.clearTimeout(this.guideAutoTimer);
      this.guideAutoTimer = null;
    }
    this.toolbar.dismissOpenPopovers();
    const isOnboarding = Boolean(opts?.onboarding);
    this.calibrationOnboardingPending = isOnboarding;
    this.calibrationSavedInCurrentOpen = false;

    void this.ensureDiagnosticModal().then((modal) => {
      if (this.miniPillMode || this.featureGuide.isVisible()) {
        this.calibrationOnboardingPending = false;
        return;
      }
      modal.open(this.config);
      const shouldShowGuide =
        Boolean(opts?.replayGuide) ||
        (isOnboarding && getUnseenCalibrationGuideSteps(this.config.seenGuideIds ?? []).length > 0);
      if (!shouldShowGuide) return;
      if (this.selftestMode) {
        this.openCalibrationGuide();
      } else {
        // Wait for the modal card entrance animation (240ms spModalRise) to finish so spotlight coordinates are pixel-exact
        this.guideChainTimer = window.setTimeout(() => {
          this.guideChainTimer = null;
          if (this.diagnosticModal?.isVisible() && !this.featureGuide.isVisible()) {
            this.openCalibrationGuide();
          }
        }, 270);
      }
    });
  }

  private async changeCaptureBackend(mode: CaptureBackendMode): Promise<void> {
    await this.patchConfig({ captureBackend: mode });
    this.diagnosticModal?.syncBackendConfig(mode);
    const labels: Record<CaptureBackendMode, string> = {
      auto: t('settings.captureAuto'),
      gdi: t('settings.captureGdi'),
      wgc: t('settings.captureWgc'),
    };
    this.showStatusBanner(t('toast.backendSwitched', { label: labels[mode] }));
    await this.refreshDiagnosticSummary();
  }

  private renderModal(): void {
    this.setupModal.render({
      visible: this.modalVisible,
      config: this.config,
      pack: this.pack,
      progress: this.progress,
      elevationFilter: this.elevationFilter,
      isUndergroundView: this.activeView.kind === 'indoor',
      downloading: this.downloading || this.installingPackUpdate,
      downloadProgress: this.downloadProgress,
      packUpdateStatus: this.packUpdateStatus,
      updateStatus: this.updateStatus,
      diagnostic: this.diagnosticSnapshot,
      errorMessage: this.modalError,
      hotkeyWarning: this.hotkeyWarning,
      hudHotkeyWarning: this.hudHotkeyWarning,
      instant: this.selftestMode,
    });
    this.renderEmptyState();
  }

  private updateEmptyStateProgressInPlace(progress: DownloadProgress): boolean {
    if (!this.mapEmptyStateEl || this.mapEmptyStateEl.hidden) return false;
    const stageEl = this.mapEmptyStateEl.querySelector<HTMLElement>('#emptyStateDlStage');
    const pctEl = this.mapEmptyStateEl.querySelector<HTMLElement>('#emptyStateDlPct');
    const fillEl = this.mapEmptyStateEl.querySelector<HTMLElement>('#emptyStateDlFill');
    if (!stageEl || !pctEl || !fillEl) return false;
    const pct = progress.total > 0 ? Math.round((progress.current / progress.total) * 100) : 0;
    stageEl.textContent = progress.file ? `${progress.stage} · ${progress.file}` : progress.stage;
    pctEl.textContent = `${pct}%`;
    fillEl.style.width = `${pct}%`;
    return true;
  }

  private renderEmptyState(): void {
    if (!this.mapEmptyStateEl) return;
    const hasValidPack = Boolean(this.pack && this.pack.totalMarkers > 0);
    if (hasValidPack || this.modalVisible) {
      this.mapEmptyStateEl.hidden = true;
      this.mapEmptyStateEl.innerHTML = '';
      return;
    }

    const busy =
      this.downloading ||
      this.packUpdateStatus.state === 'checking' ||
      this.packUpdateStatus.state === 'downloading';
    const errText =
      this.modalError ?? (this.packUpdateStatus.state === 'error' ? this.packUpdateStatus.error : null);
    const pct =
      this.downloadProgress && this.downloadProgress.total > 0
        ? Math.round((this.downloadProgress.current / this.downloadProgress.total) * 100)
        : this.packUpdateStatus.state === 'downloading'
          ? this.packUpdateStatus.progressPct
          : 0;

    let bodyHtml = '';
    if (busy) {
      const stageTxt =
        this.downloadProgress?.stage ??
        this.packUpdateStatus.stage ??
        t('settings.packChecking');
      const fileTxt = this.downloadProgress?.file ?? this.packUpdateStatus.file ?? '';
      bodyHtml = `
        <div class="empty-state-title">${escapeHtml(t('emptyState.downloadingTitle'))}</div>
        <div class="empty-state-desc">${escapeHtml(t('emptyState.downloadingDesc'))}</div>
        <div class="dl-progress-wrap empty-state-prog">
          <div class="dl-progress-meta">
            <span id="emptyStateDlStage">${escapeHtml(fileTxt ? `${stageTxt} · ${fileTxt}` : stageTxt)}</span>
            <span id="emptyStateDlPct">${pct}%</span>
          </div>
          <div class="progress-track"><div class="progress-fill" id="emptyStateDlFill" style="width:${pct}%"></div></div>
        </div>
        <div class="empty-state-actions">
          <button type="button" class="tb-btn" id="btnEmptyOpenSettings">${escapeHtml(t('emptyState.openSettings'))}</button>
        </div>
      `;
    } else if (errText) {
      bodyHtml = `
        <div class="empty-state-title">${escapeHtml(t('emptyState.errorTitle'))}</div>
        <div class="empty-state-desc is-error">${escapeHtml(errText)}</div>
        <div class="empty-state-actions">
          <button type="button" class="tb-btn primary" id="btnEmptyDownloadNow">${escapeHtml(t('emptyState.retryDownload'))}</button>
          <button type="button" class="tb-btn" id="btnEmptyOpenSettings">${escapeHtml(t('emptyState.openSettings'))}</button>
        </div>
      `;
    } else {
      bodyHtml = `
        <div class="empty-state-title">${escapeHtml(t('emptyState.title'))}</div>
        <div class="empty-state-desc">${escapeHtml(t('emptyState.desc'))}</div>
        <div class="empty-state-actions">
          <button type="button" class="tb-btn primary" id="btnEmptyDownloadNow">${escapeHtml(t('settings.downloadDataBtn'))}</button>
          <button type="button" class="tb-btn" id="btnEmptyOpenSettings">${escapeHtml(t('emptyState.openSettings'))}</button>
        </div>
      `;
    }

    this.mapEmptyStateEl.hidden = false;
    this.mapEmptyStateEl.innerHTML = `
      <div class="empty-state-card">
        <div class="empty-state-icon">${iconHtml('map', 22)}</div>
        ${bodyHtml}
      </div>
    `;
    this.mapEmptyStateEl.querySelector('#btnEmptyDownloadNow')?.addEventListener('click', () => {
      void this.downloadOnlinePack();
    });
    this.mapEmptyStateEl.querySelector('#btnEmptyOpenSettings')?.addEventListener('click', () => {
      this.toolbar.dismissOpenPopovers();
      this.setupModal.setActiveTab('data');
      this.modalVisible = true;
      this.autoOpenedModalForMissingPack = false;
      this.renderToolbar();
      this.renderEmptyState();
      this.renderModal();
    });
  }

  private renderAll(): void {
    this.renderToolbar();
    this.renderSidebar();
    this.renderQuickFilterBar();
    this.renderFloorBar();
    this.renderActiveNavBar();
    this.updateRecenterFab();
    this.syncMapState();
    this.renderDetail();
    this.renderEmptyState();
    this.renderModal();
  }
}

function createEmptyNavigationState(): NavigationStatePayload {
  return {
    active: false,
    markerId: null,
    itemId: null,
    name: null,
    region: null,
    elevationLevel: null,
    elevationShortLabel: null,
    passwords: [],
    targetKind: 'surface',
    sceneId: null,
    floorId: null,
    floorLabel: null,
    markerLatLng: null,
    effectiveKind: 'surface',
    effectiveLatLng: null,
    stage: 'direct',
    stageLabel: '',
    stageSubtext: null,
    distanceMeters: null,
    autoMode: false,
    entryId: null,
    entryImage: null,
    entrySceneName: null,
  };
}

function stripTrailingRegionSuffix(label: string, region: string): string {
  const cleanReg = region.trim();
  if (!cleanReg) return label;
  const trimmed = label.trim();
  for (const sep of [` - ${cleanReg}`, `-${cleanReg}`, ` (${cleanReg})`, `（${cleanReg}）`]) {
    if (trimmed.endsWith(sep) && trimmed.length > sep.length) {
      return trimmed.slice(0, -sep.length).trim();
    }
  }
  return trimmed;
}

function computeProgressSignature(summary: ProgressSummary): string {
  // Fast FNV-1a dual-32-bit structural digest: avoids allocating giant JSON strings on every mark
  let h1 = 0x811c9dc5;
  let h2 = 0x9e3779b9;
  const mixStr = (s: string) => {
    for (let i = 0; i < s.length; i++) {
      const ch = s.charCodeAt(i);
      h1 = Math.imul(h1 ^ ch, 0x01000193);
      h2 = Math.imul(h2 ^ (ch + i), 0x85ebca6b);
    }
    h1 = Math.imul(h1 ^ 0x1f, 0x01000193);
  };
  const mixNum = (n: number) => {
    h1 = Math.imul(h1 ^ n, 0x01000193);
    h2 = Math.imul(h2 ^ (n >>> 0), 0x85ebca6b);
  };

  mixStr(summary.storageStatus ?? 'normal');
  const ids = summary.collectedIds;
  mixNum(ids.length);
  for (let i = 0; i < ids.length; i++) mixStr(ids[i]);

  const noteKeys = Object.keys(summary.notes);
  mixNum(noteKeys.length);
  for (let i = 0; i < noteKeys.length; i++) {
    const k = noteKeys[i];
    mixStr(k);
    mixStr(summary.notes[k]);
  }

  const elevKeys = Object.keys(summary.elevationOverrides);
  mixNum(elevKeys.length);
  for (let i = 0; i < elevKeys.length; i++) {
    const k = elevKeys[i];
    mixStr(k);
    mixStr(summary.elevationOverrides[k]);
  }

  const defKeys = Object.keys(summary.deferred);
  mixNum(defKeys.length);
  for (let i = 0; i < defKeys.length; i++) {
    const k = defKeys[i];
    mixStr(k);
    mixStr(summary.deferred[k]);
  }

  const hist = summary.history;
  mixNum(hist.length);
  for (let i = 0; i < hist.length; i++) {
    const h = hist[i];
    mixNum(h.index);
    mixNum(h.count);
    mixNum(h.timestampMs);
    mixStr(h.reason);
  }

  return `${ids.length}:${noteKeys.length}:${elevKeys.length}:${defKeys.length}:${hist.length}:${(h1 >>> 0).toString(36)}_${(h2 >>> 0).toString(36)}`;
}

function escapeHtml(text: string): string {
  return text
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');
}
