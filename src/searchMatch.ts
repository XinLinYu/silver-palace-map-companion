import type { ResolvedElevation } from './elevation';
import type { MarkerRecord } from './types';

export const STACK_MERGE_RADIUS_PX = 3.5;

const OBJECTIVE_LABELS: Record<string, string> = {
  'challenge.rescue': '挑战目标：营救人质',
  'challenge.clear': '挑战目标：肃清威胁',
  'challenge.exercise': '挑战目标：实战演练',
  'challenge.stealth': '挑战目标：潜行行动',
  'challenge.light': '挑战目标：光影机关',
  'challenge.stone': '挑战目标：石碑机关',
  'challenge.cross': '挑战目标：越障挑战',
  'challenge.cell': '挑战目标：牢笼解救',
  'challenge.restore': '挑战目标：修复设施',
};

export function localizeObjective(objective: string | null | undefined): string {
  const key = (objective ?? '').trim();
  if (!key) return '';
  return OBJECTIVE_LABELS[key] ?? `挑战目标：${key}`;
}

export function buildMarkerStaticHaystack(m: MarkerRecord): string {
  const rewardNames = m.rewards.map((r) => r.name).join(' ');
  const objZh = localizeObjective(m.objective);
  return `${m.id} ${m.name} ${m.title ?? ''} ${m.note ?? ''} ${m.rewardNote ?? ''} ${objZh} ${m.objective ?? ''} ${rewardNames} ${m.resolvedRegion} ${m.passwords.join(' ')}`.toLowerCase();
}

export function markerMatchesSearchQuery(
  _m: MarkerRecord,
  qLower: string,
  staticHaystack: string,
  elev: ResolvedElevation,
  customNote?: string,
): boolean {
  if (!qLower) return true;
  if (staticHaystack.includes(qLower)) return true;
  if (elev.shortLabel.toLowerCase().includes(qLower)) return true;
  if (elev.detailTag.toLowerCase().includes(qLower)) return true;
  if (customNote && customNote.toLowerCase().includes(qLower)) return true;
  return false;
}

export interface SpatialCluster<T> {
  key: string;
  seedLat: number;
  seedLng: number;
  items: T[];
}

/**
 * Deterministic spatial radius clustering without grid-boundary splitting.
 * Compares candidates against each cluster's seed coordinate so co-located markers
 * within `radiusPx` always merge regardless of grid alignment, while rows of nearby
 * gather items do not transitively chain-merge.
 */
export function clusterByRadius<T>(
  entries: readonly T[],
  getLat: (item: T) => number,
  getLng: (item: T) => number,
  getKey: (item: T) => string,
  radiusPx = STACK_MERGE_RADIUS_PX,
): SpatialCluster<T>[] {
  const cellSize = Math.max(radiusPx, 1);
  const grid = new Map<string, SpatialCluster<T>[]>();
  const clusters: SpatialCluster<T>[] = [];

  for (const item of entries) {
    const lat = getLat(item);
    const lng = getLng(item);
    const cx = Math.floor(lng / cellSize);
    const cy = Math.floor(lat / cellSize);

    let bestCluster: SpatialCluster<T> | null = null;
    let bestDist = Infinity;

    for (let dy = -1; dy <= 1; dy++) {
      for (let dx = -1; dx <= 1; dx++) {
        const cell = grid.get(`${cy + dy}:${cx + dx}`);
        if (!cell) continue;
        for (const cl of cell) {
          const d = Math.hypot(lat - cl.seedLat, lng - cl.seedLng);
          if (d <= radiusPx && d < bestDist) {
            bestDist = d;
            bestCluster = cl;
          }
        }
      }
    }

    if (bestCluster) {
      bestCluster.items.push(item);
    } else {
      const cl: SpatialCluster<T> = {
        key: `cl:${getKey(item)}`,
        seedLat: lat,
        seedLng: lng,
        items: [item],
      };
      clusters.push(cl);
      const cellKey = `${cy}:${cx}`;
      const bucket = grid.get(cellKey);
      if (bucket) bucket.push(cl);
      else grid.set(cellKey, [cl]);
    }
  }

  return clusters;
}
