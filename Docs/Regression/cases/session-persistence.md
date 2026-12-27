# session-persistence

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-5b4b064d612ebe06.5a1584c8087dc0cd Create new session

**Session storage** · 主规格

- **WHEN** user creates a new chat session
- **THEN** a single transaction creates a group with the default title "New Chat", current timestamps and its first member as owner using the selected or default template

### S-8be8543b3ea1ef85.735fc60dcde514a3 Update session timestamp

**Session storage** · 主规格

- **WHEN** a message is added to a session
- **THEN** the session's `updated_at` field is set to the current time

### S-7eb3834ef11184e2.15b95397cb6538ee Auto-title from first user message

**Session storage** · 主规格

- **WHEN** the first user message is added to a session with the default title "New Chat"
- **THEN** the session title is updated to the first 30 characters of the message content (truncated with "..." if longer)

### S-7c7431951f787ce3.99045e83860662a3 Restore uses stored agent type

**Session storage** · 主规格

- **WHEN** a persisted single-member group with a non-default member template is restored
- **THEN** the member Agent uses the stored member template and its model and execution configuration

### S-fdab5fb19cd4a24b.714b4ff3d7e2bbbc Switch the current session template

**Session storage** · 主规格

- **WHEN** the user selects a different valid template for the sole member
- **THEN** the member template changes and subsequent requests use the replacement member configuration

### S-cd568e5508ff473c.7cf1aae5be1c232e Switched template survives restoration

**Session storage** · 主规格

- **WHEN** a session's Agent template has been switched and the application later restores that session
- **THEN** restoration uses the newly persisted template rather than `general` or the previously selected template

### S-c98523e7b0f4ab9b.f06b12cf88d22370 Invalid switch has no side effects

**Session storage** · 主规格

- **WHEN** candidate preflight finds a missing template or provider, an invalid context window, or an unknown tool
- **THEN** the error identifies the candidate and leaves the running Agent, persisted member template and selection unchanged

### S-75d812e7c56bb8bc.13b83f4c72cebac5 Switch requires an existing session row

**Session storage** · 主规格

- **WHEN** the session or its sole active member no longer exists at commit time
- **THEN** the switch fails visibly and does not create or register a replacement Agent

### S-effcded198b997ff.822a7268d5308b0f Failure restores the persisted UI value

**Session storage** · 主规格

- **WHEN** retirement, persistence, or replacement creation fails after preflight
- **THEN** the UI reports the failed stage and candidate, rereads the actual member template and displays its persisted value

### S-7c292538fcb9f329.4d53f226958dbfed Stored template is missing

**Session storage** · 主规格

- **WHEN** a persisted session names an agent type that no longer exists in the template registry
- **THEN** restoration reports the missing template name and does not silently run the session with `general`

### S-5a68684d37ae6e59.ae7875a77499a7a1 Delete session

**Session storage** · 主规格

- **WHEN** user deletes a session from the sidebar
- **THEN** the session and all its messages are removed from the database (cascading delete)

### S-f9c1d6d9024ccfe9.0c75541b17dfaab4 组会话不创建单 Agent

**Session storage** · 主规格

- **WHEN** 启动恢复或任一单 Agent 入口遇到 `kind = group` 的会话
- **THEN** 不为它解析模板、不创建/恢复单 Agent 实例；入口返回可归因错误或路由到组视图，且没有任何单 Agent 请求使用该组的原文

### S-0c3fa1cb5e54b6dd.cab13ce7fe9edb9b 多成员群拒绝会话级切换

**Session storage** · 主规格

- **WHEN** 客户端对一个有多名成员的群调用会话级切换模板
- **THEN** 请求被可归因拒绝（指明组会话没有自己的模板），组会话的 `agent_type` 与成员配置都不变

### S-0731959099bb7a8f.b84691c880addbc6 Store user message

**Message storage** · 主规格

- **WHEN** user submits a message
- **THEN** a message row is inserted with role "user", the message content, and current timestamp

### S-cf505284e56280f6.01d9be011172d4d7 Store assistant response with thinking

**Message storage** · 主规格

- **WHEN** assistant finishes generating a response that includes thinking blocks
- **THEN** a message row is inserted with role "assistant", the full response content, and the thinking blocks serialized as JSON in the `thinking_json` column

### S-ce76abd03520f0f4.51e92d6c24047955 Store assistant response with tool calls

**Message storage** · 主规格

- **WHEN** assistant finishes generating a response that includes tool call invocations
- **THEN** a message row is inserted with role "assistant", the full response content, the tool calls serialized as JSON in the `tool_calls` column, and current timestamp

