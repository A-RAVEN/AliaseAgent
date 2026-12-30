# Known Bugs

> **禁止另行采集对话数据。** 通过现有 CLI 直接核对原群相关成员的真实上下文和已有记录。禁止另设监听、轮询抓取、导出正文、复制数据库或另存快照。截图只核对界面，不能只凭前端消息判定对话过程。历史材料保留原结论及限制，不作为新的取证指令。
>
> **2026-12-28 清理说明**：已逐项核对当前源码，移除已修复且归档/落地验证的历史条目（含 `model_gateway` HTTP 400 `http_status_ok` 守卫、`TempDir` / `skill_tool` 宽字符路径、`Rate guard` `[live]` tag、`subprocess` 起进程失败诊断、`spill` `next_offset`/`nearest_valid_offset`、空输出省略 0 字节 spill、群聊 Markdown 表格与换行、`improve-chat-tool-experience` 11 项、混合群换群主、Kimi 代理摘要 HTTP 400、`grep_file --sort path` 确定性排序、`AddMemberDialog` 连续添加成员竞态、命令类工具卡后端归属与执行目录标注、外部 `thread/resume` 失败重建恢复点与近期公开片段补喂、Web 用户错误归口与 `group_route` 协议术语清理、阶段 O2 `improve-member-retry-visibility-and-skip` 的成员交卷/重试循环实时进度与本机人工跳过出口等）。以下仅保留**当前源码中仍未解决或待复核**的缺陷与已知限制。

---

## 1. 测试与 Sidecar 遗留项

### `web_search` 同一 provider 并发请求按 provider 级互斥串行
- **相关文件**：`sidecar/src/search_provider.cpp`（`provider_mutex_for(provider->name())`）
- **现状（2026-12-27 已核源码）**：旧的全局 `g_dispatch_mutex` 已替换为按 provider 粒度的互斥锁（跨不同 provider 不再互相阻塞），但同一 provider 的限流/凭据状态仍为进程级共享，同轮对同一 provider 并发多次 `web_search` 仍串行执行。

---

## 2. 数据库历史遗留

### 用户日常库历史孤儿消息（会话已删、`messages` 旧行仍在）
- **来源**：2026-11-22 只读核库（`~/.aliasagent/aliasagent.db` 中曾观测到外键启用前的历史孤儿行）。
- **现状**：当前新建/删除路径已启用 `PRAGMA foreign_keys = ON` 与 `ON DELETE CASCADE`，不会产生新孤儿；历史孤儿不影响按 `session_id` 的查询。如需瘦身需单独立项做一次性迁移。

---

## 3. 外部 Harness 与多成员协作待复核 / 体验缺陷

> 以下源自 2026-12-05 外部 harness 实测报告与主循环实证，扣除 F1 及已核实修复项（含 `sidecar/src/tools.cpp` 批量 `edit_file` 多次匹配已返回 `pair`/`matches` 行号）后仍留存的待复核/待改进条目；采纳进具体 change 前须先在当前代码复核。

### 外部轮次长时间「正在生成…」缺少阶段进度解释【群聊实窗已验通过，单聊待补验】
- **说明**：change `improve-external-turn-progress-and-template-guidance` 已在 Rust `core-host`（`external.rs` / `external/acp.rs`）与 Web 单聊/群聊前端实现瞬态 `external.phase` 事件推送（`starting` / `thread` / `sending`）；阶段 Q1 `streamline-delegated-work-and-live-tool-progress` 进一步将阶段与活跃工具进度同步进 `RunningStep` 与群聊底部实时条。**群聊实窗已验通过（2026-12-30）**：在唯一可见开发版窗口（`E:\Projects\AliasAgent\shell\dist\AliasAgent.Desktop.exe --profile dev`，数据根 `%USERPROFILE%\.aliasagent-dev`，`codex.auth.status = signedIn`）原群 `a0fe5c8f-883f-438a-8c26-61dc9110c2f4`（`验收·阶段Q1·免二次确认与实时进度`，`triggerSeq=9655`）实测真实 `Codex·Astra-6.3-High` 多工具轮次，`dev-group status` 实时观测 `progressSeq` 单调递增 `1→34`、`phase` 覆盖 `starting`→`sending`→`tool`(`grep_file`)→`sending`、`toolCallsCompleted` 推进 `0→15`，同根非交互实窗截图 `build/history-review/stage-q1-codex-live-progress.png` 清晰呈现 `开发群主 · 正在等待外部模型回复… · 已耗时 17s · 已完成 2 次工具 · 请求 1 次`，`desktop.alert = 0`。**单聊路径**：本次未单独验证 Codex 单聊的 `external.phase` 渲染，单聊实窗体验仍待补验。

### 模板编辑器对 Codex/Antigravity 与空 Provider 缺内联指引【已落地】
- **说明**：change `improve-external-turn-progress-and-template-guidance` 已在 `web/src/components/TemplatesPage.tsx` 补齐无 Provider 列表提示（`templates-no-providers-hint`，仅干净加载后为空时显示，加载中/失败不误闪）及表单「执行方式」栏无外部执行器指引（`template-external-provider-hint`，存在已配置或本地探测的 Codex/Antigravity 时自动隐藏）；已通过 Vitest 5 态单测及唯一开发版真实 GUI 截图核验。
