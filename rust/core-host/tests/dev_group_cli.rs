//! Subprocess OS exit-code contract for `dev-group delegate-wait`, `wait`, and `resume`
//! timeout handling on Windows (using an isolated temporary credential cleaned via RAII Drop).
#![cfg(windows)]

use base64::{Engine, engine::general_purpose::STANDARD};
use futures_util::{SinkExt, StreamExt};
use hmac::{Hmac, Mac};
use serde_json::{Value, json};
use sha2::Sha256;
use std::process::Stdio;
use tokio::{net::TcpListener, process::Command};
use tokio_tungstenite::{accept_async, tungstenite::Message};
use windows_sys::Win32::Security::Credentials::{
    CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredDeleteW, CredWriteW,
};

struct TempCallerCred {
    caller_id: String,
    target_utf16: Vec<u16>,
    key: [u8; 32],
}

impl TempCallerCred {
    fn create() -> Self {
        let caller_id = uuid::Uuid::new_v4().to_string();
        let mut target_utf16: Vec<u16> = format!("AliasAgent/test/participant/{caller_id}\0")
            .encode_utf16()
            .collect();
        let mut key = rand::random::<[u8; 32]>();
        let cred = CREDENTIALW {
            Type: CRED_TYPE_GENERIC,
            TargetName: target_utf16.as_mut_ptr(),
            CredentialBlobSize: 32,
            CredentialBlob: key.as_mut_ptr(),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            ..Default::default()
        };
        assert_ne!(unsafe { CredWriteW(&cred, 0) }, 0, "CredWriteW failed");
        Self {
            caller_id,
            target_utf16,
            key,
        }
    }

    fn verify(&self, nonce: &str, action: &str, params: &Value, proof: &str) -> bool {
        let Ok(raw) = STANDARD.decode(proof) else {
            return false;
        };
        let mut tag = Hmac::<Sha256>::new_from_slice(&self.key).unwrap();
        tag.update(
            json!([
                "aliasagent.participant.v1",
                "test",
                self.caller_id,
                nonce,
                action,
                params
            ])
            .to_string()
            .as_bytes(),
        );
        tag.verify_slice(&raw).is_ok()
    }
}

impl Drop for TempCallerCred {
    fn drop(&mut self) {
        unsafe {
            CredDeleteW(self.target_utf16.as_ptr(), CRED_TYPE_GENERIC, 0);
        }
    }
}

