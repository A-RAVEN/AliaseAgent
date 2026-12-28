# Session Persistence — Spec

## Purpose

规定会话与消息怎么落库、以及库结构怎么演进。核心约束：消息可带附件列（只存路径的 JSON 数组，不存字节）；升级走"只加列不改行"的迁移；读到时把 `NULL`、坏 JSON、非数组一律当成"没有附件"，并留一行日志；任何历史数据都不许因为新列而读失败。
## Requirements
### Requirement: Session storage
The system SHALL persist top-level chats as SQLite groups with stable IDs, titles and timestamps. Each member row owns its template and overrides. Existing single chats SHALL use the stored template during migration, with `general` only for previously absent names. Template names remain immutable. An explicit missing template SHALL produce an attributable error. A single-member template switch SHALL validate and update exactly one current member, reread it before constructing its replacement, and display the persisted selection after failure.

A group SHALL NOT create or restore a separate session-level Agent. All top-level entry points SHALL resolve the current members, including one-member chats. A group with multiple members rejects session-level template changes. Every top-level session remains discoverable in the session list.

#### Scenario: Create new session
- **WHEN** user creates a new chat session
- **THEN** a single transaction creates a group with the default title "New Chat", current timestamps and its first member as owner using the selected or default template

#### Scenario: Update session timestamp
- **WHEN** a message is added to a session
- **THEN** the session's `updated_at` field is set to the current time

#### Scenario: Auto-title from first user message
- **WHEN** the first user message is added to a session with the default title "New Chat"
- **THEN** the session title is updated to the first 30 characters of the message content (truncated with "..." if longer)

#### Scenario: Restore uses stored agent type
- **WHEN** a persisted single-member group with a non-default member template is restored
- **THEN** the member Agent uses the stored member template and its model and execution configuration

#### Scenario: Switch the current session template
- **WHEN** the user selects a different valid template for the sole member
- **THEN** the member template changes and subsequent requests use the replacement member configuration

#### Scenario: Switched template survives restoration
- **WHEN** a session's Agent template has been switched and the application later restores that session
- **THEN** restoration uses the newly persisted template rather than `general` or the previously selected template

#### Scenario: Invalid switch has no side effects
- **WHEN** candidate preflight finds a missing template or provider, an invalid context window, or an unknown tool
- **THEN** the error identifies the candidate and leaves the running Agent, persisted member template and selection unchanged

#### Scenario: Switch requires an existing session row
- **WHEN** the session or its sole active member no longer exists at commit time
- **THEN** the switch fails visibly and does not create or register a replacement Agent

#### Scenario: Failure restores the persisted UI value
- **WHEN** retirement, persistence, or replacement creation fails after preflight
- **THEN** the UI reports the failed stage and candidate, rereads the actual member template and displays its persisted value

#### Scenario: Stored template is missing
- **WHEN** a persisted session names an agent type that no longer exists in the template registry
- **THEN** restoration reports the missing template name and does not silently run the session with `general`

#### Scenario: Delete session
- **WHEN** user deletes a session from the sidebar
- **THEN** the session and all its messages are removed from the database (cascading delete)

#### Scenario: 组会话不创建单 Agent
- **WHEN** 启动恢复或任一单 Agent 入口遇到 `kind = group` 的会话
- **THEN** 不为它解析模板、不创建/恢复单 Agent 实例；入口返回可归因错误或路由到组视图，且没有任何单 Agent 请求使用该组的原文

#### Scenario: 多成员群拒绝会话级切换
- **WHEN** 客户端对一个有多名成员的群调用会话级切换模板
- **THEN** 请求被可归因拒绝（指明组会话没有自己的模板），组会话的 `agent_type` 与成员配置都不变

### Requirement: Message storage
The system SHALL persist all chat messages to the local SQLite database, with each message having an ID, session ID (foreign key), role (user/assistant), content, optional token count, optional tool calls JSON, optional thinking JSON, and creation timestamp.

#### Scenario: Store user message
- **WHEN** user submits a message
- **THEN** a message row is inserted with role "user", the message content, and current timestamp

#### Scenario: Store assistant response with thinking
- **WHEN** assistant finishes generating a response that includes thinking blocks
- **THEN** a message row is inserted with role "assistant", the full response content, and the thinking blocks serialized as JSON in the `thinking_json` column

#### Scenario: Store assistant response with tool calls
- **WHEN** assistant finishes generating a response that includes tool call invocations
- **THEN** a message row is inserted with role "assistant", the full response content, the tool calls serialized as JSON in the `tool_calls` column, and current timestamp

#### Scenario: Load messages for session
- **WHEN** user switches to a session
- **THEN** all messages for that session are loaded, ordered by `created_at` ascending, including thinking_json and tool_calls columns

### Requirement: Session listing
The system SHALL query and return only top-level sessions whose `parent_session_id` is `NULL`, ordered by `updated_at` descending for display in the sidebar. Child Agent run records SHALL remain queryable through the dedicated parent-id query path, but SHALL NOT appear in the ordinary sidebar list or be automatically restored as independent Agents during application startup.

#### Scenario: List sessions
- **WHEN** the app loads sessions after both top-level sessions and child Agent run records have been persisted
- **THEN** only top-level sessions are returned, sorted by most recently updated first, and every child record remains retrievable by its parent session id

#### Scenario: Empty state
- **WHEN** no top-level sessions exist in the database, including when only orphaned child run records remain
- **THEN** an empty top-level list is returned and the UI shows a "No conversations yet" placeholder

#### Scenario: Startup does not restore child runs
- **WHEN** the application restarts with a persisted child run record and its parent session
- **THEN** the parent session is restored through its stored Agent template, while the child run is neither shown as a separate chat nor used to create a running Agent automatically

