import '../styles-peek.css';

import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { getElevationShortLabel } from '../elevationLabels';
import { elevationBadgeSvg } from '../elevationIcons';
import {
  getResolvedLocale,
  loadLocalePreference,
  localizeCompactMarkerName,
  localizeDistanceMeters,
  localizeDistanceTier,
  localizeDistrict,
  localizeFloor,
  localizeSewerScene,
  t,
} from '../i18n';
import { iconHtml } from '../icons';
import { invokeWithRetry } from '../ipcRetry';
import { packAssetUrl, renderNativeMedallionHtml, setPackAssetRevision } from '../markerVisuals';
import type {
  AccentPreset,
  QuickPeekBootstrapPayload,
  QuickPeekPayload,
  ThemeChangedPayload,
  ThemeMode,
} from '../types';

export class QuickPeekOverlay {
  private host: HTMLElement;
  private rootEl!: HTMLElement;
  private cardEl!: HTMLElement;
  private resizeObserver: ResizeObserver | null = null;
  private syncTimer: number | null = null;
  private lastSentHeight = 0;

  private payload: QuickPeekPayload = {
    visible: false,
    sourceKind: 'empty',
    markerId: null,
    itemId: null,
    name: '',
    region: '',
    elevationLevel: 'ground',
    stage: 'direct',
    floorLabel: null,
    distanceMeters: null,
    distanceTierKey: null,
    distanceText: '',
    passwords: [],
    warningText: null,
    noteExcerpt: null,
    image: null,
    entryId: null,
    entrySceneName: null,
    mode: 'hold',
    hotkeyLabel: 'Alt+Q',
  };

  constructor(container: HTMLElement) {
    this.host = container;
    document.documentElement.classList.add('peek-window-mode');
    document.body.classList.add('peek-window-mode');
    this.mountShell();
    void this.init();
  }

  private mountShell(): void {
    this.host.innerHTML = `
      <div class="peek-root" id="peekRoot">
        <div class="peek-card" id="peekCard"></div>
      </div>
    `;
    this.rootEl = this.host.querySelector('#peekRoot') as HTMLElement;
    this.cardEl = this.host.querySelector('#peekCard') as HTMLElement;

    if (typeof ResizeObserver !== 'undefined') {
      this.resizeObserver = new ResizeObserver(() => {
        if (!this.payload.visible) return;
        if (this.syncTimer !== null) window.clearTimeout(this.syncTimer);
        this.syncTimer = window.setTimeout(() => {
          this.syncTimer = null;
          this.syncWindowHeight();
        }, 20);
      });
      this.resizeObserver.observe(this.rootEl);
    }
  }

  private async init(): Promise<void> {
    let receivedUpdate = false;
    await listen<QuickPeekPayload>('quick-peek-updated', (ev) => {
      receivedUpdate = true;
      const current = this.payload;
      const next = ev.payload;
      if (current.visible && next.visible && current.mode === 'hold' && next.mode === 'hold'
        && current.image && current.image === next.image && current.markerId === next.markerId
        && current.entryId === next.entryId && current.sourceKind === next.sourceKind
        && this.cardEl.querySelector('#peekImg')) return;
      this.payload = next;
      this.render();
    });

    await listen<ThemeChangedPayload>('theme-changed', (ev) => {
      this.applyTheme(ev.payload.themeMode, ev.payload.accentPreset);
    });

    await listen<string>('locale-changed', async (ev) => {
      await loadLocalePreference(ev.payload);
      if (this.payload.visible) {
        this.render();
      }
    });

    await listen<string>('pack-revision-changed', (ev) => {
      setPackAssetRevision(ev.payload);
      if (this.payload.visible) {
        this.render();
      }
    });

    try {
      const boot = await invokeWithRetry<QuickPeekBootstrapPayload>('get_quick_peek_initial_state');
      this.applyTheme(boot.themeMode, boot.accentPreset);
      await loadLocalePreference(boot.locale);
      if (boot.packRevision) {
        setPackAssetRevision(boot.packRevision);
      }
      // A slow locale load must not hide a preview opened after the bootstrap snapshot.
      if (!receivedUpdate) this.payload = boot.payload;
      this.render();
    } catch (err) {
      console.error('[QuickPeek] bootstrap failed:', err);
    }
  }

  private applyTheme(mode: ThemeMode, preset: AccentPreset): void {
    document.documentElement.dataset.theme = mode;
    document.documentElement.dataset.accent = preset;
  }

  private syncWindowHeight(): void {
    if (!this.payload.visible) return;
    const desired = Math.max(120, Math.min(520, Math.ceil(this.rootEl.scrollHeight + 4)));
    if (Math.abs(desired - this.lastSentHeight) < 2) return;
    this.lastSentHeight = desired;
    void invoke('peek_sync_height', { height: desired }).catch(() => {});
  }

