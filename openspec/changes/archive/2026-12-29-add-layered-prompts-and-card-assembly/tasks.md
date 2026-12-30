## 1. Rust 核心：五层单一事实源、群级共享片段表、KV Cache 归因与安全边界

- [x] 1.1 `[AliasAgent 开发群]` 在 `rust/core-host/src/native/store/schema.sql` 与 `rust/core-host/src/native/store/database.rs`（`initialize` 的 v37 无条件执行段，确保存量 v37 库重开生效）新增增量表 `prompt_group_fragments(session_id, position, scene_id, item_id, revision)`（`ON DELETE CASCADE`），保持 `VERSION = 37` 与既有表结构零破坏。
- [x] 1.2 `[AliasAgent 开发群]` 在 `rust/core-host/src/native/chat/model/` 新增单一事实源模块 `prompt_layers.rs` 并接入 `model.rs`（`Config::load_from`）与 `fold.rs`（提升 `fold::tokens` 为 `pub(in crate::native)` 复用统一估算器）：
  - 在 `model.rs:274-286` 显式拆分 `session_overrides` 与 `member_overrides`，防止群级 `loadWorkspaceInstructions` 被成员 `overrides_json` 覆写；
  - 实现 L0（`{dataRoot}/AGENTS.md`）、L1（从 Git 仓根逐级向下至 `workspace`，兼容 `.git` 目录与文件，无仓时仅查 `workspace`，每级优先 `AGENTS.md` 回退 `CLAUDE.md`；对 `cfg.external()` Codex/Antigravity 外部执行器默认跳过 L1 记 `external_harness_native_discovery`；复用 `independent.rs` 风格 Windows `\\?\` 规范化与组件级前缀校验防符号链接逃逸）、L2（`prompt_group_fragments` 按 `position` 顺序）、L3（保持既有模板/快照 → `prompt_common_notes` → `private_notes` → `systemPromptAppend` 顺序，且对 `prompt_snapshots` 防守性过滤非 L3 source）与 L4（既有运行时协议不可覆盖）；
  - 实现按模型上下文窗口 10% 派生的 L0+L1 文件预算截断（UTF-8 字符边界安全截断 + 文件路径提示，零写死绝对 token 常数；文件不可读/非 UTF-8 仅记 `skipped` 绝不令 `Config::load` 返回 `Err`），生成有序 `promptLayers` 元数据与 `promptLayersHash`。
- [x] 1.3 `[AliasAgent 开发群]` 在 `rust/core-host/src/native/chat/{usage/forecast.rs,usage.rs,model.rs}` 为 `forecast::Previous` 新增 `prompt_layers_hash: String`（同步更新单测构造体），持久化 `promptLayersHash` 至 `gateway_attempts` 并在 `usage::Record::begin_inner` 按 `config_changed → prompt_layers_changed → unexpected_mutation` 归因（单轮冻结 `prefixChanged = false`，跨轮规则/群片段变更时不误触发 `CacheGuard` `unexpected_prefix_mutation` 告警）；在 `sessions.rs::group_view` 对所有未移除成员（含 `external == true` 早分支）统一返回 `promptLayers` 与 `promptLayersHash`。
- [x] 1.4 `[AliasAgent 开发群]` 在 `rust/core-host/src/native/store/{prompts.rs,sessions.rs}`、`rust/core-host/src/native/chat/independent.rs` 与 `rust/core-host/src/native/{rpc.rs,store.rs,workspace.rs}` 实现：
  - 将 `prompts::bind()` 的不可变 L3 快照组装与五层 `prompt.preview` 彻底分离（杜绝将 L0/L1/L2 写死进 `prompt_snapshots` 导致双份注入）；
  - `group.create`、`group.update`（更新 `notes_only` 判定并补充 `require_active(&db, id)?` 拦截已归档群）与 `group.list` / 幂等重放透传 `sharedFragments`（强校验 `kind == 'fragment'`、禁止重复 `item_id`、拒绝归档/无效修订、规范落盘 `prompt_items.scene_id`，传 `[]` 清空，省略保留）与 `loadWorkspaceInstructions`（默认 `true`）；
  - `participant create` 严格白名单新增可选布尔 `loadWorkspaceInstructions`；
  - 在 `rpc.rs::route` 显式路由 `prompt.layers.inspect` 与 `prompt.preview` 并传入 `device: Option<&str>`（登记 `prompt.layers.inspect` 至 `check_mobile`）：强制禁止移动端草稿模式自由传入 `workspace` 路径探测磁盘文件，并剥离移动端所有响应与截断提示文本内的主机绝对路径；
  - 在 `workspace.rs` 为 `workspace.show` / `workspace.inspect` 新增 `target: "promptLibrary"` 支持。

## 2. 纯 CLI 透传、Web 卡片与气泡框 UI、单测与文档

- [x] 2.1 `[AliasAgent 开发群]` 扩展纯 CLI `rust/core-host/src/bin/aliasagent/dev_group.rs`（`dev-group open` 支持可重复 `--group-fragment <sceneId>:<itemId>:<revision>` 校验 3 段非空/正整数修订号，以及先于取参分支解析且拒绝重复的 `--no-workspace-instructions`），同步登记 `prompt.layers.inspect` 至 `methods.json` 与 `public_extensions_v1.json`（锚定 `prompt.snapshot`, `after: true`）并更新 `usage.txt`，确保 `route_contract`、`offline_discovery_matches_the_frozen_public_contract` 全绿且零引入 `mcp-server`。
- [x] 2.2 `[AliasAgent 开发群]` 升级 Web 提示词卡片与气泡框 UI（严守 `web/src/tokens.test.ts` 零裸色/零注释 `#hex`/零任意值/仅标准 `spacingScale` 整数档、只读标签不用 `<button>`）：
  - 更新 `web/src/{protocol.ts,workspaceEditor.ts,App.tsx}` 与 `web/src/group/model.ts`（登记 `PromptLayerEntry`、`sharedFragments`、`loadWorkspaceInstructions`、`workspace.show { target: 'promptLibrary' }`，且 `GROUP_RPC_METHODS` 仅保持 `group.*`；`snapshotStateFromView` 含 `external` 分支透传 `promptLayers`）；
  - 重构 `web/src/components/PromptLibrary.tsx`：素材库 `Search` 升级为响应式卡片网格（保留 `查看` 等既有测试语义），抽离 `PromptBubbleCard` 将 `CompositionEditor` 与新增 `GroupSharedFragmentsEditor` 的角色卡与片段升级为圆角气泡框拼装（角色卡 `border-accent` 气泡、片段编号气泡支持点击展开正文与紧凑 `flex-wrap` 调序/移除），升级 `PreviewBody` / `SavedPrompt` 按 L0→L4 串行气泡流展示（自动文件层用 `border-dashed` + 路径/状态徽章，数据库片段用实线气泡）；
  - 在 `ConfiguredCreation`（默认折叠区，同步 `unfinished` 缓存与 `data-dirty`）、`GroupEditors.tsx`（`GroupSettingsDialog` 绑定归档只读 `disabled` 与 `dirty`）、`GroupView.tsx`（成员视图默认可见或一键展开「已加载规则来源」L0–L4 气泡区）与 `TemplatesPage.tsx` 完成集成。
