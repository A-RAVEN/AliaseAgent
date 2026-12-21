//! Generation uses one durable reservation per request and model call. Never
//! repeat a potentially billed operation after cancellation or a worker crash.
use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use reqwest::{Client, Url};
use resources::{key, owner_dir, probe};
use tokio::time::timeout;
const LIMIT: usize = 32 * 1024 * 1024;
// Generation can legitimately be silent until the provider produces its
// first response. Only a *transfer* of a confirmed body/artifact must progress.
const TRANSFER_IDLE: Duration = Duration::from_secs(180);

fn uncertain(stage: &str) -> Value {
    json!({"ok":false,"unknown":true,"error":format!("{stage}。生图结果未知，可能已计费，请勿自动重新生成。")})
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
#[derive(Debug)]
enum Transfer {
    Interrupted,
    Invalid(&'static str),
}
impl Transfer {
    fn reason(&self) -> &'static str {
        match self {
            Self::Interrupted => "图片传输中断",
            Self::Invalid(reason) => reason,
        }
    }
}

async fn bounded(
    mut response: reqwest::Response,
    limit: usize,
    generating: bool,
) -> Result<Vec<u8>, Transfer> {
    let too_large = || Transfer::Invalid("图片响应过大");
    if response.content_length().is_some_and(|n| n > limit as u64) {
        return Err(too_large());
    }
    let mut data = vec![];
    let mut deadline = tokio::time::Instant::now() + TRANSFER_IDLE;
    loop {
        // A gateway may return HTTP headers before generation even begins.
        // Do not count that silent interval as a stalled download.
        let next = if generating && data.is_empty() {
            response.chunk().await
        } else {
            tokio::time::timeout_at(deadline, response.chunk())
                .await
                .map_err(|_| Transfer::Interrupted)?
        };
        let Some(chunk) = next.map_err(|_| Transfer::Interrupted)? else {
            break;
        };
        if chunk.len() > limit - data.len() {
            return Err(too_large());
        }
        if !chunk.is_empty() {
            data.extend_from_slice(&chunk);
            deadline = tokio::time::Instant::now() + TRANSFER_IDLE;
        }
    }
    Ok(data)
}

async fn fetch(client: &Client, url: &Url) -> Result<reqwest::Response, Transfer> {
    // Only a confirmed artifact URL can be retrieved again. No authorization
    // header, no persisted signed URL, no provider POST in this path.
    timeout(TRANSFER_IDLE, client.get(url.clone()).send())
        .await
        .map_err(|_| Transfer::Interrupted)?
        .map_err(|_| Transfer::Interrupted)
}

async fn read_image(
    client: &Client,
    base: &Url,
    response: reqwest::Response,
) -> Result<Vec<u8>, Transfer> {
    let malformed = || Transfer::Invalid("生图服务返回的图片数据无效");
    let payload: Value = serde_json::from_slice(&bounded(response, 2 * LIMIT, true).await?)
        .map_err(|_| malformed())?;
    let item = &payload["data"][0];
    if let Some(encoded) = item["b64_json"].as_str() {
        return STANDARD.decode(encoded).map_err(|_| malformed());
    }
    let mut url = base
        .join(item["url"].as_str().ok_or_else(malformed)?)
        .map_err(|_| malformed())?;
    let mut visited = HashSet::new();
    let mut recovered = false;
    loop {
        if !url.username().is_empty()
            || url.password().is_some()
            || url.host().is_none()
            || !(url.scheme() == "https" || url.scheme() == "http" && url.origin() == base.origin())
            || url == *base
            || visited.len() >= 6
            || !visited.insert(url.clone())
        {
            return Err(Transfer::Invalid("图片下载地址或跳转无效"));
        }
        loop {
            let attempt = match fetch(client, &url).await {
                Ok(r) if r.status().is_redirection() => {
                    let location = r
                        .headers()
                        .get("location")
                        .and_then(|v| v.to_str().ok())
                        .ok_or_else(malformed)?;
                    url = url.join(location).map_err(|_| malformed())?;
                    break;
                }
                Ok(r) if r.status().as_u16() == 200 => bounded(r, LIMIT, false).await,
                Ok(r) if matches!(r.status().as_u16(), 502 | 503 | 504) => {
                    Err(Transfer::Interrupted)
                }
                Ok(_) => return Err(Transfer::Invalid("下载未成功，图片链接可能已过期")),
                Err(e) => Err(e),
            };
            // Recover one transient loss, never loop on a broken artifact.
            if !recovered && matches!(attempt, Err(Transfer::Interrupted)) {
                recovered = true;
                continue;
            }
            return attempt;
        }
    }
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
    let client = Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .build()
        .map_err(|_| RpcError::internal("图片请求初始化失败"))?;
    let meta;
    let url;
    let token;
    {
        let lock = write_gate(&dir)?;
        let _guard = lock.lock().unwrap();
        if complete.exists() {
            return Ok(serde_json::from_slice(&fs::read(complete)?)?);
        }
        if !recover(core, session, member, &dir)? {
            return Ok(uncertain("同一请求已有尚未确认的生图操作"));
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
    let mut post = client
        .post(url.clone())
        .json(&json!({"model":meta["model"],"prompt":prompt,"n":1}));
    if !token.is_empty() {
        post = post.bearer_auth(token);
    }
    let Ok(response) = post.send().await else {
        return Ok(uncertain("提交后未收到完整响应"));
    };
    if response.status().is_server_error() || matches!(response.status().as_u16(), 202 | 408) {
        return Ok(uncertain("服务未确认生成结果"));
    }
    if !response.status().is_success() {
        return finish(
            &pending,
            failure(format!(
                "生图请求被拒绝（HTTP {}）",
                response.status().as_u16()
            )),
        );
    }
    let bytes = match read_image(&client, &url, response).await {
        Ok(bytes) => bytes,
        Err(e) => return Ok(uncertain(e.reason())),
    };
    let Ok(value) = result(meta, &bytes) else {
        return Ok(uncertain("图片格式或大小不符合要求"));
    };
    let id = value["attachment_id"].as_str().unwrap();
    let tmp = owner.join(format!("{id}.partial"));
    let save = || -> io::Result<()> {
        let mut file = File::create_new(&tmp)?;
        file.write_all(&bytes)?;
        file.sync_data()?;
        drop(file);
        fs::rename(&tmp, owner.join(id))
    };
    if save().is_err() {
        let _ = fs::remove_file(tmp);
        return Ok(uncertain("图片未能保存到本地"));
    }
    Ok(finish(&pending, value).unwrap_or_else(|_| uncertain("图片已保存，本地回执待恢复")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        Router,
        body::Body,
        http::{HeaderMap, StatusCode},
        response::IntoResponse,
        routing::{get, post},
    };
    use futures_util::StreamExt;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::time::advance;

    async fn run(core: &Core, request: &str, call: &str) -> Value {
        generate(
            core,
            "chat",
            None,
            &json!({"_requestId":request}),
            call,
            &json!({"prompt":"picture"}),
        )
        .await
        .unwrap()
    }

    #[tokio::test]
    async fn picture_lost_after_submission_never_resubmits() {
        use tokio::io::AsyncReadExt;
        let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let root = std::env::temp_dir().join(format!("aliasagent-picture-lost-{}", new_id()));
        fs::create_dir(&root).unwrap();
        let core = crate::native::fixture::core(&root);
        let base = format!("http://{}", socket.local_addr().unwrap());
        fs::write(&core.config,json!({"providers":{"P":{"provider_id":"provider","api_key":"sample","base_url":base}},
            "image_generation_default":{"provider_id":"provider","model":"sample-image","source":"manual"}}).to_string()).unwrap();
        let disconnect = async {
            let (mut peer, _) = socket.accept().await.unwrap();
            let mut request = Vec::new();
            // Close only after seeing the complete JSON submission.
            loop {
                assert_ne!(peer.read_buf(&mut request).await.unwrap(), 0);
                if let Some(pos) = request.windows(4).position(|w| w == b"\r\n\r\n")
                    && let Ok(payload) = serde_json::from_slice::<Value>(&request[pos + 4..])
                {
                    assert_eq!(payload["prompt"], "picture");
                    break;
                }
            }
        };
        timeout(Duration::from_secs(5), async {
            let (result, ()) = tokio::join!(run(&core, "uncertain", "call"), disconnect);
            assert_eq!(result["unknown"], true);
            assert_eq!(run(&core, "uncertain", "call").await["unknown"], true);
            assert_eq!(run(&core, "uncertain", "another").await["unknown"], true);
            assert!(
                timeout(Duration::from_millis(50), socket.accept())
                    .await
                    .is_err()
            );
        })
        .await
        .unwrap();
        drop(core);
        fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn picture_slow_provider_and_artifact_recover_only_the_download() {
        // Never let Tokio fast-forward while it waits for real loopback I/O.
        let clock = tokio::spawn(async {
            loop {
                tokio::task::yield_now().await;
            }
        });
        let submissions = Arc::new(AtomicUsize::new(0));
        let downloads = Arc::new(AtomicUsize::new(0));
        let posts = submissions.clone();
        let gets = downloads.clone();
        let (noticed, mut submitted) = tokio::sync::mpsc::unbounded_channel();
        let late = Arc::new(tokio::sync::Notify::new());
        let release = late.clone();
        let downloading = noticed.clone();
        let app = Router::new()
            .route(
                "/v1/images/generations",
                post(move |headers: HeaderMap| {
                    let n = posts.fetch_add(1, Ordering::SeqCst);
                    let noticed = noticed.clone();
                    let release = release.clone();
                    async move {
                        assert_eq!(headers["authorization"], "Bearer sample");
                        match n {
                            0 => {
                                advance(Duration::from_secs(210)).await;
                                // Delayed headers, then another long generation interval.
                                Body::from_stream(futures_util::stream::once(async {
                                    for _ in 0..20 {
                                        tokio::task::yield_now().await;
                                    }
                                    advance(Duration::from_secs(205)).await;
                                    Ok::<_, std::io::Error>(
                                        json!({"data":[{"url":"/artifact?signature=example"}]})
                                            .to_string(),
                                    )
                                }))
                                .into_response()
                            }
                            1 => StatusCode::BAD_GATEWAY.into_response(),
                            2 => json!({"data":[{"url":"/artifact"}]})
                                .to_string()
                                .into_response(),
                            _ => {
                                noticed.send(()).unwrap();
                                release.notified().await;
                                json!({"data":[{"url":"/artifact"}]})
                                    .to_string()
                                    .into_response()
                            }
                        }
                    }
                }),
            )
            .route(
                "/artifact",
                get(move |headers: HeaderMap| {
                    let n = gets.fetch_add(1, Ordering::SeqCst);
                    let downloading = downloading.clone();
                    async move {
                        if n == 2 {
                            downloading.send(()).unwrap();
                            return std::future::pending().await;
                        }
                        assert!(!headers.contains_key("authorization"));
                        if n == 0 {
                            return StatusCode::SERVICE_UNAVAILABLE.into_response();
                        }
                        let chunks = futures_util::stream::iter([
                            b"GIF89a".as_slice(),
                            b"\x01\x00",
                            b"\x01\x00",
                        ])
                        .then(|bytes| async move {
                            // Allow hyper to forward each prior chunk before advancing time.
                            for _ in 0..20 {
                                tokio::task::yield_now().await;
                            }
                            advance(Duration::from_secs(75)).await;
                            Ok::<_, std::io::Error>(bytes)
                        });
                        Body::from_stream(chunks).into_response()
                    }
                }),
            );
        let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", socket.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(socket, app).await.unwrap() });
        let root = std::env::temp_dir().join(format!("aliasagent-picture-{}", new_id()));
        fs::create_dir(&root).unwrap();
        let core = crate::native::fixture::core(&root);
        fs::write(&core.config,json!({"providers":{"P":{"provider_id":"provider","api_key":"sample","base_url":base}},
            "image_generation_default":{"provider_id":"provider","model":"sample-image","source":"manual"}}).to_string()).unwrap();
        let start = tokio::time::Instant::now();
        let value = run(&core, "first", "generate").await;
        assert_eq!(value["ok"], true, "{value}");
        assert!(start.elapsed() >= Duration::from_secs(640));
        assert!(!value.to_string().contains("signature"));
        assert_eq!(run(&core, "first", "generate").await, value);
        assert_eq!(downloads.load(Ordering::SeqCst), 2);
        assert_eq!(submissions.load(Ordering::SeqCst), 1);

        let failure = run(&core, "failed", "generate").await;
        assert_eq!(failure["unknown"], true);
        assert!(failure["error"].as_str().unwrap().contains("可能已计费"));
        assert_eq!(run(&core, "failed", "new-call").await["unknown"], true);
        assert_eq!(submissions.load(Ordering::SeqCst), 2);

        tokio::select! {
            _=submitted.recv()=>{},
            result=run(&core,"downloading","generate")=>panic!("unexpected response {result}"),
        }
        assert_eq!(run(&core, "downloading", "generate").await["unknown"], true);
        assert_eq!(run(&core, "downloading", "retry").await["unknown"], true);
        assert_eq!(submissions.load(Ordering::SeqCst), 3);
        assert_eq!(downloads.load(Ordering::SeqCst), 3);
        tokio::select! {
            _=submitted.recv()=>{},
            result=run(&core,"late","generate")=>panic!("unexpected response {result}"),
        }
        late.notify_one();
        assert_eq!(run(&core, "late", "generate").await["unknown"], true);
        assert_eq!(run(&core, "late", "another").await["unknown"], true);
        assert_eq!(submissions.load(Ordering::SeqCst), 4);
        assert_eq!(downloads.load(Ordering::SeqCst), 3);
        server.abort();
        clock.abort();
        let _ = server.await;
        let _ = clock.await;
        drop(core);
        fs::remove_dir_all(&root).unwrap();
    }
}
