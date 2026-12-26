import { iconHtml, type UiIconName } from '../icons';

export type CustomSelectTone = 'default' | 'underground';

export interface CustomSelectOption {
  value: string;
  label: string;
  triggerLabel?: string;
  tooltip?: string;
  meta?: string;
  tone?: CustomSelectTone;
  disabled?: boolean;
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
  leadIcon?: UiIconName;
  placeholder?: string;
  stateful?: boolean;
  multiple?: boolean;
  menuMinWidth?: number;
  maxMenuHeight?: number;
  portal?: boolean;
  align?: 'start' | 'end';
  matchTriggerWidth?: boolean;
  onBeforeOpen?: () => void;
  onSelect?: (value: string) => void;
  onSelectValues?: (values: string[]) => void;
  formatMultiLabel?: (selected: CustomSelectOption[], total: number) => string;
  multiToolbar?: {
    selectAllLabel: string;
    clearLabel: string;
    countLabel: (selected: number, total: number) => string;
  };
}

interface FlatOptionEntry {
  option: CustomSelectOption;
  groupIdx: number;
  layout: 'list' | 'grid-2';
  el: HTMLButtonElement;
}

let activeOpenSelect: CustomSelect | null = null;

export class CustomSelect {
  private root: HTMLElement;
  private config: CustomSelectConfig;
  private stateful: boolean;
  private multiple: boolean;
  private menuMinWidth: number;
  private maxMenuHeight: number;
  private portal: boolean;
  private align: 'start' | 'end';
  private matchTriggerWidth: boolean;

  private triggerEl!: HTMLButtonElement;
  private labelEl!: HTMLElement;
  private menuEl!: HTMLElement;
  private listEl!: HTMLElement;
  private multiCountEl: HTMLElement | null = null;
  private multiAllBtn: HTMLButtonElement | null = null;
  private multiClearBtn: HTMLButtonElement | null = null;

  private open = false;
  private disabled = false;
  private value = '';
  private values = new Set<string>();
  private optionsKey = '';
  private highlightedIdx = -1;
  private flatEntries: FlatOptionEntry[] = [];
  private closeTimer: number | null = null;

  private readonly onDocPointerDown = (e: Event) => {
    if (!this.open) return;
    const target = e.target as Node | null;
    if (!target || (!this.root.contains(target) && !this.menuEl.contains(target))) {
      this.close();
    }
  };

  private readonly onWinResize = () => {
    this.repositionIfOpen();
  };

  private readonly onWinScroll = (e: Event) => {
    if (!this.open || !this.portal) return;
    const target = e.target as Node | null;
    if (target && this.menuEl.contains(target)) return;
    this.close(true);
  };

