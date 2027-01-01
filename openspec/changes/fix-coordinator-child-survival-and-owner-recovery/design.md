# Design: `fix-coordinator-child-survival-and-owner-recovery`

## 1. 子群委托监管器（`cross.rs::supervise`）

当前 `cross.rs:563-591` 每 250ms 执行以下查询判断是否中止子群委托：

```sql
SELECT e.revoked IS NULL
AND (d.source='@caller' OR EXISTS(SELECT 1
  FROM group_work w
  WHERE w.sid=d.source
  AND w.execution=d.execution
  AND w.state='active'
  AND w.execution IN (SELECT execution FROM temp.usable_work_grants)))
FROM delegations d
JOIN external_participants e ON e.id=d.participant
WHERE d.id=?
AND d.status IN ('accepted','running')
```

### 根因与修正

在统筹群「先完先审」流程中，统筹群主在 Step 2 认领父工单 `W1`（执行号 `E1`）并并行拉起子群 A、B；子群 A 率先交付后，群主经 `group_route` 交棒给审查员，Step 2 正常结束并在 `work_grants` 写入 `live = 0, ended = 'step_ended'`；后续群主还可能经 `continueWork`/`continueWorks` 续签同一父工单 `W1`（签发同 `claim_seq` 的新执行号 `E2` 并更新 `group_work.execution = E2`）以先合入子群 A，此时慢子群 B 仍在运行。另外，`schema.sql` 的 `revoke_member_work` 触发器在成员变更/移除时会用 `coalesce(ended, 'member_changed')` 保留既有 `'step_ended'` 并将 `same_instance` 置 `0`，因此必须同时校验 `same_instance = 1`。

修正方案将查询抽取为可单测的纯函数 `delegation_still_authorized(c: &Connection, id: &str) -> Result<Option<bool>, RpcError>`：

```sql
SELECT e.revoked IS NULL
AND (
  d.source = '@caller'
  OR EXISTS(
    SELECT 1
    FROM group_work w
    WHERE w.sid = d.source
      AND w.execution = d.execution
      AND w.state = 'active'
      AND w.execution IN (SELECT execution FROM temp.usable_work_grants)
  )
  OR EXISTS(
    SELECT 1
    FROM work_grants g
    JOIN group_work w
      ON w.id = g.work
     AND w.sid = d.source
     AND w.runner = d.member
     AND w.state = 'active'
    JOIN work_grants cg
      ON cg.execution = w.execution
     AND cg.work = w.id
     AND cg.member = d.member
    WHERE g.execution = d.execution
      AND g.member = d.member
      AND g.same_instance = 1
      AND g.ended = 'step_ended'
      AND cg.same_instance = 1
      AND (
        cg.execution = g.execution
        OR (g.claim_seq IS NOT NULL AND cg.claim_seq = g.claim_seq)
      )
      AND (
        cg.execution IN (SELECT execution FROM temp.usable_work_grants)
        OR (
          cg.ended = 'step_ended'
          AND NOT EXISTS (
            SELECT 1 FROM temp.work_cleanup_blocked b WHERE b.execution = cg.execution
          )
        )
      )
      AND EXISTS(
        SELECT 1
        FROM group_tasks t
        WHERE t.group_id = d.source
          AND t.client_send_id = d.source_send
          AND t.status IN ('accepted', 'running')
      )
  )
)
FROM delegations d
JOIN external_participants e ON e.id = d.participant
WHERE d.id = ?
  AND d.status IN ('accepted', 'running')
```

安全边界核对：
- 参与关系被撤销（`e.revoked IS NOT NULL`）→ 立刻返回 `false` 并终止子群。
- 父工单完成、撤回、取消或释放（`w.state <> 'active'`），或释放重领产生新 `claim_seq` → 立刻返回 `false` 并终止子群。
- 成员移除或模板/覆盖层变更（`revoke_member_work` 置 `same_instance = 0`）→ 立刻返回 `false` 并终止子群。
- 父步骤异常终止或核心重启（`ended` 非 `'step_ended'`，例如 `'cancelled'` / `'core_restarted'` / `'failed'` / `'revoked'`，或存在 `work_cleanup_blocked`）→ 立刻返回 `false` 并终止子群。
- 父群链本身已结束、失败或被取消（`group_tasks.status NOT IN ('accepted', 'running')`）→ 立刻返回 `false` 并终止子群。
- 正常交棒（`g.ended = 'step_ended'` 且 `w.state = 'active'` 且父链仍在运行）及群主同 `claim_seq` 续签 `W1` 期间 → 返回 `true`，允许在途并行子群继续完成工作。

## 2. 群主持单未续签的统一自续签提示

### 2.1 共用提示构造（`work::held_ungranted_hint`）

在 `work/surface.rs` 提供 `pub(in crate::native::chat) fn held_ungranted_hint(turn: &Turn, wid: &str) -> String`（并在 `work.rs:30` 重导出）：
- 当 `turn.mode() == "owner"`（注意 `group_route` 的 `members` schema 枚举显式排除了群主本人，合法自续签写法是 `members: []` + `continueWork`/`continueWorks`）：
  `"你作为群主持有进行中工作 {wid}，但本轮尚未续签执行授权（当前仅开放只读/基础工具），本次操作未执行。请直接调用 group_route，members 传空数组 [] 并传入 continueWork: \"{wid}\"（或 continueWorks: [\"{wid}\"]，勿与其他成员混传）续签授权后再调用该工具（勿原地重复重试），或按需先 release 原工作。"`
- 当非群主（普通成员）：
  沿用现有文案 `"你名下有进行中工作 {wid}，但本轮未获得执行授权（当前仅开放只读工具），本次操作未执行。请用 group_react 说明进展并请群主用 continueWork/continueWorks 续签授权，或按需先 release 原工作。"`

### 2.2 接入两处拦截点与一处前置尾部提示

1. **`model.rs::Attempt::refuse_batch`（原生模型，`model.rs:648`）**：替换现有硬编码文案为 `work::held_ungranted_hint(turn, &wid)`。
2. **`external/bridge.rs::invoke`（Codex / Antigravity 外部桥，`bridge.rs:472`）**：在 `!offered && self.catalog.contains(name)` 分支中，若 `turn.work_execution.is_none() && turn.delegated_by.is_none() && work::has_template_tool(&turn, &self.cfg, name)` 且 `work::held_active_id(&turn)` 返回 `Some(wid)`，返回 `Ok(text(&work::held_ungranted_hint(&turn, &wid), true))`；否则仍返回 `"execution_permission_required：当前工作未授权此操作"`。
3. **`work/surface.rs::step_notices`（尾部动态提示，零 KV Cache 前缀抖动）**：当 `current.is_none()` 且 `turn.mode() == "owner"` 且 `owner(&c, sid)?.as_deref() == Some(member)` 时，若 `held_active_id(turn)` 返回 `Some(wid)`，追加一句：
   `"你名下有进行中工作 {wid}，本轮尚未续签执行授权；若需调用跨群、工作区或其他受限工具，请先调用 group_route，members 传空数组 [] 并传入 continueWork: \"{wid}\"（或 continueWorks: [\"{wid}\"]，勿与其他成员混传）续签授权。"`

> **不放宽授权边界**：不将 `group_external_read` 或 `group_workspace_status` 豁免出工作授权（遵守 `group-task-authorization` 主规格），仅修复监管误杀与自续签指引缺失两处根因。
