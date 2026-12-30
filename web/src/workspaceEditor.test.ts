// @vitest-environment jsdom
// 纯 CLI 新建模板入口（阶段 P1）：`workspace.show`/`workspace.inspect` 的
// `templateEditor` `action: "create"` 协议守卫与 DOM 匹配边界。
import { afterEach, describe, expect, it } from 'vitest';

import { canShowEditor, inspectEditor, isEditor } from './workspaceEditor';

afterEach(() => { document.body.innerHTML = ''; });

describe('workspaceEditor templateEditor action="create"', () => {
  it('isEditor 仅接受严格白名单键，禁止 id/modelId，provider 须非空，focus 须是允许字段', () => {
    expect(isEditor({ target: 'templateEditor', action: 'create' })).toBe(true);
    expect(isEditor({ target: 'templateEditor', action: 'create', provider: '@local/codex' })).toBe(true);
    expect(isEditor({ target: 'templateEditor', action: 'create', provider: '@local/codex', focus: 'toolSearch' })).toBe(true);
    for (const bad of [
      { target: 'templateEditor', action: 'create', id: 'general' },
      { target: 'templateEditor', action: 'create', modelId: 'gpt-6.2-sol' },
      { target: 'templateEditor', action: 'create', provider: '' },
      { target: 'templateEditor', action: 'create', provider: '   ' },
      { target: 'templateEditor', action: 'create', provider: 7 },
      { target: 'templateEditor', action: 'create', focus: 'unknown' },
      { target: 'templateEditor', action: 'create', extra: true },
      { target: 'templateEditor', action: 'create', provider: '@local/codex', id: 'general' },
    ]) expect(isEditor(bad)).toBe(false);
    // 非 create 的既有定位不变，且同样禁止 provider。
    expect(isEditor({ target: 'templateEditor', id: 'general' })).toBe(true);
    expect(isEditor({ target: 'templateEditor', id: 'general', focus: 'systemPrompt' })).toBe(true);
    expect(isEditor({ target: 'templateEditor', id: 'general', provider: '@local/codex' })).toBe(false);
    expect(isEditor({ target: 'templateEditor', action: 'close', id: 'general' })).toBe(true);
    expect(isEditor({ target: 'templateEditor', action: 'close', id: 'general', provider: '@local/codex' })).toBe(false);
    expect(isEditor({ target: 'templateEditor', action: 'close' })).toBe(false);
    expect(isEditor({ target: 'groupCreate', action: 'create' })).toBe(false);
    expect(isEditor({ target: 'groupSettings', action: 'create', id: 'g' })).toBe(false);
  });

  it('matches 只命中非派生且无 workspaceId 的新建表单，派生表单与已有模板表单不误命中', () => {
    document.body.innerHTML = '<section data-workspace-editor="templateEditor" data-workspace-id="general" data-dirty="false"></section>';
    expect(inspectEditor({ target: 'templateEditor', action: 'create' })).toEqual({ matched: false });
    expect(inspectEditor({ target: 'templateEditor', action: 'create', provider: '@local/codex' })).toEqual({ matched: false });

    document.body.innerHTML = '<section data-workspace-editor="templateEditor" data-workspace-derive="true" data-dirty="false"></section>';
    expect(inspectEditor({ target: 'templateEditor', action: 'create' })).toEqual({ matched: false });

    document.body.innerHTML = '<section data-workspace-editor="templateEditor" data-workspace-id="general" data-workspace-derive="true" data-dirty="false"></section>';
    expect(inspectEditor({ target: 'templateEditor', action: 'create' })).toEqual({ matched: false });

    document.body.innerHTML = '<section data-workspace-editor="templateEditor" data-dirty="true" data-pending="false"></section>';
    expect(inspectEditor({ target: 'templateEditor', action: 'create' })).toMatchObject({ matched: true, dirty: true, pending: false });
    // 有 id 的编辑表单仍由 id 定位，不被 create 目标命中。
    expect(inspectEditor({ target: 'templateEditor', id: 'general' })).toEqual({ matched: false });
  });

  it('canShowEditor 保护脏草稿，且不把已有模板表单当作新建表单', () => {
    document.body.innerHTML = '<section data-workspace-editor="templateEditor" data-workspace-id="general" data-dirty="true"></section>';
    expect(canShowEditor({ target: 'templateEditor', action: 'create' })).toBe(false);
    expect(canShowEditor({ target: 'templateEditor', action: 'create', provider: '@local/codex' })).toBe(false);

    document.body.innerHTML = '<section data-workspace-editor="templateEditor" data-dirty="true"></section>';
    expect(canShowEditor({ target: 'templateEditor', action: 'create', provider: '@local/codex' })).toBe(true);
    expect(canShowEditor({ target: 'templateEditor', id: 'general' })).toBe(false);
  });

  it('嵌套新建模板与带未保存内容或进行中操作的素材库阻断外部导航，干净时放行', () => {
    // 建群 / 添加成员里内嵌的模板表单不属于独立的 templateEditor 目标，且阻断换页。
    document.body.innerHTML = '<div><section data-workspace-editor="templateEditor" data-workspace-nested="true" data-dirty="false" data-pending="false"></section></div>';
    expect(inspectEditor({ target: 'templateEditor', action: 'create' })).toEqual({ matched: false });
    expect(canShowEditor({ target: 'templateEditor', action: 'create' })).toBe(false);
    expect(canShowEditor({ target: 'templateEditor', id: 'general' })).toBe(false);

    // 隐藏的嵌套表单不阻断，独立模板编辑器仍可定位。
    document.body.innerHTML = '<div hidden><section data-workspace-nested="true"></section></div>'
      + '<section data-workspace-editor="templateEditor" data-workspace-id="general" data-dirty="false"></section>';
    expect(canShowEditor({ target: 'templateEditor', id: 'other' })).toBe(true);

    // 素材库：未保存内容或进行中操作阻断，干净时可被新建模板替换。
    document.body.innerHTML = '<section data-workspace-editor="promptLibrary" data-dirty="true" data-pending="false"></section>';
    expect(inspectEditor({ target: 'promptLibrary' })).toMatchObject({ matched: true, dirty: true, pending: false });
    expect(canShowEditor({ target: 'templateEditor', action: 'create' })).toBe(false);
    expect(canShowEditor({ target: 'templateEditor', id: 'general' })).toBe(false);
    expect(canShowEditor({ target: 'promptLibrary' })).toBe(true);

    document.body.innerHTML = '<section data-workspace-editor="promptLibrary" data-dirty="false" data-pending="true"></section>';
    expect(inspectEditor({ target: 'promptLibrary' })).toMatchObject({ matched: true, dirty: false, pending: true });
    expect(canShowEditor({ target: 'templateEditor', action: 'create' })).toBe(false);

    document.body.innerHTML = '<section data-workspace-editor="promptLibrary" data-dirty="false" data-pending="false"></section>';
    expect(canShowEditor({ target: 'templateEditor', action: 'create' })).toBe(true);
  });
});
