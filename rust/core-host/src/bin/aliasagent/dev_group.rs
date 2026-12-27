//! Client-composed `dev-group` workflows for external coding agents.
use super::*;
use uuid::Uuid;

/// Reuses the existing `task wait` 60-second default timeout.
pub(super) const DEFAULT_WAIT_TIMEOUT_MS: u64 = 60_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct MemberSpec {
    pub name: String,
    pub template_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct OpenArgs {
    pub title: String,
    pub workspace: Option<String>,
    pub owner: MemberSpec,
    pub members: Vec<MemberSpec>,
    pub caller_id: Option<String>,
    pub client_request_id: String,
    pub common_notes: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct DelegateWaitArgs {
    pub group: String,
    pub text: String,
    pub client_request_id: String,
    pub previous_request_id: Option<String>,
    pub caller_id: Option<String>,
    pub timeout_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct SummaryArgs {
    pub group: String,
    pub request_id: Option<String>,
    pub send_id: Option<String>,
    pub limit: u64,
}

fn parse_member_spec(raw: &str, flag: &str) -> Result<MemberSpec> {
    let (name, tpl) = raw
        .split_once(':')
        .ok_or_else(|| Error::Input(format!("{flag} 需要 <显示名>:<模板名> 格式")))?;
    let name = name.trim();
    let tpl = tpl.trim();
    if name.is_empty() || tpl.is_empty() {
        return Err(Error::Input(format!(
            "{flag} 的显示名和模板名均不能为空"
        )));
    }
    Ok(MemberSpec {
        name: name.to_owned(),
        template_name: tpl.to_owned(),
    })
}

pub(super) fn parse_open_args(args: &[String]) -> Result<OpenArgs> {
    let mut title = None;
    let mut workspace = None;
    let mut owner = None;
    let mut members = Vec::new();
    let mut caller_id = None;
    let mut client_request_id = None;
    let mut common_notes = None;
    let mut i = 0;
    while i < args.len() {
        let key = args[i].as_str();
        let val = args
            .get(i + 1)
            .ok_or_else(|| Error::Input(format!("选项 {key} 缺少参数")))?;
        if val.trim().is_empty() {
            return Err(Error::Input(format!("选项 {key} 参数不能为空")));
        }
        match key {
            "--title" => {
                if title.replace(val.clone()).is_some() {
                    return Err(Error::Input("重复选项 --title".into()));
                }
            }
            "--workspace" => {
                if workspace.replace(val.clone()).is_some() {
                    return Err(Error::Input("重复选项 --workspace".into()));
                }
            }
            "--owner" => {
                if owner.replace(parse_member_spec(val, "--owner")?).is_some() {
                    return Err(Error::Input("重复选项 --owner".into()));
                }
            }
            "--member" => members.push(parse_member_spec(val, "--member")?),
            "--caller-id" => {
                if caller_id.replace(val.clone()).is_some() {
                    return Err(Error::Input("重复选项 --caller-id".into()));
                }
            }
            "--client-request-id" => {
                if client_request_id.replace(val.clone()).is_some() {
                    return Err(Error::Input("重复选项 --client-request-id".into()));
                }
            }
            "--common-notes" => {
                if common_notes.replace(val.clone()).is_some() {
                    return Err(Error::Input("重复选项 --common-notes".into()));
                }
            }
            _ => return Err(Error::Input(format!("未知选项：{key}"))),
        }
        i += 2;
    }
    Ok(OpenArgs {
        title: title.ok_or_else(|| Error::Input("dev-group open 需要 --title".into()))?,
        workspace,
        owner: owner.ok_or_else(|| Error::Input("dev-group open 需要 --owner <名称>:<模板>".into()))?,
        members,
        caller_id: caller_id.or_else(|| env::var("ALIASAGENT_CALLER").ok().filter(|s| !s.trim().is_empty())),
        client_request_id: client_request_id.unwrap_or_else(|| Uuid::new_v4().to_string()),
        common_notes,
    })
}

pub(super) fn parse_delegate_wait_args(args: &[String]) -> Result<DelegateWaitArgs> {
    let mut group = None;
    let mut text = None;
    let mut client_request_id = None;
    let mut previous_request_id = None;
    let mut caller_id = None;
    let mut timeout_ms = None;
    let mut i = 0;
    while i < args.len() {
        let key = args[i].as_str();
        let val = args
            .get(i + 1)
            .ok_or_else(|| Error::Input(format!("选项 {key} 缺少参数")))?;
        if val.trim().is_empty() {
            return Err(Error::Input(format!("选项 {key} 参数不能为空")));
        }
        match key {
            "--group" => {
                if group.replace(val.clone()).is_some() {
                    return Err(Error::Input("重复选项 --group".into()));
                }
            }
            "--text" => {
                if text.replace(val.clone()).is_some() {
                    return Err(Error::Input("重复选项 --text".into()));
                }
            }
            "--request-id" | "--client-request-id" => {
                if client_request_id.replace(val.clone()).is_some() {
                    return Err(Error::Input("重复选项 --request-id".into()));
                }
            }
            "--previous-request-id" => {
                if previous_request_id.replace(val.clone()).is_some() {
                    return Err(Error::Input("重复选项 --previous-request-id".into()));
                }
            }
            "--caller-id" => {
                if caller_id.replace(val.clone()).is_some() {
                    return Err(Error::Input("重复选项 --caller-id".into()));
                }
            }
            "--timeout-ms" => {
                let parsed = val
                    .trim()
                    .parse::<u64>()
                    .ok()
                    .filter(|n| *n > 0 && *n <= i64::MAX as u64 / 1000)
                    .ok_or_else(|| Error::Input("--timeout-ms 必须是正整数毫秒".into()))?;
                if timeout_ms.replace(parsed).is_some() {
                    return Err(Error::Input("重复选项 --timeout-ms".into()));
                }
            }
            _ => return Err(Error::Input(format!("未知选项：{key}"))),
        }
        i += 2;
    }
    Ok(DelegateWaitArgs {
        group: group.ok_or_else(|| Error::Input("dev-group delegate-wait 需要 --group".into()))?,
        text: text.ok_or_else(|| Error::Input("dev-group delegate-wait 需要 --text".into()))?,
        client_request_id: client_request_id.unwrap_or_else(|| Uuid::new_v4().to_string()),
        previous_request_id,
        caller_id: caller_id.or_else(|| env::var("ALIASAGENT_CALLER").ok().filter(|s| !s.trim().is_empty())),
        timeout_ms: timeout_ms.unwrap_or(DEFAULT_WAIT_TIMEOUT_MS),
    })
}

pub(super) fn parse_summary_args(args: &[String]) -> Result<SummaryArgs> {
    let mut group = None;
    let mut request_id = None;
    let mut send_id = None;
    let mut limit = None;
    let mut i = 0;
    while i < args.len() {
        let key = args[i].as_str();
        let val = args
            .get(i + 1)
            .ok_or_else(|| Error::Input(format!("选项 {key} 缺少参数")))?;
        if val.trim().is_empty() {
            return Err(Error::Input(format!("选项 {key} 参数不能为空")));
        }
        match key {
            "--group" => {
                if group.replace(val.clone()).is_some() {
                    return Err(Error::Input("重复选项 --group".into()));
                }
            }
            "--request-id" => {
                if request_id.replace(val.clone()).is_some() {
                    return Err(Error::Input("重复选项 --request-id".into()));
                }
            }
            "--send-id" => {
                if send_id.replace(val.clone()).is_some() {
                    return Err(Error::Input("重复选项 --send-id".into()));
                }
            }
            "--limit" => {
                let parsed = val
                    .trim()
                    .parse::<u64>()
                    .ok()
                    .filter(|n| *n > 0 && *n <= 200)
                    .ok_or_else(|| Error::Input("--limit 必须是 1..=200 的正整数".into()))?;
                if limit.replace(parsed).is_some() {
                    return Err(Error::Input("重复选项 --limit".into()));
                }
            }
            _ => return Err(Error::Input(format!("未知选项：{key}"))),
        }
        i += 2;
    }
    Ok(SummaryArgs {
        group: group.ok_or_else(|| Error::Input("dev-group summary 需要 --group".into()))?,
        request_id,
        send_id,
        limit: limit.unwrap_or(20),
    })
}

pub(super) fn build_create_params(args: &OpenArgs) -> Value {
    let mut params = json!({
        "title": args.title,
        "clientRequestId": args.client_request_id,
        "reactionsEnabled": true,
        "parallelEnabled": true,
        "owner": {
            "name": args.owner.name,
            "templateName": args.owner.template_name,
        }
    });
    if let Some(ws) = &args.workspace {
        params["workspace"] = json!(ws);
    }
    if let Some(notes) = &args.common_notes {
        params["commonNotes"] = json!(notes);
    }
    if !args.members.is_empty() {
        params["members"] = json!(
            args.members
                .iter()
                .map(|m| json!({"name": m.name, "templateName": m.template_name}))
                .collect::<Vec<_>>()
        );
    }
    params
}

pub(super) fn build_grant_params(group_id: &str, caller_id: &str) -> Value {
    json!({
        "groupId": group_id,
        "callerId": caller_id,
        "read": true,
        "send": true,
        "delegate": true,
    })
}

pub(super) async fn run_open(endpoint: &Endpoint, args: OpenArgs) -> Result<Value> {
    let create_params = build_create_params(&args);
    let created = call(endpoint, "group.create", &create_params, false).await?;
    let group_id = created["group"]["id"]
        .as_str()
        .ok_or_else(|| Error::Method(json!("group.create 未返回 group.id")))?
        .to_owned();
    let mut participant_id = Value::Null;
    if let Some(caller_id) = &args.caller_id {
        let grant_params = build_grant_params(&group_id, caller_id);
        let granted = call(endpoint, "group.participant.grant", &grant_params, false).await?;
        participant_id = granted["participantId"].clone();
    }
    let members = created["group"]
        .get("members")
        .or_else(|| created.get("members"))
        .cloned()
        .unwrap_or_else(|| json!([]));
    Ok(json!({
        "groupId": group_id,
        "title": created["group"]["title"],
        "workspace": created["group"]["workspace"],
        "ownerMemberId": created["group"]["ownerMemberId"],
        "members": members,
        "callerId": args.caller_id,
        "participantId": participant_id,
        "clientRequestId": args.client_request_id,
    }))
}

fn delegation_exit_code(status: &str) -> Option<u8> {
    match status {
        "completed" => Some(0),
        "failed" | "cancelled" | "interrupted" | "superseded" | "indeterminate" | "unavailable" => {
            Some(6)
        }
        _ => None,
    }
}

pub(super) async fn run_delegate_wait(
    endpoint: &Endpoint,
    args: DelegateWaitArgs,
) -> Result<(u8, Value)> {
    let caller_id = args.caller_id.ok_or_else(|| {
        Error::Input("dev-group delegate-wait 需要 --caller-id 或设置 ALIASAGENT_CALLER".into())
    })?;
    let mut delegate_input = json!({
        "groupId": args.group,
        "clientRequestId": args.client_request_id,
        "text": args.text,
    });
    if let Some(prev) = &args.previous_request_id {
        delegate_input["previousRequestId"] = json!(prev);
    }
    let initial = participant::invoke_action(endpoint, &caller_id, "delegate", delegate_input).await?;
    let request_id = initial["requestId"].as_str().map(str::to_owned);
    let started = Instant::now();
    let budget = Duration::from_millis(args.timeout_ms);
    let mut cursor: Option<String> = None;

    let mut latest = participant::invoke_action(
        endpoint,
        &caller_id,
        "receipt",
        json!({"groupId": args.group, "clientRequestId": args.client_request_id}),
    )
    .await?;

    let mut terminal_code = latest["status"].as_str().and_then(delegation_exit_code);
    while terminal_code.is_none() {
        let remaining = budget.saturating_sub(started.elapsed());
        if remaining.is_zero() {
            break;
        }
        let mut ev_input = json!({
            "groupId": args.group,
            "waitMs": remaining.min(Duration::from_millis(2000)).as_millis() as u64,
        });
        if let Some(c) = &cursor {
            ev_input["cursor"] = json!(c);
        }
        let ev_res = participant::invoke_action(endpoint, &caller_id, "events", ev_input).await?;
        if let Some(next_c) = ev_res["cursor"].as_str() {
            cursor = Some(next_c.to_owned());
        }
        let matched_result = ev_res["events"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|ev| {
                ev["event"] == "result"
                    && request_id
                        .as_deref()
                        .is_none_or(|req| ev["requestId"].as_str() == Some(req))
            });
        latest = participant::invoke_action(
            endpoint,
            &caller_id,
            "receipt",
            json!({"groupId": args.group, "clientRequestId": args.client_request_id}),
        )
        .await?;
        terminal_code = latest["status"].as_str().and_then(delegation_exit_code);
        if matched_result && terminal_code.is_none() {
            terminal_code = Some(0);
        }
    }

    let Some(code) = terminal_code else {
        return Ok((
            5,
            json!({
                "groupId": args.group,
                "callerId": caller_id,
                "clientRequestId": args.client_request_id,
                "requestId": request_id,
                "clientSendId": latest["clientSendId"],
                "status": latest["status"],
                "timedOut": true,
                "receipt": latest,
            }),
        ));
    };

    let messages = if let Some(req) = &request_id {
        match participant::invoke_action(
            endpoint,
            &caller_id,
            "read",
            json!({"groupId": args.group, "requestId": req}),
        )
        .await
        {
            Ok(v) => v["messages"].clone(),
            Err(_) => Value::Null,
        }
    } else {
        Value::Null
    };

    let mut out = json!({
        "groupId": args.group,
        "callerId": caller_id,
        "clientRequestId": args.client_request_id,
        "requestId": request_id,
        "clientSendId": latest["clientSendId"],
        "status": latest["status"],
        "receipt": latest,
    });
    if let Some(delivery) = latest.get("delivery") {
        out["delivery"] = delivery.clone();
    }
    if !messages.is_null() {
        out["messages"] = messages;
    }
    Ok((code, out))
}

pub(super) async fn run_summary(endpoint: &Endpoint, args: SummaryArgs) -> Result<Value> {
    let mut resolved_send_id = args.send_id.clone();
    let mut delegation_status = Value::Null;
    if resolved_send_id.is_none()
        && let Some(req_id) = &args.request_id
    {
        if let Ok(found) = call(
            endpoint,
            "group.delegation.get",
            &json!({"requestId": req_id}),
            false,
        )
        .await
            && let Some(first) = found["requests"].as_array().and_then(|arr| {
                arr.iter()
                    .find(|item| item["groupId"].as_str() == Some(args.group.as_str()))
                    .or_else(|| arr.first())
            })
        {
            resolved_send_id = first["clientSendId"].as_str().map(str::to_owned);
            delegation_status = first["status"].clone();
        }
        if resolved_send_id.is_none()
            && let Ok(caller_id) = env::var("ALIASAGENT_CALLER")
            && !caller_id.trim().is_empty()
            && let Ok(rec) = participant::invoke_action(
                endpoint,
                &caller_id,
                "receipt",
                json!({"groupId": args.group, "clientRequestId": req_id}),
            )
            .await
        {
            resolved_send_id = rec["clientSendId"].as_str().map(str::to_owned);
            delegation_status = rec["status"].clone();
        }
    }

    let mut work_params = json!({"groupId": args.group});
    if let Some(send_id) = &resolved_send_id {
        work_params["clientSendId"] = json!(send_id);
    }
    let work_resp = call(endpoint, "group.work.list", &work_params, false).await?;
    let works = work_resp
        .get("work")
        .cloned()
        .unwrap_or_else(|| json!([]));

    let (status, public_messages) = if let Some(send_id) = &resolved_send_id {
        let task_resp = call(
            endpoint,
            "group.task.get",
            &json!({"groupId": args.group, "clientSendId": send_id}),
            false,
        )
        .await?;
        let st = if !delegation_status.is_null() {
            delegation_status
        } else {
            task_resp["status"].clone()
        };
        (st, task_resp["publicMessages"].clone())
    } else {
        let query_resp = call(
            endpoint,
            "message.query",
            &json!({"sessionId": args.group, "publicOnly": true, "pageSize": args.limit}),
            false,
        )
        .await?;
        (delegation_status, query_resp["messages"].clone())
    };

    Ok(json!({
        "groupId": args.group,
        "requestId": args.request_id,
        "clientSendId": resolved_send_id,
        "status": status,
        "works": works,
        "publicMessages": public_messages,
    }))
}

pub(super) async fn execute(endpoint: &Endpoint, args: &[String]) -> Result<u8> {
    let sub = args.first().map(String::as_str).unwrap_or("");
    let rest = args.get(1..).unwrap_or(&[]);
    match sub {
        "open" => {
            let parsed = parse_open_args(rest)?;
            let value = run_open(endpoint, parsed).await?;
            println!("{value}");
            Ok(0)
        }
        "delegate-wait" => {
            let parsed = parse_delegate_wait_args(rest)?;
            let (code, value) = run_delegate_wait(endpoint, parsed).await?;
            println!("{value}");
            Ok(code)
        }
        "summary" => {
            let parsed = parse_summary_args(rest)?;
            let value = run_summary(endpoint, parsed).await?;
            println!("{value}");
            Ok(0)
        }
        _ => Err(Error::Input(
            "dev-group open | delegate-wait | summary。详见 --help。".into(),
        )),
    }
}
