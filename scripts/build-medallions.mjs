import fs from 'node:fs';
import http from 'node:http';
import os from 'node:os';
import path from 'node:path';
import { spawn } from 'node:child_process';
import { BESPOKE_SVG_ARTWORKS } from './medallion-artworks.mjs';

const projectRoot = path.resolve(import.meta.dirname, '..');
const sourcesDir = path.join(projectRoot, 'scripts', 'medallion-sources');
const outDir = path.join(projectRoot, 'public', 'game-icons', 'medallions');
const contactSheetOut = path.join(
  process.env.MEDALLION_OUT_DIR || path.join(os.tmpdir(), 'silver-palace-medallions'),
  'medallion_contact_sheet.png',
);

const ITEMS = [
  // Chests (6)
  { id: 'chest_white', label: '基础宝箱', ring: '#cfc5b0', zoom: 1.18, dy: 0, filter: 'brightness(1.18) contrast(1.08) saturate(1.1)' },
  { id: 'Chest_Medium', label: '精工宝箱', ring: '#85c7e3', zoom: 1.12, dy: 0, filter: 'brightness(1.14) contrast(1.08) saturate(1.12)' },
  { id: 'chest_gold', label: '珍藏宝箱', ring: '#e8ca82', zoom: 1.32, dy: 0.02, filter: 'brightness(1.08) contrast(1.06) saturate(1.08)' },
  { id: 'chest_safe', label: '保险箱', ring: '#eb9c52', zoom: 1.16, dy: 0, filter: 'brightness(1.22) contrast(1.1) saturate(1.14)' },
  { id: 'MailBox', label: '邮筒', ring: '#d8b46d', zoom: 1.0, dy: 0 },
  { id: 'chest_sky', label: '节庆宝箱', ring: '#d998b8', zoom: 1.06, dy: -0.02, filter: 'brightness(1.08) contrast(1.06)' },

  // Explore — Combat & Crisis (6)
  { id: 'explore_boss', label: '对决强敌', ring: '#d97268', zoom: 1.16, dy: 0.01, filter: 'brightness(1.16) contrast(1.1) saturate(1.12)' },
  { id: 'explore_danger', label: '清理危险区域', ring: '#d98462', zoom: 1.10, dy: 0, filter: 'brightness(1.14) contrast(1.08) saturate(1.1)' },
  { id: 'explore_rescue', label: '人质解救', ring: '#db996b', zoom: 1.04, dy: 0.01, filter: 'brightness(1.08) contrast(1.06)' },
  { id: 'explore_nightmare', label: '集群噩梦', ring: '#cf6e68', zoom: 1.0, dy: 0 },
  { id: 'explore_crisis', label: '危机平定', ring: '#d46a7a', zoom: 1.08, dy: 0, filter: 'brightness(1.10) contrast(1.06)' },
  { id: 'explore_erosion', label: '侵蚀之潮', ring: '#cc6262', zoom: 1.0, dy: 0 },

  // Explore — Puzzles, Mechanisms & Detective Clues (13)
  { id: 'explore_pin', label: '思维图钉', ring: '#a79ae0', zoom: 1.06, dy: 0, filter: 'brightness(1.08) contrast(1.06)' },
  { id: 'explore_suspect', label: '调查可疑区域', ring: '#9a8cd8', zoom: 1.0, dy: 0 },
  { id: 'explore_LostPackage', label: '迷失包裹', ring: '#a595de', zoom: 1.0, dy: 0 },
  { id: 'explore_rumor', label: '坊间流言', ring: '#94a8d6', zoom: 1.0, dy: 0 },
  { id: 'explore_wallgame', label: '墙壁上的游戏', ring: '#75b8cf', zoom: 1.0, dy: 0 },
  { id: 'explore_calibrate', label: '校准故障灯具', ring: '#72c2b6', zoom: 1.0, dy: 0 },
  { id: 'explore_grid', label: '关闭故障电网', ring: '#72b4d9', zoom: 1.0, dy: 0 },
  { id: 'explore_doorlock', label: '打开误锁电门', ring: '#74c29d', zoom: 1.0, dy: 0 },
  { id: 'explore_restart', label: '重启极锥', ring: '#78bdd4', zoom: 1.0, dy: 0 },
  { id: 'explore_scene', label: '重现街景', ring: '#7ec7be', zoom: 1.0, dy: 0 },
  { id: 'explore_repair', label: '古迹修复', ring: '#78c4a0', zoom: 1.0, dy: 0 },
  { id: 'explore_cat', label: '猫咪出逃', ring: '#82cca6', zoom: 1.0, dy: 0 },
  { id: 'explore_cell', label: '捕捉失控电胞', ring: '#78c6d4', zoom: 1.0, dy: 0 },

  // Literature & Art Collectibles (7)
  { id: 'gather_paper', label: '纸页收藏品', ring: '#c292d9', zoom: 1.0, dy: 0 },
  { id: 'gather_painting', label: '画作', ring: '#cc9ae0', zoom: 1.0, dy: 0 },
  { id: 'gather_phonograph', label: '磁声素', ring: '#b885d1', zoom: 1.0, dy: 0 },
  { id: 'gather_notice', label: '张贴物·公告', ring: '#d1a8e0', zoom: 1.0, dy: 0 },
  { id: 'collect_special', label: '特殊收藏品', ring: '#e0a6e8', zoom: 1.0, dy: 0 },
  { id: 'catalog_book', label: '典籍馆藏', ring: '#c798e3', zoom: 1.0, dy: 0 },
  { id: 'catalog_story', label: '街谈巷议', ring: '#ba96de', zoom: 1.0, dy: 0 },

  // Citizen Errands (3)
  { id: 'errand_talk', label: '差事·对话', ring: '#c9a86c', zoom: 1.0, dy: 0 },
  { id: 'errand_arrival', label: '差事·到达', ring: '#c9a86c', zoom: 1.0, dy: 0 },
  { id: 'errand_follow', label: '差事·后续', ring: '#c9a86c', zoom: 1.0, dy: 0 },

  // Anecdotes (3)
  { id: 'anecdote_talk', label: '轶闻·对话', ring: '#b3c4d9', zoom: 1.0, dy: 0 },
  { id: 'anecdote_arrival', label: '轶闻·到达', ring: '#b3c4d9', zoom: 1.0, dy: 0 },
  { id: 'anecdote_guide', label: '轶闻·引导', ring: '#b3c4d9', zoom: 1.0, dy: 0 },

  // Refreshable Gathering Materials (4)
  { id: 'gather_whitesand', label: '可回收白砂', ring: '#96bd79', zoom: 1.0, dy: 0 },
  { id: 'gather_snail', label: '小罐螺', ring: '#8bb872', zoom: 1.0, dy: 0 },
  { id: 'gather_electrocore', label: '短效电激核心', ring: '#7db585', zoom: 1.0, dy: 0 },
  { id: 'gather_mistletoe', label: '金枝槲寄生', ring: '#7ab57e', zoom: 1.0, dy: 0 },
];

