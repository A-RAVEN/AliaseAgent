use super::*;
use std::fs;

pub(super) fn write(path: &Path, cfg: &Value) -> Result<(), RpcError> {
    let pending = path.with_extension(format!("json.{}.tmp", new_id()));
    let mut file = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&pending)?;
    let result = (|| {
        serde_json::to_writer_pretty(&mut file, cfg)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&pending, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(pending);
    }
    result
}

pub(super) fn read(path: &Path) -> RpcResult {
    read_live(path, &mut None)
}

/// Read and normalize the config **without** writing migrations back to disk.
/// Strictly read-only RPCs such as `template.peerNotes.draft` must not flip
/// bytes in `config.json` (e.g. adding a missing `provider_id`).
fn read_only(path: &Path, active: &mut Option<Value>) -> RpcResult {
    let bytes = match fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok(active
                .clone()
                .unwrap_or_else(|| json!({"version":1,"providers":{},"agent_types":{}})));
        }
        Err(e) => return Err(e.into()),
    };
    let cfg: Value =
        serde_json::from_slice(bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&bytes))
            .map_err(|e| internal(format!("配置文件 {} 解析失败：{e}", path.display())))?;
    let (cfg, _migration) = checked_config(cfg, path)?;
    Ok(cfg)
}

pub(super) fn read_live(path: &Path, active: &mut Option<Value>) -> RpcResult {
    let bytes = match fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok(active
                .clone()
                .unwrap_or_else(|| json!({"version":1,"providers":{},"agent_types":{}})));
        }
        Err(e) => return Err(e.into()),
    };
    let cfg: Value =
        serde_json::from_slice(bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&bytes))
            .map_err(|e| internal(format!("配置文件 {} 解析失败：{e}", path.display())))?;
    let (cfg, migration) = checked_config(cfg, path)?;
    if let Some(raw) = migration {
        write(path, &raw)?;
    }
    *active = Some(cfg.clone());
    Ok(cfg)
}

fn checked_config(mut cfg: Value, path: &Path) -> Result<(Value,Option<Value>), RpcError> {
    if !cfg.is_object() {
        return Err(internal("配置文件必须是 JSON 对象"));
    }
    for key in ["providers", "agent_types"] {
        if cfg[key].is_null() {
            cfg[key] = json!({});
        }
        if !cfg[key].is_object() {
            return Err(internal(format!("配置项 {key} 必须是对象")));
        }
    }
    let mut changed = false;
    let mut ids = std::collections::HashMap::new();
    for (name, p) in cfg["providers"].as_object_mut().unwrap() {
        if !p.is_object() || (field(p, "kind").is_empty() && !p["api_key"].is_string()) {
            return Err(internal(format!(
                "配置文件 provider {name} 格式错误，原文件已保留"
            )));
        }
        if p["kind"].is_null() && p["provider_id"].is_null() {
            p["provider_id"] = json!(new_id());
            changed = true;
        }
        if let Some(id) = p["provider_id"].as_str() {
            ids.insert(name.clone(), id.to_owned());
        }
    }
    let migrate = |v: &mut Value| {
        if v.get("provider_id").is_some() {
            return false;
        }
        let Some(id) = v["provider"].as_str().and_then(|s| ids.get(s)) else {
            return false;
        };
        let Some(obj) = v.as_object_mut() else {
            return false;
        };
        obj.remove("provider");
        obj.insert("provider_id".into(), json!(id));
        obj.entry("source").or_insert(json!("catalog"));
        true
    };
    if let Some(v) = cfg.get_mut("image_generation_default") {
        changed |= migrate(v);
    }
    if cfg["agent_types"].as_object().unwrap().values().any(|t|
        t.get("command_timeout_ms").is_some() || t.get("command_max_timeout_ms").is_some()) {
        static WARN: std::sync::Once = std::sync::Once::new();
        WARN.call_once(|| eprintln!("[config] 模板命令超时已废弃并忽略，使用 command.grace_ms"));
    }
    for (name, t) in cfg["agent_types"].as_object_mut().unwrap() {
        if !t["provider"].is_string()
            || !t["model"].is_string()
            || (!t["tools"].is_null() && strings(&t["tools"], "tools").is_err())
        {
            return Err(internal(format!(
                "配置文件模板 {name} 格式错误，原文件已保留"
            )));
        }
        if let Some(v) = t.get_mut("image_generation_model") {
            changed |= migrate(v);
        }
    }
    // Migration keeps the caller's file shape. Parse every typed field before
    // committing any generated identity or legacy image-target rewrite.
    let migration = changed.then(|| cfg.clone());
    normalize(&mut cfg).map_err(|e| {
        internal(format!(
            "配置文件 {} 无效，原文件已保留：{}",
            path.display(),
            e.message
        ))
    })?;
    Ok((cfg, migration))
}

