//! 视频生成目标目录与 Magpie 协议适配纯函数（change `add-async-video-generation` 1.1/1.3）。
//!
//! 只做解析与校验，不访问网络、不提交生成、不依赖响应正文或签名链接；
//! 配置读回与异步作业引擎共用这里的判定。
use super::*;

/// Magpie 网关暴露视频工具的 MCP 路径（与已配置网关同源）。
pub(in crate::native) const MCP_PATH: &str = "/mcp/magpie/image";
/// 网关默认路由不是固定模型：配置里 model 必须为空。
pub(in crate::native) const DEFAULT_ROUTE_LABEL: &str = "网关默认路由（不指定模型）";

fn nonempty(v: &Value) -> Option<&str> {
    v.as_str().map(str::trim).filter(|s| !s.is_empty())
}

fn gateway(p: &Value) -> bool {
    p.is_object() && p["kind"].as_str().unwrap_or("").is_empty()
}

// 明确的视频生成输出声明：只看 modalities.output 中的 video。
// modalities.input 的 video 只代表理解能力，绝不作为生成候选。
fn video_output(model: &Value) -> bool {
    model["modalities"]["output"]
        .as_array()
        .is_some_and(|a| a.iter().any(|v| v == "video"))
}

// 固定候选来源：目录中声明视频输出的模型，或专用视频生成目录 video_models。
fn push_id(ids: &mut Vec<String>, id: &str) {
    if !ids.iter().any(|x| x.as_str() == id) {
        ids.push(id.to_owned());
    }
}

fn provider_fixed(provider: &Value) -> Vec<String> {
    let mut ids: Vec<String> = vec![];
    for model in provider["models"].as_array().into_iter().flatten() {
        if provider["video_enumerated"] != true
            && video_output(model)
            && let Some(id) = nonempty(&model["id"])
        {
            push_id(&mut ids, id);
        }
    }
    for model in provider["video_models"].as_array().into_iter().flatten() {
        if let Some(id) = nonempty(model) {
            push_id(&mut ids, id);
        }
    }
    ids
}

// 视频服务的可用依据：目录/专用目录声明了视频输出，或服务显式声明 video_generation=true。
// 仅凭存在 generate_video 工具或可省略的 model 字段不能当作已配置视频服务。
fn video_evidence(provider: &Value) -> bool {
    provider["video_generation"] == true
        || provider["video_manual"] == true
        || !provider_fixed(provider).is_empty()
}

fn full_model(model: &str) -> bool {
    !model.chars().any(char::is_whitespace)
        && model
            .split_once('/')
            .is_some_and(|(provider, name)| !provider.is_empty() && !name.is_empty())
}

fn cap(ok: bool, reason: &str) -> Value {
    if ok {
        json!({"ok":true,"reason":Value::Null})
    } else {
        json!({"ok":false,"reason":reason})
    }
}

/// 视频生成目录（脱敏）：固定候选按 provider_id + 完整模型 ID 去重；
/// 网关默认路由每个服务最多一项并明确标为默认路由，不冒充固定模型。
/// 同时给出全局默认目标的可用性与禁用原因。
pub(in crate::native) fn catalog(cfg: &Value) -> Value {
    let mut candidates: Vec<Value> = vec![];
    let mut manual = vec![];
    let mut seen: HashSet<(String, String)> = HashSet::new();
    for (name, provider) in cfg["providers"].as_object().into_iter().flatten() {
        if !gateway(provider) {
            continue;
        }
        let Some(id) = nonempty(&provider["provider_id"]) else {
            continue;
        };
        let fixed = provider_fixed(provider);
        for model in &fixed {
            if seen.insert((id.to_owned(), model.clone())) {
                candidates.push(json!({
                    "provider_id": id, "provider": name, "model": model, "source": "catalog",
                    "label": format!("{name} / {model}"), "default_route": false,
                    "available": true, "reason": Value::Null,
                }));
            }
        }
        if provider["video_manual"] == true && provider["video_enumerated"] != true {
            manual.push(json!({"provider_id":id,"provider":name}));
        }
        if provider["video_generation"] == true {
            candidates.push(json!({
                "provider_id": id, "provider": name, "model": "", "source": "default",
                "label": format!("{name} / {DEFAULT_ROUTE_LABEL}"), "default_route": true,
                "available": true, "reason": Value::Null,
            }));
        }
    }
    let stored = &cfg["video_generation_default"];
    let default = if stored.is_null() {
        json!({"target": Value::Null, "available": false, "reason": "尚未设置视频生成目标"})
    } else {
        match target(cfg, stored) {
            Ok(value) => json!({"target": value, "available": true, "reason": Value::Null}),
            Err(error) => json!({"target": stored, "available": false, "reason": error.message}),
        }
    };
    json!({"candidates": candidates,"manual":manual, "default": default})
}

