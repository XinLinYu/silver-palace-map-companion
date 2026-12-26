import {
  ELEVATION_LEVELS,
  elevationBadgeSvg,
  formatElevationShortTag,
  getElevationShortLabel,
  resolveMarkerElevation,
} from '../elevation';
import {
  getResolvedLocale,
  localizeDeferredReason,
  localizeDistrict,
  localizeItem,
  localizeMarkerName,
  t,
} from '../i18n';
import { iconHtml } from '../icons';
import { crystalText, isCrystal } from '../crystals';
import { packAssetUrl, renderNativeMedallionHtml } from '../markerVisuals';
import { localizeObjective } from '../searchMatch';
import type { DeferredReasonPreset, ElevationLevel, MarkerRecord } from '../types';

const DEFERRED_REASONS: readonly DeferredReasonPreset[] = ['缺前置', '等时间', '找不到', '打不过'];

export interface DetailPopoverCallbacks {
  onClose: () => void;
  onSelectSibling: (marker: MarkerRecord) => void;
  onToggleCollected: (marker: MarkerRecord) => void;
  onPinNavigation: (marker: MarkerRecord) => void;
  onClearNavigation: () => void;
  onSetDeferred: (markerId: string, deferred: boolean, reason: string) => void;
  onSaveNote: (markerId: string, note: string) => void;
  onSetElevation: (markerId: string, level: ElevationLevel | null) => void;
  onOpenLightbox: (imgUrl: string) => void;
  onCopyFeedback: (msg: string) => void;
}

export class DetailPopover {
  private el: HTMLElement;
  private callbacks: DetailPopoverCallbacks;
  private closeTimer: number | null = null;
  private currentMarkerId: string | null = null;
  private currentMarkerRef: MarkerRecord | null = null;
  private lastRenderKey = '';

  constructor(container: HTMLElement, callbacks: DetailPopoverCallbacks) {
    this.el = container;
    this.callbacks = callbacks;
  }