fn lock_config_and_db(
    core: &Core,
) -> Result<
    (
        std::sync::MutexGuard<'_, Option<Value>>,
        std::sync::MutexGuard<'_, Connection>,
    ),
    RpcError,
> {
    // Templates can hold config while reading the DB. Projection/view paths
    // can hold DB while reading config. Never block for one mutex while owning
    // the other, or concurrent template.delete + chat turns AB-BA deadlock.
    loop {
        let current = core
            .config_guard
            .lock()
            .map_err(|_| internal("配置锁不可用"))?;
        match core.db.try_lock() {
            Ok(conn) => return Ok((current, conn)),
            Err(std::sync::TryLockError::Poisoned(_)) => return Err(internal("数据库不可用")),
            Err(std::sync::TryLockError::WouldBlock) => {
                drop(current);
                drop(core.db.lock().map_err(|_| internal("数据库不可用"))?);
            }
        }
    }
}

// Serialize with every other settings writer. Keep the raw JSON tree separate
// from the runtime defaults and legacy migrations used to validate it.
pub(in crate::native) fn edit_mcp(
    core: &Core, name: &str, server: Option<Value>,
    permit: impl FnOnce(&Connection) -> Result<(), RpcError>,
) -> Result<Option<String>, RpcError> {
    let (mut active, conn) = lock_config_and_db(core)?;
    let mut raw: Value = match fs::read(&core.config) {
        Ok(bytes) => serde_json::from_slice(bytes.strip_prefix(&[0xef,0xbb,0xbf]).unwrap_or(&bytes))
            .map_err(|_| invalid("配置文件不是有效 JSON"))?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && active.is_none() =>
            json!({"version":1,"providers":{},"agent_types":{}}),
        _ => return Err(invalid("无法读取当前配置文件，拒绝覆盖")),
    };
    if !raw.is_object() || raw.get("mcp").is_some_and(|v| !v.is_object())
        || raw["mcp"].get("servers").is_some_and(|v| !v.is_object()) {
        return Err(invalid("配置文件或 mcp.servers 不是对象"));
    }
    let removal = server.is_none();
    if let Some(value) = server {
        raw["mcp"]["servers"][name] = value;
    } else if raw["mcp"]["servers"].as_object_mut().and_then(|m|m.remove(name)).is_none() {
        return Err(invalid(format!("MCP 服务器 {name} 不存在")));
    }
    let (runtime,_) = checked_config(raw.clone(),&core.config)
        .map_err(|_|invalid("原有配置未通过校验，未保存"))?;
    permit(&conn)?;
    write(&core.config, &raw).map_err(|_|internal("保存 MCP 配置失败"))?;
    *active = Some(runtime);
    let previous = super::super::mcp::generation(name);
    super::super::mcp::apply(core,&raw["mcp"]);
    let generation = if removal {previous} else {super::super::mcp::generation(name)};
    drop(active);
    drop(conn);
    event(core, "", "config.changed", json!({}));
    Ok(generation)
}