### S-68988a3529d251cc.25aaf611746a3f63 Load messages for session

**Message storage** · 主规格

- **WHEN** user switches to a session
- **THEN** all messages for that session are loaded, ordered by `created_at` ascending, including thinking_json and tool_calls columns

### S-596cc45256a54e6e.87f442179ce21530 List sessions

**Session listing** · 主规格

- **WHEN** the app loads sessions after both top-level sessions and child Agent run records have been persisted
- **THEN** only top-level sessions are returned, sorted by most recently updated first, and every child record remains retrievable by its parent session id

### S-51a755811860fc70.d27dadfbc9148924 Empty state

**Session listing** · 主规格

- **WHEN** no top-level sessions exist in the database, including when only orphaned child run records remain
- **THEN** an empty top-level list is returned and the UI shows a "No conversations yet" placeholder

### S-879957c2feda942f.c240723b177fae13 Startup does not restore child runs

**Session listing** · 主规格

- **WHEN** the application restarts with a persisted child run record and its parent session
- **THEN** the parent session is restored through its stored Agent template, while the child run is neither shown as a separate chat nor used to create a running Agent automatically

### S-3d5bbbd29994f8b9.5c276eb3a471eaa5 First launch

**Database initialization** · 主规格

- **WHEN** the app launches and no database file exists
- **THEN** the database file is created with the sessions and messages tables

### S-29af78e27dce084b.4d09dd413917ba92 Schema already exists

**Database initialization** · 主规格

- **WHEN** the app launches and the database file already has the correct schema
- **THEN** no schema changes are applied

### S-9de49de326e9ddfa.1a7eacef2e62c60c Schema version mismatch

**Database initialization** · 主规格

- **WHEN** the app launches and the database file has a different `user_version` pragma than expected
- **THEN** for known migration paths (e.g., v1→v2), a non-destructive migration is applied (e.g., ALTER TABLE ADD COLUMN) to preserve existing data; for unrecognized version gaps, the database is dropped and recreated with the current schema

### S-a57a7c210fee5372.79c04c945bd4d5c7 Migration from v2

**Schema migration v2 to v3** · 主规格

- **WHEN** the database is opened with schema version 2 and the app expects version 3
- **THEN** `ALTER TABLE messages ADD COLUMN thinking_json TEXT` is executed, and existing rows retain NULL for the new column

### S-1e1645a8f5ba0241.cc5939cf01620c96 Fresh install at v3

**Schema migration v2 to v3** · 主规格

- **WHEN** the database is created from scratch at schema version 3
- **THEN** the messages table includes the `thinking_json TEXT` column in its CREATE TABLE statement

### S-a690b1df04f804b4.020ef8e9f7db07f8 No data loss on migration

**Schema migration v2 to v3** · 主规格

- **WHEN** the database migrates from v2 to v3
- **THEN** all existing sessions and messages are preserved (no tables are dropped)

### S-c39478706e6fba9f.cb40e7ea93c065be Both onCreate branches updated

**Schema migration v2 to v3** · 主规格

- **WHEN** the database is created via either `_init` or `openAt` paths
- **THEN** both CREATE TABLE statements include the `thinking_json TEXT` column

### S-d24fbf5deb41fe94.421d07f92c2cc596 seq present

**Stable seq column** · 主规格

- **WHEN** a message is inserted
- **THEN** it receives a strictly increasing seq

### S-a7029d149eb6e8e7.7205b8d3a58e22f6 seq indexed for spans

**Stable seq column** · 主规格

- **WHEN** the compaction tree records a node span
- **THEN** it uses (session_id, member_id, start_seq, end_seq), and the (session_id, seq) index supports span queries

### S-d83d6e598aaefc57.9157b2bad97339e1 组会话仍只有一条 seq 序列

**Stable seq column** · 主规格

- **WHEN** 组会话里多个成员先后写入消息
- **THEN** 所有行共用该会话的 (session_id, seq) 序列，不存在按成员切分的第二套序号

### S-b5ca404dc6008e8f.337e36ba14ae4f3a Summary node persisted

**Summary nodes table** · 主规格

- **WHEN** a fold completes
- **THEN** a row is inserted into summary_nodes with its seq span, its member scope, and metadata

### S-9e65453f2c81b1d2.4c3484a1150472dd Non-overlapping coverage

**Summary nodes table** · 主规格

- **WHEN** multiple nodes cover the same session and member scope
- **THEN** their covered_seq ranges are dense and non-overlapping

### S-10bfb437e59acc13.84dd0ab73a21e9d4 两个成员的同一 span 互不挤压

**Summary nodes table** · 主规格