### Requirement: Database initialization
The system SHALL automatically create the SQLite database file and schema (sessions table, messages table) on first launch.

#### Scenario: First launch
- **WHEN** the app launches and no database file exists
- **THEN** the database file is created with the sessions and messages tables

#### Scenario: Schema already exists
- **WHEN** the app launches and the database file already has the correct schema
- **THEN** no schema changes are applied

#### Scenario: Schema version mismatch
- **WHEN** the app launches and the database file has a different `user_version` pragma than expected
- **THEN** for known migration paths (e.g., v1→v2), a non-destructive migration is applied (e.g., ALTER TABLE ADD COLUMN) to preserve existing data; for unrecognized version gaps, the database is dropped and recreated with the current schema

### Requirement: Schema migration v2 to v3
The system SHALL add a `thinking_json TEXT` column to the messages table when upgrading from schema version 2 to version 3, preserving all existing data. The `onUpgrade` handler SHALL use specific version checks instead of a destructive else-branch.

#### Scenario: Migration from v2
- **WHEN** the database is opened with schema version 2 and the app expects version 3
- **THEN** `ALTER TABLE messages ADD COLUMN thinking_json TEXT` is executed, and existing rows retain NULL for the new column

#### Scenario: Fresh install at v3
- **WHEN** the database is created from scratch at schema version 3
- **THEN** the messages table includes the `thinking_json TEXT` column in its CREATE TABLE statement

#### Scenario: No data loss on migration
- **WHEN** the database migrates from v2 to v3
- **THEN** all existing sessions and messages are preserved (no tables are dropped)

#### Scenario: Both onCreate branches updated
- **WHEN** the database is created via either `_init` or `openAt` paths
- **THEN** both CREATE TABLE statements include the `thinking_json TEXT` column

### Requirement: Stable seq column
The messages table SHALL include a monotonic `seq` integer column (autoincrement) with a (session_id, seq) index, providing a stable total order even for messages inserted in the same millisecond. `seq` is used as the stable ordering key for compaction tree spans and for reconstructing the message sequence; the existing UI list load continues to order by `created_at` for display. The compaction tree span key SHALL include the member scope — (session_id, member_id, start_seq, end_seq) — with the member scope empty for single-agent sessions (see `context-compaction`).

#### Scenario: seq present
- **WHEN** a message is inserted
- **THEN** it receives a strictly increasing seq

#### Scenario: seq indexed for spans
- **WHEN** the compaction tree records a node span
- **THEN** it uses (session_id, member_id, start_seq, end_seq), and the (session_id, seq) index supports span queries

#### Scenario: 组会话仍只有一条 seq 序列

- **WHEN** 组会话里多个成员先后写入消息
- **THEN** 所有行共用该会话的 (session_id, seq) 序列，不存在按成员切分的第二套序号

### Requirement: Summary nodes table
The system SHALL persist the compaction tree in a `summary_nodes` table keyed by (session_id, member_id, level, start_seq, end_seq), storing summary_json (role blocks), token_cost, summary_prompt_version, model, parent_id, and covered_min/max_seq, with a leaf_owner index and a dense non-overlap constraint. The member scope SHALL be NULL for single-agent sessions (which keep the previous (session_id, level, start_seq, end_seq) semantics) and SHALL name the owning member for group sessions, whose summaries are per member's projected view. The `leaf_owner` index SHALL include the member scope — (session_id, member_id, covered_min_seq, covered_max_seq) — and every lookup and every delete-before-insert on covered ranges SHALL match the member scope with `member_id IS NULL` for a single-agent session (an `= NULL` comparison matches nothing, so the empty scope SHALL be matched as `IS NULL`). Dense non-overlap SHALL hold per (session_id, member_id) scope: two members' nodes may cover the same seq span, one member's nodes may not; and the delete-before-insert that enforces it SHALL be scoped the same way, so materializing one member's node never deletes another member's node.

#### Scenario: Summary node persisted
- **WHEN** a fold completes
- **THEN** a row is inserted into summary_nodes with its seq span, its member scope, and metadata

#### Scenario: Non-overlapping coverage
- **WHEN** multiple nodes cover the same session and member scope
- **THEN** their covered_seq ranges are dense and non-overlapping

#### Scenario: 两个成员的同一 span 互不挤压

- **WHEN** 组里两个成员的视图各自折叠同一段 seq 区间
- **THEN** 两行同时存在（member_id 不同），后写入的一行不会删除先写入的另一成员的行

#### Scenario: 单 agent 会话按 IS NULL 匹配

- **WHEN** 单 agent 会话写入或查询摘要节点（member_id 为 NULL）
- **THEN** 覆盖范围查询与 delete-before-insert 都按 `member_id IS NULL` 命中；若把空作用域写成 `= NULL`，这条用例必须变红（匹配不到、重复行随之出现）

#### Scenario: 单 agent 会话的键不变

- **WHEN** 单 agent 会话写入摘要节点
- **THEN** member_id 为 NULL，(session_id, level, start_seq, end_seq) 的查询路径与变更前一致

### Requirement: token_count write
The `token_count` column SHALL be written with the measured provider usage at message persist time, rather than remaining unwritten.

#### Scenario: token_count populated
- **WHEN** a message is persisted after a completed request
- **THEN** its token_count equals the measured usage from the provider

### Requirement: Schema migration v3 to v4
The system SHALL migrate schema version 3 to 4 by adding the `seq` column (backfilled best-effort by created_at, rowid), creating the `summary_nodes` table, and adding a per-session `tree_version`; it SHALL NOT pre-build rollup rows for legacy data (legacy messages remain uncompressed leaves, built lazily forward). The schema SHALL be mirrored in both `_init` and `openAt`.

