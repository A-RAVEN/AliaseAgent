// 单聊发送纯逻辑（change `improve-chat-tool-experience` 4.1）：
// 缺工具失败解析、模板缺工具计算、Enter / Shift+Enter / 输入法判据。
import { describe, expect, it } from 'vitest';

import {
  missingTemplateTools,
  parseSendFailure,
  shouldSendOnEnter,
} from './send';

describe('parseSendFailure', () => {
  it('解析 core 的「未知工具 + 模板」错误，保留原文与工具清单', () => {
    const raw =
      '[ -32603 ] agent.send 失败：未知工具：browser_click、browser_type（模板 "general"）：' +
      '不在 ToolCatalog 中。不会静默丢弃；请修正模板的工具清单。';
    const failure = parseSendFailure(raw, 'fallback');
    console.log('[量] parseSendFailure', failure);
    expect(failure.templateName).toBe('general');
    expect(failure.missingTools).toEqual(['browser_click', 'browser_type']);
    expect(failure.message).toBe(raw);
  });

  it('没有模板名时用当前模板兜底；普通失败不冒充缺工具', () => {
    const failure = parseSendFailure('[ -32602 ] 模板切换失败', 'general');
    expect(failure.templateName).toBe('general');
    expect(failure.missingTools).toEqual([]);
  });

  it('没有模板上下文也不丢原文', () => {
    const raw = '实例正忙：上一条消息尚未结束';
    const failure = parseSendFailure(raw);
    expect(failure.templateName).toBeNull();
    expect(failure.missingTools).toEqual([]);
    expect(failure.message).toBe(raw);
  });
});

describe('missingTemplateTools', () => {
  it('按工具目录算缺失（保序、忽略空名）', () => {
    const missing = missingTemplateTools(
      ['read_file', 'browser_click', 'browser_type', ''],
      ['read_file', 'run_command'],
    );
    console.log('[量] missingTemplateTools', missing);
    expect(missing).toEqual(['browser_click', 'browser_type']);
  });

  it('工具目录未加载（空）时不误报模板缺全部工具', () => {
    expect(missingTemplateTools(['a', 'b'], [])).toEqual([]);
    expect(missingTemplateTools(['a', 'b'], null)).toEqual([]);
  });
});

describe('shouldSendOnEnter', () => {
  it('普通 Enter 发送；Shift+Enter 换行', () => {
    expect(shouldSendOnEnter({ key: 'Enter', shiftKey: false })).toBe(true);
    expect(shouldSendOnEnter({ key: 'Enter', shiftKey: true })).toBe(false);
    expect(shouldSendOnEnter({ key: 'a', shiftKey: false })).toBe(false);
  });

  it('输入法组词确认不发送（isComposing / keyCode 229 两种形态）', () => {
    expect(
      shouldSendOnEnter({ key: 'Enter', shiftKey: false, nativeEvent: { isComposing: true } }),
    ).toBe(false);
    expect(
      shouldSendOnEnter({ key: 'Enter', shiftKey: false, isComposing: true }),
    ).toBe(false);
    expect(
      shouldSendOnEnter({
        key: 'Enter',
        shiftKey: false,
        nativeEvent: { isComposing: false, keyCode: 229 },
      }),
    ).toBe(false);
  });

  it('合成结束后同一次 Enter 才发送', () => {
    expect(
      shouldSendOnEnter({ key: 'Enter', shiftKey: false, nativeEvent: { isComposing: false } }),
    ).toBe(true);
  });
});
