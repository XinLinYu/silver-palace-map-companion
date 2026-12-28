import L from 'leaflet';
import {
  CanvasMarkerLayer,
  type MarkerStack,
  type PickedMarkerSpotlight,
} from './CanvasMarkerLayer';
import { matchesElevationFilter, resolveMarkerElevation } from './elevation';
import {
  getResolvedLocale,
  localizeDistrict,
  localizeSewerScene,
  localizeSewerShortName,
  t,
} from './i18n';
import { getVisualSpec, packAssetUrl } from './markerVisuals';
import { iconHtml } from './icons';
import { mergePlayerTrail } from './playerTrail';
import {
  STACK_MERGE_RADIUS_PX,
  buildMarkerStaticHaystack,
  clusterByRadius,
  markerMatchesSearchQuery,
} from './searchMatch';
import type {
  ActiveMapView,
  ElevationFilter,
  ElevationLevel,
  IndoorFloor,
  IndoorScene,
  MarkerRecord,
  NavigationStatePayload,
  PackData,
  PlayerPosePayload,
  ViewportMatchResult,
} from './types';

export interface MapCanvasCallbacks {
  onSelectMarker: (marker: MarkerRecord | null, siblings: MarkerRecord[]) => void;
  onQuickToggleCollected: (marker: MarkerRecord) => void;
  onQuickToggleDeferred: (marker: MarkerRecord) => void;
  onViewChange: (view: ActiveMapView) => void;
  onBoxSelectMarkers: (ids: string[]) => void;
  onFollowLockChange: (locked: boolean, hasPose: boolean) => void;
  onOpenSewerEntryLightbox?: (imgUrl: string) => void;
}

export class MapCanvas {
  private map: L.Map;
  private container: HTMLElement;
  private callbacks: MapCanvasCallbacks;
  private vectorRenderer: L.Canvas;

  private pack: PackData | null = null;
  private activeView: ActiveMapView = { kind: 'surface' };
  private imageLayer: L.ImageOverlay | null = null;
  private regionLayer = L.layerGroup();
  private rumorLayer = L.layerGroup();
  private entryLayer = L.layerGroup();
  private syncFlashLayer = L.layerGroup();

  private syncMaskOverlayEl: HTMLDivElement;
  private syncMaskTopEl: HTMLDivElement;
  private syncMaskBottomEl: HTMLDivElement;
  private syncMaskLeftEl: HTMLDivElement;
  private syncMaskRightEl: HTMLDivElement;
  private syncMaskFrameEl: HTMLDivElement;

  private markerCanvas: CanvasMarkerLayer;
  private trackCanvas: HTMLCanvasElement;
  private trackCtx: CanvasRenderingContext2D;
  private trackRafId: number | null = null;

  private activeSyncedBounds: L.LatLngBounds | null = null;
  private syncFlashTimer: number | null = null;
  private fitWholeRafId: number | null = null;

  private collectedSet = new Set<string>();
  private deferredMap: Record<string, string> = {};
  private onlyDeferred = false;
  private hiddenItems = new Set<string>();
  private hideCollected = true;
  private elevationOverrides: Record<string, ElevationLevel> = {};
  private customNotes: Record<string, string> = {};
  private showElevationBadges = true;
  private elevationFilter: ElevationFilter = 'all';
  private onlyWithPassword = false;
  private searchQuery = '';
  private searchMatchIdSet: ReadonlySet<string> | null = null;
  private selectedId: string | null = null;
  private navigationState: NavigationStatePayload | null = null;
  private routeIds: string[] = [];
  private routeNumbers = new Map<string, number>();
  private routePreview = false;
  private routeById = new Map<string, MarkerRecord>();
  private indoorEntriesByScene = new Map<string, { pos: [number, number] }[]>();
  private cachedRouteViewKey = '';
  private cachedRouteStaticStops: Array<{ lat: number; lng: number; num: number; entry?: boolean }> = [];
  private cachedRouteHasPoseDependentFirst = false;
  // Reusable flat scratch buffers for zero-GC 60fps route rendering ([x, y, num, isEntry] quads + arrows)
  private routeStopBuf: number[] = [];
  private routeArrowBuf: number[] = [];
  private routeOccupiedSet = new Set<number>();
  private routePillCache = new Map<string, { canvas: HTMLCanvasElement; w: number; h: number }>();
  private paused = false;

  private activeImgW = 6144;
  private activeImgH = 4096;
  private searchHaystackById = new Map<string, string>();
  private markerLatLngById = new Map<string, L.LatLng>();
  private lastRumorKey = '';
  private surfaceMarkers: MarkerRecord[] = [];
  private indoorMarkersByKey = new Map<string, MarkerRecord[]>();
  private preloadedFloorUrls = new Set<string>();
  private retiringOverlay: L.ImageOverlay | null = null;
  private retiringOverlayTimer: number | null = null;
  private lastRenderedStacks: MarkerStack[] = [];

  // Player live tracking & trail state
  private playerPose: PlayerPosePayload | null = null;
  private poseUnavailable = false;
  private showPlayerTrail = true;
  private trailWindowMinutes = 10;
  private followLocked = true;
  private hadInitialLiveLock = false;
  private lastNotifiedFollowLocked: boolean | null = null;
  private lastNotifiedHasPose: boolean | null = null;
  private trackCanvasDirty = false;
  private lastTrackRenderMs = 0;
  // Flat zero-allocation reusable buffers for 60fps Catmull-Rom trail rendering
  private trackSegX: number[] = [];
  private trackSegY: number[] = [];

  private visibleMarkersMap = new Map<string, { marker: MarkerRecord; latLng: L.LatLng }>();

  // Temporary non-destructive showcase override for Feature Guide marker steps (never mutates user config/progress)
  private guideShowcaseOverride: {
    stepId: string;
    markerId: string;
    forceShowElevationBadge: boolean;
  } | null = null;
  private guideViewportRestore: {
    center: L.LatLng;
    zoom: number;
    followLocked: boolean;
  } | null = null;

  // Shift+Drag box selection state
  private boxRectEl: HTMLDivElement | null = null;
  private boxStart: { x: number; y: number } | null = null;

  // Sewer entrance hover real-photo preview card (#1)
  private sewerPreviewEl: HTMLDivElement;
  private sewerPreviewOpenTimer: number | null = null;
  private sewerPreviewHideTimer: number | null = null;
  private hoveredSewerEntryKey: string | null = null;

  constructor(container: HTMLElement, callbacks: MapCanvasCallbacks) {
    this.container = container;
    this.callbacks = callbacks;

    this.map = L.map(container, {
      crs: L.CRS.Simple,
      minZoom: -3.2,
      maxZoom: 2.2,
      zoomControl: false,
      attributionControl: false,
      scrollWheelZoom: false,
      doubleClickZoom: false,
      zoomSnap: 0,
      maxBoundsViscosity: 0.85,
      preferCanvas: true,
    });

    this.vectorRenderer = L.canvas({ padding: 0.35 });

    const districtLabelPane = this.map.createPane('districtLabelPane');
    districtLabelPane.style.zIndex = '420';
    districtLabelPane.style.pointerEvents = 'none';

    const syncMaskPane = this.map.createPane('syncMaskPane');
    syncMaskPane.style.zIndex = '450';
    syncMaskPane.style.pointerEvents = 'none';

    const trackPane = this.map.createPane('playerTrackPane');
    trackPane.style.zIndex = '505';
    trackPane.style.pointerEvents = 'none';

    const markerCanvasPane = this.map.createPane('markerCanvasPane');
    markerCanvasPane.style.zIndex = '520';
    markerCanvasPane.style.pointerEvents = 'none';

    this.regionLayer.addTo(this.map);
    this.rumorLayer.addTo(this.map);
    this.entryLayer.addTo(this.map);
    this.syncFlashLayer.addTo(this.map);

    // Zero-GPU-canvas screen-space DOM mask strips inside syncMaskPane (strictly below track & markers)
    this.syncMaskOverlayEl = document.createElement('div');
    this.syncMaskOverlayEl.className = 'sp-sync-mask-overlay';
    this.syncMaskOverlayEl.hidden = true;
    const mkMaskPart = (cls: string): HTMLDivElement => {
      const el = document.createElement('div');
      el.className = cls;
      this.syncMaskOverlayEl.appendChild(el);
      return el;
    };
    this.syncMaskTopEl = mkMaskPart('sp-sync-mask-strip');
    this.syncMaskBottomEl = mkMaskPart('sp-sync-mask-strip');
    this.syncMaskLeftEl = mkMaskPart('sp-sync-mask-strip');
    this.syncMaskRightEl = mkMaskPart('sp-sync-mask-strip');
    this.syncMaskFrameEl = mkMaskPart('sp-sync-mask-frame');
    syncMaskPane.appendChild(this.syncMaskOverlayEl);

    this.trackCanvas = document.createElement('canvas');
    this.trackCanvas.className = 'sp-track-canvas';
    this.trackCanvas.style.position = 'absolute';
    this.trackCanvas.style.top = '0';
    this.trackCanvas.style.left = '0';
    this.trackCanvas.style.pointerEvents = 'none';
    trackPane.appendChild(this.trackCanvas);
    const tCtx = this.trackCanvas.getContext('2d');
    if (!tCtx) throw new Error('Failed to create 2D context for player track canvas');
    this.trackCtx = tCtx;

    this.trackCanvas.addEventListener('contextlost', (e) => {
      e.preventDefault();
      this.trackCanvas.width = 0;
      this.trackCanvas.height = 0;
      this.trackCanvasDirty = false;
      this.routePillCache.clear();
    });
    this.trackCanvas.addEventListener('contextrestored', () => {
      this.scheduleTrackRedraw();
    });

    this.markerCanvas = new CanvasMarkerLayer(this.map, 'markerCanvasPane', {
      onSelectStack: (rep, siblings) => {
        this.selectedId = rep.id;
        this.markerCanvas.setSelectedId(rep.id);
        this.callbacks.onSelectMarker(rep, siblings);
      },
      onQuickToggleCollected: (rep) => {
        this.callbacks.onQuickToggleCollected(rep);
      },
      onQuickToggleDeferred: (rep) => {
        this.callbacks.onQuickToggleDeferred(rep);
      },
      onClearSelection: () => {
        if (this.selectedId) {
          const prevCollected = this.hideCollected && this.collectedSet.has(this.selectedId);
          this.selectedId = null;
          this.callbacks.onSelectMarker(null, []);
          if (prevCollected) {
            this.renderMarkers();
          } else {
            this.markerCanvas.setSelectedId(null);
          }
        }
      },
    });

    this.map.on('move zoom viewreset resize', this.scheduleTrackRedraw);
    this.map.on('move zoom viewreset resize', this.updateSyncMaskOverlay);
    this.map.on('zoomend', () => this.fitSewerLabels());

    this.setupWheelZoom();
    this.setupBoxSelect();

    if (typeof ResizeObserver !== 'undefined') {
      const ro = new ResizeObserver(() => {
        this.map.invalidateSize({ animate: false });
        if (this.activeSyncedBounds) {
          this.fitToActiveSyncedBounds();
        }
        this.markerCanvas.scheduleRedraw();
        this.scheduleTrackRedraw();
      });
      ro.observe(container);
    }

    this.map.on('dragstart', () => {
      this.clearSyncViewportLock();
      this.unlockFollowByUser();
      this.hideSewerEntryPreview(true);
    });
    this.map.on('movestart zoomstart', () => {
      this.hideSewerEntryPreview(true);
    });

    this.sewerPreviewEl = document.createElement('div');
    this.sewerPreviewEl.className = 'sewer-entry-preview';
    this.sewerPreviewEl.hidden = true;
    (this.container.parentElement ?? this.container).appendChild(this.sewerPreviewEl);
  }

  private notifyFollowState(): void {
    const hasPose = Boolean(this.playerPose?.matched && !this.poseUnavailable);
    if (
      this.followLocked === this.lastNotifiedFollowLocked &&
      hasPose === this.lastNotifiedHasPose
    ) {
      return;
    }
    this.lastNotifiedFollowLocked = this.followLocked;
    this.lastNotifiedHasPose = hasPose;
    this.callbacks.onFollowLockChange(this.followLocked, hasPose);
  }

  public setPoseUnavailable(unavailable: boolean): void {
    if (this.poseUnavailable === unavailable) return;
    this.poseUnavailable = unavailable;
    this.notifyFollowState();
    this.scheduleTrackRedraw();
  }

  /** Fast O(1) marker selection update without re-clustering 1,629 markers. */
  public setSelectedIdOnly(selectedId: string | null): void {
    this.selectedId = selectedId;
    this.markerCanvas.setSelectedId(selectedId);
  }

  public setDeferredState(deferredMap: Record<string, string>, onlyDeferred: boolean): void {
    this.deferredMap = deferredMap;
    this.onlyDeferred = onlyDeferred;
  }

