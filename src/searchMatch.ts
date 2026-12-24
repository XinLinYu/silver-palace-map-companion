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
  const noteLower = customNote ? customNote.toLowerCase() : '';
  const elevShort = elev.shortLabel.toLowerCase();
  const elevDetail = elev.detailTag.toLowerCase();
  const matchSingleToken = (tok: string): boolean =>
    staticHaystack.includes(tok) ||
    elevShort.includes(tok) ||
    elevDetail.includes(tok) ||
    (noteLower.length > 0 && noteLower.includes(tok));

  if (!qLower.includes(' ')) {
    return matchSingleToken(qLower);
  }
  const tokens = qLower.split(/\s+/).filter(Boolean);
  for (let i = 0; i < tokens.length; i++) {
    if (!matchSingleToken(tokens[i])) return false;
  }
  return true;
}

export interface MarkerSearchIndexEntry {
  marker: MarkerRecord;
  staticHaystack: string;
  idLower: string;
  nameLower: string;
  titleLower: string;
  passcodes: string[];
}

export function buildMarkerSearchIndex(markers: readonly MarkerRecord[]): MarkerSearchIndexEntry[] {
  const entries = new Array<MarkerSearchIndexEntry>(markers.length);
  for (let i = 0; i < markers.length; i++) {
    const m = markers[i];
    entries[i] = {
      marker: m,
      staticHaystack: buildMarkerStaticHaystack(m),
      idLower: m.id.toLowerCase(),
      nameLower: m.name.toLowerCase(),
      titleLower: (m.title ?? '').toLowerCase(),
      passcodes: m.passwords,
    };
  }
  return entries;
}

/**
 * Fast pre-indexed search supporting multi-token space-separated queries and relevance ranking
 * (exact ID/passcode > title/name hit > uncollected before collected).
 */
export function queryMarkerSearchIndex(
  index: readonly MarkerSearchIndexEntry[],
  rawQuery: string,
  collectedIds: ReadonlySet<string>,
  notes: Readonly<Record<string, string>>,
  resolveElev: (m: MarkerRecord) => ResolvedElevation,
): { matches: MarkerRecord[]; matchIdSet: Set<string> } {
  const qLower = rawQuery.trim().toLowerCase();
  const matchIdSet = new Set<string>();
  if (!qLower || index.length === 0) {
    return { matches: [], matchIdSet };
  }

  const tokens = qLower.includes(' ') ? qLower.split(/\s+/).filter(Boolean) : [qLower];
  const scored: Array<{ marker: MarkerRecord; rank: number; done: number }> = [];

  for (let i = 0; i < index.length; i++) {
    const entry = index[i];
    const m = entry.marker;
    let allStaticHit = true;
    for (let t = 0; t < tokens.length; t++) {
      if (!entry.staticHaystack.includes(tokens[t])) {
        allStaticHit = false;
        break;
      }
    }

    if (!allStaticHit) {
      const elev = resolveElev(m);
      const elevShort = elev.shortLabel.toLowerCase();
      const elevDetail = elev.detailTag.toLowerCase();
      const note = notes[m.id];
      const noteLower = note ? note.toLowerCase() : '';
      let ok = true;
      for (let t = 0; t < tokens.length; t++) {
        const tok = tokens[t];
        if (
          !entry.staticHaystack.includes(tok) &&
          !elevShort.includes(tok) &&
          !elevDetail.includes(tok) &&
          !(noteLower.length > 0 && noteLower.includes(tok))
        ) {
          ok = false;
          break;
        }
      }
      if (!ok) continue;
    }

    let rank = 3;
    if (entry.idLower === qLower || entry.passcodes.includes(qLower)) {
      rank = 0;
    } else if (entry.nameLower.startsWith(qLower) || entry.titleLower.startsWith(qLower)) {
      rank = 1;
    } else if (entry.nameLower.includes(qLower) || entry.titleLower.includes(qLower)) {
      rank = 2;
    }
    scored.push({ marker: m, rank, done: collectedIds.has(m.id) ? 1 : 0 });
    matchIdSet.add(m.id);
  }

  scored.sort((a, b) => {
    if (a.rank !== b.rank) return a.rank - b.rank;
    if (a.done !== b.done) return a.done - b.done;
    return a.marker.id.localeCompare(b.marker.id);
  });

  return {
    matches: scored.map((s) => s.marker),
    matchIdSet,
  };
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
  const radiusSq = radiusPx * radiusPx;
  const grid = new Map<number, SpatialCluster<T>[]>();
  const clusters: SpatialCluster<T>[] = [];

  for (let i = 0; i < entries.length; i++) {
    const item = entries[i];
    const lat = getLat(item);
    const lng = getLng(item);
    const cx = Math.floor(lng / cellSize);
    const cy = Math.floor(lat / cellSize);

    let bestCluster: SpatialCluster<T> | null = null;
    let bestDistSq = Infinity;

    for (let dy = -1; dy <= 1; dy++) {
      const rowKey = (cy + dy + 32768) * 65536;
      for (let dx = -1; dx <= 1; dx++) {
        const cell = grid.get(rowKey + (cx + dx + 32768));
        if (!cell) continue;
        for (let j = 0; j < cell.length; j++) {
          const cl = cell[j];
          const dLat = lat - cl.seedLat;
          const dLng = lng - cl.seedLng;
          const dSq = dLat * dLat + dLng * dLng;
          if (dSq <= radiusSq && dSq < bestDistSq) {
            bestDistSq = dSq;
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
      const cellKey = (cy + 32768) * 65536 + (cx + 32768);
      const bucket = grid.get(cellKey);
      if (bucket) bucket.push(cl);
      else grid.set(cellKey, [cl]);
    }
  }

  return clusters;
}
