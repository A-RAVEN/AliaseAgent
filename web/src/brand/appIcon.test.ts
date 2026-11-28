// 程序图标的纯逻辑 oracle（change `gui-polish-batch` 任务 5.1 / design D5）。
//
// 图标必须能由 identicon 算法对固定种子复算：同一 FNV-1a、同一 15 位掩码、同一镜像、
// 同一取色。golden 值写死在这里，生成器与已入库资产两侧都靠它对齐。
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';

import { IDENTICON_GRID_SIZE, identicon } from '../avatars/identicon';
import { appIconBackground, avatarTints, radii, spacingScale } from '../tokens';
import {
  APP_ICON_CANVAS,
  APP_ICON_CELL,
  APP_ICON_FILLS,
  APP_ICON_GRID_SIZE,
  APP_ICON_INSET,
  APP_ICON_RADIUS,
  APP_ICON_SEED,
  appIconModel,
  appIconSvg,
} from './appIcon';

describe('appIconModel', () => {
  it('种子 Alias Agent 的 golden：hash / colorIndex / 5×5 网格', () => {
    const model = appIconModel();
    const rows = model.grid.map((row) => row.map((filled) => (filled ? '#' : '.')).join(''));
    console.log(
      '[app-icon]',
      JSON.stringify({
        seed: model.seed,
        hash: `0x${model.hash.toString(16).toUpperCase()}`,
        colorIndex: model.colorIndex,
        rows,
        filled: model.grid.flat().filter(Boolean).length,
      }),
    );
    expect(model.seed).toBe('Alias Agent');
    expect(model.hash).toBe(0x4411bcf6);
    expect(model.colorIndex).toBe(0);
    expect(rows).toEqual(['.###.', '.###.', '##.##', '.###.', '##.##']);
    // 镜像后填格数：3 + 3 + 4 + 3 + 4 = 17（`##.##` 是 4 格，不是 2 格；
    // tasks 原文的「13 个填充格」是算术笔误，以 spec 的 golden 网格为准）。
    expect(model.grid.flat().filter(Boolean)).toHaveLength(17);
    // 与 identicon.ts 同一语义（不是另写一套哈希/取位）。
    const oracle = identicon(APP_ICON_SEED);
    expect(model.hash).toBe(oracle.hash);
    expect(model.grid).toEqual(oracle.grid);
  });

  it('几何与颜色常量取自 tokens', () => {
    const model = appIconModel();
    console.log(
      '[app-icon] geometry',
      JSON.stringify({
        canvas: model.canvas,
        inset: model.inset,
        radius: model.radius,
        cell: model.cell,
        background: model.background,
        fill: model.fill,
      }),
    );
    expect(APP_ICON_CANVAS).toBe(48);
    expect(model.canvas).toBe(APP_ICON_CANVAS);
    expect(model.inset).toBe(spacingScale[1]);
    expect(APP_ICON_INSET).toBe(spacingScale[1]);
    expect(model.radius).toBe(radii.panel);
    expect(APP_ICON_RADIUS).toBe(radii.panel);
    expect(APP_ICON_CELL).toBe((APP_ICON_CANVAS - APP_ICON_INSET * 2) / IDENTICON_GRID_SIZE);
    expect(model.cell).toBe(APP_ICON_CELL);
    expect(APP_ICON_GRID_SIZE).toBe(IDENTICON_GRID_SIZE);
    expect(model.background).toBe(appIconBackground);
    expect(model.background).toBe('#0F172A');
    expect(model.fill).toBe(avatarTints[model.colorIndex]);
    expect(model.fill).toBe('#38BDF8');
    expect(APP_ICON_FILLS).toBe(avatarTints);
  });

  it('SVG 是确定性字符串：48 画布 / 圆角 12 / 17 个填充格', () => {
    const svg = appIconSvg(appIconModel());
    console.log('[app-icon] SVG 前 200 字', svg.slice(0, 200));
    expect(svg).toContain('viewBox="0 0 48 48"');
    expect(svg).toContain('rx="12"');
    expect(svg).toContain(`fill="${appIconBackground}"`);
    expect(svg).toContain(`fill="${avatarTints[0]}"`);
    // 一个圆角底 + 17 个填充格。
    expect((svg.match(/<rect /g) ?? []).length).toBe(18);
    expect(appIconSvg(appIconModel())).toBe(svg);
  });
});