  public setRoute(ids: string[], preview = false): void {
    const sameIds =
      ids.length === this.routeIds.length && ids.every((id, idx) => id === this.routeIds[idx]);
    if (sameIds && preview === this.routePreview) return;
    this.routeIds = ids;
    this.routeNumbers = new Map(ids.map((id, index) => [id, index + 1]));
    this.routePreview = preview;
    this.cachedRouteViewKey = '';
    if (this.pack) this.renderMarkers();
    this.scheduleTrackRedraw();
  }

  public setNavigationState(nav: NavigationStatePayload | null): void {
    this.navigationState = nav;
    this.scheduleTrackRedraw();
  }

  /** Synchronously repaints both marker and track canvases (used during flicker-free expand handshake). */
  public renderMarkersAndTrackSync(): void {
    if (this.paused) return;
    this.markerCanvas.renderNow();
    this.renderPlayerTrackNow();
  }

  private unlockFollowByUser(): void {
    if (this.followLocked) {
      this.followLocked = false;
      this.notifyFollowState();
    }
  }

  public setFollowLocked(locked: boolean): void {
    this.followLocked = locked;
    this.notifyFollowState();
    if (locked && this.playerPose?.matched) {
      this.centerOnPlayerNow(false);
    }
  }

  public isFollowLocked(): boolean {
    return this.followLocked;
  }

  public setPaused(paused: boolean): void {
    this.markerCanvas.setPaused(paused);
    if (this.paused === paused) {
      if (!paused && this.trackCanvas.width <= 2) {
        this.scheduleTrackRedraw();
      }
      return;
    }
    this.paused = paused;
    if (paused) {
      if (this.trackRafId !== null) {
        cancelAnimationFrame(this.trackRafId);
        this.trackRafId = null;
      }
    } else {
      this.scheduleTrackRedraw();
    }
  }

  public waitForSpritesReady(): Promise<void> {
    return this.markerCanvas.waitForSpritesReady();
  }

  public getLoadedIconCount(): number {
    return this.markerCanvas.getLoadedIconCount();
  }

  public getLastCanvasRenderMs(): number {
    return this.markerCanvas.getLastRenderMs();
  }

  public getLastTrackRenderMs(): number {
    return this.lastTrackRenderMs;
  }

  public redrawTrackSyncForBenchmark(): number {
    this.renderPlayerTrackNow();
    return this.lastTrackRenderMs;
  }

  public getMarkerCanvasLayerForTest(): CanvasMarkerLayer {
    return this.markerCanvas;
  }

  public getRenderedStacksForTest(): readonly MarkerStack[] {
    return this.lastRenderedStacks;
  }

  public triggerBoxSelectForTest(ids: string[]): void {
    this.callbacks.onBoxSelectMarkers(ids);
  }

  public getPlayerPose(): PlayerPosePayload | null {
    return this.playerPose;
  }

  public getTrailSegmentCount(): number {
    return this.playerPose?.segments.length ?? 0;
  }

  public setTrailDisplayOptions(showTrail: boolean, windowMinutes: number): void {
    this.showPlayerTrail = showTrail;
    this.trailWindowMinutes = Math.max(3, Math.min(30, windowMinutes));
    this.scheduleTrackRedraw();
  }

  private isPlayablePose(pose: PlayerPosePayload): boolean {
    if (!this.pack || !pose.matched || !pose.latLng || pose.latLng.length !== 2) {
      return false;
    }
    const [lat, lng] = pose.latLng;
    if (!Number.isFinite(lat) || !Number.isFinite(lng) || !Number.isFinite(pose.headingDeg)) {
      return false;
    }
    if (pose.targetKind === 'surface') {
      // Surface playable city envelope (with generous outer road/pier margin; blocks left & bottom map void)
      return lat >= 420 && lat <= 3980 && lng >= 1220 && lng <= 6020;
    }
    if (pose.targetKind === 'indoor' && pose.sceneId && pose.floorId) {
      const floor = this.findFloor(pose.sceneId, pose.floorId);
      if (!floor) return false;
      const px = lng;
      const py = floor.h - lat;
      if (px < 0 || px > floor.w || py < 0 || py > floor.h) {
        return false;
      }
      if (floor.box && floor.box[2] > 0 && floor.box[3] > 0) {
        const [bx, by, bw, bh] = floor.box;
        const pad = 96;
        if (px < bx - pad || px > bx + bw + pad || py < by - pad || py > by + bh + pad) {
          return false;
        }
      }
      return true;
    }
    return false;
  }

  public updatePlayerPose(pose: PlayerPosePayload, forceCenter = false): void {
    // Reject out-of-bounds or NaN poses outright so non-map screens (e.g. gacha summon UI)
    // can never corrupt the valid player pose or push the viewport into map void.
    if (pose.matched && !this.isPlayablePose(pose)) {
      return;
    }
    this.playerPose = mergePlayerTrail(this.playerPose, pose, this.trailWindowMinutes);
    if (forceCenter) {
      this.followLocked = true;
    }
    const isFirstLock = pose.matched && !this.hadInitialLiveLock;
    if (pose.matched) {
      this.hadInitialLiveLock = true;
    }
    this.notifyFollowState();

    if (pose.matched && pose.latLng && !this.poseUnavailable && (forceCenter || this.followLocked)) {
      this.centerOnPlayerNow(forceCenter || isFirstLock);
    } else {
      this.scheduleTrackRedraw();
    }
  }

  public centerOnPlayerNow(
    adjustZoom = true,
    smooth = false,
    preferredZoom?: { surface: [number, number]; indoor: [number, number] },
  ): boolean {
    const pose = this.playerPose;
    if (!this.pack || this.poseUnavailable || !pose || !this.isPlayablePose(pose) || !pose.latLng) {
      return false;
    }

    this.cancelPendingFitWhole();
    this.clearSyncViewportLock();
    this.followLocked = true;
    this.notifyFollowState();

    // Preserve user zoom before layer switch and compute final target zoom upfront so layer switch
    // lands directly on the player coordinate in ONE atomic setView (zero intermediate center jump).
    const rawZoom = this.map.getZoom();
    const curZoom = Number.isFinite(rawZoom) ? rawZoom : 0;

    let nextView: ActiveMapView | null = null;
    let nextW = this.activeImgW;
    let nextH = this.activeImgH;
    if (pose.targetKind === 'indoor' && pose.sceneId && pose.floorId) {
      if (
        this.activeView.kind !== 'indoor' ||
        this.activeView.sceneId !== pose.sceneId ||
        this.activeView.floorId !== pose.floorId
      ) {
        const fl = this.findFloor(pose.sceneId, pose.floorId);
        if (fl) {
          nextView = { kind: 'indoor', sceneId: pose.sceneId, floorId: pose.floorId };
          nextW = fl.w;
          nextH = fl.h;
        }
      }
    } else if (pose.targetKind === 'surface' && this.activeView.kind !== 'surface') {
      nextView = { kind: 'surface' };
      nextW = this.pack.mapWidth;
      nextH = this.pack.mapHeight;
    }

    const viewChanged = nextView !== null;
    const isIndoorView = (nextView ? nextView.kind : this.activeView.kind) === 'indoor';
    const isCompactIndoor = isIndoorView && Math.min(nextW, nextH) <= 1200;
    const minTargetZoom = preferredZoom
      ? isIndoorView
        ? preferredZoom.indoor[0]
        : preferredZoom.surface[0]
      : isCompactIndoor
        ? 0.45
        : 0.15;
    const maxTargetZoom = preferredZoom
      ? isIndoorView
        ? preferredZoom.indoor[1]
        : preferredZoom.surface[1]
      : 1.25;
    const shouldAdjustZoom = adjustZoom || viewChanged;
    const targetZoom = shouldAdjustZoom
      ? Math.min(maxTargetZoom, Math.max(minTargetZoom, curZoom))
      : Math.max(-3.0, Math.min(2.0, curZoom));

    if (nextView) {
      this.setView(nextView, false, false, { center: pose.latLng, zoom: targetZoom });
    } else {
      this.map.setView(
        pose.latLng,
        targetZoom,
        smooth ? { animate: true, duration: 0.34, easeLinearity: 0.22 } : { animate: false },
      );
      this.markerCanvas.scheduleRedraw();
      this.scheduleTrackRedraw();
    }
    return true;
  }

  private setupWheelZoom(): void {
    const el = this.container;
    const step = Math.log2(1.18);
    let wheelRafId: number | null = null;
    let pendingSteps = 0;
    let lastClientX = 0;
    let lastClientY = 0;

    const flushWheelZoom = () => {
      wheelRafId = null;
      if (pendingSteps === 0) return;
      const curZoom = this.map.getZoom();
      const nextZoom = Math.max(
        this.map.getMinZoom(),
        Math.min(this.map.getMaxZoom(), curZoom + pendingSteps * step),
      );
      pendingSteps = 0;
      if (Math.abs(nextZoom - curZoom) < 1e-6) return;

      const rect = el.getBoundingClientRect();
      const cx = lastClientX - rect.left;
      const cy = lastClientY - rect.top;
      const anchor = this.map.containerPointToLatLng([cx, cy]);
      const anchorProj = this.map.project(anchor, nextZoom);
      const size = this.map.getSize();
      const nextCenter = this.map.unproject(
        L.point(anchorProj.x - (cx - size.x * 0.5), anchorProj.y - (cy - size.y * 0.5)),
        nextZoom,
      );
      this.clearSyncViewportLock();
      // Single atomic cursor-anchored setView (eliminates setZoom + panBy double redraw pipeline)
      this.map.setView(nextCenter, nextZoom, { animate: false });
    };

    el.addEventListener(
      'wheel',
      (e) => {
        e.preventDefault();
        if (e.deltaY === 0) return;
        pendingSteps += e.deltaY < 0 ? 1 : -1;
        lastClientX = e.clientX;
        lastClientY = e.clientY;
        if (wheelRafId === null) {
          wheelRafId = requestAnimationFrame(flushWheelZoom);
        }
      },
      { passive: false },
    );
  }

  private setupBoxSelect(): void {
    const stage = this.container.parentElement;
    if (!stage) return;

    this.container.addEventListener('mousedown', (e) => {
      if (!e.shiftKey || e.button !== 0) return;
      if (e.target instanceof Element && e.target.closest('.sp-sewer-entry')) return;
      e.preventDefault();
      e.stopPropagation();
      this.map.dragging.disable();
      const rect = this.container.getBoundingClientRect();
      this.boxStart = { x: e.clientX - rect.left, y: e.clientY - rect.top };

      this.boxRectEl?.remove();
      const box = document.createElement('div');
      box.className = 'box-select-rect';
      box.style.left = `${this.boxStart.x}px`;
      box.style.top = `${this.boxStart.y}px`;
      box.style.width = '0px';
      box.style.height = '0px';
      stage.appendChild(box);
      this.boxRectEl = box;
    });

    window.addEventListener('mousemove', (e) => {
      if (!this.boxStart || !this.boxRectEl) return;
      const rect = this.container.getBoundingClientRect();
      const curX = Math.max(0, Math.min(rect.width, e.clientX - rect.left));
      const curY = Math.max(0, Math.min(rect.height, e.clientY - rect.top));
      const x = Math.min(this.boxStart.x, curX);
      const y = Math.min(this.boxStart.y, curY);
      const w = Math.abs(curX - this.boxStart.x);
      const h = Math.abs(curY - this.boxStart.y);
      this.boxRectEl.style.left = `${x}px`;
      this.boxRectEl.style.top = `${y}px`;
      this.boxRectEl.style.width = `${w}px`;
      this.boxRectEl.style.height = `${h}px`;
    });

    const cancelBoxSelect = () => {
      if (!this.boxStart) return;
      this.boxStart = null;
      this.boxRectEl?.remove();
      this.boxRectEl = null;
      this.map.dragging.enable();
    };

    window.addEventListener('blur', cancelBoxSelect);
    window.addEventListener('keydown', (e) => {
      if (e.key === 'Escape' && this.boxStart) {
        e.preventDefault();
        cancelBoxSelect();
      }
    });

    window.addEventListener('mouseup', (e) => {
      if (!this.boxStart) return;
      const rect = this.container.getBoundingClientRect();
      const endX = Math.max(0, Math.min(rect.width, e.clientX - rect.left));
      const endY = Math.max(0, Math.min(rect.height, e.clientY - rect.top));
      const minX = Math.min(this.boxStart.x, endX);
      const maxX = Math.max(this.boxStart.x, endX);
      const minY = Math.min(this.boxStart.y, endY);
      const maxY = Math.max(this.boxStart.y, endY);

      cancelBoxSelect();

      if (maxX - minX < 12 || maxY - minY < 12) return;
      this.markerCanvas.suppressNextClick();

      const selectedIds: string[] = [];
      for (const [id, entry] of this.visibleMarkersMap) {
        if (this.collectedSet.has(id)) continue;
        const pt = this.map.latLngToContainerPoint(entry.latLng);
        if (pt.x >= minX && pt.x <= maxX && pt.y >= minY && pt.y <= maxY) {
          selectedIds.push(id);
        }
      }
      this.callbacks.onBoxSelectMarkers(selectedIds);
    });
  }

