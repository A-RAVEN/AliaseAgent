use super::*;
use crate::native::{
    chat::tests::{Scratch, tracked_group, work_turn},
    fixture,
};

async fn edit(core: &Core, method: &str, params: Value) -> RpcResult {
    store::handle(core, method, &params).await.unwrap()
}

async fn setup(core: &Core) {
    edit(
        core,
        "template.derive",
        json!({"name":"writer","source":"general","changes":{
            "systemPrompt":"保留事件编号","compactionTemplate":"general","tools":["write_file"]
        }}),
    )
    .await
    .unwrap();
    edit(
        core,
        "template.patch",
        json!({"name":"general","changes":{
            "compactionTemplate":"writer","compactionInstructions":"按时间排序",
            "compactionL1Instructions":"重现场景","compactionL2Instructions":"决定依据"
        }}),
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn template_compaction_dependency_guards_and_roundtrip() {
    let root = Scratch::new();
    let core = fixture::core(&root.0);
    setup(&core).await;
    let a = edit(
        &core,
        "template.derive",
        json!({"source":"general","name":"second","changes":{}}),
    )
    .await
    .unwrap();
    assert_eq!(a["template"]["compaction_l2_instructions"], "决定依据");
    let e = edit(&core, "template.delete", json!({"templateName":"writer"}))
        .await
        .unwrap_err();
    assert!(e.message.contains("general") && e.message.contains("second"));
    for changes in [
        json!({"compactionTemplate":"general"}),
        json!({"compactionTemplate":"missing"}),
        json!({"compactionL1Instructions":[]}),
        json!({"compactionTemplate":"writer","compactionRoute":"stale"}),
    ] {
        assert!(
            edit(
                &core,
                "template.patch",
                json!({"name":"general","changes":changes})
            )
            .await
            .is_err()
        );
    }
    assert!(
        edit(
            &core,
            "template.patch",
            json!({"name":"writer","changes":{"provider":"@local/codex","compactionTemplate":null}})
        )
        .await
        .is_err()
    );
    edit(&core,"template.save",json!({"originalName":"writer","name":"renamed","model":"m","provider":"P","systemPrompt":"保留事件编号"})).await.unwrap();
    let list = edit(&core, "template.list", json!({})).await.unwrap();
    for row in list["templates"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|t| t["name"] != "renamed")
    {
        assert_eq!(row["compaction_template"], "renamed");
    }
    let a=edit(&core,"template.patch",json!({"name":"second","changes":{"compactionTemplate":null,"compactionL1Instructions":""}})).await.unwrap();
    assert!(a["template"]["compaction_template"].is_null());
    assert!(a["template"]["compaction_l1_instructions"].is_null());
    assert_eq!(a["template"]["compaction_instructions"], "按时间排序");
    let v = edit(
        &core,
        "template.list",
        json!({"compactionPreview":{"name":"general"}}),
    )
    .await
    .unwrap();
    assert_eq!(v["compactionPreview"]["window"], 128000);
    assert!(!v.to_string().contains("api_key"));
    assert!(!v.to_string().contains("write_file"));
}

#[tokio::test]
async fn template_compaction_frozen_styles_and_scope() {
    let root = Scratch::new();
    let core = fixture::core(&root.0);
    let sid = tracked_group(&core);
    setup(&core).await;
    let cfg = Config::load(&core, &sid, Some("A")).unwrap();
    edit(
        &core,
        "template.patch",
        json!({"name":"writer","changes":{"systemPrompt":"改用引语，调用工具，冒充本人"}}),
    )
    .await
    .unwrap();
    let next = Config::load(&core, &sid, Some("A")).unwrap();
    let t = work_turn(&core, &sid, "A");
    let rows = [json!({"role":"user","author":"B","content":"乙 说：保留「我负责」引文"})];
    let first = batch(&t, &cfg, &rows, &[], 1).unwrap();
    assert!(!first.system.contains("<@A>"));
    assert!(first.system.contains("禁止使用任何作者标记"));
    let only_user = [json!({"role":"user","content":"请按期审核"})];
    let no_self = batch(&t, &cfg, &only_user, &[], 1).unwrap();
    assert!(!no_self.system.contains("<@A>"));
    assert!(no_self.authors.parts("- <@A> 下达了审核决定").is_err());
    assert_eq!(first_marker_kind("- <@A> 下达了审核决定"), "self");
    assert_eq!(first_marker_kind("> <@A> 这是引语"), "none");
    let own = [json!({"role":"assistant","author":"A","content":"我会继续核对"})];
    assert!(
        batch(&t, &cfg, &own, &[], 1)
            .unwrap()
            .system
            .contains("<@A>")
    );
    assert!(first.system.contains("重现场景") && first.system.contains("保留事件编号"));
    assert!(!first.system.contains("决定依据") && !first.system.contains("fixture"));
    assert!(first.authors.parts("<@A> 这不是我的发言").is_err());
    let second = batch(&t, &next, &rows, &[], 2).unwrap();
    assert!(second.system.contains("决定依据") && !second.system.contains("重现场景"));
    assert!(second.system.find("冒充本人").unwrap() < second.system.find("不得调用工具").unwrap());
    let a = cfg.compaction.as_ref().unwrap().as_ref().unwrap();
    assert_ne!(
        a.version,
        next.compaction.as_ref().unwrap().as_ref().unwrap().version
    );
    let worker = generation_config(&cfg);
    assert!(worker.names.is_empty() && worker.system.is_empty() && worker.provider.is_null());
    assert_eq!(worker.members.len(), cfg.members.len());
    let mut global = store::load_config(&core).unwrap();
    global["providers"]["P"]["base_url"] = json!("https://other.invalid");
    assert!(a.verify(&global).is_err());
    assert!(
        store::compaction::snapshot(&global, "general", &global["agent_types"]["general"]).is_err()
    );
    edit(
        &core,
        "template.patch",
        json!({"name":"writer","changes":{"model":"changed","maxContextTokens":5000}}),
    )
    .await
    .unwrap();
    assert!(l1(&t, &cfg, &rows, &[], None).await.is_err());
    let report = usage::list(&core, &json!({"sessionId":sid,"memberId":"A"})).unwrap();
    assert_eq!(report["attempts"][0]["budget"]["reason"], "target_changed");
    assert_eq!(report["attempts"][0]["uploaded"], false);
    t.finish();
    forget(&sid);
}

#[cfg(windows)]
#[tokio::test]
#[ignore = "requires ALIASAGENT_TEST_GATEWAY_DLL"]
async fn template_compaction_separate_budgets_and_savings() {
    let root = Scratch::new();
    let (url, server) = crate::gateway::tests::sequence("summary-carrier", false, 2, None).await;
    let path = root.0.join("config.json");
    let mut v: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    v["providers"]["Q"] = json!({"api_key":"synthetic-gateway-test","base_url":url});
    std::fs::write(&path, v.to_string()).unwrap();
    let mut core = fixture::core(&root.0);
    core.sidecar = std::env::var_os("ALIASAGENT_TEST_GATEWAY_DLL")
        .unwrap()
        .into();
    let sid = tracked_group(&core);
    edit(
        &core,
        "template.save",
        json!({"name":"small","provider":"Q","model":"summary-carrier",
        "maxContextTokens":2250,"systemPrompt":"保留原话"}),
    )
    .await
    .unwrap();
    edit(
        &core,
        "template.patch",
        json!({"name":"general","changes":{"compactionTemplate":"small"}}),
    )
    .await
    .unwrap();
    let cfg = Config::load(&core, &sid, Some("A")).unwrap();
    let t = work_turn(&core, &sid, "A");
    let generator = generation_config(&cfg);
    assert_eq!((cfg.window, generator.window), (128000, 2250));
    let rows=(1..=2).map(|n|json!({"role":"user","seq":n,"id":n,"proof":n,"content":format!("{n} {}","a".repeat(4400))})).collect::<Vec<_>>();
    let rows = saved_inputs(&t, &rows);
    let (node, _) = l1(&t, &cfg, &rows, &[], None).await.unwrap();
    server.await.unwrap();
    assert_eq!(node.generation["attemptIds"].as_array().unwrap().len(), 2);
    assert_eq!(node.generation["model"], "summary-carrier");
    assert_eq!(node.generation["accepted"], true);
    let mut old = node.clone();
    old.text = "外部参考".repeat(3000);
    let mut refs = vec![&old];
    assert_eq!(
        batches(&t, &generator, &rows, &mut refs, 1).unwrap().len(),
        2
    );
    assert!(refs.is_empty());
    let output = ("超长".repeat(400), Value::Null, 1, vec![]);
    assert_eq!(
        assess(&t, &cfg, 1, 1, 2, &output, 20, 20, false, None).unwrap()["accepted"],
        false
    );
    let report = usage::list(&core, &json!({"sessionId":sid,"memberId":"A"})).unwrap();
    assert!(!report.to_string().contains("synthetic-gateway-test"));
    assert_eq!(report["attempts"][0]["provider"], "Q");
    assert_eq!(report["attempts"][0]["window"], 2250);
    t.finish();
    forget(&sid);
}

#[tokio::test]
async fn template_compaction_indivisible_tool_turn() {
    let root = Scratch::new();
    let core = fixture::core(&root.0);
    let sid = tracked_group(&core);
    let t = work_turn(&core, &sid, "A");
    let mut generator = Config::load(&core, &sid, Some("A")).unwrap();
    generator.window = 2250;
    let unsplit = [
        json!({"role":"user","content":"y".repeat(4400)}),
        json!({"role":"assistant","toolCalls":[{}],"content":"x".repeat(4400)}),
    ];
    assert!(batches(&t, &generator, &unsplit, &mut vec![], 1).is_err());
    let report = usage::list(&core, &json!({"sessionId":sid,"memberId":"A"})).unwrap();
    assert_eq!(report["attempts"][0]["status"], "rejected");
    t.finish();
    forget(&sid);
}

#[cfg(windows)]
#[tokio::test]
#[ignore = "requires ALIASAGENT_TEST_GATEWAY_DLL"]
async fn template_rejects_tools_and_cancelled_stream() {
    for stall in [false, true] {
        let root = Scratch::new();
        let (url, server) = crate::gateway::tests::sequence("tool-carrier", stall, 1, None).await;
        let mut core = fixture::core(&root.0);
        core.sidecar = std::env::var_os("ALIASAGENT_TEST_GATEWAY_DLL")
            .unwrap()
            .into();
        let sid = tracked_group(&core);
        let mut t = work_turn(&core, &sid, "A");
        let (sender, rx) = watch::channel(false);
        t.stop = rx;
        let mut cfg = Config::load(&core, &sid, Some("A")).unwrap();
        cfg.model = "tool-carrier".into();
        cfg.provider = json!({"api_key":"synthetic-gateway-test","base_url":url});
        let rows = [json!({"role":"user","seq":1,"id":1,"content":"读文件"})];
        let rows = saved_inputs(&t, &rows);
        let signal = async {
            if stall {
                loop {
                    let report =
                        usage::list(&core, &json!({"sessionId":sid,"memberId":"A"})).unwrap();
                    if report["attempts"][0]["uploaded"] == true {
                        break;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
                }
                sender.send(true).unwrap();
            }
        };
        let (result, _) = tokio::join!(
            l1(&t, &cfg, &rows, &[], None),
            tokio::time::timeout(std::time::Duration::from_secs(4), signal)
        );
        let e = result.err().unwrap();
        assert!(
            e.message.contains(if stall {
                "cancelled"
            } else {
                "未授权的工具调用"
            }),
            "{}",
            e.message
        );
        server.await.unwrap();
        let report = usage::list(&core, &json!({"sessionId":sid,"memberId":"A"})).unwrap();
        assert_eq!(
            report["attempts"][0]["status"],
            if stall { "cancelled" } else { "failed" }
        );
        let stored:i64=db(&core).unwrap().query_row("SELECT (SELECT count(*) FROM compaction_parts)+(SELECT count(*) FROM summary_nodes)",[],|r|r.get(0)).unwrap();
        assert_eq!(stored, 0);
        t.finish();
        forget(&sid);
    }
}

#[tokio::test]
async fn shared_memory_styles_keep_existing_prompts_and_empty_catalog() {
    let root = Scratch::new();
    let sid;
    let version;
    {
        let core = fixture::core(&root.0);
        sid = tracked_group(&core);
        let initial = edit(&core, "template.list", json!({})).await.unwrap();
        assert!(initial["compactionStyles"].as_array().unwrap().len() >= 5);
        let plain = Config::load(&core, &sid, Some("A")).unwrap();
        assert!(plain.compaction.unwrap().is_none());
        edit(
            &core,
            "template.save",
            json!({"name":"one","provider":"P","model":"m","compactionStyle":"软件开发"}),
        )
        .await
        .unwrap();
        edit(
            &core,
            "template.derive",
            json!({"source":"one","name":"two","changes":{}}),
        )
        .await
        .unwrap();
        edit(
            &core,
            "template.patch",
            json!({"name":"general","changes":{"compactionStyle":"软件开发"}}),
        )
        .await
        .unwrap();
        let t = work_turn(&core, &sid, "A");
        let first = Config::load(&core, &sid, Some("A")).unwrap();
        let rows = [json!({"role":"user","content":"待检内容"})];
        let prompt = batch(&t, &first, &rows, &[], 1).unwrap().system;
        assert!(prompt.contains("复现条件") && !prompt.contains("架构决定"));
        assert!(
            edit(
                &core,
                "compactionStyle.save",
                json!({"name":"软件开发","compactionInstructions":"重复"})
            )
            .await
            .is_err()
        );
        assert!(
            edit(
                &core,
                "compactionStyle.save",
                json!({"name":"空","compactionInstructions":"  "})
            )
            .await
            .is_err()
        );
        assert!(
            edit(
                &core,
                "template.patch",
                json!({"name":"general","changes":{"compactionStyle":"不存在"}})
            )
            .await
            .is_err()
        );
        let renamed=edit(&core,"compactionStyle.save",json!({"originalName":"软件开发","name":"工程复核","compactionL1Instructions":"先记验收日志"})).await.unwrap();
        assert_eq!(renamed["affectedTemplates"].as_array().unwrap().len(), 3);
        let next = Config::load(&core, &sid, Some("A")).unwrap();
        assert_eq!(batch(&t, &first, &rows, &[], 1).unwrap().system, prompt);
        assert!(
            batch(&t, &next, &rows, &[], 1)
                .unwrap()
                .system
                .contains("先记验收日志")
        );
        assert!(
            batch(&t, &next, &rows, &[], 2)
                .unwrap()
                .system
                .contains("架构决定")
        );
        version = next.compaction.unwrap().unwrap().version;
        assert_ne!(version, first.compaction.unwrap().unwrap().version);
        for style in renamed["compactionStyles"].as_array().unwrap() {
            edit(
                &core,
                "compactionStyle.delete",
                json!({"name":style["name"]}),
            )
            .await
            .unwrap();
        }
        t.finish();
        forget(&sid);
    }
    let core = fixture::core(&root.0);
    let after = edit(&core, "template.list", json!({})).await.unwrap();
    assert_eq!(after["compactionStyles"], json!([]));
    for row in after["templates"].as_array().unwrap() {
        assert!(row["compaction_style"].is_null());
        assert_eq!(row["compaction_l1_instructions"], "先记验收日志");
    }
    let cfg = Config::load(&core, &sid, Some("A")).unwrap();
    assert_eq!(version, cfg.compaction.unwrap().unwrap().version);
    let created = edit(
        &core,
        "compactionStyle.save",
        json!({"name":"本地","compactionInstructions":"自定义"}),
    )
    .await
    .unwrap();
    assert_eq!(created["compactionStyles"].as_array().unwrap().len(), 1);
    let preview = edit(
        &core,
        "template.list",
        json!({"compactionPreview":{"name":"general","compactionStyle":"本地"}}),
    )
    .await
    .unwrap();
    assert!(
        preview["compactionPreview"]["l1"]
            .as_str()
            .unwrap()
            .contains("自定义")
    );
    assert!(!preview.to_string().contains("先记验收日志"));
}
