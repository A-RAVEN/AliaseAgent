//! Local stdio MCP server exposing AliasAgent dev-group and participant workflows.
use super::*;
use std::io::{BufRead, Write};
use uuid::Uuid;

const DEFAULT_PROTOCOL_VERSION: &str = "2024-11-05";

pub(super) fn tools_catalog(participant_only: bool) -> Value {
    let mut tools = Vec::new();
    if !participant_only {
        tools.push(json!({
            "name": "aliasagent_dev_group_open",
            "description": "Create a dev group atomically (with capability check and clientRequestId) and optionally grant an independent caller read/send/delegate access. Optional rolePreset (dev-owner / dev-coder / dev-reviewer, from template.list rolePresets) on owner or any members entry narrows that member's tools to the template bound and appends the role prompt atomically inside group.create; the response then lists appliedPresets with toolsSubset and omittedTools.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "title": { "type": "string" },
                    "workspace": { "type": "string" },
                    "owner": {
                        "type": "object",
                        "properties": {
                            "name": { "type": "string" },
                            "templateName": { "type": "string" },
                            "rolePreset": {
                                "type": "string",
                                "description": "可选角色预设名，如 dev-owner / dev-coder / dev-reviewer（见 template.list 的 rolePresets）"
                            }
                        },
                        "required": ["name", "templateName"]
                    },
                    "members": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "name": { "type": "string" },
                                "templateName": { "type": "string" },
                                "rolePreset": {
                                    "type": "string",
                                    "description": "可选角色预设名，如 dev-owner / dev-coder / dev-reviewer（见 template.list 的 rolePresets）"
                                }
                            },
                            "required": ["name", "templateName"]
                        }
                    },
                    "callerId": { "type": "string" },
                    "clientRequestId": { "type": "string" },
                    "commonNotes": { "type": "string" },
                    "autoStartBackground": { "type": "boolean" }
                },
                "required": ["title", "owner"]
            }
        }));
        tools.push(json!({
            "name": "aliasagent_dev_group_list",
            "description": "List existing dev groups (optionally filtered by workspace path, sorted by updatedAt descending), returning {groups, totalMatched} with active memberCount.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "workspace": { "type": "string" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 200 },
                    "autoStartBackground": { "type": "boolean" }
                }
            }
        }));
        tools.push(json!({
            "name": "aliasagent_dev_group_delegate_wait",
            "description": "Delegate a requirement under an independent external caller identity and wait until completion (default 60000 ms), returning structured receipt, delivery, and public replies.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "groupId": { "type": "string" },
                    "text": { "type": "string" },
                    "clientRequestId": { "type": "string" },
                    "previousRequestId": { "type": "string" },
                    "callerId": { "type": "string" },
                    "timeoutMs": { "type": "integer", "minimum": 1 },
                    "autoStartBackground": { "type": "boolean" }
                },
                "required": ["groupId", "text"]
            }
        }));
        tools.push(json!({
            "name": "aliasagent_dev_group_wait",
            "description": "Read-only wait for an already-delegated request by groupId and either clientRequestId or server requestId (default 60000 ms) without re-delegating; when both ids are passed they are forwarded together for consistency checking. Returns structured receipt, delivery, and public replies with canonical clientRequestId and requestId backfilled from the receipt.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "groupId": { "type": "string" },
                    "clientRequestId": { "type": "string" },
                    "requestId": { "type": "string" },
                    "callerId": { "type": "string" },
                    "timeoutMs": { "type": "integer", "minimum": 1 },
                    "autoStartBackground": { "type": "boolean" }
                },
                "required": ["groupId"]
            }
        }));
        tools.push(json!({
            "name": "aliasagent_dev_group_status",
            "description": "Read-only dev-group status and restart-block diagnostics: chain state, works with executions diagnostics (restartBlocked / hasUnknownOperation in the same executions row, plus a standard group.work.resolve template using {groupId, id, requestId}), optional delegation lookup by requestId or clientSendId, and paged group.task.get progress counts.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "groupId": { "type": "string" },
                    "requestId": { "type": "string" },
                    "clientSendId": { "type": "string" },
                    "autoStartBackground": { "type": "boolean" }
                },
                "required": ["groupId"]
            }
        }));
        tools.push(json!({
            "name": "aliasagent_dev_group_summary",
            "description": "Read formal works and public delivery summary for a dev group (optionally scoped by requestId or clientSendId).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "groupId": { "type": "string" },
                    "requestId": { "type": "string" },
                    "clientSendId": { "type": "string" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 200 },
                    "autoStartBackground": { "type": "boolean" }
                },
                "required": ["groupId"]
            }
        }));
    }

    tools.extend([
        json!({
            "name": "aliasagent_participant_whoami",
            "description": "Query the bound independent caller identity and its authorized groups.",
            "inputSchema": {
                "type": "object",
                "properties": { "callerId": { "type": "string" } }
            }
        }),
        json!({
            "name": "aliasagent_participant_read",
            "description": "Read authorized public messages from a group as an independent participant.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "callerId": { "type": "string" },
                    "group": { "type": "string" },
                    "groupId": { "type": "string" },
                    "afterSeq": { "type": "integer" },
                    "limit": { "type": "integer" },
                    "requestId": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "aliasagent_participant_post",
            "description": "Post a public message without triggering group model replies.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "callerId": { "type": "string" },
                    "group": { "type": "string" },
                    "groupId": { "type": "string" },
                    "clientRequestId": { "type": "string" },
                    "text": { "type": "string" },
                    "notifyParticipantId": { "type": "string" }
                },
                "required": ["clientRequestId", "text"]
            }
        }),
        json!({
            "name": "aliasagent_participant_delegate",
            "description": "Delegate a requirement to the group under the caller's real external author identity.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "callerId": { "type": "string" },
                    "group": { "type": "string" },
                    "groupId": { "type": "string" },
                    "clientRequestId": { "type": "string" },
                    "text": { "type": "string" },
                    "previousRequestId": { "type": "string" }
                },
                "required": ["clientRequestId", "text"]
            }
        }),
        json!({
            "name": "aliasagent_participant_receipt",
            "description": "Query an explicit participant receipt (including read-only public delivery summary when can_read is granted). Provide clientRequestId or the server requestId (at least one); passing both checks that they point to the same receipt.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "callerId": { "type": "string" },
                    "group": { "type": "string" },
                    "groupId": { "type": "string" },
                    "clientRequestId": { "type": "string" },
                    "requestId": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "aliasagent_participant_events",
            "description": "Read or wait for text-free participant mention/result events.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "callerId": { "type": "string" },
                    "group": { "type": "string" },
                    "groupId": { "type": "string" },
                    "cursor": { "type": "string" },
                    "waitMs": { "type": "integer", "minimum": 0 }
                }
            }
        }),
    ]);

    Value::Array(tools)
}