  private rebuildLayerMarkerPartitions(pack: PackData): void {
    this.searchHaystackById.clear();
    this.markerLatLngById.clear();
    this.routeById = new Map(pack.markers.map(m => [m.id, m]));
    this.indoorEntriesByScene.clear();
    this.cachedRouteViewKey = '';
    this.lastRumorKey = '';
    const floorHeightByKey = new Map<string, number>();
    for (const sc of pack.indoor.scenes) {
      this.indoorEntriesByScene.set(sc.id, sc.entries);
      for (const fl of sc.floors) {
        floorHeightByKey.set(`${sc.id}::${fl.id}`, fl.h);
      }
    }
    const surface: MarkerRecord[] = [];
    const indoorMap = new Map<string, MarkerRecord[]>();
    for (let i = 0; i < pack.markers.length; i++) {
      const m = pack.markers[i];
      if (!m.indoor) {
        surface.push(m);
        this.markerLatLngById.set(m.id, L.latLng(m.pos[0], m.pos[1]));
      } else {
        const key = `${m.indoor.s}::${m.indoor.f}`;
        let list = indoorMap.get(key);
        if (!list) {
          list = [];
          indoorMap.set(key, list);
        }
        list.push(m);
        const fh = floorHeightByKey.get(key);
        if (fh !== undefined) {
          this.markerLatLngById.set(m.id, L.latLng(fh - m.indoor.y, m.indoor.x));
        }
      }
    }
    this.surfaceMarkers = surface;
    this.indoorMarkersByKey = indoorMap;
  }

  private getActiveLayerMarkers(): readonly MarkerRecord[] {
    if (this.activeView.kind === 'surface') {
      return this.surfaceMarkers;
    }
    return this.indoorMarkersByKey.get(`${this.activeView.sceneId}::${this.activeView.floorId}`) ?? [];
  }

  public setPack(pack: PackData): void {
    this.pack = pack;
    this.rebuildLayerMarkerPartitions(pack);
    this.setView({ kind: 'surface' }, true);
  }

  /**
   * Seamlessly applies an updated map pack without kicking the user out of their current
   * district, underground floor, zoom level, or active player trail.
   */
  public refreshPackInPlace(pack: PackData, mapImagesChanged: boolean): void {
    const prevPack = this.pack;
    this.pack = pack;
    this.rebuildLayerMarkerPartitions(pack);

    if (!prevPack) {
      this.setView({ kind: 'surface' }, true);
      return;
    }

    if (
      this.activeView.kind === 'indoor' &&
      !this.findFloor(this.activeView.sceneId, this.activeView.floorId)
    ) {
      this.preloadedFloorUrls.clear();
      this.setView({ kind: 'surface' }, true);
      return;
    }

    if (mapImagesChanged) {
      const curCenter = this.map.getCenter();
      const curZoom = this.map.getZoom();
      this.preloadedFloorUrls.clear();
      this.setView(this.activeView, false, false, {
        center: [curCenter.lat, curCenter.lng],
        zoom: Number.isFinite(curZoom) ? curZoom : 0,
      });
      return;
    }

    if (this.activeView.kind === 'surface') {
      this.regionLayer.clearLayers();
      this.entryLayer.clearLayers();
      this.renderSurfaceDistricts();
      this.renderSewerEntries();
    }
    this.renderMarkers();
    this.scheduleTrackRedraw();
  }

  public getView(): ActiveMapView {
    return this.activeView;
  }

  public invalidateSize(): void {
    this.map.invalidateSize({ animate: false });
    if (this.activeSyncedBounds) {
      this.fitToActiveSyncedBounds();
    }
    this.markerCanvas.scheduleRedraw();
    this.scheduleTrackRedraw();
  }

  public getVisibleMarkerCount(): number {
    return this.visibleMarkersMap.size;
  }

  public isSyncViewportLocked(): boolean {
    return this.activeSyncedBounds !== null;
  }

  public getMapZoom(): number {
    return this.map.getZoom();
  }

  public getMapCenter(): { lat: number; lng: number } {
    const c = this.map.getCenter();
    return { lat: c.lat, lng: c.lng };
  }

  public panMapByOffsetForTest(dx: number, dy: number): void {
    this.unlockFollowByUser();
    this.map.panBy([dx, dy], { animate: false });
  }

  public clearSyncViewportLock(): void {
    if (!this.activeSyncedBounds) return;
    this.activeSyncedBounds = null;
    this.syncMaskOverlayEl.hidden = true;
    this.syncFlashLayer.clearLayers();
    if (this.syncFlashTimer !== null) {
      window.clearTimeout(this.syncFlashTimer);
      this.syncFlashTimer = null;
    }
    if (this.activeView.kind === 'surface') {
      this.renderSewerEntries();
    }
    this.renderMarkers();
  }

  private updateSyncMaskOverlay = (): void => {
    if (!this.activeSyncedBounds) {
      this.syncMaskOverlayEl.hidden = true;
      return;
    }
    const size = this.map.getSize();
    if (size.x <= 0 || size.y <= 0) {
      this.syncMaskOverlayEl.hidden = true;
      return;
    }

    const topLeft = this.map.containerPointToLayerPoint([0, 0]);
    L.DomUtil.setPosition(this.syncMaskOverlayEl, topLeft);
    this.syncMaskOverlayEl.style.width = `${size.x}px`;
    this.syncMaskOverlayEl.style.height = `${size.y}px`;
    this.syncMaskOverlayEl.hidden = false;

    const nw = this.map.latLngToContainerPoint(this.activeSyncedBounds.getNorthWest());
    const se = this.map.latLngToContainerPoint(this.activeSyncedBounds.getSouthEast());
    const left = Math.max(0, Math.min(size.x, Math.round(Math.min(nw.x, se.x))));
    const right = Math.max(0, Math.min(size.x, Math.round(Math.max(nw.x, se.x))));
    const top = Math.max(0, Math.min(size.y, Math.round(Math.min(nw.y, se.y))));
    const bottom = Math.max(0, Math.min(size.y, Math.round(Math.max(nw.y, se.y))));
    const midH = Math.max(0, bottom - top);
    const frameW = Math.max(0, right - left);
    if (frameW < 48 || midH < 48) {
      this.clearSyncViewportLock();
      return;
    }

    this.syncMaskTopEl.style.left = '0px';
    this.syncMaskTopEl.style.top = '0px';
    this.syncMaskTopEl.style.width = `${size.x}px`;
    this.syncMaskTopEl.style.height = `${top}px`;

    this.syncMaskBottomEl.style.left = '0px';
    this.syncMaskBottomEl.style.top = `${bottom}px`;
    this.syncMaskBottomEl.style.width = `${size.x}px`;
    this.syncMaskBottomEl.style.height = `${Math.max(0, size.y - bottom)}px`;

    this.syncMaskLeftEl.style.left = '0px';
    this.syncMaskLeftEl.style.top = `${top}px`;
    this.syncMaskLeftEl.style.width = `${left}px`;
    this.syncMaskLeftEl.style.height = `${midH}px`;

    this.syncMaskRightEl.style.left = `${right}px`;
    this.syncMaskRightEl.style.top = `${top}px`;
    this.syncMaskRightEl.style.width = `${Math.max(0, size.x - right)}px`;
    this.syncMaskRightEl.style.height = `${midH}px`;

    this.syncMaskFrameEl.style.left = `${left}px`;
    this.syncMaskFrameEl.style.top = `${top}px`;
    this.syncMaskFrameEl.style.width = `${frameW}px`;
    this.syncMaskFrameEl.style.height = `${midH}px`;
  };

  private fitToActiveSyncedBounds(): void {
    if (!this.activeSyncedBounds) return;
    const size = this.map.getSize();
    if (size.x < 80 || size.y < 80) return;
    this.map.stop();
    const rawZoom = this.map.getBoundsZoom(this.activeSyncedBounds, false, L.point(0, 0));
    if (!Number.isFinite(rawZoom)) {
      this.clearSyncViewportLock();
      return;
    }
    const safeZoom = Math.max(-3.0, Math.min(1.85, rawZoom));
    this.map.setView(this.activeSyncedBounds.getCenter(), safeZoom, {
      animate: false,
      reset: true,
    } as L.ZoomPanOptions);
    this.updateSyncMaskOverlay();
  }

  public updateState(opts: {
    collectedIds: Set<string>;
    hiddenItemIds: Set<string>;
    hideCollected: boolean;
    elevationOverrides: Record<string, ElevationLevel>;
    customNotes?: Record<string, string>;
    showElevationBadges: boolean;
    elevationFilter: ElevationFilter;
    onlyWithPassword?: boolean;
    searchQuery: string;
    searchMatchIdSet?: ReadonlySet<string> | null;
    selectedId: string | null;
  }): void {
    this.collectedSet = opts.collectedIds;
    this.hiddenItems = opts.hiddenItemIds;
    this.hideCollected = opts.hideCollected;
    this.elevationOverrides = opts.elevationOverrides;
    this.customNotes = opts.customNotes ?? {};
    this.showElevationBadges = opts.showElevationBadges;
    this.elevationFilter = opts.elevationFilter;
    this.onlyWithPassword = Boolean(opts.onlyWithPassword);
    this.searchQuery = opts.searchQuery.trim().toLowerCase();
    this.searchMatchIdSet = opts.searchMatchIdSet ?? null;
    this.selectedId = opts.selectedId;

    // Auto-heal paused canvas if visible window receives filter/state updates
    if (this.paused && document.visibilityState === 'visible') {
      const sz = this.map.getSize();
      if (sz.x > 100 && sz.y > 100) {
        this.setPaused(false);
      }
    }

    this.renderMarkers();

    // If a stale sync lock clips all matching markers to 0 while the active layer has markers,
    // automatically lift the sync lock so toggling sidebar filters never appears broken.
    if (this.activeSyncedBounds && this.visibleMarkersMap.size === 0 && this.hasAnyMatchingMarkerUnclipped()) {
      this.clearSyncViewportLock();
    }
  }

  // Normal searches already supply the ID set from the app's index. Only build
  // the fallback strings when a caller actually searches without that index.
  private searchText(marker: MarkerRecord): string {
    const cached = this.searchHaystackById.get(marker.id);
    if (cached !== undefined) return cached;
    const text = buildMarkerStaticHaystack(marker);
    this.searchHaystackById.set(marker.id, text);
    return text;
  }

  private hasAnyMatchingMarkerUnclipped(): boolean {
    if (!this.pack) return false;
    const layerMarkers = this.getActiveLayerMarkers();
    for (let i = 0; i < layerMarkers.length; i++) {
      const m = layerMarkers[i];
      const isCollected = this.collectedSet.has(m.id);
      if (this.hideCollected && isCollected && m.id !== this.selectedId) continue;
      if (this.onlyDeferred) {
        const isDef = Object.prototype.hasOwnProperty.call(this.deferredMap, m.id) && !isCollected;
        if (!isDef && m.id !== this.selectedId) continue;
      }
      const elev = resolveMarkerElevation(m, this.elevationOverrides);
      if (this.searchQuery) {
        if (this.searchMatchIdSet) {
          if (!this.searchMatchIdSet.has(m.id)) continue;
        } else {
          const staticHay = this.searchText(m);
          if (!markerMatchesSearchQuery(m, this.searchQuery, staticHay, elev, this.customNotes[m.id])) {
            continue;
          }
        }
      }
      if (!this.onlyDeferred && this.hiddenItems.has(m.itemId) && m.id !== this.selectedId && !this.searchQuery) {
        continue;
      }
      if (!this.onlyDeferred && !matchesElevationFilter(elev.level, this.elevationFilter) && m.id !== this.selectedId) {
        continue;
      }
      if (!this.onlyDeferred && this.onlyWithPassword && m.passwords.length === 0 && m.id !== this.selectedId) {
        continue;
      }
      return true;
    }
    return false;
  }

  /** Re-renders locale-dependent surface labels, sewer entry badges, and marker hover text. */
  public refreshLocale(): void {
    this.hideSewerEntryPreview(true);
    if (this.activeView.kind === 'surface') {
      this.regionLayer.clearLayers();
      this.renderSurfaceDistricts();
      this.renderSewerEntries();
    }
    this.renderMarkers();
  }

  private cancelPendingFitWhole(): void {
    if (this.fitWholeRafId !== null) {
      cancelAnimationFrame(this.fitWholeRafId);
      this.fitWholeRafId = null;
    }
  }

  private clearRetiringOverlay(): void {
    if (this.retiringOverlayTimer !== null) {
      window.clearTimeout(this.retiringOverlayTimer);
      this.retiringOverlayTimer = null;
    }
    if (this.retiringOverlay) {
      this.map.removeLayer(this.retiringOverlay);
      this.retiringOverlay = null;
    }
  }

