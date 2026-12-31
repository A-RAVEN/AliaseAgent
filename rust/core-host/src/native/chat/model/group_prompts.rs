//! Group prompt text is part of the conversation contract. Keep self identity,
//! public attribution, and the discipline for this particular round separate.
use super::*;

fn identity(name: &str) -> String {
    format!("你是「{name}」，用第一人称回答，系统自动署名。")
}

const ROLE: &str = "直接回答用户，提供结论和必要依据。只在有实质进展、风险或需要决定时通报过程。";
const TEAM: &str = "只代表自己。其他成员只能看到公开内容，协作时附上必要的依据或交付物。";
const REACTION: &str = "处理与你有关的工作，无新增内容可沉默。";
const FORCED: &str = "本次点名需要公开答复，材料不足时说明缺什么。";
const HOST: &str = "你是群主。按需拆分能独立完成的工作，安排成员接手，核对交付结果。";
const REACT_TOOL: &str = "结束本轮，公开答复或沉默。";
const ROUTE_TOOL: &str = "结束本轮，公开答复或沉默，并选择接话成员。";

pub(super) fn member(
    sections: &mut Vec<String>,
    members: &[group::Member],
    id: &str,
) -> Result<(), RpcError> {
    let name = &members
        .iter()
        .find(|m| m.id == id)
        .ok_or_else(|| invalid("成员不属于此群"))?
        .name;
    let roster = members
        .iter()
        .map(|m| m.name.as_str())
        .collect::<Vec<_>>()
        .join("、");
    sections.push(identity(name));
    sections.push(ROLE.into());
    if members.len() > 1 {
        sections.push(format!("{TEAM}本群成员：{roster}。"));
        // 仅同群其他成员的同伴协作备注：`m.id != id` 硬过滤，本人自己的备注永不出现在
        // 自己的系统提示词里（包括 group.view 与 prompt.layers.inspect 的同源装配）。
        let notes: Vec<String> = members
            .iter()
            .filter(|m| m.id != id)
            .filter_map(|m| {
                let notes = m.peer_notes.as_deref().map(str::trim).filter(|s| !s.is_empty())?;
                Some(format!("- {}：{notes}", m.name))
            })
            .collect();
        if !notes.is_empty() {
            sections.push(format!(
                "同伴协作备注（仅供参考，帮助你合理分工与沟通）：\n{}",
                notes.join("\n")
            ));
        }
    }
    Ok(())
}

pub(in crate::native::chat) fn forced_notice() -> &'static str {
    FORCED
}