- **WHEN** 组里两个成员的视图各自折叠同一段 seq 区间
- **THEN** 两行同时存在（member_id 不同），后写入的一行不会删除先写入的另一成员的行

### S-f4e4723ab56d45b8.95f198722d174fe3 单 agent 会话按 IS NULL 匹配

**Summary nodes table** · 主规格

- **WHEN** 单 agent 会话写入或查询摘要节点（member_id 为 NULL）
- **THEN** 覆盖范围查询与 delete-before-insert 都按 `member_id IS NULL` 命中；若把空作用域写成 `= NULL`，这条用例必须变红（匹配不到、重复行随之出现）

### S-fb9c1dce5c5e3310.02d67b27566ee22c 单 agent 会话的键不变

**Summary nodes table** · 主规格

- **WHEN** 单 agent 会话写入摘要节点
- **THEN** member_id 为 NULL，(session_id, level, start_seq, end_seq) 的查询路径与变更前一致

### S-f333bd1a0953a29c.38d072210b5d7236 token_count populated

**token_count write** · 主规格

- **WHEN** a message is persisted after a completed request
- **THEN** its token_count equals the measured usage from the provider

### S-c5f01e64338444f1.98e5329196dd726c Migration from v3

**Schema migration v3 to v4** · 主规格

- **WHEN** the database is opened with schema version 3 and the app expects version 4
- **THEN** `ALTER TABLE messages ADD COLUMN seq INTEGER` is executed (backfilled best-effort by created_at, rowid), the `summary_nodes` table is created, and a per-session `tree_version` is added; existing data is preserved

### S-57e70f8eec904bed.79f2c18e54197268 Fresh install at v4

**Schema migration v3 to v4** · 主规格

- **WHEN** the database is created from scratch at schema version 4
- **THEN** the messages table includes the `seq` column, the `summary_nodes` table exists, and sessions carry `tree_version`

### S-983af5c147e7d7d3.83a5ade41da39685 No rollup pre-built for legacy

**Schema migration v3 to v4** · 主规格

- **WHEN** old messages are migrated to v4
- **THEN** no rollup/summary rows are pre-built for them; they remain uncompressed leaves, built lazily forward

### S-4585d44d42b0dac3.b45ceb256e78af0d Existing database upgrades

**Attachments column and v6 to v7 migration** · 主规格

- **WHEN** a version-6 database is opened by code expecting version 7
- **THEN** `ALTER TABLE messages ADD COLUMN attachments TEXT` is executed; every pre-existing message still loads, with an empty attachment list

### S-fd8b1842ffd2b2be.53415eabdc0d377e Fresh database at version 7

**Attachments column and v6 to v7 migration** · 主规格

- **WHEN** the database is created from scratch
- **THEN** `CREATE TABLE messages` includes the `attachments` column and the version is 7

### S-62807091d20b018b.6b5b2076ef72b831 A persisted message round-trips its paths

**Attachments column and v6 to v7 migration** · 主规格

- **WHEN** a user message with one attached image path is persisted and then reloaded
- **THEN** the reloaded `Message.attachments` equals `[<that path>]` and the row's `attachments` column contains a JSON array whose only element keys come from the set `{path}`

### S-086d88f520de059e.d093f7272b8b73da Malformed column does not crash

**Attachments column and v6 to v7 migration** · 主规格

- **WHEN** a row's `attachments` column contains `"{not json"`
- **THEN** the message loads with an empty attachment list and one log line is printed

### S-476fd5a2826532b8.249e2dab51a5d23b 版本 7 数据库无损升级

**子运行记录关联父会话并非破坏性迁移** · 主规格

- **WHEN** 一个已有顶层会话、消息、摘要和附件的版本 7 数据库升级到版本 8
- **THEN** 既有数据全部可读，`parent_session_id` 为 `NULL`，消息数量、摘要数量和会话 `agent_type` 不变

### S-519a265c9d1955c9.4073e0819107a11e 新建数据库直接包含父子字段

**子运行记录关联父会话并非破坏性迁移** · 主规格

- **WHEN** 从空目录创建版本 8 数据库并建立普通会话与子运行记录
- **THEN** 普通会话的 `parent_session_id` 为 `NULL`，子记录准确保存父会话 id

### S-7ae603f40523f899.22998fbab755d62d 删除父会话清理子记录

**子运行记录关联父会话并非破坏性迁移** · 主规格

- **WHEN** 父会话具有带消息和摘要的子运行记录，用户删除该父会话
- **THEN** 数据库中父会话、子记录以及两者的消息和摘要均不存在，其它顶层会话及其子记录不受影响

### S-bc4682e42c3ef506.c6508367fb8ad266 写入带作者与可见性