fn image_setting(value: &mut Value) -> Result<(), RpcError> {
    if value.is_null() {
        return Ok(());
    }
    let id = text(value, "provider_id")?.trim();
    let model = text(value, "model")?.trim();
    let source = text(value, "source")?;
    if !matches!(source, "manual" | "catalog") {
        return Err(invalid("生图模型来源必须为 catalog 或 manual"));
    }
    *value = json!({"provider_id":id,"model":model,"source":source});
    Ok(())
}

// 视频生成目标：只保留稳定 Provider ID、完整模型 ID 与来源，丢弃任何额外字段（如私有 note）。
// source=default 表示网关默认路由：model 必须为空，不能冒充固定模型。
fn video_setting(value: &mut Value) -> Result<(), RpcError> {
    if value.is_null() {
        return Ok(());
    }
    let _ = value
        .as_object()
        .ok_or_else(|| invalid("视频生成目标必须是对象或 null"))?;
    let id = text(value, "provider_id")?.trim();
    let model = value["model"].as_str().ok_or_else(||invalid("缺少视频模型字段"))?.trim();
    let source = text(value, "source")?;
    if !matches!(source, "catalog" | "manual" | "default") {
        return Err(invalid("视频生成目标来源必须为 catalog、manual 或 default"));
    }
    if id.is_empty() || (source == "default" && !model.is_empty()) || (source != "default" && model.is_empty()) {
        return Err(invalid("视频生成目标缺少有效的 provider_id 或 model"));
    }
    *value = json!({"provider_id":id,"model":model,"source":source});
    Ok(())
}

pub(super) fn video_target(cfg: &Value, value: &Value) -> RpcResult {
    super::super::tools::video_generation::target(cfg, value)
}

fn normalize(cfg: &mut Value) -> Result<(), RpcError> {
    if !cfg["version"].is_null() && !cfg["version"].is_i64() {
        return Err(invalid("version 必须是整数"));
    }
    if !cfg["search"].is_null() && !cfg["search"].is_object() {
        return Err(invalid("search 必须是对象"));
    }
    if let Some(value) = cfg.get_mut("image_generation_default") {
        image_setting(value)?;
    }
    if let Some(value) = cfg.get_mut("midi_preview") {
        midi_preview_setting(value)?;
    }
    if let Some(value) = cfg.get_mut("video_generation_default") {
        video_setting(value)?;
    }
    for (name, p) in cfg["providers"].as_object_mut().unwrap() {
        for key in ["base_url", "api_key"] {
            optional(p, key)?;
        }
        if !p["kind"].is_null() && !p["kind"].is_string() {
            p["kind"] = json!(p["kind"].to_string());
        }
        if field(p, "kind").is_empty() {
            for k in [
                "provider_id",
                "image_discovery_status",
                "image_discovered_at",
            ] {
                optional(p, k)?;
            }
            if !p["image_models"].is_null() {
                strings(&p["image_models"], "image_models")?;
            }
            if !p["video_models"].is_null() {
                strings(&p["video_models"], "video_models")?;
            }
            if !p["video_generation"].is_null() && !p["video_generation"].is_boolean() {
                return Err(invalid(format!("provider {name} 的 video_generation 必须是布尔值")));
            }
            if let Some(keys) = p["video_models"].as_array() {
                if keys.iter().any(|v| v.as_str().is_none_or(|s| s.trim().is_empty())) {
                    return Err(invalid(format!("provider {name} 的 video_models 必须是非空模型 ID")));
                }
            }
            if !p["credential_revision"].is_null() && !p["credential_revision"].is_i64() {
                return Err(invalid(format!(
                    "provider {name} 的 credential_revision 必须是整数"
                )));
            }
        } else {
            trim_optional(p, "command");
        }
        if p["discovered_at"].as_str().is_none_or(str::is_empty) {
            p.as_object_mut().unwrap().remove("discovered_at");
        }
    }
    for (name, t) in cfg["agent_types"].as_object_mut().unwrap() {
        for (_, column) in compaction::FIELDS {
            optional(t, column)?;
        }
        for k in ["system_prompt", "thinking_effort"] {
            optional(t, k)?;
        }
        if !t["max_context_tokens"].is_null() && !t["max_context_tokens"].is_i64() {
            return Err(invalid(format!(
                "模板 {name} 的 max_context_tokens 必须是整数"
            )));
        }
        if !t["prompt_composition"].is_null() && !t["prompt_composition"].is_object() {
            return Err(invalid(format!(
                "模板 {name} 的 prompt_composition 必须是对象"
            )));
        }
        if !t["standing_requirements"].is_null()
            && strings(&t["standing_requirements"], "standing_requirements")?.is_empty()
        {
            t.as_object_mut().unwrap().remove("standing_requirements");
        }
        if let Some(choices) = t.get("tool_overrides") { video_tools::validate(choices,false)?; }
        if t["tools_explicit"] != true {
            t.as_object_mut().unwrap().remove("tools_explicit");
        }
        if let Some(value) = t.get_mut("image_generation_model") {
            image_setting(value)?;
        }
        if let Some(value) = t.get_mut("video_generation_model") {
            video_setting(value)?;
        }
        trim_optional(t, "avatar_path");
        if !t["peer_notes"].is_null() && !t["peer_notes"].is_string() {
            return Err(invalid(format!("模板 {name} 的 peer_notes 必须是字符串")));
        }
        // 手填配置：显式 null 与纯空白都移除键（不留空值），其余去首尾空白后保留长度与控制字符校验。
        trim_optional(t, "peer_notes");
        if let Some(raw) = t["peer_notes"].as_str().map(str::to_owned) {
            match templates::peer_notes_text(&raw)? {
                Some(text) => t["peer_notes"] = json!(text),
                None => {
                    t.as_object_mut().unwrap().remove("peer_notes");
                }
            }
        }
        if let Some(v) = t.get_mut("input_modalities") {
            let mut modes = vec![];
            for mode in v.as_array().into_iter().flatten() {
                if mode != "text" && mode != "image" {
                    modes.clear();
                    break;
                }
                if !modes.contains(mode) {
                    modes.push(mode.clone());
                }
            }
            *v = if modes.is_empty() {
                json!(["text"])
            } else {
                Value::Array(modes)
            };
        }
    }
    Ok(())
}

