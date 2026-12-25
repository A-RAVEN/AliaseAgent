//! Work receipts are separate from grant decisions. No tool bodies, arguments
//! or user-controlled success messages enter the review projection.
use super::*;

pub(super) fn schema() -> Value {
    json!({"type":"array","description":"可指定实际操作和目标。服务连接用 mcp_register 和服务名，服务文件读取用 mcp__服务名__read_text_file 和文件路径，服务名替换为实际名称。纯文字省略。",
      "items":{"type":"object","properties":{"tool":{"type":"string"},"target":{"type":"string","description":"指定的文件路径、服务名称或资源编号"}},
      "required":["tool"],"additionalProperties":false}})
}

fn control(name: &str) -> bool {
    matches!(
        name,
        "group_work"
            | "group_send"
            | "group_react"
            | "group_route"
            | "group_read"
            | "claim_work"
            | "get_current_time"
            | "mcp_list"
            | "video_status"
            | "job_status"
            | "job_output"
            | "read_spill"
    )
}

fn kind(name: &str) -> &str {
    match name {
        "mcp_register_stdio" | "mcp_register_http" => "mcp_register",
        _ => name,
    }
}

fn label(tool: &str) -> &'static str {
    match tool {
        "read_file" => "文件读取",
        "write_file" | "edit_file" => "文件修改",
        "mcp_register" => "服务连接",
        "mcp_save_disabled" => "保存禁用配置",
        "mcp_unregister" => "服务移除",
        "run_command" => "命令执行",
        "generate_image" | "generate_video" | "audio_export" | "music_midi" => "媒体生成",
        t if t.starts_with("mcp__") => "服务工具调用",
        _ => "工具操作",
    }
}

// Never infer file identity across services. These are public tool names
// for successful, current read_text_file receipts in this execution only.
fn missing_label(tool: &str, reads: &BTreeSet<&str>) -> &'static str {
    if tool.starts_with("mcp__")
        && tool.ends_with("__read_text_file")
        && !reads.is_empty()
        && !reads.contains(tool)
    {
        "指定服务的文件读取（已有读取来自其他服务，请群主核对派工目标）"
    } else {
        label(tool)
    }
}

fn key(tool: &str, target: &str) -> String {
    let path =
        matches!(tool, "read_file" | "edit_file" | "write_file") || tool.starts_with("mcp__");
    let value = if path && cfg!(windows) {
        target.replace('\\', "/")
    } else {
        target.to_owned()
    };
    digest(&json!([tool, value]))
}

pub(super) fn publish(c: &Connection, id: &str, task: &Value) -> Result<(), RpcError> {
    let mut goals = Vec::new();
    if let Some(raw) = task.get("requiredResults") {
        // Existing verification ties service calls to a registration in
        // this work only. Do not infer dependencies across separate jobs.
        let registrations=raw.as_array().into_iter().flatten().filter(|g|
            g["tool"].as_str().is_some_and(|t|kind(t)=="mcp_register")).collect::<Vec<_>>();
        for (index, g) in raw
            .as_array()
            .ok_or_else(|| invalid("requiredResults 必须是数组"))?.iter().enumerate()
        {
            let bad = |msg: &str| invalid(format!("requiredResults[{index}].tool {msg}"));
            let name = g["tool"].as_str().ok_or_else(||bad("请填写实际工具名"))?;
            if name.starts_with("mcp__") && !registrations.is_empty() && registrations.iter().all(|r|
                r["target"].as_str().is_some_and(|s| !name.starts_with(&format!("mcp__{s}__")))) {
                return Err(bad("须使用本项实际注册的服务名组成 mcp__服务名__工具名，才能核对同一次接入。"));
            }
            if matches!(name,"read_text_file" | "read_multiple_files" | "read_media_file") {
                return Err(bad("请用服务公开名 mcp__服务名__工具名，不能只写服务内部名称。"));
            }
            if name.trim().is_empty()
                || (control(name) && !(name == "group_work" && g["target"] == "text"))
                || g.as_object()
                    .unwrap()
                    .keys()
                    .any(|k| !matches!(k.as_str(), "tool" | "target"))
            {
                return Err(bad("请指定实际业务工具。不能用群管理动作证明操作完成，服务连接请用 mcp_register 和服务名。"));
            }
            // A formal text submission is a delivery requirement, never an operation.
            let tool = if name == "group_work" {
                "text"
            } else {
                kind(name)
            };
            let target = if tool == "text" {
                if g.get("target").is_some() && g["target"] != "text" {
                    return Err(invalid("文字交付不接受其他目标"));
                }
                None
            } else if g.get("target").is_some() {
                let t = required(g, "target")?;
                if t.trim().is_empty() {
                    return Err(invalid("工作目标不能为空"));
                }
                Some(key(
                    if tool == "mcp_save_disabled" {
                        "mcp_register"
                    } else {
                        tool
                    },
                    t,
                ))
            } else {
                None
            };
            let goal = json!({"tool":tool,"target":target});
            if !goals.contains(&goal) {
                goals.push(goal);
            }
        }
    }
    c.execute(
        "INSERT INTO work_goals(work,goals) VALUES(?,?)",
        params![id, json!(goals).to_string()],
    )?;
    Ok(())
}

