#!/usr/bin/env node
// 程序图标生成器（change `gui-polish-batch` design D5~D7 / 任务 5.4）。
//
// 零依赖（只用 Node 内置 `node:fs` / `node:path` / `node:zlib` / `node:crypto`）：
//   1. 从 `web/src/tokens.ts` 读命名令牌（**不抄第二份颜色/几何**；spec 明令生成器里
//      MUST NOT 出现裸 hex 或任意间距数字）；
//   2. identicon 语义（FNV-1a 32 → 低 15 位 → 5×5 镜像 → `(h >>> 0) % 3` 取档）；
//   3. 写确定性 SVG、16/32/48/256 PNG（自写 CRC32 + zlib filter-0）、4 帧 32bpp BMP 的 ICO；
//   4. 拷贝到 web favicon（桌面壳直接使用 `assets/brand/`）。
//
// 确定性：无时间戳、无随机数；同一输入重复运行产物逐字节不变。
//
// 用法：node scripts/generate_app_icon.mjs
import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import zlib from 'node:zlib';

const HERE = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(HERE, '..');

// ---------------------------------------------------------------------------
// 1. 令牌（唯一事实源：web/src/tokens.ts）
// ---------------------------------------------------------------------------

const TOKENS_PATH = path.join(ROOT, 'web', 'src', 'tokens.ts');
const tokensSource = fs.readFileSync(TOKENS_PATH, 'utf8');

function readStringToken(name) {
  const match = new RegExp(`export const ${name}\\s*=\\s*'([^']+)'\\s*;`).exec(tokensSource);
  if (!match) throw new Error(`web/src/tokens.ts 里找不到字符串令牌 ${name}`);
  return match[1];
}

function readStringArrayToken(name) {
  const match = new RegExp(`export const ${name}\\s*=\\s*\\[([^\\]]*)\\]`).exec(tokensSource);
  if (!match) throw new Error(`web/src/tokens.ts 里找不到字符串数组令牌 ${name}`);
  const values = [...match[1].matchAll(/'([^']+)'/g)].map((entry) => entry[1]);
  if (values.length === 0) throw new Error(`web/src/tokens.ts 的 ${name} 是空数组`);
  return values;
}

function readNumberArrayToken(name) {
  const match = new RegExp(`export const ${name}\\s*=\\s*\\[([^\\]]*)\\]`).exec(tokensSource);
  if (!match) throw new Error(`web/src/tokens.ts 里找不到数字数组令牌 ${name}`);
  const values = match[1].split(',').map((value) => Number(value.trim()));
  if (values.some((value) => !Number.isFinite(value))) {
    throw new Error(`web/src/tokens.ts 的 ${name} 含非数字项`);
  }
  return values;
}

function readObjectNumberToken(name, key) {
  const match = new RegExp(`export const ${name}\\s*=\\s*\\{([^}]*)\\}`).exec(tokensSource);
  if (!match) throw new Error(`web/src/tokens.ts 里找不到对象令牌 ${name}`);
  const entry = new RegExp(`\\b${key}\\s*:\\s*(\\d+)`).exec(match[1]);
  if (!entry) throw new Error(`web/src/tokens.ts 的 ${name} 里找不到数字字段 ${key}`);
  return Number(entry[1]);
}

const TOKENS = {
  /** 圆角底：用户 2026-11-27 拍板的图标深色底（tokens.appIconBackground）。 */
  background: readStringToken('appIconBackground'),
  /** 三档身份填色（tokens.avatarTints）。 */
  tints: readStringArrayToken('avatarTints'),
  /** 间距 scale（tokens.spacingScale）。 */
  spacing: readNumberArrayToken('spacingScale'),
  /** 大表面圆角（tokens.radii.panel）。 */
  radius: readObjectNumberToken('radii', 'panel'),
};

// ---------------------------------------------------------------------------
// 2. 算法与几何（design D5；与 web/src/brand/appIcon.ts 同一份 oracle）
// ---------------------------------------------------------------------------

/** 固定种子，原样字符串（不 trim、不改大小写）。 */
const SEED = 'Alias Agent';

/** 48×48 设计画布（design D5 定的设计尺寸）。 */
const CANVAS = 48;

/** 网格边长 5（与身份图案同一网格）。 */
const GRID = 5;

/** 网格内容区四周内缩 = spacingScale[1]。 */
const INSET = TOKENS.spacing[1];

