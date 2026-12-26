// @vitest-environment jsdom
import { cleanup, render, screen } from '@testing-library/react';
import { afterEach, expect, it } from 'vitest';
import { WorkEvents } from './WorkEvents';
import type { WorkEvent } from './WorkEvents';

afterEach(cleanup);

const event = (overrides: Partial<WorkEvent>): WorkEvent => ({
  seq: 1,
  workId: 'work-1',
  action: 'publish',
  state: 'open',
  title: '梳理发布说明',
  actor: 'u-lin',
  ...overrides,
});
const names: Record<string, string> = { 'u-lin': '小林', 'u-lan': '阿岚' };
const memberName = (id: string) => names[id] ?? '';

it('空列表不渲染容器或占位', () => {
  const { container } = render(<WorkEvents events={[]} memberName={memberName} />);
  expect(container.firstChild).toBeNull();
  expect(container.textContent).toBe('');
  expect(screen.queryByRole('list')).toBeNull();
});

it('乱序输入按 seq 正序显示执行人、动作与标题，不修改传入数组也不显示编号', () => {
  const events: WorkEvent[] = [
    event({ seq: 9, workId: 'work-raw-9', action: 'confirm', state: 'state-done', title: '发布说明', actor: 'u-lan' }),
    event({ seq: 2, workId: 'work-raw-2', action: 'claim', state: 'state-active', title: '登录修复', actor: 'u-lin' }),
    event({ seq: 5, workId: 'work-raw-2', action: 'submit', state: 'state-submitted', title: '补齐回归', actor: 'u-lin' }),
  ];
  const snapshot = JSON.stringify(events);
  render(<WorkEvents events={events} memberName={memberName} />);
  const rows = screen.getAllByRole('listitem').map(item => item.textContent ?? '');
  expect(rows).toHaveLength(3);
  expect(rows[0]).toContain('小林');
  expect(rows[0]).toContain('认领任务');
  expect(rows[0]).toContain('登录修复');
  expect(rows[0]).not.toContain('发布说明');
  expect(rows[1]).toContain('交付任务');
  expect(rows[1]).toContain('补齐回归');
  expect(rows[2]).toContain('阿岚');
  expect(rows[2]).toContain('确认验收');
  expect(rows[2]).toContain('发布说明');
  expect(rows.join('')).not.toMatch(/[0-9]/);
  expect(JSON.stringify(events)).toBe(snapshot);
  const page = document.body.textContent ?? '';
  for (const raw of ['work-raw-9', 'work-raw-2', 'state-done', 'state-active', 'state-submitted', 'confirm', 'claim', 'submit']) {
    expect(page).not.toContain(raw);
  }
});

it('actor 为 null 显示系统，有 actor 用 memberName 的可读姓名，memberName 空时回退为未知成员', () => {
  const events: WorkEvent[] = [
    event({ seq: 1, action: 'publish', actor: null, title: '梳理接口' }),
    event({ seq: 2, action: 'claim', actor: 'u-lin', title: '登录修复' }),
    event({ seq: 3, action: 'submit', actor: 'u-missing', title: '补齐回归' }),
    event({ seq: 4, action: 'fail', actor: 'u-blank', title: '重试记录' }),
  ];
  render(<WorkEvents events={events} memberName={id => id === 'u-blank' ? '   ' : memberName(id)} />);
  const rows = screen.getAllByRole('listitem').map(item => item.textContent ?? '');
  expect(rows[0]).toContain('系统');
  expect(rows[0]).toContain('发布任务');
  expect(rows[0]).toContain('梳理接口');
  expect(rows[0]).not.toContain('小林');
  expect(rows[0]).not.toContain('未知成员');
  expect(rows[1]).toContain('小林');
  expect(rows[2]).toContain('未知成员');
  expect(rows[3]).toContain('未知成员');
});

it('覆盖已知动作的中文文案，未知动作安全回退为通用中文且不显示协议值', () => {
  const cases: [string, string][] = [
    ['publish', '发布任务'],
    ['claim', '认领任务'],
    ['submit', '交付任务'],
    ['confirm', '确认验收'],
    ['fail', '标记失败'],
    ['cancel', '停止执行'],
    ['complete', '标记完成'], ['withdraw', '撤回任务'], ['release', '放弃认领'], ['resolve', '已核实停止'],
    ['delete', '删除任务'],
    ['reopen', '重新开放'],
    ['propose', '提议任务'],
    ['approve', '采纳提议'],
    ['reject', '驳回提议'],
  ];
  const events: WorkEvent[] = cases.map(([action], index) => event({
    seq: index + 1, workId: `work-${action}`, action, state: `state-${action}`, title: '条目', actor: 'u-lin',
  }));
  const unknown = event({
    seq: 99, workId: 'work-unknown-99', action: 'archived_unknown', state: 'state-unknown-99', title: '条目', actor: 'u-lin',
  });
  render(<WorkEvents events={[...events, unknown]} memberName={memberName} />);
  const rows = screen.getAllByRole('listitem').map(item => item.textContent ?? '');
  expect(rows).toHaveLength(cases.length + 1);
  cases.forEach(([action, text], index) => {
    expect(rows[index]).toContain(text);
    expect(rows[index]).not.toContain(action);
    expect(rows[index]).not.toContain(`work-${action}`);
    expect(rows[index]).not.toContain(`state-${action}`);
  });
  expect(rows[cases.length]).toContain('工作更新');
  expect(rows[cases.length]).not.toContain('99');
  const page = document.body.textContent ?? '';
  for (const raw of ['archived_unknown', 'work-unknown-99', 'state-unknown-99']) {
    expect(page).not.toContain(raw);
  }
});

it('纯展示：不渲染折叠或展开按钮，不使用 details/summary，也不补写额外记录', () => {
  const events: WorkEvent[] = [event({ seq: 1, action: 'publish', actor: null, title: '梳理接口' })];
  const { container } = render(<WorkEvents events={events} memberName={memberName} />);
  expect(container.querySelector('details, summary')).toBeNull();
  expect(screen.queryByRole('button')).toBeNull();
  expect(screen.getAllByRole('listitem')).toHaveLength(1);
  expect(screen.queryByText(/展开|折叠|更多|查看过程/)).toBeNull();
  expect(container.textContent).not.toContain('{');
});
