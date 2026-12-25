import {
  Activity,
  AlertTriangle,
  ArrowDownToLine,
  BookOpen,
  Check,
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  CircleHelp,
  Clock,
  Compass,
  Copy,
  Crosshair,
  Download,
  ExternalLink,
  Eye,
  EyeOff,
  Filter,
  FolderOpen,
  Gem,
  Globe,
  Image as ImageIcon,
  KeyRound,
  Keyboard,
  Layers,
  Leaf,
  LocateFixed,
  Map as MapIcon,
  MapPin,
  MessageCircle,
  Minimize2,
  Minus,
  Monitor,
  Moon,
  Navigation,
  PanelLeft,
  Plus,
  RefreshCw,
  RotateCcw,
  Route,
  ScanEye,
  ScrollText,
  Search,
  Settings,
  ShieldCheck,
  SkipForward,
  SlidersHorizontal,
  Sparkles,
  Square,
  Sun,
  Trash2,
  Upload,
  X,
  createElement,
  type IconNode,
} from 'lucide';

export const UI_ICONS = {
  activity: Activity,
  alertTriangle: AlertTriangle,
  arrowDownToLine: ArrowDownToLine,
  bookOpen: BookOpen,
  check: Check,
  chevronDown: ChevronDown,
  chevronLeft: ChevronLeft,
  chevronRight: ChevronRight,
  clock: Clock,
  compass: Compass,
  copy: Copy,
  crosshair: Crosshair,
  download: Download,
  externalLink: ExternalLink,
  eye: Eye,
  eyeOff: EyeOff,
  filter: Filter,
  folderOpen: FolderOpen,
  gem: Gem,
  globe: Globe,
  helpCircle: CircleHelp,
  image: ImageIcon,
  keyRound: KeyRound,
  keyboard: Keyboard,
  layers: Layers,
  leaf: Leaf,
  locateFixed: LocateFixed,
  map: MapIcon,
  mapPin: MapPin,
  messageCircle: MessageCircle,
  minimize2: Minimize2,
  minus: Minus,
  monitor: Monitor,
  moon: Moon,
  navigation: Navigation,
  panelLeft: PanelLeft,
  plus: Plus,
  refreshCw: RefreshCw,
  rotateCcw: RotateCcw,
  route: Route,
  scanEye: ScanEye,
  scrollText: ScrollText,
  search: Search,
  settings: Settings,
  shieldCheck: ShieldCheck,
  skipForward: SkipForward,
  sliders: SlidersHorizontal,
  sparkles: Sparkles,
  square: Square,
  sun: Sun,
  trash2: Trash2,
  upload: Upload,
  x: X,
} as const;

export type UiIconName = keyof typeof UI_ICONS;

const ICON_HTML_CACHE = new Map<string, string>();

export function iconHtml(name: UiIconName, size = 15): string {
  const key = `${name}:${size}`;
  const cached = ICON_HTML_CACHE.get(key);
  if (cached !== undefined) return cached;
  const node: IconNode = UI_ICONS[name];
  const el = createElement(node);
  el.setAttribute('width', String(size));
  el.setAttribute('height', String(size));
  el.setAttribute('stroke-width', '1.9');
  const html = el.outerHTML;
  ICON_HTML_CACHE.set(key, html);
  return html;
}

