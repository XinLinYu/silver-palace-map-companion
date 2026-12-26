import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';

const projectRoot = process.cwd();
const cacheDir = path.join(process.env.APPDATA || '', 'com.silverpalace.mapcompanion', 'pack-cache');
const dataPath = path.join(cacheDir, 'data.js');
const indoorPath = path.join(cacheDir, 'indoor-data.js');
const elevPath = path.join(projectRoot, 'src', 'data', 'elevationMeta.json');
const medallionsDir = path.join(projectRoot, 'public', 'game-icons', 'medallions');

function extractJsJson(text, pat) {
  const i = text.indexOf(pat);
  assert.ok(i >= 0, `Pattern not found: ${pat}`);
  const eq = text.indexOf('=', i + pat.length);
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

function clusterByRadius(entries, getLat, getLng, radiusPx = 3.5) {
  const cellSize = Math.max(radiusPx, 1);
  const grid = new Map();
  const clusters = [];
  for (const item of entries) {
    const lat = getLat(item);
    const lng = getLng(item);
    const cx = Math.floor(lng / cellSize);
    const cy = Math.floor(lat / cellSize);
    let best = null;
    let bestD = Infinity;
    for (let dy = -1; dy <= 1; dy++) {
      for (let dx = -1; dx <= 1; dx++) {
        const cell = grid.get(`${cy + dy}:${cx + dx}`);
        if (!cell) continue;
        for (const cl of cell) {
          const dist = Math.hypot(lat - cl.seedLat, lng - cl.seedLng);
          if (dist <= radiusPx && dist < bestD) {
            bestD = dist;
            best = cl;
          }
        }
      }
    }
    if (best) {
      best.items.push(item);
    } else {
      const cl = { seedLat: lat, seedLng: lng, items: [item] };
      clusters.push(cl);
      const ck = `${cy}:${cx}`;
      if (!grid.has(ck)) grid.set(ck, []);
      grid.get(ck).push(cl);
    }
  }
  return clusters;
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

const dataSrc = fs.readFileSync(dataPath, 'utf8');
const indSrc = fs.readFileSync(indoorPath, 'utf8');
const categories = extractJsJson(dataSrc, 'const categories');
const markers = extractMarkersData(dataSrc);
const regions = extractJsJson(dataSrc, 'const DEFAULT_REGIONS');
const indoor = JSON.parse(indSrc.slice(indSrc.indexOf('{'), indSrc.lastIndexOf('}') + 1));
const elevMeta = JSON.parse(fs.readFileSync(elevPath, 'utf8'));

const surfaceMarkers = markers.filter((m) => !m.indoor);
const indoorMarkers = markers.filter((m) => Boolean(m.indoor));

console.log(`Auditing ALL ${markers.length} markers (${surfaceMarkers.length} surface + ${indoorMarkers.length} indoor)...`);

// 1. Global identity & schema checks across all markers
assert.ok(markers.length >= 1500, `Expected >= 1,500 total markers, got ${markers.length}`);
assert.ok(surfaceMarkers.length >= 1400, `Expected >= 1,400 surface markers, got ${surfaceMarkers.length}`);
assert.ok(indoorMarkers.length >= 120, `Expected >= 120 indoor sewer markers, got ${indoorMarkers.length}`);

const seenIds = new Set();
const validItemIds = new Set();
for (const c of categories) {
  for (const it of c.items) {
    validItemIds.add(it.id);
  }
}
for (const m of markers) {
  validItemIds.add(m.itemId);
}
for (const itemId of validItemIds) {
  const medFile = path.join(medallionsDir, `${itemId}.webp`);
  assert.ok(fs.existsSync(medFile), `Missing medallion icon ${medFile}`);
}
assert.ok(validItemIds.size >= 39, `Expected >= 39 item types, got ${validItemIds.size}`);

for (const m of markers) {
  assert.ok(typeof m.id === 'string' && m.id.length >= 4, `Invalid marker ID: ${m.id}`);
  assert.ok(!seenIds.has(m.id), `Duplicate marker ID: ${m.id}`);
  seenIds.add(m.id);
  assert.ok(validItemIds.has(m.itemId), `Unknown itemId ${m.itemId} on ${m.id}`);
  assert.ok(typeof m.name === 'string' && m.name.trim().length > 0, `Empty name on ${m.id}`);
}

// 2. Exhaustive Surface Position, Range & Sewer Entry checks (1,507 surface markers + 129 ranges + 12 entries)
let rangeCount = 0;
for (const m of surfaceMarkers) {
  assert.ok(Array.isArray(m.pos) && m.pos.length === 2, `Missing pos on ${m.id}`);
  const [lat, lng] = m.pos;
  assert.ok(Number.isFinite(lat) && Number.isFinite(lng), `Non-finite pos on ${m.id}`);
  assert.ok(lat > 0 && lat < 4096, `Surface lat out of 4096 bounds on ${m.id}: ${lat}`);
  assert.ok(lng > 0 && lng < 6144, `Surface lng out of 6144 bounds on ${m.id}: ${lng}`);

  if (m.range) {
    rangeCount++;
    assert.equal(m.range.length, 2, `Invalid range length on ${m.id}`);
    for (const corner of m.range) {
      assert.equal(corner.length, 2, `Invalid range corner on ${m.id}`);
      assert.ok(corner[0] >= 0 && corner[0] <= 4096, `Range lat OOB on ${m.id}`);
      assert.ok(corner[1] >= 0 && corner[1] <= 6144, `Range lng OOB on ${m.id}`);
    }
  }
}
assert.ok(rangeCount >= 120, `Expected >= 120 rumor ranges, got ${rangeCount}`);

const floorMap = new Map();
let totalEntries = 0;
for (const sc of indoor.scenes) {
  assert.ok(sc.floors.length > 0, `Scene ${sc.id} has no floors`);
  for (const fl of sc.floors) {
    assert.ok(fl.w > 0 && fl.h > 0, `Invalid dims on floor ${fl.id}`);
    assert.ok(Array.isArray(fl.box) && fl.box.length === 4, `Missing floor.box on ${fl.id}`);
    assert.ok(fl.box[2] > 0 && fl.box[3] > 0, `Invalid floor.box size on ${fl.id}`);
    floorMap.set(`${sc.id}:${fl.id}`, fl);
  }
  for (const ent of sc.entries) {
    totalEntries++;
    assert.ok(ent.pos[0] > 0 && ent.pos[0] < 4096, `Sewer entry ${ent.id} lat OOB`);
    assert.ok(ent.pos[1] > 0 && ent.pos[1] < 6144, `Sewer entry ${ent.id} lng OOB`);
    if (ent.img) {
      assert.ok(
        ent.img.startsWith('./assets/screenshots/') && ent.img.endsWith('.webp'),
        `Invalid sewer entry screenshot path on ${ent.id}: ${ent.img}`,
      );
    }
  }
}
assert.equal(floorMap.size, 7, 'Expected 7 underground sewer floors');
assert.equal(totalEntries, 12, 'Expected 12 surface sewer entries');

// 3. Exhaustive Underground Position & floor.box Containment Checks (all 122 indoor markers)
for (const m of indoorMarkers) {
  const fl = floorMap.get(`${m.indoor.s}:${m.indoor.f}`);
  assert.ok(fl, `Missing floor ${m.indoor.s}:${m.indoor.f} for ${m.id}`);
  const { x, y } = m.indoor;
  assert.ok(Number.isFinite(x) && Number.isFinite(y), `Non-finite indoor coords on ${m.id}`);
  assert.ok(x >= 0 && x <= fl.w && y >= 0 && y <= fl.h, `Indoor ${m.id} OOB (${x},${y}) in ${fl.w}x${fl.h}`);
  const [bx, by, bw, bh] = fl.box;
  assert.ok(
    x >= bx - 8 && x <= bx + bw + 8 && y >= by - 8 && y <= by + bh + 8,
    `Indoor ${m.id} (${x},${y}) outside floor.box [${bx},${by},${bw},${bh}] on ${fl.id}`,
  );
}

// 4. Spatial 3.5px Co-Located Clustering Audit (verifying 0 split pairs & 100% marker preservation)
const surfaceClusters = clusterByRadius(surfaceMarkers, (m) => m.pos[0], (m) => m.pos[1], 3.5);
const clusteredSurfaceCount = surfaceClusters.reduce((acc, c) => acc + c.items.length, 0);
assert.equal(clusteredSurfaceCount, surfaceMarkers.length, 'Surface clustering dropped/duplicated markers');

const idToCluster = new Map();
for (const cl of surfaceClusters) {
  for (const m of cl.items) idToCluster.set(m.id, cl);
}

// Previously split across 2.5px rounding grid boundaries — MUST all merge now!
const mustMergePairs = [
  ['FC1005', 'PR1001'],
  ['LP1009', 'TP1002'],
  ['SK0503', 'HR0501'],
  ['FC0906', 'PR0901'],
  ['LP0707', 'RM0701'],
  ['QE0218', 'QE0217'],
  ['QE0413', 'QE0412'],
];
for (const [a, b] of mustMergePairs) {
  assert.equal(
    idToCluster.get(a),
    idToCluster.get(b),
    `Co-located pair ${a} + ${b} failed to merge into one 3.5px cluster!`,
  );
}

// Indoor per-floor clustering preservation
let clusteredIndoorCount = 0;
for (const [key, fl] of floorMap.entries()) {
  const flMarkers = indoorMarkers.filter((m) => `${m.indoor.s}:${m.indoor.f}` === key);
  const flClusters = clusterByRadius(
    flMarkers,
    (m) => fl.h - m.indoor.y,
    (m) => m.indoor.x,
    3.5,
  );
  clusteredIndoorCount += flClusters.reduce((acc, c) => acc + c.items.length, 0);
}
assert.equal(clusteredIndoorCount, indoorMarkers.length, 'Indoor clustering dropped/duplicated markers');

// 5. Exhaustive Elevation Metadata Audit Across ALL Markers
const elevKeys = Object.keys(elevMeta);
assert.ok(elevKeys.length >= markers.length, `Expected >= ${markers.length} elevationMeta keys, got ${elevKeys.length}`);

const validLevels = new Set(['air', 'high', 'indoor', 'ground', 'low', 'unknown']);
const emojiRegex = /[\u{1F300}-\u{1FAFF}]/u;
const upKw = /(二楼|三楼|顶楼|阁楼|屋顶|房顶|楼顶|塔顶|钟楼顶|吊灯|树上|树枝|木桶上|高处|高台|上层|露台|阳台|房梁|书架顶|柜顶|爬上去|跳上去|滑翔|飞天)/;
const inKw = /(屋内|室内|进屋|房间内|店里|店内|酒馆内|教堂内|医院内|旅馆内|客厅|卧室|厨房|书房)/;
const lowKw = /(下水道|地下室|地窖|桥下|桥底|水下|井底|坑底|楼梯下)/;

let skyAirCount = 0;
let mailboxGroundCount = 0;
let phonoIndoorCount = 0;
let sewerGroundCount = 0;
const levelDist = { air: 0, high: 0, indoor: 0, ground: 0, low: 0, unknown: 0 };

for (const m of markers) {
  const e = elevMeta[m.id];
  assert.ok(e, `Missing elevationMeta entry for ${m.id}`);
  assert.ok(validLevels.has(e.l), `Invalid level ${e.l} on ${m.id}`);
  assert.ok(typeof e.t === 'string' && e.t.length >= 1 && e.t.length <= 10, `Invalid tag '${e.t}' on ${m.id}`);
  assert.ok(!emojiRegex.test(e.t), `Emoji found in elevation tag on ${m.id}: ${e.t}`);
  levelDist[e.l]++;

  if (m.itemId === 'chest_sky') {
    assert.equal(e.l, 'air', `Balloon chest ${m.id} must be air`);
    skyAirCount++;
  }
  if (m.itemId === 'MailBox') {
    assert.equal(e.l, 'ground', `MailBox ${m.id} must be ground`);
    mailboxGroundCount++;
  }
  if (m.itemId === 'gather_phonograph') {
    assert.equal(e.l, 'indoor', `Phonograph ${m.id} must be indoor`);
    phonoIndoorCount++;
  }

  if (m.indoor) {
    if (e.l === 'ground') {
      sewerGroundCount++;
      assert.ok(!e.t.includes('地下'), `Sewer ground marker ${m.id} should not use surface '地下' tag: ${e.t}`);
    }
  } else if (e.l === 'ground') {
    const txt = `${m.title || ''} ${m.note || ''} ${m.rewardNote || ''}`;
    assert.ok(
      !upKw.test(txt) && !inKw.test(txt) && !lowKw.test(txt),
      `Surface ground marker ${m.id} contradicts vertical note text: ${txt}`,
    );
  }
}

assert.equal(elevMeta.BC1220.l, 'high', 'Visually audited BC1220 must be high');
assert.equal(elevMeta.BC1220.t, '高处木架', 'Visually audited BC1220 tag must be 高处木架');
for (const [id, level] of Object.entries({
  PG0403: 'high', EG1102: 'ground', SC0801: 'high', BK0701: 'ground',
  ST0802: 'high', EF0401: 'indoor', RM0108: 'low',
})) {
  assert.equal(elevMeta[id]?.l, level, `Verified height changed for ${id}`);
}
assert.equal(skyAirCount, 30, 'Expected 30 sky balloon chests == air');
assert.equal(mailboxGroundCount, 64, 'Expected 64 mailboxes == ground');
assert.equal(phonoIndoorCount, 16, 'Expected 16 phonographs == indoor');
assert.ok(sewerGroundCount >= 100, `Expected >= 100 floor-relative sewer ground markers, got ${sewerGroundCount}`);

// 6. Verify rewardNote & objective coverage
const rewardNoteMarkers = markers.filter((m) => m.rewardNote && m.rewardNote.trim());
const objectiveMarkers = markers.filter((m) => m.objective && m.objective.trim());
assert.ok(rewardNoteMarkers.length >= 20, `Expected >= 20 rewardNote markers, got ${rewardNoteMarkers.length}`);
assert.ok(objectiveMarkers.length >= 10, `Expected >= 10 objective markers, got ${objectiveMarkers.length}`);

const audit = JSON.parse(fs.readFileSync(path.join(projectRoot, 'src-tauri/src/crystal-audit.json'), 'utf8'));
const markersById = new Map(markers.map(m => [m.id, m]));
for (const [type, rule] of Object.entries(audit.types)) {
  assert.ok(validItemIds.has(type), `Unknown reward type ${type}`);
  assert.ok(Number.isSafeInteger(rule.value) && rule.value >= 0, `Invalid crystal amount for ${type}`);
  assert.ok(audit.sources[rule.source], `Missing reward source for ${type}`);
}
for (const [id, rule] of Object.entries(audit.points)) {
  assert.equal(markersById.get(id)?.itemId, rule.itemId, `Check reward mapping after pack update for ${id}`);
  assert.ok(rule.source?.trim(), `Missing reward evidence for ${id}`);
  assert.ok(['verified', 'disputed'].includes(rule.status), `Unexpected override status for ${id}`);
  if (rule.status === 'verified') {
    assert.ok(Number.isSafeInteger(rule.value) && rule.value >= 0, `Invalid measured value for ${id}`);
    assert.ok(rule.gameVersion && rule.checked, `Missing observation version or date for ${id}`);
  }
}

// 7. Zero-emoji audit across all frontend source files & styles
const scanDirs = [path.join(projectRoot, 'src')];
let scannedFiles = 0;
function walk(dir) {
  for (const ent of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, ent.name);
    if (ent.isDirectory()) walk(full);
    else if (/\.(ts|css|json)$/.test(ent.name)) {
      scannedFiles++;
      const txt = fs.readFileSync(full, 'utf8');
      assert.ok(!emojiRegex.test(txt), `Emoji found in ${full}`);
    }
  }
}
for (const d of scanDirs) walk(d);

console.log(
  `ALL ${markers.length} MARKERS AUDIT PASSED: ${surfaceMarkers.length} surface + ${indoorMarkers.length} indoor (7 floors, 12 entries, ${rangeCount} ranges), ` +
    `${validItemIds.size} item types, ` +
    `3.5px clusters=${surfaceClusters.length} (7/7 boundary pairs merged), ` +
    `elevations=${JSON.stringify(levelDist)}, BC1220=${elevMeta.BC1220.l}:${elevMeta.BC1220.t}, ` +
    `rewardNote=${rewardNoteMarkers.length}, objective=${objectiveMarkers.length}, ` +
    `0 emoji across ${scannedFiles} src files.`,
);