/** 单格边长 = (48 - 8×2) / 5 = 6.4。 */
const CELL = (CANVAS - INSET * 2) / GRID;

/** 圆角半径 = radii.panel。 */
const RADIUS = TOKENS.radius;

/** 产物档位（design D5：16/32/48/256）。 */
const SIZES = [16, 32, 48, 256];

/** FNV-1a 32 位（与 `web/src/avatars/identicon.ts` 同语义）。 */
function fnv1a32(seed) {
  let hash = 0x811c9dc5;
  for (let index = 0; index < seed.length; index += 1) {
    hash ^= seed.charCodeAt(index);
    hash = Math.imul(hash, 0x01000193) >>> 0;
  }
  return hash >>> 0;
}

/** 种子 → 15 个独立格 + 5×5 镜像网格 + 颜色索引（与 identicon.ts 逐位一致）。 */
function identicon(seed) {
  const hash = fnv1a32(seed);
  const cells = Array.from({ length: 15 }, (_, index) => ((hash >>> index) & 1) === 1);
  const grid = [];
  for (let row = 0; row < GRID; row += 1) {
    const first = cells[row * 3];
    const second = cells[row * 3 + 1];
    const third = cells[row * 3 + 2];
    grid.push([first, second, third, second, first]);
  }
  const colorIndex = (hash >>> 0) % TOKENS.tints.length;
  return { seed, hash, colorIndex, cells, grid };
}

/** 去掉浮点尾差（与 appIcon.ts 的 formatNumber 同一格式）。 */
function formatNumber(value) {
  return String(Number(value.toFixed(4)));
}

/** 图标模型 → 确定性 SVG（必须与 `appIconSvg()` 逐字节一致）。 */
function buildSvg(model) {
  const fill = TOKENS.tints[model.colorIndex];
  const lines = [
    `<svg xmlns="http://www.w3.org/2000/svg" width="${CANVAS}" height="${CANVAS}" ` +
      `viewBox="0 0 ${CANVAS} ${CANVAS}">`,
    `  <rect x="0" y="0" width="${CANVAS}" height="${CANVAS}" ` +
      `rx="${RADIUS}" fill="${TOKENS.background}"/>`,
  ];
  for (let row = 0; row < GRID; row += 1) {
    for (let column = 0; column < GRID; column += 1) {
      if (!model.grid[row][column]) continue;
      const x = INSET + column * CELL;
      const y = INSET + row * CELL;
      lines.push(
        `  <rect x="${formatNumber(x)}" y="${formatNumber(y)}" ` +
          `width="${formatNumber(CELL)}" height="${formatNumber(CELL)}" ` +
          `fill="${fill}"/>`,
      );
    }
  }
  lines.push('</svg>');
  return `${lines.join('\n')}\n`;
}

// ---------------------------------------------------------------------------
// 3. 光栅化（4×4 超采样；圆角外 alpha=0）
// ---------------------------------------------------------------------------

function hexToRgb(hex) {
  const value = hex.replace('#', '');
  return [
    Number.parseInt(value.slice(0, 2), 16),
    Number.parseInt(value.slice(2, 4), 16),
    Number.parseInt(value.slice(4, 6), 16),
  ];
}

/** 圆角矩形内部的点测试（rx = ry = RADIUS）。 */
function insideRoundedRect(x, y) {
  if (x < 0 || y < 0 || x > CANVAS || y > CANVAS) return false;
  const clampedX = Math.min(Math.max(x, RADIUS), CANVAS - RADIUS);
  const clampedY = Math.min(Math.max(y, RADIUS), CANVAS - RADIUS);
  const dx = x - clampedX;
  const dy = y - clampedY;
  return dx * dx + dy * dy <= RADIUS * RADIUS;
}