  private prewarmSceneFloorImages(sceneId: string): void {
    const sc = this.findScene(sceneId);
    if (!sc || sc.floors.length <= 1) return;
    for (const fl of sc.floors) {
      const url = packAssetUrl(fl.img);
      if (this.preloadedFloorUrls.has(url)) continue;
      this.preloadedFloorUrls.add(url);
      const img = new Image();
      img.decoding = 'async';
      img.src = url;
    }
  }

  public setView(
    view: ActiveMapView,
    fitWhole = true,
    manualAction = false,
    initialTarget?: { center: L.LatLngExpression; zoom: number },
  ): void {
    if (!this.pack) return;
    this.cancelPendingFitWhole();
    if (manualAction) {
      this.unlockFollowByUser();
    }
    const prevImgW = this.activeImgW;
    const prevImgH = this.activeImgH;
    const prevOverlay = this.imageLayer;
    this.clearRetiringOverlay();
    this.activeView = view;

    this.regionLayer.clearLayers();
    this.entryLayer.clearLayers();
    this.activeSyncedBounds = null;
    this.syncMaskOverlayEl.hidden = true;
    this.map.setMaxBounds(undefined as unknown as L.LatLngBoundsExpression);
    this.map.stop();
    this.syncFlashLayer.clearLayers();
    if (this.syncFlashTimer !== null) {
      window.clearTimeout(this.syncFlashTimer);
      this.syncFlashTimer = null;
    }

    const swapOverlay = (url: string, bounds: L.LatLngBoundsExpression, sameBounds: boolean) => {
      const nextOverlay = L.imageOverlay(url, bounds).addTo(this.map);
      this.imageLayer = nextOverlay;
      if (prevOverlay && sameBounds) {
        // Double-buffer same-dimension floor transitions (e.g. B1 <-> B2 <-> B3 <-> B4) so the
        // previous floor stays painted until the incoming floor decodes (zero black blink).
        this.retiringOverlay = prevOverlay;
        const finishSwap = () => {
          if (this.retiringOverlay === prevOverlay) {
            this.clearRetiringOverlay();
          }
        };
        nextOverlay.once('load', finishSwap);
        this.retiringOverlayTimer = window.setTimeout(finishSwap, 200);
      } else if (prevOverlay) {
        this.map.removeLayer(prevOverlay);
      }
    };

    if (view.kind === 'surface') {
      this.activeImgW = this.pack.mapWidth;
      this.activeImgH = this.pack.mapHeight;
      const bounds: L.LatLngBoundsExpression = [
        [0, 0],
        [this.pack.mapHeight, this.pack.mapWidth],
      ];
      swapOverlay(packAssetUrl('assets/map.webp'), bounds, false);
      if (fitWhole) {
        this.map.fitBounds(bounds, { animate: false });
        this.fitWholeRafId = requestAnimationFrame(() => {
          this.fitWholeRafId = null;
          this.map.invalidateSize({ animate: false });
          if (this.activeView.kind === 'surface') {
            this.map.fitBounds(bounds, { animate: false });
          }
        });
      } else if (initialTarget) {
        this.map.setView(initialTarget.center, initialTarget.zoom, {
          animate: false,
          reset: true,
        } as L.ZoomPanOptions);
      } else {
        this.map.setView([this.activeImgH * 0.5, this.activeImgW * 0.5], 0, {
          animate: false,
          reset: true,
        } as L.ZoomPanOptions);
      }
      this.map.setMaxBounds([
        [-900, -900],
        [this.pack.mapHeight + 900, this.pack.mapWidth + 900],
      ]);
      this.renderSurfaceDistricts();
      this.renderSewerEntries();
    } else {
      const floor = this.findFloor(view.sceneId, view.floorId);
      if (!floor) {
        this.setView({ kind: 'surface' }, fitWhole);
        return;
      }
      const sameBounds = prevOverlay !== null && prevImgW === floor.w && prevImgH === floor.h;
      this.activeImgW = floor.w;
      this.activeImgH = floor.h;
      const bounds: L.LatLngBoundsExpression = [
        [0, 0],
        [floor.h, floor.w],
      ];
      const fitTargetBounds: L.LatLngBoundsExpression =
        floor.box && floor.box[2] > 0 && floor.box[3] > 0
          ? [
              [Math.max(0, floor.h - (floor.box[1] + floor.box[3])), Math.max(0, floor.box[0])],
              [
                Math.min(floor.h, floor.h - floor.box[1]),
                Math.min(floor.w, floor.box[0] + floor.box[2]),
              ],
            ]
          : bounds;
      swapOverlay(packAssetUrl(floor.img), bounds, sameBounds);
      this.prewarmSceneFloorImages(view.sceneId);
      if (fitWhole) {
        this.map.fitBounds(fitTargetBounds, { animate: false, padding: [28, 28] });
        this.fitWholeRafId = requestAnimationFrame(() => {
          this.fitWholeRafId = null;
          this.map.invalidateSize({ animate: false });
          if (
            this.activeView.kind === 'indoor' &&
            this.activeView.sceneId === view.sceneId &&
            this.activeView.floorId === view.floorId
          ) {
            this.map.fitBounds(fitTargetBounds, { animate: false, padding: [28, 28] });
          }
        });
      } else if (initialTarget) {
        this.map.setView(initialTarget.center, initialTarget.zoom, {
          animate: false,
          reset: true,
        } as L.ZoomPanOptions);
      } else {
        this.map.setView([this.activeImgH * 0.5, this.activeImgW * 0.5], 0, {
          animate: false,
          reset: true,
        } as L.ZoomPanOptions);
      }
      this.map.setMaxBounds([
        [-2600, -2600],
        [floor.h + 2600, floor.w + 2600],
      ]);
    }

    this.callbacks.onViewChange(view);
    this.renderMarkers();
    this.scheduleTrackRedraw();
  }

  private findScene(sceneId: string): IndoorScene | undefined {
    return this.pack?.indoor.scenes.find((s) => s.id === sceneId);
  }

  private findFloor(sceneId: string, floorId: string): IndoorFloor | undefined {
    const sc = this.findScene(sceneId);
    return sc?.floors.find((f) => f.id === floorId) ?? sc?.floors[0];
  }

  private renderSurfaceDistricts(): void {
    if (!this.pack) return;
    for (const reg of this.pack.regions) {
      if (!reg.visible || reg.points.length < 3) continue;
      L.polygon(reg.points, {
        renderer: this.vectorRenderer,
        color: 'rgba(148, 163, 184, 0.34)',
        weight: 1.2,
        dashArray: '6 6',
        fillColor: 'rgba(148, 163, 184, 0.02)',
        fillOpacity: 0.35,
        interactive: false,
      }).addTo(this.regionLayer);

      let sLat = 0;
      let sLng = 0;
      for (const p of reg.points) {
        sLat += p[0];
        sLng += p[1];
      }
      const center: L.LatLngExpression = [sLat / reg.points.length, sLng / reg.points.length];
      const loc = getResolvedLocale();
      L.marker(center, {
        pane: 'districtLabelPane',
        interactive: false,
        icon: L.divIcon({
          className: '',
          html: `<div class="sp-district-label">${escapeHtml(localizeDistrict(reg.name, loc))}</div>`,
          iconSize: [0, 0],
        }),
      }).addTo(this.regionLayer);
    }
  }

  private scheduleSewerEntryPreview(
    scene: IndoorScene,
    entry: IndoorScene['entries'][number],
    anchorLatLng: [number, number],
  ): void {
    if (this.sewerPreviewHideTimer !== null) {
      window.clearTimeout(this.sewerPreviewHideTimer);
      this.sewerPreviewHideTimer = null;
    }
    if (this.sewerPreviewOpenTimer !== null) {
      window.clearTimeout(this.sewerPreviewOpenTimer);
      this.sewerPreviewOpenTimer = null;
    }
    // If already showing a card, switch smoothly right away; otherwise wait 75ms to avoid brush-over flicker
    if (!this.sewerPreviewEl.hidden) {
      this.showSewerEntryPreview(scene, entry, anchorLatLng);
      return;
    }
    this.sewerPreviewOpenTimer = window.setTimeout(() => {
      this.sewerPreviewOpenTimer = null;
      this.showSewerEntryPreview(scene, entry, anchorLatLng);
    }, 75);
  }

  private showSewerEntryPreview(
    scene: IndoorScene,
    entry: IndoorScene['entries'][number],
    anchorLatLng: [number, number],
  ): void {
    if (this.sewerPreviewHideTimer !== null) {
      window.clearTimeout(this.sewerPreviewHideTimer);
      this.sewerPreviewHideTimer = null;
    }
    if (this.sewerPreviewOpenTimer !== null) {
      window.clearTimeout(this.sewerPreviewOpenTimer);
      this.sewerPreviewOpenTimer = null;
    }
    const loc = getResolvedLocale();
    const sceneLabel = localizeSewerScene(scene.id, scene.name, loc);
    const imgUrl = entry.img ? packAssetUrl(entry.img) : null;
    const key = `${scene.id}:${entry.id}:${loc}`;
    if (this.hoveredSewerEntryKey !== key || this.sewerPreviewEl.hidden) {
      this.hoveredSewerEntryKey = key;
      const imgBlock = imgUrl
        ? `<div class="sewer-preview-img-wrap">
             <img class="sewer-preview-img" src="${escapeHtml(imgUrl)}" alt="${escapeHtml(sceneLabel)}" decoding="async" />
           </div>`
        : '';
      this.sewerPreviewEl.innerHTML = `
        <div class="sewer-preview-head">
          <span class="sewer-preview-title">${escapeHtml(sceneLabel)}</span>
          <span class="sewer-preview-id">#${escapeHtml(entry.id)}</span>
        </div>
        ${imgBlock}
        <div class="sewer-preview-foot">${escapeHtml(t('map.sewerPreviewHint'))}</div>
      `;
      const imgEl = this.sewerPreviewEl.querySelector<HTMLImageElement>('.sewer-preview-img');
      if (imgEl) {
        imgEl.addEventListener('error', () => {
          const wrap = imgEl.closest<HTMLElement>('.sewer-preview-img-wrap');
          if (wrap) wrap.hidden = true;
        });
      }
    }

    this.sewerPreviewEl.hidden = false;
    const pt = this.map.latLngToContainerPoint(L.latLng(anchorLatLng[0], anchorLatLng[1]));
    const hostRect = (this.container.parentElement ?? this.container).getBoundingClientRect();
    const cardW = this.sewerPreviewEl.offsetWidth || 248;
    const cardH = this.sewerPreviewEl.offsetHeight || (imgUrl ? 196 : 64);
    const margin = 12;
    const left = Math.max(margin, Math.min(hostRect.width - cardW - margin, pt.x - cardW * 0.5));
    const aboveY = pt.y - cardH - 22;
    const top =
      aboveY >= margin
        ? aboveY
        : Math.min(hostRect.height - cardH - margin, pt.y + 22);
    this.sewerPreviewEl.style.left = `${Math.round(left)}px`;
    this.sewerPreviewEl.style.top = `${Math.round(Math.max(margin, top))}px`;
    this.sewerPreviewEl.classList.add('is-open');
  }

  private hideSewerEntryPreview(immediate = false): void {
    if (this.sewerPreviewOpenTimer !== null) {
      window.clearTimeout(this.sewerPreviewOpenTimer);
      this.sewerPreviewOpenTimer = null;
    }
    if (this.sewerPreviewHideTimer !== null) {
      window.clearTimeout(this.sewerPreviewHideTimer);
      this.sewerPreviewHideTimer = null;
    }
    if (immediate) {
      this.hoveredSewerEntryKey = null;
      this.sewerPreviewEl.classList.remove('is-open');
      this.sewerPreviewEl.hidden = true;
      return;
    }
    this.sewerPreviewHideTimer = window.setTimeout(() => {
      this.sewerPreviewHideTimer = null;
      this.hoveredSewerEntryKey = null;
      this.sewerPreviewEl.classList.remove('is-open');
      this.sewerPreviewEl.hidden = true;
    }, 90);
  }

  private fitSewerLabels(): void {
    const entries = this.entryLayer.getLayers() as L.Marker[];
    if (entries.length < 2) return;
    const points = entries.map((m) => this.map.latLngToLayerPoint(m.getLatLng()));
    const badges = entries.map((m) => m.getElement()?.querySelector<HTMLElement>('.sp-sewer-entry'));
    const widths = badges.map((el) => (el?.querySelector('span')?.offsetWidth ?? 0) + 22);
    badges.forEach((el, i) => {
      const crowded = points.some((p, j) => j !== i &&
        Math.abs(p.y - points[i].y) < 32 && Math.abs(p.x - points[i].x) < (widths[i] + widths[j]) / 2 + 4);
      el?.classList.toggle('is-compact', crowded);
    });
  }