#[tokio::test]
async fn dev_group_wait_commands_exit_5_on_timeout_without_stderr_progress_when_non_tty() {
    let cred = TempCallerCred::create();
    let caller_id = cred.caller_id.clone();
    let key_copy = cred.key;

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();

    let server = tokio::spawn(async move {
        fn verify_proof(
            key: &[u8; 32],
            cid: &str,
            nonce: &str,
            action: &str,
            params: &Value,
            proof: &str,
        ) -> bool {
            let Ok(raw) = STANDARD.decode(proof) else {
                return false;
            };
            let mut tag = Hmac::<Sha256>::new_from_slice(key).unwrap();
            tag.update(
                json!([
                    "aliasagent.participant.v1",
                    "test",
                    cid,
                    nonce,
                    action,
                    params
                ])
                .to_string()
                .as_bytes(),
            );
            tag.verify_slice(&raw).is_ok()
        }
        loop {
            let Ok((tcp, _)) = listener.accept().await else {
                break;
            };
            let cid = caller_id.clone();
            tokio::spawn(async move {
                let Ok(mut ws) = accept_async(tcp).await else {
                    return;
                };
                let mut active_nonce = String::new();
                while let Some(Ok(Message::Text(raw))) = ws.next().await {
                    let req: Value = serde_json::from_str(&raw).unwrap();
                    let mut reply = json!({"jsonrpc": "2.0", "id": req["id"]});
                    match req["method"].as_str().unwrap_or("") {
                        "core.ping" => {
                            reply["result"] = json!({
                                "ok": true,
                                "service": "alias-agent-headless-core",
                                "protocolVersion": 1,
                                "profile": "test"
                            });
                        }
                        "group.list" => {
                            reply["result"] = json!({
                                "groups": [{
                                    "id": "G-timeout",
                                    "title": "Timeout Test Group",
                                    "workspace": "E:\\Projects\\AliasAgent",
                                    "externalParticipants": [{
                                        "id": "part-1",
                                        "callerId": cid,
                                        "delegate": true,
                                        "revokedAt": null
                                    }]
                                }]
                            });
                        }
                        "group.chain" => {
                            // Non-running resumable state (mirrors tests.rs:2108-2128)
                            reply["result"] = json!({
                                "status": "failed",
                                "rounds": 2,
                                "triggerSeq": 10,
                                "stopReason": "error",
                                "error": "prior step failed",
                                "runningMemberIds": [],
                                "runningSteps": [],
                                "backgroundJobs": [],
                                "steps": []
                            });
                        }
                        "group.work.list" => {
                            reply["result"] = json!({
                                "work": [
                                    {"id": "W-1", "title": "Continue work", "state": "open", "runner": null, "updatedAt": 1}
                                ],
                                "pendingDirectOperations": []
                            });
                        }
                        "group.task.get" => {
                            reply["result"] = json!({
                                "groupId": "G-timeout",
                                "status": "failed",
                                "steps": [],
                                "publicMessages": []
                            });
                        }
                        "participant.hello" => {
                            active_nonce = "nonce-dev-group-cli-test".to_owned();
                            reply["result"] = json!({"profile": "test", "challenge": active_nonce});
                        }
                        "participant.invoke" => {
                            let p = &req["params"];
                            let action = p["action"].as_str().unwrap_or("");
                            let params = &p["input"];
                            let proof = p["proof"].as_str().unwrap_or("");
                            assert!(
                                verify_proof(&key_copy, &cid, &active_nonce, action, params, proof),
                                "participant proof verification failed for {action}"
                            );
                            match action {
                                "delegate" => {
                                    reply["result"] = json!({
                                        "requestId": "srv-req-running",
                                        "clientRequestId": params["clientRequestId"],
                                        "status": "accepted"
                                    });
                                }
                                "receipt" => {
                                    reply["result"] = json!({
                                        "groupId": "G-timeout",
                                        "clientRequestId": params.get("clientRequestId").cloned().unwrap_or(json!("cli-req-1")),
                                        "requestId": "srv-req-running",
                                        "clientSendId": "send-running-1",
                                        "status": "running"
                                    });
                                }
                                "events" => {
                                    tokio::time::sleep(std::time::Duration::from_millis(250)).await;
                                    reply["result"] = json!({
                                        "events": [],
                                        "cursor": "part-1:0"
                                    });
                                }
                                other => panic!("unexpected participant action {other}"),
                            }
                        }
                        other => panic!("unexpected method {other}"),
                    }
                    let _ = ws.send(Message::Text(reply.to_string().into())).await;
                }
            });
        }
    });

    let run_cli = |extra: &[&str]| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_aliasagent"));
        cmd.env_remove("ALIASAGENT_DATA_ROOT")
            .env_remove("ALIASAGENT_PROFILE")
            .env_remove("ALIASAGENT_CALLER")
            .args(["--profile", "test", "--port", &port.to_string()])
            .args(extra)
            .stdin(Stdio::null())
            .kill_on_drop(true);
        cmd
    };

    // 1. dev-group delegate-wait -> exit code 5, timedOut=true, no stderr progress notice
    let out1 = tokio::time::timeout(
        std::time::Duration::from_secs(10),
        run_cli(&[
            "dev-group",
            "delegate-wait",
            "--group",
            "G-timeout",
            "--caller-id",
            &cred.caller_id,
            "--text",
            "run test task",
            "--timeout-ms",
            "600",
        ])
        .output(),
    )
    .await
    .unwrap()
    .unwrap();
    let stderr1 = String::from_utf8_lossy(&out1.stderr);
    assert_eq!(out1.status.code(), Some(5), "delegate-wait stderr={stderr1}");
    assert!(!stderr1.contains("正在等待"), "non-tty stderr must be quiet: {stderr1}");
    let json1: Value = serde_json::from_slice(&out1.stdout).unwrap();
    assert_eq!(json1["timedOut"], true);
    assert_eq!(json1["status"], "running");

    // 2. dev-group wait -> exit code 5, timedOut=true, no stderr progress notice
    let out2 = tokio::time::timeout(
        std::time::Duration::from_secs(10),
        run_cli(&[
            "dev-group",
            "wait",
            "--group",
            "G-timeout",
            "--caller-id",
            &cred.caller_id,
            "--request-id",
            "cli-req-1",
            "--timeout-ms",
            "600",
        ])
        .output(),
    )
    .await
    .unwrap()
    .unwrap();
    let stderr2 = String::from_utf8_lossy(&out2.stderr);
    assert_eq!(out2.status.code(), Some(5), "wait stderr={stderr2}");
    assert!(!stderr2.contains("正在等待"), "non-tty stderr must be quiet: {stderr2}");
    let json2: Value = serde_json::from_slice(&out2.stdout).unwrap();
    assert_eq!(json2["timedOut"], true);

    // 3. dev-group resume (from resumable failed state, new delegation stays running) -> exit code 5
    let out3 = tokio::time::timeout(
        std::time::Duration::from_secs(10),
        run_cli(&[
            "dev-group",
            "resume",
            "--group",
            "G-timeout",
            "--caller-id",
            &cred.caller_id,
            "--timeout-ms",
            "600",
        ])
        .output(),
    )
    .await
    .unwrap()
    .unwrap();
    let stderr3 = String::from_utf8_lossy(&out3.stderr);
    assert_eq!(out3.status.code(), Some(5), "resume stderr={stderr3}");
    assert!(!stderr3.contains("正在等待"), "non-tty stderr must be quiet: {stderr3}");
    let json3: Value = serde_json::from_slice(&out3.stdout).unwrap();
    assert_eq!(json3["timedOut"], true);

    server.abort();
    // Silence unused helper warning
    let _ = cred.verify("n", "a", &json!({}), "");
}