function findRasterSource(id) {
  for (const ext of ['.jpg', '.jpeg', '.png', '.webp']) {
    const p = path.join(sourcesDir, `${id}${ext}`);
    if (fs.existsSync(p)) return p;
  }
  return null;
}

function findBrowserBin() {
  const candidates = [
    'C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe',
    'C:\\Program Files\\Microsoft\\Edge\\Application\\msedge.exe',
    'C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe',
  ];
  for (const c of candidates) {
    if (fs.existsSync(c)) return c;
  }
  throw new Error('No Chromium/Edge executable found for Skia icon rasterization');
}

fs.mkdirSync(outDir, { recursive: true });
fs.mkdirSync(path.dirname(contactSheetOut), { recursive: true });

const manifest = ITEMS.map((it) => {
  const raster = findRasterSource(it.id);
  if (raster) {
    const ext = path.extname(raster).toLowerCase();
    const mime = ext === '.png' ? 'image/png' : ext === '.webp' ? 'image/webp' : 'image/jpeg';
    const b64 = fs.readFileSync(raster).toString('base64');
    return { ...it, sourceKind: 'banana', dataUrl: `data:${mime};base64,${b64}` };
  }
  const svg = BESPOKE_SVG_ARTWORKS[it.id];
  if (!svg) throw new Error(`Missing artwork source for itemId: ${it.id}`);
  const b64 = Buffer.from(svg, 'utf8').toString('base64');
  return { ...it, sourceKind: 'enamel-svg', dataUrl: `data:image/svg+xml;base64,${b64}` };
});