**消息作者与可见性列** · 主规格

- **WHEN** 组成员写入一条私有工具轮与一条公开回复
- **THEN** 前者 author 为该成员的 id、visibility 为 private-to-author；后者 author 为该成员的 id、visibility 为 public

### S-41e524235a953fa5.f94e32a8241b5b09 作者是 id 不是显示名

**消息作者与可见性列** · 主规格

- **WHEN** 成员改名后读取它此前的消息行
- **THEN** `author` 仍是同一个成员 id（显示名只在渲染时解析），行内容不变

### S-9748ebee198218d1.62cf2debf87181dd 用户消息无作者

**消息作者与可见性列** · 主规格

- **WHEN** 用户消息写入组会话
- **THEN** author 为 NULL、visibility 为 public

### S-3df67f61dbef6312.7221e99b48b75378 旧行按默认语义读出

**消息作者与可见性列** · 主规格

- **WHEN** 一个变更前创建的数据库升级后读出旧消息
- **THEN** 旧行 author 为 NULL、visibility 为 public，消息内容与附件不变

### S-28d15f332153fca4.fab21408e08eda81 读取路径返回两列

**消息作者与可见性列** · 主规格

- **WHEN** 按会话查询消息
- **THEN** 返回的每条消息都带 author 与 visibility（序列化里不静默丢弃）

### S-c97cf3fabc5a53ed.c05975633d8d7cc2 新建组会话

**组会话、成员表与覆盖层列** · 主规格

- **WHEN** 用户创建一个组会话
- **THEN** sessions 里该行 kind = group、reactions_enabled = 1、max_reaction_rounds 为 NULL，且没有套用任何模板

### S-eb8793803052b1b3.4fba12614da95949 组上限可设置与恢复默认

**组会话、成员表与覆盖层列** · 主规格

- **WHEN** 把某组的 `maxRounds` 更新为 6，随后又显式更新为 `null`
- **THEN** 第一次读回 `maxRounds = 6`、库里 `max_reaction_rounds = 6`；第二次读回 `maxRounds = null`、库里为 NULL（= 用产品默认 100）

### S-64237ca2b21ebcf8.3dfd8233fa3bb600 成员名唯一

**组会话、成员表与覆盖层列** · 主规格

- **WHEN** 同一组内加入两个同名（均未移除）成员
- **THEN** 第二次写入被唯一约束拒绝（应用层先给出可归因错误，不留半行数据）

### S-27032e6c508496c5.3f0ee805dd7a9e3b 软删保留行

**组会话、成员表与覆盖层列** · 主规格

- **WHEN** 移除一个成员
- **THEN** 该成员行仍在 `group_members` 里且 `removed_at` 非空，其消息与摘要行数不变

### S-f78255553354469a.cbc3ad76fc9ac4e8 同名可在移除后重建

**组会话、成员表与覆盖层列** · 主规格

- **WHEN** 移除「甲」后再加入同名「甲」
- **THEN** 新行使用新的成员 id（旧行的成员 id 不变），两条 id 不同

### S-c39b6b00c6dd5aed.11c76f81bab08d2d 删除组级联删成员

**组会话、成员表与覆盖层列** · 主规格

- **WHEN** 删除一个含成员的组会话
- **THEN** 该组的 group_members 行数为 0，其它组与会话不受影响

### S-0b046058cda32b04.c6d4481296b897c5 旧会话 kind 为 single 且没有覆盖层

**组会话、成员表与覆盖层列** · 主规格

- **WHEN** 变更前的数据库升级后读出旧会话
- **THEN** 它们的 kind 为 single、overrides_json 为 NULL（等价于无覆盖），行为与变更前一致

### S-06bcd9a08416a3bd.0eb9a55749db3d3b 两处覆盖层用同一个解析器

**组会话、成员表与覆盖层列** · 主规格

- **WHEN** 分别给单 agent 会话与组成员写同一份覆盖层内容
- **THEN** 读回来的生效配置相同（同一解析器、同一格式，不存在两套字段名）

### S-8ea24092d025d0f1.f6a213ac76a04746 新建组自发反应默认开启

**组会话、成员表与覆盖层列** · 主规格

- **WHEN** 从空库新建一个组并读回该会话
- **THEN** `reactionsEnabled = true`、库里 `reactions_enabled = 1`

### S-d610fd03012b370c.b0de1ede7705bd77 关闭开关被持久化

**组会话、成员表与覆盖层列** · 主规格

- **WHEN** 把某组的 `reactionsEnabled` 更新为 `false` 后重新打开数据库读取
- **THEN** 该行 `reactions_enabled = 0`，读回 `reactionsEnabled = false`

