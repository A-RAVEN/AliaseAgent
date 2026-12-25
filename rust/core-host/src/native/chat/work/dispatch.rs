//! Publication is a step-local decision. Only a committed work event can
//! create an invitation. A new step has its own dispatch state.
use super::*;

#[derive(Default)]
pub(in crate::native::chat) struct State {
    roster: Option<Vec<group::Member>>,
    pending: Option<Rejected>,
    choose_claim: bool,
    stopped: bool,
    pub(super) invited: bool,
    pub(super) publish_disabled: bool,
}

fn normalize(name: &str) -> String {
    name.chars().filter(|c| !c.is_whitespace()).collect()
}

fn unique<'a>(roster: &'a [group::Member], name: &str) -> Option<&'a str> {
    let key = normalize(name);
    let mut found = roster.iter().filter(|m| normalize(&m.name) == key);
    let first = found.next()?;
    (!key.is_empty() && found.next().is_none()).then_some(first.id.as_str())
}

pub(super) fn candidates(turn: &Turn, cfg: &model::Config, live: &model::Config) -> Vec<String> {
    if turn.mode() != "owner"
        || turn.lease["stepId"].as_str().is_none()
        || turn.lease["requestId"].as_str().is_none()
        || turn.delegated_by.is_some()
    {
        return vec![];
    }
    let mut state = turn.dispatch.lock().unwrap();
    let roster = state.roster.get_or_insert_with(|| cfg.members.clone());
    roster
        .iter()
        .filter(|m| {
            Some(m.id.as_str()) != turn.member()
                && unique(roster, &m.name) == Some(&m.id)
                && unique(&live.members, &m.name) == Some(&m.id)
        })
        .map(|m| m.name.clone())
        .collect()
}

pub(super) fn recipient(
    c: &Connection,
    turn: Option<&Turn>,
    task: &Value,
    index: usize,
) -> Result<Option<String>, RpcError> {
    let Some(raw) = task.get("inviteMember") else {
        return Ok(None);
    };
    let bad = || {
        invalid(format!(
            "tasks[{index}].inviteMember 请从当前本群候选中选一个唯一显示名，不能用外部参与者或自己。"
        ))
    };
    let turn = turn.filter(|t| t.mode() == "owner").ok_or_else(bad)?;
    let name = raw.as_str().ok_or_else(bad)?;
    let live = group::roster(c, &turn.sid)?;
    let id = unique(&live, name).ok_or_else(bad)?;
    let state = turn.dispatch.lock().unwrap();
    if Some(id) == turn.member()
        || state.roster.as_deref().and_then(|r| unique(r, name)) != Some(id)
    {
        return Err(bad());
    }
    Ok(Some(id.to_owned()))
}

pub(in crate::native::chat) const MIXED: &str = "发布工作须单独调用 group_work，本批未执行。请单独 publish，可在每项用 inviteMember 选择本群接手人。";
pub(in crate::native::chat) const BLOCKED: &str =
    "工作尚未派出。请单独修正 publish，或用 group_work 的 end_dispatch 结束这次未成功的派工。";

struct Rejected {
    titles: Option<Vec<String>>,
    correction: String,
    seen: BTreeSet<String>,
    issue: &'static str,
}

fn titles(input: &Value) -> Option<Vec<String>> {
    if !input["tasks"].is_array() {
        return input.get("task").unwrap_or(input)["title"]
            .as_str()
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(|v| vec![v.into()]);
    }
    let mut titles = input["tasks"]
        .as_array()?
        .iter()
        .map(|t| {
            t["title"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        })
        .collect::<Option<Vec<_>>>()?;
    titles.sort();
    (!titles.is_empty()).then_some(titles)
}

pub(in crate::native::chat) fn pending(turn: &Turn) -> bool {
    let state = turn.dispatch.lock().unwrap();
    state.pending.is_some() || state.choose_claim
}

pub(in crate::native::chat) fn issue(turn: &Turn) -> Option<&'static str> {
    turn.dispatch
        .lock()
        .unwrap()
        .pending
        .as_ref()
        .map(|p| p.issue)
}

pub(in crate::native::chat) fn stopped(turn: &Turn) -> bool {
    turn.dispatch.lock().unwrap().stopped
}

pub(in crate::native::chat) fn silent(turn: &Turn) -> Result<bool, RpcError> {
    if turn.mode() != "owner"
        || turn.lease["forced"] == true
        || pending(turn)
        || !turn.dispatch.lock().unwrap().invited
        || snapshot(turn)?.is_some()
    {
        return Ok(false);
    }
    Ok(!super::review_pending(&*db(&turn.core)?, turn)?)
}

