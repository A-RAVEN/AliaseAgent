use super::*;
use std::time::Duration;

fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn endpoint(raw: &str) -> Result<String, RpcError> {
    let mut base = raw.trim();
    let parsed = reqwest::Url::parse(base)
        .map_err(|_| invalid("网关地址必须是 http:// 或 https:// 的绝对地址"))?;
    if !matches!(parsed.scheme(), "http" | "https")
        || !parsed.has_host()
        || !base
            .to_ascii_lowercase()
            .starts_with(&format!("{}://", parsed.scheme()))
    {
        return Err(invalid("网关地址必须是 http:// 或 https:// 的绝对地址"));
    }
    while let Some(short) = base.strip_suffix('/').or_else(|| base.strip_suffix("/v1")) {
        base = short;
    }
    Ok(base.to_owned())
}

fn model(input: &Value) -> Option<Value> {
    let id = input["id"].as_str().filter(|s| !s.trim().is_empty())?;
    let list = |v: &Value| {
        v.as_array()
            .into_iter()
            .flatten()
            .filter_map(|s| s.as_str().map(str::to_owned))
            .collect::<Vec<_>>()
    };
    let mut out = json!({"id":id,"modalities":{"input":list(&input["modalities"]["input"]),"output":list(&input["modalities"]["output"])}});
    if !input["modalities"]["input"].as_array().is_some_and(|a| a.iter().all(|v|v.as_str().is_some_and(|s|!s.trim().is_empty()))) {
        out["modalities"]["input"]=json!([]);
    }
    for key in ["kind", "display_name"] {
        if input[key].is_string() {
            out[key] = input[key].clone();
        }
    }
    for key in ["max_output_tokens", "context_window"] {
        if input[key].as_i64().is_some_and(|n| n > 0) {
            out[key] = input[key].clone();
        }
    }
    if input["pricing"].is_object() {
        out["pricing"] = input["pricing"].clone();
    }
    if input["native_endpoints"].is_array() {
        out["native_endpoints"] = json!(list(&input["native_endpoints"]));
    }
    if let Some(levels) = input["supported_reasoning_levels"].as_array() {
        out["supported_reasoning_levels"] = json!(
            levels
                .iter()
                .filter_map(|e| e["effort"].as_str().map(|effort| json!({"effort":effort})))
                .collect::<Vec<_>>()
        );
    }
    for key in ["default_reasoning_effort", "defaultReasoningEffort"] {
        if let Some(s) = input[key].as_str().map(str::trim).filter(|v| !v.is_empty()) {
            out["default_reasoning_effort"] = json!(s);
            break;
        }
    }
    Some(out)
}

