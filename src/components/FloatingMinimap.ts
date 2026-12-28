import '../styles-radar.css';

import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { getElevationShortLabel } from '../elevationLabels';
import {
  getResolvedLocale,
  loadLocalePreference,
  localizeCompactMarkerName,
  localizeFloor,
  localizeSewerShortName,
  t,
} from '../i18n';
import { getVisualSpec, ITEM_VISUALS, packAssetUrl, setPackAssetRevision } from '../markerVisuals';
import { invokeWithRetry } from '../ipcRetry';
import { mergePlayerTrail } from '../playerTrail';
import type {
  AccentPreset,
  NavigationStatePayload,
  PlayerPosePayload,
  RadarBootstrapPayload,
  RadarFloorInfo,
  RadarGeometry,
  RadarMarkerBrief,
  RadarMarkersDeltaPayload,
  RadarRoutePayload,
  RadarRouteStop,
  RadarSceneEntry,
  ThemeChangedPayload,
  ThemeMode,
  TrackingAvailabilityPayload,
} from '../types';

type ResizeAxis = 'left' | 'right' | 'top' | 'bottom' | 'corner';

interface RadarDataUpdatePayload {
  rotateWithHeading: boolean;
  zoom: number;
  opacity: number;
  showPlayerTrail: boolean;
  trailWindowMinutes: number;
  showElevationBadges: boolean;
  mapWidth: number;
  mapHeight: number;
  packRevision: string;
  floors: RadarFloorInfo[];
  sewerEntries: RadarSceneEntry[];
  markers: RadarMarkerBrief[];
}

interface RadarDisplaySettingsPayload {
  rotateWithHeading: boolean;
  zoom: number;
  opacity: number;
  showPlayerTrail: boolean;
  trailWindowMinutes: number;
  showElevationBadges: boolean;
}

interface ScreenMarkerHit {
  marker: RadarMarkerBrief;
  x: number;
  y: number;
  radius: number;
}

const RADAR_MIN_SIZE = 160;
const RADAR_MAX_SIZE = 420;
const RADAR_MIN_ZOOM = 0.6;
const RADAR_MAX_ZOOM = 2.2;
const MAX_DPR = 2.0;

/**
 * Lightweight standalone Floating Minimap window (pure 2D Canvas, zero Leaflet).
 * Renders local map crop, rotating compass dial (real-time True North needle), uncollected markers
 * with elevation & Clock deferred corner badges, fading player trail, and active tracking line.
 */
export class FloatingMinimap {
  private host: HTMLElement;
  private cardEl!: HTMLElement;
  private canvas!: HTMLCanvasElement;
  private ctx!: CanvasRenderingContext2D;
  private northEl!: HTMLElement;
  private playerEl!: HTMLCanvasElement;
  private badgeEl!: HTMLElement;
  private routePillEl!: HTMLElement;
  private compassEl!: HTMLElement;
  private compassNeedleEl!: SVGGElement;
  private compassNEl!: SVGTextElement;
  private topBarEl!: HTMLElement;
  private btnRotEl!: HTMLButtonElement;
  private btnAlphaEl!: HTMLButtonElement;
  private btnExpandEl!: HTMLButtonElement;
  private hoverTipEl!: HTMLElement;
  private statusStripEl!: HTMLElement;
  private noticeEl!: HTMLElement;

  private interactive = false;
  private isDragging = false;
  private isResizing = false;
  private noticeTimer: number | null = null;
  private zoomPersistTimer: number | null = null;
  private geomRafPending = false;
  private pendingGeom: {
    x: number;
    y: number;
    width: number;
    height: number;
    persist: boolean;
    resizing: boolean;
  } | null = null;

  private geom: RadarGeometry = {
    x: 1660,
    y: 88,
    width: 220,
    height: 220,
    avoidedMinimap: false,
  };

  private rotateWithHeading = false;
  private zoom = 1.0;
  private opacity = 0.92;
  private showPlayerTrail = true;
  private trailWindowMinutes = 10;
  private showElevationBadges = true;
  private mapWidth = 6144;
  private mapHeight = 4096;
  private floorsByKey = new Map<string, RadarFloorInfo>();
  private sewerEntries: RadarSceneEntry[] = [];
  private surfaceMarkers: RadarMarkerBrief[] = [];
  private indoorMarkersByKey = new Map<string, RadarMarkerBrief[]>();
  private lastPackRevision = '';
  private suppressNextClick = false;
  private isLightTheme = false;
  private isEnLocale = false;

  private playerPose: PlayerPosePayload | null = null;
  private availability: TrackingAvailabilityPayload = { status: 'idle', episodeId: 0 };
  private navigation: NavigationStatePayload | null = null;
  private route: RadarRoutePayload | null = null;
  private surfaceRouteStops: RadarRouteStop[] = [];
  private indoorRouteStopsByKey = new Map<string, RadarRouteStop[]>();

  private loadedMapImages = new Map<string, HTMLImageElement>();
  private loadedIcons = new Map<string, HTMLImageElement>();
  private medallionSprites = new Map<string, HTMLCanvasElement>();
  private elevPillSprites = new Map<string, HTMLCanvasElement>();
  private routePillSprites = new Map<string, { canvas: HTMLCanvasElement; w: number; h: number }>();
  private deferredClockSprite: HTMLCanvasElement | null = null;
  private sewerEntrySprite: HTMLCanvasElement | null = null;
  private screenHits: ScreenMarkerHit[] = [];
  private screenHitPool: ScreenMarkerHit[] = [];
  private hoveredMarker: RadarMarkerBrief | null = null;
  private rafId: number | null = null;
  private iconBatchTimer: number | null = null;
  private iconsPreloaded = false;
  private radarVisible = false;
  private cachedCssW = 220;
  private cachedCssH = 220;
  private cachedCanvasRect: DOMRect | null = null;
  private cardResizeObs: ResizeObserver | null = null;
  // Flat [x0, y0, x1, y1, ...] buckets (zero per-segment tuple allocations at 60fps)
  private trailBandBuckets: number[][] = Array.from({ length: 8 }, () => []);
  private routeSegBuf: number[] = [];
  private smoothedHeadingDeg = 0;
  private targetHeadingDeg = 0;
  private hasHeadingInit = false;
  private pointerDeg = 0;
  private compassDeg = NaN;

  constructor(container: HTMLElement) {
    this.host = container;
    document.documentElement.classList.add('radar-window-mode');
    document.body.classList.add('radar-window-mode');
    this.mountShell();
    document.addEventListener('visibilitychange', () => {
      if (!document.hidden && this.radarVisible) {
        this.scheduleDraw();
      }
    });
    void this.init();
  }

