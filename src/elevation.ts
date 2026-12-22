import rawElevationMetaJson from './data/elevationMeta.json';
import type { ElevationFilter, ElevationLevel, MarkerRecord } from './types';

interface RawElevationEntry {
  l: ElevationLevel;
  t?: string;
}

const BUILTIN_ELEVATION_META = rawElevationMetaJson as Record<string, RawElevationEntry>;

export const ELEVATION_LEVELS: readonly ElevationLevel[] = [
  'air',
  'high',
  'indoor',
  'ground',
  'low',
  'unknown',
];

export const ELEVATION_SHORT_LABELS: Record<ElevationLevel, string> = {
  air: '空中',
  high: '高处',
  indoor: '室内',
  ground: '平层',
  low: '低处',
  unknown: '存疑',
};

export const ELEVATION_SORT_RANK: Record<ElevationLevel, number> = {
  air: 5,
  high: 4,
  indoor: 3,
  ground: 2,
  low: 1,
  unknown: 0,
};

export interface ResolvedElevation {
  level: ElevationLevel;
  shortLabel: string;
  detailTag: string;
  isOverridden: boolean;
  sortRank: number;
}

export function isValidElevationLevel(val: unknown): val is ElevationLevel {
  return (
    val === 'air' ||
    val === 'high' ||
    val === 'indoor' ||
    val === 'ground' ||
    val === 'low' ||
    val === 'unknown'
  );
}

export function defaultElevationDetailTag(level: ElevationLevel, isSewerLayer: boolean): string {
  switch (level) {
    case 'air':
      return isSewerLayer ? '高空悬吊' : '半空悬空';
    case 'high':
      return isSewerLayer ? '上层平台' : '高处露天';
    case 'indoor':
      return isSewerLayer ? '独立密室' : '建筑室内';
    case 'ground':
      return isSewerLayer ? '本层平地' : '街面平层';
    case 'low':
      return isSewerLayer ? '下层水渠' : '低处下沉';
    case 'unknown':
      return '高度待核实';
  }
}

export function resolveMarkerElevation(
  marker: MarkerRecord,
  overrides?: Record<string, ElevationLevel>,
): ResolvedElevation {
  const isSewerLayer = Boolean(marker.indoor);
  const builtin = BUILTIN_ELEVATION_META[marker.id];
  const overrideLevel = overrides?.[marker.id];

  if (isValidElevationLevel(overrideLevel)) {
    const detailTag =
      builtin && builtin.l === overrideLevel && builtin.t
        ? builtin.t
        : defaultElevationDetailTag(overrideLevel, isSewerLayer);
    return {
      level: overrideLevel,
      shortLabel: ELEVATION_SHORT_LABELS[overrideLevel],
      detailTag,
      isOverridden: true,
      sortRank: ELEVATION_SORT_RANK[overrideLevel],
    };
  }

  if (builtin && isValidElevationLevel(builtin.l)) {
    return {
      level: builtin.l,
      shortLabel: ELEVATION_SHORT_LABELS[builtin.l],
      detailTag: builtin.t?.trim() || defaultElevationDetailTag(builtin.l, isSewerLayer),
      isOverridden: false,
      sortRank: ELEVATION_SORT_RANK[builtin.l],
    };
  }

  if (marker.itemId === 'chest_sky') {
    return {
      level: 'air',
      shortLabel: ELEVATION_SHORT_LABELS.air,
      detailTag: '半空气球',
      isOverridden: false,
      sortRank: ELEVATION_SORT_RANK.air,
    };
  }

  return {
    level: 'unknown',
    shortLabel: ELEVATION_SHORT_LABELS.unknown,
    detailTag: '新增未标·待核实',
    isOverridden: false,
    sortRank: ELEVATION_SORT_RANK.unknown,
  };
}

export function matchesElevationFilter(level: ElevationLevel, filter: ElevationFilter): boolean {
  if (filter === 'all') return true;
  if (filter === 'elevated') return level === 'air' || level === 'high';
  return level === filter;
}

export function formatElevationShortTag(elev: ResolvedElevation): string {
  return elev.level === 'unknown' ? '存疑?' : elev.shortLabel;
}

export function formatElevationTooltipPrefix(elev: ResolvedElevation): string {
  if (elev.level === 'unknown') {
    return `${elev.detailTag}?`;
  }
  if (elev.level === 'ground' || elev.detailTag.includes(elev.shortLabel)) {
    return elev.detailTag;
  }
  return `${elev.shortLabel}·${elev.detailTag}`;
}

export function getBuiltinElevationCount(): number {
  return Object.keys(BUILTIN_ELEVATION_META).length;
}

/** Pure crisp inline SVG micro-glyphs (zero emoji) matching Scheme A Victorian elevation ornaments */
export function elevationBadgeSvg(level: ElevationLevel, size = 13): string {
  switch (level) {
    case 'air':
      return `<svg xmlns="http://www.w3.org/2000/svg" width="${size}" height="${size}" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3.5 8.5L8 4L12.5 8.5"/><path d="M3.5 13L8 8.5L12.5 13"/></svg>`;
    case 'high':
      return `<svg xmlns="http://www.w3.org/2000/svg" width="${size}" height="${size}" viewBox="0 0 16 16" fill="currentColor"><path d="M8 3.2L13.5 11.4L8 9.2L2.5 11.4Z"/></svg>`;
    case 'indoor':
      return `<svg xmlns="http://www.w3.org/2000/svg" width="${size}" height="${size}" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round"><path d="M2.5 7.5L8 3L13.5 7.5"/><path d="M4.2 7.2V13H11.8V7.2"/><path d="M6.8 13V10.2C6.8 9.5 7.3 9 8 9C8.7 9 9.2 9.5 9.2 10.2V13"/></svg>`;
    case 'ground':
      return `<svg xmlns="http://www.w3.org/2000/svg" width="${size}" height="${size}" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><path d="M2.5 8H13.5"/><circle cx="8" cy="8" r="1.6" fill="currentColor" stroke="none"/></svg>`;
    case 'low':
      return `<svg xmlns="http://www.w3.org/2000/svg" width="${size}" height="${size}" viewBox="0 0 16 16" fill="currentColor"><path d="M8 12.8L2.5 4.6L8 6.8L13.5 4.6Z"/></svg>`;
    case 'unknown':
      return `<svg xmlns="http://www.w3.org/2000/svg" width="${size}" height="${size}" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M5.6 5.8C5.6 4.4 6.7 3.4 8.1 3.4C9.5 3.4 10.5 4.3 10.5 5.5C10.5 6.7 9.5 7.3 8.6 7.8C8.1 8.1 7.9 8.5 7.9 9.3V9.7"/><circle cx="7.9" cy="12.5" r="1.05" fill="currentColor" stroke="none"/></svg>`;
  }
}
