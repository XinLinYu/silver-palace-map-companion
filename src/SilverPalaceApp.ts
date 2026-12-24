import 'leaflet/dist/leaflet.css';
import './styles.css';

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
  getUnseenCalibrationEntryGuideSteps,
  getUnseenCalibrationGuideSteps,
  getUnseenGuideSteps,
  type FeatureGuideStep,
  type SpotlightTargetRect,
} from './components/FeatureGuide';
import { SidebarFilter, type FilterPreset } from './components/SidebarFilter';
import { TopToolbar } from './components/TopToolbar';
import {
  ELEVATION_SHORT_LABELS,
  resolveMarkerElevation,
} from './elevation';
import { iconHtml } from './icons';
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
  DownloadProgress,
  ElevationFilter,
  ElevationLevel,
  ExpandPreparePayload,
  ImportSummary,
  MarkerRecord,
  NavigationStatePayload,
  PackData,
  PackUpdatedPayload,
  PackUpdateStatusPayload,
  PlayerPosePayload,
  ProgressSummary,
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
    autoSyncViewport: true,
    liveTrackPlayer: true,
    followPlayerCenter: true,
    showPlayerTrail: true,
    trailWindowMinutes: 10,
    hideCollected: true,
    showElevationBadges: true,
    alwaysOnTop: true,
    windowOpacity: 0.96,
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
    seenGuideIds: [],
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
  private onlyDeferred = false;
  private navigationState: NavigationStatePayload = createEmptyNavigationState();
  private pack: PackData | null = null;
  private markerById = new Map<string, MarkerRecord>();
  private itemLabelById = new Map<string, string>();
  private activeView: ActiveMapView = { kind: 'surface' };
  private selectedMarker: MarkerRecord | null = null;
  private selectedSiblings: MarkerRecord[] = [];
  private lastFloorBarKey = '';
  private lastActiveNavBarKey = '';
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
    currentVersion: '1.3.0',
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
  private downloading = false;
  private downloadProgress: DownloadProgress | null = null;
  private modalError: string | null = null;
  private hotkeyWarning: string | null = null;
  private hudHotkeyWarning: string | null = null;
  private diagnosticSnapshot: TrackingDiagnosticSnapshot | null = null;
  private boxSelectedIds: string[] = [];

  private statusTimer: number | null = null;
  private poseToastCloseTimer: number | null = null;
  private undoTimer: number | null = null;
  private undoCloseTimer: number | null = null;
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
  private sidebarEl!: HTMLElement;
  private statusBannerEl!: HTMLElement;
  private modalToastBannerEl!: HTMLElement;
  private poseUnavailableToastEl!: HTMLElement;
  private floorBarEl!: HTMLElement;
  private activeNavBarEl!: HTMLElement;
  private recenterFabEl!: HTMLButtonElement;
  private undoToastEl!: HTMLElement;
  private boxBarEl!: HTMLElement;
  private lightboxEl!: HTMLElement;

  private mapCanvas!: MapCanvas;
  private toolbar!: TopToolbar;
  private sidebar!: SidebarFilter;
  private detailPopover!: DetailPopover;
  private setupModal!: DataSetupModal;
  private diagnosticModalHostEl!: HTMLElement;
  private diagnosticModal: DiagnosticCalibrationModal | null = null;
  private featureGuide!: FeatureGuide;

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
            <div class="map-dim-scrim" id="mapDimScrim"></div>
            <div class="top-hud-stack" id="topHudStack">
              <div class="floor-bar" id="floorBar" hidden></div>
              <div class="active-nav-bar" id="activeNavBar" hidden></div>
              <div class="pose-unavailable-toast" id="poseUnavailableToast" hidden></div>
              <div class="map-status-banner" id="statusBanner"></div>
            </div>
            <div class="detail-popover" id="detailPopover" hidden></div>
            <div class="bottom-hud-stack" id="bottomHudStack">
              <div class="undo-toast" id="undoToast" hidden></div>
              <div class="box-select-bar" id="boxSelectBar" hidden></div>
            </div>
            <button type="button" class="recenter-fab" id="btnRecenterFab" hidden>
              ${iconHtml('locateFixed', 16)}
              <span>回到人物位置</span>
            </button>
          </main>
        </div>
        <div id="setupModalHost" hidden></div>
        <div id="diagnosticModalHost" hidden></div>
        <div id="featureGuideHost" hidden></div>
        <div class="modal-toast-banner" id="modalToastBanner"></div>
      </div>
      <div class="lightbox" id="lightbox" hidden></div>
    `;

    this.appShell = root.querySelector('#appShell')!;
    this.mapStageEl = root.querySelector('#mapStage')!;
    this.sidebarEl = root.querySelector('#sidebar')!;
    this.statusBannerEl = root.querySelector('#statusBanner')!;
    this.modalToastBannerEl = root.querySelector('#modalToastBanner')!;
    this.poseUnavailableToastEl = root.querySelector('#poseUnavailableToast')!;
    this.floorBarEl = root.querySelector('#floorBar')!;
    this.activeNavBarEl = root.querySelector('#activeNavBar')!;
    this.recenterFabEl = root.querySelector('#btnRecenterFab')!;
    this.undoToastEl = root.querySelector('#undoToast')!;
    this.boxBarEl = root.querySelector('#boxSelectBar')!;
    this.lightboxEl = root.querySelector('#lightbox')!;

    this.bindFramelessResizeHandles();

    const wakeVisibleMap = () => {
      if (window.innerWidth > 100 && window.innerHeight > 100) {
        this.miniPillMode = false;
        this.mapCanvas.setPaused(false);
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
    });

    window.addEventListener('keydown', (e) => {
      if (this.setupModal?.isRecordingHotkey()) {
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
      if (this.modalVisible && this.pack && !this.downloading) {
        e.preventDefault();
        this.modalVisible = false;
        this.renderModal();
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
      }
    });

    this.recenterFabEl.addEventListener('click', () => {
      if (this.mapCanvas.centerOnPlayerNow(true, !this.selftestMode)) {
        this.showStatusBanner('已回到当前人物位置并恢复跟随');
      }
    });

    this.lightboxEl.addEventListener('click', () => {
      this.closeLightbox();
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
        this.renderToolbar();
      },
      onBoxSelectMarkers: (ids) => {
        this.boxSelectedIds = ids;
        this.renderBoxSelectBar();
        if (ids.length === 0) {
          this.showStatusBanner('框选区域内暂无当前可见未收集点位');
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
        const label = marker.title ? `${marker.name} · ${marker.title}` : marker.name;
        this.showStatusBanner(`已定位：${label}（${marker.resolvedRegion}）`);
      },
      onInstallUpdate: () => {
        void this.installStagedAppUpdate();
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
          this.showStatusBanner('已开启人物实时定位与居中跟随');
          return;
        }
        if (this.hasPlayerPose) {
          if (!this.followLocked) {
            this.mapCanvas.centerOnPlayerNow(true, !this.selftestMode);
            this.showStatusBanner('已回到人物位置并恢复跟随');
          } else {
            this.mapCanvas.setFollowLocked(false);
            this.showStatusBanner('已暂停跟随，可自由浏览地图');
          }
        } else {
          this.mapCanvas.clearSyncViewportLock();
          const next = !this.followLocked;
          this.mapCanvas.setFollowLocked(next);
          this.showStatusBanner(
            next ? '已开启自动居中，切回游戏画面即可锁定人物位置' : '已暂停自动跟随',
          );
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
        this.modalVisible = true;
        this.modalError = null;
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
      onJumpDistrict: (name) => {
        this.mapCanvas.flyToDistrict(name);
      },
      onBatchMarkDistrict: (districtName, ids) => {
        void this.batchMarkCollected(
          ids,
          `已将「${districtName}」剩余 ${ids.length} 处标为已收集`,
          'batch_region',
        );
      },
      onSelectDeferredMarker: (marker) => {
        this.mapCanvas.flyToMarker(marker);
        this.showStatusBanner(`已定位稍后再拿：${marker.name}（${marker.resolvedRegion}）`);
      },
      onClearDeferredMarker: (markerId) => {
        void this.setMarkerDeferred(markerId, false, '');
      },
    });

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
        this.renderModal();
        if (!this.startupOnboardingAttempted && this.pack && !this.selftestMode) {
          this.scheduleAutoFeatureGuide();
        }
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
      onChangeCaptureBackend: async (mode) => {
        await this.changeCaptureBackend(mode);
      },
      onOpenDiagnosticModal: () => {
        this.openDiagnosticModal();
      },
      onSaveHotkeys: async (hotkeyToggle, hotkeySync, hotkeyFindNearest, alwaysOnTop) => {
        try {
          await this.patchConfig({ hotkeyToggle, hotkeySync, hotkeyFindNearest, alwaysOnTop });
          this.hotkeyWarning = null;
          this.showStatusBanner(`快捷键已更新：${hotkeyToggle} / ${hotkeySync} / ${hotkeyFindNearest}`);
          this.renderModal();
        } catch (err) {
          this.renderModal();
          throw err;
        }
      },
      onToggleAlwaysOnTop: (alwaysOnTop) => {
        void this.patchConfig({ alwaysOnTop });
        this.showStatusBanner(alwaysOnTop ? '已开启置顶于游戏上方' : '已关闭窗口置顶');
      },
      onChangeCollapseMode: (collapseMode) => {
        void this.patchConfig({ collapseMode });
        this.showStatusBanner(
          collapseMode === 'radar'
            ? '收起主地图后将默认显示「悬浮小地图」'
            : '收起主地图后将切换为「小浮球」',
        );
      },
      onToggleRadarRotate: (radarRotateWithHeading) => {
        void this.patchConfig({ radarRotateWithHeading });
        this.showStatusBanner(
          radarRotateWithHeading ? '悬浮小地图已设为随视角旋转（带指北针）' : '悬浮小地图已设为固定朝北',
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
          this.showStatusBanner('已恢复悬浮小地图默认位置与尺寸');
        } catch (err) {
          this.showStatusBanner(`重置小地图失败：${String(err)}`);
        }
      },
      onToggleHudEnabled: (hudEnabled) => {
        void this.patchConfig({ hudEnabled });
        this.showStatusBanner(hudEnabled ? '已开启靠近提醒 HUD' : '已关闭靠近提醒 HUD');
      },
      onChangeHudRadiusFrac: (hudRadiusFrac) => {
        this.config.hudRadiusFrac = hudRadiusFrac;
        void this.patchConfig({ hudRadiusFrac }, false);
      },
      onChangeHudMaxItems: (maxItems) => {
        void this.patchConfig({ hudMaxItems: maxItems });
        this.showStatusBanner(`靠近提醒 HUD 最多显示 ${maxItems} 条`);
      },
      onToggleNavAutoNext: (navAutoNext) => {
        void this.patchConfig({ navAutoNext });
        this.showStatusBanner(
          navAutoNext ? '标完追踪目标后将自动找下一个最近收集品' : '已关闭标完后自动接下一个',
        );
      },
      onChangeHudDeferredMode: (hudDeferredMode) => {
        void this.patchConfig({ hudDeferredMode });
        this.showStatusBanner(
          hudDeferredMode === 'hide'
            ? '「稍后再拿」点位将不在靠近 HUD 中提醒'
            : '「稍后再拿」点位将排到靠近 HUD 最底部',
        );
      },
      onToggleHudDualScreen: (enabled) => {
        void this.patchConfig({ hudAlwaysShowDualScreen: enabled });
        this.showStatusBanner(
          enabled ? '双屏展开主地图时也将保持靠近 HUD 显示' : '展开主地图时将自动隐藏靠近 HUD',
        );
      },
      onToggleHudHotkeyEnabled: (enabled) => {
        void this.patchConfig({ hudHotkeyEnabled: enabled })
          .then(() => {
            this.setupModal.setHudInlineError(null);
            this.showStatusBanner(
              enabled
                ? `已开启 HUD 快捷标点（${this.config.hudHotkeyModifier}+1~${this.config.hudMaxItems} / X）`
                : '已关闭 HUD 快捷标点热键',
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
            this.showStatusBanner(`HUD 快捷标点前缀已切换为 ${modifier}`);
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
          this.showStatusBanner('已恢复靠近 HUD 默认停靠位置与尺寸');
        } catch (err) {
          this.showStatusBanner(`重置 HUD 失败：${String(err)}`);
        }
      },
      onToggleShowElevationBadges: (showElevationBadges) => {
        void this.patchConfig({ showElevationBadges });
        this.showStatusBanner(showElevationBadges ? '已开启收集物高度角标' : '已关闭收集物高度角标');
      },
      onChangeElevationFilter: (filter) => {
        this.elevationFilter = filter;
        this.syncMapState();
        void this.patchConfig({ elevationFilter: filter }, false);
        if (this.modalVisible) this.renderModal();
        const isUnderground = this.activeView.kind === 'indoor';
        const names: Record<ElevationFilter, string> = {
          all: '全部高度',
          elevated: isUnderground ? '上层 / 悬吊' : '高处 / 空中',
          indoor: isUnderground ? '独立密室' : '建筑室内',
          ground: '本层平地',
          low: isUnderground ? '下层水渠' : '低处下沉',
          unknown: '高度存疑 (?)',
        };
        this.showStatusBanner(`纵轴高度筛选：${names[filter]}`);
      },
      onToggleLiveTrack: (liveTrackPlayer) => {
        void this.patchConfig({ liveTrackPlayer });
        this.showStatusBanner(liveTrackPlayer ? '已开启后台自动定位' : '已暂停后台自动定位');
      },
      onToggleShowTrail: (showPlayerTrail) => {
        void this.patchConfig({ showPlayerTrail });
        this.mapCanvas.setTrailDisplayOptions(showPlayerTrail, this.config.trailWindowMinutes);
      },
      onChangeTrailWindow: (trailWindowMinutes) => {
        void this.patchConfig({ trailWindowMinutes });
        this.mapCanvas.setTrailDisplayOptions(this.config.showPlayerTrail, trailWindowMinutes);
        this.showStatusBanner(`轨迹保留时长已设为最近 ${trailWindowMinutes} 分钟`);
      },
      onToggleAutoSync: (autoSyncViewport) => {
        void this.patchConfig({ autoSyncViewport });
        this.showStatusBanner(
          autoSyncViewport ? '呼出主地图时将自动对齐游戏大地图视野' : '已关闭呼出时自动对齐',
        );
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
          this.showStatusBanner('收集进度已导出');
        } catch (err) {
          this.modalError = String(err);
          this.renderModal();
        }
      },
      onImportProgressFromFile: async (filePath) => {
        try {
          const res = await invoke<ImportSummary>('import_progress_from_file', { path: filePath });
          this.applyProgress(res.summary);
          this.modalError = null;
          this.showStatusBanner(`导入完成：已同步 ${res.importedCollected} 处收集记录`);
          this.renderAll();
        } catch (err) {
          this.modalError = String(err);
          this.renderModal();
        }
      },
      onRestoreBackup: async (index) => {
        try {
          const summary = await invoke<ProgressSummary>('restore_backup_snapshot', { index });
          this.applyProgress(summary);
          this.modalError = null;
          this.showStatusBanner('已恢复至所选历史备份');
          this.renderAll();
        } catch (err) {
          this.modalError = String(err);
          this.renderModal();
        }
      },
      onResetProgress: async () => {
        try {
          const summary = await invoke<ProgressSummary>('reset_all_progress');
          this.applyProgress(summary);
          this.boxSelectedIds = [];
          this.renderBoxSelectBar();
          this.modalError = null;
          this.showStatusBanner('已重置收集进度（重置前已自动备份）');
          this.renderAll();
        } catch (err) {
          this.modalError = String(err);
          this.renderModal();
        }
      },
    });

    this.diagnosticModalHostEl = root.querySelector('#diagnosticModalHost')!;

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
        if (!step.requireSidebarLegend) return;
        if (this.guideRestoreState === null) {
          this.guideRestoreState = {
            sidebarCollapsed: this.sidebarCollapsed,
            sidebarTab: this.sidebar.getActiveTab(),
          };
        }
        if (this.sidebarCollapsed) {
          this.setSidebarCollapsed(false);
        }
        if (this.sidebar.getActiveTab() !== 'legend') {
          this.sidebar.setActiveTab('legend');
        }
      },
      onFinish: (presentedIds, reason) => {
        const finishedKind = this.activeGuideKind;
        const wasAutoFeature = this.featureGuideTriggeredAuto;
        this.activeGuideKind = null;
        this.featureGuideTriggeredAuto = false;

        this.mapCanvas.clearGuideMarkerShowcase();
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
            this.persistSeenGuideIds(presentedIds);
            this.showStatusBanner('记好入口啦，进入游戏大世界后随时可在「设置 → 定位与校准」完成校准');
          }
          return;
        }

        if (finishedKind === 'calibration') {
          if (!this.selftestMode) {
            this.persistSeenGuideIds(presentedIds);
          }
          return;
        }

        if (!this.selftestMode) {
          this.persistSeenGuideIds(presentedIds);
          const shouldChainCalibration =
            wasAutoFeature &&
            !this.config.minimapCalibrationCompleted &&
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
                this.diagnosticModal?.isVisible() ||
                this.featureGuide.isVisible()
              ) {
                return;
              }
              this.openMandatoryCalibrationModal();
            }, 190);
          } else {
            this.showStatusBanner(
              reason === 'complete'
                ? '新功能引导已完成，可随时点顶部 ? 或在设置里重看'
                : '已跳过新功能引导，可随时点顶部 ? 或在设置里重看',
            );
          }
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
    this.sidebarEl.classList.toggle('collapsed', collapsed);
    this.appShell.classList.toggle('sidebar-collapsed', collapsed);
    if (!collapsed && this.sidebarDirty) {
      this.sidebarDirty = false;
      this.renderSidebar();
    }
    this.renderToolbar();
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
        this.poseUnavailableToastEl.innerHTML = `
          <span class="pose-toast-icon">${iconHtml('alertTriangle', 16)}</span>
          <span class="pose-toast-text">目前无法获取人物定位，可能您正在处于<span class="toast-hl">游戏菜单</span>、<span class="toast-hl">剧情动画</span>、<span class="toast-hl">剧情场景</span>中，请进入到大世界场景中再试。</span>
          <button type="button" class="pose-toast-diag-btn" id="btnOpenDiagFromToast" title="排查 HDR 或异形屏小地图位置问题">排查/校准</button>
          <button type="button" class="pose-toast-close" id="btnClosePoseToast" title="关闭提示">${iconHtml('x', 14)}</button>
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
      if (wasHidden) {
        this.poseUnavailableToastEl.classList.remove('is-open');
        void this.poseUnavailableToastEl.offsetWidth;
        this.poseUnavailableToastEl.classList.add('is-open');
      }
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
      this.renderToolbar();
    }
    this.applyTrackingAvailability(ev.trackingAvailability);
    this.mapCanvas.updatePlayerPose(ev.playerPose, ev.centerOnPlayer);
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
    this.lightboxEl.innerHTML = `<img src="${imgUrl}" alt="实机位置截图" />`;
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
    if (this.pack) {
      for (const m of this.pack.markers) {
        this.markerById.set(m.id, m);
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
        this.renderModal();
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
        prevState === 'downloading' &&
        this.setupModal.updatePackProgressInPlace({
          current: ev.payload.progressPct,
          total: 100,
          file: ev.payload.file ?? '',
          stage: ev.payload.stage ?? '正在同步最新地图数据',
        })
      ) {
        return;
      }
      if (this.modalVisible) {
        this.renderModal();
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

    await listen<TrackingAvailabilityPayload>('tracking-availability-changed', (ev) => {
      this.applyTrackingAvailability(ev.payload);
    });

    await listen<ExpandPreparePayload>('expand-prepare', (ev) => {
      this.handleExpandPrepare(ev.payload);
    });

    await listen<boolean>('vision-index-ready', () => {
      this.visionReady = true;
      this.stopVisionPoll();
      this.renderToolbar();
      this.showStatusBanner('地图定位已就绪');
    });

    await listen<string>('vision-index-error', (ev) => {
      this.stopVisionPoll();
      this.showStatusBanner(`地图定位准备失败：${ev.payload}`);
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
      this.mapCanvas.updatePlayerPose(ev.payload, false);
    });

    await listen<PlayerPosePayload>('center-on-player', (ev) => {
      const pose = ev.payload;
      if (pose.matched && pose.latLng) {
        this.mapCanvas.updatePlayerPose(pose, true);
        if (pose.targetKind === 'indoor' && pose.sceneId) {
          const sc = this.pack?.indoor.scenes.find((s) => s.id === pose.sceneId);
          const fl = sc?.floors.find((f) => f.id === pose.floorId);
          const loc = sc ? `${sc.name}${fl ? ` · ${fl.label}` : ''}` : '地下区域';
          this.showStatusBanner(`已自动居中：${loc}`);
        } else {
          this.showStatusBanner('已自动居中至当前人物位置');
        }
      }
    });

    await listen<boolean>('pill-mode-changed', (ev) => {
      this.miniPillMode = ev.payload;
      this.mapCanvas.setPaused(this.miniPillMode);
      if (!this.miniPillMode) {
        requestAnimationFrame(() => {
          this.mapCanvas.invalidateSize();
          if (this.featureGuide?.isVisible()) {
            this.featureGuide.reposition();
          }
        });
      }
    });

    await listen<WindowAnimEvent>('window-anim-state', (ev) => {
      this.applyWindowAnimState(ev.payload);
    });

    await listen<ProgressSummary>('progress-synced', (ev) => {
      this.applyProgress(ev.payload);
      this.syncMapState();
      this.renderSidebar();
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
      const label = marker.title ? `${marker.name} · ${marker.title}` : marker.name;
      this.showStatusBanner(`已从感应 HUD 定位：${label}（${marker.resolvedRegion}）`);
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
    });

    await listen<AppConfig>('config-updated', (ev) => {
      const prev = this.config;
      const next = ev.payload;
      const mergedSeen = this.mergeSeenGuideIdsMonotonic(next.seenGuideIds);
      this.config = mergedSeen ? { ...next, seenGuideIds: mergedSeen } : next;
      const prevHidden = this.hiddenItemSet;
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
      const prevElev = this.elevationFilter;
      this.elevationFilter = next.elevationFilter ?? 'all';

      if (prev.themeMode !== next.themeMode || prev.accentPreset !== next.accentPreset) {
        this.applyTheme(next.themeMode ?? 'dark', next.accentPreset ?? 'cobalt');
      }
      if (prev.windowOpacity !== next.windowOpacity) {
        document.documentElement.style.setProperty('--app-opacity', String(next.windowOpacity));
      }
      if (
        prev.showPlayerTrail !== next.showPlayerTrail ||
        prev.trailWindowMinutes !== next.trailWindowMinutes
      ) {
        this.mapCanvas.setTrailDisplayOptions(next.showPlayerTrail, next.trailWindowMinutes);
      }

      const markersChanged =
        hiddenChanged ||
        prev.hideCollected !== next.hideCollected ||
        prev.showElevationBadges !== next.showElevationBadges ||
        prevElev !== this.elevationFilter;

      if (prev.collapseMode !== next.collapseMode || markersChanged) {
        this.renderToolbar();
      }
      if (hiddenChanged) {
        this.renderSidebar();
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
    const data = await invoke<AppBootstrapPayload>('get_initial_state');
    this.config = data.config;
    this.localSeenGuideIds = new Set(data.config.seenGuideIds ?? []);
    this.hiddenItemSet = new Set(data.config.hiddenItemIds);
    this.elevationFilter = data.config.elevationFilter ?? 'all';
    this.visionReady = data.visionReady;
    this.miniPillMode = data.miniPillMode;
    this.hotkeyWarning = data.hotkeyWarning;
    this.hudHotkeyWarning = data.hudHotkeyWarning ?? null;
    this.selftestMode = data.selftestMode;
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
    this.applyProgress(data.progress);
    document.documentElement.style.setProperty('--app-opacity', String(this.config.windowOpacity));

    this.mapCanvas.setTrailDisplayOptions(
      this.config.showPlayerTrail,
      this.config.trailWindowMinutes,
    );
    this.mapCanvas.setFollowLocked(this.config.followPlayerCenter);

    if (data.pack) {
      this.pack = data.pack;
      this.rebuildSearchIndex();
      this.mapCanvas.setPack(data.pack);
      this.modalVisible = false;
      this.startVisionReadyPoll();
    } else {
      this.modalVisible = true;
    }

    if (data.trackingAvailability) {
      this.applyTrackingAvailability(data.trackingAvailability);
    }

    if (data.playerPose) {
      this.mapCanvas.updatePlayerPose(data.playerPose, false);
    }

    if (data.navigationState) {
      this.navigationState = data.navigationState;
      this.mapCanvas.setNavigationState(data.navigationState);
    }

    this.renderAll();

    if (this.hotkeyWarning) {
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
    const started = this.featureGuide.start(steps, this.selftestMode, '完成');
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
    const started = this.featureGuide.start(CALIBRATION_GUIDE_STEPS, this.selftestMode, '开始校准');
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
    const started = this.featureGuide.start(CALIBRATION_ENTRY_GUIDE_STEPS, this.selftestMode, '知道了');
    if (!started) {
      this.activeGuideKind = null;
    }
    return started;
  }

  private openMandatoryCalibrationModal(): void {
    this.openDiagnosticModal({ onboarding: true });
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
      this.featureGuide?.isVisible()
    ) {
      return;
    }
    const unseen = getUnseenGuideSteps(this.config.seenGuideIds ?? []);
    const needsCalibration = !this.config.minimapCalibrationCompleted;
    if (unseen.length === 0 && !needsCalibration) return;
    this.guideAutoTimer = window.setTimeout(() => {
      this.guideAutoTimer = null;
      if (
        this.selftestMode ||
        !this.pack ||
        this.modalVisible ||
        this.miniPillMode ||
        this.diagnosticModal?.isVisible() ||
        this.featureGuide?.isVisible()
      ) {
        return;
      }
      if (getUnseenGuideSteps(this.config.seenGuideIds ?? []).length > 0) {
        this.startupOnboardingAttempted = true;
        this.openFeatureGuide(false, undefined, true);
      } else if (!this.config.minimapCalibrationCompleted) {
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

  private applyProgress(summary: ProgressSummary): void {
    this.progress = summary;
    this.collectedSet = new Set(summary.collectedIds);
    this.recomputeSearchMatches();
  }

  private async patchConfig(patch: ConfigPatch, rerender = true): Promise<void> {
    if (patch.seenGuideIds !== undefined) {
      this.localSeenGuideIds = new Set(patch.seenGuideIds);
    }
    const updated = await invoke<AppConfig>('update_config', { patch });
    const mergedSeen =
      patch.seenGuideIds === undefined
        ? this.mergeSeenGuideIdsMonotonic(updated.seenGuideIds)
        : null;
    this.config = mergedSeen ? { ...updated, seenGuideIds: mergedSeen } : updated;
    this.hiddenItemSet = new Set(this.config.hiddenItemIds);
    this.applyTheme(this.config.themeMode ?? 'dark', this.config.accentPreset ?? 'cobalt');
    document.documentElement.style.setProperty('--app-opacity', String(this.config.windowOpacity));
    if (!rerender) return;

    const affectsMarkers =
      patch.hideCollected !== undefined ||
      patch.hiddenItemIds !== undefined ||
      patch.showElevationBadges !== undefined ||
      patch.activePackDir !== undefined;
    const affectsSidebar = patch.hiddenItemIds !== undefined || patch.activePackDir !== undefined;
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
        this.showStatusBanner(`当前已是最新版本 v${st.currentVersion}`);
      } else if (st.state === 'ready' && st.latestVersion) {
        this.showStatusBanner(`新版本 v${st.latestVersion} 已下载就绪`);
      }
    } catch (err) {
      this.showStatusBanner(`检查更新失败：${String(err)}`);
    }
  }

  private async installStagedAppUpdate(): Promise<void> {
    try {
      this.showStatusBanner('正在应用更新并重启...');
      await invoke('install_staged_update');
    } catch (err) {
      this.showStatusBanner(String(err));
    }
  }

  private async clearPlayerTrail(): Promise<void> {
    try {
      const pose = await invoke<PlayerPosePayload>('clear_player_trail');
      this.mapCanvas.updatePlayerPose(pose, false);
      this.showStatusBanner('已清空当前人物轨迹');
    } catch (err) {
      this.showStatusBanner(String(err));
    }
  }

  private applyAutoUpdatedPack(payload: PackUpdatedPayload): void {
    setPackAssetRevision(payload.revision);
    this.pack = payload.pack;
    this.rebuildSearchIndex();
    this.recomputeSearchMatches();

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
    if (payload.mapImagesChanged) {
      this.visionReady = false;
      this.startVisionReadyPoll();
    }

    this.renderToolbar();
    this.renderSidebar();
    this.renderFloorBar();
    this.updateRecenterFab();
    this.syncMapState();
    this.renderDetail();
    if (this.modalVisible) {
      this.renderModal();
    }

    const delta = payload.totalMarkers - payload.previousMarkers;
    const deltaLabel = delta > 0 ? `，新增 ${delta} 处` : delta < 0 ? `，调整 ${-delta} 处` : '';
    const shortRev = payload.revision ? ` (${payload.revision.slice(0, 7)})` : '';
    this.showStatusBanner(
      `地图数据已自动更新至最新${shortRev}：共 ${payload.totalMarkers} 处收集物${deltaLabel}`,
    );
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
        const shortRev = res.currentRef ? `（${res.currentRef.slice(0, 7)}）` : '';
        this.showStatusBanner(`当前地图数据已是最新${shortRev}`);
      } else if (res.state === 'error' && res.error) {
        this.showStatusBanner(`检测地图更新失败：${res.error}`);
      }
    } catch (err) {
      this.modalError = String(err);
      this.showStatusBanner(`检测地图更新失败：${String(err)}`);
    } finally {
      this.downloadProgress = null;
      if (this.modalVisible) {
        this.renderModal();
      }
    }
  }

  private async downloadOnlinePack(): Promise<void> {
    this.downloading = true;
    this.modalError = null;
    this.downloadProgress = { current: 0, total: 12, file: '连接国内镜像...', stage: '测速择优中' };
    this.renderModal();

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
      this.showStatusBanner(`地图数据已更新：共 ${pack.totalMarkers} 处收集物`);
    } catch (err) {
      this.modalError = String(err);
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
      this.showStatusBanner(`已加载本地地图数据：共 ${pack.totalMarkers} 处收集物`);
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
    this.applyProgress(summary);
    this.renderDetail();
    this.showStatusBanner(note.trim() ? '备忘已保存' : '已清除备忘');
  }

  private async saveMarkerElevation(markerId: string, level: ElevationLevel | null): Promise<void> {
    try {
      const summary = await invoke<ProgressSummary>('save_marker_elevation', {
        id: markerId,
        level,
      });
      this.applyProgress(summary);
      this.renderAll();
      if (level) {
        const lbl = level === 'unknown' ? '存疑 (?)' : ELEVATION_SHORT_LABELS[level];
        this.showStatusBanner(`已将该点位纵轴高度校准为「${lbl}」`);
      } else {
        this.showStatusBanner('已恢复该点位的默认高度标记');
      }
    } catch (err) {
      this.showStatusBanner(String(err));
    }
  }

  private async toggleSingleMarkerCollected(marker: MarkerRecord, allowUndo: boolean): Promise<void> {
    const nextState = !this.collectedSet.has(marker.id);
    const summary = await invoke<ProgressSummary>('set_markers_collected', {
      ids: [marker.id],
      collected: nextState,
      snapshotReason: null,
    });
    this.applyProgress(summary);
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
    this.renderAll();

    if (allowUndo) {
      this.showUndoToast(
        nextState ? `已标记「${marker.name}」为已收集` : `已恢复「${marker.name}」为未收集`,
        async () => {
          const rev = await invoke<ProgressSummary>('set_markers_collected', {
            ids: [marker.id],
            collected: !nextState,
            snapshotReason: null,
          });
          this.applyProgress(rev);
          this.renderAll();
        },
      );
    }
  }

  private async batchMarkCollected(ids: string[], msg: string, reason: string): Promise<void> {
    if (ids.length === 0) return;
    const summary = await invoke<ProgressSummary>('set_markers_collected', {
      ids,
      collected: true,
      snapshotReason: reason,
    });
    this.applyProgress(summary);
    this.boxSelectedIds = [];
    this.renderBoxSelectBar();
    this.renderAll();

    this.showUndoToast(msg, async () => {
      const rev = await invoke<ProgressSummary>('set_markers_collected', {
        ids,
        collected: false,
        snapshotReason: null,
      });
      this.applyProgress(rev);
      this.renderAll();
    });
  }

  private applyFilterPreset(preset: FilterPreset): void {
    if (!this.pack) return;
    if (preset === 'deferred') {
      this.onlyDeferred = !this.onlyDeferred;
      this.renderSidebar();
      this.syncMapState();
      const count = Object.keys(this.progress.deferred).length;
      this.showStatusBanner(
        this.onlyDeferred
          ? count > 0
            ? `仅显示「稍后再拿」点位（共 ${count} 处）`
            : '当前暂无「稍后再拿」点位'
          : '已恢复显示全部筛选项',
      );
      return;
    }

    this.onlyDeferred = false;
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

    void this.patchConfig({ hiddenItemIds: hidden });
  }

  private applyNavigationState(nav: NavigationStatePayload): void {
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
      return;
    }
    const navKey = `${nav.markerId}|${nav.name}|${nav.stage}|${nav.stageLabel}|${nav.passwords[0] ?? ''}`;
    if (navKey === this.lastActiveNavBarKey && !this.activeNavBarEl.hidden) {
      return;
    }
    this.lastActiveNavBarKey = navKey;
    this.appShell.classList.add('has-active-nav-bar');
    this.activeNavBarEl.hidden = false;
    const stagePill =
      nav.stage !== 'direct' && nav.stageLabel
        ? `<span class="active-nav-stage">${escapeHtml(nav.stageLabel)}</span>`
        : '';
    const pwdPill =
      nav.passwords.length > 0
        ? `<span class="active-nav-pwd">${iconHtml('keyRound', 12)}<span>${escapeHtml(nav.passwords[0])}</span></span>`
        : '';
    this.activeNavBarEl.innerHTML = `
      <button type="button" class="active-nav-main" id="btnJumpActiveNav" title="点击居中查看目标点位">
        <span class="active-nav-ico">${iconHtml('navigation', 14)}</span>
        <span class="active-nav-kicker">正在追踪收集</span>
        <span class="active-nav-name">${escapeHtml(nav.name)}</span>
        ${stagePill}
        ${pwdPill}
      </button>
      <div class="active-nav-actions">
        <button type="button" class="tb-btn active-nav-btn" id="btnSkipActiveNav" title="换一个最近未收集点">
          ${iconHtml('skipForward', 13)}<span>换一个</span>
        </button>
        <button type="button" class="tb-btn active-nav-btn" id="btnCancelActiveNav" title="取消当前追踪收集">
          ${iconHtml('x', 13)}<span>取消</span>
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
    this.activeNavBarEl.querySelector('#btnCancelActiveNav')?.addEventListener('click', () => {
      void this.clearNavigationTarget();
    });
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
        const suffix = nav.region ? `（${nav.region}）` : '';
        this.showStatusBanner(`正在追踪收集：${nav.name ?? nav.markerId}${suffix}`);
      } else {
        this.showStatusBanner('当前筛选条件下没有可追踪的未收集点位');
      }
    } catch (err) {
      this.showStatusBanner(`寻找最近收集品失败：${String(err)}`);
    }
  }

  private async pinNavigationTarget(marker: MarkerRecord): Promise<void> {
    try {
      const nav = await invoke<NavigationStatePayload>('pin_navigation_target', {
        markerId: marker.id,
      });
      this.applyNavigationState(nav);
      this.showStatusBanner(`已开始追踪收集：${marker.name}`);
    } catch (err) {
      this.showStatusBanner(`开启追踪收集失败：${String(err)}`);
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
        this.showStatusBanner(`已切换追踪收集目标：${nav.name ?? nav.markerId}`);
      } else {
        this.showStatusBanner('没有更多可切换的未收集点位');
      }
    } catch (err) {
      this.showStatusBanner(`切换追踪目标失败：${String(err)}`);
    }
  }

  private async clearNavigationTarget(): Promise<void> {
    try {
      const nav = await invoke<NavigationStatePayload>('clear_navigation_target');
      this.applyNavigationState(nav);
      this.showStatusBanner('已取消追踪收集');
    } catch (err) {
      this.showStatusBanner(`取消追踪收集失败：${String(err)}`);
    }
  }

  private async setMarkerDeferred(markerId: string, deferred: boolean, reason: string): Promise<void> {
    try {
      const summary = await invoke<ProgressSummary>('set_marker_deferred', {
        id: markerId,
        deferred,
        reason: deferred ? reason : null,
      });
      this.applyProgress(summary);
      if (!deferred && this.onlyDeferred && Object.keys(this.progress.deferred).length === 0) {
        this.onlyDeferred = false;
      }
      this.renderAll();
      if (deferred) {
        this.showStatusBanner(`已标为「稍后再拿」${reason ? `（${reason}）` : ''}`);
      } else {
        this.showStatusBanner('已取消「稍后再拿」标记');
      }
    } catch (err) {
      this.showStatusBanner(`更新稍后再拿失败：${String(err)}`);
    }
  }

  private async toggleSingleMarkerDeferred(marker: MarkerRecord): Promise<void> {
    if (this.collectedSet.has(marker.id)) {
      this.showStatusBanner('该点位已收集，无需标为稍后再拿');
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
    this.undoToastEl.classList.remove('is-closing');
    this.undoToastEl.hidden = false;
    this.appShell.classList.add('has-undo-toast');
    this.undoToastEl.classList.remove('is-open');
    void this.undoToastEl.offsetWidth;
    this.undoToastEl.classList.add('is-open');
    this.undoToastEl.innerHTML = `
      <span>${escapeHtml(text)}</span>
      <button type="button" class="tb-btn primary" id="btnUndoAction">撤销</button>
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
      }, 160);
      return;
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
      <span>框选了 <b>${count}</b> 处未收集点位</span>
      <button type="button" class="tb-btn primary" id="btnConfirmBox">全部标为已收集</button>
      <button type="button" class="tb-btn" id="btnCancelBox">取消</button>
    `;
    this.boxBarEl.querySelector('#btnConfirmBox')?.addEventListener('click', () => {
      void this.batchMarkCollected(
        [...this.boxSelectedIds],
        `已批量标完框选的 ${count} 处点位`,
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
    const curFloorId = this.activeView.floorId;
    const floorBarKey = `${sc.id}|${curFloorId}|${sc.floors.map((f) => f.id).join(',')}`;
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
    this.floorBarEl.innerHTML = `
      <button type="button" class="tb-btn" id="btnBackSurface">返回地面</button>
      <span class="floor-bar-title">${escapeHtml(sc.name)}</span>
      ${sc.floors
        .map(
          (f) =>
            `<button type="button" class="tb-btn ${f.id === curFloorId ? 'primary' : ''}" data-floor-id="${escapeHtml(f.id)}">${escapeHtml(f.label)}</button>`,
        )
        .join('')}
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
  }

  private syncMapState(): void {
    this.mapCanvas.setDeferredState(this.progress.deferred, this.onlyDeferred);
    this.mapCanvas.updateState({
      collectedIds: this.collectedSet,
      hiddenItemIds: this.hiddenItemSet,
      hideCollected: this.config.hideCollected,
      elevationOverrides: this.progress.elevationOverrides,
      customNotes: this.progress.notes,
      showElevationBadges: this.config.showElevationBadges,
      elevationFilter: this.elevationFilter,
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
      onlyDeferred: this.onlyDeferred,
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
            this.showStatusBanner(`已保存 ${bucket} 小地图校准，人物定位已生效，后续启动不再提醒`);
          } else {
            this.showStatusBanner(`已保存 ${bucket} 小地图校准并立即生效`);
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
    }

    if (
      wasOnboarding &&
      !savedInOpen &&
      !this.config.minimapCalibrationCompleted &&
      getUnseenCalibrationEntryGuideSteps(this.config.seenGuideIds ?? []).length > 0
    ) {
      if (this.selftestMode) {
        this.openCalibrationEntryGuide();
      } else {
        this.guideChainTimer = window.setTimeout(() => {
          this.guideChainTimer = null;
          if (
            !this.diagnosticModal?.isVisible() &&
            !this.featureGuide.isVisible() &&
            !this.miniPillMode
          ) {
            this.openCalibrationEntryGuide();
          }
        }, 190);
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
      auto: '自动（优先 GDI，HDR/异常自动切 WGC）',
      gdi: '仅 GDI（标准极速）',
      wgc: '强制 WGC（HDR 色调映射 + 穿透捕获）',
    };
    this.showStatusBanner(`截屏后端已切换：${labels[mode]}`);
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
      downloading: this.downloading,
      downloadProgress: this.downloadProgress,
      packUpdateStatus: this.packUpdateStatus,
      updateStatus: this.updateStatus,
      diagnostic: this.diagnosticSnapshot,
      errorMessage: this.modalError,
      hotkeyWarning: this.hotkeyWarning,
      hudHotkeyWarning: this.hudHotkeyWarning,
      instant: this.selftestMode,
    });
  }

  private renderAll(): void {
    this.renderToolbar();
    this.renderSidebar();
    this.renderFloorBar();
    this.renderActiveNavBar();
    this.updateRecenterFab();
    this.syncMapState();
    this.renderDetail();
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
  };
}

function escapeHtml(text: string): string {
  return text
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');
}
