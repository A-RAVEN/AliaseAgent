//! 异步视频生成作业（add-async-video-generation 2.2 / 2.4）：
//! 持久化提交占位、冻结目标、幂等防重、取消竞态、有限轮询与安全取回落盘。
//!
//! - 目标与能力取自 `tools/video_generation.rs` 的纯函数（resolve / capabilities /
//!   prepare_submit / parse_submit / parse_result / download_target），本模块不重复解析协议；
//! - 一次原发送（群 + clientSendId）只承载一个计费意图：先落库 submitting 占位再发唯一一次上游请求；
//! - 结果未知只写「结果未知，可能已计费」并只允许查证；取消请求与确认分开；
//! - 终态按持久化版本串行决议，各只通知一次；下载只接受同源 /v1/videos/<id>/content，
//!   `video::probe` 校验视频轨后写入本群成员私有视频附件（显式分享后才进入公开消息）。
//! 测试只用受控字节与受控响应，不访问真实网络服务。
use super::tools::video_generation as adapter;
use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use reqwest::Client;
use rusqlite::{Connection, OptionalExtension, params};
use sha2::{Digest, Sha256};

pub(in crate::native) const SUBMITTING: &str = "submitting";
pub(in crate::native) const UNKNOWN: &str = "unknown";
pub(in crate::native) const ACCEPTED: &str = "accepted";
pub(in crate::native) const CANCEL_REQUESTED: &str = "cancel_requested";
pub(in crate::native) const CANCELLED: &str = "cancelled";
pub(in crate::native) const FAILED: &str = "failed";
pub(in crate::native) const RETRIEVING: &str = "retrieving";
pub(in crate::native) const RETRIEVAL_FAILED: &str = "retrieval_failed";
pub(in crate::native) const READY: &str = "ready";

const MAX_BYTES: usize = video::MAX_BYTES;
const POLL_INTERVAL_MS: i64 = 5_000;
const UNKNOWN_MESSAGE: &str = "视频生成结果未知，可能已计费。不会自动重试生成，只用原作业查证。";
const CANCEL_UNSUPPORTED: &str = "当前视频服务未声明取消能力，远端可能继续执行与计费。";
const COLUMNS: &str = "id,sid,member,send,call,run,target,fingerprint,prompt,image,remote,status,version,polls,next_poll_at,error,video,notified,created_at,updated_at";