pub(super) fn start(
    c: &Connection,
    turn: &Turn,
    call: &Value,
    seq: i64,
    source: Option<&str>,
    failed: bool,
) -> Result<(), RpcError> {
    let tool = kind(required(call, "name")?);
    if control(tool) {
        return Ok(());
    }
    let args = &call["input"];
    let field = match tool {
        "mcp_register" | "mcp_unregister" => Some("name"),
        "read_file" | "write_file" | "edit_file" => Some("path"),
        t if t.starts_with("mcp__") => Some("path"),
        _ => None,
    };
    let target = field
        .and_then(|f| args[f].as_str())
        .or_else(|| {
            ["video_id", "audio_id", "attachment_id"]
                .iter()
                .find_map(|k| args[*k].as_str())
        })
        .filter(|t| !t.is_empty())
        .map(|t| key(tool, t))
        .unwrap_or_else(|| digest(&json!([tool, args])));
    let target = if tool == "mcp_register"
        && args["name"].as_str().is_none_or(|v| {
            v.is_empty()
                || v.len() > 32
                || !v
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
        }) {
        String::new()
    } else {
        target
    };
    let batch = turn.response_id.clone().unwrap_or_else(new_id);
    c.execute(
        "INSERT INTO work_proofs(audit,kind,target,source,batch,outcome) VALUES(?,?,?,?,?,?)",
        params![
            seq,
            tool,
            target,
            source.unwrap_or_default(),
            batch,
            if failed { "failed" } else { "pending" }
        ],
    )?;
    Ok(())
}

pub(in crate::native::chat) fn refused(turn: &Turn, calls: &[Value]) -> Result<(), RpcError> {
    let (Some(member), Some(exec)) = (turn.member(), turn.work_execution.as_deref()) else {
        return Ok(());
    };
    let mut c = db(&turn.core)?;
    let tx = c.transaction()?;
    let Some((id, current)) = active(&tx, turn, member)? else {
        return Ok(());
    };
    if current != exec {
        return Ok(());
    }
    for call in calls {
        let Some(tool) = call["name"].as_str() else {
            continue;
        };
        if control(tool) {
            continue;
        }
        tx.execute(
            "INSERT INTO work_audit(sid,member,run,call_id,tool,work,execution,policy,decision,at)
            VALUES(?,?,?,?,?,?,?,'preflight','not_executed',?)",
            params![
                turn.sid,
                member,
                turn.run_id,
                call["id"].as_str().unwrap_or(""),
                tool,
                id,
                exec,
                now_ms()
            ],
        )?;
        start(&tx, turn, call, tx.last_insert_rowid(), None, true)?;
    }
    tx.commit()?;
    Ok(())
}

