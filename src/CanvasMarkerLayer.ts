import L from 'leaflet';
import { crystalText } from './crystals';
import {
  formatElevationShortTag,
  formatElevationTooltipPrefix,
  type ResolvedElevation,
} from './elevation';
import { getResolvedLocale, localizeDeferredReason, localizeMarkerName, t } from './i18n';
import { getMedallionMetallicStops, getVisualSpec, ITEM_VISUALS } from './markerVisuals';
import type { MarkerRecord } from './types';

export interface MarkerStack {
  key: string;
  latLng: L.LatLng;
  items: MarkerRecord[];
  rep: MarkerRecord;
  repElevation: ResolvedElevation;
  itemElevations: ResolvedElevation[];
  isCollected: boolean;
  isDeferred?: boolean;
  deferredReason?: string;
  firstPassword: string | null;
  priority: number;
  baseSize?: number;
  forceShowElevationBadge?: boolean;
}

export interface CanvasMarkerCallbacks {
  onSelectStack: (rep: MarkerRecord, siblings: MarkerRecord[]) => void;
  onQuickToggleCollected: (rep: MarkerRecord) => void;
  onQuickToggleDeferred?: (rep: MarkerRecord) => void;
  onClearSelection: () => void;
}

export interface PickedMarkerSpotlight {
  markerId: string;
  x: number;
  y: number;
  width: number;
  height: number;
  borderRadius: number;
  hasElevationBadge: boolean;
}

interface ScreenEntry {
  stack: MarkerStack;
  x: number;
  y: number;
  radius: number;
}

type SpriteState = 'normal' | 'collected' | 'selected' | 'hover';
type SpriteElevationBadge = 'none' | 'air' | 'high' | 'indoor' | 'low' | 'low_bl' | 'unknown';

interface BakedSprite {
  canvas: HTMLCanvasElement;
  lodSize: number;
  logicalTotal: number;
  lastFrame: number;
}

const GRID_CELL = 64;
const MAX_CANVAS_DPR = 2.0;
const MAX_SPRITE_CACHE_ENTRIES = 320;
const SPRITE_PAD = 16;

/**
 * Single-canvas hardware-accelerated marker renderer with pre-baked DPR sprite atlas
 * and O(1) spatial hash grid hit-testing. Eliminates 1,500+ DOM nodes and per-element CSS filters.
 */
export class CanvasMarkerLayer {
  private map: L.Map;
  private callbacks: CanvasMarkerCallbacks;
  private canvas: HTMLCanvasElement;
  private ctx: CanvasRenderingContext2D;
  private tooltipEl: HTMLDivElement;

  private stacks: MarkerStack[] = [];
  private selectedId: string | null = null;
  private selectedStackKey: string | null = null;
  private showElevationBadges = true;
  private hoveredKey: string | null = null;
  private hoverAnimStart = 0;
  private paused = false;

  private loadedImages = new Map<string, HTMLImageElement>();
  private spriteCache = new Map<string, BakedSprite>();
  private frame = 0;
  private overlayPillCache = new Map<string, { canvas: HTMLCanvasElement; logicalW: number; logicalH: number }>();
  private spriteLoadPromise: Promise<void>;

  private grid = new Map<number, ScreenEntry[]>();
  private screenEntries: ScreenEntry[] = [];
  private entryPool: ScreenEntry[] = [];
  private gridDirty = true;
  private rafId: number | null = null;
  private lastRenderMs = 0;
  private suppressClickUntil = 0;
  private cachedContainerRect: DOMRect | null = null;
  private lastTooltipKey: string | null = null;
  private lastTooltipText = '';

  constructor(map: L.Map, paneName: string, callbacks: CanvasMarkerCallbacks) {
    this.map = map;
    this.callbacks = callbacks;

    const pane = map.getPane(paneName) ?? map.createPane(paneName);
    this.canvas = document.createElement('canvas');
    this.canvas.className = 'sp-marker-canvas';
    this.canvas.style.position = 'absolute';
    this.canvas.style.top = '0';
    this.canvas.style.left = '0';
    this.canvas.style.pointerEvents = 'none';
    pane.appendChild(this.canvas);

    const ctx = this.canvas.getContext('2d');
    if (!ctx) throw new Error('Failed to initialize 2D context for CanvasMarkerLayer');
    this.ctx = ctx;

    // Recover transparently from WebView2 GPU process restarts / VRAM eviction under heavy 3D game load
    this.canvas.addEventListener('contextlost', (e) => {
      e.preventDefault();
      this.clearSpriteCache();
      this.canvas.width = 0;
      this.canvas.height = 0;
    });
    this.canvas.addEventListener('contextrestored', () => {
      this.clearSpriteCache();
      this.ensureNativeIconsHealthy();
      this.scheduleRedraw();
    });

    this.tooltipEl = document.createElement('div');
    this.tooltipEl.className = 'sp-canvas-tooltip';
    this.tooltipEl.hidden = true;
    map.getContainer().appendChild(this.tooltipEl);

    this.spriteLoadPromise = this.preloadAllNativeIcons();

    this.map.on('move zoom viewreset resize', this.scheduleRedraw);
    this.map.on('movestart zoomstart', this.handleMapMoveStart);
    this.map.on('resize', () => {
      this.cachedContainerRect = null;
    });
    window.addEventListener('resize', () => {
      this.cachedContainerRect = null;
    });
    this.bindPointerEvents();
  }

  private readonly handleMapMoveStart = (): void => {
    if (this.hoveredKey !== null) {
      this.hoveredKey = null;
      this.map.getContainer().style.cursor = '';
    }
    this.hideTooltip();
  };

  private preloadAllNativeIcons(): Promise<void> {
    const uniqueUrls = new Set<string>();
    for (const spec of Object.values(ITEM_VISUALS)) {
      uniqueUrls.add(spec.iconUrl);
    }

    const tasks: Promise<void>[] = [];
    for (const url of uniqueUrls) {
      tasks.push(this.loadSingleNativeIcon(url));
    }
    return Promise.all(tasks).then(() => {
      this.scheduleRedraw();
    });
  }

  private loadSingleNativeIcon(url: string): Promise<void> {
    return new Promise<void>((resolve) => {
      const img = new Image();
      img.decoding = 'async';
      img.onload = () => {
        this.loadedImages.set(url, img);
        this.clearSpriteCacheForUrl(url);
        this.scheduleRedraw();
        resolve();
      };
      img.onerror = () => {
        resolve();
      };
      img.src = url;
    });
  }

