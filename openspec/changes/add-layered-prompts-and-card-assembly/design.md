# Design: 统一五层系统提示词加载、群级数据库片段组装与卡片/气泡框 UI（阶段 O1）

## Context

当前 `rust/core-host/src/native/chat/model.rs`（`Config::load_from`）已支持模板 `system_prompt`、`prompt_snapshots`、`prompt_common_notes`、`private_notes`、`overrides.systemPromptAppend`、`group_prompts::member` 与 `standing_requirements`；SQLite 中也已存在完整的版本化场景素材库（`prompt_scenes` / `prompt_items` / `prompt_revisions`）。本设计在此基础上补齐全局/工作区文件系统规则层、群级数据库片段组装、KV Cache 兼容归因、纯 CLI 实窗可达与卡片/气泡框 UI，不新建平行数据库，也不破坏已有旧会话快照与既有单测契约。

## Goals / Non-Goals

**Goals**
- 通过单一事实源函数 `native::chat::model::prompt_layers::assemble(...)` 供 `Config::load_from`、`prompt.layers.inspect` 与 `prompt.preview` 共同复用，落实五层顺序与覆盖边界：**L0 全局文件 → L1 工作区项目文件 → L2 群共享数据库片段 → L3 模板/成员快照、群公告、私有备注与实例追加（保持原内部顺序） → L4 运行时协议（不可覆盖）**。
- 复用现有 `prompt_items` / `prompt_revisions` 表为群提供有序的共享片段组合（限定 `kind='fragment'`、禁止重复 `item_id`、规范落盘 `prompt_items.scene_id`），与模板/成员级组合共用同一套数据库与 UI 气泡组件。
- 彻底分离 `prompts::bind()`（仅写入 L3 不可变实例快照 + 建成员时刻的 `common_notes` 历史）与五层 `prompt.preview`，绝不把磁盘 L0/L1 或动态 L2 冻死进 `prompt_snapshots` 导致双份注入。
- 保持单轮/同活跃工作内 KV Cache 100% 静态冻结；通过 `forecast::Previous.prompt_layers_hash` 与 `usage::Record::begin_inner` 将跨轮规则文件或群片段改动归因为 `prompt_layers_changed` 而非 `unexpected_mutation`。
- 复用既有 `fold::tokens` 提供按模型上下文窗口比例（10%）派生的文件层体积预算与安全路径边界校验（复用 `independent.rs` 风格的 Windows `\\?\` 规范化与组件级前缀校验防符号链接逃逸）。
- 升级 Web 端提示词展示与组合界面为清晰的卡片网格与圆角气泡框拼装，全量通过 `web/src/tokens.test.ts`（严格使用 `spacingScale` 整数档、零裸 hex、零任意值）、归档只读态与移动端权限边界约束。

**Non-Goals**
- 不引入第二套提示词数据库或外部规则同步服务。
- 阶段 O1 不新增模板级 `load_workspace_instructions` 配置键（`loadWorkspaceInstructions` 归口在群/会话级，默认 `true`，避免牵连 `config.json` 模板 schema 与 `configuration.md` 扩散）。
- 不改动 `rust/core-host/src/compaction_plan.rs` 及任何上下文压缩阈值规则（R1–R4）。
- 不新增聊天区工具按钮或复杂配置向导弹窗；默认零配置自动生效。
- 不为 Codex / Antigravity（ACP）外部执行器强行重复塞入工作区 `AGENTS.md`/`CLAUDE.md`。

## Decisions

### 1. 单一事实源五层组装顺序与向后兼容保证
在 `rust/core-host/src/native/chat/model/prompt_layers.rs` 实现唯一事实源 `assemble(...)`，供 `Config::load_from`、`prompt.layers.inspect` 与 `prompt.preview` 共用，产出有序 `Vec<PromptLayerEntry>`、`prompt_layers_hash: String` 与渲染后的 `system: String`：

1. **L0 · `global_file`**：探测 `core.root.join("AGENTS.md")`。先规范化（剥离 Windows `\\?\` / `\\?\UNC\` 前缀并做组件级前缀比对），必须位于 `canonical(core.root)` 内且为常规 UTF-8 文件；符号链接逃逸、非 UTF-8 或不可读时记录 `status: "skipped"` + 原因，绝不使 `Config::load` 返回 `Err`。
2. **L1 · `workspace_file`**：
   - 开关解析：读取 `sessions.overrides_json["loadWorkspaceInstructions"]`（在 `model.rs:274-286` **显式拆分 `session_overrides` 与 `member_overrides`**，防止 `member.is_some()` 时被 `group_members.overrides_json` 覆写），省略时默认为 `true`。
   - 外部执行器去重：当 `cfg.external() == true`（`codex` / `antigravity`）时默认跳过 L1 注入，并在元数据记为 `status: "skipped", reason: "external_harness_native_discovery"`。注：对已复用的既有 Codex / Antigravity 线程，L0/L2 变更在新建或重建/恢复线程时通过 `system` 生效，不会通过 `external/delivery.rs::announcement()` 重复拼发整段规则文件（文档中明确写清该边界）。
   - 仓根探测：从 `canonical(workspace)` 向上查找最近含 `.git`（目录或文件，兼容 worktree/submodule）的祖先作为 `repo_root`；若存在则按 `repo_root → ... → workspace` 从外到内遍历，否则仅检查 `workspace`。每级优先读 `AGENTS.md`，同级缺失时回退读 `CLAUDE.md`（同级并存时仅加载 `AGENTS.md`）。每个命中文件必须经规范路径校验位于允许根（`repo_root` 或 `workspace`）边界内。
3. **L2 · `group_fragment`**：
   - 新增增量表（`schema.sql` 与 `database.rs` `initialize` 的 v37 无条件段，保持 `VERSION = 37`）：
     ```sql
     CREATE TABLE IF NOT EXISTS prompt_group_fragments (
       session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
       position INTEGER NOT NULL,
       scene_id TEXT NOT NULL,
       item_id TEXT NOT NULL,
       revision INTEGER NOT NULL,
       PRIMARY KEY (session_id, position)
     );
     ```
   - 写入校验（`group.create` / `group.update`）：
     - 只允许 `kind == 'fragment'` 且目标修订在 `prompt_items` / `prompt_revisions` 中可读（支持引用场景自身或 `shared` 场景），拒绝 `kind == 'role'`、归档条目或不存在修订（返回 `-32602`）；
     - 同一群内拒绝重复 `item_id`（与模板组合 `prompts.rs:274` 保持一致）；
     - 落库时规范写入 `prompt_items.scene_id`；
     - `group.update` 在修改 `sharedFragments` 或 `loadWorkspaceInstructions` 时，显式更新 `sessions.rs` 的 `notes_only` 判定（不误判为仅公告绕过校验），并调用 `require_active(&db, id)?` 拦截已归档群写操作；允许空闲群及非冲突状态下更新并在下一轮请求生效；
     - `group.list`、`group.create`（含幂等重放）、`group.update` 与 `group.view` 均读回 `sharedFragments`（有序 `[{sceneId, id, revision, name?}]`）与 `loadWorkspaceInstructions`（默认 `true`）。
4. **L3 · 模板、公告与成员层（保持原顺序与不可变快照隔离）**：
   - 保持现有顺序不变：`prompt_snapshots` 非 notes 段（或 `template.system_prompt`）→ `prompt_common_notes`（群公告）→ `private_notes` → `overrides.systemPromptAppend`。
   - **关键不变量**：当 L0、L1、L2 均为空时，渲染产出与现有 `model.rs:403-460` **逐字节完全一致**，既有 `group_prompts.rs:137` 与 `store/tests.rs:633` 100% 保持通过。
   - **快照彻底解耦**：`prompts::bind()` 仅调用内部 L3 快照组装函数（不夹带 L0/L1/L2/L4）；同时 `model.rs:406-410` 消费 `prompt_snapshots` 时防守性过滤 `global_file | workspace_file | group_fragment | runtime`，杜绝任何双份注入。
5. **L4 · 运行时协议层（不可覆盖）**：
   - 保持现有顺序不变：`group_prompts::member` → 子 Agent 提示 → `当前工作目录` → `standing_requirements` → `surface()` 中的 `group_prompts::round`。

每个非空 L0、L1、L2 段在拼入 `system` 时带确定性极简中文标题前缀（如 `[全局规则 · AGENTS.md]`、`[项目规则 · AGENTS.md]`、`[群共享片段 · <name> v<rev>]`），绝不夹杂时间/计数等动态字段；L3 现有段不加额外前缀以保逐字节兼容。

### 2. 窗口比例派生预算与安全降级
- 复用既有统一估算器 `rust/core-host/src/native/chat/fold.rs` 的 `tokens(...)`（提升为 `pub(in crate::native)`，不另造新估算器）。
- 文件层（L0 + L1 合计）预算上限为 `max_file_tokens = ((model_window as f64) * 0.10).floor().max(1.0) as i64`（换模型窗口自动伸缩，绝无写死绝对 token 常数）。
- 若 L0+L1 累计超过 `max_file_tokens`，按顺序保留先加载内容，在触发超限的文件处按 UTF-8 字符边界截断并附加一行提示：`[规则文件已按窗口比例截断，完整内容位于 <display_path>，需要时可用 read_file 查看]`（移动端视图中 `<display_path>` 仅展示相对路径/文件名），并在 `promptLayers` 元数据标注 `status: "truncated", reason: "window_budget_exceeded"`。

### 3. KV Cache 冻结与前缀变更归因（精确对齐源码）
- `Config::load_from` 在新请求/新委托入口执行一次，整轮工具循环复用同一 `cfg.system`，保证同一活跃工作内连续工具调用 `prefixChanged = false`。
- 在 `rust/core-host/src/native/chat/usage/forecast.rs` 的 `Previous` 结构体新增 `pub prompt_layers_hash: String`（同步更新单测构造体），在 `usage.rs::Record::begin_inner`（`usage.rs:300-316`）比对顺序为：`config_hash` 变化 → `"config_changed"`；否则若 `prompt_layers_hash` 变化 → `"prompt_layers_changed"`；否则若 `prefixHash` 变化 → `"unexpected_mutation"`；同步将 `promptLayersHash` 持久化写入 `gateway_attempts` 的 `record.data` 并在 `usage.rs:362` 更新 `turn.state.previous`。
- `CacheGuard::observe`（`model.rs:797-798`）仅将 `prefixChangeReason == Some("unexpected_mutation")` 计为 `unexpected_prefix_mutation` 异常，因此合法的 `prompt_layers_changed` 不会误触发缓存雪崩保护。

### 4. 管理 RPC、移动端安全边界、纯 CLI 与 `workspace.show` 实窗可达
- **显式 `device` 路由与移动端防护（`rpc.rs`）**：
  - 将 `prompt.layers.inspect` 与 `prompt.preview` 在 `rpc.rs::route` 显式路由并传入 `device: Option<&str>`（不走无 `device` 的 `store::handle` 兜底，满足 `route_contract.rs` 静态检查），并将 `prompt.layers.inspect` 登记到 `check_mobile`（只读查询）。
  - **移动端（`device.is_some()`）强制边界**：① 禁止在 `prompt.layers.inspect` 或 `prompt.preview` 的草稿模式中自由传入主机 `workspace` 路径探测磁盘文件（仅允许按已存在 `sessionId` / `groupId` 检查）；② 剥离所有响应中的本机绝对路径（含 `layers[].path`、`segments[].path` 与截断提示文案内的路径，仅保留相对路径或文件名）。
- **`group.view` 全成员透出（含外部执行器分支）**：
  - 在 `sessions.rs::group_view` 对所有未移除成员（含 `external == true` 早分支）统一返回 `promptLayers`（摘要元数据）与 `promptLayersHash`；并在 `web/src/group/model.ts`（`MemberSnapshotState` 与 `snapshotStateFromView`，含 `view.external === true` 分支）透传至 `GroupView.tsx`。
- **纯 CLI 扩展**：
  - `methods.json` 与 `public_extensions_v1.json` 登记 `prompt.layers.inspect`（锚定 `prompt.snapshot`, `after: true`），确保 `offline_discovery_matches_the_frozen_public_contract` 通过；`web/src/protocol.ts` 中 `GROUP_RPC_METHODS` 仅保持 `group.*` 方法不变；
  - `dev-group open` 新增可选重复参数 `--group-fragment <sceneId>:<itemId>:<revision>`（校验 3 段非空、正整数修订号）与 `--no-workspace-instructions`（先于取参分支处理、拒绝重复），同步更新 `usage.txt`；
  - `participant create` 严格白名单新增可选布尔 `loadWorkspaceInstructions`（默认 `true`）。
- **`workspace.show` / `workspace.inspect` 扩展支持 `promptLibrary`**：
  - 在 `rust/core-host/src/native/workspace.rs`、`web/src/workspaceEditor.ts` 与 `web/src/App.tsx` 为 `workspace.show` 新增 `target: "promptLibrary"`（无额外必填字段），支持纯 CLI 直接在真实可见桌面窗口打开场景素材库并核验卡片网格；
  - 群设置抽屉（`workspace.show { target: "groupSettings", id }`）直接呈现「群共享片段」气泡组装区与工作区规则开关；成员视图（`workspace.show { target: "group", id, memberId }`）内提供默认可见或显式展开的「已加载规则来源（L0–L4）」只读气泡列表，确保纯 CLI 实窗验收 100% 可达。

### 5. Web 卡片网格与气泡框拼装 UI
严格遵守 `web/src/tokens.test.ts`（零裸 hex、零注释内 `#hex`、零 Tailwind 任意值、间距仅取 `spacingScale = [4, 8, 12, 16, 24, 32, 48, 64]` 即 Tailwind `0/1/2/3/4/6/8/12/16`，绝不使用 `p-1.5`/`py-0.5` 等半格类；手机宽 `index.css` 44px 触控规则下只读标签胶囊使用 `<span>` 而非 `<button>`，操作行加 `flex-wrap`）：
- **素材库卡片网格（`PromptLibrary.tsx` `Search`）**：
  - `grid grid-cols-1 gap-3 sm:grid-cols-2`，每张卡片为 `rounded-panel border border-line bg-surface p-3 hover:bg-surface-2`；
  - 顶部显示类型胶囊（`角色卡` 用 `rounded-full border border-accent px-2 text-xs text-accent`，`片段` 用 `rounded-full border border-line px-2 text-xs text-muted`）、名称与版本徽章 `vN`；
  - 保留既有 `PromptLibrary.test.tsx` 可访问语义（如 `查看` 按钮、`listitem` 内 `上移` 按钮、`本次共用说明` label 与 `data-workspace-field="commonNotes"`）。