fn trim_optional(v: &mut Value, k: &str) {
    if let Some(s) = v[k].as_str().map(str::trim).filter(|s| !s.is_empty()) {
        v[k] = json!(s)
    } else {
        v.as_object_mut().unwrap().remove(k);
    }
}

fn profile(cfg: &Value) -> Value {
    let p = &cfg["profile"];
    let id = p["user_id"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let avatar = p["avatar_path"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    json!({"avatarPath":avatar,"userId":id,"identitySeed":id.unwrap_or("local-user")})
}

pub(super) fn avatar(root: &Path, path: &str) -> Result<String, RpcError> {
    let path = Path::new(path);
    let root = root.join("attachments");
    if !path.is_absolute()
        || !path.is_file()
        || !path
            .canonicalize()?
            .starts_with(root.canonicalize().map_err(|_| invalid("附件目录不可用"))?)
    {
        return Err(invalid("头像路径必须是附件目录中的现有文件"));
    }
    Ok(path.to_string_lossy().into_owned())
}

pub(super) fn target(cfg: &Value, v: &Value) -> RpcResult {
    if v.is_null() {
        return Ok(Value::Null);
    }
    let id = text(v, "provider_id")?.trim();
    let model = text(v, "model")?.trim();
    let source = text(v, "source")?;
    if !matches!(source, "catalog" | "manual") {
        return Err(invalid("生图模型来源必须为 catalog 或 manual"));
    }
    let p = cfg["providers"]
        .as_object()
        .and_then(|m| {
            m.values()
                .find(|p| p["provider_id"] == id && field(p, "kind").is_empty())
        })
        .ok_or_else(|| invalid("生图 Provider 已不存在"))?;
    if source == "catalog"
        && !p["image_models"]
            .as_array()
            .is_some_and(|a| a.iter().any(|v| v == model))
    {
        return Err(invalid(format!("生图目录中不存在 {model}")));
    }
    Ok(json!({"provider_id":id,"model":model,"source":source}))
}

fn midi_preview_setting(value: &mut Value) -> Result<(), RpcError> {
    if value.is_null() {
        return Ok(());
    }
    let object = value
        .as_object()
        .ok_or_else(|| invalid("midi_preview 必须是对象或 null"))?;
    let fluidsynth = object
        .get("fluidsynthPath")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| invalid("midi_preview 缺少 fluidsynthPath"))?;
    let soundfont = object
        .get("soundfontPath")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| invalid("midi_preview 缺少 soundfontPath"))?;
    *value = json!({"fluidsynthPath": fluidsynth, "soundfontPath": soundfont});
    Ok(())
}

