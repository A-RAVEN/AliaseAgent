// 第四批子群成员命名（change `simplify-everyday-agent-interactions`，审计 13）。
//
// 纯函数：不读盘、不修改传入数组、无副作用。按去首尾空白后的模板显示名、
// 创建者显示名和目标群已占用名（不含当前草稿）给出自动名；手填名保留原文并
// 判断是否与占名冲突。复用现有 `suggestName` 的最小可用编号规则。
import { suggestName } from '../components/memberChoice';

// 模板为空（异常输入）时的可读默认基名，保证不抛异常、不产出空名字。
const fallbackBase = '成员';

export function childMemberName(
  template: string,
  creator: string,
  occupied: readonly string[],
  manual?: string,
): { name: string; conflict: boolean; suggestion: string } {
  // 基名去首尾空白；空模板回退可读基名。
  const base = template.trim() || fallbackBase;
  // 占名集合：已占用名去首尾空白 + 创建者显示名（始终占名）；区分大小写。
  const used = new Set<string>();
  for (const name of occupied) used.add(name.trim());
  used.add(creator.trim());
  // 自动名 = 以基名取第一个空闲名（同名被占时从后缀 2 起，连续占用顺延）。
  const auto = suggestName(base, [...used]);
  const text = manual ?? '';
  if (!text.trim()) {
    return { name: auto, conflict: false, suggestion: auto };
  }
  // 手填保留原文（不 trim），冲突按去首尾空白后是否在占名集合判定。
  return { name: text, conflict: used.has(text.trim()), suggestion: auto };
}