fn produces_media(name: &str) -> bool {
    matches!(
        name,
        "generate_image" | "generate_video" | "music_midi" | "audio_export"
    )
}

pub(in crate::native::chat) fn artifact<'a>(name: &str, result: &'a RpcResult) -> Option<&'a str> {
    let row = result.as_ref().ok()?;
    match name {
        "generate_image" => row["attachment_id"].as_str(),
        "generate_video" => row["video_id"].as_str().or_else(|| row["video"].as_str()),
        "music_midi" | "audio_export" => row["audioRead"]["attachmentId"]
            .as_str()
            .or_else(|| row["attachmentId"].as_str()),
        _ => None,
    }
    .filter(|s| !s.is_empty())
}

pub(in crate::native::chat) fn outcome(name: &str, result: &RpcResult) -> &'static str {
    let Ok(v) = result else {
        return if name == "generate_video" {
            "unknown"
        } else {
            "failed"
        };
    };
    if name == "generate_video" {
        return match v["status"].as_str() {
            Some("ready") if v["ok"] != false && artifact(name, result).is_some() => "ok",
            Some("failed" | "cancelled") => "failed",
            None if v["ok"] == false && v["unknown"] != true => "failed",
            _ => "unknown",
        };
    }
    if name == "read_file"
        && v["ok"] == false
        && v["error"]
            .as_str()
            .is_some_and(|s| s.starts_with("File not found:"))
    {
        return "file_missing";
    }
    if v["unknown"] == true || v["status"] == "unknown" {
        return "unknown";
    }
    if kind(name) == "mcp_register" && v["saved"] == false {
        return "invalid_config";
    }
    if kind(name) == "mcp_register" && v["state"] == "failed" && v["ok"] == true {
        return "connection_failed";
    }
    if v["ok"] == false || !v["error"].is_null() || v["isError"] == true || v["cancelled"] == true {
        return "failed";
    }
    if produces_media(name) && artifact(name, result).is_none() {
        return "failed";
    }
    if kind(name) == "mcp_register" {
        return match v["state"].as_str() {
            Some("connected") if v["tools"].is_array() => "ok",
            Some("disabled") => "disabled",
            _ => "failed",
        };
    }
    if v["status"] == "accepted" || v["status"] == "running" {
        return "unknown";
    }
    "ok"
}

#[derive(Debug)]
struct Proof {
    seq: i64,
    tool: String,
    target: String,
    source: String,
    batch: String,
    state: String,
    generation: Option<String>,
    artifact: Option<String>,
}