fn midi_preview_view(cfg: &Value, paths: bool) -> Value {
    let preview = &cfg["midi_preview"];
    let configured = preview.is_object()
        && preview["fluidsynthPath"]
            .as_str()
            .is_some_and(|s| !s.is_empty())
        && preview["soundfontPath"]
            .as_str()
            .is_some_and(|s| !s.is_empty());
    if paths && configured {
        json!({
            "configured": true,
            "fluidsynthPath": preview["fluidsynthPath"],
            "soundfontPath": preview["soundfontPath"],
        })
    } else {
        json!({"configured": configured})
    }
}

impl Core {
    /// Persist or clear `midi_preview` in config.json. Only structural checks
    /// run here; file existence is checked when previewing is configured or
    /// rendered, so deleting a SoundFont never breaks startup.
    pub(crate) fn set_midi_preview(&self, preview: Option<(&str, &str)>) -> RpcResult {
        let mut active = self
            .config_guard
            .lock()
            .map_err(|_| internal("配置锁不可用"))?;
        let mut raw: Value = match fs::read(&self.config) {
            Ok(bytes) => serde_json::from_slice(
                bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&bytes),
            )
            .map_err(|_| invalid("配置文件不是有效 JSON"))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && active.is_none() => {
                json!({"version":1,"providers":{},"agent_types":{}})
            }
            _ => return Err(invalid("无法读取当前配置文件，拒绝覆盖")),
        };
        if !raw.is_object() {
            return Err(invalid("配置文件不是对象"));
        }
        match preview {
            Some((fluidsynth, soundfont)) => {
                raw["midi_preview"] = json!({
                    "fluidsynthPath": fluidsynth.trim(),
                    "soundfontPath": soundfont.trim(),
                });
            }
            None => {
                raw.as_object_mut().unwrap().remove("midi_preview");
            }
        }
        let (runtime, _) = checked_config(raw.clone(), &self.config)
            .map_err(|_| invalid("原有配置未通过校验，未保存"))?;
        write(&self.config, &raw).map_err(|_| internal("保存试听配置失败"))?;
        *active = Some(runtime.clone());
        drop(active);
        event(self, "", "config.changed", json!({}));
        Ok(midi_preview_view(&runtime, true))
    }
}

pub(crate) fn grace(cfg: &Value) -> u64 {
    cfg["command"]["grace_ms"].as_u64().filter(|v| (1..=600_000).contains(v)).unwrap_or(5000)
}

