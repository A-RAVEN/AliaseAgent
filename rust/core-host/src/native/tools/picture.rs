//! Generation uses one durable reservation per request and model call. Never
//! repeat a potentially billed operation after cancellation or a worker crash.
use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use reqwest::{Client, Url};
use resources::{key, owner_dir, probe};
const LIMIT: usize = 32 * 1024 * 1024;
fn uncertain() -> Value {
    json!({"ok":false,"unknown":true,"error":"生图结果未知，可能已计费，请勿自动重新生成。"})
}
fn result(mut record: Value, bytes: &[u8]) -> RpcResult {
    record["media_type"] = probe(bytes)?["mediaType"].clone();
    let content = record.to_string();
    record["content"] = json!(content);
    record["ok"] = json!(true);
    Ok(record)
}
fn finish(pending: &Path, value: Value) -> RpcResult {
    let tmp = pending.with_extension(format!("{}.partial", new_id()));
    let mut file = File::create_new(&tmp)?;
    file.write_all(value.to_string().as_bytes())?;
    file.sync_data()?;
    drop(file);
    fs::rename(tmp, pending.with_extension("json"))?;
    let _ = fs::remove_file(pending);
    Ok(value)
}
fn recover(core: &Core, session: &str, member: Option<&str>, dir: &Path) -> Result<bool, RpcError> {
    for entry in fs::read_dir(dir)? {
        let pending = entry?.path();
        if pending.extension().is_none_or(|s| s != "pending")
            || pending.with_extension("json").exists()
        {
            continue;
        }
        let Some(meta) = fs::read(&pending)
            .ok()
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        else {
            return Ok(false);
        };
        let Some(path) = meta["attachment_id"]
            .as_str()
            .and_then(|id| resources::path_for(core, session, member, id))
        else {
            return Ok(false);
        };
        if path.metadata()?.len() > LIMIT as u64 {
            return Ok(false);
        }
        let Ok(value) = result(meta, &fs::read(path)?) else {
            return Ok(false);
        };
        finish(&pending, value)?;
    }
    Ok(true)
}
async fn bounded(mut response: reqwest::Response, limit: usize) -> Option<Vec<u8>> {
    if response.content_length().is_some_and(|n| n > limit as u64) {
        return None;
    }
    let mut data = vec![];
    while let Some(chunk) = response.chunk().await.ok()? {
        if data.len() + chunk.len() > limit {
            return None;
        }
        data.extend_from_slice(&chunk);
    }
    Some(data)
}
async fn read_image(client: &Client, base: &Url, response: reqwest::Response) -> Option<Vec<u8>> {
    let payload: Value = serde_json::from_slice(&bounded(response, 2 * LIMIT).await?).ok()?;
    let item = &payload["data"][0];
    if let Some(encoded) = item["b64_json"].as_str() {
        return STANDARD.decode(encoded).ok();
    }
    let mut url = base.join(item["url"].as_str()?).ok()?;
    let mut visited = HashSet::new();
    for _ in 0..6 {
        if !url.username().is_empty()
            || url.password().is_some()
            || url.host().is_none()
            || !(url.scheme() == "https" || url.scheme() == "http" && url.origin() == base.origin())
            || !visited.insert(url.clone())
        {
            return None;
        }
        // Signed downloads must not receive the model provider key.
        let r = client.get(url.clone()).send().await.ok()?;
        if r.status().is_redirection() {
            url = url.join(r.headers().get("location")?.to_str().ok()?).ok()?;
            continue;
        }
        if r.status().as_u16() != 200 {
            return None;
        }
        return bounded(r, LIMIT).await;
    }
    None
}
pub(super) async fn generate(
    core: &Core,
    session: &str,
    member: Option<&str>,
    template: &Value,
    call: &str,
    input: &Value,
) -> RpcResult {
    let request = template["_requestId"].as_str().unwrap_or("");
    let prompt = input["prompt"].as_str().unwrap_or("");
    if request.is_empty() || call.is_empty() || prompt.trim().is_empty() {
        return Ok(failure("生图需要有效调用 ID 和非空 prompt"));
    }
    let owner = owner_dir(core, session, member);
    let dir = owner.join("calls").join(key(json!([request])));
    fs::create_dir_all(&dir)?;
    if !dir.canonicalize()?.starts_with(core.root.canonicalize()?) {
        return Ok(failure("无效的图片目录"));
    }
    let pending = dir.join(key(json!([call]))).with_extension("pending");
    let complete = pending.with_extension("json");
    let cfg = store::load_config(core)?;
    let target = if template["image_generation_model"].is_null() {
        &cfg["image_generation_default"]
    } else {
        &template["image_generation_model"]
    };
    let mut meta;
    let url;
    let token;
    {
        let lock = write_gate(&dir)?;
        let _guard = lock.lock().unwrap();
        if complete.exists() {
            return Ok(serde_json::from_slice(&fs::read(complete)?)?);
        }
        if !recover(core, session, member, &dir)? {
            return Ok(uncertain());
        }
        if complete.exists() {
            return Ok(serde_json::from_slice(&fs::read(complete)?)?);
        }
        let Some((name, provider)) = cfg["providers"].as_object().and_then(|m| {
            m.iter().find(|(_, p)| {
                target["provider_id"].is_string()
                    && p["provider_id"] == target["provider_id"]
                    && p["kind"] != "codex"
                    && p["kind"] != "antigravity"
            })
        }) else {
            return Ok(failure("请配置生图模型及有效 Provider"));
        };
        let model = target["model"].as_str().unwrap_or("");
        if model.trim().is_empty()
            || !(target["source"] == "manual"
                || target["source"] == "catalog"
                    && provider["image_models"]
                        .as_array()
                        .is_some_and(|a| a.iter().any(|v| v == model)))
        {
            return Ok(failure("生图模型不在当前目录中"));
        }
        let base = provider["base_url"]
            .as_str()
            .unwrap_or("")
            .trim_end_matches('/');
        let Some(endpoint) = Url::parse(&format!("{base}/v1/images/generations"))
            .ok()
            .filter(|u| {
                matches!(u.scheme(), "http" | "https")
                    && u.username().is_empty()
                    && u.password().is_none()
            })
        else {
            return Ok(failure("无效的生图地址"));
        };
        url = endpoint;
        token = provider["api_key"].as_str().unwrap_or("");
        meta = json!({"provider":name,"model":model,"attachment_id":format!("img_{}",new_id())});
        let mut file = File::create_new(&pending)?;
        file.write_all(meta.to_string().as_bytes())?;
        file.sync_data()?;
    }
    let client = Client::builder()
        .timeout(Duration::from_secs(180))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| RpcError::internal("图片请求初始化失败"))?;
    let mut post = client
        .post(url.clone())
        .json(&json!({"model":meta["model"],"prompt":prompt,"n":1}));
    if !token.is_empty() {
        post = post.bearer_auth(token);
    }
    let Ok(response) = post.send().await else {
        return Ok(uncertain());
    };
    if !response.status().is_success() {
        return finish(
            &pending,
            failure(format!(
                "生图请求被拒绝（HTTP {}）",
                response.status().as_u16()
            )),
        );
    }
    let Some(bytes) = read_image(&client, &url, response).await else {
        return Ok(uncertain());
    };
    if probe(&bytes).is_err() {
        return Ok(uncertain());
    }
    let id = meta["attachment_id"].as_str().unwrap();
    let tmp = owner.join(format!("{id}.partial"));
    let mut file = File::create_new(&tmp)?;
    file.write_all(&bytes)?;
    file.sync_data()?;
    drop(file);
    fs::rename(tmp, owner.join(id))?;
    finish(&pending, result(meta.take(), &bytes)?)
}
