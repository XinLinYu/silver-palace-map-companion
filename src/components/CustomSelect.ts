import { iconHtml, type UiIconName } from '../icons';

export type CustomSelectTone = 'default' | 'underground';

export interface CustomSelectOption {
  value: string;
  label: string;
  triggerLabel?: string;
  tooltip?: string;
  meta?: string;
  tone?: CustomSelectTone;
}

export interface CustomSelectGroup {
  label?: string;
  tone?: CustomSelectTone;
  layout?: 'list' | 'grid-2';
  options: CustomSelectOption[];
}

export interface CustomSelectConfig {
  ariaLabel: string;
  title: string;
  leadIcon: UiIconName;
  placeholder?: string;
  stateful?: boolean;
  menuMinWidth?: number;
  maxMenuHeight?: number;
  onBeforeOpen?: () => void;
  onSelect: (value: string) => void;
}

interface FlatOptionEntry {
  option: CustomSelectOption;
  groupIdx: number;
  layout: 'list' | 'grid-2';
  el: HTMLButtonElement;
}

export class CustomSelect {
  private root: HTMLElement;
  private config: CustomSelectConfig;
  private stateful: boolean;
  private menuMinWidth: number;
  private maxMenuHeight: number;

  private triggerEl!: HTMLButtonElement;
  private labelEl!: HTMLElement;
  private menuEl!: HTMLElement;
  private listEl!: HTMLElement;

  private open = false;
  private value = '';
  private optionsKey = '';
  private highlightedIdx = -1;
  private flatEntries: FlatOptionEntry[] = [];
  private closeTimer: number | null = null;

  constructor(root: HTMLElement, config: CustomSelectConfig) {
    this.root = root;
    this.config = config;
    this.stateful = config.stateful !== false;
    this.menuMinWidth = config.menuMinWidth ?? 248;
    this.maxMenuHeight = config.maxMenuHeight ?? 420;

    this.root.classList.add('sp-select');
    this.root.innerHTML = `
      <button
        type="button"
        class="sp-select-trigger"
        aria-haspopup="listbox"
        aria-expanded="false"
        aria-label="${escapeHtml(config.ariaLabel)}"
        title="${escapeHtml(config.title)}"
      >
        <span class="sp-select-lead" aria-hidden="true">${iconHtml(config.leadIcon, 14)}</span>
        <span class="sp-select-label">${escapeHtml(config.placeholder ?? '')}</span>
        <span class="sp-select-caret" aria-hidden="true">${iconHtml('chevronDown', 14)}</span>
      </button>
      <div class="sp-select-menu" role="listbox" aria-label="${escapeHtml(config.ariaLabel)}" hidden>
        <div class="sp-select-list"></div>
      </div>
    `;

    this.triggerEl = this.root.querySelector('.sp-select-trigger')!;
    this.labelEl = this.root.querySelector('.sp-select-label')!;
    this.menuEl = this.root.querySelector('.sp-select-menu')!;
    this.listEl = this.root.querySelector('.sp-select-list')!;
    this.menuEl.style.minWidth = `${this.menuMinWidth}px`;

    this.triggerEl.addEventListener('click', () => {
      if (this.open) {
        this.close();
      } else {
        this.openMenu();
      }
    });

    this.triggerEl.addEventListener('keydown', (e) => {
      this.handleKeyDown(e);
    });

    // Capture-phase listener guarantees closing even if Leaflet stops bubble-phase mousedown
    document.addEventListener(
      'mousedown',
      (e) => {
        if (!this.open) return;
        const target = e.target as Node | null;
        if (!target || !this.root.contains(target)) {
          this.close();
        }
      },
      true,
    );

    window.addEventListener('resize', () => {
      this.repositionIfOpen();
    });
  }

  public isOpen(): boolean {
    return this.open;
  }

  public getValue(): string {
    return this.value;
  }

