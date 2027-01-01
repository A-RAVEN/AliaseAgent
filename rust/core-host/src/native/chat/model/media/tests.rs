use super::*;
use crate::native::chat::{fold, forget, group, ledger, model};
use crate::native::{
    chat::tests::{Scratch, publish_input, publish_then_claim, tracked_group, work_call, work_turn},
    fixture,
};
#[test]
fn video_capabilities_are_from_input_only() {
    for v in [Value::Null, json!([]), json!(["video", 42]), json!("video")] {
        assert_eq!(
            video::declaration(&json!({"modalities":{"input":v}})),
            "unknown"
        );
    }
    assert_eq!(
        video::declaration(&json!({"modalities":{"input":["image"],"output":["video"]}})),
        "unsupported"
    );
    assert_eq!(
        video::declaration(&json!({"modalities":{"input":["text","video"]}})),
        "declared"
    );
    let target = json!({"provider_id":"one","model":"m"});
    let catalog = json!({"providers":{"first":{"provider_id":"one","base_url":"https://first.invalid","models":[{"id":"m","context_window":8192,"modalities":{"input":["text"]}}]},
        "second":{"provider_id":"two","base_url":"https://second.invalid","models":[{"id":"m","context_window":8192,"modalities":{"input":["image"]}}]}}});
    assert!(video::analysis_target(&catalog, &target).is_err());
    assert!(video::analysis_target(&catalog, &json!({"provider_id":"two","model":"m"})).is_ok());
    for route in [
        "https://example.invalid/chat/completions",
        "https://example.invalid/v1/messages",
        "https://example.invalid/responses",
        "not a URL",
    ] {
        assert!(!video::messages_route(&json!({"base_url":route})));
    }
    assert!(native_block("vid_id", &vec![0; NATIVE_LIMIT + 1], 0, 1).is_err());
}