fn receipts(c: &Connection, job: &Value) -> Result<Vec<Proof>, RpcError> {
    let mut q=c.prepare("SELECT a.seq,p.kind,p.target,p.source,p.batch,p.outcome,p.generation,p.artifact
      FROM work_audit a JOIN work_proofs p ON p.audit=a.seq WHERE a.work=? AND a.execution=? AND a.member=? ORDER BY a.seq")?;
    Ok(q.query_map(
        params![
            job["id"].as_str(),
            job["executionId"].as_str(),
            job["runner"].as_str()
        ],
        |r| {
            Ok(Proof {
                seq: r.get(0)?,
                tool: r.get(1)?,
                target: r.get(2)?,
                source: r.get(3)?,
                batch: r.get(4)?,
                state: r.get(5)?,
                generation: r.get(6)?,
                artifact: r.get(7)?,
            })
        },
    )?
    .collect::<rusqlite::Result<_>>()?)
}

fn goals(c: &Connection, job: &Value) -> Result<Option<Vec<Value>>, RpcError> {
    let raw: Option<String> = c
        .query_row(
            "SELECT goals FROM work_goals WHERE work=?",
            [job["id"].as_str()],
            |r| r.get(0),
        )
        .optional()?;
    Ok(raw.map(|v| serde_json::from_str(&v)).transpose()?)
}

fn matches_goal(p: &Proof, g: &Value) -> bool {
    (g["tool"] == p.tool || (g["tool"] == "mcp_save_disabled" && p.tool == "mcp_register"))
        && (g["target"].is_null() || g["target"] == p.target)
}

fn recovered(rows: &[Proof], p: &Proof) -> bool {
    rows.iter().any(|later| {
        later.seq > p.seq
            && later.batch != p.batch
            && later.tool == p.tool
            && later.target == p.target
            && (p.source == later.source || p.source.is_empty())
            && (later.state == "ok"
                || (p.tool == "mcp_register"
                    && matches!(p.state.as_str(), "ok" | "disabled")
                    && later.state == "disabled"))
    })
}

fn project(c: &Connection, sid: &str, job: &Value) -> Result<(String, Value), RpcError> {
    let rows = receipts(c, job)?;
    let goals = goals(c, job)?;
    let mut missing = BTreeSet::new();
    let mut verified = BTreeSet::new();
    let mut restored = false;
    let mut missing_file = false;
    let mut state = Vec::new();
    let mut services = Vec::new();
    let mut current = BTreeSet::new();
    let mut reads = BTreeSet::new();
    let required = goals.as_deref().unwrap_or_default();
    if goals.is_none() {
        missing.insert("历史执行依据");
    }
    for p in &rows {
        state.push(json!([p.seq, p.state, p.generation, p.artifact]));
        let service = p.tool == "mcp_register" || p.tool.starts_with("mcp__");
        let read = p.tool.starts_with("mcp__")
            && crate::native::mcp::file_read(&p.tool, p.generation.as_deref());
        let effect = if read {
            "服务文件读取"
        } else {
            label(&p.tool)
        };
        if service {
            services.push(json!({"audit":p.seq,"generation":p.generation,"operation":effect,"outcome":p.state}));
        }
        let relevant = required.is_empty() || required.iter().any(|g| matches_goal(p, g));
        match p.state.as_str() {
            "ok" | "disabled" => {
                if let Some(id) = p.artifact.as_deref() {
                    let shared:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM messages m JOIN json_each(m.attachments) j
                        WHERE m.session_id=? AND m.author=? AND m.visibility='public' AND json_extract(j.value,'$.id')=?)",
                        params![sid,job["runner"].as_str(),id],|r|r.get(0))?;
                    if !shared {
                        missing.insert("成品尚未交付");
                    }
                }
                if p.tool == "mcp_register" || p.tool.starts_with("mcp__") {
                    let removed = rows.iter().any(|q| {
                        q.seq > p.seq
                            && q.tool == "mcp_unregister"
                            && q.state == "ok"
                            && p.generation.is_some()
                            && q.generation == p.generation
                    });
                    let retired = removed && required.is_empty();
                    if !retired && !crate::native::mcp::proof_live(
                        &p.tool, &p.source, p.generation.as_deref(), p.state == "disabled",
                    ) {
                        if !recovered(&rows, p) {
                            missing.insert("当前服务版本");
                        }
                        // Keep the old receipt for audit only. A later success can
                        // replace an attempt, but cannot validate its old state.
                        continue;
                    }
                }
                current.insert(p.seq);
                if read && p.state == "ok" {
                    reads.insert(p.tool.as_str());
                }
                verified.insert(if p.state == "disabled" {
                    "已保存禁用配置"
                } else {
                    effect
                });
            }
            "invalid_config"
                if {
                    let mut goals = required.iter().filter(|g| {
                        g["tool"] == "mcp_register" || g["tool"] == "mcp_save_disabled"
                    });
                    goals.next().is_some_and(|g| {
                        g["target"].is_string()
                            && (p.target.is_empty() || matches_goal(p, g))
                            && goals.next().is_none()
                            && rows.iter().any(|ok| {
                                ok.seq > p.seq
                                    && ok.batch != p.batch
                                    && matches_goal(ok, g)
                                    && if g["tool"] == "mcp_save_disabled" {
                                        ok.state == "disabled"
                                    } else {
                                        ok.state == "ok"
                                    }
                            })
                    })
                } =>
            {
                restored = true
            }
            "failed" | "file_missing" | "invalid_config" | "connection_failed"
                if recovered(&rows, p) =>
            {
                restored = true
            }
            "connection_failed" => {
                verified.insert("已保存配置");
                missing.insert("服务连接");
            }
            "file_missing" => {
                missing_file = true;
                missing.insert(effect);
            }
            "failed"
                if !relevant
                    && matches!(
                        p.tool.as_str(),
                        "list_dir" | "glob_file" | "grep_file" | "web_search"
                    ) => {}
            "unknown" => {
                missing.insert("结果尚未核实");
            }
            _ => {
                missing.insert(effect);
            }
        }
    }
    for goal in required {
        if goal["tool"] == "text" {
            let linked = match handoff::latest(c, sid, super::required(job, "id")?)? {
                Some((seq, event))
                    if event["action"] == "submit" && event["runner"] == job["runner"] =>
                {
                    c.query_row(
                        "SELECT EXISTS(SELECT 1 FROM group_task_evidence e
                         JOIN messages m ON e.group_id=m.session_id AND m.seq=CAST(e.ref AS INTEGER)
                         WHERE e.group_id=? AND e.kind='publicMessages' AND m.author=?
                         AND m.visibility='public' AND length(trim(m.content))>0
                         AND json_extract(e.detail,'$.source')='submit'
                         AND json_extract(e.detail,'$.workSeq')=?)",
                        params![sid, job["runner"].as_str(), seq],
                        |r| r.get::<_, bool>(0),
                    )?
                }
                _ => false,
            };
            if !linked {
                missing.insert("文字成果尚未交付");
            }
            continue;
        }
        if !rows.iter().any(|r| {
            if !current.contains(&r.seq) || !matches_goal(r, goal) {
                return false;
            }
            if goal["tool"] == "mcp_save_disabled" {
                return r.state == "disabled";
            }
            if r.state != "ok" {
                return false;
            }
            if r.tool.starts_with("mcp__") && required.iter().any(|g| g["tool"] == "mcp_register") {
                return r.generation.is_some()
                    && rows.iter().any(|registration| {
                        registration.tool == "mcp_register"
                            && current.contains(&registration.seq)
                            && registration.state == "ok"
                            && registration.seq < r.seq
                            && registration.batch != r.batch
                            && registration.generation == r.generation
                            && required.iter().any(|g| {
                                g["tool"] == "mcp_register" && matches_goal(registration, g)
                            })
                    });
            }
            true
        }) {
            missing.insert(missing_label(goal["tool"].as_str().unwrap_or_default(), &reads));
        }
    }
    let joined = |values: &BTreeSet<&str>| values.iter().copied().collect::<Vec<_>>().join("、");
    let mut parts = Vec::new();
    if !verified.is_empty() {
        parts.push(format!("已有回执：{}", joined(&verified)))
    }
    if verified.contains("服务连接") && !verified.contains("服务文件读取") {
        parts.push("未核实服务文件读取".into());
    }
    if restored {
        parts.push("先前失败已恢复".into())
    }
    if !missing.is_empty() {
        parts.push(format!("尚缺依据：{}", joined(&missing)))
    }
    if parts.is_empty() {
        parts.push("仅文字交付，未核实外部操作".into())
    }
    Ok((
        digest(&json!([goals, state])),
        json!({"serviceReceipts":services,"pendingMedia":missing.contains("成品尚未交付"),"fileMissing":missing_file,"ready":missing.is_empty(),"summary":parts.join("。"),"successful":verified,"missing":missing,"recovered":restored}),
    ))
}