  public setOptions(groups: CustomSelectGroup[], key: string): void {
    if (key === this.optionsKey) return;
    this.optionsKey = key;

    const nonEmptyGroups = groups.filter((g) => g.options.length > 0);
    const htmlParts: string[] = [];
    let flatIdx = 0;

    for (const grp of nonEmptyGroups) {
      const layout = grp.layout ?? 'list';
      const toneClass = grp.tone === 'underground' ? 'is-underground' : '';
      htmlParts.push(`<div class="sp-select-group ${toneClass}">`);
      if (grp.label) {
        htmlParts.push(`<div class="sp-select-group-label">${escapeHtml(grp.label)}</div>`);
      }
      htmlParts.push(
        `<div class="sp-select-group-items ${layout === 'grid-2' ? 'is-grid-2' : ''}">`,
      );
      for (const opt of grp.options) {
        const optTone = opt.tone ?? grp.tone ?? 'default';
        const optToneClass = optTone === 'underground' ? 'is-underground' : '';
        const metaHtml = opt.meta
          ? `<span class="sp-select-option-meta">${escapeHtml(opt.meta)}</span>`
          : '';
        const checkHtml = this.stateful
          ? `<span class="sp-select-option-check" aria-hidden="true">${iconHtml('check', 13)}</span>`
          : '';
        htmlParts.push(`
          <button
            type="button"
            class="sp-select-option ${optToneClass}"
            role="option"
            aria-selected="false"
            data-opt-idx="${flatIdx}"
            data-opt-val="${escapeHtml(opt.value)}"
            title="${escapeHtml(opt.tooltip ?? opt.triggerLabel ?? opt.label)}"
          >
            <span class="sp-select-option-text">${escapeHtml(opt.label)}</span>
            ${metaHtml}
            ${checkHtml}
          </button>
        `);
        flatIdx += 1;
      }
      htmlParts.push('</div></div>');
    }

    this.listEl.innerHTML = htmlParts.join('');
    this.flatEntries = [];

    const allOptions: Array<{
      option: CustomSelectOption;
      groupIdx: number;
      layout: 'list' | 'grid-2';
    }> = [];
    nonEmptyGroups.forEach((grp, groupIdx) => {
      const layout = grp.layout ?? 'list';
      for (const opt of grp.options) {
        allOptions.push({ option: opt, groupIdx, layout });
      }
    });

    const optionButtons = this.listEl.querySelectorAll<HTMLButtonElement>('.sp-select-option');
    optionButtons.forEach((btn, idx) => {
      const meta = allOptions[idx];
      if (!meta) return;
      this.flatEntries.push({
        option: meta.option,
        groupIdx: meta.groupIdx,
        layout: meta.layout,
        el: btn,
      });

      btn.addEventListener('mousedown', (e) => {
        e.preventDefault();
      });
      btn.addEventListener('mouseenter', () => {
        this.setHighlightedIndex(idx, false);
      });
      btn.addEventListener('click', () => {
        this.selectIndex(idx);
      });
    });

    this.triggerEl.disabled = this.flatEntries.length === 0;
    this.syncSelectionVisuals();
    if (this.open) {
      this.clampMenu();
    }
  }

  public setValue(val: string): void {
    if (!this.stateful) return;
    this.value = val;
    this.syncSelectionVisuals();
  }

  public openMenu(): void {
    if (this.flatEntries.length === 0) return;
    this.config.onBeforeOpen?.();
    if (this.closeTimer !== null) {
      window.clearTimeout(this.closeTimer);
      this.closeTimer = null;
    }

    this.open = true;
    this.root.classList.add('is-open');
    this.triggerEl.setAttribute('aria-expanded', 'true');

    const selectedIdx = this.stateful
      ? this.flatEntries.findIndex((e) => e.option.value === this.value)
      : -1;
    this.setHighlightedIndex(selectedIdx >= 0 ? selectedIdx : 0, false);

    this.menuEl.classList.remove('is-closing', 'is-open');
    this.menuEl.hidden = false;
    void this.menuEl.offsetWidth;
    this.menuEl.classList.add('is-open');
    this.clampMenu();

    const activeEntry = this.flatEntries[this.highlightedIdx];
    activeEntry?.el.scrollIntoView({ block: 'nearest' });
  }