const htmlPage = `<!doctype html>
<html>
<head><meta charset="utf-8"><title>Medallion Baker</title></head>
<body style="margin:0;background:#0b0e14;color:#eee;font-family:Segoe UI,Microsoft YaHei,sans-serif">
<script>
const ITEMS = ${JSON.stringify(manifest)};

function loadImg(src) {
  return new Promise((resolve, reject) => {
    const img = new Image();
    img.onload = () => resolve(img);
    img.onerror = (e) => reject(new Error('Load failed: ' + src.slice(0, 60)));
    img.src = src;
  });
}

function hexToRgb(hex) {
  const h = hex.replace('#', '');
  return [parseInt(h.slice(0,2),16), parseInt(h.slice(2,4),16), parseInt(h.slice(4,6),16)];
}
function mixHex(hex, targetRgb, t) {
  const [r,g,b] = hexToRgb(hex);
  const mr = Math.round(r + (targetRgb[0] - r) * t);
  const mg = Math.round(g + (targetRgb[1] - g) * t);
  const mb = Math.round(b + (targetRgb[2] - b) * t);
  return 'rgb(' + mr + ',' + mg + ',' + mb + ')';
}

function drawLuxuryMedallion(ctx, img, cx, cy, size, ringHex) {
  const r = size / 2 - 1.5;
  ctx.save();
  // Grounding shadow
  ctx.save();
  ctx.shadowColor = 'rgba(2, 5, 11, 0.86)';
  ctx.shadowBlur = Math.max(4, size * 0.14);
  ctx.shadowOffsetY = Math.max(1.5, size * 0.045);
  ctx.beginPath();
  ctx.arc(cx, cy, r, 0, Math.PI * 2);
  ctx.fillStyle = '#0c111c';
  ctx.fill();
  ctx.restore();

  // Outer dark metallic separation collar
  ctx.beginPath();
  ctx.arc(cx, cy, r + 0.8, 0, Math.PI * 2);
  ctx.strokeStyle = 'rgba(5, 8, 15, 0.94)';
  ctx.lineWidth = Math.max(1.4, size * 0.045);
  ctx.stroke();

  // Clipped interior artwork
  const rimWidth = Math.max(1.6, Math.min(3.0, size * 0.048));
  const innerR = Math.max(4, r - rimWidth * 0.72);
  ctx.save();
  ctx.beginPath();
  ctx.arc(cx, cy, innerR, 0, Math.PI * 2);
  ctx.clip();
  ctx.drawImage(img, cx - innerR, cy - innerR, innerR * 2, innerR * 2);

  // Recessed dark inner groove shadow so artwork seats physically inside the bezel
  const groove = ctx.createRadialGradient(cx, cy, innerR * 0.74, cx, cy, innerR);
  groove.addColorStop(0, 'rgba(0,0,0,0)');
  groove.addColorStop(0.76, 'rgba(5, 9, 18, 0.14)');
  groove.addColorStop(1, 'rgba(3, 6, 12, 0.72)');
  ctx.fillStyle = groove;
  ctx.fillRect(cx - innerR, cy - innerR, innerR * 2, innerR * 2);

  // Subtle convex glass-cabochon top-left specular arc
  const sheen = ctx.createLinearGradient(cx - innerR * 0.7, cy - innerR * 0.9, cx + innerR * 0.2, cy + innerR * 0.15);
  sheen.addColorStop(0, 'rgba(255, 250, 236, 0.2)');
  sheen.addColorStop(0.45, 'rgba(255, 250, 236, 0.04)');
  sheen.addColorStop(1, 'rgba(255, 250, 236, 0)');
  ctx.beginPath();
  ctx.ellipse(cx - innerR * 0.12, cy - innerR * 0.42, innerR * 0.72, innerR * 0.42, -0.25, 0, Math.PI * 2);
  ctx.fillStyle = sheen;
  ctx.fill();
  ctx.restore();

  // Multi-stop Victorian metallic beveled rim
  const rimGrad = ctx.createLinearGradient(cx - r, cy - r, cx + r, cy + r);
  rimGrad.addColorStop(0, mixHex(ringHex, [255, 248, 228], 0.56));
  rimGrad.addColorStop(0.38, ringHex);
  rimGrad.addColorStop(0.78, mixHex(ringHex, [24, 28, 38], 0.44));
  rimGrad.addColorStop(1, mixHex(ringHex, [255, 240, 200], 0.24));
  ctx.beginPath();
  ctx.arc(cx, cy, r - 0.6, 0, Math.PI * 2);
  ctx.lineWidth = rimWidth;
  ctx.strokeStyle = rimGrad;
  ctx.stroke();

  // Delicate inner champagne highlight hairline
  ctx.beginPath();
  ctx.arc(cx, cy, innerR - 0.3, 0, Math.PI * 2);
  ctx.lineWidth = 0.75;
  ctx.strokeStyle = 'rgba(255, 246, 220, 0.28)';
  ctx.stroke();
  ctx.restore();
}

async function run() {
  const OUT_SIZE = 192;
  const results = {};
  const bakedImgs = [];

  for (const item of ITEMS) {
    const srcImg = await loadImg(item.dataUrl);
    // Step 1: render on 384px supersampled intermediate canvas
    const work = document.createElement('canvas');
    work.width = 384;
    work.height = 384;
    const wctx = work.getContext('2d');
    wctx.imageSmoothingEnabled = true;
    wctx.imageSmoothingQuality = 'high';
    wctx.fillStyle = '#0d1320';
    wctx.fillRect(0, 0, 384, 384);

    const z = item.zoom || 1.0;
    const sw = srcImg.naturalWidth || 512;
    const sh = srcImg.naturalHeight || 512;
    const cropW = sw / z;
    const cropH = sh / z;
    const sx = (sw - cropW) / 2;
    const sy = Math.max(0, Math.min(sh - cropH, (sh - cropH) / 2 + sh * (item.dy || 0)));
    wctx.save();
    if (item.filter) {
      wctx.filter = item.filter;
    }
    wctx.drawImage(srcImg, sx, sy, cropW, cropH, 0, 0, 384, 384);
    wctx.restore();

    // Subtle unified outer obsidian-enamel radial edge blending so all 39 icons melt into the circular rim seamlessly
    const edgeVig = wctx.createRadialGradient(192, 192, 134, 192, 192, 192);
    edgeVig.addColorStop(0, 'rgba(13, 19, 32, 0)');
    edgeVig.addColorStop(0.68, 'rgba(13, 19, 32, 0.14)');
    edgeVig.addColorStop(1, 'rgba(13, 19, 32, 0.88)');
    wctx.fillStyle = edgeVig;
    wctx.fillRect(0, 0, 384, 384);

    // Step 2: crisp downsample to 192x192 WebP
    const out = document.createElement('canvas');
    out.width = OUT_SIZE;
    out.height = OUT_SIZE;
    const octx = out.getContext('2d');
    octx.imageSmoothingEnabled = true;
    octx.imageSmoothingQuality = 'high';
    octx.drawImage(work, 0, 0, OUT_SIZE, OUT_SIZE);

    const webpUrl = out.toDataURL('image/webp', 0.93);
    results[item.id] = webpUrl.split(',')[1];
    bakedImgs.push({ item, canvas: out });
  }

  // Build high-res QA contact sheet showing all 39 medallions inside the luxury circular bezel at 78px + 34px
  const cols = 8;
  const rows = Math.ceil(bakedImgs.length / cols);
  const cellW = 166;
  const cellH = 148;
  const padX = 24;
  const padY = 58;
  const sheet = document.createElement('canvas');
  sheet.width = padX * 2 + cols * cellW;
  sheet.height = padY + rows * cellH + 24;
  const sctx = sheet.getContext('2d');
  sctx.fillStyle = '#0d121d';
  sctx.fillRect(0, 0, sheet.width, sheet.height);

  sctx.fillStyle = '#e3c891';
  sctx.font = '700 22px "Segoe UI", "Microsoft YaHei", sans-serif';
  sctx.fillText('Silver Palace · ' + ITEMS.length + ' 款维多利亚圆徽收集物图标全览（左: 76px 细节 / 右: 34px 实机尺寸）', padX, 34);

  bakedImgs.forEach(({ item, canvas }, idx) => {
    const col = idx % cols;
    const row = Math.floor(idx / cols);
    const x0 = padX + col * cellW;
    const y0 = padY + row * cellH;

    sctx.fillStyle = '#141b2b';
    sctx.strokeStyle = item.sourceKind === 'banana' ? 'rgba(227, 200, 145, 0.45)' : 'rgba(130, 206, 196, 0.25)';
    sctx.lineWidth = 1;
    sctx.beginPath();
    sctx.roundRect(x0 + 4, y0 + 4, cellW - 8, cellH - 8, 10);
    sctx.fill();
    sctx.stroke();

    // Large 74px medallion preview
    drawLuxuryMedallion(sctx, canvas, x0 + 52, y0 + 56, 74, item.ring);
    // Actual UI 34px medallion preview
    drawLuxuryMedallion(sctx, canvas, x0 + 124, y0 + 62, 34, item.ring);

    // Label + source badge
    sctx.fillStyle = '#ece6d8';
    sctx.font = '600 13px "Segoe UI", "Microsoft YaHei", sans-serif';
    sctx.textAlign = 'center';
    sctx.fillText(item.label, x0 + cellW / 2, y0 + 114);
    sctx.fillStyle = item.sourceKind === 'banana' ? '#e3c891' : '#82cec4';
    sctx.font = '500 10.5px Consolas, monospace';
    sctx.fillText(item.id + (item.sourceKind === 'banana' ? ' ★' : ''), x0 + cellW / 2, y0 + 131);
    sctx.textAlign = 'left';
  });

  const sheetPng = sheet.toDataURL('image/png').split(',')[1];
  await fetch('/done', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ results, sheetPng }),
  });
}

run().catch(async (err) => {
  await fetch('/error', {
    method: 'POST',
    headers: { 'Content-Type': 'text/plain' },
    body: String(err && err.stack || err),
  });
});
</script>
</body>
</html>`;