  private mountShell(): void {
    this.host.innerHTML = `
      <div class="radar-root" id="radarRoot">
        <div class="radar-card is-passthrough" id="radarCard">
          <canvas class="radar-canvas" id="radarCanvas"></canvas>
          <canvas class="radar-player" id="radarPlayer" width="0" height="0" hidden></canvas>
          <span class="radar-north" id="radarNorth" aria-hidden="true" hidden>N</span>

          <div class="radar-passthrough-badge" id="radarPassthroughBadge">${escapeHtml(t('radar.waitingPose'))}</div>
          <div class="radar-route-pill" id="radarRoutePill" hidden></div>

          <div class="radar-compass-dial" id="radarCompassDial" title="${escapeHtml(t('radar.compassTip'))}">
            <svg width="32" height="32" viewBox="0 0 36 36" aria-hidden="true">
              <circle cx="18" cy="18" r="16" fill="none" stroke="rgba(148,163,184,0.28)" stroke-width="1"/>
              <g id="radarCompassNeedle" transform="rotate(0 18 18)">
                <polygon points="18,10.5 20.6,18 15.4,18" fill="#ef4444"/>
                <polygon points="18,25.5 20.6,18 15.4,18" fill="#64748b"/>
                <circle cx="18" cy="18" r="2.1" fill="#f8fafc"/>
              </g>
              <text id="radarCompassN" x="18" y="5.4" text-anchor="middle" dominant-baseline="central" fill="#fef2f2" stroke="rgba(12,16,26,0.85)" stroke-width="2" paint-order="stroke" font-size="7.5" font-weight="800">N</text>
            </svg>
          </div>

          <div class="radar-topbar" id="radarTopBar">
            <span class="radar-topbar-title" id="radarTopBarTitle">${escapeHtml(t('radar.title'))}</span>
            <div class="radar-topbar-btns">
              <button type="button" class="radar-mini-btn" id="btnRadarRot" title="${escapeHtml(t('radar.rotateTip'))}">${escapeHtml(t('radar.modeNorth'))}</button>
              <button type="button" class="radar-mini-btn" id="btnRadarAlpha" title="${escapeHtml(t('radar.opacityTip'))}">92%</button>
              <button type="button" class="radar-mini-btn is-accent" id="btnRadarExpand" title="${escapeHtml(t('radar.expandTip'))}">${escapeHtml(t('radar.expand'))}</button>
            </div>
          </div>

          <div class="radar-status-strip" id="radarStatusStrip" hidden></div>
          <div class="radar-hover-tip" id="radarHoverTip" hidden></div>
          <div class="radar-notice" id="radarNotice" hidden></div>

          <div class="radar-resize-edge is-left" data-resize="left"></div>
          <div class="radar-resize-edge is-right" data-resize="right"></div>
          <div class="radar-resize-edge is-bottom" data-resize="bottom"></div>
          <div class="radar-resize-grip" data-resize="corner" title="${escapeHtml(t('radar.resizeTip'))}">
            <svg width="10" height="10" viewBox="0 0 10 10" stroke="currentColor" stroke-width="1.35" stroke-linecap="round">
              <path d="M9 3L3 9M9 6.5L6.5 9"/>
            </svg>
          </div>
        </div>
      </div>
    `;

    this.cardEl = this.host.querySelector('#radarCard') as HTMLElement;
    this.canvas = this.host.querySelector('#radarCanvas') as HTMLCanvasElement;
    const ctx = this.canvas.getContext('2d');
    if (!ctx) throw new Error('Failed to create 2D context for FloatingMinimap');
    this.ctx = ctx;
    this.northEl = this.host.querySelector('#radarNorth') as HTMLElement;
    this.playerEl = this.host.querySelector('#radarPlayer') as HTMLCanvasElement;
    this.playerEl.addEventListener('contextrestored', () => {
      this.playerEl.width = 0;
      this.scheduleDraw();
    });

    this.badgeEl = this.host.querySelector('#radarPassthroughBadge') as HTMLElement;
    this.routePillEl = this.host.querySelector('#radarRoutePill') as HTMLElement;
    this.compassEl = this.host.querySelector('#radarCompassDial') as HTMLElement;
    this.compassNeedleEl = this.host.querySelector('#radarCompassNeedle') as unknown as SVGGElement;
    this.compassNEl = this.host.querySelector('#radarCompassN') as unknown as SVGTextElement;
    this.topBarEl = this.host.querySelector('#radarTopBar') as HTMLElement;
    this.btnRotEl = this.host.querySelector('#btnRadarRot') as HTMLButtonElement;
    this.btnAlphaEl = this.host.querySelector('#btnRadarAlpha') as HTMLButtonElement;
    this.btnExpandEl = this.host.querySelector('#btnRadarExpand') as HTMLButtonElement;
    this.hoverTipEl = this.host.querySelector('#radarHoverTip') as HTMLElement;
    this.statusStripEl = this.host.querySelector('#radarStatusStrip') as HTMLElement;
    this.noticeEl = this.host.querySelector('#radarNotice') as HTMLElement;

    this.canvas.addEventListener('contextlost', (e) => {
      e.preventDefault();
      this.canvas.width = 0;
      this.canvas.height = 0;
      this.routePillSprites.clear();
    });
    this.canvas.addEventListener('contextrestored', () => {
      this.scheduleDraw();
    });

    const initRect = this.cardEl.getBoundingClientRect();
    if (initRect.width > 0 && initRect.height > 0) {
      this.cachedCssW = Math.max(120, Math.round(initRect.width));
      this.cachedCssH = Math.max(120, Math.round(initRect.height));
    }

    if (typeof ResizeObserver !== 'undefined') {
      this.cardResizeObs = new ResizeObserver((entries) => {
        const cr = entries[0]?.contentRect;
        if (cr && cr.width > 0 && cr.height > 0) {
          this.cachedCssW = Math.max(120, Math.round(cr.width));
          this.cachedCssH = Math.max(120, Math.round(cr.height));
          this.cachedCanvasRect = null;
          this.updateRoutePill();
          this.scheduleDraw();
        }
      });
      this.cardResizeObs.observe(this.cardEl);
    }

    window.addEventListener('resize', () => {
      const rect = this.cardEl.getBoundingClientRect();
      this.cachedCanvasRect = null;
      if (rect.width > 0 && rect.height > 0) {
        this.cachedCssW = Math.max(120, Math.round(rect.width));
        this.cachedCssH = Math.max(120, Math.round(rect.height));
      }
      this.scheduleDraw();
    });

    this.bindInteractions();
  }

  private ensureIconsPreloaded(): void {
    if (this.iconsPreloaded) return;
    this.iconsPreloaded = true;
    const urls = new Set<string>();
    for (const spec of Object.values(ITEM_VISUALS)) {
      urls.add(spec.iconUrl);
    }
    for (const url of urls) {
      const img = new Image();
      img.decoding = 'async';
      img.onload = () => {
        this.loadedIcons.set(url, img);
        if (this.iconBatchTimer === null) {
          this.iconBatchTimer = window.setTimeout(() => {
            this.iconBatchTimer = null;
            this.medallionSprites.clear();
            this.scheduleDraw();
          }, 24);
        }
      };
      img.src = url;
    }
  }

  private ensureMapImage(relPath: string): HTMLImageElement | null {
    const url = packAssetUrl(relPath);
    const existing = this.loadedMapImages.get(url);
    if (existing) {
      return existing.complete && existing.naturalWidth > 0 ? existing : null;
    }
    const img = new Image();
    img.decoding = 'async';
    img.onload = () => {
      this.scheduleDraw();
    };
    img.src = url;
    this.loadedMapImages.set(url, img);
    return null;
  }

  private async init(): Promise<void> {
    await listen<boolean>('radar-interactive-changed', (ev) => {
      this.interactive = ev.payload;
      if (!this.interactive) {
        this.hoveredMarker = null;
        this.hoverTipEl.hidden = true;
      }
      this.applyInteractiveUi();
      this.scheduleDraw();
    });

    await listen<boolean>('radar-appear', () => {
      this.radarVisible = true;
      this.ensureIconsPreloaded();
      this.scheduleDraw();
    });

    await listen<boolean>('radar-hidden', () => {
      this.radarVisible = false;
      this.hoveredMarker = null;
      this.hoverTipEl.hidden = true;
      if (this.rafId !== null) {
        cancelAnimationFrame(this.rafId);
        this.rafId = null;
      }
    });

    await listen<ThemeChangedPayload>('theme-changed', (ev) => {
      this.applyTheme(ev.payload.themeMode, ev.payload.accentPreset);
      this.scheduleDraw();
    });

    await listen<string>('locale-changed', async (ev) => {
      await loadLocalePreference(ev.payload);
      this.applyLocaleChrome();
      this.applyInteractiveUi();
      this.updateRoutePill();
      this.updateStatusStrip();
      this.renderHoverTip();
      this.scheduleDraw();
    });

    await listen<RadarGeometry>('radar-geometry-reset', (ev) => {
      this.geom = ev.payload;
      this.scheduleDraw();
    });

    await listen<RadarDataUpdatePayload>('radar-data-updated', (ev) => {
      this.applyDataUpdate(ev.payload);
      this.scheduleDraw();
    });

    await listen<RadarMarkersDeltaPayload>('radar-markers-delta', (ev) => {
      this.applyMarkersDelta(ev.payload);
      this.scheduleDraw();
    });

    await listen<RadarDisplaySettingsPayload>('radar-settings-updated', (ev) => {
      const s = ev.payload;
      this.rotateWithHeading = s.rotateWithHeading;
      this.zoom = clamp(s.zoom, RADAR_MIN_ZOOM, RADAR_MAX_ZOOM);
      this.opacity = clamp(s.opacity, 0.45, 1.0);
      this.showPlayerTrail = s.showPlayerTrail;
      this.trailWindowMinutes = s.trailWindowMinutes;
      this.showElevationBadges = s.showElevationBadges;
      this.applyInteractiveUi();
      this.scheduleDraw();
    });

    await listen<PlayerPosePayload>('player-pose-updated', (ev) => {
      const previous = this.playerPose;
      const next = ev.payload;
      const headingOnly = !this.rotateWithHeading && previous?.matched && next.matched &&
        next.trailIncremental && !next.segments.length &&
        (!this.showPlayerTrail || previous.segments.every((s) => s.points.length < 2)) &&
        previous.targetKind === next.targetKind && previous.sceneId === next.sceneId &&
        previous.floorId === next.floorId && previous.latLng?.[0] === next.latLng?.[0] &&
        previous.latLng?.[1] === next.latLng?.[1];
      this.applyPoseUpdate(ev.payload);
      if (!headingOnly) this.scheduleDraw();
    }, { target: 'radar' });

    await listen<TrackingAvailabilityPayload>('tracking-availability-changed', (ev) => {
      this.availability = ev.payload;
      this.updateStatusStrip();
      this.scheduleDraw();
    }, { target: 'radar' });

    await listen<NavigationStatePayload>('navigation-state-updated', (ev) => {
      this.navigation = ev.payload;
      this.scheduleDraw();
    }, { target: 'radar' });

    await listen<RadarRoutePayload>('radar-route-updated', (ev) => {
      this.applyRouteUpdate(ev.payload);
      this.scheduleDraw();
    }, { target: 'radar' });

    try {
      const boot = await invokeWithRetry<RadarBootstrapPayload>('get_radar_initial_state');
      this.applyTheme(boot.themeMode, boot.accentPreset);
      if (boot.locale) {
        await loadLocalePreference(boot.locale);
      }
      this.applyLocaleChrome();
      this.radarVisible = Boolean(boot.visible);
      if (this.radarVisible) {
        this.ensureIconsPreloaded();
      }
      this.interactive = boot.interactive;
      this.geom = boot.geometry;
      this.applyDataUpdate({
        rotateWithHeading: boot.rotateWithHeading,
        zoom: boot.zoom,
        opacity: boot.opacity,
        showPlayerTrail: boot.showPlayerTrail,
        trailWindowMinutes: boot.trailWindowMinutes,
        showElevationBadges: boot.showElevationBadges,
        mapWidth: boot.mapWidth,
        mapHeight: boot.mapHeight,
        packRevision: boot.packRevision,
        floors: boot.floors,
        sewerEntries: boot.sewerEntries,
        markers: boot.markers,
      });
      this.availability = boot.trackingAvailability;
      this.navigation = boot.navigationState;
      this.applyRouteUpdate(boot.route ?? null);
      this.applyPoseUpdate(boot.playerPose);
      this.applyInteractiveUi();
      this.updateStatusStrip();
      this.scheduleDraw();
    } catch (err) {
      console.error('[FloatingMinimap] bootstrap failed:', err);
    }
  }