  private renderSewerEntries(): void {
    this.entryLayer.clearLayers();
    this.hideSewerEntryPreview(true);
    if (!this.pack) return;
    const loc = getResolvedLocale();
    for (const scene of this.pack.indoor.scenes) {
      const firstFloor = scene.floors[0];
      if (!firstFloor) continue;
      const shortName = localizeSewerShortName(scene.id, scene.name, loc);
      const fullName = localizeSewerScene(scene.id, scene.name, loc);
      for (const entry of scene.entries) {
        if (
          this.activeSyncedBounds &&
          !boundsContainsWithEps(this.activeSyncedBounds, L.latLng(entry.pos[0], entry.pos[1]), 2)
        ) {
          continue;
        }
        const m = L.marker(entry.pos, {
          icon: L.divIcon({
            className: '',
            html: `<div class="sp-sewer-entry" title="${escapeHtml(t('map.sewerBadgeTitle', { name: fullName }))}">${iconHtml('layers', 14)}<span>${escapeHtml(t('map.sewerBadge', { name: shortName }))}</span></div>`,
            iconSize: [0, 0],
          }),
          zIndexOffset: 200,
          riseOnHover: true,
        });
        m.on('click', (ev) => {
          L.DomEvent.stopPropagation(ev);
          this.hideSewerEntryPreview(true);
          this.setView({ kind: 'indoor', sceneId: scene.id, floorId: firstFloor.id }, true, true);
        });
        m.on('mouseover', () => {
          this.scheduleSewerEntryPreview(scene, entry, entry.pos);
        });
        m.on('mouseout', () => {
          this.hideSewerEntryPreview(false);
        });
        m.on('contextmenu', (ev) => {
          L.DomEvent.preventDefault(ev.originalEvent);
          L.DomEvent.stopPropagation(ev);
          this.hideSewerEntryPreview(true);
          if (entry.img && this.callbacks.onOpenSewerEntryLightbox) {
            this.callbacks.onOpenSewerEntryLightbox(packAssetUrl(entry.img));
          }
        });
        m.addTo(this.entryLayer);
      }
    }
    this.fitSewerLabels();
  }

  public renderMarkers(): void {
    this.visibleMarkersMap.clear();
    if (!this.pack) {
      if (this.lastRumorKey !== '') {
        this.rumorLayer.clearLayers();
        this.lastRumorKey = '';
      }
      this.lastRenderedStacks = [];
      this.markerCanvas.setData([], null);
      return;
    }

    const currentFloor =
      this.activeView.kind === 'indoor'
        ? this.findFloor(this.activeView.sceneId, this.activeView.floorId)
        : undefined;

    const visibleEntries: { marker: MarkerRecord; latLng: L.LatLng; elev: ReturnType<typeof resolveMarkerElevation> }[] = [];
    const visibleRumorMarkers: MarkerRecord[] = [];
    const layerMarkers = this.getActiveLayerMarkers();
    const isSurface = this.activeView.kind === 'surface';
    if (!isSurface && !currentFloor) {
      if (this.lastRumorKey !== '') {
        this.rumorLayer.clearLayers();
        this.lastRumorKey = '';
      }
      this.lastRenderedStacks = [];
      this.markerCanvas.setData([], this.selectedId);
      return;
    }

    for (let i = 0; i < layerMarkers.length; i++) {
      const m = layerMarkers[i];
      const latLng =
        this.markerLatLngById.get(m.id) ??
        (isSurface
          ? L.latLng(m.pos[0], m.pos[1])
          : L.latLng(currentFloor!.h - m.indoor!.y, m.indoor!.x));

      const isGuideShowcase = this.guideShowcaseOverride?.markerId === m.id;

      if (
        !isGuideShowcase &&
        this.activeSyncedBounds &&
        !boundsContainsWithEps(this.activeSyncedBounds, latLng, 2)
      ) {
        continue;
      }

      const isCollected = this.collectedSet.has(m.id);
      if (!isGuideShowcase && this.hideCollected && isCollected && m.id !== this.selectedId) continue;

      const showTarget = isGuideShowcase || this.routeNumbers.has(m.id);
      if (!showTarget && this.onlyDeferred) {
        const isDef = Object.prototype.hasOwnProperty.call(this.deferredMap, m.id) && !isCollected;
        if (!isDef && m.id !== this.selectedId) continue;
      }

      const elev = resolveMarkerElevation(m, this.elevationOverrides);
      if (!showTarget && this.searchQuery) {
        if (this.searchMatchIdSet) {
          if (!this.searchMatchIdSet.has(m.id)) continue;
        } else {
          const staticHay = this.searchText(m);
          if (
            !markerMatchesSearchQuery(m, this.searchQuery, staticHay, elev, this.customNotes[m.id])
          ) {
            continue;
          }
        }
      }

      if (
        !showTarget &&
        !this.onlyDeferred &&
        this.hiddenItems.has(m.itemId) &&
        m.id !== this.selectedId &&
        !this.searchQuery
      ) {
        continue;
      }

      if (
        !showTarget &&
        !this.onlyDeferred &&
        !matchesElevationFilter(elev.level, this.elevationFilter) &&
        m.id !== this.selectedId
      ) {
        continue;
      }

      if (
        !showTarget &&
        !this.onlyDeferred &&
        this.onlyWithPassword &&
        m.passwords.length === 0 &&
        m.id !== this.selectedId
      ) {
        continue;
      }

      if (m.range && m.range.length === 2 && isSurface) {
        visibleRumorMarkers.push(m);
      }

      const entry = { marker: m, latLng, elev };
      this.visibleMarkersMap.set(m.id, entry);
      visibleEntries.push(entry);
    }

    const nextRumorKey =
      visibleRumorMarkers.length === 0
        ? ''
        : visibleRumorMarkers.map((rm) => rm.id).join(',');
    if (nextRumorKey !== this.lastRumorKey) {
      this.rumorLayer.clearLayers();
      this.lastRumorKey = nextRumorKey;
      for (let i = 0; i < visibleRumorMarkers.length; i++) {
        const rm = visibleRumorMarkers[i];
        L.rectangle(rm.range as L.LatLngBoundsExpression, {
          renderer: this.vectorRenderer,
          color: '#60a5fa',
          weight: 1.4,
          dashArray: '5 5',
          fillColor: '#60a5fa',
          fillOpacity: 0.07,
          interactive: false,
        }).addTo(this.rumorLayer);
      }
    }

    const clusters = clusterByRadius(
      visibleEntries,
      (e) => e.latLng.lat,
      (e) => e.latLng.lng,
      (e) => e.marker.id,
      STACK_MERGE_RADIUS_PX,
    );

    const stacks: MarkerStack[] = new Array(clusters.length);
    const showcaseId = this.guideShowcaseOverride?.markerId ?? null;
    const forceShowGuideBadge = Boolean(this.guideShowcaseOverride?.forceShowElevationBadge);

    for (let ci = 0; ci < clusters.length; ci++) {
      const cluster = clusters[ci];
      const clItems = cluster.items;
      let items: MarkerRecord[];
      let itemElevations: ReturnType<typeof resolveMarkerElevation>[];
      let repEntry: (typeof clItems)[number];
      let repElevation: ReturnType<typeof resolveMarkerElevation>;

      if (clItems.length === 1) {
        // Zero-allocation fast path for ~90% of stacks (single marker, no sorting needed)
        repEntry = clItems[0];
        items = [repEntry.marker];
        repElevation = repEntry.elev;
        itemElevations = [repElevation];
      } else {
        // Order co-located stacked markers from highest elevation to lowest (reusing cached elev)
        const sortedPairs = clItems
          .map((entry, idx) => ({
            entry,
            idx,
            elev: entry.elev,
          }))
          .sort((a, b) =>
            b.elev.sortRank !== a.elev.sortRank ? b.elev.sortRank - a.elev.sortRank : a.idx - b.idx,
          );
        items = sortedPairs.map((p) => p.entry.marker);
        itemElevations = sortedPairs.map((p) => p.elev);

        let repIdx = 0;
        if (showcaseId) {
          const showIdx = items.findIndex((x) => x.id === showcaseId);
          if (showIdx >= 0) repIdx = showIdx;
        } else if (this.selectedId) {
          const selIdx = items.findIndex((x) => x.id === this.selectedId);
          if (selIdx >= 0) {
            repIdx = selIdx;
          } else {
            const uncolIdx = items.findIndex((x) => !this.collectedSet.has(x.id));
            if (uncolIdx >= 0) repIdx = uncolIdx;
          }
        } else {
          const uncolIdx = items.findIndex((x) => !this.collectedSet.has(x.id));
          if (uncolIdx >= 0) repIdx = uncolIdx;
        }
        repEntry = sortedPairs[repIdx].entry;
        repElevation = itemElevations[repIdx];
      }

      const rep = repEntry.marker;
      const isShowcased = showcaseId !== null && rep.id === showcaseId;
      const isCollected = isShowcased ? false : this.collectedSet.has(rep.id);
      const forceShowElevationBadge = isShowcased && forceShowGuideBadge;
      const isDeferred =
        !isCollected && Object.prototype.hasOwnProperty.call(this.deferredMap, rep.id);
      const deferredReason = isDeferred ? (this.deferredMap[rep.id] ?? '') : '';
      const vis = getVisualSpec(rep.itemId);
      let firstPassword: string | null = null;
      if (items.length === 1) {
        if (rep.passwords.length > 0 && !isCollected) {
          firstPassword = rep.passwords[0];
        }
      } else {
        for (let k = 0; k < items.length; k++) {
          const x = items[k];
          if (x.passwords.length > 0 && !this.collectedSet.has(x.id)) {
            firstPassword = x.passwords[0];
            break;
          }
        }
      }
      const priority =
        rep.itemId === 'chest_safe'
          ? 400
          : rep.itemId === 'chest_gold'
            ? 360
            : items.length > 1
              ? 320
              : vis.countsForRegionProgress
                ? 120
                : 20;

      stacks[ci] = {
        key: cluster.key,
        latLng: repEntry.latLng,
        items,
        rep,
        repElevation,
        itemElevations,
        isCollected,
        isDeferred,
        deferredReason,
        firstPassword,
        priority,
        baseSize: vis.baseSize,
        forceShowElevationBadge,
      };
    }

    this.lastRenderedStacks = stacks;
    this.markerCanvas.setData(stacks, this.selectedId, this.showElevationBadges);
  }

  private getOrBakeRoutePill(
    num: number,
    bgColor: string,
    dpr: number,
  ): { canvas: HTMLCanvasElement; w: number; h: number } {
    const scaleKey = dpr >= 1.5 ? 2 : 1;
    const key = `${num}:${bgColor}:${scaleKey}`;
    const cached = this.routePillCache.get(key);
    if (cached) return cached;
    if (this.routePillCache.size >= 256) {
      const oldest = this.routePillCache.keys().next().value;
      if (oldest !== undefined) this.routePillCache.delete(oldest);
    }
    const label = String(num);
    const w = Math.max(21, label.length * 7 + 10);
    const h = 17;
    const off = document.createElement('canvas');
    off.width = Math.ceil(w * scaleKey);
    off.height = Math.ceil(h * scaleKey);
    const c = off.getContext('2d')!;
    c.scale(scaleKey, scaleKey);
    c.fillStyle = bgColor;
    c.beginPath();
    c.roundRect(0, 0, w, h, 6);
    c.fill();
    c.font = 'bold 11px "Segoe UI Variable", "Segoe UI", system-ui, sans-serif';
    c.textAlign = 'center';
    c.textBaseline = 'middle';
    c.fillStyle = '#101921';
    c.fillText(label, w * 0.5, 9);
    const entry = { canvas: off, w, h };
    this.routePillCache.set(key, entry);
    return entry;
  }

  private scheduleTrackRedraw = (): void => {
    if (this.paused || this.trackRafId !== null) return;
    this.trackRafId = requestAnimationFrame(() => {
      this.trackRafId = null;
      this.renderPlayerTrackNow();
    });
  };

  private segmentMatchesActiveView(kind: string, sceneId: string | null, floorId: string | null): boolean {
    if (this.activeView.kind === 'surface') {
      return kind === 'surface';
    }
    return (
      kind === 'indoor' &&
      sceneId === this.activeView.sceneId &&
      floorId === this.activeView.floorId
    );
  }

