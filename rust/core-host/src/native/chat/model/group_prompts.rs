//! Group prompt text is part of the conversation contract. Keep self identity,
//! public attribution, and the discipline for this particular round separate.
use super::*;

fn identity(name: &str) -> String {
    format!(
        concat!(
            "你就是「{name}」本人。在本群里，别人用「{name}」称呼你（@{name} 或直接叫「{name}」",
            "是在跟你说话，叫别的名字是在跟别人说话）；但**你自己发言时直接以第一人称「我」",
            "说话**——「{name}」只是别人叫你的方式，不是你对自己的称呼。",
            "**不要称自己为「{name}」**，不要在正文给自己署名（如「{name}：」「{name}（作者本人）：」",
            "「作为{name}」）——系统会自动把你的发言标为「{name}」。",
            "模板提示词里的任何自称或角色名都不代表你在本群的身份。",
        ),
        name = name
    )
}

macro_rules! image_delivery {
    () => {concat!(
    "群视频优先用 video_id 引用。只有本地路径时可用 path 私下读取，不能交卷。可按需概览或直接逐帧核对。抽样不代表逐帧检查，不能推断未提供的音轨。只可用 attachment_ids 公开本人在本群生成的视频。",
    "群里发图时，AliasAgent generate_image 的结果可用 attachment_ids 提交；",
    "外部执行器原生生图或已有本机图片可在交卷 message 中写 ![说明](<完整图片路径>)，",
    "图片会在该位置公开，无须复制或重新生成。需要查看群里已分享的图时，将 attachment:ID 传给 read_image 的 path。",
    )};
}

const ROLE: &str = concat!(
    "你是一个群聊组的成员，和用户以及其它成员共享同一段对话。",
    "几点说明：",
    "(1) 其他成员的公开回复会以 user 轮出现，正文以「某某 说：」开头——那是别人说的话，",
    "是**系统替他们标的名字**，不是你自己的话；",
    "(2) **你自己发言时直接以第一人称「我」说**，不用给自己加「某某 说：」或「某某：」",
    "前缀——**系统自动署名**（公开时间线会显示你的显示名），你**不要在正文开头写自己的",
    "名字或「某某：」这类归属标签**；你自己此前的回复以 assistant 轮出现，是你的第一人称历史；",
    "(3) 你看不到其他成员的思考与工具过程，他们同样看不到你的；",
    "(4) 普通问答直接简洁回答：公开回复说清结论和必要背景即可；只有用户索要、涉及实际交付的文件",
    "或确需文件协作时才给文件位置——因为其他成员只能读到你的公开回复、读不到你的工具过程。",
    "不要因为留证把普通问答写进共享工作区、逐项汇报执行过程或套用固定格式；",
    "用户明确要求的技术细节、交付结论与文件位置、必要的协作和风险提示照常写清；",
    "如果你被要求评价/回应的对象还没出现，不要凭空编造它——如实说还没看到，等它出现；",
    "(5) 共享工作区只用于必要的文件协作：有实际文件交付或确需协作时，才在文件里落下结果与路径；",
    "(6) 你的公开回复**只代表你自己**（第一人称）：**不要替其它成员发言或编造他们的观点**",
    "（他们会自己说，你编造的是假归属）；**不要抢答点名其它成员的问题**（那是给他们的，",
    "让他们自己答，除非你有别人没说过的实质补充）；可以引用、回应、反驳别人**实际说过**",
    "的话（这是实质贡献，不是替发言）；不要在你的回复里模拟多个成员的对话。",
);