pub(super) fn round(system: &mut String, owner: bool, _forced: bool, solo: bool) -> Value {
    if owner && !solo {
        system.push_str("\n");
        system.push_str(HOST);
    }
    if !owner && !solo {
        system.push_str("\n");
        system.push_str(REACTION);
    }
    let mut schema = json!({
        "type":"object",
        "properties":{
            "attachment_ids":{"type":"array","items":{"type":"string"},
                "description":"明确公开的本人生成附件 ID，可仅发附件。"},
            "pass":{"type":"boolean","description":"为 true 时不发言，忽略正文和附件。"},
            "message":{"type":"string","description":"公开正文，沉默时留空。"}
        },
        "required":["pass","message"]
    });
    schema["properties"]["attention"] = crate::native::chat::presentation::attention();
    schema["properties"]["audience"] = crate::native::chat::presentation::audience();
    let (name, description) = if owner {
        schema["properties"]["members"] = json!({"type":"array","items":{"type":"string"},
            "description":if solo { "可省略。" } else { "接话成员显示名，按顺序。无需接话时填空数组。" }});
        schema["properties"]["continueWork"]=json!({"type":"string","description":"继续单个已认领的原工作时填其 id，仍由原负责人执行；与 continueWorks 二选一。"});
        schema["properties"]["continueWorks"]=json!({"type":"array","items":{"type":"string"},"minItems":1,"description":"并行继续多项已认领的原工作时填各工作 id 数组，仍由各自原负责人执行；可与 members 中其他待接新工单成员同批路由；与 continueWork 二选一。"});
        schema["required"]=if solo {json!(["message"])} else {json!(["message","members"])};
        ("group_route", ROUTE_TOOL)
    } else {
        ("group_react", REACT_TOOL)
    };
    json!({"name":name,"description":description,"input_schema":schema})
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native::chat::tests::SingleDisplay;

    #[tokio::test]
    async fn member_identity_and_attribution_match_gateway_input_and_group_view() {
        let fixture = SingleDisplay::new().await;
        let core = &fixture.turn.core;
        let sid = new_id();
        {
            let conn = db(core).unwrap();
            conn.execute(
                "INSERT INTO sessions(id,kind,created_at,updated_at) VALUES(?1,'group',1,1)",
                [&sid],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO prompt_common_notes(session_id,body) VALUES(?1,'当前公告')",
                [&sid],
            )
            .unwrap();
            for (id, name, removed) in [
                ("a", "兼容甲", None),
                ("b", "兼容乙", None),
                ("gone", "退出者", Some(2)),
            ] {
                conn.execute("INSERT INTO group_members(id,group_session_id,name,template_name,created_at,removed_at,overrides_json)
                   VALUES(?1,?2,?3,'general',1,?4,?5)",params![id,sid,name,removed,json!({"systemPromptAppend":"当前追加"}).to_string()]).unwrap();
                let snapshot = json!({"segments":[
                    {"source":"template","text":"模板声称别名"},
                    {"source":"common_notes","text":"旧公告"},
                    {"source":"private_notes","text":format!("私有-{name}")},
                    {"source":"append","text":"旧追加"}
                ]});
                conn.execute(
                    "INSERT INTO prompt_snapshots(session_id,recipient_key,member_id,snapshot_json)
                    VALUES(?1,?2,?2,?3)",
                    params![sid, id, snapshot.to_string()],
                )
                .unwrap();
            }
            conn.execute(
                "INSERT INTO messages(id,seq,session_id,role,author,content,created_at) VALUES
                ('first',1,?1,'assistant','a','我负责核对',1),
                ('second',2,?1,'assistant','b','我负责交付',2)",
                [&sid],
            )
            .unwrap();
        }
        for (id, name, other) in [("a", "兼容甲", "兼容乙"), ("b", "兼容乙", "兼容甲")]
        {
            let turn = Turn::begin(core, &sid, json!({"memberId":id,"mode":"ordinary"})).unwrap();
            let cfg = Config::load(core, &sid, turn.member()).unwrap();
            let (system, defs) = cfg.surface(&turn);
            let mut owner=turn.clone();
            owner.lease["mode"]=json!("owner");
            let (_,routes)=cfg.surface(&owner);
            let route=routes.as_array().unwrap().last().unwrap();
            assert_eq!(route["input_schema"]["properties"]["members"]["items"]["enum"],json!([other]));
            assert!(system.contains(ROLE));
            assert!(system.contains(&identity(name)));
            assert!(system.starts_with(&format!(
                "模板声称别名\n\n当前公告\n\n私有-{name}\n\n当前追加\n\n你是「{name}」"
            )));
            assert!(system.contains(TEAM));
            assert!(system.contains("本群成员：兼容甲、兼容乙。"));
            assert!(!system.contains(&identity(other)));
            assert!(!system.contains(&format!("私有-{other}")));
            for absent in ["退出者", "旧追加", "旧公告", "group_react", "group_route"] {
                assert!(!system.contains(absent));
            }
            assert!(!defs.to_string().contains("group_react"));
            let history = history(&turn, &db(core).unwrap()).unwrap();
            let mut messages = Vec::new();
            for row in history {
                messages.extend(render_row(&turn, &cfg, &row).unwrap());
            }
            let own = usize::from(id == "b");
            let bodies = ["我负责核对", "我负责交付"];
            assert_eq!(messages[own]["role"], "assistant");
            assert_eq!(messages[own]["content"][0]["text"], bodies[own]);
            assert_eq!(messages[1 - own]["role"], "user");
            assert_eq!(
                messages[1 - own]["content"][0]["text"],
                format!("{other} 说：{}", bodies[1 - own])
            );
            let mut record = usage::Record::begin(&turn, &cfg, "main", &json!({}), None).unwrap();
            use sha2::Digest;
            let body=serde_json::to_vec(&json!({"system":system,"messages":messages,"tools":defs})).unwrap();
            history::Origin::turn(&turn,&record.id).put(&*db(core).unwrap(),"request",None,&body).unwrap();
            record.uploaded(&turn, format!("{:x}",sha2::Sha256::digest(&body)),body.len());
            capture(&turn, &cfg, &system, &messages, &defs, &record).unwrap();
            record.finish(&turn, "completed", &Value::Null);
            turn.finish();
            let view = store::handle(core, "group.view", &json!({"groupId":sid,"memberId":id}))
                .await
                .unwrap()
                .unwrap();
            assert_eq!(view["snapshot"]["system"], system);
            assert_eq!(view["snapshot"]["messages"], Value::Array(messages));
        }
        forget(&sid);
        fixture.turn.finish();
        forget(&fixture.turn.sid);
    }

    #[tokio::test]
    async fn peer_notes_are_visible_to_others_only_and_absent_in_solo_groups() {
        let fixture = SingleDisplay::new().await;
        let core = &fixture.turn.core;
        // 模板级备注写在 general；群内成员 a 另有覆盖（优先于模板），b 无覆盖（回退模板）。
        let mut global = store::load_config(core).unwrap();
        global["agent_types"]["general"]["peer_notes"] = json!("模板备注：长任务里容易自己先收尾");
        std::fs::write(&core.config, global.to_string()).unwrap();
        *core.config_guard.lock().unwrap() = None;
        let sid = new_id();
        {
            let conn = db(core).unwrap();
            conn.execute(
                "INSERT INTO sessions(id,kind,created_at,updated_at) VALUES(?1,'group',1,1)",
                [&sid],
            )
            .unwrap();
            for (id, name, overrides) in [
                ("a", "甲", Some(json!({"peerNotes":"甲的覆盖备注：派工请写清验收"}).to_string())),
                ("b", "乙", None),
            ] {
                conn.execute(
                    "INSERT INTO group_members(id,group_session_id,name,template_name,created_at,overrides_json)\n                     VALUES(?1,?2,?3,'general',1,?4)",
                    params![id, sid, name, overrides],
                )
                .unwrap();
            }
        }
        for (id, own, other) in [
            ("a", "甲的覆盖备注", "- 乙：模板备注：长任务里容易自己先收尾"),
            ("b", "模板备注：长任务里容易自己先收尾", "- 甲：甲的覆盖备注：派工请写清验收"),
        ] {
            let turn = Turn::begin(core, &sid, json!({"memberId":id,"mode":"ordinary"})).unwrap();
            let cfg = Config::load(core, &sid, turn.member()).unwrap();
            let (system, _) = cfg.surface(&turn);
            assert!(system.contains("同伴协作备注（仅供参考，帮助你合理分工与沟通）："), "{id}: {system}");
            assert!(system.contains(other), "{id}: {system}");
            assert!(!system.contains(own), "{id} 看到了自己的备注：{system}");
            // 备注只来自 L4 静态层，不进模板存储的 systemPrompt。
            assert!(!cfg.template["system_prompt"].as_str().unwrap_or("").contains("备注"));
        }
        // 单人群：唯一成员本身配了备注，也不注入任何标题或占位行。
        let solo = new_id();
        {
            let conn = db(core).unwrap();
            conn.execute(
                "INSERT INTO sessions(id,kind,created_at,updated_at) VALUES(?1,'group',1,1)",
                [&solo],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO group_members(id,group_session_id,name,template_name,created_at,overrides_json)\n                 VALUES('s1',?1,'独','general',1,?)",
                params![solo, json!({"peerNotes":"只有自己"}).to_string()],
            )
            .unwrap();
        }
        let turn = Turn::begin(core, &solo, json!({"memberId":"s1","mode":"ordinary"})).unwrap();
        let cfg = Config::load(core, &solo, turn.member()).unwrap();
        let (system, _) = cfg.surface(&turn);
        assert!(!system.contains("同伴协作备注"), "{system}");
        assert!(!system.contains("只有自己"), "{system}");
        forget(&sid);
        forget(&solo);
        fixture.turn.finish();
        forget(&fixture.turn.sid);
    }

    #[test]
    fn reaction_and_hosting_prompts_preserve_required_response_and_tool_contracts() {
        for owner in [true, false] {
            for forced in [true, false] {
                for solo in [true, false] {
                    let mut prompt = String::new();
                    let tool = round(&mut prompt, owner, forced, solo);
                    assert_eq!(tool["name"], if owner { "group_route" } else { "group_react" });
                    let required=if !owner{json!(["pass","message"])}else if solo{json!(["message"])}else{json!(["message","members"])};
                    assert_eq!(tool["input_schema"]["required"], required);
                    assert_eq!(tool["input_schema"]["properties"]["members"].is_object(), owner);
                    assert!(!prompt.contains(FORCED));
                    assert_eq!(forced_notice(), FORCED);
                    assert_eq!(prompt.contains(HOST), owner && !solo);
                    assert_eq!(prompt.contains(REACTION), !owner && !solo);
                    for absent in ["group_route", "group_react", "attachment_ids", "逐帧", "generate_image", "交卷纪律"] {
                        assert!(!prompt.contains(absent));
                    }
                }
            }
        }
    }
}
