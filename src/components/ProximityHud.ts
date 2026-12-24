import '../styles-hud.css';

import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { elevationBadgeSvg } from '../elevationIcons';
import { iconHtml } from '../icons';
import { packAssetUrl, renderNativeMedallionHtml, setPackAssetRevision } from '../markerVisuals';
import type {
  AccentPreset,
  HudBootstrapPayload,
  HudGeometry,
  ProximityHudItem,
  ProximityHudPayload,
  ProximityHudPinnedItem,
  ThemeChangedPayload,
  ThemeMode,
} from '../types';

type ResizeAxis = 'right' | 'left' | 'bottom' | 'corner';

const HUD_MIN_W = 236;
const HUD_MAX_W = 440;
const HUD_MIN_H = 110;
const HUD_MAX_H = 540;
const HUD_PAD_SHADOW_Y = 6;

export class ProximityHud {
  private host: HTMLElement;
  private rootEl!: HTMLElement;
  private cardEl!: HTMLElement;
  private headerEl!: HTMLElement;
  private regionEl!: HTMLElement;
  private statusEl!: HTMLElement;
  private conflictBannerEl!: HTMLElement;
  private pinHostEl!: HTMLElement;
  private listEl!: HTMLElement;
  private undoHostEl!: HTMLElement;
  private noticeEl!: HTMLElement;

  private interactive = false;
  private isDragging = false;
  private isResizing = false;
  private noticeTimer: number | null = null;
  private geomRafPending = false;
  private pendingGeomPayload: {
    x: number;
    y: number;
    width: number;
    maxHeight: number;
    visibleHeight: number;
    persist: boolean;
    resizing: boolean;
  } | null = null;
  private lastSentVisibleHeight = 180;
  private resizeSyncTimer: number | null = null;
  private lastPinStructureKey = '';
  private lastStructureKey = '';
  private lastUndoKey = '';
  private resizeObserver: ResizeObserver | null = null;

  private geom: HudGeometry = {
    x: 1200,
    y: 120,
    width: 268,
    maxHeight: 320,
    visibleHeight: 180,
    avoidedMinimap: false,
  };

  private snapshot: ProximityHudPayload = {
    visible: false,
    inRoom: false,
    regionLabel: '',
    hotkeyEnabled: true,
    hotkeyModifier: 'Alt',
    hotkeyConflictSlots: [],
    undoHotkeyConflict: false,
    pinned: null,
    items: [],
    undo: null,
    updatedAtMs: 0,
  };

  constructor(container: HTMLElement) {
    this.host = container;
    document.documentElement.classList.add('hud-window-mode');
    document.body.classList.add('hud-window-mode');
    this.mountShell();
    void this.init();
  }

  private mountShell(): void {
    this.host.innerHTML = `
      <div class="hud-root" id="hudRoot">
        <div class="hud-window is-passthrough" id="hudWindow">
          <div class="hud-header" id="hudDragBar">
            <div class="hud-header-left">
              <span class="hud-header-title">附近未收集</span>
              <span class="hud-header-region" id="hudRegionText"></span>
            </div>
            <span class="hud-header-badge" id="hudStatusBadge"></span>
          </div>
          <div class="hud-conflict-banner" id="hudConflictBanner" hidden></div>
          <div class="hud-pin-host" id="hudPinHost" hidden></div>
          <div class="hud-list" id="hudList"></div>
          <div class="hud-resize-edge is-left" data-resize="left" title="拖拽调节容器宽度"></div>
          <div class="hud-resize-edge is-right" data-resize="right" title="拖拽调节容器宽度"></div>
          <div class="hud-resize-edge is-bottom" data-resize="bottom" title="拖拽调节容器最大高度"></div>
          <div class="hud-resize-grip" data-resize="corner" title="拖拽调节容器宽高（不缩放字号）">
            <svg width="10" height="10" viewBox="0 0 10 10" stroke="currentColor" stroke-width="1.35" stroke-linecap="round">
              <path d="M9 3L3 9M9 6.5L6.5 9"/>
            </svg>
          </div>
        </div>
        <div class="hud-undo-host" id="hudUndoHost" hidden></div>
        <div class="hud-notice" id="hudNotice" hidden></div>
      </div>
    `;

    this.rootEl = this.host.querySelector('#hudRoot') as HTMLElement;
    this.cardEl = this.host.querySelector('#hudWindow') as HTMLElement;
    this.headerEl = this.host.querySelector('#hudDragBar') as HTMLElement;
    this.regionEl = this.host.querySelector('#hudRegionText') as HTMLElement;
    this.statusEl = this.host.querySelector('#hudStatusBadge') as HTMLElement;
    this.conflictBannerEl = this.host.querySelector('#hudConflictBanner') as HTMLElement;
    this.pinHostEl = this.host.querySelector('#hudPinHost') as HTMLElement;
    this.listEl = this.host.querySelector('#hudList') as HTMLElement;
    this.undoHostEl = this.host.querySelector('#hudUndoHost') as HTMLElement;
    this.noticeEl = this.host.querySelector('#hudNotice') as HTMLElement;

    this.bindInteractions();
    this.observeContentHeight();
  }

