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
    let member_draft_sql = "SELECT v.sha FROM videos v WHERE v.id=?1 AND v.session_id=?2 AND v.author IS NOT NULL AND v.message_id IS NULL";
    let group_draft_sql = "SELECT v.sha FROM videos v LEFT JOIN audio_outputs o ON o.id=v.id WHERE v.id=?1 AND v.author IS NULL AND v.session_id IS NULL AND v.message_id IS NULL AND v.scope='local' AND (v.draft_group IS NULL OR v.draft_group=?2) AND (o.sid IS NULL OR o.sid=?2)";
    let local_draft_sql = "SELECT v.sha FROM videos v WHERE v.id=?1 AND v.author IS NULL AND v.session_id IS NULL AND v.message_id IS NULL AND v.scope='local'";
    while let Some(list) = pending.pop() {
        let entries = list.as_array().ok_or_else(denied)?;
        for origin in entries {
            let id = origin["audioId"].as_str().ok_or_else(denied)?;
            let mut sha: Option<String> = db
                .query_row(&sql, params![id, "", group, mid, seq, sid], |r| r.get(0))
                .optional()?;
            if sha.is_none() {
                // Unshared private drafts of this group may appear in revision
                // lineage; local desktop drafts may only be origins for the
                // user's own outputs. Cross-group origins stay denied.
                sha = match reader {
                    Some(_) => {
                        let local = db
                            .query_row(group_draft_sql, params![id, sid], |r| r.get(0))
                            .optional()?;
                        if local.is_some() {
                            local
                        } else {
                            db.query_row(member_draft_sql, params![id, sid], |r| r.get(0))
                                .optional()?
                        }
                    }
                    None => {
                        let local = db
                            .query_row(local_draft_sql, params![id], |r| r.get(0))
                            .optional()?;
                        if local.is_some() {
                            local
                        } else {
                            db.query_row(member_draft_sql, params![id, sid], |r| r.get(0))
                                .optional()?
                        }
                    }
                };
            }
            let sha = sha.ok_or_else(denied)?;
            if origin["sha256"] != sha {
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
        AND o.sha=v.sha AND o.bytes=length(v.media) AND (w.state IN ('submitted','done') OR (w.state='active' AND w.execution IN (SELECT execution FROM temp.usable_work_grants))))",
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
        if !tx.query_row("SELECT EXISTS(SELECT 1 FROM group_work WHERE sid=? AND runner=? AND execution=? AND state='active' AND execution IN (SELECT execution FROM temp.usable_work_grants))",params![a.sid,a.member,a.execution],|row|row.get::<_,bool>(0))?{return Err(denied())}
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

pub struct MediaDraft<'a> {
    pub owner: &'a str,
    pub author: Option<Author<'a>>,
    pub group: Option<&'a str>,
    pub version: &'a str,
    pub mime: &'a str,
    pub origins: &'a Value,
    pub data: &'a [u8],
    pub filename: Option<&'a str>,
    pub duration_ms: f64,
    pub draft_group: Option<&'a str>,
}

fn clean_filename(stem: Option<&str>, mime: &str, number: i64) -> String {
    let ext = if mime == "audio/midi" { ".mid" } else { ".wav" };
    let fallback = if mime == "audio/midi" {
        format!("编曲 {number}{ext}")
    } else {
        format!("试听 {number}{ext}")
    };
    let Some(stem) = stem else {
        return fallback;
    };
    let filtered: String = stem
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                ' '
            } else {
                c
            }
        })
        .collect();
    let trimmed = filtered.trim().trim_matches('.').trim();
    if trimmed.is_empty() {
        return fallback;
    }
    let mut name: String = trimmed.chars().take(120).collect();
    if !name.to_ascii_lowercase().ends_with(ext) {
        name.push_str(ext);
    }
    name
}