#### Scenario: Migration from v3
- **WHEN** the database is opened with schema version 3 and the app expects version 4
- **THEN** `ALTER TABLE messages ADD COLUMN seq INTEGER` is executed (backfilled best-effort by created_at, rowid), the `summary_nodes` table is created, and a per-session `tree_version` is added; existing data is preserved

#### Scenario: Fresh install at v4
- **WHEN** the database is created from scratch at schema version 4
- **THEN** the messages table includes the `seq` column, the `summary_nodes` table exists, and sessions carry `tree_version`

#### Scenario: No rollup pre-built for legacy
- **WHEN** old messages are migrated to v4
- **THEN** no rollup/summary rows are pre-built for them; they remain uncompressed leaves, built lazily forward

### Requirement: Attachments column and v6 to v7 migration

The `messages` table SHALL gain a nullable `attachments TEXT` column holding a JSON array of attachment records. Each record SHALL contain only `path` (an absolute file path); image bytes, base64 data, dimensions, and media types MUST NOT be stored in the database.

The schema version SHALL move from 6 to 7. Upgrading an existing database SHALL execute `ALTER TABLE messages ADD COLUMN attachments TEXT` and SHALL preserve every existing row (old rows keep `NULL`, which means "no attachments"). Creating a database from scratch at version 7 SHALL include the column in the `CREATE TABLE messages` statement.

Deserialization SHALL treat `NULL`, malformed JSON, or a non-array value as an empty attachment list, print one log line for the malformed cases, and MUST NOT throw.

#### Scenario: Existing database upgrades
- **WHEN** a version-6 database is opened by code expecting version 7
- **THEN** `ALTER TABLE messages ADD COLUMN attachments TEXT` is executed; every pre-existing message still loads, with an empty attachment list

#### Scenario: Fresh database at version 7
- **WHEN** the database is created from scratch
- **THEN** `CREATE TABLE messages` includes the `attachments` column and the version is 7

#### Scenario: A persisted message round-trips its paths
- **WHEN** a user message with one attached image path is persisted and then reloaded
- **THEN** the reloaded `Message.attachments` equals `[<that path>]` and the row's `attachments` column contains a JSON array whose only element keys come from the set `{path}`

#### Scenario: Malformed column does not crash
- **WHEN** a row's `attachments` column contains `"{not json"`
- **THEN** the message loads with an empty attachment list and one log line is printed

### Requirement: 子运行记录关联父会话并非破坏性迁移

`sessions` SHALL 增加可空 `parent_session_id`，普通顶层会话保存 `NULL`，一次性子 Agent 记录保存父会话 id。`Session` 模型与 `SessionRepository.create` SHALL 完整读写该字段；未提供父 id 的既有创建路径 SHALL 继续创建普通 `general` 会话。

数据库版本 SHALL 从现有 7 升到 8。新建数据库与版本 7 升级路径 SHALL 都包含该列，升级只新增列，既有会话、消息、摘要、模板选择和附件 SHALL 原样保留，既有行的 `parent_session_id` 为 `NULL`。

系统 SHALL 提供按父会话 id 查询子记录的只读入口。删除父会话时，其子记录及各自消息、摘要 SHALL 确实删除；验收 SHALL 使用真实 SQLite 行数证明删除发生，不能只检查外键声明。

#### Scenario: 版本 7 数据库无损升级

- **WHEN** 一个已有顶层会话、消息、摘要和附件的版本 7 数据库升级到版本 8
- **THEN** 既有数据全部可读，`parent_session_id` 为 `NULL`，消息数量、摘要数量和会话 `agent_type` 不变

#### Scenario: 新建数据库直接包含父子字段

- **WHEN** 从空目录创建版本 8 数据库并建立普通会话与子运行记录
- **THEN** 普通会话的 `parent_session_id` 为 `NULL`，子记录准确保存父会话 id

#### Scenario: 删除父会话清理子记录

- **WHEN** 父会话具有带消息和摘要的子运行记录，用户删除该父会话
- **THEN** 数据库中父会话、子记录以及两者的消息和摘要均不存在，其它顶层会话及其子记录不受影响

### Requirement: 消息作者与可见性列

`messages` 表 SHALL 增加两列：`author TEXT`（可空；**稳定成员 id**，用户消息为 NULL）与 `visibility TEXT NOT NULL DEFAULT 'public'`（取值 `public` / `private-to-author`）。`Message` 模型 SHALL 完整读写这两列（`fromRow` / `toRow` 用同一组列名），`MessageRepository.insert` SHALL 接受可选的作者与可见性参数（缺省为 NULL / `public`，即变更前的行为）。显示名 SHALL NOT 写进 `author`（改名不得改变历史归属）。

旧行 SHALL 按「公开、无作者」解释（`visibility` 默认 `public`、`author` 为 NULL），读取 MUST NOT 因新列而失败。这两列**不改变存储形态**：组会话的原文仍是一份、仍是同一条 (session_id, seq) 序列。

#### Scenario: 写入带作者与可见性

- **WHEN** 组成员写入一条私有工具轮与一条公开回复
- **THEN** 前者 author 为该成员的 id、visibility 为 private-to-author；后者 author 为该成员的 id、visibility 为 public

#### Scenario: 作者是 id 不是显示名

- **WHEN** 成员改名后读取它此前的消息行
- **THEN** `author` 仍是同一个成员 id（显示名只在渲染时解析），行内容不变

#### Scenario: 用户消息无作者

- **WHEN** 用户消息写入组会话
- **THEN** author 为 NULL、visibility 为 public

#### Scenario: 旧行按默认语义读出