fn catalog(p: &Value) -> Vec<Value> {
    p["models"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(model)
        .collect()
}
fn timeouts(p: &Value) -> (i64, i64) {
    (
        p["startup_timeout_ms"]
            .as_i64()
            .filter(|v| (1000..=600000).contains(v))
            .unwrap_or(60000),
        p["shutdown_timeout_ms"]
            .as_i64()
            .filter(|v| (100..=60000).contains(v))
            .unwrap_or(5000),
    )
}

fn copy_images(before: &Value, after: &mut Value) {
    for k in [
        "provider_id",
        "image_models",
        "image_discovery_status",
        "image_discovered_at",
        "video_models",
        "video_generation", "video_manual", "video_enumerated",
    ] {
        if !before[k].is_null() {
            after[k] = before[k].clone();
        }
    }
    if !after["image_models"].is_array() {
        after["image_models"] = json!([]);
    }
    if !after["video_models"].is_array() {
        after["video_models"] = json!([]);
    }
    if !after["image_discovery_status"].is_string() {
        after["image_discovery_status"] = json!("unknown");
    }
}

pub(super) fn public(p: &Value) -> Value {
    let mut out = json!({"baseUrl":field(p,"base_url"),"hasApiKey":!field(p,"api_key").is_empty(),"models":catalog(p),"discoveredAt":p["discovered_at"]});
    if field(p, "kind").is_empty() {
        copy_images(p, &mut out);
    } else {
        let (startup, shutdown) = timeouts(p);
        out["kind"] = p["kind"].clone();
        out["command"] = p["command"].clone();
        out["startupTimeoutMs"] = json!(startup);
        out["shutdownTimeoutMs"] = json!(shutdown);
    }
    out
}

// Recheck under the same lock as the write. A stale permission decision must
// never authorize a new path after a concurrent desktop provider change.
pub(super) fn check_mobile(cfg: &Value, args: &Value) -> Result<(), RpcError> {
    for (raw, spec) in args["providers"].as_object().into_iter().flatten() {
        let kind = field(spec, "kind").trim();
        if !matches!(kind, "codex" | "antigravity") {
            continue;
        }
        let command = field(spec, "command").trim();
        let source = field(spec, "rename_from").trim();
        let name = if source.is_empty() {
            raw.trim()
        } else {
            source
        };
        let previous = &cfg["providers"][name];
        if command.is_empty()
            || command == (if kind=="codex" { "codex" } else { "agy" })
            || (previous["kind"] == kind && previous["command"] == command)
        {
            continue;
        }
        if kind == "antigravity" {
            if !super::super::chat::external::acp::known(Path::new(command)) {
                return Err(invalid("远程设置的 Antigravity 路径必须与电脑自动发现的 agy 安装一致"));
            }
        } else if !super::super::chat::external::known_codex(Path::new(command)) {
            return Err(invalid(
                "远程设置的 Codex 路径必须与电脑自动发现的 Codex 安装一致",
            ));
        }
    }
    Ok(())
}

// A save replaces the complete provider table. Validate every entry and
// reference before changing any caller-visible state or rewriting a file.
pub(super) fn save(cfg: &mut Value, args: &Value) -> Result<(), RpcError> {
    let specs = args["providers"]
        .as_object()
        .ok_or_else(|| invalid("providers 必须是对象"))?;
    let existing = &cfg["providers"];
    // Adding a local endpoint must not require a round trip of private settings.
    let add_only = match args.get("addOnly") {
        None => false,
        Some(Value::Bool(value)) => *value,
        _ => return Err(invalid("addOnly 必须为布尔值")),
    };
    let mut next = if add_only {existing.clone()} else {json!({})};
    let mut rename = std::collections::HashMap::new();
    for (raw, spec) in specs {
        let name = raw.trim();
        if name.is_empty() || !spec.is_object() || next.get(name).is_some() {
            return Err(invalid(format!("provider {name} 名称或配置无效")));
        }
        if name == templates::LOCAL && existing.get(name).is_none() {
            return Err(invalid("该名称已用于内置的本地 Codex"));
        }
        if name == templates::AGY && existing.get(name).is_none()
            && cfg["agent_types"].as_object().is_some_and(|types| types.values().any(|t| t["provider"] == name)) {
            return Err(invalid("该名称已被本地 Antigravity 模板引用，请换名登记"));
        }
        if add_only && spec.get("rename_from").is_some(){
            return Err(invalid("仅新增时不能改名"));
        }
        let kind = optional(spec, "kind")?.unwrap_or("").trim();
        if !matches!(kind, "" | "codex" | "antigravity") {
            return Err(invalid(format!("provider {name} 的 kind {kind} 不受支持，可用类型为 HTTP（留空）、codex、antigravity")));
        }
        let source = optional(spec, "rename_from")?
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(name);
        let old = &existing[source];
        if source != name
            && (old.is_null()
                || existing.get(name).is_some()
                || specs.contains_key(source)
                || rename.insert(source, name).is_some())
        {
            return Err(invalid(format!(
                "provider {source} 不存在或改名目标 {name} 已被占用"
            )));
        }
        let mut item = if !kind.is_empty() {
            let (startup, shutdown) = timeouts(spec);
            let mut item =
                json!({"kind":kind,"startup_timeout_ms":startup,"shutdown_timeout_ms":shutdown});
            let command = field(spec, "command").trim();
            if !command.is_empty() {
                item["command"] = json!(command);
            }
            item
        } else {
            let base = endpoint(text(spec, "base_url")?)?;
            let key = optional(spec, "api_key")?
                .map(str::trim)
                .filter(|k| !k.is_empty())
                .unwrap_or_else(|| field(old, "api_key"));
            if key.is_empty() {
                return Err(invalid(format!(
                    "请填写 API Key（provider {name} 是新增的，没有可沿用的旧密钥）"
                )));
            }
            let before = if field(old, "kind").is_empty() {
                old
            } else {
                &Value::Null
            };
            let same = key == field(before, "api_key")
                && endpoint(field(before, "base_url")).ok().as_ref() == Some(&base);
            let id = before["provider_id"]
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(new_id);
            let mut item = json!({"provider_id":id,"api_key":key,"base_url":base,"image_models":[],"image_discovery_status":"unknown"});
            let mut revision = before["credential_revision"].as_i64().unwrap_or(0);
            if same {
                copy_images(before, &mut item);
                if before["image_filter_verified"] == true {
                    item["image_filter_verified"] = json!(true);
                }
            } else {
                revision = revision.saturating_add(1);
            }
            if revision != 0 {
                item["credential_revision"] = json!(revision);
            }
            item
        };
        let changed_acp = (kind=="antigravity" || old["kind"]=="antigravity") && !old.is_null()
            && (old["kind"]!=kind || field(old,"command")!=field(&item,"command"));
        if !changed_acp && !spec["models"].is_null() {
            let items = spec["models"]
                .as_array()
                .ok_or_else(|| invalid("models 必须是数组"))?;
            let mut models = vec![];
            for (i, row) in items.iter().enumerate() {
                models.push(model(row).ok_or_else(|| {
                    invalid(format!("provider {name} 的 models[{i}] 缺字符串 id"))
                })?);
            }
            item["models"] = json!(models);
            item["discovered_at"] = json!(
                optional(spec, "discovered_at")?
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .unwrap_or_else(now)
            );
        } else if !changed_acp {
            for k in ["models", "discovered_at"] {
                if !old[k].is_null() {
                    item[k] = old[k].clone();
                }
            }
        }
        next[name] = item;
    }
    let mut types = cfg["agent_types"].clone();
    for t in types.as_object_mut().unwrap().values_mut() {
        if let Some(name) = rename.get(field(t, "provider")) {
            t["provider"] = json!(name);
        }
    }
    for (name, old) in existing.as_object().unwrap() {
        let replaced = rename.get(name.as_str()).copied().unwrap_or(name);
        let unavailable = next.get(replaced).is_none();
        let id = &old["provider_id"];
        let lost = !id.is_null() && next[replaced]["provider_id"] != *id;
        let mut refs = vec![];
        if lost && cfg["video_generation_default"]["provider_id"]==*id {refs.push("全局视频生成默认")}
        if lost && cfg["image_generation_default"]["provider_id"] == *id {
            refs.push("全局生图默认");
        }
        for (key, t) in types.as_object().unwrap() {
            if (unavailable && t["provider"] == name.as_str())
                || (lost && t["video_generation_model"]["provider_id"] == *id)
                || (lost && t["image_generation_model"]["provider_id"] == *id)
            {
                refs.push(key);
            }
        }
        if !refs.is_empty() {
            return Err(invalid(format!(
                "provider {name} 被 {} 引用，不能删除",
                refs.join("、")
            )));
        }
    }
    cfg["providers"] = next;
    cfg["agent_types"] = types;
    Ok(())
}

// A malformed directory is diagnostic evidence. Do not expose an error
// response body on HTTP failure, and redact any echoed request credential.
fn failure(reason: impl Into<String>) -> Value {
    json!({"ok":false,"entries":[],"dropped":0,"error":reason.into(),"preview":null,"totalChars":null,"omittedChars":null,"errorFilePath":null})
}
fn parsed(entries: Vec<Value>, dropped: usize) -> Value {
    json!({"ok":true,"entries":entries,"dropped":dropped,"error":null,"preview":null,"totalChars":null,"omittedChars":null,"errorFilePath":null})
}
fn nonstandard(core: &Core, raw: &str, limit: usize) -> Value {
    let dir = core.root.join("logs");
    let path = dir.join(format!(
        "model_discovery_error_{}-{}.txt",
        now_ms(),
        new_id()
    ));
    if let Err(e) = std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&path, raw)) {
        return failure(format!("该端点不是 magpie 标准目录，完整响应写入失败：{e}"));
    }
    let units: Vec<_> = raw.encode_utf16().collect();
    let preview = if units.len() <= limit {
        raw.to_owned()
    } else if limit < 2 {
        "…".into()
    } else {
        let start = (limit - 1) / 2;
        let end = units.len() - (limit - 1 - start);
        format!(
            "{}…{}",
            String::from_utf16_lossy(&units[..start]),
            String::from_utf16_lossy(&units[end..])
        )
    };
    let omitted = units.len().saturating_sub(preview.encode_utf16().count());
    let mut out = failure(format!(
        "该端点不是 magpie 标准目录，共 {} 字符，已略去 {omitted} 字符，完整内容见 {}",
        units.len(),
        path.display()
    ));
    out["preview"] = json!(preview);
    out["totalChars"] = json!(units.len());
    out["omittedChars"] = json!(omitted);
    out["errorFilePath"] = json!(path);
    out
}