/// Store a composed MIDI or rendered WAV as an immutable private draft.
/// Member outputs and group-scoped user drafts also receive an `audio_outputs`
/// row for sharing; local-only user drafts live in `videos` only.
pub fn store_media(core: &Core, draft: MediaDraft<'_>) -> Result<(String, bool), RpcError> {
    let midi = match draft.mime {
        "audio/midi" => true,
        "audio/wav" => false,
        _ => return Err(denied()),
    };
    if draft.version.is_empty() {
        return Err(denied());
    }
    if midi {
        if !draft.data.starts_with(b"MThd") {
            return Err(denied());
        }
    } else if !(draft.data.starts_with(b"RIFF") && draft.data.get(8..12) == Some(b"WAVE")) {
        return Err(denied());
    }
    let mut db = core.db.lock().unwrap();
    let tx = db.transaction()?;
    let (sid, member, exec): (Option<String>, Option<&str>, &str) = if let Some(a) = draft.author {
        if !tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM group_work WHERE sid=? AND runner=? AND execution=? AND state='active' AND execution IN (SELECT execution FROM temp.usable_work_grants))",
            params![a.sid, a.member, a.execution],
            |row| row.get::<_, bool>(0),
        )? {
            return Err(denied());
        }
        (Some(a.sid.to_owned()), Some(a.member), a.execution)
    } else {
        (draft.group.map(str::to_owned), None, "")
    };
    if let Some(sid) = &sid {
        let exists: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM sessions WHERE id=? AND kind='group')",
            [sid],
            |row| row.get(0),
        )?;
        if !exists {
            return Err(denied());
        }
        sources(
            &tx,
            sid,
            draft.origins,
            member.map(|member| (sid.as_str(), member, i64::MAX)),
        )?;
    }
    let sha = video::digest(draft.data);
    let key = draft.origins.to_string();
    let prior: Option<String> = if let Some(sid) = &sid {
        tx.query_row(
            "SELECT id FROM audio_outputs WHERE sid=? AND owner=? AND execution=? AND version=? AND mime=? AND origins=?",
            params![sid, draft.owner, exec, draft.version, draft.mime, key],
            |row| row.get(0),
        )
        .optional()?
    } else {
        None
    };
    let (id, published) = if let Some(id) = prior {
        let published: bool = tx.query_row(
            "SELECT message_id IS NOT NULL FROM videos WHERE id=?",
            [&id],
            |row| row.get(0),
        )?;
        (id, published)
    } else {
        let number: i64 = if let Some(sid) = &sid {
            tx.query_row(
                "SELECT count(*)+1 FROM audio_outputs WHERE sid=? AND owner=? AND mime=?",
                params![sid, draft.owner, draft.mime],
                |row| row.get(0),
            )?
        } else {
            tx.query_row(
                "SELECT count(*)+1 FROM videos WHERE scope=?",
                [draft.owner],
                |row| row.get(0),
            )?
        };
        let filename = clean_filename(draft.filename, draft.mime, number);
        let id = format!("vid_{}", new_id());
        let draft_group = sid
            .clone()
            .or_else(|| draft.draft_group.map(str::to_owned));
        let session = sid.as_ref().filter(|_| member.is_some());
        let index = video::Index {
            filename: Some(filename),
            width: 0,
            height: 0,
            audio: !midi,
            end: (draft.duration_ms.max(0.0) * 1000.0).round() as i64,
            pts: vec![],
        };
        tx.execute(
            "INSERT INTO videos(id,scope,draft_group,session_id,author,sha,media,timeline,created_at) VALUES(?,?,?,?,?,?,?,?,?)",
            params![
                id,
                draft.owner,
                draft_group,
                session,
                member,
                sha,
                draft.data,
                serde_json::to_string(&index)?,
                now_ms()
            ],
        )?;
        if let Some(sid) = &sid {
            tx.execute(
                "INSERT INTO audio_outputs(id,sid,owner,execution,version,mime,origins,sha,bytes) VALUES(?,?,?,?,?,?,?,?,?)",
                params![id, sid, draft.owner, exec, draft.version, draft.mime, key, sha, draft.data.len()],
            )?;
        }
        (id, false)
    };
    tx.commit()?;
    Ok((id, published))
}

fn midi_video(
    id: &str,
    sha: String,
    meta: String,
    bytes: Vec<u8>,
) -> Result<video::Video, RpcError> {
    let index: video::Index = serde_json::from_str(&meta)?;
    let media = video::Video {
        id: id.into(),
        sha,
        index,
        bytes,
    };
    if !media.midi() {
        return Err(RpcError::invalid("需要有效的 MIDI 文件"));
    }
    Ok(media)
}

/// Load a MIDI base for desktop composition/render: a public attachment, or
/// the local user's own unshared draft (optionally scoped to one group).
pub fn load_local_midi(
    core: &Core,
    id: &str,
    group: Option<&str>,
) -> Result<video::Video, RpcError> {
    if !id.starts_with("vid_") || id.len() <= 4 {
        return Err(denied());
    }
    let db = core.db.lock().unwrap();
    check(&db, id, None, group)?;
    let row: Option<(String, String, Vec<u8>)> = if let Some(group) = group {
        db.query_row(
            "SELECT v.sha,v.timeline,v.media FROM videos v LEFT JOIN audio_outputs o ON o.id=v.id WHERE v.id=?1 AND v.author IS NULL AND v.session_id IS NULL AND v.message_id IS NULL AND v.scope='local' AND (v.draft_group IS NULL OR v.draft_group=?2) AND (o.sid IS NULL OR o.sid=?2)",
            params![id, group],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?
    } else {
        db.query_row(
            "SELECT v.sha,v.timeline,v.media FROM videos v WHERE v.id=?1 AND v.author IS NULL AND v.session_id IS NULL AND v.message_id IS NULL AND v.scope='local'",
            params![id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?
    };
    let row = match row {
        Some(row) => Some(row),
        None => db
            .query_row(
                "SELECT v.sha,v.timeline,v.media FROM videos v JOIN messages m ON m.id=v.message_id AND m.session_id=v.session_id WHERE v.id=?1 AND m.visibility='public' AND EXISTS(SELECT 1 FROM json_each(m.attachments) WHERE json_extract(value,'$.id')=v.id) AND (?2='' OR m.session_id=?2)",
                params![id, group.unwrap_or("")],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?,
    };
    let (sha, meta, bytes) = row.ok_or_else(denied)?;
    midi_video(id, sha, meta, bytes)
}

/// Load a MIDI base for a group member: a public attachment visible to the
/// member, or the member's own unshared private draft. Other members' private
/// drafts and other groups are denied.
pub fn load_member_midi(
    core: &Core,
    id: &str,
    sid: &str,
    member: &str,
    seq: i64,
) -> Result<video::Video, RpcError> {
    if !id.starts_with("vid_") || id.len() <= 4 {
        return Err(denied());
    }
    let db = core.db.lock().unwrap();
    check(&db, id, Some((sid, member, seq)), Some(sid))?;
    let group_sql = format!(
        "SELECT v.sha,v.timeline,v.media {} AND v.session_id=?6",
        video::VISIBLE
    );
    let row: Option<(String, String, Vec<u8>)> = db
        .query_row(
            &group_sql,
            params![id, "", sid, member, seq, sid],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let row = match row {
        Some(row) => Some(row),
        None => db
            .query_row(
                "SELECT v.sha,v.timeline,v.media FROM videos v WHERE v.id=?1 AND v.session_id=?2 AND v.author=?3 AND v.message_id IS NULL",
                params![id, sid, member],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?,
    };
    let (sha, meta, bytes) = row.ok_or_else(denied)?;
    midi_video(id, sha, meta, bytes)
}
