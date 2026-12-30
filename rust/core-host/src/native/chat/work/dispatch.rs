//! Publication is a step-local decision. Only a committed work event can
//! create an invitation. A new step has its own dispatch state.
use super::*;

#[derive(Default)]
pub(in crate::native::chat) struct State {
    roster: Option<Vec<group::Member>>,
    pending: Vec<Rejected>,
    pub(super) automated: bool,
    pub(super) active: Option<String>,
    resumed: BTreeSet<String>,
    choose_claim: bool,
    multiple: bool,
    stopped: bool,
    pub(super) invited: bool,
    pub(in crate::native::chat) publish_disabled: bool,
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

pub(in crate::native::chat) const MIXED: &str = "发布工作须单独调用 group_work，本批未执行。请保持原批次每项的 title 与有效 inviteMember 不变，单独重发 publish（勿改写标题词句，可在每项用 inviteMember 选择本群接手人）。";
pub(in crate::native::chat) const BLOCKED: &str =
    "工作尚未派出。请单独修正 publish，或用 group_work 的 end_dispatch 结束这次未成功的派工。";

struct Rejected {
    independent: bool,
    tasks: Vec<Value>,
    correction: String,
    seen: BTreeSet<String>,
    issue: &'static str,
}

fn tasks(input: &Value) -> Vec<Value> {
    if let Some(items) = input["tasks"].as_array() {
        return items.clone();
    }
    vec![input.get("task").unwrap_or(input).clone()]
}

// Structural correspondence only. Never match the same replacement twice,
// including when two items have the same title or acceptance text.
fn covers<T>(old: &[T], new: &[T], compatible: impl Fn(&T, &T) -> bool) -> bool {
    if old.len() > new.len() {
        return false;
    }
    let mut taken = vec![None; new.len()];
    for first in 0..old.len() {
        let mut queue = std::collections::VecDeque::from([first]);
        let mut parent = vec![None; old.len()];
        let mut visited = vec![false; new.len()];
        let mut found = false;
        'search: while let Some(i) = queue.pop_front() {
            for (j, v) in new.iter().enumerate() {
                if visited[j] || !compatible(&old[i], v) {
                    continue;
                }
                visited[j] = true;
                if let Some(other) = taken[j] {
                    parent[other] = Some((i, j));
                    queue.push_back(other);
                } else {
                    let (mut a, mut b) = (i, j);
                    loop {
                        taken[b] = Some(a);
                        let Some((x, y)) = parent[a] else { break };
                        (a, b) = (x, y);
                    }
                    found = true;
                    break 'search;
                }
            }
        }
        if !found {
            return false;
        }
    }
    true
}

fn normalize_title_for_correction(raw: &str) -> String {
    raw.chars()
        .filter(|c| {
            !c.is_whitespace()
                && !c.is_ascii_punctuation()
                && !matches!(
                    c,
                    '（' | '）'
                        | '：'
                        | '，'
                        | '。'
                        | '、'
                        | '；'
                        | '！'
                        | '？'
                        | '【'
                        | '】'
                        | '《'
                        | '》'
                        | '「'
                        | '」'
                        | '『'
                        | '』'
                        | '“'
                        | '”'
                        | '‘'
                        | '’'
                        | '—'
                        | '–'
                        | '…'
                        | '·'
                        | '／'
                        | '－'
                        | '＋'
                        | '＝'
                )
        })
        .flat_map(char::to_lowercase)
        .collect()
}

impl Rejected {
    fn matches(&self, input: &Value, roster: Option<&[group::Member]>) -> bool {
        if input["independent"] == true {
            return false;
        }
        let keyed = match input.get("correction") {
            Some(key) if key == &self.correction => true,
            Some(_) => return false,
            None => false,
        };
        let replacement = tasks(input);
        let string = |v: &Value| v.as_str().map(str::trim).unwrap_or_default().to_owned();
        !self.tasks.is_empty()
            && self.tasks.len() == replacement.len()
            && covers(&self.tasks, &replacement, |a, b| {
                let title = string(&a["title"]);
                let other = string(&b["title"]);
                let norm_a = normalize_title_for_correction(&title);
                let norm_b = normalize_title_for_correction(&other);
                let same_title = !title.is_empty()
                    && (title == other || (!norm_a.is_empty() && norm_a == norm_b));
                let known_recipient = a["inviteMember"].as_str().and_then(|s| unique(roster?, s));
                if known_recipient.is_some()
                    && known_recipient
                        != b["inviteMember"].as_str().and_then(|s| unique(roster?, s))
                {
                    return false;
                }
                same_title || (keyed && title.is_empty() && !other.is_empty())
            })
    }
}

