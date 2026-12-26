import { getResolvedLocale, localizeCategory, localizeDistrict, localizeItem, t } from './i18n';
import { renderNativeMedallionHtml } from './markerVisuals';
import type { MarkerRecord, PackData } from './types';

let cachedLabelPack: PackData | undefined;
let cachedLabelLocale = '';
let cachedItemLabels = new Map<string, string>();

function getItemLabels(pack: PackData, loc: ReturnType<typeof getResolvedLocale>): Map<string, string> {
  if (cachedLabelPack === pack && cachedLabelLocale === loc) {
    return cachedItemLabels;
  }
  const labels = new Map<string, string>();
  for (const cat of pack.categories) {
    for (const item of cat.items) {
      const prefix = ['errand', 'anecdote'].includes(cat.id) ? localizeCategory(cat.id, cat.name, loc) + ' · ' : '';
      labels.set(item.id, prefix + localizeItem(item.id, item.name, loc));
    }
  }
  cachedLabelPack = pack;
  cachedLabelLocale = loc;
  cachedItemLabels = labels;
  return labels;
}

export function html(value: string): string {
  return value.replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;').replaceAll("'", '&#39;');
}

export function isCrystal(name: string): boolean {
  return ['反应釜晶体', '反應釜晶體', 'Reactor Crystal', 'Reactor Crystals'].includes(name.trim());
}

export function crystalText(m: MarkerRecord, detail = false): string {
  const c = m.crystal;
  const amount = c?.value == null ? '' : ' ×' + c.value;
  const source = detail && c?.raw != null && c.status !== 'fixed' && c.status !== 'excluded'
    ? ' · ' + t(c.template ? 'run.template' : 'run.individual') : '';
  return t('run.title') + amount + ' · ' + t(`run.${c?.status ?? 'unknown'}`) + source;
}

export function total(markers: MarkerRecord[]): number {
  let sum = 0;
  for (let i = 0; i < markers.length; i++) {
    sum += markers[i].crystal?.value ?? 0;
  }
  return sum;
}

export function breakdown(pack: PackData, markers: MarkerRecord[], district: boolean): string {
  const loc = getResolvedLocale();
  const labels = district ? null : getItemLabels(pack, loc);
  const groups = new Map<string, { sum: number; count: number }>();
  for (let i = 0; i < markers.length; i++) {
    const m = markers[i];
    const c = m.crystal;
    if (!c?.value) continue;
    const key = district ? m.resolvedRegion : m.itemId;
    const group = groups.get(key);
    if (group) {
      group.sum += c.value;
      group.count++;
    } else {
      groups.set(key, { sum: c.value, count: 1 });
    }
  }
  if (!groups.size) return `<p>${t('run.noCrystals')}</p>`;
  const rows = [...groups].sort((a, b) => b[1].sum - a[1].sum)
    .map(([id, { count, sum }]) => {
      const title = district ? localizeDistrict(id, loc) : labels!.get(id) ?? id;
      const icon = district ? '' : renderNativeMedallionHtml(id, 24, false);
      return `<div class="sp-audit-row"><span class="sp-audit-title">${icon}<strong>${html(title)} · ${count}</strong></span><b>${sum.toLocaleString()}</b></div>`;
    }).join('');
  return `<div class="sp-audit-list">${rows}</div>`;
}