/// 校验并规范化视频生成目标：`{provider_id, model, source}` 或 null。
/// source: catalog（固定候选）/ manual（完整 provider/model 手填）/ default（网关默认路由）。
pub(in crate::native) fn target(cfg: &Value, value: &Value) -> RpcResult {
    if value.is_null() {
        return Ok(Value::Null);
    }
    let object = value
        .as_object()
        .ok_or_else(|| RpcError::invalid("视频生成目标必须是对象或 null"))?;
    if object
        .keys()
        .any(|k| !matches!(k.as_str(), "provider_id" | "model" | "source"))
    {
        return Err(RpcError::invalid(
            "视频生成目标只接受 provider_id、model、source",
        ));
    }
    let id = nonempty(&value["provider_id"])
        .ok_or_else(|| RpcError::invalid("视频生成目标缺少 provider_id"))?;
    let model = value["model"]
        .as_str()
        .ok_or_else(|| RpcError::invalid("视频生成目标缺少 model 字符串"))?
        .trim();
    let source = value["source"]
        .as_str()
        .ok_or_else(|| RpcError::invalid("视频生成目标缺少 source"))?;
    if !matches!(source, "catalog" | "manual" | "default") {
        return Err(RpcError::invalid(
            "视频生成目标来源必须为 catalog、manual 或 default",
        ));
    }
    let provider = cfg["providers"]
        .as_object()
        .and_then(|map| map.values().find(|p| p["provider_id"] == id && gateway(p)))
        .ok_or_else(|| RpcError::invalid("视频生成 Provider 已不存在"))?;
    let fixed = provider_fixed(provider);
    let evidence = video_evidence(provider);
    match source {
        "default" => {
            if !model.is_empty() {
                return Err(RpcError::invalid(
                    "网关默认路由不能指定模型，请改选固定模型",
                ));
            }
            if provider["video_generation"] != true {
                return Err(RpcError::invalid(
                    "未确认该服务提供视频生成，不能只凭工具存在或可省略的 model 使用网关默认路由",
                ));
            }
            Ok(json!({"provider_id": id, "model": "", "source": "default"}))
        }
        "catalog" => {
            if model.is_empty() || !fixed.iter().any(|m| m.as_str() == model) {
                return Err(RpcError::invalid(format!("视频生成目录中不存在 {model}")));
            }
            Ok(json!({"provider_id": id, "model": model, "source": "catalog"}))
        }
        _ => {
            if !full_model(model) {
                return Err(RpcError::invalid("手填视频模型需要完整 provider/model"));
            }
            if !evidence || provider["video_enumerated"] == true {
                return Err(RpcError::invalid("该服务未声明视频生成能力，不能手填模型"));
            }
            Ok(json!({"provider_id": id, "model": model, "source": "manual"}))
        }
    }
}

fn tool<'a>(tools: &'a Value, name: &str) -> Option<&'a Value> {
    tools["tools"]
        .as_array()?
        .iter()
        .find(|t| t["name"] == name)
}

fn accepts_string(prop: &Value) -> bool {
    prop["type"] == "string"
        || prop["type"]
            .as_array()
            .is_some_and(|a| a.iter().any(|v| v == "string"))
        || prop["enum"].as_array().is_some_and(|a| !a.is_empty())
}

fn is_required(schema: &Value, name: &str) -> bool {
    schema["required"]
        .as_array()
        .is_some_and(|a| a.iter().any(|v| v == name))
}

// 从 tools/list 响应声明 Magpie 适配器能力；保留每项不支持原因。
// 该版本没有视频取消工具，取消一律声明不支持，不能假装支持。
pub(in crate::native) fn capabilities(tools: &Value, base_url: &str) -> Value {
    let list = tools.get("result").unwrap_or(tools);
    let generate = tool(list, "generate_video");
    let query = tool(list, "generation_result");
    let submit = match generate {
        None => cap(false, "服务未提供 generate_video 工具"),
        Some(t) if t["inputSchema"].is_null() => {
            cap(false, "generate_video 未声明输入结构，无法确认提交参数")
        }
        Some(t) if accepts_string(&t["inputSchema"]["properties"]["prompt"]) => cap(true, ""),
        Some(_) => cap(false, "generate_video 未声明 prompt 文本参数"),
    };
    let first_frame = match generate {
        None => cap(false, "服务未提供 generate_video 工具"),
        Some(t) if accepts_string(&t["inputSchema"]["properties"]["image"]) => cap(true, ""),
        Some(_) => cap(false, "当前服务不支持首帧图片"),
    };
    let query_cap = match query {
        None => cap(false, "服务未提供 generation_result 工具"),
        Some(t) if t["inputSchema"].is_null() => {
            cap(false, "generation_result 未声明输入结构，无法确认查询参数")
        }
        Some(t) if accepts_string(&t["inputSchema"]["properties"]["id"]) => cap(true, ""),
        Some(_) => cap(false, "generation_result 未声明 id 查询参数"),
    };
    let base = reqwest::Url::parse(base_url.trim()).ok();
    let download = match &base {
        Some(u)
            if matches!(u.scheme(), "http" | "https")
                && u.host().is_some()
                && u.username().is_empty()
                && u.password().is_none()
                && u.query().is_none()
                && u.fragment().is_none() =>
        {
            cap(true, "")
        }
        _ => cap(false, "网关地址无效，无法校验视频下载地址"),
    };
    let cancel = cap(
        false,
        "该版本没有视频取消工具，无法确认远端停止，可能继续执行并计费",
    );
    let model = match generate {
        None => json!({"specifiable": false, "optional": false, "enumerated": [],
            "reason": "服务未提供 generate_video 工具"}),
        Some(t) => {
            let schema = &t["inputSchema"];
            let prop = &schema["properties"]["model"];
            if prop.is_null() || !accepts_string(prop) {
                json!({"specifiable": false, "optional": false, "enumerated": [],
                    "reason": "该服务不支持指定视频模型"})
            } else if let Some(entries) = prop["enum"].as_array() {
                // 只接受完整 provider/model；不截断、不按说明文字猜测。
                let enumerated: Vec<Value> = entries
                    .iter()
                    .filter_map(|v| nonempty(v))
                    .filter(|m| full_model(m))
                    .map(|m| json!(m))
                    .collect();
                if enumerated.is_empty() {
                    json!({"specifiable": false, "optional": !is_required(schema, "model"),
                        "enumerated": [], "reason": "服务未列出可指定的完整 provider/model"})
                } else {
                    json!({"specifiable": true, "optional": !is_required(schema, "model"),
                        "enumerated": enumerated, "reason": Value::Null})
                }
            } else if prop["type"] == "string"
                || prop["type"]
                    .as_array()
                    .is_some_and(|a| a.iter().any(|v| v == "string"))
            {
                json!({"specifiable": true, "optional": !is_required(schema, "model"),
                    "enumerated": [], "reason": Value::Null})
            } else {
                json!({"specifiable": false, "optional": false, "enumerated": [],
                    "reason": "该服务不支持指定视频模型"})
            }
        }
    };
    json!({
        "adapter": "magpie",
        "mcp_path": MCP_PATH,
        "submit": submit,
        "query": query_cap,
        "first_frame": first_frame,
        "download": download,
        "cancel": cancel,
        "model": model,
    })
}

