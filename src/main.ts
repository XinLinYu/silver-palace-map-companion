import './styles.css';

import { invoke } from '@tauri-apps/api/core';

const isStandalonePillWindow = new URLSearchParams(window.location.search).get('pill') === '1';

if (isStandalonePillWindow) {
  // Keep the 44x44 floating pill WebView2 process ultra-lightweight:
  // never load Leaflet, MapCanvas, or the 1,629-record elevation dataset inside the pill window.
  void import('./components/MiniPill').then(({ MiniPill }) => {
    const root = document.getElementById('app');
    if (!root) return;
    root.innerHTML = '<div id="miniPillHost"></div>';
    const host = root.querySelector<HTMLElement>('#miniPillHost');
    if (!host) return;
    const pill = new MiniPill(host, () => {
      void invoke<boolean>('set_mini_pill_mode', { collapsed: false, syncOnExpand: true });
    });
    pill.render(true);
  });
} else {
  void import('./SilverPalaceApp').then(({ SilverPalaceApp }) => {
    const app = new SilverPalaceApp();
    void app.mount();
  });
}
