//! Assignment survives the lifetime of a single request. The grant does not.
use super::*;

pub(super) fn check_available(c: &Connection, id: &str, member: &str) -> Result<(), RpcError> {
    if c.query_row("SELECT EXISTS(SELECT 1 FROM work_grants g JOIN group_work w ON w.id=g.work
        WHERE w.sid=(SELECT sid FROM group_work WHERE id=?1) AND (g.work=?1 OR g.member=?2)
        AND (g.live=1 OR EXISTS(SELECT 1 FROM work_audit a WHERE a.execution=g.execution AND a.decision IN ('started','unknown'))))",
        params![id,member],|r|r.get::<_,bool>(0))? {return Err(invalid("work_still_running"))}
    Ok(())
}

pub(super) fn issue(
    c: &Connection,
    scope: &str,
    step: Option<&str>,
    id: &str,
    member: &str,
    claim: Option<i64>,
) -> Result<String, RpcError> {
    if scope.is_empty() {
        return Err(invalid("work_scope_required"));
    }
    check_available(c, id, member)?;
    let exec = new_id();
    c.execute("INSERT INTO work_grants(execution,work,member,scope,step,claim_seq,started_at) VALUES(?,?,?,?,?,?,?)",
        params![exec,id,member,scope,step,claim,now_ms()])?;
    c.execute(
        "UPDATE group_work SET runner=?,execution=?,reason=NULL WHERE id=?",
        params![member, exec, id],
    )?;
    Ok(exec)
}
pub(super) fn revoke(c: &Connection, exec: &str, reason: &str) -> Result<(), RpcError> {
    c.execute(
        "UPDATE work_grants SET live=0,ended=?,ended_at=? WHERE execution=? AND live=1",
        params![reason, now_ms(), exec],
    )?;
    Ok(())
}
pub(super) fn owns(c: &Connection, id: &str, member: &str) -> Result<bool, RpcError> {
    Ok(c.query_row(
        "SELECT EXISTS(SELECT 1 FROM group_work w JOIN work_grants g ON w.execution=g.execution
        WHERE w.id=? AND w.runner=? AND w.state='active' AND g.same_instance=1
        AND NOT EXISTS(SELECT 1 FROM temp.work_cleanup_blocked b WHERE b.execution=g.execution))",
        params![id, member],
        |r| r.get(0),
    )?)
}
pub(super) fn blocked(c: &Connection, sid: &str, member: &str) -> Result<bool, RpcError> {
    Ok(c.query_row("SELECT EXISTS(SELECT 1 FROM group_work w WHERE w.sid=?1 AND
      ((w.runner=?2 AND w.state IN ('active','stopping')) OR EXISTS(
        SELECT 1 FROM work_audit a WHERE a.work=w.id AND a.member=?2 AND a.decision IN ('started','unknown'))))",
        params![sid,member],|r|r.get(0))?)
}
pub(super) fn log(c: &Connection, id: &str) -> RpcResult {
    let mut q=c.prepare("SELECT g.execution,g.member,g.scope,g.step,g.claim_seq,g.live,g.ended,g.started_at,g.ended_at,
        a.run,a.call_id,a.tool,a.decision,p.outcome,p.generation,p.artifact
        FROM work_grants g LEFT JOIN work_audit a ON a.execution=g.execution LEFT JOIN work_proofs p ON p.audit=a.seq
        WHERE g.work=? ORDER BY g.rowid,a.seq")?;
    let rows=q.query_map([id],|r|Ok(json!({
        "executionId":r.get::<_,String>(0)?,"memberId":r.get::<_,String>(1)?,"requestId":r.get::<_,String>(2)?,
        "stepId":r.get::<_,Option<String>>(3)?,"claimSeq":r.get::<_,Option<i64>>(4)?,"live":r.get::<_,bool>(5)?,
        "endReason":r.get::<_,Option<String>>(6)?,"startedAt":r.get::<_,i64>(7)?,"endedAt":r.get::<_,Option<i64>>(8)?,
        "runId":r.get::<_,Option<String>>(9)?,"callId":r.get::<_,Option<String>>(10)?,
        "tool":r.get::<_,Option<String>>(11)?,"decision":r.get::<_,Option<String>>(12)?,
        "outcome":r.get::<_,Option<String>>(13)?,"generation":r.get::<_,Option<String>>(14)?,"artifact":r.get::<_,Option<String>>(15)?
    })))?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(Value::Array(rows))
}