  public render(opts: {
    marker: MarkerRecord | null;
    siblings: MarkerRecord[];
    collectedSet: Set<string>;
    elevationOverrides: Record<string, ElevationLevel>;
    isPinned?: boolean;
    isDeferred?: boolean;
    deferredReason?: string;
    customNote?: string;
    itemLabel?: string;
    instant?: boolean;
  }): void {
    const {
      marker,
      siblings,
      collectedSet,
      elevationOverrides,
      isPinned = false,
      isDeferred = false,
      deferredReason = '',
      customNote,
      itemLabel,
      instant,
    } = opts;

    if (!marker) {
      this.currentMarkerId = null;
      this.currentMarkerRef = null;
      this.lastRenderKey = '';
      if (this.el.hidden) {
        this.el.classList.remove('is-open', 'is-switching', 'is-closing');
        this.el.innerHTML = '';
        return;
      }
      if (this.closeTimer !== null) {
        window.clearTimeout(this.closeTimer);
        this.closeTimer = null;
      }
      if (instant) {
        this.el.classList.remove('is-open', 'is-switching', 'is-closing');
        this.el.hidden = true;
        this.el.innerHTML = '';
        return;
      }
      this.el.classList.remove('is-open', 'is-switching');
      this.el.classList.add('is-closing');
      this.closeTimer = window.setTimeout(() => {
        this.el.classList.remove('is-open', 'is-switching', 'is-closing');
        this.el.hidden = true;
        this.el.innerHTML = '';
        this.closeTimer = null;
      }, 170);
      return;
    }

    if (this.closeTimer !== null) {
      window.clearTimeout(this.closeTimer);
      this.closeTimer = null;
    }

    const wasHidden = this.el.hidden || this.el.classList.contains('is-closing');
    const markerChanged = this.currentMarkerId !== marker.id;
    const collected = collectedSet.has(marker.id);
    const elev = resolveMarkerElevation(marker, elevationOverrides);
    const sibKey = siblings
      .map((s) => `${s.id}:${collectedSet.has(s.id) ? 1 : 0}:${elevationOverrides[s.id] ?? ''}`)
      .join(',');
    const loc = getResolvedLocale();
    const renderKey = [
      loc,
      marker.id,
      collected ? '1' : '0',
      elev.level,
      elev.isOverridden ? '1' : '0',
      isPinned ? '1' : '0',
      isDeferred ? '1' : '0',
      deferredReason,
      customNote ?? '',
      itemLabel ?? '',
      sibKey,
    ].join('|');

    if (!wasHidden && !markerChanged && this.currentMarkerRef === marker && renderKey === this.lastRenderKey) {
      return;
    }

    // Preserve scroll position, unsaved note draft & caret position when re-rendering the same marker
    const savedScrollTop = !markerChanged && !wasHidden ? this.el.scrollTop : 0;
    let preservedDraft: string | null = null;
    let preservedFocused = false;
    let preservedSelStart: number | null = null;
    let preservedSelEnd: number | null = null;
    if (!markerChanged && !wasHidden) {
      const prevInput = this.el.querySelector<HTMLInputElement>('#inpCustomNote');
      if (prevInput) {
        preservedFocused = document.activeElement === prevInput;
        if (preservedFocused || prevInput.value !== (customNote ?? '')) {
          preservedDraft = prevInput.value;
          preservedSelStart = prevInput.selectionStart;
          preservedSelEnd = prevInput.selectionEnd;
        }
      }
    }
    this.currentMarkerId = marker.id;
    this.currentMarkerRef = marker;
    this.lastRenderKey = renderKey;

    this.el.classList.remove('is-closing');
    this.el.hidden = false;
    if (wasHidden) {
      this.el.classList.remove('is-open', 'is-switching');
      void this.el.offsetWidth;
      this.el.classList.add('is-open');
    } else if (markerChanged) {
      this.el.classList.remove('is-open', 'is-switching');
      void this.el.offsetWidth;
      this.el.classList.add('is-switching');
    }

    const medallionHtml = renderNativeMedallionHtml(marker.itemId, 42, collected, elev.level);

    const siblingsHtml =
      siblings.length > 1
        ? `
        <div class="sibling-bar">
          <div class="sibling-bar-label">${escapeHtml(t('detail.siblingsHeader', { count: siblings.length }))}</div>
          <div class="sibling-tabs">
            ${siblings
              .map((s, idx) => {
                const isAct = s.id === marker.id;
                const isDone = collectedSet.has(s.id);
                const sibElev = resolveMarkerElevation(s, elevationOverrides);
                const shortLabel = localizeMarkerName(
                  s.title || s.name.split('-')[0],
                  s.itemId,
                  '',
                  loc,
                  s.title,
                );
                return `<button type="button" class="sibling-tab ${isAct ? 'active' : ''} ${isDone ? 'done' : ''}" data-sibling-id="${escapeHtml(s.id)}">${idx + 1}. <span class="sibling-elev is-${sibElev.level}">[${escapeHtml(formatElevationShortTag(sibElev))}]</span> ${escapeHtml(shortLabel)}</button>`;
              })
              .join('')}
          </div>
        </div>
      `
        : '';

    const elevPillText =
      elev.level === 'unknown'
        ? `${elev.shortLabel}? · ${elev.detailTag}`
        : elev.detailTag.includes(elev.shortLabel)
          ? elev.detailTag
          : `${elev.shortLabel} · ${elev.detailTag}`;

    const locDeferredReason = deferredReason ? localizeDeferredReason(deferredReason, loc) : '';
    const elevRowHtml = `
      <div class="detail-elev-row">
        <span class="elev-semantic-pill is-${elev.level}">
          ${elevationBadgeSvg(elev.level, 13)}
          <span>${escapeHtml(elevPillText)}</span>
        </span>
        ${elev.isOverridden ? `<span class="elev-custom-tag">${escapeHtml(t('detail.elevCustomTag'))}</span>` : ''}
        ${
          !collected && isDeferred
            ? `<span class="detail-deferred-pill">${iconHtml('clock', 11)}<span>${escapeHtml(t('detail.deferredTag'))}${locDeferredReason ? ` · ${escapeHtml(locDeferredReason)}` : ''}</span></span>`
            : ''
        }
      </div>
    `;

    const elevEditorHtml = `
      <div class="elev-editor-block">
        <div class="elev-editor-head">
          <span>${escapeHtml(t('detail.elevEditorTitle'))}</span>
          ${elev.isOverridden ? `<button type="button" class="elev-reset-btn" id="btnResetElev">${escapeHtml(t('detail.elevReset'))}</button>` : ''}
        </div>
        <div class="elev-editor-grid">
          ${ELEVATION_LEVELS.map((lvl) => {
            const isAct = elev.level === lvl;
            const lbl = lvl === 'unknown' ? `${getElevationShortLabel('unknown')}?` : getElevationShortLabel(lvl);
            return `<button type="button" class="elev-opt-btn is-${lvl} ${isAct ? 'active' : ''}" data-elev-level="${lvl}">${escapeHtml(lbl)}</button>`;
          }).join('')}
        </div>
      </div>
    `;

    const passwordsHtml = marker.passwords
      .map(
        (pwd) => `
        <div class="pwd-callout">
          <div>
            <div class="pwd-label">${escapeHtml(t('detail.pwdLabel'))}</div>
            <div class="pwd-code">${escapeHtml(pwd)}</div>
          </div>
          <button type="button" class="tb-btn primary" data-copy-pwd="${escapeHtml(pwd)}">
            ${iconHtml('copy', 14)}
            <span>${escapeHtml(t('detail.copy'))}</span>
          </button>
        </div>
      `,
      )
      .join('');

    const objectiveLabel = localizeObjective(marker.objective);
    const objectiveHtml = objectiveLabel
      ? `<div class="detail-objective-tag">${escapeHtml(objectiveLabel)}</div>`
      : '';

    const origNote = (marker.note ?? '').trim();
    const noteHtml = origNote ? `<div class="detail-note">${escapeHtml(origNote)}</div>` : '';

    const rewardNoteText = (marker.rewardNote ?? '').trim();
    const rewardNoteHtml =
      rewardNoteText && rewardNoteText !== origNote
        ? `<div class="detail-reward-note"><span class="detail-reward-note-label">${escapeHtml(t('detail.rewardNoteLabel'))}</span>${escapeHtml(rewardNoteText)}</div>`
        : '';

    const imgUrl = marker.image ? packAssetUrl(marker.image) : null;
    const imgHtml = imgUrl
      ? `<div class="detail-screenshot-wrap" title="${escapeHtml(t('detail.zoomImageTip'))}"><img class="detail-screenshot" id="detailShotImg" src="${escapeHtml(imgUrl)}" alt="${escapeHtml(marker.name)}" loading="lazy" /></div>`
      : '';

    const rewardsHtml =
      marker.crystal || marker.rewards.length > 0
        ? `<div class="reward-list"><span class="reward-tag sp-crystal" title="${escapeHtml(marker.crystal?.evidence ?? '')}">${escapeHtml(crystalText(marker, true))}</span>${marker.rewards.filter(r => !isCrystal(r.name))
            .map((r) => `<span class="reward-tag">${escapeHtml(r.name)} ×${r.count}</span>`)
            .join('')}</div>`
        : '';

    const quickNavDeferHtml = !collected
      ? `
      <div class="detail-quick-actions">
        <button type="button" class="tb-btn detail-qa-btn ${isPinned ? 'active' : ''}" id="btnDetailPinNav">
          ${iconHtml('navigation', 14)}
          <span>${escapeHtml(isPinned ? t('detail.trackingCancel') : t('detail.trackThis'))}</span>
        </button>
        <button type="button" class="tb-btn detail-qa-btn ${isDeferred ? 'is-deferred-active' : ''}" id="btnDetailToggleDefer">
          ${iconHtml('clock', 14)}
          <span>${escapeHtml(isDeferred ? t('detail.deferActiveBtn') : t('detail.deferBtn'))}</span>
        </button>
      </div>
      ${
        isDeferred
          ? `<div class="detail-reason-box">
               <span class="detail-reason-label">${escapeHtml(t('detail.deferReasonTitle'))}:</span>
               <div class="detail-reason-pills">
                 ${DEFERRED_REASONS.map(
                   (r) =>
                     `<button type="button" class="detail-reason-pill ${deferredReason === r ? 'active' : ''}" data-defer-reason="${r}">${escapeHtml(localizeDeferredReason(r, loc))}</button>`,
                 ).join('')}
               </div>
             </div>`
          : ''
      }
    `
      : '';

    const displayTitle = localizeMarkerName(
      marker.title ? `${marker.name} · ${marker.title}` : marker.name,
      marker.itemId,
      marker.resolvedRegion,
      loc,
      marker.title,
    );
    const displayRegion = localizeDistrict(marker.resolvedRegion, loc);
    const displayItemType = localizeItem(marker.itemId, itemLabel ?? marker.itemId, loc);

    this.el.innerHTML = `
      ${siblingsHtml}
      <div class="detail-head">
        ${medallionHtml}
        <div class="detail-title-wrap">
          <div class="detail-title">${escapeHtml(displayTitle)}</div>
          <div class="detail-sub">
            ${escapeHtml(displayRegion)} · ${escapeHtml(displayItemType)} · #${escapeHtml(marker.id)}${
              marker.provisional ? ` · ${escapeHtml(t('detail.provisionalTag'))}` : ''
            }
          </div>
          ${elevRowHtml}
        </div>
        <button type="button" class="tb-btn icon-only" id="btnCloseDetail" title="${escapeHtml(t('app.close'))}">${iconHtml('x', 16)}</button>
      </div>
      ${passwordsHtml}
      ${quickNavDeferHtml}
      ${objectiveHtml}
      ${noteHtml}
      ${rewardNoteHtml}
      ${imgHtml}
      ${rewardsHtml}
      ${elevEditorHtml}
      <div class="note-editor-row">
        <input class="tb-input" id="inpCustomNote" type="text" placeholder="${escapeHtml(t('detail.notePlaceholder'))}" value="${escapeHtml(preservedDraft ?? customNote ?? '')}" />
        <button type="button" class="tb-btn" id="btnSaveNote">${escapeHtml(t('detail.noteSave'))}</button>
      </div>
      <div class="detail-footer">
        <button type="button" class="tb-btn ${collected ? '' : 'primary'}" id="btnToggleMarkerDone">
          ${iconHtml(collected ? 'rotateCcw' : 'check', 16)}
          <span>${escapeHtml(collected ? t('detail.markUncollected') : t('detail.markCollected'))}</span>
        </button>
      </div>
    `;

    this.el.querySelectorAll<HTMLButtonElement>('[data-sibling-id]').forEach((btn) => {
      btn.addEventListener('click', () => {
        const sid = btn.dataset.siblingId;
        const found = siblings.find((s) => s.id === sid);
        if (found) this.callbacks.onSelectSibling(found);
      });
    });

    this.el.querySelector('#btnCloseDetail')?.addEventListener('click', () => {
      this.callbacks.onClose();
    });

    this.el.querySelector('#btnToggleMarkerDone')?.addEventListener('click', () => {
      this.callbacks.onToggleCollected(marker);
    });

    this.el.querySelector('#btnDetailPinNav')?.addEventListener('click', () => {
      if (isPinned) {
        this.callbacks.onClearNavigation();
      } else {
        this.callbacks.onPinNavigation(marker);
      }
    });

    this.el.querySelector('#btnDetailToggleDefer')?.addEventListener('click', () => {
      this.callbacks.onSetDeferred(marker.id, !isDeferred, isDeferred ? '' : deferredReason);
    });

    this.el.querySelectorAll<HTMLButtonElement>('[data-defer-reason]').forEach((btn) => {
      btn.addEventListener('click', () => {
        const picked = btn.dataset.deferReason ?? '';
        const nextReason = deferredReason === picked ? '' : picked;
        this.callbacks.onSetDeferred(marker.id, true, nextReason);
      });
    });

    this.el.querySelectorAll<HTMLButtonElement>('[data-elev-level]').forEach((btn) => {
      btn.addEventListener('click', () => {
        const lvl = btn.dataset.elevLevel as ElevationLevel | undefined;
        if (lvl && lvl !== elev.level) {
          this.callbacks.onSetElevation(marker.id, lvl);
        }
      });
    });

    this.el.querySelector('#btnResetElev')?.addEventListener('click', () => {
      this.callbacks.onSetElevation(marker.id, null);
    });

    const saveNoteAction = () => {
      const val = (this.el.querySelector('#inpCustomNote') as HTMLInputElement | null)?.value ?? '';
      this.callbacks.onSaveNote(marker.id, val);
    };
    this.el.querySelector('#btnSaveNote')?.addEventListener('click', saveNoteAction);
    const noteInputEl = this.el.querySelector('#inpCustomNote') as HTMLInputElement | null;
    noteInputEl?.addEventListener('keydown', (e) => {
      if ((e as KeyboardEvent).key === 'Enter') saveNoteAction();
    });
    if (preservedFocused && noteInputEl) {
      noteInputEl.focus();
      if (preservedSelStart !== null && preservedSelEnd !== null) {
        try {
          noteInputEl.setSelectionRange(preservedSelStart, preservedSelEnd);
        } catch {
          // ignore
        }
      }
    }

    this.el.querySelectorAll<HTMLButtonElement>('[data-copy-pwd]').forEach((btn) => {
      btn.addEventListener('click', async () => {
        const pwd = btn.dataset.copyPwd;
        if (!pwd) return;
        let copied = false;
        if (navigator.clipboard && typeof navigator.clipboard.writeText === 'function') {
          try {
            await navigator.clipboard.writeText(pwd);
            copied = true;
          } catch {
            copied = false;
          }
        }
        if (!copied) {
          try {
            const ta = document.createElement('textarea');
            ta.value = pwd;
            ta.setAttribute('readonly', '');
            ta.style.position = 'fixed';
            ta.style.opacity = '0';
            ta.style.pointerEvents = 'none';
            document.body.appendChild(ta);
            ta.select();
            ta.setSelectionRange(0, pwd.length);
            copied = document.execCommand('copy');
            ta.remove();
          } catch {
            copied = false;
          }
        }
        this.callbacks.onCopyFeedback(copied ? t('detail.copiedPwd', { pwd }) : t('detail.copyFailed'));
        btn.classList.add('active');
        const label = btn.querySelector('span');
        if (label) label.textContent = copied ? '✓' : '!';
        window.setTimeout(() => {
          btn.classList.remove('active');
          if (label) label.textContent = t('detail.copy');
        }, 1100);
      });
    });

    const imgEl = this.el.querySelector('#detailShotImg') as HTMLImageElement | null;
    if (imgEl && imgUrl) {
      imgEl.addEventListener('click', () => this.callbacks.onOpenLightbox(imgUrl));
      imgEl.addEventListener('error', () => {
        const wrap = imgEl.closest('.detail-screenshot-wrap') as HTMLElement | null;
        if (wrap) wrap.style.display = 'none';
      });
    }

    this.el.scrollTop = savedScrollTop;
  }
}

function escapeHtml(text: string): string {
  return text
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');
}