pub(in crate::native::chat) fn pending(turn: &Turn) -> bool {
    let state = turn.dispatch.lock().unwrap();
    !state.pending.is_empty() || state.choose_claim
}

pub(in crate::native::chat) fn issue(turn: &Turn) -> Option<&'static str> {
    turn.dispatch
        .lock()
        .unwrap()
        .pending
        .first()
        .map(|p| p.issue)
}

// A refused dispatch cannot terminate a different active execution.
// Restore its normal surface once, without erasing unrelated failures.
pub(in crate::native::chat) fn resume_active(turn: &Turn, closing: &mut bool) {
    if !*closing {
        return;
    }
    let mut state = turn.dispatch.lock().unwrap();
    if let Some(id) = state.active.clone()
        && !state.pending.is_empty()
        && state.resumed.insert(id)
    {
        *closing = false;
    }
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
    Ok(true)
}

pub(in crate::native::chat) fn is_publish(call: &Value) -> bool {
    call["name"] == "group_work" && call["input"]["action"] == "publish"
}

// Count repetitions of a rejected operation, never call IDs or successful
// list queries. The existing recovery loop also observes tool errors.
pub(in crate::native::chat) fn reject(turn: &Turn, input: &Value, reason: &str) {
    reject_at(turn, input, reason, &mut Default::default())
}
pub(in crate::native::chat) fn reject_at(
    turn: &Turn,
    input: &Value,
    reason: &str,
    occurrences: &mut std::collections::HashMap<String, usize>,
) {
    if turn.mode() != "owner" {
        return;
    }
    let mut state = turn.dispatch.lock().unwrap();
    if state.automated {
        return;
    }
    let issue = if reason == MIXED {
        "mixed"
    } else if reason.contains("inviteMember 请从") {
        "member"
    } else {
        "invalid"
    };
    let mut items = tasks(input);
    for item in &mut items {
        if item["inviteMember"].as_str().is_some_and(|name| {
            state.roster.as_deref().and_then(|r| unique(r, name)) == turn.member()
        }) {
            item.as_object_mut().unwrap().remove("inviteMember");
        }
    }
    let independent = input["independent"] == true;
    let count = occurrences
        .entry(digest(&json!([independent, items])))
        .or_default();
    let occurrence = *count;
    *count += 1;
    let exact = state
        .pending
        .iter()
        .enumerate()
        .filter(|(_, p)| p.independent == independent && p.tasks == items)
        .nth(occurrence)
        .map(|(i, _)| i);
    let idx = if let Some(i) = exact {
        i
    } else if state.pending.is_empty() || input["independent"] == true || reason == MIXED {
        state.pending.push(Rejected {
            independent,
            tasks: items,
            correction: new_id(),
            seen: BTreeSet::new(),
            issue,
        });
        state.pending.len() - 1
    } else {
        state
            .pending
            .iter()
            .position(|p| p.matches(input, state.roster.as_deref()))
            .unwrap_or(0)
    };
    let p = &mut state.pending[idx];
    if issue != "invalid" {
        p.issue = issue;
    }
    if !p.seen.insert(digest(&json!([input, reason]))) && state.active.is_none() {
        state.stopped = true;
    }
}

fn submitted(c: &Connection, turn: &Turn, id: Option<&str>) -> bool {
    c.query_row("SELECT EXISTS(SELECT 1 FROM group_work w JOIN work_audit a ON a.work=w.id AND a.execution=w.execution AND a.member=w.runner
        JOIN work_proofs p ON p.audit=a.seq WHERE w.sid=?1 AND w.execution IN (SELECT execution FROM temp.usable_work_grants WHERE scope=?2) AND w.runner=?3 AND w.state='active'
        AND p.outcome='ok' AND p.artifact IS NOT NULL AND (?4 IS NULL OR p.artifact=?4)
        AND NOT EXISTS(SELECT 1 FROM messages m JOIN json_each(m.attachments) j WHERE m.session_id=w.sid AND m.author=w.runner
        AND m.visibility='public' AND json_extract(j.value,'$.id')=p.artifact))",
        params![turn.sid,turn.lease["requestId"].as_str(),turn.member(),id],|r|r.get(0)).unwrap_or(false)
}

