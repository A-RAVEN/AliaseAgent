// 模板下拉的候选口径（change `gui-polish-batch` design D2）：纯逻辑，组件只负责渲染。
//
// 三条口径：
//   - 候选顺序 = `template.list` 返回顺序（MUST NOT 重排）；
//   - 当前模板不在候选里时**仍显示它**并标注「（不在列表）」，不静默选第一个候选；
//   - 未选中会话或候选为空时不渲染（空下拉没有意义）。
export interface TemplateOption {
  value: string;
  label: string;
}

/** 下拉选项：当前值不在列表时把它放在第一项（带标注），其余按原顺序跟随。 */
export function templateOptions(
  templates: string[],
  current: string | null,
): TemplateOption[] {
  const options: TemplateOption[] = [];
  if (current !== null && !templates.includes(current)) {
    options.push({ value: current, label: `${current}（不在列表）` });
  }
  for (const name of templates) {
    options.push({ value: name, label: name });
  }
  return options;
}

/** 渲染条件：选中单聊且候选非空（空选中 / 空候选都不渲染空下拉）。 */
export function shouldRenderTemplateSelector(
  sessionSelected: boolean,
  templates: string[],
): boolean {
  return sessionSelected && templates.length > 0;
}