  private render(): void {
    const p = this.payload;
    this.rootEl.classList.toggle('is-visible', p.visible);
    if (!p.visible) {
      this.lastSentHeight = 0;
      return;
    }

    const loc = getResolvedLocale();
    const hk = p.hotkeyLabel || 'Alt+Q';
    const mainKey = hk.split('+').pop() || hk;
    const footHint =
      p.mode === 'toggle'
        ? t('peek.footerToggle', { hotkey: hk })
        : t('peek.footerHold', { key: mainKey });

    if (p.sourceKind === 'empty') {
      this.cardEl.innerHTML = `
        <div class="peek-empty">
          <div class="peek-empty-title">${escapeHtml(t('peek.emptyTitle'))}</div>
          <div class="peek-empty-desc">${escapeHtml(t('peek.emptyDesc', { hotkey: hk }))}</div>
        </div>
        <div class="peek-foot">
          <span>${escapeHtml(footHint)}</span>
        </div>
      `;
      this.syncWindowHeight();
      return;
    }

    const isSewer = p.sourceKind === 'pinned_sewer_entry';
    const badgeText = isSewer
      ? t('peek.sewerEntryBadge')
      : p.sourceKind === 'pinned_marker'
        ? t('peek.pinnedBadge')
        : t('peek.nearbyBadge');

    const distText =
      p.distanceMeters !== null && p.distanceMeters !== undefined
        ? localizeDistanceMeters(p.distanceMeters, p.distanceText, loc)
        : p.distanceTierKey
          ? localizeDistanceTier(p.distanceTierKey, p.distanceText, loc)
          : localizeDistanceMeters(null, p.distanceText, loc);

    const regionText = p.region ? localizeDistrict(p.region, loc) : '';
    const metaParts = [regionText, distText].filter(Boolean);

    const displayName = isSewer
      ? p.entrySceneName
        ? localizeSewerScene('', p.entrySceneName, loc)
        : localizeCompactMarkerName(p.name, p.itemId ?? '', loc)
      : localizeCompactMarkerName(p.name, p.itemId ?? '', loc);

    const elevLabel = isSewer
      ? t('hud.sewerEntryTag')
      : getElevationShortLabel(p.elevationLevel);
    const elevCls = isSewer ? 'is-low' : `is-${p.elevationLevel}`;

    const leadIconHtml = p.itemId
      ? `<span class="peek-medallion">${renderNativeMedallionHtml(p.itemId, 30, false)}</span>`
      : `<span class="peek-medallion">${iconHtml('navigation', 18)}</span>`;

    const imgUrl = p.image ? packAssetUrl(p.image) : null;
    const mediaHtml = imgUrl
      ? `<div class="peek-media-wrap">
           <img class="peek-img" id="peekImg" src="${escapeHtml(imgUrl)}" alt="${escapeHtml(displayName)}" decoding="async" />
         </div>`
      : `<div class="peek-media-placeholder">
           ${iconHtml('image', 20)}
           <span>${escapeHtml(t('peek.noImageHint'))}</span>
         </div>`;

    const sewerTargetSub =
      isSewer && p.floorLabel
        ? `<div class="peek-note-text">${escapeHtml(localizeCompactMarkerName(p.name, p.itemId ?? '', loc))} · ${escapeHtml(t('hud.stageSewerSub', { floor: localizeFloor(p.floorLabel, loc) }))}</div>`
        : '';

    const pwdHtml =
      p.passwords.length > 0
        ? `<div class="peek-pwd-bar">
             <span class="peek-pwd-label">${escapeHtml(t('hud.pwdLabel'))}</span>
             <span class="peek-pwd-code">${escapeHtml(p.passwords.join(' / '))}</span>
           </div>`
        : '';

    const warnHtml = p.warningText
      ? `<div class="peek-warn-bar">
           ${iconHtml('alertTriangle', 13)}
           <span>${escapeHtml(p.warningText)}</span>
         </div>`
      : '';

    const noteHtml = p.noteExcerpt
      ? `<div class="peek-note-text">${escapeHtml(p.noteExcerpt)}</div>`
      : '';

    const hasDetails = Boolean(sewerTargetSub || pwdHtml || warnHtml || noteHtml);
    const idTag = isSewer && p.entryId ? `#${p.entryId}` : p.markerId ? `#${p.markerId}` : '';

    this.cardEl.innerHTML = `
      <div class="peek-head">
        <div class="peek-head-left">
          ${leadIconHtml}
          <div class="peek-title-wrap">
            <div class="peek-badge-row">
              <span class="peek-source-badge${isSewer ? ' is-sewer' : ''}">${escapeHtml(badgeText)}</span>
              ${metaParts.length > 0 ? `<span class="peek-meta-dist">${escapeHtml(metaParts.join(' · '))}</span>` : ''}
            </div>
            <div class="peek-name" title="${escapeHtml(displayName)}">${escapeHtml(displayName)}</div>
          </div>
        </div>
        <span class="peek-elev-chip ${escapeHtml(elevCls)}">${elevationBadgeSvg(isSewer ? 'low' : p.elevationLevel, 11)}<span>${escapeHtml(elevLabel)}</span></span>
      </div>
      ${mediaHtml}
      ${hasDetails ? `<div class="peek-details">${sewerTargetSub}${pwdHtml}${warnHtml}${noteHtml}</div>` : ''}
      <div class="peek-foot">
        <span>${escapeHtml(footHint)}</span>
        ${idTag ? `<span class="peek-foot-id">${escapeHtml(idTag)}</span>` : ''}
      </div>
    `;

    const imgEl = this.cardEl.querySelector<HTMLImageElement>('#peekImg');
    if (imgEl) {
      imgEl.addEventListener('load', () => {
        this.syncWindowHeight();
      });
      imgEl.addEventListener('error', () => {
        const wrap = imgEl.closest<HTMLElement>('.peek-media-wrap');
        if (wrap) {
          wrap.innerHTML = `<div class="peek-media-placeholder">${iconHtml('alertTriangle', 18)}<span>${escapeHtml(t('peek.imgLoadFailed'))}</span></div>`;
        }
        this.syncWindowHeight();
      });
    }

    this.syncWindowHeight();
  }
}

function escapeHtml(text: string): string {
  return text
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');
}
