//! Durable conversation originals. No requests, responses or tool data go to logs.
use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};

// Keep fragments of configuration-bearing responses out of plaintext
// storage even before the stream identifies a completed registration call.
#[cfg(windows)]
fn protect(data: &[u8], seal: bool) -> Result<Vec<u8>, RpcError> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{Foundation::LocalFree, Security::Cryptography::*};
    let input = CRYPT_INTEGER_BLOB {
        cbData: data
            .len()
            .try_into()
            .map_err(|_| failed("受保护内容过大"))?,
        pbData: data.as_ptr().cast_mut(),
    };
    let mut result = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: null_mut(),
    };
    // Both DPAPI calls read input synchronously and allocate result with LocalAlloc.
    // No prompt, machine-wide keys or alternate user context are permitted.
    unsafe {
        let ok = if seal {
            CryptProtectData(
                &input,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut result,
            )
        } else {
            CryptUnprotectData(
                &input,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut result,
            )
        };
        if ok == 0 || result.pbData.is_null() {
            return Err(failed("受保护原件校验失败"));
        }
        let bytes = std::slice::from_raw_parts(result.pbData, result.cbData as usize).to_vec();
        LocalFree(result.pbData.cast());
        Ok(bytes)
    }
}

#[cfg(not(windows))]
fn protect(_: &[u8], _: bool) -> Result<Vec<u8>, RpcError> {
    Err(failed("当前主机无法保存受保护的配置原件"))
}

#[derive(Clone)]
pub(super) struct Origin {
    sid: String,
    member: String,
    run: String,
    attempt: String,
    request: Option<String>,
    step: Option<String>,
}

impl Origin {
    pub(super) fn turn(turn: &Turn, attempt: &str) -> Self {
        Self {
            sid: turn.sid.clone(),
            member: turn.member().unwrap_or_default().into(),
            run: turn.run_id.clone(),
            attempt: attempt.into(),
            request: turn.task().map(str::to_owned),
            step: turn.lease["stepId"].as_str().map(str::to_owned),
        }
    }

    pub(super) fn for_action(turn: &Turn) -> Self {
        // Each live turn has its own shared binding. Clones dispatched to
        // tools carry the explicit attempt, including after the next request.
        let bound = turn
            .response_id
            .clone()
            .or_else(|| turn.active_attempt.lock().unwrap().clone())
            .unwrap_or_else(|| format!("run:{}", turn.run_id));
        Self::turn(turn, &bound)
    }

    pub(super) fn brief(sid: &str, reader: &str, attempt: &str) -> Self {
        Self {
            sid: sid.into(),
            member: format!("@reader:{reader}"),
            run: attempt.into(),
            attempt: attempt.into(),
            request: None,
            step: None,
        }
    }

    pub(super) fn unbound(&self) -> Self {
        let mut value = self.clone();
        value.attempt = format!("unbound:{}", new_id());
        value.run.clear();
        value.request = None;
        value.step = None;
        value
    }
    pub(super) fn restrict(&self, core: &Core) -> Result<(), RpcError> {
        db(core)?.execute(
            "INSERT OR IGNORE INTO history_restricted(sid,owner,attempt) VALUES(?,?,?)",
            params![self.sid, self.member, self.attempt],
        )?;
        Ok(())
    }
    pub(super) fn writer(&self, core: &Core) -> crate::gateway::BodyWriter {
        let conn = core.db.clone();
        let origin = self.clone();
        Box::new(move |kind, bytes| origin.put_outside_lock(&conn, kind, None, bytes).is_ok())
    }

    fn prepare_blob(bytes: &[u8], seal: bool) -> Result<(String, &'static str, Vec<u8>), RpcError> {
        let hash = format!("{:x}", Sha256::digest(bytes));
        let compressed = if bytes.len() > 512 {
            Some(lz4_flex::compress(bytes))
        } else {
            None
        };
        let (codec, raw_body): (&'static str, &[u8]) = match compressed.as_deref() {
            Some(v) if v.len() < bytes.len() => ("lz4", v),
            _ => ("plain", bytes),
        };
        if seal {
            let sealed = protect(raw_body, true)?;
            Ok((
                hash,
                if codec == "lz4" {
                    "sealed-lz4"
                } else {
                    "sealed-plain"
                },
                sealed,
            ))
        } else {
            Ok((hash, codec, raw_body.to_vec()))
        }
    }

    pub(super) fn put_outside_lock(
        &self,
        conn: &std::sync::Mutex<Connection>,
        kind: &str,
        call: Option<&str>,
        bytes: &[u8],
    ) -> Result<(), RpcError> {
        let restricted = if kind == "external.unbound" {
            true
        } else if matches!(
            kind,
            "response" | "tool.requested" | "external.event" | "external.in"
        ) {
            let db = conn
                .lock()
                .map_err(|_| RpcError::internal("数据库锁异常"))?;
            db.query_row(
                "SELECT EXISTS(SELECT 1 FROM history_restricted WHERE sid=? AND owner=? AND attempt=?)",
                params![self.sid, self.member, self.attempt],
                |r| r.get::<_, bool>(0),
            )?
        } else {
            false
        };
        // Compute SHA-256, LZ4, and Win32 DPAPI sealing outside the global DB mutex
        // while still committing synchronously before SSE parsing continues.
        let (hash, codec, body) = Self::prepare_blob(bytes, restricted)?;
        let db = conn
            .lock()
            .map_err(|_| RpcError::internal("数据库锁异常"))?;
        self.put_prepared(&db, kind, call, bytes, &hash, codec, &body)
    }

    pub(super) fn put(
        &self,
        db: &Connection,
        kind: &str,
        call: Option<&str>,
        bytes: &[u8],
    ) -> Result<(), RpcError> {
        let restricted = kind == "external.unbound"
            || matches!(
                kind,
                "response" | "tool.requested" | "external.event" | "external.in"
            ) && db.query_row(
                "SELECT EXISTS(SELECT 1 FROM history_restricted WHERE sid=? AND owner=? AND attempt=?)",
                params![self.sid, self.member, self.attempt],
                |r| r.get::<_, bool>(0),
            )?;
        let (hash, codec, body) = Self::prepare_blob(bytes, restricted)?;
        self.put_prepared(db, kind, call, bytes, &hash, codec, &body)
    }

