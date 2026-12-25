import {
  ELEVATION_DETAIL_SEWER_GLOSSARY,
  ELEVATION_DETAIL_SURFACE_GLOSSARY,
  ELEVATION_SHORT_GLOSSARY,
  getResolvedLocale,
} from './i18n';
import type { ElevationFilter, ElevationLevel } from './types';

export const ELEVATION_LEVELS: readonly ElevationLevel[] = [
  'air',
  'high',
  'indoor',
  'ground',
  'low',
  'unknown',
];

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

export function getElevationShortLabel(level: ElevationLevel): string {
  return ELEVATION_SHORT_GLOSSARY[level][getResolvedLocale()];
}

export function defaultElevationDetailTag(level: ElevationLevel, isSewerLayer: boolean): string {
  const loc = getResolvedLocale();
  return isSewerLayer
    ? ELEVATION_DETAIL_SEWER_GLOSSARY[level][loc]
    : ELEVATION_DETAIL_SURFACE_GLOSSARY[level][loc];
}

export function matchesElevationFilter(level: ElevationLevel, filter: ElevationFilter): boolean {
  if (filter === 'all') return true;
  if (filter === 'elevated') return level === 'air' || level === 'high';
  return level === filter;
}

export function formatElevationShortTag(elev: ResolvedElevation): string {
  return elev.level === 'unknown' ? `${elev.shortLabel}?` : elev.shortLabel;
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

export { elevationBadgeSvg } from './elevationIcons';
