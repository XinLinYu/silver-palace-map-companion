import fs from 'node:fs';
import path from 'node:path';

const projectRoot = process.cwd();
const cacheDir = path.join(process.env.APPDATA || '', 'com.silverpalace.mapcompanion', 'pack-cache');
const dataPath = path.join(cacheDir, 'data.js');
const outDir = path.join(projectRoot, 'public', 'game-icons');

if (!fs.existsSync(dataPath)) {
  throw new Error(`Missing cached data.js at ${dataPath}`);
}

const src = fs.readFileSync(dataPath, 'utf8');
function extractJsJson(text, pat) {
  const i = text.indexOf(pat);
  if (i < 0) throw new Error(`Pattern not found: ${pat}`);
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

const categories = extractJsJson(src, 'const categories');
const relPaths = new Map(); // basename -> relPath
const itemMapping = {};
const catMapping = {};

function registerPath(rel) {
  if (!rel || typeof rel !== 'string' || !rel.startsWith('./')) return null;
  const clean = rel.replace(/^\.\//, '');
  const base = path.posix.basename(clean);
  if (relPaths.has(base) && relPaths.get(base) !== clean) {
    throw new Error(`Filename collision for ${base}: ${relPaths.get(base)} vs ${clean}`);
  }
  relPaths.set(base, clean);
  return base;
}

for (const cat of categories) {
  const cb = registerPath(cat.icon);
  if (cb) catMapping[cat.id] = cb;
  for (const it of cat.items || []) {
    const ib = registerPath(it.icon);
    if (ib) itemMapping[it.id] = ib;
  }
}

fs.mkdirSync(outDir, { recursive: true });

const BASES = [
  'https://gucia-library.pages.dev/',
  'https://raw.githubusercontent.com/Mercynuonuo/gucia-library-map/main/',
];

async function fetchIcon(rel) {
  let lastErr = '';
  for (const baseUrl of BASES) {
    const url = `${baseUrl}${encodeURI(rel)}`;
    try {
      const resp = await fetch(url, { signal: AbortSignal.timeout(12000) });
      if (resp.ok) {
        return Buffer.from(await resp.arrayBuffer());
      }
      lastErr = `${url} -> HTTP ${resp.status}`;
    } catch (err) {
      lastErr = `${url} -> ${String(err)}`;
    }
  }
  throw new Error(`Failed to fetch ${rel}: ${lastErr}`);
}

function ensureSvgExplicitSize(svgText) {
  return svgText.replace(/<svg\b([^>]*)>/i, (full, attrs) => {
    const hasW = /(?:^|\s)width\s*=/i.test(attrs);
    const hasH = /(?:^|\s)height\s*=/i.test(attrs);
    if (hasW && hasH) return full;
    const vbMatch = attrs.match(/viewBox\s*=\s*["']\s*[\d.-]+\s+[\d.-]+\s+([\d.]+)\s+([\d.]+)\s*["']/i);
    const w = vbMatch ? vbMatch[1] : '64';
    const h = vbMatch ? vbMatch[2] : '64';
    const extra = `${hasW ? '' : ` width="${w}"`}${hasH ? '' : ` height="${h}"`}`;
    return `<svg${attrs}${extra}>`;
  });
}

let totalBytes = 0;
let count = 0;
const entries = Array.from(relPaths.entries());

for (let i = 0; i < entries.length; i += 6) {
  const batch = entries.slice(i, i + 6);
  await Promise.all(
    batch.map(async ([base, rel]) => {
      let buf = await fetchIcon(rel);
      if (base.toLowerCase().endsWith('.svg')) {
        const fixed = ensureSvgExplicitSize(buf.toString('utf8'));
        buf = Buffer.from(fixed, 'utf8');
      }
      fs.writeFileSync(path.join(outDir, base), buf);
      totalBytes += buf.length;
      count += 1;
    }),
  );
}

console.log(`Fetched ${count} native game icons (${(totalBytes / 1024).toFixed(1)} KB) into ${outDir}`);
console.log('Category icons:', JSON.stringify(catMapping));
console.log('Item icons count:', Object.keys(itemMapping).length);
console.log('Item icons:', JSON.stringify(itemMapping));
