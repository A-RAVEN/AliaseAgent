// 浏览器「看页面」浮窗的纯逻辑单测（change `browser-headless-panel` 任务 6.4）。
//
// vitest 跑 node 环境（无 DOM）：这里只测规则与轮询时序；真实渲染（折叠 24px、
// 浮窗画面、群成员参数）在 `e2e/layout.mjs` 的 headless Edge 里量。
import { describe, expect, it, vi } from 'vitest';

import type { ToolCardModel } from '../chat/model';
import {
  applyScreenshotFailure,
  applyScreenshotSuccess,
  browserScreenshotParams,
  BrowserScreenshotPoller,
  emptyBrowserScreenshotState,
  isBrowserTool,
  kFallbackScreenshotIntervalMs,
  kMinScreenshotIntervalMs,
  normalizeScreenshotIntervalMs,
  screenshotDataUrl,
  screenshotResultError,
  type BrowserScreenshotState,
} from './panel';

function card(patch: Partial<ToolCardModel>): ToolCardModel {
  return {
    id: 't1',
    toolName: 'browser_navigate',
    input: {},
    inputAvailable: true,
    status: 'done',
    result: null,
    resultPreview: null,
    resultSections: [],
    hunks: [],
    hunksOmitted: null,
    imagePath: null,
    ...patch,
  };
}

/** 让已 resolve 的 promise 链跑完（不依赖真实定时器）。 */
function flush(): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, 0));
}

describe('入口判定：只有 browser_* 工具卡有「看页面」', () => {
  it('四个浏览器工具都有入口；非浏览器卡没有（哪怕带了 sessionId）', () => {
    for (const name of [
      'browser_navigate',
      'browser_click',
      'browser_type',
      'browser_snapshot',
    ]) {
      expect(isBrowserTool(name)).toBe(true);
      expect(browserScreenshotParams(card({ toolName: name, sessionId: 's1' }))).toEqual({
        sessionId: 's1',
      });
    }
    expect(isBrowserTool('read_file')).toBe(false);
    expect(browserScreenshotParams(card({ toolName: 'read_file', sessionId: 's1' }))).toBeNull();
    expect(browserScreenshotParams(card({ toolName: 'web_fetch' }))).toBeNull();
  });

  it('浏览器卡缺 sessionId 时也不给入口（没有路由身份 = 点了会打错会话）', () => {
    expect(browserScreenshotParams(card({ sessionId: undefined }))).toBeNull();
    expect(browserScreenshotParams(card({ sessionId: '' }))).toBeNull();
  });

  it('AliasAgent 应用桥别名与内置同名工具同入口；其他 MCP 服务器拒绝', () => {
    expect(isBrowserTool('mcp:aliasagent/browser_navigate')).toBe(true);
    expect(isBrowserTool('mcp:aliasagent/browser_snapshot')).toBe(true);
    expect(browserScreenshotParams(card({
      toolName: 'mcp:aliasagent/browser_type',
      sessionId: 's-codex',
    }))).toEqual({ sessionId: 's-codex' });
    // 其他 MCP 服务器的同名工具没有本产品的浏览器上下文：不能借用入口。
    expect(isBrowserTool('mcp:other/browser_navigate')).toBe(false);
    expect(browserScreenshotParams(card({
      toolName: 'mcp:other/browser_navigate',
      sessionId: 's-codex',
    }))).toBeNull();
    expect(isBrowserTool('mcp__aliasagent__browser_navigate')).toBe(false);
  });

  it('群成员卡带 sessionId(=组 id) + groupId + memberId；单聊卡只带 sessionId', () => {
    const single = browserScreenshotParams(card({ sessionId: 'single-1' }));
    expect(single).toEqual({ sessionId: 'single-1' });

    const member = browserScreenshotParams(
      card({ sessionId: 'G', groupId: 'G', memberId: 'm1' }),
    );
    expect(member).toEqual({ sessionId: 'G', groupId: 'G', memberId: 'm1' });
    // 路由身份必须能区分两个成员（核心据此构造 G::m1 / G::m2）。
    const other = browserScreenshotParams(
      card({ sessionId: 'G', groupId: 'G', memberId: 'm2' }),
    );
    expect(JSON.stringify(member)).not.toBe(JSON.stringify(other));
    // 半个成员身份无法构造 groupId::memberId 句柄：不给入口（否则会按组 id 截空白页）。
    expect(browserScreenshotParams(card({ sessionId: 'G', groupId: 'G' }))).toBeNull();
    expect(browserScreenshotParams(card({ sessionId: 'G', memberId: 'm1' }))).toBeNull();

    // 外部 Codex 应用桥的成员卡与内置成员卡走同一个实际句柄：组 id + 成员 id。
    const externalMember = browserScreenshotParams(
      card({
        toolName: 'mcp:aliasagent/browser_click',
        sessionId: 'G',
        groupId: 'G',
        memberId: 'm1',
      }),
    );
    expect(externalMember).toEqual({ sessionId: 'G', groupId: 'G', memberId: 'm1' });
  });
});