- [x] 2.3 `[AliasAgent 开发群]` 补充 Rust 核心/CLI 与 Web Vitest 确定性单元测试：覆盖 L0/L1 仓根→子目录顺序、`AGENTS.md` 优先回退 `CLAUDE.md`、外部执行器跳过 L1、Windows `\\?\` 与符号链接逃逸拒绝、小窗口 10% 比例截断、`prompt_group_fragments` 绑定/拒斥 `role` 卡/拒斥重复 `item_id`/归档拦截/v37 重开兼容、`prompts::bind()` 不固化 L0/L1/L2、单轮冻结 + 跨轮 `prompt_layers_changed` 不触发雪崩告警、`prompt.layers.inspect` & `prompt.preview` 移动端拒绝自由 `workspace` 与路径剥离、`dev-group open --group-fragment` CLI 解析、`workspace.show(promptLibrary)`，以及 `PromptLibrary.test.tsx`、`GroupView.test.tsx`、`TemplatesPage.test.tsx`、`protocol.test.ts`、`tokens.test.ts`。
- [x] 2.4 `[AliasAgent 开发群]` 同步更新 `Docs/user-guide/{group-chat.md,external-dev-workflow.md,agent-management-cli.md,web-core-shim.md,web-management.md}`（说明五层规则与外部执行器既有线程边界、群级片段组装与气泡卡片用法、纯 CLI 参数，并在 `web-core-shim.md` 补齐 `prompt.layers.inspect` 行），并在 `Docs/Regression/README.md` 登记新场景、运行 `python scripts/sync_regression_cases.py`。

## 3. 全仓门禁、唯一开发版真实验收与独立后审归档

- [x] 3.1 `[主 Agent：全仓验证与门禁]` 运行全量 Rust 6-crate `cargo test --workspace`（0 失败 0 警告）、Web `tsc --noEmit && npm run build && npx vitest run --maxWorkers=4`、`openspec validate add-layered-prompts-and-card-assembly --strict`、`python scripts/sync_regression_cases.py --check`、`python scripts/check_native_sources.py`，核对 `compaction_plan.rs` / `sidecar/` / `shell/` / `android/` 零越界改动。
- [x] 3.2 `[主 Agent：唯一开发版原地构建与实窗验收]` 原地更新唯一开发版二进制与 `web/dist`，在 `DesktopMonitor` 实时 stderr 监听（`DEV_ALERTS=0`）下可见启动 `AliasAgent.Desktop.exe --profile dev`：
  - 通过纯 CLI 创建测试场景与 2 条共享提示词片段，用 `dev-group open --group-fragment ...` 在 `E:\Projects\AliasAgent` 建群；
  - 核对 `prompt.layers.inspect` 与 `group.view` 均正确展示 L1（本仓库 `AGENTS.md`）+ L2（两条共享片段）+ L3/L4；
  - **防假绿双轮实测**：第一轮发送明确要求调用只读工具（如 `read_file`）的真实网关任务，使单轮产生 `main` + `tool` 至少 2 次请求，核对 `context.usage.list` 中同轮第 2 次 `prefixChanged == false`（证明单轮冻结与缓存命中）；随后经 `group.update` 更新群共享片段，发起第二轮真实网关请求核对 `prefixChanged == true`、`prefixChangeReason == "prompt_layers_changed"` 且 `cacheAnomaly == null`；
  - **纯 CLI 实窗双截屏**：经 `workspace.show {"target":"promptLibrary"}` 直达场景素材库截存卡片网格实窗截图，经 `workspace.show {"target":"groupSettings","id":"<gid>"}` / `workspace.show {"target":"group","id":"<gid>","memberId":"<mid>"}` 截存群共享片段气泡组装区与 L0–L4 虚线/实线气泡来源实窗截图；优雅 `core.shutdown` 确认端口 `16706` 释放且测试群保留在开发版。
- [x] 3.3 `[主 Agent：收口与独立复审]` 编写 `execution.md`（含完整「AliasAgent 委派核对表」、原群定位、真实验收证据与截图），启动未参与实施的独立后审子 Agent 逐项核对，待返回 `VERDICT: PASS` 后归档并同步 `Docs/RoadMap.md`、`TODO.md` 与回归手册。