  private async init(): Promise<void> {
    await listen<ProximityHudPayload>('proximity-hud-updated', (ev) => {
      this.snapshot = ev.payload;
      this.renderSnapshot();
    });

    await listen<boolean>('hud-interactive-changed', (ev) => {
      this.interactive = ev.payload;
      this.applyInteractiveClasses();
    });

    await listen<ThemeChangedPayload>('theme-changed', (ev) => {
      this.applyTheme(ev.payload.themeMode, ev.payload.accentPreset);
    });

    await listen<HudGeometry>('hud-geometry-reset', (ev) => {
      this.geom = ev.payload;
      this.applyContainerStyle();
      this.syncNativeVisibleHeight(true);
    });

    await listen<string>('pack-revision-changed', (ev) => {
      setPackAssetRevision(ev.payload);
      // Force thumbnail URLs to refresh on next render if pack images updated
      this.lastStructureKey = '';
      if (this.snapshot.visible) {
        this.renderSnapshot();
      }
    });

    try {
      const boot = await invoke<HudBootstrapPayload>('get_hud_initial_state');
      this.applyTheme(boot.themeMode, boot.accentPreset);
      this.interactive = boot.interactive;
      this.geom = boot.geometry;
      this.lastSentVisibleHeight = boot.geometry.visibleHeight;
      this.snapshot = boot.snapshot;
      this.applyContainerStyle();
      this.applyInteractiveClasses();
      this.renderSnapshot();
    } catch {
      // Initial bootstrap fallback keeps silent until first backend push
    }
  }

  private applyTheme(mode: ThemeMode, preset: AccentPreset): void {
    document.documentElement.dataset.theme = mode;
    document.documentElement.dataset.accent = preset;
  }

  private applyContainerStyle(): void {
    this.cardEl.style.maxHeight = `${this.geom.maxHeight}px`;
    if (this.isResizing) {
      this.cardEl.style.height = `${this.geom.maxHeight}px`;
    } else {
      this.cardEl.style.height = '';
    }
  }

  private applyInteractiveClasses(): void {
    this.cardEl.classList.toggle('is-interactive', this.interactive);
    this.cardEl.classList.toggle('is-passthrough', !this.interactive);
    this.undoHostEl.classList.toggle('is-interactive', this.interactive);
    this.updateHeaderBadge();
  }

  private updateHeaderBadge(): void {
    if (this.isResizing) {
      this.statusEl.textContent = `${Math.round(this.geom.width)} × ${Math.round(this.geom.maxHeight)}`;
      this.statusEl.classList.add('is-accent');
      return;
    }
    if (this.interactive) {
      this.statusEl.textContent = '可互动';
      this.statusEl.classList.add('is-accent');
      return;
    }
    this.statusEl.classList.remove('is-accent');
    const pinSlots = this.snapshot.pinned?.slotIndex !== null && this.snapshot.pinned?.slotIndex !== undefined ? 1 : 0;
    const n = pinSlots + this.snapshot.items.length;
    if (!this.snapshot.hotkeyEnabled || n === 0) {
      this.statusEl.textContent = '穿透态';
    } else {
      const prefix = this.snapshot.hotkeyModifier || 'Alt';
      this.statusEl.textContent = n > 1 ? `${prefix}+1~${n}` : `${prefix}+1`;
    }
  }

  private showInlineNotice(msg: string): void {
    if (this.noticeTimer !== null) {
      window.clearTimeout(this.noticeTimer);
    }
    this.noticeEl.textContent = msg;
    this.noticeEl.hidden = false;
    this.syncNativeVisibleHeight(false);
    this.noticeTimer = window.setTimeout(() => {
      this.noticeEl.hidden = true;
      this.noticeTimer = null;
      this.syncNativeVisibleHeight(false);
    }, 2400);
  }

  private renderSnapshot(): void {
    const { visible, pinned, items, regionLabel, undo } = this.snapshot;
    this.rootEl.classList.toggle('is-visible', visible);
    const hasCardBody = Boolean(pinned) || items.length > 0;
    this.cardEl.hidden = !hasCardBody;
    this.regionEl.textContent = regionLabel;
    this.updateHeaderBadge();
    this.renderSlotConflictBanner();
    this.renderPinnedCard(pinned);
    this.renderUndoBar(undo);

    if (items.length === 0) {
      if (this.lastStructureKey !== 'empty') {
        this.lastStructureKey = 'empty';
        this.listEl.innerHTML = '';
      }
      this.syncNativeVisibleHeight(false);
      return;
    }

    const structureKey = buildStructureKey(this.snapshot);
    if (structureKey === this.lastStructureKey) {
      this.patchDynamicMetricsInPlace(items);
    } else {
      this.lastStructureKey = structureKey;
      this.rebuildItemRows(items);
    }

    this.syncNativeVisibleHeight(false);
  }

