// 浏览器「看页面」浮窗的**纯逻辑**（change `browser-headless-panel` 任务 6.x）。
//
// 抽成纯模块的原因与别的 web 逻辑一致：vitest 跑 node 环境（没有 DOM / 布局引擎），
// 组件渲染与像素断言在 `e2e/layout.mjs` 的真实 Edge 里量；这里只放可判定的规则：
//   - 哪些工具卡有入口（只有 browser_*，且卡片带会话身份）；
//   - 工具卡 → `browser.screenshot` 的路由参数（群成员带 groupId+memberId）；
//   - 轮询器：按配置间隔拉、关浮窗停拉、失败给可归因错误态、停止后迟到结果不得上屏。
import type { ToolCardModel } from '../chat/model';

/** 浏览器工具的封闭清单（与 `lib/services/tool_bootstrap.dart` 注册的四个名字一致）。 */
export const kBrowserToolNames = [
  'browser_navigate',
  'browser_click',
  'browser_type',
  'browser_snapshot',
] as const;

/**
 * 外部 Codex 经应用桥（MCP server 名固定为 `aliasagent`）调用时，工具名是
 * `mcp:aliasagent/browser_*`（见 `CodexEventTranslator` 的 mcpToolCall 翻译）。
 *
 * 只认**这一个服务器名**：其他 MCP 服务器的同名工具没有本产品的浏览器上下文，
 * 给它们「看页面」会截错实例。外部桥的上下文句柄与内置一致（单聊 = sessionId、
 * 群成员 = `groupId::memberId`），所以路由参数不用另造。
 */
export const kAppBridgeServerName = 'aliasagent';

const kAppBridgeBrowserToolPattern = new RegExp(
  `^mcp:${kAppBridgeServerName}/(browser_navigate|browser_click|browser_type|browser_snapshot)$`,
);

/** 浮窗轮询的兜底间隔（毫秒）：`config.get` 拿不到时的缺省。
 *
 * 与 `AppConfig.kDefaultBrowserScreenshotIntervalMs` 同值；来源是任务 1.1 的无头
 * spike 取舍（1 帧/秒的预览级刷新）。拿到配置时一律用配置值，不用这个数。 */
export const kFallbackScreenshotIntervalMs = 1000;

/** 合法轮询间隔下限（毫秒，与 `AppConfig.kMinBrowserScreenshotIntervalMs` 同值：
 * 约 4 帧/秒的预览下限）。低于它的配置值/兜底值按它取，避免 0/负数把定时器打爆。 */
export const kMinScreenshotIntervalMs = 250;

/**
 * 浏览器工具名归一：内置四名原样返回；AliasAgent 应用桥别名返回裸工具名；
 * 其他名字（含其他 MCP 服务器的 `browser_*`）返回 null。
 */
export function canonicalBrowserToolName(toolName: string): string | null {
  if ((kBrowserToolNames as readonly string[]).includes(toolName)) return toolName;
  const match = kAppBridgeBrowserToolPattern.exec(toolName);
  return match === null ? null : match[1];
}

export function isBrowserTool(toolName: string): boolean {
  return canonicalBrowserToolName(toolName) !== null;
}

/** `browser.screenshot` 的入参（与 web-core-shim delta 的入参形状一致）。 */
export interface BrowserScreenshotParams {
  sessionId: string;
  groupId?: string;
  memberId?: string;
}

/** 截图的成功载荷（与 web-core-shim delta 的八项一致）。 */
export interface BrowserScreenshotResult {
  ok: boolean;
  image?: string;
  mime?: string;
  width?: number;
  height?: number;
  byteLength?: number;
  url?: string;
  title?: string;
  error?: string;
}

/** 浮窗的对外状态（image 是可直接给 `<img src>` 的 data URL）。 */
export interface BrowserScreenshotState {
  image: string | null;
  error: string | null;
  url: string;
  title: string;
  byteLength: number;
  updatedAt: number | null;
}

export const emptyBrowserScreenshotState: BrowserScreenshotState = {
  image: null,
  error: null,
  url: '',
  title: '',
  byteLength: 0,
  updatedAt: null,
};

/**
 * 工具卡 → 截图路由身份；`null` = 不显示「看页面」入口。
 *
 * 只有内置 `browser_*` / AliasAgent 应用桥别名且带非空 `sessionId` 的卡才有入口
 * （其他 MCP 服务与其他工具 MUST NOT 出现入口）。
 * 群成员卡的 `groupId`/`memberId` 原样带上，核心据此构造 `groupId::memberId` 句柄
 * —— 与应用桥执行工具时使用的 `ExternalToolBridge.handle` 是同一个实际句柄。
 */
export function browserScreenshotParams(tool: ToolCardModel): BrowserScreenshotParams | null {
  if (!isBrowserTool(tool.toolName)) return null;
  const sessionId = tool.sessionId ?? '';
  if (sessionId.length === 0) return null;
  const params: BrowserScreenshotParams = { sessionId };
  const groupId = tool.groupId ?? '';
  const memberId = tool.memberId ?? '';
  const hasGroup = groupId.length > 0;
  const hasMember = memberId.length > 0;
  if (hasGroup !== hasMember) {
    // 半个成员身份无法构造成员句柄；按组 id 截会命中组上下文（空白页），宁可没有入口。
    return null;
  }
  if (hasGroup && hasMember) {
    params.groupId = groupId;
    params.memberId = memberId;
  }
  return params;
}

