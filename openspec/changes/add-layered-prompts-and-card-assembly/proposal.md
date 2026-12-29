# Proposal: 统一五层系统提示词加载、群级数据库片段组装与卡片/气泡框 UI（阶段 O1）

## Why

AliasAgent 已具备用于角色卡与提示词片段版本管理的 SQLite 提示词库（`prompt_scenes` / `prompt_items` / `prompt_revisions` / `prompt_snapshots`），也已在阶段 N 将群聊多轮工具调用的 KV Cache 命中率稳定到 96%+。但在把 AliasAgent 投入多仓库日常开发时，当前提示词机制仍有三处明显断层：

1. **缺少全局规则层与工作区项目规则层**：代码仓库自带的规范（如 `AGENTS.md` / `CLAUDE.md`）随 Git 演进，无法也不应人工复制到 SQLite 提示词库；目前切换仓库必须手动改模板或贴进群公告，无法一套开发群模板无缝复用多项目。
2. **数据库片段无法在「群级」共享组装**：现有 `promptComposition` 只能挂在模板或单个群成员上；群级只有纯文本 `prompt_common_notes`，无法直接给整个群勾选一组数据库提示词片段让全群成员统一继承并共享靠前的 KV Cache 前缀，纯 CLI `dev-group open` 也尚未打通片段引用。
3. **提示词库与组装界面缺少卡片与气泡框层次**：现有 [PromptLibrary.tsx](file:///e:/Projects/AliasAgent/web/src/components/PromptLibrary.tsx) 以单列纯文本行、挤在一起的 `<details>` 与裸 `<pre>` 呈现，素材库不像卡片、组合区缺少「把片段气泡一个个拼装起来」的直观体验，分层预览也看不清哪些层来自自动加载的文件规则、哪些层来自数据库片段。

## What Changes

- **统一五层确定性提示词管线（L0 → L4）**：在不另建第二套提示词数据库、且严格向后兼容既有单测与旧会话快照的前提下，通过单一事实源模块 `rust/core-host/src/native/chat/model/prompt_layers.rs` 统一组装五层系统提示词：
  - **L0 全局层**：`{dataRoot}/AGENTS.md`（若存在且规范路径位于 `core.root` 内）；
  - **L1 工作区/项目层**：在群/会话 `loadWorkspaceInstructions` 开启（默认 `true`）时，若 `workspace` 在 Git 仓内则从仓根逐级向下至 `workspace`（否则仅查 `workspace`），每级优先读取 `AGENTS.md`、同级缺失时回退 `CLAUDE.md`；对 Codex / Antigravity（ACP）外部执行器默认跳过 L1 防止重复加载；
  - **L2 群共享片段层**：复用现有 SQLite `prompt_items`（限定 `kind='fragment'`、禁止重复 `item_id`）新增增量表 `prompt_group_fragments`，支持群级挂载有序数据库片段；
  - **L3 模板、公告与成员层**：保持既有 `template.system_prompt` / `prompt_snapshots`（角色卡与成员片段）→ `prompt_common_notes`（群公告）→ `private_notes` → `overrides.systemPromptAppend` 的原有顺序与不可变快照语义（在 L0/L1/L2 为空时与现有产出逐字节一致，零破坏既有快照与 `group_prompts.rs` 单测）；
  - **L4 运行时协议层**：保持既有群身份、路由、子 Agent 边界、`当前工作目录` 与 `standing_requirements` 最高权威，不可被 L0–L3 覆盖。
- **KV Cache 稳定性、按窗口比例派生预算与只读诊断**：
  - L0–L2 在单轮 `Config::load` 入口读取一次并冻结于整轮工具循环，绝不中途击穿前缀缓存；在 `usage/forecast.rs`（`Previous`）与 `usage.rs`（`Record::begin_inner`）追踪 `promptLayersHash`，跨轮因规则文件或群片段变更引起前缀变化时归因为 `prompt_layers_changed`（不误报 `unexpected_mutation` 触发 `CacheGuard` `unexpected_prefix_mutation` 告警）。
  - L0+L1 文件层预算复用既有 `fold::tokens` 估算器按模型上下文窗口比例派生（不超过窗口 10%，严守无写死绝对 token 上限），超限时按 UTF-8 边界保留头段并附文件路径提示（模型可按需 `read_file`）。
  - 新增显式带 `device` 路由的只读诊断 RPC `prompt.layers.inspect`，同步收紧 `prompt.preview` 移动端边界（禁止移动端自由传入主机 `workspace` 路径探测磁盘文件，并剥离所有主机绝对路径含截断提示内路径），并在 `group.view`（含外部执行器分支）返回结构化 `promptLayers` 元数据清单。
- **群级管理接口、纯 CLI 透传与 `workspace.show` 实窗可达**：
  - 扩展 `group.create`、`group.update`（及 `group.list` 读回）支持可选 `sharedFragments`（有序 `{ sceneId, id, revision }` 列表）与 `loadWorkspaceInstructions`（群/会话级开关，独立于 `group_members.overrides_json`）；扩展纯 CLI `dev-group open` 支持 `--group-fragment <scene:id:rev>` 与 `--no-workspace-instructions`，`participant create` 支持可选 `loadWorkspaceInstructions`（严守纯 CLI，零 `mcp-server`）。
  - 扩展 `workspace.show` / `workspace.inspect` 支持 `target: "promptLibrary"`，保障纯 CLI 驱动真实桌面窗口无人工鼠标即可完整打开并验收素材库卡片网格、群设置气泡组装区与成员分层来源。
- **Web 提示词卡片网格与气泡框拼装 UI 升级**：
  - 升级 `web/src/components/PromptLibrary.tsx` 及在 `TemplatesPage.tsx`、`GroupEditors.tsx`、`GroupView.tsx`、`group/model.ts` 的集成：素材库改为响应式卡片网格（角色卡/片段类型胶囊、版本号、摘要、标签胶囊与详情卡）；模板/群/成员组合区改为独立圆角气泡框拼装（角色卡强调边框气泡、片段编号气泡支持点击展开与调序/移除）；分层预览与真实上下文抽屉按 L0→L4 串行气泡框展示（文件规则层用虚线边框+路径/状态徽章，数据库片段用实线气泡），严格通过 `web/src/tokens.test.ts` 与归档只读态约束。

## Capabilities

### Modified Capabilities
- `scenario-prompt-library`: 新增群级共享数据库片段绑定（`prompt_group_fragments`）、五层统一预览与 `prompt.layers.inspect` 只读诊断，保持 `prompts::bind()` 不可变快照与五层预览彻底解耦。
- `agent-group-chat`: 定义 L0→L4 系统提示词分层加载、Codex / Antigravity（ACP）外部执行器 L1 去重、按窗口比例派生文件规则预算、单轮冻结与 `prompt_layers_changed` 前缀变更归因。
- `agent-management-cli`: 登记 `prompt.layers.inspect` 及扩展 `group.create`/`group.update`/`dev-group open`/`participant create` 的群级片段与工作区规则开关，并扩展 `workspace.show` 支持 `promptLibrary`。
- `web-management-ui`: 将场景素材库、模板/群/成员组合区及分层预览升级为符合设计 token 守卫的卡片网格与气泡框拼装界面，并在群创建（折叠区）/群设置中支持群级共享片段与工作区规则开关及归档只读禁用。
- `user-documentation`: 更新用户指南说明五层提示词加载优先级、`AGENTS.md`/`CLAUDE.md` 自动探测与去重、群级数据库片段组装、Web 卡片/气泡框用法及纯 CLI 用法。

## Impact

- **Rust 核心与 CLI**：`rust/core-host/src/native/store/{schema.sql,database.rs,prompts.rs,sessions.rs}`、`rust/core-host/src/native/chat/{model.rs,model/prompt_layers.rs,fold.rs,usage.rs,usage/forecast.rs,independent.rs}`、`rust/core-host/src/native/{rpc.rs,store.rs,workspace.rs}`、`rust/core-host/src/bin/aliasagent/{dev_group.rs,methods.json,usage.txt,tests.rs}`、`rust/core-host/tests/fixtures/public_extensions_v1.json`。
- **Web 前端**：`web/src/{protocol.ts,workspaceEditor.ts,App.tsx}`、`web/src/components/{PromptLibrary.tsx,TemplatesPage.tsx}`、`web/src/group/{model.ts,GroupEditors.tsx,GroupView.tsx}` 及对应 Vitest 单测。
- **文档与测试**：`Docs/user-guide/{group-chat.md,external-dev-workflow.md,agent-management-cli.md,web-core-shim.md,web-management.md}`、`Docs/Regression/README.md` 与全量回归手册同步。
- **保护边界**：不修改 `rust/core-host/src/compaction_plan.rs`（严守 R1–R4）、不动 `sidecar/` / `shell/` / `android/`、不修改历史已归档 change、绝不引入 `mcp-server`、不破坏现有 `prompt_snapshots` 对旧会话的向后兼容。
