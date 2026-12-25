import type { PlayerPosePayload } from './types';

/** Both map windows own their own snapshot. Append to its tail without copying the entire trail. */
export function mergePlayerTrail(
  previous: PlayerPosePayload | null,
  next: PlayerPosePayload,
  windowMinutes: number,
): PlayerPosePayload {
  if (!next.trailIncremental || !previous) return next;

  const segments = previous.segments;
  for (const part of next.segments) {
    if (!part.points.length) continue;
    const tail = segments.at(-1);
    if (tail && !next.teleported && tail.targetKind === part.targetKind &&
        tail.sceneId === part.sceneId && tail.floorId === part.floorId) {
      for (const p of part.points) tail.points.push(p);
    } else {
      segments.push({ ...part, points: [...part.points] });
    }
  }

  // A full buffer can drop points before they expire. Use the tracker's exact cutoff.
  const cutoff = next.trailStartMs ?? next.updatedAtMs - windowMinutes * 60_000;
  while (segments.length) {
    const points = segments[0].points;
    let drop = 0;
    while (drop < points.length && points[drop].timestampMs < cutoff) drop++;
    if (drop < points.length) {
      if (drop) points.splice(0, drop);
      break;
    }
    segments.shift();
  }
  return { ...next, segments, trailIncremental: false };
}