// ---------------------------------------------------------------------------
// 已入库资产守卫（任务 5.2）：资产必须与 oracle 一致，不用"文件存在"冒充
// ---------------------------------------------------------------------------

const HERE = path.dirname(fileURLToPath(import.meta.url));
const WEB_ROOT = path.resolve(HERE, '..', '..');
const REPO_ROOT = path.resolve(WEB_ROOT, '..');
const BRAND_DIR = path.join(REPO_ROOT, 'assets', 'brand');
const ICON_SIZES = [16, 32, 48, 256];

interface IcoFrame {
  width: number;
  height: number;
  bitCount: number;
  bytes: number;
  offset: number;
}

function readIcoFrames(buffer: Buffer): IcoFrame[] {
  const count = buffer.readUInt16LE(4);
  return Array.from({ length: count }, (_, index) => {
    const entry = 6 + index * 16;
    return {
      // ICO 目录用 0 表示 256。
      width: buffer.readUInt8(entry) === 0 ? 256 : buffer.readUInt8(entry),
      height: buffer.readUInt8(entry + 1) === 0 ? 256 : buffer.readUInt8(entry + 1),
      bitCount: buffer.readUInt16LE(entry + 6),
      bytes: buffer.readUInt32LE(entry + 8),
      offset: buffer.readUInt32LE(entry + 12),
    };
  });
}

/** 解一个 32bpp BMP 帧（BITMAPINFOHEADER + 自下而上的 BGRA 行），返回自上而下的 RGBA。 */
function decodeBmp32Frame(
  buffer: Buffer,
  frame: IcoFrame,
): { width: number; height: number; rgba: Buffer } {
  const headerSize = buffer.readUInt32LE(frame.offset);
  const width = buffer.readInt32LE(frame.offset + 4);
  const doubledHeight = buffer.readInt32LE(frame.offset + 8);
  const bitCount = buffer.readUInt16LE(frame.offset + 14);
  expect(headerSize, 'BMP 头必须是 40 字节的 BITMAPINFOHEADER').toBe(40);
  expect(doubledHeight, 'BMP 高度必须含 AND 掩码（= 2 × 宽）').toBe(width * 2);
  expect(bitCount, 'ICO 帧必须是 32bpp BMP').toBe(32);
  const xorStart = frame.offset + headerSize;
  const rgba = Buffer.alloc(width * width * 4);
  for (let y = 0; y < width; y += 1) {
    for (let x = 0; x < width; x += 1) {
      const source = xorStart + ((width - 1 - y) * width + x) * 4;
      const target = (y * width + x) * 4;
      rgba[target] = buffer[source + 2];
      rgba[target + 1] = buffer[source + 1];
      rgba[target + 2] = buffer[source];
      rgba[target + 3] = buffer[source + 3];
    }
  }
  return { width, height: width, rgba };
}

function readPngSize(buffer: Buffer): { width: number; height: number } {
  expect(buffer.subarray(0, 8).toString('hex'), 'PNG 签名').toBe('89504e470d0a1a0a');
  expect(buffer.subarray(12, 16).toString('ascii'), 'IHDR 块').toBe('IHDR');
  return { width: buffer.readUInt32BE(16), height: buffer.readUInt32BE(20) };
}