- **WHEN** 一个变更前创建的数据库升级后读出旧消息
- **THEN** 旧行 author 为 NULL、visibility 为 public，消息内容与附件不变

#### Scenario: 读取路径返回两列

- **WHEN** 按会话查询消息
- **THEN** 返回的每条消息都带 author 与 visibility（序列化里不静默丢弃）

### Requirement: 组会话、成员表与覆盖层列

`sessions` 表 SHALL 增加 `kind TEXT NOT NULL DEFAULT 'single'`（取值 `single` / `group`）、`overrides_json TEXT`（单 agent 会话的覆盖层，可空）、`reactions_enabled INTEGER NOT NULL DEFAULT 1`（组的自发反应开关：1 = 开启，0 = 关闭）与 `max_reaction_rounds INTEGER`（可空；组的反应轮数上限，`NULL` = 用产品默认值；不是 `config.json` 键）。组会话 SHALL 在新建的 `group_members` 表中持有成员：成员 id（主键）、`group_session_id`（外键 REFERENCES sessions(id) ON DELETE CASCADE）、组内唯一的显示名、模板名、`overrides_json TEXT`（该成员的覆盖层，可空）、`removed_at INTEGER`（可空的软删标记）、加入时间。`(group_session_id, name)` SHALL 只在未移除成员之间唯一。

**成员移除是软删**：写 `removed_at`、行保留，该成员的消息与摘要一律不删；移除后同名重建 SHALL 生成新的成员 id。`Session` 模型与 `SessionRepository.create` SHALL 读写 `kind`、`reactionsEnabled` 与 `maxRounds`（可空；`NULL` = 产品默认）；未提供 kind 的既有创建路径 SHALL 继续创建 `single` 会话。`Session` 构造函数 SHALL 把 `reactionsEnabled` 缺省为 `true`、`maxRounds` 缺省为 `null`；`SessionRepository.create` SHALL 接受可选的 `reactionsEnabled` 与 `maxRounds` 并原样写入；`Session` 的 `toRow` SHALL 写出两列，`fromRow` 对 `reactions_enabled` 的缺列或 null SHALL 按 `false` 解释（未迁移的旧库 / 手工夹具 = 旧点名行为），对 `max_reaction_rounds` 的缺列或 null SHALL 读成 `null`（= 用默认）。系统 SHALL 提供按组 id 原地更新 `reactions_enabled` 与 `max_reaction_rounds` 的方法（供 `group.update`；`maxRounds` 显式 null = 恢复默认）。单会话行也带这两列，但其值 SHALL NOT 影响单 Agent 的任何行为。这两列 SHALL NOT 是 `config.json` 键。组会话行的模板选择语义 SHALL NOT 被使用（见「Session storage」）。删除组会话时，其成员行 SHALL 随外键级联删除；验收 SHALL 用真实 SQLite 行数证明删除发生，不能只检查外键声明。

两处覆盖层列 SHALL 由同一个解析器读写（格式一致，见 `agent-instance-overrides`）。

#### Scenario: 新建组会话

- **WHEN** 用户创建一个组会话
- **THEN** sessions 里该行 kind = group、reactions_enabled = 1、max_reaction_rounds 为 NULL，且没有套用任何模板

#### Scenario: 组上限可设置与恢复默认

- **WHEN** 把某组的 `maxRounds` 更新为 6，随后又显式更新为 `null`
- **THEN** 第一次读回 `maxRounds = 6`、库里 `max_reaction_rounds = 6`；第二次读回 `maxRounds = null`、库里为 NULL（= 用产品默认 100）

#### Scenario: 成员名唯一

- **WHEN** 同一组内加入两个同名（均未移除）成员
- **THEN** 第二次写入被唯一约束拒绝（应用层先给出可归因错误，不留半行数据）

#### Scenario: 软删保留行

- **WHEN** 移除一个成员
- **THEN** 该成员行仍在 `group_members` 里且 `removed_at` 非空，其消息与摘要行数不变

#### Scenario: 同名可在移除后重建

- **WHEN** 移除「甲」后再加入同名「甲」
- **THEN** 新行使用新的成员 id（旧行的成员 id 不变），两条 id 不同

#### Scenario: 删除组级联删成员

- **WHEN** 删除一个含成员的组会话
- **THEN** 该组的 group_members 行数为 0，其它组与会话不受影响

#### Scenario: 旧会话 kind 为 single 且没有覆盖层

- **WHEN** 变更前的数据库升级后读出旧会话
- **THEN** 它们的 kind 为 single、overrides_json 为 NULL（等价于无覆盖），行为与变更前一致

#### Scenario: 两处覆盖层用同一个解析器

- **WHEN** 分别给单 agent 会话与组成员写同一份覆盖层内容
- **THEN** 读回来的生效配置相同（同一解析器、同一格式，不存在两套字段名）

#### Scenario: 新建组自发反应默认开启

- **WHEN** 从空库新建一个组并读回该会话
- **THEN** `reactionsEnabled = true`、库里 `reactions_enabled = 1`

#### Scenario: 关闭开关被持久化

- **WHEN** 把某组的 `reactionsEnabled` 更新为 `false` 后重新打开数据库读取
- **THEN** 该行 `reactions_enabled = 0`，读回 `reactionsEnabled = false`

#### Scenario: 旧组升级后默认关闭

- **WHEN** 一个 v9 数据库里的既有组行升级到 v11 后读出
- **THEN** 该行 `reactions_enabled = 0`、`max_reaction_rounds` 为 NULL（用产品默认上限），旧点名行为不变

#### Scenario: 单会话行的组设置不改变行为