/** 输出尺寸 → RGBA（非预乘；圆角外 alpha=0）。 */
function rasterize(size, model, bg = TOKENS.background, fg = TOKENS.tints[model.colorIndex]) {
  const background = hexToRgb(bg);
  const fill = hexToRgb(fg);
  const rgba = Buffer.alloc(size * size * 4);
  const scale = CANVAS / size;
  const subsamples = 4;
  const totalSamples = subsamples * subsamples;

  for (let py = 0; py < size; py += 1) {
    for (let px = 0; px < size; px += 1) {
      let inside = 0;
      let red = 0;
      let green = 0;
      let blue = 0;
      for (let sy = 0; sy < subsamples; sy += 1) {
        for (let sx = 0; sx < subsamples; sx += 1) {
          const x = (px + (sx + 0.5) / subsamples) * scale;
          const y = (py + (sy + 0.5) / subsamples) * scale;
          if (!insideRoundedRect(x, y)) continue;
          inside += 1;
          const cellX = Math.floor((x - INSET) / CELL);
          const cellY = Math.floor((y - INSET) / CELL);
          const filled =
            cellX >= 0 && cellX < GRID && cellY >= 0 && cellY < GRID && model.grid[cellY][cellX];
          const color = filled ? fill : background;
          red += color[0];
          green += color[1];
          blue += color[2];
        }
      }
      const offset = (py * size + px) * 4;
      if (inside === 0) continue; // 角外：alpha=0，RGB 保持 0
      rgba[offset] = Math.round(red / inside);
      rgba[offset + 1] = Math.round(green / inside);
      rgba[offset + 2] = Math.round(blue / inside);
      rgba[offset + 3] = Math.round((255 * inside) / totalSamples);
    }
  }
  return rgba;
}

// ---------------------------------------------------------------------------
// 4. PNG（自写 CRC32 + zlib 的 filter-0 扫描线）
// ---------------------------------------------------------------------------

const CRC_TABLE = (() => {
  const table = new Uint32Array(256);
  for (let n = 0; n < 256; n += 1) {
    let c = n;
    for (let k = 0; k < 8; k += 1) {
      c = (c & 1) === 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    }
    table[n] = c >>> 0;
  }
  return table;
})();

function crc32(buffer) {
  let crc = 0xffffffff;
  for (const byte of buffer) {
    crc = CRC_TABLE[(crc ^ byte) & 0xff] ^ (crc >>> 8);
  }
  return (crc ^ 0xffffffff) >>> 0;
}

function pngChunk(type, data) {
  const length = Buffer.alloc(4);
  length.writeUInt32BE(data.length, 0);
  const typeBytes = Buffer.from(type, 'ascii');
  const crc = Buffer.alloc(4);
  crc.writeUInt32BE(crc32(Buffer.concat([typeBytes, data])), 0);
  return Buffer.concat([length, typeBytes, data, crc]);
}

function buildPng(size, rgba) {
  const stride = size * 4;
  const raw = Buffer.alloc((stride + 1) * size);
  for (let y = 0; y < size; y += 1) {
    // 每行 filter byte = 0（None）。
    raw[y * (stride + 1)] = 0;
    rgba.copy(raw, y * (stride + 1) + 1, y * stride, (y + 1) * stride);
  }
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(size, 0);
  ihdr.writeUInt32BE(size, 4);
  ihdr[8] = 8; // bit depth
  ihdr[9] = 6; // color type: RGBA
  ihdr[10] = 0; // compression
  ihdr[11] = 0; // filter
  ihdr[12] = 0; // interlace
  const signature = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
  return Buffer.concat([
    signature,
    pngChunk('IHDR', ihdr),
    pngChunk('IDAT', zlib.deflateSync(raw, { level: 9 })),
    pngChunk('IEND', Buffer.alloc(0)),
  ]);
}

// ---------------------------------------------------------------------------
// 5. ICO（4 帧 32bpp BMP，含 AND 掩码；不用 PNG-in-ICO）
// ---------------------------------------------------------------------------

function buildBmpFrame(size, rgba) {
  const xorStride = size * 4;
  const maskStride = Math.ceil(size / 32) * 4;
  const xor = Buffer.alloc(xorStride * size);
  const mask = Buffer.alloc(maskStride * size);
  for (let y = 0; y < size; y += 1) {
    const sourceRow = size - 1 - y; // BMP 自下而上
    for (let x = 0; x < size; x += 1) {
      const source = (sourceRow * size + x) * 4;
      const target = y * xorStride + x * 4;
      xor[target] = rgba[source + 2]; // B
      xor[target + 1] = rgba[source + 1]; // G
      xor[target + 2] = rgba[source]; // R
      xor[target + 3] = rgba[source + 3]; // A
      if (rgba[source + 3] === 0) {
        mask[y * maskStride + (x >> 3)] |= 0x80 >> (x & 7);
      }
    }
  }

  const header = Buffer.alloc(40);
  header.writeUInt32LE(40, 0); // biSize
  header.writeInt32LE(size, 4); // biWidth
  header.writeInt32LE(size * 2, 8); // biHeight（XOR + AND）
  header.writeUInt16LE(1, 12); // biPlanes
  header.writeUInt16LE(32, 14); // biBitCount
  header.writeUInt32LE(0, 16); // biCompression = BI_RGB
  header.writeUInt32LE(xor.length + mask.length, 20); // biSizeImage
  return Buffer.concat([header, xor, mask]);
}