pub(super) fn check(
    c: &Connection,
    sid: &str,
    job: &Value,
    action: &str,
    input: &Value,
) -> Result<(), RpcError> {
    let exec = required(job, "executionId")?;
    let (fingerprint, v) = project(c, sid, job)?;
    // Formal workers release their grant before using the speech control
    // that delivers generated attachments. A private file is never a receipt.
    let awaiting_delivery = action == "submit"
        && v["missing"].as_array().is_some_and(|missing| {
            missing.iter().all(|item| match item.as_str() {
                Some("文字成果尚未交付") => input["message"]
                    .as_str()
                    .is_some_and(|s| !s.trim().is_empty()),
                Some("成品尚未交付") => true,
                _ => false,
            })
        })
        && receipts(c, job)?
            .iter()
            .filter(|r| r.artifact.is_some())
            .all(|r| produces_media(&r.tool));
    if v["ready"] != true && !awaiting_delivery {
        return Err(invalid(format!(
            "work_evidence_missing: {}。请补齐结果、退回或报告失败。",
            v["summary"].as_str().unwrap_or_default()
        )));
    }
    if action == "submit" {
        c.execute(
            "INSERT INTO work_reviews(execution,sid,proof,summary) VALUES(?,?,?,?)",
            params![exec, sid, fingerprint, v.to_string()],
        )?;
    } else if !c.query_row(
        "SELECT EXISTS(SELECT 1 FROM work_reviews WHERE execution=? AND sid=? AND proof=?)",
        params![exec, sid, fingerprint],
        |r| r.get::<_, bool>(0),
    )? {
        return Err(invalid(
            "work_version_changed: 交付依据已变化，请退回或报告失败",
        ));
    }
    if action == "confirm" {
        c.execute(
            "UPDATE work_reviews SET summary=? WHERE execution=? AND sid=?",
            params![v.to_string(), exec, sid],
        )?;
    }
    Ok(())
}

