// @vitest-environment jsdom
// 输入区交互（change `improve-chat-tool-experience` 4.1 / 4.2）：
//   - 发送未被确认前不丢草稿与附件；迟到回执（含跨会话）不覆盖新输入；
//   - 失败保留草稿 + 原因 + 重试；模板缺工具给「换模板 / 编辑模板」；
//   - Enter 发送 / Shift+Enter 换行 / 输入法组词确认不发送；
//   - 运行中的停止与「停止中…」状态、停止失败原因。
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';

import { Composer } from './Composer';
import type { SendOutcome } from '../chat/send';

afterEach(cleanup);

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (error: unknown) => void;
  const promise = new Promise<T>((done, fail) => {
    resolve = done;
    reject = fail;
  });
  return { promise, resolve, reject };
}

function pngFile(name = 'dot.png'): File {
  return new File(['not-a-real-png-but-a-blob'], name, { type: 'image/png' });
}

async function addPendingImage(name = 'dot.png') {
  const input = screen.getByTestId('image-input');
  fireEvent.change(input, { target: { files: [pngFile(name)] } });
  return screen.findByTestId('pending-image');
}

/** 明确带 `isComposing=true` 的 Enter（jsdom 的构造参数不一定落这个只读属性）。 */
function pressComposingEnter(element: Element) {
  const event = new KeyboardEvent('keydown', {
    key: 'Enter',
    bubbles: true,
    cancelable: true,
  });
  Object.defineProperty(event, 'isComposing', { value: true });
  fireEvent(element, event);
}

describe('Composer：发送手势与输入法', () => {
  it('展开编辑器可用 Enter 换行，收起后保留原稿', () => {
    const onSend = vi.fn();
    render(<Composer disabled={false} onSend={onSend} />);
    const editor = screen.getByTestId('composer') as HTMLTextAreaElement;
    fireEvent.click(screen.getByRole('button', { name: '展开编辑器' }));
    expect(editor.rows).toBe(8);
    const draft = Array.from({ length: 8 }, (_, index) => `第${index + 1}行`).join('\n');
    fireEvent.change(editor, { target: { value: draft } });
    fireEvent.keyDown(editor, { key: 'Enter' });
    expect(onSend).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole('button', { name: '收起编辑器' }));
    expect(editor.rows).toBe(1);
    expect(editor.value).toBe(draft);
  });
  it('Enter 只发送一次；Shift+Enter 不发送', async () => {
    const onSend = vi.fn(() => ({ ok: true }) as SendOutcome);
    render(<Composer disabled={false} onSend={onSend} />);
    const composer = screen.getByTestId('composer') as HTMLTextAreaElement;

    fireEvent.change(composer, { target: { value: '第一句' } });
    fireEvent.keyDown(composer, { key: 'Enter', shiftKey: false });
    await waitFor(() => expect(onSend).toHaveBeenCalledTimes(1));
    console.log('[量] Enter 调用 onSend 次数', onSend.mock.calls.length);
    // 发送态未解除前的第二个 Enter 不得再发一次。
    fireEvent.keyDown(composer, { key: 'Enter', shiftKey: false });
    expect(onSend).toHaveBeenCalledTimes(1);

    fireEvent.keyDown(composer, { key: 'Enter', shiftKey: true });
    expect(onSend).toHaveBeenCalledTimes(1);
  });

  it('输入法组词中的 Enter 不发送；组词结束后同一次 Enter 才发送', async () => {
    const onSend = vi.fn(() => ({ ok: true }) as SendOutcome);
    render(<Composer disabled={false} onSend={onSend} />);
    const composer = screen.getByTestId('composer') as HTMLTextAreaElement;
    fireEvent.change(composer, { target: { value: '中文' } });

    pressComposingEnter(composer);
    await Promise.resolve();
    expect(onSend).not.toHaveBeenCalled();

    fireEvent.keyDown(composer, { key: 'Enter' });
    await waitFor(() => expect(onSend).toHaveBeenCalledTimes(1));
    console.log('[量] 组词确认后 onSend 次数', onSend.mock.calls.length);
  });
});

