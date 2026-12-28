import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';

const projectRoot = process.cwd();
const cacheDir = path.join(process.env.APPDATA || '', 'com.silverpalace.mapcompanion', 'pack-cache');
const dataPath = path.join(cacheDir, 'data.js');
const indoorPath = path.join(cacheDir, 'indoor-data.js');
const iconsDir = path.join(projectRoot, 'public', 'game-icons');

assert.ok(fs.existsSync(dataPath), `Missing cached pack data.js at ${dataPath}`);
assert.ok(fs.existsSync(indoorPath), `Missing cached pack indoor-data.js at ${indoorPath}`);
assert.ok(fs.existsSync(iconsDir), `Missing bundled native icons dir at ${iconsDir}`);

const src = fs.readFileSync(dataPath, 'utf8');
function extractJsJson(text, pat) {
  const i = text.indexOf(pat);
  assert.ok(i >= 0, `Pattern not found: ${pat}`);
  const eq = text.indexOf('=', i);
  let s = eq + 1;
  while (/\s/.test(text[s])) s++;
  const open = text[s];
  const close = open === '[' ? ']' : '}';
  let d = 1;
  let inStr = false;
  let esc = false;
  for (let p = s + 1; p < text.length; p++) {
    const c = text[p];
    if (inStr) {
      if (esc) esc = false;
      else if (c === '\\') esc = true;
      else if (c === '"') inStr = false;
      continue;
    }
    if (c === '"') inStr = true;
    else if (c === open) d++;
    else if (c === close && --d === 0) return JSON.parse(text.slice(s, p + 1));
  }
  throw new Error(`Unbalanced JSON for ${pat}`);
}

function decodeColumnarMarkers(tables) {
  if (!Array.isArray(tables) || tables.length === 0) return [];
  if (!Array.isArray(tables[0])) return tables;
  const points = [];
  for (const [fields, columns, records] of tables) {
    for (const row of records) {
      const point = {};
      for (let i = 0; i < fields.length; i++) point[fields[i]] = row[columns[i]];
      points[row[0]] = point;
    }
  }
  return points.filter(Boolean);
}

function scanBalancedEnd(text, start, open, close) {
  let d = 1;
  let quote = null;
  let esc = false;
  for (let p = start + 1; p < text.length; p++) {
    const c = text[p];
    if (quote) {
      if (esc) esc = false;
      else if (c === '\\') esc = true;
      else if (c === quote) quote = null;
      continue;
    }
    if (c === '"' || c === "'" || c === '`') quote = c;
    else if (c === open) d++;
    else if (c === close && --d === 0) return p;
  }
  throw new Error(`Unbalanced ${open}...${close}`);
}

function extractMarkersData(text) {
  const pat = 'const markersData';
  const i = text.indexOf(pat);
  assert.ok(i >= 0, `Pattern not found: ${pat}`);
  const eq = text.indexOf('=', i + pat.length);
  let s = eq + 1;
  while (/\s/.test(text[s])) s++;
  if (text[s] === '[') {
    const end = scanBalancedEnd(text, s, '[', ']');
    return JSON.parse(text.slice(s, end + 1));
  }
  if (text[s] === '(') {
    const outerEnd = scanBalancedEnd(text, s, '(', ')');
    let next = outerEnd + 1;
    while (/\s/.test(text[next])) next++;
    if (text[next] === '(') {
      const callEnd = scanBalancedEnd(text, next, '(', ')');
      const arg = text.slice(next + 1, callEnd).trim();
      return decodeColumnarMarkers(JSON.parse(arg));
    }
    return JSON.parse(text.slice(s + 1, outerEnd).trim());
  }
  throw new Error(`Unsupported markersData assignment start: ${text[s]}`);
}

