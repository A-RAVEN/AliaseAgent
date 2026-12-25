//! Work receipts are separate from grant decisions. No tool bodies, arguments
//! or user-controlled success messages enter the review projection.
use super::*;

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
            | "job_list"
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
        "grep_file" => "内容检索",
        "glob_file" => "文件查找",
        "list_dir" => "目录查看",
        "web_search" => "网页搜索",
        "read_audio" | "audio_overview" | "read_audio_section" => "音频读取",
        "read_video" | "video_overview" | "read_video_frames" => "视频读取",
        "write_file" | "edit_file" => "文件修改",
        "mcp_register" => "服务连接",
        "service_read" => "指定服务的文件读取",
        "mcp_save_disabled" => "保存禁用配置",
        "mcp_unregister" => "服务移除",
        "run_command" => "命令执行",
        "generate_image" | "generate_video" | "audio_export" | "music_midi" => "媒体生成",
        t if t.starts_with("mcp__") => "服务工具调用",
        _ => "工具操作",
    }
}

// Never infer file identity across services. These are public tool names
// for successful, current resource receipts in this execution only.
fn missing_label(tool: &str, reads: &BTreeSet<&str>) -> &'static str {
    if let Some(expected) = crate::native::mcp::read_source(tool) {
        let sources: Vec<_> = reads
            .iter()
            .filter_map(|name| crate::native::mcp::read_source(name))
            .collect();
        if !sources.is_empty() && sources.iter().all(|source| source != &expected) {
            return "指定服务的文件读取（已有读取来自其他服务，请群主核对派工目标）";
        }
    }
    label(tool)
}

pub(super) fn auxiliary(name: &str) -> bool {
    matches!(name, "list_dir" | "glob_file" | "grep_file" | "web_search")
}

// Only bind fields with a resource contract. Arbitrary arguments are not a resource.
fn resource_fields(tool: &str) -> &'static [&'static str] {
    match tool {
        "mcp_register" | "mcp_save_disabled" | "mcp_unregister" => &["name"],
        "read_file" | "write_file" | "edit_file" | "list_dir" => &["path"],
        "grep_file" | "glob_file" => &["root"],
        "web_search" => &["query"],
        "web_fetch" | "browser_navigate" => &["url"],
        "read_context_source" => &["sourceRef"],
        "read_image" => &["attachment_id", "path"],
        "read_video" | "video_overview" | "read_video_frames" => &["video_id", "path"],
        "audio_overview" | "read_audio_section" | "read_audio" | "music_overview"
        | "read_music_section" | "compare_music" | "music_notes" | "music_parts" | "audio_edit"
        | "audio_preview" | "audio_export" | "music_midi" => {
            &["audio_id", "video_id", "attachment_id", "path"]
        }
        t if t.starts_with("mcp__") => &["path", "uri", "filePath"],
        _ => &[],
    }
}

fn identity(tool: &str, args: &Value) -> (String, String) {
    let mut defaults;
    let args = if matches!(tool, "glob_file" | "grep_file")
        && args.is_object()
        && args.get("root").is_none()
    {
        defaults = args.clone();
        defaults["root"] = json!(".");
        &defaults
    } else {
        args
    };
    let mut fields = resource_fields(tool)
        .iter()
        .filter_map(|k| args[*k].as_str().filter(|v| !v.trim().is_empty()));
    let resource = fields.next();
    let target = match (resource, fields.next()) {
        (Some(v), None) => key(tool, v),
        _ => digest(&json!([tool, args])),
    };
    // Same path is not sufficient for recovery when the operation has a
    // revision, range, query or payload. Registration can correct bad settings.
    let mut canonical = args.clone();
    if let Some(value) = resource
        && let Some(obj) = canonical.as_object_mut()
    {
        for field in resource_fields(tool) {
            if obj.get(*field).and_then(Value::as_str) == Some(value) {
                obj.insert(field.to_string(), json!(target));
            }
        }
    }
    let operation = if matches!(tool, "mcp_register" | "mcp_unregister") {
        target.clone()
    } else {
        digest(&json!([1, tool, canonical]))
    };
    (target, operation)
}

pub(super) fn key(tool: &str, target: &str) -> String {
    let path = !tool.starts_with("mcp__")
        && resource_fields(tool)
            .iter()
            .any(|k| matches!(*k, "root" | "path"));
    let value = if path && !target.contains("://") {
        let normalized = normalize_local(std::path::Path::new(target));
        let value = normalized.to_string_lossy();
        if value.is_empty() {
            ".".to_owned()
        } else if cfg!(windows) {
            value.replace('\\', "/")
        } else {
            value.into_owned()
        }
    } else {
        target.to_owned()
    };
    digest(&json!([tool, value]))
}

