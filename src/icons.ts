import {
  Check,
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  Compass,
  Copy,
  Crosshair,
  Download,
  Eye,
  EyeOff,
  FolderOpen,
  Layers,
  LocateFixed,
  MapPin,
  Minimize2,
  Minus,
  Navigation,
  PanelLeft,
  RotateCcw,
  Route,
  ScanEye,
  Search,
  Settings,
  ShieldCheck,
  SlidersHorizontal,
  Square,
  Trash2,
  Upload,
  X,
  createElement,
  type IconNode,
} from 'lucide';

export const UI_ICONS = {
  check: Check,
  chevronDown: ChevronDown,
  chevronLeft: ChevronLeft,
  chevronRight: ChevronRight,
  compass: Compass,
  copy: Copy,
  crosshair: Crosshair,
  download: Download,
  eye: Eye,
  eyeOff: EyeOff,
  folderOpen: FolderOpen,
  layers: Layers,
  locateFixed: LocateFixed,
  mapPin: MapPin,
  minimize2: Minimize2,
  minus: Minus,
  navigation: Navigation,
  panelLeft: PanelLeft,
  rotateCcw: RotateCcw,
  route: Route,
  scanEye: ScanEye,
  search: Search,
  settings: Settings,
  shieldCheck: ShieldCheck,
  sliders: SlidersHorizontal,
  square: Square,
  trash2: Trash2,
  upload: Upload,
  x: X,
} as const;

export type UiIconName = keyof typeof UI_ICONS;

export function iconHtml(name: UiIconName, size = 15): string {
  const node: IconNode = UI_ICONS[name];
  const el = createElement(node);
  el.setAttribute('width', String(size));
  el.setAttribute('height', String(size));
  el.setAttribute('stroke-width', '1.9');
  return el.outerHTML;
}

/** Bespoke Silver Palace Victorian 8-point brass compass rose emblem SVG */
export function brandEmblemSvg(size = 24): string {
  return `<svg xmlns="http://www.w3.org/2000/svg" width="${size}" height="${size}" viewBox="0 0 64 64" fill="none" class="brand-emblem-svg">
    <defs>
      <radialGradient id="spEmbBg" cx="38%" cy="32%" r="68%">
        <stop offset="0%" stop-color="#232c3f"/>
        <stop offset="100%" stop-color="#0d111a"/>
      </radialGradient>
      <linearGradient id="spEmbGold" x1="8" y1="8" x2="56" y2="56" gradientUnits="userSpaceOnUse">
        <stop offset="0%" stop-color="#f2dfb6"/>
        <stop offset="52%" stop-color="#c9a86c"/>
        <stop offset="100%" stop-color="#8a6c3b"/>
      </linearGradient>
    </defs>
    <circle cx="32" cy="32" r="29.5" fill="url(#spEmbBg)" stroke="url(#spEmbGold)" stroke-width="2.4"/>
    <circle cx="32" cy="32" r="24" stroke="#c9a86c" stroke-opacity="0.42" stroke-width="1" stroke-dasharray="2 3"/>
    <path d="M32 13L36 28L51 32L36 36L32 51L28 36L13 32L28 28Z" fill="url(#spEmbGold)"/>
    <path d="M32 13L36 28L32 32Z" fill="#f7eedb"/>
    <path d="M21 21L29 29L32 32L29 35L21 43L27 32Z" fill="#c9a86c" fill-opacity="0.45"/>
    <path d="M43 21L35 29L32 32L35 35L43 43L37 32Z" fill="#c9a86c" fill-opacity="0.45"/>
    <circle cx="32" cy="32" r="4.5" fill="#111622" stroke="#e3c891" stroke-width="1.6"/>
    <circle cx="32" cy="32" r="2" fill="#8ad8d6"/>
  </svg>`;
}

export function windowRestoreSvg(size = 13): string {
  return `<svg xmlns="http://www.w3.org/2000/svg" width="${size}" height="${size}" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round">
    <rect x="2.5" y="5" width="8.5" height="8.5" rx="1"/>
    <path d="M5.5 5V3.5a1 1 0 0 1 1-1h6a1 1 0 0 1 1 1v6a1 1 0 0 1-1 1H11"/>
  </svg>`;
}