describe('Composer：图片输入预检', () => {
  it('能力待确认可重查，换模板后保留并发送原文字和附件', async () => {
    const onSend = vi.fn();
    const onRefreshImageCapability = vi.fn();
    const props = { disabled: false, onSend, onRefreshImageCapability };
    const { rerender } = render(<Composer {...props} imagesSupported={null} />);
    const editor = screen.getByTestId('composer') as HTMLTextAreaElement;
    fireEvent.change(editor, { target: { value: '原稿' } });
    await addPendingImage();
    fireEvent.keyDown(editor, { key: 'Enter' });
    expect(onSend).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole('button', { name: '重新查询' }));
    expect(onRefreshImageCapability).toHaveBeenCalledOnce();

    rerender(<Composer {...props} imagesSupported={false} />);
    expect(screen.getByTestId('image-preflight').textContent).toContain('只能接收文字');
    expect((screen.getByTestId('send') as HTMLButtonElement).disabled).toBe(true);
    rerender(<Composer {...props} imagesSupported={true} />);
    expect(screen.queryByTestId('image-preflight')).toBeNull();
    fireEvent.click(screen.getByTestId('send'));
    await waitFor(() => expect(onSend).toHaveBeenCalledWith('原稿', [
      expect.objectContaining({ name: 'dot.png' }),
    ], true));
  });

  it('只有明确选择文字替代才把原附件交给核心生成替代块', async () => {
    const onSend = vi.fn();
    render(<Composer disabled={false} onSend={onSend} imagesSupported={false} />);
    await addPendingImage();
    fireEvent.click(screen.getByTestId('send'));
    expect(onSend).not.toHaveBeenCalled();
    fireEvent.click(screen.getByTestId('send-text-fallback'));
    await waitFor(() => expect(onSend).toHaveBeenCalledWith('', [
      expect.objectContaining({ name: 'dot.png' }),
    ], false));
  });
});

describe('Composer：草稿与附件只在确认接收后清理', () => {
  it('发送中仍保留原文；用户改写后，迟到的成功回执不覆盖新输入', async () => {
    const pending = deferred<SendOutcome>();
    const onSend = vi.fn(() => pending.promise);
    render(<Composer disabled={false} onSend={onSend} sessionId="s-1" />);
    const composer = screen.getByTestId('composer') as HTMLTextAreaElement;

    fireEvent.change(composer, { target: { value: '原稿' } });
    fireEvent.click(screen.getByTestId('send'));
    await waitFor(() => expect(onSend).toHaveBeenCalledTimes(1));
    expect(composer.value).toBe('原稿');

    fireEvent.change(composer, { target: { value: '用户新输入' } });
    pending.resolve({ ok: true });
    await waitFor(() => expect(composer.value).toBe('用户新输入'));
    console.log('[量] 迟到成功后输入框', composer.value);
  });

  it('发送被拒：保留原文与图片，显示原因并允许重试', async () => {
    const failure = {
      message: '[ -32602 ] agent.send 失败：模板不可用',
      templateName: 'general',
      missingTools: [],
    };
    const onSend = vi
      .fn()
      .mockResolvedValueOnce({ ok: false, failure } satisfies SendOutcome)
      .mockResolvedValueOnce({ ok: true } satisfies SendOutcome);
    render(<Composer disabled={false} onSend={onSend} />);
    const composer = screen.getByTestId('composer') as HTMLTextAreaElement;

    await addPendingImage('保留.png');
    fireEvent.change(composer, { target: { value: '别丢我' } });
    fireEvent.click(screen.getByTestId('send'));

    await waitFor(() => expect(screen.getByTestId('send-failure')).toBeTruthy());
    expect(composer.value).toBe('别丢我');
    expect(screen.getByTestId('pending-image')).toBeTruthy();
    expect(screen.getByTestId('send-failure').textContent).toContain('模板不可用');
    console.log('[量] 失败后草稿 / 图片', {
      value: composer.value,
      images: screen.getAllByTestId('pending-image').length,
    });

    fireEvent.click(screen.getByTestId('send-retry'));
    await waitFor(() => expect(onSend).toHaveBeenCalledTimes(2));
    await waitFor(() => expect(composer.value).toBe(''));
    expect(screen.queryByTestId('pending-image')).toBeNull();
  });

  it('跨会话的迟到失败不覆盖新会话的输入', async () => {
    const pending = deferred<SendOutcome>();
    const onSend = vi.fn(() => pending.promise);
    const view = render(
      <Composer disabled={false} onSend={onSend} sessionId="s-1" />,
    );
    fireEvent.change(screen.getByTestId('composer'), { target: { value: '旧会话原稿' } });
    fireEvent.click(screen.getByTestId('send'));
    await waitFor(() => expect(onSend).toHaveBeenCalledTimes(1));

    view.rerender(<Composer disabled={false} onSend={onSend} sessionId="s-2" />);
    const composer = screen.getByTestId('composer') as HTMLTextAreaElement;
    await waitFor(() => expect(composer.value).toBe(''));
    fireEvent.change(composer, { target: { value: '新会话输入' } });

    pending.resolve({
      ok: false,
      failure: { message: '旧会话失败', templateName: 'general', missingTools: [] },
    });
    await Promise.resolve();
    await Promise.resolve();
    expect(composer.value).toBe('新会话输入');
    expect(screen.queryByTestId('send-failure')).toBeNull();
    console.log('[量] 跨会话迟到失败后输入框', composer.value);

    // 切回原会话：失败按原会话的提交快照落回草稿，不串到新会话。
    view.rerender(<Composer disabled={false} onSend={onSend} sessionId="s-1" />);
    await waitFor(() => expect(composer.value).toBe('旧会话原稿'));
    expect(screen.getByTestId('send-failure').textContent).toContain('旧会话失败');
  });
});

