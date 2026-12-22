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

/** Minimalist flat geometric compass emblem SVG */
export function brandEmblemSvg(size = 24): string {
  return `<svg xmlns="http://www.w3.org/2000/svg" width="${size}" height="${size}" viewBox="0 0 64 64" fill="none" class="brand-emblem-svg">
    <circle cx="32" cy="32" r="29" fill="#1b2130" stroke="rgba(241,245,249,0.18)" stroke-width="2"/>
    <circle cx="32" cy="32" r="21" stroke="rgba(148,163,184,0.22)" stroke-width="1.2"/>
    <path d="M32 13L37.5 32L32 51L26.5 32Z" fill="#3b82f6"/>
    <path d="M32 13L37.5 32L32 32Z" fill="#93c5fd"/>
    <path d="M15 32L32 27.5L49 32L32 36.5Z" fill="#e2e8f0" fill-opacity="0.22"/>
    <circle cx="32" cy="32" r="4.2" fill="#141821" stroke="#f8fafc" stroke-width="1.6"/>
    <circle cx="32" cy="32" r="1.8" fill="#2dd4bf"/>
  </svg>`;
}

export function windowRestoreSvg(size = 13): string {
  return `<svg xmlns="http://www.w3.org/2000/svg" width="${size}" height="${size}" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round">
    <rect x="2.5" y="5" width="8.5" height="8.5" rx="1"/>
    <path d="M5.5 5V3.5a1 1 0 0 1 1-1h6a1 1 0 0 1 1 1v6a1 1 0 0 1-1 1H11"/>
  </svg>`;
}