fn failure(message: impl Into<String>) -> Value {
    json!({"ok": false, "error": message.into()})
}
fn hash(value: &Value) -> String {
    format!("{:x}", Sha256::digest(value.to_string().as_bytes()))
}
pub(in crate::native) fn ensure_schema(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS video_jobs(
  id TEXT PRIMARY KEY, sid TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE, member TEXT NOT NULL, send TEXT NOT NULL,
  call TEXT NOT NULL, run TEXT NOT NULL, target TEXT NOT NULL, fingerprint TEXT NOT NULL,
  prompt TEXT NOT NULL, image TEXT, remote TEXT, status TEXT NOT NULL,
  version INTEGER NOT NULL DEFAULT 0, polls INTEGER NOT NULL DEFAULT 0, next_poll_at INTEGER,
  error TEXT, video TEXT, notified INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL
);
CREATE UNIQUE INDEX IF NOT EXISTS video_jobs_intent ON video_jobs(sid, send);
CREATE TABLE IF NOT EXISTS video_job_events(
  job TEXT NOT NULL REFERENCES video_jobs(id) ON DELETE CASCADE, rev INTEGER NOT NULL, kind TEXT NOT NULL, data TEXT NOT NULL,
  created_at INTEGER NOT NULL
);",
    )
}
pub(super) fn ensure(db: &Connection) -> Result<(), RpcError> {
    ensure_schema(db)?;
    Ok(())
}
fn conn(core: &Core) -> Result<std::sync::MutexGuard<'_, Connection>, RpcError> {
    core.db
        .lock()
        .map_err(|_| RpcError::internal("数据库锁异常"))
}
/// Only the local group list gets this hint. It does not depend on timeline pagination.
pub(in crate::native) fn groups_with_jobs(
    core: &Core,
) -> Result<std::collections::HashSet<String>, RpcError> {
    let db = conn(core)?;
    let mut q = db.prepare("SELECT DISTINCT sid FROM video_jobs")?;
    Ok(q.query_map([], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?)
}

fn job_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Value> {
    Ok(json!({
        "id": r.get::<_, String>(0)?, "groupId": r.get::<_, String>(1)?, "member": r.get::<_, String>(2)?,
        "clientSendId": r.get::<_, String>(3)?, "callId": r.get::<_, String>(4)?, "runId": r.get::<_, String>(5)?,
        "target": serde_json::from_str::<Value>(&r.get::<_, String>(6)?).unwrap_or(Value::Null),
        "fingerprint": r.get::<_, String>(7)?, "prompt": r.get::<_, String>(8)?,
        "image": r.get::<_, Option<String>>(9)?, "remote": r.get::<_, Option<String>>(10)?,
        "status": r.get::<_, String>(11)?, "version": r.get::<_, i64>(12)?, "polls": r.get::<_, i64>(13)?,
        "nextPollAt": r.get::<_, Option<i64>>(14)?, "error": r.get::<_, Option<String>>(15)?,
        "video": r.get::<_, Option<String>>(16)?, "notified": r.get::<_, i64>(17)? != 0,
        "createdAt": r.get::<_, i64>(18)?, "updatedAt": r.get::<_, i64>(19)?,
    }))
}
fn by_id(db: &Connection, id: &str) -> Result<Option<Value>, RpcError> {
    Ok(db
        .query_row(
            &format!("SELECT {COLUMNS} FROM video_jobs WHERE id=?"),
            [id],
            job_row,
        )
        .optional()?)
}
fn by_send(db: &Connection, sid: &str, send: &str) -> Result<Option<Value>, RpcError> {
    Ok(db
        .query_row(
            &format!("SELECT {COLUMNS} FROM video_jobs WHERE sid=? AND send=?"),
            params![sid, send],
            job_row,
        )
        .optional()?)
}
fn event(db: &Connection, job: &str, rev: i64, kind: &str, data: Value) -> Result<(), RpcError> {
    db.execute(
        "INSERT INTO video_job_events(job,rev,kind,data,created_at) VALUES(?,?,?,?,?)",
        params![job, rev, kind, data.to_string(), now_ms()],
    )?;
    Ok(())
}
pub(in crate::native) fn is_terminal(status: &str) -> bool {
    matches!(status, CANCELLED | FAILED | READY)
}
pub(in crate::native) fn status_text(job: &Value) -> String {
    match job["status"].as_str().unwrap_or("") {
        SUBMITTING => "正在提交，请勿重复生成。".into(),
        UNKNOWN => UNKNOWN_MESSAGE.into(),
        ACCEPTED if job["error"].is_string() => {
            "自动查询已停止，请查询原视频。服务可能仍在生成并计费。".into()
        }
        ACCEPTED => "已受理，生成中。".into(),
        CANCEL_REQUESTED => "已提交取消请求，尚未获得远端确认。".into(),
        CANCELLED => "远端已确认取消。".into(),
        FAILED => job["error"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| "视频生成失败。".into()),
        RETRIEVING => "远端已完成，正在取回并校验视频。".into(),
        RETRIEVAL_FAILED => "视频取回失败，可继续取回原视频，无需重新生成。".into(),
        READY => "视频已取回并保存为本地视频附件。".into(),
        _ => "未知状态".into(),
    }
}
fn tool_text(job: &Value) -> String {
    let mut text = format!(
        "{} job_id={}",
        status_text(job),
        job["id"].as_str().unwrap_or("")
    );
    if let Some(id) = job["video"].as_str() {
        text.push_str(&format!(" video_id={id}"));
    }
    if job["status"] == ACCEPTED && job["error"].is_null() {
        text.push_str(" 结果会私下通知，可先让出发言权。")
    }
    text
}
fn fingerprint(target: &Value, prompt: &str, image: Option<&str>) -> String {
    hash(&json!([
        target["provider_id"],
        target["model"],
        target["binding"],
        prompt.trim(),
        image
    ]))
}

pub(in crate::native) enum Reservation {
    Fresh(Value),
    Reuse(Value),
    Conflict(String),
}

/// 提交占位：先落库、再发出唯一一次上游请求；同一原发送复用原记录或拒绝冲突。
pub(in crate::native) fn reserve(
    core: &Core,
    sid: &str,
    member: &str,
    send: &str,
    call: &str,
    target: &Value,
    prompt: &str,
    image: Option<&str>,
) -> Result<Reservation, RpcError> {
    let mut guard = conn(core)?;
    let db = guard.transaction()?;
    let fp = fingerprint(target, prompt, image);
    if let Some(job) = by_send(&db, sid, send)? {
        if job["member"].as_str().unwrap_or("") != member {
            return Ok(Reservation::Conflict(
                "同一原发送已有其他成员提交的视频生成作业，不能代用或代取原作业".into(),
            ));
        }
        if job["fingerprint"] != fp {
            return Ok(Reservation::Conflict(
                "同一原发送的视频生成目标或输入与已记录的不一致，拒绝再次提交".into(),
            ));
        }
        return Ok(Reservation::Reuse(job));
    }
    let id = format!("vjob_{}", new_id());
    let now = now_ms();
    db.execute(
        "INSERT INTO video_jobs(id,sid,member,send,call,run,target,fingerprint,prompt,image,status,version,created_at,updated_at)
         VALUES(?1,?2,?3,?4,?5,coalesce(json_extract(?6,'$.run'),''),?6,?7,?8,?9,?10,0,?11,?11)",
        params![id, sid, member, send, call, target.to_string(), fp, prompt.trim(), image, SUBMITTING, now],
    )?;
    event(&db, &id, 0, "reserved", json!({"status": SUBMITTING}))?;
    let job = by_id(&db, &id)?.ok_or_else(|| RpcError::internal("视频作业写入失败"))?;
    db.commit()?;
    Ok(Reservation::Fresh(job))
}

/// 按持久化版本串行决议：版本与来源状态都未变才写入下一状态（终态不可被覆盖）。
fn record(
    core: &Core,
    job: &Value,
    expect: &[&str],
    to: &str,
    kind: &str,
    patch: Value,
) -> Result<Value, RpcError> {
    let id = job["id"].as_str().unwrap_or("");
    let version = job["version"].as_i64().unwrap_or_default();
    let from = job["status"].as_str().unwrap_or("");
    if !expect.contains(&from) {
        return Err(RpcError::invalid(format!(
            "视频作业状态 {from} 不能转为 {to}"
        )));
    }
    let mut guard = conn(core)?;
    let db = guard.transaction()?;
    let next = transition(&db, id, version, from, to, kind, patch)?;
    db.commit()?;
    Ok(next)
}
fn transition(
    db: &Connection,
    id: &str,
    version: i64,
    from: &str,
    to: &str,
    kind: &str,
    patch: Value,
) -> RpcResult {
    let changed = db.execute(
        "UPDATE video_jobs SET status=?4, target=CASE WHEN ?9 THEN json_set(target,'$.immediate',json('true')) ELSE target END, remote=coalesce(?5,remote), error=?6,
          video=coalesce(?7,video), version=version+1, updated_at=?8
         WHERE id=?1 AND version=?2 AND status=?3",
        params![id, version, from, to, patch["remote"].as_str(), patch["error"].as_str(),
            patch["video"].as_str(), now_ms(),patch["immediate"]==true],
    )?;
    if changed != 1 {
        return Err(RpcError::invalid("视频作业状态已变化，请重新查看"));
    }
    event(
        &db,
        id,
        version + 1,
        kind,
        json!({"status": to, "patch": patch}),
    )?;
    by_id(&db, id)?.ok_or_else(|| RpcError::internal("视频作业丢失"))
}
pub(in crate::native) fn mark_unknown(
    core: &Core,
    job: &Value,
    reason: &str,
) -> Result<Value, RpcError> {
    record(
        core,
        job,
        &[SUBMITTING, ACCEPTED],
        UNKNOWN,
        "unknown",
        json!({"error": if reason.is_empty() { UNKNOWN_MESSAGE } else { reason }}),
    )
}
pub(in crate::native) fn accept(core: &Core, job: &Value, remote: &str) -> Result<Value, RpcError> {
    record(
        core,
        job,
        &[SUBMITTING],
        ACCEPTED,
        "accepted",
        json!({"remote": remote}),
    )
}
pub(in crate::native) fn fail(core: &Core, job: &Value, error: &str) -> Result<Value, RpcError> {
    let next = record(
        core,
        job,
        &[SUBMITTING, ACCEPTED, CANCEL_REQUESTED],
        FAILED,
        "failed",
        json!({"error": error}),
    )?;
    let _ = notify_once(core, &next, "failed"); // 失败只通知一次
    Ok(next)
}
/// 取消请求：只记录已请求，不当作已取消；能力来自 capabilities.cancel（当前恒不支持，附原因）。
pub(in crate::native) fn request_cancel(
    core: &Core,
    job: &Value,
    cancel: &Value,
) -> Result<(Value, String), RpcError> {
    if is_terminal(job["status"].as_str().unwrap_or("")) {
        return Ok((job.clone(), "作业已有终态，取消不再改变结果。".into()));
    }
    if cancel["ok"] != true {
        return Ok((job.clone(), CANCEL_UNSUPPORTED.into()));
    }
    let next = record(
        core,
        job,
        &[SUBMITTING, ACCEPTED],
        CANCEL_REQUESTED,
        "cancel_requested",
        json!({}),
    )?;
    Ok((next, "已提交取消请求，等待远端确认。".into()))
}
#[cfg(test)]
fn confirm_cancel(core: &Core, job: &Value) -> Result<Value, RpcError> {
    let next = record(
        core,
        job,
        &[CANCEL_REQUESTED, ACCEPTED, SUBMITTING],
        CANCELLED,
        "cancelled",
        json!({}),
    )?;
    let _ = notify_once(core, &next, "cancelled"); // 取消确认只通知一次
    Ok(next)
}
pub(in crate::native) fn bump_polls(core: &Core, job: &Value) -> Result<Value, RpcError> {
    let id = job["id"].as_str().unwrap_or("");
    let version = job["version"].as_i64().unwrap_or_default();
    let db = conn(core)?;
    if db.execute(
        "UPDATE video_jobs SET polls=polls+1, next_poll_at=?, version=version+1, updated_at=? WHERE id=? AND version=?",
        params![now_ms() + next_poll_delay(job), now_ms(), id, version],
    )? != 1
    {
        return Err(RpcError::invalid("视频作业状态已变化，请重新查看"));
    }
    by_id(&db, id)?.ok_or_else(|| RpcError::internal("视频作业丢失"))
}
pub(in crate::native) fn retrieval_failed(
    core: &Core,
    job: &Value,
    reason: &str,
) -> Result<Value, RpcError> {
    record(
        core,
        job,
        &[RETRIEVING, RETRIEVAL_FAILED],
        RETRIEVAL_FAILED,
        "retrieval_failed",
        json!({"error": reason}),
    )
}

/// 校验并原子落盘为成员私有视频附件（author=member、session_id=sid、message_id NULL）。
/// 视频轨与可播放格式由 `video::probe` 决定（ffprobe 级），不合格直接拒绝。
async fn store_video(core: &Core, job: &Value, bytes: &[u8]) -> Result<String, RpcError> {
    if bytes.is_empty() || bytes.len() > MAX_BYTES {
        return Err(RpcError::invalid("视频大小超出允许范围"));
    }
    let index = video::probe(core, bytes).await?;
    let timeline = serde_json::to_string(&index)?;
    let sid = job["groupId"].as_str().unwrap_or("");
    let member = job["member"].as_str().unwrap_or("");
    let id = format!("vid_{}", new_id());
    let sha = format!("{:x}", Sha256::digest(bytes));
    let mut guard = conn(core)?;
    let db = guard.transaction()?;
    db.execute(
        "INSERT INTO videos(id,scope,draft_group,session_id,message_id,author,sha,media,timeline,created_at)
         VALUES(?1,'local',NULL,?2,NULL,?3,?4,?5,?6,?7)",
        params![id, sid, member, sha, bytes, timeline, now_ms()],
    )?;
    transition(
        &db,
        job["id"].as_str().unwrap_or_default(),
        job["version"].as_i64().unwrap_or(-1),
        RETRIEVING,
        READY,
        "ready",
        json!({"video":id}),
    )?;
    db.commit()?;
    Ok(id)
}

/// 成功/失败/取消各只通知一次：只有把 notified 从 0 改成 1 的调用方才通知。
pub(in crate::native) fn notify_once(
    core: &Core,
    job: &Value,
    kind: &str,
) -> Result<bool, RpcError> {
    let id = job["id"].as_str().unwrap_or("");
    let db = conn(core)?;
    if db.execute(
        "UPDATE video_jobs SET notified=1 WHERE id=? AND notified=0",
        [id],
    )? != 1
    {
        return Ok(false);
    }
    drop(db);
    core.notify(
        "agent.event",
        json!({
            "sessionId": job["groupId"], "groupId": job["groupId"], "memberId": job["member"],
            "type": "video.generation",
            "data": {"jobId": id, "kind": kind, "status": job["status"], "message": status_text(job)}
        }),
    );
    Ok(true)
}

// A restarted scheduler has no valid work lease. Only a local operator
// can resume a known remote job. No network operations at startup.
pub(in crate::native) fn abandoned(
    core: &Core,
    sid: &str,
    send: &str,
    call: &str,
    run: &str,
) -> Result<(), RpcError> {
    let job = by_send(&*conn(core)?, sid, send)?;
    if let Some(row) = job
        && row["callId"] == call
        && row["runId"] == run
        && row["status"] == SUBMITTING
    {
        mark_unknown(core, &row, UNKNOWN_MESSAGE)?;
    }
    Ok(())
}
pub(in crate::native) fn recover(core: &Core) -> Result<(), RpcError> {
    let active = {
        let db = conn(core)?;
        let mut q = db.prepare(&format!(
            "SELECT {COLUMNS} FROM video_jobs WHERE status IN ('submitting','retrieving') OR (status='accepted' AND error IS NULL)"
        ))?;
        q.query_map([], job_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?
    };
    for job in active {
        if job["status"] == SUBMITTING {
            mark_unknown(core, &job, UNKNOWN_MESSAGE)?;
        } else if job["status"] == ACCEPTED {
            pause_watch(core, job["id"].as_str().unwrap(), "应用已重启")?;
        } else {
            retrieval_failed(core, &job, "取回时应用退出，请继续取回原视频")?;
        }
    }
    Ok(())
}
pub(in crate::native) fn pause_watch(core: &Core, id: &str, reason: &str) -> RpcResult {
    let mut c = conn(core)?;
    let tx = c.transaction()?;
    let old = by_id(&tx, id)?.ok_or_else(|| RpcError::invalid("视频记录已移除"))?;
    if old["status"] != ACCEPTED || old["error"].is_string() {
        return Ok(old);
    }
    let next = transition(
        &tx,
        id,
        old["version"].as_i64().unwrap(),
        ACCEPTED,
        ACCEPTED,
        "watch_stopped",
        json!({"error":reason}),
    )?;
    tx.commit()?;
    Ok(next)
}
fn can_poll(job: &Value) -> bool {
    matches!(job["status"].as_str(), Some(ACCEPTED | RETRIEVAL_FAILED))
}
// Magpie video.go documents a 48h default execution window for Ark.
// This bounds unattended watching only, never explicit user recovery.
pub(in crate::native) fn watch_expired(job: &Value, now: i64) -> bool {
    now.saturating_sub(job["createdAt"].as_i64().unwrap_or(0)) >= 48 * 60 * 60 * 1000
}
pub(in crate::native) fn next_poll_delay(_: &Value) -> i64 {
    POLL_INTERVAL_MS
}

fn summary(db: &Connection, job: &Value) -> Value {
    let mut out = job.clone();
    out["watchStopped"] = json!(job["status"] == ACCEPTED && job["error"].is_string());
    if let Some(t) = out["target"].as_object_mut() {
        t.retain(|k, _| {
            matches!(
                k.as_str(),
                "provider_id" | "model" | "source" | "default_route" | "cancel"
            )
        });
    }
    out["message"] = json!(status_text(job));
    out["terminal"] = json!(is_terminal(job["status"].as_str().unwrap_or("")));
    // Sharing updates the attachment link, not the job version. Never infer it from ready.
    if let Some(video) = job["video"].as_str() {
        let published = db.query_row(
            "SELECT m.seq FROM videos v JOIN messages m ON m.id=v.message_id AND m.session_id=v.session_id
             WHERE v.id=?1 AND v.session_id=?2 AND v.author=?3 AND m.visibility='public'
             AND EXISTS(SELECT 1 FROM json_each(m.attachments) WHERE json_extract(value,'$.id')=v.id)",
            params![video, job["groupId"].as_str(), job["member"].as_str()],
            |row| row.get::<_, i64>(0),
        ).optional();
        if let Ok(seq) = published {
            out["publishedSeq"] = json!(seq);
        }
    }
    out
}

fn view(db: &Connection, job: &Value) -> Value {
    let mut out = summary(db, job);
    out["events"] = json!(db
        .prepare("SELECT rev,kind,data,created_at FROM video_job_events WHERE job=? ORDER BY rev")
        .and_then(|mut q| {
            q.query_map([job["id"].as_str().unwrap_or("")], |r| {
                Ok(json!({"rev": r.get::<_, i64>(0)?, "kind": r.get::<_, String>(1)?,
                    "data": serde_json::from_str::<Value>(&r.get::<_, String>(2)?).unwrap_or(Value::Null),
                    "at": r.get::<_, i64>(3)?}))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()
        })
        .unwrap_or_default());
    out
}

fn base_client() -> Result<Client, RpcError> {
    Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(90))
        .timeout(Duration::from_secs(5 * 60))
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .build()
        .map_err(|_| RpcError::internal("视频请求初始化失败"))
}
fn first_json(text: &str) -> Option<Value> {
    if let Ok(v) = serde_json::from_str::<Value>(text) {
        return Some(v);
    }
    text.lines()
        .filter_map(|l| l.strip_prefix("data:"))
        .find_map(|l| serde_json::from_str::<Value>(l.trim()).ok())
}
async fn mcp(client: &Client, url: &str, key: &str, body: &Value) -> Option<Value> {
    let mut r = client
        .post(url)
        .header("accept", "application/json, text/event-stream")
        .header("content-type", "application/json")
        .header("authorization", format!("Bearer {key}"))
        .body(body.to_string())
        .send()
        .await
        .ok()?;
    if !r.status().is_success() {
        return None;
    }
    let mut buf = Vec::new();
    while let Some(chunk) = r.chunk().await.ok()? {
        if buf.len() + chunk.len() > crate::gateway::MAX_REQUEST_BYTES {
            return None;
        }
        buf.extend_from_slice(&chunk);
        if let Ok(text) = std::str::from_utf8(&buf)
            && let Some(v) = first_json(text)
            && v["id"] == body["id"]
        {
            return Some(v);
        }
    }
    None
}
pub(in crate::native) async fn discover(provider: &Value) -> RpcResult {
    let base = provider["base_url"].as_str().unwrap_or("");
    let url = adapter::base_url(base).map_err(RpcError::invalid)?;
    let key = provider["api_key"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| RpcError::invalid("此服务尚未配置授权"))?;
    let endpoint = format!("{}/mcp/magpie/image", url.origin().ascii_serialization());
    let response = mcp(
        &base_client()?,
        &endpoint,
        key,
        &json!({"jsonrpc":"2.0","id":1,"method":"tools/list","params":{}}),
    )
    .await
    .filter(|r| r["result"]["tools"].is_array())
    .ok_or_else(|| RpcError::invalid("无法读取此服务的视频能力，保留原目录"))?;
    let caps = adapter::capabilities(&response, base);
    let valid = ["query", "submit", "download"]
        .iter()
        .all(|k| caps[*k]["ok"] == true);
    let model = &caps["model"];
    let schema = response["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["name"] == "generate_video")
        .map(|t| &t["inputSchema"]["properties"]["model"])
        .unwrap_or(&Value::Null);
    // 可省略参数和描述文字均不能证明已配置默认视频服务。
    let default = valid
        && model["optional"] == true
        && schema["default"]
            .as_str()
            .is_some_and(|v| !v.trim().is_empty());
    Ok(
        json!({"video_models":if valid{model["enumerated"].clone()}else{json!([])},
        "video_generation":default,"video_manual":valid && model["specifiable"]==true,
        "video_enumerated":!valid || schema["enum"].is_array() || model["specifiable"]!=true}),
    )
}
fn provider_of(cfg: &Value, provider_id: &str) -> Option<Value> {
    cfg["providers"]
        .as_object()?
        .values()
        .find(|p| p["provider_id"] == provider_id)
        .cloned()
}

/// 管理入口：`videoGeneration.list/get/cancel/resume`（Web 工具卡与 CLI 共用，不触发生成）。
pub(in crate::native) async fn manage(core: &Core, method: &str, p: &Value) -> RpcResult {
    match method {
        "videoGeneration.list" => {
            let db = conn(core)?;
            let sid = p["groupId"].as_str().unwrap_or("");
            let member = p["memberId"].as_str().unwrap_or("");
            if let Some(ids) = p.get("clientSendIds") {
                if sid.is_empty()
                    || !ids.as_array().is_some_and(|rows| {
                        rows.iter()
                            .all(|id| id.as_str().is_some_and(|s| !s.is_empty()))
                    })
                {
                    return Err(RpcError::invalid("按发送查询需提供群和有效的发送列表"));
                }
                let mut stmt = db.prepare(&format!(
                    "SELECT {COLUMNS} FROM video_jobs WHERE sid=?1 AND (?2='' OR member=?2)
                     AND send IN (SELECT value FROM json_each(?3)) ORDER BY created_at DESC"
                ))?;
                let jobs = stmt
                    .query_map(params![sid, member, ids.to_string()], job_row)?
                    .map(|row| {
                        let mut item = summary(&db, &row?);
                        item.as_object_mut().unwrap().retain(|k, _| {
                            matches!(
                                k.as_str(),
                                "id" | "groupId"
                                    | "member"
                                    | "clientSendId"
                                    | "status"
                                    | "version"
                                    | "terminal"
                                    | "watchStopped"
                                    | "message"
                                    | "target"
                                    | "remote"
                                    | "video"
                                    | "publishedSeq"
                            )
                        });
                        Ok(item)
                    })
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                let has_jobs = !jobs.is_empty() || db.query_row(
                    "SELECT EXISTS(SELECT 1 FROM video_jobs WHERE sid=?1 AND (?2='' OR member=?2))",
                    params![sid, member],
                    |row| row.get::<_, bool>(0),
                )?;
                return Ok(json!({"jobs": jobs,"hasJobs":has_jobs}));
            }
            let mut stmt = db.prepare(&format!(
                "SELECT {COLUMNS} FROM video_jobs WHERE (?1='' OR sid=?1) AND (?2='' OR member=?2) ORDER BY created_at DESC"
            ))?;
            let jobs = stmt
                .query_map(params![sid, member], job_row)?
                .collect::<rusqlite::Result<Vec<_>>>()?
                .into_iter()
                .map(|job| view(&db, &job))
                .collect::<Vec<_>>();
            Ok(json!({"jobs": jobs}))
        }
        "videoGeneration.get" | "videoGeneration.cancel" | "videoGeneration.resume" => {
            let id = p["jobId"]
                .as_str()
                .filter(|s| !s.is_empty())
                .ok_or_else(|| RpcError::invalid("缺少 jobId"))?;
            let job =
                by_id(&*conn(core)?, id)?.ok_or_else(|| RpcError::invalid("视频作业不存在"))?;
            if p["groupId"].as_str().is_some_and(|g| job["groupId"] != g) {
                return Err(RpcError::invalid("视频作业不属于本群"));
            }
            let caller = p["memberId"].as_str().unwrap_or("");
            if !caller.is_empty() && caller != job["member"].as_str().unwrap_or("") {
                return Err(RpcError::invalid("只有原成员或授权用户可查看该视频作业"));
            }
            if method == "videoGeneration.get" {
                return Ok(json!({"job": view(&*conn(core)?, &job)}));
            }
            match method {
                "videoGeneration.cancel" => {
                    let caps = job["target"]["cancel"].clone();
                    let (next, message) = request_cancel(core, &job, &caps)?;
                    Ok(json!({"job": view(&*conn(core)?, &next), "message": message}))
                }
                // resume：只恢复对原作业的查询与取回，不重新生成，也不代原成员发言。
                _ => {
                    if !can_poll(&job) || !job["remote"].is_string() {
                        return Err(RpcError::invalid("没有可恢复的原视频，不能重新提交"));
                    }
                    let resumed = poll_once(core, &job, || true).await?;
                    let db = conn(core)?;
                    let current =
                        by_id(&db, &resumed["id"].as_str().unwrap_or(""))?.unwrap_or(resumed);
                    Ok(json!({
                        "job": view(&db, &current),
                        "resumed": json!({"query": current["remote"].is_string(),
                            "retrieve": current["status"] == RETRIEVAL_FAILED || current["status"] == RETRIEVING}),
                        "message": "已查询原视频，没有重新生成或发到群里。"
                    }))
                }
            }
        }
        _ => Err(RpcError::invalid("不支持的视频作业操作")),
    }
}

// Only the future that won the transition may release an interrupted download.
// Version checks leave already published or retried results intact.
struct Transfer<'a>(&'a Core, &'a Value);
impl Drop for Transfer<'_> {
    fn drop(&mut self) {
        if let Ok(job) = lookup(self.0, self.1["id"].as_str().unwrap_or(""))
            && job["version"] == self.1["version"]
            && job["status"] == RETRIEVING
        {
            let _ = retrieval_failed(self.0, self.1, "下载中断，可继续取回原视频");
        }
    }
}

/// 一次查询/取回（resume 与后台轮询共用；不发送新的生成请求）。
pub(in crate::native) async fn poll_once(
    core: &Core,
    job: &Value,
    authorized: impl Fn() -> bool + Send,
) -> Result<Value, RpcError> {
    let status = job["status"].as_str().unwrap_or("");
    if is_terminal(status) || !can_poll(job) {
        return Ok(job.clone());
    }
    let Some(remote) = job["remote"].as_str().filter(|s| !s.is_empty()) else {
        return Ok(job.clone());
    };
    let cfg = store::load_config(core)?;
    let origin = job["target"]["origin"].as_str().unwrap_or("");
    let provider = provider_of(&cfg, job["target"]["provider_id"].as_str().unwrap_or(""))
        .ok_or_else(|| RpcError::invalid("原视频服务已移除"))?;
    let bound = || -> Result<bool, RpcError> {
        let latest = store::load_config(core)?;
        Ok(authorized()
            && provider_of(&latest, job["target"]["provider_id"].as_str().unwrap_or(""))
                .is_some_and(|current| binding_matches(job, &current)))
    };
    if !binding_matches(job, &provider) || !bound()? {
        return Err(RpcError::invalid("原视频服务地址或授权已更改，已停止查询"));
    }
    let key = provider["api_key"].as_str().unwrap_or("");
    let client = base_client()?;
    let url = format!("{origin}/mcp/magpie/image");
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": {"name": "generation_result", "arguments": {"id": remote}}});
    let parsed = if job["target"]["immediate"] == true || status == RETRIEVAL_FAILED {
        let url = format!("{origin}/v1/videos/{remote}/content");
        json!({"status":"ready","url":adapter::download_target(origin,remote,&url).map_err(RpcError::invalid)?})
    } else {
        let Some(payload) = mcp(&client, &url, key, &body).await else {
            return Err(RpcError::invalid("视频进度暂时无法确认，可稍后查询原作业"));
        };
        adapter::parse_result(&payload, remote, origin)
    };
    let status = parsed["status"].as_str().unwrap_or("");
    if status == "ready" {
        let retrieving = record(
            core,
            job,
            &[ACCEPTED, RETRIEVAL_FAILED, CANCEL_REQUESTED],
            RETRIEVING,
            "retrieving",
            json!({}),
        );
        let retrieving = match retrieving {
            Ok(v) => v,
            Err(_) => {
                return Ok(
                    by_id(&*conn(core)?, job["id"].as_str().unwrap_or(""))?.unwrap_or(job.clone())
                );
            }
        };
        let _transfer = Transfer(core, &retrieving);
        let target = parsed["url"].as_str().unwrap_or("");
        if !bound()? {
            return Err(RpcError::invalid("原视频授权已改变，未下载"));
        }
        let outcome = download(&client, target, key, origin).await;
        if !bound()? {
            return Err(RpcError::invalid("原视频授权已改变，未发布"));
        }
        return match outcome {
            Ok(bytes) => match store_video(core, &retrieving, &bytes).await {
                Ok(_) => {
                    let ready = by_id(&*conn(core)?, job["id"].as_str().unwrap_or_default())?
                        .ok_or_else(|| RpcError::invalid("视频作业已移除"))?;
                    let _ = notify_once(core, &ready, "ready");
                    Ok(ready)
                }
                Err(e) => retrieval_failed(core, &retrieving, &e.message),
            },
            Err(reason) => retrieval_failed(core, &retrieving, &reason),
        };
    }
    if status == "invalid" {
        return fail(
            core,
            job,
            parsed["reason"].as_str().unwrap_or("远端任务标识无效"),
        );
    }
    if status == "pending" {
        return bump_polls(core, job).or_else(|e| {
            let current = lookup(core, job["id"].as_str().unwrap_or_default())?;
            if current["version"] != job["version"] {
                Ok(current)
            } else {
                Err(e)
            }
        });
    }
    Err(RpcError::invalid("当前无法核对上游结果，请稍后查询原作业"))
}

/// 只从同一服务的已确认地址下载；无重定向、限大小，失败只表示可恢复同一产物传输。
async fn download(client: &Client, url: &str, key: &str, origin: &str) -> Result<Vec<u8>, String> {
    // url 已由 parse_result/download_target 校验为同源 /v1/videos/<id>/content；这里再核对一次。
    if !url.starts_with(&format!("{origin}/v1/videos/"))
        || !url.ends_with("/content")
        || url.contains('?')
        || url.contains('#')
    {
        return Err("视频地址不是同一服务".into());
    }
    let r = client
        .get(url)
        .header("authorization", format!("Bearer {key}"))
        .send()
        .await
        .map_err(|_| "视频下载中断".to_string())?;
    if r.status().as_u16() != 200 {
        return Err("视频取回未成功".into());
    }
    if r.content_length().is_some_and(|n| n > MAX_BYTES as u64) {
        return Err("视频过大".into());
    }
    let mut data = Vec::new();
    let mut body = r;
    while let Some(chunk) = body.chunk().await.map_err(|_| "视频下载中断".to_string())? {
        if data.len() + chunk.len() > MAX_BYTES {
            return Err("视频过大".into());
        }
        data.extend_from_slice(&chunk);
    }
    Ok(data)
}

// Never inherit a prior execution's private output just because the same
// member picked up a different task. Human recovery is intentionally separate.
fn execution_valid(
    db: &Connection,
    sid: &str,
    member: &str,
    execution: &Value,
) -> Result<bool, RpcError> {
    Ok(db.query_row("SELECT EXISTS(SELECT 1 FROM group_work WHERE sid=? AND runner=? AND execution=? AND state='active' AND execution IN (SELECT execution FROM work_grants WHERE live=1 AND same_instance=1))",
        params![sid,member,execution.as_str()],|r|r.get(0))?)
}
pub(in crate::native) fn shareable(db: &Connection, id: &str, sid: &str, member: &str) -> bool {
    db.query_row("SELECT EXISTS(SELECT 1 FROM videos v JOIN video_jobs j ON j.video=v.id AND j.sid=v.session_id AND j.member=v.author AND j.status='ready'
                  JOIN group_work w ON w.sid=j.sid AND w.runner=j.member AND w.execution=json_extract(j.target,'$.execution') AND (w.state IN ('submitted','done') OR (w.state='active' AND w.execution IN (SELECT execution FROM work_grants WHERE live=1 AND same_instance=1)))
                  WHERE v.id=? AND v.session_id=? AND v.author=?)",params![id,sid,member],|r|r.get(0)).unwrap_or(false)
}

/// 工具入口：`generate_video` / `video_status` / `video_cancel`（受权工具目录与外部桥共用）。
pub(in crate::native) async fn tool(
    core: &Core,
    session: &str,
    member: Option<&str>,
    _template: &Value,
    _call_id: &str,
    name: &str,
    input: &Value,
) -> RpcResult {
    let member = member
        .filter(|m| !m.is_empty())
        .ok_or_else(|| RpcError::invalid("需要群成员身份"))?;
    match name {
        "video_status" => {
            let id = input["job_id"].as_str().unwrap_or("");
            let db = conn(core)?;
            let job = by_id(&db, id)?.ok_or_else(|| RpcError::invalid("视频作业不存在"))?;
            if job["groupId"] != session
                || job["member"].as_str().unwrap_or("") != member
                || !execution_valid(&db, session, member, &job["target"]["execution"])?
            {
                return Ok(failure("只能查询本成员提交的视频作业"));
            }
            let v = &job;
            Ok(
                json!({"ok": true, "job_id": id, "status": v["status"], "content": tool_text(v),
                "video_id": v["video"]}),
            )
        }
        "video_cancel" => {
            let id = input["job_id"].as_str().unwrap_or("");
            let db = conn(core)?;
            let job = by_id(&db, id)?.ok_or_else(|| RpcError::invalid("视频作业不存在"))?;
            if job["groupId"] != session
                || job["member"].as_str().unwrap_or("") != member
                || !execution_valid(&db, session, member, &job["target"]["execution"])?
            {
                return Ok(failure("只能取消本成员提交的视频作业"));
            }
            drop(db);
            let (next, message) = request_cancel(core, &job, &job["target"]["cancel"])?;
            Ok(
                json!({"ok": true, "job_id": id, "status": next["status"], "message": message,
                "content": format!("{message}（作业 {}：{}）", id, status_text(&next))}),
            )
        }
        _ => Ok(failure("未知的视频工具")),
    }
}

pub(in crate::native) async fn generate(
    core: &Core,
    session: &str,
    member: &str,
    template: &Value,
    call_id: &str,
    input: &Value,
    authorized: impl Fn() -> bool + Send,
) -> RpcResult {
    let prompt = input["prompt"].as_str().unwrap_or("");
    if input.as_object().is_none_or(|o| {
        o.keys()
            .any(|k| !matches!(k.as_str(), "prompt" | "image_id"))
    }) || (!input["image_id"].is_null()
        && input["image_id"]
            .as_str()
            .is_none_or(|x| x.trim().is_empty()))
    {
        return Ok(failure("只接受提示和可选的首帧图片引用"));
    }
    if prompt.trim().is_empty() {
        return Ok(failure("请描述要生成的视频"));
    }
    let send = template["_requestId"].as_str().unwrap_or("");
    if send.is_empty() || call_id.is_empty() {
        return Ok(failure("视频生成需要可信原发送与调用 ID"));
    }
    if !core
        .db
        .lock()
        .map_err(|_| RpcError::internal("数据库锁异常"))?
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sessions WHERE id=? AND kind='group')",
            [session],
            |r| r.get::<_, bool>(0),
        )?
    {
        return Ok(failure("视频生成只在本群会话内使用"));
    }
    let image = input["image_id"].as_str().filter(|s| !s.is_empty());
    let mut first_frame: Option<String> = None;
    if let Some(id) = image {
        if !resources::owns(core, session, Some(member), id) {
            return Ok(failure("首帧必须是本成员在本群已获授权的图片"));
        }
        let Some((mime, data)) = resources::path_for(core, session, Some(member), id)
            .and_then(|p| fs::read(p).ok())
            .filter(|b| !b.is_empty())
            .and_then(|bytes| {
                resources::probe(&bytes)
                    .ok()
                    .and_then(|info| info["mediaType"].as_str().map(|m| (m.to_owned(), bytes)))
            })
        else {
            return Ok(failure("首帧图片不可读取，已拒绝且未提交"));
        };
        // 首帧按实际 mediaType 以 data URL 提交，不提交用户文件路径或外部地址。
        first_frame = Some(format!("data:{mime};base64,{}", STANDARD.encode(&data)));
    }
    if !authorized() {
        return Ok(failure("视频工作授权已结束"));
    }
    let cfg = store::load_config(core)?;
    let chosen = if template["video_generation_model"].is_null() {
        &cfg["video_generation_default"]
    } else {
        &template["video_generation_model"]
    };
    let provider_id = chosen["provider_id"].as_str().unwrap_or("");
    let Some(provider) = provider_of(&cfg, provider_id) else {
        return Ok(failure(
            "尚未配置可用的视频生成服务，请先在设置中选择视频生成模型",
        ));
    };
    let base = provider["base_url"].as_str().unwrap_or("");
    let key = provider["api_key"].as_str().unwrap_or("");
    if key.is_empty() || adapter::target(&cfg, chosen).is_err() {
        return Ok(failure("所选视频服务或模型不可用，请检查设置"));
    }
    let origin = adapter::base_url(base)
        .map_err(RpcError::invalid)?
        .origin()
        .ascii_serialization();
    let previous = by_send(&*conn(core)?, session, send)?;
    if let Some(job) = previous {
        let mut requested = chosen.clone();
        if chosen["source"] == "default" {
            requested["model"] = Value::Null
        }
        requested["binding"] = json!(binding(&provider));
        if job["member"] != member || job["fingerprint"] != fingerprint(&requested, prompt, image) {
            return Ok(failure("此请求已有另一项视频生成记录，未再次提交"));
        }
        if job["target"]["execution"] != template["_videoExecution"] {
            return Ok(failure("原任务授权已结束，请由用户查看原视频记录"));
        }
        return Ok(receipt(&job));
    }
    let client = base_client()?;
    let mcp_url = format!("{origin}/mcp/magpie/image");
    // tools/list 只读能力探测，不提交生成。
    let Some(listing) = mcp(
        &client,
        &mcp_url,
        key,
        &json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": {}}),
    )
    .await
    else {
        return Ok(failure("视频生成服务失联，未提交生成"));
    };
    let tools = listing.get("result").cloned().unwrap_or(Value::Null);
    let resolved = match adapter::resolve(&cfg, template, &tools, base) {
        Ok(v) => v,
        Err(e) => return Ok(failure(e)),
    };
    let caps = adapter::capabilities(&tools, base);
    if caps["query"]["ok"] != true || caps["download"]["ok"] != true {
        return Ok(failure("服务未提供可核对的视频查询和下载能力"));
    }
    let model = resolved["model"].as_str();
    let actions = match adapter::prepare_submit(&caps, prompt, model, first_frame.as_deref()) {
        Ok(v) => v,
        Err(e) => return Ok(failure(e)), // 首帧不支持等本地拒绝：零提交
    };
    let frozen = json!({
        "provider_id": resolved["provider_id"], "model": resolved["model"],
        "source":chosen["source"],"default_route": resolved["default_route"], "origin": origin, "cancel": caps["cancel"],
        "binding":binding(&provider),"run":template["_videoRun"],"execution":template["_videoExecution"]
    });
    let live = store::load_config(core)?;
    if !authorized()
        || provider_of(&live, provider_id).is_none_or(|p| binding(&p) != frozen["binding"])
        || (template["video_generation_model"].is_null()
            && live["video_generation_default"] != *chosen)
        || adapter::target(&live, chosen).is_err()
    {
        return Ok(failure("视频工作或服务授权已更改，未提交生成"));
    }
    let job = match reserve(core, session, member, send, call_id, &frozen, prompt, image)? {
        Reservation::Conflict(reason) => {
            return Ok(json!({"ok": false, "conflict": true, "error": reason}));
        }
        Reservation::Reuse(job) if job["target"]["execution"] != template["_videoExecution"] => {
            return Ok(failure("原工作授权已结束"));
        }
        Reservation::Reuse(job) => job,
        Reservation::Fresh(job) => {
            submit_once(core, &job, &client, &mcp_url, key, &actions).await?
        }
    };
    Ok(receipt(&job))
}

fn receipt(job: &Value) -> Value {
    let terminal = is_terminal(job["status"].as_str().unwrap_or(""));
    json!({
        "ok": job["status"]==ACCEPTED || job["status"] == READY, "job_id": job["id"], "status": job["status"],
        "video_id": job["video"], "terminal": terminal,
        "content": tool_text(job)
    })
}

async fn submit_once(
    core: &Core,
    job: &Value,
    client: &Client,
    mcp_url: &str,
    key: &str,
    actions: &Value,
) -> RpcResult {
    let origin = job["target"]["origin"].as_str().unwrap_or("");
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": {"name": "generate_video", "arguments": actions}});
    let Some(payload) = mcp(client, mcp_url, key, &body).await else {
        // 失联或非成功响应：提交结果未知，绝不重发。
        return Ok(mark_unknown(core, job, "")?);
    };
    let parsed = adapter::parse_submit(&payload, origin);
    match parsed["status"].as_str().unwrap_or("") {
        "pending" => accept(core, job, parsed["id"].as_str().unwrap_or("")),
        "ready" => record(
            core,
            job,
            &[SUBMITTING],
            ACCEPTED,
            "available",
            json!({"remote":parsed["id"],"immediate":true}),
        ),
        "failed" => Ok(fail(
            core,
            job,
            parsed["reason"].as_str().unwrap_or("远端拒绝提交"),
        )?),
        _ => Ok(mark_unknown(
            core,
            job,
            parsed["reason"].as_str().unwrap_or(""),
        )?),
    }
}

fn binding(p: &Value) -> String {
    hash(&json!([
        p["provider_id"],
        p["base_url"],
        p["credential_revision"],
        p["api_key"]
    ]))
}
fn binding_matches(job: &Value, p: &Value) -> bool {
    p["api_key"].as_str().is_some_and(|s| !s.is_empty()) && job["target"]["binding"] == binding(p)
}
pub(in crate::native) fn lookup(core: &Core, id: &str) -> RpcResult {
    by_id(&*conn(core)?, id)?.ok_or_else(|| RpcError::invalid("视频作业不存在"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native::fixture;

    #[cfg(windows)]
    mod protocol;
    fn setup() -> (Core, PathBuf) {
        let root = std::env::temp_dir().join(format!("alias-video-jobs-{}", new_id()));
        fs::create_dir_all(&root).unwrap();
        let core = fixture::core(&root);
        core.db
            .lock()
            .unwrap()
            .execute(
                "INSERT INTO sessions(id,title,created_at,updated_at,kind,owner_member_id) VALUES('g1','群',1,1,'group','m1')",
                [],
            )
            .unwrap();
        (core, root)
    }
    fn target() -> Value {
        json!({"provider_id": "P", "model": "p/video-1", "default_route": false, "origin": "https://gw.example",
            "cancel": {"ok": false, "reason": "该服务未声明视频取消能力"}})
    }
    fn fresh(core: &Core, send: &str, prompt: &str) -> Value {
        match reserve(core, "g1", "m1", send, "call-1", &target(), prompt, None).unwrap() {
            Reservation::Fresh(job) => job,
            _ => panic!("expected fresh reservation"),
        }
    }

    #[tokio::test]
    async fn scoped_summary_follows_public_attachment_without_job_revision() {
        let (core, root) = setup();
        assert!(groups_with_jobs(&core).unwrap().is_empty());
        let job = fresh(&core, "send-1", "同一提示");
        assert!(groups_with_jobs(&core).unwrap().contains("g1"));
        fresh(&core, "send-2", "同一提示");
        let query = json!({"groupId":"g1","clientSendIds":["send-1"]});
        let list = async |p: &Value| manage(&core, "videoGeneration.list", p).await;
        for empty in [
            json!({"groupId":"g1","clientSendIds":[]}),
            json!({"groupId":"other","clientSendIds":["send-1"]}),
            json!({"groupId":"g1","memberId":"other","clientSendIds":["send-1"]}),
        ] {
            assert_eq!(list(&empty).await.unwrap()["jobs"], json!([]));
        }
        assert!(list(&json!({"clientSendIds":[]})).await.is_err());
        conn(&core)
            .unwrap()
            .execute_batch(
                "
            UPDATE video_jobs SET status='ready',video='vid_test' WHERE send='send-1';
            INSERT INTO videos(id,scope,session_id,author,sha,media,timeline,created_at)
                VALUES('vid_test','private','g1','m1','demo',x'01','{}',0);",
            )
            .unwrap();
        assert_eq!(
            list(&json!({"groupId":"g1","clientSendIds":[]}))
                .await
                .unwrap()["hasJobs"],
            true
        );
        assert_eq!(
            list(&json!({"groupId":"g1","memberId":"other","clientSendIds":[]}))
                .await
                .unwrap()["hasJobs"],
            false
        );
        let first = list(&query).await.unwrap();
        assert_eq!(first["jobs"].as_array().unwrap().len(), 1);
        let item = &first["jobs"][0];
        assert_eq!(item["id"], job["id"]);
        assert!(item.get("events").is_none() && item.get("prompt").is_none());
        assert_eq!(item.get("publishedSeq"), Some(&Value::Null));
        conn(&core).unwrap().execute_batch(r#"
            INSERT INTO messages(id,session_id,seq,role,content,created_at,author,visibility,attachments)
                VALUES('reply','g1',11,'assistant','',1,'m1','public','[{"id":"vid_other"}]');
            UPDATE videos SET message_id='reply' WHERE id='vid_test';"#).unwrap();
        assert!(list(&query).await.unwrap()["jobs"][0]["publishedSeq"].is_null());
        conn(&core)
            .unwrap()
            .execute(
                r#"UPDATE messages SET attachments='[{"id":"vid_test"}]' WHERE id='reply'"#,
                [],
            )
            .unwrap();
        let shared = list(&query).await.unwrap();
        assert_eq!(shared["jobs"][0]["publishedSeq"], 11);
        assert_eq!(shared["jobs"][0]["version"], item["version"]);
        assert!(list(&json!({"groupId":"g1"})).await.unwrap()["jobs"][0]["events"].is_array());
        drop(core);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn reserve_is_idempotent_per_send_and_not_global_by_prompt() {
        let (core, root) = setup();
        let first = fresh(&core, "send-1", "一只猫在弹琴");
        match reserve(
            &core,
            "g1",
            "m1",
            "send-1",
            "call-2",
            &target(),
            "一只猫在弹琴",
            None,
        )
        .unwrap()
        {
            Reservation::Reuse(job) => assert_eq!(job["id"], first["id"]),
            _ => panic!("重复调用应复用原记录"),
        }
        match reserve(
            &core,
            "g1",
            "m1",
            "send-1",
            "call-3",
            &target(),
            "另一只狗",
            None,
        )
        .unwrap()
        {
            Reservation::Conflict(reason) => assert!(reason.contains("不一致")),
            _ => panic!("输入冲突应被拒绝"),
        }
        match reserve(
            &core,
            "g1",
            "m2",
            "send-1",
            "call-4",
            &target(),
            "一只猫在弹琴",
            None,
        )
        .unwrap()
        {
            Reservation::Conflict(reason) => assert!(reason.contains("其他成员")),
            _ => panic!("跨成员应被拒绝"),
        }
        let second = fresh(&core, "send-2", "一只猫在弹琴");
        assert_ne!(second["id"], first["id"]); // 另一次明确发送即使文字相同也独立
        let count: i64 = core
            .db
            .lock()
            .unwrap()
            .query_row("SELECT count(*) FROM video_jobs", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 2);
        drop(core);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn unknown_submission_is_not_resubmitted_or_upgraded() {
        let (core, root) = setup();
        let job = fresh(&core, "send-1", "雨夜霓虹");
        let unknown = mark_unknown(&core, &job, "").unwrap();
        assert_eq!(unknown["status"], UNKNOWN);
        assert!(status_text(&unknown).contains("结果未知，可能已计费"));
        assert!(!is_terminal(UNKNOWN));
        assert!(accept(&core, &unknown, "video_x").is_err()); // 未知之后不能写成受理成功
        match reserve(
            &core,
            "g1",
            "m1",
            "send-1",
            "call-9",
            &target(),
            "雨夜霓虹",
            None,
        )
        .unwrap()
        {
            Reservation::Reuse(j) => assert_eq!(j["id"], job["id"]),
            _ => panic!("未知结果必须复用原记录"),
        }
        drop(core);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn cancel_request_is_not_cancelled_and_terminal_survives_late_success() {
        let (core, root) = setup();
        let job = fresh(&core, "send-1", "海面日出");
        let accepted = accept(&core, &job, "video_abc").unwrap();
        assert_eq!(accepted["remote"], "video_abc");
        let supported = json!({"ok": true});
        let (requested, message) = request_cancel(&core, &accepted, &supported).unwrap();
        assert_eq!(requested["status"], CANCEL_REQUESTED);
        assert!(message.contains("等待远端确认"));
        let cancelled = confirm_cancel(&core, &requested).unwrap();
        assert!(is_terminal(CANCELLED));
        assert!(!notify_once(&core, &cancelled, "cancelled").unwrap()); // 取消确认只通知一次
        assert!(accept(&core, &cancelled, "video_late").is_err()); // 迟到成功不覆盖终态
        assert!(fail(&core, &cancelled, "超时").is_err());
        assert!(confirm_cancel(&core, &cancelled).is_err());
        // 当前 Magpie 未声明取消能力：请求不改状态，并说明远端可能继续计费。
        let other = fresh(&core, "send-2", "山间小路");
        let accepted2 = accept(&core, &other, "video_def").unwrap();
        let unsupported = json!({"ok": false, "reason": "该服务未声明视频取消能力"});
        let (kept, note) = request_cancel(&core, &accepted2, &unsupported).unwrap();
        assert_eq!(kept["status"], ACCEPTED);
        assert!(note.contains("可能继续"));
        drop(core);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn notification_and_terminal_states_are_recorded_once() {
        let (core, root) = setup();
        let job = fresh(&core, "send-1", "海边灯塔");
        let accepted = accept(&core, &job, "video_abc").unwrap();
        let failed = fail(&core, &accepted, "远端失败").unwrap(); // fail 自身通知一次
        assert!(!notify_once(&core, &failed, "failed").unwrap()); // 重复通知被去重
        assert!(!notify_once(&core, &failed, "failed").unwrap());
        let revs: i64 = core
            .db
            .lock()
            .unwrap()
            .query_row(
                "SELECT count(*) FROM video_job_events WHERE job=?",
                [job["id"].as_str().unwrap()],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(revs, 3); // reserved / accepted / failed
        drop(core);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn polling_is_bounded_and_preserves_query_entry() {
        let (core, root) = setup();
        let job = fresh(&core, "send-1", "晨雾");
        let accepted = accept(&core, &job, "video_a").unwrap();
        assert!(can_poll(&accepted));
        assert!(!watch_expired(&accepted, now_ms()));
        let mut old = accepted.clone();
        old["createdAt"] = json!(now_ms() - 48 * 60 * 60 * 1000);
        assert!(watch_expired(&old, now_ms()));
        assert!(can_poll(&old));
        let mut last = accepted.clone();
        for _ in 0..61 {
            last = bump_polls(&core, &last).unwrap();
        }
        assert_eq!(
            lookup(&core, last["id"].as_str().unwrap()).unwrap()["polls"],
            61
        );
        assert!(can_poll(&last)); // 正常返回 pending 的作业不因查询次数耗尽而停止。
        assert_eq!(last["status"], ACCEPTED); // 不冒称失败、取消或成功
        assert!(status_text(&last).contains("生成中"));
        assert!(can_poll(&json!({"status": RETRIEVAL_FAILED, "polls": 0}))); // 取回失败只恢复同一产物传输
        assert!(next_poll_delay(&accepted) >= POLL_INTERVAL_MS);
        recover(&core).unwrap();
        let stopped = lookup(&core, last["id"].as_str().unwrap()).unwrap();
        assert!(can_poll(&stopped));
        assert!(status_text(&stopped).contains("查询已停止"));
        assert!(!tool_text(&stopped).contains("会私下通知"));
        drop(core);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn recovering_and_abandoning_never_reuses_another_calls_download() {
        let (core, root) = setup();
        let first = fresh(&core, "send", "sea");
        let id = first["id"].as_str().unwrap();
        abandoned(&core, "g1", "send", "different", "").unwrap();
        assert_eq!(lookup(&core, id).unwrap()["status"], SUBMITTING);
        let accepted = accept(&core, &first, "video_valid").unwrap();
        let transfer = record(
            &core,
            &accepted,
            &[ACCEPTED],
            RETRIEVING,
            "fetch",
            json!({}),
        )
        .unwrap();
        let guard = Transfer(&core, &transfer);
        let next = fresh(&core, "second", "sea");
        recover(&core).unwrap();
        assert_eq!(
            lookup(&core, next["id"].as_str().unwrap()).unwrap()["status"],
            UNKNOWN
        );
        let prior = lookup(&core, id).unwrap();
        assert_eq!(prior["status"], RETRIEVAL_FAILED);
        let later = record(
            &core,
            &prior,
            &[RETRIEVAL_FAILED],
            RETRIEVING,
            "new",
            json!({}),
        )
        .unwrap();
        drop(guard);
        assert_eq!(lookup(&core, id).unwrap()["status"], RETRIEVING);
        drop(Transfer(&core, &later));
        assert_eq!(lookup(&core, id).unwrap()["status"], RETRIEVAL_FAILED);
        drop(core);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn adapter_drives_capability_refusals_and_parse_without_network() {
        // 与 video_generation::* 的对接：首帧不支持拒绝、默认路由、同源下载地址与结果解析。
        let base = "https://gw.example";
        let tools = json!({"tools": [
            {"name": "generate_video", "inputSchema": {"type": "object",
                "properties": {"prompt": {"type": "string"}}, "required": ["prompt"]}},
            {"name": "generation_result", "inputSchema": {"type": "object",
                "properties": {"id": {"type": "string"}}, "required": ["id"]}}
        ]});
        let caps = adapter::capabilities(&tools, base);
        assert!(
            adapter::prepare_submit(&caps, "p", None, Some("data:image/png;base64,AAAA")).is_err()
        ); // 无首帧能力→拒绝
        assert!(caps["submit"].is_object() && caps["first_frame"].is_object()); // 能力来自 tools/list 声明
        assert!(
            adapter::prepare_submit(
                &caps,
                "p",
                Some("p/video-1"),
                Some("data:image/png;base64,AAAA")
            )
            .is_err()
        );
        // 提交结果：pending 只给任务号；两键矛盾/异源均不得自动重发。
        let pending = json!({"result": {"_meta": {"usemagpie.ai/pending": "video_abc"}}});
        assert_eq!(adapter::parse_submit(&pending, base)["status"], "pending");
        let ready = json!({"result": {"_meta": {"usemagpie.ai/files": [
            {"url": "https://gw.example/v1/videos/video_abc/content"}]}}});
        let parsed = adapter::parse_submit(&ready, base);
        assert_eq!(parsed["status"], "ready");
        assert_eq!(
            parsed["url"],
            "https://gw.example/v1/videos/video_abc/content"
        );
        let foreign = json!({"result": {"_meta": {"usemagpie.ai/files": [
            {"url": "https://cdn.example/v1/videos/video_abc/content"}]}}});
        assert_eq!(adapter::parse_submit(&foreign, base)["status"], "ambiguous");
        assert_eq!(
            adapter::parse_submit(&foreign, base)["resubmittable"],
            false
        );
        let error = json!({"result": {"isError": true}});
        assert_eq!(adapter::parse_submit(&error, base)["status"], "unknown");
        // 查询失败保留已有任务 ID，不丢、不重发。
        let broken = json!({});
        let keep = adapter::parse_result(&broken, "video_abc", base);
        assert_eq!(keep["id"], "video_abc");
        assert_eq!(keep["status"], "error");
    }
}