pub(super) fn decorate(c: &Connection, sid: &str, job: &mut Value) -> Result<(), RpcError> {
    if job["executionId"].is_null() {
        return Ok(());
    }
    if job["state"] == "done" {
        if let Some(raw) = c
            .query_row(
                "SELECT summary FROM work_reviews WHERE execution=? AND sid=?",
                params![job["executionId"].as_str(), sid],
                |r| r.get::<_, String>(0),
            )
            .optional()?
        {
            job["verification"] = serde_json::from_str(&raw)?;
        }
    } else {
        job["verification"] = project(c, sid, job)?.1;
    }
    Ok(())
}

pub(super) fn remember(turn: &Turn, jobs: &Value) {
    let mut seen = turn.review_versions.lock().unwrap();
    *seen = Some(
        jobs.as_array()
            .into_iter()
            .flatten()
            .filter(|j| j["state"] == "submitted")
            .filter_map(|j| {
                Some((
                    j["id"].as_str()?.to_owned(),
                    (j["updatedAt"].as_i64()?, j["verification"].clone()),
                ))
            })
            .collect(),
    );
}

#[cfg(test)]
mod dispatch_diagnostics {
    use super::*;

    #[test]
    fn dispatch_different_service_is_not_a_missing_call_or_a_verified_file() {
        let expected = "mcp__filesystem__read_text_file";
        let actual = "mcp__post25d__read_text_file";
        let path = "E:/Projects/AliasAgent/build/work-check/post25d/delivery.txt";
        let goal = json!({"tool":expected, "target":key(expected, path)});
        let receipt = |tool: &str, path: &str| Proof {
            seq: 1,
            tool: tool.into(),
            target: key(tool, path),
            source: String::new(),
            batch: String::new(),
            state: "ok".into(),
            generation: Some("g".into()),
            artifact: None,
        };
        assert!(!matches_goal(&receipt(actual, path), &goal));
        assert!(!matches_goal(&receipt(expected, "other.txt"), &goal));
        assert!(matches_goal(&receipt(expected, path), &goal));
        let other = BTreeSet::from([actual]);
        let message = missing_label(expected, &other);
        assert!(message.contains("来自其他服务"));
        assert!(!message.contains("post25d") && !message.contains(path));
        assert_eq!(missing_label(expected, &BTreeSet::new()), label(expected));
        assert_eq!(missing_label(expected, &BTreeSet::from([actual, expected])), label(expected));
        assert_eq!(missing_label("mcp__filesystem__list_directory", &other), "服务工具调用");
        assert_eq!(missing_label("mcp__a__b__read_text_file", &other), message);
    }
}
