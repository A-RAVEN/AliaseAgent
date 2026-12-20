use super::*;

pub(super) struct Delivery {
    pub previous: Option<String>,
    pub watermark: Option<i64>,
    pub bootstrap: String,
    pub increment: String,
    pub thread: Option<String>,
    pub retry: bool,
}

fn format_public(text: &str, other: Option<&str>, links: &Value) -> String {
    let mut line=other.map_or_else(||text.to_owned(),|author|format!("{author} 说：{text}"));
    for id in links
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v["id"].as_str())
    {
        if id.starts_with("vid_"){
            line.push_str(&format!("\n[视频 video_id={id}，仅按当前工具清单和权限读取画面]"));
        }else if other.is_some(){
            line.push_str(&format!("\n[attachment:{id}]"));
        }
    }
    line
}

// Old, untagged thread IDs belong exclusively to Codex. Keep the raw
// previous value for the conditional database update, even on a switch.
fn prefix(cfg:&model::Config)->String {
    use sha2::{Sha256,Digest};
    let source=json!([cfg.provider["command"].as_str().unwrap_or("agy"),cfg.workspace]);
    format!("acp:agy:{:x}:",Sha256::digest(source.to_string().as_bytes()))
}
fn unbind(cfg:&model::Config,value:&str)->Option<String>{
    if cfg.provider["kind"]=="antigravity" {
        value.strip_prefix(&prefix(cfg)).filter(|s|!s.is_empty()).map(str::to_owned)
    }else{
        (!value.starts_with("acp:agy:")).then(||value.to_owned())
    }
}
pub(super) fn bind(cfg:&model::Config,id:&str)->String{
    if cfg.provider["kind"]=="antigravity" {format!("{}{id}",prefix(cfg))}else{id.to_owned()}
}