  private applyTheme(mode: ThemeMode, preset: AccentPreset): void {
    document.documentElement.dataset.theme = mode;
    document.documentElement.dataset.accent = preset;
    this.isLightTheme = mode === 'light';
  }

  private applyDataUpdate(data: RadarDataUpdatePayload): void {
    if (data.packRevision && data.packRevision !== this.lastPackRevision) {
      this.lastPackRevision = data.packRevision;
      this.loadedMapImages.clear();
      setPackAssetRevision(data.packRevision);
    } else if (data.packRevision) {
      setPackAssetRevision(data.packRevision);
    }
    this.rotateWithHeading = data.rotateWithHeading;
    this.zoom = clamp(data.zoom, RADAR_MIN_ZOOM, RADAR_MAX_ZOOM);
    this.opacity = clamp(data.opacity, 0.45, 1.0);
    this.showPlayerTrail = data.showPlayerTrail;
    this.trailWindowMinutes = data.trailWindowMinutes;
    this.showElevationBadges = data.showElevationBadges;
    this.mapWidth = data.mapWidth || 6144;
    this.mapHeight = data.mapHeight || 4096;
    this.floorsByKey.clear();
    for (let i = 0; i < data.floors.length; i++) {
      const f = data.floors[i];
      this.floorsByKey.set(`${f.sceneId}::${f.floorId}`, f);
    }
    this.sewerEntries = data.sewerEntries;

    // Partition markers once by layer so drawNow() only iterates markers on the active layer
    const surface: RadarMarkerBrief[] = [];
    const indoorMap = new Map<string, RadarMarkerBrief[]>();
    for (const m of data.markers) {
      if (m.sceneId === null) {
        surface.push(m);
      } else {
        const key = `${m.sceneId}::${m.floorId ?? ''}`;
        let list = indoorMap.get(key);
        if (!list) {
          list = [];
          indoorMap.set(key, list);
        }
        list.push(m);
      }
    }
    this.surfaceMarkers = surface;
    this.indoorMarkersByKey = indoorMap;
    if (this.hoveredMarker) {
      const id = this.hoveredMarker.id;
      this.hoveredMarker = data.markers.find((m) => m.id === id) ?? null;
      this.renderHoverTip();
    }
    this.applyInteractiveUi();
  }

  private applyMarkersDelta(delta: RadarMarkersDeltaPayload): void {
    const touchIds = new Set<string>(delta.removeIds);
    for (const m of delta.upsert) {
      touchIds.add(m.id);
    }
    if (touchIds.size > 0) {
      this.surfaceMarkers = this.surfaceMarkers.filter((m) => !touchIds.has(m.id));
      for (const [k, list] of this.indoorMarkersByKey) {
        const filtered = list.filter((m) => !touchIds.has(m.id));
        if (filtered.length !== list.length) {
          this.indoorMarkersByKey.set(k, filtered);
        }
      }
      if (this.hoveredMarker && touchIds.has(this.hoveredMarker.id)) {
        this.hoveredMarker = delta.upsert.find((m) => m.id === this.hoveredMarker?.id) ?? null;
        this.renderHoverTip();
      }
    }
    for (const m of delta.upsert) {
      if (m.sceneId === null) {
        this.surfaceMarkers.push(m);
      } else {
        const key = `${m.sceneId}::${m.floorId ?? ''}`;
        let list = this.indoorMarkersByKey.get(key);
        if (!list) {
          list = [];
          this.indoorMarkersByKey.set(key, list);
        }
        list.push(m);
      }
    }
  }

  private applyRouteUpdate(next: RadarRoutePayload | null): void {
    this.route = next && next.active && next.stops.length > 0 ? next : null;
    const surf: RadarRouteStop[] = [];
    const indMap = new Map<string, RadarRouteStop[]>();
    if (this.route) {
      for (const s of this.route.stops) {
        if (s.sceneId === null) {
          surf.push(s);
        } else {
          const k = `${s.sceneId}::${s.floorId ?? ''}`;
          let list = indMap.get(k);
          if (!list) {
            list = [];
            indMap.set(k, list);
          }
          list.push(s);
        }
      }
    }
    this.surfaceRouteStops = surf;
    this.indoorRouteStopsByKey = indMap;
    this.updateRoutePill();
  }

  private updateRoutePill(): void {
    if (!this.routePillEl) return;
    const r = this.route;
    if (!r || !r.active || r.remainingCount <= 0) {
      this.routePillEl.hidden = true;
      this.routePillEl.classList.remove('is-obscured');
      this.routePillEl.textContent = '';
      return;
    }
    this.routePillEl.hidden = false;
    const obscured = !this.hoverTipEl.hidden || !this.statusStripEl.hidden || !this.noticeEl.hidden;
    this.routePillEl.classList.toggle('is-obscured', obscured);
    const compact = this.cachedCssW < 210;
    this.routePillEl.textContent =
      !compact && r.meters > 0
        ? t('radar.routePillMeters', { count: r.remainingCount, meters: r.meters.toLocaleString() })
        : t('radar.routePill', { count: r.remainingCount });
  }

  private applyPoseUpdate(next: PlayerPosePayload): void {
    const prev = this.playerPose;
    this.playerPose = mergePlayerTrail(this.playerPose, next, this.trailWindowMinutes);

    if (next.matched) {
      if (!this.rotateWithHeading) this.pointerDeg += wrapSigned180(next.headingDeg - this.pointerDeg);
      this.targetHeadingDeg = next.headingDeg;
      if (!this.hasHeadingInit || !this.rotateWithHeading || next.teleported) {
        this.smoothedHeadingDeg = next.headingDeg;
        this.hasHeadingInit = true;
      } else {
        const delta = wrapSigned180(next.headingDeg - this.smoothedHeadingDeg);
        this.smoothedHeadingDeg = wrapSigned180(this.smoothedHeadingDeg + 0.42 * delta);
      }
    }
    if (!prev || prev.matched !== next.matched || prev.targetKind !== next.targetKind ||
        prev.sceneId !== next.sceneId || prev.floorId !== next.floorId) {
      this.updateBadgeText();
    }
    if (prev?.matched !== next.matched) {
      this.playerEl.hidden = !next.matched;
      this.updateStatusStrip();
    }
    if (!this.rotateWithHeading) this.playerEl.style.transform = `rotate(${this.pointerDeg}deg)`;
    this.updateCompassDial();
  }

  private applyLocaleChrome(): void {
    this.isEnLocale = getResolvedLocale() === 'en-US';
    const titleEl = this.host.querySelector('#radarTopBarTitle');
    if (titleEl) titleEl.textContent = t('radar.title');
    this.compassEl.title = t('radar.compassTip');
    this.btnRotEl.title = t('radar.rotateTip');
    this.btnAlphaEl.title = t('radar.opacityTip');
    this.btnExpandEl.textContent = t('radar.expand');
    this.btnExpandEl.title = t('radar.expandTip');
    const grip = this.host.querySelector<HTMLElement>('.radar-resize-grip');
    if (grip) grip.title = t('radar.resizeTip');
  }

  private applyInteractiveUi(): void {
    this.playerEl.style.transition = this.rotateWithHeading ? 'none' : '';
    this.pointerDeg = this.rotateWithHeading
      ? 0
      : this.pointerDeg + wrapSigned180(this.targetHeadingDeg - this.pointerDeg);
    this.northEl.hidden = !this.rotateWithHeading;
    this.playerEl.style.transform = this.rotateWithHeading ? 'none' : `rotate(${this.pointerDeg}deg)`;
    this.cardEl.classList.toggle('is-interactive', this.interactive);
    this.cardEl.classList.toggle('is-passthrough', !this.interactive);
    this.cardEl.style.opacity = String(this.opacity);
    this.btnRotEl.textContent = this.rotateWithHeading ? t('radar.modeRotate') : t('radar.modeNorth');
    this.btnAlphaEl.textContent = `${Math.round(this.opacity * 100)}%`;
    this.compassEl.classList.toggle('is-shifted', this.interactive);
    this.updateBadgeText();
    this.updateRoutePill();
    this.updateCompassDial();
  }

  private updateBadgeText(): void {
    const loc = getResolvedLocale();
    const modeLabel = this.rotateWithHeading ? t('radar.modeRotate') : t('radar.modeNorth');
    if (!this.playerPose?.matched) {
      this.badgeEl.textContent = `${t('toolbar.collapseRadar')} · ${modeLabel}`;
      return;
    }
    if (this.playerPose.targetKind === 'indoor' && this.playerPose.sceneId && this.playerPose.floorId) {
      const fl = this.floorsByKey.get(`${this.playerPose.sceneId}::${this.playerPose.floorId}`);
      if (fl) {
        const shortScene = localizeSewerShortName(fl.sceneId, fl.sceneName, loc);
        const locFl = localizeFloor(fl.floorLabel, loc);
        this.badgeEl.textContent = `${shortScene} ${locFl} · ${modeLabel}`;
        return;
      }
    }
    this.badgeEl.textContent = `${t('toolbar.surfaceMap')} · ${modeLabel}`;
  }