    fn put_prepared(
        &self,
        db: &Connection,
        kind: &str,
        call: Option<&str>,
        bytes: &[u8],
        hash: &str,
        codec: &str,
        body: &[u8],
    ) -> Result<(), RpcError> {
        let tx = if db.is_autocommit() {
            Some(db.unchecked_transaction()?)
        } else {
            None
        };
        let inserted = db.execute(
            "INSERT INTO history_bytes(session_id,owner,digest,data,codec) VALUES(?,?,?,?,?)
            ON CONFLICT(session_id,owner,digest) DO NOTHING",
            params![self.sid, self.member, hash, body, codec],
        )?;
        if inserted == 0 {
            let (codec, raw): (String, Vec<u8>) = db.query_row(
                "SELECT codec,data FROM history_bytes WHERE session_id=? AND owner=? AND digest=?",
                params![self.sid, self.member, hash],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            if decode(raw, &codec, bytes.len() as i64, hash)? != bytes {
                return Err(failed("复用的原件已损坏，已停止发送"));
            }
        }
        let n: i64 = db.query_row(
            "INSERT INTO history_heads(sid,owner,attempt,last) VALUES(?,?,?,1)
          ON CONFLICT(sid,owner,attempt) DO UPDATE SET last=last+1 RETURNING last",
            params![self.sid, self.member, self.attempt],
            |r| r.get(0),
        )?;
        let written=db.execute("INSERT INTO history_events(session_id,owner,run_id,attempt_id,kind,created,payload,call_id,request_id,step,bytes,ordinal,original_digest)
            SELECT session_id,owner,?,?,?,?,id,?,?,?,?,?,digest FROM history_bytes
            WHERE session_id=? AND owner=? AND digest=?",
            params![self.run,self.attempt,kind,now_ms(),call,self.request,self.step,bytes.len(),n,self.sid,self.member,hash])?;
        if written != 1 {
            return Err(failed("对话原件写入失败，校验不符"));
        }
        if let Some(tx) = tx {
            tx.commit()?;
        }
        Ok(())
    }
}

// The command runner reports the byte count and an internal spill path.
// Use the same scope encoding as spill::session_dir_name. Never follow a
// tool-provided path into a different session, a junction or a workspace.
pub(super) fn spill_dir(scope: &str) -> String {
    scope
        .bytes()
        .map(|b| {
            if b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_') {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}
pub(super) fn command(turn: &Turn, call: &str, value: &Value) -> Result<(), RpcError> {
    use std::io::Read;
    if value["status"] == "running" {
        return Ok(());
    }
    let Some(channels) = value["spill"].as_object() else {
        return Ok(());
    };
    let scope = turn
        .member()
        .map_or_else(|| turn.sid.clone(), |m| format!("{}::{m}", turn.sid));
    let directory = spill_dir(&scope);
    let origin = Origin::for_action(turn);
    for channel in ["stdout", "stderr", "content", "skill"] {
        let Some(entry) = channels.get(channel) else {
            continue;
        };
        let path = PathBuf::from(required(entry, "ref")?);
        let count = entry["total_bytes"]
            .as_u64()
            .ok_or_else(|| failed("工具输出原件缺少长度"))?;
        let root = std::env::var_os("ALIASAGENT_DATA_ROOT")
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join(".aliasagent"))
            })
            .unwrap_or_else(|| turn.core.root.clone());
        let expected = root.join("spill").join(&directory);
        let canonical = path.canonicalize()?;
        if canonical.parent()
            != Some(
                root.canonicalize()?
                    .join("spill")
                    .join(&directory)
                    .as_path(),
            )
            || path.parent() != Some(expected.as_path())
        {
            return Err(failed("工具输出与当前会话不匹配"));
        }
        let mut file = std::fs::File::open(canonical)?;
        let mut left = count;
        if file.metadata()?.len() != count {
            return Err(failed("工具输出长度已改变"));
        }
        let mut buf = vec![0; 256 * 1024];
        loop {
            let n = left.min(buf.len() as u64) as usize;
            file.read_exact(&mut buf[..n])?;
            origin.put_outside_lock(&turn.core.db, channel, Some(call), &buf[..n])?;
            left -= n as u64;
            if left == 0 {
                break;
            }
        }
    }
    Ok(())
}

pub(super) fn material(
    conn: &Connection,
    sid: &str,
    owner: &str,
    reference: &str,
    block: &Value,
) -> Result<(), RpcError> {
    let raw = serde_json::to_vec(block)?;
    let hash = format!("{:x}", Sha256::digest(&raw));
    conn.execute("INSERT OR IGNORE INTO history_materials(sid,owner,reference,digest,body) VALUES(?,?,?,?,?)",
        params![sid,owner,reference,hash,raw])?;
    if original(conn, sid, owner, reference)?.as_ref() != Some(block) {
        return Err(failed("媒体版本冲突，已停止发送"));
    }
    Ok(())
}
pub(super) fn original(
    conn: &Connection,
    sid: &str,
    owner: &str,
    reference: &str,
) -> Result<Option<Value>, RpcError> {
    let item = conn
        .query_row(
            "SELECT body,digest FROM history_materials WHERE sid=? AND owner=? AND reference=?",
            params![sid, owner, reference],
            |r| Ok((r.get::<_, Vec<u8>>(0)?, r.get::<_, String>(1)?)),
        )
        .optional()?;
    let Some((raw, hash)) = item else {
        return Ok(None);
    };
    if format!("{:x}", Sha256::digest(&raw)) != hash {
        return Err(failed("媒体原件已损坏，已停止发送"));
    }
    Ok(Some(serde_json::from_slice(&raw)?))
}

pub(super) fn event(turn: &Turn, kind: &str, value: &Value) -> Result<(), RpcError> {
    let origin = Origin::for_action(turn);
    origin.put(
        &*db(&turn.core)?,
        kind,
        value["id"].as_str(),
        &serde_json::to_vec(value)?,
    )
}

pub(super) fn save_snapshot(turn: &Turn, value: &Value) -> Result<(), RpcError> {
    let origin = Origin::turn(turn, required(value, "attemptId")?);
    origin.put(
        &*db(&turn.core)?,
        "snapshot",
        None,
        &serde_json::to_vec(value)?,
    )
}

pub(super) fn decode(raw: Vec<u8>, codec: &str, len: i64, hash: &str) -> Result<Vec<u8>, RpcError> {
    let bad = || failed("历史原件校验失败，已保留现场");
    let raw = if codec.starts_with("sealed-") {
        protect(&raw, false)?
    } else {
        raw
    };
    let bytes = match codec.strip_prefix("sealed-").unwrap_or(codec) {
        "plain" => raw,
        "lz4" if len >= 0 && (len as u64) <= 255 * (raw.len() as u64 + 1) => {
            lz4_flex::decompress(&raw, len as usize).map_err(|_| bad())?
        }
        _ => return Err(bad()),
    };

    if bytes.len() as i64 != len || format!("{:x}", Sha256::digest(&bytes)) != hash {
        return Err(failed("历史原件校验失败，已保留现场"));
    }
    Ok(bytes)
}

fn check_chain(
    db: &Connection,
    sid: &str,
    mid: &str,
    attempt: Option<&str>,
    run: Option<&str>,
    request: Option<&str>,
) -> Result<(), RpcError> {
    let missing:Option<String>=db.query_row("WITH selection AS (
      SELECT attempt_id FROM history_events WHERE session_id=?1 AND owner=?2 AND
        (?4 IS NULL OR run_id=?4) AND (?5 IS NULL OR request_id=?5)
      UNION SELECT attempt FROM history_scopes WHERE sid=?1 AND owner=?2
        AND (?4 IS NULL OR run_id=?4) AND (?5 IS NULL OR request_id=?5)
      UNION SELECT attempt_id FROM gateway_attempts WHERE session_id=?1 AND coalesce(member_id,'')=?2
        AND (?4 IS NULL OR run_id=?4) AND (?5 IS NULL OR client_send_id=?5))
       SELECT attempt FROM history_heads a WHERE sid=?1 AND owner=?2 AND (?3 IS NULL OR attempt=?3)
       AND ((?4 IS NULL AND ?5 IS NULL) OR a.attempt IN selection)
       AND last<>(SELECT count(*) FROM history_events h JOIN history_bytes b ON h.payload=b.id AND h.owner=b.owner
       AND h.session_id=b.session_id WHERE h.session_id=a.sid AND h.owner=a.owner AND h.attempt_id=a.attempt
       AND h.original_digest=b.digest AND h.ordinal BETWEEN 1 AND a.last)
       UNION ALL SELECT e.attempt_id FROM history_events e WHERE e.session_id=?1 AND e.owner=?2 AND (?3 IS NULL OR e.attempt_id=?3)
       AND ((?4 IS NULL AND ?5 IS NULL) OR e.attempt_id IN selection)
       AND NOT EXISTS(SELECT 1 FROM history_heads a WHERE a.sid=e.session_id AND a.owner=e.owner AND a.attempt=e.attempt_id)
       UNION ALL SELECT g.attempt_id FROM gateway_attempts g WHERE g.session_id=?1 AND COALESCE(g.member_id,'')=?2
       AND ((?4 IS NULL AND ?5 IS NULL) OR g.attempt_id IN selection)
       AND (?3 IS NULL OR g.attempt_id=?3) AND json_extract(g.record,'$.historyVersion') IS NOT NULL
       AND json_extract(g.record,'$.uploaded')=1 AND NOT EXISTS(SELECT 1 FROM history_events e
         WHERE e.session_id=?1 AND e.owner=?2 AND e.attempt_id=g.attempt_id AND e.kind='request'
         AND e.original_digest=lower(json_extract(g.record,'$.bodySha256')) AND e.bytes=json_extract(g.record,'$.bodyBytes')) LIMIT 1",params![sid,mid,attempt,run,request],|r|r.get(0)).optional()?;
    if let Some(id) = missing {
        return Err(failed(format!("请求 {id} 的历史事件不连续，已保留现场")));
    }
    Ok(())
}

pub(in crate::native) fn snapshot_at(
    conn: &Connection,
    sid: &str,
    member: &str,
    attempt: Option<&str>,
    stamp: Option<&str>,
) -> Result<Option<Value>, RpcError> {
    let latest;
    let attempt = if attempt.is_none() && stamp.is_none() {
        latest = super::usage::last_usage(conn, sid, member)?;
        latest["attemptId"].as_str()
    } else {
        attempt
    };
    let mut stmt=conn.prepare("SELECT b.data,b.digest,h.bytes,a.record,b.codec,h.attempt_id FROM history_events h
       JOIN history_bytes b ON b.id=h.payload AND b.session_id=h.session_id AND b.owner=h.owner
       JOIN gateway_attempts a ON a.attempt_id=h.attempt_id AND a.session_id=h.session_id AND COALESCE(a.member_id,'')=h.owner
       WHERE h.session_id=?1 AND h.owner=?2 AND h.kind='snapshot'
       AND (?3 IS NULL OR h.attempt_id=?3) ORDER BY h.seq DESC")?;
    let mut rows = stmt.query(params![sid, member, attempt])?;
    let (mut v, data) = loop {
        let Some(r) = rows.next()? else {
            return Ok(None);
        };
        let decoded = decode(
            r.get(0)?,
            &r.get::<_, String>(4)?,
            r.get(2)?,
            &r.get::<_, String>(1)?,
        );
        let bytes = match decoded {
            Ok(b) => b,
            Err(_) if attempt.is_none() && stamp.is_some() => continue,
            Err(e) => return Err(e),
        };
        let v: Value = match serde_json::from_slice(&bytes) {
            Ok(val) => val,
            Err(_) if attempt.is_none() && stamp.is_some() => continue,
            Err(e) => return Err(e.into()),
        };
        if stamp.is_none_or(|s| v["capturedAt"] == s) {
            check_chain(conn, sid, member, Some(&r.get::<_, String>(5)?), None, None)?;
            break (v, r.get::<_, String>(3)?);
        }
    };
    let usage: Value = serde_json::from_str(&data)?;
    for k in [
        "actualInputTokens",
        "source",
        "reason",
        "cacheMetrics",
        "prefixHash",
        "prefixChanged",
        "prefixChangeReason",
        "cacheAnomaly",
    ] {
        v["breakdown"][k] = usage[k].clone();
    }
    Ok(Some(v))
}

// Only registered on the local management channel. Page originals by byte
// offset; the transport envelope need not fit a whole multimodal request.
pub(super) fn read(core: &Core, p: &Value) -> RpcResult {
    let sid = required(p, "sessionId")?;
    let mid = match (opt(p, "reader")?, opt(p, "memberId")?) {
        (Some("desktop"), None) => "@reader:desktop",
        (None, v) => v.unwrap_or(""),
        _ => return Err(invalid("只能查阅当前本机读者的记录")),
    };
    let conn = db(core)?;
    if !conn.query_row("SELECT EXISTS(SELECT 1 FROM sessions WHERE id=?1 AND
      ((kind!='group' AND ?2='') OR (kind='group' AND ?2='@reader:desktop') OR EXISTS(SELECT 1 FROM group_members WHERE group_session_id=?1 AND id=?2)))",
      params![sid,mid],|r|r.get::<_,bool>(0))? {return Err(invalid("无权查看对应历史"))}
    let attempt = opt(p, "attemptId")?;
    let run = opt(p, "runId")?;
    let request = opt(p, "clientSendId")?;
    let (legacy,incomplete):(i64,i64)=conn.query_row("SELECT
        count(*) FILTER(WHERE a.status<>'rejected' AND json_extract(a.record,'$.historyVersion') IS NULL),
        count(*) FILTER(WHERE a.status IN ('pending','interrupted') OR
          (a.status='completed' AND json_extract(a.record,'$.historyVersion') IS NOT NULL AND
          NOT EXISTS(SELECT 1 FROM history_events h WHERE h.session_id=?1 AND h.owner=?2 AND h.attempt_id=a.attempt_id AND h.kind='finished')))
        FROM gateway_attempts a WHERE session_id=?1 AND COALESCE(member_id,'')=?2 AND (?3 IS NULL OR attempt_id=?3) AND (?4 IS NULL OR run_id=?4) AND (?5 IS NULL OR client_send_id=?5)",
        params![sid,mid,attempt,run,request],|r|Ok((r.get(0)?,r.get(1)?)))?;
    let int = |key: &str, default: i64| match p.get(key) {
        None => Ok(default),
        Some(v) => v
            .as_i64()
            .filter(|v| *v >= 0)
            .ok_or_else(|| invalid("无效的历史分页")),
    };
    let seq = int("eventSeq", 0)?;
    let mut cursor = int("cursor", 0)?;
    let limit = int("limit", 50)?.clamp(1, 100) as usize;
    if let Some(view) = opt(p, "view")? {
        if attempt.is_some() || run.is_some() || request.is_some() || mid == "@reader:desktop" {
            return Err(invalid("消息修订及摘要按会话和成员查看"));
        }
        return versions(
            &conn,
            sid,
            mid,
            view,
            seq,
            cursor,
            limit,
            int("offset", 0)? as usize,
        );
    }
    let checked_id = if seq != 0 {
        conn.query_row(
            "SELECT attempt_id FROM history_events WHERE seq=? AND session_id=? AND owner=?",
            params![seq, sid, mid],
            |r| r.get::<_, String>(0),
        )
        .optional()?
    } else {
        None
    };
    let gap = match check_chain(
        &conn,
        sid,
        mid,
        attempt.or(checked_id.as_deref()),
        run,
        request,
    ) {
        Ok(()) => None,
        Err(e) if attempt.is_none() && seq == 0 => Some(e.message),
        Err(e) => return Err(e),
    };
    let unresolved:i64=conn.query_row("SELECT count(*) FROM history_events h WHERE session_id=?1 AND owner=?2
      AND (?3 IS NULL OR attempt_id=?3) AND (?4 IS NULL OR run_id=?4) AND (?5 IS NULL OR request_id=?5)
      AND h.kind IN ('tool.dispatch','external.request')
      AND NOT EXISTS(SELECT 1 FROM history_events t WHERE t.session_id=h.session_id AND t.owner=h.owner
        AND t.attempt_id=h.attempt_id AND t.seq>h.seq AND
        ((h.kind='tool.dispatch' AND t.call_id=h.call_id AND t.kind='tool.result')
          OR (h.kind='external.request' AND t.kind='external.finished')))",
        params![sid,mid,attempt,run,request], |r|r.get(0))?;
    let mut stmt=conn.prepare("SELECT h.seq,h.kind,h.attempt_id,h.run_id,h.call_id,h.request_id,h.step,h.created,h.bytes,h.original_digest,
       CASE WHEN ?6>0 THEN b.data END,b.codec,h.ordinal,
       (h.kind='external.unbound' OR h.kind IN ('response','tool.requested','external.event','external.in') AND EXISTS(SELECT 1 FROM history_restricted x
       WHERE x.sid=h.session_id AND x.owner=h.owner AND x.attempt=h.attempt_id)) FROM history_events h
       LEFT JOIN history_bytes b ON b.id=h.payload AND b.owner=h.owner AND b.session_id=h.session_id
       WHERE h.session_id=?1 AND h.owner=?2 AND (?3 IS NULL OR h.attempt_id=?3) AND (?4 IS NULL OR h.run_id=?4)
         AND (?5 IS NULL OR h.request_id=?5) AND (?6=0 OR h.seq=?6) AND h.seq>?7 ORDER BY h.seq LIMIT ?8")?;
    let mut rows = stmt.query(params![
        sid,
        mid,
        attempt,
        run,
        request,
        seq,
        cursor,
        limit + 1
    ])?;
    let mut events = vec![];
    let mut more = false;
    while let Some(row) = rows.next()? {
        if events.len() == limit {
            more = true;
            break;
        }
        cursor = row.get(0)?;
        let len: i64 = row.get(8)?;
        let hash: String = row.get(9)?;
        let mut event = json!({"seq":cursor,"ordinal":row.get::<_,i64>(12)?,"kind":row.get::<_,String>(1)?,"attemptId":row.get::<_,String>(2)?,
            "runId":row.get::<_,String>(3)?,"callId":row.get::<_,Option<String>>(4)?,
            "clientSendId":row.get::<_,Option<String>>(5)?,"stepId":row.get::<_,Option<String>>(6)?,
            "createdAt":row.get::<_,i64>(7)?,"bytes":len,"sha256":hash});
        event["restricted"] = json!(row.get::<_, bool>(13)?);
        if seq != 0 && event["restricted"] == true {
            return Err(invalid("该请求包含受保护的工具配置，原件不对外展示"));
        }
        if seq != 0 {
            let data = decode(row.get(10)?, &row.get::<_, String>(11)?, len, &hash)?;
            let offset = int("offset", 0)? as usize;
            if offset > data.len() {
                return Err(invalid("历史偏移越界"));
            }
            let end = data.len().min(offset + 256 * 1024);
            event["base64"] = json!(STANDARD.encode(&data[offset..end]));
            event["nextOffset"] = json!((end < data.len()).then_some(end));
            if offset == 0 && end == data.len() {
                event["text"] = json!(std::str::from_utf8(&data).ok());
            }
        }
        events.push(event);
    }
    if seq != 0 && events.is_empty() {
        return Err(invalid("原件不在当前可见范围内"));
    }
    Ok(
        json!({"sessionId":sid,"memberId":mid,"legacy":legacy,"gap":gap,"unresolved":unresolved,"incomplete":incomplete,"events":events,"nextCursor":more.then_some(cursor)}),
    )
}

// Verify the immutable graph, independent of whether a later edit revoked
// projection eligibility. Session sequence numbers are not contiguous.
pub(super) fn check_summary(
    conn: &Connection,
    sid: &str,
    mid: &str,
    node: i64,
) -> Result<(), RpcError> {
    let bad = || failed(format!("摘要 {node} 原件或来源不一致，已停止使用"));
    let (level, lo, hi, proof, raw): (i64,i64,i64,Option<String>,String) = conn.query_row(
        "SELECT n.level,n.covered_min_seq,n.covered_max_seq,o.proof,o.document
         FROM summary_nodes n JOIN summary_originals o ON o.node=n.id
         WHERE n.session_id=? AND coalesce(n.member_id,'')=? AND n.id=? AND n.summary_json=o.document
         AND (n.source_proof IS NULL OR n.source_proof=o.proof)",
        params![sid,mid,node], |r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))
    ).optional()?.ok_or_else(bad)?;
    let doc: Value = serde_json::from_str(&raw).map_err(|_| bad())?;
    if !matches!(level, 1 | 2) || lo < 1 || hi < lo {
        return Err(bad());
    }
    let mut q = conn.prepare_cached(
        "SELECT d.source_id,s.level,s.covered_min_seq,s.covered_max_seq
        FROM summary_dependencies d LEFT JOIN summary_nodes s ON s.id=d.source_id
        AND s.session_id=? AND coalesce(s.member_id,'')=? AND EXISTS(
            SELECT 1 FROM summary_originals o WHERE o.node=s.id AND o.document=s.summary_json
            AND (s.source_proof IS NULL OR s.source_proof=o.proof))
        WHERE d.node_id=? ORDER BY s.covered_min_seq,d.source_id",
    )?;
    let mut rows = q.query(params![sid, mid, node])?;
    let mut deps = vec![];
    let mut last = None;
    while let Some(r) = rows.next()? {
        let kind = r.get::<_, Option<i64>>(1)?.ok_or_else(bad)?;
        let start = r.get::<_, i64>(2)?;
        let end = r.get::<_, i64>(3)?;
        if start < 1
            || end < start
            || !matches!(kind, 1 | 2)
            || (level == 1 && end >= lo)
            || (level == 2 && (kind != 1 || end > hi || last.map_or(start != lo, |p| start <= p)))
        {
            return Err(bad());
        }
        last = Some(end);
        deps.push(r.get::<_, i64>(0)?);
    }
    if level == 2 && last != Some(hi) {
        return Err(bad());
    }
    let matches = |mut expected: Vec<i64>| {
        if level == 2 {
            return deps == expected;
        }
        let mut actual = deps.clone();
        actual.sort_unstable();
        expected.sort_unstable();
        actual == expected
    };
    // Locally assembled L2 nodes need a manifest even without a gateway call.
    if let Some(ids) = doc.get("dependencyIds") {
        if !matches(serde_json::from_value(ids.clone()).map_err(|_| bad())?) {
            return Err(bad());
        }
    }
    let generation = &doc["generation"];
    // Pre-upgrade attempts may have IDs but never stored the input basis.
    if generation.get("origins").is_none() {
        // A legacy aggregate has no per-shard manifest. Check the retained,
        // visible rows of live nodes, never sequence-number adjacency.
        if level == 2 && conn.query_row("SELECT EXISTS(
            SELECT 1 FROM messages m JOIN summary_nodes n ON n.id=?1 AND n.source_proof IS NOT NULL
            WHERE m.session_id=n.session_id AND m.seq BETWEEN n.covered_min_seq AND n.covered_max_seq
            AND (m.visibility='public' OR (m.visibility='private-to-author' AND m.author=n.member_id))
            AND NOT EXISTS(SELECT 1 FROM summary_dependencies d JOIN summary_nodes s ON s.id=d.source_id
                WHERE d.node_id=n.id AND m.seq BETWEEN s.covered_min_seq AND s.covered_max_seq))",
            [node], |r|r.get::<_,bool>(0))? {
            return Err(bad())
        }
        return Ok(());
    }
    let origins = generation["origins"].as_array().ok_or_else(bad)?;
    let ids = generation["attemptIds"].as_array().ok_or_else(bad)?;
    if ids.is_empty()
        || origins.len() != ids.len()
        || generation["level"] != level
        || generation["lo"] != lo
        || generation["hi"] != hi
    {
        return Err(bad());
    }
    let mut seen = std::collections::HashSet::new();
    let mut proofs = vec![];
    let mut children = vec![];
    let mut sources=conn.prepare_cached("SELECT b.data,b.codec,h.bytes,h.original_digest FROM history_events h
        JOIN history_bytes b ON b.id=h.payload AND b.session_id=h.session_id AND b.owner=h.owner AND b.digest=h.original_digest
        WHERE h.session_id=? AND h.owner=? AND h.attempt_id=? AND h.kind='summary.sources'")?;
    for (id, origin) in ids.iter().zip(origins) {
        if origin["id"] != *id || !seen.insert(id.as_str().ok_or_else(bad)?) {
            return Err(bad());
        }
        let mut records = sources.query(params![sid, mid, id.as_str()])?;
        let r = records.next()?.ok_or_else(bad)?;
        let bytes = decode(
            r.get(0)?,
            &r.get::<_, String>(1)?,
            r.get(2)?,
            &r.get::<_, String>(3)?,
        )?;
        if records.next()?.is_some() {
            return Err(bad());
        }
        let basis: Value = serde_json::from_slice(&bytes).map_err(|_| bad())?;
        let inputs = basis[0]
            .as_array()
            .filter(|v| !v.is_empty())
            .ok_or_else(bad)?;
        if level == 1 {
            if !matches(serde_json::from_value(basis[1].clone()).map_err(|_| bad())?) {
                return Err(bad());
            }
            proofs.extend(inputs.iter().map(|item| item[1].clone()));
        } else {
            for item in inputs {
                children.push(item[0].as_i64().ok_or_else(bad)?);
            }
        }
    }
    if (level == 1 && proof != Some(digest(&Value::Array(proofs))))
        || (level == 2 && !matches(children))
    {
        return Err(bad());
    }
    Ok(())
}