pub(in crate::native::chat) fn is_publish(call: &Value) -> bool {
    call["name"] == "group_work" && call["input"]["action"] == "publish"
}

// Count repetitions of a rejected operation, never call IDs or successful
// list queries. The existing recovery loop also observes tool errors.
pub(in crate::native::chat) fn reject(turn: &Turn, input: &Value, reason: &str) {
    if turn.mode() != "owner" {
        return;
    }
    let mut state = turn.dispatch.lock().unwrap();
    if state.publish_disabled {
        return;
    }
    let issue = if reason == MIXED {
        "mixed"
    } else if reason.contains("inviteMember") {
        "member"
    } else if reason.contains("requiredResults") {
        "goal"
    } else {
        "invalid"
    };
    let p = state.pending.get_or_insert_with(|| Rejected {
        titles: titles(input),
        correction: new_id(),
        seen: BTreeSet::new(),
        issue,
    });
    if issue != "invalid" {
        p.issue = issue;
    }
    if !p.seen.insert(digest(&json!([input, reason]))) {
        state.stopped = true;
    }
}

pub(super) fn constrain(turn: &Turn, tools: &mut Vec<Value>) {
    let state = turn.dispatch.lock().unwrap();
    if state.choose_claim {
        tools.retain_mut(|item| {
            if item["name"] != "group_work" {
                return false;
            }
            let field = if item["inputSchema"].is_object() {
                "inputSchema"
            } else {
                "input_schema"
            };
            let props = &mut item[field]["properties"];
            let actions = &mut props["action"]["enum"];
            if let Some(actions) = actions.as_array_mut() {
                actions.retain(|v| v == "list" || v == "claim");
                actions.push(json!("decline"));
            }
            item["description"] = json!(ONE_CLAIM);
            true
        });
        return;
    }
    let Some(p) = &state.pending else { return };
    tools.retain_mut(|item| match item["name"].as_str() {
        Some("group_work") => {
            let field = if item["inputSchema"].is_object() {
                "inputSchema"
            } else {
                "input_schema"
            };
            let props = &mut item[field]["properties"];
            if let Some(actions) = props["action"]["enum"].as_array_mut() {
                actions.retain(|a| {
                    matches!(
                        a.as_str(),
                        Some(
                            "publish"
                                | "list"
                                | "confirm"
                                | "reopen"
                                | "reject"
                                | "fail"
                                | "cancel"
                                | "delete"
                        )
                    )
                });
                actions.push(json!("end_dispatch"));
            }
            props["correction"] = json!({"type":"string","enum":[p.correction],
                    "description":"纠正时保留原任务标题。标题缺失或需修改时填此关联值。"});
            item["description"] = json!(BLOCKED);
            true
        }
        Some("group_read") => true,
        _ => false,
    });
}

pub(super) fn check(turn: &Turn, input: &Value) -> Result<bool, RpcError> {
    let mut state = turn.dispatch.lock().unwrap();
    if state.stopped {
        return Err(invalid("派工已结束"));
    }
    if state.choose_claim {
        return match input["action"].as_str() {
            Some("claim" | "list") => Ok(false),
            Some("decline") => {
                state.stopped = true;
                Ok(true)
            }
            _ => Err(invalid(ONE_CLAIM)),
        };
    }
    let Some(p) = state.pending.as_ref() else {
        if input["action"] == "end_dispatch" || input.get("correction").is_some() {
            return Err(invalid("没有待纠正的发布"));
        }
        return Ok(false);
    };
    match input["action"].as_str() {
        Some("end_dispatch") => {
            state.stopped = true;
            Ok(true)
        }
        Some("publish") => {
            if let Some(key) = input.get("correction") {
                if key != &p.correction {
                    return Err(invalid("发布纠正标识已失效"));
                }
            } else if p.titles.is_none() || p.titles != titles(input) {
                return Err(invalid(
                    "请保留原批次各项标题，改名或补标题须使用当前 correction。",
                ));
            }
            Ok(false)
        }
        Some("list" | "confirm" | "reopen" | "reject" | "fail" | "cancel" | "delete") => Ok(false),
        _ => Err(invalid(BLOCKED)),
    }
}

pub(super) fn committed(turn: &Turn, input: &Value) {
    let mut state = turn.dispatch.lock().unwrap();
    state.pending = None;
    state.invited |= input["tasks"]
        .as_array()
        .is_some_and(|tasks| tasks.iter().any(|t| t.get("inviteMember").is_some()));
}

pub(super) fn unknown(turn: &Turn, input: &Value) {
    reject(turn, input, "unknown");
    let mut state = turn.dispatch.lock().unwrap();
    if let Some(p) = state.pending.as_mut() {
        p.issue = "unknown";
    }
    state.stopped = true;
}