  private clearSpriteCacheForUrl(url: string): void {
    if (this.spriteCache.size === 0) return;
    for (const [key, { canvas }] of this.spriteCache) {
      const colonIdx = key.indexOf(':');
      const itemId = colonIdx > 0 ? key.slice(0, colonIdx) : key;
      if (getVisualSpec(itemId).iconUrl === url) {
        canvas.width = 0;
        canvas.height = 0;
        this.spriteCache.delete(key);
      }
    }
  }

  private ensureNativeIconsHealthy(): void {
    const uniqueUrls = new Set<string>();
    for (const spec of Object.values(ITEM_VISUALS)) {
      uniqueUrls.add(spec.iconUrl);
    }
    for (const url of uniqueUrls) {
      const existing = this.loadedImages.get(url);
      if (!existing || !existing.complete || existing.naturalWidth === 0) {
        this.loadedImages.delete(url);
        void this.loadSingleNativeIcon(url);
      }
    }
  }

  public waitForSpritesReady(): Promise<void> {
    return this.spriteLoadPromise;
  }

  public getLoadedIconCount(): number {
    return this.loadedImages.size;
  }

  public getLastRenderMs(): number {
    return this.lastRenderMs;
  }

  public bakeSpriteForAudit(
    itemId: string,
    state: SpriteState,
    drawSize: number,
    badgeKey: SpriteElevationBadge,
  ): HTMLCanvasElement {
    return this.getOrBakeSprite(itemId, state, drawSize, badgeKey).canvas;
  }

  public redrawSyncForBenchmark(): number {
    this.renderNow();
    return this.lastRenderMs;
  }

  public suppressNextClick(): void {
    this.suppressClickUntil = performance.now() + 120;
  }

  public setPaused(paused: boolean): void {
    if (this.paused === paused) {
      if (!paused && this.canvas.width <= 2) {
        this.scheduleRedraw();
      }
      return;
    }
    this.paused = paused;
    if (paused) {
      if (this.rafId !== null) {
        cancelAnimationFrame(this.rafId);
        this.rafId = null;
      }
      this.hideTooltip();
      // Keep the lightweight (~2.5 MB) baked sprite atlas & canvas backing store warm across
      // pill peeks so reopening via Alt+M renders full markers on frame 0 with zero blink/re-bake.
    } else {
      this.cachedContainerRect = null;
      this.ensureNativeIconsHealthy();
      this.scheduleRedraw();
    }
  }

  private recomputeSelectedStackKey(): void {
    const id = this.selectedId;
    if (id === null) {
      this.selectedStackKey = null;
      return;
    }
    for (let i = 0; i < this.stacks.length; i++) {
      const st = this.stacks[i];
      if (st.rep.id === id || (st.items.length > 1 && st.items.some((x) => x.id === id))) {
        this.selectedStackKey = st.key;
        return;
      }
    }
    this.selectedStackKey = null;
  }

  /** O(1) selection highlight update without re-filtering or re-clustering 1,629 markers. */
  public setSelectedId(selectedId: string | null): void {
    if (this.selectedId === selectedId) return;
    this.selectedId = selectedId;
    this.recomputeSelectedStackKey();
    if (!this.paused) {
      this.renderNow();
    }
  }

  public setData(
    stacks: MarkerStack[],
    selectedId: string | null,
    showElevationBadges = true,
  ): void {
    // Auto-heal stale paused state whenever the visible map window receives a data/filter update
    if (this.paused && document.visibilityState === 'visible') {
      const sz = this.map.getSize();
      if (sz.x > 100 && sz.y > 100) {
        this.paused = false;
        this.ensureNativeIconsHealthy();
      }
    }
    // Sort once by z-priority so higher-priority items (safes/gold chests/selected) render on top
    this.stacks = stacks.sort((a, b) => a.priority - b.priority);
    this.selectedId = selectedId;
    this.recomputeSelectedStackKey();
    this.showElevationBadges = showElevationBadges;
    if (this.entryPool.length > this.stacks.length + 256) {
      this.entryPool.length = this.stacks.length;
    }
    this.renderNow();
  }

  public scheduleRedraw = (): void => {
    if (this.paused || this.rafId !== null) return;
    this.rafId = requestAnimationFrame(() => {
      this.rafId = null;
      this.renderNow();
    });
  };

  private getZoomScale(): number {
    const z = this.map.getZoom();
    return Math.max(0.66, Math.min(1.14, Math.pow(1.14, z)));
  }

  private clearSpriteCache(): void {
    for (const { canvas: cv } of this.spriteCache.values()) {
      cv.width = 0;
      cv.height = 0;
    }
    this.spriteCache.clear();
    for (const entry of this.overlayPillCache.values()) {
      entry.canvas.width = 0;
      entry.canvas.height = 0;
    }
    this.overlayPillCache.clear();
  }

