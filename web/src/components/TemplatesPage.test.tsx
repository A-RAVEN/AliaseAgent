// @vitest-environment jsdom
// 模板编辑器：Codex provider 下恢复工具勾选控件（change `add-external-harness-agent`
// 任务 14.5）。判据：控件真实渲染、勾选进入 `template.save` payload、页面上不再出现
// 「工具不适用」的旧口径。
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';

import { TemplatesPage } from './TemplatesPage';
import type { CoreClient } from '../protocol';

function fakeClient() {
  const requests: { method: string; params: unknown }[] = [];
  const client = {
    request: vi.fn(async (method: string, params?: unknown) => {
      requests.push({ method, params });
      if (method === 'template.list') {
        return {
          templates: [],
          tools: ['read_file', 'list_dir', 'run_command'],
          providers: ['codex-local'],
          defaultTools: [],
          thinkingEfforts: ['low', 'high', 'ultra'],
          allowedModalities: ['text', 'image'],
          effectiveNote: '只有推理强度从下一条消息起生效。',
        };
      }
      if (method === 'config.get') {
        return {
          providers: {
            'codex-local': {
              kind: 'codex',
              models: [
                {
                  id: 'gpt-6.2-sol',
                  display_name: 'GPT 6.2 Sol',
                  supported_reasoning_levels: [
                    { effort: 'low' },
                    { effort: 'ultra' },
                  ],
                  default_reasoning_effort: 'ultra',
                },
              ],
            },
          },
        };
      }
      return {};
    }),
  };
  return { client: client as unknown as CoreClient, requests };
}

describe('模板编辑器：Codex provider 的工具勾选（任务 14.5）', () => {
  it('Codex provider 下渲染工具勾选控件，勾选进入 template.save payload', async () => {
    const { client, requests } = fakeClient();
    render(<TemplatesPage client={client} onClose={() => {}} onChanged={() => {}} />);

    fireEvent.click(await screen.findByTestId('template-add'));
    // Codex provider 的工具面与内置同语义：控件必须在（旧版在这里隐藏）。
    expect(screen.getByTestId('template-form-tools')).toBeTruthy();
    expect(screen.queryByText(/工具、输入模态、上下文窗口与压缩参数对 Codex provider 不适用/)).toBeNull();

    fireEvent.change(screen.getByTestId('template-form-name'), {
      target: { value: 'codex-writer' },
    });
    fireEvent.change(screen.getByTestId('template-form-model'), {
      target: { value: 'gpt-6.2-sol' },
    });
    fireEvent.click(screen.getByTestId('template-tool-read_file'));
    fireEvent.click(screen.getByTestId('template-form-save'));

    await waitFor(() => {
      expect(requests.some((entry) => entry.method === 'template.save')).toBe(true);
    });
    const save = requests.find((entry) => entry.method === 'template.save')!;
    const payload = save.params as Record<string, unknown>;
    console.log('[量] template.save payload', payload);
    expect(payload.provider).toBe('codex-local');
    expect(payload.model).toBe('gpt-6.2-sol');
    expect(payload.tools).toEqual(['read_file']);
    expect(payload).not.toHaveProperty('kind');
  });
});