pub(in crate::native::chat) fn delivery(turn: &Turn, input: &Value) -> bool {
    if input["pass"] != false
        || input["message"] != ""
        || !input["members"].as_array().is_none_or(Vec::is_empty)
        || input.as_object().is_none_or(|o| {
            o.keys().any(|k| {
                !matches!(
                    k.as_str(),
                    "pass" | "message" | "members" | "attachment_ids"
                )
            })
        })
    {
        return false;
    }
    let Ok(c) = db(&turn.core) else { return false };
    input["attachment_ids"].as_array().is_some_and(|ids| {
        !ids.is_empty()
            && ids
                .iter()
                .all(|id| id.as_str().is_some_and(|id| submitted(&c, turn, Some(id))))
    })
}

pub(super) fn constrain(c: &Connection, turn: &Turn, tools: &mut Vec<Value>) {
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
            item["description"] = json!(if state.multiple {ONE_CLAIM} else {SEPARATE_CLAIM});
            true
        });
        return;
    }
    if state.pending.is_empty() {
        return;
    }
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
                                | "complete" | "withdraw" | "release" | "reject"
                        )
                    )
                });
                if turn.work_execution.is_none(){actions.push(json!("end_dispatch"));}
            }
            if !state.publish_disabled {
                let keys=state.pending.iter().map(|p|p.correction.as_str()).collect::<Vec<_>>();
                props["independent"]=json!({"type":"boolean","description":"另发独立工作时选用，不解除未派出的工作。"});
                props["correction"]=json!({"type":"string","enum":keys,"description":"纠正时选择原批次，保留原说明和有效接手人。"});
            }
            item["description"]=json!(if state.publish_disabled {OWNED}else{BLOCKED});
            true
        }
        Some("group_read"|"read_tool_result")=>true,
        Some("group_send")=>false,
        Some("group_route"|"group_react")=>submitted(c,turn,None),
        _=>turn.work_execution.is_some(),
    });
}

pub(super) fn check(turn: &Turn, input: &Value) -> Result<bool, RpcError> {
    if matches!(input["action"].as_str(),Some("decline"|"end_dispatch"))
        && !input.as_object().is_some_and(|o|o.keys().all(|k|k=="action")) {
        return Err(invalid("此操作只需 action"));
    }
    let mut state = turn.dispatch.lock().unwrap();
    if state.stopped && !matches!(input["action"].as_str(), Some("release" | "complete" | "withdraw")) {
        return Err(invalid("派工已结束"));
    }
    if state.choose_claim {
        return match input["action"].as_str() {
            Some("claim" | "list") => Ok(false),
            Some("decline") => {
                state.stopped = true;
                Ok(true)
            }
            _ => Err(invalid(if state.multiple {ONE_CLAIM}else{SEPARATE_CLAIM})),
        };
    }
    if state.pending.is_empty() {
        if input["action"] == "end_dispatch" {
            return Err(invalid("没有待纠正的发布"));
        }
        return Ok(false);
    };
    match input["action"].as_str() {
        Some("end_dispatch") if state.active.is_some() => Err(invalid(OWNED)),
        Some("end_dispatch") => {
            state.stopped = true;
            Ok(true)
        }
        Some("publish") if !state.publish_disabled => Ok(false),
        Some("list" | "complete" | "withdraw" | "release" | "reject") => Ok(false),
        _ => Err(invalid(BLOCKED)),
    }
}

// Validate after the ordinary transaction checks, but before commit, so a
// malformed correction still reports its original field error.
pub(super) fn correction(turn: &Turn, input: &Value) -> Result<(), RpcError> {
    let state = turn.dispatch.lock().unwrap();
    if input["independent"] == true {
        if input.get("correction").is_some() {
            return Err(invalid("独立发布不能同时纠正"));
        }
        return Ok(());
    }
    if state.pending.is_empty() && input.get("correction").is_some() {
        return Err(invalid("没有待纠正的发布"));
    }
    if !state.pending.is_empty()
        && !state
            .pending
            .iter()
            .any(|p| p.matches(input, state.roster.as_deref()))
    {
        let expected = state
            .pending
            .iter()
            .map(|p| {
                p.tasks
                    .iter()
                    .map(|t| {
                        let title = t["title"].as_str().map(str::trim).unwrap_or("");
                        let title_part = if title.is_empty() {
                            format!("缺标题(correction={:?})", p.correction)
                        } else {
                            format!("title={title:?}")
                        };
                        let valid_member = t["inviteMember"].as_str().and_then(|raw| {
                            let roster = state.roster.as_deref()?;
                            let id = unique(roster, raw)?;
                            (Some(id) != turn.member()).then(|| raw.trim())
                        });
                        match valid_member {
                            Some(m) if !m.is_empty() => format!("{title_part}, 接手人={m:?}"),
                            _ => title_part,
                        }
                    })
                    .collect::<Vec<_>>()
                    .join("; ")
            })
            .collect::<Vec<_>>()
            .join(" | ");
        return Err(invalid(format!(
            "请原样保留原批次每项工作描述和有效接手人，缺失标题用对应 correction 补齐。待保留原批次：[{expected}]。无法对应时先结束本次派工。"
        )));
    }
    Ok(())
}

