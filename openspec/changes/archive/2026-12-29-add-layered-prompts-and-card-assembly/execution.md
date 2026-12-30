# Execution Record — `add-layered-prompts-and-card-assembly`（阶段 O1）

- **状态**：**已完成、独立后审 `50c6cdab` `VERDICT: PASS` 并归档**
- **日期**：`2026-12-29`
- **基线提交**：`926d944`（`Propose pre-reviewed Stage O (O1 layered prompts & card UI, O2 retry visibility & skip)`）
- **前审复核**：`da4dda80-ad5f-4705-b020-24e40fd8053b`（`VERDICT: PASS`）
- **环境**：唯一开发版 `E:\Projects\AliasAgent\shell\dist\AliasAgent.Desktop.exe --profile dev`（数据根 `%USERPROFILE%\.aliasagent-dev`，端口 `16706`）；日常正式版 `1.8.6` 未触碰且未启动。

---

## 1. AliasAgent 委派核对表（`unattended-long-task` 三道可核门禁）

开发群定位：
- **群名**：`实战·阶段O1 五层提示词加载与气泡卡片组装`
- **groupId**：`f82c8c75-9251-489f-94b4-4ed8df8f81da`（唯一开发版 `%USERPROFILE%\.aliasagent-dev`，保留在侧栏）
- **调用者**：`dcac17d0-fa47-4d83-bae8-346b767cbf23`（`Antigravity·F3验收`）
- **成员预设**：`开发群主:general:dev-owner`（`6f1d94f6`）、`开发编码员:general:dev-coder`（`aad3e1c8`）、`代码审查员:general:dev-reviewer`（`025b2095`），网关模型 `magpie / deepseek/deepseek-flash`
- **后台运行**：`AliasAgent.Desktop.exe --profile dev --background`（PID `31340`，运行 1h02m07s，`DEV_BG_ALERTS=0 EXIT=0`）
- **阶段 N 缓存修复实战表现**：
  - Batch 1（Rust 核心 + CLI + 群内审查与修复）：404 次请求、458 次工具调用，**`cache_hit_ratio = 95.89%`**（读缓存 `67,449,600` / 未命中 `2,889,129`），`cacheAnomaly = null`；
  - Batch 2b（Web 卡片/气泡框 UI + 单测 + 文档与回归手册 + 群内审查与修复）：236 次请求、231 次工具调用，**`cache_hit_ratio = 96.64%`**（读缓存 `76,462,976` / 未命中 `2,654,582`）。

| 任务项 | 标注归属 | 群 ID | 委托 `requestId` / `clientRequestId` | 实际执行者 | 若主 Agent 补齐/跳过委派的具体原因 |
|---|---|---|---|---|---|
| `1.1` `prompt_group_fragments` 增量表（v37） | `[AliasAgent 开发群]` | `f82c8c75-9251-489f-94b4-4ed8df8f81da` | `1ad6a505-48ab-43af-8a2d-7ea2a3e725c5` (`stage-o1-batch1-rust-20261229`) | AliasAgent 开发群（`W2b70186f` `done`） | 无跳过 |
| `1.2` 五层单一事实源 `prompt_layers.rs`、预算与防逃逸 | `[AliasAgent 开发群]` | `f82c8c75-9251-489f-94b4-4ed8df8f81da` | `1ad6a505-48ab-43af-8a2d-7ea2a3e725c5` (`stage-o1-batch1-rust-20261229`) | AliasAgent 开发群（`W8aef91f8` `done`） | 无跳过 |
| `1.3` `forecast::Previous`、`prompt_layers_changed` 与 `group.view` | `[AliasAgent 开发群]` | `f82c8c75-9251-489f-94b4-4ed8df8f81da` | `1ad6a505-48ab-43af-8a2d-7ea2a3e725c5` (`stage-o1-batch1-rust-20261229`) | AliasAgent 开发群（`Wbc4549da` `done`） | 无跳过 |
| `1.4` `bind()` 拆离、群片段 CRUD、移动端防护与 `workspace.show(promptLibrary)` | `[AliasAgent 开发群]` | `f82c8c75-9251-489f-94b4-4ed8df8f81da` | `1ad6a505-48ab-43af-8a2d-7ea2a3e725c5` (`stage-o1-batch1-rust-20261229`) | AliasAgent 开发群（`Wfa27f271` + 审查修复 `W55a1ba42` 全 `done`） | 无跳过 |
| `2.1` 纯 CLI `dev-group open`、`methods.json` 与 `public_extensions_v1.json` | `[AliasAgent 开发群]` | `f82c8c75-9251-489f-94b4-4ed8df8f81da` | `1ad6a505-48ab-43af-8a2d-7ea2a3e725c5` (`stage-o1-batch1-rust-20261229`) | AliasAgent 开发群（`Wa446d84d` `done`） | 无跳过 |
| `2.2` Web 卡片网格与气泡框拼装 UI、群设置与成员规则来源 | `[AliasAgent 开发群]` | `f82c8c75-9251-489f-94b4-4ed8df8f81da` | `c1c048f3` (`stage-o1-batch2-web-docs-20261229`) + `8938322d` (`stage-o1-batch2b-web-docs-20261229`) | AliasAgent 开发群（`Wa202dd01` / `Wc97eb4db` / `Wbd5f196e` + 审查 `W6e5f78d6` / 修复 `W595841ab` 全 `done`） | 无跳过 |
| `2.3` Rust/CLI 与 Web Vitest 确定性单测 | `[AliasAgent 开发群]` | `f82c8c75-9251-489f-94b4-4ed8df8f81da` | `1ad6a505` + `8938322d` | AliasAgent 开发群（`W0ad49e80` / `We5dbe0ee` 全 `done`） | 无跳过 |
| `2.4` 5 份用户文档与回归手册同步 | `[AliasAgent 开发群]` | `f82c8c75-9251-489f-94b4-4ed8df8f81da` | `8938322d-9d66-4cfd-8d0f-4362de7c8615` (`stage-o1-batch2b-web-docs-20261229`) | AliasAgent 开发群（`W789946fe` `done`） | 无跳过 |
| `3.1` 全仓工程门禁与静态守卫 | `[主 Agent：全仓验证与门禁]` | — | — | 主 Agent | 属于主 Agent 门禁边界 |
| `3.2` 唯一开发版原地构建与实窗验收 | `[主 Agent：唯一开发版原地构建与实窗验收]` | 实测群 `b33eadd0-45e4-4cd1-b21e-56cbb623c89c` | `caf176cd` / `76ec6d4b` / `510d3240` | 主 Agent | 属于主 Agent 实窗验收边界 |
| `3.3` 记录、独立后审与归档 | `[主 Agent：收口与独立复审]` | — | — | 主 Agent + 独立后审子 Agent | 属于主 Agent 边界 |