  private updateCompassDial(): void {
    const northAngleDeg = this.rotateWithHeading ? -this.smoothedHeadingDeg : 0;
    if (northAngleDeg === this.compassDeg) return;
    this.compassDeg = northAngleDeg;
    this.compassNeedleEl.setAttribute('transform', `rotate(${northAngleDeg.toFixed(1)} 18 18)`);
    const nRad = ((northAngleDeg - 90) * Math.PI) / 180;
    const nx = 18 + Math.cos(nRad) * 12.6;
    const ny = 18 + Math.sin(nRad) * 12.6;
    this.compassNEl.setAttribute('x', nx.toFixed(1));
    this.compassNEl.setAttribute('y', ny.toFixed(1));
  }

  private getMedallionSprite(
    itemId: string,
    radius: number,
    ringColor: string,
    iconUrl: string,
    isHovered: boolean,
  ): HTMLCanvasElement {
    const iconImg = this.loadedIcons.get(iconUrl);
    const hasIcon = Boolean(iconImg && iconImg.complete && iconImg.naturalWidth > 0);
    const key = `${itemId}:${radius}:${isHovered ? 1 : 0}:${hasIcon ? 1 : 0}`;
    const cached = this.medallionSprites.get(key);
    if (cached) return cached;
    if (this.medallionSprites.size >= 160) {
      let evicted = 0;
      for (const [oldK, oldC] of this.medallionSprites) {
        oldC.width = 0;
        oldC.height = 0;
        this.medallionSprites.delete(oldK);
        if (++evicted >= 40) break;
      }
    }

    const pad = 3;
    const logicalSize = Math.ceil((radius + pad) * 2);
    const scale = 2;
    const off = document.createElement('canvas');
    off.width = logicalSize * scale;
    off.height = logicalSize * scale;
    const octx = off.getContext('2d');
    if (octx) {
      octx.scale(scale, scale);
      const mid = logicalSize / 2;
      octx.beginPath();
      octx.arc(mid, mid, radius, 0, Math.PI * 2);
      octx.fillStyle = '#151b28';
      octx.fill();
      octx.lineWidth = isHovered ? 2.4 : 1.9;
      octx.strokeStyle = ringColor;
      octx.stroke();

      if (hasIcon && iconImg) {
        octx.save();
        octx.beginPath();
        octx.arc(mid, mid, radius - 1.8, 0, Math.PI * 2);
        octx.clip();
        const sz = (radius - 1.5) * 2;
        octx.drawImage(iconImg, mid - sz / 2, mid - sz / 2, sz, sz);
        octx.restore();
      }
    }
    this.medallionSprites.set(key, off);
    return off;
  }

  private getElevPillSprite(level: string, isEn: boolean): HTMLCanvasElement {
    const key = `${level}:${isEn ? 'en' : 'zh'}`;
    const cached = this.elevPillSprites.get(key);
    if (cached) return cached;
    const badgeChar =
      level === 'air'
        ? isEn
          ? 'A'
          : '空'
        : level === 'high'
          ? isEn
            ? 'H'
            : '高'
          : level === 'indoor'
            ? isEn
              ? 'I'
              : '室'
            : level === 'low'
              ? isEn
                ? 'L'
                : '低'
              : '?';
    const badgeBg =
      level === 'air'
        ? '#f472b6'
        : level === 'high'
          ? '#f59e0b'
          : level === 'indoor'
            ? '#3b82f6'
            : level === 'low'
              ? '#2dd4bf'
              : '#fb923c';
    const scale = 2;
    const off = document.createElement('canvas');
    off.width = 14 * scale;
    off.height = 13 * scale;
    const octx = off.getContext('2d');
    if (octx) {
      octx.scale(scale, scale);
      octx.fillStyle = badgeBg;
      octx.beginPath();
      octx.roundRect(1, 1, 12, 11, 3);
      octx.fill();
      octx.fillStyle = '#0e1015';
      octx.font = 'bold 8px sans-serif';
      octx.textAlign = 'center';
      octx.textBaseline = 'middle';
      octx.fillText(badgeChar, 7, 6.6);
    }
    this.elevPillSprites.set(key, off);
    return off;
  }

  private getDeferredClockSprite(): HTMLCanvasElement {
    if (this.deferredClockSprite) return this.deferredClockSprite;
    const scale = 2;
    const off = document.createElement('canvas');
    off.width = 14 * scale;
    off.height = 14 * scale;
    const octx = off.getContext('2d');
    if (octx) {
      octx.scale(scale, scale);
      const mid = 7;
      octx.beginPath();
      octx.arc(mid, mid, 5.5, 0, Math.PI * 2);
      octx.fillStyle = '#f59e0b';
      octx.fill();
      octx.strokeStyle = '#0e1015';
      octx.lineWidth = 1.3;
      octx.stroke();
      octx.beginPath();
      octx.moveTo(mid, mid - 2.8);
      octx.lineTo(mid, mid);
      octx.lineTo(mid + 2.2, mid + 1.2);
      octx.strokeStyle = '#0e1015';
      octx.lineWidth = 1.4;
      octx.lineCap = 'round';
      octx.lineJoin = 'round';
      octx.stroke();
    }
    this.deferredClockSprite = off;
    return off;
  }

  private getSewerEntrySprite(): HTMLCanvasElement {
    if (this.sewerEntrySprite) return this.sewerEntrySprite;
    const scale = 2;
    const off = document.createElement('canvas');
    off.width = 16 * scale;
    off.height = 16 * scale;
    const octx = off.getContext('2d');
    if (octx) {
      octx.scale(scale, scale);
      const mid = 8;
      octx.beginPath();
      octx.arc(mid, mid, 6, 0, Math.PI * 2);
      octx.fillStyle = 'rgba(19, 28, 38, 0.88)';
      octx.fill();
      octx.lineWidth = 1.6;
      octx.strokeStyle = '#2dd4bf';
      octx.stroke();
      octx.beginPath();
      octx.moveTo(mid, mid + 2.8);
      octx.lineTo(mid - 2.6, mid - 1.5);
      octx.lineTo(mid + 2.6, mid - 1.5);
      octx.closePath();
      octx.fillStyle = '#ccfbf1';
      octx.fill();
    }
    this.sewerEntrySprite = off;
    return off;
  }

  private updateStatusStrip(): void {
    if (this.availability.status === 'unavailable') {
      this.statusStripEl.textContent = t('radar.trackingPaused');
      this.statusStripEl.hidden = false;
    } else if (this.availability.status === 'in_room') {
      this.statusStripEl.textContent = t('radar.inRoom');
      this.statusStripEl.hidden = false;
    } else if (!this.playerPose?.matched) {
      this.statusStripEl.textContent = t('radar.waitingPose');
      this.statusStripEl.hidden = false;
    } else {
      this.statusStripEl.hidden = true;
    }
    this.updateRoutePill();
  }

  private showInlineNotice(msg: string): void {
    if (this.noticeTimer !== null) {
      window.clearTimeout(this.noticeTimer);
    }
    this.noticeEl.textContent = msg;
    this.noticeEl.hidden = false;
    this.updateRoutePill();
    this.scheduleDraw();
    this.noticeTimer = window.setTimeout(() => {
      this.noticeEl.hidden = true;
      this.noticeTimer = null;
      this.updateRoutePill();
      this.scheduleDraw();
    }, 2200);
  }

  private scheduleDraw(): void {
    if (!this.radarVisible || document.hidden) return;
    if (this.rafId !== null) return;
    this.rafId = requestAnimationFrame(() => {
      this.rafId = null;
      if (!this.radarVisible || document.hidden) return;
      this.drawNow();
    });
  }

  // Keep the indicator on its true bearing, inside the usable area below the toolbar
  // or map label. Shorten the ray where it intersects the circular compass.
  private edgePoint(dx: number, dy: number, pad: number): [number, number] {
    const cx = this.cachedCssW / 2;
    const cy = this.cachedCssH / 2;
    const routeBottom =
      !this.routePillEl.hidden && !this.routePillEl.classList.contains('is-obscured') ? 26 : 0;
    const bottom = !this.hoverTipEl.hidden
      ? 56
      : !this.noticeEl.hidden || !this.statusStripEl.hidden
        ? 34
        : routeBottom;
    const xLimit = (cx - pad) / Math.abs(dx);
    const yLimit = Math.max(1, cy - pad - (dy < 0 ? 30 : bottom)) / Math.abs(dy);
    let distance = Math.min(xLimit, yLimit);
    const compassX = cx - 22;
    const compassY = (this.interactive ? 51 : 22) - cy;
    const along = dx * compassX + dy * compassY;
    const cross = dx * compassY - dy * compassX;
    const radius = 16 + pad;
    if (along > 0 && Math.abs(cross) < radius) {
      distance = Math.min(distance, along - Math.sqrt(radius * radius - cross * cross));
    }
    return [cx + dx * distance, cy + dy * distance];
  }

