// 第四批子群成员命名（change `simplify-everyday-agent-interactions` 审计 13）：
// 纯函数单测，不读盘、不发请求。本轮未运行（待主审运行）。
import { describe, expect, it } from 'vitest';

import { childMemberName } from './childMemberName';

describe('childMemberName：题面示例', () => {
  it('模板/创建者同名与 occupied 去空白，手填空白用自动名', () => {
    expect(childMemberName(' x ', 'x', [' x2 ', 'x4'], ' ')).toEqual({
      name: 'x3', conflict: false, suggestion: 'x3',
    });
    expect(childMemberName(' x ', 'x', [' x2 ', 'x4'])).toEqual({
      name: 'x3', conflict: false, suggestion: 'x3',
    });
  });

  it('手填冲突保留原文并提示冲突，suggestion 仍是自动名', () => {
    expect(childMemberName(' x ', 'x', [' x2 ', 'x4'], ' x2 ')).toEqual({
      name: ' x2 ', conflict: true, suggestion: 'x3',
    });
  });

  it('手填大小写不同不冲突', () => {
    expect(childMemberName(' x ', 'x', [' x2 ', 'x4'], 'X')).toEqual({
      name: 'X', conflict: false, suggestion: 'x3',
    });
  });
});

describe('childMemberName：自动名', () => {
  it('模板名空闲时直接用基名', () => {
    expect(childMemberName('编辑', '创建者', [])).toEqual({
      name: '编辑', conflict: false, suggestion: '编辑',
    });
    expect(childMemberName('  编辑  ', '创建者', ['其他'])).toEqual({
      name: '编辑', conflict: false, suggestion: '编辑',
    });
  });

  it('与创建者同名时避让后缀 2，即使 occupied 未列出创建者', () => {
    expect(childMemberName('甲', '甲', [])).toEqual({
      name: '甲2', conflict: false, suggestion: '甲2',
    });
  });

  it('连续占用顺延到最小可用编号', () => {
    expect(childMemberName('甲', '丙', ['甲', '甲2', '甲3'])).toEqual({
      name: '甲4', conflict: false, suggestion: '甲4',
    });
    expect(childMemberName('甲', '丙', ['甲2', '甲4'])).toEqual({
      name: '甲', conflict: false, suggestion: '甲',
    });
  });

  it('occupied 与 creator 均去首尾空白后占名', () => {
    expect(childMemberName(' 甲 ', ' 丙 ', [' 甲 ', ' 甲2 ', '  '])).toEqual({
      name: '甲3', conflict: false, suggestion: '甲3',
    });
    expect(childMemberName('甲', ' 甲 ', [])).toEqual({
      name: '甲2', conflict: false, suggestion: '甲2',
    });
  });

  it('区分大小写', () => {
    expect(childMemberName('X', 'x', ['x2'])).toEqual({
      name: 'X', conflict: false, suggestion: 'X',
    });
    expect(childMemberName('x', 'X', ['x', 'x2'])).toEqual({
      name: 'x3', conflict: false, suggestion: 'x3',
    });
    expect(childMemberName('x', 'x', ['X2'])).toEqual({
      name: 'x2', conflict: false, suggestion: 'x2',
    });
  });

  it('换模板时使用新基名重新取名', () => {
    const creator = '创建者';
    const occupied = ['甲', '甲2', '乙', '丙'];
    expect(childMemberName('甲', creator, occupied)).toEqual({
      name: '甲3', conflict: false, suggestion: '甲3',
    });
    expect(childMemberName('乙', creator, occupied)).toEqual({
      name: '乙2', conflict: false, suggestion: '乙2',
    });
    expect(childMemberName('丙', creator, occupied)).toEqual({
      name: '丙2', conflict: false, suggestion: '丙2',
    });
    expect(childMemberName('丁', creator, occupied)).toEqual({
      name: '丁', conflict: false, suggestion: '丁',
    });
  });

  it('自动名始终 conflict=false，suggestion 始终等于自动名', () => {
    const result = childMemberName('甲', '甲', ['甲', '甲2']);
    expect(result.name).toBe('甲3');
    expect(result.conflict).toBe(false);
    expect(result.suggestion).toBe(result.name);
  });
});

describe('childMemberName：手填名', () => {
  it('未传、空串或全空白时使用自动名', () => {
    for (const manual of [undefined, '', '   ', '\t \u3000']) {
      expect(childMemberName('x', 'x', ['x2'], manual)).toEqual({
        name: 'x3', conflict: false, suggestion: 'x3',
      });
    }
  });

  it('手填未占用时保留原文（含首尾空白）且不冲突', () => {
    expect(childMemberName('x', 'x', ['x2'], '  自由名  ')).toEqual({
      name: '  自由名  ', conflict: false, suggestion: 'x3',
    });
    expect(childMemberName('x', 'x', ['x2'], 'x3')).toEqual({
      name: 'x3', conflict: false, suggestion: 'x3',
    });
  });

  it('手填与 occupied 去空白后同名时冲突（保留手填原文）', () => {
    expect(childMemberName('x', 'x', [' x2 ', 'x4'], 'x2')).toEqual({
      name: 'x2', conflict: true, suggestion: 'x3',
    });
    expect(childMemberName('x', 'x', [' x2 ', 'x4'], '  x4  ')).toEqual({
      name: '  x4  ', conflict: true, suggestion: 'x3',
    });
  });

  it('手填与创建者同名时冲突', () => {
    expect(childMemberName('甲', '甲', [], '甲')).toEqual({
      name: '甲', conflict: true, suggestion: '甲2',
    });
  });

  it('手填大小写不同不冲突（区分大小写）', () => {
    expect(childMemberName('甲', '甲', ['甲2'], 'A')).toEqual({
      name: 'A', conflict: false, suggestion: '甲3',
    });
    expect(childMemberName('甲', '甲', ['甲2'], 'a')).toEqual({
      name: 'a', conflict: false, suggestion: '甲3',
    });
    expect(childMemberName('x', 'x', ['x2'], 'X2')).toEqual({
      name: 'X2', conflict: false, suggestion: 'x3',
    });
  });
});

describe('childMemberName：安全与无副作用', () => {
  it('不修改传入的 occupied 数组', () => {
    const occupied = [' x2 ', 'x4'];
    const before = [...occupied];
    const frozen = Object.freeze([...occupied]);
    childMemberName(' x ', 'x', occupied, ' x2 ');
    childMemberName(' x ', 'x', frozen, 'x');
    expect(occupied).toEqual(before);
    expect(frozen).toEqual(before);
  });

  it('空模板安全回退，不抛异常且不产生空名字', () => {
    for (const template of ['', '   ', '\t\u3000']) {
      expect(() => childMemberName(template, 'x', [])).not.toThrow();
      const result = childMemberName(template, 'x', []);
      expect(result.name.length).toBeGreaterThan(0);
      expect(result.conflict).toBe(false);
      expect(result.suggestion).toBe(result.name);
    }
    const fallback = childMemberName('', 'x', []);
    expect(childMemberName('', fallback.name, [])).toEqual({
      name: fallback.name + '2', conflict: false, suggestion: fallback.name + '2',
    });
  });

  it('空模板与手填一起时仍按手填原文判断', () => {
    expect(childMemberName('', 'x', ['x'], '  手填  ')).toEqual({
      name: '  手填  ', conflict: false, suggestion: '成员',
    });
  });
});