fn versions(
    conn: &Connection,
    sid: &str,
    mid: &str,
    view: &str,
    seq: i64,
    mut cursor: i64,
    limit: usize,
    offset: usize,
) -> RpcResult {
    let sql=match view{
        "summaries"=>"SELECT n.id, CASE WHEN o.node IS NULL OR o.document IS NOT n.summary_json OR (n.source_proof IS NOT NULL AND n.source_proof IS NOT o.proof)
          THEN 'summary.damaged' WHEN o.document IS NULL THEN 'summary.unavailable' ELSE 'summary.l'||n.level END, json_object('lo',n.covered_min_seq,'hi',n.covered_max_seq,
          'level',n.level,'proof',o.proof,'document',o.document,'model',n.model,'eligible',n.source_proof IS NOT NULL AND o.document IS NOT NULL,
          'dependencies',json((SELECT json_group_array(source_id) FROM summary_dependencies WHERE node_id=n.id)))
          FROM summary_nodes n LEFT JOIN summary_originals o ON o.node=n.id WHERE n.session_id=?1 AND coalesce(n.member_id,'')=?2
          AND (?2='' OR n.covered_min_seq>coalesce((SELECT history_after_seq FROM group_members WHERE id=?2 AND group_session_id=?1),-1))
          AND n.id>?3 AND (?4=0 OR n.id=?4) ORDER BY n.id LIMIT ?5",
        "revisions"=>"SELECT h.revision,'message.revision',json_object('message',h.message,'seq',h.number,'author',h.author,
          'visibility',h.visibility,'role',h.role,'content',h.content,'tools',h.tools,'thinking',h.thinking,'attachments',h.attachments,
          'created',h.created,'display',h.display,'inputTokens',h.input_tokens,'outputTokens',h.output_tokens)
          FROM history_messages h JOIN messages m ON m.session_id=h.sid AND m.id=h.message
          WHERE h.sid=?1 AND (h.visibility='public' OR (h.visibility='private-to-author' AND h.author=?2))
          AND (m.visibility='public' OR (m.visibility='private-to-author' AND m.author=?2))
          AND (?2='' OR coalesce(min(h.number,m.seq),m.seq)>coalesce((SELECT history_after_seq FROM group_members WHERE id=?2 AND group_session_id=?1),-1))
          AND h.revision>?3 AND (?4=0 OR h.revision=?4) ORDER BY h.revision LIMIT ?5",
        _=>return Err(invalid("不支持的历史类型"))
    };
    let mut stmt = conn.prepare(sql)?;
    let mut rows = stmt.query(params![sid, mid, cursor, seq, limit + 1])?;
    let mut events = Vec::new();
    let mut more = false;
    while let Some(row) = rows.next()? {
        if events.len() == limit {
            more = true;
            break;
        }
        cursor = row.get(0)?;
        let raw: String = row.get(2)?;
        let data = raw.as_bytes();
        let mut e = json!({"seq":cursor,"kind":row.get::<_,String>(1)?,"bytes":data.len(),"sha256":format!("{:x}",Sha256::digest(data))});
        if e["kind"] == "summary.damaged"
            || (view == "summaries"
                && e["kind"] != "summary.unavailable"
                && check_summary(conn, sid, mid, cursor).is_err())
        {
            if seq > 0 {
                return Err(failed(format!(
                    "摘要 {cursor} 原件缺失或不一致，已停止读取"
                )));
            }
            e = json!({"seq":cursor,"kind":"summary.damaged","damaged":true});
        }
        if seq > 0 {
            if offset > data.len() {
                return Err(invalid("历史偏移越界"));
            }
            let end = data.len().min(offset + 256 * 1024);
            e["base64"] = json!(STANDARD.encode(&data[offset..end]));
            e["nextOffset"] = json!((end < data.len()).then_some(end));
            if offset == 0 && end == data.len() {
                e["text"] = json!(raw)
            }
        }
        events.push(e);
    }
    if seq > 0 && events.is_empty() {
        return Err(invalid("原件不在当前可见范围内"));
    }
    Ok(json!({"sessionId":sid,"memberId":mid,"events":events,"nextCursor":more.then_some(cursor)}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native::{
        chat::tests::{Scratch, tracked_group, work_turn},
        fixture,
    };

    #[tokio::test]
    async fn revisions_summary_scope_and_main_request_chain() {
        let root = Scratch::new();
        let core = fixture::core(&root.0);
        let sid = tracked_group(&core);
        let turn = work_turn(&core, &sid, "A");
        let origin = turn.clone();
        let cfg = model::Config::load(&core, &sid, Some("A")).unwrap();
        let record = usage::Record::begin(&turn, &cfg, "main", &json!({}), None).unwrap();
        event(&origin, "step.finished", &json!({"id":"i"})).unwrap();
        assert_eq!(
            read(
                &core,
                &json!({"sessionId":sid,"memberId":"A","attemptId":record.id})
            )
            .unwrap()["events"][0]["callId"],
            "i"
        );
        let conn = db(&core).unwrap();
        conn.execute(
            "INSERT INTO messages(id,session_id,role,seq,created_at,author,visibility,content)
           VALUES('audit',?,'assistant',100,0,'A','private-to-author','原文  🐈')",
            [&sid],
        )
        .unwrap();
        conn.execute("UPDATE messages SET content='修订' WHERE id='audit'", [])
            .unwrap();
        conn.execute("INSERT INTO summary_nodes(session_id,member_id,level,start_seq,end_seq,node_type,summary_json,covered_min_seq,covered_max_seq,source_proof)
           VALUES(?,'A',1,100,100,'summary','{}',100,100,'prior-proof')",[&sid]).unwrap();
        conn.execute("UPDATE summary_nodes SET source_proof=NULL", [])
            .unwrap();
        drop(conn);
        for (view, needle) in [("summaries", "prior-proof"), ("revisions", "原文  🐈")] {
            let mut query = json!({"sessionId":sid,"memberId":"B","view":view});
            assert_eq!(read(&core, &query).unwrap()["events"], json!([]));
            query["memberId"] = json!("A");
            query["eventSeq"] = read(&core, &query).unwrap()["events"][0]["seq"].clone();
            assert!(
                read(&core, &query).unwrap()["events"][0]["text"]
                    .as_str()
                    .unwrap()
                    .contains(needle)
            );
        }
        db(&core)
            .unwrap()
            .execute("DELETE FROM summary_originals", [])
            .unwrap();
        let damaged = read(
            &core,
            &json!({"sessionId":sid,"memberId":"A","view":"summaries"}),
        )
        .unwrap();
        assert_eq!(damaged["events"][0]["kind"], "summary.damaged");
        turn.finish();
    }

    #[tokio::test]
    async fn summary_sources_survive_invalidation_but_not_missing_or_foreign_edges() {
        let root = Scratch::new();
        let core = fixture::core(&root.0);
        let sid = tracked_group(&core);
        let t = work_turn(&core, &sid, "A");
        let mut c = db(&core).unwrap();
        let insert = |owner: &str, level: i64, lo: i64, hi: i64, doc: Value, proof: String| {
            c.execute("INSERT INTO summary_nodes(session_id,member_id,level,start_seq,end_seq,node_type,summary_json,covered_min_seq,covered_max_seq,source_proof)
            VALUES(?1,?2,?3,?4,?5,'summary',?6,?4,?5,?7)",params![sid,owner,level,lo,hi,doc.to_string(),proof]).unwrap();
            c.last_insert_rowid()
        };
        c.execute(
            "INSERT INTO messages(id,session_id,seq,visibility,role,content,created_at)
            VALUES('between',?,14,'public','user','kept',1)",
            [&sid],
        )
        .unwrap();
        let old = json!({"generation":{"attemptIds":["legacy"]}});
        let a = insert("A", 1, 10, 10, old.clone(), "p".into());
        let b = insert("A", 1, 14, 14, old.clone(), "p".into());
        let foreign = insert("B", 1, 14, 14, old.clone(), "p".into());
        let z = insert("A", 1, 20, 25, old, "p".into());
        let parent = insert(
            "A",
            2,
            10,
            25,
            json!({"generation":{"level":2,"lo":10,"hi":25,
            "attemptIds":["left","right"],"origins":[{"id":"left"},{"id":"right"}]}}),
            "f".into(),
        );
        for id in [a, b, z] {
            c.execute(
                "INSERT INTO summary_dependencies VALUES(?,?)",
                params![parent, id],
            )
            .unwrap();
        }
        let leaf = insert(
            "A",
            1,
            30,
            38,
            json!({"generation":{"level":1,"lo":30,"hi":38,"attemptIds":["leaf"],
            "origins":[{"id":"leaf"}]}}),
            digest(&json!(["p1", "p2"])),
        );
        c.execute(
            "INSERT INTO summary_dependencies VALUES(?,?)",
            params![leaf, parent],
        )
        .unwrap();
        for (part, basis) in [
            ("left", json!([[[a, null], [b, null]], []])),
            ("right", json!([[[z, null]], []])),
            ("leaf", json!([[["m1", "p1"], ["m2", "p2"]], [parent]])),
        ] {
            Origin::turn(&t, part)
                .put(
                    &c,
                    "summary.sources",
                    None,
                    &serde_json::to_vec(&basis).unwrap(),
                )
                .unwrap();
        }
        let legacy = insert(
            "A",
            2,
            10,
            25,
            json!({"generation":{"attemptIds":["old"]}}),
            "p".into(),
        );
        for id in [a, z] {
            c.execute(
                "INSERT INTO summary_dependencies VALUES(?,?)",
                params![legacy, id],
            )
            .unwrap();
        }
        assert!(check_summary(&c, &sid, "A", legacy).is_err());
        c.execute(
            "INSERT INTO summary_dependencies VALUES(?,?)",
            params![legacy, b],
        )
        .unwrap();
        check_summary(&c, &sid, "A", legacy).unwrap();
        c.execute("UPDATE summary_nodes SET source_proof=NULL", [])
            .unwrap();
        for id in [a, b, z, parent, leaf] {
            check_summary(&c, &sid, "A", id).unwrap();
        }
        for (id, bad) in [
            (
                parent,
                format!(
                    "DELETE FROM summary_dependencies WHERE node_id={parent} AND source_id={b}"
                ),
            ),
            (
                parent,
                format!(
                    "UPDATE summary_dependencies SET source_id={foreign} WHERE node_id={parent} AND source_id={b}"
                ),
            ),
            (
                parent,
                "DELETE FROM history_events WHERE attempt_id='right'".into(),
            ),
            (
                leaf,
                format!("DELETE FROM summary_dependencies WHERE node_id={leaf}"),
            ),
        ] {
            let tx = c.transaction().unwrap();
            tx.execute_batch(&bad).unwrap();
            assert!(check_summary(&tx, &sid, "A", id).is_err());
            let page = versions(&tx, &sid, "A", "summaries", 0, 0, 100, 0).unwrap();
            assert!(
                page["events"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|e| e["seq"] == id && e["damaged"] == true)
            );
        }
    }

    #[tokio::test]
    async fn unresolved_dispatch_and_independent_ranges() {
        let root = Scratch::new();
        let core = fixture::core(&root.0);
        let sid = tracked_group(&core);
        let turn = work_turn(&core, &sid, "A");
        let mut a = Origin::turn(&turn, "first");
        a.request = Some("actual".into());
        let b = Origin::turn(&turn, "other");
        a.put(
            &*db(&core).unwrap(),
            "tool.dispatch",
            Some("reused"),
            b"one",
        )
        .unwrap();
        b.put(&*db(&core).unwrap(), "tool.result", Some("reused"), b"two")
            .unwrap();
        let mut q = json!({"sessionId":sid,"memberId":"A"});
        let page = read(&core, &q).unwrap();
        assert_eq!(page["unresolved"], 1);
        db(&core)
            .unwrap()
            .execute("DELETE FROM history_events WHERE attempt_id='first'", [])
            .unwrap();
        assert!(
            read(&core, &q).unwrap()["gap"]
                .as_str()
                .unwrap()
                .contains("first")
        );
        assert!(
            read(
                &core,
                &json!({"sessionId":sid,"memberId":"A","clientSendId":"unrelated"})
            )
            .unwrap()["gap"]
                .is_null()
        );
        for filter in [json!({"runId":a.run}), json!({"clientSendId":"actual"})] {
            let mut scoped = q.clone();
            scoped
                .as_object_mut()
                .unwrap()
                .extend(filter.as_object().unwrap().clone());
            assert!(
                read(&core, &scoped).unwrap()["gap"]
                    .as_str()
                    .unwrap()
                    .contains("first")
            );
        }
        q["eventSeq"] = page["events"][1]["seq"].clone();
        assert_eq!(read(&core, &q).unwrap()["events"][0]["text"], "two");
        turn.finish();
    }

    #[tokio::test]
    async fn original_bytes_reopen_scope_and_write_barrier() {
        let root = Scratch::new();
        let core = fixture::core(&root.0);
        let sid = tracked_group(&core);
        let turn = work_turn(&core, &sid, "A");
        let origin = Origin::turn(&turn, "attempt");
        let mut payload = vec![0xff, 0, 0x20, 0x0a];
        payload.resize(262143, 0x20);
        payload.extend_from_slice("青瓷  \r\n🙂".as_bytes());
        {
            let write = origin.writer(&core);
            assert!(write("request", &payload));
            assert!(write("response", &payload));
            let db = db(&core).unwrap();
            assert_eq!(
                db.query_row("SELECT count(*) FROM history_bytes", [], |r| r
                    .get::<_, i64>(0))
                    .unwrap(),
                1
            );
            db.execute_batch("CREATE TEMP TRIGGER refuse_write BEFORE INSERT ON history_events BEGIN SELECT RAISE(ABORT,'full'); END;").unwrap();
            drop(db);
            assert!(!write("response", b"rejected"));
        }
        turn.finish();
        drop(turn);
        drop(core);
        let core = fixture::core(&root.0);
        let mut p = json!({"sessionId":sid,"memberId":"A","attemptId":"attempt","limit":1});
        let page = read(&core, &p).unwrap();
        let seq = page["events"][0]["seq"].clone();
        assert_eq!(page["events"][0]["kind"], "request");
        assert_eq!(page["nextCursor"], seq);
        p["cursor"] = seq.clone();
        let last = read(&core, &p).unwrap();
        assert_eq!(last["events"][0]["kind"], "response");
        assert!(last["nextCursor"].is_null());
        p["cursor"] = json!(0);
        p["eventSeq"] = seq;
        let mut data = vec![];
        loop {
            let e = read(&core, &p).unwrap()["events"][0].clone();
            data.extend(STANDARD.decode(e["base64"].as_str().unwrap()).unwrap());
            if e["nextOffset"].is_null() {
                break;
            }
            p["offset"] = e["nextOffset"].clone();
        }
        assert_eq!(data, payload);
        p["memberId"] = json!("B");
        assert!(read(&core, &p).is_err());
        p["memberId"] = json!("A");
        db(&core)
            .unwrap()
            .execute("UPDATE history_bytes SET data=zeroblob(length(data))", [])
            .unwrap();
        assert!(read(&core, &p).unwrap_err().message.contains("校验失败"));
        assert!(!origin.writer(&core)("request", &payload));
        db(&core)
            .unwrap()
            .execute("DELETE FROM history_events WHERE kind='response'", [])
            .unwrap();
        assert!(read(&core, &p).unwrap_err().message.contains("不连续"));
    }

    #[tokio::test]
    async fn removed_member_history_detail_usage_and_corrupt_snapshot_skip() {
        let root = Scratch::new();
        let core = fixture::core(&root.0);
        let sid = tracked_group(&core);
        let turn = work_turn(&core, &sid, "A");
        let origin = Origin::turn(&turn, "att-1");
        let snap1 = json!({"attemptId":"att-1","sessionId":sid,"capturedAt":"2026-12-26T01:00:00Z","system":"s1","messages":[],"tools":"[]","breakdown":{}});
        let origin2 = Origin::turn(&turn, "att-2");
        let snap2 = json!({"attemptId":"att-2","sessionId":sid,"capturedAt":"2026-12-26T02:00:00Z","system":"s2","messages":[],"tools":"[]","breakdown":{}});
        {
            let conn = db(&core).unwrap();
            for (aid, ts) in [("att-1", "2026-12-26T01:00:00Z"), ("att-2", "2026-12-26T02:00:00Z")] {
                conn.execute(
                    "INSERT INTO gateway_attempts(attempt_id,session_id,member_id,run_id,status,record) VALUES(?2,?1,'A','run-1','completed',?3)",
                    params![sid, aid, json!({"attemptId":aid,"uploaded":true,"uploadedAt":ts,"purpose":"main"}).to_string()],
                ).unwrap();
            }
            origin.put(&conn, "snapshot", None, &serde_json::to_vec(&snap1).unwrap()).unwrap();
            origin2.put(&conn, "snapshot", None, &serde_json::to_vec(&snap2).unwrap()).unwrap();
            // Soft-remove member A.
            conn.execute("UPDATE group_members SET removed_at=12345 WHERE group_session_id=?1 AND id='A'", [&sid]).unwrap();
        }
        // Removed member remains locally readable via context.history, context.detail, and context.usage.list.
        let hist = read(&core, &json!({"sessionId":sid,"memberId":"A"})).unwrap();
        assert_eq!(hist["events"].as_array().unwrap().len(), 2);
        let detail = ledger::detail(&core, &json!({"sessionId":sid,"memberId":"A","capturedAt":"2026-12-26T01:00:00Z"}), true).unwrap();
        assert_eq!(detail["system"], "s1");
        let usage_page = super::usage::list(&core, &json!({"sessionId":sid,"memberId":"A"})).unwrap();
        assert_eq!(usage_page["attempts"].as_array().unwrap().len(), 2);
        // Paired mobile device MUST NOT access removed member via context.detail, context.history, or context.usage.list.
        let token_hash = core.mobile.grant_test_session(&root.0);
        let mob_detail = crate::native::rpc::route(
            &core,
            0,
            Some(&token_hash),
            "context.detail",
            &json!({"sessionId":sid,"memberId":"A","capturedAt":"2026-12-26T01:00:00Z"}),
        ).await.unwrap_err();
        assert_eq!(mob_detail.code, -32602);
        let mob_hist = crate::native::rpc::route(
            &core,
            0,
            Some(&token_hash),
            "context.history",
            &json!({"sessionId":sid,"memberId":"A"}),
        ).await.unwrap_err();
        assert_eq!(mob_hist.code, -32601);
        let mob_usage = crate::native::rpc::route(
            &core,
            0,
            Some(&token_hash),
            "context.usage.list",
            &json!({"sessionId":sid,"memberId":"A"}),
        ).await.unwrap_err();
        assert_eq!(mob_usage.code, -32601);
        // Local desktop/CLI channel CAN still read removed member via context.detail.
        let local_detail = crate::native::rpc::route(
            &core,
            0,
            None,
            "context.detail",
            &json!({"sessionId":sid,"memberId":"A","capturedAt":"2026-12-26T01:00:00Z"}),
        ).await.unwrap();
        assert_eq!(local_detail["system"], "s1");
        // Cross-group real member ID and unknown member ID both denied.
        let other_sid = "other-group-sid";
        {
            let conn = db(&core).unwrap();
            conn.execute(
                "INSERT INTO sessions(id,title,agent_type,kind,created_at,updated_at) VALUES(?1,'其他群','general','group',1,1)",
                [other_sid],
            ).unwrap();
            conn.execute(
                "INSERT INTO group_members(id,group_session_id,name,template_name,created_at) VALUES('CROSS-M',?1,'跨群','general',1)",
                [other_sid],
            ).unwrap();
        }
        for bad_mid in ["NOPE", "CROSS-M"] {
            assert!(read(&core, &json!({"sessionId":sid,"memberId":bad_mid})).is_err());
            assert!(ledger::detail(&core, &json!({"sessionId":sid,"memberId":bad_mid,"capturedAt":"2026-12-26T01:00:00Z"}), true).is_err());
            assert!(super::usage::list(&core, &json!({"sessionId":sid,"memberId":bad_mid})).is_err());
        }
        // Corrupt the newer snapshot blob: searching by older stamp must skip it and return snap1.
        db(&core).unwrap().execute(
            "UPDATE history_bytes SET data=zeroblob(length(data)) WHERE id=(SELECT payload FROM history_events WHERE attempt_id='att-2' AND kind='snapshot')",
            [],
        ).unwrap();
        let older = ledger::detail(&core, &json!({"sessionId":sid,"memberId":"A","capturedAt":"2026-12-26T01:00:00Z"}), true).unwrap();
        assert_eq!(older["system"], "s1");
        turn.finish();
    }

    #[tokio::test]
    async fn web_fetch_and_load_skill_spills_persist_before_cleanup() {
        let root = Scratch::new();
        let core = fixture::core(&root.0);
        let sid = tracked_group(&core);
        let turn = work_turn(&core, &sid, "A");
        let scope = format!("{sid}::A");
        let spill_folder = root.0.join("spill").join(spill_dir(&scope));
        std::fs::create_dir_all(&spill_folder).unwrap();
        let content_file = spill_folder.join("000001-content.txt");
        let skill_file = spill_folder.join("000002-skill.txt");
        std::fs::write(&content_file, b"full-web-fetch-body").unwrap();
        std::fs::write(&skill_file, b"full-skill-body").unwrap();
        // Temporarily override data root for spill path verification.
        let prev = std::env::var_os("ALIASAGENT_DATA_ROOT");
        unsafe { std::env::set_var("ALIASAGENT_DATA_ROOT", &root.0); }
        let res_web = command(
            &turn,
            "call-web",
            &json!({"ok":true,"spill":{"content":{"ref":content_file.to_string_lossy(),"total_bytes":19}}}),
        );
        let res_skill = command(
            &turn,
            "call-skill",
            &json!({"ok":true,"spill":{"skill":{"ref":skill_file.to_string_lossy(),"total_bytes":15}}}),
        );
        match prev {
            Some(v) => unsafe { std::env::set_var("ALIASAGENT_DATA_ROOT", v); },
            None => unsafe { std::env::remove_var("ALIASAGENT_DATA_ROOT"); },
        }
        res_web.unwrap();
        res_skill.unwrap();
        // Delete spill dir as contexts::dispose would; originals must remain intact in SQLite.
        std::fs::remove_dir_all(&spill_folder).unwrap();
        let page = read(&core, &json!({"sessionId":sid,"memberId":"A"})).unwrap();
        let events = page["events"].as_array().unwrap();
        assert_eq!(events.len(), 2);
        assert_eq!(events[0]["kind"], "content");
        assert_eq!(events[1]["kind"], "skill");
        let c_ev = read(&core, &json!({"sessionId":sid,"memberId":"A","eventSeq":events[0]["seq"]})).unwrap();
        assert_eq!(c_ev["events"][0]["text"], "full-web-fetch-body");
        let s_ev = read(&core, &json!({"sessionId":sid,"memberId":"A","eventSeq":events[1]["seq"]})).unwrap();
        assert_eq!(s_ev["events"][0]["text"], "full-skill-body");
        turn.finish();
    }
}
