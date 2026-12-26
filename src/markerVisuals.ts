import { elevationBadgeSvg } from './elevationIcons';
import type { UiIconName } from './icons';
import type { ElevationLevel, GameCategoryId, MarkerVisualSpec } from './types';

export const DEFAULT_HIDDEN_REFRESHABLE_ITEMS: readonly string[] = [
  'gather_whitesand',
  'gather_snail',
  'gather_electrocore',
  'gather_mistletoe',
];

export const CATEGORY_ICON_NAMES: Record<GameCategoryId, UiIconName> = {
  chest: 'gem',
  explore: 'compass',
  collect: 'bookOpen',
  errand: 'scrollText',
  anecdote: 'messageCircle',
  gather: 'leaf',
};

export const CATEGORY_DISPLAY_ORDER: GameCategoryId[] = [
  'chest',
  'explore',
  'collect',
  'errand',
  'anecdote',
  'gather',
];

const FULL_MEDALLION_CROP: [number, number, number, number] = [0, 0, 1, 1];

function spec(
  itemId: string,
  categoryId: GameCategoryId,
  ringColor: string,
  glowColor: string,
  baseSize: number,
  countsForRegionProgress: boolean,
): [string, MarkerVisualSpec] {
  return [
    itemId,
    {
      itemId,
      categoryId,
      iconUrl: `/game-icons/medallions/${itemId}.webp`,
      iconCrop: FULL_MEDALLION_CROP,
      ringColor,
      glowColor,
      baseSize,
      countsForRegionProgress,
    },
  ];
}

export const ITEM_VISUALS: Record<string, MarkerVisualSpec> = Object.fromEntries([
  // Chests & Safes (Victorian Champagne Gold / Warm Amber / Sterling Silver)
  spec('chest_safe', 'chest', '#eb9c52', 'rgba(235, 156, 82, 0.54)', 37, true),
  spec('chest_gold', 'chest', '#e8ca82', 'rgba(232, 202, 130, 0.56)', 36, true),
  spec('Chest_Medium', 'chest', '#85c7e3', 'rgba(133, 199, 227, 0.48)', 34, true),
  spec('chest_white', 'chest', '#cfc5b0', 'rgba(207, 197, 176, 0.40)', 32, true),
  spec('chest_sky', 'chest', '#d998b8', 'rgba(217, 152, 184, 0.46)', 34, true),
  spec('MailBox', 'chest', '#d8b46d', 'rgba(216, 180, 109, 0.46)', 32, true),

  // Exploration — Combat & Crisis (Antique Crimson Copper)
  spec('explore_boss', 'explore', '#d97268', 'rgba(217, 114, 104, 0.52)', 36, true),
  spec('explore_danger', 'explore', '#d98462', 'rgba(217, 132, 98, 0.48)', 34, true),
  spec('explore_rescue', 'explore', '#db996b', 'rgba(219, 153, 107, 0.46)', 34, true),
  spec('explore_nightmare', 'explore', '#cf6e68', 'rgba(207, 110, 104, 0.48)', 35, true),
  spec('explore_crisis', 'explore', '#d46a7a', 'rgba(212, 106, 122, 0.48)', 35, true),
  spec('explore_erosion', 'explore', '#cc6262', 'rgba(204, 98, 98, 0.48)', 35, true),

  // Exploration — Puzzles, Mechanisms & Detective Clues (Victorian Teal Slate / Indigo)
  spec('explore_pin', 'explore', '#a79ae0', 'rgba(167, 154, 224, 0.48)', 34, true),
  spec('explore_suspect', 'explore', '#9a8cd8', 'rgba(154, 140, 216, 0.46)', 34, true),
  spec('explore_LostPackage', 'explore', '#a595de', 'rgba(165, 149, 222, 0.46)', 34, true),
  spec('explore_rumor', 'explore', '#94a8d6', 'rgba(148, 168, 214, 0.44)', 32, true),
  spec('explore_wallgame', 'explore', '#75b8cf', 'rgba(117, 184, 207, 0.46)', 33, true),
  spec('explore_calibrate', 'explore', '#72c2b6', 'rgba(114, 194, 182, 0.46)', 33, true),
  spec('explore_grid', 'explore', '#72b4d9', 'rgba(114, 180, 217, 0.46)', 33, true),
  spec('explore_doorlock', 'explore', '#74c29d', 'rgba(116, 194, 157, 0.46)', 33, true),
  spec('explore_restart', 'explore', '#78bdd4', 'rgba(120, 189, 212, 0.46)', 33, true),
  spec('explore_scene', 'explore', '#7ec7be', 'rgba(126, 199, 190, 0.46)', 33, true),
  spec('explore_repair', 'explore', '#78c4a0', 'rgba(120, 196, 160, 0.46)', 33, true),
  spec('explore_cat', 'explore', '#82cca6', 'rgba(130, 204, 166, 0.46)', 33, true),
  spec('explore_cell', 'explore', '#78c6d4', 'rgba(120, 198, 212, 0.46)', 33, true),

  // Literature & Art Collectibles (Victorian Mauve Violet)
  spec('gather_paper', 'collect', '#c292d9', 'rgba(194, 146, 217, 0.46)', 32, true),
  spec('gather_painting', 'collect', '#cc9ae0', 'rgba(204, 154, 224, 0.46)', 32, true),
  spec('gather_phonograph', 'collect', '#b885d1', 'rgba(184, 133, 209, 0.46)', 32, true),
  spec('gather_notice', 'collect', '#d1a8e0', 'rgba(209, 168, 224, 0.46)', 32, true),
  spec('collect_special', 'collect', '#e0a6e8', 'rgba(224, 166, 232, 0.50)', 34, true),
  spec('catalog_book', 'collect', '#c798e3', 'rgba(199, 152, 227, 0.46)', 32, true),
  spec('catalog_story', 'collect', '#ba96de', 'rgba(186, 150, 222, 0.46)', 32, true),

  // Citizen Errands & Anecdotes (Warm Parchment Gold / Cool Moonlight Silver)
  spec('errand_talk', 'errand', '#c9a86c', 'rgba(201, 168, 108, 0.42)', 30, true),
  spec('errand_arrival', 'errand', '#c9a86c', 'rgba(201, 168, 108, 0.42)', 30, true),
  spec('errand_follow', 'errand', '#c9a86c', 'rgba(201, 168, 108, 0.42)', 30, true),
  spec('anecdote_talk', 'anecdote', '#b3c4d9', 'rgba(179, 196, 217, 0.42)', 30, true),
  spec('anecdote_arrival', 'anecdote', '#b3c4d9', 'rgba(179, 196, 217, 0.42)', 30, true),
  spec('anecdote_guide', 'anecdote', '#b3c4d9', 'rgba(179, 196, 217, 0.42)', 30, true),

  // Refreshable Gathering Materials (Muted Sage Moss — Hidden by Default)
  spec('gather_whitesand', 'gather', '#96bd79', 'rgba(150, 189, 121, 0.38)', 27, false),
  spec('gather_snail', 'gather', '#8bb872', 'rgba(139, 184, 114, 0.38)', 27, false),
  spec('gather_electrocore', 'gather', '#7db585', 'rgba(125, 181, 133, 0.38)', 27, false),
  spec('gather_mistletoe', 'gather', '#7ab57e', 'rgba(122, 181, 126, 0.38)', 27, false),
]);

