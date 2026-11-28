// 程序图标的纯逻辑（change `gui-polish-batch` design D5 / 任务 5.1）。
//
// 图标 = 产品自己的 identicon 语言：同一 FNV-1a、同一 15 位掩码、同一镜像、同一取色；
// 种子是原样字符串 `'Alias Agent'`。几何/颜色全部取自 `tokens.ts`，这里不写裸 hex、
// 不发明数字。输出是**确定性 SVG 字符串**（无时间戳、无随机），既做 web favicon 的源，
// 也是 `scripts/generate_app_icon.mjs` 生成 PNG/ICO 的 oracle。
import {
  IDENTICON_GRID_SIZE,
  identicon,
  type IdenticonModel,
} from '../avatars/identicon';
import { appIconBackground, avatarTints, radii, spacingScale } from '../tokens';

/** 图标种子：原样字符串（不 trim、不改大小写），与 `identicon` 同一口径。 */
export const APP_ICON_SEED = 'Alias Agent';

/** 48×48 设计画布（design D5 定的设计尺寸；PNG/ICO 由它等比缩放）。 */
export const APP_ICON_CANVAS = 48;

/** 网格边长 5（与身份图案同一网格）。 */
export const APP_ICON_GRID_SIZE = IDENTICON_GRID_SIZE;

/** 网格内容区四周内缩 = `spacingScale[1]`（8）。 */
export const APP_ICON_INSET = spacingScale[1];

/** 内容区每格边长：32 / 5 = 6.4（固定整数画布与网格推导，不是手写小数）。 */
export const APP_ICON_CELL = (APP_ICON_CANVAS - APP_ICON_INSET * 2) / APP_ICON_GRID_SIZE;

/** 圆角底半径 = `radii.panel`（48 画布上的 12）。 */
export const APP_ICON_RADIUS = radii.panel;

/** 圆角底颜色（用户拍板的图标深色底）。 */
export const APP_ICON_BACKGROUND = appIconBackground;

/** 三档填色（与身份图案共用；本种子取第 0 档 = 产品 accent）。 */
export const APP_ICON_FILLS = avatarTints;

export interface AppIconModel extends IdenticonModel {
  /** 设计画布边长（48）。 */
  canvas: number;
  /** 网格内容区四周内缩。 */
  inset: number;
  /** 圆角半径。 */
  radius: number;
  /** 单格边长。 */
  cell: number;
  /** 圆角底颜色。 */
  background: string;
  /** 填充色（按 colorIndex 取档）。 */
  fill: string;
}

/** 种子 → 图标模型（复用 `identicon` 的哈希/掩码/镜像/取色，不另写一套）。 */
export function appIconModel(seed: string = APP_ICON_SEED): AppIconModel {
  const base = identicon(seed);
  return {
    seed: base.seed,
    hash: base.hash,
    colorIndex: base.colorIndex,
    cells: base.cells,
    grid: base.grid,
    canvas: APP_ICON_CANVAS,
    inset: APP_ICON_INSET,
    radius: APP_ICON_RADIUS,
    cell: APP_ICON_CELL,
    background: APP_ICON_BACKGROUND,
    fill: APP_ICON_FILLS[base.colorIndex],
  };
}

/** 去掉浮点尾差（6.4 / 14.4 / 20.8 … 固定成短文本，保证 SVG 逐字节稳定）。 */
function formatNumber(value: number): string {
  return String(Number(value.toFixed(4)));
}

/** 图标模型 → 确定性 SVG 字符串（生成器按同一格式写 `assets/brand/alias-agent-icon.svg`）。 */
export function appIconSvg(model: AppIconModel = appIconModel()): string {
  const lines: string[] = [
    `<svg xmlns="http://www.w3.org/2000/svg" width="${model.canvas}" height="${model.canvas}" ` +
      `viewBox="0 0 ${model.canvas} ${model.canvas}">`,
    `  <rect x="0" y="0" width="${model.canvas}" height="${model.canvas}" ` +
      `rx="${model.radius}" fill="${model.background}"/>`,
  ];
  for (let row = 0; row < model.grid.length; row += 1) {
    for (let column = 0; column < model.grid[row].length; column += 1) {
      if (!model.grid[row][column]) continue;
      const x = model.inset + column * model.cell;
      const y = model.inset + row * model.cell;
      lines.push(
        `  <rect x="${formatNumber(x)}" y="${formatNumber(y)}" ` +
          `width="${formatNumber(model.cell)}" height="${formatNumber(model.cell)}" ` +
          `fill="${model.fill}"/>`,
      );
    }
  }
  lines.push('</svg>');
  return `${lines.join('\n')}\n`;
}
