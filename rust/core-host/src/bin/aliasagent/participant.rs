use super::*;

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
            | "create"
            | "archive"
    )
}
pub(super) fn action_usage() -> &'static str {
    "participant whoami | templates | read | post | delegate | receipt | events | create | archive。post 只发言，delegate 会请求群内模型回复。详见 --help。"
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
    if !allowed_action(action) {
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

pub(super) async fn execute(endpoint: &Endpoint, args: &[String]) -> Result<u8> {
    let action = args.first().map(String::as_str).unwrap_or("");
    if args.len() != 1 || !allowed_action(action) {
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