function buildIco(frames) {
  const directory = Buffer.alloc(6 + frames.length * 16);
  directory.writeUInt16LE(0, 0); // reserved
  directory.writeUInt16LE(1, 2); // type = icon
  directory.writeUInt16LE(frames.length, 4);
  let offset = directory.length;
  const images = frames.map((frame, index) => {
    const image = buildBmpFrame(frame.size, frame.rgba);
    const entry = 6 + index * 16;
    directory.writeUInt8(frame.size >= 256 ? 0 : frame.size, entry); // 0 = 256
    directory.writeUInt8(frame.size >= 256 ? 0 : frame.size, entry + 1);
    directory.writeUInt8(0, entry + 2); // color count
    directory.writeUInt8(0, entry + 3); // reserved
    directory.writeUInt16LE(1, entry + 4); // planes
    directory.writeUInt16LE(32, entry + 6); // bit count
    directory.writeUInt32LE(image.length, entry + 8);
    directory.writeUInt32LE(offset, entry + 12);
    offset += image.length;
    return image;
  });
  return Buffer.concat([directory, ...images]);
}

// ---------------------------------------------------------------------------
// 6. 生成与拷贝（确定性；同一输入重复运行字节不变）
// ---------------------------------------------------------------------------

const model = identicon(SEED);
const svg = buildSvg(model);
const pngs = SIZES.map((size) => ({ size, bytes: buildPng(size, rasterize(size, model)) }));
const ico = buildIco(
  SIZES.map((size) => ({ size, rgba: rasterize(size, model) })),
);
const devBackground = readStringToken('devIconBackground');
const devFrames = SIZES.map((size) => ({
  size, rgba: rasterize(size, model, devBackground, TOKENS.background),
}));

const brandDir = path.join(ROOT, 'assets', 'brand');
fs.mkdirSync(brandDir, { recursive: true });

const outputs = [];
function writeOutput(target, bytes) {
  fs.mkdirSync(path.dirname(target), { recursive: true });
  fs.writeFileSync(target, bytes);
  outputs.push({ target, bytes });
}

writeOutput(path.join(brandDir, 'alias-agent-icon.svg'), Buffer.from(svg, 'utf8'));
for (const png of pngs) {
  writeOutput(path.join(brandDir, `alias-agent-icon-${png.size}.png`), png.bytes);
}
writeOutput(path.join(brandDir, 'alias-agent-icon.ico'), ico);
writeOutput(path.join(brandDir, 'alias-agent-dev.ico'), buildIco(devFrames));
const preview = devFrames.find(({ size }) => size === 256);
writeOutput(path.join(brandDir, 'alias-agent-dev-256.png'), buildPng(preview.size, preview.rgba));
writeOutput(path.join(ROOT, 'web', 'public', 'favicon.svg'), Buffer.from(svg, 'utf8'));

// 可观察输出：seed / golden / 每个文件的字节数与 sha256。
console.log(
  `[app-icon] seed="${model.seed}" hash=0x${model.hash.toString(16).toUpperCase()} ` +
    `colorIndex=${model.colorIndex} fill=${TOKENS.tints[model.colorIndex]} ` +
    `background=${TOKENS.background} canvas=${CANVAS} radius=${RADIUS} inset=${INSET} cell=${CELL}`,
);
console.log(
  `[app-icon] grid=${model.grid
    .map((row) => row.map((filled) => (filled ? '#' : '.')).join(''))
    .join('/')} filled=${model.grid.flat().filter(Boolean).length}`,
);
for (const output of outputs) {
  const sha256 = crypto.createHash('sha256').update(output.bytes).digest('hex');
  console.log(
    `[app-icon] ${path.relative(ROOT, output.target)} bytes=${output.bytes.length} sha256=${sha256}`,
  );
}