fn redacted(core: &Core, cfg: &Value, preview_paths: bool) -> Value {
    let mut providers = json!({});
    for (name, p) in cfg["providers"].as_object().unwrap() {
        providers[name] = providers::public(p);
    }
    let mut types = json!({});
    for (name, t) in cfg["agent_types"].as_object().unwrap() {
        types[name] = templates::listed(cfg, name, t);
    }
    let screenshot = &cfg["browser"]["screenshot"];
    json!({
        "missing":!core.config.exists(),"configPath":core.config,"providers":providers,
        "command":{"grace_ms":grace(cfg)},"image_generation_default":cfg["image_generation_default"],"video_analysis_default":cfg["video_analysis_default"],
        "video_generation_default":cfg["video_generation_default"],
        "video_generation":super::super::tools::video_generation::catalog(cfg),"agentTypes":types,
        "tools":templates::tools(),"profile":profile(cfg),
        "midi_preview":midi_preview_view(cfg, preview_paths),
        "browser":{"screenshot":{
            "quality":screenshot["quality"].as_i64().filter(|v|(1..=100).contains(v)).unwrap_or(60),
            "maxWidth":screenshot["max_width"].as_i64().filter(|v|*v>=1).unwrap_or(1280),
            "intervalMs":screenshot["interval_ms"].as_i64().filter(|v|*v>=250).unwrap_or(1000),
        }}
    })
}