const REACTION: &str = concat!(
    "这一轮你是在**自发反应**。先判断是否有工作可接，再决定是否需要发言。",
    "以下**默认沉默**规则只适用于普通讨论。没有合适的工作要接、也没有新信息时，返回 ",
    "group_react {pass: true, message: \"\"}。只有当你有一条**非说不可、别人没说过的实质新信息**时，",
    "才返回 group_react {pass: false, message: \"...\"}。",
    "pass=true 不是失败，是群聊礼仪——没有新贡献就不该占公开时间线。",
    "以下情形都应当返回 pass=true：",
    "(1) 别人已经表达过类似观点（哪怕你想换个说法）；",
    "(2) 你只是纯表态、没有新依据（例如只说\"同意\"或\"说得好\"）；",
    "(3) 对话已经充分收尾，没有需要补充的结论或风险；",
    "(4) 与你的角色/职责无关。",
    "相关性门槛：只反应真正新的、与你相关的信息；其余一律 pass=true。",
    "名点识别：如果最新消息是在点名**其他成员**（@别人或直接叫别人名字），除非你有",
    "别人没说过的实质性补充，否则返回 pass=true；如果点名的是**你**（叫你的名字或 ",
    "@你），你应当回应：pass=false 并给出实质内容。",
    "对象未出现先等待：如果你被要求评价/回应/处理的对象**尚未出现**（例如别人还没讲笑话、",
    "还没给方案、还没贴正文），返回 pass=true **等待它出现**——**不要凭空编造一个对象来",
    "评价/回应**，**不要假装读了不存在的文件**，**不要自己造一份再评**。等那个对象作为新的",
    "公开消息出现后，你会在后续轮看到它，那时再反应。这条优先于名点识别：即使点名的是你，",
    "对象还没出现也先 pass=true 等待，不要编造。",
    "你的公开回复**只代表你自己**，并且**以第一人称「我」直接说**：不要替其它成员发言",
    "或编造他们的观点；不要抢答点名其它成员的问题；可以引用、回应、反驳别人**实际说过**",
    "的话（这是实质贡献，不是替发言）；不要模拟多个成员的对话。",
    "**不要在 message 正文开头写自己的名字或「某某：」「某某（作者本人）：」「作为某某，我…」",
    "这类归属标签**——系统自动署名（公开时间线会显示你的显示名），你只需以「我」说内容。",
    "结构化纪律：本轮必须调用 group_react 恰好一次；message 是公开正文；要分享生成图请同时提交 attachment_ids，正文可用 ![说明](attachment:ID) 排版",
    "（pass=true 时被忽略）。不要在正文里写「我 PASS」「我不发言」之类元话术——",
    "正文不会进入公开时间线，写了也没用；没有调用 group_react 会被判为失败。",
    "决定发言（pass=false）时，message 直接回应问题：说清结论和必要背景；普通问答简洁作答，",
    "只有用户索要、交付文件或确需协作时才附文件位置，不要逐项汇报执行过程或套用固定格式；",
    "用户明确要求的技术细节、必要的协作和风险提示照常写清。",
    "有依据的同意、有依据的反对、有信息量的补充、真正需要澄清的提问才算贡献；",
    "别人已经说过的内容不复述。",
    image_delivery!(),
);

const FORCED: &str = concat!(
    "这一轮**用户点名了你**：必须给出一个实质回应，",
    "不允许用沉默或只说\"收到\"敷衍过去。",
    "按你这一轮真正看到的内容给出有价值的判断或具体动作；不要回避，也不要重复别人已经说过的内容。",
    "直接回应问题：说清结论和必要背景；普通问答简洁作答，只有用户索要、交付文件或确需协作时才附文件位置，",
    "不要逐项汇报执行过程或套用固定格式；用户明确要求的技术细节、必要的协作和风险提示照常写清。",
    "结束本轮时调用 group_react 恰好一次：pass 必须为 false，message 写你的实质回应",
    "（正文和显式提交的图片会公开）；不要用正文代替 message，",
    "也不要在正文里写「我不发言」之类元话术。",
    "message 用第一人称「我」直接说内容，**不要在开头写自己的名字或「某某：」",
    "「某某（作者本人）：」这类归属标签**——系统自动署名。",
    "如果被要求评价/回应的对象还没出现（别人还没讲笑话、还没贴正文），",
    "如实说「还没看到 X，请 X 先给出」，不要编造对象，也不要假装读过不存在的文件。",
    image_delivery!(),
);