fn normalize_local(path: &std::path::Path) -> std::path::PathBuf {
    use std::path::Component;
    let mut full = std::path::PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir if full.file_name().is_some() => {
                full.pop();
            }
            Component::ParentDir if full.has_root() => {}
            _ => full.push(part.as_os_str()),
        }
    }
    full
}

// Store only digests. A successful local read covers its own file and
// containing directories. Never infer that a remote URI is a local file.
fn sources(c: &Connection, t: &Turn, name: &str, input: &Value) -> Result<String, RpcError> {
    let path = match name {
        "list_dir" | "read_file" | "read_image" | "read_video" | "video_overview"
        | "read_video_frames" => input["path"].as_str(),
        "grep_file" | "glob_file" => Some(input["root"].as_str().unwrap_or(".")),
        _ => None,
    };
    let Some(path) = path else {
        return Ok(String::new());
    };
    let base: Option<String> =
        c.query_row("SELECT workspace FROM sessions WHERE id=?", [&t.sid], |r| {
            r.get(0)
        })?;
    let base = base
        .filter(|v| !v.is_empty())
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            if t.core.profile == "daily" {
                std::env::var_os("USERPROFILE")
                    .map(std::path::PathBuf::from)
                    .unwrap_or_default()
            } else {
                t.core.root.join("workspace")
            }
        });
    let full = normalize_local(&base.join(path));
    Ok(full
        .ancestors()
        .map(|p| {
            digest(&json!(
                p.components()
                    .collect::<std::path::PathBuf>()
                    .to_string_lossy()
            ))
        })
        .collect::<Vec<_>>()
        .join(","))
}

pub(super) fn binds_target(name: &str) -> bool {
    !resource_fields(kind(name)).is_empty()
}

pub(super) fn known_goal(name: &str) -> bool {
    matches!(
        name,
        "text"
            | "group_work"
            | "mcp_save_disabled"
            | "mcp_register"
            | "mcp_register_stdio"
            | "mcp_register_http"
            | "mcp_unregister"
    ) || crate::native::tools::available(name)
        || crate::native::mcp::possible_public(name)
}

pub(super) fn publish(c: &Connection, id: &str, task: &Value) -> Result<(), RpcError> {
    let goals = declared(task)?;
    c.execute(
        "INSERT INTO work_goals(work,goals) VALUES(?,?)",
        params![id, json!(goals).to_string()],
    )?;
    Ok(())
}

