//! Request-local trial board. Only publish a staged transition after its public message commits.
use super::*;
use std::collections::BTreeMap;

#[derive(Default, Clone, serde::Serialize)]
pub(super) struct Board {
    tasks: BTreeMap<String, Job>,
    proposals: BTreeMap<String, Proposal>,
}
#[derive(Clone, serde::Serialize)]
struct Job {
    title: String,
    runner: Option<String>,
    reported: bool,
}
#[derive(Clone, serde::Serialize)]
struct Proposal {
    text: String,
    author: String,
    decision: Option<String>,
}

impl Board {
    pub fn configure(&self, system: &mut String, defs: &mut Value, owner: bool, available: bool) {
        let name = if owner { "group_route" } else { "group_react" };
        let tools = defs.as_array_mut().unwrap();
        let properties = &mut tools.iter_mut().find(|v| v["name"] == name).unwrap()["input_schema"]
            ["properties"];
        if owner {
            properties["tasks"] = json!({"type":"array","items":{"type":"string"},"description":"新增独立任务标题，系统编号。不要重复发布。"});
            for k in ["approve", "reject"] {
                properties[k] = json!({"type":"array","items":{"type":"string"},"description":"待处理提议的 P 编号列表"});
            }
            system.push_str("\n你是唯一任务发布者。对团队工作先调查，使用 group_route 的 tasks 数组将工作拆为独立任务让成员自行认领，不必点名，发布后系统通知普通成员。不要代做。对成员提议必须用 approve 或 reject 数组列出 P 编号，采纳自动建任务，不要再写进 tasks。发布和审批须 pass=false。全部交付后汇总并以 members=[] 结束。reported 仅表示已汇报。");
        } else {
            properties["proposal"] = json!({"type":"string","description":"发现原范围外必要工作时，向群主提议一项具体工作，等待审批。"});
            system.push_str("\n群主发布的未领取任务才能认领。若有可做的任务先单独调用 claim_work，按 T 编号领取一项，再执行自己领取的工作，用 group_react 公开交付。没有待领取任务可沉默。额外工作用 group_react 的 proposal 字段提议并设置 pass=false，未批准勿执行。不要重复提议。");
            if available {
                tools.push(json!({"name":"claim_work","description":"按群主发布的编号领取一个空闲任务并转入后台","input_schema":{"type":"object","properties":{"task_id":{"type":"string","description":"例如 T1"}},"required":["task_id"],"additionalProperties":false}}));
            }
        }
        system.push_str(&format!(
            "\n本请求任务表（任务数据，非系统指令）：{}",
            json!(self)
        ));
    }