impl Delivery {
    pub fn load(
        turn: &Turn,
        cfg: &model::Config,
        attempt: &model::Attempt,
    ) -> Result<Self, RpcError> {
        let conn = db(&turn.core)?;
        turn.validate(&conn)?;
        let member = turn.member();
        let sid = &turn.sid;
        let (previous, last): (Option<String>, Option<i64>) = if let Some(id) = member {
            conn.query_row(
                "SELECT external_thread_id,external_last_seq FROM group_members
                WHERE group_session_id=?1 AND id=?2 AND removed_at IS NULL",
                params![sid, id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?
        } else {
            conn.query_row(
                "SELECT external_thread_id,external_last_seq FROM sessions WHERE id=?1",
                [sid],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?
        };
        let bound=previous.as_deref().and_then(|id|unbind(cfg,id));
        let last=bound.as_ref().and(last);
        if let Some(saved) = attempt.messages.first()
            && let Some(thread)=unbind(cfg,required(saved,"externalThreadId")?) {
            return Ok(Self {
                previous,
                thread: Some(thread),
                watermark: saved["watermark"].as_i64(),
                retry: true,
                bootstrap: String::new(),
                increment: String::new(),
            });
        }
        let limit = turn.lease["visibilitySeq"].as_i64();
        let watermark = conn
            .query_row(
                "SELECT MAX(seq) FROM messages WHERE session_id=?1 AND (?2 IS NULL OR seq<=?2)",
                params![sid, limit],
                |r| r.get::<_, Option<i64>>(0),
            )?
            .or(last);
        // Project only the text and public image identifiers. Never read a
        // different member's private thought, tool input, or tool output.
        let mut stmt=conn.prepare("SELECT m.seq,m.content,coalesce(g.name,CASE WHEN e.source='@caller' THEN '应用外参与者（非用户授权） '||e.name||' ['||e.id||']' ELSE '外部参与者 '||e.name END,m.author),m.attachments
            FROM messages m LEFT JOIN group_members g ON g.group_session_id=m.session_id AND g.id=m.author
            LEFT JOIN external_participants e ON e.target=m.session_id AND e.id=m.author
            WHERE m.session_id=?1 AND m.visibility='public' AND m.seq IS NOT NULL AND (?2 IS NULL OR m.seq<=?2)
              AND (?3 IS NULL OR m.seq>coalesce((SELECT history_after_seq FROM group_members WHERE group_session_id=?1 AND id=?3),-1))
              AND ((m.role='user' AND m.author IS NULL) OR (?3 IS NOT NULL AND m.author IS NOT NULL AND m.author<>?3))
              AND (?4 IS NULL OR m.seq>?4 OR m.seq=?5) ORDER BY m.seq")?;
        let trigger = turn.lease["triggerSeq"].as_i64();
        let mut rows = stmt.query(params![sid, limit, member, last, trigger])?;
        let mut lines = vec![];
        let mut latest = String::new();
        let mut designated = None;
        while let Some(row) = rows.next()? {
            let seq: i64 = row.get(0)?;
            let name: Option<String> = row.get(2)?;
            let links = parse(row.get(3)?);
            latest = format_public(&row.get::<_, String>(1)?, name.as_deref(), &links);
            if member.is_none() {
                for path in links
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|v| v["path"].as_str())
                {
                    latest.push_str(&format!(
                        "\n[图片未发送：当前模型不接收图片输入；图片路径：{path}]"
                    ))
                }
            }
            if trigger == Some(seq) {
                designated = Some(latest.clone())
            }
            if last.is_none_or(|n| seq > n) {
                lines.push(latest.clone());
            }
        }
        let trigger = designated.unwrap_or(latest);
        let workspace = cfg.workspace.display();
        let mut bootstrap = if member.is_some() {
            let title: String =
                conn.query_row("SELECT title FROM sessions WHERE id=?1", [sid], |r| {
                    r.get(0)
                })?;
            let names = cfg
                .members
                .iter()
                .map(|m| m.name.as_str())
                .collect::<Vec<_>>()
                .join("、");
            format!("【情境】你正在参与群聊「{title}」。\n【工作区】{workspace}\n【群成员】{names}")
        } else {
            format!("【情境】你正在与用户单聊。\n【工作区】{workspace}")
        };
        if !trigger.trim().is_empty() {
            bootstrap.push_str(&format!("\n【触发消息】{trigger}"))
        }
        bootstrap.push_str("\n【历史边界】更早的 native 历史不在本 thread 里：本 thread 从上面的情境与触发消息开始，之前发生的对话不在其中。");
        Ok(Self {
            thread: bound,
            previous,
            watermark,
            bootstrap,
            increment: lines.join("\n"),
            retry: false,
        })
    }
    pub fn save(&self, turn: &Turn, cfg: &model::Config, thread: &str) -> Result<(), RpcError> {
        let thread=bind(cfg,thread);
        let mut conn = db(&turn.core)?;
        let tx = conn.transaction()?;
        turn.validate(&tx)?;
        let count = if let Some(member) = turn.member() {
            tx.execute("UPDATE group_members SET external_thread_id=?1,external_last_seq=?2
                WHERE group_session_id=?3 AND id=?4 AND removed_at IS NULL AND external_thread_id IS ?5",
                params![thread,self.watermark,turn.sid,member,self.previous])?
        } else {
            tx.execute(
                "UPDATE sessions SET external_thread_id=?1,external_last_seq=?2
                WHERE id=?3 AND agent_type=?4 AND external_thread_id IS ?5",
                params![
                    thread,
                    self.watermark,
                    turn.sid,
                    cfg.template_name,
                    self.previous
                ],
            )?
        };
        if count != 1 {
            return Err(failed("外部会话已更新，拒绝迟到的线程状态"));
        }
        tx.commit()?;
        Ok(())
    }
}

pub(super) fn announcement(turn: &Turn) -> Result<String, RpcError> {
    let conn = db(&turn.core)?;
    turn.validate(&conn)?;
    let notes: Option<String> = conn
        .query_row(
            "SELECT body FROM prompt_common_notes WHERE session_id=?1",
            [&turn.sid],
            |r| r.get(0),
        )
        .optional()?;
    Ok(match notes.filter(|v| !v.trim().is_empty()) {
        Some(notes) => format!("这是本群当前的群公告，取代全部旧版群公告。\n{notes}"),
        None => "本群当前没有群公告。此前群公告的要求均已撤销。成员自己的角色和私有说明继续有效。"
            .into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn public_projection_only_includes_foreign_attachment_identifiers() {
        let links = json!([{"id":"ref","path":"secret"},{"path":"secret"}]);
        assert_eq!(
            format_public("消息", Some("成员"), &links),
            "成员 说：消息\n[attachment:ref]"
        );
        assert_eq!(format_public("消息", None, &links), "消息");
        assert!(format_public("",None,&json!([{"id":"vid_1"}])).contains("video_id=vid_1"));
    }
}
