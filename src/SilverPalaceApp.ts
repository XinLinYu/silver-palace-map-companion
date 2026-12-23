import 'leaflet/dist/leaflet.css';

import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { LogicalSize } from '@tauri-apps/api/dpi';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { DataSetupModal } from './components/DataSetupModal';
import { DetailPopover } from './components/DetailPopover';
import { DiagnosticCalibrationModal } from './components/DiagnosticCalibrationModal';
import { SidebarFilter, type FilterPreset } from './components/SidebarFilter';
import { TopToolbar } from './components/TopToolbar';
import {
  ELEVATION_SHORT_LABELS,
  getBuiltinElevationCount,
  isValidElevationLevel,
  resolveMarkerElevation,
} from './elevation';
import { iconHtml } from './icons';
import { MapCanvas } from './MapCanvas';
import {
  DEFAULT_HIDDEN_REFRESHABLE_ITEMS,
  getVisualSpec,
  packAssetUrl,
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
  DiagnosticPreviewPayload,
  DownloadProgress,
  ElevationFilter,
  ElevationLevel,
  ExpandPreparePayload,
  HotkeyProbeResult,
  ImportSummary,
  MarkerRecord,
  PackData,
  PackUpdatedPayload,
  PackUpdateStatusPayload,
  PillWindowMetrics,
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
    configVersion: 2,
    hotkeyToggle: 'Alt+M',
    hotkeySync: 'Alt+S',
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
    themeMode: 'dark',
    accentPreset: 'cobalt',
    hudEnabled: true,
    hudAlwaysShowDualScreen: false,
    hudRadiusPreset: 'medium',
    hudMaxItems: 5,
    hudHotkeyEnabled: true,
    hudHotkeyModifier: 'Alt',
    hudBounds: null,
    elevationFilter: 'all',
    captureBackend: 'auto',
    minimapRoiProfiles: {},
  };
  private progress: ProgressSummary = {
    collectedIds: [],
    notes: {},
    elevationOverrides: {},
    history: [],
  };
  private collectedSet = new Set<string>();
  private hiddenItemSet = new Set<string>(DEFAULT_HIDDEN_REFRESHABLE_ITEMS);
  private elevationFilter: ElevationFilter = 'all';
  private pack: PackData | null = null;
  private activeView: ActiveMapView = { kind: 'surface' };
  private selectedMarker: MarkerRecord | null = null;
  private selectedSiblings: MarkerRecord[] = [];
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
    currentVersion: '1.2.0',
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

  private appShell!: HTMLElement;
  private mapStageEl!: HTMLElement;
  private sidebarEl!: HTMLElement;
  private statusBannerEl!: HTMLElement;
  private modalToastBannerEl!: HTMLElement;
  private poseUnavailableToastEl!: HTMLElement;
  private floorBarEl!: HTMLElement;
  private recenterFabEl!: HTMLButtonElement;
  private undoToastEl!: HTMLElement;
  private boxBarEl!: HTMLElement;
  private lightboxEl!: HTMLElement;

  private mapCanvas!: MapCanvas;
  private toolbar!: TopToolbar;
  private sidebar!: SidebarFilter;
  private detailPopover!: DetailPopover;
  private setupModal!: DataSetupModal;
  private diagnosticModal!: DiagnosticCalibrationModal;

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
      if (e.key !== 'Escape') return;
      if (this.setupModal?.isRecordingHotkey()) {
        return;
      }
      if (!this.lightboxEl.hidden) {
        e.preventDefault();
        this.closeLightbox();
        return;
      }
      if (this.diagnosticModal?.isVisible()) {
        e.preventDefault();
        this.diagnosticModal.close();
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
      onToggleLiveTrack: () => {
        const next = !this.config.liveTrackPlayer;
        void this.patchConfig({ liveTrackPlayer: next });
        this.showStatusBanner(next ? '已开启后台人物定位与轨迹' : '已暂停后台人物定位');
      },
      onToggleShowTrail: () => {
        const next = !this.config.showPlayerTrail;
        void this.patchConfig({ showPlayerTrail: next });
        this.mapCanvas.setTrailDisplayOptions(next, this.config.trailWindowMinutes);
      },
      onChangeTrailWindow: (minutes) => {
        void this.patchConfig({ trailWindowMinutes: minutes });
        this.mapCanvas.setTrailDisplayOptions(this.config.showPlayerTrail, minutes);
        this.showStatusBanner(`轨迹保留时长已设为最近 ${minutes} 分钟`);
      },
      onToggleShowElevationBadges: () => {
        const next = !this.config.showElevationBadges;
        void this.patchConfig({ showElevationBadges: next });
        this.showStatusBanner(next ? '已开启收集物纵轴高度角标' : '已关闭收集物纵轴高度角标');
      },
      onChangeElevationFilter: (filter) => {
        this.elevationFilter = filter;
        this.renderToolbar();
        this.syncMapState();
        void this.patchConfig({ elevationFilter: filter }, false);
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
      onToggleHudEnabled: () => {
        const next = !this.config.hudEnabled;
        void this.patchConfig({ hudEnabled: next });
        this.showStatusBanner(next ? '已开启靠近自动感应 HUD' : '已关闭靠近自动感应 HUD');
      },
      onChangeHudRadiusPreset: (preset) => {
        void this.patchConfig({ hudRadiusPreset: preset });
        const labels = { near: '近距离', medium: '中距离', far: '远距离' };
        this.showStatusBanner(`HUD 感应范围已设为：${labels[preset]}`);
      },
      onClearTrail: () => {
        void this.clearPlayerTrail();
      },
      onOpenDiagnosticModal: () => {
        this.openDiagnosticModal();
      },
      onToggleAutoSync: () => {
        void this.patchConfig({ autoSyncViewport: !this.config.autoSyncViewport });
      },
      onOpacityChange: (val) => {
        this.config.windowOpacity = val;
        document.documentElement.style.setProperty('--app-opacity', String(val));
        void this.patchConfig({ windowOpacity: val }, false);
      },
      onToggleThemeMode: () => {
        const nextMode: ThemeMode = this.config.themeMode === 'dark' ? 'light' : 'dark';
        this.applyTheme(nextMode, this.config.accentPreset);
        void this.patchConfig({ themeMode: nextMode });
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
      onHideToTray: () => {
        void invoke('hide_to_tray');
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
      onSaveHotkeys: async (hotkeyToggle, hotkeySync, alwaysOnTop) => {
        try {
          await this.patchConfig({ hotkeyToggle, hotkeySync, alwaysOnTop });
          this.hotkeyWarning = null;
          this.showStatusBanner(`快捷键已更新：${hotkeyToggle} / ${hotkeySync}`);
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
      onChangeHudMaxItems: (maxItems) => {
        void this.patchConfig({ hudMaxItems: maxItems });
        this.showStatusBanner(`感应 HUD 最大显示条数已设为 ${maxItems} 条`);
      },
      onToggleHudDualScreen: (enabled) => {
        void this.patchConfig({ hudAlwaysShowDualScreen: enabled });
        this.showStatusBanner(
          enabled ? '双屏展开主地图时也将保持感应 HUD 显示' : '展开主地图时将自动隐藏感应 HUD',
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
          this.showStatusBanner('已重置感应 HUD 停靠位置与默认尺寸');
        } catch (err) {
          this.showStatusBanner(`重置 HUD 失败：${String(err)}`);
        }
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

    this.diagnosticModal = new DiagnosticCalibrationModal(
      root.querySelector('#diagnosticModalHost')!,
      {
        onClose: () => {
          this.diagnosticModal.close();
          if (this.modalVisible) {
            void this.refreshDiagnosticSummary();
          }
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
        onNotice: (msg) => {
          this.showStatusBanner(msg);
        },
      },
    );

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
    this.searchIndex = this.pack ? buildMarkerSearchIndex(this.pack.markers) : [];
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
        requestAnimationFrame(() => this.mapCanvas.invalidateSize());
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
      const marker = this.pack?.markers.find((m) => m.id === markerId);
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

    this.renderAll();

    if (this.hotkeyWarning) {
      this.showStatusBanner(this.hotkeyWarning);
    } else if (this.hudHotkeyWarning && this.config.hudHotkeyEnabled) {
      this.showStatusBanner(this.hudHotkeyWarning);
    }
    return data;
  }

  private async runAutomatedSelfTest(): Promise<void> {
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
          'btnFollowPlayer',
          'btnSyncNow',
          'btnHideCollected',
          'btnDisplayMenu',
          'btnThemeMode',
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
            'btnFollowPlayer',
            'btnSyncNow',
            'btnHideCollected',
            'btnDisplayMenu',
            'btnThemeMode',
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
      checks.framelessToolbarAndWindowControls = checkAllToolbarButtonsVisible(window.innerWidth <= 1620);

      // Verify animated cubic-bezier unmaximize -> windowed (2-row pinned controls + left-aligned Row 2) -> narrow 680px -> animated maximize
      const animUnmaxRes = await invoke<boolean>('animate_toggle_maximize');
      await new Promise((r) => window.setTimeout(r, 120));
      const isMaxAfterAnimUnmax = await win.isMaximized();
      const windowedCheck = checkAllToolbarButtonsVisible(window.innerWidth <= 1620);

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
      checks.nativeIconsAndSingleCanvasPerf = {
        ok:
          loadedIcons >= 38 &&
          visibleCount >= 900 &&
          canvasCount === 1 &&
          legacyDomSvgs === 0 &&
          renderMs < 35,
        detail: `loadedNativeIcons=${loadedIcons}/39, visibleMarkers=${visibleCount}, canvasNodes=${canvasCount}, legacyDomSvgs=${legacyDomSvgs}, drawMs=${renderMs.toFixed(2)}ms`,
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
      await invoke<boolean>('set_mini_pill_mode', { collapsed: true, syncOnExpand: false });
      await new Promise((r) => window.setTimeout(r, 180));
      const pillMetrics = await invoke<PillWindowMetrics>('get_pill_window_metrics');
      await invoke<boolean>('set_mini_pill_mode', { collapsed: false, syncOnExpand: false });
      await new Promise((r) => window.setTimeout(r, 180));
      const visibleAfterRestore = await win.isVisible();
      checks.miniPillCompactAndClickThroughReady = {
        ok:
          !this.miniPillMode &&
          visibleAfterRestore &&
          pillMetrics.logicalWidth <= 50 &&
          pillMetrics.logicalHeight <= 50 &&
          pillMetrics.hasLayered &&
          pillMetrics.hasNoactivate &&
          !pillMetrics.ownProcessForeground,
        detail: `pillLogical=${Math.round(pillMetrics.logicalWidth)}x${Math.round(pillMetrics.logicalHeight)}px, hasLayered=${pillMetrics.hasLayered}, hasNoactivate=${pillMetrics.hasNoactivate}, ownFgWhilePill=${pillMetrics.ownProcessForeground}, clickThrough=${pillMetrics.clickThroughState}, restoredVis=${visibleAfterRestore}`,
      };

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
          await this.saveMarkerElevation(objectiveMarker.id, null);
          const resetOk = this.progress.elevationOverrides[objectiveMarker.id] === undefined;
          elevRoundTripOk = setOk && resetOk;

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
        const recHidden = DEFAULT_HIDDEN_REFRESHABLE_ITEMS.filter((id) =>
          this.pack!.markers.some((m) => m.itemId === id),
        );
        await this.patchConfig({ hiddenItemIds: recHidden, hideCollected: true });
        checks.canvasFullSurfaceRenderBenchmark = {
          ok: totalSurfaceRendered >= 1500 && avgMs < 8.0,
          detail: `markers=${totalSurfaceRendered}, avg=${avgMs.toFixed(2)}ms/frame, max=${maxMs.toFixed(2)}ms (30 frames)`,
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

        const btnDisplay = document.getElementById('btnDisplayMenu') as HTMLButtonElement | null;
        btnDisplay?.click();
        await new Promise((r) => requestAnimationFrame(() => r(undefined)));
        const popEl = document.getElementById('displayPopover');
        const ugLabelsOk = Boolean(
          popEl?.textContent?.includes('独立密室') && popEl?.textContent?.includes('下层水渠'),
        );

        this.mapCanvas.setView({ kind: 'surface' }, true);
        await new Promise((r) => requestAnimationFrame(() => r(undefined)));
        const maskCleared = Boolean(maskOverlay && maskOverlay.hidden);
        const surfLabelsOk = Boolean(
          popEl?.textContent?.includes('建筑室内') && popEl?.textContent?.includes('低处下沉'),
        );
        this.toolbar.dismissOpenPopovers();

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

      const captureShot = async (name: string) => {
        await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(() => r(undefined))));
        await new Promise((r) => window.setTimeout(r, 220));
        try {
          await invoke<boolean>('capture_selftest_screenshot', { name });
        } catch {
          // ignore if shot dir not configured
        }
      };

      const checkNoHudOverlapInCurrentViewport = (label: string) => {
        const vw = window.innerWidth;
        const vh = window.innerHeight;
        const hudIds = [
          'topToolbar',
          'sidebar',
          'floorBar',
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
          'btnFollowPlayer',
          'btnSyncNow',
          'btnHideCollected',
          'btnDisplayMenu',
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
        this.modalVisible = true;
        this.renderModal();
        await new Promise((r) => window.setTimeout(r, 260));
        await captureShot('06_settings_modal');
        document.getElementById('btnResetProgress')?.click();
        const armedText = document.getElementById('btnResetProgress')?.textContent?.includes('再点一次') ?? false;
        window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
        await new Promise((r) => requestAnimationFrame(() => r(undefined)));
        this.modalVisible = true;
        this.renderModal();
        await new Promise((r) => requestAnimationFrame(() => r(undefined)));
        const disarmedAfterEsc = !(
          document.getElementById('btnResetProgress')?.textContent?.includes('再点一次') ?? true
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

      // Capture Display Popover & Districts Sidebar screenshots cleanly
      {
        const btnDisplay = document.getElementById('btnDisplayMenu') as HTMLButtonElement | null;
        btnDisplay?.click();
        await captureShot('05_display_popover_open');
        this.toolbar.dismissOpenPopovers();

        const distTabBtn = document.querySelector<HTMLButtonElement>('.sidebar-tab[data-tab="districts"]');
        distTabBtn?.click();
        await captureShot('09_districts_tab_sidebar');
        const legendTabBtn = document.querySelector<HTMLButtonElement>('.sidebar-tab[data-tab="legend"]');
        legendTabBtn?.click();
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

        // Open Settings modal in dark mode + amber accent to verify non-card flat sections
        await this.patchConfig({ themeMode: 'dark', accentPreset: 'amber' });
        this.modalVisible = true;
        this.renderModal();
        await new Promise((r) => window.setTimeout(r, 140));
        const firstSec = document.querySelector<HTMLElement>('.modal-section');
        const flatSectionNoCard = Boolean(
          firstSec && getComputedStyle(firstSec).borderRadius === '0px',
        );
        await captureShot('12_settings_flat_appearance_update');
        this.modalVisible = false;
        this.renderModal();

        // Restore original theme & update state
        this.updateStatus = origUpd;
        await this.patchConfig({ themeMode: origMode, accentPreset: origAccent });
        this.renderToolbar();

        checks.themeModesAccentsUpdaterIconAndFlatSettings = {
          ok: updVisible && updLeftOfFollow && updPopOpen && allAccentsApplied && lightBg === '#ffffff' && flatSectionNoCard,
          detail: `updVis=${updVisible}, leftOfFollow=${updLeftOfFollow}, updPop=${updPopOpen}, 6Accents=${allAccentsApplied}, lightPanel=${lightBg}, flatSettings=${flatSectionNoCard}`,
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
            'btnFollowPlayer',
            'btnSyncNow',
            'btnHideCollected',
            'btnDisplayMenu',
            'btnThemeMode',
            'btnSettings',
            'btnPill',
          ];
          const rects = actionIds.map((id) => ({ id, r: document.getElementById(id)!.getBoundingClientRect() }));
          const minTop = Math.min(...rects.map((x) => x.r.top));
          const maxTop = Math.max(...rects.map((x) => x.r.top));
          const maxRight = Math.max(...rects.map((x) => x.r.right));
          const sameLine = maxTop - minTop <= 2;
          const noClip = maxRight <= window.innerWidth + 1 && rects.every((x) => x.r.width > 0 && x.r.height > 0);
          const heightOk = expectTwoRow ? tbRect.height <= 98 : tbRect.height <= 54;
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
        bpResults.push(verifyRowWithUpdate('max', window.innerWidth <= 1620));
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

        // 2. Light mode + Surface + Display Popover + Districts tab
        this.mapCanvas.setView({ kind: 'surface' }, true);
        document.querySelector<HTMLButtonElement>('.sidebar-tab[data-tab="districts"]')?.click();
        document.getElementById('btnDisplayMenu')?.click();
        await new Promise((r) => window.setTimeout(r, 160));
        await captureShot('17_light_mode_display_districts');
        this.toolbar.dismissOpenPopovers();
        document.querySelector<HTMLButtonElement>('.sidebar-tab[data-tab="legend"]')?.click();

        // 3. Light mode + Settings Modal scrolled to bottom + draft preservation on live re-render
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
        const histRow = document.querySelector<HTMLElement>('.history-item');
        const histBtn = histRow?.querySelector<HTMLElement>('.tb-btn');
        if (histRow && histBtn) {
          historyBtnDistinct = getComputedStyle(histRow).backgroundColor !== getComputedStyle(histBtn).backgroundColor;
        } else {
          historyBtnDistinct = true;
        }
        const cardEl = document.querySelector<HTMLElement>('.modal-card');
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
        // Dark Settings bottom (shortcuts + history flat rows)
        this.modalVisible = true;
        this.renderModal();
        await new Promise((r) => window.setTimeout(r, 140));
        const cardEl = document.querySelector<HTMLElement>('.modal-card');
        if (cardEl) cardEl.scrollTop = cardEl.scrollHeight;
        await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(() => r(undefined))));
        await captureShot('20_dark_settings_bottom');
        this.modalVisible = false;
        this.renderModal();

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

        // Also verify Display Popover fits all controls cleanly without truncation on maximized viewport
        const btnDisplay = document.getElementById('btnDisplayMenu') as HTMLButtonElement | null;
        btnDisplay?.click();
        await new Promise((r) => window.setTimeout(r, 120));
        const dpEl = document.getElementById('displayPopover');
        const dpNotClipped = Boolean(
          dpEl &&
            !dpEl.hidden &&
            dpEl.scrollHeight <= dpEl.clientHeight + 2 &&
            dpEl.querySelector('#btnHideTray') !== null,
        );
        this.toolbar.dismissOpenPopovers();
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
        this.diagnosticModal.open(this.config);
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
        this.diagnosticModal.applySyntheticPreviewForTest(synth21);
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
        this.diagnosticModal.applySyntheticPreviewForTest({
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

        this.diagnosticModal.close(true);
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
            document.getElementById('setupModalHost')?.textContent?.includes('保留组合键'),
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

        // Verify hotkey error never leaked into Map Data section
        const mapDataSection = document.querySelector<HTMLElement>('#setupModalHost .modal-section');
        const mapDataClean = !mapDataSection?.querySelector('.modal-alert.danger');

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
        const resetCfg = await invoke<AppConfig>('reset_minimap_roi_calibration', {
          aspectBucket: '21:9',
        });
        const cleared21 = !resetCfg.minimapRoiProfiles['21:9'];
        await invoke('clear_diagnostic_preview_cache');
        const diagAfter = await invoke<TrackingDiagnosticSnapshot>('get_tracking_diagnostics');

        checks.diagnosticsRoiPersistenceRoundTrip = {
          ok:
            diagBefore.wgcSupported !== undefined &&
            has21 &&
            cleared21 &&
            diagAfter.roiSource === 'default',
          detail: `wgc=${diagBefore.wgcSupported}, borderless=${diagBefore.wgcBorderlessSupported}, hdr=${diagBefore.hdrEnabled}, saved21=${has21}, cleared21=${cleared21}, roiAfter=${diagAfter.roiSource}`,
        };
      }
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

  private applyProgress(summary: ProgressSummary): void {
    this.progress = summary;
    this.collectedSet = new Set(summary.collectedIds);
    this.recomputeSearchMatches();
  }

  private async patchConfig(patch: ConfigPatch, rerender = true): Promise<void> {
    this.config = await invoke<AppConfig>('update_config', { patch });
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
    this.appShell.classList.add('has-floor-bar');
    const curFloorId = this.activeView.floorId;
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
      elevationFilter: this.elevationFilter,
      activeView: this.activeView,
      searchQuery: this.searchQuery,
      searchMatches: this.searchMatches,
      activeSearchIndex: this.activeSearchIndex,
      visionReady: this.visionReady,
      syncing: this.syncing,
      followLocked: this.followLocked,
      hasPlayerPose: this.hasPlayerPose,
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
    });
  }

  private renderDetail(): void {
    this.appShell.classList.toggle('has-detail-open', Boolean(this.selectedMarker));
    let itemLabel: string | undefined;
    if (this.selectedMarker && this.pack) {
      for (const c of this.pack.categories) {
        const it = c.items.find((x) => x.id === this.selectedMarker?.itemId);
        if (it) {
          itemLabel = it.name;
          break;
        }
      }
    }
    this.detailPopover.render({
      marker: this.selectedMarker,
      siblings: this.selectedSiblings,
      collectedSet: this.collectedSet,
      elevationOverrides: this.progress.elevationOverrides,
      customNote: this.selectedMarker ? this.progress.notes[this.selectedMarker.id] : undefined,
      itemLabel,
      instant: this.selftestMode,
    });
  }

  private async refreshDiagnosticSummary(): Promise<void> {
    try {
      this.diagnosticSnapshot = await invoke<TrackingDiagnosticSnapshot>('get_tracking_diagnostics');
      if (this.modalVisible) {
        this.renderModal();
      }
    } catch {
      // ignore
    }
  }

  private openDiagnosticModal(): void {
    this.diagnosticModal.open(this.config);
  }

  private async changeCaptureBackend(mode: CaptureBackendMode): Promise<void> {
    await this.patchConfig({ captureBackend: mode });
    this.diagnosticModal.syncBackendConfig(mode);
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
    this.updateRecenterFab();
    this.syncMapState();
    this.renderDetail();
    this.renderModal();
  }
}

function escapeHtml(text: string): string {
  return text
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');
}