  private drawNow(): void {
    // Settle heading smoothing cleanly when rotating with player heading
    let needsHeadingSettle = false;
    if (this.rotateWithHeading && this.hasHeadingInit && this.playerPose?.matched) {
      const rem = wrapSigned180(this.targetHeadingDeg - this.smoothedHeadingDeg);
      if (Math.abs(rem) > 0.45) {
        this.smoothedHeadingDeg = wrapSigned180(this.smoothedHeadingDeg + 0.28 * rem);
        this.updateCompassDial();
        needsHeadingSettle = true;
      } else if (Math.abs(rem) > 0.01) {
        this.smoothedHeadingDeg = this.targetHeadingDeg;
        this.updateCompassDial();
      }
    }
    const cssW = this.cachedCssW;
    const cssH = this.cachedCssH;
    const dpr = Math.min(MAX_DPR, window.devicePixelRatio || 1);
    const targetW = Math.round(cssW * dpr);
    const targetH = Math.round(cssH * dpr);
    if (this.canvas.width !== targetW || this.canvas.height !== targetH) {
      this.canvas.width = targetW;
      this.canvas.height = targetH;
    }

    const ctx = this.ctx;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    const isLight = this.isLightTheme;
    ctx.clearRect(0, 0, cssW, cssH);
    ctx.fillStyle = isLight ? '#d8e2ee' : '#10151f';
    ctx.fillRect(0, 0, cssW, cssH);

    const cx = cssW / 2;
    const cy = cssH / 2;

    const pose = this.playerPose;
    const isIndoor = pose?.matched && pose.targetKind === 'indoor' && pose.sceneId && pose.floorId;
    const activeFloor = isIndoor
      ? this.floorsByKey.get(`${pose.sceneId}::${pose.floorId}`)
      : undefined;

    const layerW = activeFloor ? activeFloor.w : this.mapWidth;
    const layerH = activeFloor ? activeFloor.h : this.mapHeight;
    const mapImgPath = activeFloor ? activeFloor.img : 'assets/map.webp';
    const mapImg = this.ensureMapImage(mapImgPath);

    // Player pixel coordinates in image top-left space (x = lng, y = layerH - lat)
    const playerLat = pose?.matched && pose.latLng ? pose.latLng[0] : layerH * 0.5;
    const playerLng = pose?.matched && pose.latLng ? pose.latLng[1] : layerW * 0.5;
    const playerImgX = playerLng;
    const playerImgY = layerH - playerLat;

    // Base scale calibrated so ~1.8 minimap radii fit comfortably across radar at zoom=1.0
    const basePxScale = (Math.min(cssW, cssH) / (activeFloor ? 210 : 390)) * this.zoom;
    const mapRotRad = this.rotateWithHeading ? (-this.smoothedHeadingDeg * Math.PI) / 180 : 0;

    // 1. Draw rotated & scaled offline map crop
    ctx.save();
    ctx.translate(cx, cy);
    ctx.rotate(mapRotRad);
    ctx.scale(basePxScale, basePxScale);
    ctx.translate(-playerImgX, -playerImgY);

    if (mapImg) {
      ctx.imageSmoothingEnabled = true;
      ctx.imageSmoothingQuality = 'medium';
      // Source-rect crop to visible world region (accounts for rotation diagonal)
      // Avoids sampling/compositing the entire 6144x4096 (25MP) texture on every frame!
      const halfDiagWorld = Math.hypot(cssW, cssH) * 0.5 / basePxScale + 8;
      const sx = Math.max(0, Math.floor(playerImgX - halfDiagWorld));
      const sy = Math.max(0, Math.floor(playerImgY - halfDiagWorld));
      const ex = Math.min(layerW, Math.ceil(playerImgX + halfDiagWorld));
      const ey = Math.min(layerH, Math.ceil(playerImgY + halfDiagWorld));
      const sw = ex - sx;
      const sh = ey - sy;
      if (sw > 0 && sh > 0) {
        const imgScaleX = mapImg.naturalWidth / layerW;
        const imgScaleY = mapImg.naturalHeight / layerH;
        ctx.drawImage(
          mapImg,
          sx * imgScaleX,
          sy * imgScaleY,
          sw * imgScaleX,
          sh * imgScaleY,
          sx,
          sy,
          sw,
          sh,
        );
        // Subtle matte contrast veil only over visible crop
        ctx.fillStyle = isLight ? 'rgba(241, 245, 249, 0.14)' : 'rgba(10, 14, 22, 0.22)';
        ctx.fillRect(sx, sy, sw, sh);
      }
    } else {
      ctx.strokeStyle = 'rgba(148, 163, 184, 0.14)';
      ctx.lineWidth = 1 / basePxScale;
      const step = 120;
      const x0 = Math.floor((playerImgX - 500) / step) * step;
      const y0 = Math.floor((playerImgY - 500) / step) * step;
      for (let gx = x0; gx <= playerImgX + 500; gx += step) {
        ctx.beginPath();
        ctx.moveTo(gx, playerImgY - 500);
        ctx.lineTo(gx, playerImgY + 500);
        ctx.stroke();
      }
      for (let gy = y0; gy <= playerImgY + 500; gy += step) {
        ctx.beginPath();
        ctx.moveTo(playerImgX - 500, gy);
        ctx.lineTo(playerImgX + 500, gy);
        ctx.stroke();
      }
    }

    // 2. Draw player fading trail in active layer (batched into 8 alpha bands: <=8 strokes/frame!)
    if (this.showPlayerTrail && pose?.matched && pose.segments.length > 0) {
      const nowMs = Date.now();
      const windowMs = Math.max(60_000, this.trailWindowMinutes * 60_000);
      const activeKind = activeFloor ? 'indoor' : 'surface';
      const BANDS = this.trailBandBuckets.length;
      const bandBuckets = this.trailBandBuckets;
      for (let b = 0; b < BANDS; b++) {
        bandBuckets[b].length = 0;
      }
      const halfDiagWorld = Math.hypot(cssW, cssH) * 0.5 / basePxScale + 24;
      const minX = playerImgX - halfDiagWorld;
      const maxX = playerImgX + halfDiagWorld;
      const minY = playerImgY - halfDiagWorld;
      const maxY = playerImgY + halfDiagWorld;

      for (const seg of pose.segments) {
        if (seg.targetKind !== activeKind) continue;
        if (activeFloor && (seg.sceneId !== activeFloor.sceneId || seg.floorId !== activeFloor.floorId)) {
          continue;
        }
        if (seg.points.length < 2) continue;
        for (let i = 1; i < seg.points.length; i++) {
          const p0 = seg.points[i - 1];
          const p1 = seg.points[i];
          const age = Math.max(0, nowMs - p1.timestampMs);
          if (age > windowMs) continue;
          const x0 = p0.lng;
          const y0 = layerH - p0.lat;
          const x1 = p1.lng;
          const y1 = layerH - p1.lat;
          if (
            (x0 < minX && x1 < minX) ||
            (x0 > maxX && x1 > maxX) ||
            (y0 < minY && y1 < minY) ||
            (y0 > maxY && y1 > maxY)
          ) {
            continue;
          }
          const frac = 1 - age / windowMs;
          const bandIdx = Math.min(BANDS - 1, Math.max(0, Math.floor(frac * BANDS)));
          bandBuckets[bandIdx].push(x0, y0, x1, y1);
        }
      }

      ctx.lineWidth = Math.max(2.2 / basePxScale, 1.5);
      ctx.lineCap = 'round';
      for (let b = 0; b < BANDS; b++) {
        const lines = bandBuckets[b];
        if (lines.length === 0) continue;
        const alpha = Math.max(0.12, (b + 0.5) / BANDS) * 0.85;
        ctx.strokeStyle = `rgba(56, 189, 248, ${alpha.toFixed(2)})`;
        ctx.beginPath();
        for (let i = 0; i < lines.length; i += 4) {
          ctx.moveTo(lines[i], lines[i + 1]);
          ctx.lineTo(lines[i + 2], lines[i + 3]);
        }
        ctx.stroke();
      }
    }

    // 2.5. Draw active route path & directional arrows in world coordinates (zero-GC flat buffer + viewport cull)
    const nav = this.navigation;
    const liveStop1Entry =
      !activeFloor &&
      nav?.active &&
      nav.stage === 'to_sewer_entry' &&
      nav.effectiveKind === 'surface' &&
      nav.effectiveLatLng
        ? nav.effectiveLatLng
        : null;
    const layerRouteStops = activeFloor
      ? (this.indoorRouteStopsByKey.get(`${activeFloor.sceneId}::${activeFloor.floorId}`) ?? [])
      : this.surfaceRouteStops;
    if (layerRouteStops.length > 0) {
      const halfDiagRoute = Math.hypot(cssW, cssH) * 0.5 / basePxScale + 32;
      const rMinX = playerImgX - halfDiagRoute;
      const rMaxX = playerImgX + halfDiagRoute;
      const rMinY = playerImgY - halfDiagRoute;
      const rMaxY = playerImgY + halfDiagRoute;
      const segBuf = this.routeSegBuf;
      segBuf.length = 0;

      if (pose?.matched && layerRouteStops[0].num === 1) {
        const s0 = layerRouteStops[0];
        const s0Lat = s0.isEntry && liveStop1Entry ? liveStop1Entry[0] : s0.lat;
        const s0Lng = s0.isEntry && liveStop1Entry ? liveStop1Entry[1] : s0.lng;
        segBuf.push(playerImgX, playerImgY, s0Lng, layerH - s0Lat);
      }
      for (let i = 1; i < layerRouteStops.length; i++) {
        const a = layerRouteStops[i - 1];
        const b = layerRouteStops[i];
        if (a.isEntry || a.num + 1 !== b.num) continue;
        const x0 = a.lng;
        const y0 = layerH - a.lat;
        const x1 = b.lng;
        const y1 = layerH - b.lat;
        if (
          (x0 < rMinX && x1 < rMinX) ||
          (x0 > rMaxX && x1 > rMaxX) ||
          (y0 < rMinY && y1 < rMinY) ||
          (y0 > rMaxY && y1 > rMaxY)
        ) {
          continue;
        }
        segBuf.push(x0, y0, x1, y1);
      }
      if (segBuf.length > 0) {
        ctx.save();
        ctx.lineJoin = 'round';
        ctx.lineCap = 'round';
        ctx.beginPath();
        for (let i = 0; i < segBuf.length; i += 4) {
          ctx.moveTo(segBuf[i], segBuf[i + 1]);
          ctx.lineTo(segBuf[i + 2], segBuf[i + 3]);
        }
        ctx.strokeStyle = 'rgba(12, 19, 33, 0.78)';
        ctx.lineWidth = 4.4 / basePxScale;
        ctx.stroke();

        ctx.strokeStyle = '#5eead4';
        ctx.lineWidth = 2.1 / basePxScale;
        ctx.stroke();

        // Directional midpoint arrows on longer segments
        const minLenWorld = 34 / basePxScale;
        const minLenSq = minLenWorld * minLenWorld;
        const head = 4.8 / basePxScale;
        const wing = 3.2 / basePxScale;
        ctx.fillStyle = '#5eead4';
        ctx.beginPath();
        for (let i = 0; i < segBuf.length; i += 4) {
          const x0 = segBuf[i];
          const y0 = segBuf[i + 1];
          const x1 = segBuf[i + 2];
          const y1 = segBuf[i + 3];
          const dxRaw = x1 - x0;
          const dyRaw = y1 - y0;
          const lenSq = dxRaw * dxRaw + dyRaw * dyRaw;
          if (lenSq < minLenSq) continue;
          const inv = 1 / Math.sqrt(lenSq);
          const dx = dxRaw * inv;
          const dy = dyRaw * inv;
          const mx = (x0 + x1) * 0.5;
          const my = (y0 + y1) * 0.5;
          ctx.moveTo(mx + head * dx, my + head * dy);
          ctx.lineTo(mx - wing * dx + wing * dy, my - wing * dy - wing * dx);
          ctx.lineTo(mx - wing * dx - wing * dy, my - wing * dy + wing * dx);
          ctx.closePath();
        }
        ctx.fill();
        ctx.restore();
      }
    }

    // 3. Draw active tracking dashed line in world coordinates (when same effective layer)
    const navOnCurrentLayer =
      Boolean(nav?.active && nav.effectiveLatLng) &&
      ((activeFloor && nav?.effectiveKind === 'indoor' && nav.sceneId === activeFloor.sceneId && nav.floorId === activeFloor.floorId) ||
        (!activeFloor && nav?.effectiveKind === 'surface'));

    if (navOnCurrentLayer && nav?.effectiveLatLng && pose?.matched) {
      const tx = nav.effectiveLatLng[1];
      const ty = layerH - nav.effectiveLatLng[0];
      ctx.save();
      ctx.strokeStyle = nav.stage === 'to_sewer_entry' ? '#2dd4bf' : '#60a5fa';
      ctx.lineWidth = 2.0 / basePxScale;
      ctx.setLineDash([6 / basePxScale, 5 / basePxScale]);
      ctx.lineCap = 'round';
      ctx.beginPath();
      ctx.moveTo(playerImgX, playerImgY);
      ctx.lineTo(tx, ty);
      ctx.stroke();
      ctx.restore();
    }

    ctx.restore();

    // Helper: transform map lat/lng to radar CSS screen coordinates
    const cos = Math.cos(mapRotRad);
    const sin = Math.sin(mapRotRad);
    const worldToScreen = (lat: number, lng: number): [number, number] => {
      const dx = (lng - playerImgX) * basePxScale;
      const dy = (layerH - lat - playerImgY) * basePxScale;
      return [cx + dx * cos - dy * sin, cy + dx * sin + dy * cos];
    };

    // 4. Orbiting perimeter North 'N' indicator when rotating with heading
    let north: [number, number] | undefined;
    if (this.rotateWithHeading) {
      const northRad = mapRotRad - Math.PI / 2;
      north = this.edgePoint(Math.cos(northRad), Math.sin(northRad), 11);
      const [nx, ny] = north;
      this.northEl.style.transform = `translate(${nx - 9}px, ${ny - 9}px)`;
    }

    // 4.5. Render surface sewer entrance markers using pre-baked sprite
    if (!activeFloor && this.sewerEntries.length > 0) {
      const sewerSp = this.getSewerEntrySprite();
      for (const entry of this.sewerEntries) {
        const [ex, ey] = worldToScreen(entry.lat, entry.lng);
        if (ex < -14 || ex > cssW + 14 || ey < -14 || ey > cssH + 14) continue;
        ctx.drawImage(sewerSp, ex - 8, ey - 8, 16, 16);
      }
    }

    // 5. Render visible uncollected markers upright & collect screen hits (zero per-marker text/path/object churn!)
    this.screenHits.length = 0;
    const hitPool = this.screenHitPool;
    let hitIdx = 0;
    const isEn = this.isEnLocale;
    const cullPad = 16;
    const pinnedId = nav?.active ? nav.markerId : null;
    const layerMarkers = activeFloor
      ? (this.indoorMarkersByKey.get(`${activeFloor.sceneId}::${activeFloor.floorId}`) ?? [])
      : this.surfaceMarkers;
    const halfDiagCullWorld = (Math.hypot(cssW, cssH) * 0.5 + cullPad) / basePxScale;
    let clockSp: HTMLCanvasElement | null = null;

    for (let i = 0; i < layerMarkers.length; i++) {
      const m = layerMarkers[i];
      if (
        Math.abs(m.lng - playerImgX) > halfDiagCullWorld ||
        Math.abs(layerH - m.lat - playerImgY) > halfDiagCullWorld
      ) {
        continue;
      }

      const [sx, sy] = worldToScreen(m.lat, m.lng);
      if (sx < -cullPad || sx > cssW + cullPad || sy < -cullPad || sy > cssH + cullPad) {
        continue;
      }

      const isPinned = m.id === pinnedId;
      const isHovered = this.hoveredMarker?.id === m.id;
      const r = isPinned || isHovered ? 11.5 : 9.5;
      const spec = getVisualSpec(m.itemId);

      if (isPinned) {
        ctx.beginPath();
        ctx.arc(sx, sy, r + 4.5, 0, Math.PI * 2);
        ctx.strokeStyle = 'rgba(96, 165, 250, 0.9)';
        ctx.lineWidth = 2.2;
        ctx.stroke();
      }

      // Pre-baked offscreen circular medallion sprite (zero per-marker clip/save/restore!)
      const sprite = this.getMedallionSprite(m.itemId, r, spec.ringColor, spec.iconUrl, isHovered);
      const drawSize = sprite.width / 2;
      ctx.drawImage(sprite, sx - drawSize / 2, sy - drawSize / 2, drawSize, drawSize);

      // Pre-baked elevation mini corner pill (top-right, when non-ground)
      if (this.showElevationBadges && m.elevationLevel !== 'ground') {
        const pillSp = this.getElevPillSprite(m.elevationLevel, isEn);
        ctx.drawImage(pillSp, sx + 2, sy - r - 4, 14, 13);
      }

      // Pre-baked deferred CLOCK badge (top-left)
      if (m.isDeferred) {
        if (!clockSp) clockSp = this.getDeferredClockSprite();
        ctx.drawImage(clockSp, sx - r - 5.5, sy - r - 5.5, 14, 14);
      }

      let hit = hitPool[hitIdx];
      if (hit) {
        hit.marker = m;
        hit.x = sx;
        hit.y = sy;
        hit.radius = r + 3;
      } else {
        hit = { marker: m, x: sx, y: sy, radius: r + 3 };
        hitPool[hitIdx] = hit;
      }
      hitIdx++;
      this.screenHits.push(hit);
    }

    // 5.5. Draw upright numbered stop pills for visible route stops using pre-baked offscreen sprites
    if (layerRouteStops.length > 0) {
      for (let i = layerRouteStops.length - 1; i >= 0; i--) {
        const rs = layerRouteStops[i];
        const rsLat = rs.isEntry && rs.num === 1 && liveStop1Entry ? liveStop1Entry[0] : rs.lat;
        const rsLng = rs.isEntry && rs.num === 1 && liveStop1Entry ? liveStop1Entry[1] : rs.lng;
        if (
          Math.abs(rsLng - playerImgX) > halfDiagCullWorld ||
          Math.abs(layerH - rsLat - playerImgY) > halfDiagCullWorld
        ) {
          continue;
        }
        const [rx, ry] = worldToScreen(rsLat, rsLng);
        if (rx < -14 || rx > cssW + 14 || ry < 14 || ry > cssH + 24) continue;
        const pill = this.getRadarRoutePillSprite(rs.num);
        ctx.drawImage(pill.canvas, rx - pill.w * 0.5, ry - 24, pill.w, pill.h);
      }
    }

    // 6. Highlight sewer entry target OR off-screen edge chevron for active tracking target
    if (navOnCurrentLayer && nav?.effectiveLatLng) {
      const [tx, ty] = worldToScreen(nav.effectiveLatLng[0], nav.effectiveLatLng[1]);
      const edgePad = 14;
      const offScreen =
        tx < edgePad || tx > cssW - edgePad || ty < edgePad || ty > cssH - edgePad;
      const navColor = nav.stage === 'to_sewer_entry' ? '#2dd4bf' : '#60a5fa';

      if (offScreen) {
        const ang = Math.atan2(ty - cy, tx - cx);
        const dx = Math.cos(ang);
        const dy = Math.sin(ang);
        let [ex, ey] = this.edgePoint(dx, dy, edgePad);
        if (north && Math.hypot(ex - north[0], ey - north[1]) < 20) {
          // Keep the navigation pointer visible when the target is due north.
          if (Math.hypot(ex - cx, ey - cy) > 37) {
            ex -= dx * 19;
            ey -= dy * 19;
          } else {
            this.northEl.style.transform = `translate(${north[0] - 9 - dy * 21}px, ${north[1] - 9 + dx * 21}px)`;
          }
        }
        ctx.save();
        ctx.translate(ex, ey);
        ctx.rotate(ang + Math.PI / 2);
        ctx.fillStyle = navColor;
        ctx.strokeStyle = '#0e1015';
        ctx.lineWidth = 1.6;
        ctx.beginPath();
        ctx.moveTo(0, -8);
        ctx.lineTo(6.5, 6);
        ctx.lineTo(0, 2.8);
        ctx.lineTo(-6.5, 6);
        ctx.closePath();
        ctx.fill();
        ctx.stroke();
        ctx.restore();
      } else if (nav.stage === 'to_sewer_entry') {
        // Highlight target sewer entrance circle
        ctx.beginPath();
        ctx.arc(tx, ty, 11, 0, Math.PI * 2);
        ctx.fillStyle = 'rgba(19, 28, 38, 0.9)';
        ctx.fill();
        ctx.strokeStyle = '#2dd4bf';
        ctx.lineWidth = 2.4;
        ctx.stroke();
        ctx.fillStyle = '#ccfbf1';
        ctx.font = 'bold 9.5px sans-serif';
        ctx.textAlign = 'center';
        ctx.textBaseline = 'middle';
        ctx.fillText(getResolvedLocale() === 'en-US' ? 'E' : '入', tx, ty + 0.5);
      }
    }

    // A turn can be the last pose for several seconds. Let the compositor finish it
    // even when north is fixed and the map does not need any more frames.
    if (pose?.matched) {
      const coneR = Math.min(cssW, cssH) * 0.24;
      const size = Math.round(coneR * 2 * dpr);
      if (this.playerEl.width !== size) this.bakePlayer(size, coneR);
    }
    if (needsHeadingSettle) this.scheduleDraw();
  }

