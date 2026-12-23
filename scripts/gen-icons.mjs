import fs from 'node:fs';
import path from 'node:path';
import zlib from 'node:zlib';

const ICO_SIZES = [16, 24, 32, 48, 64, 128, 256];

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

function lerpColor(a, b, t) {
  const k = clamp01(t);
  return [
    a[0] + (b[0] - a[0]) * k,
    a[1] + (b[1] - a[1]) * k,
    a[2] + (b[2] - a[2]) * k,
  ];
}

function blendOver(dstR, dstG, dstB, dstA, srcR, srcG, srcB, srcA) {
  const a = clamp01(srcA);
  if (a <= 0) return [dstR, dstG, dstB, dstA];
  const outA = a + dstA * (1 - a);
  if (outA <= 1e-6) return [0, 0, 0, 0];
  const inv = 1 / outA;
  return [
    (srcR * a + dstR * dstA * (1 - a)) * inv,
    (srcG * a + dstG * dstA * (1 - a)) * inv,
    (srcB * a + dstB * dstA * (1 - a)) * inv,
    outA,
  ];
}

function pointInTriangle(px, py, ax, ay, bx, by, cx, cy) {
  const v0x = cx - ax;
  const v0y = cy - ay;
  const v1x = bx - ax;
  const v1y = by - ay;
  const v2x = px - ax;
  const v2y = py - ay;
  const d00 = v0x * v0x + v0y * v0y;
  const d01 = v0x * v1x + v0y * v1y;
  const d02 = v0x * v2x + v0y * v2y;
  const d11 = v1x * v1x + v1y * v1y;
  const d12 = v1x * v2x + v1y * v2y;
  const denom = d00 * d11 - d01 * d01;
  if (Math.abs(denom) < 1e-9) return false;
  const inv = 1 / denom;
  const u = (d11 * d02 - d01 * d12) * inv;
  const v = (d00 * d12 - d01 * d02) * inv;
  return u >= 0 && v >= 0 && u + v <= 1;
}

function distToSegment(px, py, ax, ay, bx, by) {
  const dx = bx - ax;
  const dy = by - ay;
  const len2 = dx * dx + dy * dy;
  if (len2 <= 1e-9) return Math.hypot(px - ax, py - ay);
  const t = clamp01(((px - ax) * dx + (py - ay) * dy) / len2);
  return Math.hypot(px - (ax + t * dx), py - (ay + t * dy));
}

function linGradT(x, y, x1, y1, x2, y2) {
  const dx = x2 - x1;
  const dy = y2 - y1;
  const len2 = dx * dx + dy * dy;
  if (len2 <= 1e-9) return 0;
  return clamp01(((x - x1) * dx + (y - y1) * dy) / len2);
}

/**
 * Evaluates the exact commercial-grade geometric compass emblem in 64x64 SVG viewBox coordinates
 * (1:1 identical geometry and palette to `brandEmblemSvg` in src/icons.ts).
 */