  private renderPinnedCard(pinned: ProximityHudPinnedItem | null): void {
    if (!pinned) {
      if (this.lastPinStructureKey !== 'none') {
        this.lastPinStructureKey = 'none';
        this.pinHostEl.hidden = true;
        this.pinHostEl.innerHTML = '';
      }
      return;
    }

    const showKbd = this.snapshot.hotkeyEnabled && pinned.slotIndex !== null;
    const conflictSet = new Set(this.snapshot.hotkeyConflictSlots ?? []);
    const isConflict = pinned.slotIndex !== null && conflictSet.has(pinned.slotIndex);
    const key = [
      pinned.markerId,
      pinned.slotIndex ?? 'x',
      pinned.itemId,
      pinned.name,
      pinned.elevationLevel,
      pinned.elevationShortLabel,
      pinned.stage,
      pinned.stageLabel,
      pinned.stageSubtext ?? '',
      pinned.passwords.join('/'),
      showKbd ? '1' : '0',
      isConflict ? '1' : '0',
    ].join('|');

    this.pinHostEl.hidden = false;
    if (key === this.lastPinStructureKey) {
      this.patchPinnedMetricsInPlace(pinned);
      return;
    }
    this.lastPinStructureKey = key;

    const prefix = this.snapshot.hotkeyModifier || 'Alt';
    const elevTag =
      pinned.stage === 'to_sewer_entry'
        ? '入口'
        : pinned.elevationLevel === 'unknown'
          ? '存疑?'
          : pinned.elevationShortLabel;
    const elevCls = pinned.stage === 'to_sewer_entry' ? 'is-low' : `is-${pinned.elevationLevel}`;
    const kbdHtml =
      showKbd && pinned.slotIndex !== null
        ? `<span class="hud-kbd${isConflict ? ' is-conflict' : ''}"${
            isConflict ? ` title="${escapeHtml(`${prefix}+${pinned.slotIndex + 1} 已被其他程序占用`)}"` : ''
          }>${pinned.slotIndex + 1}</span>`
        : '';

    let subStripHtml = '';
    if (pinned.stage === 'to_sewer_entry' || pinned.stage === 'switch_floor') {
      subStripHtml = `
        <div class="hud-pin-sub is-sewer">
          <span class="hud-pin-sub-label">${pinned.stage === 'to_sewer_entry' ? '地下入口' : '跨层提示'}</span>
          <span class="hud-pin-sub-val">${escapeHtml(pinned.stageSubtext ?? pinned.stageLabel)}</span>
        </div>
      `;
    } else if (pinned.passwords.length > 0) {
      subStripHtml = `
        <div class="hud-pwd-strip">
          <span class="hud-pwd-label">保险箱密码</span>
          <span class="hud-pwd-code">${escapeHtml(pinned.passwords.join(' / '))}</span>
        </div>
      `;
    }

    this.pinHostEl.innerHTML = `
      <div class="hud-pin-card" data-pin-marker-id="${escapeHtml(pinned.markerId)}">
        <div class="hud-pin-head">
          <div class="hud-pin-status">
            <span class="hud-pin-ic">${iconHtml('navigation', 12)}</span>
            <span class="hud-pin-stage">${escapeHtml(pinned.stageLabel)}</span>
          </div>
          <div class="hud-pin-actions">
            <button type="button" class="hud-pin-act-btn" data-pin-skip="1" title="换一个最近收集品">换一个</button>
            <button type="button" class="hud-pin-act-btn is-muted" data-pin-clear="1" title="取消追踪收集">取消</button>
          </div>
        </div>
        <div class="hud-row-top hud-pin-body">
          ${kbdHtml}
          <span class="hud-medallion-slot">${renderNativeMedallionHtml(pinned.itemId, 26, false)}</span>
          <div class="hud-row-main">
            <div class="hud-row-headline">
              <span class="hud-row-name" title="${escapeHtml(pinned.name)}">${escapeHtml(pinned.name)}</span>
              <span class="hud-elev-chip ${escapeHtml(elevCls)}">${elevationBadgeSvg(pinned.stage === 'to_sewer_entry' ? 'low' : pinned.elevationLevel, 11)}<span>${escapeHtml(elevTag)}</span></span>
            </div>
            <div class="hud-row-dir hud-pin-dir" data-dir-mode="${pinned.showArrow ? 'arrow' : 'text'}">${renderPinnedDirectionHtml(pinned)}</div>
          </div>
          <button type="button" class="hud-check-btn" data-quick-mark="${escapeHtml(pinned.markerId)}" title="标为已收集">
            ${iconHtml('check', 13)}
          </button>
        </div>
        ${subStripHtml}
      </div>
    `;
  }

