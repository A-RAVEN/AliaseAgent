use super::*;

#[test]
fn acp_request_direction_missing_and_late_sessions() {
    let mut wire = Wire::default();
    let open = json!({"method":"session/resume","params":{"sessionId":"old"},"id":1});
    wire.encode(&open).unwrap();
    wire.observe(&json!({"method":"session/request_permission","id":1}));
    assert!(wire.open.is_some());
    let cancelled = json!({"id":1,"result":{"outcome":{"outcome":"cancelled"}}});
    wire.encode(&cancelled).unwrap();
    assert!(wire.encode(&cancelled).is_err());
    wire.observe(&json!({"id":1,"error":{"code":-32002}}));
    wire.encode(&json!({"id":2,"method":"session/new"}))
        .unwrap();
    wire.observe(&json!({"id":1,"result":{"sessionId":"old"}}));
    assert!(wire.session.is_none());
    wire.observe(&json!({"id":2,"result":{"sessionId":"fresh"}}));
    for method in ["session/prompt", "session/cancel", "session/close"] {
        assert!(
            wire.encode(&json!({"method":method,"params":{"sessionId":"old"}}))
                .is_err()
        );
        assert!(
            wire.encode(&json!({"method":method,"params":{"sessionId":"fresh"}}))
                .is_ok()
        );
    }
}

#[cfg(windows)]
#[tokio::test]
async fn acp_host_pipes_cancel_and_reap() {
    use crate::{
        execution::{Context, Executions},
        pipe::HostFrame,
    };
    use std::env;
    let path_dirs: Vec<_> = env::split_paths(&env::var_os("PATH").unwrap()).collect();
    let pwsh = ["pwsh.exe", "powershell.exe"]
        .into_iter()
        .find_map(|exe| path_dirs.iter().map(|p| p.join(exe)).find(|p| p.is_file()))
        .expect("pwsh.exe or powershell.exe must be on PATH");
    let (tx, mut rx) = tokio::sync::mpsc::channel(16);
    let mut service = Executions::new(Some(Context::for_test("test")), tx);
    let mut send = |action: &str, payload: Value| {
        service
            .command("test".into(), "1".into(), action.into(), payload)
            .unwrap()
    };
    let vars: BTreeMap<_, _> = env::vars()
        .filter(|(k, _)| {
            matches!(
                k.to_ascii_uppercase().as_str(),
                "TEMP" | "TMP" | "SYSTEMROOT" | "PATH" | "WINDIR" | "PSMODULEPATH"
            )
        })
        .collect();
    send(
        "start",
        json!({"operation":"antigravity.acp","arguments":{"executable":pwsh,"workspace":env::temp_dir(),"arguments":["acp","fixture"],"environment":vars,"shutdownTimeoutMs":1500}}),
    );
    let mut kinds = vec![];
    for expected in [
        "started", "message", "message", "message", "message", "message", "message", "exit", "complete",
    ] {
        let frame = timeout(Duration::from_secs(20), rx.recv())
            .await
            .unwrap()
            .unwrap();
        let HostFrame::ExecutionEvent {
            event, sequence, ..
        } = frame
        else {
            panic!()
        };
        assert_eq!(event["kind"], expected, "{event}");
        assert!(!event.to_string().contains("private-stderr-marker"));
        send("ack", json!({"sequence":sequence}));
        kinds.push(expected);
        let m = &event["message"];
        let message = match kinds.len() {
            1 => json!({"method":"initialize","id":1}),
            2 => {
                assert_eq!(m["result"]["protocolVersion"], 1);
                json!({"method":"session/load","id":2,"params":{"sessionId":"missing"}})
            }
            3 => {
                assert_eq!(m["error"]["code"], -32002);
                json!({"method":"session/new","id":3})
            }
            4 => json!({"method":"session/prompt","id":4,"params":{"sessionId":"live"}}),
            5 => {
                assert_eq!(m["method"], "session/request_permission");
                json!({"method":"session/cancel","params":{"sessionId":"live"}})
            }
            6 => {
                assert_eq!(m["result"]["stopReason"], "cancelled");
                send("closeInput", json!({}));
                continue;
            }
            7 => {
                assert_eq!(m["method"], "session/update");
                assert_eq!(m["params"]["update"]["content"]["text"],"closing");
                continue;
            }
            _ => continue,
        };
        send("write", json!({"message":message}));
    }
}