pub(super) fn declared(task: &Value) -> Result<Vec<Value>, RpcError> {
    let mut goals = Vec::new();
    if let Some(raw) = task.get("requiredResults") {
        let mut raw = raw.clone();
        for (index, g) in raw.as_array_mut().into_iter().flatten().enumerate() {
            if g.get("serviceName").is_some() {
                let server = required(g, "serviceName")?;
                if !crate::native::mcp::valid_server_name(server)
                    || g.as_object()
                        .unwrap()
                        .keys()
                        .any(|k| !matches!(k.as_str(), "serviceName" | "path"))
                {
                    return Err(invalid(format!(
                        "requiredResults[{index}] 仅填有效服务名及可选的读取路径"
                    )));
                }
                if g.get("path").is_none() {
                    *g = json!({"tool":"mcp_register","target":server});
                }
            }
        }
        // Existing verification ties service calls to a registration in
        // this work only. Do not infer dependencies across separate jobs.
        let registrations = raw
            .as_array()
            .into_iter()
            .flatten()
            .filter(|g| {
                g["tool"]
                    .as_str()
                    .is_some_and(|t| kind(t) == "mcp_register")
            })
            .collect::<Vec<_>>();
        for (index, g) in raw
            .as_array()
            .ok_or_else(|| invalid("requiredResults 必须是数组"))?
            .iter()
            .enumerate()
        {
            let bad = |msg: &str| invalid(format!("requiredResults[{index}].tool {msg}"));
            if let Some(server) = g["serviceName"].as_str() {
                let path = required(g, "path")?;
                if path.trim().is_empty()
                    || (!registrations.is_empty()
                        && !registrations
                            .iter()
                            .any(|r| r.get("target").is_none() || r["target"] == server))
                {
                    return Err(bad("请填本项接入的服务名和非空读取路径"));
                }
                goals.push(json!({"version":1,"tool":"service_read","server":key("mcp_register",server),"target":key("service_read",path)}));
                continue;
            }
            let name = g["tool"].as_str().ok_or_else(|| bad("请填写实际工具名"))?;
            if name.starts_with("mcp__")
                && !registrations.is_empty()
                && registrations.iter().all(|r| {
                    r["target"]
                        .as_str()
                        .is_some_and(|s| !name.starts_with(&format!("mcp__{s}__")))
                })
            {
                return Err(bad(
                    "须使用本项实际注册的服务名组成 mcp__服务名__工具名，才能核对同一次接入。",
                ));
            }
            if crate::native::mcp::raw_only(name) {
                return Err(bad(
                    "请用服务公开名 mcp__服务名__工具名，不能只写服务内部名称。",
                ));
            }
            if !known_goal(name) {
                return Err(bad(
                    "未识别此操作。接入服务请用 serviceName，读取另列 serviceName 和 path，或填写有效的公开工具名。",
                ));
            }
            if name.trim().is_empty()
                || name == "service_read"
                || (control(name) && !(name == "group_work" && g["target"] == "text"))
                || g.as_object()
                    .unwrap()
                    .keys()
                    .any(|k| !matches!(k.as_str(), "tool" | "target"))
            {
                return Err(bad(
                    "请指定实际业务工具。不能用群管理动作证明操作完成，服务连接请用 mcp_register 和服务名。",
                ));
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
                if matches!(
                    tool,
                    "mcp_register" | "mcp_unregister" | "mcp_save_disabled"
                ) && !crate::native::mcp::valid_server_name(t)
                {
                    return Err(bad("服务名须为 1 至 32 个英文字母、数字、下划线或短横线"));
                }
                if resource_fields(tool).is_empty()
                    || (tool.starts_with("mcp__")
                        && !crate::native::mcp::target_supported(tool, &registrations))
                {
                    return Err(bad(
                        "此工具不支持按资源绑定，请核对实际操作或去掉无法表达的目标",
                    ));
                }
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
            let mut goal = json!({"version":1,"tool":tool,"target":target});
            if name != tool && tool == "mcp_register" {
                goal["method"] = json!(name);
            }
            goals.push(goal);
        }
    }
    Ok(goals)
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
    let (target, operation) = identity(tool, args);
    let target = if tool == "mcp_register"
        && !args["name"]
            .as_str()
            .is_some_and(crate::native::mcp::valid_server_name)
    {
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
    c.execute(
        "INSERT INTO work_proof_identity(audit,method,operation,sources) VALUES(?,?,?,?)",
        params![
            seq,
            match call["name"].as_str() {
                Some("mcp_register") if args["url"].is_string() => "mcp_register_http",
                Some("mcp_register") if args["command"].is_string() => "mcp_register_stdio",
                Some(name) => name,
                None => unreachable!(),
            },
            operation,
            sources(c, turn, tool, args)?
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

#[derive(Debug, Clone)]
struct Proof {
    seq: i64,
    tool: String,
    target: String,
    source: String,
    batch: String,
    method: Option<String>,
    operation: Option<String>,
    skipped: bool,
    sources: String,
    state: String,
    generation: Option<String>,
    artifact: Option<String>,
    service: Value,
    reads: Vec<String>,
    requested: Option<usize>,
}

// The second namespace is never inferred from a composite tool name.
pub(super) fn read_targets(tool: &str, read: &Value) -> Value {
    let paths = || {
        read["paths"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
    };
    let tools = paths().map(|p| key(tool, p)).collect::<Vec<_>>();
    let Some(server) = read["server"].as_str() else {
        return json!(tools);
    };
    json!({"tools":tools,"server":key("mcp_register",server),
        "paths":paths().map(|p|key("service_read",p)).collect::<Vec<_>>()})
}

fn receipts(c: &Connection, job: &Value) -> Result<Vec<Proof>, RpcError> {
    let mut q=c.prepare("SELECT a.seq,p.kind,p.target,p.source,p.batch,p.outcome,p.generation,p.artifact,i.method,i.operation,a.decision,i.sources,rr.targets,rr.requested
      FROM work_audit a JOIN work_proofs p ON p.audit=a.seq
      LEFT JOIN work_proof_identity i ON i.audit=p.audit LEFT JOIN work_read_receipts rr ON rr.audit=p.audit WHERE a.work=? AND a.execution=? AND a.member=? ORDER BY a.seq")?;
    Ok(q.query_map(
        params![
            job["id"].as_str(),
            job["executionId"].as_str(),
            job["runner"].as_str()
        ],
        |r| {
            let service = r
                .get::<_, Option<String>>(12)?
                .and_then(|v| serde_json::from_str::<Value>(&v).ok())
                .unwrap_or_default();
            Ok(Proof {
                seq: r.get(0)?,
                tool: r.get(1)?,
                target: r.get(2)?,
                source: r.get(3)?,
                batch: r.get(4)?,
                state: r.get(5)?,
                generation: r.get(6)?,
                artifact: r.get(7)?,
                sources: r.get::<_, Option<String>>(11)?.unwrap_or_default(),
                reads: serde_json::from_value(service.get("tools").unwrap_or(&service).clone())
                    .unwrap_or_default(),
                service,
                requested: r.get(13)?,
                method: r.get(8)?,
                operation: r.get(9)?,
                skipped: r.get::<_, String>(10)? == "not_executed",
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
    if g["tool"] == "service_read" {
        return p.tool.starts_with("mcp__")
            && p.state == "ok"
            && !p.skipped
            && p.generation.is_some()
            && g["server"].is_string()
            && g["server"] == p.service["server"]
            && p.service["paths"]
                .as_array()
                .is_some_and(|paths| paths.contains(&g["target"]));
    }
    (g["tool"] == p.tool || (g["tool"] == "mcp_save_disabled" && p.tool == "mcp_register"))
        && (g["method"].is_null() || g["method"].as_str() == p.method.as_deref())
        && if p.tool.starts_with("mcp__") && p.state == "ok" && p.requested.is_some() {
            if let Some(target) = g["target"].as_str() {
                p.reads.iter().any(|t| t == target)
            } else {
                p.requested.is_none_or(|n| n > 0 && p.reads.len() == n)
            }
        } else {
            g["target"].is_null() || g["target"] == p.target
        }
}

fn recovered(rows: &[Proof], p: &Proof) -> bool {
    rows.iter().any(|later| {
        !later.skipped
            && later.seq > p.seq
            && later.batch != p.batch
            && later.tool == p.tool
            && later.target == p.target
            && later.operation == p.operation
            && (p.source == later.source || p.source.is_empty())
            && (later.state == "ok"
                || (p.tool == "mcp_register"
                    && matches!(p.state.as_str(), "ok" | "disabled")
                    && later.state == "disabled"))
    })
}

fn sole_registration(required: &[Value]) -> Option<&Value> {
    let mut registrations = required
        .iter()
        .filter(|g| g["tool"] == "mcp_register" || g["tool"] == "mcp_save_disabled");
    let first = registrations.next()?;
    registrations.all(|other| other == first).then_some(first)
}

// Existing submissions predate typed service receipts. Keep the original
// proof format unless the work actually has new read evidence.
fn fingerprints(goals: &Option<Vec<Value>>, rows: &[Proof]) -> (String, Option<String>) {
    let typed = rows.iter().any(|p| p.service.is_object());
    let read = rows.iter().any(|p| p.requested.is_some());
    let hash = |extended: bool| {
        let state = rows
            .iter()
            .map(|p| {
                if typed {
                    json!([
                        p.seq,
                        p.state,
                        p.generation,
                        p.artifact,
                        p.requested,
                        p.reads,
                        p.service
                    ])
                } else if extended {
                    json!([
                        p.seq,
                        p.state,
                        p.generation,
                        p.artifact,
                        p.requested,
                        p.reads
                    ])
                } else {
                    json!([p.seq, p.state, p.generation, p.artifact])
                }
            })
            .collect::<Vec<_>>();
        digest(&json!([goals, state]))
    };
    (hash(read), (!typed && !read).then(|| hash(true)))
}

fn fulfilled(rows: &[Proof], current: &BTreeSet<i64>, required: &[Value], goal: &Value) -> bool {
    rows.iter().any(|r| {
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
                        && (goal["tool"] != "service_read" || goal["server"] == registration.target)
                        && required
                            .iter()
                            .any(|g| g["tool"] == "mcp_register" && matches_goal(registration, g))
                });
        }
        true
    })
}

// Detect an unchanged, verifiable cross-service mismatch, not general
// lack of progress. Do not treat a new execution ID as changed evidence.
fn mismatch(required: &[Value], rows: &[Proof]) -> Option<String> {
    let successful = rows
        .iter()
        .filter(|p| {
            p.state == "ok"
                && !p.skipped
                && (!auxiliary(&p.tool) || required.iter().any(|g| matches_goal(p, g)))
        })
        .collect::<Vec<_>>();
    let reads = successful
        .iter()
        .filter(|p| p.tool.starts_with("mcp__") && !p.reads.is_empty())
        .collect::<Vec<_>>();
    if reads.is_empty() || reads.iter().any(|p| !p.service["server"].is_string()) {
        return None;
    }
    let conflict = required.iter().any(|g| {
        let expected = if g["tool"] == "service_read" {
            g["server"].as_str().map(str::to_owned)
        } else {
            g["tool"]
                .as_str()
                .and_then(crate::native::mcp::expected_reader)
                .map(|s| key("mcp_register", &s))
        };
        expected.is_some_and(|server| reads.iter().all(|p| p.service["server"] != server))
    });
    if !conflict {
        return None;
    }
    let evidence = successful
        .iter()
        .map(|p| {
            digest(&json!([
                p.tool,
                p.operation,
                p.target,
                p.service,
                p.source,
                p.artifact
            ]))
        })
        .collect::<BTreeSet<_>>();
    Some(digest(&json!([required, evidence])))
}

pub(super) fn guard_reopen(
    c: &Connection,
    job: &Value,
    scope: Option<&str>,
    invited: Option<&str>,
) -> Result<(), RpcError> {
    let id = required(job, "id")?;
    let Some((scope, runner)) = scope
        .zip(job["runner"].as_str())
        .filter(|_| job["state"] == "failed")
    else {
        c.execute("DELETE FROM work_retry_evidence WHERE work=?", [id])?;
        return Ok(());
    };
    let mut rows = receipts(c, job)?;
    rows.retain(|p| {
        !(p.tool.starts_with("mcp__") || p.tool == "mcp_register")
            || crate::native::mcp::proof_live(&p.tool, &p.source, p.generation.as_deref(), false)
    });
    let Some(hash) = mismatch(&goals(c, job)?.unwrap_or_default(), &rows) else {
        c.execute("DELETE FROM work_retry_evidence WHERE work=?", [id])?;
        return Ok(());
    };
    record_failure(c, id, scope, runner, &hash, invited)
}

fn record_failure(
    c: &Connection,
    id: &str,
    scope: &str,
    runner: &str,
    hash: &str,
    invited: Option<&str>,
) -> Result<(), RpcError> {
    let repeated=c.query_row("SELECT EXISTS(SELECT 1 FROM work_retry_evidence WHERE work=? AND scope=? AND runner=? AND evidence=?)",
        params![id,scope,runner,hash],|r|r.get::<_,bool>(0))?;
    if repeated && invited.is_none_or(|who| who == runner) {
        return Err(invalid(
            "此前重试仍从其他服务读取。请核对目标，改派其他人或保留失败结论。",
        ));
    }
    c.execute("INSERT OR REPLACE INTO work_retry_evidence(work,scope,runner,evidence,redirect) VALUES(?,?,?,?,?)",
        params![id,scope,runner,hash,repeated])?;
    Ok(())
}

fn project(
    c: &Connection,
    sid: &str,
    job: &Value,
) -> Result<((String, Option<String>), Value), RpcError> {
    let rows = receipts(c, job)?;
    let goals = goals(c, job)?;
    let mut missing = BTreeSet::new();
    let mut verified = BTreeSet::new();
    let mut restored = false;
    let mut missing_file = false;
    let mut services = Vec::new();
    let mut current = BTreeSet::new();
    let mut reads = BTreeSet::new();
    let required = goals.as_deref().unwrap_or_default();
    let business = required.iter().any(|g| g["tool"] != "text");
    let mut locators = Vec::new();
    let mut skipped = false;
    let mut details = Vec::new();
    if goals.is_none() {
        missing.insert("历史执行依据");
    }
    for p in &rows {
        let service = p.tool == "mcp_register" || p.tool.starts_with("mcp__");
        let read =
            p.tool.starts_with("mcp__") && !p.reads.is_empty() && p.state == "ok" && !p.skipped;
        let effect = if read {
            "服务文件读取"
        } else {
            label(&p.tool)
        };
        if service {
            services.push(json!({"executed":!p.skipped,"audit":p.seq,"generation":p.generation,"operation":effect,"outcome":p.state,"readCount":p.reads.len(),"requestedCount":p.requested}));
        }
        let relevant = required.iter().any(|g| matches_goal(p, g));
        if p.skipped {
            skipped = true;
            continue;
        }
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
                    let retired = removed && !business;
                    if !retired
                        && !crate::native::mcp::proof_live(
                            &p.tool,
                            &p.source,
                            p.generation.as_deref(),
                            p.state == "disabled",
                        )
                    {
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
                    sole_registration(required).is_some_and(|g| {
                        g["target"].is_string()
                            && (p.target.is_empty() || matches_goal(p, g))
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
            "failed" if !relevant && auxiliary(&p.tool) => {
                locators.push(p);
            }
            "unknown" => {
                missing.insert("结果尚未核实");
            }
            _ => {
                missing.insert(effect);
            }
        }
    }
    // A rejected batch did not exercise its siblings. Keep the attempted
    // operation visible until the same execution has real, independent results.
    let incidental = !locators.is_empty();
    // Without formal targets require a related source, not an unrelated
    // success. A failed locator is not an extra deliverable in its own right.
    let has_effect = rows.iter().any(|r| {
        if !current.contains(&r.seq) || r.state != "ok" {
            return false;
        }
        if r.artifact.is_some() {
            return true;
        }
        locators.iter().any(|p| {
            // An identical attempt belongs exclusively to recovered(), which
            // enforces a later response. It cannot double as another method.
            if r.tool == p.tool
                && (r.operation == p.operation || r.batch == p.batch || r.seq <= p.seq)
            {
                return false;
            }
            if p.tool == "web_search" {
                return matches!(r.tool.as_str(), "web_search" | "web_fetch");
            }
            if p.sources.is_empty() {
                return false;
            }
            let root = p.sources.split(',').next().unwrap();
            r.sources.split(',').any(|v| v == root)
        })
    });
    if skipped
        && !rows
            .iter()
            .any(|r| current.contains(&r.seq) && r.state == "ok")
    {
        missing.insert("操作尚未执行");
    }
    if incidental && !has_effect && !business {
        missing.insert("尚未取得所需资料");
    }
    let needs_report = incidental
        && !business
        && has_effect
        && !required.iter().any(|g| g["tool"] == "text")
        && !rows.iter().any(|r| r.artifact.is_some() && r.state == "ok")
        && !c.query_row(
            "SELECT EXISTS(SELECT 1 FROM automatic_work WHERE execution=?)",
            [job["executionId"].as_str()],
            |row| row.get::<_, bool>(0),
        )?;
    let report = json!({"tool":"text"});
    for (index, goal) in required
        .iter()
        .chain(needs_report.then_some(&report))
        .enumerate()
    {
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
            details.push(json!({"index":index+1,"operation":"文字交付","met":linked}));
            if !linked {
                missing.insert("文字成果尚未交付");
            }
            continue;
        }
        let met = fulfilled(&rows, &current, required, goal);
        let operation = label(goal["tool"].as_str().unwrap_or_default());
        details.push(json!({"index":index+1,"operation":operation,"met":met}));
        if !met {
            let name = goal["tool"].as_str().unwrap_or_default();
            let incomplete = rows
                .iter()
                .any(|p| current.contains(&p.seq) && p.tool == name && p.requested.is_some());
            let other_service = name == "service_read"
                && !reads.is_empty()
                && !rows.iter().any(|p| {
                    current.contains(&p.seq)
                        && (!p.service["server"].is_string()
                            || p.service["server"] == goal["server"])
                        && !p.reads.is_empty()
                });
            missing.insert(if other_service {
                "指定服务的文件读取（已有读取来自其他服务，请群主核对派工目标）"
            } else if incomplete {
                "指定资源尚未核实，请核对读取路径和逐项结果"
            } else {
                missing_label(name, &reads)
            });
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
    let outstanding = details
        .iter()
        .filter(|item| item["met"] == false)
        .map(|item| {
            format!(
                "第{}项{}",
                item["index"],
                item["operation"].as_str().unwrap_or_default()
            )
        })
        .collect::<Vec<_>>();
    if !outstanding.is_empty() {
        parts.push(format!("请补交{}", outstanding.join("、")));
    }
    if parts.is_empty() {
        parts.push("仅文字交付，未核实外部操作".into())
    }
    Ok((
        fingerprints(&goals, &rows),
        json!({"results":details,"serviceReceipts":services,"pendingMedia":missing.contains("成品尚未交付"),"fileMissing":missing_file,"ready":missing.is_empty(),"summary":parts.join("。"),"successful":verified,"missing":missing,"recovered":restored}),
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
    let ((fingerprint, previous), v) = project(c, sid, job)?;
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
        "SELECT EXISTS(SELECT 1 FROM work_reviews WHERE execution=? AND sid=? AND proof IN (?,?))",
        params![exec, sid, fingerprint, previous],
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
    fn work_proof_bound_identity_distinguishes_revision_and_transport() {
        let register = json!({"tool":"mcp_register","target":"connection-a"});
        let other = json!({"tool":"mcp_register","target":"connection-b"});
        assert_eq!(
            sole_registration(&[register.clone(), register.clone()]),
            Some(&register)
        );
        assert!(sole_registration(&[register, other]).is_none());
        for name in ["glob_file", "grep_file"] {
            assert_eq!(
                identity(name, &json!({"pattern":"test"})),
                identity(name, &json!({"pattern":"test","root":"."}))
            );
            assert_eq!(identity(name, &json!({"pattern":"test"})).0, key(name, "."));
        }
        assert_eq!(key("read_file", "a"), key("read_file", "./dir/../a"));
        assert_ne!(key("read_file", "a"), key("read_file", "../../a"));
        assert_ne!(
            key("mcp__example__get", "a"),
            key("mcp__example__get", "./a")
        );
        let tool = "mcp__example__get";
        let uri = "resource://ns/file";
        let a = identity(tool, &json!({"uri":uri,"revision":1}));
        let b = identity(tool, &json!({"uri":uri,"revision":2}));
        assert_eq!(a.0, key(tool, uri));
        assert_ne!(a.1, b.1);
        assert_ne!(a.0, identity("mcp__other__get", &json!({"uri":uri})).0);
        let p = Proof {
            seq: 2,
            tool: "mcp_register".into(),
            target: key("mcp_register", "service"),
            source: String::new(),
            batch: "later".into(),
            method: Some("mcp_register_http".into()),
            operation: Some(b.1),
            sources: String::new(),
            skipped: false,
            state: "ok".into(),
            generation: None,
            artifact: None,
            service: Value::Null,
            reads: vec![],
            requested: None,
        };
        assert!(!matches_goal(
            &p,
            &json!({"tool":"mcp_register","method":"mcp_register_stdio"})
        ));
        assert!(matches_goal(
            &p,
            &json!({"tool":"mcp_register","method":"mcp_register_http"})
        ));
        let mut old = Proof {
            seq: 1,
            batch: "early".into(),
            operation: Some(a.1),
            ..p.clone()
        };
        assert!(!recovered(std::slice::from_ref(&p), &old));
        old.operation = p.operation.clone();
        assert!(recovered(&[p], &old));
    }

    #[test]
    fn dispatch_different_service_is_not_a_missing_call_or_a_verified_file() {
        let expected = "mcp__filesystem__read_text_file";
        let actual = "mcp__post25d__read_text_file";
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE work_goals(work TEXT,goals TEXT);")
            .unwrap();
        for item in [
            json!({"serviceName":"A","tool":"x"}),
            json!({"path":"x"}),
            json!({"serviceName":"A__B","path":"x"}),
            json!({"serviceName":"A","path":" "}),
            json!({"tool":"service_read"}),
        ] {
            assert!(
                publish(
                    &db,
                    "job",
                    &json!({"requiredResults":[{"serviceName":"A"},item]})
                )
                .is_err()
            );
        }
        publish(&db,"job",&json!({"requiredResults":[{"serviceName":"A","path":"x"},{"tool":"mcp_register","target":"A"},{"serviceName":"B"},{"serviceName":"B","path":"x"}]})).unwrap();
        let path = "E:/Projects/AliasAgent/build/work-check/post25d/delivery.txt";
        let goal = json!({"tool":expected, "target":key(expected, path)});
        let receipt = |tool: &str, path: &str| Proof {
            seq: 1,
            method: None,
            operation: None,
            sources: String::new(),
            skipped: false,
            tool: tool.into(),
            target: key(tool, path),
            source: String::new(),
            batch: String::new(),
            state: "ok".into(),
            generation: Some("g".into()),
            artifact: None,
            service: Value::Null,
            reads: vec![key(tool, path)],
            requested: Some(1),
        };
        let declared = goals(&db, &json!({"id":"job"})).unwrap().unwrap();
        let registration = |server: &str, seq: i64| Proof {
            seq,
            batch: seq.to_string(),
            generation: Some(server.into()),
            ..receipt("mcp_register", server)
        };
        let read = |server: &str, seq: i64, batch: i64| {
            let mut p = receipt(&format!("mcp__{server}__read_file"), "x");
            p.seq = seq;
            p.batch = batch.to_string();
            p.generation = Some(server.into());
            p.service = read_targets(&p.tool, &json!({"server":server,"paths":["x"]}));
            p
        };
        let by_service = |server: &str, path: &str| json!({"tool":"service_read","server":key("mcp_register",server),"target":key("service_read",path)});
        let target = vec![by_service("A", "x")];
        let legacy = json!({"tool":"mcp__filesystem__read_text_file"});
        assert!(mismatch(&[legacy], &[read("B", 2, 2)]).is_some());
        db.execute_batch("CREATE TABLE work_retry_evidence(work TEXT PRIMARY KEY,scope TEXT,runner TEXT,evidence TEXT,redirect INTEGER)").unwrap();
        let tx = db.unchecked_transaction().unwrap();
        record_failure(&tx, "w", "q", "a", "first", None).unwrap();
        assert!(record_failure(&tx, "w", "q", "a", "first", None).is_err());
        record_failure(&tx, "w", "q", "a", "first", Some("b")).unwrap();
        assert!(
            tx.query_row(
                "SELECT redirect FROM work_retry_evidence WHERE work='w'",
                [],
                |r| r.get::<_, bool>(0)
            )
            .unwrap()
        );
        record_failure(&tx, "w", "q", "a", "new", None).unwrap();
        record_failure(&tx, "w", "q", "b", "new", None).unwrap();
        tx.commit().unwrap();
        let first = mismatch(&target, &[read("B", 2, 2)]).unwrap();
        let mut multi = target.clone();
        multi.push(json!({"tool":"grep_file","target":key("grep_file","y")}));
        let added = receipt("grep_file", "y");
        assert_eq!(
            mismatch(&target, &[read("B", 2, 2), added.clone()]),
            Some(first.clone())
        );
        assert_ne!(
            mismatch(&multi, &[read("B", 2, 2)]),
            mismatch(&multi, &[read("B", 2, 2), added])
        );
        assert_eq!(mismatch(&target, &[read("B", 8, 8)]), Some(first.clone()));
        assert_ne!(mismatch(&target, &[read("C", 8, 8)]), Some(first.clone()));
        assert_ne!(
            mismatch(&target, &[read("B", 8, 8), read("C", 9, 9)]),
            Some(first)
        );
        assert!(mismatch(&target, &[read("A", 2, 2)]).is_none());
        let mut rows = vec![
            registration("A", 1),
            read("B", 2, 2),
            registration("B", 3),
            read("A", 4, 4),
            read("B", 5, 3),
        ];
        let live = BTreeSet::from([1, 2, 3, 4, 5, 6]);
        assert!(fulfilled(&rows, &live, &declared, &declared[0]));
        assert!(!fulfilled(&rows, &live, &declared, &declared[3]));
        rows.push(Proof {
            generation: Some("A".into()),
            ..read("B", 6, 6)
        });
        assert!(!fulfilled(&rows, &live, &declared, &declared[3]));
        rows[5].generation = Some("B".into());
        assert!(fulfilled(&rows, &live, &declared, &declared[3]));
        assert!(!fulfilled(
            &rows,
            &BTreeSet::from([1, 4, 6]),
            &declared,
            &declared[3]
        ));
        let old = receipt("read_file", "x");
        let original = digest(&json!([null, [[1, "ok", "g", null]]]));
        let plain = Proof {
            requested: None,
            reads: vec![],
            ..old
        };
        assert_eq!(fingerprints(&None, &[plain]).0, original);
        let mut typed = receipt("mcp__A__B__read_multiple_files", "x");
        typed.service = read_targets(&typed.tool, &json!({"server":"A__B","paths":["x","y"]}));

        assert!(matches_goal(&typed, &by_service("A__B", "y")));
        assert!(!matches_goal(&typed, &by_service("A", "y")));
        assert!(!matches_goal(&typed, &by_service("A__B", "z")));
        let (current, fallback) = fingerprints(&None, std::slice::from_ref(&typed));
        assert_ne!(current, original);
        assert!(fallback.is_none());
        typed.generation = None;
        assert!(!matches_goal(&typed, &by_service("A__B", "x")));
        let normal = Proof {
            requested: None,
            reads: vec![],
            ..receipt("mcp__A__inspect", "file:///x")
        };
        assert!(matches_goal(&normal, &json!({"tool":normal.tool})));
        assert!(matches_goal(
            &normal,
            &json!({"tool":normal.tool,"target":normal.target})
        ));
        assert!(!matches_goal(
            &normal,
            &json!({"tool":normal.tool,"target":"wrong"})
        ));
        assert!(!matches_goal(&normal, &by_service("A", "file:///x")));
        let mut batch = receipt(expected, path);
        batch.requested = Some(2);
        assert!(matches_goal(&batch, &goal));
        assert!(!matches_goal(&batch, &json!({"tool":expected})));
        assert!(!matches_goal(
            &batch,
            &json!({"tool":expected,"target":key(expected,"absent")})
        ));
        batch.reads.clear();
        assert!(!matches_goal(&batch, &goal));
        assert!(!matches_goal(&receipt(actual, path), &goal));
        assert!(!matches_goal(&receipt(expected, "other.txt"), &goal));
        assert!(matches_goal(&receipt(expected, path), &goal));
        let other = BTreeSet::from([actual]);
        let message = missing_label(expected, &other);
        assert_eq!(
            missing_label(expected, &BTreeSet::from(["mcp__filesystem__read_file"])),
            label(expected)
        );
        assert!(message.contains("来自其他服务"));
        assert!(!message.contains("post25d") && !message.contains(path));
        assert_eq!(missing_label(expected, &BTreeSet::new()), label(expected));
        assert_eq!(
            missing_label(expected, &BTreeSet::from([actual, expected])),
            label(expected)
        );
        assert_eq!(
            missing_label("mcp__filesystem__list_directory", &other),
            "服务工具调用"
        );
        assert_eq!(missing_label("mcp__a__b__read_text_file", &other), message);
    }
}
