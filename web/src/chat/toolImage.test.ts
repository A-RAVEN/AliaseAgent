// 工具结果图片的受控读取参数 / MIME 白名单 / 错误文本
// （change `improve-chat-tool-experience` 3.3 / design D4）。
import { describe, expect, it } from 'vitest';

import type { ToolCardModel } from './model';
import {
  toolImageDataUrl,
  toolImageErrorMessage,
  toolImageParams,
  toolImageResultError,
} from './toolImage';

function card(overrides: Partial<ToolCardModel> = {}): ToolCardModel {
  return {
    id: 'tool-1',
    toolName: 'read_image',
    input: { path: '/workspace/secret.png' },
    inputAvailable: true,
    status: 'done',
    result: '图片已读取',
    resultPreview: '图片已读取',
    resultSections: [],
    hunks: [],
    hunksOmitted: null,
    imagePath: '/workspace/secret.png',
    sessionId: 's1',
    ...overrides,
  };
}

describe('受控图片参数：只带身份，不把路径交给页面', () => {
  it('单聊带 sessionId + toolCallId；绝不出现 path / imagePath 参数', () => {
    const params = toolImageParams(card());
    expect(params).toEqual({ sessionId: 's1', toolCallId: 'tool-1' });
    expect(JSON.stringify(params)).not.toContain('/workspace');
  });

  it('群成员带 memberId；缺会话 / 缺图片结果时不给参数', () => {
    expect(toolImageParams(card({ groupId: 'g1', memberId: 'm1' }))).toEqual({
      sessionId: 's1',
      toolCallId: 'tool-1',
      memberId: 'm1',
    });
    expect(toolImageParams(card({ sessionId: undefined }))).toBeNull();
    expect(toolImageParams(card({ imagePath: null }))).toBeNull();
  });
});

describe('data URL：MIME 白名单与错误可归因', () => {
  it('只接受 PNG/JPEG/GIF/WebP；SVG/未知类型拒绝', () => {
    expect(toolImageDataUrl({ mediaType: 'image/png', base64: 'QUJD' })).toBe(
      'data:image/png;base64,QUJD',
    );
    expect(toolImageDataUrl({ mediaType: 'image/jpeg', base64: 'QUJD' })).not.toBeNull();
    expect(toolImageDataUrl({ mediaType: 'image/svg+xml', base64: 'QUJD' })).toBeNull();
    expect(toolImageDataUrl({ mediaType: 'text/html', base64: 'QUJD' })).toBeNull();
    expect(toolImageDataUrl({ mediaType: 'image/png', base64: '' })).toBeNull();
  });

  it('成功载荷缺内容 → 可归因错误', () => {
    expect(toolImageResultError({ mediaType: 'image/png' })).toContain('没有可显示的内容');
    expect(toolImageResultError({ mediaType: 'image/svg+xml', base64: 'x' })).toContain(
      '不在 PNG/JPEG/GIF/WebP 白名单',
    );
    expect(toolImageResultError({ mediaType: 'image/png', base64: 'x' })).toBeNull();
    expect(toolImageErrorMessage(new Error('图片已丢失'))).toBe('图片已丢失');
    expect(toolImageErrorMessage(undefined)).toContain('没有错误文本');
  });
});