/** `{mime, image}` → data URL；缺图像时 null（不拼一个空图冒充画面）。 */
export function screenshotDataUrl(result: BrowserScreenshotResult): string | null {
  const image = result.image ?? '';
  if (image.length === 0) return null;
  const mime = result.mime && result.mime.length > 0 ? result.mime : 'image/jpeg';
  return `data:${mime};base64,${image}`;
}

/** 任意错误 → 可归因文本（浮窗的错误态直接显示它，不静默空白）。 */
export function screenshotErrorMessage(error: unknown): string {
  if (error instanceof Error && error.message.length > 0) return error.message;
  if (typeof error === 'string' && error.length > 0) return error;
  return '截图请求失败（没有错误文本）';
}

/** 成功载荷 → 新状态（更新画面、清掉旧错误）。 */
export function applyScreenshotSuccess(
  result: BrowserScreenshotResult,
  updatedAt: number,
): BrowserScreenshotState {
  return {
    image: screenshotDataUrl(result),
    error: null,
    url: result.url ?? '',
    title: result.title ?? '',
    byteLength: typeof result.byteLength === 'number' ? result.byteLength : 0,
    updatedAt,
  };
}

/**
 * 失败 → 新状态：**清掉画面**并给出可归因错误。
 *
 * 刻意不保留上一帧画面：截图失败时继续显示旧图会被读成「当前页就是这样」，
 * 等于假装有画面（spec：MUST NOT 静默空白或假装有画面）。
 */
export function applyScreenshotFailure(error: unknown): BrowserScreenshotState {
  return {
    image: null,
    error: screenshotErrorMessage(error),
    url: '',
    title: '',
    byteLength: 0,
    updatedAt: null,
  };
}

/** 把「核心回 ok:false / 非对象」统一成一句可归因错误。 */
export function screenshotResultError(result: BrowserScreenshotResult | null): string | null {
  if (result === null) return '截图响应不是对象';
  if (result.ok !== true) {
    const reason = result.error && result.error.length > 0 ? result.error : '核心没有给出原因';
    return `截图不可用：${reason}`;
  }
  if (screenshotDataUrl(result) === null) return '截图响应没有图像（拒绝显示空白画面）';
  return null;
}

/** 轮询间隔归一：非正数 → 兜底；低于下限 → 下限（避免 0ms 锤 RPC）。 */
export function normalizeScreenshotIntervalMs(value: number | null | undefined): number {
  const raw = typeof value === 'number' && Number.isFinite(value) && value > 0
    ? Math.floor(value)
    : kFallbackScreenshotIntervalMs;
  return Math.max(kMinScreenshotIntervalMs, raw);
}

export interface BrowserScreenshotPollerOptions {
  intervalMs: number;
  params: BrowserScreenshotParams;
  /** 注入的 RPC：返回成功/失败载荷（抛错也按失败处理）。 */
  request: (params: BrowserScreenshotParams) => Promise<BrowserScreenshotResult>;
  onState: (state: BrowserScreenshotState) => void;
  now?: () => number;
  /** 注入定时器（测试用）；默认 setTimeout。 */
  schedule?: (fn: () => void, ms: number) => number;
  /** 注入取消（测试用）；默认 clearTimeout。 */
  cancel?: (handle: number) => void;
}

/**
 * 浮窗轮询器：`start()` 立刻拉一帧，之后每帧**完成后**再按间隔排下一帧（不重叠）；
 * `stop()` 停拉（浮窗关闭即调用），并让在途结果作废（迟到响应不上屏）。
 *
 * 关浮窗 ≠ 关浏览器：这里只停 RPC 轮询，不发任何关闭会话的请求。
 */
export class BrowserScreenshotPoller {
  private readonly options: BrowserScreenshotPollerOptions;
  private readonly now: () => number;
  private readonly schedule: (fn: () => void, ms: number) => number;
  private readonly cancel: (handle: number) => void;
  private timer: number | null = null;
  private running = false;
  private epoch = 0;

  constructor(options: BrowserScreenshotPollerOptions) {
    this.options = options;
    this.now = options.now ?? (() => Date.now());
    this.schedule =
      options.schedule ?? ((fn, ms) => setTimeout(fn, ms) as unknown as number);
    this.cancel = options.cancel ?? ((handle) => clearTimeout(handle));
  }

  get isRunning(): boolean {
    return this.running;
  }

  start(): void {
    if (this.running) return;
    this.running = true;
    this.epoch += 1;
    void this.tick(this.epoch);
  }

  stop(): void {
    this.running = false;
    this.epoch += 1;
    if (this.timer !== null) {
      this.cancel(this.timer);
      this.timer = null;
    }
  }

  /** 主动拉一帧（测试用；与定时链无关，不改变排程）。停止后调用无效。 */
  async pollOnce(): Promise<void> {
    if (!this.running) return;
    await this.tick(this.epoch, /*chain*/ false);
  }

  private arm(epoch: number): void {
    if (!this.running || epoch !== this.epoch) return;
    this.timer = this.schedule(() => {
      this.timer = null;
      void this.tick(epoch);
    }, normalizeScreenshotIntervalMs(this.options.intervalMs));
  }

  private async tick(epoch: number, chain = true): Promise<void> {
    if (!this.running || epoch !== this.epoch) return;
    try {
      const result = await this.options.request(this.options.params);
      if (!this.running || epoch !== this.epoch) return;
      const error = screenshotResultError(result ?? null);
      this.options.onState(
        error === null
          ? applyScreenshotSuccess(result, this.now())
          : applyScreenshotFailure(error),
      );
    } catch (error) {
      if (!this.running || epoch !== this.epoch) return;
      this.options.onState(applyScreenshotFailure(error));
    } finally {
      if (chain) this.arm(epoch);
    }
  }
}