fn rpc_ok(id: Value, result: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

fn rpc_err(id: Value, code: i64, message: impl Into<String>) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message.into()}})
}

fn tool_response(value: Value, is_error: bool) -> Value {
    json!({
        "content": [{ "type": "text", "text": value.to_string() }],
        "isError": is_error,
    })
}

fn err_to_value(err: Error) -> Value {
    match err {
        Error::Input(msg) => json!({"kind": "input", "error": msg}),
        Error::Connection(msg) => json!({"kind": "connection", "error": msg}),
        Error::Method(val) => json!({"kind": "rpc", "error": val}),
    }
}

fn resolve_caller(args: &mut Value) -> Result<String> {
    let explicit = args
        .as_object_mut()
        .and_then(|o| o.remove("callerId"))
        .and_then(|v| v.as_str().map(str::to_owned))
        .filter(|s| !s.trim().is_empty());
    explicit
        .or_else(|| env::var("ALIASAGENT_CALLER").ok().filter(|s| !s.trim().is_empty()))
        .ok_or_else(|| Error::Input("需要 callerId 或设置 ALIASAGENT_CALLER".into()))
}

fn parse_optional_limit(v: Option<&Value>, default: usize) -> Result<usize> {
    match v {
        None | Some(Value::Null) => Ok(default),
        Some(val) => val
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .filter(|n| *n > 0 && *n <= 200)
            .ok_or_else(|| Error::Input("limit 必须是 1..=200 的正整数".into())),
    }
}