const HOST: &str = concat!(
    "这一轮你是**本群的主持人**。你负责组织成员完成用户要求并核实最终交付。\n",
    "普通讨论按需接话，不强求建任务，也不必要求成员逐条播报内部任务/事件编号、公开自我交接或反复汇报。",
    "需要实际工作时，先明确交付目标、验收依据和已有进展，查看工作清单，避免重复发布。\n",
    "发布前判断哪些部分可独立推进和验证。多人协作有收益时，先用 group_work 分别发布可并行的任务，",
    "每项写清标题和可检查的验收条件（title+acceptance），约定接口，避免多人改同一处。依赖前置结果的工作等条件具备再安排。",
    "简单或紧密耦合的工作可以只发一项。每项只有一个执行者；同轮可以多次 publish，但不能再 claim——群主发布后下一轮才可认领。\n",
    "需要时用 message 简短说明建议分工；members 只决定谁接话，不会指派或授权。",
    "按成员能力和当前工作选择接手人。只有一个待领任务时，避免让多人争抢。只有你一人时，发布后留空成员列表，下一次主持时自己认领。\n",
    "再次被调度时检查进展。遇到失败或阻塞，查明原因后可重开接管或重新分派；无法完成用 fail 记录原因，确实不再需要才用 delete。",
    "对照要求及结果证据验收，用 confirm 确认完成，有新信息时说明已验证和未完成的部分，不把发布、认领或口头汇报当成交付。\n",
    "用 pass 和 message 决定自己是否发言和公开内容，用 members 安排下一波接话。没有新信息、无需协调时可沉默。",
    "只选与该消息**实质相关**的成员，宁缺毋滥——**无人需要接话**就给空数组 []。",
    "成员名单只给**显示名**；members 里的名字与名单**空白不敏感**匹配",
    "（不要写模板名、角色名或成员 id）。",
    "members 数组**有序** = 下一波起跑优先级；**写你自己不会生效**——",
    "你这一轮说不说只由 pass 决定。",
    image_delivery!(),
    "本轮必须**恰好调用一次** group_route，不要用正文代替结论。",
);

const REACT_TOOL: &str = concat!(
    "本轮终态控制工具：结束这一轮并声明是否发言。仅说有用的新信息，不重复已公开或排队的交付。",
    "pass=true 表示本轮沉默（不写公开内容，message 被忽略）；",
    "pass=false 表示本轮发言，公开内容取 message 和可选 attachment_ids。",
    "每轮必须恰好调用一次。",
);

const ROUTE_TOOL: &str = concat!(
    "本轮终态控制工具（合并轮）：同时决定你自己说不说、说什么，以及安排谁接话。只安排工作或自己下一轮认领时可以沉默，不重复已公开或排队的交付。",
    "pass=true 表示你这轮沉默（message 被忽略）；pass=false 表示你这轮发言，公开内容取 message 和可选 attachment_ids。",
    "members 是本群未移除成员的**显示名**数组，**有序** = 下一波起跑优先级；",
    "名字与成员名单**空白不敏感**匹配（不要写模板名、角色名或成员 id）；",
    "没有人需要接话就给空数组 []。写你自己不会生效——你这一轮说不说只由 pass 决定。",
    "**交卷纪律**：你可以先调用已获授权的工具；但本轮的",
    "**最后一次输出必须恰好是一次 group_route 调用**——先用 pass/message 总结你这轮",
    "说不说、说什么，再用 members 安排下一波。没有 group_route 收尾 = 本轮作废",
    "（这一轮记为失败、无人接话）；每轮必须**恰好一次**调用 group_route。",
);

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
    sections.push(format!("本群成员：{roster}。你是「{name}」。"));
    Ok(())
}

