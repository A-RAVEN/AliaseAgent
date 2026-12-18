//! A live query is scoped to a single attached socket. Never retain drafts.
use super::*;
use tokio::sync::oneshot;

#[derive(Default)]
pub(super) struct Window {
    query: Option<(String, oneshot::Sender<Value>)>,
    #[cfg(feature = "mobile-fixture")]
    pub(super) drop_ping: bool,
}

pub(super) fn is_editor(p: &Value) -> bool {
    matches!(
        p["target"].as_str(),
        Some("templateEditor" | "groupCreate" | "groupInvite" | "groupComposer" | "codexAccount")
    )
}

fn validate(core: &Core, method: &str, p: &Value) -> Result<(), RpcError> {
    let invalid = || RpcError::invalid("无效的编辑器、字段或参数");
    let target = p["target"].as_str().ok_or_else(invalid)?;
    let fields: &[&str] = match target {
        "templateEditor" => &[
            "name",
            "model",
            "systemPrompt",
            "maxContextTokens",
            "toolSearch",
            "lastTool",
            "memoryStyle",
        ],
        "groupCreate" => &["ownerName", "commonNotes"],
        "codexAccount" => &[],
        "groupInvite" => &["name", "template"],
        "groupComposer" => &["message"],
        _ => return Err(invalid()),
    };
    let focus = p.get("focus");
    if focus
        .is_some_and(|f| method != "workspace.show" || !fields.contains(&f.as_str().unwrap_or("")))
        || p.as_object().ok_or_else(invalid)?.len()
            != 1 + usize::from(!matches!(target, "groupCreate" | "codexAccount")) + usize::from(focus.is_some())
    {
        return Err(invalid());
    }
    if matches!(target, "groupCreate" | "codexAccount") {
        return Ok(());
    }
    let id = p["id"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(invalid)?;
    if target == "templateEditor" {
        store::load_template(core, id)?;
    } else if !core.db.lock().unwrap().query_row(
        "SELECT EXISTS(SELECT 1 FROM sessions WHERE id=?1 AND kind='group' AND parent_session_id IS NULL)",
        [id], |row| row.get::<_,bool>(0))? {
        return Err(RpcError::invalid("群不存在"));
    }
    Ok(())
}

fn summary(state: &Value) -> RpcResult {
    let invalid = || RpcError::invalid("无效的工作区状态");
    let map = state.as_object().ok_or_else(invalid)?;
    if !state["matched"].is_boolean() || (state["matched"] == false && map.len() != 1) {
        return Err(invalid());
    }
    for (key, value) in map {
        let ok = match key.as_str() {
            "advancedOpen" | "matched" | "dirty" | "pending" | "fieldVisible" | "saveVisible" | "cancelVisible" => {
                value.is_boolean()
            }
            "members" | "attachments" | "viewportHeight" | "saveHeight" | "cancelHeight" => {
                value.as_u64().is_some_and(|n| n <= 1_000_000)
            }
            "focused" => {
                value.is_null()
                    || matches!(
                        value.as_str(),
                        Some(
                            "name"
                                | "model"
                                | "systemPrompt"
                                | "maxContextTokens"
                                | "toolSearch"
                                | "lastTool"
                                | "memoryStyle"
                                | "ownerName"
                                | "commonNotes"
                                | "template"
                                | "message"
                        )
                    )
            }
            _ => false,
        };
        if !ok {
            return Err(invalid());
        }
    }
    Ok(state.clone())
}

pub(super) fn from_window(core: &Core, id: u64, method: &str, p: &Value) -> RpcResult {
    let mut peers = core.peers.lock().unwrap();
    let peer = peers
        .get_mut(&id)
        .ok_or_else(|| RpcError::invalid("工作区已断开"))?;
    if method == "workspace.attach" && p == &json!({}) {
        peer.workspace.get_or_insert_with(Window::default);
        return Ok(json!({"attached":true}));
    }
    let window = peer
        .workspace
        .as_mut()
        .ok_or_else(|| RpcError::invalid("工作区未登记"))?;
    if !window
        .query
        .as_ref()
        .is_some_and(|(token, _)| p["token"].as_str() == Some(token.as_str()))
    {
        return Err(RpcError::invalid("工作区查询已失效"));
    }
    let state = summary(&p["state"])?;
    let (_, tx) = window.query.take().unwrap();
    tx.send(state)
        .map_err(|_| RpcError::invalid("工作区查询已结束"))?;
    Ok(json!({"received":true}))
}

// No general RPC forwarding or arbitrary form data. A fixture request only
// asks the attached phone to run a normal, guarded business action.
#[cfg(feature = "mobile-fixture")]
pub(super) fn paired(core: &Core, p: &Value) -> RpcResult {
    let invalid = || RpcError::invalid("配对验收操作无效");
    let action = p["action"].as_str().ok_or_else(invalid)?;
    let count = p.as_object().ok_or_else(invalid)?.len();
    match action {
        "counts" if count == 1 => {
            let [create, send, add] = *core.mobile.writes.lock().unwrap();
            return Ok(json!({"create":create,"send":send,"add":add}));
        }
        "peer" | "expire" | "dropPing" | "prepareGroup" | "submitGroup" if count == 1 => {}
        "prepareMessage" | "sendMessage" | "joinMember" if count == 2 => {
            validate(core, "workspace.inspect", &json!({"target":"groupComposer","id":p["id"]}))?;
        }
        _ => return Err(invalid()),
    }
    let mut peers = core.peers.lock().unwrap();
    let mut windows = peers.iter_mut().filter(|(_, peer)| peer.workspace.is_some());
    let (&id, peer) = windows.next().ok_or_else(invalid)?;
    let hash = peer.device.as_deref().ok_or_else(invalid)?;
    if windows.next().is_some() || !core.mobile.valid(hash) {
        return Err(invalid());
    }
    if action == "peer" {
        return Ok(json!({"peer":id,"pendingDrop":peer.workspace.as_ref().ok_or_else(invalid)?.drop_ping}));
    }
    if action == "dropPing" {
        peer.workspace.as_mut().ok_or_else(invalid)?.drop_ping = true;
        return Ok(json!({"requested":true, "peer":id}));
    } else if action == "expire" {
        // Leave device authorization, saved pairing and socket handling intact.
        // The ordinary session sweeper will close the expired connection.
        if !core.mobile.expire_session(hash) {
            return Err(invalid());
        }
    } else {
        core.send(id, &json!({"jsonrpc":"2.0","method":"workspace.paired","params":p}).to_string());
    }
    Ok(json!({"requested":true,"peer":id}))
}

pub(super) async fn editor(core: &Core, method: &str, p: &Value) -> RpcResult {
    validate(core, method, p)?;
    let token = new_id();
    let (id, rx) = {
        let mut peers = core.peers.lock().unwrap();
        let mut windows = peers.iter_mut().filter_map(|(&id, peer)| {
            if peer.device.as_ref().is_some_and(|d| p["target"] == "codexAccount" || !core.mobile.valid(d)) {
                return None;
            }
            peer.workspace.as_mut().map(|window| (id, window))
        });
        let (id, window) = windows
            .next()
            .ok_or_else(|| RpcError::invalid("没有就绪的工作区，请检查窗口与版本"))?;
        if windows.next().is_some() {
            return Err(RpcError::invalid("有多个工作区，无法唯一定位窗口"));
        }
        if method == "workspace.show" {
            core.send(
                id,
                &json!({"jsonrpc":"2.0","method":method,"params":p}).to_string(),
            );
            return Ok(json!({"requested":true}));
        }
        if window.query.as_ref().is_some_and(|(_, tx)| !tx.is_closed()) {
            return Err(RpcError::invalid("工作区正在核对，请稍后重试"));
        }
        let (tx, rx) = oneshot::channel();
        window.query = Some((token.clone(), tx));
        core.send(
            id,
            &json!({"jsonrpc":"2.0","method":method,"params":{"token":token,"editor":p}})
                .to_string(),
        );
        (id, rx)
    };
    match tokio::time::timeout(Duration::from_secs(2), rx).await {
        Ok(Ok(state)) => Ok(state),
        Ok(Err(_)) => Err(RpcError::invalid("工作区已断开")),
        Err(_) => {
            let mut peers = core.peers.lock().unwrap();
            if let Some(window) = peers.get_mut(&id).and_then(|peer| peer.workspace.as_mut())
                && window
                    .query
                    .as_ref()
                    .is_some_and(|(active, _)| active == &token)
            {
                window.query = None;
            }
            Err(RpcError::invalid("工作区未响应"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native::{fixture, rpc};

    #[test]
    fn editor_tool_metrics() {
        for focus in ["toolSearch", "lastTool"] {
            let metrics = json!({"matched":true,"focused":focus,"saveHeight":44,"cancelHeight":44});
            assert_eq!(summary(&metrics).unwrap(), metrics);
        }
        for invalid in [json!(-1), json!(1_000_001), json!("private")] {
            assert!(summary(&json!({"matched":true,"cancelHeight":invalid})).is_err());
        }
    }

    #[tokio::test]
    async fn editor_contract() {
        let root = std::env::temp_dir().join(new_id());
        std::fs::create_dir_all(&root).unwrap();
        let (core, mut rx) = fixture::with_pipe(&root);
        let target = json!({"target":"groupCreate"});
        assert!(validate(&core, "workspace.show", &json!({"target":"codexAccount"})).is_ok());
        for p in [
            json!({"target":"codexAccount","action":"start"}),
            json!({"target":"codexAccount","id":"foo"}),
            json!({"target":"codexAccount","focus":"login"}),
            json!({"target":"groupCreate","id":"foo"}),
            json!({"target":"groupCreate","focus":"script"}),
            json!({"target":"groupInvite","id":"missing"}),
            json!({"target":"templateEditor","id":"missing"}),
            json!({"target":"groupComposer","id":"x","focus":"message","save":true}),
        ] {
            assert!(validate(&core, "workspace.show", &p).is_err());
        }
        let show = json!({"target":"groupCreate","focus":"ownerName"});
        assert!(validate(&core, "workspace.inspect", &show).is_err());
        assert!(editor(&core, "workspace.show", &show).await.is_err());
        for id in [4, 5] {
            rpc::incoming(&core, json!({"kind":"open","id":id}));
            from_window(&core, id, "workspace.attach", &json!({})).unwrap();
        }
        assert!(editor(&core, "workspace.show", &show).await.is_err());
        rpc::incoming(&core, json!({"kind":"close","id":5}));
        assert_eq!(
            editor(&core, "workspace.show", &show).await.unwrap()["requested"],
            true
        );
        let frame: Value = serde_json::from_slice(&rx.recv().await.unwrap()).unwrap();
        assert_eq!(frame["id"], 4);
        assert_eq!(
            serde_json::from_str::<Value>(frame["text"].as_str().unwrap()).unwrap()["params"],
            show
        );
        let inspect = || {
            let worker = core.clone();
            let params = target.clone();
            tokio::spawn(async move { editor(&worker, "workspace.inspect", &params).await })
        };
        let query = inspect();
        let frame: Value = serde_json::from_slice(&rx.recv().await.unwrap()).unwrap();
        let params =
            serde_json::from_str::<Value>(frame["text"].as_str().unwrap()).unwrap()["params"]
                .clone();
        assert_eq!(params["editor"], target);
        let reply = json!({"token":params["token"],"state":{"matched":true,"focused":"ownerName","dirty":true,"members":2}});
        assert!(
            from_window(
                &core,
                4,
                "workspace.report",
                &json!({"token":params["token"],"state":{"matched":true,"text":"private"}})
            )
            .is_err()
        );
        assert!(
            from_window(
                &core,
                4,
                "workspace.report",
                &json!({"token":"stale","state":{"matched":false}})
            )
            .is_err()
        );
        assert!(from_window(&core, 5, "workspace.report", &reply).is_err());
        from_window(&core, 4, "workspace.report", &reply).unwrap();
        assert_eq!(query.await.unwrap().unwrap(), reply["state"]);
        assert!(from_window(&core, 4, "workspace.report", &reply).is_err());
        assert!(
            inspect()
                .await
                .unwrap()
                .unwrap_err()
                .message
                .contains("未响应")
        );
        rx.recv().await.unwrap();
        let last = inspect();
        rx.recv().await.unwrap();
        rpc::incoming(&core, json!({"kind":"close","id":4}));
        assert!(last.await.unwrap().unwrap_err().message.contains("断开"));
        drop(core);
        std::fs::remove_dir_all(root).unwrap();
    }
}