fn parse_optional_timeout_ms(v: Option<&Value>, default: u64) -> Result<u64> {
    match v {
        None | Some(Value::Null) => Ok(default),
        Some(val) => val
            .as_u64()
            .filter(|n| *n > 0 && *n <= i64::MAX as u64 / 1000)
            .ok_or_else(|| Error::Input("timeoutMs 必须是正整数毫秒".into())),
    }
}

/// Optional boolean field: absent/null is false, non-bool is an input error.
fn optional_bool_field(v: &Value, field: &str) -> Result<bool> {
    match v.get(field) {
        None | Some(Value::Null) => Ok(false),
        Some(Value::Bool(flag)) => Ok(*flag),
        Some(_) => Err(Error::Input(format!("{field} 必须是布尔值"))),
    }
}

/// Optional non-blank string field: absent/null is None, blank or non-string is an input error.
fn optional_string_field(v: &Value, field: &str) -> Result<Option<String>> {
    match v.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(raw)) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return Err(Error::Input(format!("{field} 不能为空")));
            }
            Ok(Some(trimmed.to_owned()))
        }
        Some(_) => Err(Error::Input(format!("{field} 必须是字符串"))),
    }
}

pub(super) fn parse_member_obj(v: &Value, field: &str) -> Result<dev_group::MemberSpec> {
    let name = v["name"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| Error::Input(format!("{field}.name 不能为空")))?;
    let template_name = v["templateName"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| Error::Input(format!("{field}.templateName 不能为空")))?;
    let role_preset = match v.get("rolePreset") {
        None | Some(Value::Null) => None,
        Some(Value::String(raw)) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return Err(Error::Input(format!("{field}.rolePreset 不能为空白")));
            }
            Some(trimmed.to_owned())
        }
        Some(_) => {
            return Err(Error::Input(format!("{field}.rolePreset 必须是字符串")));
        }
    };
    Ok(dev_group::MemberSpec {
        name: name.to_owned(),
        template_name: template_name.to_owned(),
        role_preset,
    })
}

