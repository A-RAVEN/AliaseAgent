use super::*;
use std::io::Write;

const DEFAULT_LISTEN_ONCE_WAIT_MS: u64 = 60_000;

/// The pure CLI participant surface. Unknown actions fail before any connection.
pub(super) fn allowed_action(action: &str) -> bool {
    matches!(
        action,
        "whoami"
            | "templates"
            | "read"
            | "post"
            | "delegate"
            | "receipt"
            | "events"
            | "listen"
            | "create"
            | "archive"
    )
}
pub(super) fn action_usage() -> &'static str {
    "participant whoami | templates | read | post | delegate | receipt | events | listen | create | archive。post 只发言，delegate 会请求群内模型回复，listen 保持在线并实时接收事件。详见 --help。"
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ListenArgs {
    pub caller_id: Option<String>,
    pub cursor: Option<String>,
    pub group: Option<String>,
    pub group_id: Option<String>,
    pub once: bool,
    pub wait_ms: Option<u64>,
    pub takeover: bool,
}

impl ListenArgs {
    pub(super) fn max_wait_ms(&self) -> u64 {
        if let Some(ms) = self.wait_ms {
            ms
        } else if self.once {
            DEFAULT_LISTEN_ONCE_WAIT_MS
        } else {
            0
        }
    }

    pub(super) fn to_input(&self) -> Value {
        let mut obj = serde_json::Map::new();
        if let Some(c) = &self.cursor {
            obj.insert("cursor".into(), json!(c));
        }
        if let Some(g) = &self.group {
            obj.insert("group".into(), json!(g));
        }
        if let Some(gid) = &self.group_id {
            obj.insert("groupId".into(), json!(gid));
        }
        let max_wait = self.max_wait_ms();
        if max_wait > 0 {
            obj.insert("maxWaitMs".into(), json!(max_wait));
        }
        if self.takeover {
            obj.insert("takeover".into(), json!(true));
        }
        Value::Object(obj)
    }
}

pub(super) fn parse_listen_args(args: &[String]) -> Result<ListenArgs> {
    let mut caller_id = None;
    let mut cursor = None;
    let mut group = None;
    let mut group_id = None;
    let mut once = false;
    let mut wait_ms = None;
    let mut takeover = false;
    let mut i = 0;
    while i < args.len() {
        let flag = args[i].as_str();
        if flag == "--once" {
            if once {
                return Err(Error::Input("选项 --once 不能重复传入".into()));
            }
            once = true;
            i += 1;
            continue;
        }
        if flag == "--takeover" {
            if takeover {
                return Err(Error::Input("选项 --takeover 不能重复传入".into()));
            }
            takeover = true;
            i += 1;
            continue;
        }
        let Some(val) = args.get(i + 1) else {
            return Err(Error::Input(format!("选项 {flag} 缺少参数")));
        };
        match flag {
            "--caller-id" => {
                if caller_id.replace(val.clone()).is_some() {
                    return Err(Error::Input("选项 --caller-id 不能重复传入".into()));
                }
            }
            "--cursor" => {
                if cursor.replace(val.clone()).is_some() {
                    return Err(Error::Input("选项 --cursor 不能重复传入".into()));
                }
            }
            "--group" => {
                if group.replace(val.clone()).is_some() {
                    return Err(Error::Input("选项 --group 不能重复传入".into()));
                }
            }
            "--group-id" => {
                if group_id.replace(val.clone()).is_some() {
                    return Err(Error::Input("选项 --group-id 不能重复传入".into()));
                }
            }
            "--wait-ms" => {
                let parsed = val
                    .parse::<u64>()
                    .ok()
                    .filter(|&n| n > 0)
                    .ok_or_else(|| Error::Input("--wait-ms 须为正整数毫秒数".into()))?;
                if wait_ms.replace(parsed).is_some() {
                    return Err(Error::Input("选项 --wait-ms 不能重复传入".into()));
                }
            }
            _ => return Err(Error::Input(format!("participant listen 不支持参数 {flag}"))),
        }
        i += 2;
    }
    if group.is_some() && group_id.is_some() {
        return Err(Error::Input("--group 与 --group-id 互斥，请只传其一".into()));
    }
    Ok(ListenArgs {
        caller_id,
        cursor,
        group,
        group_id,
        once,
        wait_ms,
        takeover,
    })
}