async fn fetch(core: &Core, base: &str, key: &str, image: bool, limit: usize) -> Value {
    let client = match reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(30))
        .build()
    {
        Ok(c) => c,
        Err(_) => return failure("无法初始化模型目录连接"),
    };
    let url = format!("{base}/v1/models{}", if image { "?kind=image" } else { "" });
    let response = match client
        .get(url)
        .header("x-api-key", key)
        .header("anthropic-version", "2023-06-01")
        .send()
        .await
    {
        Ok(r) if r.status().as_u16() != 200 => {
            return failure(format!("HTTP {}", r.status().as_u16()));
        }
        Ok(r) => r,
        Err(e) if e.is_timeout() => return failure("模型目录连接或读取超时"),
        Err(_) => return failure("模型目录连接失败"),
    };
    let Ok(bytes) = response.bytes().await else {
        return failure("读取模型目录响应失败");
    };
    let raw = String::from_utf8_lossy(&bytes);
    let decoded = serde_json::from_str::<Value>(&raw).unwrap_or(Value::Null);
    let Some(entries) = decoded["data"].as_array() else {
        if image {
            return failure("无有效生图目录");
        }
        let clean = if key.is_empty() {
            raw.into_owned()
        } else {
            raw.replace(key, "[redacted]")
        };
        return nonstandard(core, &clean, limit);
    };
    let models: Vec<_> = entries.iter().filter_map(model).collect();
    let dropped = entries.len() - models.len();
    parsed(models, dropped)
}

