import { zhCN, type MessageKey } from './locales/zh-CN';
import type { LocalePreference, ResolvedLocale } from './types';

export * from './gameGlossary';
export type { MessageKey } from './locales/zh-CN';
export type { LocalePreference, ResolvedLocale } from './types';

const loadedBundles: Partial<Record<ResolvedLocale, Record<MessageKey, string>>> = {
  'zh-CN': zhCN,
};
const inflightLoads = new Map<ResolvedLocale, Promise<void>>();

let currentPref: LocalePreference = 'auto';
let currentResolved: ResolvedLocale = detectBrowserLocale();
let localeRequest = 0;
const listeners = new Set<(locale: ResolvedLocale, pref: LocalePreference) => void>();

export function detectBrowserLocale(): ResolvedLocale {
  const raw = (typeof navigator !== 'undefined' ? navigator.language || '' : '').toLowerCase();
  if (raw.startsWith('zh')) {
    if (raw.includes('tw') || raw.includes('hk') || raw.includes('mo') || raw.includes('hant')) {
      return 'zh-TW';
    }
    return 'zh-CN';
  }
  return 'en-US';
}

export function normalizeLocalePref(raw: string | null | undefined): LocalePreference {
  const clean = (raw ?? '').trim();
  if (clean === 'zh-CN' || clean === 'zh-TW' || clean === 'en-US' || clean === 'auto') {
    return clean;
  }
  const lower = clean.toLowerCase().replace('_', '-');
  if (lower === 'zh-cn' || lower === 'zh-hans') return 'zh-CN';
  if (lower === 'zh-tw' || lower === 'zh-hk' || lower === 'zh-hant') return 'zh-TW';
  if (lower === 'en' || lower.startsWith('en-')) return 'en-US';
  return 'auto';
}

export function resolveLocalePreference(pref: LocalePreference): ResolvedLocale {
  if (pref === 'auto') return detectBrowserLocale();
  return pref;
}

function applyDocumentLang(resolved: ResolvedLocale): void {
  if (typeof document !== 'undefined' && document.documentElement) {
    document.documentElement.lang = resolved;
  }
}

function notifyListeners(): void {
  for (const cb of listeners) {
    try {
      cb(currentResolved, currentPref);
    } catch {
      // Ignore subscriber error
    }
  }
}

export function ensureLocaleLoaded(resolved: ResolvedLocale): Promise<void> {
  if (loadedBundles[resolved]) {
    return Promise.resolve();
  }
  const existing = inflightLoads.get(resolved);
  if (existing) return existing;

  const p = (async () => {
    try {
      if (resolved === 'zh-TW') {
        const mod = await import('./locales/zh-TW');
        loadedBundles['zh-TW'] = mod.zhTW;
      } else if (resolved === 'en-US') {
        const mod = await import('./locales/en-US');
        loadedBundles['en-US'] = mod.enUS;
      }
    } finally {
      inflightLoads.delete(resolved);
    }
  })();
  inflightLoads.set(resolved, p);
  return p;
}

/** Async locale setter that guarantees the target bundle is loaded before updating subscribers. */
export async function loadLocalePreference(raw: string | null | undefined): Promise<boolean> {
  const request = ++localeRequest;
  const nextPref = normalizeLocalePref(raw);
  const nextResolved = resolveLocalePreference(nextPref);
  await ensureLocaleLoaded(nextResolved);
  if (request !== localeRequest) return false;
  const changed = nextPref !== currentPref || nextResolved !== currentResolved;
  currentPref = nextPref;
  currentResolved = nextResolved;
  applyDocumentLang(currentResolved);
  if (changed) {
    notifyListeners();
  }
  return changed;
}

export function setLocalePreference(raw: string | null | undefined): boolean {
  localeRequest++;
  const nextPref = normalizeLocalePref(raw);
  const nextResolved = resolveLocalePreference(nextPref);
  const changed = nextPref !== currentPref || nextResolved !== currentResolved;
  currentPref = nextPref;
  currentResolved = nextResolved;
  applyDocumentLang(currentResolved);

  if (!loadedBundles[nextResolved]) {
    void ensureLocaleLoaded(nextResolved).then(() => {
      if (currentResolved === nextResolved) {
        notifyListeners();
      }
    });
  } else if (changed) {
    notifyListeners();
  }
  return changed;
}

export function getLocalePreference(): LocalePreference {
  return currentPref;
}

export function getResolvedLocale(): ResolvedLocale {
  return currentResolved;
}

export function onLocaleChange(
  cb: (locale: ResolvedLocale, pref: LocalePreference) => void,
): () => void {
  listeners.add(cb);
  return () => listeners.delete(cb);
}

export function t(key: MessageKey, params?: Record<string, string | number>): string {
  const bundle = loadedBundles[currentResolved] ?? zhCN;
  let text = bundle[key] ?? zhCN[key] ?? key;
  if (params) {
    for (const [k, v] of Object.entries(params)) {
      text = text.replaceAll(`{${k}}`, String(v));
    }
  }
  return text;
}

applyDocumentLang(currentResolved);
if (!loadedBundles[currentResolved]) {
  void ensureLocaleLoaded(currentResolved).then(() => {
    notifyListeners();
  });
}