  private getRadarRoutePillSprite(num: number): { canvas: HTMLCanvasElement; w: number; h: number } {
    const key = String(num);
    const cached = this.routePillSprites.get(key);
    if (cached) return cached;
    if (this.routePillSprites.size >= 128) {
      const oldest = this.routePillSprites.keys().next().value;
      if (oldest !== undefined) this.routePillSprites.delete(oldest);
    }
    const pw = Math.max(15, key.length * 6 + 6);
    const ph = 13;
    const pad = 1;
    const w = pw + pad * 2;
    const h = ph + pad * 2;
    const off = document.createElement('canvas');
    off.width = w * 2;
    off.height = h * 2;
    const c = off.getContext('2d')!;
    c.scale(2, 2);
    c.fillStyle = num === 1 ? '#ffffff' : '#5eead4';
    c.beginPath();
    c.roundRect(pad, pad, pw, ph, 4.5);
    c.fill();
    c.strokeStyle = 'rgba(12, 19, 33, 0.85)';
    c.lineWidth = 1;
    c.stroke();
    c.font = '700 9.5px "Segoe UI Variable", "Segoe UI", system-ui, sans-serif';
    c.textAlign = 'center';
    c.textBaseline = 'middle';
    c.fillStyle = '#0f172a';
    c.fillText(key, w * 0.5, pad + ph * 0.5 + 0.2);
    const entry = { canvas: off, w, h };
    this.routePillSprites.set(key, entry);
    return entry;
  }