pub(super) fn committed(turn: &Turn, input: &Value) {
    let mut state = turn.dispatch.lock().unwrap();
    if let Some(index) = state
        .pending
        .iter()
        .position(|p| p.matches(input, state.roster.as_deref()))
    {
        state.pending.remove(index);
    }
    state.invited |= input["tasks"]
        .as_array()
        .is_some_and(|tasks| tasks.iter().any(|t| t.get("inviteMember").is_some()));
}

pub(super) fn unknown(turn: &Turn, input: &Value) {
    reject(turn, input, "unknown");
    let mut state = turn.dispatch.lock().unwrap();
    if let Some(p) = state.pending.first_mut() {
        p.issue = "unknown";
    }
    state.stopped = true;
}

pub(in crate::native::chat) const ONE_CLAIM: &str = "本批没有认领任何工作。一人同时只能接一项。请单独调用一次 group_work claim，选择一个工作 id；不接手用 decline。";

pub(in crate::native::chat) const SEPARATE_CLAIM:&str="本批未认领。请单独调用 group_work claim，不要同时进行其他操作。";
const OWNED:&str="本轮已认领，不能再发布。";
pub(in crate::native::chat) fn multiple_claims(calls:&[Value])->bool{
    calls.iter().filter(|v|v["name"]=="group_work" && v["input"]["action"]=="claim")
        .filter_map(|v|v["input"]["id"].as_str()).filter(|id|!id.trim().is_empty())
        .collect::<BTreeSet<_>>().len()>1
}
pub(in crate::native::chat) fn hint(turn: &Turn) -> &'static str {
    let state = turn.dispatch.lock().unwrap();
    if state.choose_claim {
        if state.multiple {ONE_CLAIM}else{SEPARATE_CLAIM}
    } else if state.publish_disabled {
        OWNED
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
    let mut state=turn.dispatch.lock().unwrap();
    state.choose_claim=true;
    state.multiple=multiple_claims(calls);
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

    #[test]
    fn dispatch_requires_complete_original_batch() {
        let first = json!({"title":"read a"});
        let second = json!({"title":"read b"});
        let r = Rejected {
            independent: false,
            tasks: vec![first.clone(), second.clone()],
            issue: "invalid",
            seen: BTreeSet::new(),
            correction: "now".into(),
        };
        let mut input = json!({"action":"publish","correction":"now","tasks":[second,first]});
        assert!(r.matches(&input, None));
        input["tasks"][1]["title"] = json!("renamed");
        assert!(!r.matches(&input, None));
        input["tasks"][1]=first;
        input["correction"] = json!("stale");
        assert!(!r.matches(&input, None));
        input["correction"] = json!("now");
        input["tasks"][1] = second;
        assert!(!r.matches(&input, None));
        input["tasks"].as_array_mut().unwrap().pop();
        assert!(!r.matches(&input, None));
    }

    #[test]
    fn dispatch_correction_tolerates_punctuation_and_whitespace_only() {
        let orig = json!({"title":"分两步核对文件（周负责）","inviteMember":"周"});
        let r = Rejected {
            independent: false,
            tasks: vec![orig],
            issue: "mixed",
            seen: BTreeSet::new(),
            correction: "c1".into(),
        };
        // Punctuation tweak (`（` -> `：`, fullwidth -> ASCII parens/spaces) matches cleanly
        let punct = json!({"action":"publish","correction":"c1","tasks":[{"title":"分两步核对文件：周负责","inviteMember":"周"}]});
        assert!(r.matches(&punct, None));
        let spaced = json!({"action":"publish","tasks":[{"title":"分两步核对文件 (周负责)","inviteMember":"周"}]});
        assert!(r.matches(&spaced, None));
        // Semantic text change MUST still be rejected even with matching correction key
        let changed = json!({"action":"publish","correction":"c1","tasks":[{"title":"分两步核对文件：许负责","inviteMember":"周"}]});
        assert!(!r.matches(&changed, None));
    }

    #[tokio::test]
    async fn dispatch_correction_echoes_valid_items_and_preserves_mixed_issue() {
        assert!(MIXED.contains("title") && MIXED.contains("inviteMember"));
        let scratch = Scratch::new();
        let core = crate::native::fixture::core(&scratch.0);
        let sid = tracked_group(&core);
        let mut t = work_turn(&core, &sid, "A");
        t.lease["mode"] = json!("owner");
        t.lease["stepId"] = json!("step");
        {
            let mut st = t.dispatch.lock().unwrap();
            st.roster = Some(vec![
                group::Member {
                    id: "A".into(),
                    name: "林".into(),
                    revision: "1".into(),
                    template_name: "general".into(),
                    overrides_json: None,
                    peer_notes: None,
                },
                group::Member {
                    id: "B".into(),
                    name: "周".into(),
                    revision: "1".into(),
                    template_name: "general".into(),
                    overrides_json: None,
                    peer_notes: None,
                },
            ]);
        }
        let orig = json!({
            "action": "publish",
            "tasks": [
                {"title": "核对 tools-file.md 字节数", "inviteMember": "周"},
                {"title": "无关无效接手人项", "inviteMember": "不存在成员"}
            ]
        });
        reject(&t, &orig, MIXED);
        assert_eq!(issue(&t), Some("mixed"));

        // Reworded title fails correction, echoes original titles & valid recipient only,
        // omits invalid recipient, never contains raw "inviteMember", and preserves issue = "mixed".
        let reworded = json!({
            "action": "publish",
            "tasks": [
                {"title": "改写后的标题", "inviteMember": "周"},
                {"title": "无关无效接手人项"}
            ]
        });
        let err = correction(&t, &reworded).unwrap_err();
        assert!(err.message.contains("核对 tools-file.md 字节数"));
        assert!(err.message.contains("接手人=\"周\""));
        assert!(!err.message.contains("不存在成员"));
        assert!(!err.message.contains("inviteMember"));

        // Feeding correction's error back through reject must NOT overwrite issue from "mixed" to "member".
        reject(&t, &reworded, &err.message);
        assert_eq!(issue(&t), Some("mixed"));
    }

    #[tokio::test]
    async fn dispatch_two_publications_cannot_clear_each_other() {
        let scratch = Scratch::new();
        let core = crate::native::fixture::core(&scratch.0);
        let sid = tracked_group(&core);
        let mut t = work_turn(&core, &sid, "A");
        t.lease["mode"] = json!("owner");
        t.lease["stepId"] = json!("step");
        let a = publish_input("first");
        let b = publish_input("second");
        reject(&t, &b, MIXED);
        let mut seen = Default::default();
        reject_at(
            &t,
            &json!({"action":"publish","task":a["tasks"][0]}),
            MIXED,
            &mut seen,
        );
        reject_at(&t, &a, MIXED, &mut seen);
        assert_eq!(t.dispatch.lock().unwrap().pending.len(), 3);
        // Exercise the second identical item in a fresh response, without
        // confusing an earlier rejection with a duplicate in this batch.
        let mut separate = publish_input("third");
        separate["independent"] = json!(true);
        work_call(&t, "separate", separate).unwrap();
        assert!(pending(&t));
        let mut bad = publish_input("fourth");
        bad["independent"] = json!(true);
        bad["tasks"][0]["requiredResults"] = json!([{"tool":"not-found"}]);
        assert!(work_call(&t, "failed-extra", bad.clone()).is_err());
        work_call(&t, "one", a.clone()).unwrap();
        work_call(&t, "again", a).unwrap();
        assert!(pending(&t));
        work_call(&t, "two", b).unwrap();
        assert!(pending(&t));
        bad["independent"] = json!(false);
        bad["tasks"][0].as_object_mut().unwrap().remove("requiredResults");
        work_call(&t, "repair-extra", bad).unwrap();
        assert!(!pending(&t));
        let mut bad = publish_input("bad");
        bad["tasks"][0]["requiredResults"] = json!([{"tool":"unknown-operation"}]);
        assert!(work_call(&t, "unknown", bad).is_err());
        assert!(pending(&t));
    }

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