fn data_image(value: &str) -> bool {
    let Some(rest) = value.strip_prefix("data:image/") else {
        return false;
    };
    let Some((mime, payload)) = rest.split_once(";base64,") else {
        return false;
    };
    !mime.is_empty()
        && mime
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
        && !payload.is_empty()
        && payload
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='))
}

/// 组装 generate_video 的 arguments（纯函数）：只接受 prompt、可选完整 provider/model、
/// 可选首帧 data URL；首帧不支持时拒绝而不是静默降级；绝不提交文件路径或外部地址。
pub(in crate::native) fn prepare_submit(
    caps: &Value,
    prompt: &str,
    model: Option<&str>,
    first_frame: Option<&str>,
) -> Result<Value, String> {
    if caps["submit"]["ok"] != true {
        return Err(caps["submit"]["reason"]
            .as_str()
            .filter(|s| !s.is_empty())
            .unwrap_or("该服务暂不支持提交视频生成")
            .to_owned());
    }
    if prompt.trim().is_empty() {
        return Err("视频生成需要非空 prompt".into());
    }
    let mut args = serde_json::Map::new();
    args.insert("prompt".into(), json!(prompt));
    match model {
        None => {
            if caps["model"]["optional"] != true {
                return Err(caps["model"]["reason"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .unwrap_or("该服务要求指定视频模型，不能省略")
                    .to_owned());
            }
        }
        Some(model) => {
            if caps["model"]["specifiable"] != true {
                return Err(caps["model"]["reason"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .unwrap_or("该服务不支持指定视频模型")
                    .to_owned());
            }
            if !full_model(model) {
                return Err("视频模型需要完整 provider/model".into());
            }
            if let Some(enumerated) = caps["model"]["enumerated"].as_array()
                && !enumerated.is_empty()
                && !enumerated.iter().any(|v| v == model)
            {
                return Err(format!("该服务未提供所选视频模型 {model}"));
            }
            args.insert("model".into(), json!(model));
        }
    }
    if let Some(image) = first_frame {
        if caps["first_frame"]["ok"] != true {
            return Err(caps["first_frame"]["reason"]
                .as_str()
                .filter(|s| !s.is_empty())
                .unwrap_or("当前服务不支持首帧图片")
                .to_owned());
        }
        if !data_image(image) {
            return Err(
                "首帧只接受 data:image/...;base64,... 的已授权图片，不接受文件路径或外部地址"
                    .into(),
            );
        }
        args.insert("image".into(), json!(image));
    }
    Ok(Value::Object(args))
}

fn task_id(id: &str) -> bool {
    id.strip_prefix("video_").is_some_and(|rest| {
        !rest.is_empty()
            && rest
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    })
}

pub(in crate::native) fn base_url(base: &str) -> Result<reqwest::Url, String> {
    let url = reqwest::Url::parse(base.trim())
        .map_err(|_| "网关地址无效，无法校验视频下载地址".to_owned())?;
    if !matches!(url.scheme(), "http" | "https")
        || url.host().is_none()
        || !matches!(url.path(), "/" | "/v1" | "/v1/")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err("网关地址无效，无法校验视频下载地址".into());
    }
    Ok(url)
}

/// 校验响应里的视频地址：同源、路径恰为 /v1/videos/<id>/content、与任务一致。
/// 返回宿主构造的同源内容路径（不含远端查询参数或签名链接）。
pub(in crate::native) fn download_target(
    base: &str,
    id: &str,
    url: &str,
) -> Result<String, String> {
    if !task_id(id) {
        return Err("视频任务 ID 无效".into());
    }
    let base = base_url(base)?;
    let parsed = reqwest::Url::parse(url).map_err(|_| "视频下载地址无效".to_owned())?;
    if parsed.scheme() != base.scheme()
        || parsed.origin() != base.origin()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
    {
        return Err("视频下载地址不是同一服务".into());
    }
    if parsed.path() != format!("/v1/videos/{id}/content") {
        return Err("视频下载地址与任务不一致".into());
    }
    Ok(format!(
        "{}/v1/videos/{id}/content",
        base.origin().ascii_serialization()
    ))
}

fn id_from_url(base: &str, url: &str) -> Option<String> {
    let base = base_url(base).ok()?;
    let parsed = reqwest::Url::parse(url).ok()?;
    if parsed.scheme() != base.scheme()
        || parsed.origin() != base.origin()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
    {
        return None;
    }
    let id = parsed
        .path()
        .strip_prefix("/v1/videos/")?
        .strip_suffix("/content")?;
    task_id(id).then(|| id.to_owned())
}

fn result_of(response: &Value) -> Option<&Value> {
    if let Some(result) = response.get("result") {
        return Some(result);
    }
    if response.get("_meta").is_some()
        || response.get("isError").is_some()
        || response.get("content").is_some()
    {
        return Some(response);
    }
    None
}

fn files_urls(result: &Value) -> Vec<&str> {
    result["_meta"]["usemagpie.ai/files"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|file| file["url"].as_str().or_else(|| file.as_str()))
        .collect()
}

fn meta_get<'a>(result: &'a Value, key: &str) -> Option<&'a Value> {
    result["_meta"].get(key)
}