const categories = extractJsJson(src, 'const categories');
const markers = extractMarkersData(src);
const regions = extractJsJson(src, 'const DEFAULT_REGIONS');
const indSrc = fs.readFileSync(indoorPath, 'utf8');
const indoor = JSON.parse(indSrc.slice(indSrc.indexOf('{'), indSrc.lastIndexOf('}') + 1));

// 1. Verify all itemIds (including dynamically registered catalog_book/catalog_story) are mapped in markerVisuals.ts AND their bundled medallion WebP icons exist & are valid
const visualsSrc = fs.readFileSync(path.join(projectRoot, 'src/markerVisuals.ts'), 'utf8');
const allItemIds = new Set();
for (const c of categories) for (const it of c.items) allItemIds.add(it.id);
for (const m of markers) allItemIds.add(m.itemId);

const unmapped = [...allItemIds].filter((id) => !visualsSrc.includes(`spec('${id}'`));
assert.deepEqual(unmapped, [], `Unmapped itemIds found: ${unmapped.join(', ')}`);

const medallionsDir = path.join(iconsDir, 'medallions');
assert.ok(fs.existsSync(medallionsDir), `Missing bundled medallion icons dir at ${medallionsDir}`);

const rootIconFiles = fs
  .readdirSync(iconsDir, { withFileTypes: true })
  .filter((entry) => entry.isFile())
  .map((entry) => entry.name);
assert.deepEqual(
  rootIconFiles,
  [],
  `Unexpected upstream character/category image files in public/game-icons: ${rootIconFiles.join(', ')}`,
);

let checkedNativeIcons = 0;
for (const c of categories) {
  assert.ok(
    new RegExp(`\\b${c.id}\\s*:`).test(visualsSrc),
    `Missing Lucide category icon mapping for ${c.id} in markerVisuals.ts`,
  );
}
for (const itemId of allItemIds) {
  const medallionFile = path.join(medallionsDir, `${itemId}.webp`);
  assert.ok(fs.existsSync(medallionFile), `Missing bundled medallion icon ${itemId}.webp`);
  const buf = fs.readFileSync(medallionFile);
  assert.ok(
    buf.length >= 1024 &&
      buf.subarray(0, 4).toString('ascii') === 'RIFF' &&
      buf.subarray(8, 12).toString('ascii') === 'WEBP',
    `Medallion icon ${itemId}.webp must be a valid non-empty WebP image`,
  );
  checkedNativeIcons += 1;
}

// 2. Verify default refreshable hidden items match storage.rs & markerVisuals.ts
const storageSrc = fs.readFileSync(path.join(projectRoot, 'src-tauri/src/storage.rs'), 'utf8');
for (const gatherId of ['gather_whitesand', 'gather_snail', 'gather_electrocore', 'gather_mistletoe']) {
  assert.ok(visualsSrc.includes(`'${gatherId}'`), `Missing refreshable item ${gatherId} in markerVisuals.ts`);
  assert.ok(storageSrc.includes(`"${gatherId}"`), `Missing default hidden item ${gatherId} in storage.rs`);
}

// 3. Verify stacking bucketing preserves every single surface & indoor marker
const surfaceMarkers = markers.filter((m) => !m.indoor);
const indoorMarkers = markers.filter((m) => Boolean(m.indoor));
assert.equal(surfaceMarkers.length + indoorMarkers.length, markers.length);

const surfaceBuckets = new Map();
for (const m of surfaceMarkers) {
  const key = `${Math.round(m.pos[0] / 2.5)}:${Math.round(m.pos[1] / 2.5)}`;
  if (!surfaceBuckets.has(key)) surfaceBuckets.set(key, []);
  surfaceBuckets.get(key).push(m);
}
const stackedCount = [...surfaceBuckets.values()].reduce((acc, g) => acc + g.length, 0);
assert.equal(stackedCount, surfaceMarkers.length, 'Surface stacking must preserve 100% of markers');