- **WHEN** 单会话行的 `reactions_enabled` 为 0 或 1、`max_reaction_rounds` 为任意值或 NULL
- **THEN** 单 Agent 的发送、恢复、压缩与界面行为完全一致（这两列只对组有意义）

### Requirement: Schema migration v8 to v9

数据库版本 SHALL 从 8 升到 9。升级 SHALL 只做非破坏改动：`ALTER TABLE messages ADD COLUMN author TEXT`、`ALTER TABLE messages ADD COLUMN visibility TEXT NOT NULL DEFAULT 'public'`、`ALTER TABLE sessions ADD COLUMN kind TEXT NOT NULL DEFAULT 'single'`、`ALTER TABLE sessions ADD COLUMN overrides_json TEXT`、`ALTER TABLE summary_nodes ADD COLUMN member_id TEXT`、创建 `group_members` 表（含 `removed_at`、`overrides_json`）、创建含 member_id 的摘要 span 索引与 leaf_owner 索引。既有会话、消息、摘要、模板选择与附件 SHALL 原样保留。

新建数据库（`_onCreate`）与 `openAt` 测试路径 SHALL 镜像同一份 schema（既有规范要求）。升级路径 SHALL 用具体版本判断，MUST NOT 用会吞掉数据的 else 分支。

#### Scenario: 版本 8 数据库无损升级

- **WHEN** 一个已有会话、消息、摘要与附件的版本 8 数据库升级到版本 9
- **THEN** 既有数据全部可读，消息数、摘要数、会话 agent_type 不变；旧消息 author 为 NULL、visibility 为 public、旧会话 kind 为 single 且 overrides_json 为 NULL、旧摘要 member_id 为 NULL

#### Scenario: 升级产物与全新建库结构一致

- **WHEN** 比较「版本 8 库升级后的结构」与「全新建库的 `_onCreate` 结构」
- **THEN** 对 messages / sessions / summary_nodes / group_members 分别取 `PRAGMA table_info` 与 `PRAGMA index_list`，两边逐项一致（列名、类型、默认值、索引名与索引列）

#### Scenario: 新建数据库直接含新列新表

- **WHEN** 从空目录创建版本 9 数据库
- **THEN** messages 含 author/visibility、sessions 含 kind 与 overrides_json、summary_nodes 含 member_id、group_members 存在（含 overrides_json 与 removed_at）

#### Scenario: 迁移不删行

- **WHEN** 升级完成
- **THEN** 迁移前后的 messages / sessions / summary_nodes 行数完全一致（验收读真实行数）

### Requirement: Schema migration v9 to v11

数据库版本 SHALL 从 9 升到 11。升级 SHALL 只做非破坏改动，并分成两个按版本判断的分支：

- `oldV <= 9`：`ALTER TABLE sessions ADD COLUMN reactions_enabled INTEGER NOT NULL DEFAULT 1`，并把既有组行的 `reactions_enabled` 回填为 `0`（`UPDATE sessions SET reactions_enabled = 0 WHERE kind = 'group'`；**既有单会话行保持列默认 `1`**，对行为无意义但必须可断言）；
- `oldV <= 10`：`ALTER TABLE sessions ADD COLUMN max_reaction_rounds INTEGER`（可空）。这一段同时覆盖**上一轮同步实现已经升到 v10、但缺上限列**的真实用户库——v10 库从 `oldV = 10` 进来，只补上限列，既有 `reactions_enabled` 与回填值保持不动。

既有行的 `max_reaction_rounds` SHALL 保持 `NULL`（= 用产品默认）。既有会话、消息、摘要、成员、模板选择与附件 SHALL 原样保留。

新建数据库（`_onCreate`，v11）与 `openAt` 测试路径 SHALL 镜像同一份 schema（既有规范要求）。升级路径 SHALL 用具体版本判断（`oldV <= 9` 与 `oldV <= 10` 两段），MUST NOT 用会吞掉数据的 else 分支；**不得把 `max_reaction_rounds` 放进 `oldV <= 9` 分支**（v10 库不会进那个分支，会永远缺列）。

#### Scenario: 版本 9 数据库无损升级到 11

- **WHEN** 一个已有组、单会话、消息、摘要与成员的版本 9 数据库升级到版本 11
- **THEN** 既有数据全部可读，消息数、摘要数、成员数、会话 agent_type 不变；旧组行 `reactions_enabled = 0`、`max_reaction_rounds` 为 NULL，**旧单会话行 `reactions_enabled = 1`**（DB 行与 `fromRow` 各断言一次），旧单会话的 kind/overrides 等字段不变

#### Scenario: 版本 10 缺上限列的库补列

- **WHEN** 一个由上一轮同步实现升到 v10、已有 `reactions_enabled`、但 `sessions` 缺 `max_reaction_rounds` 的数据库升级到 v11
- **THEN** 只补上可空的 `max_reaction_rounds` 列；旧组行 `reactions_enabled = 0` 保持不变，旧单会话行 `reactions_enabled = 1` 保持不变，所有既有行数不变；升级后 `INSERT` 组设置不再报「no column named max_reaction_rounds」

#### Scenario: 升级产物与全新建库结构一致

- **WHEN** 比较「版本 9 库升级后的结构」「版本 10 缺列库升级后的结构」与「全新建库的 `_onCreate`（v11）结构」
- **THEN** 对 sessions / messages / summary_nodes / group_members 分别取 `PRAGMA table_info` 与 `PRAGMA index_list`，两边逐项一致（列名、类型、非空、默认值、索引名与索引列）

#### Scenario: 新建数据库直接含新列

- **WHEN** 从空目录创建版本 11 数据库
- **THEN** sessions 含 `reactions_enabled INTEGER NOT NULL DEFAULT 1` 与 `max_reaction_rounds INTEGER`（可空），新建组行读出 `reactionsEnabled = true`、`maxRounds = null`