- **气泡框拼装区（`PromptBubbleCard` + `CompositionEditor` + `GroupSharedFragmentsEditor`）**：
  - 角色卡主气泡：`rounded-panel border border-accent bg-surface p-3`；
  - 数据库片段气泡：`rounded-panel border border-line bg-surface-2 p-3`（带序号徽章 `#1`、`#2`…，支持展开/折叠正文与紧凑 `上移`/`下移`/`移除`）；
  - 自动文件规则气泡（只读预览与真实上下文）：`rounded-panel border border-dashed border-line bg-surface p-3`（带路径与 `已加载`/`已截断`/`已跳过` 徽章）。
- **群创建克制与归档只读态**：
  - 建群向导 `ConfiguredCreation` 中新增的群共享片段与工作区规则开关默认放在折叠区内（严守首屏克制规范），并纳入 `unfinished` 重连恢复缓存与 `data-dirty`；
  - `GroupSettingsDialog` 中新增控件全部绑定归档只读禁用态（`disabled={writesBlocked || ...}`）与 `dirty` 追踪。

## Risks / Trade-offs

- **既有测试逐字节兼容**：通过保持 `common_notes` 在 L3 原位且拆离 `prompts::bind()` 与五层 `preview()`，L0/L1/L2 为空时所有旧会话与单测（含 `group_prompts.rs:137`、`store/tests.rs:633`）产出逐字节一致。
- **高频只读 `Config::load` 调用**：工具授权路径多处调用 `Config::load`，磁盘规则读取必须容错（不可读/损坏仅记 `skipped` 不返 `Err`）且不持全局写锁。
- **工作区为本仓库本身时的开发版实测**：唯一开发版建群选 `E:\Projects\AliasAgent` 时会自动加载本仓库 `AGENTS.md`（约 18KB），在 1M 模型窗口 10% 预算内可完整加载；小窗口截断与符号链接逃逸由确定性 Rust 单测全面覆盖。