### S-e632733af6709ee7.b058f5fcb2096fba 旧组升级后默认关闭

**组会话、成员表与覆盖层列** · 主规格

- **WHEN** 一个 v9 数据库里的既有组行升级到 v11 后读出
- **THEN** 该行 `reactions_enabled = 0`、`max_reaction_rounds` 为 NULL（用产品默认上限），旧点名行为不变

### S-908c7c6ae3e2e1ab.97498f64c3549c7a 单会话行的组设置不改变行为

**组会话、成员表与覆盖层列** · 主规格

- **WHEN** 单会话行的 `reactions_enabled` 为 0 或 1、`max_reaction_rounds` 为任意值或 NULL
- **THEN** 单 Agent 的发送、恢复、压缩与界面行为完全一致（这两列只对组有意义）

### S-fa20a2710d06c1a6.8c87e3b14703dc34 版本 8 数据库无损升级

**Schema migration v8 to v9** · 主规格

- **WHEN** 一个已有会话、消息、摘要与附件的版本 8 数据库升级到版本 9
- **THEN** 既有数据全部可读，消息数、摘要数、会话 agent_type 不变；旧消息 author 为 NULL、visibility 为 public、旧会话 kind 为 single 且 overrides_json 为 NULL、旧摘要 member_id 为 NULL

### S-e1d50b10dc7ca96e.10b4030b9767b086 升级产物与全新建库结构一致

**Schema migration v8 to v9** · 主规格

- **WHEN** 比较「版本 8 库升级后的结构」与「全新建库的 `_onCreate` 结构」
- **THEN** 对 messages / sessions / summary_nodes / group_members 分别取 `PRAGMA table_info` 与 `PRAGMA index_list`，两边逐项一致（列名、类型、默认值、索引名与索引列）

### S-ca499d9323719f4e.c0e81d18d67f344f 新建数据库直接含新列新表

**Schema migration v8 to v9** · 主规格

- **WHEN** 从空目录创建版本 9 数据库
- **THEN** messages 含 author/visibility、sessions 含 kind 与 overrides_json、summary_nodes 含 member_id、group_members 存在（含 overrides_json 与 removed_at）

### S-9cc1ab681e45693b.39e107c2f5086ec4 迁移不删行

**Schema migration v8 to v9** · 主规格

- **WHEN** 升级完成
- **THEN** 迁移前后的 messages / sessions / summary_nodes 行数完全一致（验收读真实行数）

### S-5de1e875ee4367d3.b1a2460356dd791c 版本 9 数据库无损升级到 11

**Schema migration v9 to v11** · 主规格

- **WHEN** 一个已有组、单会话、消息、摘要与成员的版本 9 数据库升级到版本 11
- **THEN** 既有数据全部可读，消息数、摘要数、成员数、会话 agent_type 不变；旧组行 `reactions_enabled = 0`、`max_reaction_rounds` 为 NULL，**旧单会话行 `reactions_enabled = 1`**（DB 行与 `fromRow` 各断言一次），旧单会话的 kind/overrides 等字段不变

### S-6da66791a33cbce7.75bfcf2d54cd9d0a 版本 10 缺上限列的库补列

**Schema migration v9 to v11** · 主规格

- **WHEN** 一个由上一轮同步实现升到 v10、已有 `reactions_enabled`、但 `sessions` 缺 `max_reaction_rounds` 的数据库升级到 v11
- **THEN** 只补上可空的 `max_reaction_rounds` 列；旧组行 `reactions_enabled = 0` 保持不变，旧单会话行 `reactions_enabled = 1` 保持不变，所有既有行数不变；升级后 `INSERT` 组设置不再报「no column named max_reaction_rounds」

### S-cd99501ee790200d.dd6bc30449e1b5fe 升级产物与全新建库结构一致

**Schema migration v9 to v11** · 主规格

- **WHEN** 比较「版本 9 库升级后的结构」「版本 10 缺列库升级后的结构」与「全新建库的 `_onCreate`（v11）结构」
- **THEN** 对 sessions / messages / summary_nodes / group_members 分别取 `PRAGMA table_info` 与 `PRAGMA index_list`，两边逐项一致（列名、类型、非空、默认值、索引名与索引列）

### S-2e19473651a7d7c0.58f0e046ff34d98b 新建数据库直接含新列

**Schema migration v9 to v11** · 主规格

- **WHEN** 从空目录创建版本 11 数据库
- **THEN** sessions 含 `reactions_enabled INTEGER NOT NULL DEFAULT 1` 与 `max_reaction_rounds INTEGER`（可空），新建组行读出 `reactionsEnabled = true`、`maxRounds = null`

