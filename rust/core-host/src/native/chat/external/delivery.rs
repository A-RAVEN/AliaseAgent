use super::*;

pub(super) struct Delivery {
    pub previous: Option<String>,
    pub watermark: Option<i64>,
    pub bootstrap: String,
    pub increment: String,
    pub thread: Option<String>,
    pub retry: bool,
    // The row actually used as 【触发消息】: the designated lease row or the
    // latest visible row it fell back to. Recovery bootstrap stops before it.
    pub trigger_seq: Option<i64>,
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
        notices: &mut Vec<(String, String)>,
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
        if let Some(author) = member {
            // A job can finish above the lease's frozen public visibilitySeq.
            // Keep individual receipts so this cannot advance or skip public input.
            let mut stmt = conn.prepare(
                "SELECT id,content FROM messages m WHERE session_id=?1
                 AND visibility='private-to-author' AND author=?2 AND id LIKE 'job-settled-%'
                 AND seq > coalesce(?3,0)
                 AND seq > coalesce((SELECT history_after_seq FROM group_members
                                     WHERE group_session_id=?1 AND id=?2),-1)
                 AND NOT EXISTS(SELECT 1 FROM history_events h WHERE h.session_id=?1
                    AND h.owner=?2 AND h.kind='external.job.delivered' AND h.call_id=m.id)
                 ORDER BY seq")?;
            for row in stmt.query_map(params![sid,author,last], |r| Ok((r.get(0)?,r.get(1)?)))? {
                notices.push(row?);
            }
        }
        if let Some(saved) = attempt.messages.first()
            && let Some(thread)=unbind(cfg,required(saved,"externalThreadId")?) {
            return Ok(Self {
                previous,
                thread: Some(thread),
                watermark: saved["watermark"].as_i64(),
                retry: true,
                bootstrap: String::new(),
                increment: String::new(),
                trigger_seq: None,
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
        let mut stmt=conn.prepare("SELECT m.seq,m.content,coalesce((SELECT label FROM history_labels WHERE message=m.id),g.name,CASE WHEN e.source='@caller' THEN '应用外参与者（非用户授权） '||e.name||' ['||e.id||']' ELSE '外部参与者 '||e.name END,m.author),m.attachments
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
        let mut latest_seq = None;
        let mut designated = None;
        while let Some(row) = rows.next()? {
            let seq: i64 = row.get(0)?;
            let name: Option<String> = row.get(2)?;
            let links = parse(row.get(3)?);
            latest = format_public(&row.get::<_, String>(1)?, name.as_deref(), &links);
            latest_seq = Some(seq);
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
                designated = Some((seq, latest.clone()))
            }
            if last.is_none_or(|n| seq > n) {
                lines.push(latest.clone());
            }
        }
        let (trigger_seq, trigger) = match designated {
            Some((seq, text)) => (Some(seq), text),
            None => (latest_seq, latest),
        };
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
            trigger_seq,
        })
    }
    pub fn save(&self, turn: &Turn, cfg: &model::Config, thread: &str, sent_ids: &[String]) -> Result<(), RpcError> {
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
        for id in sent_ids {
            history::Origin::for_action(turn).put(&tx, "external.job.delivered", Some(id),
                &serde_json::to_vec(&json!({"id":id}))?)?;
        }
        turn.check()?;
        tx.commit()?;
        Ok(())
    }
}

pub(super) const RECOVERY_HEADER: &str = "【会话恢复说明：原外部会话已失效，更早的 native 历史不在本 thread 里且不可恢复；以下仅为本成员当前有权看到的近期公开对话片段，仅供衔接上下文】";
const RECOVERY_BUDGET: usize = 16 * 1024;

// Accumulate newest-first until the byte budget is spent. A single oversized
// line is cut at a UTF-8 character boundary, never through a code point.
fn push_bounded(lines: &mut Vec<String>, used: &mut usize, text: String) -> bool {
    let separator = usize::from(!lines.is_empty());
    let remaining = RECOVERY_BUDGET
        .saturating_sub(*used)
        .saturating_sub(separator);
    if remaining == 0 {
        return false;
    }
    if text.len() <= remaining {
        *used += separator + text.len();
        lines.push(text);
        return true;
    }
    let end = text.floor_char_boundary(remaining);
    if end > 0 {
        *used += separator + end;
        lines.push(text[..end].to_owned());
    }
    false
}

/// Bounded recent public context for a replacement thread. Only called when
/// the persisted thread/session was confirmed missing; a normal resume never
/// reads these rows. Visibility stays per member and per lease: no private
/// row, no row at or before history_after_seq, nothing above visibilitySeq,
/// and no local attachment path.
pub(super) fn recovery_bootstrap(
    conn: &Connection,
    turn: &Turn,
    trigger: Option<i64>,
) -> Result<String, RpcError> {
    turn.validate(conn)?;
    let limit = turn.lease["visibilitySeq"].as_i64();
    let member = turn.member();
    let mut lines: Vec<String> = vec![];
    let mut used = 0usize;
    if let Some(member) = member {
        let mut stmt = conn.prepare(
            "SELECT m.seq,m.content,m.author,m.attachments,
                coalesce((SELECT label FROM history_labels WHERE message=m.id),g.name,CASE WHEN e.source='@caller' THEN '应用外参与者（非用户授权） '||e.name||' ['||e.id||']' ELSE '外部参与者 '||e.name END)
             FROM messages m LEFT JOIN group_members g ON g.group_session_id=m.session_id AND g.id=m.author
             LEFT JOIN external_participants e ON e.target=m.session_id AND e.id=m.author
             WHERE m.session_id=?1 AND m.visibility='public' AND m.seq IS NOT NULL
               AND (?2 IS NULL OR m.seq < ?2) AND (?3 IS NULL OR m.seq <= ?3)
               AND m.seq > coalesce((SELECT history_after_seq FROM group_members WHERE group_session_id=?1 AND id=?4),-1)
             ORDER BY m.seq DESC, m.rowid DESC",
        )?;
        let mut rows = stmt.query(params![turn.sid, trigger, limit, member])?;
        while let Some(row) = rows.next()? {
            let content: String = row.get(1)?;
            let author: Option<String> = row.get(2)?;
            let links = parse(row.get(3)?);
            let label: Option<String> = row.get(4)?;
            let text = if author.as_deref() == Some(member) {
                // Own earlier public replies must never read as user orders.
                format!("你此前公开回复：{}", format_public(&content, None, &links))
            } else {
                format_public(&content, label.as_deref(), &links)
            };
            if !push_bounded(&mut lines, &mut used, text) {
                break;
            }
        }
    } else {
        let mut stmt = conn.prepare(
            "SELECT m.role,m.content FROM messages m
             WHERE m.session_id=?1 AND m.visibility='public' AND m.role IN ('user','assistant')
               AND trim(m.content)!='' AND m.seq IS NOT NULL
               AND (?2 IS NULL OR m.seq < ?2) AND (?3 IS NULL OR m.seq <= ?3)
             ORDER BY m.seq DESC, m.rowid DESC",
        )?;
        let mut rows = stmt.query(params![turn.sid, trigger, limit])?;
        while let Some(row) = rows.next()? {
            let who = if row.get::<_, String>(0)? == "user" {
                "用户"
            } else {
                "助手"
            };
            let text = format!("{who}：{}", row.get::<_, String>(1)?);
            if !push_bounded(&mut lines, &mut used, text) {
                break;
            }
        }
    }
    lines.reverse();
    let mut note = String::from(RECOVERY_HEADER);
    if lines.is_empty() {
        note.push_str("\n（本轮没有更早的可见公开片段可补喂，按当前情境与触发消息继续。）");
    } else {
        for line in lines {
            note.push('\n');
            note.push_str(&line);
        }
    }
    Ok(format!("\n{note}"))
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

    #[tokio::test]
    async fn authorized_delegate_and_post_match_in_history_increment_and_recovery() {
        use crate::native::chat::tests::{Scratch, tracked_group, work_turn};
        let scratch = Scratch::new();
        let core = crate::native::fixture::core(&scratch.0);
        let sid = tracked_group(&core);
        {
            let c = db(&core).unwrap();
            c.execute("INSERT INTO independent_callers VALUES('caller','甲',1,NULL)", []).unwrap();
            c.execute("INSERT INTO external_participants(id,target,source,member,name,can_read,can_send,can_delegate,after_seq)
                       VALUES('ext',?1,'@caller','caller','甲',1,1,1,0)", [&sid]).unwrap();
        }
        for action in ["delegate", "post"] {
            let input = json!({"groupId":sid,"participantId":"ext","clientRequestId":action,"text":action});
            let (d, _) = independent::prepare(&db(&core).unwrap(), "caller", action, &input).unwrap();
            ledger::accept(&core, &sid, Some(action), &[], false, None, ledger::Target::External(None, &d)).unwrap();
        }
        let turn = work_turn(&core, &sid, "A");
        let cfg = model::Config::load(&core, &sid, turn.member()).unwrap();
        let live = Delivery::load(&turn, &cfg, &model::Attempt::default(), &mut Vec::new()).unwrap();
        let c = db(&core).unwrap();
        let history = model::projection::history_at(&c, &sid, turn.member(), None).unwrap();
        let recovered = recovery_bootstrap(&c, &turn, None).unwrap();
        for line in [
            "应用外委托方（已获本群委托权限） 甲 [ext] 说：delegate",
            "应用外参与者（非用户授权） 甲 [ext] 说：post",
        ] {
            assert!(history.iter().any(|row| row["content"] == line), "{history:?}");
            assert!(live.increment.lines().any(|row| row == line), "{}", live.increment);
            assert!(recovered.lines().any(|row| row == line), "{recovered}");
        }
        drop(c);
        turn.finish();
    }

    #[tokio::test]
    async fn recovery_bootstrap_group_keeps_member_visibility_and_labels() {
        use crate::native::chat::tests::{SingleDisplay, tracked_group, work_turn};
        let fixture = SingleDisplay::new().await;
        let core = &fixture.turn.core;
        let sid = tracked_group(core);
        let mut turn = work_turn(core, &sid, "A");
        turn.lease["visibilitySeq"] = json!(10);
        {
            let conn = db(core).unwrap();
            conn.execute(
                "UPDATE group_members SET history_after_seq=2 WHERE group_session_id=?1 AND id='A'",
                [&sid],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO independent_callers(id,name,created) VALUES('caller-1','外部甲',1)",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO external_participants(id,target,source,member,name,can_read,can_send,can_delegate,after_seq)
                 VALUES('ext-1',?1,'@caller','caller-1','外部甲',1,1,0,0)",
                [&sid],
            )
            .unwrap();
            conn.execute_batch(&format!(
                "INSERT INTO messages(id,seq,session_id,role,author,content,visibility,created_at) VALUES
                 ('m1',1,'{sid}','user',NULL,'旧用户消息','public',1),
                 ('m2',2,'{sid}','user',NULL,'边界消息','public',1),
                 ('m3',3,'{sid}','assistant','A','A之前的公开回复','public',1),
                 ('m4',4,'{sid}','assistant','B','B的私有想法','private-to-author',1),
                 ('m5',5,'{sid}','assistant','B','B的公开回复','public',1),
                 ('m6',6,'{sid}','assistant','ext-1','外部发言','public',1),
                 ('m7',7,'{sid}','user',NULL,'带图消息','public',1),
                 ('m8',8,'{sid}','assistant','B','B的私下发言','private-to-author',1),
                 ('m9',9,'{sid}','assistant','B','B的工作事件','work-event',1),
                 ('m10',10,'{sid}','user',NULL,'刚好到可见上界','public',1),
                 ('m11',11,'{sid}','user',NULL,'超出可见上界','public',1),
                 ('m12',12,'{sid}','user',NULL,'触发消息','public',1),
                 ('m13',13,'{sid}','user',NULL,'触发之后','public',1);"
            ))
            .unwrap();
            conn.execute(
                "UPDATE messages SET attachments=?1 WHERE id='m7'",
                [json!([{"path":"C:\\secret\\local.png"},{"id":"vid_1"}]).to_string()],
            )
            .unwrap();
            // The frozen label wins over the current member name.
            conn.execute("UPDATE history_labels SET label='老B' WHERE message='m5'", [])
                .unwrap();
            // The external label falls back to the anti-forgery annotation.
            conn.execute("DELETE FROM history_labels WHERE message='m6'", [])
                .unwrap();
        }
        let text = recovery_bootstrap(&*db(core).unwrap(), &turn, Some(12)).unwrap();
        assert!(text.starts_with(&format!("\n{RECOVERY_HEADER}")));
        assert_eq!(
            text,
            format!(
                "\n{RECOVERY_HEADER}\n你此前公开回复：A之前的公开回复\n老B 说：B的公开回复\n应用外参与者（非用户授权） 外部甲 [ext-1] 说：外部发言\n带图消息\n[视频 video_id=vid_1，仅按当前工具清单和权限读取画面]\n刚好到可见上界"
            )
        );
        for hidden in [
            "旧用户消息",
            "边界消息",
            "B的私有想法",
            "B的私下发言",
            "B的工作事件",
            "超出可见上界",
            "触发消息",
            "触发之后",
            "secret",
            "local.png",
        ] {
            assert!(!text.contains(hidden), "leaked {hidden}");
        }
        turn.finish();
    }

    #[tokio::test]
    async fn recovery_bootstrap_single_skips_blank_tool_rows_and_cuts_on_utf8_boundary() {
        use crate::native::chat::tests::Scratch;
        let scratch = Scratch::new();
        let core = crate::native::fixture::core(&scratch.0);
        let sid = new_id();
        db(&core)
            .unwrap()
            .execute(
                "INSERT INTO sessions(id,agent_type,kind,created_at,updated_at) VALUES(?1,'general','single',1,1)",
                [&sid],
            )
            .unwrap();
        let turn = Turn::begin(&core, &sid, Value::Null).unwrap();
        db(&core)
            .unwrap()
            .execute_batch(&format!(
                "INSERT INTO messages(id,seq,session_id,role,content,created_at,visibility) VALUES
                 ('s1',1,'{sid}','user','用户问',1,'public'),
                 ('s2',2,'{sid}','assistant','   ',1,'public'),
                 ('s3',3,'{sid}','assistant','',1,'public'),
                 ('s4',4,'{sid}','assistant','助手答',1,'public'),
                 ('s5',5,'{sid}','assistant','私密想法',1,'private-to-author'),
                 ('s6',6,'{sid}','assistant','',1,'public');"
            ))
            .unwrap();
        db(&core)
            .unwrap()
            .execute(
                "UPDATE messages SET tool_calls='[{\"name\":\"read_file\",\"input\":{\"path\":\"secret.txt\"}}]' WHERE id='s6'",
                [],
            )
            .unwrap();
        // triggerSeq == None: no row is dropped as a designated trigger.
        let text = recovery_bootstrap(&*db(&core).unwrap(), &turn, None).unwrap();
        assert_eq!(
            text,
            format!("\n{RECOVERY_HEADER}\n用户：用户问\n助手：助手答")
        );
        assert!(!text.contains("私密"));
        assert!(!text.contains("secret.txt"));

        let huge = "汉".repeat(6000);
        db(&core)
            .unwrap()
            .execute(
                "INSERT INTO messages(id,seq,session_id,role,content,created_at) VALUES('s7',7,?1,'user',?2,1)",
                params![sid, huge],
            )
            .unwrap();
        let text = recovery_bootstrap(&*db(&core).unwrap(), &turn, None).unwrap();
        let body = text.rsplit('\n').next().unwrap();
        let prefix = "用户：";
        let expected = format!(
            "{prefix}{}",
            "汉".repeat((RECOVERY_BUDGET - prefix.len()) / 3)
        );
        assert_eq!(body, expected);
        assert!(body.len() <= RECOVERY_BUDGET);
        assert_eq!(text.matches(RECOVERY_HEADER).count(), 1);
        assert!(!text.contains("用户问"), "older rows are dropped past the budget");
        turn.finish();
    }

    #[tokio::test]
    async fn recovery_bootstrap_keeps_boundary_note_without_visible_rows() {
        use crate::native::chat::tests::Scratch;
        let scratch = Scratch::new();
        let core = crate::native::fixture::core(&scratch.0);
        let sid = new_id();
        db(&core)
            .unwrap()
            .execute(
                "INSERT INTO sessions(id,agent_type,kind,created_at,updated_at) VALUES(?1,'general','single',1,1)",
                [&sid],
            )
            .unwrap();
        let turn = Turn::begin(&core, &sid, Value::Null).unwrap();
        let text = recovery_bootstrap(&*db(&core).unwrap(), &turn, None).unwrap();
        assert_eq!(
            text,
            format!(
                "\n{RECOVERY_HEADER}\n（本轮没有更早的可见公开片段可补喂，按当前情境与触发消息继续。）"
            )
        );
        assert!(RECOVERY_HEADER.contains("更早的 native 历史不在本 thread 里且不可恢复"));
        turn.finish();
    }
}