#[cfg(windows)]
#[tokio::test]
async fn video_group_delivery_and_retention() {
    let scratch = Scratch::new();
    let mut core = fixture::core(&scratch.0);
    core.program = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let sid = tracked_group(&core);
    let source = scratch.0.join("原始文件.mp4");
    std::fs::write(&source, video::tests::movie(&core.program)).unwrap();
    let bytes = std::fs::read(&source).unwrap();
    let up = video::rpc(
        &core,
        "video.upload.begin",
        &json!({"groupId":sid,"bytes":bytes.len()}),
        None,
    )
    .await
    .unwrap();
    let id = up["uploadId"].as_str().unwrap();
    video::rpc(
        &core,
        "video.upload.part",
        &json!({"uploadId":id,"part":0,"data":STANDARD.encode(&bytes)}),
        None,
    )
    .await
    .unwrap();
    video::rpc(
        &core,
        "video.upload.finish",
        &json!({"uploadId":id,"filename":"原始文件.mp4"}),
        None,
    )
    .await
    .unwrap();
    let p = json!({"groupId":sid,"videoIds":[id],"clientSendId":"movie"});
    let mut conflict = p.clone();
    conflict["videoIds"] = json!([id, "vid_missing"]);
    assert!(
        group::handle(&core, "group.send", &conflict)
            .await
            .unwrap_err()
            .message
            .contains("草稿")
    );
    assert_eq!(
        ledger::status(&db(&core).unwrap(), &sid, "movie").unwrap()["status"],
        "unknown"
    );
    // No execution host is attached in this fixture. The transport fails
    // after acceptance. Retrying the identical request must recover its receipt.
    let first = group::handle(&core, "group.send", &p).await;
    let replay = group::handle(&core, "group.send", &p).await;
    assert!(replay.is_ok(), "{first:?} {replay:?}");
    let seq = replay.unwrap()["triggerSeq"].as_i64().unwrap();
    assert!(
        group::handle(&core, "group.send", &conflict)
            .await
            .unwrap_err()
            .message
            .contains("clientSendId")
    );
    let before = store::handle(
        &core,
        "message.query",
        &json!({"sessionId":sid,"pageSize":10}),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(
        before["messages"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|m| m["videoIds"] == json!([id]))
            .count(),
        1
    );
    assert!(
        video::rpc(&core, "video.remove", &json!({"videoId":id}), None)
            .await
            .is_err()
    );
    std::fs::write(&source, b"replacement").unwrap();
    forget(&sid);
    drop(core);
    let mut core = fixture::core(&scratch.0);
    core.program = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let after = store::handle(
        &core,
        "message.query",
        &json!({"sessionId":sid,"pageSize":10}),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(before["messages"], after["messages"]);
    assert!(
        !after
            .to_string()
            .contains(&scratch.0.to_string_lossy().to_string())
    );
    let reopened = video::rpc(&core, "video.inspect", &json!({"videoId":id}), None)
        .await
        .unwrap();
    assert_eq!(reopened["filename"], "原始文件.mp4");
    assert_eq!(reopened["sha256"], video::digest(&bytes));
    let mut turn = work_turn(&core, &sid, "A");
    turn.lease["triggerSeq"] = json!(seq);
    turn.lease["visibilitySeq"] = json!(seq);
    let mut cfg = model::Config::load(&core, &sid, Some("A")).unwrap();
    let mut restricted = cfg.clone();
    restricted
        .names
        .retain(|n| !matches!(n.as_str(), "video_overview" | "read_video_frames"));
    assert!(!note(&turn, &restricted, id).contains("read_video_frames"));
    let other = cfg.clone();
    cfg.provider["models"][0]["modalities"] = json!({"input":["text","video"]});
    assert!(native(&cfg) && !native(&other));
    cfg.images = false;
    let row = model::history(&turn, &db(&core).unwrap())
        .unwrap()
        .pop()
        .unwrap();
    let mut messages = model::render_row(&turn, &cfg, &row).unwrap();
    initial(&turn, &cfg, &mut messages).unwrap();
    // Changing the binding while the original waits for the gateway must fail closed.
    assert!(outgoing_to(&turn,&cfg,&messages).is_err());
    let base=store::load_config(&core).unwrap();
    let mut live=base.clone();
    live["providers"]["P"]["models"][0]["modalities"]=json!({"input":["text","video"]});
    std::fs::write(&core.config,live.to_string()).unwrap();
    let mut changed=cfg.clone();
    changed.provider["base_url"]=json!("https://changed.invalid");
    assert!(outgoing_to(&turn,&changed,&messages).is_err());
    let (wire, info) = outgoing_to(&turn,&cfg,&messages).unwrap();
    std::fs::write(&core.config,base.to_string()).unwrap();
    assert_eq!(info.len(), 1);
    assert!(wire.contains(&STANDARD.encode(&bytes)));
    fn has_private_marker(v:&Value)->bool{
        match v {
            Value::Object(map)=>map.contains_key("_video")||map.contains_key("_grant")||map.values().any(has_private_marker),
            Value::Array(rows)=>rows.iter().any(has_private_marker),
            _=>false,
        }
    }
    assert!(!has_private_marker(&serde_json::from_str(&wire).unwrap()));
    assert!(wire.contains("read_video_frames"));
    assert!(!json!(snapshot(&messages)).to_string().contains("base64"));
    let b = fold::budget(&cfg, "", &messages, &json!([]), "disabled", 0).unwrap();
    assert_eq!(b["videoReserveTokens"], 1024);
    assert_eq!(b["imageTokens"], 0);
    let mut record = usage::Record::begin(&turn, &cfg, "main", &b, None).unwrap();
    record.media_dispatch(&turn, info).unwrap();
    record.finish(&turn, "failed", &Value::Null);
    let mut resumed = model::render_row(&turn, &cfg, &row).unwrap();
    initial(&turn, &cfg, &mut resumed).unwrap();
    assert!(
        outgoing(&turn, &resumed).unwrap().1.is_empty(),
        "no automatic retry on later lease"
    );
    assert!(release(&mut messages));
    assert!(!outgoing(&turn, &messages).unwrap().0.contains("base64"));
    let mut text = model::render_row(&turn, &other, &row).unwrap();
    initial(&turn, &other, &mut text).unwrap();
    assert!(text[0].to_string().contains(id) && !text[0].to_string().contains("base64"));
    let call = json!({"name":"read_video_frames","id":"frames","input":{"video_id":id,"start_ms":100,"end_ms":400}});
    assert!(other.names.iter().any(|n|n=="read_video_frames"));
    let permitted=member_info(&core,&sid,"A").unwrap();
    assert!(permitted["attachmentReaders"].as_array().unwrap().contains(&json!("read_video_frames")));
    let mut mixed=call.clone();
    mixed["input"]["path"]=json!("test.mp4");
    assert!(model::tool(&turn,&other,&mixed).await.is_err());
    let mut delegated=turn.clone();
    delegated.delegated_by=Some(std::sync::Arc::new(turn.clone()));
    assert!(model::tool(&delegated,&other,&call).await.is_err());
    let mut proxy=other.clone();
    proxy.images=false;
    assert!(model::tool(&turn,&proxy,&call).await.is_err());
    let mut wrong=other.clone();
    wrong.model="another".into();
    assert!(model::tool(&turn,&wrong,&call).await.is_err());
    let mut off=other.clone();
    off.names.retain(|n|n!="read_video_frames");
    assert!(model::tool(&turn,&off,&call).await.is_err());
    let first=model::tool(&turn,&other,&call).await.unwrap();
    let mut frames=vec![json!({"role":"user","content":[{"type":"tool_result","tool_use_id":"frames","content":first["content"]}]})];
    attach_results(&turn,&mut frames);
    assert_eq!(outgoing_to(&turn,&other,&frames).unwrap().1.len(),3);
    assert!(outgoing_to(&turn,&wrong,&frames).is_err());
    let mut page=call.clone();
    page["input"]["cursor"]=json!("old-page");
    work::rpc(&core,"group.work.policy",&json!({"groupId":sid,"exemptions":[]})).unwrap();
    assert_eq!(member_info(&core,&sid,"A").unwrap()["attachmentReaders"],json!([]));
    assert!(outgoing_to(&turn,&other,&frames).is_err());
    assert!(model::tool(&turn,&other,&call).await.is_err());
    assert!(model::tool(&turn,&other,&page).await.unwrap_err().message.contains("execution_permission_required"));
    work::rpc(&core,"group.work.policy",&json!({"groupId":sid,"exemptions":null})).unwrap();
    assert!(model::tool(&turn,&other,&json!({"name":"video_overview","id":"free-overview","input":{"video_id":id,"max_frames":4}})).await.is_ok());
    turn.video.lock().unwrap().pending.clear();
    let mut config=store::load_config(&core).unwrap();
    let initial_config=config.clone();
    config["providers"]["P"]["models"][0]["modalities"]=json!({"input":["video","image"]});
    std::fs::write(&core.config,config.to_string()).unwrap();
    let native_cfg=Config::load(&core,&sid,Some("A")).unwrap();
    let free_clip=json!({"name":"read_video","id":"free-clip","input":{"video_id":id,"start_ms":200,"end_ms":500}});
    model::tool(&turn,&native_cfg,&free_clip).await.unwrap();
    let mut original=vec![json!({"role":"user","content":[{"type":"tool_result","tool_use_id":"free-clip","content":"clip"}]})];
    attach_results(&turn,&mut original);
    assert_eq!(outgoing_to(&turn,&native_cfg,&original).unwrap().1.len(),1);
    std::fs::write(&core.config,initial_config.to_string()).unwrap();
    assert!(outgoing_to(&turn,&native_cfg,&original).is_err());
    assert!(model::tool(&turn,&native_cfg,&free_clip).await.is_err());
    let task = publish_then_claim(&turn, "check", "inspect");
    turn.work_execution = work::snapshot(&turn).unwrap();
    let out = model::tool(&turn, &other, &call).await.unwrap();
    assert_eq!(out["videoRead"]["imageCount"], 3);
    let mut results = vec![
        json!({"role":"user","content":[{"type":"tool_result","tool_use_id":"frames","content":out["content"]}]}),
    ];
    attach_results(&turn, &mut results);
    let b = fold::budget(&other, "", &results, &json!([]), "disabled", 0).unwrap();
    assert_eq!(b["imageTokens"], 3072);
    assert_eq!(outgoing(&turn, &results).unwrap().1.len(), 3);
    assert!(!json!(snapshot(&results)).to_string().contains("base64"));
    let mut overview =
        json!({"name":"video_overview","id":"tiles","input":{"video_id":id,"max_frames":6}});
    let tiles = tool(&turn, &cfg, &call).await.unwrap();
    assert!(tiles["content"].as_str().unwrap().contains("仅有元数据"));
    let mut native_direct = cfg.clone();
    native_direct.images = true;
    let direct = tool(&turn, &native_direct, &overview).await.unwrap();
    assert_eq!(direct["videoRead"]["imageCount"], 1);
    assert_eq!(direct["videoRead"]["decodedSelections"], 6);
    let mut sheet = vec![
        json!({"role":"user","content":[{"type":"tool_result","tool_use_id":"tiles","content":direct["content"]}]}),
    ];
    attach_results(&turn, &mut sheet);
    assert_eq!(
        fold::budget(&cfg, "", &sheet, &json!([]), "disabled", 0).unwrap()["imageTokens"],
        1024
    );
    assert!(!outgoing(&turn, &sheet).unwrap().0.contains("_grant"));
    overview["id"] = json!("repeat");
    let cached = tool(&turn, &native_direct, &overview).await.unwrap();
    assert_eq!(
        cached["videoRead"]["samples"],
        direct["videoRead"]["samples"]
    );
    assert_eq!(cached["videoRead"]["cacheHit"],true);
    assert_eq!(cached["videoRead"]["decodedSelections"],0);
    // Each cached page still occupies space when sent again. Releasing each
    // request permits further reads beyond the old cumulative frame quota.
    for i in 0..18 {
        let mut messages = vec![json!({"role":"user","content":[{"type":"tool_result","tool_use_id":"repeat","content":"ok"}]})];
        attach_results(&turn,&mut messages);
        assert_eq!(attempted(&messages).len(),1);
        assert!(release(&mut messages));
        assert!(turn.video.lock().unwrap().pending.is_empty());
        if i<17 {assert_eq!(tool(&turn,&native_direct,&overview).await.unwrap()["videoRead"]["cacheHit"],true);}
    }
    let mut ext = other.clone();
    ext.provider["kind"] = json!("codex");
    let single = tool(&turn, &ext, &call).await.unwrap();
    assert_eq!(single["videoImages"].as_array().unwrap().len(), 1);
    assert!(single["videoRead"]["cursor"].is_string());
    let mut more = call.clone();
    more["input"]["cursor"] = single["videoRead"]["cursor"].clone();
    assert_eq!(
        tool(&turn, &ext, &more).await.unwrap()["videoRead"]["samples"][0]["frame"],
        2
    );
    ext.template["input_modalities"] = json!(["text"]);
    let meta = tool(&turn, &ext, &call).await.unwrap();
    assert!(meta["content"].as_str().unwrap().contains("仅有元数据"));
    let native_call = json!({"name":"read_video","id":"clip","input":{"video_id":id,"start_ms":200,"end_ms":500}});
    let output = tool(&turn, &cfg, &native_call).await.unwrap();
    assert_eq!(output["videoRead"]["startMs"], 200.0);
    assert_eq!(output["videoRead"]["endMs"], 500.0);
    let mut too_large=native_call.clone();
    too_large["mediaCapacity"]=json!({"tokens":0});
    assert!(
        tool(&turn, &cfg, &too_large)
            .await
            .unwrap_err()
            .message
            .contains("剩余上下文")
    );
    let mut clip = vec![
        json!({"role":"user","content":[{"type":"tool_result","tool_use_id":"clip","content":output["content"]}]}),
    ];
    attach_results(&turn, &mut clip);
    assert!(clip[0]["content"][0]["content"].is_string());
    assert_eq!(clip[1]["role"], "user");
    assert_eq!(clip[1]["content"][0]["type"], "video");
    std::fs::write(&core.config,config.to_string()).unwrap();
    assert_eq!(outgoing(&turn, &clip).unwrap().1.len(), 1);
    let four = native_block(id, &vec![0; 4 * 1024 * 1024], 0, 10000).unwrap();
    let mut combined = vec![json!({"role":"user","content":[four,four]})];
    fit_media(&cfg, "", &json!([]), &mut combined).unwrap();
    assert_eq!(outgoing(&turn, &combined).unwrap().1.len(), 2);
    let mut no_room = call.clone();
    no_room["mediaCapacity"]=json!({"tokens":0});
    assert!(
        tool(&turn, &other, &no_room)
            .await
            .unwrap_err()
            .message
            .contains("预算")
    );
    no_room["mediaCapacity"]=json!({"bytes":1});
    assert!(
        tool(&turn, &other, &no_room)
            .await
            .unwrap_err()
            .message
            .contains("预算")
    );
    let (cancel, rx) = tokio::sync::watch::channel(false);
    let mut stopped = turn.clone();
    stopped.stop = rx;
    cancel.send(true).unwrap();
    assert!(
        tool(&stopped, &other, &call)
            .await
            .unwrap_err()
            .message
            .contains("cancelled")
    );
    use crate::native::chat::tests::work_call;
    work_call(&turn,"release",json!({"action":"release","id":task["id"]})).unwrap();
    work_call(&turn, "new", json!({"action":"claim","id":task["id"]})).unwrap();
    turn.work_execution = work::snapshot(&turn).unwrap();
    assert!(
        outgoing(&turn, &clip)
            .unwrap_err()
            .message
            .contains("execution_grant_expired")
    );
    assert!(
        outgoing(&turn, &results)
            .unwrap_err()
            .message
            .contains("execution_grant_expired")
    );
    db(&core)
        .unwrap()
        .execute(
            "UPDATE group_members SET history_after_seq=? WHERE id='A'",
            [seq],
        )
        .unwrap();
    assert!(outgoing(&turn, &results).is_err());
    assert!(tool(&turn, &other, &call).await.is_err());
    assert!(video::load(&core, id, "", Some(("other", "A", seq))).is_err());
    turn.finish();
    forget(&sid);
}

#[test]
fn video_delegate_budget_and_boundary() {
    let scratch = Scratch::new();
    let core = fixture::core(&scratch.0);
    let sid = tracked_group(&core);
    let turn = work_turn(&core, &sid, "A");
    let cfg = model::Config::load(&core, &sid, Some("A")).unwrap();
    let page = json!({"mode":"continuous","samples":[{"frame":5,"timeMs":200}],"pixelRect":[1,2,3,4],"cursor":"private","videoId":"private","hasAudio":true});
    let block = json!({"type":"image","_video":{"videoId":"private"},"_grant":"private","source":{"data":"sample","type":"base64","media_type":"image/jpeg"}});
    let messages = delegated_messages(
        &page,
        &json!({"question":"发生了什么","history":"private"}),
        &[block],
    );
    let wire = json!(messages).to_string();
    assert!(!wire.contains("private") && wire.contains("发生了什么") && wire.contains("timeMs"));
    assert_eq!(messages.len(), 1);
    let budget = fold::budget(&cfg, "", &messages, &json!([]), "disabled", 0).unwrap();
    assert_eq!(budget["imageTokens"], 1024);
    let mut record = usage::Record::begin(&turn, &cfg, "video_analysis", &budget, None).unwrap();
    assert!(!record.main);
    record
        .media_dispatch(
            &turn,
            vec![json!({"videoId":"vid_x","callId":"x","audio":"not_read"})],
        )
        .unwrap();
    assert_eq!(record.data["uploaded"], false);
    record.uploaded(&turn, "hash".into(), 1200);
    record.finish(&turn, "failed", &Value::Null);
    assert_eq!(record.data["videoDeliveries"][0]["delivery"], "uploaded");
    assert_eq!(record.data["reason"], "failed");
    let mut metadata = page.clone();
    metadata["resumeCursor"]=json!("prior");
    metadata["delegate"] = json!({"attemptId":record.id,"uploaded":true});
    let rejected = delegation_result(metadata, Err(failed("上游拒收")));
    let mut call = model::deliver(
        &turn,
        json!({"name":"read_video_frames","id":"x","runId":turn.run_id}),
        rejected,
    )
    .unwrap();
    assert_eq!(call["status"], "error");
    assert_eq!(call["videoRead"]["cursor"],"prior");
    assert_eq!(call["videoRead"]["samples"][0]["frame"], 5);
    assert_eq!(call["videoRead"]["delegate"]["attemptId"], record.id);
    video::annotate(&db(&core).unwrap(), &sid, "B", &mut call).unwrap();
    assert!(call["videoRead"]["attempt"].is_null());
    video::annotate(&db(&core).unwrap(), &sid, "A", &mut call).unwrap();
    assert_eq!(call["videoRead"]["attempt"]["status"], "failed");
    assert_eq!(call["videoRead"]["attempt"]["uploaded"], true);
    assert!(record.data["actualInputTokens"].is_null());
    assert!(!record.data.to_string().contains("base64"));
    turn.finish();
    forget(&sid);
}

#[test]
fn original_video_uses_remaining_message_capacity() {
    let orig = native_block("vid_1", &[0; 8 * 1024 * 1024], 0, 1).unwrap();
    let encoded = orig["source"]["data"].as_str().unwrap().len();
    let mut messages = vec![json!({"role":"user","content":[orig]})];
    fit_pictures(&mut messages, encoded).unwrap();
    assert_eq!(messages[0]["content"][0]["type"], "video");
    assert!(fit_pictures(&mut messages, encoded - 1).is_err());
    assert_eq!(messages[0]["content"][0],orig);
    let mut page = vec![json!({"role":"user","content":[{"type":"video",
        "_video":{"tool":"read_video"},"source":{"data":"YQ=="}}]})];
    assert!(fit_pictures(&mut page, 3).is_err());
    let mut pictures = vec![json!({"role":"user","content":[{"type":"image","source":{"data":"YQ=="}}]})];
    assert!(fit_pictures(&mut pictures, 3).is_err());
    assert_eq!(pictures[0]["content"][0]["type"], "image");
}

#[tokio::test]
async fn oversize_video_is_never_silently_replaced() {
    let fixture = crate::native::chat::tests::SingleDisplay::new().await;
    let t = &fixture.turn;
    let mut cfg = Config::load(&t.core, &t.sid, None).unwrap();
    cfg.window = 65536;
    cfg.provider["models"] = json!([{"id":cfg.model,"max_output_tokens":393216}]);
    let block = native_block("vid_long", &[1; 8], 0, 120_000_000).unwrap();
    let mut messages = vec![json!({"role":"user","content":[block]})];
    for tool in [Value::Null,json!("read_video")] {
        messages[0]["content"][0]["_video"]["tool"]=tool;
        let original=messages.clone();
        let error=fold::Projection::default().fit(t, &cfg, "", &mut messages, &json!([]), None, "main", None).unwrap_err();
        assert!(error.message.contains("容量不足"));
        assert_eq!(messages,original);
    }
    t.finish();
    forget(&t.sid);
}

#[test]
fn video_mixed_image_budget() {
    let picture = json!({"type":"image","source":{"data":"YQ=="}});
    let mut frame = picture.clone();
    frame["_video"] = json!({"videoId":"vid_a"});
    let mut messages = vec![
        json!({"role":"user","content":[picture,picture,{"type":"tool_result","content":[frame]}]}),
    ];
    assert!(fit_pictures(&mut messages, 8).is_err());
    assert_eq!(messages[0]["content"][0],picture);
    assert_eq!(messages[0]["content"][1], picture);
    assert_eq!(messages[0]["content"][2]["content"][0], frame);
    let mut png = vec![0; 24];
    png[..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
    png[12..16].copy_from_slice(b"IHDR");
    png[16..20].copy_from_slice(&5000u32.to_be_bytes());
    png[20..24].copy_from_slice(&2u32.to_be_bytes());
    let mut content = vec![picture; 14];
    content[2]["source"]["data"] = json!(STANDARD.encode(&png));
    content.push(frame);
    let mut wide = vec![json!({"role":"user","content":content})];
    assert!(fit_pictures(&mut wide, 1024).unwrap_err().message.contains("4096"));
    assert_eq!(wide[0]["content"][2]["source"]["data"],STANDARD.encode(png));
    assert_eq!(wide[0]["content"][14]["type"], "image");
}

#[test]
fn video_control_only_publishes_owned_attachments() {
    let scratch = Scratch::new();
    let core = fixture::core(&scratch.0);
    let sid = tracked_group(&core);
    let a = work_turn(&core, &sid, "A");
    db(&core).unwrap().execute("INSERT INTO videos(id,scope,session_id,author,sha,media,timeline,created_at) VALUES('vid_demo','private',?,'A','demo',x'01','{}',0)",[&sid]).unwrap();
    let mut call =
        json!({"input":{"pass":false,"message":"","members":[],"attachment_ids":["vid_demo"]}});
    // Merely setting the author on a draft must not make it shareable.
    assert!(model::control(&call,true,&[],"A",&a).is_err());
    crate::native::video_jobs::recover(&core).unwrap();
    let job=publish_then_claim(&a,"video-share","share");
    db(&core).unwrap().execute("INSERT INTO video_jobs(id,sid,member,send,call,run,target,fingerprint,prompt,status,video,created_at,updated_at)
        VALUES('test',?,'A','send','call','run',json_object('execution',?),'fp','demo','ready','vid_demo',1,1)",params![sid,job["executionId"].as_str()]).unwrap();
    let reply = model::control(&call, true, &[], "A", &a).unwrap();
    assert_eq!(model::control(&call,false,&[],"A",&a).unwrap().attachments,reply.attachments);
    assert!(video::check_visible(&core,"vid_demo",&sid,"B",i64::MAX).is_err());
    let message=ledger::assistant(&a,&reply,false,&[]).unwrap();
    assert_eq!(message["videoIds"],json!(["vid_demo"]));
    assert!(message["content"].as_str().unwrap().is_empty());
    let seq=message["seq"].as_i64().unwrap();
    assert!(video::check_visible(&core,"vid_demo",&sid,"B",seq-1).is_err());
    assert!(video::check_visible(&core,"vid_demo",&sid,"B",seq).is_ok());
    assert!(video::check_visible(&core,"vid_demo","another","B",seq).is_err());
    let saved:String=db(&core).unwrap().query_row("SELECT attachments FROM messages WHERE id=?",[message["id"].as_str()],|r|r.get(0)).unwrap();
    assert_eq!(serde_json::from_str::<Value>(&saved).unwrap(),json!([{"id":"vid_demo"}]));
    assert_eq!(reply.attachments, vec!["vid_demo"]);
    call["input"]["attachment_ids"] = json!(["vid_demo", "img_invalid"]);
    assert!(model::control(&call, false, &[], "A", &a).is_err());
    call["input"]["pass"] = json!(true);
    assert!(
        model::control(&call, false, &[], "A", &a)
            .unwrap()
            .attachments
            .is_empty()
    );
    assert!(!crate::native::resources::owns(
        &core,
        &sid,
        Some("B"),
        "vid_demo"
    ));
    a.finish();
    forget(&sid);
}

#[tokio::test]
async fn video_maker_inherits_only_local_audio_readers() {
    let scratch = Scratch::new();
    let core = fixture::core(&scratch.0);
    let sid = tracked_group(&core);
    let mut config = store::load_config(&core).unwrap();
    let maker = &mut config["agent_types"]["general"];
    maker["tools"] = json!(["generate_video", "video_status"]);
    maker["tool_policy_version"] = json!(1);
    maker["tool_overrides"] = json!({});
    maker["cross_default"] = json!(false);
    let initial = config.to_string();
    std::fs::write(&core.config, &initial).unwrap();
    let info = member_info(&core, &sid, "A").unwrap();
    assert_eq!(info["audioLocal"], true);
    assert_eq!(info["audioNative"], false);
    let cfg = Config::load(&core, &sid, Some("A")).unwrap();
    let mut turn = work_turn(&core, &sid, "A");
    turn.lease["mode"] = json!("owner");
    let (mut system, mut defs) = cfg.surface(&turn);
    work::surface(&mut turn, &cfg, &mut system, &mut defs).unwrap();
    for name in ["audio_overview", "read_audio_section"] {
        let state = &info["toolStates"][name];
        assert_eq!(state["source"], "default");
        assert_eq!(state["defaultEnabled"], true);
        assert!(defs.as_array().unwrap().iter().any(|d| d["name"] == name));
    }
    assert_eq!(std::fs::read_to_string(&core.config).unwrap(), initial);
    for name in ["read_audio", "audio_edit", "audio_export", "read_file", "music_midi"] {
        assert!(!cfg.names.iter().any(|n| n == name));
    }

    let patch = |value: Value| json!({"name":"general", "changes":{
        "toolOverrides":{"audio_overview":value, "read_audio_section":value}}});
    for value in [json!(false), Value::Null] {
        store::handle(&core, "template.patch", &patch(value.clone())).await.unwrap().unwrap();
        let info = member_info(&core, &sid, "A").unwrap();
        assert_eq!(info["audioLocal"], value.is_null());
    }
    db(&core).unwrap().execute(
        "UPDATE group_members SET overrides_json=? WHERE group_session_id=? AND id='A'",
        params![json!({"toolsSubset":["generate_video","video_status"]}).to_string(),sid],
    ).unwrap();
    assert_eq!(member_info(&core, &sid, "A").unwrap()["audioLocal"], false);
    forget(&sid);
}

#[tokio::test]
#[ignore = "requires ALIASAGENT_DISABLE_AUDIO_ANALYSIS in this test process"]
async fn audio_module_disabled_does_not_advertise_unavailable_tools() {
    let scratch = Scratch::new();
    let core = fixture::core(&scratch.0);
    let sid = tracked_group(&core);
    let info = member_info(&core, &sid, "A").unwrap();
    assert_eq!(info["audioLocal"], false);
    for key in ["audio_overview", "read_audio_section"] {
        assert_eq!(info["toolStates"][key]["available"], false);
        assert_eq!(info["toolStates"][key]["reason"], "本地音频分析已停用");
    }
    forget(&sid);
}

#[tokio::test]
async fn audio_defaults_respect_restricted_templates_and_do_not_expand_uploads() {
    let scratch = Scratch::new();
    let core = fixture::core(&scratch.0);
    let mut config = store::load_config(&core).unwrap();
    let m = &mut config["providers"]["P"]["models"][0];
    m["modalities"] = json!({"input":["audio","text"]});
    m["native_endpoints"] = json!(["/v1/messages"]);
    let mut t = config["agent_types"]["general"].clone();
    t["tools"] = json!(["read_file"]);
    t["tool_overrides"] = json!({});
    let local = store::resolved_tools(&config, &t);
    for name in ["audio_overview","read_audio_section","music_overview","read_music_section",
        "compare_music","music_notes","music_parts"] {
        let state = &local["toolStates"][name];
        assert_eq!(state["enabled"], state["available"], "{name}");
    }
    assert_eq!(local["toolStates"]["read_audio"]["available"], true);
    assert_eq!(local["toolStates"]["read_audio"]["enabled"], false);
    t["tools_explicit"] = json!(true);
    t["tools"] = json!(["read_file","audio_overview"]);
    config["agent_types"]["restricted"] = t;
    std::fs::write(&core.config, config.to_string()).unwrap();
    for (method, input) in [
        ("template.patch", json!({"name":"restricted","changes":{"systemPrompt":"updated"}})),
        ("template.derive", json!({"name":"copy","source":"restricted","changes":{}})),
        ("template.save", json!({"name":"copy","originalName":"copy","provider":"P","model":"m","tools":["read_file"],"toolOverrides":{}})),
    ] {
        let reply = store::handle(&core, method, &input).await.unwrap().unwrap();
        assert_eq!(reply["template"]["tools"], json!(["read_file","audio_overview"]));
        assert_eq!(reply["template"]["toolOverrides"]["audio_overview"],true);
    }
}

#[tokio::test]
async fn video_template_inheritance() {
    let s = Scratch::new();
    let core = fixture::core(&s.0);
    let sid = tracked_group(&core);
    let before = std::fs::read(&core.config).unwrap();
    let cfg = store::load_config(&core).unwrap();
    let t = &cfg["agent_types"]["general"];
    let get = |tools: Value| {
        let mut v = t.clone();
        v["tools"] = tools;
        store::resolved_tools(&cfg, &v)
    };
    assert_eq!(get(json!([]))["tools"], json!([]));
    assert_eq!(
        get(json!(["read_image", "video_overview"]))["toolStates"]["read_video_frames"]["enabled"],
        false
    );
    let mut txt = t.clone();
    txt["input_modalities"] = json!(["text"]);
    let mut proxy = cfg.clone();
    proxy["providers"]["P"]["models"][0]["modalities"] = json!({"input":["image"]});
    proxy["video_analysis_default"] =
        json!({"provider_id":proxy["providers"]["P"]["provider_id"],"model":"m"});
    assert_eq!(
        store::resolved_tools(&cfg, &txt)["toolStates"]["video_overview"]["enabled"],
        false
    );
    assert_eq!(
        store::resolved_tools(&proxy, &txt)["toolStates"]["video_overview"]["enabled"],
        true
    );
    let list = store::handle(&core, "template.list", &json!({}))
        .await
        .unwrap()
        .unwrap();
    let row = list["templates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["name"] == "general")
        .unwrap();
    let mut expected=vec!["read_file","read_image","video_overview","read_video_frames","audio_overview","read_audio_section"];
    if music::enabled(){expected.extend(["music_overview","read_music_section","compare_music"]);}
    if crate::native::transcription::enabled(){expected.extend(["music_notes","music_parts"]);}
    if crate::native::editing::enabled(){expected.push("audio_preview");}
    assert_eq!(row["tools"],json!(expected));
    for k in ["audio_edit","audio_export"]{assert_eq!(row["toolStates"][k]["enabled"],false);}
    assert_eq!(row["toolStates"]["music_midi"]["enabled"],false);
    assert_eq!(row["toolOverrides"], json!({}));
    let info = member_info(&core, &sid, "A").unwrap();
    assert_eq!(info["toolStates"], row["toolStates"]);
    assert_eq!(std::fs::read(&core.config).unwrap(), before);
    for (name,fields,enabled) in [
        ("fresh",json!({}),true),
        ("empty",json!({"tools":[],"toolOverrides":{"read_video":true}}),false),
        ("limited",json!({"tools":["read_file"],"toolOverrides":{"video_overview":true}}),false),
    ] {
        let mut draft=json!({"provider":"P","name":name,"model":"m"});
        draft.as_object_mut().unwrap().extend(fields.as_object().unwrap().clone());
        store::handle(&core,"template.save",&draft).await.unwrap().unwrap();
        let cfg:Value=serde_json::from_slice(&std::fs::read(&core.config).unwrap()).unwrap();
        let row=store::resolved_tools(&cfg,&cfg["agent_types"][name]);
        if name=="empty"{
          for k in ["music_midi","music_notes","music_parts"]{assert_eq!(row["toolStates"][k]["enabled"],false);}
        }
        for k in ["group_create_child","group_external_read","group_external_send","group_external_decide"] {
            assert_eq!(row["toolStates"][k]["enabled"],enabled,"{name} {k}");
        }
    }
    let empty_patch=json!({"name":"fresh","changes":{"tools":[],"toolOverrides":{"read_video":false}}});
    let replaced=store::handle(&core,"template.patch",&empty_patch).await.unwrap().unwrap();
    assert_eq!(replaced["template"]["toolStates"]["group_external_send"]["enabled"],false);
    let change = |delta: Value| json!({"name":"general","changes":delta});
    let off = change(json!({"toolOverrides":{"video_overview":false}}));
    let patched = store::handle(&core, "template.patch", &off)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        patched["template"]["toolStates"]["video_overview"]["enabled"],
        false
    );
    let copy = store::handle(
        &core,
        "template.derive",
        &json!({"source":"general","name":"copy","changes":{"systemPrompt":"test"}}),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(
        copy["template"]["toolOverrides"],
        json!({"video_overview":false})
    );
    let full = json!({"name":"copy","originalName":"copy","provider":"P","model":"m","inputModalities":["image","text"],
        "tools":["read_file","read_image"],"toolOverrides":{"read_video_frames":false}});
    store::handle(&core, "template.save", &full)
        .await
        .unwrap()
        .unwrap();
    let persisted: Value = serde_json::from_slice(&std::fs::read(&core.config).unwrap()).unwrap();
    assert_eq!(
        persisted["agent_types"]["copy"]["tool_overrides"],
        json!({"video_overview":false,"read_video_frames":false})
    );
    assert_eq!(
        persisted["agent_types"]["copy"]["tools"],
        json!(["read_file", "read_image"])
    );
    let illegal = change(json!({"toolOverrides":{"write_file":true}}));
    assert!(
        store::handle(&core, "template.patch", &illegal)
            .await
            .unwrap()
            .is_err()
    );
    let reset = change(json!({"toolOverrides":{"video_overview":null}}));
    store::handle(&core, "template.patch", &reset)
        .await
        .unwrap()
        .unwrap();
    drop(core);
    let core = fixture::core(&s.0);
    let reopened = store::handle(&core, "template.list", &json!({}))
        .await
        .unwrap()
        .unwrap();
    let copy = reopened["templates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["name"] == "copy")
        .unwrap();
    assert_eq!(
        copy["toolOverrides"],
        json!({"video_overview":false,"read_video_frames":false})
    );
    let mut refreshed = store::load_config(&core).unwrap();
    refreshed["providers"]["P"]["models"][0]["modalities"] = json!({"input":["video","image"]});
    std::fs::write(&core.config, refreshed.to_string()).unwrap();
    let cfg = Config::load(&core, &sid, Some("A")).unwrap();
    assert!(
        cfg.names.contains(&"read_video".into()) && cfg.names.contains(&"video_overview".into())
    );
    db(&core)
        .unwrap()
        .execute(
            "UPDATE group_members SET overrides_json=? WHERE group_session_id=? AND id='A'",
            params![json!({"toolsSubset":["read_file"]}).to_string(), sid],
        )
        .unwrap();
    let info = member_info(&core, &sid, "A").unwrap();
    assert_eq!(info["overview"], false);
    assert_eq!(info["toolStates"]["read_video"]["enabled"], false);
    forget(&sid);
}

#[cfg(windows)]
#[tokio::test]
async fn video_private_path() {
    let scratch = Scratch::new();
    let mut core = fixture::core(&scratch.0);
    core.program = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let sid = tracked_group(&core);
    let bytes = video::tests::movie(&core.program);
    let mut config = store::load_config(&core).unwrap();
    config["providers"]["P"]["models"][0]["modalities"] = json!({"input":["image","video"]});
    std::fs::write(&core.config, config.to_string()).unwrap();
    let path = scratch.0.join("外部 片段.mp4");
    std::fs::write(&path, &bytes).unwrap();
    let mut turn = work_turn(&core, &sid, "A");
    let cfg = Config::load(&core, &sid, Some("A")).unwrap();
    let call = json!({"name":"read_video_frames","id":"outside","input":{"path":path,"start_ms":100,"end_ms":400,"crop":{"x":0,"y":0,"width":0.5,"height":0.5}}});
    assert!(model::tool(&turn, &cfg, &call).await.is_err());
    publish_then_claim(&turn, "check", "inspect");
    turn.work_execution = work::snapshot(&turn).unwrap();
    for target in [
        "missing.mp4",
        "..",
        r"\\server\movie.mp4",
        "https://example.invalid/movie.mp4",
    ] {
        let mut denied = call.clone();
        denied["input"]["path"] = json!(target);
        let error = tool(&turn, &cfg, &denied).await.unwrap_err();
        assert!(error.message.contains("本地") && !error.message.contains(target));
    }
    let mut mixed = call.clone();
    mixed["input"]["video_id"] = json!("vid_other");
    assert!(tool(&turn, &cfg, &mixed).await.is_err());
    let mut restricted = cfg.clone();
    restricted.names.retain(|n| n != "read_file");
    assert!(tool(&turn, &restricted, &call).await.is_err());
    let page = model::tool(&turn, &cfg, &call).await.unwrap();
    let id = page["videoRead"]["videoId"].as_str().unwrap();
    assert!(id.starts_with("private_") && !page.to_string().contains("外部"));
    assert!(authorized(&work_turn(&core, &sid, "B"), id).is_err());
    let mut relative = call.clone();
    relative["input"]["path"] = json!("../外部 片段.mp4");
    relative["id"] = json!("relative");
    let same = tool(&turn, &cfg, &relative).await.unwrap();
    for k in ["pixelRect", "samples"] {
        assert_eq!(page["videoRead"][k], same["videoRead"][k]);
    }
    let up = video::rpc(
        &core,
        "video.upload.begin",
        &json!({"groupId":sid,"bytes":bytes.len()}),
        None,
    )
    .await
    .unwrap();
    let upid = &up["uploadId"];
    for (i, part) in bytes.chunks(512 * 1024).enumerate() {
        video::rpc(
            &core,
            "video.upload.part",
            &json!({"uploadId":upid,"part":i,"data":STANDARD.encode(part)}),
            None,
        )
        .await
        .unwrap();
    }
    video::rpc(
        &core,
        "video.upload.finish",
        &json!({"uploadId":upid}),
        None,
    )
    .await
    .unwrap();
    let mut attached = call["input"].clone();
    attached.as_object_mut().unwrap().remove("path");
    attached["videoId"] = upid.clone();
    let by_id = video::rpc(&core, "video.frames", &attached, None)
        .await
        .unwrap();
    for k in ["pixelRect", "samples"] {
        assert_eq!(page["videoRead"][k], by_id[k]);
    }
    let mut messages = vec![
        json!({"role":"user","content":[{"type":"tool_result","tool_use_id":"outside","content":page["content"]}]}),
    ];
    attach_results(&turn, &mut messages);
    assert_eq!(outgoing(&turn, &messages).unwrap().1.len(), 3);
    let mut ext = cfg.clone();
    ext.provider["kind"] = json!("codex");
    let bridge = tool(&turn, &ext, &relative).await.unwrap();
    assert_eq!(bridge["videoImages"].as_array().unwrap().len(), 1);
    assert!(bridge["videoRead"]["cursor"].is_string());
    let clip = tool(
        &turn,
        &cfg,
        &json!({"name":"read_video","id":"clip","input":{"path":path}}),
    )
    .await
    .unwrap();
    assert!(
        clip["videoRead"]["videoId"]
            .as_str()
            .unwrap()
            .starts_with("private_")
    );
    assert_eq!(clip["videoRead"]["videoId"],id);
    let retained=turn.video.lock().unwrap().files.len();
    assert!(
        tool(
            &turn,
            &cfg,
            &json!({"name":"video_overview","id":"overview","input":{"path":path}})
        )
        .await
        .is_ok()
    );
    assert_eq!(turn.video.lock().unwrap().files.len(),retained);
    let mut no_clip=cfg.clone();
    no_clip.names.retain(|n|n!="read_video");
    assert!(tool(&turn,&no_clip,&json!({"name":"read_video","id":"denied","input":{"video_id":id}})).await.is_err());
    turn.video.lock().unwrap().pending.clear();
    // 17 distinct sources, one shared timeline. Cross both historical limits
    // with real pages and valid MP4 padding, releasing each request in turn.
    let mut padded=bytes.clone();
    const PAD:u32=1536*1024;
    padded.extend_from_slice(&PAD.to_be_bytes());
    padded.extend_from_slice(b"free");
    padded.resize(bytes.len()+PAD as usize,0);
    let (mut total,mut frames,mut peak)=(0,0,0);
    for i in 0..17 {
        let path=scratch.0.join(format!("copy-{i}.mp4"));
        std::fs::write(&path,&padded).unwrap();
        let page=tool(&turn,&cfg,&json!({"name":"read_video_frames","id":"selection","input":{"path":path,"start_ms":0,"end_ms":1000,"max_frames":6}})).await.unwrap();
        frames+=page["videoRead"]["decodedSelections"].as_u64().unwrap();
        let clip=tool(&turn,&cfg,&json!({"name":"read_video","id":"media","input":{"video_id":page["videoRead"]["videoId"]}})).await.unwrap();
        total+=clip["videoRead"]["bytes"].as_u64().unwrap();
        let mut outgoing=vec![json!({"role":"user","content":[
            {"type":"tool_result","tool_use_id":"selection","content":"selection"},
            {"type":"tool_result","tool_use_id":"media","content":"clip"}]})];
        peak=peak.max(turn.video.lock().unwrap().pending.len());
        attach_results(&turn,&mut outgoing);
        assert_eq!(attempted(&outgoing).len(),7);
        assert!(release(&mut outgoing));
        assert!(turn.video.lock().unwrap().pending.is_empty());
    }
    assert!(total>24*1024*1024 && frames>96);
    assert_eq!(peak,2);
    assert_eq!(turn.video.lock().unwrap().files.len(),retained+17);
    let job=|key:&str|json!({"name":"read_video_frames","id":key,"input":{"path":path,"start_ms":0,"end_ms":1000},
        "mediaCapacity":{"tokens":1792}});
    let (a,b)=(job("race-a"),job("race-b"));
    let (one,two)=tokio::join!(tool(&turn,&cfg,&a),tool(&turn,&cfg,&b));
    assert_ne!(one.is_ok(),two.is_ok());
    let accepted=one.or(two).unwrap();
    assert_eq!(accepted["videoRead"]["samples"][0]["frame"],0);
    assert!(accepted["videoRead"]["cursor"].is_string());
    assert_eq!(turn.video.lock().unwrap().pending.len(),1);
    turn.video.lock().unwrap().pending.clear();
    let retry=tool(&turn,&cfg,&a).await.unwrap();
    assert_eq!(retry["videoRead"]["samples"],accepted["videoRead"]["samples"]);
    let publish = json!({"input":{"pass":false,"message":"","members":[],"attachment_ids":[id]}});
    assert!(model::control(&publish, true, &[], "A", &turn).is_err());
    let mut changed = bytes.clone();
    changed.extend_from_slice(&[0, 0, 0, 8, b'f', b'r', b'e', b'e']);
    std::fs::write(&path, changed).unwrap();
    assert!(authorized(&turn, id).is_err());
    assert_eq!(
        video::rpc(&core, "video.frames", &attached, None)
            .await
            .unwrap()["samples"],
        by_id["samples"]
    );
    relative["input"]["cursor"] = bridge["videoRead"]["cursor"].clone();
    assert!(
        tool(&turn, &ext, &relative)
            .await
            .unwrap_err()
            .message
            .contains("游标")
    );
    std::fs::write(&path, bytes).unwrap();
    outgoing(&turn, &messages).unwrap();
    db(&core)
        .unwrap()
        .execute(
            "UPDATE group_members SET overrides_json=? WHERE group_session_id=? AND id='A'",
            params![
                json!({"toolsSubset":["read_video_frames"]}).to_string(),
                sid
            ],
        )
        .unwrap();
    assert!(outgoing(&turn, &messages).is_err());
    forget(&sid);
}
#[cfg(windows)]
#[tokio::test]
async fn audio_authorization_and_native_budget() {
    let scratch = Scratch::new();
    let mut core = fixture::core(&scratch.0);
    core.program = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let sid = tracked_group(&core);

    let fmt=audio_contract::Format{rate:8000,channels:1,track:0,offset_us:0,layout:"mono".into()};
    let bytes=audio::wave(&audio_contract::Chunk{first:0,format:fmt,samples:(0..8000).map(|i|0.2*(i as f32*std::f32::consts::TAU*440./8000.).sin()).collect()});
    let up = video::rpc(
        &core,
        "video.upload.begin",
        &json!({"groupId":sid,"bytes":bytes.len()}),
        None,
    )
    .await
    .unwrap();
    let id = up["uploadId"].as_str().unwrap();
    video::rpc(
        &core,
        "video.upload.part",
        &json!({"uploadId":id,"part":0,"data":STANDARD.encode(&bytes)}),
        None,
    )
    .await
    .unwrap();
    video::rpc(
        &core,
        "video.upload.finish",
        &json!({"uploadId":id,"filename":"lead.wav"}),
        None,
    )
    .await
    .unwrap();
    let p = json!({"groupId":sid,"videoIds":[id],"clientSendId":"movie"});

    let _=group::handle(&core,"group.send",&p).await;
    let seq=group::handle(&core,"group.send",&p).await.unwrap()["triggerSeq"].as_i64().unwrap();
    let mut turn=work_turn(&core,&sid,"A");
    turn.lease["triggerSeq"]=json!(seq);
    turn.lease["visibilitySeq"]=json!(seq);
    let mut config=store::load_config(&core).unwrap();
    let m=&mut config["providers"]["P"]["models"][0];
    m["modalities"]=json!({"input":["audio","text"]});
    m["native_endpoints"]=json!(["/v1/messages"]);
    std::fs::write(&core.config,config.to_string()).unwrap();
    let cfg=Config::load(&core,&sid,Some("A")).unwrap();
    assert!(direct(&cfg,"read_audio"));
    assert!(note(&turn,&cfg,id).contains("lead.wav"));
    let mut hidden=turn.clone();
    hidden.lease["visibilitySeq"]=json!(0);
    assert!(!note(&hidden,&cfg,id).contains("lead.wav"));
    #[cfg(feature="music")]
    {
      let mut pair=json!({"name":"compare_music","id":"both","input":{"audio_id":id,"other_id":"vid_unknown"}});
      assert!(eligible(&turn,&cfg,&pair).is_err());
      assert!(tool(&turn,&cfg,&pair).await.is_err());
      pair["input"]["other_id"]=json!(id);
      assert!(guard_call(&turn,&cfg,&pair).is_ok());
      let mut hidden=turn.clone();
      hidden.lease["visibilitySeq"]=json!(0);
      assert!(guard_call(&hidden,&cfg,&pair).is_err());
      #[cfg(feature="transcription")]
      for name in ["music_notes","music_parts"]{
        pair["name"]=json!(name);
        assert!(guard_call(&turn,&cfg,&pair).is_ok());
        assert!(guard_call(&hidden,&cfg,&pair).is_err());
        pair["input"]["other_id"]=json!("vid_unknown");
        assert!(tool(&turn,&cfg,&pair).await.is_err());
        pair["input"]["other_id"]=json!(id);
      }
      #[cfg(feature="transcription")]
      {
        db(&core).unwrap().execute("INSERT INTO videos(id,scope,session_id,message_id,author,sha,media,timeline,created_at) SELECT 'vid_right',scope,session_id,message_id,author,sha,media,timeline,created_at FROM videos WHERE id=?",[id]).unwrap();
        db(&core).unwrap().execute("UPDATE messages SET attachments=json_insert(attachments,'$[#]',json_object('id','vid_right')) WHERE id=(SELECT message_id FROM videos WHERE id='vid_right')",[]).unwrap();
        pair["name"]=json!("music_notes");pair["input"]["other_id"]=json!("vid_right");
        let both=tool(&turn,&cfg,&pair).await.unwrap();
        assert_eq!(both["audioRead"]["other"]["audioId"],"vid_right");
        db(&core).unwrap().execute("UPDATE videos SET message_id=NULL WHERE id='vid_right'",[]).unwrap();
        assert!(authorized(&turn,id).is_ok());
        assert!(guard_call(&turn,&cfg,&pair).is_err());
        pair["input"].as_object_mut().unwrap().remove("other_id");
      }
      pair["name"]=json!("music_midi");
      assert!(guard_call(&turn,&cfg,&pair).is_err());
    }
    let mut call=json!({"name":"read_audio","id":"sound","input":{"audio_id":id},"mediaCapacity":{"tokens":32}});
    assert!(tool(&turn,&cfg,&call).await.unwrap_err().message.contains("预算"));
    assert!(turn.video.lock().unwrap().pending.is_empty());
    call["mediaCapacity"]=Value::Null;
    let result=tool(&turn,&cfg,&call).await.unwrap();
    assert_eq!(result["audioRead"]["frames"],8000);
    let mut history=vec![json!({"role":"user","content":[{"type":"tool_result","tool_use_id":"sound","content":result["content"]}]})];
    attach_results(&turn,&mut history);
    let (wire,deliveries)=outgoing_to(&turn,&cfg,&history).unwrap();
    assert!(wire.contains("audio/wav"));
    assert_eq!(deliveries[0]["audioId"],id);
    assert_eq!(fold::budget(&cfg,"",&history,&json!([]),"disabled",0).unwrap()["videoReserveTokens"],1024);
    let mut task=turn.clone();
    task.work_execution=Some("active".into());
    let mut disabled=config.clone();
    disabled["agent_types"]["general"]["tool_overrides"]=json!({"audio_overview":false});
    std::fs::write(&core.config,disabled.to_string()).unwrap();
    assert!(guard_reference(&task,&cfg,"audio_overview",id).unwrap_err().message.contains("权限"));
    std::fs::write(&core.config,config.to_string()).unwrap();
    let mut shadow=turn.clone();
    shadow.sid="unknown".into();
    assert!(authorized(&shadow,id).is_err());
    work::rpc(&core,"group.work.policy",&json!({"groupId":sid,"exemptions":[]})).unwrap();
    assert!(outgoing_to(&turn,&cfg,&history).is_err());
    assert!(release(&mut history));
    let retained=json!(history).to_string();
    assert!(!retained.contains("base64") && retained.contains("startMs") && retained.contains(id));
    #[cfg(any(feature="transcription",feature="editing"))]{
      config["agent_types"]["general"]["tool_overrides"]=json!({"music_midi":true,"audio_edit":true,"audio_export":true});
      std::fs::write(&core.config,config.to_string()).unwrap();
      let cfg=Config::load(&core,&sid,Some("A")).unwrap();
      let call=json!({"name":"music_midi","id":"export","input":{"audio_id":id}});
      assert!(tool(&turn,&cfg,&call).await.is_err());
      let _task=publish_then_claim(&turn,"score","midi");
      turn.work_execution=work::snapshot(&turn).unwrap();
      #[cfg(feature="transcription")]{
      let result=tool(&turn,&cfg,&call).await.unwrap();
      let score=result["audioRead"]["attachmentId"].as_str().unwrap();
      assert!(crate::native::resources::owns(&core,&sid,Some("A"),score));
      assert!(!crate::native::resources::owns(&core,&sid,Some("B"),score));
      assert!(video::load(&core,score,"local",None).is_err());
      assert!(result["audioRead"].get("midi").is_none());
      let reply=model::control(&json!({"input":{"pass":false,"message":"","members":[],"attachment_ids":[score]}}),true,&[],"A",&turn).unwrap();
      let msg=ledger::assistant(&turn,&reply,false,&[]).unwrap();
      assert_eq!(msg["videoIds"],json!([score]));
      assert_eq!(msg["author"],"A");
      let saved=video::load(&core,score,"local",None).unwrap();
      assert!(saved.bytes.starts_with(b"MThd"));
      assert_eq!(saved.info()["mimeType"],"audio/midi");
      assert!(saved.clip(&core,&json!({})).await.is_err());
      assert!(ledger::assistant(&turn,&reply,false,&[]).is_err());
      let local=music::rpc(&core,"music.midi",&json!({"audioId":id}),None).await.unwrap();
      let own=local["attachmentId"].as_str().unwrap();
      assert_ne!(own,score);
      assert_eq!(video::load(&core,own,"local",None).unwrap().bytes,saved.bytes);
      assert!(video::load(&core,own,"device/test",None).is_err());
      assert!(video::load(&core,own,"",Some((&sid,"A",i64::MAX))).is_err());
      assert!(crate::native::audio_outputs::check(&db(&core).unwrap(),own,None,Some("another")).is_err());
      let scores=video::rpc(&core,"video.inspect",&json!({"videoId":id,"includeScores":true}),None).await.unwrap();
      assert_eq!(scores["scores"].as_array().unwrap().len(),1);
      assert_eq!(scores["scores"][0]["attachmentId"],own);
      let draft=vec![own.to_string()];
      let submit=|scope|ledger::accept(&core,&sid,Some("score"),&[],false,None,ledger::Target::Videos(&draft,scope));
      assert!(submit("device/test").is_err());
      let delivered=submit("local").unwrap().unwrap();
      assert!(submit("local").is_err());
      let info=video::rpc(&core,"video.inspect",&json!({"videoId":own,"groupId":sid,"memberId":"A"}),None).await.unwrap();
      assert_eq!(info["messageSeq"],delivered);
      assert_eq!(info["mimeType"],"audio/midi");
      assert!(video::rpc(&core,"video.inspect",&json!({"videoId":own,"groupId":"other"}),None).await.is_err());
      assert!(video::load(&core,own,"",Some((&sid,"A",delivered-1))).is_err());
      assert_eq!(video::load(&core,own,"",Some((&sid,"A",delivered))).unwrap().bytes,saved.bytes);

      }
      #[cfg(feature="editing")]{
        use crate::native::editing;
        let mut free=turn.clone();free.work_execution=None;
        let mut edit=json!({"name":"audio_edit","input":{"audio_id":id,"sources":[{"audioId":id,"first":11,"end":6011}],"plan":{"clips":[{}]}}});
        assert!(tool(&free,&cfg,&edit).await.is_err());
        let info=tool(&turn,&cfg,&edit).await.unwrap()["audioRead"].clone();
        assert_eq!(info["report"]["frames"],6000);
        let mut read=json!({"name":"audio_preview","input":{"audio_id":id,"version":info["version"]}});
        assert_eq!(tool(&turn,&cfg,&read).await.unwrap()["audioRead"]["sha256"],info["sha256"]);
        let req=json!({"audioId":id,"version":info["version"]});
        assert!(editing::rpc(&core,"audio.preview",&req,None).await.is_err());
        read["name"]=json!("audio_export");
        assert!(tool(&free,&cfg,&read).await.is_err());
        let out=tool(&turn,&cfg,&read).await.unwrap();
        let file=out["audioRead"]["attachmentId"].as_str().unwrap();
        let mut prose=Reply{text:format!("![样例](attachment:{file})"),..Default::default()};
        projection::link_images(&turn,&cfg,&mut prose);
        assert!(prose.attachments.is_empty());
        assert!(crate::native::resources::owns(&core,&sid,Some("A"),file));
        assert!(!crate::native::resources::owns(&core,"other",Some("A"),file));
        assert!(video::load(&core,file,"local",None).is_err());
        edit["input"]["sources"][0]["end"]=json!(99999);
        assert!(tool(&turn,&cfg,&edit).await.is_err());
        assert!(tool(&hidden,&cfg,&read).await.is_err());
        let request=json!({"audioId":id,"requestId":"abort","sources":[{"audioId":id,"first":0,"end":4000}],"plan":{"clips":[{}]}});
        let (val,cancelled)=tokio::join!(biased;editing::rpc(&core,"audio.edit",&request,None),editing::rpc(&core,"audio.cancel",&request,None));
        assert_eq!(cancelled.unwrap()["cancelled"],true);assert!(val.is_err());
        let count=| | db(&core).unwrap().query_row("SELECT count(*) FROM audio_versions",[],|r|r.get::<_,i64>(0)).unwrap();
        assert_eq!(count(),1);
        db(&core).unwrap().execute("INSERT INTO videos(id,scope,session_id,message_id,author,sha,media,timeline,created_at) SELECT 'vid_mix',scope,session_id,message_id,author,sha,media,timeline,created_at FROM videos WHERE id=?",[id]).unwrap();
        db(&core).unwrap().execute("UPDATE messages SET attachments=json_insert(attachments,'$[#]',json_object('id','vid_mix')) WHERE id=(SELECT message_id FROM videos WHERE id='vid_mix')",[]).unwrap();
        edit["input"]["sources"]=json!([{"audioId":id,"first":0,"end":1000},{"audioId":"vid_mix","first":2111,"end":6100}]);
        edit["input"]["plan"]=json!({"clips":[{},{"gainDb":-6}]});
        let pair=tool(&turn,&cfg,&edit).await.unwrap();
        let mut other=read.clone();other["input"]["version"]=pair["audioRead"]["version"].clone();
        let exported=tool(&turn,&cfg,&other).await.unwrap();
        let output=exported["audioRead"]["attachmentId"].as_str().unwrap();
        let command=json!({"input":{"pass":false,"message":"","members":[],"attachment_ids":[output,output]}});
        let reply=model::control(&command,true,&[],"A",&turn).unwrap();
        assert_eq!(reply.attachments.len(),1);
        let fake=json!({"input":{"pass":false,"message":"","members":[],"attachment_ids":["mix.wav"]}});
        assert!(model::control(&fake,true,&[],"A",&turn).is_err());
        let revoke=||db(&core).unwrap().execute("UPDATE videos SET message_id=NULL WHERE id='vid_mix'",[]).unwrap();
        revoke();
        assert!(ledger::assistant(&turn,&reply,false,&[]).is_err());
        assert!(model::control(&command,true,&[],"A",&turn).is_err());
        db(&core).unwrap().execute("UPDATE videos SET message_id=(SELECT message_id FROM videos WHERE id=?) WHERE id='vid_mix'",[id]).unwrap();
        let sent=ledger::assistant(&turn,&reply,false,&[]).unwrap();
        assert_eq!(sent["videoIds"],json!([output]));
        assert!(ledger::assistant(&turn,&reply,false,&[]).is_err());
        let wav=video::load(&core,output,"local",None).unwrap();
        assert!(wav.audio_only());
        assert_eq!(video::digest(&wav.bytes),pair["audioRead"]["sha256"]);
        let local_mix=editing::rpc(&core,"audio.edit",&json!({"audioId":output,"sources":[{"audioId":output,"first":0,"end":500}],"plan":{"clips":[{}]}}),None).await.unwrap();
        let local_req=json!({"audioId":output,"version":local_mix["version"]});
        let original=video::rpc(&core,"video.inspect",&json!({"videoId":output}),None).await.unwrap();
        assert_eq!(original["hasMixes"],true);
        let clip=audio::rpc(&core,"audio.preview",&json!({"audioId":output,"startMs":100,"endMs":200}),None).await.unwrap();
        assert_eq!(clip["listen"],format!("[回听](#audio={output}&t=100&track=0&end=200)"));
        assert!(editing::rpc(&core,"audio.preview",&local_req,None).await.unwrap().get("attachmentId").is_none());
        let product=editing::rpc(&core,"audio.export",&local_req,None).await.unwrap();
        let mine=product["attachmentId"].as_str().unwrap();
        let mut page=local_req.clone();page["offset"]=json!(100);
        assert_eq!(editing::rpc(&core,"audio.export",&page,None).await.unwrap()["attachmentId"],mine);
        video::rpc(&core,"video.remove",&json!({"videoId":mine}),None).await.unwrap();
        assert!(video::load(&core,mine,"local",None).is_ok());
        revoke();
        assert!(video::load(&core,output,"local",None).is_err());
        assert!(video::load(&core,mine,"local",None).is_err());
        assert!(video::check_visible(&core,output,&sid,"B",i64::MAX).is_err());
        assert!(authorized(&turn,id).is_ok());
        assert!(tool(&turn,&cfg,&other).await.is_err());
        other["name"]=json!("audio_preview");
        assert!(tool(&turn,&cfg,&other).await.is_err());
        assert!(tool(&turn,&cfg,&edit).await.is_err());
        read["name"]=json!("audio_preview");
        assert!(tool(&turn,&cfg,&read).await.is_ok());
        assert_eq!(count(),3);
        let mut hidden=turn.clone();hidden.lease["visibilitySeq"]=json!(0);
        assert!(tool(&hidden,&cfg,&read).await.is_err());
        use crate::native::chat::{speech,tests::work_call};
        let floor=std::sync::Arc::new(tokio::sync::Mutex::new(()));
        turn.speech=Some(std::sync::Arc::new(speech::Speech::new(floor.clone(),speech::reserve(floor).await,0)));
        let mut give=json!({"input":{"pass":false,"message":"","members":[],"attachment_ids":[file]}});
        assert_eq!(model::control(&give,true,&[],"A",&turn).unwrap().attachments.len(),1);
        work_call(&turn,"fresh",json!({"action":"list"})).unwrap();
        work_call(&turn,"finish-mix",json!({"action":"complete","id":_task["id"]})).unwrap();
        read["name"]=json!("audio_export");
        assert!(tool(&turn,&cfg,&read).await.is_err());
        give["input"]["pass"]=json!(true);
        assert!(model::control(&give,true,&[],"A",&turn).unwrap().attachments.is_empty());
        give["input"]["pass"]=json!(false);
        let ready=model::control(&give,true,&[],"A",&turn).unwrap();
        let done=ledger::assistant(&turn,&ready,false,&[]).unwrap();
        assert_eq!(done["videoIds"],json!([file]));
        let published=video::load(&core,file,"local",None).unwrap();
        assert_ne!(published.index.filename,wav.index.filename);
      }
    }
    forget(&sid);
}

#[tokio::test]
async fn managed_selection_survives_replace_derive_and_split_editor() {
    let s=Scratch::new();
    let core=fixture::core(&s.0);
    let _=tracked_group(&core);
    let call=|method:&'static str,p:Value| {
        let reference=&core;
        async move {store::handle(reference,method,&p).await.unwrap().unwrap()["template"].clone()}
    };
    let create=|name:&str,tools:Value|json!({"name":name,"provider":"P","model":"m","tools":tools,"inputModalities":["text","image"]});
    let blank=call("template.save",create("initial",json!([]))).await;
    assert_eq!(blank["tools"],json!([]));
    let a=call("template.patch",json!({"name":"initial","changes":{"tools":["audio_overview"]}})).await;
    assert_eq!(a["tools"],json!(["audio_overview"]));
    for change in [json!({"tools":null}),json!({"tools":[],"toolOverrides":null})] {
        assert!(store::handle(&core,"template.patch",&json!({"name":"initial","changes":change})).await.unwrap().is_err());
    }
    let b=call("template.derive",json!({"source":"initial","name":"variant","changes":{"tools":["video_overview"]}})).await;
    assert_eq!(b["tools"],json!(["video_overview"]));
    let mut save=create("variant",json!(["read_file","read_audio_section"]));
    save["originalName"]=json!("variant");
    save["toolOverrides"]=json!({"read_audio_section":false,"group_external_read":true});
    assert_eq!(call("template.save",save).await["tools"],json!(["read_file","group_external_read"]));
    let split=call("template.save",json!({"name":"variant","originalName":"variant","provider":"P","model":"m","toolOverrides":{"audio_overview":null}})).await;
    assert_eq!(split["tools"],json!(["read_file","audio_overview","group_external_read"]));
    let stored:Value=serde_json::from_slice(&std::fs::read(&core.config).unwrap()).unwrap();
    assert_eq!(store::resolved_tools(&stored,&stored["agent_types"]["initial"])["tools"],a["tools"]);
    let removed=call("template.patch",json!({"name":"variant","changes":{"tools":[]}})).await;
    assert_eq!(removed["tools"],json!([]));
}

#[tokio::test]
async fn music_compose_midi_is_opt_in_and_requires_active_work_and_local_revision() {
    let scratch = Scratch::new();
    let core = fixture::core(&scratch.0);
    let sid = tracked_group(&core);
    // Default off even when project-level transcription tools are enabled.
    let mut plain = Config::load(&core, &sid, Some("A")).unwrap().template;
    plain["tool_overrides"] = json!({});
    assert_eq!(
        store::resolved_tools(&store::load_config(&core).unwrap(), &plain)["toolStates"]
            ["music_compose_midi"]["defaultEnabled"],
        false
    );
    store::handle(
        &core,
        "template.patch",
        &json!({"name":"general","changes":{"toolOverrides":{"music_compose_midi":true}}}),
    )
    .await
    .unwrap()
    .unwrap();
    let cfg = Config::load(&core, &sid, Some("A")).unwrap();
    assert!(cfg.names.iter().any(|n| n == "music_compose_midi"));
    let mut turn = work_turn(&core, &sid, "A");
    turn.lease["mode"] = json!("owner");
    let score = json!({
        "title": "群曲",
        "bpm": 120,
        "timeSignature": "4/4",
        "tracks": [
            {"name": "旋律", "channel": 0, "program": 0, "events": [
                {"bar": 1, "beat": 1, "durationBeats": 1, "pitch": "C4"},
                {"bar": 2, "beat": 1, "durationBeats": 1, "pitch": "D4"}
            ]},
            {"name": "鼓", "drums": true, "events": [
                {"bar": 1, "beat": 1, "durationBeats": 1, "pitch": "C2", "velocity": 110}
            ]}
        ]
    });
    let call = |id: &str, input: Value| json!({"name":"music_compose_midi","id":id,"input":input});
    let first_call = call("compose-1", json!({"score": score}));
    // No active work: preflight, guard and execution all refuse.
    assert!(preflight(&turn, &cfg, &first_call).is_err());
    assert!(guard_call(&turn, &cfg, &first_call).is_err());
    assert!(tool(&turn, &cfg, &first_call).await.is_err());
    let job = publish_then_claim(&turn, "compose-job", "编曲");
    turn.work_execution = work::snapshot(&turn).unwrap();
    let first = tool(&turn, &cfg, &first_call).await.unwrap();
    assert_eq!(first["ok"], true);
    let id1 = first["audioRead"]["attachmentId"].as_str().unwrap().to_string();
    assert_eq!(first["audioRead"]["source"], "local");
    assert!(first["audioRead"].get("midiBytes").is_none());
    assert!(crate::native::resources::owns(&core, &sid, Some("A"), &id1));
    assert!(!crate::native::resources::owns(&core, &sid, Some("B"), &id1));
    assert!(crate::native::audio_outputs::load_member_midi(&core, &id1, &sid, "B", i64::MAX).is_err());
    let v1 = crate::native::audio_outputs::load_member_midi(&core, &id1, &sid, "A", i64::MAX).unwrap();
    assert_eq!(video::digest(&v1.bytes), first["audioRead"]["sha256"].as_str().unwrap());
    let doc1 = music_transcription::compose::parse_midi(&v1.bytes).unwrap();
    assert_eq!(doc1.tracks.len(), 2);
    assert_eq!(doc1.tracks[1].channel, 9);
    {
        let (origins, owner, execution): (String, String, String) = db(&core)
            .unwrap()
            .query_row(
                "SELECT origins,owner,execution FROM audio_outputs WHERE id=?",
                [&id1],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!(origins, "[]");
        assert_eq!(owner, format!("member/{sid}/A"));
        assert_eq!(Some(execution.as_str()), turn.work_execution.as_deref());
    }
    assert_eq!(
        crate::native::chat::work::proof::artifact("music_compose_midi", &Ok(first.clone())),
        Some(id1.as_str())
    );
    assert_eq!(
        crate::native::chat::work::proof::outcome("music_compose_midi", &Ok(first.clone())),
        "ok"
    );

    // Another member's private draft is not a valid base.
    let id_b = format!("vid_{}", crate::native::new_id());
    {
        let conn = db(&core).unwrap();
        let bytes = &v1.bytes;
        let index = video::Index {
            filename: Some("B私有.mid".into()),
            width: 0,
            height: 0,
            audio: false,
            end: v1.index.end,
            pts: vec![],
        };
        conn.execute(
            "INSERT INTO videos(id,scope,draft_group,session_id,author,sha,media,timeline,created_at) VALUES(?1,?2,?3,?3,'B',?4,?5,?6,1)",
            params![id_b, format!("member/{sid}/B"), sid, video::digest(bytes), bytes, serde_json::to_string(&index).unwrap()],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO audio_outputs(id,sid,owner,execution,version,mime,origins,sha,bytes) VALUES(?1,?2,?3,'exec-b','v-b','audio/midi','[]',?4,?5)",
            params![id_b, sid, format!("member/{sid}/B"), video::digest(bytes), bytes.len()],
        )
        .unwrap();
    }
    let patch = json!([{
        "name": "旋律", "fromBar": 2, "toBar": 2,
        "events": [{"bar": 2, "beat": 1, "durationBeats": 2, "pitch": "E4", "velocity": 100}]
    }]);
    let other_base = call("compose-b", json!({"baseMidiId": id_b, "patchTracks": patch}));
    assert!(preflight(&turn, &cfg, &other_base).is_err());
    assert!(tool(&turn, &cfg, &other_base).await.is_err());
    let before = db(&core)
        .unwrap()
        .query_row("SELECT count(*) FROM videos", [], |r| r.get::<_, i64>(0))
        .unwrap();

    // Revise the member's own unshared private draft.
    let second = tool(
        &turn,
        &cfg,
        &call("compose-2", json!({"baseMidiId": id1, "patchTracks": patch})),
    )
    .await
    .unwrap();
    let id2 = second["audioRead"]["attachmentId"].as_str().unwrap().to_string();
    assert_ne!(id2, id1);
    assert_eq!(second["audioRead"]["baseMidiId"], id1.as_str());
    assert_eq!(
        db(&core).unwrap().query_row("SELECT count(*) FROM videos", [], |r| r.get::<_, i64>(0)).unwrap(),
        before + 1
    );
    let v2 = crate::native::audio_outputs::load_member_midi(&core, &id2, &sid, "A", i64::MAX).unwrap();
    let doc2 = music_transcription::compose::parse_midi(&v2.bytes).unwrap();
    assert_eq!(doc2.tracks[0].notes.iter().map(|n| n.pitch).collect::<Vec<_>>(), vec![60, 64]);
    assert_eq!(doc2.tracks[0].notes[1].end_tick - doc2.tracks[0].notes[1].start_tick, 960);
    assert_eq!(doc2.tracks[1].notes, doc1.tracks[1].notes);
    {
        let origins: String = db(&core)
            .unwrap()
            .query_row("SELECT origins FROM audio_outputs WHERE id=?", [&id2], |r| r.get(0))
            .unwrap();
        assert_eq!(
            origins,
            json!([{"audioId": id1, "sha256": first["audioRead"]["sha256"]}]).to_string()
        );
    }
    assert!(crate::native::audio_outputs::load_member_midi(&core, &id2, &sid, "B", i64::MAX).is_err());

    // Share the revised artifact via the normal reply attachment path. Other
    // members can now read the public output even though its origin was A's
    // unshared private draft.
    let reply = model::control(
        &json!({"input":{"pass":false,"message":"","members":[],"attachment_ids":[id2]}}),
        true,
        &[],
        "A",
        &turn,
    )
    .unwrap();
    let message = ledger::assistant(&turn, &reply, false, &[]).unwrap();
    assert_eq!(message["videoIds"], json!([id2]));
    let seq = message["seq"].as_i64().unwrap();
    let shared_b = crate::native::audio_outputs::load_member_midi(&core, &id2, &sid, "B", seq).unwrap();
    assert_eq!(shared_b.bytes, v2.bytes);
    assert!(crate::native::audio_outputs::load_member_midi(&core, &id2, &sid, "B", seq - 1).is_err());
    assert!(crate::native::audio_outputs::load_member_midi(&core, &id1, &sid, "B", seq).is_err());
    let _visible = video::load(&core, &id2, "local", None).unwrap();
    assert_eq!(_visible.info()["mimeType"], "audio/midi");

    // Member B can now revise the public base (claiming owner-published work).
    let cfg_b = Config::load(&core, &sid, Some("B")).unwrap();
    let mut b = work_turn(&core, &sid, "B");
    let open = work_call(&turn, "publish-b", publish_input("基于群内公开版修订")).unwrap();
    let b_job = work_call(
        &b,
        "claim-b",
        json!({"action":"claim","id":open[0]["id"]}),
    )
    .unwrap();
    b.work_execution = work::snapshot(&b).unwrap();
    let third = tool(
        &b,
        &cfg_b,
        &call("compose-b2", json!({"baseMidiId": id2, "patchTracks": [{"name":"鼓","fromBar":1,"toBar":1,"events":[{"bar":1,"beat":1,"durationBeats":1,"pitch":38}]}]})),
    )
    .await
    .unwrap();
    let id3 = third["audioRead"]["attachmentId"].as_str().unwrap().to_string();
    assert!(crate::native::resources::owns(&core, &sid, Some("B"), &id3));
    assert!(!crate::native::resources::owns(&core, &sid, Some("A"), &id3));
    let v3 = crate::native::audio_outputs::load_member_midi(&core, &id3, &sid, "B", i64::MAX).unwrap();
    let doc3 = music_transcription::compose::parse_midi(&v3.bytes).unwrap();
    assert_eq!(doc3.tracks[0].notes, doc2.tracks[0].notes);
    assert_eq!(doc3.tracks[1].notes[0].pitch, 38);
    // B's private revision is not a valid base for A.
    assert!(preflight(
        &turn,
        &cfg,
        &call("compose-a2", json!({"baseMidiId": id3, "patchTracks": patch}))
    )
    .is_err());
    assert!(tool(
        &turn,
        &cfg,
        &call("compose-a2", json!({"baseMidiId": id3, "patchTracks": patch}))
    )
    .await
    .is_err());
    let _ = (job, b_job);
    turn.finish();
    b.finish();
    forget(&sid);
}

