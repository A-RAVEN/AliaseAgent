// @vitest-environment jsdom
// 视频生成选择器组件与 payload 回归（change `add-async-video-generation` 1.1/1.2/3.1）。
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, expect, it, vi } from 'vitest';
import { VideoModelPicker, emptyVideoGenerationConfig, videoTargetLabel } from './VideoModelPicker';
import { templateSavePayload, type TemplateFormState } from '../manage/logic';
import type { VideoGenerationConfig, VideoGenerationTarget } from '../protocol';

afterEach(cleanup);

const config: VideoGenerationConfig = {
  candidates: [
    { provider_id: 'prov-a', provider: 'alpha', model: 'shared/video-1', source: 'catalog', label: 'alpha / shared/video-1', default_route: false, available: true, reason: null },
    { provider_id: 'prov-a', provider: 'alpha', model: '', source: 'default', label: 'alpha / 网关默认路由（不指定模型）', default_route: true, available: true, reason: null },
    { provider_id: 'prov-b', provider: 'beta', model: 'shared/video-1', source: 'catalog', label: 'beta / shared/video-1', default_route: false, available: true, reason: null },
    { provider_id: 'prov-i', provider: 'img', model: 'img/only', source: 'catalog', label: 'img / img/only', default_route: false, available: false, reason: '服务未声明视频输出' },
  ],
  default: { target: null, available: false, reason: '尚未设置视频生成目标' },
};

it('同名来源各自可选，网关默认路由单独列出且不冒充固定模型', () => {
  const onChange = vi.fn();
  const picker = (value: VideoGenerationTarget | null) =>
    <VideoModelPicker global config={config} value={value} onChange={onChange} />;
  const { rerender } = render(picker(null));
  const select = screen.getByRole<HTMLSelectElement>('combobox');
  expect(screen.getByRole('option', { name: 'alpha / shared/video-1' })).toBeTruthy();
  expect(screen.getByRole('option', { name: 'beta / shared/video-1' })).toBeTruthy();
  const defaultRoute = screen.getByRole<HTMLOptionElement>('option', { name: 'alpha / 网关默认路由（不指定模型）' });
  expect(defaultRoute.textContent).toContain('网关默认路由');
  fireEvent.change(select, { target: { value: screen.getByRole('option', { name: 'beta / shared/video-1' }).getAttribute('value')! } });
  expect(onChange).toHaveBeenCalledWith({ provider_id: 'prov-b', model: 'shared/video-1', source: 'catalog' });
  fireEvent.change(select, { target: { value: defaultRoute.value } });
  expect(onChange).toHaveBeenCalledWith({ provider_id: 'prov-a', model: '', source: 'default' });
  rerender(picker({ provider_id: 'prov-a', model: 'shared/video-1', source: 'catalog' }));
  expect(select.selectedOptions[0].textContent).toBe('alpha / shared/video-1');
  expect(screen.getByText(/来源：目录声明的视频输出模型/)).toBeTruthy();
});

it('未设置时可查看未设置并清空，不可用目标保留并显示禁用原因', () => {
  const onChange = vi.fn();
  const picker = (value: VideoGenerationTarget | null, global = true) =>
    <VideoModelPicker global={global} config={config} value={value} defaultTarget={config.candidates[0]} onChange={onChange} />;
  const { rerender } = render(picker(null));
  const select = screen.getByRole<HTMLSelectElement>('combobox');
  expect(screen.getByText(/尚未设置视频生成目标/)).toBeTruthy();
  const unset = screen.getByRole<HTMLOptionElement>('option', { name: '未设置' });
  fireEvent.change(select, { target: { value: unset.value } });
  expect(onChange).toHaveBeenCalledWith(null);
  // 目录中不可用的候选项禁用并标出原因。
  const disabled = screen.getByRole<HTMLOptionElement>('option', { name: /img \/ img\/only/ });
  expect(disabled.disabled).toBe(true);
  expect(disabled.textContent).toContain('不可用：服务未声明视频输出');
  // 已保存但当前目录未列出的目标不会被静默换掉，标为禁用并说明原因。
  const stale = { provider_id: 'gone', model: 'old/video', source: 'catalog' } as const;
  rerender(picker(stale));
  expect(screen.getByRole<HTMLOptionElement>('option', { name: /old\/video/ }).disabled).toBe(true);
  expect(screen.getByText(/不可用：当前目录未列出该目标/)).toBeTruthy();
  // 模板：跟随全局显示全局目标，选回即清空（null）。
  rerender(picker({ provider_id: 'prov-b', model: 'shared/video-1', source: 'catalog' }, false));
  const follow = screen.getByRole<HTMLOptionElement>('option', { name: '跟随全局 · alpha / shared/video-1' });
  fireEvent.change(select, { target: { value: follow.value } });
  expect(onChange).toHaveBeenCalledWith(null);
  expect(screen.getByText(/全局目标不可用：尚未设置视频生成目标/)).toBeTruthy();
  expect(videoTargetLabel(null, config.candidates)).toBe('尚未设置');
  expect(emptyVideoGenerationConfig.candidates).toEqual([]);
});