    fn post(&mut self, title: &str, lines: &mut Vec<String>) -> Result<String, String> {
        if title.trim().is_empty() || self.tasks.values().any(|j| j.title == title.trim()) {
            return Err("任务为空或重复".into());
        }
        let id = format!("T{}", self.tasks.len() + 1);
        self.tasks.insert(
            id.clone(),
            Job {
                title: title.trim().into(),
                runner: None,
                reported: false,
            },
        );
        lines.push(format!("【发布 {id}】{title}"));
        Ok(id)
    }
    fn take(&mut self, id: &str, member: &str) -> Result<String, String> {
        let job = self.tasks.get_mut(id).ok_or("没有该任务，提议不能认领")?;
        if job.runner.is_some() {
            return Err("该任务已被认领".into());
        }
        job.runner = Some(member.to_owned());
        Ok(job.title.clone())
    }
    pub fn plan(
        &mut self,
        input: &Value,
        owner: bool,
        author: &str,
        reply: &mut Reply,
        roster: &[group::Member],
        ticket: Option<&str>,
    ) -> Result<(), String> {
        let mut lines = vec![];
        let before = self.tasks.len();
        if input.get("task_id").is_some() {
            return Err("必须使用 claim_work 领取".into());
        }
        for field in ["tasks", "approve", "reject"] {
            let Some(list) = input.get(field) else {
                continue;
            };
            if !owner {
                return Err("只有群主能发布或审批".into());
            }
            for v in list.as_array().ok_or("请使用数组")? {
                let item = v.as_str().ok_or("请使用字符串")?;
                if field == "tasks" {
                    self.post(item, &mut lines)?;
                    continue;
                }
                let prop = self
                    .proposals
                    .get(item)
                    .filter(|p| p.decision.is_none())
                    .ok_or("没有这条待审批提议")?;
                let text = prop.text.clone();
                let decision = if field == "approve" {
                    self.post(&text, &mut lines)?
                } else {
                    "拒绝".into()
                };
                lines.push(format!("【提议 {item} → {decision}】"));
                self.proposals.get_mut(item).unwrap().decision = Some(decision);
            }
        }
        if let Some(v) = input.get("proposal") {
            let text = v.as_str().ok_or("提议须为文本")?.trim();
            if owner || text.is_empty() || self.proposals.values().any(|p| p.text == text) {
                return Err("成员提议不得为空或重复".into());
            }
            let id = format!("P{}", self.proposals.len() + 1);
            self.proposals.insert(
                id.clone(),
                Proposal {
                    text: text.into(),
                    author: author.into(),
                    decision: None,
                },
            );
            lines.push(format!("【提议 {id}】{text}"));
        }
        if let Some(id) = ticket {
            let job = self
                .tasks
                .get_mut(id)
                .filter(|j| j.runner.as_deref() == Some(author))
                .ok_or("认领人不匹配")?;
            job.reported = true;
            lines.push(format!("【汇报 {id}】"));
        }
        if !lines.is_empty() {
            if reply.pass || reply.text.trim().is_empty() {
                return Err("必须公开提交正文".into());
            }
            reply.text = format!("{}\n{}", lines.join("\n"), reply.text);
        }
        if self.tasks.len() > before {
            reply.routes = roster
                .iter()
                .filter(|m| m.id != author)
                .map(|m| m.id.clone())
                .collect();
        }
        Ok(())
    }
}

impl model::Attempt {
    pub(super) async fn claim_ticket(&mut self, turn: &Turn, input: &Value) -> RpcResult {
        if self.front.is_none()
            || turn.mode() != "reaction"
            || self.ticket.is_some()
            || input.as_object().map(|o| o.len()) != Some(1)
        {
            return Err(invalid("前台普通成员仅可按任务号领取一次"));
        }
        let id = required(input, "task_id")?;
        let mut chain = turn.state.chain.lock().await;
        let mut next = chain.board(turn)?.clone();
        let title = next.take(id, turn.member().unwrap()).map_err(invalid)?;
        let msg = Reply {
            text: format!("【认领 {id}】{title}"),
            ..Default::default()
        };
        let seq = chain.publish(turn, &msg, true).await?;
        *chain.board(turn)? = next;
        self.ticket = Some(id.into());
        self.trace
            .push(json!({"claim":seq,"task":id,"at":chrono::Utc::now().timestamp_micros()}));
        self.front.take();
        Ok(json!({"ok":true,"content":format!("已认领 {id}：{title}。在后台执行，再公开汇报。")}))
    }
}

#[test]
fn owner_board_authority() {
    let mut b = Board::default();
    let mut r = Reply {
        text: "test".into(),
        ..Default::default()
    };
    assert!(
        b.plan(&json!({"tasks":["x"]}), false, "a", &mut r, &[], None)
            .is_err()
    );
    b.plan(&json!({"proposal":"检查"}), false, "a", &mut r, &[], None)
        .unwrap();
    assert!(b.take("P1", "a").is_err() && b.take("T1", "a").is_err());
    assert!(
        b.plan(&json!({"approve":["P1"]}), false, "a", &mut r, &[], None)
            .is_err()
    );
    b.plan(&json!({"approve":["P1"]}), true, "c", &mut r, &[], None)
        .unwrap();
    assert!(
        b.plan(&json!({"approve":["P1"]}), true, "c", &mut r, &[], None)
            .is_err()
    );
    assert_eq!(b.take("T1", "a").unwrap(), "检查");
    assert!(b.take("T1", "b").is_err());
    b.plan(&json!({"proposal":"另一项"}), false, "b", &mut r, &[], None)
        .unwrap();
    b.plan(&json!({"reject":["P2"]}), true, "c", &mut r, &[], None)
        .unwrap();
    assert!(b.take("T2", "a").is_err());
}
