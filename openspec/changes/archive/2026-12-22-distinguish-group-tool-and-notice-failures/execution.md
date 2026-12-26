# 群聊失败提示核查

> **禁止额外采集对话数据。** 仅通过现有 CLI 查原群相关成员的真实上下文和已有记录，不监听、抓取、另存、导出或复制。截图只验界面，不能单凭前端消息判定对话过程。 下文为历史记录，旧取证方法不得复用。

## 用户截图与旧开发实例

经 AliasAgent CLI 只读查询 `group.task.get`、`message.query`、`context.usage.list`。同一群 `7063b44b…`，同一发送 `632bc361…`，用户序号 411。省略聊天正文、命令、文件路径和私有输出。

| 位置 | 记录 |
| --- | --- |
| 412 | list_dir 拒绝外部目录。未认领时 run_command 被拒。 |
| 415 | 公开回复已送达。 |
| 419、421 | 后台命令非零退出，成员私有 job-settled 记录已写入。 |
| 422 至 426 | 该成员继续多次请求和工具调用。 |
| 430、432 | confirm 带 message 被拒，去掉附言后成功。 |
| 433 | 再次公开回复已送达。 |
| 后续步骤 | source=job-settled，attempt c22abd79…，uploaded=true，992 ms，HTTP 400，end=http_error。 |

最后的请求确实失败，网关记录没有给出具体拒绝字段。两次公开回复都保留，不能从这次回报失败推断原回复丢失。目录问题由 allow-local-files-beyond-workspace 处理。命令实际退出、认领权限与参数校验保留。

## 本机回归

- `build/notices-rust.log` 中 7 项通过，覆盖队列、空闲唤醒、授权、取消等。最后一轮用例原先期待 all_passed，核查 Group::status 后确认关闭自发反应时为 no_members，保留“仅用一轮且不得 round_cap”的判据。修订后的同一条件在 `build/files-recheck.log` 通过。
- 后审发现换链回执、独立调度中断、同请求其他轮已读取历史通知三处缺口。增加 job_notice_failed，仅对纯通知失败生效。调度中断单独提示。按同一请求、成员和实际送出文本确认，原执行才允许追加。`build/notice-recheck.log` 的混合失败、真实回执落库及恢复场景通过。新增历史测试的首个临时根缺 general 模板，改用仓库 Scratch 配置，`build/notice-history.log` 验证真实消息装配、预算移除、重试、后到通知和跨成员隔离。没有发起网关请求。
- `build/notices-web.log` 4 组 82 项通过，含工具卡 15 项。修订后受影响的三组在 `build/notices-web-recheck.log` 68 项通过。`tsc --noEmit` 和独立目录 Vite 构建通过，日志 `build/notices-web-build.log`，仍有大文件提示。既有 e2e 断言同步并仅检查语法。
- 实现后独立复审已复核上述修订。用户开发实例一直保留，未替换制品，未操作登录、未向群发消息。以上为原版现场诊断和新版代码回归，不代表新版实窗或上游验收。未归档。

## 第 3 节补验

原开发版 `group.view` 对应 `c22abd79…`，模型 deepseek/deepseek-flash。仅检查消息结构和工具调用/结果 ID 顺序。共 49 条，无漏配、重复调用 ID 或末尾未配对。第 28 条 user 有通知，第 48 条 assistant 的块依次为 text、text、image、text、image、text、image、text、image，第 49 条 user 为收尾指令。新增通知不应打断在途工具。公开图片违反按需读取主规格，修复本人及其他成员的公开图片投影，显式读取保留。旧版私有传输仅保留上下文超限标记和 HTTP 元数据，旧响应正文无法还原。上述缺陷可直接确认，无法断言服务端具体拒绝字段。

`build/diag-sidecar.log` 使用本机 HTTP 夹具与真实私有网关回调，两个用例 69 条断言通过。验证已知格式、多类拒绝、未知与超限以及隐私过滤。`build/diag-wire.log` 使用真实群历史、fold::project 及 media::outgoing 验证四图回放、终端角色、显式读图、通知确认与交给调度器的待处理成员集合，4 项通过。成员诊断沿用安全的固定分类，公开步骤使用既有摘要。未向真实上游复发原请求，未替换用户窗口。

第 3 节独立后审无阻断。按审查建议补充了 Web 成员诊断类别测试，`build/diag-member.log` 定向 1 项通过，确认媒体类别仅在成员诊断展开后可查。

## 2026-12-19 Windows 实窗补验

在用户许可下用新构建打开同一开发版数据根的原群。`build/desktop-video-20261219-225236/00-before.png` 是旧版原问题。`01-after.png` 是初次隔离新构建的历史工具汇总，显示“2 次调用 · 1 次未成功”。该次窗口缺少可选浏览器脚本，未用于成员能力结论。修正构建后的 `02-upgraded.png`、`09-member.png` 可见旧回复。详见视频读取 change 的实窗记录。`group-chain.json` 显示重启后为 idle、steps 为空，不能将红条未重现当作新通知提示的验证。没有向用户群重发命令或触发新的模型请求。

## 2026-12-22 归档核对

原群界面的交付与后续通知分别见 `build/desktop-video-20261219-225236/02-upgraded.png`、`09-member.png`，通知消费回归见 `build/notice-history.log`。[第五批 6.5](../2026-12-24-simplify-everyday-agent-interactions/batch-5.md) 在真实子群「日常设置验收 · 同名子群」记录了 978 命令被拒、988 认领后执行成功、998 只交付一次，文件大小和哈希核对一致，没有误报整轮失败。对应原件见 `build/ux-dispatch-9b949fc/batch5/hash-answer.json`。

按恢复后不误报、通知可追溯与 3.1–3.3 的诊断覆盖归档。历史 HTTP 400 的具体上游拒绝理由仍未知，诊断分类由受控 HTTP 用例验证，未在真实服务人为重现通知失败。
