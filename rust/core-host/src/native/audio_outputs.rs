//! A product is an immutable media item. Never resolve a path supplied by a model.
//! Everything below is called with the same DB lock as the corresponding read/write.
use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use rusqlite::{Connection, OptionalExtension, params};

fn denied() -> RpcError {
    RpcError::invalid("成品或来源已不可用，请检查原群和素材权限")
}

fn origins(db: &Connection, id: &str) -> Result<Option<(String, Value)>, RpcError> {
    let row: Option<(String, String)> = db
        .query_row(
            "SELECT sid,origins FROM audio_outputs WHERE id=?",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    row.map(|(sid, json)| Ok((sid, serde_json::from_str(&json)?)))
        .transpose()
}

fn sources(
    db: &Connection,
    sid: &str,
    items: &Value,
    reader: Option<(&str, &str, i64)>,
) -> Result<(), RpcError> {
    let mut seen = HashSet::new();
    let mut pending = vec![items.clone()];
    let (group, mid, seq) = reader.unwrap_or_default();
    if reader.is_some() && group != sid {
        return Err(denied());
    }
    let sql = format!("SELECT v.sha {} AND v.session_id=?6", video::VISIBLE);
    while let Some(list) = pending.pop() {
        for origin in list
            .as_array()
            .filter(|a| !a.is_empty())
            .ok_or_else(denied)?
        {
            let id = origin["audioId"].as_str().ok_or_else(denied)?;
            let sha: Option<String> = db
                .query_row(&sql, params![id, "", group, mid, seq, sid], |r| r.get(0))
                .optional()?;
            if sha.is_none() || origin["sha256"] != sha.unwrap() {
                return Err(denied());
            }
            if seen.insert(id.to_owned())
                && let Some((source_group, more)) = origins(db, id)?
            {
                if source_group != sid {
                    return Err(denied());
                }
                pending.push(more);
            }
        }
    }
    Ok(())
}

pub fn check(
    db: &Connection,
    id: &str,
    reader: Option<(&str, &str, i64)>,
    target: Option<&str>,
) -> Result<(), RpcError> {
    if let Some((sid, list)) = origins(db, id)? {
        if target.is_some_and(|s| s != sid) {
            return Err(denied());
        }
        sources(db, &sid, &list, reader)?;
    }
    Ok(())
}

pub fn shareable(db: &Connection, id: &str, sid: &str, member: &str) -> bool {
    // A closed work item cannot authorize new exports. A completed one can
    // identify an existing result, provided the assignment hasn't been replaced.
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM audio_outputs o JOIN videos v USING(id)
        JOIN group_work w ON w.execution=o.execution AND w.sid=o.sid AND w.runner=v.author
        WHERE v.id=? AND o.sid=? AND v.session_id=o.sid AND v.author=? AND v.message_id IS NULL
        AND o.sha=v.sha AND o.bytes=length(v.media) AND (w.state IN ('submitted','done') OR (w.state='active' AND w.execution IN (SELECT execution FROM work_grants WHERE live=1 AND same_instance=1))))",
        params![id, sid, member],
        |r| r.get(0),
    )
    .unwrap_or(false)
        && check(db, id, Some((sid, member, i64::MAX)), Some(sid)).is_ok()
}

pub fn describe(
    core: &Core,
    owner: &str,
    v: &video::Video,
    p: &Value,
    info: &mut Value,
) -> Result<(), RpcError> {
    let db = core.db.lock().unwrap();
    if let Some(group) = p.get("groupId") {
        // An inline time reference may only resolve a public message of this group.
        let sid = group.as_str().ok_or_else(denied)?;
        let member = p
            .get("memberId")
            .map(|m| m.as_str().filter(|s| !s.is_empty()).ok_or_else(denied))
            .transpose()?;
        check(&db, &v.id, member.map(|m| (sid, m, i64::MAX)), Some(sid))?;
        info["messageSeq"] = json!(
            db.query_row(
                &format!("SELECT m.seq {} AND v.session_id=?6", video::VISIBLE),
                params![
                    v.id,
                    owner,
                    member.map_or("", |_| sid),
                    member.unwrap_or_default(),
                    i64::MAX,
                    sid
                ],
                |r| r.get::<_, i64>(0)
            )
            .optional()?
            .ok_or_else(denied)?
        );
    }
    if let Some((version, sha, len)) = db
        .query_row(
            "SELECT version,sha,bytes FROM audio_outputs WHERE id=?",
            [&v.id],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, usize>(2)?,
                ))
            },
        )
        .optional()?
    {
        if v.sha != sha || v.bytes.len() != len {
            return Err(denied());
        }
        info["outputVersion"] = json!(version);
    }
    if v.index.audio {
        // Do not list private exports on open. Only a deliberate request from
        // the exporting user may retrieve the matching score versions.
        let mut stmt = db.prepare(
            "SELECT o.id,v.created_at FROM audio_outputs o JOIN videos v USING(id)
            WHERE o.owner=?1 AND o.mime='audio/midi' AND v.session_id IS NULL AND v.author IS NULL
            AND json_extract(o.origins,'$[0].audioId')=?2 ORDER BY v.created_at DESC, v.rowid DESC",
        )?;
        let mut rows = stmt.query(params![owner, v.id])?;
        let mut scores = Vec::new();
        while let Some(row) = rows.next()? {
            let id: String = row.get(0)?;
            if check(&db, &id, None, None).is_err() {
                continue;
            }
            info["hasScores"] = json!(true);
            if p["includeScores"] != true {
                break;
            }
            scores.push(json!({"attachmentId":id,"createdAt":row.get::<_,i64>(1)?}));
        }
        if p["includeScores"] == true {
            info["scores"] = json!(scores)
        }
    }
    if v.index.audio && editing::enabled() {
        let mut stmt = db.prepare(
            "SELECT json_extract(info,'$.origins') FROM audio_versions WHERE owner=? AND anchor=?",
        )?;
        let mut rows = stmt.query(params![owner, v.id])?;
        while let Some(row) = rows.next()? {
            let Ok(items) = serde_json::from_str::<Value>(&row.get::<_, String>(0)?) else {
                continue;
            };
            let valid = items.as_array().is_some_and(|a| {
                !a.is_empty()
                    && a.iter().all(|o| {
                        let Some(key) = o["audioId"].as_str() else {
                            return false;
                        };
                        db.query_row(
                            &format!("SELECT v.sha {}", video::VISIBLE),
                            params![key, owner, "", "", 0],
                            |r| r.get::<_, String>(0),
                        )
                        .is_ok_and(|sha| o["sha256"] == sha)
                            && check(&db, key, None, None).is_ok()
                    })
            });
            if valid {
                info["hasMixes"] = json!(true);
                break;
            }
        }
    }
    Ok(())
}