/** Commercial-grade geometric compass emblem SVG (exact match with app icon.png / icon.ico & floating orb) */
export function brandEmblemSvg(size = 24): string {
  return `<svg xmlns="http://www.w3.org/2000/svg" width="${size}" height="${size}" viewBox="0 0 64 64" fill="none" class="brand-emblem-svg">
    <defs>
      <radialGradient id="spEmblemDial" cx="22" cy="18" r="46" gradientUnits="userSpaceOnUse">
        <stop offset="0%" stop-color="#2a3650"/>
        <stop offset="50%" stop-color="#171f31"/>
        <stop offset="100%" stop-color="#0d121d"/>
      </radialGradient>
      <linearGradient id="spEmblemRim" x1="10" y1="8" x2="54" y2="56" gradientUnits="userSpaceOnUse">
        <stop offset="0%" stop-color="#e2e8f0" stop-opacity="0.52"/>
        <stop offset="46%" stop-color="#94a3b8" stop-opacity="0.22"/>
        <stop offset="100%" stop-color="#64748b" stop-opacity="0.40"/>
      </linearGradient>
      <linearGradient id="spEmblemNorthLit" x1="32" y1="12" x2="38" y2="32" gradientUnits="userSpaceOnUse">
        <stop offset="0%" stop-color="#dbeafe"/>
        <stop offset="45%" stop-color="#93c5fd"/>
        <stop offset="100%" stop-color="#60a5fa"/>
      </linearGradient>
      <linearGradient id="spEmblemNorthShade" x1="26" y1="12" x2="32" y2="32" gradientUnits="userSpaceOnUse">
        <stop offset="0%" stop-color="#60a5fa"/>
        <stop offset="100%" stop-color="#2563eb"/>
      </linearGradient>
      <linearGradient id="spEmblemSouthLit" x1="32" y1="32" x2="37.5" y2="52" gradientUnits="userSpaceOnUse">
        <stop offset="0%" stop-color="#3b82f6"/>
        <stop offset="100%" stop-color="#1d4ed8"/>
      </linearGradient>
      <linearGradient id="spEmblemSouthShade" x1="26.5" y1="32" x2="32" y2="52" gradientUnits="userSpaceOnUse">
        <stop offset="0%" stop-color="#1e40af"/>
        <stop offset="100%" stop-color="#172554"/>
      </linearGradient>
    </defs>
    <circle cx="32" cy="32" r="29.6" fill="url(#spEmblemDial)" stroke="url(#spEmblemRim)" stroke-width="1.5"/>
    <circle cx="32" cy="32" r="22.4" stroke="#94a3b8" stroke-opacity="0.20" stroke-width="1.05"/>
    <path d="M32 5.4V8.5" stroke="#93c5fd" stroke-width="1.8" stroke-linecap="round"/>
    <path d="M32 55.5V58.6M5.4 32H8.5M55.5 32H58.6" stroke="#cbd5e1" stroke-opacity="0.42" stroke-width="1.4" stroke-linecap="round"/>
    <path d="M14.4 14.4L16.3 16.3M49.6 14.4L47.7 16.3M14.4 49.6L16.3 47.7M49.6 49.6L47.7 47.7" stroke="#94a3b8" stroke-opacity="0.26" stroke-width="1.1" stroke-linecap="round"/>
    <path d="M14.2 32L32 27.6L49.8 32H14.2Z" fill="#cbd5e1" fill-opacity="0.34"/>
    <path d="M14.2 32H49.8L32 36.4L14.2 32Z" fill="#64748b" fill-opacity="0.34"/>
    <path d="M32 13.4L38.1 32.8L32 52.8L25.9 32.8Z" fill="#050811" fill-opacity="0.40"/>
    <path d="M32 12.2L37.5 32H32V12.2Z" fill="url(#spEmblemNorthLit)"/>
    <path d="M32 12.2V32H26.5L32 12.2Z" fill="url(#spEmblemNorthShade)"/>
    <path d="M32 32H37.5L32 51.8V32Z" fill="url(#spEmblemSouthLit)"/>
    <path d="M26.5 32H32V51.8L26.5 32Z" fill="url(#spEmblemSouthShade)"/>
    <circle cx="32" cy="32" r="5.4" fill="#0e1420"/>
    <circle cx="32" cy="32" r="4.3" fill="#131b29" stroke="#f8fafc" stroke-width="1.25"/>
    <circle cx="32" cy="32" r="2.2" fill="#2dd4bf"/>
    <circle cx="31.25" cy="31.25" r="0.75" fill="#ccfbf1"/>
  </svg>`;
}

export function windowRestoreSvg(size = 13): string {
  return `<svg xmlns="http://www.w3.org/2000/svg" width="${size}" height="${size}" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round">
    <rect x="2.5" y="5" width="8.5" height="8.5" rx="1"/>
    <path d="M5.5 5V3.5a1 1 0 0 1 1-1h6a1 1 0 0 1 1 1v6a1 1 0 0 1-1 1H11"/>
  </svg>`;
}

export function githubMarkSvg(size = 14): string {
  return `<svg xmlns="http://www.w3.org/2000/svg" width="${size}" height="${size}" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true"><path d="M12 .5A12 12 0 0 0 8.2 23.9c.6.1.8-.3.8-.6v-2.2c-3.3.7-4-1.4-4-1.4-.5-1.4-1.3-1.8-1.3-1.8-1.1-.7.1-.7.1-.7 1.2.1 1.8 1.2 1.8 1.2 1.1 1.8 2.8 1.3 3.5 1 .1-.8.4-1.3.8-1.6-2.7-.3-5.5-1.3-5.5-5.9 0-1.3.5-2.4 1.2-3.2-.1-.3-.5-1.5.1-3.2 0 0 1-.3 3.3 1.2a11.5 11.5 0 0 1 6 0c2.3-1.5 3.3-1.2 3.3-1.2.7 1.7.2 2.9.1 3.2.8.8 1.2 1.9 1.2 3.2 0 4.6-2.8 5.6-5.5 5.9.4.4.8 1.1.8 2.2v3.3c0 .3.2.7.8.6A12 12 0 0 0 12 .5z"/></svg>`;
}