---

## 2. 全仓工程门禁与静态守卫（Task `3.1` — PASSED）

- **Rust 6-crate 全量 `cargo test --manifest-path rust/Cargo.toml --workspace`**：
  - `aliasagent` CLI：`32 passed; 0 failed`（含 `dev_group_open_group_fragments_and_workspace_switch`、`offline_discovery_matches_the_frozen_public_contract`、`route_contract::*`、`mcp_server_subcommand_is_rejected_as_input_error`）
  - `aliasagent-core`：`532 passed; 0 failed; 29 ignored`
  - `task_cli` + audio/music crates：`15 passed; 0 failed`
  - 合计：**579 passed, 0 failed, 29 ignored, 0 compiler warnings**
- **Web `npx tsc --noEmit && npm run build && npx vitest run --maxWorkers=4`**：
  - TypeScript 零错误，`web/dist` 生产构建成功；
  - Vitest：**70 test files, 795 tests passed, 0 failed**（含 `tokens.test.ts`、`PromptLibrary.test.tsx`、`GroupView.test.tsx`、`TemplatesPage.test.tsx`、`App.workspace.test.tsx`、`protocol.test.ts`）。
- **静态与保护守卫**：
  - `openspec validate add-layered-prompts-and-card-assembly --strict`：Valid (`exit 0`)
  - `python scripts/sync_regression_cases.py --check`：Passed（`2,964 + 25 = 2,989` 条）
  - `python scripts/check_native_sources.py`：Passed（`4,794` project files）
  - 保护边界（`rust/core-host/src/compaction_plan.rs`、`sidecar/`、`shell/`、`android/`、`openspec/changes/archive/*`）：零修改；零引入 `mcp-server`。
- **原地构建的唯一开发版二进制 SHA-256**：
  - `E:\Projects\AliasAgent\rust\core-host\target\debug\aliasagent-core.exe`：`FF29A98D80D195BE476249D7029F08702BF49BBA13132C77418B3C6BA41DCA94`
  - `E:\Projects\AliasAgent\rust\core-host\target\debug\aliasagent.exe`：`A05C9BD650445FDBCBF5C707538634410C3F3A6223BB25ED793859A6C65B64D3`

---

## 3. 唯一开发版真实用户路径验收证据（Task `3.2` — PASSED）

- **实测实例与收尾**：唯一开发版 `E:\Projects\AliasAgent\shell\dist\AliasAgent.Desktop.exe --profile dev`（PID `56068`，数据根 `%USERPROFILE%\.aliasagent-dev`，端口 `16706`），全程实时 stderr 监听 **`DEV_O1_ALERTS=0 EXIT=0`**，`core.shutdown --empty` 优雅退出后 `PROCS=0`、`PORT_16706_LISTEN=False`。
- **实测场景与群定位（保留在开发版活跃列表，未删除/未隐藏）**：
  - 场景：`O1验收场景`（`sceneId = e52ce919-2bfe-4bb3-978d-665958150106`）
  - 共享片段：`O1编码规范片段`（`eae904a0-a1d4-4c52-9cac-c35064d25ad8:v1`）与 `O1结论格式片段`（`454e527d-06a1-4fb6-9b5f-3c527e4254d9:v1`）
  - 验收群：`验收·阶段O1 五层提示词与气泡卡片实测群`（`groupId = b33eadd0-45e4-4cd1-b21e-56cbb623c89c`，`ownerMemberId = 06edadee-a138-4a73-b1c2-76ee8541e8b8`）