  private getOrBakeOverlayPill(
    kind: 'stack' | 'pwd' | 'clock',
    text: string,
    dpr: number,
  ): { canvas: HTMLCanvasElement; logicalW: number; logicalH: number } {
    const key = `${kind}:${text}:${dpr}`;
    const cached = this.overlayPillCache.get(key);
    if (cached && cached.canvas.width > 0) return cached;

    if (this.overlayPillCache.size >= 192) {
      let evicted = 0;
      for (const [k, v] of this.overlayPillCache) {
        v.canvas.width = 0;
        v.canvas.height = 0;
        this.overlayPillCache.delete(k);
        if (++evicted >= 48) break;
      }
    }

    const pad = 2;
    let logicalW: number;
    let logicalH: number;
    const off = document.createElement('canvas');

    if (kind === 'clock') {
      const br = Number(text) || 6;
      const d = Math.ceil((br + 1.5 + pad) * 2);
      logicalW = d;
      logicalH = d;
      off.width = Math.ceil(logicalW * dpr);
      off.height = Math.ceil(logicalH * dpr);
      const c = off.getContext('2d')!;
      c.scale(dpr, dpr);
      const cx = logicalW / 2;
      const cy = logicalH / 2;
      c.beginPath();
      c.arc(cx, cy, br + 1.1, 0, Math.PI * 2);
      c.fillStyle = 'rgba(5, 8, 15, 0.94)';
      c.fill();
      c.beginPath();
      c.arc(cx, cy, br, 0, Math.PI * 2);
      c.fillStyle = '#f59e0b';
      c.fill();
      c.beginPath();
      c.moveTo(cx, cy - br * 0.54);
      c.lineTo(cx, cy);
      c.lineTo(cx + br * 0.42, cy + br * 0.24);
      c.strokeStyle = '#0e1015';
      c.lineWidth = 1.55;
      c.lineCap = 'round';
      c.lineJoin = 'round';
      c.stroke();
    } else if (kind === 'stack') {
      const pw = text.length > 2 ? 22 : 18;
      const ph = 14.5;
      logicalW = Math.ceil(pw + pad * 2);
      logicalH = Math.ceil(ph + pad * 2);
      off.width = Math.ceil(logicalW * dpr);
      off.height = Math.ceil(logicalH * dpr);
      const c = off.getContext('2d')!;
      c.scale(dpr, dpr);
      drawRoundedPill(c, pad, pad, pw, ph, '#141821', 'rgba(226, 232, 240, 0.34)', 1.1);
      c.font = '700 9.5px "Segoe UI", "Microsoft YaHei", sans-serif';
      c.fillStyle = '#f1f5f9';
      c.textAlign = 'center';
      c.textBaseline = 'middle';
      c.fillText(text, pad + pw / 2, pad + ph / 2 + 0.5);
    } else {
      const pw = 36;
      const ph = 15;
      logicalW = Math.ceil(pw + pad * 2);
      logicalH = Math.ceil(ph + pad * 2);
      off.width = Math.ceil(logicalW * dpr);
      off.height = Math.ceil(logicalH * dpr);
      const c = off.getContext('2d')!;
      c.scale(dpr, dpr);
      drawRoundedPill(c, pad, pad, pw, ph, '#991b1b', 'rgba(254, 226, 226, 0.32)', 1.0);
      c.font = '700 10px ui-monospace, "Cascadia Code", Consolas, monospace';
      c.fillStyle = '#fef2f2';
      c.textAlign = 'center';
      c.textBaseline = 'middle';
      c.fillText(text, pad + pw / 2, pad + ph / 2 + 0.5);
    }

    const res = { canvas: off, logicalW, logicalH };
    this.overlayPillCache.set(key, res);
    return res;
  }

  private getOrBakeSprite(
    itemId: string,
    state: SpriteState,
    drawSize: number,
    badgeKey: SpriteElevationBadge,
    dpr = Math.min(window.devicePixelRatio || 1, MAX_CANVAS_DPR),
  ): BakedSprite {
    // 2 fixed LOD tiers (32px / 44px) prevent mid-zoom sprite cache thrashing & re-bake stalls
    // across the entire zoom range while remaining razor-sharp at up to 2x DPR.
    const lodSize = drawSize <= 33 ? 32 : 44;
    const total = lodSize + SPRITE_PAD * 2;
    const key = `${itemId}:${state}:${badgeKey}:${lodSize}:${dpr}`;
    const existing = this.spriteCache.get(key);
    if (existing && existing.canvas.width > 0 && existing.canvas.height > 0) {
      // Identical items share a sprite. Touch the LRU once per frame, not once per marker.
      if (existing.lastFrame !== this.frame) {
        existing.lastFrame = this.frame;
        this.spriteCache.delete(key);
        this.spriteCache.set(key, existing);
      }
      return existing;
    }

    // True LRU eviction (evict oldest 48 entries instead of nuking the entire cache mid-zoom)
    if (this.spriteCache.size >= MAX_SPRITE_CACHE_ENTRIES) {
      let evicted = 0;
      for (const [oldKey, { canvas: oldCanvas }] of this.spriteCache) {
        oldCanvas.width = 0;
        oldCanvas.height = 0;
        this.spriteCache.delete(oldKey);
        evicted += 1;
        if (evicted >= 48) break;
      }
    }

    const vis = getVisualSpec(itemId);
    const off = document.createElement('canvas');
    off.width = Math.ceil(total * dpr);
    off.height = Math.ceil(total * dpr);
    const c = off.getContext('2d')!;
    c.scale(dpr, dpr);
    c.imageSmoothingEnabled = true;
    c.imageSmoothingQuality = 'high';

    const cx = total / 2;
    const cy = total / 2;
    const r = lodSize / 2 - 1.2;
    const rimWidth =
      state === 'selected'
        ? Math.max(2.3, lodSize * 0.06)
        : Math.max(1.75, Math.min(2.6, lodSize * 0.05));
    const innerR = Math.max(4, r - rimWidth * 0.72);

    c.save();
    if (state === 'collected') {
      c.globalAlpha = 0.44;
    }

    // 1. Grounding drop shadow or crisp selection/hover halo
    c.save();
    if (state === 'selected') {
      c.shadowColor = 'rgba(96, 165, 250, 0.85)';
      c.shadowBlur = 10;
    } else if (state === 'hover') {
      c.shadowColor = vis.glowColor;
      c.shadowBlur = 7;
    } else if (badgeKey === 'air') {
      c.shadowColor = 'rgba(2, 5, 11, 0.85)';
      c.shadowBlur = 6.5;
      c.shadowOffsetY = 3.0;
    } else {
      c.shadowColor = 'rgba(2, 5, 11, 0.80)';
      c.shadowBlur = 5.0;
      c.shadowOffsetY = 1.8;
    }
    c.beginPath();
    c.arc(cx, cy, r, 0, Math.PI * 2);
    c.fillStyle = '#0e1118';
    c.fill();
    c.restore();

    // 2. Crisp dark outer collar so overlapping map pins separate cleanly
    c.beginPath();
    c.arc(cx, cy, r + 0.65, 0, Math.PI * 2);
    c.lineWidth = 1.3;
    c.strokeStyle = 'rgba(5, 8, 15, 0.94)';
    c.stroke();

    // 3. Full-bleed circular-clipped painted collectible artwork
    const img = this.loadedImages.get(vis.iconUrl);
    c.save();
    c.beginPath();
    c.arc(cx, cy, innerR, 0, Math.PI * 2);
    c.clip();

    if (img && img.naturalWidth > 0) {
      c.drawImage(img, cx - innerR, cy - innerR, innerR * 2, innerR * 2);
    } else {
      const fallbackBg = c.createRadialGradient(
        cx - innerR * 0.25,
        cy - innerR * 0.25,
        innerR * 0.1,
        cx,
        cy,
        innerR,
      );
      fallbackBg.addColorStop(0, '#222836');
      fallbackBg.addColorStop(1, '#10131a');
      c.fillStyle = fallbackBg;
      c.fillRect(cx - innerR, cy - innerR, innerR * 2, innerR * 2);
      c.beginPath();
      c.arc(cx, cy, innerR * 0.36, 0, Math.PI * 2);
      c.fillStyle = vis.ringColor;
      c.fill();
    }

    // 4. Subtle inner groove vignette
    const groove = c.createRadialGradient(cx, cy, innerR * 0.74, cx, cy, innerR);
    groove.addColorStop(0, 'rgba(0, 0, 0, 0)');
    groove.addColorStop(0.76, 'rgba(5, 9, 18, 0.14)');
    groove.addColorStop(1, 'rgba(3, 6, 12, 0.68)');
    c.fillStyle = groove;
    c.fillRect(cx - innerR, cy - innerR, innerR * 2, innerR * 2);
    c.restore();

    // 5. Clean rim (cool blue highlight when selected, semantic category rim otherwise)
    const rimStops = getMedallionMetallicStops(state === 'selected' ? '#93c5fd' : vis.ringColor);
    const rimGrad = c.createLinearGradient(cx - r, cy - r, cx + r, cy + r);
    rimGrad.addColorStop(0, rimStops.hi);
    rimGrad.addColorStop(0.45, rimStops.mid);
    rimGrad.addColorStop(1, rimStops.lo);
    c.beginPath();
    c.arc(cx, cy, r - 0.55, 0, Math.PI * 2);
    c.lineWidth = rimWidth;
    c.strokeStyle = rimGrad;
    c.stroke();

    // 6. Elevation indicator ornament (12:00 crown, 6:00/7:30 pendant, 10:30 arch/question seal)
    if (badgeKey !== 'none') {
      c.save();
      c.globalAlpha = state === 'collected' ? 0.65 : 1.0;
      drawSchemeAElevationOrnament(c, cx, cy, r, lodSize, badgeKey);
      c.restore();
    }

    // 7. Checkmark seal for collected items
    if (state === 'collected') {
      c.globalAlpha = 0.94;
      const bx = cx + r * 0.58;
      const by = cy + r * 0.58;
      c.beginPath();
      c.arc(bx, by, 5.4, 0, Math.PI * 2);
      c.fillStyle = '#122920';
      c.fill();
      c.lineWidth = 1.2;
      c.strokeStyle = '#34d399';
      c.stroke();

      c.beginPath();
      c.moveTo(bx - 2.4, by + 0.1);
      c.lineTo(bx - 0.5, by + 2.0);
      c.lineTo(bx + 2.7, by - 1.9);
      c.lineWidth = 1.5;
      c.lineCap = 'round';
      c.lineJoin = 'round';
      c.strokeStyle = '#d1fae5';
      c.stroke();
    }

    c.restore();
    const baked = { canvas: off, lodSize, logicalTotal: total, lastFrame: this.frame };
    this.spriteCache.set(key, baked);
    return baked;
  }