pub(super) async fn invoke_action(
    endpoint: &Endpoint,
    caller_id: &str,
    action: &str,
    p: Value,
) -> Result<Value> {
    invoke_action_with_notice(endpoint, caller_id, action, p, true).await
}

pub(super) async fn invoke_action_quiet(
    endpoint: &Endpoint,
    caller_id: &str,
    action: &str,
    p: Value,
) -> Result<Value> {
    invoke_action_with_notice(endpoint, caller_id, action, p, false).await
}

async fn invoke_action_with_notice(
    endpoint: &Endpoint,
    caller_id: &str,
    action: &str,
    mut p: Value,
    emit_wait_notice: bool,
) -> Result<Value> {
    if !allowed_action(action) || action == "listen" {
        return Err(Error::Input(action_usage().into()));
    }
    if !p.is_object() {
        return Err(Error::Input("参数必须是 UTF-8 JSON 对象".into()));
    }
    let wait = if action == "events" {
        p.as_object_mut()
            .unwrap()
            .remove("waitMs")
            .map(|v| {
                v.as_u64()
                    .ok_or_else(|| Error::Input("waitMs 应为非负整数".into()))
            })
            .transpose()?
            .unwrap_or(0)
    } else {
        0
    };
    let start = Instant::now();
    let mut waiting = false;
    loop {
        let url = format!("{}?chat=participant", endpoint.url());
        let config = WebSocketConfig::default()
            .max_frame_size(Some(MAX_TEXT))
            .max_message_size(Some(MAX_TEXT));
        let (mut socket, _) = timeout(
            Duration::from_secs(5),
            connect_async_with_config(url, Some(config), false),
        )
        .await
        .map_err(connection)?
        .map_err(connection)?;
        let hello = request(
            &mut socket,
            1,
            "participant.hello",
            &json!({"callerId": caller_id}),
        )
        .await?;
        if hello["profile"] != endpoint.profile
            || endpoint
                .root
                .as_ref()
                .is_some_and(|root| hello["rootTag"] != caller_key::root_tag(root))
        {
            return Err(connection("核心身份或数据根不匹配"));
        }
        let nonce = hello["challenge"]
            .as_str()
            .ok_or_else(|| connection("核心不支持独立参与"))?;
        let proof = caller_key::sign(&endpoint.profile, caller_id, nonce, action, &p)
            .ok_or_else(|| Error::Input("本机缺少对应调用者的有效绑定，请核对调用环境".into()))?;
        let v = request(
            &mut socket,
            2,
            "participant.invoke",
            &json!({"action": action, "input": p, "proof": proof}),
        )
        .await?;
        let _ = socket.close(None).await;
        if wait == 0
            || start.elapsed() >= Duration::from_millis(wait)
            || !v["events"].as_array().is_some_and(Vec::is_empty)
        {
            return Ok(v);
        }
        if emit_wait_notice && !waiting {
            eprintln!("正在等待新事件，按 Ctrl+C 可停止等待");
            waiting = true;
        }
        p["cursor"] = v["cursor"].clone();
        sleep(
            Duration::from_millis(500)
                .min(Duration::from_millis(wait).saturating_sub(start.elapsed())),
        )
        .await;
    }
}

