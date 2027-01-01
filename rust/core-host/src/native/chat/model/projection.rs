use super::*;
use crate::native::resources;
use base64::{Engine, engine::general_purpose::STANDARD};
use std::io::Read;
pub(in crate::native::chat) mod links;
pub(super) use links::link_images;

/// Scope the rows before parsing any tool result or historical attachment.
/// `visibility_limit` hides another author's later rows but always keeps the
/// caller's own later tool rounds; the hard `min_seq`/`max_seq` bounds only
/// narrow which rows are read, never which rows are visible. Every filter is
/// row-local, so a bounded read returns exactly the full view's rows inside
/// that sequence interval.
pub(in crate::native::chat) fn history_range(
    conn: &Connection,
    sid: &str,
    member: Option<&str>,
    visibility_limit: Option<i64>,
    min_seq: Option<i64>,
    max_seq: Option<i64>,
) -> Result<Vec<Value>, RpcError> {
    let mut query=conn.prepare("SELECT m.id,m.seq,m.role,m.content,m.tool_calls,m.thinking_json,m.author,m.visibility,
        m.attachments,m.created_at,coalesce((SELECT label FROM history_labels WHERE message=m.id),g.name,CASE WHEN e.source='@caller' THEN '应用外参与者（非用户授权） '||e.name||' ['||e.id||']' ELSE '外部参与者 '||e.name END),m.display_parts,g.legacy_until_seq FROM messages m
        LEFT JOIN group_members g ON g.group_session_id=m.session_id AND g.id=m.author
        LEFT JOIN external_participants e ON e.target=m.session_id AND e.id=m.author
        WHERE m.session_id=?1 AND (m.visibility='public' OR (m.author=?2 AND m.visibility='private-to-author'))
        AND (?2 IS NULL OR m.seq>coalesce((SELECT history_after_seq FROM group_members WHERE group_session_id=?1 AND id=?2),-1))
        AND (?3 IS NULL OR m.seq<=?3 OR m.author=?2)
        AND (?4 IS NULL OR m.seq>=?4) AND (?5 IS NULL OR m.seq<=?5) ORDER BY m.seq,m.rowid")?;
    let mut rows = query.query(params![sid, member, visibility_limit, min_seq, max_seq])?;
    let mut out = Vec::new();
    while let Some(r) = rows.next()? {
        let id: String = r.get(0)?;
        let seq: Option<i64> = r.get(1)?;
        let mut role: String = r.get(2)?;
        let mut content: String = r.get(3)?;
        let mut calls: Option<String> = r.get(4)?;
        let mut thinking: Option<String> = r.get(5)?;
        let mut author: Option<String> = r.get(6)?;
        let visibility: String = r.get(7)?;
        let legacy = seq
            .zip(r.get::<_, Option<i64>>(12)?)
            .is_some_and(|(s, end)| s <= end);
        let links = parse(r.get(8)?);
        let mut paths = Vec::new();
        let mut ids = Vec::new();
        for link in links.as_array().into_iter().flatten() {
            if let Some(path) = link["path"].as_str() {
                paths.push(path)
            }
            if let Some(id) = link["id"].as_str() {
                ids.push(id)
            }
        }
        let mut attachment_author = None;
        if member.is_some() && visibility == "public" && author.is_some() {
            if content.is_empty() && ids.is_empty() {
                continue;
            }
            if member != author.as_deref() {
                let display = r
                    .get::<_, Option<String>>(10)?
                    .unwrap_or_else(|| author.clone().unwrap_or_default());
                content = format!("{display} 说：{content}");
                role = "user".into();
                attachment_author = author.take();
                paths.clear();
                calls = None;
                thinking = None;
            }
        }
        let proof = json!([
            seq,
            role,
            if legacy { None } else { author.as_deref() },
            attachment_author,
            content,
            thinking,
            calls,
            paths,
            ids
        ]);
        out.push(json!({"id":id,"sessionId":sid,"seq":seq,"role":role,"content":content,"thinking":parse(thinking),
            "toolCalls":parse(calls),"visibility":visibility,"author":author,"attachmentAuthor":attachment_author,
            "attachments":paths,"attachment_ids":ids,"createdAt":r.get::<_,i64>(9)?,"proof":proof}));
    }
    if let Some(mid) = member {
        for row in &mut out{
            if row["visibility"]=="private-to-author"{
                for call in row["toolCalls"].as_array_mut().into_iter().flatten(){
                    crate::native::video::annotate(conn,sid,mid,call)?;
                }
            }
        }
        recall::revalidate(conn, sid, mid, &mut out, true, visibility_limit)?;
    }
    Ok(out)
}
// Compatibility wrapper kept for the existing test surface; production
// callers now bound their read with `history_range`.
#[allow(dead_code)]
pub(in crate::native::chat) fn history_at(
    conn: &Connection,
    sid: &str,
    member: Option<&str>,
    limit: Option<i64>,
) -> Result<Vec<Value>, RpcError> {
    history_range(conn, sid, member, limit, None, None)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lease_hides_future_users_and_foreign_private_rows_but_keeps_owned_tools() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch("
            CREATE TABLE messages(id TEXT,seq INTEGER,session_id TEXT,role TEXT,content TEXT,tool_calls TEXT,
                thinking_json TEXT,author TEXT,visibility TEXT,attachments TEXT,created_at INTEGER DEFAULT 0,display_parts TEXT);
            CREATE TABLE history_labels(message TEXT PRIMARY KEY,label TEXT);
            CREATE TABLE external_participants(target TEXT,id TEXT,name TEXT,source TEXT);
            CREATE TABLE group_members(group_session_id TEXT,id TEXT,name TEXT,history_after_seq INTEGER,legacy_until_seq INTEGER);
            INSERT INTO group_members VALUES('g','other','同名🐈',NULL,NULL);
            INSERT INTO messages(id,seq,session_id,role,content,author,visibility) VALUES
            ('a',1,'g','user','request',NULL,'public'),
            ('b',2,'g','assistant','private-other','other','private-to-author'),
            ('c',3,'g','assistant','reply','other','public'),
            ('d',4,'g','user','future',NULL,'public'),
            ('e',5,'g','assistant','own-tool','self','private-to-author'),
            ('f',1,'another','user','foreign-root',NULL,'public');
            UPDATE messages SET thinking_json='[{\"type\":\"thinking\",\"thinking\":\"private\"}]',tool_calls='[]' WHERE id='c';
        ").unwrap();
        let rows = history_at(&db, "g", Some("self"), Some(3)).unwrap();
        assert_eq!(
            rows.iter()
                .map(|v| v["seq"].as_i64().unwrap())
                .collect::<Vec<_>>(),
            [1, 3, 5]
        );
        assert_eq!(rows[1]["role"], "user");
        assert_eq!(rows[1]["content"], "同名🐈 说：reply");
        assert_eq!(
            rows[1]["proof"],
            json!([
                3,
                "user",
                null,
                "other",
                "同名🐈 说：reply",
                null,
                null,
                [],
                []
            ])
        );
        assert!(!json!(rows).to_string().contains("private-other"));
        assert_eq!(rows[2]["author"], "self");
    }
}

fn attachment(core: &Core, path: &str) -> Result<PathBuf, RpcError> {
    let source = Path::new(path);
    if !source.is_absolute()
        || path.starts_with("//")
        || path.starts_with(r"\\")
        || path.chars().any(char::is_control)
    {
        return Err(invalid("附件必须使用绝对路径"));
    }
    let root = core
        .root
        .join("attachments")
        .canonicalize()
        .map_err(|_| invalid("附件目录不可用"))?;
    let file = source.canonicalize().map_err(|_| invalid("附件不存在"))?;
    if !file.starts_with(root) || !file.is_file() || file.to_string_lossy().starts_with(r"\\?\UNC\")
    {
        return Err(invalid("附件必须位于当前数据根的附件目录"));
    }
    Ok(file)
}
pub(in crate::native::chat) fn validate_attachment(
    core: &Core,
    path: &str,
) -> Result<(), RpcError> {
    checked_image(&attachment(core, path)?)?;
    Ok(())
}
fn checked_image(file: &Path) -> Result<(Vec<u8>, Value), RpcError> {
    const MAX: u64 = 32 * 1024 * 1024;
    let handle = std::fs::File::open(file)?;
    let meta = handle.metadata()?;
    if !meta.is_file() || meta.len() > MAX {
        return Err(invalid("图片不可用或超过 32 MiB"));
    }
    let mut bytes = Vec::new();
    handle.take(MAX + 1).read_to_end(&mut bytes)?;
    let metadata = resources::probe(&bytes)?;
    Ok((bytes, metadata))
}
fn image(file: &Path) -> RpcResult {
    let (bytes, metadata) = checked_image(file)?;
    let mime = &metadata["mediaType"];
    Ok(
        json!({"type":"image","source":{"type":"base64","media_type":mime,"data":STANDARD.encode(bytes)}}),
    )
}
// A file under a member's directory can also be an unpublished draft.
// The exemption requires an actual public attachment in this history window.
pub(super) fn shared_image(turn:&Turn,id:&str)->Result<PathBuf,RpcError>{
    let member=turn.member().ok_or_else(||invalid("需要群成员身份"))?;
    let author:Option<Option<String>>=db(&turn.core)?.query_row("SELECT m.author FROM messages m
        JOIN group_members g ON g.group_session_id=m.session_id AND g.id=?4 AND g.removed_at IS NULL
        WHERE m.session_id=?1 AND m.role IN ('assistant','user') AND m.visibility='public'
        AND m.seq>coalesce(g.history_after_seq,-1) AND (?2 IS NULL OR m.seq<=?2
            OR (m.author=?5 AND m.seq IN (SELECT value FROM json_each(?6))))
        AND EXISTS(SELECT 1 FROM json_each(CASE WHEN json_valid(m.attachments) THEN m.attachments ELSE '[]' END) a
            WHERE a.type='object' AND json_extract(a.value,'$.id')=?3) LIMIT 1",
        params![turn.sid,turn.lease["visibilitySeq"].as_i64(),id,member,turn.lease["assignmentAuthor"].as_str(),json!(work::assignment_seqs(turn)).to_string()],|r|r.get(0)).optional()?;
    author.and_then(|owner|resources::path_for(&turn.core,&turn.sid,owner.as_deref(),id))
        .ok_or_else(|| invalid("图片不存在或超出本轮可见范围"))
}
pub(super) fn permitted_image(turn:&Turn,id:&str)->Result<PathBuf,RpcError>{
    if turn.work_execution.is_some()
        && let Some(path)=resources::path_for(&turn.core,&turn.sid,turn.member(),id) {
        return Ok(path)
    }
    shared_image(turn,id)
}

pub(super) fn visible_image(turn: &Turn, id: &str) -> RpcResult {
    if turn.member().is_some() {
        return image(&permitted_image(turn,id)?);
    }
    let path=resources::path_for(&turn.core,&turn.sid,None,id)
        .ok_or_else(||invalid("图片不存在或超出本轮可见范围"))?;
    image(&path)
}
pub(in crate::native::chat) fn attachment_block(core:&Core,path:&str)->RpcResult{
    image(&attachment(core,path)?)
}
pub(super) fn result_image_for_file_verified(turn: &Turn, path: &str, expected: &Value) -> RpcResult {
    let file = resources::ordinary_image(&turn.core.root, Path::new(path))?;
    let (bytes, metadata) = checked_image(&file)?;
    if expected["bytes"].is_number()
        && (metadata["bytes"] != expected["bytes"]
            || (expected["media_type"].is_string() && metadata["mediaType"] != expected["media_type"])
            || (expected["width"].is_number() && metadata["width"] != expected["width"])
            || (expected["height"].is_number() && metadata["height"] != expected["height"]))
    {
        return Err(invalid("图片在读取时发生变化"));
    }
    let mime = &metadata["mediaType"];
    Ok(json!({"type":"image","source":{"type":"base64","media_type":mime,"data":STANDARD.encode(bytes)}}))
}
#[test]
fn long_result_replays_without_invented_omissions() {
    let raw=format!("{}middle{}", "🎬".repeat(2000), "😀".repeat(2000));
    assert_eq!(result_text(&json!({"result":raw})),raw);
}
fn result_text(call: &Value) -> String {
    call["result"].as_str().or_else(||call["resultPreview"].as_str()).unwrap_or("").to_owned()
}

pub(in crate::native::chat) fn render_row(
    turn: &Turn,
    cfg: &Config,
    row: &Value,
) -> Result<Vec<Value>, RpcError> {
    let mut content = vec![];
    if row["role"] == "assistant" {
        for block in row["thinking"].as_array().into_iter().flatten() {
            let mut block = block.clone();
            if let Some(map) = block.as_object_mut() {
                map.remove("index");
                content.push(block)
            }
        }
    }
    if let Some(text) = row["content"].as_str().filter(|s| !s.is_empty()) {
        content.push(json!({"type":"text","text":text}))
    }
    // Public member images are references, including the member's own
    // earlier replies. Peer messages have already been re-labelled as user.
    let reference_only = turn.member().is_some() && row["visibility"] == "public"
        && (row["role"] == "assistant" || row["attachmentAuthor"].is_string());
    for path in row["attachments"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        if reference_only { continue; }
        let block = if cfg.images {
            let reference=digest(&json!([row["id"],path]));
            history::original(&*db(&turn.core)?,&turn.sid,"",&reference)?
                .ok_or_else(||invalid("旧图片没有可验证的历史版本，已停止发送"))?
        } else {
            json!({"type":"text","text":format!("当前模型不支持图片输入，附件：{path}")})
        };
        content.push(block);
    }
    for id in row["attachment_ids"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        if id.starts_with("vid_"){
            let note=super::media::note(turn,cfg,id);
            content.push(json!({"type":"text","text":note}));
            continue;
        }
        content.push(json!({"type":"text","text":format!("[attachment:{id}]")}));
        let author = row["attachmentAuthor"]
            .as_str()
            .or(row["author"].as_str())
            .or(turn.member());
        if !reference_only && cfg.images
            && let Some(path) = resources::path_for(&turn.core, &turn.sid, author, id)
            && let Ok(block) = image(&path)
        {
            content.push(block);
        }
    }
    let mut results = vec![];
    let calls_slice = row["toolCalls"].as_array();
    let total_calls = calls_slice
        .map(|arr| {
            arr.iter()
                .filter(|c| {
                    c["id"].is_string()
                        && (c["toolName"].is_string() || c["name"].is_string())
                })
                .count()
        })
        .unwrap_or(0);
    let per_call_cap = continuation::per_call_budget(cfg);
    let per_turn_cap = continuation::per_turn_budget(cfg);
    let min_floor = (per_turn_cap / total_calls.max(1)).clamp(64, 256);
    let mut remaining_turn = per_turn_cap;
    let msg_id = row["id"].as_str();
    let mut call_idx = 0usize;
    for call in calls_slice.into_iter().flatten() {
        let Some(id) = call["id"].as_str() else {
            continue;
        };
        let Some(name) = call["toolName"].as_str().or(call["name"].as_str()) else {
            continue;
        };
        let input = if call["notExecuted"] == true && !call["input"].is_object() {
            json!({})
        } else { call["input"].clone() };
        content.push(json!({"type":"tool_use","id":id,"name":name,"input":input}));
        let raw_text = result_text(call);
        let siblings_left = total_calls.saturating_sub(call_idx + 1);
        call_idx += 1;
        let reserved_for_siblings = siblings_left.saturating_mul(min_floor);
        let call_budget = remaining_turn
            .saturating_sub(reserved_for_siblings)
            .min(per_call_cap)
            .max(min_floor);
        let text = continuation::project_text_result(
            turn,
            call,
            name,
            &raw_text,
            msg_id,
            call_budget,
        )?;
        let used = continuation::serialized_text_bytes(&text);
        remaining_turn = remaining_turn.saturating_sub(used);
        let body = if cfg.images
            && name == "read_image"
            && call["status"] == "done"
            && let Some(path) = call["image"]["path"].as_str()
        {
            if let Some(id)=path.strip_prefix("attachment:") && turn.member().is_some(){
                super::media::guard_reference(turn,cfg,"read_image",id)?;
            }
            let reference=required(&call["image"],"version")?;
            let mut block=history::original(&*db(&turn.core)?,&turn.sid,turn.member().unwrap_or(""),reference)?
                .ok_or_else(||invalid("找不到原始图片版本，已停止发送"))?;
            if let Some(id)=path.strip_prefix("attachment:"){
                block["_imageAccess"]=json!({"id":id,"execution":turn.work_execution});
            }
            json!([{"type":"text","text":text},block])
        } else {
            json!(text)
        };
        results.push(json!({"type":"tool_result","tool_use_id":id,"content":body,"is_error":call["status"]=="error"}));
    }
    if content.is_empty() {
        return Ok(vec![]);
    }
    let mut messages = vec![json!({"role":row["role"],"content":content})];
    if !results.is_empty() {
        messages.push(json!({"role":"user","content":results}))
    }
    Ok(messages)
}