  public renderNow(): void {
    if (this.paused) return;
    if (!(this.map as unknown as { _loaded?: boolean })._loaded) return;
    const t0 = performance.now();
    const size = this.map.getSize();
    if (size.x <= 0 || size.y <= 0) return;
    this.frame++;

    const dpr = Math.min(window.devicePixelRatio || 1, MAX_CANVAS_DPR);
    const targetW = Math.ceil(size.x * dpr);
    const targetH = Math.ceil(size.y * dpr);
    if (this.canvas.width !== targetW || this.canvas.height !== targetH) {
      this.canvas.width = targetW;
      this.canvas.height = targetH;
      this.canvas.style.width = `${size.x}px`;
      this.canvas.style.height = `${size.y}px`;
    }

    const topLeft = this.map.containerPointToLayerPoint([0, 0]);
    L.DomUtil.setPosition(this.canvas, topLeft);

    const ctx = this.ctx;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, size.x, size.y);

    this.screenEntries.length = 0;
    this.gridDirty = true;
    const zScale = this.getZoomScale();
    const margin = 56;
    let deferredHover: { entry: ScreenEntry; drawSize: number } | null = null;
    let deferredSelected: { entry: ScreenEntry; drawSize: number } | null = null;

    // Leaflet rounds container points. Sampling a second point to infer scale
    // magnifies that rounding into a multi-pixel error near the far map edge.
    const p0 = this.map.latLngToContainerPoint([0, 0]);
    const ox = p0.x;
    const oy = p0.y;
    const sx = L.CRS.Simple.scale(this.map.getZoom());
    const sy = -sx;
    const minX = -margin;
    const maxX = size.x + margin;
    const minY = -margin;
    const maxY = size.y + margin;

    let entryIdx = 0;
    const pool = this.entryPool;
    const selKey = this.selectedStackKey;
    const hovKey = this.hoveredKey;

    for (let i = 0; i < this.stacks.length; i++) {
      const st = this.stacks[i];
      const px = ox + st.latLng.lng * sx;
      const py = oy + st.latLng.lat * sy;
      if (px < minX || px > maxX || py < minY || py > maxY) {
        continue;
      }

      const baseSize = st.baseSize ?? getVisualSpec(st.rep.itemId).baseSize;
      const isSelected = selKey !== null && st.key === selKey;
      const isHovered = hovKey !== null && st.key === hovKey;
      const hoverEase = isHovered
        ? easeOutBezier(Math.min(1, (t0 - this.hoverAnimStart) / 145))
        : 0;
      const drawSize =
        baseSize * zScale * (isSelected ? 1.15 : isHovered ? 1.0 + 0.12 * hoverEase : 1.0);
      const radius = Math.max(14, drawSize * 0.54);
      let entry = pool[entryIdx];
      if (entry) {
        entry.stack = st;
        entry.x = px;
        entry.y = py;
        entry.radius = radius;
      } else {
        entry = { stack: st, x: px, y: py, radius };
        pool[entryIdx] = entry;
      }
      entryIdx++;
      this.screenEntries.push(entry);

      if (isSelected) {
        deferredSelected = { entry, drawSize };
        continue;
      }
      if (isHovered) {
        deferredHover = { entry, drawSize };
        continue;
      }

      this.drawEntry(ctx, entry, drawSize, st.isCollected ? 'collected' : 'normal', dpr);
    }