  private renderPlayerTrackNow(): void {
    if (this.paused) return;
    const t0 = performance.now();
    const size = this.map.getSize();
    if (size.x <= 0 || size.y <= 0) return;

    const pose = this.playerPose;
    const nav = this.navigationState;
    const poseOnActiveView = Boolean(
      !this.poseUnavailable &&
        pose &&
        pose.matched &&
        pose.latLng &&
        this.segmentMatchesActiveView(pose.targetKind, pose.sceneId, pose.floorId),
    );
    const hasActiveSegments = Boolean(
      !this.poseUnavailable &&
        pose &&
        this.showPlayerTrail &&
        pose.segments.some((s) => this.segmentMatchesActiveView(s.targetKind, s.sceneId, s.floorId)),
    );
    const navTargetOnActiveView = (() => {
      if (!nav || !nav.active) return null;
      if (this.activeView.kind === 'surface') {
        if (nav.effectiveKind === 'surface' && nav.effectiveLatLng) {
          return { latLng: nav.effectiveLatLng, isSewerEntry: nav.stage === 'to_sewer_entry' };
        }
        return null;
      }
      if (
        nav.targetKind === 'indoor' &&
        nav.sceneId === this.activeView.sceneId &&
        nav.floorId === this.activeView.floorId &&
        nav.markerLatLng
      ) {
        return { latLng: nav.markerLatLng, isSewerEntry: false };
      }
      return null;
    })();

    if (!poseOnActiveView && !hasActiveSegments && !navTargetOnActiveView && !this.routeIds.length) {
      if (this.trackCanvasDirty) {
        const dpr = Math.min(window.devicePixelRatio || 1, 2.0);
        this.trackCtx.setTransform(dpr, 0, 0, dpr, 0, 0);
        this.trackCtx.clearRect(0, 0, size.x, size.y);
        this.trackCanvasDirty = false;
      }
      this.lastTrackRenderMs = performance.now() - t0;
      return;
    }

    const dpr = Math.min(window.devicePixelRatio || 1, 2.0);
    const tw = Math.ceil(size.x * dpr);
    const th = Math.ceil(size.y * dpr);
    if (this.trackCanvas.width !== tw || this.trackCanvas.height !== th) {
      this.trackCanvas.width = tw;
      this.trackCanvas.height = th;
      this.trackCanvas.style.width = `${size.x}px`;
      this.trackCanvas.style.height = `${size.y}px`;
    }

    const topLeft = this.map.containerPointToLayerPoint([0, 0]);
    L.DomUtil.setPosition(this.trackCanvas, topLeft);

    const ctx = this.trackCtx;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, size.x, size.y);
    this.trackCanvasDirty = true;

    // Match the marker canvas at fractional zoom without rounding the scale.
    const pOrigin = this.map.latLngToContainerPoint([0, 0]);
    const ox = pOrigin.x;
    const oy = pOrigin.y;
    const sx = L.CRS.Simple.scale(this.map.getZoom());
    const sy = -sx;

    if (this.routeIds.length) {
      const isSurfaceView = this.activeView.kind === 'surface';
      const viewKey =
        this.activeView.kind === 'surface'
          ? 'surface'
          : `indoor:${this.activeView.sceneId}:${this.activeView.floorId}`;
      if (this.cachedRouteViewKey !== viewKey) {
        this.cachedRouteViewKey = viewKey;
        const staticStops: Array<{ lat: number; lng: number; num: number; entry?: boolean }> = [];
        let hasPoseDependentFirst = false;
        let lastSurfacePos: [number, number] | null = null;
        for (const [id, num] of this.routeNumbers) {
          const marker = this.routeById.get(id);
          if (!marker) continue;
          const indoor = marker.indoor;
          if (indoor && isSurfaceView) {
            const previous = num >= 2 ? this.routeById.get(this.routeIds[num - 2]) : undefined;
            if (previous?.indoor && previous.indoor.s === indoor.s) {
              continue;
            }
            const from =
              lastSurfacePos ??
              (previous
                ? previous.indoor
                  ? (this.indoorEntriesByScene.get(previous.indoor.s)?.[0]?.pos ?? null)
                  : previous.pos
                : null);
            if (!from && num === 1) {
              hasPoseDependentFirst = true;
              const firstEntries = this.indoorEntriesByScene.get(indoor.s);
              if (firstEntries && firstEntries.length > 0) {
                lastSurfacePos = firstEntries[0].pos;
              }
              continue;
            }
            const entries = this.indoorEntriesByScene.get(indoor.s);
            if (entries && entries.length > 0) {
              let bestPos = entries[0].pos;
              if (from) {
                let bestDistSq =
                  (from[0] - bestPos[0]) * (from[0] - bestPos[0]) +
                  (from[1] - bestPos[1]) * (from[1] - bestPos[1]);
                for (let ei = 1; ei < entries.length; ei++) {
                  const ep = entries[ei].pos;
                  const dLat = from[0] - ep[0];
                  const dLng = from[1] - ep[1];
                  const dSq = dLat * dLat + dLng * dLng;
                  if (dSq < bestDistSq) {
                    bestDistSq = dSq;
                    bestPos = ep;
                  }
                }
              }
              staticStops.push({ lat: bestPos[0], lng: bestPos[1], num, entry: true });
              lastSurfacePos = bestPos;
            }
            continue;
          }
          if (!indoor && isSurfaceView) {
            lastSurfacePos = marker.pos;
          }
          if (!this.segmentMatchesActiveView(indoor ? 'indoor' : 'surface', indoor?.s ?? null, indoor?.f ?? null)) continue;
          const ll = this.markerLatLngById.get(id);
          if (ll) staticStops.push({ lat: ll.lat, lng: ll.lng, num });
        }
        this.cachedRouteStaticStops = staticStops;
        this.cachedRouteHasPoseDependentFirst = hasPoseDependentFirst;
      }

      const buf = this.routeStopBuf;
      buf.length = 0;
      if (poseOnActiveView && pose?.latLng) {
        buf.push(ox + pose.latLng[1] * sx, oy + pose.latLng[0] * sy, 0, 0);
      }
      if (this.cachedRouteHasPoseDependentFirst) {
        const firstMarker = this.routeById.get(this.routeIds[0]);
        const entries = firstMarker?.indoor
          ? this.indoorEntriesByScene.get(firstMarker.indoor.s)
          : undefined;
        if (entries && entries.length > 0) {
          const from = poseOnActiveView && pose?.latLng ? pose.latLng : null;
          let bestPos = entries[0].pos;
          if (from) {
            let bestDistSq =
              (from[0] - bestPos[0]) * (from[0] - bestPos[0]) +
              (from[1] - bestPos[1]) * (from[1] - bestPos[1]);
            for (let ei = 1; ei < entries.length; ei++) {
              const ep = entries[ei].pos;
              const dLat = from[0] - ep[0];
              const dLng = from[1] - ep[1];
              const dSq = dLat * dLat + dLng * dLng;
              if (dSq < bestDistSq) {
                bestDistSq = dSq;
                bestPos = ep;
              }
            }
          }
          buf.push(ox + bestPos[1] * sx, oy + bestPos[0] * sy, 1, 1);
        }
      }
      for (let i = 0; i < this.cachedRouteStaticStops.length; i++) {
        const s = this.cachedRouteStaticStops[i];
        buf.push(ox + s.lng * sx, oy + s.lat * sy, s.num, s.entry ? 1 : 0);
      }

      ctx.save();
      ctx.lineJoin = 'round';
      const color = this.routePreview ? '#fcd34d' : '#5eead4';
      const pad = 64;
      const viewW = size.x;
      const viewH = size.y;
      const arrowBuf = this.routeArrowBuf;
      arrowBuf.length = 0;

      ctx.beginPath();
      for (let i = 4; i < buf.length; i += 4) {
        const aEntry = buf[i - 1];
        const aNum = buf[i - 2];
        const bNum = buf[i + 2];
        if (aEntry || aNum + 1 !== bNum) continue;
        const ax = buf[i - 4];
        const ay = buf[i - 3];
        const bx = buf[i];
        const by = buf[i + 1];
        if (
          (ax < -pad && bx < -pad) ||
          (ax > viewW + pad && bx > viewW + pad) ||
          (ay < -pad && by < -pad) ||
          (ay > viewH + pad && by > viewH + pad)
        ) {
          continue;
        }
        ctx.moveTo(ax, ay);
        ctx.lineTo(bx, by);
        const dxRaw = bx - ax;
        const dyRaw = by - ay;
        const lenSq = dxRaw * dxRaw + dyRaw * dyRaw;
        if (lenSq < 2916) continue;
        const mx = (ax + bx) * 0.5;
        const my = (ay + by) * 0.5;
        if (mx < -16 || mx > viewW + 16 || my < -16 || my > viewH + 16) continue;
        const invLen = 1 / Math.sqrt(lenSq);
        arrowBuf.push(mx, my, dxRaw * invLen, dyRaw * invLen);
      }
      ctx.lineWidth = 5;
      ctx.strokeStyle = '#0c1321bb';
      ctx.stroke();
      ctx.lineWidth = 2.2;
      ctx.strokeStyle = color;
      ctx.stroke();

      if (arrowBuf.length > 0) {
        ctx.fillStyle = color;
        ctx.beginPath();
        for (let i = 0; i < arrowBuf.length; i += 4) {
          const mx = arrowBuf[i];
          const my = arrowBuf[i + 1];
          const dx = arrowBuf[i + 2];
          const dy = arrowBuf[i + 3];
          ctx.moveTo(mx + 6 * dx, my + 6 * dy);
          ctx.lineTo(mx - 4 * dx + 4 * dy, my - 4 * dy - 4 * dx);
          ctx.lineTo(mx - 4 * dx - 4 * dy, my - 4 * dy + 4 * dx);
          ctx.closePath();
        }
        ctx.fill();
      }

      const occupied = this.routeOccupiedSet;
      occupied.clear();
      for (let i = 0; i < buf.length; i += 4) {
        const x = buf[i];
        const y = buf[i + 1];
        const num = buf[i + 2];
        if (!num || x < -30 || x > viewW + 30 || y < 0 || y > viewH + 50) continue;
        const gx = Math.floor(x / 48) + 2048;
        const gy = Math.floor(y / 35) + 2048;
        const key = (gx << 14) | (gy & 0x3fff);
        if (occupied.has(key) || (num > 5 && sx < 0.65 && num % 10 !== 0)) continue;
        occupied.add(key);
        const pillColor = num === 1 ? '#fff' : color;
        const pill = this.getOrBakeRoutePill(num, pillColor, dpr);
        ctx.drawImage(pill.canvas, x - pill.w / 2, y - 42, pill.w, pill.h);
      }
      ctx.restore();
    }

    // 0. Active tracking dashed guide line & target halo ring
    if (navTargetOnActiveView && !this.routePreview) {
      const tx = ox + navTargetOnActiveView.latLng[1] * sx;
      const ty = oy + navTargetOnActiveView.latLng[0] * sy;
      const accentColor = navTargetOnActiveView.isSewerEntry ? '#2dd4bf' : '#60a5fa';

      if (poseOnActiveView && pose?.latLng) {
        const px = ox + pose.latLng[1] * sx;
        const py = oy + pose.latLng[0] * sy;
        ctx.save();
        ctx.strokeStyle = 'rgba(10, 14, 22, 0.72)';
        ctx.lineWidth = 4.6;
        ctx.setLineDash([8, 6]);
        ctx.lineCap = 'round';
        ctx.beginPath();
        ctx.moveTo(px, py);
        ctx.lineTo(tx, ty);
        ctx.stroke();

        ctx.strokeStyle = accentColor;
        ctx.lineWidth = 2.4;
        ctx.beginPath();
        ctx.moveTo(px, py);
        ctx.lineTo(tx, ty);
        ctx.stroke();
        ctx.restore();
      }

      if (tx >= -48 && tx <= size.x + 48 && ty >= -48 && ty <= size.y + 48) {
        ctx.save();
        ctx.beginPath();
        ctx.arc(tx, ty, 24, 0, Math.PI * 2);
        ctx.strokeStyle = accentColor;
        ctx.lineWidth = 2.2;
        ctx.setLineDash([5, 4]);
        ctx.stroke();

        ctx.beginPath();
        ctx.arc(tx, ty, 30, 0, Math.PI * 2);
        ctx.strokeStyle = navTargetOnActiveView.isSewerEntry
          ? 'rgba(45, 212, 191, 0.32)'
          : 'rgba(96, 165, 250, 0.34)';
        ctx.lineWidth = 1.6;
        ctx.setLineDash([]);
        ctx.stroke();
        ctx.restore();
      }
    }

    if (!pose) {
      this.lastTrackRenderMs = performance.now() - t0;
      return;
    }

    const nowMs = Math.max(Date.now(), pose.updatedAtMs);
    const windowMs = this.trailWindowMinutes * 60_000;
    const cutoff = nowMs - windowMs;

