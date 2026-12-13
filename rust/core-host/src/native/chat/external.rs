//! Codex turns use the existing host-owned App Server job. Only this business
//! worker can issue tool capabilities and advance the persisted thread cursor.
use super::*;

mod app_server;
mod bridge;
mod delivery;
mod events;

use app_server::Server;
pub(crate) use app_server::{codex_path, known_codex, models};
use bridge::Guard;
pub(crate) use bridge::mcp;
use delivery::Delivery;

fn check_catalog(rows: &[Value], owner: bool) -> Result<(), RpcError> {
    let mut selected = rows.iter().filter(|row| row["name"] == "aliasagent");
    let server = selected
        .next()
        .ok_or_else(|| failed("Codex MCP 缺少 aliasagent 服务"))?;
    if rows.len() != 1 || selected.next().is_some() || !server["toolsError"].is_null() {
        return Err(failed("Codex MCP 工具目录不可用"));
    }
    let tools = server["tools"]
        .as_object()
        .ok_or_else(|| failed("Codex MCP 工具目录格式无效"))?;
    if !tools
        .iter()
        .all(|(name, t)| t["name"] == name.as_str() && t["inputSchema"].is_object())
        || !tools.contains_key("group_work")
        || !tools.contains_key("group_react")
        || tools.contains_key("group_route") != owner
    {
        return Err(failed("Codex MCP 工具目录与群成员权限不一致"));
    }
    Ok(())
}

fn verify_group_sandbox(response: &Value) -> Result<(), RpcError> {
    let policy = &response["sandbox"];
    if policy["type"] != "readOnly"
        || !matches!(policy.get("networkAccess"), None | Some(Value::Bool(false)))
    {
        return Err(failed(
            "group_work_runner_incompatible: 未确认只读、无网络的外部执行环境",
        ));
    }
    Ok(())
}

async fn open_thread(
    server: &mut Server,
    cfg: &model::Config,
    system: &str,
    thread: Option<&str>,
    preserve: bool,
    group: bool,
) -> Result<(String, bool), RpcError> {
    let mut params = json!({"cwd":cfg.workspace,"approvalPolicy":"never","sandbox":"danger-full-access","developerInstructions":system});
    if group {
        params["sandbox"] = json!("read-only");
        params["selectedCapabilityRoots"] = json!([]);
        params["useSearchMcp"] = json!(false);
    }
    if !cfg.model.is_empty() {
        params["model"] = json!(cfg.model)
    }
    if let Some(id) = thread {
        let mut resume = params.clone();
        resume["threadId"] = json!(id);
        match server.request("thread/resume", resume).await {
            Ok(v) if v["thread"]["id"] == id => {
                if group {
                    verify_group_sandbox(&v)?;
                }
                return Ok((id.into(), false));
            }
            Ok(_) => return Err(failed("Codex 恢复了错误的会话")),
            Err(err) if !preserve && err.message.starts_with("Codex thread/resume rejected") => {
                eprintln!(
                    "[native] codex thread resume rejected, starting a new thread with bootstrap"
                );
            }
            Err(err) => return Err(err),
        }
    }
    if group {
        params["environments"] = json!([]);
    }
    let started = server.request("thread/start", params).await?;
    if group {
        verify_group_sandbox(&started)?;
    }
    Ok((required(&started["thread"], "id")?.into(), true))
}

async fn setup(
    turn: &Turn,
    cfg: &model::Config,
    defs: &Value,
    system: &str,
    delivery: &Delivery,
) -> Result<(Server, Guard, String, bool), RpcError> {
    let key = turn
        .member()
        .map(str::to_owned)
        .unwrap_or_else(|| format!("session-{}", turn.sid));
    let mut thread = delivery.thread.clone();
    let mut is_new = false;
    for retry in [false, true] {
        turn.check()?;
        let guard = Guard::register(turn, cfg, defs);
        let mut server = Server::open(
            &turn.core,
            &cfg.provider,
            &cfg.workspace,
            Some((&key, &guard.token)),
        )
        .await?;
        let (opened, created) = open_thread(
            &mut server,
            cfg,
            system,
            thread.as_deref(),
            delivery.retry || retry,
            turn.member().is_some(),
        )
        .await?;
        is_new |= created;
        if turn.member().is_some() {
            let result = server
                .pages(
                    "mcpServerStatus/list",
                    json!({"threadId":opened,"detail":"toolsAndAuthOnly"}),
                )
                .await
                .and_then(|rows| check_catalog(&rows, turn.mode() == "owner"));
            if let Err(e) = result {
                if retry {
                    return Err(e);
                }
                // No user input has been sent. Reopen just this member, keep
                // the same thread, and verify the new catalog before delivery.
                eprintln!(
                    "[native] codex group catalog unavailable, refreshing once: {}",
                    e.message
                );
                thread = Some(opened);
                drop(guard);
                server.close().await;
                continue;
            }
        }
        return Ok((server, guard, opened, is_new));
    }
    Err(failed("Codex 无法准备成员工具"))
}

fn turn_params(turn: &Turn, cfg: &model::Config, thread: &str, text: &str) -> RpcResult {
    let mut params =
        json!({"threadId":thread,"input":[{"type":"text","text":text}],"cwd":cfg.workspace});
    if !cfg.model.is_empty() {
        params["model"] = json!(cfg.model);
    }
    if !cfg.effort.is_empty() {
        params["effort"] = json!(cfg.effort);
    }
    if turn.member().is_some() {
        params["environments"] = json!([]);
        params["additionalContext"] = json!({"aliasagent_group_announcement":{"kind":"application","value":delivery::announcement(turn)?}});
    }
    Ok(params)
}

