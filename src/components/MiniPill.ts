import '../styles-pill.css';

import { listen } from '@tauri-apps/api/event';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { loadLocalePreference, t } from '../i18n';
import { brandEmblemSvg } from '../icons';
import { invokeWithRetry } from '../ipcRetry';
import type { PillBootstrapPayload } from '../types';

export class MiniPill {
  private el: HTMLElement;
  private onExpand: () => void;
  private interactive = false;
  private appearCleanupTimer: number | null = null;

  constructor(container: HTMLElement, onExpand: () => void) {
    this.el = container;
    this.onExpand = onExpand;

    // Mark root document transparent so no rectangular dark canvas appears around the circular orb
    document.documentElement.classList.add('pill-window-mode');
    document.body.classList.add('pill-window-mode');

    void listen<boolean>('pill-interactive-changed', (ev) => {
      this.interactive = ev.payload;
      const btn = this.el.querySelector('#miniPillOrb');
      btn?.classList.toggle('is-interactive', this.interactive);
    });

    void listen<boolean>('pill-appear', () => {
      const btn = this.el.querySelector<HTMLElement>('#miniPillOrb');
      if (!btn) return;
      this.playAppearAnimation(btn);
    });

    void listen<string>('locale-changed', async (ev) => {
      await loadLocalePreference(ev.payload);
      const btn = this.el.querySelector<HTMLElement>('#miniPillOrb');
      if (btn) btn.title = t('pill.orbTip');
    });

    void invokeWithRetry<PillBootstrapPayload>('get_pill_initial_state')
      .then(async (boot) => {
        await loadLocalePreference(boot.locale);
        const btn = this.el.querySelector<HTMLElement>('#miniPillOrb');
        if (btn) btn.title = t('pill.orbTip');
      })
      .catch((err) => {
        console.error('[MiniPill] bootstrap failed:', err);
      });
  }

  private playAppearAnimation(btn: HTMLElement): void {
    if (this.appearCleanupTimer !== null) {
      window.clearTimeout(this.appearCleanupTimer);
      this.appearCleanupTimer = null;
    }
    btn.classList.remove('is-appearing');
    // Force reflow so the spring entrance keyframe replays cleanly every time
    void btn.offsetWidth;
    btn.classList.add('is-appearing');
    const clearAppear = () => {
      btn.classList.remove('is-appearing');
      if (this.appearCleanupTimer !== null) {
        window.clearTimeout(this.appearCleanupTimer);
        this.appearCleanupTimer = null;
      }
    };
    btn.addEventListener('animationend', clearAppear, { once: true });
    // Safety fallback in case the window is hidden before animationend fires
    this.appearCleanupTimer = window.setTimeout(clearAppear, 420);
  }

  public render(visible: boolean): void {
    if (!visible) {
      if (this.appearCleanupTimer !== null) {
        window.clearTimeout(this.appearCleanupTimer);
        this.appearCleanupTimer = null;
      }
      this.el.hidden = true;
      this.el.innerHTML = '';
      return;
    }

    this.el.hidden = false;
    this.el.innerHTML = `
      <div class="mini-pill-root">
        <button type="button" class="mini-pill-orb ${this.interactive ? 'is-interactive' : ''}" id="miniPillOrb" title="${t('pill.orbTip')}">
          ${brandEmblemSvg(36)}
        </button>
      </div>
    `;

    const btn = this.el.querySelector('#miniPillOrb') as HTMLButtonElement | null;
    if (!btn) return;
    this.playAppearAnimation(btn);

    let startX = 0;
    let startY = 0;
    let dragged = false;

    btn.addEventListener('mousedown', (e) => {
      if (e.button !== 0) return;
      startX = e.screenX;
      startY = e.screenY;
      dragged = false;

      const onUp = () => {
        window.removeEventListener('mousemove', onMove);
        window.removeEventListener('mouseup', onUp);
        window.removeEventListener('blur', onUp);
      };
      const onMove = (me: MouseEvent) => {
        if ((me.buttons & 1) === 0) {
          onUp();
          return;
        }
        if (Math.hypot(me.screenX - startX, me.screenY - startY) > 5) {
          dragged = true;
          onUp();
          void getCurrentWindow().startDragging();
        }
      };
      window.addEventListener('mousemove', onMove);
      window.addEventListener('mouseup', onUp);
      window.addEventListener('blur', onUp);
    });

    btn.addEventListener('click', () => {
      if (!dragged) {
        this.onExpand();
      }
    });
  }
}