/// Dedicated single WebSocket read loop for `participant listen` that handles
/// both the initial `id: 2` JSON-RPC result and pushed `participant.events`
/// notifications without dropping frames or reading stdin.
async fn run_listen(endpoint: &Endpoint, args: ListenArgs) -> Result<u8> {
    let caller_id = match args.caller_id.clone() {
        Some(id) if !id.trim().is_empty() => id,
        _ => env::var("ALIASAGENT_CALLER").map_err(|_| {
            Error::Input("当前调用环境未绑定，请设置 ALIASAGENT_CALLER 或传入 --caller-id".into())
        })?,
    };
    let input = args.to_input();
    let one_shot = args.max_wait_ms() > 0;

    let url = format!("{}?chat=participant", endpoint.url());
    let config = WebSocketConfig::default()
        .max_frame_size(Some(MAX_TEXT))
        .max_message_size(Some(MAX_TEXT));
    let (mut socket, _) = timeout(
        Duration::from_secs(5),
        connect_async_with_config(url, Some(config), false),
    )
    .await
    .map_err(connection)?
    .map_err(connection)?;

    let hello = request(
        &mut socket,
        1,
        "participant.hello",
        &json!({"callerId": caller_id}),
    )
    .await?;
    if hello["profile"] != endpoint.profile
        || endpoint
            .root
            .as_ref()
            .is_some_and(|root| hello["rootTag"] != caller_key::root_tag(root))
    {
        return Err(connection("核心身份或数据根不匹配"));
    }
    let nonce = hello["challenge"]
        .as_str()
        .ok_or_else(|| connection("核心不支持独立参与"))?;
    let proof = caller_key::sign(&endpoint.profile, &caller_id, nonce, "listen", &input)
        .ok_or_else(|| Error::Input("本机缺少对应调用者的有效绑定，请核对调用环境".into()))?;
    let body = json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "participant.invoke",
        "params": {"action": "listen", "input": input, "proof": proof},
    });
    socket
        .send(Message::Text(body.to_string().into()))
        .await
        .map_err(connection)?;

    let mut listening = false;
    let mut stdout = std::io::stdout();
    let ctrl_c = tokio::signal::ctrl_c();
    tokio::pin!(ctrl_c);
    loop {
        let frame = tokio::select! {
            biased;
            _ = &mut ctrl_c => {
                let _ = socket.close(None).await;
                return Ok(0);
            }
            next = socket.next() => next,
        };
        let Some(frame) = frame else {
            break;
        };
        match frame.map_err(connection)? {
            Message::Text(text) => {
                let parsed: Value =
                    serde_json::from_str(&text).map_err(|_| connection("核心返回无效 JSON"))?;
                if parsed["jsonrpc"] != "2.0" {
                    return Err(connection("核心返回无效 RPC 消息"));
                }
                if parsed["id"] == 2 {
                    if parsed["error"].is_object() {
                        return Err(Error::Method(parsed["error"].clone()));
                    }
                    let result = parsed
                        .get("result")
                        .ok_or_else(|| connection("RPC 响应缺少 result"))?;
                    writeln!(stdout, "{result}").map_err(connection)?;
                    stdout.flush().map_err(connection)?;
                    if one_shot {
                        let _ = socket.close(None).await;
                        return Ok(0);
                    }
                    listening = true;
                } else if parsed["method"] == "participant.events" && parsed["params"].is_object() {
                    writeln!(stdout, "{}", parsed["params"]).map_err(connection)?;
                    stdout.flush().map_err(connection)?;
                }
            }
            Message::Ping(_) | Message::Pong(_) => continue,
            Message::Close(frame) => {
                if let Some(close) = frame
                    && u16::from(close.code) == 4008
                {
                    eprintln!("监听连接已被同调用者的新连接（--takeover）接管并关闭");
                }
                break;
            }
            _ => return Err(connection("核心返回了非文本消息")),
        }
    }
    if listening {
        Ok(0)
    } else {
        Err(connection("核心关闭了监听连接"))
    }
}

pub(super) async fn execute(endpoint: &Endpoint, args: &[String]) -> Result<u8> {
    let action = args.first().map(String::as_str).unwrap_or("");
    if !allowed_action(action) {
        return Err(Error::Input(action_usage().into()));
    }
    if action == "listen" {
        let parsed = parse_listen_args(args.get(1..).unwrap_or(&[]))?;
        return run_listen(endpoint, parsed).await;
    }
    if args.len() != 1 {
        return Err(Error::Input(action_usage().into()));
    }
    let id = env::var("ALIASAGENT_CALLER")
        .map_err(|_| Error::Input("当前调用环境未绑定，请设置已登记的 ALIASAGENT_CALLER".into()))?;
    // `whoami` and `templates` take no input: an empty payload is always `{}`.
    let p = if matches!(action, "whoami" | "templates") {
        json!({})
    } else {
        let mut raw = Vec::new();
        std::io::stdin().read_to_end(&mut raw).map_err(connection)?;
        stdin_object(&raw)?
    };
    let v = invoke_action(endpoint, &id, action, p).await?;
    println!("{v}");
    Ok(0)
}