  public close(immediate = false, restoreFocus = false): void {
    if (!this.open && this.menuEl.hidden) return;
    this.open = false;
    this.root.classList.remove('is-open');
    this.triggerEl.setAttribute('aria-expanded', 'false');

    if (this.closeTimer !== null) {
      window.clearTimeout(this.closeTimer);
      this.closeTimer = null;
    }

    if (immediate) {
      this.menuEl.classList.remove('is-open', 'is-closing');
      this.menuEl.hidden = true;
    } else if (!this.menuEl.hidden) {
      this.menuEl.classList.remove('is-open');
      this.menuEl.classList.add('is-closing');
      this.closeTimer = window.setTimeout(() => {
        this.menuEl.classList.remove('is-closing');
        this.menuEl.hidden = true;
        this.closeTimer = null;
      }, 145);
    }

    if (restoreFocus) {
      this.triggerEl.focus();
    }
  }

  public setLabels(labels: { ariaLabel?: string; title?: string; placeholder?: string }): void {
    if (labels.ariaLabel !== undefined) {
      this.config.ariaLabel = labels.ariaLabel;
      this.triggerEl.setAttribute('aria-label', labels.ariaLabel);
      this.menuEl.setAttribute('aria-label', labels.ariaLabel);
    }
    if (labels.title !== undefined) {
      this.config.title = labels.title;
    }
    if (labels.placeholder !== undefined) {
      this.config.placeholder = labels.placeholder;
    }
    this.syncSelectionVisuals();
  }

  public repositionIfOpen(): void {
    if (this.open && !this.menuEl.hidden) {
      this.clampMenu();
    }
  }

  private selectIndex(idx: number): void {
    const entry = this.flatEntries[idx];
    if (!entry) return;
    const nextVal = entry.option.value;
    const changed = !this.stateful || nextVal !== this.value;
    if (this.stateful) {
      this.value = nextVal;
      this.syncSelectionVisuals();
    }
    this.close();
    if (changed) {
      this.config.onSelect(nextVal);
    }
  }

  private syncSelectionVisuals(): void {
    if (!this.stateful) {
      this.labelEl.textContent = this.config.placeholder ?? '';
      this.triggerEl.title = this.config.title;
      this.root.classList.remove('is-underground');
      return;
    }

    let matched: CustomSelectOption | null = null;
    for (const entry of this.flatEntries) {
      const isSelected = entry.option.value === this.value;
      entry.el.classList.toggle('is-selected', isSelected);
      entry.el.setAttribute('aria-selected', isSelected ? 'true' : 'false');
      if (isSelected) matched = entry.option;
    }

    if (!matched && this.flatEntries.length > 0) {
      matched = this.flatEntries[0].option;
    }

    const displayText = matched ? (matched.triggerLabel ?? matched.label) : (this.config.placeholder ?? '');
    const fullText = matched ? (matched.tooltip ?? displayText) : '';
    this.labelEl.textContent = displayText;
    this.triggerEl.title = fullText ? `${this.config.title}：${fullText}` : this.config.title;
    this.root.classList.toggle('is-underground', matched?.tone === 'underground');
  }

  private setHighlightedIndex(idx: number, scrollIntoView: boolean): void {
    const n = this.flatEntries.length;
    if (n === 0) {
      this.highlightedIdx = -1;
      return;
    }
    const clamped = ((idx % n) + n) % n;
    if (this.highlightedIdx >= 0 && this.highlightedIdx < n) {
      this.flatEntries[this.highlightedIdx].el.classList.remove('is-highlighted');
    }
    this.highlightedIdx = clamped;
    const nextEl = this.flatEntries[clamped].el;
    nextEl.classList.add('is-highlighted');
    if (scrollIntoView) {
      nextEl.scrollIntoView({ block: 'nearest' });
    }
  }

