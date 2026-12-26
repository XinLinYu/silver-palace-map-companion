import { getResolvedLocale, t } from '../i18n';
import { getInAppReleaseHighlights, normalizeVersionKey } from '../releaseNotes';

export interface WhatsNewModalCallbacks {
  onConfirm: (version: string) => void;
}

export class WhatsNewModal {
  private host: HTMLElement;
  private callbacks: WhatsNewModalCallbacks;
  private backdropEl: HTMLElement | null = null;
  private closeTimer: number | null = null;
  private visible = false;
  private activeVersion = '';
  private keyListener: ((e: KeyboardEvent) => void) | null = null;

  constructor(host: HTMLElement, callbacks: WhatsNewModalCallbacks) {
    this.host = host;
    this.callbacks = callbacks;
  }

  public isVisible(): boolean {
    return this.visible;
  }

  public getActiveVersion(): string {
    return this.activeVersion;
  }

  public show(version: string, instant = false): void {
    const cleanVer = normalizeVersionKey(version);
    if (!cleanVer) return;
    this.dismissDom(true);
    this.visible = true;
    this.activeVersion = cleanVer;
    this.renderContent(instant);
  }

  public refreshLocale(): void {
    if (!this.visible || !this.activeVersion) return;
    this.renderContent(true);
  }

  public confirm(instant = false): boolean {
    if (!this.visible) return false;
    const confirmedVer = this.activeVersion;
    this.visible = false;
    this.activeVersion = '';
    this.dismissDom(instant);
    this.callbacks.onConfirm(confirmedVer);
    return true;
  }

  private renderContent(instant: boolean): void {
    const loc = getResolvedLocale();
    const highlights = getInAppReleaseHighlights(this.activeVersion, loc);
    const titleText = t('whatsNew.title', { version: this.activeVersion });
    const okText = t('whatsNew.ok');

    if (this.closeTimer !== null) {
      window.clearTimeout(this.closeTimer);
      this.closeTimer = null;
    }

    this.detachKeyListener();

    this.host.hidden = false;
    this.host.innerHTML = `
      <div class="modal-backdrop sp-whatsnew-backdrop" id="whatsNewBackdrop">
        <div class="modal-card sp-whatsnew-card" id="whatsNewCard" role="dialog" aria-modal="true" aria-labelledby="whatsNewTitle">
          <div class="sp-whatsnew-head">
            <h2 class="sp-whatsnew-title" id="whatsNewTitle">${escapeHtml(titleText)}</h2>
          </div>
          <ul class="sp-whatsnew-list" id="whatsNewList">
            ${highlights
              .map(
                (item) => `
                <li class="sp-whatsnew-item">
                  <span class="sp-whatsnew-dot" aria-hidden="true"></span>
                  <div class="sp-whatsnew-copy">
                    <div class="sp-whatsnew-item-title">${escapeHtml(item.title)}</div>
                    <div class="sp-whatsnew-item-desc">${escapeHtml(item.desc)}</div>
                  </div>
                </li>
              `,
              )
              .join('')}
          </ul>
          <div class="sp-whatsnew-foot">
            <button type="button" class="tb-btn primary sp-whatsnew-ok-btn" id="btnWhatsNewOk">${escapeHtml(okText)}</button>
          </div>
        </div>
      </div>
    `;

    const backdrop = this.host.querySelector<HTMLElement>('#whatsNewBackdrop');
    const okBtn = this.host.querySelector<HTMLButtonElement>('#btnWhatsNewOk');
    this.backdropEl = backdrop;

    okBtn?.addEventListener('click', () => {
      this.confirm(false);
    });

    this.keyListener = (e: KeyboardEvent) => {
      if (!this.visible) return;
      if (e.key === 'Enter' || e.key === 'Escape') {
        e.preventDefault();
        e.stopPropagation();
        this.confirm(false);
      }
    };
    window.addEventListener('keydown', this.keyListener, true);

    if (backdrop) {
      if (instant) {
        backdrop.classList.add('is-open');
      } else {
        void backdrop.offsetWidth;
        backdrop.classList.add('is-open');
      }
    }
    okBtn?.focus({ preventScroll: true });
  }

  private detachKeyListener(): void {
    if (this.keyListener) {
      window.removeEventListener('keydown', this.keyListener, true);
      this.keyListener = null;
    }
  }

  private dismissDom(immediate: boolean): void {
    this.detachKeyListener();
    if (this.closeTimer !== null) {
      window.clearTimeout(this.closeTimer);
      this.closeTimer = null;
    }
    const el = this.backdropEl;
    if (!el) {
      this.host.hidden = true;
      this.host.innerHTML = '';
      return;
    }
    if (immediate) {
      this.backdropEl = null;
      this.host.hidden = true;
      this.host.innerHTML = '';
      return;
    }
    el.classList.remove('is-open');
    el.classList.add('is-closing');
    this.closeTimer = window.setTimeout(() => {
      this.closeTimer = null;
      if (!this.visible) {
        this.backdropEl = null;
        this.host.hidden = true;
        this.host.innerHTML = '';
      }
    }, 165);
  }
}

function escapeHtml(text: string): string {
  return text
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');
}
