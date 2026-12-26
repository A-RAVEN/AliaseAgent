# Windows 开发版引用预览验收

> **禁止额外采集对话数据。** 仅通过现有 CLI 查原群相关成员的真实上下文和已有记录，不监听、抓取、另存、导出或复制。截图只验界面，不能单凭前端消息判定对话过程。 下文为历史记录，旧取证方法不得复用。


2026-12-07，使用仓库内 Windows 桌面壳的 `dev` profile、实际网关 `general` 和本地 Codex 模板 `Codex读稿员·工具库`。验收群为「验收 · 聊天引用与文件预览」，群主为「验收网关」，另有「验收 Codex」成员。两条单聊和群聊都留在开发版历史中。调试初期创建的部分临时会话仍留在历史中。

## 4.1 单聊、混合群和历史

| 场景 | 结果与截图 |
| --- | --- |
| 网关、Codex 单聊 | 两个真实模型都回复了相同的加粗标题、命名来源、百分号编码长网址和三个中文文件名。分别从回复打开了 Markdown 正文。[网关单聊](evidence/4.1-single-gateway.png) · [Codex 单聊](evidence/4.1-single-codex.png) |
| 混合群 | 网关和 Codex 成员均公开发言。编码网址显示为 `example.com`，命名来源保留「来源说明」。重新加载 WebView2 后在原群重开同一份 Markdown。成员视图也可以从该成员的可见消息打开预览。[群聊短标签](evidence/4.2-group-short-labels.png) · [成员视图](evidence/4.1-group-member-view.png) · [群聊历史](evidence/4.1-group-history.png) |
| 系统浏览器 | 点击群聊中的「来源说明」，通过 Windows UI Automation 确认默认 Microsoft Edge 收到了 `https://example.com/reference`。原聊天的会话和地址保持原位，WebView2 仍只有一个页面。 |

## 4.2 短标签和右侧预览

- 有图与无图的真实群消息使用相同的来源标签、原始外链、本地文件标签、目标路径和链接颜色。图文消息引用了同一份本地摘要，并实际加载了本地示例 PNG。[无图消息](evidence/4.2-group-short-labels.png) · [图文消息](evidence/4.2-group-with-image.png)
- 点击「验收 摘要.md」在右侧渲染标题、加粗文字和列表。关闭后焦点回到原引用，引用的纵向位置变化小于 2 px。[Markdown 预览](evidence/4.2-group-markdown.png)
- 「缺失 报告.md」保留可识别的中文文件名，并显示「文件不存在或不是普通文件」。[读取失败](evidence/4.2-group-failure.png)

## 4.3 自包含 HTML 图表

从同一群聊打开「月度 图表.html」，报告默认显示一月 12 条。点击「二月」后，报告显示 18 条，柱形随之拉长。关闭并从同一条消息重新打开，页面恢复一月 12 条。[打开一月](evidence/4.3-html-january.png) · [切换二月](evidence/4.3-html-february.png) · [重开恢复一月](evidence/4.3-html-reset.png)

验收脚本位于仓库的 `web/e2e/reference_dev.mjs`，默认要求显式设置 `REFERENCE_DEV_ACCEPTANCE=1` 并连接开发版 WebView2 CDP。设置 `REFERENCE_DEV_GROUP=9af67095-6bc7-48c1-91e2-a0c16cda0e5a` 和 `REFERENCE_DEV_REPLAY=1` 可以从现有历史重放预览，不再发送模型请求。示例文件在 `web/e2e/fixtures/reference-dev/`，验收群的工作区为仓库根目录。