  private bakePlayer(size: number, coneR: number): void {
    this.playerEl.width = this.playerEl.height = size;
    const ctx = this.playerEl.getContext('2d')!;
    ctx.translate(size / 2, size / 2);
    ctx.scale(size / (2 * coneR), size / (2 * coneR));
    const grad = ctx.createRadialGradient(0, 0, 3, 0, 0, coneR);
    grad.addColorStop(0, 'rgba(56, 189, 248, 0.36)');
    grad.addColorStop(1, 'rgba(56, 189, 248, 0)');
    ctx.fillStyle = grad;
    ctx.beginPath();
    ctx.moveTo(0, 0);
    ctx.arc(0, 0, coneR, -Math.PI / 2 - 0.52, -Math.PI / 2 + 0.52);
    ctx.closePath();
    ctx.fill();

    ctx.fillStyle = '#38bdf8';
    ctx.strokeStyle = '#ffffff';
    ctx.lineWidth = 2;
    ctx.beginPath();
    ctx.moveTo(0, -8);
    ctx.lineTo(6, 6);
    ctx.lineTo(0, 3);
    ctx.lineTo(-6, 6);
    ctx.closePath();
    ctx.fill();
    ctx.stroke();
  }

  private hitTestMarker(clientX: number, clientY: number): RadarMarkerBrief | null {
    const rect = this.cachedCanvasRect ?? (this.cachedCanvasRect = this.canvas.getBoundingClientRect());
    const x = clientX - rect.left;
    const y = clientY - rect.top;
    let best: RadarMarkerBrief | null = null;
    let bestDistSq = Infinity;
    for (let i = this.screenHits.length - 1; i >= 0; i--) {
      const h = this.screenHits[i];
      const dx = x - h.x;
      const dy = y - h.y;
      const dSq = dx * dx + dy * dy;
      const rSq = h.radius * h.radius;
      if (dSq <= rSq && dSq < bestDistSq) {
        best = h.marker;
        bestDistSq = dSq;
      }
    }
    return best;
  }

  private renderHoverTip(): void {
    const m = this.hoveredMarker;
    if (!m || !this.interactive) {
      this.hoverTipEl.hidden = true;
      this.updateRoutePill();
      return;
    }
    const loc = getResolvedLocale();
    const displayName = localizeCompactMarkerName(m.name, m.itemId, loc);
    const pwdPart = m.passwords.length > 0 ? `<strong class="radar-tip-code">${escapeHtml(m.passwords[0])}</strong>` : '';
    const elevPart =
      m.elevationLevel !== 'ground' ? getElevationShortLabel(m.elevationLevel) : '';
    const deferHint = m.isDeferred ? t('radar.hoverShiftUndefer') : t('radar.hoverShiftDefer');
    this.hoverTipEl.hidden = false;
    this.updateRoutePill();
    this.hoverTipEl.innerHTML = `
      <div class="radar-tip-row">
        <span class="radar-tip-name">${escapeHtml(displayName)}</span>
        ${pwdPart}
        ${elevPart ? `<span class="radar-tip-elev is-${escapeHtml(m.elevationLevel)}">${escapeHtml(elevPart)}</span>` : ''}
      </div>
      <div class="radar-tip-hint"><span>${escapeHtml(t('radar.hoverLeftTrack'))}</span><span>${escapeHtml(t('radar.hoverRightCollect'))}</span><span>${escapeHtml(deferHint)}</span></div>
    `;
  }

  private scheduleGeometrySync(payload: {
    x: number;
    y: number;
    width: number;
    height: number;
    persist: boolean;
    resizing: boolean;
  }): void {
    this.pendingGeom = payload;
    if (payload.persist) {
      this.flushGeometrySync();
      return;
    }
    if (this.geomRafPending) return;
    this.geomRafPending = true;
    requestAnimationFrame(() => {
      this.geomRafPending = false;
      this.flushGeometrySync();
    });
  }

  private flushGeometrySync(): void {
    const req = this.pendingGeom;
    if (!req) return;
    this.pendingGeom = null;
    void invoke<RadarGeometry>('radar_set_geometry', {
      x: Math.round(req.x),
      y: Math.round(req.y),
      width: Math.round(req.width),
      height: Math.round(req.height),
      persist: req.persist,
      resizing: req.resizing,
    })
      .then((res) => {
        if (!this.isDragging && !this.isResizing) {
          this.geom = res;
        }
        if (req.persist && res.avoidedMinimap) {
          this.showInlineNotice(t('radar.avoidedMinimap'));
        }
      })
      .catch(() => {});
  }