  private readonly onWinKeyDown = (e: KeyboardEvent) => {
    if (!this.open) return;
    if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      this.close(false, true);
    }
  };

  constructor(root: HTMLElement, config: CustomSelectConfig) {
    this.root = root;
    this.config = config;
    this.multiple = Boolean(config.multiple);
    this.stateful = config.stateful !== false;
    this.menuMinWidth = config.menuMinWidth ?? (config.matchTriggerWidth ? 0 : 248);
    this.maxMenuHeight = config.maxMenuHeight ?? 420;
    this.portal = Boolean(config.portal);
    this.align = config.align ?? 'start';
    this.matchTriggerWidth = Boolean(config.matchTriggerWidth);

    const leadHtml = config.leadIcon
      ? `<span class="sp-select-lead" aria-hidden="true">${iconHtml(config.leadIcon, 14)}</span>`
      : '';
    const multiBarHtml =
      this.multiple && config.multiToolbar
        ? `<div class="sp-select-multi-bar">
            <span class="sp-select-multi-count"></span>
            <div class="sp-select-multi-actions">
              <button type="button" class="sp-select-multi-act" data-multi-act="all">${escapeHtml(config.multiToolbar.selectAllLabel)}</button>
              <button type="button" class="sp-select-multi-act" data-multi-act="clear">${escapeHtml(config.multiToolbar.clearLabel)}</button>
            </div>
          </div>`
        : '';

    this.root.classList.add('sp-select');
    if (this.multiple) this.root.classList.add('is-multiple');
    this.root.innerHTML = `
      <button
        type="button"
        class="sp-select-trigger"
        aria-haspopup="listbox"
        aria-expanded="false"
        aria-label="${escapeHtml(config.ariaLabel)}"
        title="${escapeHtml(config.title)}"
      >
        ${leadHtml}
        <span class="sp-select-label">${escapeHtml(config.placeholder ?? '')}</span>
        <span class="sp-select-caret" aria-hidden="true">${iconHtml('chevronDown', 14)}</span>
      </button>
      <div class="sp-select-menu${this.multiple ? ' is-multiple' : ''}" role="listbox" aria-label="${escapeHtml(config.ariaLabel)}"${this.multiple ? ' aria-multiselectable="true"' : ''} hidden>
        ${multiBarHtml}
        <div class="sp-select-list"></div>
      </div>
    `;

    this.triggerEl = this.root.querySelector('.sp-select-trigger')!;
    this.labelEl = this.root.querySelector('.sp-select-label')!;
    this.menuEl = this.root.querySelector('.sp-select-menu')!;
    this.listEl = this.root.querySelector('.sp-select-list')!;
    this.multiCountEl = this.menuEl.querySelector('.sp-select-multi-count');
    this.multiAllBtn = this.menuEl.querySelector('[data-multi-act="all"]');
    this.multiClearBtn = this.menuEl.querySelector('[data-multi-act="clear"]');
    if (this.menuMinWidth > 0) {
      this.menuEl.style.minWidth = `${this.menuMinWidth}px`;
    }
    this.multiAllBtn?.addEventListener('mousedown', (e) => e.preventDefault());
    this.multiAllBtn?.addEventListener('click', () => {
      if (!this.multiple) return;
      const next = this.flatEntries.filter((ent) => !ent.option.disabled).map((ent) => ent.option.value);
      this.values = new Set(next);
      this.syncSelectionVisuals();
      this.config.onSelectValues?.(this.getValues());
    });
    this.multiClearBtn?.addEventListener('mousedown', (e) => e.preventDefault());
    this.multiClearBtn?.addEventListener('click', () => {
      if (!this.multiple) return;
      this.values.clear();
      this.syncSelectionVisuals();
      this.config.onSelectValues?.([]);
    });

    this.triggerEl.addEventListener('click', () => {
      if (this.disabled) return;
      if (this.open) {
        this.close();
      } else {
        this.openMenu();
      }
    });

    this.triggerEl.addEventListener('keydown', (e) => {
      this.handleKeyDown(e);
    });

    // Capture-phase listeners guarantee closing on desktop mouse & mobile touch even if Leaflet stops bubbling
    document.addEventListener('pointerdown', this.onDocPointerDown, true);
    document.addEventListener('mousedown', this.onDocPointerDown, true);
    window.addEventListener('resize', this.onWinResize);
    if (this.portal) {
      window.addEventListener('scroll', this.onWinScroll, true);
    }
    window.addEventListener('keydown', this.onWinKeyDown, true);
  }

  public isOpen(): boolean {
    return this.open;
  }

  public getValue(): string {
    return this.value;
  }

  public getValues(): string[] {
    if (!this.multiple) return this.value ? [this.value] : [];
    const ordered: string[] = [];
    for (const entry of this.flatEntries) {
      if (this.values.has(entry.option.value)) {
        ordered.push(entry.option.value);
      }
    }
    return ordered.length > 0 ? ordered : Array.from(this.values);
  }

  public setValues(vals: string[]): void {
    if (!this.multiple) return;
    this.values = new Set(vals);
    this.syncSelectionVisuals();
  }

  public setDisabled(disabled: boolean): void {
    this.disabled = disabled;
    this.triggerEl.disabled = this.disabled || this.flatEntries.length === 0;
    if (disabled && this.open) {
      this.close(true);
    }
  }

  public destroy(): void {
    this.close(true);
    if (this.menuEl.parentElement && this.menuEl.parentElement !== this.root) {
      this.menuEl.remove();
    }
    document.removeEventListener('pointerdown', this.onDocPointerDown, true);
    document.removeEventListener('mousedown', this.onDocPointerDown, true);
    window.removeEventListener('resize', this.onWinResize);
    if (this.portal) {
      window.removeEventListener('scroll', this.onWinScroll, true);
    }
    window.removeEventListener('keydown', this.onWinKeyDown, true);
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
        const boxHtml = this.multiple
          ? `<span class="sp-select-option-box" aria-hidden="true">${iconHtml('check', 11)}</span>`
          : '';
        const checkHtml =
          !this.multiple && this.stateful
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
            ${opt.disabled ? 'disabled aria-disabled="true"' : ''}
          >
            ${boxHtml}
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
        if (!meta.option.disabled) {
          this.setHighlightedIndex(idx, false);
        }
      });
      btn.addEventListener('click', () => {
        if (!meta.option.disabled) {
          this.selectIndex(idx);
        }
      });
    });

    this.triggerEl.disabled = this.disabled || this.flatEntries.length === 0;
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
    if (this.disabled || this.flatEntries.length === 0) return;
    if (activeOpenSelect && activeOpenSelect !== this) {
      activeOpenSelect.close(true);
    }
    this.config.onBeforeOpen?.();
    if (this.closeTimer !== null) {
      window.clearTimeout(this.closeTimer);
      this.closeTimer = null;
    }

    this.open = true;
    activeOpenSelect = this;
    this.root.classList.add('is-open');
    this.triggerEl.setAttribute('aria-expanded', 'true');

    if (this.portal && this.menuEl.parentElement !== document.body) {
      this.menuEl.classList.add('is-portal');
      document.body.appendChild(this.menuEl);
    }

    const selectedIdx = this.multiple
      ? this.flatEntries.findIndex((e) => this.values.has(e.option.value) && !e.option.disabled)
      : this.stateful
        ? this.flatEntries.findIndex((e) => e.option.value === this.value && !e.option.disabled)
        : -1;
    const firstEnabledIdx = this.flatEntries.findIndex((e) => !e.option.disabled);
    this.setHighlightedIndex(selectedIdx >= 0 ? selectedIdx : firstEnabledIdx, false);

    this.menuEl.classList.remove('is-closing', 'is-open');
    this.menuEl.hidden = false;
    this.clampMenu();
    void this.menuEl.offsetWidth;
    this.menuEl.classList.add('is-open');

    const activeEntry = this.flatEntries[this.highlightedIdx];
    activeEntry?.el.scrollIntoView({ block: 'nearest' });
  }

  public close(immediate = false, restoreFocus = false): void {
    if (!this.open && this.menuEl.hidden) return;
    this.open = false;
    if (activeOpenSelect === this) {
      activeOpenSelect = null;
    }
    this.root.classList.remove('is-open');
    this.triggerEl.setAttribute('aria-expanded', 'false');

    if (this.closeTimer !== null) {
      window.clearTimeout(this.closeTimer);
      this.closeTimer = null;
    }

    const restorePortalHost = () => {
      if (this.portal) {
        this.menuEl.classList.remove('is-portal', 'is-above');
        this.menuEl.style.position = '';
        this.menuEl.style.top = '';
        this.menuEl.style.bottom = '';
        this.menuEl.style.left = '';
        this.menuEl.style.right = '';
        this.menuEl.style.maxHeight = '';
        this.menuEl.style.minWidth = this.menuMinWidth > 0 ? `${this.menuMinWidth}px` : '';
        if (this.root.isConnected && this.menuEl.parentElement !== this.root) {
          this.root.appendChild(this.menuEl);
        }
      }
    };

    if (immediate) {
      this.menuEl.classList.remove('is-open', 'is-closing');
      this.menuEl.hidden = true;
      restorePortalHost();
    } else if (!this.menuEl.hidden) {
      this.menuEl.classList.remove('is-open');
      this.menuEl.classList.add('is-closing');
      this.closeTimer = window.setTimeout(() => {
        this.menuEl.classList.remove('is-closing');
        this.menuEl.hidden = true;
        restorePortalHost();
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
    if (!entry || entry.option.disabled) return;
    const nextVal = entry.option.value;
    if (this.multiple) {
      if (this.values.has(nextVal)) {
        this.values.delete(nextVal);
      } else {
        this.values.add(nextVal);
      }
      this.syncSelectionVisuals();
      this.config.onSelectValues?.(this.getValues());
      return;
    }
    const changed = !this.stateful || nextVal !== this.value;
    if (this.stateful) {
      this.value = nextVal;
      this.syncSelectionVisuals();
    }
    this.close();
    if (changed) {
      this.config.onSelect?.(nextVal);
    }
  }

  private syncSelectionVisuals(): void {
    if (this.multiple) {
      const selectedOpts: CustomSelectOption[] = [];
      let enabledCount = 0;
      for (const entry of this.flatEntries) {
        if (!entry.option.disabled) enabledCount += 1;
        const isSelected = this.values.has(entry.option.value);
        entry.el.classList.toggle('is-selected', isSelected);
        entry.el.setAttribute('aria-selected', isSelected ? 'true' : 'false');
        if (isSelected) selectedOpts.push(entry.option);
      }
      const isEmpty = selectedOpts.length === 0;
      const displayText = isEmpty
        ? (this.config.placeholder ?? '')
        : this.config.formatMultiLabel
          ? this.config.formatMultiLabel(selectedOpts, enabledCount)
          : selectedOpts.map((o) => o.triggerLabel ?? o.label).join(', ');
      const fullText = selectedOpts.map((o) => o.tooltip ?? o.triggerLabel ?? o.label).join(', ');
      this.labelEl.textContent = displayText;
      this.labelEl.classList.toggle('is-placeholder', isEmpty);
      this.triggerEl.title = fullText ? `${this.config.title}：${fullText}` : this.config.title;
      this.root.classList.remove('is-underground');
      if (this.multiCountEl && this.config.multiToolbar) {
        this.multiCountEl.textContent = this.config.multiToolbar.countLabel(selectedOpts.length, enabledCount);
      }
      if (this.multiAllBtn) {
        this.multiAllBtn.disabled = enabledCount === 0 || selectedOpts.length >= enabledCount;
      }
      if (this.multiClearBtn) {
        this.multiClearBtn.disabled = selectedOpts.length === 0;
      }
      return;
    }

    if (!this.stateful) {
      this.labelEl.textContent = this.config.placeholder ?? '';
      this.labelEl.classList.remove('is-placeholder');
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
    this.labelEl.classList.remove('is-placeholder');
    this.triggerEl.title = fullText ? `${this.config.title}：${fullText}` : this.config.title;
    this.root.classList.toggle('is-underground', matched?.tone === 'underground');
  }

  private setHighlightedIndex(idx: number, scrollIntoView: boolean): void {
    const n = this.flatEntries.length;
    if (n === 0 || idx < 0) {
      if (this.highlightedIdx >= 0 && this.highlightedIdx < n) {
        this.flatEntries[this.highlightedIdx].el.classList.remove('is-highlighted');
      }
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

  private stepHighlight(delta: number): void {
    const n = this.flatEntries.length;
    if (n === 0) return;
    const start = this.highlightedIdx < 0 ? (delta > 0 ? -1 : 0) : this.highlightedIdx;
    for (let step = 1; step <= n; step++) {
      const candidate = (((start + delta * step) % n) + n) % n;
      if (!this.flatEntries[candidate].option.disabled) {
        this.setHighlightedIndex(candidate, true);
        return;
      }
    }
  }

  private handleKeyDown(e: KeyboardEvent): void {
    if (this.disabled || this.flatEntries.length === 0) return;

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
          if (
            this.flatEntries[sameGroupTarget]?.groupIdx === curEntry.groupIdx &&
            !this.flatEntries[sameGroupTarget]?.option.disabled
          ) {
            this.setHighlightedIndex(sameGroupTarget, true);
          } else {
            const nextGroupStart = this.flatEntries.findIndex(
              (ent, i) => i > this.highlightedIdx && ent.groupIdx !== curEntry.groupIdx && !ent.option.disabled,
            );
            this.setHighlightedIndex(nextGroupStart >= 0 ? nextGroupStart : 0, true);
          }
        } else {
          this.stepHighlight(1);
        }
        break;
      }
      case 'ArrowUp': {
        e.preventDefault();
        if (inGrid && curEntry) {
          const sameGroupTarget = this.highlightedIdx - 2;
          if (
            sameGroupTarget >= 0 &&
            this.flatEntries[sameGroupTarget]?.groupIdx === curEntry.groupIdx &&
            !this.flatEntries[sameGroupTarget]?.option.disabled
          ) {
            this.setHighlightedIndex(sameGroupTarget, true);
          } else {
            let prevGroupEnd = -1;
            for (let i = this.highlightedIdx - 1; i >= 0; i--) {
              if (this.flatEntries[i].groupIdx !== curEntry.groupIdx && !this.flatEntries[i].option.disabled) {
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
          this.stepHighlight(-1);
        }
        break;
      }
      case 'ArrowRight':
        if (inGrid) {
          e.preventDefault();
          this.stepHighlight(1);
        }
        break;
      case 'ArrowLeft':
        if (inGrid) {
          e.preventDefault();
          this.stepHighlight(-1);
        }
        break;
      case 'Home': {
        e.preventDefault();
        const first = this.flatEntries.findIndex((ent) => !ent.option.disabled);
        if (first >= 0) this.setHighlightedIndex(first, true);
        break;
      }
      case 'End': {
        e.preventDefault();
        for (let i = this.flatEntries.length - 1; i >= 0; i--) {
          if (!this.flatEntries[i].option.disabled) {
            this.setHighlightedIndex(i, true);
            break;
          }
        }
        break;
      }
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
    const rr = this.triggerEl.getBoundingClientRect();
    const margin = 10;
    const vw = window.innerWidth;
    const vh = window.innerHeight;

    if (this.portal) {
      const minW = this.matchTriggerWidth
        ? Math.max(Math.round(rr.width), this.menuMinWidth)
        : this.menuMinWidth;
      this.menuEl.style.position = 'fixed';
      this.menuEl.style.minWidth = minW > 0 ? `${Math.min(minW, vw - margin * 2)}px` : '';
      this.menuEl.style.left = '0px';
      this.menuEl.style.right = 'auto';
      this.menuEl.style.top = '0px';
      this.menuEl.style.bottom = 'auto';

      const width = Math.min(this.menuEl.offsetWidth || minW || 180, vw - margin * 2);
      const toolbarH = this.multiCountEl?.parentElement?.offsetHeight ?? 0;
      const naturalH = Math.min(this.maxMenuHeight, Math.max(44, this.listEl.scrollHeight + toolbarH + 4));
      const spaceBelow = Math.floor(vh - rr.bottom - 14);
      const spaceAbove = Math.floor(rr.top - 14);
      const openAbove = spaceBelow < Math.min(naturalH, 180) && spaceAbove > spaceBelow;

      this.menuEl.classList.toggle('is-above', openAbove);
      if (openAbove) {
        this.menuEl.style.top = 'auto';
        this.menuEl.style.bottom = `${Math.max(margin, Math.round(vh - rr.top + 6))}px`;
        this.menuEl.style.maxHeight = `${Math.min(this.maxMenuHeight, Math.max(120, spaceAbove))}px`;
      } else {
        this.menuEl.style.bottom = 'auto';
        this.menuEl.style.top = `${Math.round(rr.bottom + 6)}px`;
        this.menuEl.style.maxHeight = `${Math.min(this.maxMenuHeight, Math.max(120, spaceBelow))}px`;
      }

      let desiredLeft = this.align === 'end' ? rr.right - width : rr.left;
      if (desiredLeft + width > vw - margin) {
        desiredLeft = vw - margin - width;
      }
      if (desiredLeft < margin) {
        desiredLeft = margin;
      }
      this.menuEl.style.left = `${Math.round(desiredLeft)}px`;
      return;
    }

    this.menuEl.style.left = '';
    this.menuEl.style.right = '';
    const rootRect = this.root.getBoundingClientRect();
    const width = this.menuEl.offsetWidth || this.menuMinWidth;
    if (width <= 0) return;

    let desiredLeft = this.align === 'end' ? rootRect.right - width : rootRect.left;
    if (desiredLeft + width > vw - margin) {
      desiredLeft = vw - margin - width;
    }
    if (desiredLeft < margin) {
      desiredLeft = margin;
    }
    this.menuEl.style.left = `${Math.round(desiredLeft - rootRect.left)}px`;
    this.menuEl.style.right = 'auto';

    const availH = Math.max(150, Math.floor(vh - rootRect.bottom - 16));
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