### S-eeea27613c43f6f3.57170b7b7af65260 迁移不删行

**Schema migration v9 to v11** · 主规格

- **WHEN** 升级完成
- **THEN** 迁移前后的 messages / sessions / summary_nodes / group_members 行数完全一致（验收读真实行数）

### S-ca9abeafd1809e37.23429264ea704f61 版本 11 数据库无损升级

**会话工作区列与 v11→v12 迁移** · 主规格

- **WHEN** 一个已有会话、消息、摘要、成员与附件的版本 11 数据库被期望版本 12 的代码打开
- **THEN** 执行 `ALTER TABLE sessions ADD COLUMN workspace TEXT`；既有数据全部可读，messages / sessions / summary_nodes / group_members 行数与升级前完全一致（验收读真实行数），所有既有会话的 `workspace` 为 `NULL`（= 用缺省，行为与变更前一致）

### S-98f446ff23f5c4d6.2c89f7d76d204f0e 新建数据库直接含工作区列

**会话工作区列与 v11→v12 迁移** · 主规格

- **WHEN** 从空目录创建版本 12 数据库
- **THEN** `CREATE TABLE sessions` 含 `workspace` 列，新建会话行的 `workspace` 为 `NULL`；升级后的结构与全新建库结构逐项一致（`PRAGMA table_info(sessions)`）

### S-aa0e876c4a4e3155.9e875da168b02ce0 带工作区的会话往返

**会话工作区列与 v11→v12 迁移** · 主规格

- **WHEN** 用一个已存在的目录调用 `SessionRepository.create(workspace: <路径>)`，随后按 id 读回该会话
- **THEN** 读回的 `Session.workspace` 与写入值逐字相等（库里该列的文本也相同）；不传该参数的会话读回 `NULL`

### S-1d4ee0d018d3ca19.ffc2a44c19883ee4 原地写工作区必须确认唯一行

**会话工作区列与 v11→v12 迁移** · 主规格

- **WHEN** 对一个存在的会话调用 `updateWorkspace`，随后再对一个不存在的会话 id 调用同一个方法
- **THEN** 第一次更新恰好 1 行并读回新值；第二次显式失败并说明「没有更新到唯一既有行」，数据库不变（不产生半行、不伪造成功）

### S-594b86bffae3c298.02e89058d687a5d7 旧行的缺省语义

**会话工作区列与 v11→v12 迁移** · 主规格

- **WHEN** 升级一个变更前创建的数据库后读出旧会话
- **THEN** 每条旧会话的 `workspace` 为 `NULL`，其消息、摘要、成员与模板选择不受影响；恢复路径据此使用既有缺省工作区，不报错

### S-a0ed3ab578d7d2de.a4a9f2ed6dc6b9f5 迁移只加列并回填关闭

**并行反应开关列（schema v12→v13）** · 主规格

- **WHEN** 用 v12 库（含若干既有组）打开升级后的应用
- **THEN** `sessions` 表新增 `parallel_enabled` 列、既有组行值为 0（串行，行为不变），其它字段不变；再次打开不重复迁移

### S-3f3ea55423921179.719034cb662ba914 新建组默认开启

**并行反应开关列（schema v12→v13）** · 主规格

- **WHEN** 迁移后用户新建一个组（不显式传 `parallelEnabled`）
- **THEN** 该组 `parallel_enabled = 1`（并行默认开启），`group.list` 返回 `parallelEnabled: true`

### S-daae9a890cf01f7d.3f0dd247eec26bc3 模型序列化双向一致

**并行反应开关列（schema v12→v13）** · 主规格

- **WHEN** 读 `Session` 模型与 `group.list` 输出
- **THEN** `parallelEnabled` 在模型、`sessions` 列与 RPC JSON 三处一致（缺列的旧库经迁移后同样有值）

### S-e852d5ff20ebfd0c.54a752cf45a0d238 迁移只加可空列

**群主列（schema v13→v14）** · 主规格

- **WHEN** 用 v13 库（含若干既有组）打开升级后的应用
- **THEN** 中间版本仅添加可空列，不更改原字段。继续迁移时按最终版本修复群主，再次打开不重复加列或创建成员

### S-8a37482d0e3175c6.c176f048e7175c8b 新建群保存有效群主

**群主列（schema v13→v14）** · 主规格

- **WHEN** 任一顶层建群入口成功返回
- **THEN** owner_member_id 指向同一个群的有效成员，群及群主在同一提交中可见

### S-613847366012eb83.268ea1fab1b1330e 模型序列化双向一致

**群主列（schema v13→v14）** · 主规格