fn is_image(e: &Value) -> bool {
    e["kind"] == "image"
        || e["native_endpoints"]
            .as_array()
            .is_some_and(|a| a.iter().any(|s| s == "/v1/images/generations"))
}

fn apply_images(provider: &mut Value, image: &Value, chat: &Value) {
    if image["ok"] != true {
        provider["image_discovery_status"] = json!("error");
        return;
    }
    let entries = image["entries"].as_array().unwrap();
    let mut ids = vec![];
    for m in entries.iter().filter(|m| is_image(m)) {
        if !ids.contains(&m["id"]) {
            ids.push(m["id"].clone());
        }
    }
    if ids.is_empty()
        && !(entries.is_empty()
            && image["dropped"] == 0
            && provider["image_filter_verified"] == true)
    {
        provider["image_discovery_status"] = json!("unknown");
        return;
    }
    if image["dropped"] == 0
        && !ids.is_empty()
        && entries.iter().all(is_image)
        && chat["ok"] == true
        && chat["entries"]
            .as_array()
            .is_some_and(|a| a.iter().any(|m| !is_image(m) && !ids.contains(&m["id"])))
    {
        provider["image_filter_verified"] = json!(true);
    }
    provider["image_models"] = json!(ids);
    provider["image_discovered_at"] = json!(now());
    provider["image_discovery_status"] = json!("ready");
}