pub(super) fn handle(core: &Core, method: &str, p: &Value) -> RpcResult {
    change(core, method, p, false)
}
pub(super) fn change(core: &Core, method: &str, p: &Value, mobile: bool) -> RpcResult {
    let needs_db = matches!(
        method,
        "template.delete"
            | "template.save"
            | "template.patch"
            | "template.derive"
            | "template.peerNotes.draft"
    );
    let (mut active, conn) = if needs_db {
        let (a, c) = lock_config_and_db(core)?;
        (a, Some(c))
    } else {
        (
            core.config_guard
                .lock()
                .map_err(|_| internal("配置锁不可用"))?,
            None,
        )
    };
    let mut cfg = match method {
        // 严格只读的草稿统计：必须在 read_live 的迁移写回之前分流，
        // 不写回迁移、不写配置、不广播事件。
        "template.peerNotes.draft" => {
            let cfg = read_only(&core.config, &mut active)?;
            return templates::peer_notes_draft(conn.as_deref().unwrap(), &cfg, p);
        }
        _ => read_live(&core.config, &mut active)?,
    };
    let out = match method {
        "config.get" => return Ok(redacted(core, &cfg, p["_showPreviewPaths"] == json!(true))),
        "command.setGrace" => {
            let ms = p["graceMs"].as_u64().filter(|v| (1..=600_000).contains(v))
                .ok_or_else(|| invalid("同步等待时间需要 1–600000 毫秒的整数"))?;
            if !cfg["command"].is_null() && !cfg["command"].is_object() {
                return Err(invalid("command 配置必须为对象"));
            }
            cfg["command"]["grace_ms"] = json!(ms);
            json!({"graceMs":ms})
        }
        "config.save" => {
            if mobile {
                if p.get("addOnly").is_some(){return Err(invalid("仅限本机新增供应商"))}
                providers::check_mobile(&cfg, p)?;
            }
            providers::save(&mut cfg, p)?;
            Value::Null
        }
        "profile.save" => {
            let path = p["avatarPath"]
                .as_str()
                .ok_or_else(|| invalid("avatarPath 必填字符串"))?
                .trim();
            let mut next = json!({});
            if let Some(id) = cfg["profile"]["user_id"].as_str() {
                next["user_id"] = json!(id);
            }
            if !path.is_empty() {
                next["avatar_path"] = json!(avatar(&core.root, path)?);
            }
            if next == json!({}) {
                cfg.as_object_mut().unwrap().remove("profile");
            } else {
                cfg["profile"] = next;
            }
            json!({"profile":profile(&cfg)})
        }
        "videoAnalysis.setDefault"=>{
            let value=p.get("target").ok_or_else(||invalid("需要指定 target 或 null"))?;
            if value.is_null(){
                cfg.as_object_mut().unwrap().remove("video_analysis_default");
            }else{
                let (provider,model)=crate::native::video::analysis_target(&cfg,value)?;
                cfg["video_analysis_default"]=json!({"provider_id":provider["provider_id"],"model":model});
            }
            json!({"target":cfg["video_analysis_default"]})
        }
        "imageGeneration.setDefault" => {
            let target = target(
                &cfg,
                p.get("target").ok_or_else(|| invalid("缺 target 字段"))?,
            )?;
            if target.is_null() {
                cfg.as_object_mut()
                    .unwrap()
                    .remove("image_generation_default");
            } else {
                cfg["image_generation_default"] = target.clone();
            }
            json!({"target":target})
        }
        "videoGeneration.setDefault" => {
            let target = video_target(
                &cfg,
                p.get("target").ok_or_else(|| invalid("缺 target 字段"))?,
            )?;
            if target.is_null() {
                cfg.as_object_mut()
                    .unwrap()
                    .remove("video_generation_default");
            } else {
                cfg["video_generation_default"] = target.clone();
            }
            json!({"target":target})
        }
        "compactionStyle.save" | "compactionStyle.delete" => compaction_styles::modify(&mut cfg,method,p)?,
        "template.list" => return templates::list(core, &cfg, p),
        _ => templates::modify(&core.root, conn.as_deref().unwrap(), &mut cfg, method, p)?,
    };
    drop(conn);
    write(&core.config, &cfg)?;
    *active = Some(cfg.clone());
    if method != "profile.save" {
        super::super::mcp::apply(core, &cfg["mcp"]);
        event(core, "", "config.changed", json!({}));
    }
    Ok(if method == "config.save" {
        json!({"config":redacted(core,&cfg,!mobile)})
    } else {
        out
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn midi_preview_normalizes_structural_shape_without_probing_disk() {
        let mut cfg = json!({
            "providers": {}, "agent_types": {},
            "midi_preview": {
                "fluidsynthPath": "  C:/missing/fluidsynth.exe ",
                "soundfontPath": "C:/missing/deleted.sf2",
                "extra": "dropped"
            }
        });
        normalize(&mut cfg).unwrap();
        assert_eq!(
            cfg["midi_preview"],
            json!({
                "fluidsynthPath": "C:/missing/fluidsynth.exe",
                "soundfontPath": "C:/missing/deleted.sf2"
            })
        );
        for bad in [
            json!({"fluidsynthPath": "a.exe"}),
            json!({"soundfontPath": "a.sf2"}),
            json!({"fluidsynthPath": "", "soundfontPath": "a.sf2"}),
            json!({"fluidsynthPath": "a.exe", "soundfontPath": 3}),
            json!("a.exe"),
            json!([]),
        ] {
            let mut cfg = json!({"providers": {}, "agent_types": {}, "midi_preview": bad});
            assert!(normalize(&mut cfg).is_err(), "{bad}");
        }
        let mut cleared = json!({"providers": {}, "agent_types": {}, "midi_preview": null});
        normalize(&mut cleared).unwrap();
        assert_eq!(midi_preview_view(&cleared, true), json!({"configured": false}));
    }

    #[test]
    fn missing_soundfont_still_starts_and_preview_paths_are_redacted_by_default() {
        let root = std::env::temp_dir().join(new_id());
        fs::create_dir_all(&root).unwrap();
        let config = root.join("config.json");
        fs::write(
            &config,
            serde_json::to_vec(&json!({
                "providers": {}, "agent_types": {},
                "midi_preview": {
                    "fluidsynthPath": "C:/secret/fluidsynth.exe",
                    "soundfontPath": "C:/secret/missing.sf2"
                }
            }))
            .unwrap(),
        )
        .unwrap();
        let core = crate::native::fixture::core(&root);
        let hidden = redacted(&core, &super::super::load_config(&core).unwrap(), false);
        assert_eq!(hidden["midi_preview"], json!({"configured": true}));
        let shown = redacted(&core, &super::super::load_config(&core).unwrap(), true);
        assert_eq!(shown["midi_preview"]["fluidsynthPath"], "C:/secret/fluidsynth.exe");
        assert_eq!(shown["midi_preview"]["soundfontPath"], "C:/secret/missing.sf2");
        drop(core);
        let _ = fs::remove_dir_all(&root);
    }
}