pub(in crate::native::chat) const ONE_CLAIM: &str = "本批没有认领任何工作。一人同时只能接一项。请单独调用一次 group_work claim，选择一个工作 id；不接手用 decline。";

pub(in crate::native::chat) fn hint(turn: &Turn) -> &'static str {
    if turn.dispatch.lock().unwrap().choose_claim {
        ONE_CLAIM
    } else {
        BLOCKED
    }
}

pub(in crate::native::chat) fn mixed_claim(turn: &Turn, calls: &[Value]) -> bool {
    if calls.len() < 2
        || turn.mode() != "reaction"
        || turn.lease["forced"] == true
        || turn.work_execution.is_some()
    {
        return false;
    }
    let ids = calls
        .iter()
        .filter(|v| v["name"] == "group_work" && v["input"]["action"] == "claim")
        .filter_map(|v| v["input"]["id"].as_str())
        .filter(|id| turn.lease["offeredWork"].get(*id).is_some())
        .collect::<Vec<_>>();
    if ids.is_empty() {
        return false;
    }
    let mut rejected = turn.rejected_claims.lock().unwrap();
    for id in ids {
        if !rejected.iter().any(|v| v == id) {
            rejected.push(id.to_owned());
        }
    }
    turn.dispatch.lock().unwrap().choose_claim = true;
    true
}

pub(super) fn claimed(turn: &Turn, id: &Value) {
    turn.dispatch.lock().unwrap().choose_claim = false;
    turn.rejected_claims.lock().unwrap().retain(|v| id != v);
}

// A direct publication is just syntactic sugar. The stored fingerprint,
// permission checks and returned array are identical across both forms.
pub(super) fn normalize_publication(call: &Value) -> Result<Value, RpcError> {
    let mut normalized = call.clone();
    let input = &mut normalized["input"];
    let mut task = json!({});
    for key in ["title", "acceptance", "inviteMember", "requiredResults"] {
        if let Some(value) = input.as_object_mut().and_then(|obj| obj.remove(key)) {
            task[key] = value;
        }
    }
    let single = input.as_object_mut().and_then(|obj| obj.remove("task"));
    if single.is_some() && task != json!({}) {
        return Err(invalid("请用 task 发布一项，不能与平铺字段混填。"));
    }
    if single.is_some() || task != json!({}) {
        let task = single.unwrap_or(task);
        if input.get("tasks").is_some() {
            return Err(invalid(
                "单项字段与 tasks 不可混填。发布一项请省略 tasks，批量请把所有字段放在各自任务内。",
            ));
        }
        input["tasks"] = json!([task]);
    }
    Ok(normalized)
}

// Only this actor's original receipt is authoritative after a lost result.
pub(super) fn receipt(turn: &Turn, call: &Value) -> Result<Option<String>, RpcError> {
    let request = format!("{}:{}", turn.run_id, required(call, "id")?);
    let c = db(&turn.core)?;
    turn.validate(&c)?;
    if owner(&c, &turn.sid)?.as_deref() != turn.member() {
        return Err(invalid("owner_required"));
    }
    Ok(c.query_row("SELECT result FROM work_events WHERE sid=? AND actor=? AND request=? AND fingerprint=? AND action='publish'",
        params![turn.sid,turn.member(),request,digest(&call["input"])],|r|r.get::<_,String>(0)).optional()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native::chat::tests::{Scratch, publish_input, tracked_group, work_call, work_turn};

    #[tokio::test]
    async fn dispatch_receipt_is_scoped_and_unknown_cannot_retry() {
        let scratch = Scratch::new();
        let core = crate::native::fixture::core(&scratch.0);
        let sid = tracked_group(&core);
        let mut t = work_turn(&core, &sid, "A");
        t.lease["mode"] = json!("owner");
        let input = publish_input("原任务");
        let created = work_call(&t, "ok", input.clone()).unwrap();
        let call = json!({"id":"ok","input":input});
        let content = receipt(&t, &call).unwrap().unwrap();
        assert_eq!(serde_json::from_str::<Value>(&content).unwrap(), created);
        assert!(
            receipt(&t, &json!({"id":"other","input":input}))
                .unwrap()
                .is_none()
        );
        assert!(
            receipt(&t, &json!({"id":"ok","input":publish_input("其他")}))
                .unwrap()
                .is_none()
        );
        assert!(receipt(&t, &json!({"input":input})).is_err());
        unknown(&t, &input);
        assert!(stopped(&t));
        assert!(work_call(&t, "again", input).is_err());
        assert_eq!(issue(&t), Some("unknown"));
        assert_eq!(offers(&t).unwrap().len(), 1);
    }
}