describe('已入库图标资产与算法一致', () => {
  it('SVG 与 appIconSvg() 逐字节相同', () => {
    const svg = fs.readFileSync(path.join(BRAND_DIR, 'alias-agent-icon.svg'), 'utf8');
    console.log('[app-icon] SVG 字节数 =', Buffer.byteLength(svg));
    expect(svg).toBe(appIconSvg(appIconModel()));
  });

  it('ICO 结构：4 帧 16/32/48/256、32bpp；32 帧有 accent/底色、四角透明、无白底', () => {
    const buffer = fs.readFileSync(path.join(BRAND_DIR, 'alias-agent-icon.ico'));
    expect(buffer.readUInt16LE(0), 'ICONDIR reserved').toBe(0);
    expect(buffer.readUInt16LE(2), 'ICONDIR type').toBe(1);
    expect(buffer.readUInt16LE(4), 'ICONDIR count').toBe(ICON_SIZES.length);
    const frames = readIcoFrames(buffer);
    console.log(
      '[app-icon] ICO 帧 =',
      JSON.stringify(frames.map((frame) => ({ size: frame.width, bpp: frame.bitCount, bytes: frame.bytes }))),
    );
    expect(frames.map((frame) => frame.width).sort((a, b) => a - b)).toEqual(ICON_SIZES);
    expect(frames.every((frame) => frame.width === frame.height && frame.bitCount === 32)).toBe(true);

    const frame = frames.find((entry) => entry.width === 32);
    expect(frame, 'ICO 必须含 32 帧').toBeDefined();
    const decoded = decodeBmp32Frame(buffer, frame as IcoFrame);
    for (const [x, y] of [
      [0, 0],
      [31, 0],
      [0, 31],
      [31, 31],
    ]) {
      const alpha = decoded.rgba[(y * 32 + x) * 4 + 3];
      expect(alpha, `32 帧四角必须透明：(x=${x}, y=${y})`).toBe(0);
    }

    let accent = 0;
    let background = 0;
    let nearWhite = 0;
    for (let index = 0; index < 32 * 32; index += 1) {
      const r = decoded.rgba[index * 4];
      const g = decoded.rgba[index * 4 + 1];
      const b = decoded.rgba[index * 4 + 2];
      const a = decoded.rgba[index * 4 + 3];
      if (a === 0) continue;
      const isAccent = Math.abs(r - 0x38) <= 8 && Math.abs(g - 0xbd) <= 8 && Math.abs(b - 0xf8) <= 8;
      const isBackground = Math.abs(r - 0x0f) <= 6 && Math.abs(g - 0x17) <= 6 && Math.abs(b - 0x2a) <= 6;
      if (isAccent) accent += 1;
      if (isBackground) background += 1;
      if (r > 240 && g > 240 && b > 240) nearWhite += 1;
    }
    console.log('[app-icon] 32 帧像素计数 =', JSON.stringify({ accent, background, nearWhite }));
    expect(accent, '32 帧必须有 accent 像素（不是 Flutter 默认 logo）').toBeGreaterThan(0);
    expect(background, '32 帧必须有深色底像素').toBeGreaterThan(0);
    expect(nearWhite, '不得出现成片近白像素（白底/白角）').toBe(0);
  });

  it('四张 PNG 的 IHDR 宽高正确', () => {
    for (const size of ICON_SIZES) {
      const file = path.join(BRAND_DIR, `alias-agent-icon-${size}.png`);
      const buffer = fs.readFileSync(file);
      const actual = readPngSize(buffer);
      console.log(`[app-icon] PNG ${size} =`, JSON.stringify({ ...actual, bytes: buffer.length }));
      expect(actual).toEqual({ width: size, height: size });
    }
  });

  it('favicon 与源 SVG 逐字节一致，index.html 有 rel="icon" link', () => {
    const source = fs.readFileSync(path.join(BRAND_DIR, 'alias-agent-icon.svg'));
    const favicon = fs.readFileSync(path.join(WEB_ROOT, 'public', 'favicon.svg'));
    expect(favicon.equals(source), 'web/public/favicon.svg 必须与 assets/brand 的源 SVG 逐字节相同').toBe(
      true,
    );
    const html = fs.readFileSync(path.join(WEB_ROOT, 'index.html'), 'utf8');
    console.log(
      '[app-icon] index.html link =',
      JSON.stringify({ relIcon: /rel="icon"/.test(html), href: html.includes('/favicon.svg') }),
    );
    expect(html).toMatch(/rel="icon"/);
    expect(html).toContain('/favicon.svg');
  });
});