describe('Composer：模板缺工具与停止状态', () => {
  it('选模板时就提示缺失工具，并提供换模板 / 编辑模板入口', () => {
    const onEditTemplate = vi.fn();
    render(
      <Composer
        disabled={false}
        onSend={() => ({ ok: true } as SendOutcome)}
        sessionSelected
        templates={['general', 'fallback']}
        currentAgentType="general"
        onSwitchTemplate={() => {}}
        templateTools={['read_file', 'browser_click', 'browser_type']}
        availableTools={['read_file']}
        onEditTemplate={onEditTemplate}
      />,
    );
    const warning = screen.getByTestId('template-tool-warning');
    expect(warning.textContent).toContain('browser_click');
    expect(warning.textContent).toContain('browser_type');
    fireEvent.click(screen.getByTestId('template-edit-entry'));
    expect(onEditTemplate).toHaveBeenCalledTimes(1);
    fireEvent.click(screen.getByTestId('template-switch-focus'));
    expect(document.activeElement).toBe(screen.getByTestId('composer-template-select'));
    console.log('[量] 模板缺失提示', warning.textContent);
  });

  it('模板预检与发送失败指向同一模板时只保留一份工具清单与一组修正入口', () => {
    const onEditTemplate = vi.fn();
    const failure = {
      message:
        'agent.send 失败：未知工具：browser_click、browser_type（模板 "general"）：不在 ToolCatalog 中。',
      templateName: 'general',
      missingTools: ['browser_click', 'browser_type'],
    };
    render(
      <Composer
        disabled={false}
        onSend={() => ({ ok: true } as SendOutcome)}
        sessionSelected
        templates={['general', 'fallback']}
        currentAgentType="general"
        onSwitchTemplate={() => {}}
        templateTools={['read_file', 'browser_click', 'browser_type']}
        availableTools={['read_file']}
        onEditTemplate={onEditTemplate}
        sendFailure={failure}
      />,
    );
    const warnings = screen.getAllByTestId('template-tool-warning');
    const failures = screen.getAllByTestId('send-failure');
    console.log('[量] 合并后的引导', {
      warnings: warnings.length,
      failures: failures.length,
      warningText: warnings[0]?.textContent,
    });
    expect(warnings).toHaveLength(1);
    expect(failures).toHaveLength(1);
    // 模板名 / 工具名只出现一次；没有第二份「原始错误」把同样内容再贴一遍。
    expect(screen.getAllByText(/browser_click/)).toHaveLength(1);
    expect(screen.getAllByText(/browser_type/)).toHaveLength(1);
    expect(screen.queryByText(/原始错误/)).toBeNull();
    // 预检与失败共用一个「换模板 / 编辑模板 / 重试」按钮组。
    expect(screen.getAllByRole('button', { name: '换模板' })).toHaveLength(1);
    expect(screen.getAllByRole('button', { name: '编辑模板' })).toHaveLength(1);
    expect(screen.getAllByRole('button', { name: '重试' })).toHaveLength(1);
    expect(failures[0].getAttribute('data-guidance-merged')).toBe('true');
  });

  it('发送失败若解析出缺失工具，显示模板名与工具名并给修正入口', async () => {
    const onEditTemplate = vi.fn();
    render(
      <Composer
        disabled={false}
        onSend={() =>
          ({
            ok: false,
            failure: {
              message: '未知工具：browser_click',
              templateName: 'general',
              missingTools: ['browser_click'],
            },
          }) satisfies SendOutcome}
        sessionSelected
        templates={['general', 'fallback']}
        currentAgentType="general"
        onSwitchTemplate={() => {}}
        onEditTemplate={onEditTemplate}
      />,
    );
    fireEvent.change(screen.getByTestId('composer'), { target: { value: '发不出去' } });
    fireEvent.click(screen.getByTestId('send'));
    const failure = await screen.findByTestId('send-failure');
    expect(failure.textContent).toContain('general');
    expect(failure.textContent).toContain('browser_click');
    fireEvent.click(screen.getByTestId('send-failure-edit-template'));
    expect(onEditTemplate).toHaveBeenCalledTimes(1);
    console.log('[量] 发送失败提示', failure.textContent);
  });

  it('双击发送的第二击不能取消刚开始的请求，随后单击仍可以停止', async () => {
    const onSend = vi.fn(() => ({ ok: true } as SendOutcome));
    const onStop = vi.fn();
    const props = { disabled: false, onSend, onStop };
    const view = render(<Composer {...props} />);
    fireEvent.change(screen.getByTestId('composer'), { target: { value: '开始' } });
    fireEvent.click(screen.getByTestId('send'), { detail: 1 });
    await waitFor(() => expect(onSend).toHaveBeenCalledTimes(1));
    view.rerender(<Composer {...props} running />);
    const stop = screen.getByTestId('composer-stop');
    fireEvent.click(stop, { detail: 2 });
    expect(onStop).not.toHaveBeenCalled();
    fireEvent.click(stop, { detail: 1 });
    expect(onStop).toHaveBeenCalledTimes(1);
  });

  it('运行中显示停止；停止中禁用并显示进度；停止失败显示原因且可重试', () => {
    const onStop = vi.fn();
    const view = render(
      <Composer
        disabled={false}
        onSend={() => ({ ok: true } as SendOutcome)}
        running
        onStop={onStop}
      />,
    );
    fireEvent.click(screen.getByTestId('composer-stop'));
    expect(onStop).toHaveBeenCalledTimes(1);

    view.rerender(
      <Composer
        disabled={false}
        onSend={() => ({ ok: true } as SendOutcome)}
        running
        stopping
        onStop={onStop}
      />,
    );
    const stopping = screen.getByTestId('composer-stop') as HTMLButtonElement;
    expect(stopping.textContent).toContain('停止中…');
    expect(stopping.disabled).toBe(true);

    view.rerender(
      <Composer
        disabled={false}
        onSend={() => ({ ok: true } as SendOutcome)}
        running
        stopError="核心没有响应"
        onStop={onStop}
      />,
    );
    expect(screen.getByTestId('composer-stop').textContent).toContain('重试停止');
    expect(screen.getByTestId('stop-error').textContent).toContain('核心没有响应');
    fireEvent.click(screen.getByTestId('composer-stop'));
    expect(onStop).toHaveBeenCalledTimes(2);
    console.log('[量] 停止态按钮', screen.getByTestId('composer-stop').textContent);

    view.rerender(
      <Composer
        disabled={false}
        onSend={() => ({ ok: true } as SendOutcome)}
        cancelled
        onStop={onStop}
      />,
    );
    expect(screen.getByTestId('cancelled-notice').textContent).toContain('已停止本轮');
  });
});
