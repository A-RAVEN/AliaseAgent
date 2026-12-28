# Known Bugs

> **禁止另行采集对话数据。** 通过现有 CLI 直接核对原群相关成员的真实上下文和已有记录。禁止另设监听、轮询抓取、导出正文、复制数据库或另存快照。截图只核对界面，不能只凭前端消息判定对话过程。历史材料保留原结论及限制，不作为新的取证指令。
>
> **2026-12-28 清理说明**：已逐项核对当前源码，移除已修复且归档/落地验证的历史条目（含 `model_gateway` HTTP 400 `http_status_ok` 守卫、`TempDir` / `skill_tool` 宽字符路径、`Rate guard` `[live]` tag、`subprocess` 起进程失败诊断、`spill` `next_offset`/`nearest_valid_offset`、空输出省略 0 字节 spill、群聊 Markdown 表格与换行、`improve-chat-tool-experience` 11 项、混合群换群主、Kimi 代理摘要 HTTP 400、`grep_file --sort path` 确定性排序、`AddMemberDialog` 连续添加成员竞态、命令类工具卡后端归属与执行目录标注、外部 `thread/resume` 失败重建恢复点与近期公开片段补喂、Web 用户错误归口与 `group_route` 协议术语清理等）。以下仅保留**当前源码中仍未解决或待复核**的缺陷与已知限制。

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

### 外部轮次长时间「正在生成…」缺少阶段进度解释【代码与单测已落地，真实外部账号实测待验】
- **说明**：change `improve-external-turn-progress-and-template-guidance` 已在 Rust `core-host`（`external.rs` / `external/acp.rs`）与 Web 单聊/群聊前端（`App.tsx`、`events.ts`、`render.ts`、`MessageList.tsx`、`GroupView.tsx`）实现瞬态 `external.phase` 事件推送（`starting` / `thread` / `sending`）与成员隔离渲染，且已通过 Rust 6-crate 全测与 Web Vitest 单测。因无人值守验收环境本机 `codex.auth.status` 为 `signedOut`（按规则不发起登录），真实外部账号端到端轮次观感待有已登录外部账号时补验。

### 模板编辑器对 Codex/Antigravity 与空 Provider 缺内联指引【已落地】
- **说明**：change `improve-external-turn-progress-and-template-guidance` 已在 `web/src/components/TemplatesPage.tsx` 补齐无 Provider 列表提示（`templates-no-providers-hint`，仅干净加载后为空时显示，加载中/失败不误闪）及表单「执行方式」栏无外部执行器指引（`template-external-provider-hint`，存在已配置或本地探测的 Codex/Antigravity 时自动隐藏）；已通过 Vitest 5 态单测及唯一开发版真实 GUI 截图核验。

### 交卷/提醒循环可见性与人工跳过出口
- **说明**：当成员因系统性故障反复无法正常交卷时，界面缺少当前重试次数/耗时展示与「跳过该成员」出口（注意任何熔断设计须尊重既有不设硬重试上限裁定，需用户拍板）。