function sampleEmblemAt(x, y, isTiny) {
  let r = 0;
  let g = 0;
  let b = 0;
  let a = 0;

  const dx = x - 32;
  const dy = y - 32;
  const dist = Math.hypot(dx, dy);

  // 1. Main slate dial with directional radial depth (r = 30.35 outer edge)
  if (dist > 30.35) {
    return [0, 0, 0, 0];
  }
  const rd = clamp01(Math.hypot(x - 22, y - 18) / 46);
  const dialCol =
    rd < 0.5
      ? lerpColor([42, 54, 80], [23, 31, 49], rd / 0.5)
      : lerpColor([23, 31, 49], [13, 18, 29], (rd - 0.5) / 0.5);
  [r, g, b, a] = blendOver(r, g, b, a, dialCol[0], dialCol[1], dialCol[2], 1);

  // 2. Crisp flush metallic bevel rim (r = 29.6, stroke 1.5)
  const rimHalf = isTiny ? 1.05 : 0.75;
  if (Math.abs(dist - 29.6) <= rimHalf) {
    const rt = linGradT(x, y, 10, 8, 54, 56);
    const rimCol =
      rt < 0.46
        ? lerpColor([226, 232, 240], [148, 163, 184], rt / 0.46)
        : lerpColor([148, 163, 184], [100, 116, 139], (rt - 0.46) / 0.54);
    const rimAlpha =
      rt < 0.46
        ? 0.52 + (0.22 - 0.52) * (rt / 0.46)
        : 0.22 + (0.40 - 0.22) * ((rt - 0.46) / 0.54);
    [r, g, b, a] = blendOver(r, g, b, a, rimCol[0], rimCol[1], rimCol[2], rimAlpha);
  }

  // 3. Inner precision compass ring (r = 22.4, stroke 1.05)
  if (!isTiny && Math.abs(dist - 22.4) <= 0.55) {
    [r, g, b, a] = blendOver(r, g, b, a, 148, 163, 184, 0.20);
  }

  // 4. Cardinal & intercardinal precision ticks (clean negative space from needle tips)
  if (distToSegment(x, y, 32, 5.4, 32, 8.5) <= (isTiny ? 1.15 : 0.9)) {
    [r, g, b, a] = blendOver(r, g, b, a, 147, 197, 253, 1);
  }
  if (!isTiny) {
    if (
      distToSegment(x, y, 32, 55.5, 32, 58.6) <= 0.7 ||
      distToSegment(x, y, 5.4, 32, 8.5, 32) <= 0.7 ||
      distToSegment(x, y, 55.5, 32, 58.6, 32) <= 0.7
    ) {
      [r, g, b, a] = blendOver(r, g, b, a, 203, 213, 225, 0.42);
    }
    if (
      distToSegment(x, y, 14.4, 14.4, 16.3, 16.3) <= 0.55 ||
      distToSegment(x, y, 49.6, 14.4, 47.7, 16.3) <= 0.55 ||
      distToSegment(x, y, 14.4, 49.6, 16.3, 47.7) <= 0.55 ||
      distToSegment(x, y, 49.6, 49.6, 47.7, 47.7) <= 0.55
    ) {
      [r, g, b, a] = blendOver(r, g, b, a, 148, 163, 184, 0.26);
    }
  }

  // 5. East-West secondary diamond pointer (upper lit / lower shaded)
  if (pointInTriangle(x, y, 14.2, 32, 32, 27.6, 49.8, 32)) {
    [r, g, b, a] = blendOver(r, g, b, a, 203, 213, 225, 0.34);
  } else if (pointInTriangle(x, y, 14.2, 32, 49.8, 32, 32, 36.4)) {
    [r, g, b, a] = blendOver(r, g, b, a, 100, 116, 139, 0.34);
  }

  // 6. Grounding shadow under primary N-S needle
  if (
    pointInTriangle(x, y, 32, 13.4, 38.1, 32.8, 25.9, 32.8) ||
    pointInTriangle(x, y, 25.9, 32.8, 38.1, 32.8, 32, 52.8)
  ) {
    [r, g, b, a] = blendOver(r, g, b, a, 5, 8, 17, 0.40);
  }

  // 7. Primary faceted North-South compass needle
  if (pointInTriangle(x, y, 32, 12.2, 37.5, 32, 32, 32)) {
    const t = linGradT(x, y, 32, 12, 38, 32);
    const col =
      t < 0.45
        ? lerpColor([219, 234, 254], [147, 197, 253], t / 0.45)
        : lerpColor([147, 197, 253], [96, 165, 250], (t - 0.45) / 0.55);
    [r, g, b, a] = blendOver(r, g, b, a, col[0], col[1], col[2], 1);
  } else if (pointInTriangle(x, y, 32, 12.2, 32, 32, 26.5, 32)) {
    const t = linGradT(x, y, 26, 12, 32, 32);
    const col = lerpColor([96, 165, 250], [37, 99, 235], t);
    [r, g, b, a] = blendOver(r, g, b, a, col[0], col[1], col[2], 1);
  } else if (pointInTriangle(x, y, 32, 32, 37.5, 32, 32, 51.8)) {
    const t = linGradT(x, y, 32, 32, 37.5, 52);
    const col = lerpColor([59, 130, 246], [29, 78, 216], t);
    [r, g, b, a] = blendOver(r, g, b, a, col[0], col[1], col[2], 1);
  } else if (pointInTriangle(x, y, 26.5, 32, 32, 32, 32, 51.8)) {
    const t = linGradT(x, y, 26.5, 32, 32, 52);
    const col = lerpColor([30, 64, 175], [23, 37, 84], t);
    [r, g, b, a] = blendOver(r, g, b, a, col[0], col[1], col[2], 1);
  }

  // 8. Center pivot jewel (recessed bezel + refined white collar + luminous teal core + specular)
  if (dist <= 5.4) {
    [r, g, b, a] = blendOver(r, g, b, a, 14, 20, 32, 1);
  }
  const collarOuter = isTiny ? 5.15 : 4.92;
  const collarInner = isTiny ? 3.55 : 3.68;
  if (dist <= collarOuter && dist >= collarInner) {
    [r, g, b, a] = blendOver(r, g, b, a, 248, 250, 252, 1);
  } else if (dist < collarInner) {
    [r, g, b, a] = blendOver(r, g, b, a, 19, 27, 41, 1);
  }
  if (dist <= (isTiny ? 2.55 : 2.2)) {
    [r, g, b, a] = blendOver(r, g, b, a, 45, 212, 191, 1);
  }
  if (Math.hypot(x - 31.25, y - 31.25) <= 0.75) {
    [r, g, b, a] = blendOver(r, g, b, a, 204, 251, 241, 1);
  }

  return [r, g, b, a];
}