fn pending_of(result: &Value) -> Option<Option<&str>> {
    meta_get(result, "usemagpie.ai/pending").map(|value| value.as_str().filter(|id| task_id(id)))
}

fn ambiguous(reason: &str, id: Option<&str>) -> Value {
    let mut out = json!({"status":"ambiguous","resubmittable":false,"reason":reason});
    if let Some(id) = id {
        out["id"] = json!(id);
    }
    out
}

/// 解析 tools/call（generate_video 提交）回来。只读 result._meta：
/// usemagpie.ai/pending（video_ 任务 ID）与 usemagpie.ai/files 的各条 url。
/// 两键矛盾、缺关联、isError 或失联都不能自动重发（resubmittable 恒为 false）。
pub(in crate::native) fn parse_submit(response: &Value, base: &str) -> Value {
    let Some(result) = result_of(response) else {
        return json!({"status":"unknown","resubmittable":false,
            "reason":"提交响应无法确认任务，可能已受理并计费，禁止自动重发"});
    };
    if result["isError"] == true {
        // Magpie also emits isError when waiting fails after acceptance.
        return json!({"status":"unknown","resubmittable":false,"reason":"未能确认视频生成结果，可能已计费"});
    }
    let urls = files_urls(result);
    match pending_of(result) {
        Some(Some(id)) => {
            if urls.is_empty() {
                return json!({"status":"pending","id":id,"resubmittable":false});
            }
            match urls
                .iter()
                .find_map(|url| download_target(base, id, url).ok())
            {
                Some(target) => {
                    json!({"status":"ready","id":id,"url":target,"resubmittable":false})
                }
                None => ambiguous("任务与文件关联不一致，禁止自动重发", None),
            }
        }
        Some(None) => ambiguous("任务 ID 格式无效，禁止自动重发", None),
        None => {
            if urls.is_empty() {
                return ambiguous("响应缺少任务关联，可能已受理，禁止自动重发", None);
            }
            for url in &urls {
                if let Some(id) = id_from_url(base, url)
                    && let Ok(target) = download_target(base, &id, url)
                {
                    return json!({"status":"ready","id":id,"url":target,"resubmittable":false});
                }
            }
            ambiguous("文件地址与任务关联无效，禁止自动重发", None)
        }
    }
}

/// 解析 generation_result 返回。保留已知任务 ID：查询失败或关联缺失不丢 ID、不重发。
pub(in crate::native) fn parse_result(response: &Value, expected: &str, base: &str) -> Value {
    if !task_id(expected) {
        return json!({"status":"invalid","resubmittable":false,"reason":"视频任务 ID 无效"});
    }
    let keep = json!({"status":"error","id":expected,"resubmittable":false,
        "reason":"查询失败，保留已有任务，稍后可用同一任务继续查询"});
    let Some(result) = result_of(response) else {
        return keep;
    };
    if result["isError"] == true {
        return keep;
    }
    let urls = files_urls(result);
    match pending_of(result) {
        Some(Some(id)) if id != expected => ambiguous(
            "查询返回的任务 ID 与已有记录不一致，保留已有任务",
            Some(expected),
        ),
        Some(None) => ambiguous("查询返回的任务 ID 格式无效，保留已有任务", Some(expected)),
        Some(Some(_)) => {
            if urls.is_empty() {
                return json!({"status":"pending","id":expected,"resubmittable":false});
            }
            match urls
                .iter()
                .find_map(|url| download_target(base, expected, url).ok())
            {
                Some(target) => {
                    json!({"status":"ready","id":expected,"url":target,"resubmittable":false})
                }
                None => ambiguous("文件与任务关联不一致，保留已有任务", Some(expected)),
            }
        }
        None => {
            if urls.is_empty() {
                return ambiguous("查询结果缺少任务关联，保留已有任务", Some(expected));
            }
            match urls
                .iter()
                .find_map(|url| download_target(base, expected, url).ok())
            {
                Some(target) => {
                    json!({"status":"ready","id":expected,"url":target,"resubmittable":false})
                }
                None => ambiguous("文件与任务关联不一致，保留已有任务", Some(expected)),
            }
        }
    }
}