const FALLBACK_SPEC: MarkerVisualSpec = {
  itemId: 'unknown',
  categoryId: 'explore',
  iconUrl: '/game-icons/medallions/explore_suspect.webp',
  iconCrop: FULL_MEDALLION_CROP,
  ringColor: '#c9a86c',
  glowColor: 'rgba(201, 168, 108, 0.42)',
  baseSize: 32,
  countsForRegionProgress: true,
};

export function getVisualSpec(itemId: string): MarkerVisualSpec {
  return ITEM_VISUALS[itemId] ?? FALLBACK_SPEC;
}

export interface MedallionMetallicStops {
  hi: string;
  mid: string;
  lo: string;
  sheen: string;
}

const METALLIC_STOP_CACHE = new Map<string, MedallionMetallicStops>();

function mixHexToRgb(hex: string, target: [number, number, number], t: number): string {
  const clean = hex.replace('#', '');
  const r = parseInt(clean.slice(0, 2), 16) || 201;
  const g = parseInt(clean.slice(2, 4), 16) || 168;
  const b = parseInt(clean.slice(4, 6), 16) || 108;
  const mr = Math.round(r + (target[0] - r) * t);
  const mg = Math.round(g + (target[1] - g) * t);
  const mb = Math.round(b + (target[2] - b) * t);
  return `rgb(${mr}, ${mg}, ${mb})`;
}

export function getMedallionMetallicStops(ringHex: string): MedallionMetallicStops {
  const cached = METALLIC_STOP_CACHE.get(ringHex);
  if (cached) return cached;
  const stops: MedallionMetallicStops = {
    hi: mixHexToRgb(ringHex, [255, 248, 228], 0.56),
    mid: ringHex,
    lo: mixHexToRgb(ringHex, [22, 26, 36], 0.46),
    sheen: mixHexToRgb(ringHex, [255, 242, 206], 0.24),
  };
  METALLIC_STOP_CACHE.set(ringHex, stops);
  return stops;
}

export function renderNativeMedallionHtml(
  itemId: string,
  size = 30,
  collected = false,
  elevationLevel?: ElevationLevel,
): string {
  const vis = getVisualSpec(itemId);
  const rim = getMedallionMetallicStops(vis.ringColor);
  const bezelPad = size >= 38 ? 2.2 : 1.75;
  const elevHtml =
    elevationLevel && elevationLevel !== 'ground'
      ? `<span class="native-medallion-elev is-${elevationLevel}" aria-hidden="true">${elevationBadgeSvg(
          elevationLevel,
          size >= 38 ? 11 : 9,
        )}</span>`
      : '';

  return `<span class="native-medallion${collected ? ' is-collected' : ''}${
    elevationLevel && elevationLevel !== 'ground' ? ` has-elev elev-${elevationLevel}` : ''
  }" style="width:${size}px;height:${size}px;padding:${bezelPad}px;--ring-hi:${rim.hi};--ring-mid:${rim.mid};--ring-lo:${rim.lo};--ring-sheen:${rim.sheen};--ring-glow:${vis.glowColor};">
    <span class="native-medallion-core">
      <img src="${vis.iconUrl}" alt="" draggable="false" />
    </span>
    ${elevHtml}
  </span>`;
}

let activePackAssetRevision = '';

export function setPackAssetRevision(rev: string | null | undefined): void {
  const clean = (rev ?? '').trim().replace(/[^a-zA-Z0-9_-]/g, '').slice(0, 16);
  activePackAssetRevision = clean;
}

export function getPackAssetRevision(): string {
  return activePackAssetRevision;
}

export function packAssetUrl(relPath: string): string {
  const clean = relPath.replace(/^\.\//, '').replace(/^\/+/, '');
  const scheme = window.location.protocol === 'https:' ? 'https' : 'http';
  const base = document.documentElement.hasAttribute('data-mobile')
    ? `/media/${clean.split('/').map(encodeURIComponent).join('/')}`
    : `${scheme}://sppack.localhost/${encodeURI(clean)}`;
  return activePackAssetRevision ? `${base}?v=${activePackAssetRevision}` : base;
}