    if (deferredHover) {
      this.drawEntry(ctx, deferredHover.entry, deferredHover.drawSize, 'hover', dpr);
    }
    if (deferredSelected) {
      this.drawEntry(ctx, deferredSelected.entry, deferredSelected.drawSize, 'selected', dpr);
    }

    if (this.hoveredKey && t0 - this.hoverAnimStart < 155) {
      this.scheduleRedraw();
    }

    this.lastRenderMs = performance.now() - t0;
  }

  private drawEntry(
    ctx: CanvasRenderingContext2D,
    entry: ScreenEntry,
    drawSize: number,
    state: SpriteState,
    dpr: number,
  ): void {
    const st = entry.stack;
    let badgeKey: SpriteElevationBadge = 'none';
    if ((this.showElevationBadges || st.forceShowElevationBadge) && st.repElevation.level !== 'ground') {
      badgeKey =
        st.repElevation.level === 'low' && st.firstPassword ? 'low_bl' : st.repElevation.level;
    }
    const { canvas: sprite, lodSize, logicalTotal } = this.getOrBakeSprite(
      st.rep.itemId,
      state,
      drawSize,
      badgeKey,
      dpr,
    );
    const scaledTotal = logicalTotal * (drawSize / lodSize);
    ctx.drawImage(
      sprite,
      entry.x - scaledTotal / 2,
      entry.y - scaledTotal / 2,
      scaledTotal,
      scaledTotal,
    );

    const half = drawSize / 2;

    // Pre-baked offscreen sprites for deferred clock, stack count (×N), and 4-digit passcode pills:
    // eliminates per-marker ctx.font re-parsing, ctx.fillText, and path rasterization inside 60fps renderNow!
    if (st.isDeferred && !st.isCollected) {
      const br = Math.round(Math.max(5.2, Math.min(7.0, drawSize * 0.18)) * 2) / 2;
      const pill = this.getOrBakeOverlayPill('clock', String(br), dpr);
      const bx = entry.x + half * 0.62;
      const by = entry.y + half * 0.62;
      ctx.drawImage(pill.canvas, bx - pill.logicalW / 2, by - pill.logicalH / 2, pill.logicalW, pill.logicalH);
    }

    if (st.items.length > 1) {
      const pill = this.getOrBakeOverlayPill('stack', `×${st.items.length}`, dpr);
      const bx = entry.x + half * 0.70;
      const by = entry.y - half * 0.70;
      ctx.drawImage(pill.canvas, bx - pill.logicalW / 2, by - pill.logicalH / 2, pill.logicalW, pill.logicalH);
    }

    if (st.firstPassword) {
      const pill = this.getOrBakeOverlayPill('pwd', st.firstPassword, dpr);
      ctx.drawImage(
        pill.canvas,
        entry.x - pill.logicalW / 2,
        entry.y + half - 1,
        pill.logicalW,
        pill.logicalH,
      );
    }
  }

  private insertGrid(entry: ScreenEntry): void {
    const gx = Math.floor(entry.x / GRID_CELL);
    const gy = Math.floor(entry.y / GRID_CELL);
    const key = ((gx + 2048) << 12) | (gy + 2048);
    const bucket = this.grid.get(key);
    if (bucket) {
      bucket.push(entry);
    } else {
      this.grid.set(key, [entry]);
    }
  }

  private ensureHitGrid(): void {
    if (!this.gridDirty) return;
    this.grid.clear();
    for (let i = 0; i < this.screenEntries.length; i++) {
      this.insertGrid(this.screenEntries[i]);
    }
    this.gridDirty = false;
  }

  private hitTest(clientX: number, clientY: number): ScreenEntry | null {
    this.ensureHitGrid();
    if (!this.cachedContainerRect) {
      this.cachedContainerRect = this.map.getContainer().getBoundingClientRect();
    }
    const rect = this.cachedContainerRect;
    const x = clientX - rect.left;
    const y = clientY - rect.top;
    const gx = Math.floor(x / GRID_CELL);
    const gy = Math.floor(y / GRID_CELL);

    let best: ScreenEntry | null = null;
    let bestScore = Infinity;

    for (let dy = -1; dy <= 1; dy++) {
      for (let dx = -1; dx <= 1; dx++) {
        const key = ((gx + dx + 2048) << 12) | (gy + dy + 2048);
        const bucket = this.grid.get(key);
        if (!bucket) continue;
        for (let i = bucket.length - 1; i >= 0; i--) {
          const entry = bucket[i];
          const hitR = entry.radius + 3;
          const dxPx = entry.x - x;
          const dyPx = entry.y - y;
          const distSq = dxPx * dxPx + dyPx * dyPx;
          if (distSq <= hitR * hitR) {
            const score = Math.sqrt(distSq) - entry.stack.priority * 0.015;
            if (score < bestScore) {
              bestScore = score;
              best = entry;
            }
          }
        }
      }
    }
    return best;
  }

  private isEventOverUiOverlay(target: EventTarget | null): boolean {
    if (!(target instanceof Element)) return false;
    return Boolean(target.closest('.sp-sewer-entry, .sp-canvas-tooltip'));
  }

  private bindPointerEvents(): void {
    const container = this.map.getContainer();

    container.addEventListener('mousemove', (e) => {
      if (this.paused || this.isEventOverUiOverlay(e.target)) {
        if (this.hoveredKey) {
          this.hoveredKey = null;
          container.style.cursor = '';
          this.hideTooltip();
          this.scheduleRedraw();
        }
        return;
      }

      const hit = this.hitTest(e.clientX, e.clientY);
      const nextKey = hit?.stack.key ?? null;
      if (nextKey !== this.hoveredKey) {
        this.hoveredKey = nextKey;
        this.hoverAnimStart = performance.now();
        container.style.cursor = hit ? 'pointer' : '';
        this.scheduleRedraw();
        if (hit) {
          this.showTooltip(hit);
        } else {
          this.hideTooltip();
        }
      } else if (hit && this.tooltipEl.hidden) {
        this.showTooltip(hit);
      }
    });

    container.addEventListener('mouseleave', () => {
      if (this.hoveredKey) {
        this.hoveredKey = null;
        container.style.cursor = '';
        this.hideTooltip();
        this.scheduleRedraw();
      }
    });

    container.addEventListener('click', (e) => {
      if (
        this.paused ||
        e.shiftKey ||
        performance.now() < this.suppressClickUntil ||
        this.isEventOverUiOverlay(e.target)
      ) {
        return;
      }
      const hit = this.hitTest(e.clientX, e.clientY);
      if (hit) {
        this.callbacks.onSelectStack(hit.stack.rep, hit.stack.items);
      } else if (this.selectedId) {
        this.callbacks.onClearSelection();
      }
    });

    container.addEventListener('contextmenu', (e) => {
      if (this.paused || this.isEventOverUiOverlay(e.target)) return;
      const hit = this.hitTest(e.clientX, e.clientY);
      if (hit) {
        e.preventDefault();
        e.stopPropagation();
        if (e.altKey && this.callbacks.onQuickToggleDeferred) {
          this.callbacks.onQuickToggleDeferred(hit.stack.rep);
        } else {
          this.callbacks.onQuickToggleCollected(hit.stack.rep);
        }
      }
    });
  }

  private showTooltip(entry: ScreenEntry): void {
    const { items, rep, repElevation, itemElevations, isDeferred, deferredReason } = entry.stack;
    const loc = getResolvedLocale();
    const locReason = deferredReason ? localizeDeferredReason(deferredReason, loc) : '';
    const deferTag = isDeferred
      ? ` · ${t('detail.deferredTag')}${locReason ? `(${locReason})` : ''}`
      : '';
    const repLabel = localizeMarkerName(
      rep.title ? `${rep.name} · ${rep.title}` : rep.name,
      rep.itemId,
      rep.resolvedRegion,
      loc,
      rep.title,
    );
    const text =
      items.length > 1
        ? `${t('map.tooltipStackMore', { count: items.length })} ${items
            .slice(0, 3)
            .map((x, idx) => {
              const ev = itemElevations[idx] ?? repElevation;
              const nm = localizeMarkerName(x.title || x.name, x.itemId, x.resolvedRegion, loc, x.title);
              return `[${formatElevationShortTag(ev)}] ${nm} · ${crystalText(x)}`;
            })
            .join(' / ')}`
        : `[${formatElevationTooltipPrefix(repElevation)}] ${repLabel}${deferTag} · ${crystalText(rep)} (${entry.stack.isCollected ? t('map.tooltipRightClickUncollect') : t('map.tooltipRightClickCollect')} / ${t('map.tooltipAltDefer')})`;
    const wasHidden = this.tooltipEl.hidden;
    if (this.lastTooltipKey === entry.stack.key && this.lastTooltipText === text && !wasHidden) {
      return;
    }
    this.lastTooltipKey = entry.stack.key;
    this.lastTooltipText = text;
    if (this.tooltipEl.textContent !== text) {
      this.tooltipEl.textContent = text;
    }
    this.tooltipEl.hidden = false;

    const mapSize = this.map.getSize();
    const tipW = this.tooltipEl.offsetWidth || 160;
    const tipH = this.tooltipEl.offsetHeight || 30;
    const halfW = tipW / 2;
    const pad = 10;

    // Clamp horizontally inside map container so edge markers never clip tooltip text
    const clampedX = Math.max(halfW + pad, Math.min(mapSize.x - halfW - pad, entry.x));
    const aboveTop = entry.y - entry.radius - 10;
    const placeBelow = aboveTop - tipH < pad;
    this.tooltipEl.classList.toggle('is-below', placeBelow);

    if (placeBelow) {
      const belowTop = Math.min(mapSize.y - tipH - pad, entry.y + entry.radius + 10);
      this.tooltipEl.style.top = `${Math.round(Math.max(pad, belowTop))}px`;
    } else {
      this.tooltipEl.style.top = `${Math.round(aboveTop)}px`;
    }
    this.tooltipEl.style.left = `${Math.round(clampedX)}px`;

    if (wasHidden) {
      this.tooltipEl.classList.remove('is-visible');
      this.tooltipEl.classList.add('is-visible');
    }
  }

  public pickVisibleMarkerSpotlight(opts: {
    preferElevationBadge?: boolean;
    requireElevationBadge?: boolean;
    avoidLeftPx?: number;
    excludeMarkerIds?: ReadonlySet<string>;
  } = {}): PickedMarkerSpotlight | null {
    if (this.screenEntries.length === 0) return null;
    const containerRect = this.map.getContainer().getBoundingClientRect();
    const cw = containerRect.width;
    const ch = containerRect.height;
    if (cw <= 0 || ch <= 0) return null;

    const minX = Math.min(cw * 0.45, Math.max(40, (opts.avoidLeftPx ?? 0) + 34));
    const maxX = cw - 40;
    const minY = 52;
    const maxY = ch - 52;
    if (minX >= maxX || minY >= maxY) return null;

    const idealX = minX + (maxX - minX) * 0.48;
    const idealY = minY + (maxY - minY) * 0.46;
    const maxCenterDist = Math.max(1, Math.hypot((maxX - minX) * 0.5, (maxY - minY) * 0.5));

    let bestEntry: ScreenEntry | null = null;
    let bestScore = -Infinity;

    for (let i = 0; i < this.screenEntries.length; i++) {
      const e = this.screenEntries[i];
      if (e.x < minX || e.x > maxX || e.y < minY || e.y > maxY) continue;

      const st = e.stack;
      const hasElev =
        (this.showElevationBadges || Boolean(st.forceShowElevationBadge)) &&
        st.repElevation.level !== 'ground';
      if (opts.requireElevationBadge && !hasElev) continue;

      // Measure isolation so the circular spotlight frames ONLY this marker cleanly
      let nearestDist = Infinity;
      for (let j = 0; j < this.screenEntries.length; j++) {
        if (i === j) continue;
        const other = this.screenEntries[j];
        const d = Math.hypot(e.x - other.x, e.y - other.y);
        if (d < nearestDist) nearestDist = d;
      }

      let score = 0;
      if (!st.isCollected) score += 35;
      if (opts.preferElevationBadge) {
        score += hasElev ? 60 : -15;
        if (st.repElevation.level === 'high' || st.repElevation.level === 'air' || st.repElevation.level === 'indoor') {
          score += 12;
        }
      } else {
        score += st.items.length === 1 ? 10 : 0;
      }
      if (opts.excludeMarkerIds?.has(st.rep.id)) {
        score -= 48;
      }
      // Prefer clearly separated single markers so spotlight never swallows a neighbor
      const clearRadius = e.radius * 2 + 16;
      if (nearestDist >= clearRadius + 24) {
        score += 36;
      } else if (nearestDist >= clearRadius) {
        score += 20;
      } else {
        score -= (clearRadius - nearestDist) * 1.4;
      }
      // Gentle bias toward the comfortable center of the unobstructed map region
      const centerNorm = Math.hypot(e.x - idealX, e.y - idealY) / maxCenterDist;
      score -= centerNorm * 18;

      if (score > bestScore) {
        bestScore = score;
        bestEntry = e;
      }
    }

    if (!bestEntry) return null;
    return this.buildSpotlightForEntry(bestEntry, containerRect);
  }

  public getMarkerSpotlightById(
    markerId: string,
    opts: { avoidLeftPx?: number; allowEdge?: boolean } = {},
  ): PickedMarkerSpotlight | null {
    if (this.screenEntries.length === 0) return null;
    const containerRect = this.map.getContainer().getBoundingClientRect();
    const cw = containerRect.width;
    const ch = containerRect.height;
    if (cw <= 0 || ch <= 0) return null;

    const minX = opts.allowEdge ? 8 : Math.min(cw * 0.45, Math.max(24, (opts.avoidLeftPx ?? 0) + 20));
    const maxX = opts.allowEdge ? cw - 8 : cw - 24;
    const minY = opts.allowEdge ? 8 : 32;
    const maxY = opts.allowEdge ? ch - 8 : ch - 32;

    const entry = this.screenEntries.find(
      (e) =>
        e.stack.rep.id === markerId || e.stack.items.some((item) => item.id === markerId),
    );
    if (!entry) return null;
    if (entry.x < minX || entry.x > maxX || entry.y < minY || entry.y > maxY) {
      return null;
    }
    return this.buildSpotlightForEntry(entry, containerRect);
  }

  private buildSpotlightForEntry(
    entry: ScreenEntry,
    containerRect: DOMRect,
  ): PickedMarkerSpotlight {
    const hasElev =
      (this.showElevationBadges || Boolean(entry.stack.forceShowElevationBadge)) &&
      entry.stack.repElevation.level !== 'ground';
    const hasDeferred = Boolean(entry.stack.isDeferred && !entry.stack.isCollected);
    const hasExtraCorner = hasElev || hasDeferred || entry.stack.items.length > 1;
    const padRadius = Math.ceil(entry.radius + (hasExtraCorner ? 6 : 3));
    const diam = padRadius * 2;
    const vx = containerRect.left + entry.x;
    const vy = containerRect.top + entry.y;

    return {
      markerId: entry.stack.rep.id,
      x: Math.round(vx - padRadius),
      y: Math.round(vy - padRadius),
      width: diam,
      height: diam,
      borderRadius: padRadius,
      hasElevationBadge: hasElev,
    };
  }

  private hideTooltip(): void {
    this.lastTooltipKey = null;
    if (!this.tooltipEl.hidden) {
      this.tooltipEl.classList.remove('is-visible');
      this.tooltipEl.hidden = true;
    }
  }
}