  private patchPinnedMetricsInPlace(pinned: ProximityHudPinnedItem): void {
    const dirEl = this.pinHostEl.querySelector<HTMLElement>('.hud-pin-dir');
    if (!dirEl) return;
    const mode = pinned.showArrow ? 'arrow' : 'text';
    if (dirEl.dataset.dirMode !== mode) {
      dirEl.dataset.dirMode = mode;
      dirEl.innerHTML = renderPinnedDirectionHtml(pinned);
      return;
    }
    if (mode === 'arrow') {
      const arrowEl = dirEl.querySelector<SVGElement>('.hud-dir-arrow');
      const labelEl = dirEl.querySelector<HTMLElement>('.hud-dir-label');
      const distEl = dirEl.querySelector<HTMLElement>('.hud-tier-sep');
      if (arrowEl) {
        const prevRaw = Number(arrowEl.dataset.unwrappedDeg);
        const nextDeg = Number.isFinite(prevRaw)
          ? unwrapAngleDeg(prevRaw, pinned.relDeg)
          : pinned.relDeg;
        arrowEl.dataset.unwrappedDeg = String(nextDeg);
        arrowEl.style.transform = `rotate(${nextDeg}deg)`;
      }
      if (labelEl && labelEl.textContent !== pinned.dirLabel) {
        labelEl.textContent = pinned.dirLabel;
      }
      const nextDist = `· ${pinned.distanceText}`;
      if (distEl && distEl.textContent !== nextDist) {
        distEl.textContent = nextDist;
      }
    } else {
      const span = dirEl.firstElementChild as HTMLElement | null;
      const txt =
        pinned.dirLabel === pinned.distanceText
          ? pinned.dirLabel
          : `${pinned.dirLabel} · ${pinned.distanceText}`;
      if (span && span.textContent !== txt) {
        span.textContent = txt;
      }
    }
  }

  private patchDynamicMetricsInPlace(items: ProximityHudItem[]): void {
    for (const item of items) {
      const row = this.listEl.querySelector<HTMLElement>(
        `.hud-row[data-marker-id="${cssAttrEscape(item.id)}"]`,
      );
      if (!row) continue;
      const metaEl = row.querySelector<HTMLElement>('.hud-row-dir');
      if (!metaEl) continue;
      const mode = item.inRoom ? 'room' : !item.showArrow || item.deadzone ? 'deadzone' : 'arrow';
      if (metaEl.dataset.dirMode === mode) {
        if (mode === 'arrow') {
          const arrowEl = metaEl.querySelector<SVGElement>('.hud-dir-arrow');
          const labelEl = metaEl.querySelector<HTMLElement>('.hud-dir-label');
          const tierEl = metaEl.querySelector<HTMLElement>('.hud-tier-sep');
          if (arrowEl) {
            const prevRaw = Number(arrowEl.dataset.unwrappedDeg);
            const nextDeg = Number.isFinite(prevRaw)
              ? unwrapAngleDeg(prevRaw, item.relDeg)
              : item.relDeg;
            arrowEl.dataset.unwrappedDeg = String(nextDeg);
            arrowEl.style.transform = `rotate(${nextDeg}deg)`;
          }
          if (labelEl && labelEl.textContent !== item.dirLabel) {
            labelEl.textContent = item.dirLabel;
          }
          const nextTier = `· ${item.distanceTier}`;
          if (tierEl && tierEl.textContent !== nextTier) {
            tierEl.textContent = nextTier;
          }
        } else {
          const span = metaEl.firstElementChild as HTMLElement | null;
          if (span && span.textContent !== item.distanceTier) {
            span.textContent = item.distanceTier;
          }
        }
      } else {
        metaEl.dataset.dirMode = mode;
        metaEl.innerHTML = renderDirectionHtml(item);
      }
    }
  }

  private renderSlotConflictBanner(): void {
    const conflicts = this.snapshot.hotkeyEnabled
      ? (this.snapshot.hotkeyConflictSlots ?? [])
      : [];
    const hasSlots =
      this.snapshot.items.length > 0 ||
      (this.snapshot.pinned?.slotIndex !== null && this.snapshot.pinned?.slotIndex !== undefined);
    if (conflicts.length === 0 || !hasSlots) {
      this.conflictBannerEl.hidden = true;
      this.conflictBannerEl.innerHTML = '';
      return;
    }
    const prefix = this.snapshot.hotkeyModifier || 'Alt';
    const keys = conflicts.map((idx) => `${prefix}+${idx + 1}`).join(' / ');
    this.conflictBannerEl.hidden = false;
    this.conflictBannerEl.innerHTML = `
      <span class="hud-warn-icon">${iconHtml('alertTriangle', 12)}</span>
      <span class="hud-warn-text">${escapeHtml(keys)} 已被占用，请在设置更换前缀</span>
    `;
  }

