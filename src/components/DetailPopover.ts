import {
  ELEVATION_LEVELS,
  ELEVATION_SHORT_LABELS,
  elevationBadgeSvg,
  formatElevationShortTag,
  resolveMarkerElevation,
} from '../elevation';
import { iconHtml } from '../icons';
import { packAssetUrl, renderNativeMedallionHtml } from '../markerVisuals';
import { localizeObjective } from '../searchMatch';
import type { ElevationLevel, MarkerRecord } from '../types';

export interface DetailPopoverCallbacks {
  onClose: () => void;
  onSelectSibling: (marker: MarkerRecord) => void;
  onToggleCollected: (marker: MarkerRecord) => void;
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

  constructor(container: HTMLElement, callbacks: DetailPopoverCallbacks) {
    this.el = container;
    this.callbacks = callbacks;
  }

  public render(opts: {
    marker: MarkerRecord | null;
    siblings: MarkerRecord[];
    collectedSet: Set<string>;
    elevationOverrides: Record<string, ElevationLevel>;
    customNote?: string;
    itemLabel?: string;
    instant?: boolean;
  }): void {
    const {
      marker,
      siblings,
      collectedSet,
      elevationOverrides,
      customNote,
      itemLabel,
      instant,
    } = opts;

    if (!marker) {
      this.currentMarkerId = null;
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
    // Preserve unsaved note draft & caret position if re-rendered for the same marker while editing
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

    const collected = collectedSet.has(marker.id);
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

    const elev = resolveMarkerElevation(marker, elevationOverrides);
    const medallionHtml = renderNativeMedallionHtml(marker.itemId, 42, collected, elev.level);

    const siblingsHtml =
      siblings.length > 1
        ? `
        <div class="sibling-bar">
          <div class="sibling-bar-label">该位置共有 ${siblings.length} 处收集物（按从高到低排列），点击切换：</div>
          <div class="sibling-tabs">
            ${siblings
              .map((s, idx) => {
                const isAct = s.id === marker.id;
                const isDone = collectedSet.has(s.id);
                const sibElev = resolveMarkerElevation(s, elevationOverrides);
                const shortLabel = s.title || s.name.split('-')[0];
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

    const elevRowHtml = `
      <div class="detail-elev-row">
        <span class="elev-semantic-pill is-${elev.level}">
          ${elevationBadgeSvg(elev.level, 13)}
          <span>${escapeHtml(elevPillText)}</span>
        </span>
        ${elev.isOverridden ? '<span class="elev-custom-tag">已手动校准</span>' : ''}
      </div>
    `;

    const elevEditorHtml = `
      <div class="elev-editor-block">
        <div class="elev-editor-head">
          <span>纵轴高度标记（相对本层）</span>
          ${elev.isOverridden ? '<button type="button" class="elev-reset-btn" id="btnResetElev">恢复默认</button>' : ''}
        </div>
        <div class="elev-editor-grid">
          ${ELEVATION_LEVELS.map((lvl) => {
            const isAct = elev.level === lvl;
            const lbl = lvl === 'unknown' ? '存疑?' : ELEVATION_SHORT_LABELS[lvl];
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
            <div class="pwd-label">解谜 / 保险箱密码</div>
            <div class="pwd-code">${escapeHtml(pwd)}</div>
          </div>
          <button type="button" class="tb-btn primary" data-copy-pwd="${escapeHtml(pwd)}">
            ${iconHtml('copy', 14)}
            <span>复制</span>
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
        ? `<div class="detail-reward-note"><span class="detail-reward-note-label">开启条件 / 补充说明：</span>${escapeHtml(rewardNoteText)}</div>`
        : '';

    const imgUrl = marker.image ? packAssetUrl(marker.image) : null;
    const imgHtml = imgUrl
      ? `<div class="detail-screenshot-wrap"><img class="detail-screenshot" id="detailShotImg" src="${escapeHtml(imgUrl)}" alt="${escapeHtml(marker.name)}" loading="lazy" /></div>`
      : '';

    const rewardsHtml =
      marker.rewards.length > 0
        ? `<div class="reward-list">${marker.rewards
            .map((r) => `<span class="reward-tag">${escapeHtml(r.name)} ×${r.count}</span>`)
            .join('')}</div>`
        : '';

    this.el.innerHTML = `
      ${siblingsHtml}
      <div class="detail-head">
        ${medallionHtml}
        <div class="detail-title-wrap">
          <div class="detail-title">${escapeHtml(marker.title ? `${marker.name} · ${marker.title}` : marker.name)}</div>
          <div class="detail-sub">
            ${escapeHtml(marker.resolvedRegion)} · ${escapeHtml(itemLabel ?? marker.itemId)} · #${escapeHtml(marker.id)}${
              marker.provisional ? ' · 待核实' : ''
            }
          </div>
          ${elevRowHtml}
        </div>
        <button type="button" class="tb-btn icon-only" id="btnCloseDetail" title="关闭">${iconHtml('x', 16)}</button>
      </div>
      ${passwordsHtml}
      ${objectiveHtml}
      ${noteHtml}
      ${rewardNoteHtml}
      ${imgHtml}
      ${rewardsHtml}
      ${elevEditorHtml}
      <div class="note-editor-row">
        <input class="tb-input" id="inpCustomNote" type="text" placeholder="写点个人备忘..." value="${escapeHtml(preservedDraft ?? customNote ?? '')}" />
        <button type="button" class="tb-btn" id="btnSaveNote">保存</button>
      </div>
      <div class="detail-footer">
        <button type="button" class="tb-btn ${collected ? '' : 'primary'}" id="btnToggleMarkerDone">
          ${iconHtml(collected ? 'rotateCcw' : 'check', 16)}
          <span>${collected ? '恢复为未收集' : '标为已收集（右键快捷）'}</span>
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
        try {
          await navigator.clipboard.writeText(pwd);
          this.callbacks.onCopyFeedback(`已复制密码 ${pwd}`);
        } catch {
          this.callbacks.onCopyFeedback(`密码：${pwd}`);
        }
        btn.classList.add('active');
        const label = btn.querySelector('span');
        if (label) label.textContent = '已复制';
        window.setTimeout(() => {
          btn.classList.remove('active');
          if (label) label.textContent = '复制';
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
  }
}

function escapeHtml(text: string): string {
  return text
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');
}
