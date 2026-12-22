import L from 'leaflet';
import {
  formatElevationShortTag,
  formatElevationTooltipPrefix,
  type ResolvedElevation,
} from './elevation';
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
  firstPassword: string | null;
  priority: number;
}

export interface CanvasMarkerCallbacks {
  onSelectStack: (rep: MarkerRecord, siblings: MarkerRecord[]) => void;
  onQuickToggleCollected: (rep: MarkerRecord) => void;
  onClearSelection: () => void;
}

interface ScreenEntry {
  stack: MarkerStack;
  x: number;
  y: number;
  radius: number;
}

type SpriteState = 'normal' | 'collected' | 'selected' | 'hover';
type SpriteElevationBadge = 'none' | 'air' | 'high' | 'indoor' | 'low' | 'low_bl' | 'unknown';

const GRID_CELL = 64;
const MAX_CANVAS_DPR = 2.0;
const MAX_SPRITE_CACHE_ENTRIES = 192;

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
  private showElevationBadges = true;
  private hoveredKey: string | null = null;
  private hoverAnimStart = 0;
  private paused = false;

  private loadedImages = new Map<string, HTMLImageElement>();
  private spriteCache = new Map<string, HTMLCanvasElement>();
  private spriteLoadPromise: Promise<void>;

  private grid = new Map<number, ScreenEntry[]>();
  private rafId: number | null = null;
  private lastRenderMs = 0;
  private suppressClickUntil = 0;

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
    this.bindPointerEvents();
  }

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
        this.clearSpriteCache();
        this.scheduleRedraw();
        resolve();
      };
      img.onerror = () => {
        resolve();
      };
      img.src = url;
    });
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
    return this.getOrBakeSprite(itemId, state, drawSize, badgeKey);
  }

  public redrawSyncForBenchmark(): number {
    this.renderNow();
    return this.lastRenderMs;
  }

  public suppressNextClick(): void {
    this.suppressClickUntil = performance.now() + 120;
  }

  public setPaused(paused: boolean): void {
    this.paused = paused;
    if (paused) {
      if (this.rafId !== null) {
        cancelAnimationFrame(this.rafId);
        this.rafId = null;
      }
      this.hideTooltip();
      // Release GPU backing stores while hidden so VRAM returns to the game and silent
      // GPU context resets while collapsed can never leave stale blank sprites on expand.
      this.clearSpriteCache();
      this.canvas.width = 1;
      this.canvas.height = 1;
    } else {
      this.ensureNativeIconsHealthy();
      this.scheduleRedraw();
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
    this.showElevationBadges = showElevationBadges;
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
    for (const cv of this.spriteCache.values()) {
      cv.width = 0;
      cv.height = 0;
    }
    this.spriteCache.clear();
  }

  private getOrBakeSprite(
    itemId: string,
    state: SpriteState,
    drawSize: number,
    badgeKey: SpriteElevationBadge,
  ): HTMLCanvasElement {
    const quantized = Math.max(18, Math.round(drawSize / 2) * 2);
    const dpr = Math.min(window.devicePixelRatio || 1, MAX_CANVAS_DPR);
    const key = `${itemId}:${state}:${badgeKey}:${quantized}:${dpr.toFixed(1)}`;
    const existing = this.spriteCache.get(key);
    if (existing && existing.width > 0 && existing.height > 0) return existing;

    // Prevent unbounded GPU backing-store growth across extreme zoom sweeps
    if (this.spriteCache.size >= MAX_SPRITE_CACHE_ENTRIES) {
      this.clearSpriteCache();
    }

    const vis = getVisualSpec(itemId);
    const pad = 15;
    const total = quantized + pad * 2;
    const off = document.createElement('canvas');
    off.width = Math.ceil(total * dpr);
    off.height = Math.ceil(total * dpr);
    const c = off.getContext('2d')!;
    c.scale(dpr, dpr);
    c.imageSmoothingEnabled = true;
    c.imageSmoothingQuality = 'high';

    const cx = total / 2;
    const cy = total / 2;
    const r = quantized / 2 - 1.2;
    const rimWidth = state === 'selected' ? Math.max(2.3, quantized * 0.06) : Math.max(1.75, Math.min(2.6, quantized * 0.05));
    const innerR = Math.max(4, r - rimWidth * 0.72);

    c.save();
    if (state === 'collected') {
      c.globalAlpha = 0.44;
    }

    // 1. Grounding drop shadow or luminous Victorian selection/hover aura
    c.save();
    if (state === 'selected') {
      c.shadowColor = 'rgba(246, 224, 166, 0.88)';
      c.shadowBlur = 11;
    } else if (state === 'hover') {
      c.shadowColor = vis.glowColor;
      c.shadowBlur = 8;
    } else if (badgeKey === 'air') {
      c.shadowColor = 'rgba(2, 5, 11, 0.88)';
      c.shadowBlur = 7.0;
      c.shadowOffsetY = 3.2;
    } else {
      c.shadowColor = 'rgba(2, 5, 11, 0.84)';
      c.shadowBlur = 5.5;
      c.shadowOffsetY = 2;
    }
    c.beginPath();
    c.arc(cx, cy, r, 0, Math.PI * 2);
    c.fillStyle = '#0c111d';
    c.fill();
    c.restore();

    // 2. Crisp dark outer metallic collar so overlapping map pins separate cleanly
    c.beginPath();
    c.arc(cx, cy, r + 0.65, 0, Math.PI * 2);
    c.lineWidth = 1.3;
    c.strokeStyle = 'rgba(5, 8, 15, 0.94)';
    c.stroke();

    // 3. Full-bleed circular-clipped painted collectible enamel artwork
    const img = this.loadedImages.get(vis.iconUrl);
    c.save();
    c.beginPath();
    c.arc(cx, cy, innerR, 0, Math.PI * 2);
    c.clip();

    if (img && img.naturalWidth > 0) {
      c.drawImage(img, cx - innerR, cy - innerR, innerR * 2, innerR * 2);
    } else {
      const fallbackBg = c.createRadialGradient(cx - innerR * 0.25, cy - innerR * 0.25, innerR * 0.1, cx, cy, innerR);
      fallbackBg.addColorStop(0, '#222c40');
      fallbackBg.addColorStop(1, '#0d1320');
      c.fillStyle = fallbackBg;
      c.fillRect(cx - innerR, cy - innerR, innerR * 2, innerR * 2);
      c.beginPath();
      c.arc(cx, cy, innerR * 0.36, 0, Math.PI * 2);
      c.fillStyle = vis.ringColor;
      c.fill();
    }

    // 4. Recessed dark inner groove vignette seating the illustration physically inside the bezel
    const groove = c.createRadialGradient(cx, cy, innerR * 0.72, cx, cy, innerR);
    groove.addColorStop(0, 'rgba(0, 0, 0, 0)');
    groove.addColorStop(0.75, 'rgba(5, 9, 18, 0.14)');
    groove.addColorStop(1, 'rgba(3, 6, 12, 0.72)');
    c.fillStyle = groove;
    c.fillRect(cx - innerR, cy - innerR, innerR * 2, innerR * 2);

    // 5. Subtle convex glass-cabochon top-left specular crescent sheen
    const sheen = c.createLinearGradient(
      cx - innerR * 0.7,
      cy - innerR * 0.9,
      cx + innerR * 0.2,
      cy + innerR * 0.15,
    );
    sheen.addColorStop(0, state === 'selected' ? 'rgba(255, 250, 236, 0.28)' : 'rgba(255, 250, 236, 0.18)');
    sheen.addColorStop(0.45, 'rgba(255, 250, 236, 0.04)');
    sheen.addColorStop(1, 'rgba(255, 250, 236, 0)');
    c.beginPath();
    c.ellipse(cx - innerR * 0.12, cy - innerR * 0.42, innerR * 0.72, innerR * 0.42, -0.25, 0, Math.PI * 2);
    c.fillStyle = sheen;
    c.fill();
    c.restore();

    // 6. Multi-stop Victorian brushed-metallic beveled rim
    const rimStops = getMedallionMetallicStops(state === 'selected' ? '#f2d99d' : vis.ringColor);
    const rimGrad = c.createLinearGradient(cx - r, cy - r, cx + r, cy + r);
    rimGrad.addColorStop(0, rimStops.hi);
    rimGrad.addColorStop(0.38, rimStops.mid);
    rimGrad.addColorStop(0.78, rimStops.lo);
    rimGrad.addColorStop(1, rimStops.sheen);
    c.beginPath();
    c.arc(cx, cy, r - 0.55, 0, Math.PI * 2);
    c.lineWidth = rimWidth;
    c.strokeStyle = rimGrad;
    c.stroke();

    // 7. Delicate inner champagne specular hairline
    c.beginPath();
    c.arc(cx, cy, Math.max(2, innerR - 0.25), 0, Math.PI * 2);
    c.lineWidth = 0.7;
    c.strokeStyle = state === 'selected' ? 'rgba(255, 248, 224, 0.48)' : 'rgba(255, 246, 220, 0.26)';
    c.stroke();

    // 7.5 Scheme A Victorian Metallic Rim Elevation Ornament (12:00 crown, 6:00/7:30 pendant, 10:30 arch/question seal)
    if (badgeKey !== 'none') {
      c.save();
      c.globalAlpha = state === 'collected' ? 0.65 : 1.0;
      drawSchemeAElevationOrnament(c, cx, cy, r, quantized, badgeKey);
      c.restore();
    }

    // 8. Checkmark seal for collected items
    if (state === 'collected') {
      c.globalAlpha = 0.94;
      const bx = cx + r * 0.58;
      const by = cy + r * 0.58;
      c.beginPath();
      c.arc(bx, by, 5.4, 0, Math.PI * 2);
      c.fillStyle = '#152a22';
      c.fill();
      c.lineWidth = 1.2;
      c.strokeStyle = '#78c28e';
      c.stroke();

      c.beginPath();
      c.moveTo(bx - 2.4, by + 0.1);
      c.lineTo(bx - 0.5, by + 2.0);
      c.lineTo(bx + 2.7, by - 1.9);
      c.lineWidth = 1.5;
      c.lineCap = 'round';
      c.lineJoin = 'round';
      c.strokeStyle = '#d7f7e0';
      c.stroke();
    }

    c.restore();
    this.spriteCache.set(key, off);
    return off;
  }

  public renderNow(): void {
    if (this.paused) return;
    const t0 = performance.now();
    const size = this.map.getSize();
    if (size.x <= 0 || size.y <= 0) return;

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

    this.grid.clear();
    const zScale = this.getZoomScale();
    const margin = 56;
    let deferredHover: { entry: ScreenEntry; drawSize: number } | null = null;
    let deferredSelected: { entry: ScreenEntry; drawSize: number } | null = null;

    for (let i = 0; i < this.stacks.length; i++) {
      const st = this.stacks[i];
      const pt = this.map.latLngToContainerPoint(st.latLng);
      if (pt.x < -margin || pt.x > size.x + margin || pt.y < -margin || pt.y > size.y + margin) {
        continue;
      }

      const vis = getVisualSpec(st.rep.itemId);
      const isSelected = st.rep.id === this.selectedId || st.items.some((x) => x.id === this.selectedId);
      const isHovered = st.key === this.hoveredKey;
      const hoverEase = isHovered
        ? easeOutBezier(Math.min(1, (t0 - this.hoverAnimStart) / 145))
        : 0;
      const drawSize =
        vis.baseSize * zScale * (isSelected ? 1.15 : isHovered ? 1.0 + 0.12 * hoverEase : 1.0);
      const entry: ScreenEntry = { stack: st, x: pt.x, y: pt.y, radius: Math.max(14, drawSize * 0.54) };
      this.insertGrid(entry);

      if (isSelected) {
        deferredSelected = { entry, drawSize };
        continue;
      }
      if (isHovered) {
        deferredHover = { entry, drawSize };
        continue;
      }

      this.drawEntry(ctx, entry, drawSize, st.isCollected ? 'collected' : 'normal');
    }

    if (deferredHover) {
      this.drawEntry(ctx, deferredHover.entry, deferredHover.drawSize, 'hover');
    }
    if (deferredSelected) {
      this.drawEntry(ctx, deferredSelected.entry, deferredSelected.drawSize, 'selected');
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
  ): void {
    const st = entry.stack;
    let badgeKey: SpriteElevationBadge = 'none';
    if (this.showElevationBadges && st.repElevation.level !== 'ground') {
      badgeKey =
        st.repElevation.level === 'low' && st.firstPassword ? 'low_bl' : st.repElevation.level;
    }
    const sprite = this.getOrBakeSprite(st.rep.itemId, state, drawSize, badgeKey);
    const dpr = Math.min(window.devicePixelRatio || 1, MAX_CANVAS_DPR);
    const logicalTotal = sprite.width / dpr;
    ctx.drawImage(
      sprite,
      entry.x - logicalTotal / 2,
      entry.y - logicalTotal / 2,
      logicalTotal,
      logicalTotal,
    );

    const half = drawSize / 2;

    // Co-located stack count badge (×N)
    if (st.items.length > 1) {
      const label = `×${st.items.length}`;
      const bx = entry.x + half * 0.70;
      const by = entry.y - half * 0.70;
      const pw = label.length > 2 ? 22 : 18;
      const ph = 14.5;
      drawRoundedPill(ctx, bx - pw / 2, by - ph / 2, pw, ph, '#111622', '#e3c891', 1.2);
      ctx.font = '700 9.5px "Segoe UI", "Microsoft YaHei", sans-serif';
      ctx.fillStyle = '#f5e4be';
      ctx.textAlign = 'center';
      ctx.textBaseline = 'middle';
      ctx.fillText(label, bx, by + 0.5);
    }

    // 4-digit passcode capsule under safes / locked puzzles
    if (st.firstPassword) {
      const pw = 36;
      const ph = 15;
      const px = entry.x - pw / 2;
      const py = entry.y + half + 1;
      drawRoundedPill(ctx, px, py, pw, ph, 'rgba(115, 29, 29, 0.95)', '#e3c891', 1.15);
      ctx.font = '700 10px ui-monospace, "Cascadia Code", Consolas, monospace';
      ctx.fillStyle = '#fef3c7';
      ctx.textAlign = 'center';
      ctx.textBaseline = 'middle';
      ctx.fillText(st.firstPassword, entry.x, py + ph / 2 + 0.5);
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

  private hitTest(clientX: number, clientY: number): ScreenEntry | null {
    const rect = this.map.getContainer().getBoundingClientRect();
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
          const dist = Math.hypot(entry.x - x, entry.y - y);
          if (dist <= entry.radius + 3) {
            const score = dist - entry.stack.priority * 0.015;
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
    if (!(target instanceof HTMLElement)) return false;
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
      }
      if (hit) {
        this.showTooltip(hit);
      } else {
        this.hideTooltip();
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
        this.callbacks.onQuickToggleCollected(hit.stack.rep);
      }
    });
  }

  private showTooltip(entry: ScreenEntry): void {
    const { items, rep, repElevation, itemElevations } = entry.stack;
    const text =
      items.length > 1
        ? `此处重叠 ${items.length} 项：${items
            .slice(0, 3)
            .map((x, idx) => {
              const ev = itemElevations[idx] ?? repElevation;
              return `[${formatElevationShortTag(ev)}] ${x.title || x.name}`;
            })
            .join(' / ')}`
        : `[${formatElevationTooltipPrefix(repElevation)}] ${
            rep.title ? `${rep.name} · ${rep.title}` : rep.name
          }（右键标已收集）`;
    const wasHidden = this.tooltipEl.hidden;
    this.tooltipEl.textContent = text;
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
      void this.tooltipEl.offsetWidth;
      this.tooltipEl.classList.add('is-visible');
    }
  }

  private hideTooltip(): void {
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
