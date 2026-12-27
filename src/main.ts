import { invoke } from '@tauri-apps/api/core';

const params = new URLSearchParams(window.location.search);
const isStandalonePillWindow = params.get('pill') === '1';
const isStandaloneHudWindow = params.get('hud') === '1';
const isStandaloneRadarWindow = params.get('radar') === '1';
const isStandalonePeekWindow = params.get('peek') === '1';
const isStandaloneMinigameWindow = params.get('minigame') === '1';

if ('__SP_SELF_TEST__' in window && params.size > 0) {
  void import('./selftestOverlay');
}

if (isStandalonePillWindow) {
  document.documentElement.classList.add('pill-window-mode');
  document.body.classList.add('pill-window-mode');
  document.documentElement.style.background = 'transparent';
  document.body.style.background = 'transparent';
  // Keep the 44x44 floating pill WebView2 process ultra-lightweight:
  // load only styles-pill.css (~6KB) — zero Leaflet, MapCanvas, or main app CSS.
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
} else if (isStandaloneHudWindow) {
  document.documentElement.classList.add('hud-window-mode');
  document.body.classList.add('hud-window-mode');
  document.documentElement.style.background = 'transparent';
  document.body.style.background = 'transparent';
  // Keep the standalone proximity HUD WebView2 process ultra-lightweight (styles-hud.css only).
  void import('./components/ProximityHud').then(({ ProximityHud }) => {
    const root = document.getElementById('app');
    if (!root) return;
    root.innerHTML = '<div id="proximityHudHost"></div>';
    const host = root.querySelector<HTMLElement>('#proximityHudHost');
    if (!host) return;
    new ProximityHud(host);
  });
} else if (isStandaloneRadarWindow) {
  document.documentElement.classList.add('radar-window-mode');
  document.body.classList.add('radar-window-mode');
  document.documentElement.style.background = 'transparent';
  document.body.style.background = 'transparent';
  // Keep the standalone Floating Minimap WebView2 process ultra-lightweight (pure 2D Canvas + styles-radar.css).
  void import('./components/FloatingMinimap').then(({ FloatingMinimap }) => {
    const root = document.getElementById('app');
    if (!root) return;
    root.innerHTML = '<div id="floatingMinimapHost"></div>';
    const host = root.querySelector<HTMLElement>('#floatingMinimapHost');
    if (!host) return;
    new FloatingMinimap(host);
  });
} else if (isStandalonePeekWindow) {
  document.documentElement.classList.add('peek-window-mode');
  document.body.classList.add('peek-window-mode');
  document.documentElement.style.background = 'transparent';
  document.body.style.background = 'transparent';
  // Keep the standalone Quick Peek guide-photo WebView2 process ultra-lightweight.
  void import('./components/QuickPeek').then(({ QuickPeekOverlay }) => {
    const root = document.getElementById('app');
    if (!root) return;
    root.innerHTML = '<div id="quickPeekHost"></div>';
    const host = root.querySelector<HTMLElement>('#quickPeekHost');
    if (!host) return;
    new QuickPeekOverlay(host);
  });
} else if (isStandaloneMinigameWindow) {
  document.documentElement.classList.add('minigame-window-mode');
  document.body.classList.add('minigame-window-mode');
  document.documentElement.style.background = 'transparent';
  document.body.style.background = 'transparent';
  const appEl = document.getElementById('app');
  if (appEl) appEl.style.background = 'transparent';
  void import('./components/MinigameOverlay').then(({ MinigameOverlay }) => {
    const root = document.getElementById('app');
    if (!root) return;
    root.style.background = 'transparent';
    root.innerHTML = '<div id="minigameOverlayHost"></div>';
    const host = root.querySelector<HTMLElement>('#minigameOverlayHost');
    if (!host) return;
    new MinigameOverlay(host);
  });
} else {
  void import('./SilverPalaceApp')
    .then(({ SilverPalaceApp }) => {
      const app = new SilverPalaceApp();
      return app.mount();
    })
    .catch((err) => {
      console.error('[SilverPalaceApp] mount failed:', err);
    });
}