    // 1. Draw segmented smooth player trail using screen-space decimation + 16-bucket batched strokes
    //    (cuts up to 7,200 ctx.stroke() calls down to <= 16 strokes per frame = 50-100x faster!)
    if (this.showPlayerTrail && pose.segments.length > 0) {
      ctx.save();
      ctx.lineCap = 'round';
      ctx.lineJoin = 'round';

      let lastActiveSegIdx = -1;
      for (let si = 0; si < pose.segments.length; si++) {
        const seg = pose.segments[si];
        if (this.segmentMatchesActiveView(seg.targetKind, seg.sceneId, seg.floorId)) {
          lastActiveSegIdx = si;
        }
      }

      const cullMargin = 90;
      const maxXBound = size.x + cullMargin;
      const maxYBound = size.y + cullMargin;
      const isSegVisible = (ax: number, ay: number, bx: number, by: number): boolean =>
        (ax >= -cullMargin || bx >= -cullMargin) &&
        (ax <= maxXBound || bx <= maxXBound) &&
        (ay >= -cullMargin || by >= -cullMargin) &&
        (ay <= maxYBound || by <= maxYBound);

      // Build each visible curve once. Reuse the same paths for the outline and the age bands.
      const BUCKETS = 16;
      const paths = new Array<Path2D | undefined>(BUCKETS);
      const flatX = this.trackSegX;
      const flatY = this.trackSegY;
      const invWindowMs = 1 / windowMs;

      for (let si = 0; si < pose.segments.length; si++) {
        const seg = pose.segments[si];
        if (!this.segmentMatchesActiveView(seg.targetKind, seg.sceneId, seg.floorId)) {
          continue;
        }
        const rawPts = seg.points;
        // Binary search first timestamp >= cutoff
        let lo = 0;
        let hi = rawPts.length;
        while (lo < hi) {
          const mid = (lo + hi) >>> 1;
          if (rawPts[mid].timestampMs < cutoff) lo = mid + 1;
          else hi = mid;
        }
        if (lo >= rawPts.length) continue;

        flatX.length = 0;
        flatY.length = 0;
        let minX = Infinity;
        let maxX = -Infinity;
        let minY = Infinity;
        let maxY = -Infinity;
        const lastRawIdx = rawPts.length - 1;

        for (let k = lo; k <= lastRawIdx; k++) {
          const rp = rawPts[k];
          const px = ox + rp.lng * sx;
          const py = oy + rp.lat * sy;
          const curLen = flatX.length;
          if (curLen > 0 && k < lastRawIdx) {
            const dx = px - flatX[curLen - 1];
            const dy = py - flatY[curLen - 1];
            if (dx * dx + dy * dy < 3.24) continue; // < 1.8px screen distance
          }
          if (px < minX) minX = px;
          if (px > maxX) maxX = px;
          if (py < minY) minY = py;
          if (py > maxY) maxY = py;
          flatX.push(px);
          flatY.push(py);
        }

        // Seamlessly bridge active segment tail to live player position
        if (si === lastActiveSegIdx && poseOnActiveView && pose.latLng && flatX.length > 0) {
          const tailRaw = rawPts[lastRawIdx];
          const gap = Math.hypot(pose.latLng[0] - tailRaw.lat, pose.latLng[1] - tailRaw.lng);
          if (gap > 0.15 && gap <= 14.0) {
            const px = ox + pose.latLng[1] * sx;
            const py = oy + pose.latLng[0] * sy;
            if (px < minX) minX = px;
            if (px > maxX) maxX = px;
            if (py < minY) minY = py;
            if (py > maxY) maxY = py;
            flatX.push(px);
            flatY.push(py);
          }
        }

        const n = flatX.length;
        if (n < 2 || maxX < -cullMargin || minX > maxXBound || maxY < -cullMargin || minY > maxYBound) {
          continue;
        }

        // Linear age interpolation across decimated points (avoids allocating per-point age objects)
        const tStart = Math.max(0, Math.min(1, (rawPts[lo].timestampMs - cutoff) * invWindowMs));
        const tEnd = Math.max(0, Math.min(1, (rawPts[lastRawIdx].timestampMs - cutoff) * invWindowMs));
        const tSpan = tEnd - tStart;
        const invNm1 = 1 / (n - 1);

        let previousBand = -1;
        for (let i = 1; i < n; i++) {
          const g1 = i - 1;
          const g2 = i;
          const p1x = flatX[g1];
          const p1y = flatY[g1];
          const p2x = flatX[g2];
          const p2y = flatY[g2];
          if (!isSegVisible(p1x, p1y, p2x, p2y)) {
            previousBand = -1;
            continue;
          }
          const g0 = Math.max(0, g1 - 1);
          const g3 = Math.min(g2 + 1, n - 1);
          const ageFrac = tStart + tSpan * (i * invNm1);
          const band = Math.min(BUCKETS - 1, Math.max(0, Math.floor(ageFrac * BUCKETS)));
          const path = (paths[band] ??= new Path2D());
          if (previousBand !== band) path.moveTo(p1x, p1y);
          appendCentripetalCatmullRomCoords(
            path, flatX[g0], flatY[g0], p1x, p1y, p2x, p2y, flatX[g3], flatY[g3],
          );
          previousBand = band;
        }
      }

      const outline = new Path2D();
      for (const path of paths) {
        if (path) outline.addPath(path);
      }
      ctx.strokeStyle = 'rgba(10, 14, 22, 0.72)';
      ctx.lineWidth = 5.6;
      ctx.stroke(outline);

      for (let b = 0; b < BUCKETS; b++) {
        const path = paths[b];
        if (!path) continue;
        const t = (b + 0.5) / BUCKETS;
        const alpha = 0.28 + t * 0.68;
        const r = Math.round(96 - t * 51);
        const g = Math.round(165 + t * 47);
        const bl = Math.round(250 - t * 59);
        ctx.strokeStyle = `rgba(${r}, ${g}, ${bl}, ${alpha.toFixed(2)})`;
        ctx.lineWidth = 2.4 + t * 1.1;
        ctx.stroke(path);
      }
      ctx.restore();
    }

    // 2. Draw live player compass cursor & directional FOV cone
    if (
      !this.poseUnavailable &&
      pose.matched &&
      pose.latLng &&
      this.segmentMatchesActiveView(pose.targetKind, pose.sceneId, pose.floorId)
    ) {
      const px = ox + pose.latLng[1] * sx;
      const py = oy + pose.latLng[0] * sy;
      if (px >= -60 && px <= size.x + 60 && py >= -60 && py <= size.y + 60) {
        ctx.save();
        ctx.translate(px, py);

        // Directional camera viewing cone
        const rad = ((pose.headingDeg - 90) * Math.PI) / 180;
        ctx.save();
        ctx.rotate(rad);
        const coneGrad = ctx.createRadialGradient(0, 0, 4, 0, 0, 44);
        coneGrad.addColorStop(0, 'rgba(45, 212, 191, 0.38)');
        coneGrad.addColorStop(1, 'rgba(45, 212, 191, 0)');
        ctx.beginPath();
        ctx.moveTo(0, 0);
        ctx.arc(0, 0, 44, -0.48, 0.48);
        ctx.closePath();
        ctx.fillStyle = coneGrad;
        ctx.fill();
        ctx.restore();

        // Outer crisp locator ring
        ctx.beginPath();
        ctx.arc(0, 0, 14.5, 0, Math.PI * 2);
        ctx.fillStyle = 'rgba(45, 212, 191, 0.14)';
        ctx.fill();
        ctx.lineWidth = 1.5;
        ctx.strokeStyle = 'rgba(45, 212, 191, 0.86)';
        ctx.stroke();

        // Oriented clean flat navigation arrow
        ctx.save();
        ctx.rotate((pose.headingDeg * Math.PI) / 180);
        ctx.beginPath();
        ctx.moveTo(0, -11);
        ctx.lineTo(7.5, 8);
        ctx.lineTo(0, 4.2);
        ctx.lineTo(-7.5, 8);
        ctx.closePath();
        ctx.fillStyle = '#f8fafc';
        ctx.fill();
        ctx.lineWidth = 1.8;
        ctx.strokeStyle = '#0f172a';
        ctx.stroke();
        ctx.restore();

        ctx.restore();
      }
    }

