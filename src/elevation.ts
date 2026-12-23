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

export { elevationBadgeSvg } from './elevationIcons';