const server = http.createServer((req, res) => {
  if (req.url === '/') {
    res.writeHead(200, { 'Content-Type': 'text/html; charset=utf-8' });
    res.end(htmlPage);
    return;
  }
  if (req.url === '/done' && req.method === 'POST') {
    const chunks = [];
    req.on('data', (c) => chunks.push(c));
    req.on('end', () => {
      const payload = JSON.parse(Buffer.concat(chunks).toString('utf8'));
      let totalBytes = 0;
      let count = 0;
      for (const [id, b64] of Object.entries(payload.results)) {
        const buf = Buffer.from(b64, 'base64');
        fs.writeFileSync(path.join(outDir, `${id}.webp`), buf);
        totalBytes += buf.length;
        count += 1;
      }
      fs.writeFileSync(contactSheetOut, Buffer.from(payload.sheetPng, 'base64'));
      res.writeHead(200);
      res.end('ok');
      console.log(
        `Baked ${count}/${ITEMS.length} medallion WebP icons (${(totalBytes / 1024).toFixed(1)} KB total) into ${outDir}`,
      );
      console.log(`Contact sheet saved to ${contactSheetOut}`);
      cleanupAndExit(0);
    });
    return;
  }
  if (req.url === '/error' && req.method === 'POST') {
    const chunks = [];
    req.on('data', (c) => chunks.push(c));
    req.on('end', () => {
      console.error('Browser bake error:', Buffer.concat(chunks).toString('utf8'));
      res.writeHead(200);
      res.end('err');
      cleanupAndExit(1);
    });
    return;
  }
  res.writeHead(404);
  res.end('not found');
});

let child = null;
const profileDir = path.join(path.dirname(contactSheetOut), '_medallion_baker_profile');

function cleanupAndExit(code) {
  try {
    child?.kill();
  } catch {}
  server.close(() => {
    setTimeout(() => {
      try {
        fs.rmSync(profileDir, { recursive: true, force: true });
      } catch {}
      process.exit(code);
    }, 250);
  });
}

server.listen(0, '127.0.0.1', () => {
  const { port } = server.address();
  const browser = findBrowserBin();
  fs.mkdirSync(profileDir, { recursive: true });
  child = spawn(
    browser,
    [
      '--headless=new',
      '--disable-gpu',
      '--no-first-run',
      '--no-default-browser-check',
      `--user-data-dir=${profileDir}`,
      `http://127.0.0.1:${port}/`,
    ],
    { stdio: 'ignore' },
  );
  setTimeout(() => {
    console.error('Timeout baking medallions');
    cleanupAndExit(1);
  }, 45000);
});