fn commit(
    core: &Core,
    name: &str,
    old: &Value,
    chat: &Value,
    images: Option<&Value>,
    videos: Option<&Value>,
    save_chat: bool,
) -> RpcResult {
    let mut active = core
        .config_guard
        .lock()
        .map_err(|_| internal("配置锁不可用"))?;
    let mut cfg = config::read_live(&core.config, &mut active)?;
    if &cfg["providers"][name] != old {
        return Err(invalid("探测期间 Provider 已更新，请重新读取再保存"));
    }
    let target = &mut cfg["providers"][name];
    if let Some(image) = images {
        apply_images(target, image, chat);
    }
    if let Some(v) = videos {
        for name in ["video_models","video_generation","video_manual","video_enumerated"] {
            target[name]=v[name].clone();
        }
    }
    if save_chat && chat["ok"] == true {
        target["models"] = chat["entries"].clone();
        target["discovered_at"] = json!(
            chat["discoveredAt"]
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(now)
        );
    }
    let provider = target.clone();
    if old != &provider {
        config::write(&core.config, &cfg)?;
        *active = Some(cfg.clone());
        super::super::mcp::apply(core, &cfg["mcp"]);
        event(core, "", "config.changed", json!({}));
    }
    Ok(provider)
}

pub(super) async fn save_and_refresh(core: &Core, p: &Value, mobile: bool) -> RpcResult {
    let saved = config::change(core, "config.save", p, mobile)?;
    let mut changed = false;
    for (raw, spec) in p["providers"].as_object().unwrap() {
        if spec["models"].is_null() || matches!(field(spec, "kind").trim(), "codex" | "antigravity") {
            continue;
        }
        let name = raw.trim();
        let cfg = load_config(core)?;
        let old = &cfg["providers"][name];
        if old["provider_id"] != saved["config"]["providers"][name]["provider_id"] || old.is_null()
        {
            continue;
        }
        let image = fetch(
            core,
            &endpoint(field(old, "base_url"))?,
            field(old, "api_key"),
            true,
            1000,
        )
        .await;
        let chat = parsed(catalog(old), 0);
        commit(core, name, old, &chat, Some(&image), None, false)?;
        changed = true;
    }
    if changed {
        Ok(json!({"config":config::handle(core,"config.get",&json!({}))?}))
    } else {
        Ok(saved)
    }
}

pub(super) async fn probe(core: &Core, method: &str, p: &Value) -> RpcResult {
    let cfg = load_config(core)?;
    let limit = cfg["spill"]["preview_chars"].as_u64().unwrap_or(1000) as usize;
    if method == "provider.probeFetch" {
        let base = endpoint(text(p, "baseUrl")?)?;
        let mut out = fetch(core, &base, text(p, "apiKey")?.trim(), false, limit).await;
        out["providerName"] = json!(p["providerName"].as_str());
        return Ok(out);
    }
    let name = text(p, "providerName")?;
    let local_kind = templates::local_kind(&cfg,name);
    let local = local_kind.is_some();
    let old = if let Some(kind) = local_kind {
        json!({"kind":kind})
    } else {
        cfg["providers"]
            .get(name)
            .cloned()
            .ok_or_else(|| invalid(format!("provider {name} 不存在")))?
    };
    let (mut out, image) = if old["kind"] == "codex" {
        (codex_models(core, &old).await, None)
    } else if old["kind"] == "antigravity" {
        let catalog = match super::super::chat::external::acp::models(core,&old).await {
            Ok(entries) if !entries.is_empty() => {
                let mut result=parsed(entries,0);
                result["source"]=json!("acp");
                result["discoveredAt"]=json!(now());
                result
            }
            Ok(_) => failure("Antigravity 当前账号未返回模型目录，可手填模型或使用本地默认值"),
            Err(e) => failure(e.message),
        };
        (catalog, None)
    } else {
        let url = endpoint(field(&old, "base_url"))?;
        let key = field(&old, "api_key");
        let (chat, image) = tokio::join!(
            fetch(core, &url, key, false, limit),
            fetch(core, &url, key, true, limit)
        );
        (chat, Some(image))
    };
    let current = if local {
        old.clone()
    } else {
        let video = if p["video"]==true && image.is_some() {
            Some(crate::native::video_jobs::discover(&old).await?)
        }else{None};
        commit(core, name, &old, &out, image.as_ref(), video.as_ref(), true)?
    };
    if image.is_some() {
        copy_images(&current, &mut out);
    }
    let previous = catalog(&old);
    if out["ok"] != true {
        out["entries"] = json!(previous);
    }
    let after = out["entries"].as_array().unwrap();
    let added = after
        .iter()
        .filter(|m| !previous.iter().any(|old| old["id"] == m["id"]))
        .count();
    let updated = after
        .iter()
        .filter(|m| previous.iter().any(|old| old["id"] == m["id"] && old != *m))
        .count();
    let removed = previous
        .iter()
        .filter(|m| !after.iter().any(|new| new["id"] == m["id"]))
        .count();
    out["added"] = json!(added);
    out["updated"] = json!(updated);
    out["removed"] = json!(removed);
    out["providerName"] = json!(name);
    if !local {
        out["discoveredAt"] = current["discovered_at"].clone();
    }
    if out.get("source").is_none() {
        out["source"] = Value::Null;
    }
    Ok(out)
}
pub(super) use super::super::chat::external::codex_path;

