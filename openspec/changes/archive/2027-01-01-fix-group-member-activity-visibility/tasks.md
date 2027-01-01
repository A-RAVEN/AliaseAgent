## 1. 纯逻辑状态归属与摘要拼装（`cards.ts`）

- [x] 1.1 在 `web/src/group/cards.ts` 扩展 `memberRunState()` 支持可选的 `runningStepMemberIds`、`backgroundJobMemberIds` 与活跃链 `chainRunningMemberIds`（保持既有串行/并行签名 100% 向后兼容），并新增纯函数 `memberActivityDisplay()`（防御性过滤 `job.terminal === true`，返回 `state` / `kind: 'active' | 'background' | 'idle' | 'unknown'` / 可见 `label`）与 `groupReactionSummary()`（汇总模型活跃成员与在途后台作业成员，精确命名后台命令/视频归属）。
- [x] 1.2 在 `web/src/group/cards.test.ts` 补充单元测试：覆盖成员仅运行 `backgroundJobs`（command/video/混合、过滤 `terminal: true`）、成员在 `runningSteps`/活跃 `chain.runningMemberIds` 中、多成员模型活跃与后台作业并发、以及无归属间隙回退「正在处理…」等场景。

## 2. 群成员卡、成员视图、群顶栏与左侧列表视觉状态重构（Web UI）

- [x] 2.1 在 `web/src/group/GroupView.tsx` 接入 `memberActivityDisplay()` 与 `groupReactionSummary()`（全部类名严守 `tokens.test.ts` 合法档位，禁用任意值与非档位间距）：
  - 成员卡运行中高亮外框与柔和底色（区分 `active` 与 `background`），采用**三态等高常驻状态槽位**（运行态展示旋转环 + 肉眼可见 `member-streaming-*` 状态胶囊，空闲/未知态等高静态占位且不渲染 `member-streaming-*`），确保状态切换时成员卡行高、相邻行位置、`<MemberRing>` 与设置按钮焦点完全稳定；
  - 仅在 `chain?.status === 'running' || chain?.status === 'queued'` 时传入 `chain.runningMemberIds`，成员视图（`member-select-*`）与 `runningNotices` 统一复用 `memberActivityDisplay()`；
  - 群顶栏 `reaction-active` 在 `chainRunning || activeRunningSteps.length > 0 || activeBackgroundJobs.length > 0` 时展示（不改变 `cancelEnabled` 判据），升级为带 `shrink-0` 旋转环 + 内层滚动文案的醒目胶囊，保留手机端 `max-sm:col-span-2 max-sm:row-start-2` 与 ≤20px 高度约束。
- [x] 2.2 在 `web/src/components/SessionList.tsx` 将 `working` 态的 `8×8px` `animate-pulse` 呼吸点替换为严守 token 守卫的旋转指示器 + 紧凑可见文字胶囊（「运行中」/「N 运行中」，`aria-hidden="true"` 复用外层 `aria-label`），保持桌面 36px / 触控 48px `ROW_HEIGHT`、`session-status-indicator` 与 `data-status="working"` 契约。
- [x] 2.3 在 `web/src/index.css` 补充 `.status-spinner-running` 的 `@media (prefers-reduced-motion: reduce)` 降级规则（停止旋转动画但保持可见胶囊与高亮边框）。
- [x] 2.4 在 `web/src/group/GroupView.test.tsx` 与 `web/src/components/SessionList.test.tsx` 补充测试：覆盖 `backgroundJobs` 非空而 `runningMemberIds` 为空时成员卡高亮与顶栏点名、群重载失败保留后台作业时顶栏仍可见且取消按钮不误启、可见胶囊不带 `sr-only`、成员视图后台作业状态同步、以及侧栏 `working` 渲染可见胶囊与多成员计数。

## 3. 离线验证、双端实测与回归手册同步

- [x] 3.1 运行 `npm --prefix web test`（含 `tokens.test.ts`）与 `npm --prefix web run build` 全部通过；同步 `Docs/Regression/` 并通过 `python scripts/sync_regression_cases.py --check`。
- [x] 3.2 原地更新唯一开发版（`16706`），在**桌面端窗口**与**本机 Android 模拟器 `rustmobile`（API 35）**实测真实群活跃/后台运行态与移动端只读展示，交付桌面端与 Android 两端非交互只读截图并确认零横向溢出与移动端只读边界 intact。
