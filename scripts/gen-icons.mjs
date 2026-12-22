import fs from 'node:fs';
import path from 'node:path';
import zlib from 'node:zlib';

const SIZE = 128;

function crc32(buf) {
  let c = 0xffffffff;
  for (let i = 0; i < buf.length; i++) {
    c ^= buf[i];
    for (let k = 0; k < 8; k++) {
      c = (c >>> 1) ^ (0xedb88320 & -(c & 1));
    }
  }
  return (c ^ 0xffffffff) >>> 0;
}

function pngChunk(type, data) {
  const typeBuf = Buffer.from(type, 'ascii');
  const lenBuf = Buffer.alloc(4);
  lenBuf.writeUInt32BE(data.length, 0);
  const crcInput = Buffer.concat([typeBuf, data]);
  const crcBuf = Buffer.alloc(4);
  crcBuf.writeUInt32BE(crc32(crcInput), 0);
  return Buffer.concat([lenBuf, typeBuf, data, crcBuf]);
}

function clamp01(v) {
  return Math.max(0, Math.min(1, v));
}

function blend(dst, src, a) {
  const t = clamp01(a);
  return [
    dst[0] * (1 - t) + src[0] * t,
    dst[1] * (1 - t) + src[1] * t,
    dst[2] * (1 - t) + src[2] * t,
  ];
}

function smoothstep(edge0, edge1, x) {
  const t = clamp01((x - edge0) / (edge1 - edge0));
  return t * t * (3 - 2 * t);
}