pub(super) async fn handle_rpc(
    endpoint: Option<&Endpoint>,
    participant_only: bool,
    msg: &Value,
) -> Option<Value> {
    let method = msg["method"].as_str()?;
    let id = msg.get("id").cloned();
    // Notifications have no id and expect no reply.
    if id.is_none() || method == "notifications/initialized" {
        return None;
    }
    let id = id.unwrap();
    match method {
        "initialize" => {
            let ver = msg["params"]["protocolVersion"]
                .as_str()
                .unwrap_or(DEFAULT_PROTOCOL_VERSION);
            Some(rpc_ok(
                id,
                json!({
                    "protocolVersion": ver,
                    "capabilities": { "tools": {} },
                    "serverInfo": {
                        "name": "aliasagent-cli",
                        "version": option_env!("ALIASAGENT_RELEASE_VERSION").unwrap_or("dev"),
                    }
                }),
            ))
        }
        "ping" => Some(rpc_ok(id, json!({}))),
        "tools/list" => Some(rpc_ok(
            id,
            json!({ "tools": tools_catalog(participant_only) }),
        )),
        "tools/call" => {
            let params = &msg["params"];
            let Some(name) = params["name"].as_str() else {
                return Some(rpc_err(id, -32602, "tools/call requires params.name"));
            };
            let mut arguments = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            if !arguments.is_object() {
                return Some(rpc_err(id, -32602, "tools/call arguments must be an object"));
            }
            if participant_only && name.starts_with("aliasagent_dev_group_") {
                return Some(rpc_err(
                    id,
                    -32601,
                    format!("Tool {name} is disabled in --participant-only mode"),
                ));
            }
            let Some(ep) = endpoint else {
                return Some(rpc_err(id, -32603, "No AliasAgent endpoint configured"));
            };
            let result: std::result::Result<(bool, Value), (i64, String)> = match name {
                "aliasagent_dev_group_open" => {
                    let parsed = (|| -> Result<dev_group::OpenArgs> {
                        let title = arguments["title"]
                            .as_str()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .ok_or_else(|| Error::Input("title 不能为空".into()))?
                            .to_owned();
                        let owner = parse_member_obj(&arguments["owner"], "owner")?;
                        let mut members = Vec::new();
                        if let Some(arr) = arguments.get("members").and_then(Value::as_array) {
                            for (idx, item) in arr.iter().enumerate() {
                                members.push(parse_member_obj(item, &format!("members[{idx}]"))?);
                            }
                        }
                        let caller_id = arguments["callerId"]
                            .as_str()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(str::to_owned)
                            .or_else(|| {
                                env::var("ALIASAGENT_CALLER")
                                    .ok()
                                    .filter(|s| !s.trim().is_empty())
                            });
                        let client_request_id = arguments["clientRequestId"]
                            .as_str()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(str::to_owned)
                            .unwrap_or_else(|| Uuid::new_v4().to_string());
                        Ok(dev_group::OpenArgs {
                            title,
                            workspace: arguments["workspace"]
                                .as_str()
                                .filter(|s| !s.trim().is_empty())
                                .map(str::to_owned),
                            owner,
                            members,
                            caller_id,
                            client_request_id,
                            common_notes: arguments["commonNotes"]
                                .as_str()
                                .filter(|s| !s.trim().is_empty())
                                .map(str::to_owned),
                            auto_start_background: optional_bool_field(
                                &arguments,
                                "autoStartBackground",
                            )?,
                        })
                    })();
                    match parsed {
                        Ok(open_args) => match dev_group::run_open(ep, open_args).await {
                            Ok(v) => Ok((false, v)),
                            Err(e) => Ok((true, err_to_value(e))),
                        },
                        Err(e) => Ok((true, err_to_value(e))),
                    }
                }
                "aliasagent_dev_group_list" => {
                    let parsed = (|| -> Result<dev_group::ListArgs> {
                        let workspace = match arguments.get("workspace") {
                            None | Some(Value::Null) => None,
                            Some(Value::String(raw)) => {
                                let trimmed = raw.trim();
                                if trimmed.is_empty() {
                                    return Err(Error::Input("workspace 不能为空白".into()));
                                }
                                Some(trimmed.to_owned())
                            }
                            Some(_) => return Err(Error::Input("workspace 必须是字符串".into())),
                        };
                        let limit = parse_optional_limit(arguments.get("limit"), 20)?;
                        let auto_start_background =
                            optional_bool_field(&arguments, "autoStartBackground")?;
                        Ok(dev_group::ListArgs {
                            workspace,
                            limit,
                            auto_start_background,
                        })
                    })();
                    match parsed {
                        Ok(list_args) => match dev_group::run_list(ep, list_args).await {
                            Ok(v) => Ok((false, v)),
                            Err(e) => Ok((true, err_to_value(e))),
                        },
                        Err(e) => Ok((true, err_to_value(e))),
                    }
                }
                "aliasagent_dev_group_delegate_wait" => {
                    let parsed = (|| -> Result<dev_group::DelegateWaitArgs> {
                        let group = arguments["groupId"]
                            .as_str()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .ok_or_else(|| Error::Input("groupId 不能为空".into()))?
                            .to_owned();
                        let text = arguments["text"]
                            .as_str()
                            .ok_or_else(|| Error::Input("text 不能为空".into()))?
                            .to_owned();
                        let client_request_id = arguments["clientRequestId"]
                            .as_str()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(str::to_owned)
                            .unwrap_or_else(|| Uuid::new_v4().to_string());
                        let timeout_ms = parse_optional_timeout_ms(
                            arguments.get("timeoutMs"),
                            dev_group::DEFAULT_WAIT_TIMEOUT_MS,
                        )?;
                        let caller_id = arguments["callerId"]
                            .as_str()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(str::to_owned)
                            .or_else(|| {
                                env::var("ALIASAGENT_CALLER")
                                    .ok()
                                    .filter(|s| !s.trim().is_empty())
                            });
                        Ok(dev_group::DelegateWaitArgs {
                            group,
                            text: dev_group::DelegateTextSource::Inline(text),
                            client_request_id,
                            previous_request_id: arguments["previousRequestId"]
                                .as_str()
                                .filter(|s| !s.trim().is_empty())
                                .map(str::to_owned),
                            caller_id,
                            timeout_ms,
                            auto_start_background: optional_bool_field(
                                &arguments,
                                "autoStartBackground",
                            )?,
                        })
                    })();
                    match parsed {
                        Ok(wait_args) => {
                            match dev_group::run_delegate_wait_quiet(ep, wait_args).await {
                                Ok((code, v)) => Ok((code != 0, v)),
                                Err(e) => Ok((true, err_to_value(e))),
                            }
                        }
                        Err(e) => Ok((true, err_to_value(e))),
                    }
                }
                "aliasagent_dev_group_wait" => {
                    let parsed = (|| -> Result<dev_group::WaitArgs> {
                        let group = arguments["groupId"]
                            .as_str()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .ok_or_else(|| Error::Input("groupId 不能为空".into()))?
                            .to_owned();
                        let client_request_id =
                            optional_string_field(&arguments, "clientRequestId")?;
                        let request_id = optional_string_field(&arguments, "requestId")?;
                        if client_request_id.is_none() && request_id.is_none() {
                            return Err(Error::Input(
                                "需要 clientRequestId 或 requestId（至少一个）".into(),
                            ));
                        }
                        let timeout_ms = parse_optional_timeout_ms(
                            arguments.get("timeoutMs"),
                            dev_group::DEFAULT_WAIT_TIMEOUT_MS,
                        )?;
                        let caller_id = arguments["callerId"]
                            .as_str()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(str::to_owned)
                            .or_else(|| {
                                env::var("ALIASAGENT_CALLER")
                                    .ok()
                                    .filter(|s| !s.trim().is_empty())
                            });
                        Ok(dev_group::WaitArgs {
                            group,
                            key: dev_group::ReceiptKey::Explicit {
                                client_request_id,
                                request_id,
                            },
                            caller_id,
                            timeout_ms,
                            auto_start_background: optional_bool_field(
                                &arguments,
                                "autoStartBackground",
                            )?,
                        })
                    })();
                    match parsed {
                        Ok(wait_args) => match dev_group::run_wait_quiet(ep, wait_args).await {
                            Ok((code, v)) => Ok((code != 0, v)),
                            Err(e) => Ok((true, err_to_value(e))),
                        },
                        Err(e) => Ok((true, err_to_value(e))),
                    }
                }
                "aliasagent_dev_group_status" => {
                    let parsed = (|| -> Result<dev_group::StatusArgs> {
                        let group = arguments["groupId"]
                            .as_str()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .ok_or_else(|| Error::Input("groupId 不能为空".into()))?
                            .to_owned();
                        Ok(dev_group::StatusArgs {
                            group,
                            request_id: optional_string_field(&arguments, "requestId")?,
                            send_id: optional_string_field(&arguments, "clientSendId")?,
                            auto_start_background: optional_bool_field(
                                &arguments,
                                "autoStartBackground",
                            )?,
                        })
                    })();
                    match parsed {
                        Ok(status_args) => match dev_group::run_status(ep, status_args).await {
                            Ok(v) => Ok((false, v)),
                            Err(e) => Ok((true, err_to_value(e))),
                        },
                        Err(e) => Ok((true, err_to_value(e))),
                    }
                }
                "aliasagent_dev_group_summary" => {
                    let parsed = (|| -> Result<dev_group::SummaryArgs> {
                        let group = arguments["groupId"]
                            .as_str()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .ok_or_else(|| Error::Input("groupId 不能为空".into()))?
                            .to_owned();
                        let limit = arguments
                            .get("limit")
                            .and_then(Value::as_u64)
                            .filter(|n| *n > 0 && *n <= 200)
                            .unwrap_or(20);
                        Ok(dev_group::SummaryArgs {
                            group,
                            request_id: arguments["requestId"]
                                .as_str()
                                .filter(|s| !s.trim().is_empty())
                                .map(str::to_owned),
                            send_id: arguments["clientSendId"]
                                .as_str()
                                .filter(|s| !s.trim().is_empty())
                                .map(str::to_owned),
                            limit,
                            auto_start_background: optional_bool_field(
                                &arguments,
                                "autoStartBackground",
                            )?,
                        })
                    })();
                    match parsed {
                        Ok(sum_args) => match dev_group::run_summary(ep, sum_args).await {
                            Ok(v) => Ok((false, v)),
                            Err(e) => Ok((true, err_to_value(e))),
                        },
                        Err(e) => Ok((true, err_to_value(e))),
                    }
                }
                "aliasagent_participant_receipt" => match resolve_caller(&mut arguments) {
                    Ok(caller_id) => {
                        let prepared = (|| -> Result<Value> {
                            let client_request_id =
                                optional_string_field(&arguments, "clientRequestId")?;
                            let request_id = optional_string_field(&arguments, "requestId")?;
                            if client_request_id.is_none() && request_id.is_none() {
                                return Err(Error::Input(
                                    "需要 clientRequestId 或 requestId（至少一个）".into(),
                                ));
                            }
                            // Forward exactly the ids supplied (both when both are present)
                            // so the core can verify they point to the same receipt.
                            let mut input = arguments.clone();
                            if let Some(object) = input.as_object_mut() {
                                match &client_request_id {
                                    Some(id) => {
                                        object.insert("clientRequestId".into(), json!(id));
                                    }
                                    None => {
                                        object.remove("clientRequestId");
                                    }
                                }
                                match &request_id {
                                    Some(id) => {
                                        object.insert("requestId".into(), json!(id));
                                    }
                                    None => {
                                        object.remove("requestId");
                                    }
                                }
                            }
                            Ok(input)
                        })();
                        match prepared {
                            Ok(input) => {
                                match participant::invoke_action_quiet(
                                    ep,
                                    &caller_id,
                                    "receipt",
                                    input,
                                )
                                .await
                                {
                                    Ok(v) => Ok((false, v)),
                                    Err(e) => Ok((true, err_to_value(e))),
                                }
                            }
                            Err(e) => Ok((true, err_to_value(e))),
                        }
                    }
                    Err(e) => Ok((true, err_to_value(e))),
                },
                "aliasagent_participant_whoami"
                | "aliasagent_participant_read"
                | "aliasagent_participant_post"
                | "aliasagent_participant_delegate"
                | "aliasagent_participant_events" => {
                    let action = name.strip_prefix("aliasagent_participant_").unwrap();
                    match resolve_caller(&mut arguments) {
                        Ok(caller_id) => {
                            let input = if action == "whoami" {
                                json!({})
                            } else {
                                arguments
                            };
                            match participant::invoke_action_quiet(ep, &caller_id, action, input)
                                .await
                            {
                                Ok(v) => Ok((false, v)),
                                Err(e) => Ok((true, err_to_value(e))),
                            }
                        }
                        Err(e) => Ok((true, err_to_value(e))),
                    }
                }
                _ => Err((-32601, format!("Unknown MCP tool: {name}"))),
            };
            match result {
                Ok((is_error, value)) => Some(rpc_ok(id, tool_response(value, is_error))),
                Err((code, msg)) => Some(rpc_err(id, code, msg)),
            }
        }
        _ => Some(rpc_err(id, -32601, format!("Method not found: {method}"))),
    }
}

pub(super) async fn execute(endpoint: &Endpoint, args: &[String]) -> Result<u8> {
    let participant_only = match args {
        [] => false,
        [flag] if flag == "--participant-only" => true,
        _ => {
            return Err(Error::Input(
                "mcp-server 仅支持可选参数 --participant-only".into(),
            ));
        }
    };
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    for line in stdin.lock().lines() {
        let line = line.map_err(connection)?;
        let trimmed = line.trim_start_matches('\u{feff}').trim();
        if trimmed.is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<Value>(trimmed) {
            Ok(msg) => handle_rpc(Some(endpoint), participant_only, &msg).await,
            Err(e) => Some(rpc_err(Value::Null, -32700, format!("Parse error: {e}"))),
        };
        if let Some(resp) = reply {
            writeln!(stdout, "{resp}").map_err(connection)?;
            stdout.flush().map_err(connection)?;
        }
    }
    Ok(0)
}