  private rebuildItemRows(items: ProximityHudItem[]): void {
    const showKbd = this.snapshot.hotkeyEnabled;
    const prefix = this.snapshot.hotkeyModifier || 'Alt';
    const conflictSet = new Set(this.snapshot.hotkeyConflictSlots ?? []);
    const html = items
      .map((item, idx) => {
        const slotIdx = item.slotIndex;
        const elevTag = item.elevationLevel === 'unknown' ? '存疑?' : item.elevationShortLabel;
        const isConflict = conflictSet.has(slotIdx);
        const kbdHtml = showKbd
          ? `<span class="hud-kbd${isConflict ? ' is-conflict' : ''}"${
              isConflict ? ` title="${escapeHtml(`${prefix}+${slotIdx + 1} 已被其他程序占用`)}"` : ''
            }>${slotIdx + 1}</span>`
          : '';
        const pwdHtml =
          item.passwords.length > 0
            ? `<div class="hud-pwd-strip">
                 <span class="hud-pwd-label">保险箱密码</span>
                 <span class="hud-pwd-code">${escapeHtml(item.passwords.join(' / '))}</span>
               </div>`
            : '';
        const warnHtml = item.warningText
          ? `<div class="hud-warn-strip">
               <span class="hud-warn-icon">${iconHtml('alertTriangle', 12)}</span>
               <span class="hud-warn-text">${escapeHtml(item.warningText)}</span>
             </div>`
          : '';
        const hasDrawer = Boolean(item.noteExcerpt || item.image || item.elevationDetailTag);
        const drawerText = item.noteExcerpt ?? item.elevationDetailTag;
        const imgHtml = item.image
          ? `<div class="hud-thumb-wrap">
               <img class="hud-thumb-img" src="${escapeHtml(packAssetUrl(item.image))}" alt="" loading="lazy" draggable="false" />
             </div>`
          : '';
        const drawerHtml = hasDrawer
          ? `<div class="hud-hover-drawer">
               <div class="hud-hover-inner">
                 ${drawerText ? `<div class="hud-note-text">${escapeHtml(drawerText)}</div>` : ''}
                 ${imgHtml}
               </div>
             </div>`
          : '';

        return `
          <div class="hud-row ${idx === 0 && !this.snapshot.pinned ? 'is-primary' : ''}${item.isDemoted || item.isDeferred ? ' is-demoted' : ''}" data-marker-id="${escapeHtml(item.id)}">
            <div class="hud-row-top">
              ${kbdHtml}
              <span class="hud-medallion-slot">${renderNativeMedallionHtml(item.itemId, 26, false)}</span>
              <div class="hud-row-main">
                <div class="hud-row-headline">
                  <span class="hud-row-name" title="${escapeHtml(item.name)}">${escapeHtml(item.name)}</span>
                  <span class="hud-elev-chip is-${escapeHtml(item.elevationLevel)}">${elevationBadgeSvg(item.elevationLevel, 11)}<span>${escapeHtml(elevTag)}</span></span>
                </div>
                <div class="hud-row-dir" data-dir-mode="${item.inRoom ? 'room' : !item.showArrow || item.deadzone ? 'deadzone' : 'arrow'}">${renderDirectionHtml(item)}</div>
              </div>
              <div class="hud-row-act-group">
                <button type="button" class="hud-defer-btn${item.isDeferred ? ' is-active' : ''}" data-quick-defer="${escapeHtml(item.id)}" data-currently-deferred="${item.isDeferred ? '1' : '0'}" title="${item.isDeferred ? '取消稍后再拿' : '稍后再拿（暂不提醒）'}">
                  ${iconHtml('clock', 12)}
                </button>
                <button type="button" class="hud-check-btn" data-quick-mark="${escapeHtml(item.id)}" title="标为已收集">
                  ${iconHtml('check', 13)}
                </button>
              </div>
            </div>
            ${pwdHtml}
            ${warnHtml}
            ${drawerHtml}
          </div>
        `;
      })
      .join('');

    this.listEl.innerHTML = html;

    this.listEl.querySelectorAll<HTMLImageElement>('.hud-thumb-img').forEach((img) => {
      img.addEventListener('error', () => {
        const wrap = img.closest<HTMLElement>('.hud-thumb-wrap');
        if (wrap) wrap.hidden = true;
      });
      img.addEventListener('load', () => {
        this.syncNativeVisibleHeight(false);
      });
    });
  }