/// 作业引擎入口：解析模板覆盖/全局默认目标，结合 tools/list 能力确认能否固定目标。
pub(in crate::native) fn resolve(
    cfg: &Value,
    template: &Value,
    tools: &Value,
    base_url: &str,
) -> Result<Value, String> {
    let configured = if template["video_generation_model"].is_null() {
        &cfg["video_generation_default"]
    } else {
        &template["video_generation_model"]
    };
    if configured.is_null() {
        return Err("未配置视频生成目标，请先在设置中选择视频生成模型".into());
    }
    let target = target(cfg, configured).map_err(|error| error.message)?;
    let caps = capabilities(tools, base_url);
    if target["source"] == "default" {
        if caps["model"]["optional"] != true {
            return Err("该服务要求指定视频模型，不能使用网关默认路由".into());
        }
        return Ok(
            json!({"provider_id": target["provider_id"], "model": Value::Null, "default_route": true}),
        );
    }
    if caps["model"]["specifiable"] != true {
        return Err(caps["model"]["reason"]
            .as_str()
            .filter(|s| !s.is_empty())
            .unwrap_or("该服务不支持指定视频模型")
            .to_owned());
    }
    let model = target["model"].as_str().unwrap_or("");
    if let Some(enumerated) = caps["model"]["enumerated"].as_array()
        && !enumerated.is_empty()
        && !enumerated.iter().any(|v| v == model)
    {
        return Err(format!("该服务未提供所选视频模型 {model}"));
    }
    Ok(json!({"provider_id": target["provider_id"], "model": model, "default_route": false}))
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: &str = "https://video.example.test";

    fn tool(name: &str, schema: Value) -> Value {
        json!({"name": name, "inputSchema": schema})
    }

    fn magpie_tools(model: Value, image: bool) -> Value {
        let mut properties = json!({"prompt": {"type": "string"}});
        if !model.is_null() {
            properties["model"] = model;
        }
        if image {
            properties["image"] = json!({"type": "string"});
        }
        json!({"tools": [
            tool("generate_video", json!({"type":"object","properties":properties,"required":["prompt"]})),
            tool("generation_result", json!({"type":"object","properties":{"id":{"type":"string"}},"required":["id"]})),
        ]})
    }

    fn cfg_with_two_sources() -> Value {
        json!({
            "providers": {
                "alpha": {"provider_id": "prov-a", "video_generation":true, "api_key": "redacted-a", "base_url": "https://a.example.test",
                    "models": [{"id": "shared/video-1", "modalities": {"input": ["text"], "output": ["video"]}}],
                    "video_models": ["shared/video-1", "alpha/only"]},
                "beta": {"provider_id": "prov-b", "video_generation":true, "api_key": "redacted-b", "base_url": "https://b.example.test",
                    "models": [{"id": "shared/video-1", "modalities": {"input": ["text"], "output": ["video"]}}]},
                "img": {"provider_id": "prov-i", "api_key": "k", "base_url": "https://i.example.test",
                    "image_models": ["img/only"]},
                "codex": {"provider_id": "prov-c", "kind": "codex", "video_models": ["codex/video"]},
            },
            "video_analysis_default": {"provider_id": "prov-a", "model": "shared/video-1"},
        })
    }

    #[test]
    fn catalog_lists_only_explicit_video_outputs_and_dedupes_by_provider_and_model() {
        let mut cfg = cfg_with_two_sources();
        cfg["providers"]["alpha"]["models"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id": "alpha/input-only", "modalities": {"input": ["video"], "output": ["text"]}}));
        let out = catalog(&cfg);
        let list = out["candidates"].as_array().unwrap();
        let fixed: Vec<_> = list.iter().filter(|c| c["source"] == "catalog").collect();
        // 同名来源保留两个；video_models 里的重复项不重复列出。
        let pairs: Vec<_> = fixed
            .iter()
            .map(|c| {
                (
                    c["provider_id"].as_str().unwrap(),
                    c["model"].as_str().unwrap(),
                )
            })
            .collect();
        assert_eq!(
            pairs,
            vec![
                ("prov-a", "shared/video-1"),
                ("prov-a", "alpha/only"),
                ("prov-b", "shared/video-1")
            ]
        );
        // 仅支持视频输入的模型、图片目录、Codex 外部 provider 都不列为候选。
        let text = out.to_string();
        assert!(!text.contains("input-only"));
        assert!(!text.contains("img/only"));
        assert!(!text.contains("codex/video"));
        // 每个有视频依据的服务最多一个网关默认路由项，model 为空且明确标为默认路由。
        let defaults: Vec<_> = list.iter().filter(|c| c["source"] == "default").collect();
        assert_eq!(defaults.len(), 2);
        for item in defaults {
            assert_eq!(item["model"], "");
            assert_eq!(item["default_route"], true);
            assert!(item["label"].as_str().unwrap().contains("网关默认路由"));
        }
        // 只把模型名或 video_analysis_default 当依据的服务不会出现候选。
        let bare = json!({"providers": {"p": {"provider_id": "p1", "models": [{"id": "video-model"}]}},
            "video_analysis_default": {"provider_id": "p1", "model": "video-model"}});
        assert_eq!(catalog(&bare)["candidates"], json!([]));
        assert_eq!(catalog(&bare)["default"]["available"], false);
    }

    #[test]
    fn target_binds_provider_id_and_rejects_unavailable_or_unconfirmed_choices() {
        let mut cfg = cfg_with_two_sources();
        // 同名来源各绑各的 provider_id。
        assert_eq!(
            target(
                &cfg,
                &json!({"provider_id": "prov-b", "model": "shared/video-1", "source": "catalog"})
            )
            .unwrap()["provider_id"],
            "prov-b"
        );
        assert_eq!(target(&cfg, &Value::Null).unwrap(), Value::Null);
        // 多余字段（如私有 note/凭据）被拒绝，不会进入配置。
        let err = target(&cfg, &json!({"provider_id": "prov-a", "model": "alpha/only", "source": "catalog", "note": "private"})).unwrap_err();
        assert!(err.message.contains("只接受"));
        // 目录里没有的固定模型被拒绝。
        let err = target(
            &cfg,
            &json!({"provider_id": "prov-b", "model": "alpha/only", "source": "catalog"}),
        )
        .unwrap_err();
        assert!(err.message.contains("目录中不存在"));
        // 手填必须是完整 provider/model。
        assert!(
            target(
                &cfg,
                &json!({"provider_id": "prov-a", "model": "only", "source": "manual"})
            )
            .is_err()
        );
        assert_eq!(
            target(
                &cfg,
                &json!({"provider_id": "prov-a", "model": "other/model", "source": "manual"})
            )
            .unwrap()["model"],
            "other/model"
        );
        // 默认路由不能冒充固定模型，且需要视频依据。
        assert!(
            target(
                &cfg,
                &json!({"provider_id": "prov-a", "model": "shared/video-1", "source": "default"})
            )
            .is_err()
        );
        assert!(
            target(
                &cfg,
                &json!({"provider_id": "prov-a", "model": "", "source": "default"})
            )
            .is_ok()
        );
        cfg["providers"]["alpha"]["video_generation"] = json!(false);
        assert!(
            target(
                &cfg,
                &json!({"provider_id":"prov-a","model":"","source":"default"})
            )
            .is_err()
        );
        assert_eq!(
            catalog(&cfg)["candidates"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|c| c["source"] == "default")
                .count(),
            1
        );
        cfg["providers"]["alpha"]["video_models"] = json!([]);
        cfg["providers"]["alpha"]["models"] = json!([]);
        let err = target(
            &cfg,
            &json!({"provider_id": "prov-a", "model": "", "source": "default"}),
        )
        .unwrap_err();
        assert!(err.message.contains("未确认该服务提供视频生成"));
        // provider 消失后目标不可用且有可读原因，不切换到别的来源。
        // 外部调用目标（kind=codex/antigravity 等外部 provider）即使有视频目录也不是可选生成目标。
        assert!(
            target(
                &cfg,
                &json!({"provider_id": "prov-c", "model": "codex/video", "source": "catalog"})
            )
            .is_err()
        );
        assert!(
            target(
                &cfg,
                &json!({"provider_id": "prov-c", "model": "codex/video", "source": "manual"})
            )
            .is_err()
        );
        cfg["providers"].as_object_mut().unwrap().remove("alpha");
        let err = target(
            &cfg,
            &json!({"provider_id": "prov-a", "model": "alpha/only", "source": "catalog"}),
        )
        .unwrap_err();
        assert!(err.message.contains("不存在"));
        let stored = json!({"providers": cfg["providers"].clone(),
            "video_generation_default": {"provider_id": "prov-a", "model": "alpha/only", "source": "catalog"}});
        let read = catalog(&stored);
        assert_eq!(read["default"]["available"], false);
        assert!(
            read["default"]["reason"]
                .as_str()
                .unwrap()
                .contains("不存在")
        );
    }

    #[test]
    fn capabilities_report_missing_tools_first_frame_and_no_video_cancel() {
        let full = capabilities(&magpie_tools(json!({"type":"string"}), true), BASE);
        assert_eq!(full["submit"]["ok"], true);
        assert_eq!(full["query"]["ok"], true);
        assert_eq!(full["first_frame"]["ok"], true);
        assert_eq!(full["download"]["ok"], true);
        assert_eq!(full["cancel"]["ok"], false);
        assert!(
            full["cancel"]["reason"]
                .as_str()
                .unwrap()
                .contains("没有视频取消工具")
        );
        assert!(full["cancel"]["reason"].as_str().unwrap().contains("计费"));
        assert_eq!(full["model"]["specifiable"], true);
        assert_eq!(full["model"]["optional"], true);
        // 无 image 参数：首帧不支持并保留原因。
        let no_image = capabilities(&magpie_tools(json!({"type":"string"}), false), BASE);
        assert_eq!(no_image["first_frame"]["ok"], false);
        assert!(
            no_image["first_frame"]["reason"]
                .as_str()
                .unwrap()
                .contains("不支持首帧图片")
        );
        // 缺工具：提交与查询给出可读原因。
        let empty = capabilities(&json!({"tools": []}), BASE);
        assert_eq!(empty["submit"]["ok"], false);
        assert!(
            empty["submit"]["reason"]
                .as_str()
                .unwrap()
                .contains("generate_video")
        );
        assert_eq!(empty["query"]["ok"], false);
        assert!(
            empty["query"]["reason"]
                .as_str()
                .unwrap()
                .contains("generation_result")
        );
        // 无效网关地址无法校验下载。
        assert_eq!(
            capabilities(&magpie_tools(json!({"type":"string"}), true), "file:///x")["download"]["ok"],
            false
        );
    }

    #[test]
    fn model_enum_only_keeps_complete_provider_model_targets() {
        let tools = magpie_tools(
            json!({"type": "string", "enum": ["video-1", "prov-a/one", "prov-b/two"]}),
            true,
        );
        let caps = capabilities(&tools, BASE);
        assert_eq!(
            caps["model"]["enumerated"],
            json!(["prov-a/one", "prov-b/two"])
        );
        assert_eq!(caps["model"]["specifiable"], true);
        // 只有不完整短名时不能保证固定目标。
        let short = capabilities(
            &magpie_tools(json!({"type": "string", "enum": ["video-1"]}), true),
            BASE,
        );
        assert_eq!(short["model"]["specifiable"], false);
        assert!(
            short["model"]["reason"]
                .as_str()
                .unwrap()
                .contains("完整 provider/model")
        );
        // generate_video 没有 model 参数：不支持指定模型，只能走已确认的默认路由。
        let none = capabilities(&magpie_tools(Value::Null, true), BASE);
        assert_eq!(none["model"]["specifiable"], false);
        assert_eq!(none["model"]["optional"], false);
        // required 含 model 时可指定但不能省略。
        let required = json!({"tools": [tool("generate_video", json!({"type":"object",
            "properties":{"prompt":{"type":"string"},"model":{"type":"string"}},"required":["prompt","model"]})),
            tool("generation_result", json!({"type":"object","properties":{"id":{"type":"string"}}}))]});
        let caps = capabilities(&required, BASE);
        assert_eq!(caps["model"]["specifiable"], true);
        assert_eq!(caps["model"]["optional"], false);
    }

    #[test]
    fn prepare_submit_rejects_unsupported_or_unsafe_inputs_without_downgrade() {
        let full = capabilities(&magpie_tools(json!({"type":"string"}), true), BASE);
        let png = "data:image/png;base64,iVBORw0KGgo=";
        let args = prepare_submit(&full, "一只猫", Some("prov-a/one"), Some(png)).unwrap();
        assert_eq!(
            args,
            json!({"prompt":"一只猫","model":"prov-a/one","image":png})
        );
        // 省略 model（网关默认路由）只在协议允许省略时成立。
        assert_eq!(
            prepare_submit(&full, "一只猫", None, None).unwrap(),
            json!({"prompt":"一只猫"})
        );
        let required = capabilities(&magpie_tools(json!({"type":"string"}), true), BASE);
        let mut required = required;
        required["model"]["optional"] = json!(false);
        let err = prepare_submit(&required, "一只猫", None, None).unwrap_err();
        assert!(err.contains("要求指定视频模型"));
        // 首帧不支持：拒绝且不静默删掉首帧。
        let no_image = capabilities(&magpie_tools(json!({"type":"string"}), false), BASE);
        let err = prepare_submit(&no_image, "一只猫", None, Some(png)).unwrap_err();
        assert!(err.contains("不支持首帧图片"));
        // 首帧只接受 data URL，不接受文件路径或外部地址。
        for bad in [
            "C:/pic.png",
            "/tmp/pic.png",
            "https://example.test/pic.png",
            "file:///pic.png",
            "data:text/plain;base64,QQ==",
        ] {
            let err = prepare_submit(&full, "一只猫", None, Some(bad)).unwrap_err();
            assert!(err.contains("data:image"), "{bad}");
        }
        // 不完整模型或不在枚举中的模型被拒绝。
        assert!(
            prepare_submit(&full, "一只猫", Some("video-1"), None)
                .unwrap_err()
                .contains("完整 provider/model")
        );
        let capped = capabilities(
            &magpie_tools(json!({"type":"string","enum":["prov-a/one"]}), true),
            BASE,
        );
        assert!(
            prepare_submit(&capped, "一只猫", Some("prov-a/two"), None)
                .unwrap_err()
                .contains("未提供所选视频模型")
        );
        // 能力缺失与空 prompt。
        let empty = capabilities(&json!({"tools": []}), BASE);
        assert!(
            prepare_submit(&empty, "一只猫", None, None)
                .unwrap_err()
                .contains("generate_video")
        );
        assert!(
            prepare_submit(&full, "   ", None, None)
                .unwrap_err()
                .contains("prompt")
        );
    }

    #[test]
    fn submit_response_reads_only_meta_and_never_claims_auto_resubmit() {
        let pending = json!({"result": {"content": [{"type":"text","text":"video_fake https://evil.test/x"}],
            "_meta": {"usemagpie.ai/pending": "video_abc123"}}});
        assert_eq!(
            parse_submit(&pending, BASE),
            json!({"status":"pending","id":"video_abc123","resubmittable":false})
        );
        // 立即完成：files 里同源 /v1/videos/<id>/content，忽略签名查询串并重建同源地址。
        let ready = json!({"result": {"_meta": {"usemagpie.ai/files": [
            {"url": "https://video.example.test/v1/videos/video_done1/content?signature=secret"}]}}});
        assert_eq!(
            parse_submit(&ready, BASE),
            json!({"status":"ready","id":"video_done1",
            "url": "https://video.example.test/v1/videos/video_done1/content","resubmittable":false})
        );
        // pending 与 files 一致时直接可交付。
        let both = json!({"result": {"_meta": {"usemagpie.ai/pending": "video_done1",
            "usemagpie.ai/files": [{"url": "https://video.example.test/v1/videos/video_done1/content"}]}}});
        assert_eq!(parse_submit(&both, BASE)["status"], "ready");
        // 两键矛盾或异源地址：不得自动重发。
        let conflict = json!({"result": {"_meta": {"usemagpie.ai/pending": "video_abc123",
            "usemagpie.ai/files": [{"url": "https://video.example.test/v1/videos/video_other/content"}]}}});
        assert_eq!(parse_submit(&conflict, BASE)["status"], "ambiguous");
        assert_eq!(parse_submit(&conflict, BASE)["resubmittable"], false);
        let foreign = json!({"result": {"_meta": {"usemagpie.ai/files": [
            {"url": "https://evil.test/v1/videos/video_done1/content"}]}}});
        assert_eq!(parse_submit(&foreign, BASE)["status"], "ambiguous");
        // 缺少关联、非法 ID、isError、失联分别处理；正文里的链接不作依据。
        assert_eq!(
            parse_submit(&json!({"result": {"_meta": {}}}), BASE)["status"],
            "ambiguous"
        );
        assert_eq!(
            parse_submit(
                &json!({"result": {"_meta": {"usemagpie.ai/pending": "img_1"}}}),
                BASE
            )["status"],
            "ambiguous"
        );
        let interrupted = json!({"result":{"isError":true,"content":[{"type":"text","text":"the call ended before the video was made: call generation_result with id video_x"}]}});
        let uncertain = parse_submit(&interrupted, BASE);
        assert_eq!(uncertain["status"], "unknown");
        assert!(uncertain["id"].is_null());
        assert_eq!(uncertain["resubmittable"], false);
        assert_eq!(parse_submit(&json!({}), BASE)["status"], "unknown");
        assert_eq!(parse_submit(&json!({}), BASE)["resubmittable"], false);
    }

    #[test]
    fn result_response_keeps_known_task_and_validates_same_origin_content() {
        let running = json!({"result": {"_meta": {"usemagpie.ai/pending": "video_abc123"}}});
        assert_eq!(
            parse_result(&running, "video_abc123", BASE),
            json!({"status":"pending","id":"video_abc123","resubmittable":false})
        );
        let done = json!({"result": {"_meta": {"usemagpie.ai/files": [
            {"url": "https://video.example.test/v1/videos/video_abc123/content"}]}}});
        assert_eq!(
            parse_result(&done, "video_abc123", BASE)["url"],
            "https://video.example.test/v1/videos/video_abc123/content"
        );
        // 查询失败保留已有 ID，不重发、不换任务。
        let lost = parse_result(&json!({}), "video_abc123", BASE);
        assert_eq!(lost["status"], "error");
        assert_eq!(lost["id"], "video_abc123");
        assert_eq!(lost["resubmittable"], false);
        assert_eq!(
            parse_result(&json!({"result": {"isError": true}}), "video_abc123", BASE)["id"],
            "video_abc123"
        );
        // 别的任务 ID 或异源文件都不采纳。
        let other = json!({"result": {"_meta": {"usemagpie.ai/pending": "video_other"}}});
        assert_eq!(
            parse_result(&other, "video_abc123", BASE)["status"],
            "ambiguous"
        );
        let foreign = json!({"result": {"_meta": {"usemagpie.ai/files": [
            {"url": "https://evil.test/v1/videos/video_abc123/content"}]}}});
        assert_eq!(
            parse_result(&foreign, "video_abc123", BASE)["status"],
            "ambiguous"
        );
        // 下载地址校验：同源路径一致才通过。
        assert_eq!(
            download_target(
                BASE,
                "video_abc123",
                "https://video.example.test/v1/videos/video_abc123/content"
            )
            .unwrap(),
            "https://video.example.test/v1/videos/video_abc123/content"
        );
        assert!(
            download_target(
                BASE,
                "video_abc123",
                "https://evil.test/v1/videos/video_abc123/content"
            )
            .is_err()
        );
        assert!(
            download_target(
                BASE,
                "video_abc123",
                "https://video.example.test/v1/videos/video_other/content"
            )
            .is_err()
        );
        assert!(
            download_target(
                BASE,
                "video_abc123",
                "https://user:pass@video.example.test/v1/videos/video_abc123/content"
            )
            .is_err()
        );
        assert!(
            download_target(
                BASE,
                "img_abc",
                "https://video.example.test/v1/videos/img_abc/content"
            )
            .is_err()
        );
    }

    #[test]
    fn resolve_requires_target_and_confirmable_fixed_target_or_default_route() {
        let tools_string = magpie_tools(json!({"type":"string"}), true);
        // 只有可省略 model、但没有配置默认目标：拒绝，不试发。
        let cfg = json!({"providers": {"p": {"provider_id": "p1", "models": []}}});
        let err = resolve(&cfg, &json!({}), &tools_string, BASE).unwrap_err();
        assert!(err.contains("未配置视频生成目标"));
        // 模板覆盖优先于全局；同名来源各自绑定。
        let cfg = cfg_with_two_sources();
        let resolved = resolve(&cfg, &json!({}), &tools_string, BASE).unwrap_err();
        assert!(resolved.contains("未配置视频生成目标"));
        let mut cfg = cfg_with_two_sources();
        cfg["video_generation_default"] =
            json!({"provider_id": "prov-a", "model": "alpha/only", "source": "catalog"});
        let out = resolve(&cfg, &json!({}), &tools_string, BASE).unwrap();
        assert_eq!(
            out,
            json!({"provider_id":"prov-a","model":"alpha/only","default_route":false})
        );
        // 模板固定目标覆盖全局。
        let template = json!({"video_generation_model": {"provider_id": "prov-b", "model": "shared/video-1", "source": "catalog"}});
        let out = resolve(&cfg, &template, &tools_string, BASE).unwrap();
        assert_eq!(out["provider_id"], "prov-b");
        // 枚举不允许的目标：拒绝并说明，不改投别的模型。
        let limited = magpie_tools(json!({"type":"string","enum":["prov-a/other"]}), true);
        let err = resolve(&cfg, &template, &limited, BASE).unwrap_err();
        assert!(err.contains("未提供所选视频模型"));
        // 适配器不支持指定模型：固定目标被拒绝。
        let no_model = magpie_tools(Value::Null, true);
        let err = resolve(&cfg, &template, &no_model, BASE).unwrap_err();
        assert!(err.contains("不支持指定视频模型"));
        // 默认路由：只有协议允许省略且配置已确认视频服务时可用；否则拒绝。
        cfg["video_generation_default"] =
            json!({"provider_id": "prov-a", "model": "", "source": "default"});
        let out = resolve(
            &cfg,
            &json!({}),
            &magpie_tools(json!({"type":"string"}), true),
            BASE,
        )
        .unwrap();
        assert_eq!(
            out,
            json!({"provider_id":"prov-a","model":Value::Null,"default_route":true})
        );
        for bad in [
            "https://host/team/v1",
            "https://host?tenant=1",
            "https://x:y@host",
            "https://host/#a",
        ] {
            assert!(base_url(bad).is_err())
        }
        assert!(base_url("https://host/v1").is_ok());
        let caps_required = capabilities(&magpie_tools(json!({"type":"string"}), true), BASE);
        let required_tools = json!({"tools": [tool("generate_video", json!({"type":"object",
            "properties":{"prompt":{"type":"string"},"model":{"type":"string"}},"required":["prompt","model"]})),
            tool("generation_result", json!({"type":"object","properties":{"id":{"type":"string"}}}))]});
        assert_eq!(caps_required["model"]["optional"], true);
        assert_eq!(
            capabilities(&required_tools, BASE)["model"]["optional"],
            false
        );
        let err = resolve(&cfg, &json!({}), &required_tools, BASE).unwrap_err();
        assert!(err.contains("要求指定视频模型"));
        // 目标消失：报可读原因，不回退到其他来源或全局值。
        cfg["video_generation_default"] =
            json!({"provider_id": "prov-a", "model": "alpha/only", "source": "catalog"});
        cfg["providers"]["alpha"]["models"] = json!([]);
        cfg["providers"]["alpha"]["video_models"] = json!([]);
        let err = resolve(&cfg, &json!({}), &tools_string, BASE).unwrap_err();
        assert!(err.contains("目录中不存在"));
    }
}
