## ADDED Requirements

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