- **五层诊断核对（`prompt.layers.inspect` + `group.view`）**：
  - 初始 `promptLayersHash = 2ef6141ee013bc58b07f36c3966bd62ee23ccb3fd2c70f0724dae71dfa648d68`，`GV_LAYERS_COUNT = 8`：L0（`AGENTS.md` `skipped`）、L1（`E:\Projects\AliasAgent\AGENTS.md` `loaded`）、L2（2 条 `group_fragment` `v1` `loaded`）、L3（`append` `loaded`）、L4（3 条 `runtime` `loaded`）。
- **防假绿双轮真实网关实测（`context.usage.list` 逐请求原件核对）**：
  - Round 1（`requestId = caf176cd-1bb3-4169-88ea-51f8eecd00d2`，强制调用 `read_file` 读取 `rust/Cargo.toml` 前 12 行）：
    - `ord=5555`（`main`）：`prefixChanged=False`、`prefixChangeReason="initial"`、`promptLayersHash=2ef614...`、`cacheAnomaly=null`
    - `ord=5556`（`tool`）：**`prefixChanged=False`**、真实缓存命中 **`97.56%`**、`cacheAnomaly=null`（证明单轮工具调用前缀 100% 冻结！）
  - 经 `group.update` 将 `sharedFragments` 更新为仅保留 `O1编码规范片段:v1` 后发起新轮次（`requestId = 510d3240-4dc4-4d14-bca0-165ec563d7e3`）：
    - `ord=5559`（`main`）：**`prefixChanged=True`**、**`prefixChangeReason="prompt_layers_changed"`**、`promptLayersHash=0c08d0b3...`、**`cacheAnomaly=null`**（且共享 L1 前缀命中 `62.11%`）；
    - `ord=5560`（`correction`）：**`prefixChanged=False`**、真实缓存命中 **`97.51%`**、`cacheAnomaly=null`；且模型回复明确核实上下文已更新为仅剩「O1编码规范片段 v1」。
- **纯 CLI 驱动真实可见窗口截图（零鼠标/零 UI 自动化，已逐像素核对；含后审修复重拍 `DEV_O1_R2_ALERTS=0 EXIT=0`）**：
  - `build/history-review/stage-o1-prompt-library-v3.png`：`workspace.show {"target":"promptLibrary"}` 直达场景素材库并默认选中首个可用场景，实窗清晰呈现响应式卡片网格（天蓝强调色「角色卡」胶囊、标题、版本号 `v1` 胶囊、摘要与「查看」按钮）；
  - `build/history-review/stage-o1-group-settings-v2.png`：`workspace.show {"target":"groupSettings","id":"b33eadd0..."}` 可见「群共享片段与工作区规则」、`[✓] 自动加载工作区规则（AGENTS.md / CLAUDE.md）` 及圆角气泡框 `#1 ▶ O1编码规范片段 · v1`（已消除重复名称行）；
  - `build/history-review/stage-o1-member-layers-v3.png`：`workspace.show {"target":"group","id":"b33eadd0...","memberId":"06edadee..."}` 可见「已加载规则来源（L0–L4）」完整气泡流（L0 虚线气泡 `0 tokens · 0 字符` + L1 虚线气泡 `AGENTS.md` + L2 `#1` 实线群共享片段气泡 + L3/L4 实线气泡 + 真实上下文 `网关输入 8664（含缓存分项）`、`缓存命中 97.5%`）。

---

## 4. 独立后审发现与同轮闭环记录（`50c6cdab`）

- **P0-1（移动端 `prompt.layers.inspect` 泄漏 L4 绝对工作目录路径 + Windows 假绿单测）**：在 `prompt_layers.rs::redact_layers` 增加对 `当前工作目录：<绝对路径>` 的目录名降级脱敏；在 `store/tests.rs` 替换为递归遍历未转义 `Value::String` 的 `assert_no_host_path`（双路径大小写不敏感匹配）并补断言 `当前工作目录：ws`，重跑 `native::store::tests::` 42/42 全绿；
- **P1-1（`promptLibrary` 首开未默认选场景导致截图空白）**：在 `PromptLibrary.tsx` 增加首次场景加载后默认选中首个非空场景（回退 `shared`），原地重编并在唯一开发版实窗重拍 `stage-o1-prompt-library-v3.png`（`DEV_O1_R2_ALERTS=0 EXIT=0`）；
- **P1-2（`external-dev-workflow.md:284` 误写 `participant create` 支持 `sharedFragments`）**：已修正为仅支持 `loadWorkspaceInstructions`；
- **P1-3（`web-management.md` 新增章节打断 `| debug.stall |` 表格）**：已将 `| debug.stall |` 移回表格末尾，章节位于表格与 `## 测试` 之间；
- **P2-1 / P2-2**：空文本层 `tokens` 改为 `0`；移除 `GroupSharedFragmentsEditor` 重复 `summary={entry.name}` 并补齐修订替换时保留 `name: item.name`。