#### Scenario: 迁移不删行

- **WHEN** 升级完成
- **THEN** 迁移前后的 messages / sessions / summary_nodes / group_members 行数完全一致（验收读真实行数）

### Requirement: 会话工作区列与 v11→v12 迁移

`sessions` 表 SHALL 增加可空 `workspace TEXT` 列，存放该会话的工作路径设置值（单聊会话的工作区、组会话的**共享**工作区）。`NULL` 的语义 SHALL 是「未设置」：恢复时沿用产品既有缺省 `ConfigService.homeDir`，MUST NOT 把缺省值写进库（不把缺省冻成用户没选过的路径）。

`Session` 模型 SHALL 完整读写该字段（`fromRow` / `toRow` 用同一列名 `workspace`）；`SessionRepository.create` SHALL 接受可选的 `workspace` 并原样写入；未提供该参数的既有创建路径 SHALL 继续写 `NULL`。系统 SHALL 提供原地写该列的入口 `SessionRepository.updateWorkspace(id, value)`，并由调用方核对**恰好一行**被更新：0 行（会话不存在 / 已被删除）SHALL 显式失败，MUST NOT 静默 no-op 或假报成功。

数据库版本 SHALL 从 11 升到 12。升级 SHALL 只做非破坏改动：`ALTER TABLE sessions ADD COLUMN workspace TEXT`；既有行保持 `NULL`，既有会话、消息、摘要、成员、模板选择与附件 SHALL 原样保留，**不回填**缺省路径。新建数据库（`_onCreate`）与 `openAt` 测试路径 SHALL 镜像同一份 schema（含该列），既有规范要求不变。

#### Scenario: 版本 11 数据库无损升级

- **WHEN** 一个已有会话、消息、摘要、成员与附件的版本 11 数据库被期望版本 12 的代码打开
- **THEN** 执行 `ALTER TABLE sessions ADD COLUMN workspace TEXT`；既有数据全部可读，messages / sessions / summary_nodes / group_members 行数与升级前完全一致（验收读真实行数），所有既有会话的 `workspace` 为 `NULL`（= 用缺省，行为与变更前一致）

#### Scenario: 新建数据库直接含工作区列

- **WHEN** 从空目录创建版本 12 数据库
- **THEN** `CREATE TABLE sessions` 含 `workspace` 列，新建会话行的 `workspace` 为 `NULL`；升级后的结构与全新建库结构逐项一致（`PRAGMA table_info(sessions)`）

#### Scenario: 带工作区的会话往返

- **WHEN** 用一个已存在的目录调用 `SessionRepository.create(workspace: <路径>)`，随后按 id 读回该会话
- **THEN** 读回的 `Session.workspace` 与写入值逐字相等（库里该列的文本也相同）；不传该参数的会话读回 `NULL`

#### Scenario: 原地写工作区必须确认唯一行

- **WHEN** 对一个存在的会话调用 `updateWorkspace`，随后再对一个不存在的会话 id 调用同一个方法
- **THEN** 第一次更新恰好 1 行并读回新值；第二次显式失败并说明「没有更新到唯一既有行」，数据库不变（不产生半行、不伪造成功）

#### Scenario: 旧行的缺省语义

- **WHEN** 升级一个变更前创建的数据库后读出旧会话
- **THEN** 每条旧会话的 `workspace` 为 `NULL`，其消息、摘要、成员与模板选择不受影响；恢复路径据此使用既有缺省工作区，不报错

### Requirement: 并行反应开关列（schema v12→v13）

数据库 schema SHALL 从 v12 迁移到 v13：`sessions` 表 `ADD COLUMN parallel_enabled INTEGER NOT NULL DEFAULT 0`（组并行反应开关，语义见 `agent-group-chat` 的「群聊并行反应模式」）。迁移 SHALL 只加列、不改既有行其它字段；**既有行回填 0（关闭）**，使升级不改变旧组行为（沿用 `reactions_enabled` v9→v11 的迁移先例）。新建组代码路径 SHALL 显式写 1（默认开启）；单会话行带该列但不影响行为。`Session` 模型与序列化 SHALL 暴露 `parallelEnabled`（布尔）；`group.create` / `group.update` 的持久化走同一列。迁移 SHALL 幂等（重复打开不重复加列），旧版本库打开新库（v13）时的行为与既有版本协商一致。

#### Scenario: 迁移只加列并回填关闭

- **WHEN** 用 v12 库（含若干既有组）打开升级后的应用
- **THEN** `sessions` 表新增 `parallel_enabled` 列、既有组行值为 0（串行，行为不变），其它字段不变；再次打开不重复迁移

#### Scenario: 新建组默认开启

- **WHEN** 迁移后用户新建一个组（不显式传 `parallelEnabled`）
- **THEN** 该组 `parallel_enabled = 1`（并行默认开启），`group.list` 返回 `parallelEnabled: true`

#### Scenario: 模型序列化双向一致

- **WHEN** 读 `Session` 模型与 `group.list` 输出
- **THEN** `parallelEnabled` 在模型、`sessions` 列与 RPC JSON 三处一致（缺列的旧库经迁移后同样有值）

### Requirement: 群主列（schema v13→v14）

历史 v13→v14 迁移 SHALL 继续幂等添加可空的 owner_member_id 列。升级到统一群模型时 SHALL 按有效成员修复归属，旧列的空值仅可用于历史待修复数据或非顶层子运行。读写接口、序列化和数据库中的群主必须一致。

#### Scenario: 迁移只加可空列

