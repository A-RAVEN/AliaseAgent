use super::*;
use crate::native::chat::prompt_layers;
use std::path::PathBuf;

fn problem(reason: &str, message: impl Into<String>) -> RpcError {
    invalid(message).with_data(json!({"reason":reason}))
}
fn unavailable() -> RpcError {
    problem("unavailable", "资料目标不可用，请检查当前场景及接收者。")
}
fn conflict() -> RpcError {
    problem("conflict", "资料已更新，请读取当前修订后重试。")
}
fn rev(n: &Value) -> Result<i64, RpcError> {
    n.as_i64()
        .filter(|n| *n > 0)
        .ok_or_else(|| invalid("请指定正整数修订号。"))
}
fn kind(p: &Value) -> Result<&str, RpcError> {
    match field(p, "kind") {
        "role" => Ok("role"),
        "fragment" => Ok("fragment"),
        _ => Err(invalid("kind 必须为 role 或 fragment。")),
    }
}
fn array(p: &Value, key: &str) -> Result<Vec<String>, RpcError> {
    if p[key].is_null() {
        Ok(vec![])
    } else {
        strings(&p[key], key)
    }
}

fn require_scene(db: &Connection, scene: &str) -> Result<(), RpcError> {
    if db.query_row(
        "SELECT EXISTS(SELECT 1 FROM prompt_scenes WHERE id=?)",
        [scene],
        |r| r.get::<_, bool>(0),
    )? {
        Ok(())
    } else {
        Err(unavailable())
    }
}

fn content(p: &Value, kind: &str) -> RpcResult {
    let mut out = json!({"name":text(p,"name")?,"summary":text(p,"summary")?,"body":text(p,"body")?,"tags":array(p,"tags")?});
    if kind == "role" {
        for k in ["duties", "deliverables", "capabilities"] {
            out[k] = json!(array(p, k)?);
        }
    }
    Ok(out)
}