pub struct Author<'a> {
    pub sid: &'a str,
    pub member: &'a str,
    pub execution: &'a str,
}

pub fn export(
    core: &Core,
    owner: &str,
    author: Option<Author<'_>>,
    r: &mut Value,
    midi: bool,
) -> Result<(), RpcError> {
    let version = r["version"].as_str().ok_or_else(denied)?;
    let anchor = r["audioId"].as_str().ok_or_else(denied)?;
    let entries = if midi {
        json!([{"audioId":anchor,"sha256":r["sha256"],"track":r["track"],"first":r["firstSample"],"frames":r["frames"]}])
    } else {
        r["origins"].clone()
    };
    let mut db = core.db.lock().unwrap();
    let tx = db.transaction()?;
    let (sid, member, exec) = if let Some(a) = author {
        if !tx.query_row("SELECT EXISTS(SELECT 1 FROM group_work WHERE sid=? AND runner=? AND execution=? AND state='active' AND execution IN (SELECT execution FROM work_grants WHERE live=1 AND same_instance=1))",params![a.sid,a.member,a.execution],|row|row.get::<_,bool>(0))?{return Err(denied())}
        (a.sid.to_owned(), Some(a.member), a.execution)
    } else {
        let group: Option<String> = tx.query_row(
            "SELECT session_id FROM videos WHERE id=?",
            [anchor],
            |row| row.get(0),
        )?;
        // A private upload or multi-group local mix may still be saved locally.
        let Some(sid) = group else { return Ok(()) };
        for e in entries.as_array().ok_or_else(denied)? {
            if !tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM videos WHERE id=? AND session_id=?)",
                params![e["audioId"].as_str(), sid],
                |row| row.get::<_, bool>(0),
            )? {
                return Ok(());
            }
        }
        (sid, None, "")
    };
    sources(
        &tx,
        &sid,
        &entries,
        member.map(|m| (sid.as_str(), m, i64::MAX)),
    )?;
    let mime = if midi { "audio/midi" } else { "audio/wav" };
    let key = entries.to_string();
    let prior=tx.query_row("SELECT id FROM audio_outputs WHERE sid=? AND owner=? AND execution=? AND version=? AND mime=? AND origins=?",
        params![sid,owner,exec,version,mime,key],|row|row.get::<_,String>(0)).optional()?;
    let id = if let Some(id) = prior {
        id
    } else {
        let data = if midi {
            STANDARD
                .decode(r["midi"].as_str().ok_or_else(denied)?)
                .map_err(|_| denied())?
        } else {
            tx.query_row(
                "SELECT wav FROM audio_versions WHERE owner=? AND anchor=? AND version=?",
                params![owner, anchor, version],
                |row| row.get::<_, Vec<u8>>(0),
            )?
        };
        let sha = video::digest(&data);
        if (midi && !data.starts_with(b"MThd"))
            || (!midi && (sha != r["sha256"] || data.len() < 44))
        {
            return Err(denied());
        }
        let id = format!("vid_{}", new_id());
        let number: i64 = tx.query_row(
            "SELECT count(*)+1 FROM audio_outputs WHERE sid=? AND owner=? AND mime=?",
            params![sid, owner, mime],
            |row| row.get(0),
        )?;
        let filename = if midi {
            format!("旋律 {number}.mid")
        } else {
            format!("混音 {number}.wav")
        };
        let index = video::Index {
            filename: Some(filename),
            width: 0,
            height: 0,
            audio: !midi,
            end: (r["report"]["durationMs"].as_f64().unwrap_or_default() * 1000.).round() as i64,
            pts: vec![],
        };
        tx.execute("INSERT INTO videos(id,scope,draft_group,session_id,author,sha,media,timeline,created_at) VALUES(?,?,?,?,?,?,?,?,?)",
            params![id,owner,sid,member.map(|_|&sid),member,sha,data,serde_json::to_string(&index)?,now_ms()])?;
        tx.execute("INSERT INTO audio_outputs(id,sid,owner,execution,version,mime,origins,sha,bytes) VALUES(?,?,?,?,?,?,?,?,?)",
            params![id,sid,owner,exec,version,mime,key,sha,data.len()])?;
        id
    };
    r["published"] = json!(tx.query_row(
        "SELECT message_id IS NOT NULL FROM videos WHERE id=?",
        [&id],
        |row| row.get::<_, bool>(0)
    )?);
    tx.commit()?;
    r["attachmentId"] = json!(id);
    if member.is_some() {
        r.as_object_mut().unwrap().remove("midi");
    }
    Ok(())
}