function renderCompassPng(size) {
  const ss = size <= 48 ? 6 : 4;
  const stride = size * 4 + 1;
  const raw = Buffer.alloc(stride * size);
  const scale = 64 / size;
  const isTiny = size <= 24;
  const invSamples = 1 / (ss * ss);

  for (let py = 0; py < size; py++) {
    raw[py * stride] = 0;
    for (let px = 0; px < size; px++) {
      let accR = 0;
      let accG = 0;
      let accB = 0;
      let accA = 0;

      for (let sy = 0; sy < ss; sy++) {
        const y = (py + (sy + 0.5) / ss) * scale;
        for (let sx = 0; sx < ss; sx++) {
          const x = (px + (sx + 0.5) / ss) * scale;
          const [sr, sg, sb, sa] = sampleEmblemAt(x, y, isTiny);
          // Premultiplied accumulation for fringe-free alpha edges
          accR += sr * sa;
          accG += sg * sa;
          accB += sb * sa;
          accA += sa;
        }
      }

      const avgA = accA * invSamples;
      const off = py * stride + 1 + px * 4;
      if (avgA > 1e-4) {
        raw[off] = Math.round(clamp01(accR / accA / 255) * 255);
        raw[off + 1] = Math.round(clamp01(accG / accA / 255) * 255);
        raw[off + 2] = Math.round(clamp01(accB / accA / 255) * 255);
        raw[off + 3] = Math.round(clamp01(avgA) * 255);
      }
    }
  }

  const sig = Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]);
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(size, 0);
  ihdr.writeUInt32BE(size, 4);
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

function createMultiSizeIco(entries) {
  const header = Buffer.alloc(6);
  header.writeUInt16LE(0, 0);
  header.writeUInt16LE(1, 2);
  header.writeUInt16LE(entries.length, 4);

  const dirEntries = [];
  let offset = 6 + entries.length * 16;
  for (const { size, png } of entries) {
    const dir = Buffer.alloc(16);
    dir[0] = size >= 256 ? 0 : size;
    dir[1] = size >= 256 ? 0 : size;
    dir[2] = 0;
    dir[3] = 0;
    dir.writeUInt16LE(1, 4);
    dir.writeUInt16LE(32, 6);
    dir.writeUInt32LE(png.length, 8);
    dir.writeUInt32LE(offset, 12);
    dirEntries.push(dir);
    offset += png.length;
  }

  return Buffer.concat([header, ...dirEntries, ...entries.map((e) => e.png)]);
}

const outDir = path.resolve('src-tauri/icons');
fs.mkdirSync(outDir, { recursive: true });

const frames = ICO_SIZES.map((size) => ({
  size,
  png: renderCompassPng(size),
}));
const png256 = frames.find((f) => f.size === 256).png;
const ico = createMultiSizeIco(frames);

fs.writeFileSync(path.join(outDir, 'icon.png'), png256);
fs.writeFileSync(path.join(outDir, 'icon.ico'), ico);
console.log(
  `Generated commercial-grade compass icon.png (256x256, ${png256.length} B) and multi-size icon.ico ([${ICO_SIZES.join(',')}]px, ${ico.length} B)`,
);