- **WHEN** 用 v13 库（含若干既有组）打开升级后的应用
- **THEN** 中间版本仅添加可空列，不更改原字段。继续迁移时按最终版本修复群主，再次打开不重复加列或创建成员

#### Scenario: 新建群保存有效群主

- **WHEN** 任一顶层建群入口成功返回
- **THEN** owner_member_id 指向同一个群的有效成员，群及群主在同一提交中可见

#### Scenario: 模型序列化双向一致

- **WHEN** 读 `Session` 模型与 `group.list` 输出
- **THEN** `ownerMemberId` 在模型、`sessions` 列与 RPC JSON 三处一致（有群主时为该成员 id，无则为 null）

#### Scenario: 移除群主成员不留悬空引用

- **WHEN** 成员移除与群主转让发生竞争
- **THEN** 在写入事务中复核成员和群主。拒绝移除当前群主，提交后群主始终指向有效成员

### Requirement: 外部线程列（schema v14→v15）

数据库 schema SHALL 从 v14 迁移到 v15，只做非破坏改动：

- `sessions` 表 `ADD COLUMN external_thread_id TEXT` 与 `ADD COLUMN external_last_seq INTEGER`（单聊外部会话的 thread 与增量水位）；
- `group_members` 表 `ADD COLUMN external_thread_id TEXT` 与 `ADD COLUMN external_last_seq INTEGER`（群内外部成员的 thread 与增量水位）。

四列 SHALL 全部可空、**无回填**：`NULL` 的语义是「未启动过 / 内置种类」，迁移 MUST NOT 猜测值、MUST NOT 删行、MUST NOT 改既有列。升级后 messages / sessions / summary_nodes / group_members 的行数 SHALL 与升级前完全一致（验收读真实行数）；重复打开 MUST NOT 重复加列。

`Session` 与 `GroupMember` 模型 SHALL 暴露 `externalThreadId`（字符串或 null）与 `externalLastSeq`（整数或 null），`fromRow` / `toRow` 使用同一列名。`SessionRepository` 与 `GroupMemberRepository` SHALL 各提供原地写这两个字段的入口，并 SHALL 核对**恰好一行**被更新：0 行（行不存在 / 已删除）SHALL 显式失败，MUST NOT 静默 no-op 或假报成功（沿用 `updateWorkspace` 的 `updatedRows` 先例）。`Session.fromRow` 在缺列（旧库 / 手工夹具）时 SHALL 把两字段读作 null，MUST NOT 抛错。

清理规则 SHALL 是：单聊切换模板（`session.switchTemplate`）与群成员改模板/覆盖层（`group.member.update` 重建实例）时，清空该行 `external_thread_id` 与 `external_last_seq`（新人格/新进程 ⇒ 新 thread + bootstrap）；同一模板的普通轮 MUST NOT 清空。内置模板对应的行这两个字段 SHALL 恒为 NULL。

新建数据库（`_onCreate`）与 `openAt` 测试路径 SHALL 镜像同一份 schema（含四列），既有规范要求不变。

#### Scenario: v14 数据库无损升级

- **WHEN** 一个含既有会话、群成员、消息与摘要的 v14 数据库被 v15 代码打开
- **THEN** 执行四条 `ADD COLUMN`；既有数据全部可读、四张表行数与升级前一致；所有既有行的四列均为 NULL；再次打开不重复迁移

#### Scenario: 新建数据库直接含四列

- **WHEN** 从空目录创建 v15 数据库
- **THEN** `PRAGMA table_info(sessions)` 含 `external_thread_id` / `external_last_seq`，`PRAGMA table_info(group_members)` 含同名列；结构与升级后的库逐项一致

#### Scenario: 外部线程状态往返

- **WHEN** 对一个外部单聊会话写入 `external_thread_id = "thr_x"`、`external_last_seq = 42`，随后读回；对群成员行同样写入并读回
- **THEN** 读回的字段与写入值逐字相等；未写入的行两字段为 null

#### Scenario: 原地写必须确认唯一行

- **WHEN** 对一个存在的会话调用外部状态写入口，随后对一个不存在的 id 调用同一个方法
- **THEN** 第一次恰好更新 1 行并读回新值；第二次显式失败并说明「没有更新到唯一既有行」，数据库不变

#### Scenario: 切模板清空外部状态

- **WHEN** 一个单聊会话从引用 Codex provider 的模板切换到另一个模板（或反过来）
- **THEN** 该会话的 `external_thread_id` 与 `external_last_seq` 被清空；下一次需要外部执行时从 bootstrap 开始，MUST NOT 续用旧 thread

#### Scenario: 群成员重建清空外部状态

- **WHEN** 用户修改一个外部成员的模板或覆盖层并保存（实例重建）
- **THEN** 该成员行的 `external_thread_id` 与 `external_last_seq` 被清空；下一次起跑用新人格 bootstrap

### Requirement: 旧顶层聊天原地升级

升级 SHALL 在验证备份后事务迁移顶层会话，保留原始标识、时间线、工作区、回执和子运行关系，不能重放工具或恢复旧授权。

#### Scenario: 带工具和摘要的单聊升级
- **WHEN** 旧聊天含覆盖层、消息、私有思考、工具、附件、压缩依赖、外部线程或发送记录
- **THEN** 原会话 ID、消息 ID 和 seq、附件及回执链接不变，原模板、工具权限、线程及游标、摘要和私有内容归原成员。旧回执按原 ID 可查，历史证据缺失不得补造
- **AND** 连续打开两次只生成一个成员和一个群主，原子运行仍按原父引用查询