/** Fast smooth approximation of cubic-bezier(0.22, 1, 0.36, 1) for marker hover scale */
function easeOutBezier(t: number): number {
  if (t <= 0) return 0;
  if (t >= 1) return 1;
  const inv = 1 - t;
  return 1 - inv * inv * inv;
}

function drawRoundedPill(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  w: number,
  h: number,
  fill: string,
  stroke: string,
  lineWidth: number,
): void {
  const r = h / 2;
  ctx.beginPath();
  ctx.moveTo(x + r, y);
  ctx.lineTo(x + w - r, y);
  ctx.arcTo(x + w, y, x + w, y + r, r);
  ctx.arcTo(x + w, y + h, x + w - r, y + h, r);
  ctx.lineTo(x + r, y + h);
  ctx.arcTo(x, y + h, x, y + r, r);
  ctx.arcTo(x, y, x + r, y, r);
  ctx.closePath();
  ctx.fillStyle = fill;
  ctx.fill();
  ctx.lineWidth = lineWidth;
  ctx.strokeStyle = stroke;
  ctx.stroke();
}

/** Scheme A Victorian metallic rim ornaments baked directly into offscreen DPR medallion sprites */
function drawSchemeAElevationOrnament(
  c: CanvasRenderingContext2D,
  cx: number,
  cy: number,
  r: number,
  quantized: number,
  badgeKey: SpriteElevationBadge,
): void {
  const s = Math.max(0.82, Math.min(1.18, quantized / 34));

  if (badgeKey === 'high') {
    // 12:00 North-Pole sculpted warm champagne-gold ascending crown
    const yRim = cy - r;
    const tipY = yRim - 5.9 * s;
    const wingY = yRim + 1.3 * s;
    const notchY = yRim - 1.1 * s;
    const wingX = 6.1 * s;

    c.beginPath();
    c.moveTo(cx, tipY);
    c.lineTo(cx + wingX, wingY);
    c.lineTo(cx, notchY);
    c.lineTo(cx - wingX, wingY);
    c.closePath();

    c.lineJoin = 'round';
    c.lineWidth = 2.6 * s;
    c.strokeStyle = 'rgba(5, 8, 15, 0.96)';
    c.stroke();

    const grad = c.createLinearGradient(cx, tipY, cx, wingY);
    grad.addColorStop(0, '#fff7df');
    grad.addColorStop(0.45, '#ecc165');
    grad.addColorStop(1, '#a97423');
    c.fillStyle = grad;
    c.fill();

    c.beginPath();
    c.moveTo(cx - wingX * 0.72, wingY - 0.8 * s);
    c.lineTo(cx, tipY + 0.9 * s);
    c.lineTo(cx + wingX * 0.72, wingY - 0.8 * s);
    c.lineWidth = 0.85 * s;
    c.strokeStyle = 'rgba(255, 250, 232, 0.78)';
    c.stroke();
    return;
  }

  if (badgeKey === 'air') {
    // 12:00 North-Pole double-stacked celestial ivory-gold-rose winged sky crest
    const yRim = cy - r;
    const drawSkyChevron = (apexY: number, halfW: number, height: number, thickness: number) => {
      c.beginPath();
      c.moveTo(cx, apexY);
      c.lineTo(cx + halfW, apexY + height);
      c.lineTo(cx + halfW - thickness * 0.9, apexY + height + 0.55 * s);
      c.lineTo(cx, apexY + thickness * 1.45);
      c.lineTo(cx - halfW + thickness * 0.9, apexY + height + 0.55 * s);
      c.lineTo(cx - halfW, apexY + height);
      c.closePath();

      c.lineJoin = 'round';
      c.lineWidth = 2.3 * s;
      c.strokeStyle = 'rgba(5, 8, 15, 0.96)';
      c.stroke();

      const grad = c.createLinearGradient(cx, apexY, cx, apexY + height + s);
      grad.addColorStop(0, '#ffffff');
      grad.addColorStop(0.48, '#ffe3a8');
      grad.addColorStop(1, '#e09ac2');
      c.fillStyle = grad;
      c.fill();
    };

    drawSkyChevron(yRim - 4.0 * s, 6.2 * s, 4.7 * s, 1.8 * s);
    drawSkyChevron(yRim - 8.3 * s, 5.2 * s, 4.1 * s, 1.65 * s);
    return;
  }

  if (badgeKey === 'low') {
    // 6:00 South-Pole cool verdigris-cyan descending pendant
    const yRim = cy + r;
    const tipY = yRim + 5.9 * s;
    const wingY = yRim - 1.2 * s;
    const notchY = yRim + 1.1 * s;
    const wingX = 6.0 * s;

    c.beginPath();
    c.moveTo(cx, tipY);
    c.lineTo(cx - wingX, wingY);
    c.lineTo(cx, notchY);
    c.lineTo(cx + wingX, wingY);
    c.closePath();

    c.lineJoin = 'round';
    c.lineWidth = 2.6 * s;
    c.strokeStyle = 'rgba(5, 8, 15, 0.96)';
    c.stroke();

    const grad = c.createLinearGradient(cx, wingY, cx, tipY);
    grad.addColorStop(0, '#dbfff8');
    grad.addColorStop(0.48, '#66d0c8');
    grad.addColorStop(1, '#237270');
    c.fillStyle = grad;
    c.fill();

    c.beginPath();
    c.moveTo(cx - wingX * 0.65, wingY + 0.7 * s);
    c.lineTo(cx, tipY - 0.9 * s);
    c.lineTo(cx + wingX * 0.65, wingY + 0.7 * s);
    c.lineWidth = 0.8 * s;
    c.strokeStyle = 'rgba(225, 255, 250, 0.72)';
    c.stroke();
    return;
  }

  if (badgeKey === 'low_bl') {
    // 7:30 Bottom-Left passcode-safe descending seal (never overlaps 6:00 4-digit passcode pill)
    const bx = cx - r * 0.68;
    const by = cy + r * 0.68;
    const sr = 5.9 * s;

    c.beginPath();
    c.arc(bx, by, sr + 0.85, 0, Math.PI * 2);
    c.fillStyle = 'rgba(4, 7, 13, 0.96)';
    c.fill();

    c.beginPath();
    c.arc(bx, by, sr, 0, Math.PI * 2);
    c.fillStyle = '#0d1e24';
    c.fill();
    c.lineWidth = 1.25;
    c.strokeStyle = '#6ad4cc';
    c.stroke();

    c.beginPath();
    c.moveTo(bx, by + 3.1 * s);
    c.lineTo(bx - 3.2 * s, by - 1.9 * s);
    c.lineTo(bx, by - 0.7 * s);
    c.lineTo(bx + 3.2 * s, by - 1.9 * s);
    c.closePath();
    c.fillStyle = '#dcfff9';
    c.fill();
    return;
  }

  if (badgeKey === 'indoor') {
    // 10:30 Top-Left obsidian & sterling-silver architectural eaves+arch micro-seal
    const bx = cx - r * 0.68;
    const by = cy - r * 0.68;
    const sr = 6.1 * s;

    c.beginPath();
    c.arc(bx, by, sr + 0.85, 0, Math.PI * 2);
    c.fillStyle = 'rgba(4, 7, 13, 0.96)';
    c.fill();

    c.beginPath();
    c.arc(bx, by, sr, 0, Math.PI * 2);
    c.fillStyle = '#101828';
    c.fill();
    c.lineWidth = 1.25;
    c.strokeStyle = '#dce6f7';
    c.stroke();

    c.strokeStyle = '#f4f8ff';
    c.lineWidth = 1.3 * s;
    c.lineCap = 'round';
    c.lineJoin = 'round';
    c.beginPath();
    c.moveTo(bx - 3.3 * s, by - 0.1 * s);
    c.lineTo(bx, by - 3.2 * s);
    c.lineTo(bx + 3.3 * s, by - 0.1 * s);
    c.stroke();

    c.beginPath();
    c.moveTo(bx - 2.3 * s, by - 0.3 * s);
    c.lineTo(bx - 2.3 * s, by + 2.8 * s);
    c.lineTo(bx + 2.3 * s, by + 2.8 * s);
    c.lineTo(bx + 2.3 * s, by - 0.3 * s);
    c.stroke();

    c.fillStyle = '#8cc4f0';
    c.fillRect(bx - 0.85 * s, by + 0.8 * s, 1.7 * s, 2.0 * s);
    return;
  }

  if (badgeKey === 'unknown') {
    // 10:30 Top-Left obsidian & warm-amber uncertain '?' micro-seal
    const bx = cx - r * 0.68;
    const by = cy - r * 0.68;
    const sr = 6.1 * s;

    c.beginPath();
    c.arc(bx, by, sr + 0.85, 0, Math.PI * 2);
    c.fillStyle = 'rgba(4, 7, 13, 0.96)';
    c.fill();

    c.beginPath();
    c.arc(bx, by, sr, 0, Math.PI * 2);
    c.fillStyle = '#201824';
    c.fill();
    c.lineWidth = 1.3;
    c.strokeStyle = '#e5b96e';
    c.stroke();

    c.font = `800 ${Math.round(9.4 * s)}px "Segoe UI", "Microsoft YaHei", sans-serif`;
    c.fillStyle = '#fff0c7';
    c.textAlign = 'center';
    c.textBaseline = 'middle';
    c.fillText('?', bx + 0.15 * s, by + 0.55 * s);
  }
}