  private renderUndoBar(undo: ProximityHudPayload['undo']): void {
    const undoConflict = Boolean(this.snapshot.hotkeyEnabled && this.snapshot.undoHotkeyConflict);
    const undoKey = undo
      ? `${undo.markerId}:${undo.expiresAtMs}:${this.snapshot.hotkeyEnabled}:${this.snapshot.hotkeyModifier}:${undoConflict ? 1 : 0}`
      : 'none';
    if (undoKey === this.lastUndoKey) return;
    this.lastUndoKey = undoKey;

    if (!undo) {
      this.undoHostEl.hidden = true;
      this.undoHostEl.innerHTML = '';
      return;
    }

    const prefix = this.snapshot.hotkeyModifier || 'Alt';
    const btnLabel = !this.snapshot.hotkeyEnabled
      ? '撤销'
      : undoConflict
        ? '点此撤销'
        : `${prefix}+X 撤销`;
    const conflictHtml = undoConflict
      ? `<div class="hud-undo-conflict">
           <span class="hud-warn-icon">${iconHtml('alertTriangle', 12)}</span>
           <span>${escapeHtml(prefix)}+X 已被占用，可在设置切换前缀</span>
         </div>`
      : '';
    this.undoHostEl.hidden = false;
    this.undoHostEl.innerHTML = `
      <div class="hud-undo-bar${undoConflict ? ' is-conflict' : ''}">
        <div class="hud-undo-main">
          <span class="hud-undo-text">已标 <strong>[${escapeHtml(undo.elevationShortLabel)}] ${escapeHtml(undo.name)}</strong></span>
          <button type="button" class="hud-undo-btn" id="btnHudUndo">${escapeHtml(btnLabel)}</button>
        </div>
        ${conflictHtml}
      </div>
    `;
    this.undoHostEl.querySelector('#btnHudUndo')?.addEventListener('click', (e) => {
      e.stopPropagation();
      void invoke('hud_quick_undo');
    });
  }

  private observeContentHeight(): void {
    if (typeof ResizeObserver === 'undefined') return;
    this.resizeObserver = new ResizeObserver(() => {
      if (this.isResizing || this.isDragging) return;
      if (this.resizeSyncTimer !== null) {
        window.clearTimeout(this.resizeSyncTimer);
      }
      // Coalesce rapid height changes (e.g. 180ms hover-drawer transition) to avoid Win32 SetWindowPos churn
      this.resizeSyncTimer = window.setTimeout(() => {
        this.resizeSyncTimer = null;
        if (!this.isResizing && !this.isDragging) {
          this.syncNativeVisibleHeight(false);
        }
      }, 32);
    });
    this.resizeObserver.observe(this.rootEl);
  }

  private computeDesiredVisibleHeight(): number {
    if (this.isResizing) {
      const extraH =
        (this.undoHostEl.hidden ? 0 : this.undoHostEl.offsetHeight + 6) +
        (this.noticeEl.hidden ? 0 : this.noticeEl.offsetHeight + 6);
      return Math.max(88, Math.ceil(this.geom.maxHeight + extraH + HUD_PAD_SHADOW_Y));
    }
    const cardH = this.cardEl.hidden
      ? 0
      : Math.min(this.geom.maxHeight, Math.ceil(this.cardEl.scrollHeight + 2));
    const undoH = this.undoHostEl.hidden ? 0 : Math.ceil(this.undoHostEl.offsetHeight + 6);
    const noticeH = this.noticeEl.hidden ? 0 : Math.ceil(this.noticeEl.offsetHeight + 6);
    return Math.max(56, cardH + undoH + noticeH + HUD_PAD_SHADOW_Y);
  }

  private syncNativeVisibleHeight(force: boolean): void {
    if (!this.snapshot.visible && !force) return;
    const nextH = this.computeDesiredVisibleHeight();
    if (!force && Math.abs(nextH - this.lastSentVisibleHeight) < 2) {
      return;
    }
    this.lastSentVisibleHeight = nextH;
    this.scheduleGeometrySync({
      x: this.geom.x,
      y: this.geom.y,
      width: this.geom.width,
      maxHeight: this.geom.maxHeight,
      visibleHeight: nextH,
      persist: false,
      resizing: this.isResizing,
    });
  }

  private scheduleGeometrySync(payload: {
    x: number;
    y: number;
    width: number;
    maxHeight: number;
    visibleHeight: number;
    persist: boolean;
    resizing: boolean;
  }): void {
    this.pendingGeomPayload = payload;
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
    const req = this.pendingGeomPayload;
    if (!req) return;
    this.pendingGeomPayload = null;
    void invoke<HudGeometry>('hud_set_geometry', {
      x: Math.round(req.x),
      y: Math.round(req.y),
      width: Math.round(req.width),
      maxHeight: Math.round(req.maxHeight),
      visibleHeight: Math.round(req.visibleHeight),
      persist: req.persist,
      resizing: req.resizing,
    })
      .then((res) => {
        if (!this.isDragging && !this.isResizing) {
          this.geom = res;
          this.lastSentVisibleHeight = res.visibleHeight;
          this.applyContainerStyle();
        }
        if (req.persist && res.avoidedMinimap) {
          this.showInlineNotice('已自动避让游戏左上角小地图区域');
        }
      })
      .catch(() => {
        // Ignore transient IPC cancellation
      });
  }

