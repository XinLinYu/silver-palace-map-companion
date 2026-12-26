// Runs only in the secondary WebViews of a --self-test process.
import { emitTo, listen } from '@tauri-apps/api/event';
import { getCurrentWindow } from '@tauri-apps/api/window';

let heldPhoto: HTMLImageElement | null = null;

function checkLayout(name: string): string[] {
  const issues: string[] = [];
  const root = document.querySelector<HTMLElement>('#hudRoot, #radarCard, #miniPillOrb, #peekCard');
  if (!root || !root.offsetWidth || !root.offsetHeight || getComputedStyle(root).opacity === '0') {
    return ['overlay not rendered'];
  }
  const rect = root.getBoundingClientRect();
  if (rect.left < -1 || rect.top < -1 || rect.right > innerWidth + 1 || rect.bottom > innerHeight + 1) {
    issues.push(`${root.id} outside ${innerWidth}x${innerHeight}`);
  }
  const radar = document.querySelector<HTMLCanvasElement>('#radarCanvas');
  if (radar && name.includes('hover_passcode')) {
    const box = radar.getBoundingClientRect();
    radar.dispatchEvent(new MouseEvent('mousemove', {
      clientX: box.left + box.width / 2, clientY: box.top + box.height / 2,
    }));
    const tip = document.getElementById('radarHoverTip');
    if (!tip?.querySelector<HTMLElement>('.radar-tip-code')?.offsetWidth) issues.push('missing hover code');
    if (tip && tip.getBoundingClientRect().top < box.top + box.height / 2 + 8) issues.push('tip covers player');
  }
  const required = [
    '.hud-header-badge', '.hud-kbd', '.hud-elev-chip', '.hud-row-dir', '.hud-tier-sep',
    '.hud-tier-strong', '.hud-pwd-code', '.hud-pin-act-btn', '.hud-undo-btn',
    '.hud-route-strip', '.hud-route-meta',
    '.radar-topbar-btns', '.radar-mini-btn', '.radar-tip-code', '.radar-tip-hint',
    '.radar-route-pill', '.peek-pwd-code',
  ];
  for (const el of document.querySelectorAll<HTMLElement>(required.join(','))) {
    if (!el.getClientRects().length || getComputedStyle(el).opacity === '0') continue;
    const r = el.getBoundingClientRect();
    if (el.scrollWidth > el.clientWidth + 1 || r.left < 0 || r.right > innerWidth + 1) {
      issues.push(`${el.className} clipped (${el.scrollWidth}/${el.clientWidth})`);
    }
  }
  const routePill = document.getElementById('radarRoutePill');
  if (routePill && !routePill.hidden && getComputedStyle(routePill).opacity !== '0') {
    const pr = routePill.getBoundingClientRect();
    for (const id of ['radarNorth', 'radarCompassDial', 'radarTopBar', 'radarHoverTip', 'radarStatusStrip']) {
      const other = document.getElementById(id);
      if (!other || other.hidden || getComputedStyle(other).opacity === '0') continue;
      const or = other.getBoundingClientRect();
      if (or.width <= 0 || or.height <= 0) continue;
      const ox = Math.min(pr.right, or.right) - Math.max(pr.left, or.left);
      const oy = Math.min(pr.bottom, or.bottom) - Math.max(pr.top, or.top);
      if (ox > 1 && oy > 1) {
        issues.push(`radarRoutePill overlaps ${id}`);
      }
    }
  }
  const hud = document.getElementById('hudWindow');
  if (hud && (!hud.querySelector('.hud-row') || hud.scrollHeight > hud.clientHeight + 1)) {
    issues.push('HUD rows missing or unreachable');
  }
  if (hud && name.includes('236x110')) {
    const body = hud.querySelector<HTMLElement>('.hud-body');
    if (!body || body.clientHeight === 0 || body.scrollHeight <= body.clientHeight ||
        getComputedStyle(body).overflowY !== 'auto') issues.push('short HUD cannot scroll');
  }
  if (hud && name.includes('bottom_undo')) {
    const undo = document.getElementById('btnHudUndo')?.getBoundingClientRect();
    if (!undo?.width || undo.bottom > innerHeight || undo.top < hud.getBoundingClientRect().bottom) {
      issues.push('undo outside work area');
    }
  }
  if (radar && (!radar.width || !radar.height || Math.abs(radar.clientWidth - radar.clientHeight) > 1)) {
    issues.push('invalid minimap canvas');
  }
  if (radar && name.includes('fixed_turn')) {
    const player = document.getElementById('radarPlayer')!;
    const transform = new DOMMatrixReadOnly(getComputedStyle(player).transform);
    if (player.hidden || Math.abs(transform.b - 1) > 0.001) issues.push('east turn did not settle');
  }
  if (name.includes('rotate_heading')) {
    const n = document.getElementById('radarNorth')?.getBoundingClientRect();
    const bar = document.getElementById('radarTopBar')?.getBoundingClientRect();
    if (!n?.width || !bar || n.top < bar.bottom) issues.push('north mark hidden by controls');
  }
  const photo = document.querySelector<HTMLImageElement>('#peekImg');
  if (root.id === 'peekCard' && !photo?.naturalWidth) issues.push('preview photo missing');
  if (name.includes('sewer_hold')) {
    if (!document.querySelector('#peekRoot.is-visible .peek-source-badge.is-sewer') || !photo?.src.includes('SE1202')) {
      issues.push('sewer preview hidden or wrong entry');
    }
    if (name.endsWith('begin')) heldPhoto = photo;
    else if (photo !== heldPhoto) issues.push('held photo replaced during HUD refresh');
  }
  return issues;
}

void listen<string>('selftest-check-overlay', async ({ payload: name }) => {
  // The portable package fetches guide photos on first use. Let the image and
  // native window resize settle within the main window's existing timeout.
  const photo = document.querySelector<HTMLImageElement>('#peekImg');
  if (photo) {
    try {
      await photo.decode();
    } catch {
      await emitTo('main', `selftest-result-${name}`, ['preview photo failed to load']);
      return;
    }
    await new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)));
  }
  const issues = checkLayout(name);
  // Hovering changes the rendered canvas and tooltip. Capture only after that paint.
  if (name.includes('hover_passcode')) {
    await new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)));
  }
  await emitTo('main', `selftest-result-${name}`, issues);
}, { target: getCurrentWindow().label });
