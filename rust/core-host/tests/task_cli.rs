//! Wire contract for a receipt race, durable failure and an older endpoint.
//! The local stub never starts a core, modifies a profile or accepts a write.
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::{collections::HashMap, process::Stdio};
use tokio::{net::TcpListener, process::Command};
use tokio_tungstenite::{accept_async, tungstenite::Message};

async fn invoke(port: u16, op: &str, id: &str, code: i32) -> Value {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_aliasagent"));
    cmd.env_remove("ALIASAGENT_DATA_ROOT")
        .env_remove("ALIASAGENT_PROFILE")
        .args([
            "--profile",
            "test",
            "--port",
            &port.to_string(),
            "task",
            op,
            "--group",
            "G",
            "--send-id",
            id,
        ])
        .stdin(Stdio::null())
        .kill_on_drop(true);
    if op == "wait" {
        cmd.args(["--timeout", if code == 5 { "1" } else { "8" }]);
    }
    let out = tokio::time::timeout(std::time::Duration::from_secs(12), cmd.output())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(code),
        "{id}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(if code == 4 { &out.stderr } else { &out.stdout }).unwrap()
}

#[tokio::test]
async fn task_cli_polls_only_status_and_preserves_resume_key_and_partial_deliveries() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(async move {
        let mut reads: HashMap<String, usize> = HashMap::new();
        loop {
            let (tcp, _) = listener.accept().await.unwrap();
            let mut ws = accept_async(tcp).await.unwrap();
            while let Some(Ok(Message::Text(raw))) = ws.next().await {
                let req: Value = serde_json::from_str(&raw).unwrap();
                let mut reply = json!({"jsonrpc":"2.0","id":req["id"]});
                match req["method"].as_str().unwrap() {
                    "core.ping" => {
                        reply["result"] = json!({"ok":true,"service":"alias-agent-headless-core","protocolVersion":1,"profile":"test"})
                    }
                    "group.task.get" => {
                        assert_eq!(req["params"]["groupId"], "G");
                        let key = req["params"]["clientSendId"].as_str().unwrap();
                        let n = reads.entry(key.to_owned()).or_default();
                        *n += 1;
                        if key == "old-core" {
                            reply["error"] = json!({"code":-32601,"message":"Method not found"});
                            ws.send(Message::Text(reply.to_string().into()))
                                .await
                                .unwrap();
                            return reads;
                        }
                        let status = match key {
                            "late" if *n < 3 => "unknown",
                            "late" => "completed",
                            s => s,
                        };
                        reply["result"] = json!({"groupId":"G","clientSendId":key,"status":status,
                            "publicMessages":[{"content":"甲已交付"}]});
                    }
                    other => panic!("unexpected call {other}"),
                }
                ws.send(Message::Text(reply.to_string().into()))
                    .await
                    .unwrap();
            }
        }
    });
    assert_eq!(invoke(port, "status", "late", 0).await["status"], "unknown");
    assert_eq!(invoke(port, "wait", "late", 0).await["status"], "completed");
    let expired = invoke(port, "wait", "unknown", 5).await;
    assert_eq!(expired["timedOut"], true);
    assert_eq!(expired["groupId"], "G");
    assert_eq!(expired["clientSendId"], "unknown");
    for status in [
        "failed",
        "superseded",
        "cancelled",
        "interrupted",
        "indeterminate",
    ] {
        let task = invoke(port, "wait", status, 6).await;
        assert_eq!(task["status"], status);
        assert_eq!(task["publicMessages"][0]["content"], "甲已交付");
    }
    assert_eq!(
        invoke(port, "wait", "old-core", 4).await["error"]["method"],
        "group.task.get"
    );
    let reads = server.await.unwrap();
    assert_eq!(reads["late"], 3);
    assert!(reads["unknown"] > 0);
}