  private bindInteractions(): void {
    // 0. Pinned tracking card actions (skip / cancel / quick-mark / open in main)
    this.pinHostEl.addEventListener('click', (e) => {
      if (!this.interactive) return;
      const target = e.target as HTMLElement | null;
      if (target?.closest('[data-pin-skip]')) {
        e.stopPropagation();
        void invoke('skip_navigation_target');
        return;
      }
      if (target?.closest('[data-pin-clear]')) {
        e.stopPropagation();
        void invoke('clear_navigation_target');
        return;
      }
      const markBtn = target?.closest<HTMLButtonElement>('[data-quick-mark]');
      if (markBtn) {
        e.stopPropagation();
        const markerId = markBtn.dataset.quickMark;
        if (markerId) {
          void invoke('hud_quick_mark_marker', { markerId });
        }
        return;
      }
      const card = target?.closest<HTMLElement>('.hud-pin-card[data-pin-marker-id]');
      const markerId = card?.dataset.pinMarkerId;
      if (markerId) {
        void invoke('hud_open_marker_in_main', { markerId });
      }
    });

    // 1. Click row body (open in main), quick-defer clock button, or quick-mark ✓ button
    this.listEl.addEventListener('click', (e) => {
      if (!this.interactive) return;
      const target = e.target as HTMLElement | null;
      const deferBtn = target?.closest<HTMLButtonElement>('[data-quick-defer]');
      if (deferBtn) {
        e.stopPropagation();
        const markerId = deferBtn.dataset.quickDefer;
        const wasDeferred = deferBtn.dataset.currentlyDeferred === '1';
        if (markerId) {
          void invoke('set_marker_deferred', {
            id: markerId,
            deferred: !wasDeferred,
            reason: null,
          }).then(() => {
            this.showInlineNotice(wasDeferred ? '已取消「稍后再拿」' : '已标记「稍后再拿」');
          });
        }
        return;
      }
      const markBtn = target?.closest<HTMLButtonElement>('[data-quick-mark]');
      if (markBtn) {
        e.stopPropagation();
        const markerId = markBtn.dataset.quickMark;
        if (markerId) {
          void invoke('hud_quick_mark_marker', { markerId });
        }
        return;
      }
      const row = target?.closest<HTMLElement>('.hud-row[data-marker-id]');
      const markerId = row?.dataset.markerId;
      if (markerId) {
        void invoke('hud_open_marker_in_main', { markerId });
      }
    });

    // 2. Drag header to reposition (Pointer Capture -> Rust SWP_NOACTIVATE)
    this.headerEl.addEventListener('pointerdown', (e) => {
      if (!this.interactive || e.button !== 0) return;
      e.preventDefault();
      this.isDragging = true;
      this.headerEl.setPointerCapture(e.pointerId);
      const startScreenX = e.screenX;
      const startScreenY = e.screenY;
      const startX = this.geom.x;
      const startY = this.geom.y;
      const fixedVisH = this.computeDesiredVisibleHeight();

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
          maxHeight: this.geom.maxHeight,
          visibleHeight: fixedVisH,
          persist: false,
          resizing: true,
        });
      };

      const finish = () => {
        if (!this.isDragging) return;
        this.isDragging = false;
        this.headerEl.removeEventListener('pointermove', onMove);
        this.headerEl.removeEventListener('pointerup', finish);
        this.headerEl.removeEventListener('pointercancel', finish);
        try {
          if (this.headerEl.hasPointerCapture(e.pointerId)) {
            this.headerEl.releasePointerCapture(e.pointerId);
          }
        } catch {
          // ignore
        }
        this.scheduleGeometrySync({
          x: this.geom.x,
          y: this.geom.y,
          width: this.geom.width,
          maxHeight: this.geom.maxHeight,
          visibleHeight: this.computeDesiredVisibleHeight(),
          persist: true,
          resizing: false,
        });
      };