async fn codex_models(core: &Core, p: &Value) -> Value {
    let reason = match super::super::chat::external::models(core, p).await {
        Ok(rows) => {
            let entries:Vec<_>=rows.iter().filter_map(|r|{
                let mut mapped=json!({"id":r.get("id").unwrap_or(&r["model"]),"display_name":r["displayName"],
                    "modalities":{"input":r["inputModalities"]},"defaultReasoningEffort":r["defaultReasoningEffort"]});
                if let Some(levels)=r["supportedReasoningEfforts"].as_array(){
                    mapped["supported_reasoning_levels"]=json!(levels.iter().filter_map(|v|v.as_str().or_else(||v["reasoningEffort"].as_str()).map(|e|json!({"effort":e}))).collect::<Vec<_>>());
                }
                model(&mapped)
            }).collect();
            if !entries.is_empty() {
                let dropped = rows.len() - entries.len();
                let mut out = parsed(entries, dropped);
                out["source"] = json!("model/list");
                out["discoveredAt"] = json!(now());
                return out;
            }
            "model/list 返回空目录".to_owned()
        }
        Err(e) if e.data.as_ref().is_some_and(|data| data["directoryIncomplete"] == true) => {
            return failure(format!("model/list 未完成，保留原目录：{e}"));
        }
        Err(e) => e.to_string(),
    };
    let path = match super::super::chat::external::catalog_cache(core) {
        Ok(path) => path,
        Err(e) => return failure(format!("model/list：{reason}，独立缓存目录不可用：{e}")),
    };
    let cache = match std::fs::read(&path)
        .map_err(RpcError::from)
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).map_err(RpcError::from))
    {
        Ok(v) => v,
        Err(e) => {
            return failure(format!(
                "model/list：{reason}，缓存 {}：{e}",
                path.display()
            ));
        }
    };
    let Some(rows) = cache["models"].as_array() else {
        return failure(format!("model/list：{reason}，缓存格式无效"));
    };
    let entries:Vec<_>=rows.iter().filter_map(|r|model(&json!({"id":r["slug"],"display_name":r["display_name"],
        "default_reasoning_effort":r["default_reasoning_level"],"supported_reasoning_levels":r["supported_reasoning_levels"]}))).collect();
    if entries.is_empty() {
        return failure(format!("model/list：{reason}，缓存中没有可用模型"));
    }
    let dropped = rows.len() - entries.len();
    let mut out = parsed(entries, dropped);
    out["source"] = json!("models_cache");
    out["discoveredAt"] = json!(
        cache["fetched_at"]
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(now)
    );
    out
}

#[test]
fn additive_local_provider_keeps_existing_records() {
    let mut cfg=json!({"providers":{"daily":{"private_option":"untouched","api_key":"kept"}},"agent_types":{}});
    let entry=cfg["providers"]["daily"].clone();
    let p=json!({"addOnly":true,"providers":{"local":{"api_key":"local","base_url":"http://127.0.0.1:18888"}}});
    save(&mut cfg,&p).unwrap();
    assert_eq!(cfg["providers"]["daily"],entry);
    let after=cfg.clone();
    assert!(save(&mut cfg,&p).is_err());
    let mut bad=p.clone();
    bad["addOnly"]=json!("true");
    assert!(save(&mut cfg,&bad).is_err());
    assert_eq!(after,cfg);
}