  private handleKeyDown(e: KeyboardEvent): void {
    if (this.flatEntries.length === 0) return;

    if (!this.open) {
      if (e.key === 'ArrowDown' || e.key === 'ArrowUp' || e.key === 'Enter' || e.key === ' ') {
        e.preventDefault();
        this.openMenu();
      }
      return;
    }

    const curEntry = this.flatEntries[this.highlightedIdx];
    const inGrid = curEntry?.layout === 'grid-2';

    switch (e.key) {
      case 'ArrowDown': {
        e.preventDefault();
        if (inGrid && curEntry) {
          const sameGroupTarget = this.highlightedIdx + 2;
          if (this.flatEntries[sameGroupTarget]?.groupIdx === curEntry.groupIdx) {
            this.setHighlightedIndex(sameGroupTarget, true);
          } else {
            const nextGroupStart = this.flatEntries.findIndex(
              (ent, i) => i > this.highlightedIdx && ent.groupIdx !== curEntry.groupIdx,
            );
            this.setHighlightedIndex(nextGroupStart >= 0 ? nextGroupStart : 0, true);
          }
        } else {
          this.setHighlightedIndex(this.highlightedIdx + 1, true);
        }
        break;
      }
      case 'ArrowUp': {
        e.preventDefault();
        if (inGrid && curEntry) {
          const sameGroupTarget = this.highlightedIdx - 2;
          if (sameGroupTarget >= 0 && this.flatEntries[sameGroupTarget]?.groupIdx === curEntry.groupIdx) {
            this.setHighlightedIndex(sameGroupTarget, true);
          } else {
            let prevGroupEnd = -1;
            for (let i = this.highlightedIdx - 1; i >= 0; i--) {
              if (this.flatEntries[i].groupIdx !== curEntry.groupIdx) {
                prevGroupEnd = i;
                break;
              }
            }
            this.setHighlightedIndex(
              prevGroupEnd >= 0 ? prevGroupEnd : this.flatEntries.length - 1,
              true,
            );
          }
        } else {
          this.setHighlightedIndex(this.highlightedIdx - 1, true);
        }
        break;
      }
      case 'ArrowRight':
        if (inGrid) {
          e.preventDefault();
          this.setHighlightedIndex(this.highlightedIdx + 1, true);
        }
        break;
      case 'ArrowLeft':
        if (inGrid) {
          e.preventDefault();
          this.setHighlightedIndex(this.highlightedIdx - 1, true);
        }
        break;
      case 'Home':
        e.preventDefault();
        this.setHighlightedIndex(0, true);
        break;
      case 'End':
        e.preventDefault();
        this.setHighlightedIndex(this.flatEntries.length - 1, true);
        break;
      case 'Enter':
      case ' ':
        e.preventDefault();
        if (this.highlightedIdx >= 0) {
          this.selectIndex(this.highlightedIdx);
        }
        break;
      case 'Escape':
        e.preventDefault();
        e.stopPropagation();
        this.close(false, true);
        break;
      case 'Tab':
        this.close(true);
        break;
    }
  }

  private clampMenu(): void {
    this.menuEl.style.left = '';
    this.menuEl.style.right = '';
    const rr = this.root.getBoundingClientRect();
    const width = this.menuEl.offsetWidth || this.menuMinWidth;
    if (width <= 0) return;

    const margin = 10;
    const vw = window.innerWidth;
    const vh = window.innerHeight;
    let desiredLeft = rr.left;
    if (desiredLeft + width > vw - margin) {
      desiredLeft = vw - margin - width;
    }
    if (desiredLeft < margin) {
      desiredLeft = margin;
    }
    this.menuEl.style.left = `${Math.round(desiredLeft - rr.left)}px`;
    this.menuEl.style.right = 'auto';

    const availH = Math.max(150, Math.floor(vh - rr.bottom - 16));
    this.menuEl.style.maxHeight = `${Math.min(this.maxMenuHeight, availH)}px`;
  }
}

function escapeHtml(text: string): string {
  return text
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');
}
