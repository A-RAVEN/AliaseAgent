// 模板下拉的候选口径（change `gui-polish-batch` 任务 2.1）：纯逻辑，node 环境。
//
// 为什么单独一层：候选顺序、当前值不在列表时的标注、空候选不渲染 —— 这些是能纯函数
// 判定的口径；放组件里只能靠 puppeteer 验，贵且脆（design D2）。
import { describe, expect, it } from 'vitest';

import { shouldRenderTemplateSelector, templateOptions } from './templateSelector';

describe('templateOptions', () => {
  it('候选按原顺序返回', () => {
    const options = templateOptions(['general', 'alt'], 'general');
    console.log('[template-selector] 选项 =', JSON.stringify(options));
    expect(options).toEqual([
      { value: 'general', label: 'general' },
      { value: 'alt', label: 'alt' },
    ]);
  });

  it('当前值不在候选时第一个 option 保留它并标注「（不在列表）」', () => {
    const options = templateOptions(['general', 'alt'], 'gone');
    console.log('[template-selector] 不在列表 =', JSON.stringify(options));
    expect(options[0]).toEqual({ value: 'gone', label: 'gone（不在列表）' });
    expect(options.map((option) => option.value)).toEqual(['gone', 'general', 'alt']);
  });
});

describe('shouldRenderTemplateSelector', () => {
  it('空候选 / 未选中都不渲染', () => {
    console.log(
      '[template-selector] 渲染判定 =',
      JSON.stringify({
        emptyCandidates: shouldRenderTemplateSelector(true, []),
        notSelected: shouldRenderTemplateSelector(false, ['general']),
      }),
    );
    expect(shouldRenderTemplateSelector(true, [])).toBe(false);
    expect(shouldRenderTemplateSelector(false, ['general'])).toBe(false);
  });

  it('选中单聊且候选非空才渲染', () => {
    expect(shouldRenderTemplateSelector(true, ['general'])).toBe(true);
  });
});
