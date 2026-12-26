import { t } from '../i18n';

export class AlertModal {
  private host: HTMLElement;
  private backdropEl: HTMLElement | null = null;
  private closeTimer: number | null = null;
  private open = false;
  private keyListener: ((e: KeyboardEvent) => void) | null = null;

  constructor(host?: HTMLElement | null) {
    this.host = host ?? document.body;
  }

  public isOpen(): boolean {
    return this.open;
  }

  public show(message: string, okText = t('run.ok')): void {
    this.close(true);
    this.open = true;

    const backdrop = document.createElement('div');
    backdrop.className = 'modal-backdrop sp-alert-backdrop';
    backdrop.innerHTML = `
      <div class="modal-card sp-alert-card" role="alertdialog" aria-modal="true" aria-labelledby="spAlertMsg">
        <p class="sp-alert-message" id="spAlertMsg">${escapeHtml(message)}</p>
        <button type="button" class="tb-btn primary sp-alert-btn">${escapeHtml(okText)}</button>
      </div>
    `;

    backdrop.addEventListener('click', (e) => {
      if (e.target === backdrop) {
        this.close();
      }
    });

    const okBtn = backdrop.querySelector<HTMLButtonElement>('.sp-alert-btn');
    okBtn?.addEventListener('click', () => {
      this.close();
    });

    this.keyListener = (e: KeyboardEvent) => {
      if (!this.open) return;
      if (e.key === 'Escape') {
        e.preventDefault();
        e.stopPropagation();
        this.close();
      }
    };
    window.addEventListener('keydown', this.keyListener, true);

    this.host.appendChild(backdrop);
    this.backdropEl = backdrop;
    void backdrop.offsetWidth;
    backdrop.classList.add('is-open');
    okBtn?.focus();
  }

  public close(immediate = false): boolean {
    if (!this.open && !this.backdropEl) return false;
    this.open = false;

    if (this.keyListener) {
      window.removeEventListener('keydown', this.keyListener, true);
      this.keyListener = null;
    }

    if (this.closeTimer !== null) {
      window.clearTimeout(this.closeTimer);
      this.closeTimer = null;
    }

    const el = this.backdropEl;
    if (!el) return true;

    if (immediate) {
      el.remove();
      this.backdropEl = null;
      return true;
    }

    el.classList.remove('is-open');
    el.classList.add('is-closing');
    this.closeTimer = window.setTimeout(() => {
      el.remove();
      if (this.backdropEl === el) {
        this.backdropEl = null;
      }
      this.closeTimer = null;
    }, 165);
    return true;
  }
}

function escapeHtml(text: string): string {
  return text
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');
}
