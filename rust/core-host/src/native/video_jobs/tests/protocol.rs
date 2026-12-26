use super::*;
use axum::{
    Router,
    http::StatusCode,
    routing::{get, post},
};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering::SeqCst},
};

#[tokio::test]
async fn counted_submits_and_recovery_from_corrupt_download() {
    let (mut core, root) = setup();
    core.program = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let movie = video::tests::movie(&core.program);
    let submits = Arc::new(AtomicUsize::new(0));
    let reads = Arc::new(AtomicUsize::new(0));
    let calls = submits.clone();
    let downloads = reads.clone();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let url = format!("{base}/v1/videos/video_test.1.key/content");
    let app=Router::new().route("/mcp/magpie/image",post(move |body:String|{
        let count=calls.clone();
        let url=url.clone();
        async move{
            let body:Value=serde_json::from_str(&body).unwrap();
            let params=&body["params"];
            let result=if body["method"]=="tools/list"{
                json!({"tools":[
                    {"name":"generate_video","inputSchema":{"type":"object","required":["prompt"],"properties":{"prompt":{"type":"string"},"model":{"type":"string","enum":["p/video-1"]}}}},
                    {"name":"generation_result","inputSchema":{"type":"object","properties":{"id":{"type":"string"}}}}
                ]})
            }else if params["name"]=="generate_video"{
                assert_eq!(params["arguments"]["model"],"p/video-1");
                if count.fetch_add(1,SeqCst)>0{return (StatusCode::GATEWAY_TIMEOUT,String::new())}
                json!({"_meta":{"usemagpie.ai/pending":"video_test.1.key"}})
            }else{
                assert_eq!(params["name"],"generation_result");
                assert_eq!(params["arguments"]["id"],"video_test.1.key");
                json!({"_meta":{"usemagpie.ai/files":[{"url":url}]}})
            };
            (StatusCode::OK,json!({"jsonrpc":"2.0","id":body["id"],"result":result}).to_string())
        }
    })).route("/v1/videos/video_test.1.key/content",get(move ||{
        let bytes=movie.clone();
        let n=downloads.fetch_add(1,SeqCst);
        async move{match n{
            0=>(StatusCode::PARTIAL_CONTENT,bytes[..16].to_vec()),
            1=>(StatusCode::OK,bytes[..16].to_vec()),
            _=>(StatusCode::OK,bytes)
        }}
    }));
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let provider = json!({"provider_id":"P","base_url":base,"api_key":"local-test","video_models":["p/video-1"]});
    let discovered = discover(&provider).await.unwrap();
    assert_eq!(discovered["video_models"], json!(["p/video-1"]));
    assert_eq!(discovered["video_generation"], false);
    let cfg = json!({"providers":{"p":provider},"video_generation_default":{"provider_id":"P","model":"p/video-1","source":"catalog"}});
    fs::write(&core.config, cfg.to_string()).unwrap();
    conn(&core)
        .unwrap()
        .execute(
            "INSERT INTO group_work(id,sid,title,publisher,state,runner,execution,updated)
        VALUES('work','g1','sea','m1','active','m1','original-grant',1)",
            [],
        )
        .unwrap();
    conn(&core).unwrap().execute("INSERT INTO work_grants(execution,work,member,scope,started_at) VALUES('original-grant','work','m1','original',1)",[]).unwrap();
    let t = json!({"_requestId":"original","_videoExecution":"original-grant"});
    let input = json!({"prompt":"sea"});
    for bad in [
        json!({"image_id":"img_foreign","prompt":"sea"}),
        json!({"prompt":"sea","model":"p/video-1"}),
    ] {
        assert_eq!(
            generate(&core, "g1", "m1", &t, "call", &bad, || true)
                .await
                .unwrap()["ok"],
            false
        );
    }
    assert_eq!(
        generate(&core, "g1", "m1", &t, "call", &input, || false)
            .await
            .unwrap()["ok"],
        false
    );
    assert_eq!(
        generate(&core, "g1", "m1", &json!({}), "call", &input, || true)
            .await
            .unwrap()["ok"],
        false
    );
    let mut fixed = t.clone();
    fixed["video_generation_model"] = json!({"provider_id":"P","model":"","source":"default"});
    assert_eq!(
        generate(&core, "g1", "m1", &fixed, "call", &input, || true)
            .await
            .unwrap()["ok"],
        false
    );
    conn(&core).unwrap().execute_batch("CREATE TRIGGER refuse BEFORE INSERT ON video_jobs BEGIN SELECT RAISE(FAIL,'full'); END;").unwrap();
    let request = |id| generate(&core, "g1", "m1", &t, id, &input, || true);
    assert!(request("failed-write").await.is_err());
    conn(&core)
        .unwrap()
        .execute_batch("DROP TRIGGER refuse")
        .unwrap();
    assert_eq!(submits.load(SeqCst), 0);
    let (a, b) = tokio::join!(request("call1"), request("call2"));
    let (a, b) = (a.unwrap(), b.unwrap());
    assert_eq!(a["job_id"], b["job_id"]);
    assert_eq!(submits.load(SeqCst), 1);
    let id = a["job_id"].as_str().unwrap();
    assert_eq!(lookup(&core, id).unwrap()["status"], ACCEPTED);
    let args = json!({"jobId":id,"groupId":"g1"});
    let wrong = json!({"job_id":id});
    for name in ["video_status", "video_cancel"] {
        assert_eq!(
            tool(&core, "g1", Some("m2"), &t, "id", name, &wrong)
                .await
                .unwrap()["ok"],
            false
        );
    }
    assert!(
        manage(
            &core,
            "videoGeneration.get",
            &json!({"jobId":id,"groupId":"other"})
        )
        .await
        .is_err()
    );
    let bound = AtomicUsize::new(0);
    let original = lookup(&core, id).unwrap();
    let denied = poll_once(&core, &original, || bound.fetch_add(1, SeqCst) == 0).await;
    assert!(denied.is_err());
    assert_eq!(reads.load(SeqCst), 0);
    assert_eq!(lookup(&core, id).unwrap()["status"], RETRIEVAL_FAILED);
    let (cancel, result) = tokio::join!(
        manage(&core, "videoGeneration.cancel", &args),
        manage(&core, "videoGeneration.resume", &args)
    );
    assert_ne!(cancel.unwrap()["job"]["status"], CANCELLED);
    assert_eq!(result.unwrap()["job"]["status"], RETRIEVAL_FAILED);
    recover(&core).unwrap();
    let retry = || manage(&core, "videoGeneration.resume", &args);
    assert_eq!(retry().await.unwrap()["job"]["status"], RETRIEVAL_FAILED);
    let done = retry().await.unwrap();
    assert_eq!(done["job"]["status"], READY, "{done}");
    assert!(!done.to_string().contains("local-test"));
    let video = done["job"]["video"].as_str().unwrap();
    assert!(resources::owns(&core, "g1", Some("m1"), video));
    assert!(!resources::owns(&core, "g1", Some("m2"), video));
    assert!(!resources::owns(&core, "g2", Some("m1"), video));
    let info = json!({"videoId":video});
    assert!(
        video::rpc(&core, "video.inspect", &info, None)
            .await
            .is_ok()
    );
    assert!(
        video::rpc(&core, "video.inspect", &info, Some("phone"))
            .await
            .is_err()
    );
    assert!(video::load(&core, video, "", Some(("g1", "m2", 999))).is_err());
    assert!(!notify_once(&core, &done["job"], "ready").unwrap());
    assert!(retry().await.is_err());
    assert_eq!(reads.load(SeqCst), 3);
    assert_eq!(request("call3").await.unwrap()["video_id"], video);
    assert_eq!(submits.load(SeqCst), 1);
    let granted = tool(&core, "g1", Some("m1"), &t, "id", "video_status", &wrong)
        .await
        .unwrap();
    assert_eq!(granted["video_id"], video);
    for state in ["submitted", "done", "failed"] {
        conn(&core)
            .unwrap()
            .execute("UPDATE group_work SET state=? WHERE id='work'", [state])
            .unwrap();
        assert_eq!(
            resources::owns(&core, "g1", Some("m1"), video),
            state != "failed"
        );
    }
    conn(&core)
        .unwrap()
        .execute(
            "UPDATE group_work SET state='active',execution='new-grant' WHERE id='work'",
            [],
        )
        .unwrap();
    assert!(!resources::owns(&core, "g1", Some("m1"), video));
    assert!(
        video::rpc(&core, "video.inspect", &info, None)
            .await
            .is_ok()
    );
    let new = json!({"_requestId":"next","_videoExecution":"new-grant"});
    for name in ["video_status", "video_cancel"] {
        let stale = tool(&core, "g1", Some("m1"), &new, "id", name, &wrong)
            .await
            .unwrap();
        assert_eq!(stale["ok"], false);
        assert!(!stale.to_string().contains(video));
    }
    for id in ["next-1", "next-2"] {
        let response = generate(&core, "g1", "m1", &new, id, &input, || true)
            .await
            .unwrap();
        assert_eq!(response["status"], UNKNOWN);
        recover(&core).unwrap();
    }
    assert_eq!(submits.load(SeqCst), 2);
    server.abort();
    let _ = server.await;
    let offline = generate(&core, "g1", "m1", &new, "offline", &input, || true)
        .await
        .unwrap();
    assert_eq!(offline["status"], UNKNOWN);
    let mut changed = provider.clone();
    changed["base_url"] = json!(format!("{base}/tenant/v1"));
    assert!(discover(&changed).await.is_err());
    drop(core);
    fs::remove_dir_all(root).unwrap();
}
