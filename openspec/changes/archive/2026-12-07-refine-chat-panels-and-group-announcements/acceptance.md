# Windows 开发版验收

> **禁止额外采集对话数据。** 仅通过现有 CLI 查原群相关成员的真实上下文和已有记录，不监听、抓取、另存、导出或复制。截图只验界面，不能单凭前端消息判定对话过程。 下文为历史记录，旧取证方法不得复用。

2026-12-07 在 Windows 开发版桌面壳的 WebView2 中验收。混合群「验收 · 群公告与校对分工」保留在开发版会话列表。群主「校对主编」使用网关模板 `general`，「外部校对员」使用本机 Codex，随后加入的「复核员」使用网关。所有建群、加人、任命群主、编辑和清空公告均通过 GUI 完成。

## 面板和成员窗口

| 场景 | 开发版实测结果 |
| --- | --- |
| 宽屏双侧栏 | 拖宽会话栏和群信息栏后，群工作路径、公告、成员依次显示。重新加载后恢复选定宽度。[调整前](evidence/wide-before.png) · [调整后](evidence/wide-resized.png) |
| 窄屏与添加成员 | 缩窄窗口后从「成员」打开抽屉，三个区块顺序一致。点成员标题旁的加号打开配置窗口。[抽屉](evidence/narrow-drawer.png) · [加人窗口](evidence/add-member.png) |
| 交互式文件预览 | 输入一份未发送草稿，将 HTML 报告切到二月，再跨过 iframe 拖动分隔线。报告仍显示二月、18 条。关闭预览后草稿与原群信息宽度都保留。[预览](evidence/preview-resized.png) |

Edge 与 WebView2 的隔离核心回归还覆盖 60 条长消息的阅读位置、键盘微调及双击复位、第 1800 行代码定位和横向滚动、强制颜色模式，以及 HTML 作者定义的颜色。[栏宽与代码预览](../../../../web/e2e/reference_files.mjs) · [HTML 交互](../../../../web/e2e/reference_html.mjs)

## 群公告投递

1. 建群时填写的公告将校对代号设为「青瓷」。点名已有 Codex 成员询问代号，问题本身不含答案。它回复「青瓷」。
2. 将公告改为「银杏」，同一 Codex 成员和网关群主均答「银杏」。检查网关最近请求的 system 字段，确认只含更新后的公告。已有成员创建时的快照仍为「青瓷」，新成员创建时的快照包含「银杏」。[群聊结果](evidence/mixed-group.png) · [公告编辑](evidence/announcement-editor.png)
3. 在编辑窗口清空并保存。网关下一次请求已去掉群共享段。Codex 回答「未设置」。重启开发版核心后，从同一群再次点名原 Codex 成员，它仍回答「未设置」，原始快照仍可读取。[清空](evidence/cleared.png) · [重启后](evidence/reopened.png)

开发版中另保留「排查 · 旧线程的群公告」用于复查历史行为。旧群的网关成员曾引述正确代号但拒绝确认，因此最终验收要求整条答复与当前代号一致。网关实际 system 指令也给共享段标明了「当前群公告」。

初次实测时，只刷新 `thread/resume` 的指令会让已有 Codex 成员继续回答旧代号。修复后，角色和私有说明保存在 thread 指令中，当前公告随 `turn/start.additionalContext` 投递。清空时传达撤销旧公告的状态。真实 CLI 可能保留旧轮次的输入历史。本机实测版本为 `codex-cli 0.173.0-alpha.4.1`。

单独的请求级回归在可控制的在途调用中修改公告，检查网关工具续轮、群主路由、Codex 提醒轮、失败后重试及跨群隔离。真实 Codex 回环测试使用临时环境和本地 Responses 接收端，核对实际请求中的开发者消息。[核心集成测试](../../../../test/integration/group_announcement_runtime_test) · [真实 Codex 协议测试](../../../../test/integration/real_codex_announcement_test)

## 回归结果

Web 生产构建成功，Vitest 320/320 通过，桌面壳测试 154/154 通过。群公告、场景快照与真实 Codex 回环的最终串行回归 8/8 通过。群聊、聊天界面及外部成员文档守卫 20/20 通过。OpenSpec 全量严格校验 81/81 通过。

归档时另从 Git 暂存内容导出独立副本。Web 生产构建通过，前端测试 319/319 通过，群公告、真实 Codex 协议、提示词库迁移及群聊文档测试共 20/20 通过，OpenSpec 严格校验 78/78 通过。Windows 的自动 CRLF 转换会令已有品牌 SVG 的逐字节断言失败，此次前端复测使用了仓库内两份 SVG 的原始 LF 字节。

## 重放开发版验收

开发版验收脚本通过本机 WebView2 调试端口 19176 连接，先确认 16706 端口上是 dev profile。设置 `GROUP_PANELS_DEV=1` 后运行 `node web/e2e/group_panels_dev.mjs`，传入以下一种模式。日常启动开发版可以直接双击 `shell/dist/AliasAgent.Desktop.exe`。

| 模式 | 准备与操作 |
| --- | --- |
| `layout` | 用 `PANELS_REFERENCE_GROUP` 指定含已有月度 HTML 图表的引用预览验收群。本机样例为 `9af67095-6bc7-48c1-91e2-a0c16cda0e5a`。 |
| `models` | 创建验收群并调用真实网关与本机 Codex。也可用 `PANELS_GROUP` 指定先前这项验收创建的专用群，本机为 `a1c0e595-1c9a-4f65-81af-cbac8ca7a84e`。 |
| `reopen` | 重启开发版核心后指定同一验收群，验证公告、原始快照和恢复后的发言。 |