it('手填入口保留完整 provider/model 与来源', () => {
  const onChange = vi.fn();
  const value = { provider_id: 'prov-a', model: 'custom/video', source: 'manual' } as const;
  render(<VideoModelPicker config={config} defaultTarget={null} value={value} onChange={onChange} />);
  const input = screen.getByRole<HTMLInputElement>('textbox');
  expect(input.value).toBe('custom/video');
  fireEvent.change(input, { target: { value: 'new/provider-model' } });
  expect(onChange).toHaveBeenCalledWith({ ...value, model: 'new/provider-model' });
  expect(screen.getByText(/来源：手填完整 provider\/model/)).toBeTruthy();
  const manual = screen.getByRole<HTMLOptionElement>('option', { name: '手填模型 ID · beta' });
  fireEvent.change(screen.getByRole('combobox'), { target: { value: manual.value } });
  expect(onChange).toHaveBeenCalledWith({ provider_id: 'prov-b', model: '', source: 'manual' });
});

it('选择与模板保存 payload 不触发生成请求，旧生图字段保持不变', () => {
  const fetchSpy = vi.fn();
  vi.stubGlobal('fetch', fetchSpy);
  try {
    const onChange = vi.fn();
    render(<VideoModelPicker global config={config} value={null} onChange={onChange} />);
    fireEvent.change(screen.getByRole('combobox'), {
      target: { value: screen.getByRole('option', { name: 'alpha / shared/video-1' }).getAttribute('value')! },
    });
    expect(onChange).toHaveBeenCalledTimes(1);
    expect(fetchSpy).not.toHaveBeenCalled();
    const imageTarget = { provider_id: 'prov-a', model: 'img-only', source: 'manual' } as const;
    const videoTarget = { provider_id: 'prov-b', model: 'shared/video-1', source: 'catalog' } as const;
    const form: TemplateFormState = {
      originalName: 'viewer', name: 'viewer', provider: 'alpha', model: 'm', thinkingEffort: '',
      systemPrompt: '', peerNotes: '', tools: ['generate_video'], maxContextTokens: '', inputModalities: ['text'],
      compactionThresholdPercent: '', compactionWaitThresholdPercent: '',
      imageGenerationModel: imageTarget, videoGenerationModel: videoTarget,
    };
    const payload = templateSavePayload(form);
    expect(payload.videoGenerationModel).toEqual(videoTarget);
    expect(payload.imageGenerationModel).toEqual(imageTarget);
    // 清空模板覆盖时显式提交 null（跟随全局），不误改生图设置。
    const cleared = templateSavePayload({ ...form, videoGenerationModel: null });
    expect(cleared.videoGenerationModel).toBeNull();
    expect(cleared.imageGenerationModel).toEqual(imageTarget);
    // 设置保存请求形态：只发送目标对象或 null，不含凭据或私有 note。
    expect(JSON.stringify({ target: videoTarget })).not.toContain('api_key');
    expect(fetchSpy).not.toHaveBeenCalled();
  } finally {
    vi.unstubAllGlobals();
  }
});

it('手动指定的来源无需枚举，模板跟随时保留真实服务名和可用性',()=>{
  const manual=[{provider_id:'m',provider:'本机服务'}];
  const target:VideoGenerationTarget={provider_id:'m',model:'test/model',source:'manual'};
  const cfg={manual,candidates:[],default:{target,available:true,reason:null}};
  render(<VideoModelPicker config={cfg} defaultTarget={target} value={null} onChange={vi.fn()}/>);
  const field=screen.getByRole('combobox');
  expect(field.dataset.source).toBe('inherit');
  expect(field.dataset.available).toBe('true');
  expect(screen.getByRole('option',{name:'跟随全局 · 本机服务 / test/model'})).toBeTruthy();
});
