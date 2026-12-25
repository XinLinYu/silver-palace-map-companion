import rawElevationMetaJson from './data/elevationMeta.json';
import {
  defaultElevationDetailTag,
  ELEVATION_SORT_RANK,
  getElevationShortLabel,
  isValidElevationLevel,
  type ResolvedElevation,
} from './elevationLabels';
import { getResolvedLocale } from './i18n';
import type { ElevationLevel, MarkerRecord } from './types';

export * from './elevationLabels';

interface RawElevationEntry {
  l: ElevationLevel;
  t?: string;
}

const BUILTIN_ELEVATION_META = rawElevationMetaJson as Record<string, RawElevationEntry>;

export function resolveMarkerElevation(
  marker: MarkerRecord,
  overrides?: Record<string, ElevationLevel>,
): ResolvedElevation {
  const isSewerLayer = Boolean(marker.indoor);
  const builtin = BUILTIN_ELEVATION_META[marker.id];
  const overrideLevel = overrides?.[marker.id];
  const loc = getResolvedLocale();
  const useBuiltinDetail = loc === 'zh-CN';

  if (isValidElevationLevel(overrideLevel)) {
    const detailTag =
      useBuiltinDetail && builtin && builtin.l === overrideLevel && builtin.t
        ? builtin.t
        : defaultElevationDetailTag(overrideLevel, isSewerLayer);
    return {
      level: overrideLevel,
      shortLabel: getElevationShortLabel(overrideLevel),
      detailTag,
      isOverridden: true,
      sortRank: ELEVATION_SORT_RANK[overrideLevel],
    };
  }

  if (builtin && isValidElevationLevel(builtin.l)) {
    return {
      level: builtin.l,
      shortLabel: getElevationShortLabel(builtin.l),
      detailTag:
        (useBuiltinDetail ? builtin.t?.trim() : '') ||
        defaultElevationDetailTag(builtin.l, isSewerLayer),
      isOverridden: false,
      sortRank: ELEVATION_SORT_RANK[builtin.l],
    };
  }

  if (marker.itemId === 'chest_sky') {
    return {
      level: 'air',
      shortLabel: getElevationShortLabel('air'),
      detailTag: loc === 'en-US' ? 'Mid-air Balloon' : loc === 'zh-TW' ? '半空氣球' : '半空气球',
      isOverridden: false,
      sortRank: ELEVATION_SORT_RANK.air,
    };
  }

  return {
    level: 'unknown',
    shortLabel: getElevationShortLabel('unknown'),
    detailTag:
      loc === 'en-US'
        ? 'Unverified'
        : loc === 'zh-TW'
          ? '新增未標·待核實'
          : '新增未标·待核实',
    isOverridden: false,
    sortRank: ELEVATION_SORT_RANK.unknown,
  };
}

export function getBuiltinElevationCount(): number {
  return Object.keys(BUILTIN_ELEVATION_META).length;
}