#### Scenario: 旧群缺少有效群主
- **WHEN** 群主缺失、已移除或指向其他群
- **THEN** 仅有一人时自动指定，空群提示添加首位成员，多人群提示选择在册成员。后两者修复前拒绝新派工，保留查阅和安全停止能力
- **AND** 有效的旧群主与既有成员 ID、反应和并行配置不变

#### Scenario: 升级中断
- **WHEN** 写入任一成员映射或摘要依赖时出错
- **THEN** 整体回滚，版本号不前进，记录可归因失败，原备份可独立恢复

### Requirement: 普通群层级和内部子运行分别持久化

数据库 SHALL 为普通群单独保存父群引用、目标群内的外部参与记录、权限与可见起点、所有者类型、跨群请求关联及幂等记录。外部参与 ID 与内部成员 ID 在目标群不得混淆。旧 `parent_session_id` 仅用于原内部子运行。普通子群也 MUST 出现在允许查看的群列表中。

#### Scenario: 升级和重复打开
- **WHEN** 带旧单成员群、多人群、旧内部子运行及历史回执的数据库升级并再次打开
- **THEN** 既有群仍为根群，身份、消息、线程、工作、摘要和原发送标识不变。没有新增外部授权。旧子运行仍被原父会话管理，不显示为普通子群

#### Scenario: 持久化失败
- **WHEN** 升级或建群期间写入成员、角色或关联失败
- **THEN** 事务回滚，不留下部分升级、错误索引、孤儿身份或重复事件。升级失败可用校验过的备份在独立根恢复旧版本

#### Scenario: 外部参与者离开后的历史
- **WHEN** 转让群主、撤销参与、移除来源成员并重启
- **THEN** 历史公开消息保留原作者和外部身份标记，不会归给同名新成员。失效记录不能继续请求历史或取得执行授权

### Requirement: 用户主导的开发版旧会话一次性清理

本次变更 SHALL 在升级核验后、全面重测前完成唯一开发版旧群和旧对话清理。清理前核对根、稳定 ID、冻结边界、关联范围与影响数量。通常由用户本人明确执行。仅本次按用户明确授权，由当前 Agent 通过开发版配套 CLI 独立执行一次。禁止在启动、升级、全量测试或普通 RPC 中自动清理。

#### Scenario: 用户明确执行冻结范围的清理
- **WHEN** 开发版身份和范围确认一致且无在途冲突，用户本人或本次明确受托的 Agent 按原冻结集合执行不可逆操作
- **THEN** 清除边界内全部根群、子群、旧单聊、子运行、私有与公开记录、工作投递、请求、摘要、索引及独占托管附件，核验无残留和孤儿。共享内容按引用保留。正式版、登录、配对、模板、配置、用户源文件和边界外新记录不变

#### Scenario: 身份、范围或前提不符
- **WHEN** 未经用户明确授权、正式版、存在新引用或在途写入，或目标与预览不一致
- **THEN** 不执行清理，不切根、不归档隐藏。失败时诚实报告已处理与残留，禁止自动扩围或重扫后删除新记录

#### Scenario: 本次明确授权的停机维护
- **WHEN** 用户已明确授权本次清理，唯一开发版已停机，配套开发 CLI 独占原根并绑定原预览
- **THEN** 区分历史状态与真实在途写入，核对冻结文件和非级联引用。保留并报告不明文件，冻结文件身份变化拒绝，提交后按原清单恢复。核对新群、登录和配置，禁止重放。日常版、通用 RPC 和常规全测不获得代删能力

### Requirement: Non-destructive cleanup of completed one-time boundary triggers
When opening an existing SQLite database that contains a completed one-time `legacy_boundary` record (`completed IS NOT NULL`), the store initialization SHALL idempotently drop all leftover `boundary_*` triggers without deleting or altering any sessions, messages, summaries, history records, or non-boundary triggers.

#### Scenario: Completed legacy boundary drops obsolete boundary triggers on open
- **WHEN** `store::open` opens a database containing `legacy_boundary(completed IS NOT NULL)` and leftover `boundary_*` triggers alongside active chat rows and `history_*` triggers
- **THEN** all `boundary_*` triggers are dropped, all `history_*` and operational triggers remain intact, and every session, message, and history row is preserved unchanged.

#### Scenario: Incomplete legacy boundary does not drop boundary triggers prematurely
- **WHEN** a database contains `legacy_boundary(completed IS NULL)`
- **THEN** `store::open` leaves existing triggers untouched.

### Requirement: 长会话上下文投影支持按已验证摘要边界有界载入

当会话已存在经 `source_proof` 验证有效的摘要前缀且该区间内原始消息、标签与摘要修订水位均未变化时，核心在构建模型上下文投影时 SHALL 支持复用已验证前缀的轻量规划元数据，仅完整加载并水合未覆盖尾部消息与显式保留消息，而 MUST NOT 改变最终投影内容、压缩阈值计算或失效检测结果。

#### Scenario: 稳态长会话轮次仅水合未覆盖尾部与保留消息

- **WHEN** 一个包含大量历史消息的会话已有覆盖前段的经验证 L1/L2 摘要，且该区间内无新编辑，核心连续执行新一轮投影
- **THEN** 稳态投影 SHALL 仅完整加载并解析覆盖边界之后的尾部消息及 `context_retention` 指向的保留消息，其生成的模型消息序列、`retained_ids` 与 `coveredThrough` SHALL 与全量加载路径逐项一致

#### Scenario: 已覆盖历史发生编辑或摘要变化时自动回退全量核验

- **WHEN** 已覆盖区间内的历史消息被修改、标签变更、摘要状态变动或本次规划触发旧区间重算
- **THEN** 核心 SHALL 自动跳过前缀缓存并回退全量加载与 `source_proof` 核验，准确检出失效摘要，SHALL NOT 返回陈旧投影