- **WHEN** 读 `Session` 模型与 `group.list` 输出
- **THEN** `ownerMemberId` 在模型、`sessions` 列与 RPC JSON 三处一致（有群主时为该成员 id，无则为 null）

### S-07d6d40a6a420460.d825cc531913d911 移除群主成员不留悬空引用

**群主列（schema v13→v14）** · 主规格

- **WHEN** 成员移除与群主转让发生竞争
- **THEN** 在写入事务中复核成员和群主。拒绝移除当前群主，提交后群主始终指向有效成员

### S-fdf4d042b880a832.bda6b103e3753375 v14 数据库无损升级

**外部线程列（schema v14→v15）** · 主规格

- **WHEN** 一个含既有会话、群成员、消息与摘要的 v14 数据库被 v15 代码打开
- **THEN** 执行四条 `ADD COLUMN`；既有数据全部可读、四张表行数与升级前一致；所有既有行的四列均为 NULL；再次打开不重复迁移

### S-d373a5b69e774020.c9079a04cdbafba0 新建数据库直接含四列

**外部线程列（schema v14→v15）** · 主规格

- **WHEN** 从空目录创建 v15 数据库
- **THEN** `PRAGMA table_info(sessions)` 含 `external_thread_id` / `external_last_seq`，`PRAGMA table_info(group_members)` 含同名列；结构与升级后的库逐项一致

### S-f4003f7a605aff6e.30ef9dc3352eaf14 外部线程状态往返

**外部线程列（schema v14→v15）** · 主规格

- **WHEN** 对一个外部单聊会话写入 `external_thread_id = "thr_x"`、`external_last_seq = 42`，随后读回；对群成员行同样写入并读回
- **THEN** 读回的字段与写入值逐字相等；未写入的行两字段为 null

### S-fc648daa3785ba42.d904eaddc5cdf843 原地写必须确认唯一行

**外部线程列（schema v14→v15）** · 主规格

- **WHEN** 对一个存在的会话调用外部状态写入口，随后对一个不存在的 id 调用同一个方法
- **THEN** 第一次恰好更新 1 行并读回新值；第二次显式失败并说明「没有更新到唯一既有行」，数据库不变

### S-4f40221f4499b5f5.9c219f2f9fe9748c 切模板清空外部状态

**外部线程列（schema v14→v15）** · 主规格

- **WHEN** 一个单聊会话从引用 Codex provider 的模板切换到另一个模板（或反过来）
- **THEN** 该会话的 `external_thread_id` 与 `external_last_seq` 被清空；下一次需要外部执行时从 bootstrap 开始，MUST NOT 续用旧 thread

### S-52c6bd5401edbbf7.b7d051973d7d2df5 群成员重建清空外部状态

**外部线程列（schema v14→v15）** · 主规格

- **WHEN** 用户修改一个外部成员的模板或覆盖层并保存（实例重建）
- **THEN** 该成员行的 `external_thread_id` 与 `external_last_seq` 被清空；下一次起跑用新人格 bootstrap

### S-5a72f6cbbc181db4.a474f92b84937bd4 带工具和摘要的单聊升级

**旧顶层聊天原地升级** · 主规格

- **WHEN** 旧聊天含覆盖层、消息、私有思考、工具、附件、压缩依赖、外部线程或发送记录
- **THEN** 原会话 ID、消息 ID 和 seq、附件及回执链接不变，原模板、工具权限、线程及游标、摘要和私有内容归原成员。旧回执按原 ID 可查，历史证据缺失不得补造
- **AND** 连续打开两次只生成一个成员和一个群主，原子运行仍按原父引用查询

### S-c492fc2f84d35069.1b553e88535430fa 旧群缺少有效群主

**旧顶层聊天原地升级** · 主规格

- **WHEN** 群主缺失、已移除或指向其他群
- **THEN** 仅有一人时自动指定，空群提示添加首位成员，多人群提示选择在册成员。后两者修复前拒绝新派工，保留查阅和安全停止能力
- **AND** 有效的旧群主与既有成员 ID、反应和并行配置不变

### S-861fb107e4dc7692.80e7e35b24f56508 升级中断

**旧顶层聊天原地升级** · 主规格

- **WHEN** 写入任一成员映射或摘要依赖时出错
- **THEN** 整体回滚，版本号不前进，记录可归因失败，原备份可独立恢复

### S-a4a933e1c8bd3e06.adbcd981e2050d9d 升级和重复打开

**普通群层级和内部子运行分别持久化** · 主规格