fn read_item(
    db: &Connection,
    id: &str,
    revision: Option<i64>,
    scene: &str,
    shared: bool,
) -> RpcResult {
    let mut q=db.prepare_cached("SELECT i.kind,i.scene_id,i.archived,r.content_json,r.revision,i.published_from_id,i.published_from_revision
        FROM prompt_items i JOIN prompt_revisions r ON r.item_id=i.id WHERE i.id=?1 AND r.revision=coalesce(?2,i.latest_revision)
        AND (i.scene_id=?3 OR (?4 AND i.scene_id='shared'))")?;
    let mut rows = q.query(params![id, revision, scene, shared])?;
    let row = rows.next()?.ok_or_else(unavailable)?;
    let mut out: Value = serde_json::from_str(&row.get::<_, String>(3)?)?;
    if !out.is_object() {
        return Err(internal("资料正文不是有效对象"));
    }
    out["id"] = json!(id);
    out["kind"] = json!(row.get::<_, String>(0)?);
    out["sceneId"] = json!(row.get::<_, String>(1)?);
    out["archived"] = json!(row.get::<_, bool>(2)?);
    out["revision"] = json!(row.get::<_, i64>(4)?);
    if let Some(from) = row.get::<_, Option<String>>(5)? {
        out["publishedFrom"] = json!({"id":from,"revision":row.get::<_,i64>(6)?});
    }
    Ok(out)
}

fn insert(db: &Connection, p: &Value, scene: &str, origin: Option<(&str, i64)>) -> RpcResult {
    let id = new_id();
    let kind = kind(p)?;
    let content = content(p, kind)?;
    let (from, version) = origin.unzip();
    db.execute("INSERT INTO prompt_items(id,scene_id,kind,latest_revision,published_from_id,published_from_revision) VALUES(?,?,?,1,?,?)",params![id,scene,kind,from,version])?;
    db.execute(
        "INSERT INTO prompt_revisions(item_id,revision,content_json) VALUES(?,1,?)",
        params![id, content.to_string()],
    )?;
    read_item(db, &id, Some(1), scene, false)
}

fn save(db: &Connection, p: &Value, scene: &str) -> RpcResult {
    if p["id"].is_null() {
        if scene == "shared" {
            return Err(problem("forbidden", "当前实例未获准执行此资料操作。"));
        }
        require_scene(db, scene)?;
        return insert(db, p, scene, None);
    }
    let id = text(p, "id")?;
    let mut current = read_item(db, id, None, scene, false)?;
    if current["archived"] == true {
        return Err(unavailable());
    }
    let previous = rev(&p["baseRevision"])?;
    if current["revision"] != previous {
        return Err(conflict());
    }
    if !p["kind"].is_null() && p["kind"] != current["kind"] {
        return Err(invalid("资料类型不能更改。"));
    }
    let kind = kind(&current)?.to_owned();
    current
        .as_object_mut()
        .unwrap()
        .extend(p.as_object().unwrap().clone());
    let revision = previous.checked_add(1).ok_or_else(conflict)?;
    let value = content(&current, &kind)?;
    db.execute(
        "INSERT INTO prompt_revisions(item_id,revision,content_json) VALUES(?,?,?)",
        params![id, revision, value.to_string()],
    )?;
    db.execute(
        "UPDATE prompt_items SET latest_revision=? WHERE id=?",
        params![revision, id],
    )?;
    read_item(db, id, Some(revision), scene, false)
}

fn search(db: &Connection, p: &Value, scene: &str) -> RpcResult {
    let query = optional(p, "query")?.unwrap_or("").trim().to_lowercase();
    let tags = array(p, "tags")?;
    let kind = if p["kind"].is_null() {
        None
    } else {
        Some(kind(p)?)
    };
    let mut q =
        db.prepare("SELECT id FROM prompt_items WHERE scene_id=? AND archived=0 ORDER BY rowid")?;
    let mut items = vec![];
    for id in q.query_map([scene], |r| r.get::<_, String>(0))? {
        let item = read_item(db, &id?, None, scene, false)?;
        if kind.is_some_and(|v| item["kind"] != v) {
            continue;
        }
        let mut terms: Vec<_> = array(&item, "tags")?
            .iter()
            .map(|s| s.to_lowercase())
            .collect();
        if tags.iter().any(|s| !terms.contains(&s.to_lowercase())) {
            continue;
        }
        for k in ["name", "summary"] {
            terms.push(field(&item, k).to_lowercase());
        }
        if terms.iter().any(|s| s.contains(&query)) {
            let mut brief = json!({});
            for k in [
                "id", "sceneId", "kind", "revision", "name", "summary", "tags",
            ] {
                brief[k] = item[k].clone();
            }
            items.push(brief);
        }
    }
    Ok(json!({"items":items}))
}

pub(super) fn rpc(db: &Connection, method: &str, p: &Value) -> RpcResult {
    match method {
        "scene.list" => {
            let mut q = db.prepare("SELECT id,name FROM prompt_scenes ORDER BY name,id")?;
            let rows = q
                .query_map([], |r| {
                    Ok(json!({"id":r.get::<_,String>(0)?,"name":r.get::<_,String>(1)?}))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            return Ok(json!({"scenes":rows}));
        }
        "scene.create" => {
            let name = text(p, "name")?;
            let id = new_id();
            db.execute(
                "INSERT INTO prompt_scenes(id,name) VALUES(?,?)",
                [&id[..], name],
            )?;
            return Ok(json!({"scene":{"id":id,"name":name}}));
        }
        "prompt.snapshot" => {
            let id = text(p, "sessionId")?;
            let sole;
            let recipient = if p.get("memberId").is_some() {
                text(p, "memberId")?
            } else if db.query_row(
                "SELECT EXISTS(SELECT 1 FROM sessions WHERE id=? AND kind='group')",
                [id],
                |r| r.get::<_, bool>(0),
            )? {
                sole = sessions::sole_member(db, id)?;
                &sole
            } else {
                ""
            };
            return Ok(json!({"snapshot":snapshot(db,id,recipient)?}));
        }
        // The five layers need the data root and the paired-device flag, so a
        // bare `prompts::rpc` call cannot produce a faithful preview. Refuse
        // loudly instead of returning an L3-only shape that would silently
        // diverge from the single source of truth.
        "prompt.preview" => {
            return Err(invalid(
                "prompt.preview 需要核心上下文，请走 store::handle 或 prompt_diagnostics",
            ));
        }
        _ => {}
    }
    let scene = text(p, "sceneId")?;
    if method == "prompt.search" {
        return search(db, p, scene);
    }
    if method == "prompt.save" {
        return Ok(json!({"item":save(db,p,scene)?}));
    }
    let id = text(p, "id")?;
    if method == "prompt.archive" {
        let version = rev(if p["baseRevision"].is_null() {
            &p["revision"]
        } else {
            &p["baseRevision"]
        })?;
        if read_item(db, id, None, scene, false)?["revision"] != version {
            return Err(conflict());
        }
        db.execute("UPDATE prompt_items SET archived=1 WHERE id=?", [id])?;
        return Ok(json!({"ok":true}));
    }
    let version = rev(&p["revision"])?;
    let item = read_item(db, id, Some(version), scene, false)?;
    if method == "prompt.publish" && scene != "shared" {
        let prior=db.query_row("SELECT id FROM prompt_items WHERE published_from_id=? AND published_from_revision=?",params![id,version],|r|r.get::<_,String>(0)).optional()?;
        let published = match prior {
            Some(prior) => read_item(db, &prior, Some(1), "shared", false)?,
            None => insert(db, &item, "shared", Some((id, version)))?,
        };
        return Ok(json!({"item":published}));
    }
    Ok(json!({"item":item}))
}

pub(super) fn handle(core: &Core, method: &str, p: &Value) -> RpcResult {
    // The five-layer preview needs the data root and the paired-device flag, so
    // it never runs through the bare database handler.
    if method == "prompt.preview" {
        return inspect(core, method, p, None);
    }
    let mut db = core.db.lock().map_err(|_| internal("数据库锁不可用"))?;
    let tx = db.transaction()?;
    let value = rpc(&tx, method, p).map_err(|e| {
        if e.code == -32602 && e.data.is_none() {
            e.with_data(json!({"reason":"invalid"}))
        } else {
            e
        }
    })?;
    tx.commit()?;
    Ok(value)
}

pub(super) fn resolve(db: &Connection, c: &Value) -> Result<Vec<Value>, RpcError> {
    let obj = c
        .as_object()
        .ok_or_else(|| invalid("promptComposition 必须为对象"))?;
    if obj
        .keys()
        .any(|k| !matches!(k.as_str(), "sceneId" | "role" | "fragments"))
    {
        return Err(invalid("模板组合只保存场景和素材版本。"));
    }
    let scene = text(c, "sceneId")?;
    require_scene(db, scene)?;
    let mut refs = vec![];
    if !c["role"].is_null() {
        refs.push((&c["role"], "role"));
    }
    if !c["fragments"].is_null() {
        for v in c["fragments"]
            .as_array()
            .ok_or_else(|| invalid("fragments 必须为列表"))?
        {
            refs.push((v, "fragment"));
        }
    }
    let mut seen = std::collections::HashSet::new();
    let mut items = vec![];
    for (r, kind) in refs {
        if !r
            .as_object()
            .is_some_and(|m| m.keys().all(|k| k == "id" || k == "revision"))
        {
            return Err(invalid("素材引用只接受 id 和 revision。"));
        }
        let id = text(r, "id")?;
        if !seen.insert(id) {
            return Err(invalid("同一素材只能选入一次。"));
        }
        let version = rev(&r["revision"])?;
        let item = read_item(db, id, Some(version), scene, true).map_err(|e| {
            if e.data
                .as_ref()
                .is_some_and(|v| v["reason"] == "unavailable")
            {
                problem(
                    "unavailable",
                    format!("素材 {id} 的修订 {version} 不可用，请重新选择本环境中的版本。"),
                )
            } else {
                e
            }
        })?;
        if item["kind"] != kind {
            return Err(invalid(format!("素材 {id} 的类型与选项不符。")));
        }
        items.push(item);
    }
    Ok(items)
}

fn snapshot(db: &Connection, id: &str, recipient: &str) -> RpcResult {
    let raw = db
        .query_row(
            "SELECT snapshot_json FROM prompt_snapshots WHERE session_id=? AND recipient_key=?",
            [id, recipient],
            |r| r.get::<_, String>(0),
        )
        .optional()?;
    Ok(match raw {
        Some(s) => serde_json::from_str(&s)?,
        None => Value::Null,
    })
}

fn group_notes(
    db: &Connection,
    id: &str,
    supplied: Option<&str>,
) -> Result<Option<String>, RpcError> {
    if !db.query_row(
        "SELECT EXISTS(SELECT 1 FROM sessions WHERE id=? AND kind='group')",
        [id],
        |r| r.get::<_, bool>(0),
    )? {
        return Err(unavailable());
    }
    let notes = sessions::notes(db, id)?;
    if supplied.is_some_and(|s| s != notes.as_deref().unwrap_or("")) {
        return Err(invalid("共用说明属于群聊，请使用群聊保存的内容。"));
    }
    Ok(notes)
}

/// Ordered group-level shared fragments: `kind = 'fragment'` only, one entry
/// per `item_id`, readable unarchived revisions and the canonical
/// `prompt_items.scene_id` written back.
pub(super) fn resolve_group_fragments(
    db: &Connection,
    value: &Value,
) -> Result<Vec<(String, String, i64)>, RpcError> {
    let list = value
        .as_array()
        .ok_or_else(|| invalid("sharedFragments 必须为数组"))?;
    let mut seen = std::collections::HashSet::new();
    let mut rows = Vec::with_capacity(list.len());
    for (index, entry) in list.iter().enumerate() {
        if !entry
            .as_object()
            .is_some_and(|m| m.keys().all(|k| matches!(k.as_str(), "sceneId" | "id" | "revision")))
        {
            return Err(invalid(format!(
                "sharedFragments[{index}] 只接受 sceneId、id 和 revision。"
            )));
        }
        let scene = text(entry, "sceneId")?;
        let id = text(entry, "id")?;
        let version = rev(&entry["revision"])?;
        if !seen.insert(id.to_owned()) {
            return Err(invalid(format!("同一素材只能选入一次：{id}")));
        }
        let item = read_item(db, id, Some(version), scene, true).map_err(|e| {
            if e.data
                .as_ref()
                .is_some_and(|v| v["reason"] == "unavailable")
            {
                problem(
                    "unavailable",
                    format!("素材 {id} 的修订 {version} 不可用，请重新选择本环境中的版本。"),
                )
            } else {
                e
            }
        })?;
        if item["kind"] != "fragment" {
            return Err(invalid(format!(
                "素材 {id} 不是提示词片段，群共享片段只能选集片段。"
            )));
        }
        if item["archived"] == true {
            return Err(problem(
                "unavailable",
                format!("素材 {id} 已归档，不能作为群共享片段。"),
            ));
        }
        let canonical = item["sceneId"].as_str().unwrap_or(scene).to_owned();
        rows.push((canonical, id.to_owned(), version));
    }
    Ok(rows)
}

/// The draft L3 composition shared by the immutable snapshot and the preview.
struct Draft {
    scene: Value,
    composition: Value,
    segments: Vec<Value>,
    missing: Vec<String>,
    id: Option<String>,
    group: Option<String>,
    member: Option<String>,
}

fn draft(db: &Connection, p: &Value) -> Result<Draft, RpcError> {
    let c = &p["promptComposition"];
    let items = if c.is_null() { vec![] } else { resolve(db, c)? };
    let group = optional(p, "groupId")?.map(str::to_owned);
    let id = group.clone().or(optional(p, "sessionId")?.map(str::to_owned));
    let member = optional(p, "memberId")?.map(str::to_owned);
    if let Some(member) = &member {
        if !db.query_row("SELECT EXISTS(SELECT 1 FROM group_members WHERE id=? AND group_session_id=? AND removed_at IS NULL)",params![member,id],|r|r.get::<_,bool>(0))?{return Err(unavailable());}
    } else if let Some(id) = &id {
        if !db.query_row(
            "SELECT EXISTS(SELECT 1 FROM sessions WHERE id=?)",
            [id],
            |r| r.get::<_, bool>(0),
        )? {
            return Err(unavailable());
        }
    }
    let supplied = optional(p, "commonNotes")?;
    let common = match (&group, &id) {
        (Some(g), _) => group_notes(db, g, supplied)?,
        (_, Some(id)) if p.get("commonNotes").is_none() => sessions::notes(db, id)?,
        _ => supplied.map(str::to_owned),
    };
    let private = if let Some(id) = id.as_deref().filter(|_| p.get("privateNotes").is_none()) {
        let saved = snapshot(db, id, member.as_deref().unwrap_or(""))?;
        saved["segments"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|v| v["source"] == "private_notes")
            .map(|v| field(v, "text"))
            .collect::<Vec<_>>()
            .join("\n\n")
    } else {
        optional(p, "privateNotes")?.unwrap_or("").to_owned()
    };
    let tools = array(p, "tools")?;
    let mut segments = vec![];
    let mut missing = vec![];
    fn push(segments: &mut Vec<Value>, source: &str, text: &str) {
        if !text.trim().is_empty() {
            segments.push(json!({"source":source,"text":text}));
        }
    }
    push(
        &mut segments,
        "system_prompt",
        optional(p, "systemPrompt")?.unwrap_or(""),
    );
    for item in items {
        let mut sections = vec![field(&item, "body").to_owned()];
        if item["kind"] == "role" {
            for (k, label) in [("duties", "Duties"), ("deliverables", "Deliverables")] {
                let lines = array(&item, k)?;
                if !lines.is_empty() {
                    sections.push(format!("### {label}\n- {}", lines.join("\n- ")));
                }
            }
            for capability in array(&item, "capabilities")? {
                if !tools.contains(&capability) && !missing.contains(&capability) {
                    missing.push(capability);
                }
            }
        }
        segments.push(
            json!({"source":item["kind"],"text":sections.join("\n\n"),"id":item["id"],
            "revision":item["revision"],"sceneId":item["sceneId"],"name":item["name"]}),
        );
    }
    push(
        &mut segments,
        "common_notes",
        common.as_deref().unwrap_or(""),
    );
    push(&mut segments, "private_notes", &private);
    push(
        &mut segments,
        "append",
        optional(p, "systemPromptAppend")?.unwrap_or(""),
    );
    Ok(Draft {
        scene: c["sceneId"].clone(),
        composition: c.clone(),
        segments,
        missing,
        id,
        group,
        member,
    })
}

fn draft_json(draft: &Draft, rendered: String) -> Value {
    let mut out = json!({"sceneId":draft.scene,"promptComposition":draft.composition,"rendered":rendered,
        "segments":draft.segments,"missingCapabilities":draft.missing});
    if let Some(id) = &draft.id {
        out["sessionId"] = json!(id);
    }
    if let Some(member) = &draft.member {
        out["memberId"] = json!(member);
    }
    out
}

fn draft_parts(draft: &Draft) -> Vec<prompt_layers::Part> {
    draft
        .segments
        .iter()
        .map(|segment| {
            let source = match segment["source"].as_str().unwrap_or_default() {
                "role" => "role",
                "fragment" => "fragment",
                "common_notes" => "common_notes",
                "private_notes" => "private_notes",
                "append" => "append",
                _ => "system_prompt",
            };
            let mut part = prompt_layers::Part::loaded(
                prompt_layers::L3,
                source,
                segment["text"].as_str().unwrap_or_default(),
            );
            if matches!(source, "role" | "fragment") {
                part.scene = Some((
                    field(segment, "sceneId").to_owned(),
                    field(segment, "id").to_owned(),
                    segment["revision"].as_i64().unwrap_or(0),
                    field(segment, "name").to_owned(),
                ));
            }
            part
        })
        .collect()
}

/// L3 only: exactly what `prompts::bind` freezes into `prompt_snapshots`.
/// Never contains L0/L1/L2 or the runtime protocol.
fn l3_snapshot(db: &Connection, p: &Value) -> RpcResult {
    let draft = draft(db, p)?;
    let rendered = draft
        .segments
        .iter()
        .map(|v| field(v, "text"))
        .collect::<Vec<_>>()
        .join("\n\n");
    Ok(draft_json(&draft, rendered))
}

/// `group.loadWorkspaceInstructions` lives on the session row so a member's own
/// `overrides_json` can never overwrite it.
pub(super) fn load_workspace_instructions(db: &Connection, id: &str) -> Result<bool, RpcError> {
    let raw: Option<String> = db
        .query_row("SELECT overrides_json FROM sessions WHERE id=?", [id], |r| r.get(0))
        .optional()?
        .flatten();
    Ok(raw
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .and_then(|v| v["loadWorkspaceInstructions"].as_bool())
        .unwrap_or(true))
}

/// Five-layer draft preview through the single source of truth. A paired
/// device may only inspect stored instances and never receives host paths.
fn preview(core: &Core, db: &Connection, p: &Value, device: Option<&str>) -> RpcResult {
    let draft = draft(db, p)?;
    if device.is_some() && p["workspace"].as_str().is_some() {
        return Err(invalid("配对设备不能按主机目录预览规则文件"));
    }
    let session = draft.id.as_deref().or(draft.group.as_deref());
    let workspace = match optional(p, "workspace")? {
        Some(raw) => {
            let path = PathBuf::from(raw.trim());
            path.is_absolute().then_some(path)
        }
        None => session
            .and_then(|id| {
                db.query_row("SELECT workspace FROM sessions WHERE id=?", [id], |r| {
                    r.get::<_, Option<String>>(0)
                })
                .optional()
                .ok()
                .flatten()
                .flatten()
            })
            .map(PathBuf::from),
    };
    // A group draft without `memberId` still has a unique member in a
    // single-member group; use it so the preview shares the real assembly's
    // window budget and external-executor decision.
    let member = match draft.member.as_deref() {
        Some(member) => Some(member.to_owned()),
        None => session.and_then(|id| sessions::sole_member(db, id).ok()),
    };
    let (window, external) = session
        .and_then(|id| crate::native::chat::prompt_scope(core, id, member.as_deref(), db))
        .unwrap_or((0, false));
    let load_workspace = match session {
        Some(id) => load_workspace_instructions(db, id)?,
        None => true,
    };
    let mut parts = prompt_layers::file_parts(&prompt_layers::Scope {
        data_root: &core.root,
        workspace: workspace.as_deref(),
        external,
        load_workspace,
        window,
    });
    if let Some(id) = session {
        parts.extend(prompt_layers::group_fragment_parts(db, id));
    }
    parts.extend(draft_parts(&draft));
    parts.push(prompt_layers::Part::skipped(
        prompt_layers::L4,
        prompt_layers::RUNTIME,
        "runtime_not_applied_in_preview",
    ));
    let layers = prompt_layers::assemble(&parts);
    let mut entries = layers.entries;
    let rendered = if device.is_some() {
        prompt_layers::redact_layers(&mut entries);
        entries
            .iter()
            .filter_map(|entry| entry["text"].as_str())
            .filter(|text| !text.trim().is_empty())
            .collect::<Vec<_>>()
            .join("\n\n")
    } else {
        layers.sections.join("\n\n")
    };
    let mut out = draft_json(&draft, rendered);
    out["layers"] = json!(entries);
    out["promptLayersHash"] = json!(layers.hash);
    Ok(out)
}

/// Read-only five-layer diagnostics of a stored instance.
fn layers(core: &Core, db: &Connection, p: &Value, device: Option<&str>) -> RpcResult {
    if p["workspace"].as_str().is_some() {
        return Err(invalid(
            "prompt.layers.inspect 只检查已保存的会话，请用 prompt.preview 预览草稿。",
        ));
    }
    let group = optional(p, "groupId")?.map(str::to_owned);
    let id = group
        .clone()
        .or(optional(p, "sessionId")?.map(str::to_owned))
        .ok_or_else(|| invalid("请指定 groupId 或 sessionId"))?;
    let is_group = db
        .query_row("SELECT kind='group' FROM sessions WHERE id=?", [&id], |r| {
            r.get::<_, bool>(0)
        })
        .optional()?
        .ok_or_else(unavailable)?;
    let member = optional(p, "memberId")?.map(str::to_owned);
    if let Some(member) = &member
        && !db.query_row(
            "SELECT EXISTS(SELECT 1 FROM group_members WHERE id=? AND group_session_id=? AND removed_at IS NULL)",
            params![member, id],
            |r| r.get::<_, bool>(0),
        )?
    {
        return Err(unavailable());
    }
    let member = match member {
        Some(member) => Some(member),
        None if is_group => Some(sessions::sole_member(db, &id)?),
        None => None,
    };
    let (mut entries, hash) =
        crate::native::chat::prompt_layers_for(core, &id, member.as_deref(), db)?;
    if device.is_some() {
        prompt_layers::redact_layers(&mut entries);
    }
    let mut out = json!({"layers":entries,"promptLayersHash":hash});
    out["sessionId"] = json!(id);
    if let Some(member) = &member {
        out["memberId"] = json!(member);
    }
    Ok(out)
}

/// One entry point for both read-only prompt diagnostics.
pub(super) fn inspect(core: &Core, method: &str, p: &Value, device: Option<&str>) -> RpcResult {
    let db = core.db.lock().map_err(|_| internal("数据库锁不可用"))?;
    match method {
        "prompt.preview" => preview(core, &db, p, device),
        "prompt.layers.inspect" => layers(core, &db, p, device),
        _ => Err(invalid("未知提示词诊断方法")),
    }
}

// Bound in the same transaction as its recipient. Later library edits do not
// rewrite captured text or let other members inspect private notes.
pub(super) fn bind(
    cfg: &Value,
    db: &Connection,
    id: &str,
    member: Option<&str>,
    p: &Value,
    t: &Value,
    o: &Value,
) -> Result<(), RpcError> {
    let composition = p
        .get("promptComposition")
        .unwrap_or(&t["prompt_composition"]);
    let supplied = optional(p, "commonNotes")?.filter(|s| !s.trim().is_empty());
    let common = if member.is_some() {
        group_notes(db, id, supplied)?
    } else {
        supplied.map(str::to_owned)
    };
    let private = optional(p, "privateNotes")?.filter(|s| !s.trim().is_empty());
    if composition.is_null() && common.is_none() && private.is_none() {
        return Ok(());
    }
    let snapshot = l3_snapshot(
        db,
        &json!({"sessionId":id,"memberId":member,"promptComposition":composition,"commonNotes":common,
        "privateNotes":private,"systemPrompt":t["system_prompt"],"systemPromptAppend":o["systemPromptAppend"],
        "tools":templates::effective_tools(&video_tools::resolve(cfg,t),o)}),
    )?;
    let mut snapshot = snapshot;
    snapshot["memberId"] = json!(member);
    db.execute("INSERT INTO prompt_snapshots(session_id,recipient_key,member_id,snapshot_json) VALUES(?,?,?,?)",
        params![id,member.unwrap_or(""),member,snapshot.to_string()])?;
    Ok(())
}

/// Model tools cannot choose a recipient, scene or another revision to
/// overwrite. Resolve privileges and the snapshot from the original handle.
pub fn prompt_tool(
    core: &Core,
    session: &str,
    member: Option<&str>,
    name: &str,
    args: &Value,
) -> RpcResult {
    let cfg = load_config(core)?;
    let mut db = core.db.lock().map_err(|_| internal("数据库锁不可用"))?;
    let tx = db.transaction()?;
    let result = tool(&tx, &cfg, session, member, name, args)?;
    tx.commit()?;
    Ok(result)
}

pub(super) fn tool(
    db: &Connection,
    cfg: &Value,
    session: &str,
    member: Option<&str>,
    name: &str,
    args: &Value,
) -> RpcResult {
    let (template,raw):(String,Option<String>)=db.query_row(
        "SELECT agent_type,overrides_json FROM sessions WHERE id=?1 AND kind='single' AND ?2 IS NULL
         UNION ALL SELECT template_name,overrides_json FROM group_members WHERE group_session_id=?1 AND id=?2 AND removed_at IS NULL",
        params![session,member],|r|Ok((r.get(0)?,r.get(1)?))).optional()?.ok_or_else(unavailable)?;
    let t = sessions::template(cfg, &template)?;
    let overrides = raw
        .map(|s| serde_json::from_str::<Value>(&s))
        .transpose()?
        .unwrap_or(Value::Null);
    if !templates::effective_tools(&video_tools::resolve(cfg,t), &overrides)
        .iter()
        .any(|v| v == name)
    {
        return Err(problem("forbidden", "当前实例未获准使用此资料工具"));
    }
    let snapshot = snapshot(db, session, member.unwrap_or(""))?;
    let scene = snapshot["sceneId"].as_str().ok_or_else(unavailable)?;
    let allow = |keys: &[&str]| -> Result<(), RpcError> {
        if args
            .as_object()
            .is_none_or(|m| m.keys().any(|key| !keys.contains(&key.as_str())))
        {
            return Err(invalid("资料操作包含不支持的参数"));
        }
        Ok(())
    };
    match (name, field(args, "action")) {
        ("prompt_draft", _) => {
            allow(&[
                "kind",
                "name",
                "summary",
                "body",
                "tags",
                "duties",
                "deliverables",
                "capabilities",
            ])?;
            save(db, args, scene)
        }
        ("prompt_lookup", "search") => {
            allow(&["action", "query"])?;
            Ok(search(db, args, scene)?["items"].clone())
        }
        ("prompt_lookup", "read") => {
            allow(&["action", "id", "revision"])?;
            read_item(
                db,
                text(args, "id")?,
                Some(rev(&args["revision"])?),
                scene,
                false,
            )
        }
        ("prompt_lookup", "preview") => {
            allow(&["action"])?;
            Ok(snapshot)
        }
        _ => Err(invalid("action 必须是 search、read 或 preview")),
    }
}
