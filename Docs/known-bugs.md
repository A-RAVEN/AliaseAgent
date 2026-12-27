# Known Bugs

> **禁止另行采集对话数据。** 通过现有 CLI 直接核对原群相关成员的真实上下文和已有记录。禁止另设监听、轮询抓取、导出正文、复制数据库或另存快照。截图只核对界面，不能只凭前端消息判定对话过程。历史材料保留原结论及限制，不作为新的取证指令。
>
> **2026-12-27 清理说明**：已逐项核对当前源码，移除已修复且归档/落地验证的历史条目（含 `model_gateway` HTTP 400 `http_status_ok` 守卫、`TempDir` / `skill_tool` 宽字符路径、`Rate guard` `[live]` tag、`subprocess` 起进程失败诊断、`spill` `next_offset`/`nearest_valid_offset`、空输出省略 0 字节 spill、群聊 Markdown 表格与换行、`improve-chat-tool-experience` 11 项、混合群换群主、Kimi 代理摘要 HTTP 400 等）。以下仅保留**当前源码中仍未解决或待复核**的缺陷与已知限制。

---

## 1. 测试与 Sidecar 遗留项

### `ffi_tracing_test.cpp` 缺 300 事件环形缓冲区回绕与 dump 格式测试
- **相关文件**：`sidecar/test/ffi_tracing_test.cpp`
- **现状（2026-12-27 已核源码）**：仅含 3 个基础测试（`ring buffer populated during dispatch`、`records tool calls`、`records thinking`），未覆盖 256 槽环形缓冲区写入 300 事件后的回绕行为与 dump 输出格式断言。

### `grep_file` 结果顺序依赖 ripgrep 多线程遍历顺序（未传 `--sort path`）
- **相关文件**：`sidecar/src/tools.cpp`（`grep_file` 构造 `rg --json` 参数）
- **现状（2026-12-27 已核源码）**：`rg` 参数未带 `--sort path`，同一查询多次或并发执行时命中集合相同但文件块先后顺序不确定。集成测试已改为无序集合对比，产品侧如需确定性排序需独立变更并同步规格。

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

> 以下源自 2026-12-05 外部 harness 实测报告与主循环实证，扣除 F1 及 12-05 已修项后仍留存的待复核/待改进条目；采纳进具体 change 前须先在当前代码复核。

### 批量 `edit_file` 多次匹配失败时未定位匹配行号【待复核】
- **说明**：F1 已为批量 `edit_file` 重叠编辑补充 `pairs` 定位，但单条编辑命中多处导致整批拒绝时，是否给出失败编辑序号与全部匹配行号仍待复核。落点 `sidecar/src/tools.cpp`。

### 外部轮次长时间「正在生成…」缺少阶段进度解释
- **说明**：Codex / Antigravity 外部轮次在进程启动、thread 建立、网络重试或传输回退期间，界面只显示「正在生成…」，慢与卡死不易区分。期望把阶段状态外露到过程区。

### 模板编辑器对 Codex 缺空态引导【待复核】
- **说明**：当尚未配置 Codex provider 时，模板编辑器缺少「先去 Providers 页添加」的可发现指引（需结合 `web/src/components/TemplatesPage.tsx` 现状复核）。

### 交卷/提醒循环可见性与人工跳过出口
- **说明**：当成员因系统性故障反复无法正常交卷时，界面缺少当前重试次数/耗时展示与「跳过该成员」出口（注意任何熔断设计须尊重既有不设硬重试上限裁定，需用户拍板）。

### 外部 `thread/resume` 失败重建后缺少上下文恢复点标记
- **说明**：`thread/resume` 失败新建 thread 时，聊天流缺少恢复点提示及该成员有权看到的近期公开上下文补喂。

### 内部错误/协议术语偶发直达聊天流
- **说明**：部分未收编的内部事件/错误码文本仍可能直接出现在用户可见消息流，需持续归口为面向用户的清晰说明并把协议细节留在日志/成员视图。

### 群成员连续二次添加疑似竞态静默失败【待复核】
- **说明**：历史验收脚本连续添加两名成员时曾观测第二次未入库，需手工或在当前 Web 前端确认是否仍可复现。

### 外部原生命令后端与内置 `run_command` 差异未在工具卡标注
- **说明**：内置 `run_command` 限制在工作区内，而 Codex 原生命令不受此限；调用记录中未标注实际执行后端与 `cwd`。