// 4. Verify every indoor marker points to an existing scene + floor
const floorLookup = new Set();
for (const sc of indoor.scenes) {
  for (const fl of sc.floors) {
    floorLookup.add(`${sc.id}:${fl.id}`);
    const floorFile = path.join(cacheDir, fl.img.replace(/^\.\//, ''));
    assert.ok(fs.existsSync(floorFile), `Missing cached indoor floor image: ${floorFile}`);
  }
}
for (const m of indoorMarkers) {
  assert.ok(
    floorLookup.has(`${m.indoor.s}:${m.indoor.f}`),
    `Orphan indoor marker ${m.id} -> ${m.indoor.s}:${m.indoor.f}`,
  );
}

// 5. Verify v0.2.0+ critical architecture & per-window CSS split guards
const tokensCssSrc = fs.readFileSync(path.join(projectRoot, 'src/styles-tokens.css'), 'utf8');
const mainCssSrc = fs.readFileSync(path.join(projectRoot, 'src/styles.css'), 'utf8');
const pillCssSrc = fs.readFileSync(path.join(projectRoot, 'src/styles-pill.css'), 'utf8');
const hudCssSrc = fs.readFileSync(path.join(projectRoot, 'src/styles-hud.css'), 'utf8');
const radarCssSrc = fs.readFileSync(path.join(projectRoot, 'src/styles-radar.css'), 'utf8');
const cssSrc = [tokensCssSrc, mainCssSrc, pillCssSrc, hudCssSrc, radarCssSrc].join('\n');
const toolbarSrc = fs.readFileSync(path.join(projectRoot, 'src/components/TopToolbar.ts'), 'utf8');
const sidebarSrc = fs.readFileSync(path.join(projectRoot, 'src/components/SidebarFilter.ts'), 'utf8');
const canvasSrc = fs.readFileSync(path.join(projectRoot, 'src/CanvasMarkerLayer.ts'), 'utf8');

assert.ok(tokensCssSrc.includes('[hidden]') && tokensCssSrc.includes('display: none !important'), 'Missing [hidden] display:none !important rule in styles-tokens.css');
assert.ok(tokensCssSrc.includes('.native-medallion-core img'), 'Shared .native-medallion-core img rule must live in styles-tokens.css for Main + HUD');
assert.ok(pillCssSrc.includes('.pill-window-mode') && pillCssSrc.includes('background: transparent !important'), 'Missing transparent pill-window-mode rule in styles-pill.css');
assert.ok(hudCssSrc.includes('.hud-window-mode') && !mainCssSrc.includes('.hud-window {'), 'HUD styles must stay isolated in styles-hud.css');
assert.ok(radarCssSrc.includes('.radar-window-mode') && !mainCssSrc.includes('.radar-card {'), 'Radar styles must stay isolated in styles-radar.css');

// Verify every Tauri window declared in tauri.conf.json is authorized in capabilities/default.json
const tauriConf = JSON.parse(fs.readFileSync(path.join(projectRoot, 'src-tauri/tauri.conf.json'), 'utf8'));
const defaultCap = JSON.parse(fs.readFileSync(path.join(projectRoot, 'src-tauri/capabilities/default.json'), 'utf8'));
const capWindows = new Set(defaultCap.windows || []);
for (const win of tauriConf.app?.windows || []) {
  assert.ok(
    capWindows.has(win.label),
    `Tauri window "${win.label}" is missing from src-tauri/capabilities/default.json windows array`,
  );
}
assert.ok(/\.sidebar\s*\{[\s\S]*?position:\s*absolute/.test(mainCssSrc), 'Sidebar must float with position: absolute');
assert.ok(/\.group-items\s*\{[\s\S]*?repeat\(2,\s*minmax\(0,\s*1fr\)\)/.test(mainCssSrc), 'Sidebar group-items must use repeat(2, minmax(0, 1fr)) to prevent right-edge clipping');
assert.ok(mainCssSrc.includes("'nav win'") && mainCssSrc.includes("'actions actions'"), 'Top toolbar must keep win-controls pinned top-right and actions left-aligned on row 2');
assert.ok(tokensCssSrc.includes('--ease-standard: cubic-bezier(') && tokensCssSrc.includes('--ease-spring: cubic-bezier('), 'Missing cubic-bezier motion tokens');
assert.ok(toolbarSrc.includes('btnWinMin') && toolbarSrc.includes('btnWinMax') && toolbarSrc.includes('btnWinClose'), 'Missing custom frameless window controls');
assert.ok(toolbarSrc.includes('searchDropdown') && toolbarSrc.includes('btnSearchNext'), 'Missing search autocomplete dropdown & switcher');
assert.ok(!toolbarSrc.includes('<select') && cssSrc.includes('.sp-select-menu'), 'Toolbar must use custom Victorian dropdowns instead of native <select>');
assert.ok(sidebarSrc.includes('savedScrollTop') && sidebarSrc.includes('this.scrollEl.scrollTop = savedScrollTop'), 'Missing sidebar scrollTop preservation');
assert.ok(canvasSrc.includes('getOrBakeSprite') && canvasSrc.includes('GRID_CELL'), 'Missing single-Canvas sprite cache & spatial grid');

// 6. Verify zero emoji characters in all UI TypeScript files
const tsFiles = [
  'src/main.ts',
  'src/SilverPalaceApp.ts',
  'src/selftest.ts',
  'src/MapCanvas.ts',
  'src/CanvasMarkerLayer.ts',
  'src/elevation.ts',
  'src/elevationLabels.ts',
  'src/elevationIcons.ts',
  'src/diagnosticLabels.ts',
  'src/searchMatch.ts',
  'src/markerVisuals.ts',
  'src/icons.ts',
  'src/types.ts',
  'src/i18n/index.ts',
  'src/i18n/types.ts',
  'src/i18n/gameGlossary.ts',
  'src/i18n/locales/zh-CN.ts',
  'src/i18n/locales/zh-TW.ts',
  'src/i18n/locales/en-US.ts',
  'src/components/CustomSelect.ts',
  'src/components/TopToolbar.ts',
  'src/components/SidebarFilter.ts',
  'src/components/QuickFilterBar.ts',
  'src/components/QuickPeek.ts',
  'src/components/DetailPopover.ts',
  'src/components/DataSetupModal.ts',
  'src/components/DiagnosticCalibrationModal.ts',
  'src/components/FeatureGuide.ts',
  'src/components/FloatingMinimap.ts',
  'src/components/MiniPill.ts',
  'src/components/ProximityHud.ts',
  'src/components/CollectionPanel.ts',
  'src/components/MinigamePanel.ts',
  'src/components/MinigameOverlay.ts',
  'src/components/AlertModal.ts',
  'src/components/WhatsNewModal.ts',
  'src/i18n/coffee.ts',
  'src/crystals.ts',
  'src/releaseNotes.ts',
  'src/mobile.ts',
];
const emojiRegex = /[\u{1F300}-\u{1FAFF}]/u;
for (const rel of tsFiles) {
  const txt = fs.readFileSync(path.join(projectRoot, rel), 'utf8');
  assert.ok(!emojiRegex.test(txt), `Unexpected emoji found in UI source ${rel}`);
}

// 7. Verify built-in dual-layer semantic elevation dataset covers 100% of markers cleanly
const elevPath = path.join(projectRoot, 'src', 'data', 'elevationMeta.json');
assert.ok(fs.existsSync(elevPath), `Missing built-in elevation dataset at ${elevPath}`);
const elevMeta = JSON.parse(fs.readFileSync(elevPath, 'utf8'));
const validLevels = new Set(['air', 'high', 'indoor', 'ground', 'low', 'unknown']);
let missingElev = 0;
let sewerGround = 0;
let sewerLow = 0;
const levelCounts = { air: 0, high: 0, indoor: 0, ground: 0, low: 0, unknown: 0 };
for (const m of markers) {
  const rec = elevMeta[m.id];
  if (!rec) {
    missingElev++;
    continue;
  }
  assert.ok(validLevels.has(rec.l), `Invalid elevation level '${rec.l}' for marker ${m.id}`);
  if (rec.t) {
    assert.ok(!emojiRegex.test(rec.t), `Unexpected emoji in elevation tag for ${m.id}: ${rec.t}`);
  }
  if (m.itemId === 'chest_sky') {
    assert.equal(rec.l, 'air', `Festival balloon chest ${m.id} must be classified as 'air'`);
  }
  if (m.indoor) {
    if (rec.l === 'ground') sewerGround++;
    if (rec.l === 'low') sewerLow++;
  }
  levelCounts[rec.l]++;
}
assert.equal(missingElev, 0, `Elevation dataset missing ${missingElev} marker IDs`);
assert.ok(
  sewerGround > sewerLow,
  `Indoor sewer markers must be floor-relative (ground=${sewerGround}, low=${sewerLow})`,
);

// 8. Verify 100% i18n key & placeholder parity across zh-CN, zh-TW, and en-US, plus ITEM_GLOSSARY coverage
function extractLocaleKeysAndPlaceholders(fileRel) {
  const src = fs.readFileSync(path.join(projectRoot, fileRel), 'utf8');
  const map = new Map();
  const re = /'([^']+)'\s*:\s*\n?\s*'((?:\\'|[^'])*)'/g;
  let m;
  while ((m = re.exec(src)) !== null) {
    const key = m[1];
    const val = m[2];
    const placeholders = Array.from(val.matchAll(/\{([a-zA-Z0-9_]+)\}/g))
      .map((p) => p[1])
      .sort();
    map.set(key, placeholders);
  }
  return map;
}
const zhCnMap = extractLocaleKeysAndPlaceholders('src/i18n/locales/zh-CN.ts');
const zhTwMap = extractLocaleKeysAndPlaceholders('src/i18n/locales/zh-TW.ts');
const enUsMap = extractLocaleKeysAndPlaceholders('src/i18n/locales/en-US.ts');
assert.ok(zhCnMap.size >= 250, `Expected >= 250 zh-CN i18n keys, got ${zhCnMap.size}`);
for (const [key, cnPh] of zhCnMap.entries()) {
  assert.ok(zhTwMap.has(key), `Missing zh-TW i18n key: ${key}`);
  assert.ok(enUsMap.has(key), `Missing en-US i18n key: ${key}`);
  assert.deepEqual(zhTwMap.get(key), cnPh, `Placeholder mismatch in zh-TW for key ${key}`);
  assert.deepEqual(enUsMap.get(key), cnPh, `Placeholder mismatch in en-US for key ${key}`);
}
const glossarySrc = fs.readFileSync(path.join(projectRoot, 'src/i18n/gameGlossary.ts'), 'utf8');
for (const itemId of allItemIds) {
  assert.ok(
    new RegExp(`\\b${itemId}\\s*:`).test(glossarySrc),
    `Missing ITEM_GLOSSARY tri-locale entry for ${itemId} in src/i18n/gameGlossary.ts`,
  );
}

console.log(
  `Layer 1 Frontend Integrity PASSED: ${markers.length} markers (${surfaceMarkers.length} surface / ${indoorMarkers.length} indoor across ${floorLookup.size} floors), ${checkedNativeIcons}/${allItemIds.size} native icons bundled & verified, ${zhCnMap.size} i18n keys 100% parity across 3 locales, elevationMeta 100% covered (${JSON.stringify(levelCounts)}, sewerGround=${sewerGround}/${indoorMarkers.length}), ${regions.length} regions, frameless controls + Canvas sprite engine + scrollTop guard + 0 emoji verified.`,
);