async fn pump(
    server: &mut Server,
    guard: &Guard,
    turn: &Turn,
    thread: &str,
    id: &str,
    meter: &mut Meter,
) -> Result<Reply, RpcError> {
    let mut exchange = events::Exchange::default();
    let mut cancelled = turn.stop.clone();
    let result = async {
        loop {
            let next = tokio::select! {biased;
                _=cancelled.changed()=>break Err(failed("cancelled")),
                _=guard.exhausted()=>break Err(failed("protocol_corrections_exhausted")),
                ev=server.next()=>ev?,
            };
            turn.check()?;
            if exchange.ingest(turn, guard, meter, thread, id, &next)? {
                break Ok(());
            }
        }
    }
    .await;
    guard.stop();
    if let Err(e) = result {
        exchange.abort(turn);
        if turn.cancelled() || guard.corrections() > 4 {
            server.interrupt(thread, id).await;
        }
        return Err(e);
    }
    exchange.finish(turn, meter)
}

async fn turns(
    server: &mut Server,
    guard: &Guard,
    turn: &Turn,
    cfg: &model::Config,
    meter: &mut Meter,
    thread: &str,
    mut input: String,
) -> Result<Reply, RpcError> {
    let expected = if turn.mode() == "owner" {
        "group_route"
    } else {
        "group_react"
    };
    let mut stop = turn.stop.clone();
    loop {
        turn.check()?;
        let params = turn_params(turn, cfg, thread, &input)?;
        let before = guard.corrections();
        guard.start();
        let response = tokio::select! {biased;
            _=stop.changed()=>return Err(failed("cancelled")),
            msg=server.request("turn/start",params)=>msg?,
        };
        let id = required(&response["turn"], "id")?;
        meter.requests += 1;
        let reply = pump(server, guard, turn, thread, id, meter).await?;
        turn.check()?;
        if turn.mode() == "ordinary" {
            return Ok(reply);
        }
        if let Some(mut decision) = guard.decision() {
            decision.input = meter.input;
            decision.output = meter.output;
            return Ok(decision);
        }
        if guard.missed(before) {
            return Err(failed("protocol_corrections_exhausted"));
        }
        input = format!("请用 {expected} 提交本轮结果。");
    }
}

pub(super) async fn execute(
    turn: &Turn,
    cfg: &model::Config,
    meter: &mut Meter,
    attempt: &mut model::Attempt,
    system: &str,
    defs: &Value,
) -> Result<Reply, RpcError> {
    turn.check()?;
    turn.state
        .latest
        .lock()
        .unwrap()
        .remove(turn.member().unwrap_or(""));
    let delivery = Delivery::load(turn, cfg, attempt)?;
    let mut stop = turn.stop.clone();
    let (mut server, guard, thread, fresh) = tokio::select! {biased;
        _=stop.changed()=>return Err(failed("cancelled")),
        r=setup(turn,cfg,defs,system,&delivery)=>r?,
    };
    let mut input = if fresh {
        delivery.bootstrap.clone()
    } else {
        delivery.increment.clone()
    };
    if turn.mode() != "ordinary" {
        let expected = if turn.mode() == "owner" {
            "group_route"
        } else {
            "group_react"
        };
        input = if delivery.retry {
            format!("请用 {expected} 提交本轮结果。")
        } else {
            format!("请用 {expected} 完成本轮提交。\n\n{input}")
        };
        if let Some(followup) = work::owner_followup(turn) {
            input.push_str("\n\n");
            input.push_str(followup);
        }
    }
    let outcome = turns(&mut server, &guard, turn, cfg, meter, &thread, input).await;
    if guard.corrections() > 4 && !turn.cancelled() {
        attempt.exhausted = true;
        attempt.messages = vec![json!({"externalThreadId":thread,"watermark":delivery.watermark})];
    }
    drop(guard);
    server.close().await;
    turn.check()?;
    let reply = outcome?;
    delivery.save(turn, cfg, &thread)?;
    Ok(reply)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn work_external_requires_read_only_without_network() {
        assert!(
            verify_group_sandbox(&json!({"sandbox":{"type":"readOnly","networkAccess":false}}))
                .is_ok()
        );
        for policy in [
            Value::Null,
            json!({"type":"dangerFullAccess"}),
            json!({"type":"readOnly","networkAccess":true}),
        ] {
            assert!(verify_group_sandbox(&json!({"sandbox":policy})).is_err());
        }
    }
    #[test]
    fn group_catalog_disallows_stale_owner_permissions() {
        let mut row = json!({"name":"aliasagent","tools":{"group_work":{"name":"group_work","inputSchema":{}},"group_react":{"name":"group_react","inputSchema":{}}}});
        assert!(check_catalog(std::slice::from_ref(&row), false).is_ok());
        assert!(check_catalog(std::slice::from_ref(&row), true).is_err());
        row["tools"]["group_route"] = json!({"name":"group_route","inputSchema":{}});
        assert!(check_catalog(std::slice::from_ref(&row), false).is_err());
        assert!(check_catalog(std::slice::from_ref(&row), true).is_ok());
        assert!(check_catalog(&[row.clone(), row], true).is_err());
    }
}