function createVictorianCompassPng() {
  const stride = SIZE * 4 + 1;
  const raw = Buffer.alloc(stride * SIZE);
  const cx = (SIZE - 1) / 2;
  const cy = (SIZE - 1) / 2;
  const radius = SIZE * 0.475;

  const goldBright = [232, 206, 152];
  const goldMain = [201, 168, 108];
  const goldDark = [125, 98, 56];
  const ivory = [244, 238, 224];
  const clueCyan = [148, 214, 216];

  for (let y = 0; y < SIZE; y++) {
    raw[y * stride] = 0;
    for (let x = 0; x < SIZE; x++) {
      const dx = x - cx;
      const dy = y - cy;
      const dist = Math.hypot(dx, dy);
      const alphaOuter = 1 - smoothstep(radius - 1.2, radius + 0.6, dist);

      if (alphaOuter <= 0.001) {
        continue;
      }

      // Deep Victorian obsidian radial base with subtle top-left sheen
      const sheen = clamp01(1 - Math.hypot(dx + 14, dy + 18) / (radius * 1.45));
      let col = [
        14 + sheen * 18,
        19 + sheen * 22,
        29 + sheen * 28,
      ];

      // Outer bevel gold ring
      const outerRing =
        smoothstep(radius - 6.8, radius - 5.4, dist) *
        (1 - smoothstep(radius - 1.5, radius - 0.3, dist));
      const ringGrad = clamp01(0.5 - (dx + dy) / (radius * 2.2));
      const ringCol = blend(goldDark, goldBright, ringGrad * 0.85 + 0.15);
      col = blend(col, ringCol, outerRing * 0.96);

      // Hairline inner decorative ring
      const innerRingDist = Math.abs(dist - (radius - 12.2));
      const innerRing = 1 - smoothstep(0.6, 1.8, innerRingDist);
      col = blend(col, goldMain, innerRing * 0.65);

      // Subtle compass degree ticks (16 radial marks)
      const angle = Math.atan2(dy, dx);
      if (dist >= radius - 16.5 && dist <= radius - 9.0) {
        const sector = (((angle / (Math.PI * 2)) * 16) % 1 + 1) % 1;
        const distToTick = Math.min(sector, 1 - sector) * (dist * Math.PI * 2 / 16);
        const tickAlpha = 1 - smoothstep(0.5, 1.35, distToTick);
        col = blend(col, goldBright, tickAlpha * 0.45);
      }

      // Secondary 4-point diagonal star (NE/NW/SE/SW)
      const rx = (dx + dy) * Math.SQRT1_2;
      const ry = (dy - dx) * Math.SQRT1_2;
      const diagLen = radius * 0.50;
      const diagSharp = Math.abs(rx) / diagLen + Math.pow(Math.abs(ry) / (diagLen * 0.24), 1.0);
      const diagSharp2 = Math.abs(ry) / diagLen + Math.pow(Math.abs(rx) / (diagLen * 0.24), 1.0);
      const diagStar = 1 - smoothstep(0.92, 1.08, Math.min(diagSharp, diagSharp2));
      col = blend(col, goldMain, diagStar * 0.72);

      // Primary 4-point compass rose star (N/S/E/W)
      const mainLen = radius * 0.74;
      const vArm = Math.abs(dy) / mainLen + Math.abs(dx) / (mainLen * 0.25);
      const hArm = Math.abs(dx) / mainLen + Math.abs(dy) / (mainLen * 0.25);
      const mainStar = 1 - smoothstep(0.94, 1.06, Math.min(vArm, hArm));
      if (mainStar > 0.001) {
        // Faceted Victorian compass needle shading
        const isNorth = dy < 0 && vArm <= hArm;
        const facetLight = (dx * dy >= 0) ? 0.85 : 0.32;
        const starCol = isNorth
          ? blend(goldBright, ivory, facetLight * 0.65)
          : blend(goldDark, goldBright, facetLight);
        col = blend(col, starCol, mainStar * 0.98);
      }

      // Center jewel medallion
      const coreOuter = 1 - smoothstep(7.2, 8.6, dist);
      col = blend(col, goldBright, coreOuter);
      const coreInner = 1 - smoothstep(4.2, 5.4, dist);
      col = blend(col, clueCyan, coreInner * 0.88);
      const coreSpec = 1 - smoothstep(1.2, 2.6, Math.hypot(dx + 1.4, dy + 1.4));
      col = blend(col, ivory, coreSpec * 0.85);

      const off = y * stride + 1 + x * 4;
      raw[off] = Math.round(clamp01(col[0] / 255) * 255);
      raw[off + 1] = Math.round(clamp01(col[1] / 255) * 255);
      raw[off + 2] = Math.round(clamp01(col[2] / 255) * 255);
      raw[off + 3] = Math.round(alphaOuter * 255);
    }
  }

  const sig = Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]);
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(SIZE, 0);
  ihdr.writeUInt32BE(SIZE, 4);
  ihdr[8] = 8;
  ihdr[9] = 6;
  ihdr[10] = 0;
  ihdr[11] = 0;
  ihdr[12] = 0;

  const compressed = zlib.deflateSync(raw, { level: 9 });
  return Buffer.concat([
    sig,
    pngChunk('IHDR', ihdr),
    pngChunk('IDAT', compressed),
    pngChunk('IEND', Buffer.alloc(0)),
  ]);
}

function createIcoFromPng(pngBytes) {
  const header = Buffer.alloc(6);
  header.writeUInt16LE(0, 0);
  header.writeUInt16LE(1, 2);
  header.writeUInt16LE(1, 4);

  const entry = Buffer.alloc(16);
  entry[0] = SIZE === 256 ? 0 : SIZE;
  entry[1] = SIZE === 256 ? 0 : SIZE;
  entry[2] = 0;
  entry[3] = 0;
  entry.writeUInt16LE(1, 4);
  entry.writeUInt16LE(32, 6);
  entry.writeUInt32LE(pngBytes.length, 8);
  entry.writeUInt32LE(22, 12);

  return Buffer.concat([header, entry, pngBytes]);
}

const outDir = path.resolve('src-tauri/icons');
fs.mkdirSync(outDir, { recursive: true });
const png = createVictorianCompassPng();
const ico = createIcoFromPng(png);
fs.writeFileSync(path.join(outDir, 'icon.png'), png);
fs.writeFileSync(path.join(outDir, 'icon.ico'), ico);
console.log(`Generated Victorian compass icon.png (${png.length} B) and icon.ico (${ico.length} B)`);