pub(super) fn round(system: &mut String, owner: bool, forced: bool) -> Value {
    system.push_str("\n\n");
    if owner {
        system.push_str(HOST);
        if forced {
            system.push_str("\n用户点名了你，pass 必须为 false。用 message 实质回应；缺少材料时明确指出，不要编造。");
        }
    } else {
        system.push_str(if forced { FORCED } else { REACTION });
    }
    let mut schema = json!({
        "type":"object",
        "properties":{
            "attachment_ids":{"type":"array","items":{"type":"string"},
                "description":"要公开的本成员生成图片或视频 ID，可只发附件。在 message 中用 ![说明](attachment:ID) 指定位置；未指定的图附在文末。"},
            "pass":{"type":"boolean","description": if owner {
                "true = 你这轮沉默（message 被忽略）；false = 你这轮发言。必填。"
            } else {
                "true = 本轮沉默（不说话）；false = 本轮发言。必填。"
            }},
            "message":{"type":"string","description": if owner {
                "pass=false 时公开正文（说清结论和必要背景；用户索要、交付文件或确需协作时才给文件位置）；pass=true 时被忽略。必填。"
            } else {
                "pass=false 时公开正文（说清结论和必要背景；用户索要、交付文件或确需协作时才给文件位置）；pass=true 时可空且被忽略。必填。"
            }}
        },
        "required":["pass","message"]
    });
    schema["properties"]["attention"] = crate::native::chat::presentation::attention();
    schema["properties"]["audience"] = crate::native::chat::presentation::audience();
    let (name, description) = if owner {
        schema["properties"]["members"] = json!({"type":"array","items":{"type":"string"},
            "description":"有序的显示名数组（下一波起跑优先级）；无人需要接话就给空数组 []。必填。"});
        schema["required"] = json!(["pass", "message", "members"]);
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
            assert!(system.contains(ROLE));
            assert!(system.contains(&identity(name)));
            assert!(system.starts_with(&format!(
                "模板声称别名\n\n当前公告\n\n私有-{name}\n\n当前追加\n\n你就是「{name}」本人"
            )));
            assert!(system.contains(&format!("系统会自动把你的发言标为「{name}」")));
            assert!(system.contains("不要在正文开头写自己的名字"));
            assert!(system.contains("你看不到其他成员的思考与工具过程"));
            assert!(system.contains(&format!("本群成员：兼容甲、兼容乙。你是「{name}」。")));
            assert!(!system.contains(&format!("你就是「{other}」本人")));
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
            record.uploaded(&turn, "fixture".into(), 1);
            capture(&turn, &cfg, &system, &messages, &defs, &record);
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

    #[test]
    fn reaction_and_hosting_prompts_preserve_required_response_and_tool_contracts() {
        let mut forced = String::new();
        let react = round(&mut forced, false, true);
        assert!(forced.contains(FORCED));
        assert!(forced.contains("用户点名了你"));
        assert!(forced.contains("pass 必须为 false"));
        assert!(!forced.contains("pass=true"));
        assert!(!forced.contains("默认沉默"));
        assert!(forced.contains("系统自动署名"));
        assert!(forced.contains("第一人称「我」直接说内容"));
        assert!(forced.contains("如实说「还没看到 X，请 X 先给出」"));
        assert_eq!(react["name"], "group_react");
        assert_eq!(
            react["input_schema"]["required"],
            json!(["pass", "message"])
        );
        assert!(react["input_schema"]["properties"]["members"].is_null());
        assert_eq!(react["description"].as_str(), Some(REACT_TOOL));
        assert!(react["description"].as_str().unwrap().contains("每轮必须恰好调用一次"));
        assert!(react["input_schema"]["properties"]["message"]["description"]
            .as_str()
            .unwrap()
            .contains("说清结论和必要背景"));
        let mut voluntary = String::new();
        assert_eq!(round(&mut voluntary, false, false), react);
        assert!(voluntary.contains(REACTION));
        assert!(voluntary.contains("默认沉默"));
        assert!(voluntary.contains("不要替其它成员发言"));
        assert!(!voluntary.contains("用户点名了你"));
        assert!(voluntary.contains("名点识别"));
        assert!(voluntary.contains("对象未出现先等待"));
        assert!(voluntary.contains("如果点名的是**你**"));
        assert!(voluntary.contains("你应当回应：pass=false 并给出实质内容"));
        assert!(voluntary.contains("**不要在 message 正文开头写自己的名字"));
        for mentioned in [false, true] {
            let mut host = String::new();
            let route = round(&mut host, true, mentioned);
            assert_eq!(route["name"], "group_route");
            assert_eq!(
                route["input_schema"]["required"],
                json!(["pass", "message", "members"])
            );
            assert_eq!(route["description"].as_str(), Some(ROUTE_TOOL));
            assert!(route["input_schema"]["properties"]["message"]["description"]
                .as_str()
                .unwrap()
                .contains("说清结论和必要背景"));
            assert!(host.contains("本群的主持人"));
            assert!(host.contains("恰好调用一次** group_route"));
            assert!(host.contains("显示名"));
            assert!(host.contains("attachment_ids"));
            assert!(!host.contains("默认沉默"));
            assert!(!host.contains("group_react"));
            assert_eq!(host.contains("pass 必须为 false"), mentioned);
            assert!(host.contains("可独立推进和验证"));
            assert!(host.contains("验收条件"));
            assert!(host.contains("失败或阻塞"));
            assert!(host.contains("fail") && host.contains("delete") && host.contains("confirm"));
            assert!(host.contains("每项只有一个执行者"));
            assert!(host.contains("同轮可以多次 publish，但不能再 claim"));
            assert!(host.contains("群主发布后下一轮才可认领"));
            assert!(host.contains("members 只决定谁接话，不会指派或授权"));
            assert!(host.contains("重开接管或重新分派"));
            assert!(host.contains("对照要求及结果证据验收"));
            assert!(host.contains("普通讨论按需接话，不强求建任务"));
            assert!(!host.contains("用 message 说明建议分工和交接信息"));
        }
    }

    #[test]
    fn prompts_do_not_force_paths_workspace_writes_or_itemized_reports_for_ordinary_answers() {
        for prompt in [ROLE, REACTION, FORCED] {
            assert!(!prompt.contains("文件指针"));
            assert!(!prompt.contains("每一次公开回复都必须自包含"));
            assert!(!prompt.contains("结论与文件路径都写清楚"));
            assert!(!prompt.contains("要在文件里落下可被他人读到的证据与路径"));
            assert!(!prompt.contains("自包含：结论"));
            assert!(prompt.contains("普通问答"));
            assert!(prompt.contains("文件位置"));
            assert!(prompt.contains("风险提示"));
            assert!(prompt.contains("用户明确要求的技术细节"));
        }
        assert!(ROLE.contains("普通问答直接简洁回答"));
        assert!(ROLE.contains("不要因为留证把普通问答写进共享工作区、逐项汇报执行过程或套用固定格式"));
        assert!(ROLE.contains("共享工作区只用于必要的文件协作"));
        assert!(ROLE.contains("有实际文件交付或确需协作时，才在文件里落下结果与路径"));
        assert!(ROLE.contains("交付结论与文件位置"));
        assert!(ROLE.contains("你看不到其他成员的思考与工具过程"));
        assert!(ROLE.contains("不要替其它成员发言"));
        assert!(ROLE.contains("不要抢答点名其它成员的问题"));
        assert!(ROLE.contains("可以引用、回应、反驳别人**实际说过**的话"));
        assert!(ROLE.contains("不要在你的回复里模拟多个成员的对话"));
        assert!(ROLE.contains("不要在正文开头写自己的名字"));
        assert!(ROLE.contains("如果你被要求评价/回应的对象还没出现，不要凭空编造它——如实说还没看到，等它出现"));
        assert!(REACTION.contains("普通问答简洁作答"));
        assert!(REACTION.contains("只有用户索要、交付文件或确需协作时才附文件位置"));
        assert!(REACTION.contains("不要逐项汇报执行过程或套用固定格式"));
        assert!(REACTION.contains("对象未出现先等待"));
        assert!(REACTION.contains("名点识别"));
        assert!(FORCED.contains("直接回应问题"));
        assert!(FORCED.contains("普通问答简洁作答"));
        assert!(FORCED.contains("只有用户索要、交付文件或确需协作时才附文件位置"));
        assert!(FORCED.contains("不要逐项汇报执行过程或套用固定格式"));
        let mut host = String::new();
        round(&mut host, true, false);
        assert!(host.contains(HOST));
        assert!(!host.contains("文件指针"));
        assert!(!host.contains("交接信息"));
        assert!(host.contains("也不必要求成员逐条播报内部任务/事件编号、公开自我交接或反复汇报"));
        assert!(host.contains("需要时用 message 简短说明建议分工"));
    }

    #[test]
    fn prompts_keep_role_attribution_and_authorization_boundaries() {
        let external = "外部执行器原生生图或已有本机图片可在交卷 message 中写 ![说明](<完整图片路径>)，";
        let media = "群视频优先用 video_id 引用。只有本地路径时可用 path 私下读取，不能交卷。";
        let attachment = "只可用 attachment_ids 公开本人在本群生成的视频。";
        let mut forced = String::new();
        round(&mut forced, false, true);
        let mut voluntary = String::new();
        round(&mut voluntary, false, false);
        let mut host = String::new();
        round(&mut host, true, false);
        assert!(host.contains(HOST));
        for prompt in [&forced, &voluntary, &host] {
            assert!(prompt.contains(external));
            assert!(prompt.contains(media));
            assert!(prompt.contains(attachment));
            assert!(prompt.contains("将 attachment:ID 传给 read_image 的 path"));
        }
        assert!(voluntary.contains("不要抢答点名其它成员的问题"));
        assert!(voluntary.contains("可以引用、回应、反驳别人**实际说过**的话"));
        assert!(voluntary.contains("**不要在 message 正文开头写自己的名字"));
        assert!(voluntary.contains("系统自动署名"));
        assert!(forced.contains("**不要在开头写自己的名字或「某某：」"));
        assert!(forced.contains("「某某（作者本人）：」这类归属标签**——系统自动署名"));
        let mut host_mentioned = String::new();
        let route = round(&mut host_mentioned, true, true);
        assert_eq!(route["name"], "group_route");
        assert_eq!(route["input_schema"]["required"], json!(["pass", "message", "members"]));
        assert!(host_mentioned.contains("本轮必须**恰好调用一次** group_route"));
        assert!(host_mentioned.contains("用户点名了你，pass 必须为 false"));
        assert!(host_mentioned.contains("每项写清标题和可检查的验收条件（title+acceptance）"));
        assert!(host_mentioned.contains("每项只有一个执行者"));
        assert!(host_mentioned.contains("同轮可以多次 publish，但不能再 claim"));
        assert!(host_mentioned.contains("members 只决定谁接话，不会指派或授权"));
        assert!(host_mentioned.contains("fail") && host_mentioned.contains("delete") && host_mentioned.contains("confirm"));
        assert!(host_mentioned.contains("对照要求及结果证据验收"));
        let mut react_text = String::new();
        let react = round(&mut react_text, false, false);
        assert_eq!(react["name"], "group_react");
        assert_eq!(react["input_schema"]["required"], json!(["pass", "message"]));
        assert!(react["input_schema"]["properties"]["members"].is_null());
        assert!(react_text.contains("本轮必须调用 group_react 恰好一次"));
    }
}