      this.headerEl.addEventListener('pointermove', onMove);
      this.headerEl.addEventListener('pointerup', finish);
      this.headerEl.addEventListener('pointercancel', finish);
    });

    // 3. Resize edges / bottom-right corner (changes container width & maxHeight only; fixed font sizes)
    this.cardEl.querySelectorAll<HTMLElement>('[data-resize]').forEach((handle) => {
      const axis = handle.dataset.resize as ResizeAxis;
      handle.addEventListener('pointerdown', (e) => {
        if (!this.interactive || e.button !== 0) return;
        e.preventDefault();
        e.stopPropagation();
        this.isResizing = true;
        this.cardEl.classList.add('is-resizing');
        handle.setPointerCapture(e.pointerId);

        const startScreenX = e.screenX;
        const startScreenY = e.screenY;
        const startX = this.geom.x;
        const startY = this.geom.y;
        const startW = this.geom.width;
        const startH = this.geom.maxHeight;

        this.applyContainerStyle();
        this.updateHeaderBadge();
        this.scheduleGeometrySync({
          x: startX,
          y: startY,
          width: startW,
          maxHeight: startH,
          visibleHeight: this.computeDesiredVisibleHeight(),
          persist: false,
          resizing: true,
        });

        const onMove = (me: PointerEvent) => {
          if (!this.isResizing) return;
          const dx = Math.round(me.screenX - startScreenX);
          const dy = Math.round(me.screenY - startScreenY);

          let nx = startX;
          let nw = startW;
          let nh = startH;

          if (axis === 'right' || axis === 'corner') {
            nw = clamp(startW + dx, HUD_MIN_W, HUD_MAX_W);
          } else if (axis === 'left') {
            nw = clamp(startW - dx, HUD_MIN_W, HUD_MAX_W);
            nx = startX + (startW - nw);
          }

          if (axis === 'bottom' || axis === 'corner') {
            nh = clamp(startH + dy, HUD_MIN_H, HUD_MAX_H);
          }

          this.geom.x = nx;
          this.geom.y = startY;
          this.geom.width = nw;
          this.geom.maxHeight = nh;
          this.applyContainerStyle();
          this.updateHeaderBadge();
          this.scheduleGeometrySync({
            x: nx,
            y: startY,
            width: nw,
            maxHeight: nh,
            visibleHeight: this.computeDesiredVisibleHeight(),
            persist: false,
            resizing: true,
          });
        };

        const finish = () => {
          if (!this.isResizing) return;
          this.isResizing = false;
          this.cardEl.classList.remove('is-resizing');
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
          this.applyContainerStyle();
          this.updateHeaderBadge();
          const finalVisH = this.computeDesiredVisibleHeight();
          this.lastSentVisibleHeight = finalVisH;
          this.scheduleGeometrySync({
            x: this.geom.x,
            y: this.geom.y,
            width: this.geom.width,
            maxHeight: this.geom.maxHeight,
            visibleHeight: finalVisH,
            persist: true,
            resizing: false,
          });
        };

        handle.addEventListener('pointermove', onMove);
        handle.addEventListener('pointerup', finish);
        handle.addEventListener('pointercancel', finish);
      });
    });
  }
}

function renderDirectionHtml(item: ProximityHudItem): string {
  if (item.inRoom) {
    return `<span class="hud-tier-muted">${escapeHtml(item.distanceTier)}</span>`;
  }
  if (!item.showArrow || item.deadzone) {
    return `<span class="hud-tier-strong">${escapeHtml(item.distanceTier)}</span>`;
  }
  return `
    <span class="hud-dir-accent">
      <svg class="hud-dir-arrow" data-unwrapped-deg="${item.relDeg}" width="11" height="11" viewBox="0 0 16 16" style="transform:rotate(${item.relDeg}deg);" fill="currentColor" aria-hidden="true">
        <path d="M8 2.2L12.6 13.2L8 10.6L3.4 13.2Z"/>
      </svg>
      <span class="hud-dir-label">${escapeHtml(item.dirLabel)}</span>
    </span>
    <span class="hud-tier-sep">· ${escapeHtml(item.distanceTier)}</span>
  `;
}

function renderPinnedDirectionHtml(pinned: ProximityHudPinnedItem): string {
  if (!pinned.showArrow) {
    const txt =
      pinned.dirLabel === pinned.distanceText
        ? pinned.dirLabel
        : `${pinned.dirLabel} · ${pinned.distanceText}`;
    return `<span class="hud-tier-strong">${escapeHtml(txt)}</span>`;
  }
  return `
    <span class="hud-dir-accent">
      <svg class="hud-dir-arrow" data-unwrapped-deg="${pinned.relDeg}" width="11" height="11" viewBox="0 0 16 16" style="transform:rotate(${pinned.relDeg}deg);" fill="currentColor" aria-hidden="true">
        <path d="M8 2.2L12.6 13.2L8 10.6L3.4 13.2Z"/>
      </svg>
      <span class="hud-dir-label">${escapeHtml(pinned.dirLabel)}</span>
    </span>
    <span class="hud-tier-sep">· ${escapeHtml(pinned.distanceText)}</span>
  `;
}

function buildStructureKey(snap: ProximityHudPayload): string {
  const parts = [
    snap.hotkeyEnabled ? '1' : '0',
    snap.hotkeyModifier,
    (snap.hotkeyConflictSlots ?? []).join(','),
    snap.pinned ? 'P' : 'N',
  ];
  for (const it of snap.items) {
    parts.push(
      `${it.id}|${it.slotIndex}|${it.itemId}|${it.name}|${it.elevationLevel}|${it.elevationShortLabel}|${it.passwords.join('/')}|${it.warningText ?? ''}|${it.noteExcerpt ?? ''}|${it.image ?? ''}|${it.isDemoted ? 1 : 0}|${it.isDeferred ? 1 : 0}`,
    );
  }
  return parts.join(';;');
}

function unwrapAngleDeg(prevDeg: number, targetDeg: number): number {
  let delta = ((targetDeg - prevDeg + 180) % 360 + 360) % 360 - 180;
  if (delta <= -180) delta += 360;
  return prevDeg + delta;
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

function cssAttrEscape(text: string): string {
  return text.replace(/\\/g, '\\\\').replace(/"/g, '\\"');
}