    this.lastTrackRenderMs = performance.now() - t0;
  }

  public flyToDistrict(regionName: string): void {
    if (!this.pack) return;
    this.cancelPendingFitWhole();
    this.clearSyncViewportLock();
    this.unlockFollowByUser();
    const scene = this.pack.indoor.scenes.find((s) => s.name === regionName);
    if (scene && scene.floors.length > 0) {
      this.setView({ kind: 'indoor', sceneId: scene.id, floorId: scene.floors[0].id }, true, true);
      return;
    }

    if (this.activeView.kind !== 'surface') {
      this.setView({ kind: 'surface' }, false, true);
    }
    const reg = this.pack.regions.find((r) => r.name === regionName);
    if (reg && reg.points.length >= 3) {
      this.map.fitBounds(L.latLngBounds(reg.points), {
        padding: [40, 40],
        animate: true,
        duration: 0.38,
        easeLinearity: 0.22,
      });
    }
  }

  public flyToMarker(marker: MarkerRecord): void {
    if (!this.pack) return;
    this.cancelPendingFitWhole();
    this.clearSyncViewportLock();
    this.unlockFollowByUser();

    let siblings: MarkerRecord[] = [marker];

    if (marker.indoor) {
      if (
        this.activeView.kind !== 'indoor' ||
        this.activeView.sceneId !== marker.indoor.s ||
        this.activeView.floorId !== marker.indoor.f
      ) {
        this.setView(
          { kind: 'indoor', sceneId: marker.indoor.s, floorId: marker.indoor.f },
          false,
          true,
        );
      }
      const fl = this.findFloor(marker.indoor.s, marker.indoor.f);
      if (fl) {
        this.map.setView([fl.h - marker.indoor.y, marker.indoor.x], 0.5, {
          animate: true,
          duration: 0.34,
          easeLinearity: 0.22,
        });
      }
    } else {
      if (this.activeView.kind !== 'surface') {
        this.setView({ kind: 'surface' }, false, true);
      }
      this.map.setView(marker.pos, 0.45, {
        animate: true,
        duration: 0.34,
        easeLinearity: 0.22,
      });
    }

    this.selectedId = marker.id;
    this.renderMarkers();

    const matchedStack = this.lastRenderedStacks.find((st) =>
      st.items.some((x) => x.id === marker.id),
    );
    if (matchedStack) {
      siblings = matchedStack.items;
    } else {
      const rawSiblings = marker.indoor
        ? this.pack.markers.filter(
            (m) =>
              m.indoor &&
              m.indoor.s === marker.indoor?.s &&
              m.indoor.f === marker.indoor?.f &&
              Math.hypot(m.indoor.x - marker.indoor.x, m.indoor.y - marker.indoor.y) <=
                STACK_MERGE_RADIUS_PX,
          )
        : this.pack.markers.filter(
            (m) =>
              !m.indoor &&
              Math.hypot(m.pos[0] - marker.pos[0], m.pos[1] - marker.pos[1]) <=
                STACK_MERGE_RADIUS_PX,
          );
      siblings = (rawSiblings.length > 0 ? rawSiblings : [marker])
        .map((item, idx) => ({
          item,
          idx,
          rank: resolveMarkerElevation(item, this.elevationOverrides).sortRank,
        }))
        .sort((a, b) => (b.rank !== a.rank ? b.rank - a.rank : a.idx - b.idx))
        .map((x) => x.item);
    }

    this.callbacks.onSelectMarker(marker, siblings);
  }

  public applyViewportSync(res: ViewportMatchResult): void {
    if (!this.pack || !res.matched || !res.leafletBounds) return;

    // Validate sync bounds strictly BEFORE switching views or mutating viewport state
    // so degenerate 0x0 or off-map bounds can never lock the map into void or trigger OOM zoom.
    const [[latA, lngA], [latB, lngB]] = res.leafletBounds;
    if (
      !Number.isFinite(latA) ||
      !Number.isFinite(lngA) ||
      !Number.isFinite(latB) ||
      !Number.isFinite(lngB)
    ) {
      return;
    }
    const south = Math.min(latA, latB);
    const north = Math.max(latA, latB);
    const west = Math.min(lngA, lngB);
    const east = Math.max(lngA, lngB);
    if (north - south < 100 || east - west < 140) {
      return;
    }

    let targetW = this.pack.mapWidth;
    let targetH = this.pack.mapHeight;
    if (res.targetKind === 'indoor' && res.sceneId && res.floorId) {
      const floor = this.findFloor(res.sceneId, res.floorId);
      if (!floor) return;
      targetW = floor.w;
      targetH = floor.h;
    }
    // Check intersection with active map image (allows unclamped 16:9 narrow sewer bounds like Check 29)
    const ovLat = Math.max(0, Math.min(north, targetH) - Math.max(south, 0));
    const ovLng = Math.max(0, Math.min(east, targetW) - Math.max(west, 0));
    if (ovLat < 140 || ovLng < 140) {
      return;
    }

    this.cancelPendingFitWhole();
    this.unlockFollowByUser();

    if (res.targetKind === 'indoor' && res.sceneId && res.floorId) {
      if (
        this.activeView.kind !== 'indoor' ||
        this.activeView.sceneId !== res.sceneId ||
        this.activeView.floorId !== res.floorId
      ) {
        this.setView({ kind: 'indoor', sceneId: res.sceneId, floorId: res.floorId }, false);
      }
    } else if (this.activeView.kind !== 'surface') {
      this.setView({ kind: 'surface' }, false);
    }

    const syncBounds = L.latLngBounds(res.leafletBounds);
    this.activeSyncedBounds = syncBounds;

    this.map.stop();
    this.map.invalidateSize({ animate: false });
    this.fitToActiveSyncedBounds();
    this.updateSyncMaskOverlay();

    if (this.activeView.kind === 'surface') {
      this.renderSewerEntries();
    }
    this.renderMarkers();
    this.scheduleTrackRedraw();

    this.syncFlashLayer.clearLayers();
    L.rectangle(syncBounds, {
      pane: 'syncMaskPane',
      color: '#60a5fa',
      weight: 2,
      fillColor: '#3b82f6',
      fillOpacity: 0.08,
      className: 'sp-sync-rect',
      interactive: false,
    }).addTo(this.syncFlashLayer);

    if (this.syncFlashTimer !== null) {
      window.clearTimeout(this.syncFlashTimer);
    }
    this.syncFlashTimer = window.setTimeout(() => {
      this.syncFlashLayer.clearLayers();
      this.syncFlashTimer = null;
    }, 1500);
  }

  public ensureGuideMarkerSpotlight(opts: {
    stepId: string;
    preferElevationBadge?: boolean;
    avoidLeftPx?: number;
    excludeMarkerIds?: ReadonlySet<string>;
  }): PickedMarkerSpotlight | null {
    if (!this.pack) return null;
    const preferElev = Boolean(opts.preferElevationBadge);

    // Same-step re-measure (e.g. window resize): keep tracking the exact marker already showcased
    if (this.guideShowcaseOverride?.stepId === opts.stepId) {
      const existing = this.markerCanvas.getMarkerSpotlightById(
        this.guideShowcaseOverride.markerId,
        { avoidLeftPx: opts.avoidLeftPx },
      );
      if (existing) return existing;
    }

    // Switching from another marker step: remove prior temporary showcase before scanning natural markers
    if (this.guideShowcaseOverride && this.guideShowcaseOverride.stepId !== opts.stepId) {
      this.guideShowcaseOverride = null;
      this.renderMarkers();
      this.markerCanvas.renderNow();
    }

    // Tier 1: Prefer an already-visible marker in the current unobstructed viewport (zero disruption)
    const natural = this.markerCanvas.pickVisibleMarkerSpotlight({
      preferElevationBadge: preferElev,
      requireElevationBadge: preferElev,
      avoidLeftPx: opts.avoidLeftPx,
      excludeMarkerIds: opts.excludeMarkerIds,
    });
    if (natural) {
      return natural;
    }

    // Collect all markers belonging to the active layer (ignoring collected / filter / search hides)
    const currentFloor =
      this.activeView.kind === 'indoor'
        ? this.findFloor(this.activeView.sceneId, this.activeView.floorId)
        : undefined;
    const layerCandidates: Array<{
      marker: MarkerRecord;
      latLng: L.LatLng;
      hasElev: boolean;
      elevLevel: ElevationLevel;
      pt: L.Point;
    }> = [];

    for (const m of this.pack.markers) {
      let latLng: L.LatLng;
      if (this.activeView.kind === 'surface') {
        if (m.indoor) continue;
        latLng = L.latLng(m.pos[0], m.pos[1]);
      } else {
        if (
          !m.indoor ||
          m.indoor.s !== this.activeView.sceneId ||
          m.indoor.f !== this.activeView.floorId ||
          !currentFloor
        ) {
          continue;
        }
        latLng = L.latLng(currentFloor.h - m.indoor.y, m.indoor.x);
      }
      const elev = resolveMarkerElevation(m, this.elevationOverrides);
      layerCandidates.push({
        marker: m,
        latLng,
        hasElev: elev.level !== 'ground',
        elevLevel: elev.level,
        pt: this.map.latLngToContainerPoint(latLng),
      });
    }
    if (layerCandidates.length === 0) return null;

    const containerRect = this.map.getContainer().getBoundingClientRect();
    const cw = containerRect.width;
    const ch = containerRect.height;
    const minX = Math.min(cw * 0.45, Math.max(40, (opts.avoidLeftPx ?? 0) + 34));
    const maxX = cw - 40;
    const minY = 52;
    const maxY = ch - 52;
    const idealX = minX + Math.max(1, maxX - minX) * 0.48;
    const idealY = minY + Math.max(1, maxY - minY) * 0.46;
    const maxCenterDist = Math.max(1, Math.hypot((maxX - minX) * 0.5, (maxY - minY) * 0.5));

    const scoreCandidate = (
      c: (typeof layerCandidates)[number],
      inViewport: boolean,
    ): number => {
      let score = 0;
      if (preferElev) {
        score += c.hasElev ? 120 : -80;
        if (c.elevLevel === 'high' || c.elevLevel === 'air' || c.elevLevel === 'indoor') {
          score += 18;
        }
      }
      if (c.marker.itemId === 'chest_gold' || c.marker.itemId === 'chest_safe' || c.marker.itemId === 'chest_sky') {
        score += 16;
      }
      if (!this.collectedSet.has(c.marker.id)) {
        score += 12;
      }
      if (opts.excludeMarkerIds?.has(c.marker.id)) {
        score -= 60;
      }
      const dist = Math.hypot(c.pt.x - idealX, c.pt.y - idealY);
      score -= inViewport ? (dist / maxCenterDist) * 24 : dist * 0.02;
      return score;
    };

    // Tier 2: Marker exists inside the current viewport (just hidden by 100% collected / filters / badges-off)
    const inViewAll = layerCandidates.filter(
      (c) => c.pt.x >= minX && c.pt.x <= maxX && c.pt.y >= minY && c.pt.y <= maxY,
    );
    const inViewQualified = preferElev ? inViewAll.filter((c) => c.hasElev) : inViewAll;

    if (inViewQualified.length > 0) {
      let best = inViewQualified[0];
      let bestScore = scoreCandidate(best, true);
      for (let i = 1; i < inViewQualified.length; i++) {
        const sc = scoreCandidate(inViewQualified[i], true);
        if (sc > bestScore) {
          bestScore = sc;
          best = inViewQualified[i];
        }
      }
      this.guideShowcaseOverride = {
        stepId: opts.stepId,
        markerId: best.marker.id,
        forceShowElevationBadge: preferElev,
      };
      this.renderMarkers();
      this.markerCanvas.renderNow();
      return this.markerCanvas.getMarkerSpotlightById(best.marker.id, {
        avoidLeftPx: opts.avoidLeftPx,
      });
    }

    // Tier 3: Viewport panned to empty area (or underground floor has no in-view badged marker) —
    // temporarily center on the nearest real marker and restore exact user viewport when leaving!
    const pool = preferElev
      ? layerCandidates.filter((c) => c.hasElev)
      : layerCandidates;
    const effectivePool = pool.length > 0 ? pool : layerCandidates;
    let best = effectivePool[0];
    let bestScore = scoreCandidate(best, false);
    for (let i = 1; i < effectivePool.length; i++) {
      const sc = scoreCandidate(effectivePool[i], false);
      if (sc > bestScore) {
        bestScore = sc;
        best = effectivePool[i];
      }
    }

    if (!this.guideViewportRestore) {
      this.guideViewportRestore = {
        center: this.map.getCenter(),
        zoom: this.map.getZoom(),
        followLocked: this.followLocked,
      };
    }
    this.followLocked = false;

    this.guideShowcaseOverride = {
      stepId: opts.stepId,
      markerId: best.marker.id,
      forceShowElevationBadge: preferElev,
    };

    const targetZoom = Math.max(this.map.getZoom(), -0.8);
    const projMarker = this.map.project(best.latLng, targetZoom);
    const shiftedCenter = this.map.unproject(
      L.point(projMarker.x - (opts.avoidLeftPx ?? 0) * 0.5, projMarker.y),
      targetZoom,
    );
    this.map.setView(shiftedCenter, targetZoom, { animate: false });
    this.renderMarkers();
    this.markerCanvas.renderNow();

    return this.markerCanvas.getMarkerSpotlightById(best.marker.id, {
      avoidLeftPx: opts.avoidLeftPx,
      allowEdge: true,
    });
  }

  public clearGuideMarkerShowcase(): void {
    if (!this.guideShowcaseOverride && !this.guideViewportRestore) return;
    this.guideShowcaseOverride = null;
    if (this.guideViewportRestore) {
      const restore = this.guideViewportRestore;
      this.guideViewportRestore = null;
      this.map.setView(restore.center, restore.zoom, { animate: false });
      this.followLocked = restore.followLocked;
    }
    this.renderMarkers();
    this.markerCanvas.renderNow();
  }

  public pickVisibleMarkerSpotlight(opts: {
    preferElevationBadge?: boolean;
    avoidLeftPx?: number;
    excludeMarkerIds?: ReadonlySet<string>;
  } = {}): PickedMarkerSpotlight | null {
    return this.markerCanvas.pickVisibleMarkerSpotlight(opts);
  }
}

/**
 * Appends a single Centripetal Catmull-Rom spline segment (alpha = 0.5) from `p1` to `p2`
 * converted to an exact cubic Bezier curve, with tangent-length clamping to prevent cusps
 * or overshoot on tight in-game circular loops and sharp U-turns.
 */
function appendCentripetalCatmullRomCoords(
  ctx: Path2D,
  p0x: number,
  p0y: number,
  p1x: number,
  p1y: number,
  p2x: number,
  p2y: number,
  p3x: number,
  p3y: number,
): void {
  const dx12 = p2x - p1x;
  const dy12 = p2y - p1y;
  const d12 = Math.sqrt(dx12 * dx12 + dy12 * dy12);
  if (d12 < 0.05) {
    ctx.lineTo(p2x, p2y);
    return;
  }
  const dx01 = p1x - p0x;
  const dy01 = p1y - p0y;
  const d01 = Math.sqrt(dx01 * dx01 + dy01 * dy01);
  const dx23 = p3x - p2x;
  const dy23 = p3y - p2y;
  const d23 = Math.sqrt(dx23 * dx23 + dy23 * dy23);

  const t1 = Math.max(Math.sqrt(d01), 1e-3);
  const t2 = Math.max(Math.sqrt(d12), 1e-3);
  const t3 = Math.max(Math.sqrt(d23), 1e-3);

  let m1x: number;
  let m1y: number;
  if (d01 < 1e-3) {
    m1x = dx12;
    m1y = dy12;
  } else {
    const invT1 = 1 / t1;
    const invT2 = 1 / t2;
    const invT12 = 1 / (t1 + t2);
    m1x = t2 * (dx01 * invT1 - (p2x - p0x) * invT12 + dx12 * invT2);
    m1y = t2 * (dy01 * invT1 - (p2y - p0y) * invT12 + dy12 * invT2);
  }

  let m2x: number;
  let m2y: number;
  if (d23 < 1e-3) {
    m2x = dx12;
    m2y = dy12;
  } else {
    const invT2 = 1 / t2;
    const invT3 = 1 / t3;
    const invT23 = 1 / (t2 + t3);
    m2x = t2 * (dx12 * invT2 - (p3x - p1x) * invT23 + dx23 * invT3);
    m2y = t2 * (dy12 * invT2 - (p3y - p1y) * invT23 + dy23 * invT3);
  }

  let c1dx = m1x * (1 / 3);
  let c1dy = m1y * (1 / 3);
  const maxCtrl = d12 * 0.65;
  const len1Sq = c1dx * c1dx + c1dy * c1dy;
  if (len1Sq > maxCtrl * maxCtrl) {
    const s = maxCtrl / Math.sqrt(len1Sq);
    c1dx *= s;
    c1dy *= s;
  }

  let c2dx = m2x * (1 / 3);
  let c2dy = m2y * (1 / 3);
  const len2Sq = c2dx * c2dx + c2dy * c2dy;
  if (len2Sq > maxCtrl * maxCtrl) {
    const s = maxCtrl / Math.sqrt(len2Sq);
    c2dx *= s;
    c2dy *= s;
  }

  ctx.bezierCurveTo(p1x + c1dx, p1y + c1dy, p2x - c2dx, p2y - c2dy, p2x, p2y);
}

function boundsContainsWithEps(bounds: L.LatLngBounds, latLng: L.LatLng, eps = 2): boolean {
  const sw = bounds.getSouthWest();
  const ne = bounds.getNorthEast();
  return (
    latLng.lat >= sw.lat - eps &&
    latLng.lat <= ne.lat + eps &&
    latLng.lng >= sw.lng - eps &&
    latLng.lng <= ne.lng + eps
  );
}

function escapeHtml(text: string): string {
  return text
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');
}
