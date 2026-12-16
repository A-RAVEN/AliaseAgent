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
    let mut cfg: Value =
        serde_json::from_slice(bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&bytes))
            .map_err(|e| internal(format!("配置文件 {} 解析失败：{e}", path.display())))?;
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
    if let Some(raw) = migration {
        write(path, &raw)?;
    }
    *active = Some(cfg.clone());
    Ok(cfg)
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
        if t["tools_explicit"] != true {
            t.as_object_mut().unwrap().remove("tools_explicit");
        }
        if let Some(value) = t.get_mut("image_generation_model") {
            image_setting(value)?;
        }
        trim_optional(t, "avatar_path");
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

pub(super) fn avatar(core: &Core, path: &str) -> Result<String, RpcError> {
    let path = Path::new(path);
    let root = core.root.join("attachments");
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

fn redacted(core: &Core, cfg: &Value) -> Value {
    let mut providers = json!({});
    for (name, p) in cfg["providers"].as_object().unwrap() {
        providers[name] = providers::public(p);
    }
    let mut types = json!({});
    for (name, t) in cfg["agent_types"].as_object().unwrap() {
        types[name] = templates::public(name, t);
    }
    let screenshot = &cfg["browser"]["screenshot"];
    json!({
        "missing":!core.config.exists(),"configPath":core.config,"providers":providers,
        "image_generation_default":cfg["image_generation_default"],"agentTypes":types,
        "tools":templates::tools(),"profile":profile(cfg),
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
    let mut active = core
        .config_guard
        .lock()
        .map_err(|_| internal("配置锁不可用"))?;
    let mut cfg = read_live(&core.config, &mut active)?;
    let out = match method {
        "config.get" => return Ok(redacted(core, &cfg)),
        "config.save" => {
            if mobile {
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
                next["avatar_path"] = json!(avatar(core, path)?);
            }
            if next == json!({}) {
                cfg.as_object_mut().unwrap().remove("profile");
            } else {
                cfg["profile"] = next;
            }
            json!({"profile":profile(&cfg)})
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
        "compactionStyle.save" | "compactionStyle.delete" => compaction_styles::modify(&mut cfg,method,p)?,
        "template.list" => return templates::list(core, &cfg, p),
        _ => templates::modify(core, &mut cfg, method, p)?,
    };
    write(&core.config, &cfg)?;
    *active = Some(cfg.clone());
    if method != "profile.save" {
        super::super::mcp::apply(core, &cfg["mcp"]);
        event(core, "", "config.changed", json!({}));
    }
    Ok(if method == "config.save" {
        json!({"config":redacted(core,&cfg)})
    } else {
        out
    })
}