- **WHEN** 带旧单成员群、多人群、旧内部子运行及历史回执的数据库升级并再次打开
- **THEN** 既有群仍为根群，身份、消息、线程、工作、摘要和原发送标识不变。没有新增外部授权。旧子运行仍被原父会话管理，不显示为普通子群

### S-fee49886e8c838ef.d5a2732e7285f5c3 持久化失败

**普通群层级和内部子运行分别持久化** · 主规格

- **WHEN** 升级或建群期间写入成员、角色或关联失败
- **THEN** 事务回滚，不留下部分升级、错误索引、孤儿身份或重复事件。升级失败可用校验过的备份在独立根恢复旧版本

### S-0cda2582206c4d95.053be1b429c86cc3 外部参与者离开后的历史

**普通群层级和内部子运行分别持久化** · 主规格

- **WHEN** 转让群主、撤销参与、移除来源成员并重启
- **THEN** 历史公开消息保留原作者和外部身份标记，不会归给同名新成员。失效记录不能继续请求历史或取得执行授权

### S-28dcbe0aac0476b2.de2ec4bd5a70d6db 用户明确执行冻结范围的清理

**用户主导的开发版旧会话一次性清理** · 主规格

- **WHEN** 开发版身份和范围确认一致且无在途冲突，用户本人或本次明确受托的 Agent 按原冻结集合执行不可逆操作
- **THEN** 清除边界内全部根群、子群、旧单聊、子运行、私有与公开记录、工作投递、请求、摘要、索引及独占托管附件，核验无残留和孤儿。共享内容按引用保留。正式版、登录、配对、模板、配置、用户源文件和边界外新记录不变

### S-74fa2ed6f2770977.9d42dbba6070911f 身份、范围或前提不符

**用户主导的开发版旧会话一次性清理** · 主规格

- **WHEN** 未经用户明确授权、正式版、存在新引用或在途写入，或目标与预览不一致
- **THEN** 不执行清理，不切根、不归档隐藏。失败时诚实报告已处理与残留，禁止自动扩围或重扫后删除新记录

### S-103c14f9858d56fb.3a3f2b4edbf18df7 本次明确授权的停机维护

**用户主导的开发版旧会话一次性清理** · 主规格

- **WHEN** 用户已明确授权本次清理，唯一开发版已停机，配套开发 CLI 独占原根并绑定原预览
- **THEN** 区分历史状态与真实在途写入，核对冻结文件和非级联引用。保留并报告不明文件，冻结文件身份变化拒绝，提交后按原清单恢复。核对新群、登录和配置，禁止重放。日常版、通用 RPC 和常规全测不获得代删能力

### S-1ba952769b3ff6d6.fae537cad1b412df Completed legacy boundary drops obsolete boundary triggers on open

**Non-destructive cleanup of completed one-time boundary triggers** · 主规格

- **WHEN** `store::open` opens a database containing `legacy_boundary(completed IS NOT NULL)` and leftover `boundary_*` triggers alongside active chat rows and `history_*` triggers
- **THEN** all `boundary_*` triggers are dropped, all `history_*` and operational triggers remain intact, and every session, message, and history row is preserved unchanged.

### S-957ba3f57e4bc187.79d6f2c1c819f313 Incomplete legacy boundary does not drop boundary triggers prematurely

**Non-destructive cleanup of completed one-time boundary triggers** · 主规格

- **WHEN** a database contains `legacy_boundary(completed IS NULL)`
- **THEN** `store::open` leaves existing triggers untouched.

### S-0fb77cee46b1921b.6fff71547a321588 稳态长会话轮次仅水合未覆盖尾部与保留消息

**长会话上下文投影支持按已验证摘要边界有界载入** · bound-long-session-projection-history-load (ADDED)

- **WHEN** 一个包含大量历史消息的会话已有覆盖前段的经验证 L1/L2 摘要，且该区间内无新编辑，核心连续执行新一轮投影
- **THEN** 稳态投影 SHALL 仅完整加载并解析覆盖边界之后的尾部消息及 `context_retention` 指向的保留消息，其生成的模型消息序列、`retained_ids` 与 `coveredThrough` SHALL 与全量加载路径逐项一致

### S-7127a3137902c1e4.0b4553994b8bdaed 已覆盖历史发生编辑或摘要变化时自动回退全量核验

**长会话上下文投影支持按已验证摘要边界有界载入** · bound-long-session-projection-history-load (ADDED)

- **WHEN** 已覆盖区间内的历史消息被修改、标签变更、摘要状态变动或本次规划触发旧区间重算
- **THEN** 核心 SHALL 自动跳过前缀缓存并回退全量加载与 `source_proof` 核验，准确检出失效摘要，SHALL NOT 返回陈旧投影