describe('截图状态：画面 / 错误 / data URL', () => {
  it('成功载荷 → data URL + 元信息，错误清空', () => {
    const state = applyScreenshotSuccess(
      {
        ok: true,
        image: 'QUJD',
        mime: 'image/jpeg',
        width: 640,
        height: 360,
        byteLength: 3,
        url: 'https://example.test/',
        title: '示例',
      },
      123,
    );
    expect(state.image).toBe('data:image/jpeg;base64,QUJD');
    expect(state.error).toBeNull();
    expect(state.byteLength).toBe(3);
    expect(state.url).toBe('https://example.test/');
    expect(state.updatedAt).toBe(123);
  });

  it('缺 image / 缺 mime 时不拼空图；mime 缺省按 jpeg', () => {
    expect(screenshotDataUrl({ ok: true })).toBeNull();
    expect(screenshotDataUrl({ ok: true, image: '' })).toBeNull();
    expect(screenshotDataUrl({ ok: true, image: 'QUJD' })).toBe(
      'data:image/jpeg;base64,QUJD',
    );
  });

  it('失败 → 清掉画面并给可归因错误（不显示上一帧冒充当前页）', () => {
    const state = applyScreenshotFailure(new Error('no live browser session'));
    expect(state.image).toBeNull();
    expect(state.error).toBe('no live browser session');
    expect(state).toEqual({ ...emptyBrowserScreenshotState, error: 'no live browser session' });
    expect(applyScreenshotFailure('字符串错误').error).toBe('字符串错误');
    expect(applyScreenshotFailure(undefined).error).toContain('没有错误文本');
  });

  it('核心 ok:false / 无图像 → 可归因错误文本', () => {
    expect(screenshotResultError(null)).toContain('不是对象');
    expect(screenshotResultError({ ok: false, error: 'no_session' })).toContain('no_session');
    expect(screenshotResultError({ ok: false })).toContain('没有给出原因');
    expect(screenshotResultError({ ok: true })).toContain('没有图像');
    expect(screenshotResultError({ ok: true, image: 'QUJD' })).toBeNull();
  });

  it('轮询间隔归一：缺省/非法 → 1000，低于下限 → 250，合法值原样', () => {
    expect(normalizeScreenshotIntervalMs(null)).toBe(kFallbackScreenshotIntervalMs);
    expect(normalizeScreenshotIntervalMs(undefined)).toBe(1000);
    expect(normalizeScreenshotIntervalMs(0)).toBe(1000);
    expect(normalizeScreenshotIntervalMs(-5)).toBe(1000);
    expect(normalizeScreenshotIntervalMs(Number.NaN)).toBe(1000);
    expect(normalizeScreenshotIntervalMs(10)).toBe(kMinScreenshotIntervalMs);
    expect(normalizeScreenshotIntervalMs(250)).toBe(250);
    expect(normalizeScreenshotIntervalMs(1500)).toBe(1500);
  });
});

describe('BrowserScreenshotPoller：轮询 / 停拉 / 错误态 / 迟到响应作废', () => {
  function harness(requestImpl: (params: { sessionId: string }) => Promise<any>) {
    const timers: Array<{ fn: () => void; ms: number; id: number }> = [];
    const cancelled: number[] = [];
    let nextId = 1;
    const states: BrowserScreenshotState[] = [];
    const request = vi.fn(requestImpl);
    const poller = new BrowserScreenshotPoller({
      intervalMs: 500,
      params: { sessionId: 's1' },
      request,
      onState: (state) => states.push(state),
      schedule: (fn, ms) => {
        const id = nextId++;
        timers.push({ fn, ms, id });
        return id;
      },
      cancel: (id) => cancelled.push(id),
      now: () => 7,
    });
    return { poller, request, states, timers, cancelled };
  }

  it('start 立刻拉一帧，完成后按间隔排下一帧；stop 取消定时器且不再拉', async () => {
    const h = harness(async () => ({ ok: true, image: 'QUJD', url: 'u' }));
    h.poller.start();
    expect(h.request).toHaveBeenCalledTimes(1);
    await flush();
    expect(h.states.at(-1)?.image).toBe('data:image/jpeg;base64,QUJD');
    expect(h.timers).toHaveLength(1);
    expect(h.timers[0].ms).toBe(500);

    h.timers[0].fn();
    await flush();
    expect(h.request).toHaveBeenCalledTimes(2);
    expect(h.timers).toHaveLength(2);

    h.poller.stop();
    expect(h.poller.isRunning).toBe(false);
    expect(h.cancelled).toContain(h.timers[1].id);

    // 停掉之后再触发残留回调也不会发请求（running 已 false）。
    h.timers[1].fn();
    await flush();
    expect(h.request).toHaveBeenCalledTimes(2);
  });

  it('失败（抛错 / ok:false / 无图像）→ 浮窗错误态，不静默空白', async () => {
    const throwing = harness(async () => {
      throw new Error('no live browser session');
    });
    throwing.poller.start();
    await flush();
    expect(throwing.states.at(-1)?.error).toBe('no live browser session');
    expect(throwing.states.at(-1)?.image).toBeNull();
    throwing.poller.stop();

    const failed = harness(async () => ({ ok: false, error: 'no_session' }));
    failed.poller.start();
    await flush();
    expect(failed.states.at(-1)?.error).toContain('no_session');
    expect(failed.states.at(-1)?.image).toBeNull();
    failed.poller.stop();

    const empty = harness(async () => ({ ok: true }));
    empty.poller.start();
    await flush();
    expect(empty.states.at(-1)?.error).toContain('没有图像');
    empty.poller.stop();
  });

  it('stop 之后迟到的响应不上屏（关浮窗即作废在途请求）', async () => {
    let resolveRequest: (value: unknown) => void = () => {};
    const h = harness(
      () => new Promise((resolve) => { resolveRequest = resolve; }),
    );
    h.poller.start();
    expect(h.request).toHaveBeenCalledTimes(1);
    h.poller.stop();
    resolveRequest({ ok: true, image: 'QUJD' });
    await flush();
    expect(h.states).toHaveLength(0);
  });
});