  private bindInteractions(): void {
    this.btnRotEl.addEventListener('click', (e) => {
      e.stopPropagation();
      this.rotateWithHeading = !this.rotateWithHeading;
      this.applyInteractiveUi();
      this.scheduleDraw();
      void invoke('update_config', { patch: { radarRotateWithHeading: this.rotateWithHeading } });
    });

    this.btnAlphaEl.addEventListener('click', (e) => {
      e.stopPropagation();
      this.opacity = this.opacity > 0.85 ? 0.72 : this.opacity > 0.62 ? 0.54 : 0.92;
      this.applyInteractiveUi();
      void invoke('update_config', { patch: { radarOpacity: this.opacity } });
    });

    this.btnExpandEl.addEventListener('click', (e) => {
      e.stopPropagation();
      void invoke('set_mini_pill_mode', { collapsed: false, syncOnExpand: true });
    });

    // Wheel zoom
    this.canvas.addEventListener(
      'wheel',
      (e) => {
        if (!this.interactive) return;
        e.preventDefault();
        const factor = e.deltaY < 0 ? 1.12 : 1 / 1.12;
        this.zoom = clamp(Math.round(this.zoom * factor * 100) / 100, RADAR_MIN_ZOOM, RADAR_MAX_ZOOM);
        this.scheduleDraw();
        if (this.zoomPersistTimer !== null) {
          window.clearTimeout(this.zoomPersistTimer);
        }
        this.zoomPersistTimer = window.setTimeout(() => {
          this.zoomPersistTimer = null;
          void invoke('update_config', { patch: { radarZoom: this.zoom } });
        }, 280);
      },
      { passive: false },
    );

    // Hover tooltip on markers
    this.canvas.addEventListener('mousemove', (e) => {
      if (!this.interactive || this.isDragging || this.isResizing) return;
      const hit = this.hitTestMarker(e.clientX, e.clientY);
      if (hit?.id !== this.hoveredMarker?.id) {
        this.hoveredMarker = hit;
        this.canvas.style.cursor = hit ? 'pointer' : 'grab';
        this.renderHoverTip();
        this.scheduleDraw();
      }
    });

    this.canvas.addEventListener('mouseleave', () => {
      if (this.hoveredMarker) {
        this.hoveredMarker = null;
        this.renderHoverTip();
        this.scheduleDraw();
      }
    });

    // Left-click: pin marker for tracking (or open detail in main if already tracked)
    this.canvas.addEventListener('click', (e) => {
      if (this.suppressNextClick) {
        this.suppressNextClick = false;
        return;
      }
      if (!this.interactive || this.isDragging) return;
      const hit = this.hitTestMarker(e.clientX, e.clientY);
      if (!hit) return;
      if (this.navigation?.active && this.navigation.markerId === hit.id) {
        void invoke('hud_open_marker_in_main', { markerId: hit.id });
      } else {
        void invoke('pin_navigation_target', { markerId: hit.id }).then(() => {
          const nm = localizeCompactMarkerName(hit.name, hit.itemId, getResolvedLocale());
          this.showInlineNotice(`${t('radar.toastPinned')}: ${nm}`);
        });
      }
    });

    // Drag empty canvas area to reposition window (with 4px threshold so marker clicks stay crisp)
    this.canvas.addEventListener('pointerdown', (e) => {
      if (!this.interactive || e.button !== 0) return;
      this.suppressNextClick = false;
      const hit = this.hitTestMarker(e.clientX, e.clientY);
      if (hit) return;
      const startX = e.screenX;
      const startY = e.screenY;
      const origX = this.geom.x;
      const origY = this.geom.y;
      let moved = false;
      this.canvas.setPointerCapture(e.pointerId);
      const onMove = (ev: PointerEvent) => {
        const dx = ev.screenX - startX;
        const dy = ev.screenY - startY;
        if (!moved && Math.hypot(dx, dy) < 4) return;
        if (!moved) {
          moved = true;
          this.isDragging = true;
          this.canvas.style.cursor = 'grabbing';
        }
        const nx = origX + dx;
        const ny = origY + dy;
        this.geom = { ...this.geom, x: nx, y: ny };
        this.scheduleGeometrySync({
          x: nx,
          y: ny,
          width: this.geom.width,
          height: this.geom.height,
          persist: false,
          resizing: true,
        });
      };
      const onUp = (ev: PointerEvent) => {
        this.canvas.removeEventListener('pointermove', onMove);
        this.canvas.removeEventListener('pointerup', onUp);
        this.canvas.removeEventListener('pointercancel', onUp);
        try {
          this.canvas.releasePointerCapture(ev.pointerId);
        } catch {}
        if (moved) {
          this.isDragging = false;
          this.suppressNextClick = true;
          this.canvas.style.cursor = 'grab';
          const nx = origX + (ev.screenX - startX);
          const ny = origY + (ev.screenY - startY);
          this.geom = { ...this.geom, x: nx, y: ny };
          this.scheduleGeometrySync({
            x: nx,
            y: ny,
            width: this.geom.width,
            height: this.geom.height,
            persist: true,
            resizing: false,
          });
        }
      };
      this.canvas.addEventListener('pointermove', onMove);
      this.canvas.addEventListener('pointerup', onUp);
      this.canvas.addEventListener('pointercancel', onUp);
    });

    // Right-click (including while holding Alt in-game): quick-mark collected; Shift+Right-click: toggle 稍后再拿
    this.canvas.addEventListener('contextmenu', (e) => {
      e.preventDefault();
      if (!this.interactive) return;
      const hit = this.hitTestMarker(e.clientX, e.clientY);
      if (!hit) return;
      if (e.shiftKey) {
        const nextDef = !hit.isDeferred;
        void invoke('set_marker_deferred', {
          id: hit.id,
          deferred: nextDef,
          reason: null,
        }).then(() => {
          this.showInlineNotice(nextDef ? t('radar.toastDeferred') : t('radar.toastUndeferred'));
        });
      } else {
        void invoke('hud_quick_mark_marker', { markerId: hit.id }).then(() => {
          const nm = localizeCompactMarkerName(hit.name, hit.itemId, getResolvedLocale());
          this.showInlineNotice(`${t('radar.toastMarked')}: ${nm}`);
        });
      }
    });

    // Drag topbar to reposition window
    const startDragMove = (anchor: HTMLElement, e: PointerEvent) => {
      if (!this.interactive || e.button !== 0) return;
      e.preventDefault();
      this.isDragging = true;
      anchor.setPointerCapture(e.pointerId);
      const startScreenX = e.screenX;
      const startScreenY = e.screenY;
      const startX = this.geom.x;
      const startY = this.geom.y;

      const onMove = (me: PointerEvent) => {
        if (!this.isDragging) return;
        const nx = Math.round(startX + (me.screenX - startScreenX));
        const ny = Math.round(startY + (me.screenY - startScreenY));
        this.geom.x = nx;
        this.geom.y = ny;
        this.scheduleGeometrySync({
          x: nx,
          y: ny,
          width: this.geom.width,
          height: this.geom.height,
          persist: false,
          resizing: true,
        });
      };

      const finish = () => {
        if (!this.isDragging) return;
        this.isDragging = false;
        anchor.removeEventListener('pointermove', onMove);
        anchor.removeEventListener('pointerup', finish);
        anchor.removeEventListener('pointercancel', finish);
        try {
          if (anchor.hasPointerCapture(e.pointerId)) {
            anchor.releasePointerCapture(e.pointerId);
          }
        } catch {
          // ignore
        }
        this.scheduleGeometrySync({
          x: this.geom.x,
          y: this.geom.y,
          width: this.geom.width,
          height: this.geom.height,
          persist: true,
          resizing: false,
        });
      };

      anchor.addEventListener('pointermove', onMove);
      anchor.addEventListener('pointerup', finish);
      anchor.addEventListener('pointercancel', finish);
    };

    this.topBarEl.addEventListener('pointerdown', (e) => {
      if ((e.target as HTMLElement | null)?.closest('button')) return;
      startDragMove(this.topBarEl, e);
    });

    // Resize edges & corner grip
    this.cardEl.querySelectorAll<HTMLElement>('[data-resize]').forEach((handle) => {
      const axis = handle.dataset.resize as ResizeAxis;
      handle.addEventListener('pointerdown', (e) => {
        if (!this.interactive || e.button !== 0) return;
        e.preventDefault();
        e.stopPropagation();
        this.isResizing = true;
        handle.setPointerCapture(e.pointerId);

        const startScreenX = e.screenX;
        const startScreenY = e.screenY;
        const startX = this.geom.x;
        const startY = this.geom.y;
        const startW = this.geom.width;
        const startH = this.geom.height;

        const onMove = (me: PointerEvent) => {
          if (!this.isResizing) return;
          const dx = Math.round(me.screenX - startScreenX);
          const dy = Math.round(me.screenY - startScreenY);

          let nx = startX;
          let nw = startW;
          let nh = startH;

          if (axis === 'right' || axis === 'corner') {
            nw = clamp(startW + dx, RADAR_MIN_SIZE, RADAR_MAX_SIZE);
          } else if (axis === 'left') {
            nw = clamp(startW - dx, RADAR_MIN_SIZE, RADAR_MAX_SIZE);
            nx = startX + (startW - nw);
          }

          if (axis === 'bottom' || axis === 'corner') {
            nh = clamp(startH + dy, RADAR_MIN_SIZE, RADAR_MAX_SIZE);
          }

          this.geom.x = nx;
          this.geom.y = startY;
          this.geom.width = nw;
          this.geom.height = nh;
          this.scheduleGeometrySync({
            x: nx,
            y: startY,
            width: nw,
            height: nh,
            persist: false,
            resizing: true,
          });
          this.scheduleDraw();
        };

        const finish = () => {
          if (!this.isResizing) return;
          this.isResizing = false;
          handle.removeEventListener('pointermove', onMove);
          handle.removeEventListener('pointerup', finish);
          handle.removeEventListener('pointercancel', finish);
          try {
            if (handle.hasPointerCapture(e.pointerId)) {
              handle.releasePointerCapture(e.pointerId);
            }
          } catch {
            // ignore
          }
          this.scheduleGeometrySync({
            x: this.geom.x,
            y: this.geom.y,
            width: this.geom.width,
            height: this.geom.height,
            persist: true,
            resizing: false,
          });
          this.scheduleDraw();
        };

        handle.addEventListener('pointermove', onMove);
        handle.addEventListener('pointerup', finish);
        handle.addEventListener('pointercancel', finish);
      });
    });
  }
}

function wrapSigned180(deg: number): number {
  let d = ((deg + 180) % 360 + 360) % 360 - 180;
  if (d <= -180) d += 360;
  return d;
}

function clamp(v: number, lo: number, hi: number): number {
  return Math.max(lo, Math.min(hi, v));
}

function escapeHtml(text: string): string {
  return text
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');
}
