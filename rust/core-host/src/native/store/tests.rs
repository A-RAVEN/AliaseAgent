use super::*;
use std::fs;

struct Temp(std::path::PathBuf);
impl Temp {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!("AliasAgent-store-{}", new_id()));
        fs::create_dir(&p).unwrap();
        Self(p)
    }
    fn db(&self) -> Connection {
        open(&self.0, &self.0.join("config.json")).unwrap()
    }
    fn file(&self) -> std::path::PathBuf {
        self.0.join("aliasagent.db")
    }
    fn snapshot(&self) -> Connection {
        let folder = fs::read_dir(self.0.join("backups"))
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        Connection::open_with_flags(
            folder.join("aliasagent.db"),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .unwrap()
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn current_profile_adds_automatic_ledger_without_replacing_history() {
    let dir = Temp::new();
    let c = dir.db();
    c.execute_batch("DROP TABLE automatic_artifacts; DROP TABLE automatic_work;
        INSERT INTO sessions(id,created_at,updated_at) VALUES('existing',1,1);").unwrap();
    drop(c);
    for _ in 0..2 {
        let c=dir.db();
        assert!(c.table_exists(None,"automatic_work").unwrap());
        assert!(c.table_exists(None,"automatic_artifacts").unwrap());
        assert!(c.query_row("SELECT EXISTS(SELECT 1 FROM sessions WHERE id='existing')",[],|r|r.get::<_,bool>(0)).unwrap());
    }
}

#[test]
fn recall_upgrades_v30_without_inventing_evidence() {
    let dir = Temp::new();
    let c=dir.db();
    c.execute_batch("DROP TABLE context_retention; DROP TABLE context_sources; PRAGMA user_version=30;").unwrap();
    drop(c);
    let c=dir.db();
    assert_eq!(c.query_row("SELECT count(*) FROM context_sources",[],|r| r.get::<_,i64>(0)).unwrap(),0);
    assert_eq!(dir.snapshot().query_row("PRAGMA user_version",[],|r|r.get::<_,i64>(0)).unwrap(),30);
    drop(c);
    assert_eq!(dir.db().query_row("SELECT count(*) FROM context_retention",[],|r|r.get::<_,i64>(0)).unwrap(),0);
}

#[test]
fn unified_legacy_top_level_only_and_recovery() {
    let dir = Temp::new();
    let db = dir.db();
    db.execute_batch("PRAGMA user_version=25;
 INSERT INTO sessions(id,kind,created_at,updated_at,agent_type,external_thread_id,external_last_seq)
 VALUES('s','single',1,2,'original','thread',3),('g','group',1,1,'general',NULL,NULL);
 INSERT INTO sessions(id,created_at,updated_at,parent_session_id) VALUES('sub',1,1,'s');
 INSERT INTO group_members(id,group_session_id,name,template_name,created_at) VALUES('a','g','A','other',1);
 INSERT INTO messages(id,seq,session_id,role,content,created_at,tool_calls) VALUES('m',1,'s','assistant','private',1,'[{}]'),('f',3,'s','assistant','reply',2,NULL);
 INSERT INTO summary_nodes(id,session_id,level,start_seq,end_seq,node_type,covered_min_seq,covered_max_seq,source_proof)
 VALUES(7,'s',1,1,3,'summary',1,3,'proof1'),(8,'s',2,1,3,'summary',1,3,'proof2');
 INSERT INTO summary_dependencies VALUES(8,7);
 INSERT INTO prompt_snapshots VALUES('s','',NULL,'{}');
 INSERT INTO send_receipts VALUES('s','old','agent','x',1,'completed',NULL);").unwrap();
    drop(db);
    let db = dir.db();
    let id: String = db
        .query_row(
            "SELECT owner_member_id FROM sessions WHERE id='s' AND kind='group' AND updated_at=2",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(db.query_row("SELECT EXISTS(SELECT 1 FROM group_members m JOIN prompt_snapshots p ON p.member_id=m.id WHERE m.id=? AND p.recipient_key=m.id AND m.template_name='original' AND m.external_thread_id='thread' AND external_last_seq=3)",[&id],|r|r.get::<_,bool>(0)).unwrap());
    assert_eq!(db.query_row("SELECT count(*) FROM summary_nodes WHERE session_id='s' AND member_id=? AND source_proof IS NOT NULL",[&id],|r|r.get::<_,i64>(0)).unwrap(),2);
    assert!(
        db.query_row(
            "SELECT EXISTS(SELECT 1 FROM summary_dependencies WHERE node_id=8 AND source_id=7)",
            [],
            |r| r.get::<_, bool>(0)
        )
        .unwrap()
    );
    for (msg, visibility) in [("m", "private-to-author"), ("f", "public")] {
        assert_eq!(
            db.query_row(
                "SELECT visibility FROM messages WHERE id=? AND author=?",
                params![msg, id],
                |r| r.get::<_, String>(0)
            )
            .unwrap(),
            visibility
        );
    }
    assert_eq!(
        db.query_row("SELECT kind FROM sessions WHERE id='sub'", [], |r| r
            .get::<_, String>(0))
            .unwrap(),
        "single"
    );
    assert_eq!(
        db.query_row(
            "SELECT owner_member_id FROM sessions WHERE id='g'",
            [],
            |r| r.get::<_, String>(0)
        )
        .unwrap(),
        "a"
    );
    drop(db);
    let check = dir.db();
    assert_eq!(
        check
            .query_row(
                "SELECT id FROM group_members WHERE group_session_id='s'",
                [],
                |r| r.get::<_, String>(0)
            )
            .unwrap(),
        id
    );
    assert_eq!(
        dir.snapshot()
            .query_row("SELECT kind FROM sessions WHERE id='s'", [], |r| r
                .get::<_, String>(0))
            .unwrap(),
        "single"
    );
}

fn seed(db: &Connection) {
    db.execute_batch(
        "INSERT INTO sessions(id,kind,created_at,updated_at) VALUES('g','group',1,1);
        INSERT INTO messages(id,seq,session_id,role,content,created_at,visibility,author)
            VALUES ('a',1,'g','user','q',10,'public',NULL),
                   ('b',3,'g','assistant','secret',11,'private-to-author','A'),
                   ('c',5,'g','assistant','answer',12,'public','B');",
    )
    .unwrap();
}

#[test]
fn rc5_conditional_tool_catalog_agrees_across_cli_validation_and_model_definitions() {
    // Fixtures do not load a native DLL. Only unconditional tools may appear,
    // and web_fetch is unconditional even without any search backend.
    let dir = Temp::new();
    let core = super::super::fixture::core(&dir.0);
    let settings = json!({"providers":{"p":{"api_key":"placeholder","provider_id":"p-id"}},
        "agent_types":{"existing":{"provider":"p","model":"m","tools":["web_search"],"tools_explicit":true,"max_context_tokens":8000}}});
    config::write(&core.config, &settings).unwrap();
    let before = fs::read(&core.config).unwrap();
    let listing = config::handle(&core, "template.list", &json!({})).unwrap();
    let config_view = config::handle(&core, "config.get", &json!({})).unwrap();
    let tools = strings(&listing["tools"], "tools").unwrap();
    assert_eq!(listing["tools"], config_view["tools"]);
    // web_fetch stays, web_search stays hidden, browser detection failed.
    assert!(tools.contains(&"web_fetch".to_owned()));
    assert!(!tools.contains(&"web_search".to_owned()));
    assert!(tools.iter().all(|name| !name.starts_with("browser_")));
    // An existing template must not lose its saved choices when unavailable.
    assert_eq!(listing["templates"][0]["tools"], json!(["web_search"]));
    let unavailable_state = json!({"available":false,"defaultEnabled":false,"enabled":false,
        "source":"default","reason":"未配置可用搜索后端（支持 deepseek、zhipuai、kimi）"});
    assert_eq!(
        listing["templates"][0]["toolStates"]["web_search"],
        unavailable_state
    );
    let mut web = vec![];
    let mut grouped = vec![];
    for group in listing["toolGroups"].as_array().unwrap() {
        let id = group["id"].as_str().unwrap_or_default();
        assert_ne!(id, "browser");
        let entries = group["tools"].as_array().unwrap();
        assert!(!entries.is_empty());
        for item in entries {
            let name = item["name"].as_str().unwrap();
            if id == "web" {
                web.push(name.to_owned());
            }
            grouped.push(name.to_owned());
        }
    }
    // The web group keeps only web_fetch while no search backend is configured.
    web.sort();
    assert_eq!(web, vec!["web_fetch"]);
    grouped.sort();
    assert_eq!(grouped, tools);
    let suggested = strings(
        &listing["executionTargets"][0]["recommendedTools"],
        "recommendations",
    )
    .unwrap();
    assert!(suggested.iter().all(|name| tools.contains(name)));
    let defs = super::super::tools::definitions(&[
        "web_search".into(),
        "read_file".into(),
        "web_fetch".into(),
        "browser_click".into(),
    ]);
    let defined: Vec<_> = defs
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect();
    assert_eq!(defined, vec!["read_file", "web_fetch"]);
    // template.save accepts web_fetch but still refuses web_search at the CLI boundary.
    for unavailable in [
        "web_search",
        "browser_snapshot",
        "mcp__s__tool",
        "group_route",
    ] {
        let input = json!({"name":"draft","provider":"p","model":"m","tools":[unavailable]});
        let error = config::handle(&core, "template.save", &input).unwrap_err();
        assert_eq!(error.code, -32602);
        assert!(error.message.contains(unavailable));
    }
    assert_eq!(fs::read(&core.config).unwrap(), before);
}

#[test]
fn web_search_state_covers_availability_and_template_selection() {
    let without = json!(["read_file", "web_fetch"]);
    let selected = json!(["read_file", "web_search"]);
    let unavailable = json!({"available":false,"defaultEnabled":false,"enabled":false,
        "source":"default","reason":"未配置可用搜索后端（支持 deepseek、zhipuai、kimi）"});
    // Without a usable backend the template choice never enables the tool.
    assert_eq!(video_tools::web_search_state(&without, false), unavailable);
    assert_eq!(video_tools::web_search_state(&selected, false), unavailable);
    assert_eq!(video_tools::web_search_state(&Value::Null, false), unavailable);
    // With a usable backend only an explicit template selection enables it.
    assert_eq!(
        video_tools::web_search_state(&selected, true),
        json!({"available":true,"defaultEnabled":false,"enabled":true,"source":"explicit","reason":"已启用"})
    );
    assert_eq!(
        video_tools::web_search_state(&without, true),
        json!({"available":true,"defaultEnabled":false,"enabled":false,"source":"default","reason":"模板未启用"})
    );
    assert_eq!(video_tools::web_search_state(&Value::Null, true)["enabled"], false);
}

#[tokio::test]
async fn web_fetch_template_saves_without_search_and_tool_states_match_member_info() {
    let dir = Temp::new();
    let core = super::super::fixture::core(&dir.0);
    let settings = json!({
        "providers":{"p":{"api_key":"placeholder","provider_id":"p-id",
            "models":[{"id":"m","context_window":8000}]}},
        "agent_types":{"general":{"provider":"p","model":"m","max_context_tokens":8000,"tools":["read_file"]}}
    });
    config::write(&core.config, &settings).unwrap();
    let saved = config::handle(&core, "template.save", &json!({
        "name":"fetcher","provider":"p","model":"m","tools":["read_file","web_fetch"]
    })).unwrap();
    let expected = json!({"available":false,"defaultEnabled":false,"enabled":false,
        "source":"default","reason":"未配置可用搜索后端（支持 deepseek、zhipuai、kimi）"});
    let states = saved["template"]["toolStates"].clone();
    assert_eq!(states["web_search"], expected);
    let saved_tools = strings(&saved["template"]["tools"], "tools").unwrap();
    assert!(saved_tools.contains(&"web_fetch".to_owned()));
    assert!(!saved_tools.contains(&"web_search".to_owned()));
    // web_search is a read-only diagnostic, never a selectable override.
    assert!(saved["template"]["toolOverrides"].get("web_search").is_none());
    let group = super::handle(&core, "group.create", &json!({"owner":{"templateName":"fetcher"}}))
        .await
        .unwrap()
        .unwrap();
    let sid = group["group"]["id"].as_str().unwrap().to_owned();
    let mid = group["group"]["ownerMemberId"].as_str().unwrap().to_owned();
    let listing = config::handle(&core, "template.list", &json!({})).unwrap();
    let row = listing["templates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|template| template["name"] == "fetcher")
        .unwrap();
    assert_eq!(row["toolStates"], states);
    assert_eq!(row["toolStates"]["web_search"], expected);
    let info = super::super::chat::member_info(&core, &sid, &mid).unwrap();
    assert_eq!(info["toolStates"], row["toolStates"]);
    assert_eq!(info["toolStates"]["web_search"], expected);
}

#[test]
fn template_list_exposes_readonly_dev_role_presets_without_mutating_templates() {
    let dir = Temp::new();
    let core = super::super::fixture::core(&dir.0);
    let settings = json!({
        "providers": {"p": {"api_key": "placeholder", "provider_id": "p-id"}},
        "agent_types": {
            "existing": {"provider": "p", "model": "m", "tools": ["read_file"], "tools_explicit": true, "max_context_tokens": 8000}
        }
    });
    config::write(&core.config, &settings).unwrap();
    let before = fs::read(&core.config).unwrap();

    let listing = config::handle(&core, "template.list", &json!({})).unwrap();
    let presets = listing["rolePresets"].as_array().expect("rolePresets array");
    let names: Vec<_> = presets.iter().filter_map(|p| p["name"].as_str()).collect();
    assert_eq!(
        names,
        vec![
            "dev-owner",
            "dev-coder",
            "dev-reviewer",
            "coordinator-owner",
            "coordinator-planner",
            "coordinator-reviewer"
        ]
    );

    for preset in presets {
        assert!(preset["label"].as_str().is_some_and(|s| !s.is_empty()));
        assert!(preset["description"].as_str().is_some_and(|s| !s.is_empty()));
        assert!(preset["systemPrompt"].as_str().is_some_and(|s| !s.is_empty()));
        assert!(preset.get("provider").is_none());
        assert!(preset.get("model").is_none());
        let name = preset["name"].as_str().unwrap();
        let tools = strings(&preset["tools"], "preset.tools").unwrap();
        assert!(tools.contains(&"read_file".to_owned()));
        assert!(tools.contains(&"read_spill".to_owned()));
        if name.starts_with("dev-") {
            assert!(tools.contains(&"run_command".to_owned()));
            assert!(tools.contains(&"job_output".to_owned()));
            assert!(tools.contains(&"job_list".to_owned()));
            assert!(tools.contains(&"job_kill".to_owned()));
        } else {
            assert!(!tools.contains(&"run_command".to_owned()), "{name} must not have run_command");
            assert!(!tools.contains(&"job_output".to_owned()), "{name} must not have job_output");
            assert!(!tools.contains(&"job_list".to_owned()), "{name} must not have job_list");
            assert!(!tools.contains(&"job_kill".to_owned()), "{name} must not have job_kill");
        }
    }

    let coder = presets.iter().find(|p| p["name"] == "dev-coder").unwrap();
    let coder_tools = strings(&coder["tools"], "coder.tools").unwrap();
    assert!(coder_tools.contains(&"write_file".to_owned()));
    assert!(coder_tools.contains(&"edit_file".to_owned()));

    let reviewer = presets.iter().find(|p| p["name"] == "dev-reviewer").unwrap();
    let reviewer_tools = strings(&reviewer["tools"], "reviewer.tools").unwrap();
    assert!(!reviewer_tools.contains(&"write_file".to_owned()));
    assert!(!reviewer_tools.contains(&"edit_file".to_owned()));

    let coord_owner = presets.iter().find(|p| p["name"] == "coordinator-owner").unwrap();
    let coord_owner_tools = strings(&coord_owner["tools"], "coord_owner.tools").unwrap();
    assert!(coord_owner_tools.contains(&"group_create_child".to_owned()));
    assert!(coord_owner_tools.contains(&"group_workspace_status".to_owned()));
    assert!(coord_owner_tools.contains(&"group_workspace_merge".to_owned()));
    assert!(coord_owner_tools.contains(&"group_workspace_reclaim".to_owned()));
    assert!(!coord_owner_tools.contains(&"write_file".to_owned()));
    assert!(!coord_owner_tools.contains(&"edit_file".to_owned()));

    let coord_planner = presets.iter().find(|p| p["name"] == "coordinator-planner").unwrap();
    let coord_planner_tools = strings(&coord_planner["tools"], "coord_planner.tools").unwrap();
    assert!(coord_planner_tools.contains(&"write_file".to_owned()));
    assert!(coord_planner_tools.contains(&"edit_file".to_owned()));
    assert_eq!(
        coord_planner["writablePaths"],
        json!(["openspec/**", "Docs/**", "docs/**", "*.md"])
    );

    let coord_reviewer = presets.iter().find(|p| p["name"] == "coordinator-reviewer").unwrap();
    let coord_reviewer_tools = strings(&coord_reviewer["tools"], "coord_reviewer.tools").unwrap();
    assert!(coord_reviewer_tools.contains(&"group_external_read".to_owned()));
    assert!(coord_reviewer_tools.contains(&"group_workspace_status".to_owned()));
    assert!(!coord_reviewer_tools.contains(&"write_file".to_owned()));
    assert!(!coord_reviewer_tools.contains(&"edit_file".to_owned()));
    assert!(!coord_reviewer_tools.contains(&"group_workspace_merge".to_owned()));

    // Saved templates and config.json are never mutated.
    assert_eq!(listing["templates"].as_array().unwrap().len(), 1);
    assert_eq!(listing["templates"][0]["name"], "existing");
    assert_eq!(fs::read(&core.config).unwrap(), before);
}

#[test]
fn migrate_wal_backup_keeps_uncheckpointed_rows_and_proofs() {
    let root = Temp::new();
    let old = root.db();
    old.pragma_update(None, "journal_mode", "WAL").unwrap();
    old.execute_batch("DROP TRIGGER accept_group_task;DROP TABLE group_task_evidence;DROP TABLE group_tasks; PRAGMA user_version=20;").unwrap();
    seed(&old);
    let db = root.db();
    let backup = root.snapshot();
    for (conn, version) in [(&db, database::VERSION), (&backup, 20)] {
        assert_eq!(
            conn.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            version
        );
        let private=conn.query_row("SELECT content FROM messages WHERE author='A' AND visibility='private-to-author' AND seq=3",[],|r|r.get::<_,String>(0)).unwrap();
        assert_eq!(private, "secret");
    }
    db.execute_batch("INSERT INTO summary_nodes(session_id,member_id,level,start_seq,end_seq,node_type,covered_min_seq,covered_max_seq,source_proof)
        VALUES ('g','A',1,3,3,'summary',3,3,'a'),('g','B',1,3,3,'summary',3,3,'b'),('g','A',2,5,5,'summary',5,5,'c');
        INSERT INTO summary_dependencies(node_id,source_id) VALUES(3,1);
        UPDATE messages SET content='new' WHERE id='b';").unwrap();
    assert_eq!(
        db.query_row(
            "SELECT group_concat(source_proof) FROM summary_nodes",
            [],
            |r| r.get::<_, String>(0)
        )
        .unwrap(),
        "b"
    );
}

#[test]
fn failed_migration_rollback_and_unversioned_or_future_refusal() {
    let dir = Temp::new();
    let db = Connection::open(dir.file()).unwrap();
    db.execute_batch("CREATE TABLE sentinel(v);INSERT INTO sentinel VALUES(42);")
        .unwrap();
    for version in [0, 999, 1] {
        db.pragma_update(None, "user_version", version).unwrap();
        let error = open(&dir.0, &dir.0.join("config.json")).unwrap_err();
        assert_eq!(
            db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            version
        );
        assert_eq!(
            db.query_row("SELECT v FROM sentinel", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            42
        );
        if version == 1 {
            assert!(error.message.contains("备份恢复"));
            assert_eq!(
                dir.snapshot()
                    .query_row("SELECT v FROM sentinel", [], |r| r.get::<_, i64>(0))
                    .unwrap(),
                42
            );
        }
    }
}

#[test]
fn interrupted_receipts_and_tasks_are_recovered_without_reissuing_success() {
    let root = Temp::new();
    let db = root.db();
    seed(&db);
    db.execute_batch(
        "INSERT INTO send_receipts(session_id,client_send_id,kind,fingerprint,status)
       VALUES('g','x','group','hash1','accepted'),('g','y','group','hash2','completed');
       UPDATE group_tasks SET status='completed' WHERE client_send_id='y';",
    )
    .unwrap();
    drop(db);
    let db = root.db();
    for (key, status) in [("x", "interrupted"), ("y", "completed")] {
        let row=db.query_row("SELECT t.status,r.status FROM group_tasks t JOIN send_receipts r USING(client_send_id) WHERE t.client_send_id=?",[key],
          |r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?))).unwrap();
        assert_eq!(row, (status.to_owned(), status.to_owned()));
    }
    db.execute("DELETE FROM sessions WHERE id='g'", []).unwrap();
    assert_eq!(
        db.query_row("SELECT count(*) FROM group_tasks", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        0
    );
}

#[test]
fn paging_uses_projected_sequence_boundaries_and_tool_detail_scope() {
    let root = Temp::new();
    let db = root.db();
    seed(&db);
    let tools = json!([{"id":"read","runId":"run","name":"read_file","result":"x".repeat(2500)}]);
    db.execute(
        "UPDATE messages SET tool_calls=? WHERE seq=3",
        [tools.to_string()],
    )
    .unwrap();
    let tail = messages::query(&db, &json!({"pageSize":2,"compact":true}), "g", true).unwrap();
    assert_eq!(tail["prevCursor"], 3);
    assert!(tail["nextCursor"].is_null());
    let m = &tail["messages"][0];
    assert_eq!(m["visibility"], "private-to-author");
    let call = &m["toolCalls"][0];
    assert!(call["result"].is_null());
    let mut request = json!({"memberId":"B","toolCallId":"read","detailRef":call["detailRef"]});
    assert!(messages::detail(&db, &request, "g", true).is_err());
    request["memberId"] = json!("A");
    assert_eq!(
        messages::detail(&db, &request, "g", true).unwrap(),
        tools[0]
    );
    let earlier = messages::query(&db, &json!({"pageSize":2,"before":3}), "g", true).unwrap();
    assert_eq!(earlier["nextCursor"], 1);
    assert_eq!(earlier["messages"][0]["id"], "a");
}

#[test]
fn provider_migration_preserves_identity_and_rejects_partial_updates() {
    let root = Temp::new();
    let path = root.0.join("config.json");
    let mut initial = json!({"providers":{"old":{"api_key":"secret-value","base_url":"https://example.org/v1"}},"agent_types":{"general":{"model":"m","provider":"old"}},
      "image_generation_default":{"provider":"old","model":"img"}});
    config::write(&path, &initial).unwrap();
    initial = config::read(&path).unwrap();
    let id = initial["providers"]["old"]["provider_id"].clone();
    assert!(id.is_string());
    assert_eq!(initial["image_generation_default"]["provider_id"], id);
    assert!(
        !providers::public(&initial["providers"]["old"])
            .to_string()
            .contains("secret-value")
    );
    let before = fs::read(&path).unwrap();
    let mut draft = initial.clone();
    let err = providers::save(
        &mut draft,
        &json!({"providers":{"old":{"base_url":"relative"}}}),
    )
    .unwrap_err();
    assert_eq!(err.code, -32602);
    assert_eq!(draft, initial);
    assert_eq!(fs::read(&path).unwrap(), before);
    providers::save(&mut draft,&json!({"providers":{"new":{"base_url":"https://example.org/v1/","rename_from":"old","api_key":""}}})).unwrap();
    assert_eq!(draft["providers"]["new"]["provider_id"], id);
    assert_eq!(draft["providers"]["new"]["api_key"], "secret-value");
    assert_eq!(draft["agent_types"]["general"]["provider"], "new");
    assert!(providers::save(&mut draft, &json!({"providers":{}})).is_err());
}

#[test]
fn missing_window_does_not_create_a_removed_member_or_reassign_history() {
    let dir = Temp::new();
    let mut db = dir.db();
    seed(&db);
    let mut cfg = json!({
        "agent_types": {
            "owner":{"provider":"p","model":"M","max_context_tokens":64000},
            "guest":{"provider":"p","model":"M"}
        },
        "providers":{"p":{"models":[]}}
    });
    let group = json!({"id":"g"});
    let owner = json!({"name":"甲","templateName":"owner"});
    let guest = json!({"name":"乙","templateName":"guest"});
    let add = |db: &mut Connection, cfg: &Value, p: &Value| {
        members::modify(db, cfg, &group, "group.member.add", p)
    };
    add(&mut db, &cfg, &owner).unwrap();
    let reject = |db: &mut Connection, cfg: &Value| {
        let before = members::list(db, cfg, "g").unwrap();
        let err = add(db, cfg, &guest).unwrap_err();
        assert!(err.message.contains("上下文窗口未知"), "{}", err.message);
        assert_eq!(members::list(db, cfg, "g").unwrap(), before);
        before
    };
    let before = reject(&mut db, &cfg);
    drop(db);
    let mut db = dir.db();
    assert_eq!(members::list(&db, &cfg, "g").unwrap(), before);
    cfg["agent_types"]["guest"]["max_context_tokens"] = json!(64000);
    let old = add(&mut db, &cfg, &guest).unwrap()["member"]["id"].clone();
    db.execute("UPDATE messages SET author=? WHERE id='c'", [old.as_str()]).unwrap();
    members::modify(&mut db, &cfg, &group, "group.member.remove",
        &json!({"memberId":old})).unwrap();
    cfg["agent_types"]["guest"]["max_context_tokens"] = Value::Null;
    let removed = reject(&mut db, &cfg);
    assert_eq!(removed[1]["id"], old);
    assert!(removed[1]["removedAt"].is_i64());
    cfg["providers"]["p"]["models"] = json!([{"id":"M","context_window":128000}]);
    let new = add(&mut db, &cfg, &guest).unwrap()["member"]["id"].clone();
    assert_ne!(new, old);
    drop(db);
    let db = dir.db();
    let all = members::list(&db, &cfg, "g").unwrap();
    assert_eq!(all.as_array().unwrap().len(), 3);
    assert_eq!(all[1]["id"], old);
    assert_eq!(all[1]["removedAt"], removed[1]["removedAt"]);
    assert_eq!(all[2]["id"], new);
    assert!(all[2]["removedAt"].is_null());
    let author: String = db.query_row("SELECT author FROM messages WHERE id='c'", [], |r| r.get(0)).unwrap();
    assert_eq!(old, author);
}

#[test]
fn member_edit_keeps_identity_checks_revision_and_protects_owner() {
    let dir = Temp::new();
    let mut db = dir.db();
    seed(&db);
    let cfg = json!({"agent_types":{"m":{"model":"M","provider":"p","tools":["read_file"],"max_context_tokens":200}},
         "providers":{"p":{"models":[{"id":"M","context_window":300}]}}});
    let group = json!({"id":"g"});
    let add = json!({"name":"甲","templateName":"m","overrides":{"toolsSubset":[]}});
    let first =
        members::modify(&mut db, &cfg, &group, "group.member.add", &add).unwrap()["member"].clone();
    let member = field(&first, "id");
    assert_eq!(first["effective"]["maxContextTokens"], 300);
    assert_eq!(first["effective"]["tools"], json!([]));
    assert!(members::modify(&mut db, &cfg, &group, "group.member.add", &add).is_err());
    db.execute(
        "UPDATE sessions SET owner_member_id=? WHERE id='g'",
        [member],
    )
    .unwrap();
    let edit = json!({"memberId":member,"name":"乙","expectedRevision":first["configRevision"]});
    let second = members::modify(&mut db, &cfg, &group, "group.member.update", &edit).unwrap();
    assert_eq!(second["member"]["id"], member);
    assert_ne!(second["configRevision"], first["configRevision"]);
    assert!(members::modify(&mut db, &cfg, &group, "group.member.update", &edit).is_err());
    assert!(members::modify(&mut db, &cfg, &group, "group.member.remove", &edit).is_err());
    let next = members::modify(&mut db, &cfg, &group, "group.member.add", &add).unwrap();
    db.execute(
        "UPDATE sessions SET owner_member_id=? WHERE id='g'",
        [next["member"]["id"].as_str().unwrap()],
    )
    .unwrap();
    members::modify(&mut db, &cfg, &group, "group.member.remove", &edit).unwrap();
    let fresh = members::modify(
        &mut db,
        &cfg,
        &group,
        "group.member.add",
        &json!({"name":"乙","templateName":"m"}),
    )
    .unwrap();
    assert_ne!(fresh["member"]["id"], member);
    let all = members::list(&db, &cfg, "g").unwrap();
    assert_eq!(all.as_array().unwrap().len(), 3);
    assert!(all[0]["removedAt"].is_number());
}

#[test]
fn prompt_materials_freeze_at_revision_and_tools_cannot_select_another_member() {
    let dir = Temp::new();
    let mut db = dir.db();
    seed(&db);
    let cfg = json!({"agent_types":{"agent":{"model":"M","provider":"p","tools":["prompt_draft","prompt_lookup"],"max_context_tokens":100}},"providers":{"p":{}}});
    let rpc = |db: &Connection, m: &str, p: &Value| prompts::rpc(db, m, p).unwrap();
    let scene = rpc(&db, "scene.create", &json!({"name":"计划"}))["scene"]["id"].clone();
    let role=rpc(&db,"prompt.save",&json!({"sceneId":scene,"name":"规划","summary":"概要","kind":"role","body":"v1","capabilities":["write_file"]}))["item"].clone();
    let composition = json!({"sceneId":scene,"role":{"id":role["id"],"revision":1}});
    let group = json!({"id":"g"});
    let member=members::modify(&mut db,&cfg,&group,"group.member.add",
        &json!({"name":"甲","templateName":"agent","promptComposition":composition,"privateNotes":"仅本人"})).unwrap()["member"]["id"].clone();
    let update = json!({"sceneId":scene,"id":role["id"],"baseRevision":1,"body":"v2"});
    assert_eq!(rpc(&db, "prompt.save", &update)["item"]["revision"], 2);
    assert_eq!(
        prompts::rpc(&db, "prompt.save", &update)
            .unwrap_err()
            .data
            .unwrap()["reason"],
        "conflict"
    );
    let publish = json!({"sceneId":scene,"id":role["id"],"revision":2});
    let published = rpc(&db, "prompt.publish", &publish);
    assert_eq!(rpc(&db, "prompt.publish", &publish), published);
    assert_eq!(published["item"]["sceneId"], "shared");
    let tool = |name: &str, p: &Value| prompts::tool(&db, &cfg, "g", member.as_str(), name, p);
    let snapshot = tool("prompt_lookup", &json!({"action":"preview"})).unwrap();
    assert_eq!(snapshot["rendered"], "v1\n\n仅本人");
    assert_eq!(snapshot["missingCapabilities"], json!(["write_file"]));
    assert!(
        tool(
            "prompt_lookup",
            &json!({"action":"preview","memberId":"other"})
        )
        .is_err()
    );
    assert!(
        tool(
            "prompt_lookup",
            &json!({"action":"read","id":published["item"]["id"],"revision":1})
        )
        .is_err()
    );
    assert!(tool("prompt_draft", &update).is_err());
    let fragment = tool(
        "prompt_draft",
        &json!({"kind":"fragment","name":"片段","body":"正文","summary":"摘要"}),
    )
    .unwrap();
    assert_eq!(fragment["sceneId"], scene);
}

#[test]
fn rc2_invalid_typed_settings_cannot_partially_migrate_an_old_file() {
    let dir = Temp::new();
    let file = dir.0.join("config.json");
    let original = json!({"providers":{"old":{"base_url":"https://example.org","api_key":"original"}},"agent_types":{"general":{"provider":"old","model":"m"}}});
    for (pointer, value) in [
        (
            "/agent_types/general/image_generation_model",
            json!({"provider":"old","model":"img","source":"bad"}),
        ),
        ("/agent_types/general/max_context_tokens", json!("NaN")),
        ("/agent_types/general/standing_requirements", json!([null])),
        ("/providers/old/credential_revision", json!("bad")),
        (
            "/image_generation_default",
            json!({"provider":"old","model":" "}),
        ),
    ] {
        let mut invalid = original.clone();
        let (parent, key) = pointer.rsplit_once('/').unwrap();
        invalid.pointer_mut(parent).unwrap()[key] = value;
        let before = invalid.to_string();
        fs::write(&file, &before).unwrap();
        let error = config::read(&file).unwrap_err();
        assert_eq!(error.code, -32603);
        assert_eq!(fs::read_to_string(&file).unwrap(), before);
    }
}

#[test]
fn rc2_config_get_preserves_last_good_settings_and_projects_typed_fields() {
    let root = Temp::new();
    let core = super::super::fixture::core(&root.0);
    let data = json!({
        "providers":{"p":{"api_key":"do-not-share","base_url":"https://example.org","discovered_at":""},
            "external":{"kind":"codex","command":"  "}},
        "agent_types":{"general":{"provider":"p","model":"m","avatar_path":" ","input_modalities":["image","other"]},
            "valid":{"provider":"p","model":"m","input_modalities":["text","image","image"]}},
        "image_generation_default":{"provider":"p","model":" img ", "note":"do-not-share"},
        "browser":{"screenshot":{"quality":200,"interval_ms":249,"max_width":0}}
    });
    config::write(&core.config, &data).unwrap();
    let get = || config::handle(&core, "config.get", &json!({}));
    let visible = get().unwrap();
    assert_eq!(
        visible["browser"]["screenshot"],
        json!({"quality":60,"maxWidth":1280,"intervalMs":1000})
    );
    assert_eq!(
        visible["agentTypes"]["general"]["input_modalities"],
        json!(["text"])
    );
    assert_eq!(
        visible["agentTypes"]["valid"]["input_modalities"],
        json!(["text", "image"])
    );
    assert!(
        visible["agentTypes"]["general"]
            .get("avatar_path")
            .is_none()
    );
    assert!(visible["providers"]["p"]["discoveredAt"].is_null());
    assert!(visible["providers"]["external"]["command"].is_null());
    assert_eq!(visible["image_generation_default"]["model"], "img");
    assert!(!visible.to_string().contains("do-not-share"));
    let id = visible["providers"]["p"]["provider_id"].clone();
    assert_eq!(visible["image_generation_default"]["provider_id"], id);
    fs::write(&core.config, b"{invalid").unwrap();
    assert!(get().is_err());
    fs::remove_file(&core.config).unwrap();
    let missing = get().unwrap();
    assert_eq!(missing["missing"], true);
    assert_eq!(missing["providers"]["p"]["provider_id"], id);
    assert!(!core.config.exists());
}

#[tokio::test]
async fn rc2_mobile_save_rechecks_current_command_and_preserves_the_file_on_denial() {
    let root = Temp::new();
    let core = super::super::fixture::core(&root.0);
    let config = |command: &str| json!({"providers":{"p":{"kind":"codex","command":command}},"agent_types":{}});
    let permitted = config("legacy-unchanged");
    config::write(&core.config, &permitted).unwrap();
    let result = save_mobile_config(&core, &permitted).await.unwrap();
    assert_eq!(
        result["config"]["providers"]["p"]["command"],
        "legacy-unchanged"
    );
    config::write(&core.config, &config("desktop-updated")).unwrap();
    let before = fs::read(&core.config).unwrap();
    assert_eq!(
        save_mobile_config(&core, &permitted)
            .await
            .unwrap_err()
            .code,
        -32602
    );
    assert_eq!(fs::read(&core.config).unwrap(), before);
    let command = config("codex");
    let saved = save_mobile_config(&core, &command).await.unwrap();
    assert_eq!(saved["config"]["providers"]["p"]["command"], "codex");
    fs::remove_file(&core.config).unwrap();
    assert_eq!(
        load_config(&core).unwrap()["providers"]["p"]["command"],
        "codex"
    );
}

#[test]
fn rc2_compact_events_keep_only_numeric_command_markers() {
    let body = format!(
        "{}[exit code: private data] [exit code: -1] [TIMED OUT AFTER 30MS]",
        "甲".repeat(1050)
    );
    let event = compact(
        &json!({"sessionId":"x","type":"tool.result","data":{"id":"one","toolName":"run_command","result":body}}),
    );
    let data = &event["data"];
    assert!(data.get("result").is_none());
    assert_eq!(
        data["resultPreview"],
        format!("{}\n[TIMED OUT AFTER 30MS]", "甲".repeat(160))
    );
    let event = compact(
        &json!({"sessionId":"x","type":"tool.result","data":{"id":"two","name":"command","result":format!("{}[Exit Code: -9]","x".repeat(1050))}}),
    );
    assert!(field(&event["data"], "resultPreview").ends_with("\n[Exit Code: -9]"));
}

#[test]
fn work_restart_never_resurrects_grants() {
    let root = Temp::new();
    {
        let c = root.db();
        c.execute_batch(
            "INSERT INTO sessions(id,kind,created_at,updated_at) VALUES('g','group',0,0);
          INSERT INTO group_work(id,sid,title,publisher,state,runner,execution,updated) VALUES
          ('w1','g','one','a','active','a','e1',0),('w2','g','two','b','active','b','e2',0),('w3','g','video','c','active','c','e3',0);
            INSERT INTO work_grants(execution,work,member,scope,started_at)
             SELECT execution,id,runner,'request',updated FROM group_work;
            INSERT INTO work_audit(sid,member,run,call_id,tool,work,execution,policy,decision,at)
          VALUES('g','a','run','call','write_file','w1','e1','policy','started',0),
                ('g','c','run','video','generate_video','w3','e3','policy','started',0)",
        )
        .unwrap();
    }
    let c = root.db();
    let state = |id: &str| {
        c.query_row(
            "SELECT state FROM group_work w JOIN work_grants g ON w.execution=g.execution WHERE w.id=? AND g.live=0 AND g.ended='core_restarted'",
            [id],
            |r| r.get::<_, String>(0),
        )
        .unwrap()
    };
    for id in ["w1","w2","w3"]{assert_eq!(state(id),"active");}
    assert_eq!(c.query_row("SELECT decision FROM work_audit WHERE execution='e3'",[],|r|r.get::<_,String>(0)).unwrap(),"unknown");
    assert_eq!(
        c.query_row(
            "SELECT call_id FROM work_audit WHERE execution='e1'",
            [],
            |r| r.get::<_, String>(0)
        )
        .unwrap(),
        "call"
    );
}

#[tokio::test]
async fn work_restart_status_rpc_reports_same_row_core_restarted_and_avoids_false_positive() {
    let root = Temp::new();
    {
        let c = root.db();
        c.execute_batch(
            "INSERT INTO sessions(id,kind,created_at,updated_at) VALUES('g','group',0,0);
          INSERT INTO group_work(id,sid,title,publisher,state,runner,execution,updated) VALUES
          ('w1','g','one','a','active','a','e1',1),
          ('w3','g','video','c','active','c','e3',1),
          ('w4','g','reconciled-then-live','d','active','d','e4_old',1);
          INSERT INTO work_grants(execution,work,member,scope,started_at)
           SELECT execution,id,runner,'request',updated FROM group_work;
          INSERT INTO work_audit(sid,member,run,call_id,tool,work,execution,policy,decision,at)
          VALUES('g','a','run','c1','write_file','w1','e1','policy','started',1),
                ('g','c','run','c3','generate_video','w3','e3','policy','started',1),
                ('g','d','run','c4_old','write_file','w4','e4_old','policy','started',1)",
        )
        .unwrap();
    }
    // Create Core and perform first RPC to run real restart recovery once (core_restarted + video unknown).
    let core = crate::native::fixture::core(&root.0);
    let _ = crate::native::chat::handle(&core, "group.work.list", &json!({"groupId": "g"}))
        .await
        .unwrap()
        .unwrap();
    // After restart recovery, reconcile w4's old execution and start a fresh live execution on w4.
    {
        let c = Connection::open(root.file()).unwrap();
        c.execute_batch(
            "UPDATE work_audit SET decision='operator_reconciled' WHERE execution='e4_old';
          UPDATE group_work SET execution='e4_new', updated=2 WHERE id='w4';
          INSERT INTO work_grants(execution,work,member,scope,live,started_at)
          VALUES('e4_new','w4','d','request',1,2);
          INSERT INTO work_audit(sid,member,run,call_id,tool,work,execution,policy,decision,at)
          VALUES('g','d','run2','c4_new','write_file','w4','e4_new','policy','started',2)",
        )
        .unwrap();
    }
    let listed = crate::native::chat::handle(&core, "group.work.list", &json!({"groupId": "g"}))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(listed["work"].as_array().unwrap().len(), 3);
    let same_row_restart = |detail: &Value| {
        detail["executions"].as_array().into_iter().flatten().any(|e| {
            e["decision"] == "started"
                && e["live"] == false
                && e["endReason"] == "core_restarted"
        })
    };
    let has_unknown = |detail: &Value| {
        detail["executions"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|e| e["decision"] == "unknown")
    };
    let d1 = crate::native::chat::handle(
        &core,
        "group.work.get",
        &json!({"groupId": "g", "id": "w1"}),
    )
    .await
    .unwrap()
    .unwrap();
    assert!(same_row_restart(&d1) && !has_unknown(&d1));
    let d3 = crate::native::chat::handle(
        &core,
        "group.work.get",
        &json!({"groupId": "g", "id": "w3"}),
    )
    .await
    .unwrap()
    .unwrap();
    assert!(!same_row_restart(&d3) && has_unknown(&d3));
    let d4 = crate::native::chat::handle(
        &core,
        "group.work.get",
        &json!({"groupId": "g", "id": "w4"}),
    )
    .await
    .unwrap()
    .unwrap();
    assert!(!same_row_restart(&d4) && !has_unknown(&d4));
}

#[test]
fn work_v21_migrates_existing_groups_without_claiming_from_text() {
    let root = Temp::new();
    {
        let conn = Connection::open(root.file()).unwrap();
        let old = include_str!("schema.sql")
            .split_once("-- Group work is independent")
            .unwrap()
            .0;
        conn.execute_batch(old).unwrap();
        conn.execute_batch("PRAGMA user_version=21;
            INSERT INTO sessions(id,kind,created_at,updated_at) VALUES('legacy','group',1,1);
            INSERT INTO messages(id,seq,session_id,role,content,created_at) VALUES('past',1,'legacy','assistant','【认领 T1】',1);").unwrap();
    }
    let conn = root.db();
    assert_eq!(
        conn.query_row("SELECT count(*) FROM group_work", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        0
    );
    assert_eq!(
        conn.query_row("SELECT content FROM messages WHERE id='past'", [], |r| {
            r.get::<_, String>(0)
        })
        .unwrap(),
        "【认领 T1】"
    );
    assert_eq!(
        root.snapshot()
            .query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        21
    );
}

#[test]
fn work_v22_keeps_existing_event_snapshots() {
    let root = Temp::new();
    let old = Connection::open(root.file()).unwrap();
    old.execute_batch("PRAGMA user_version=22;
        CREATE TABLE work_events(seq INTEGER PRIMARY KEY,sid TEXT,actor TEXT,request TEXT,fingerprint TEXT,result TEXT,UNIQUE(sid,actor,request));
        INSERT INTO work_events VALUES(1,'g','m','r','f','old');").unwrap();
    drop(old);
    let conn = root.db();
    assert!(conn.query_row("SELECT result='old' AND turn_key IS NULL AND action IS NULL FROM work_events WHERE seq=1",[],|r| r.get::<_,bool>(0)).unwrap());
}

#[test]
fn closure_v24_upgrade_closes_orphans_and_keeps_verified_backup() {
    let root = Temp::new();
    let old = Connection::open(root.file()).unwrap();
    old.execute_batch(
        &include_str!("schema.sql")
            .replace(", request_id TEXT", "")
            .replace(
                "CREATE INDEX IF NOT EXISTS work_by_request ON group_work(sid,request_id,state);",
                "",
            ),
    )
    .unwrap();
    old.execute_batch("PRAGMA user_version=24;
        INSERT INTO sessions(id,kind,created_at,updated_at) VALUES('g','group',1,1);
        INSERT INTO group_work(id,sid,title,publisher,state,updated) VALUES
        ('a','g','check','p','open',1),('b','g','check','p','submitted',1),('c','g','check','p','done',1);").unwrap();
    drop(old);
    let db = root.db();
    assert_eq!(db.query_row("SELECT count(*) FROM group_work WHERE state='open' AND runner IS NULL AND request_id IS NULL",[],|r|r.get::<_,i64>(0)).unwrap(),2);
    assert_eq!(
        root.snapshot()
            .query_row(
                "SELECT count(*) FROM group_work WHERE state='open'",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
        1
    );
}

#[test]
fn work_v23_preserves_existing_tasks_without_criteria() {
    let root = Temp::new();
    let old = Connection::open(root.file()).unwrap();
    old.execute_batch(&include_str!("schema.sql").replace(", acceptance TEXT", ""))
        .unwrap();
    old.execute_batch("PRAGMA user_version=23;
        INSERT INTO sessions(id,kind,created_at,updated_at) VALUES('g','group',1,1);
        INSERT INTO group_work(id,sid,title,publisher,state,updated) VALUES('w','g','prior','a','open',1);").unwrap();
    drop(old);
    let conn = root.db();
    assert!(
        conn.query_row(
            "SELECT title='prior' AND acceptance IS NULL FROM group_work WHERE id='w'",
            [],
            |r| r.get::<_, bool>(0)
        )
        .unwrap()
    );
}

#[test]
fn cross_group_migration_rollback_and_reopen() {
    let tmp = Temp::new();
    let c = tmp.db();
    c.execute_batch("DROP INDEX children_by_parent; ALTER TABLE sessions DROP COLUMN parent_group_id; CREATE TABLE children_by_parent (id TEXT); PRAGMA user_version=26;").unwrap();
    drop(c);
    assert!(open(&tmp.0, &tmp.0.join("config.json")).is_err());
    let c = Connection::open(tmp.file()).unwrap();
    for db in [&c, &tmp.snapshot()] {
        assert_eq!(
            db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            26
        );
        assert!(db.prepare("SELECT parent_group_id FROM sessions").is_err());
    }
    c.execute_batch("DROP TABLE children_by_parent").unwrap();
    drop(c);
    for _ in 0..2 {
        let db = tmp.db();
        assert_eq!(
            db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            database::VERSION
        );
        db.prepare("SELECT parent_group_id,auto_title FROM sessions").unwrap();
    }
}

#[test]
fn external_templates_recommend_available_coding_tools_without_changing_saved_choices() {
    let root = Temp::new();
    let core = super::super::fixture::core(&root.0);
    let cfg = json!({
        "providers":{"gateway":{}, "c":{"kind":"codex"}, "a":{"kind":"antigravity"}},
        "agent_types":{"existing":{"provider":"c","tools":["read_file"],"tools_explicit":true}}
    });
    config::write(&core.config, &cfg).unwrap();
    let before = fs::read(&core.config).unwrap();
    let list = templates::list(&core, &cfg, &json!({
        "includeLocalCodex":true, "includeLocalAntigravity":true
    })).unwrap();
    let targets = list["executionTargets"].as_array().unwrap();
    let recommendations = |kind: &str| {
        targets.iter().find(|row| row["kind"] == kind).map(|row| &row["recommendedTools"])
    };
    let expected = recommendations("gateway").unwrap();
    for (kind, available) in [
        ("codex", true),
        ("antigravity", true),
        ("localCodex", providers::codex_path().is_some()),
        ("localAntigravity", super::super::chat::external::acp::path().is_some()),
    ] {
        let tools = recommendations(kind);
        assert_eq!(tools.is_some(), available, "{kind}");
        let Some(tools) = tools else { continue };
        assert_eq!(tools, expected, "{kind}");
        for name in ["read_file", "write_file", "edit_file", "run_command", "glob_file",
            "list_dir", "grep_file", "job_output", "job_list", "job_kill"] {
            assert_eq!(tools.as_array().unwrap().iter().any(|v| v == name),
                super::super::tools::available(name), "{kind} {name}");
        }
    }
    assert_eq!(list["templates"][0]["tools"], json!(["read_file"]));
    assert_eq!(fs::read(&core.config).unwrap(), before);
}

#[tokio::test]
async fn antigravity_legacy_and_mobile_command_scope() {
    let root = Temp::new();
    let core = super::super::fixture::core(&root.0);
    let mut config = json!({"providers":{"legacy":{"kind":"codex"},"work":{"kind":"antigravity","command":"E:/Custom CLI/agy.exe"}},"agent_types":{"local":{"provider":"@local/antigravity","model":""}}});
    config::write(&core.config, &config).unwrap();
    let list = templates::list(&core, &config, &json!({"includeLocalAntigravity":true})).unwrap();
    assert_eq!(list["localAntigravity"], "@local/antigravity");
    assert!(
        list["executionTargets"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["kind"] == "antigravity" && v["provider"] == "work")
    );
    let saved = save_mobile_config(&core, &config).await.unwrap();
    assert_eq!(saved["config"]["providers"]["legacy"]["kind"], "codex");
    let bytes = fs::read(&core.config).unwrap();
    config["providers"]["work"]["command"] = json!("E:/untrusted/new.exe");
    assert!(save_mobile_config(&core, &config).await.is_err());
    assert_eq!(fs::read(&core.config).unwrap(), bytes);
}

#[test]
fn acp_cache_is_bound_to_provider_command() {
    let mut cfg = json!({"providers":{"p":{"kind":"antigravity","command":"E:/CLI A/agy.exe","models":[{"id":"old"}]}},"agent_types":{}});
    let table = |command: &str| json!({"providers":{"p":{"kind":"antigravity","command":command}}});
    providers::save(&mut cfg, &table("E:/CLI A/agy.exe")).unwrap();
    assert_eq!(cfg["providers"]["p"]["models"][0]["id"], "old");
    let mut switched = table("E:/CLI B/agy.exe");
    switched["providers"]["p"]["models"] = json!([{"id":"old"}]);
    providers::save(&mut cfg, &switched).unwrap();
    assert!(
        cfg["providers"]["p"]["models"]
            .as_array()
            .is_none_or(Vec::is_empty)
    );
}

#[test]
fn usage_upgrade_and_interrupted_recovery() {
    let tmp = Temp::new();
    let c = tmp.db();
    c.execute_batch("DROP TABLE gateway_attempts; PRAGMA user_version=27; INSERT INTO sessions(id,created_at,updated_at) VALUES('legacy',1,1);").unwrap();
    drop(c);
    let c = tmp.db();
    let old = tmp.snapshot();
    assert_eq!(
        old.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        27
    );
    assert!(old.prepare("SELECT * FROM gateway_attempts").is_err());
    assert_eq!(
        old.query_row("SELECT id FROM sessions", [], |r| r.get::<_, String>(0))
            .unwrap(),
        "legacy"
    );
    c.execute_batch("INSERT INTO gateway_attempts(attempt_id,session_id,run_id,status,record) VALUES('a','legacy','r','pending','{}'), ('b','legacy','r','completed','{}');").unwrap();
    drop(c);
    let c = tmp.db();
    for (id, status) in [("a", "interrupted"), ("b", "completed")] {
        assert_eq!(
            c.query_row(
                "SELECT status FROM gateway_attempts WHERE attempt_id=?",
                [id],
                |r| r.get::<_, String>(0)
            )
            .unwrap(),
            status
        );
    }
}


#[test]
fn runtime_transport_public_and_member_cursors_respect_receipts() {
    let root = Temp::new();
    let db = root.db();
    seed(&db);
    db.execute_batch("UPDATE messages SET author='outside' WHERE seq=1;
        INSERT INTO group_members(id,group_session_id,name,template_name,created_at,removed_at)
            VALUES('A','g','A','test',1,12),('B','g','B','test',1,null);
        INSERT INTO send_receipts(session_id,client_send_id,kind,fingerprint,status)
            VALUES('g','client','group','proof','completed');
        INSERT INTO independent_callers(id,name,created) VALUES('caller','Codex',1);
        INSERT INTO external_participants(id,target,source,member,name,can_read,can_send,can_delegate,after_seq)
            VALUES('outside','g','@caller','caller','Codex',1,1,1,0);
        INSERT INTO delegations(id,source,member,client_key,fingerprint,operation,target,participant,
            target_send,trigger_seq,status,created)
            VALUES('d','@caller','caller','key','proof','send','g','outside','client',1,'completed',1);
        INSERT INTO group_task_evidence(group_id,client_send_id,kind,ref)
            VALUES('g','client','publicMessages','5'),('g','client','toolSummaries','local');
        INSERT INTO messages(id,seq,session_id,role,content,created_at,visibility,author)
            VALUES ('z',4,'g','user','other',15,'public',NULL),
                   ('y',6,'g','assistant','private',16,'private-to-author','B');").unwrap();
    let query=|p:&Value|messages::query(&db,p,"g",true);
    let latest=query(&json!({"pageSize":1,"publicOnly":true,"presentationFor":["client"]})).unwrap();
    assert_eq!(latest["presentationUpdates"]["5"]["questionSeq"],1);
    assert_eq!(latest["messages"][0]["seq"],5);
    assert_eq!(latest["messages"][0]["presentation"]["questionSeq"],1);
    assert_eq!(latest["prevCursor"],5);
    assert!(latest["nextCursor"].is_null());
    let parent=query(&json!({"pageSize":1,"publicOnly":true,"before":2,"omitActivity":true})).unwrap();
    assert_eq!(parent["messages"][0]["clientSendId"],"client");
    assert_eq!(parent["messages"][0]["hasProcess"],true);
    assert!(parent["groupActivities"].is_null());
    assert!(parent["prevCursor"].is_null());
    let member=query(&json!({"pageSize":10,"privateMemberId":"A"})).unwrap();
    assert_eq!(member["messages"].as_array().unwrap().len(),1);
    assert_eq!(member["messages"][0]["seq"],3);
    assert!(member["groupWorkEvents"].is_null());
    assert!(member["prevCursor"].is_null() && member["nextCursor"].is_null());
    assert!(query(&json!({"pageSize":1,"privateMemberId":"missing"})).is_err());
    assert!(query(&json!({"pageSize":1,"privateMemberId":"A","publicOnly":true})).is_err());
}

#[test]
fn runtime_transport_pages_account_for_escaping_and_resume_both_ways() {
    let root = Temp::new();
    let db=root.db();
    seed(&db);
    // The two raw messages fit together. Escaping the JSON would exceed
    // 48 MiB. Private rows in the gap must not affect either cursor.
    let content = "\"\\".repeat(7*1024*1024);
    db.execute("UPDATE messages SET content=? WHERE visibility='public'",[&content]).unwrap();
    for (anchor, cursor, param, seq, other) in [
        ("head","nextCursor","cursor",1,5),("tail","prevCursor","before",5,1)
    ] {
        let mut p=json!({"pageSize":3,"publicOnly":true,"anchor":anchor,"bytePaging":true});
        let page = messages::query(&db,&p,"g",true).unwrap();
        assert_eq!(page["messages"].as_array().unwrap().len(),1);
        assert_eq!(page[cursor],seq);
        assert!(serde_json::to_vec(&page).unwrap().len()<crate::pipe::MAX_TEXT);
        p[param]=page[cursor].clone();
        let next=messages::query(&db,&p,"g",true).unwrap();
        assert_eq!(next["messages"][0]["seq"],other);
        assert!(next[cursor].is_null());
    }
}

#[test]
fn runtime_transport_oversized_result_chunks_rejoin_without_replay() {
    let mut p=json!({"sessionId":"s","toolCallId":"c","detailRef":"r","bytePaging":true,"memberId":"A"});
    let value=json!({"id":"c","result":"中😀\\\"".repeat(5*1024*1024)});
    let original=serde_json::to_string(&value).unwrap();
    assert!(original.len()>crate::pipe::MAX_TEXT);
    let mut raw=String::new();
    loop {
        let part=messages::wire_page("tool.detail",&p,value.clone()).unwrap();
        assert_eq!(part["offset"],raw.len());
        assert_eq!(part["totalBytes"],original.len());
        let envelope=json!({"jsonrpc":"2.0","id":42,"result":part}).to_string();
        assert!(envelope.len()<=crate::pipe::MAX_TEXT && crate::pipe::fits_text_frame(&envelope));
        raw.push_str(part["jsonChunk"].as_str().unwrap());
        if part["nextOffset"].is_null(){break}
        p["version"]=part["version"].clone();
        p["offset"]=part["nextOffset"].clone();
    }
    assert!(raw==original);
    assert!(messages::wire_page("tool.detail",&p,json!({"id":"changed"})).is_err());
    p["offset"]=json!(-1);
    assert!(messages::wire_page("tool.detail",&p,value).is_err());
    // A different query or a different member cannot reuse the version.
    p["memberId"]=json!("B");
    assert!(messages::wire_page("message.query",&p,Value::Null).is_err());
}

#[test]
fn video_generation_target_round_trips_and_keeps_image_and_video_analysis_unchanged() {
    let root = Temp::new();
    let core = super::super::fixture::core(&root.0);
    let data = json!({
        "providers": {
            "alpha": {"provider_id": "prov-a", "video_generation":true, "api_key": "secret-a", "base_url": "https://a.example.test",
                "models": [{"id": "shared/video-1", "modalities": {"input": ["text"], "output": ["video"]}},
                    {"id": "alpha/input-only", "modalities": {"input": ["video"], "output": ["text"]}}],
                "video_models": ["alpha/only"]},
            "beta": {"provider_id": "prov-b", "video_generation":true, "api_key": "secret-b", "base_url": "https://b.example.test",
                "models": [{"id": "shared/video-1", "modalities": {"input": ["text"], "output": ["video"]}}]},
        },
        "agent_types": {"general": {"provider": "alpha", "model": "m"}},
        "image_generation_default": {"provider_id": "prov-a", "model": "img-only", "source": "manual"},
        "video_analysis_default": {"provider_id": "prov-a", "model": "shared/video-1"},
    });
    config::write(&core.config, &data).unwrap();
    let get = || config::handle(&core, "config.get", &json!({})).unwrap();
    let initial = get();
    assert!(initial["video_generation_default"].is_null());
    assert_eq!(initial["video_generation"]["default"]["available"], false);
    let candidates = initial["video_generation"]["candidates"].as_array().unwrap();
    let fixed: Vec<_> = candidates
        .iter()
        .filter(|c| c["source"] == "catalog")
        .map(|c| (c["provider_id"].as_str().unwrap(), c["model"].as_str().unwrap()))
        .collect();
    assert_eq!(fixed, vec![("prov-a", "shared/video-1"), ("prov-a", "alpha/only"), ("prov-b", "shared/video-1")]);
    assert_eq!(candidates.iter().filter(|c| c["source"] == "default").count(), 2);
    assert!(!initial.to_string().contains("secret-a"));
    // 旧生图默认与视频画面分析保持不变，且不作为视频生成候选。
    assert_eq!(initial["image_generation_default"]["model"], "img-only");
    assert_eq!(initial["video_analysis_default"]["model"], "shared/video-1");
    assert!(!initial["video_generation"].to_string().contains("img-only"));
    assert!(!initial["video_generation"].to_string().contains("input-only"));

    let route=json!({"provider_id":"prov-a","source":"default","model":""});
    config::handle(&core,"videoGeneration.setDefault",&json!({"target":route})).unwrap();
    assert_eq!(get()["video_generation_default"],route);

    // 同名来源按稳定 provider_id 绑定；错误目标拒绝且不落盘。
    let saved = config::handle(&core, "videoGeneration.setDefault", &json!({"target": {"provider_id": "prov-b", "model": "shared/video-1", "source": "catalog"}})).unwrap();
    assert_eq!(saved["target"], json!({"provider_id": "prov-b", "model": "shared/video-1", "source": "catalog"}));
    let before = fs::read(&core.config).unwrap();
    for bad in [
        json!({"provider_id": "prov-b", "model": "alpha/only", "source": "catalog"}),
        json!({"provider_id": "prov-a", "model": "shared/video-1", "source": "default"}),
        json!({"provider_id": "prov-a", "model": "", "source": "default", "note": "x"}),
        json!({"provider_id": "missing", "model": "shared/video-1", "source": "catalog"}),
        json!({"provider_id": "prov-a", "model": "shared/video-1", "source": "catalog", "note": "private"}),
    ] {
        assert!(config::handle(&core, "videoGeneration.setDefault", &json!({"target": bad})).is_err(), "{bad}");
    }
    assert_eq!(fs::read(&core.config).unwrap(), before);
    let after = get();
    assert_eq!(after["video_generation_default"], json!({"provider_id": "prov-b", "model": "shared/video-1", "source": "catalog"}));
    assert_eq!(after["video_generation"]["default"]["available"], true);
    assert_eq!(after["image_generation_default"]["model"], "img-only");

    // 模板跟随/覆盖/清空与派生；旧生图覆盖互不影响。
    let created = config::handle(&core, "template.save", &json!({"name": "viewer", "provider": "alpha", "model": "m", "tools": [],
        "videoGenerationModel": {"provider_id": "prov-a", "model": "alpha/only", "source": "catalog"}})).unwrap();
    assert_eq!(created["template"]["video_generation_model"], json!({"provider_id": "prov-a", "model": "alpha/only", "source": "catalog"}));
    assert!(created["template"].get("image_generation_model").is_none());
    let derived = config::handle(&core, "template.derive", &json!({"source": "viewer", "name": "viewer2", "changes": {}})).unwrap();
    assert_eq!(derived["template"]["video_generation_model"]["model"], "alpha/only");
    let patched = config::handle(&core, "template.patch", &json!({"name": "viewer", "changes": {"videoGenerationModel": null}})).unwrap();
    assert!(patched["template"].get("video_generation_model").is_none());
    let kept = config::handle(&core, "template.patch", &json!({"name": "viewer2", "changes": {"systemPrompt": "x"}})).unwrap();
    assert_eq!(kept["template"]["video_generation_model"]["model"], "alpha/only");
    let both = config::handle(&core, "template.patch", &json!({"name": "viewer", "changes": {
        "imageGenerationModel": {"provider_id": "prov-a", "model": "img-only", "source": "manual"},
        "videoGenerationModel": {"provider_id": "prov-b", "model": "shared/video-1", "source": "catalog"}}})).unwrap();
    assert_eq!(both["template"]["image_generation_model"]["model"], "img-only");
    assert_eq!(both["template"]["video_generation_model"]["provider_id"], "prov-b");

    // 清除默认（null）；目标消失时读回给出禁用原因；配置文件里多余 note 被丢弃且不读回。
    assert_eq!(config::handle(&core, "videoGeneration.setDefault", &json!({"target": null})).unwrap()["target"], Value::Null);
    assert!(get()["video_generation_default"].is_null());
    let mut cfg: Value = serde_json::from_slice(&fs::read(&core.config).unwrap()).unwrap();
    cfg["video_generation_default"] = json!({"provider_id": "gone", "model": "shared/video-1", "source": "catalog"});
    config::write(&core.config, &cfg).unwrap();
    let unavailable = get();
    assert_eq!(unavailable["video_generation"]["default"]["available"], false);
    assert!(unavailable["video_generation"]["default"]["reason"].as_str().unwrap().contains("不存在"));
    cfg["video_generation_default"] = json!({"provider_id": "prov-a", "model": "shared/video-1", "source": "catalog", "note": "do-not-share"});
    config::write(&core.config, &cfg).unwrap();
    let clean = get();
    assert_eq!(clean["video_generation_default"], json!({"provider_id": "prov-a", "model": "shared/video-1", "source": "catalog"}));
    assert!(!clean.to_string().contains("do-not-share"));
    assert_eq!(clean["video_generation"]["default"]["available"], true);
}

#[test]
fn usage_thresholds_patch_preserves_raw_legacy_values() {
    let root = Temp::new();
    let core = super::super::fixture::core(&root.0);
    let cfg = json!({"providers":{"p":{"provider_id":"id","api_key":"example","base_url":"https://example.invalid","models":[{"id":"m","context_window":9000}]}},
        "agent_types":{"general":{"model":"m","provider":"p","tools":[],"compaction_wait_threshold_percent":"old"}}});
    config::write(&core.config, &cfg).unwrap();
    let patch = |changes: Value| {
        config::handle(
            &core,
            "template.patch",
            &json!({"name":"general","changes":changes}),
        )
    };
    let result = patch(json!({"systemPrompt":"updated"})).unwrap();
    assert_eq!(result["template"]["compaction_wait_threshold_percent"], 75);
    assert_eq!(result["template"]["compaction_threshold_percent"], 25);
    let saved = load_config(&core).unwrap();
    let stored = &saved["agent_types"]["general"];
    assert_eq!(stored["compaction_wait_threshold_percent"], "old");
    assert!(stored.get("compaction_threshold_percent").is_none());
    for field in [
        "compactionThresholdPercent",
        "compactionWaitThresholdPercent",
    ] {
        for input in [json!(0), json!(101), json!("5"), json!(4.3), json!(null)] {
            assert!(patch(json!({field:input})).is_err());
            assert_eq!(load_config(&core).unwrap(), saved);
        }
    }
}

#[test]
fn history_upgrade_from_v36_is_atomic_and_idempotent(){
    let dir=Temp::new();
    {
        let db=Connection::open(dir.file()).unwrap();
        db.execute_batch(include_str!("schema.sql")).unwrap();
        assert!(!db.table_exists(None,"history_events").unwrap());
        db.execute_batch("PRAGMA user_version=36;
          CREATE TRIGGER invalidate_summary_on_rename AFTER UPDATE OF name ON group_members
          BEGIN UPDATE summary_nodes SET source_proof=NULL; END;
          INSERT INTO sessions(id,kind,created_at,updated_at) VALUES('g','group',0,0);
          INSERT INTO group_members(id,group_session_id,name,template_name,created_at) VALUES('m','g','start','general',0);
          INSERT INTO messages(id,session_id,seq,role,content,created_at) VALUES('before','g',1,'user','一  二',0);
          INSERT INTO summary_nodes(session_id,member_id,level,start_seq,end_seq,node_type,covered_min_seq,covered_max_seq,summary_json,source_proof)
            VALUES('g','m',2,1,1,'summary',1,1,'{}','saved');").unwrap();
    }
    for _ in 0..2 {
        let db=dir.db();
        db.execute("UPDATE group_members SET name='new'",[]).unwrap();
        assert_eq!(db.query_row("PRAGMA user_version",[],|r|r.get::<_,i64>(0)).unwrap(),37);
        assert_eq!(db.query_row("SELECT count(*) FROM summary_originals o JOIN summary_nodes n ON o.node=n.id WHERE proof='saved' AND n.source_proof=proof",[],|r|r.get::<_,i64>(0)).unwrap(),1);
        assert_eq!(db.query_row("SELECT content FROM messages WHERE id='before'",[],|r|r.get::<_,String>(0)).unwrap(),"一  二");
        assert!(!dir.0.join("backups").exists());
    }
}

#[test]
fn reopen_v37_rebuilds_old_triggers_adds_indexes_enables_wal_and_stops_phantom_revisions() {
    let dir = Temp::new();
    // Construct an already-v37 database carrying the pre-fix triggers and lacking the new indexes.
    {
        let db = dir.db();
        db.execute_batch("
          DROP TRIGGER IF EXISTS history_before_edit;
          CREATE TRIGGER history_before_edit BEFORE UPDATE OF
            seq,session_id,content,role,author,visibility,attachments,tool_calls,thinking_json,display_parts,token_count,output_token_count ON messages
          BEGIN
            INSERT INTO history_messages(sid,message,number,author,visibility,role,content,tools,thinking,attachments,created,display,input_tokens,output_tokens)
            VALUES(OLD.session_id,OLD.id,OLD.seq,OLD.author,OLD.visibility,OLD.role,OLD.content,OLD.tool_calls,OLD.thinking_json,OLD.attachments,OLD.created_at,OLD.display_parts,OLD.token_count,OLD.output_token_count);
          END;
          DROP INDEX IF EXISTS work_audit_work;
          DROP INDEX IF EXISTS history_attempt_kind;
          DROP INDEX IF EXISTS messages_with_attachments;
        ").unwrap();
        assert_eq!(db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), 37);
    }
    // Reopen through database::open: WAL must be active, old trigger replaced, new indexes created.
    let db = dir.db();
    let mode: String = db.query_row("PRAGMA journal_mode", [], |r| r.get(0)).unwrap();
    assert!(mode.eq_ignore_ascii_case("wal"), "expected WAL mode, got {mode}");
    for idx in ["work_audit_work", "work_grants_work", "history_attempt_kind", "messages_with_attachments"] {
        let exists: bool = db
            .query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='index' AND name=?1)", [idx], |r| r.get(0))
            .unwrap();
        assert!(exists, "missing index {idx} after reopening v37 db");
    }
    db.execute_batch("
      INSERT INTO sessions(id,kind,created_at,updated_at) VALUES('p','group',0,0),('g','group',0,0);
      INSERT INTO external_participants(id,target,source,member,name,can_read,can_send,can_delegate,after_seq) VALUES('ext1','g','p','pm1','Codex',1,1,0,0);
      INSERT INTO messages(id,session_id,role,content,created_at,author) VALUES('m1','g','user','hello',0,NULL);
      UPDATE messages SET seq=rowid WHERE id='m1' AND seq IS NULL;
      INSERT INTO messages(id,session_id,role,content,created_at,author) VALUES('m2','g','user','from-ext',0,'ext1');
      UPDATE messages SET seq=rowid WHERE id='m2' AND seq IS NULL;
    ").unwrap();
    // Zero phantom revisions for initial seq assignment; external label frozen on INSERT.
    let rev_count: i64 = db.query_row("SELECT count(*) FROM history_messages", [], |r| r.get(0)).unwrap();
    assert_eq!(rev_count, 0, "new message seq assignment must not create phantom revisions");
    let label: String = db.query_row("SELECT label FROM history_labels WHERE message='m2'", [], |r| r.get(0)).unwrap();
    assert!(label.contains("Codex"), "unexpected external label: {label}");
    // Genuine post-seq content edit still records a revision.
    db.execute("UPDATE messages SET content='edited' WHERE id='m1'", []).unwrap();
    let rev_after_edit: i64 = db.query_row("SELECT count(*) FROM history_messages WHERE message='m1' AND number IS NOT NULL", [], |r| r.get(0)).unwrap();
    assert_eq!(rev_after_edit, 1);
}

/// A pre-existing v37 root holds none of the three additive tables. Reopening
/// must install them and the immutable owner trigger without touching the
/// existing column layouts.
#[test]
fn v37_reopen_installs_lifecycle_tables_and_immutable_owner_trigger() {
    let dir = Temp::new();
    let db = dir.db();
    db.execute_batch(
        "DROP TRIGGER immutable_session_owner;
         DROP TABLE session_archives;
         DROP TABLE session_ownership;
         DROP TABLE caller_group_policies;",
    )
    .unwrap();
    assert_eq!(db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), 37);
    drop(db);
    let db = dir.db();
    for table in ["caller_group_policies", "session_ownership", "session_archives"] {
        assert!(db.table_exists(None, table).unwrap(), "missing {table}");
    }
    assert!(db.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='trigger' AND name='immutable_session_owner')", [], |r| r.get::<_, bool>(0)).unwrap());
    // Positional inserts against the untouched independent_callers layout still work.
    db.execute("INSERT INTO independent_callers VALUES('legacy','Legacy',1,NULL)", []).unwrap();
    db.execute("INSERT INTO sessions(id,created_at,updated_at) VALUES('s1',1,1)", []).unwrap();
    db.execute("INSERT INTO session_ownership(session_id,created_by_caller_id,created_at) VALUES('s1','legacy',1)", []).unwrap();
    // Ownership is write-once: every UPDATE is refused by the trigger.
    assert!(db.execute("UPDATE session_ownership SET created_by_caller_id='legacy' WHERE session_id='s1'", []).is_err());
    assert!(db.execute("UPDATE session_ownership SET created_at=2 WHERE session_id='s1'", []).is_err());
    assert_eq!(db.query_row("SELECT created_by_caller_id FROM session_ownership WHERE session_id='s1'", [], |r| r.get::<_, String>(0)).unwrap(), "legacy");
    // The DDL constraints hold: quota bounds and the archive kind enum.
    assert!(db.execute("INSERT INTO caller_group_policies(caller,max_active_groups,updated_at) VALUES('legacy',0,1)", []).is_err());
    assert!(db.execute("INSERT INTO caller_group_policies(caller,max_active_groups,updated_at) VALUES('legacy',201,1)", []).is_err());
    assert!(db.execute("INSERT INTO session_archives(session_id,archived_at,archived_by_kind) VALUES('s1',1,'nobody')", []).is_err());
    db.execute("INSERT INTO session_archives(session_id,archived_at,archived_by_kind,archived_by_id) VALUES('s1',1,'caller','legacy')", []).unwrap();
    drop(db);
    // Reopening again keeps exactly one row and the same owner.
    let db = dir.db();
    assert_eq!(db.query_row("SELECT created_by_caller_id FROM session_ownership WHERE session_id='s1'", [], |r| r.get::<_, String>(0)).unwrap(), "legacy");
    assert_eq!(db.query_row("SELECT archived_by_kind FROM session_archives WHERE session_id='s1'", [], |r| r.get::<_, String>(0)).unwrap(), "caller");
}

#[test]
fn v37_reopen_installs_prompt_group_fragments() {
    let dir = Temp::new();
    let db = dir.db();
    db.execute_batch("DROP TABLE prompt_group_fragments;").unwrap();
    assert_eq!(db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), 37);
    drop(db);
    // An already-current v37 root receives the additive table on reopen.
    let db = dir.db();
    assert!(db.table_exists(None, "prompt_group_fragments").unwrap());
    db.execute("INSERT INTO sessions(id,created_at,updated_at) VALUES('s1',1,1)", []).unwrap();
    db.execute("INSERT INTO prompt_group_fragments(session_id,position,scene_id,item_id,revision) VALUES('s1',0,'S','F',1)", []).unwrap();
    // Primary key (session_id, position) and the session foreign key hold.
    assert!(db.execute("INSERT INTO prompt_group_fragments(session_id,position,scene_id,item_id,revision) VALUES('s1',0,'S','G',1)", []).is_err());
    assert!(db.execute("INSERT INTO prompt_group_fragments(session_id,position,scene_id,item_id,revision) VALUES('missing',0,'S','F',1)", []).is_err());
    db.execute("DELETE FROM sessions WHERE id='s1'", []).unwrap();
    assert_eq!(db.query_row("SELECT count(*) FROM prompt_group_fragments", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
}

#[test]
fn caller_register_grants_nothing_and_policy_set_updates_partially() {
    let dir = Temp::new();
    fs::write(
        dir.0.join("config.json"),
        json!({
            "version":1,
            "providers":{"P":{"api_key":"test","base_url":"https://example.invalid/v1",
                "models":[{"id":"m","context_window":128000}]}},
            "agent_types":{"general":{"provider":"P","model":"m","system_prompt":"fixture",
                "input_modalities":["text"],"max_context_tokens":8192,"tools":["read_file"]}}
        })
        .to_string(),
    )
    .unwrap();
    let core = crate::native::fixture::core(&dir.0);
    let admin = |method: &str, p: Value| crate::native::chat::independent::admin(&core, method, &p);
    let registered = admin("caller.register", json!({"name":"Codex"})).unwrap();
    let caller = registered["callerId"].as_str().unwrap().to_owned();
    // Registration alone leaves no policy row: every switch stays off.
    let listed = admin("caller.list", json!({})).unwrap();
    assert_eq!(listed["callers"][0]["policy"], json!({
        "canCreateGroup": false, "canArchiveOwnGroup": false, "maxActiveGroups": 20,
        "allowedWorkspaces": [], "allowedTemplates": []
    }));
    assert_eq!(listed["callers"][0]["activeOwnedGroups"], 0);
    {
        let c = core.db.lock().unwrap();
        assert_eq!(c.query_row("SELECT count(*) FROM caller_group_policies", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
    }
    let workspace = dir.0.join("ws");
    fs::create_dir_all(&workspace).unwrap();
    let plain = workspace.to_string_lossy().into_owned();
    let first = admin(
        "caller.policy.set",
        json!({"callerId":caller,"canCreateGroup":true,"allowedTemplates":["general"],
            "allowedWorkspaces":[plain.clone(), format!("{plain}/.")]}),
    )
    .unwrap();
    assert_eq!(first["policy"]["canCreateGroup"], true);
    assert_eq!(first["policy"]["canArchiveOwnGroup"], false);
    assert_eq!(first["policy"]["maxActiveGroups"], 20);
    // Canonical path without the Windows verbatim prefix, deduplicated.
    assert_eq!(first["policy"]["allowedWorkspaces"], json!([plain]));
    assert_eq!(first["policy"]["allowedTemplates"], json!(["general"]));
    // Omitting fields keeps the stored policy; only an explicit [] clears a list.
    let partial = admin("caller.policy.set", json!({"callerId":caller,"maxActiveGroups":5})).unwrap();
    assert_eq!(partial["policy"]["canCreateGroup"], true);
    assert_eq!(partial["policy"]["allowedTemplates"], json!(["general"]));
    assert_eq!(partial["policy"]["maxActiveGroups"], 5);
    let cleared = admin("caller.policy.set", json!({"callerId":caller,"allowedTemplates":[],"allowedWorkspaces":[]})).unwrap();
    assert_eq!(cleared["policy"]["allowedTemplates"], json!([]));
    assert_eq!(cleared["policy"]["allowedWorkspaces"], json!([]));
    assert_eq!(cleared["policy"]["maxActiveGroups"], 5);
    // Every malformed or unknown field is refused, never coerced.
    for bad in [
        json!({"callerId":caller,"maxActiveGroups":0}),
        json!({"callerId":caller,"maxActiveGroups":201}),
        json!({"callerId":caller,"maxActiveGroups":20.5}),
        json!({"callerId":caller,"maxActiveGroups":"20"}),
        json!({"callerId":caller,"maxActiveGroups":true}),
        json!({"callerId":caller,"canCreateGroup":"yes"}),
        json!({"callerId":caller,"allowedWorkspaces":"C:/"}),
        json!({"callerId":caller,"allowedWorkspaces":[123]}),
        json!({"callerId":caller,"allowedWorkspaces":[""]}),
        json!({"callerId":caller,"allowedWorkspaces":["Z:/no/such/dir/here"]}),
        json!({"callerId":caller,"allowedTemplates":[""]}),
        json!({"callerId":caller,"allowedTemplates":["ghost"]}),
        json!({"callerId":"missing","canCreateGroup":true}),
        json!({"callerId":caller,"author":"x"}),
    ] {
        assert!(admin("caller.policy.set", bad.clone()).is_err(), "{bad}");
    }
    // Shrinking the quota below the current count blocks new groups but never archives one.
    {
        let c = core.db.lock().unwrap();
        for index in 0..2 {
            let id = format!("owned-{index}");
            c.execute("INSERT INTO sessions(id,title,kind,created_at,updated_at) VALUES(?1,'G','group',1,1)", [&id]).unwrap();
            c.execute("INSERT INTO session_ownership(session_id,created_by_caller_id,created_at) VALUES(?1,?2,1)", params![id, caller]).unwrap();
        }
    }
    let shrunk = admin("caller.policy.set", json!({"callerId":caller,"maxActiveGroups":1})).unwrap();
    assert_eq!(shrunk["policy"]["maxActiveGroups"], 1);
    assert_eq!(shrunk["activeOwnedGroups"], 2);
    {
        let c = core.db.lock().unwrap();
        assert_eq!(c.query_row("SELECT count(*) FROM session_archives", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
    }
    admin("caller.revoke", json!({"callerId":caller})).unwrap();
    assert!(admin("caller.policy.set", json!({"callerId":caller,"canCreateGroup":true})).is_err());
}

#[tokio::test]
async fn group_archive_needs_every_idle_condition_and_restore_returns_to_the_list() {
    use crate::native::store::handle as store;
    let dir = Temp::new();
    let core = crate::native::fixture::core(&dir.0);
    core.db
        .lock()
        .unwrap()
        .execute_batch(
            "INSERT INTO sessions(id,title,kind,created_at,updated_at) VALUES('g1','G','group',1,1);
             INSERT INTO sessions(id,title,kind,created_at,updated_at,parent_group_id) VALUES('child','C','group',1,1,'g1');
             INSERT INTO independent_callers VALUES('one','one',1,NULL);
             INSERT INTO session_ownership(session_id,created_by_caller_id,created_at) VALUES('g1','one',1);",
        )
        .unwrap();
    // (7) an unarchived child group blocks archiving.
    let child = store(&core, "group.archive", &json!({"groupId":"g1"})).await.unwrap().unwrap_err();
    assert!(child.message.starts_with("has_children"), "{}", child.message);
    // (6) an active delegation blocks archiving.
    {
        let c = core.db.lock().unwrap();
        c.execute_batch(
            "DELETE FROM sessions WHERE id='child';
             INSERT INTO delegations(id,source,member,client_key,fingerprint,operation,target,participant,target_send,trigger_seq,status,created)
             VALUES('d1','origin','m','k','f','send','g1','p','send-1',0,'accepted',1);",
        )
        .unwrap();
    }
    let delegation = store(&core, "group.archive", &json!({"groupId":"g1"})).await.unwrap().unwrap_err();
    assert!(delegation.message.contains("委托"), "{}", delegation.message);
    // (5) a live work grant blocks archiving.
    {
        let c = core.db.lock().unwrap();
        c.execute_batch(
            "DELETE FROM delegations;
             INSERT INTO group_members(id,group_session_id,name,template_name,created_at) VALUES('m1','g1','甲','general',1);
             INSERT INTO group_work(id,sid,title,publisher,state,runner,execution,updated) VALUES('w1','g1','W','m1','active','m1','e1',1);
             INSERT INTO work_grants(execution,work,member,claim_seq,scope,live,started_at) VALUES('e1','w1','m1',1,'s',1,1);",
        )
        .unwrap();
    }
    let working = store(&core, "group.archive", &json!({"groupId":"g1"})).await.unwrap().unwrap_err();
    assert!(working.message.contains("工作仍在执行"), "{}", working.message);
    // (1) a busy group blocks archiving.
    {
        let c = core.db.lock().unwrap();
        c.execute_batch("DELETE FROM group_work;").unwrap();
    }
    core.set_busy("g1", true);
    let busy = store(&core, "group.archive", &json!({"groupId":"g1"})).await.unwrap().unwrap_err();
    assert!(busy.message.starts_with("busy:"), "{}", busy.message);
    core.set_busy("g1", false);
    // Nothing above wrote an archive row: every refusal kept the group active.
    {
        let c = core.db.lock().unwrap();
        assert_eq!(c.query_row("SELECT count(*) FROM session_archives", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
    }
    let archived = store(&core, "group.archive", &json!({"groupId":"g1"})).await.unwrap().unwrap();
    assert_eq!(archived["archived"], true);
    assert_eq!(archived["alreadyArchived"], false);
    let again = store(&core, "group.archive", &json!({"groupId":"g1"})).await.unwrap().unwrap();
    assert_eq!(again["alreadyArchived"], true);
    assert_eq!(again["archivedAt"], archived["archivedAt"]);
    // The archived group leaves the active list and stays readable by explicit id.
    let active = store(&core, "session.list", &json!({})).await.unwrap().unwrap();
    assert_eq!(active["archivedCount"], 1);
    assert!(active["sessions"].as_array().unwrap().iter().all(|s| s["id"] != "g1"));
    let only = store(&core, "session.list", &json!({"archivedOnly":true})).await.unwrap().unwrap();
    assert_eq!(only["sessions"][0]["id"], "g1");
    assert_eq!(only["sessions"][0]["archivedByKind"], "user");
    assert!(only["sessions"][0]["archivedById"].is_null());
    assert_eq!(only["sessions"][0]["createdByCallerId"], "one");
    assert_eq!(only["sessions"][0]["createdByCallerName"], "one");
    assert_eq!(only["archivedCount"], 1);
    let all = store(&core, "group.list", &json!({"includeArchived":true})).await.unwrap().unwrap();
    assert_eq!(all["groups"].as_array().unwrap().len(), 1);
    assert_eq!(all["archivedCount"], 1);
    for bad in [
        json!({"includeArchived":true,"archivedOnly":true}),
        json!({"includeArchived":"true"}),
        json!({"archivedOnly":1}),
    ] {
        assert_eq!(store(&core, "session.list", &bad).await.unwrap().unwrap_err().code, -32602, "{bad}");
    }
    // An archived parent accepts no new children and no new parent link.
    let child_error = store(
        &core,
        "group.child.create",
        &json!({"parentGroupId":"g1","sourceMemberId":"m1","clientRequestId":"c1","members":[{"templateName":"general"}]}),
    )
    .await
    .unwrap()
    .unwrap_err();
    assert!(child_error.message.contains("该群已归档"), "{}", child_error.message);
    {
        let c = core.db.lock().unwrap();
        c.execute("INSERT INTO sessions(id,title,kind,created_at,updated_at) VALUES('other','O','group',1,1)", []).unwrap();
    }
    let parent_error = store(
        &core,
        "group.parent.set",
        &json!({"groupId":"other","expectedParentGroupId":null,"parentGroupId":"g1"}),
    )
    .await
    .unwrap()
    .unwrap_err();
    assert!(parent_error.message.contains("该群已归档"), "{}", parent_error.message);
    // Read-only history is untouched by archiving.
    let messages = store(&core, "message.query", &json!({"sessionId":"g1","pageSize":50})).await.unwrap().unwrap();
    assert!(messages["messages"].is_array());
    let restored = store(&core, "group.restore", &json!({"groupId":"g1"})).await.unwrap().unwrap();
    assert_eq!(restored["restored"], true);
    assert_eq!(restored["alreadyActive"], false);
    let restored_again = store(&core, "group.restore", &json!({"groupId":"g1"})).await.unwrap().unwrap();
    assert_eq!(restored_again["alreadyActive"], true);
    let active = store(&core, "session.list", &json!({})).await.unwrap().unwrap();
    assert_eq!(active["archivedCount"], 0);
    assert!(active["sessions"].as_array().unwrap().iter().any(|s| s["id"] == "g1"));
    let visible = active["sessions"].as_array().unwrap().iter().find(|s| s["id"] == "g1").unwrap();
    assert!(visible["archivedAt"].is_null());
    assert_eq!(visible["createdByCallerId"], "one");
}

/// Group-level shared fragments: ordered binding, `kind='fragment'` only, no
/// duplicate `item_id`, archived groups and archived revisions refused, `[]`
/// clears and an omitted list keeps the binding. The five-layer diagnostics
/// then report L0–L4, and the paired device never sees host paths.
#[tokio::test]
async fn group_shared_fragments_bind_reject_archive_and_report_layers() {
    use crate::native::store::{handle as store, prompt_diagnostics};
    let dir = Temp::new();
    fs::write(
        dir.0.join("config.json"),
        json!({
            "version":1,
            "providers":{"P":{"api_key":"test","base_url":"https://example.invalid/v1",
                "models":[{"id":"m","context_window":128000}]}},
            "agent_types":{"general":{"provider":"P","model":"m","system_prompt":"fixture",
                "input_modalities":["text"],"max_context_tokens":8192,"tools":["read_file"]}}
        })
        .to_string(),
    )
    .unwrap();
    let workspace = dir.0.join("ws");
    fs::create_dir_all(&workspace).unwrap();
    fs::write(workspace.join("AGENTS.md"), "项目规则正文").unwrap();
    let core = crate::native::fixture::core(&dir.0);
    let scene;
    let (frag1, frag2, role);
    {
        let db = core.db.lock().unwrap();
        let rpc = |m: &str, p: &Value| prompts::rpc(&db, m, p).unwrap();
        scene = rpc("scene.create", &json!({"name":"开发"}))["scene"]["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let save = |kind: &str, name: &str, body: &str| -> Value {
            rpc(
                "prompt.save",
                &json!({"sceneId":scene,"kind":kind,"name":name,"summary":"概","body":body}),
            )["item"]
                .clone()
        };
        frag1 = save("fragment", "约束", "先读代码再改");
        frag2 = save("fragment", "风格", "少写注释");
        role = save("role", "角色卡", "你是审查员");
    }
    let binding = json!([
        {"sceneId":scene,"id":frag1["id"],"revision":1},
        {"sceneId":scene,"id":frag2["id"],"revision":1}
    ]);
    let created = store(
        &core,
        "group.create",
        &json!({"title":"片段群","workspace":workspace.to_string_lossy(),
            "owner":{"name":"甲","templateName":"general","promptComposition":{"sceneId":scene,"role":{"id":role["id"],"revision":1}}},
            "commonNotes":"群公告","sharedFragments":binding,
            "loadWorkspaceInstructions":false}),
    )
    .await
    .unwrap()
    .unwrap();
    let gid = created["group"]["id"].as_str().unwrap().to_owned();
    let member = created["group"]["members"][0]["id"].as_str().unwrap().to_owned();
    assert_eq!(created["group"]["sharedFragments"].as_array().unwrap().len(), 2);
    assert_eq!(created["group"]["sharedFragments"][0]["name"], "约束");
    assert_eq!(created["group"]["sharedFragments"][1]["id"], frag2["id"]);
    assert_eq!(created["group"]["loadWorkspaceInstructions"], false);
    // The canonical prompt_items.scene_id is stored, never a caller guess.
    {
        let db = core.db.lock().unwrap();
        let rows: Vec<String> = db
            .prepare("SELECT scene_id FROM prompt_group_fragments WHERE session_id=? ORDER BY position")
            .unwrap()
            .query_map([&gid], |r| r.get(0))
            .unwrap()
            .map(|v| v.unwrap())
            .collect();
        assert_eq!(rows, vec![scene.clone(), scene.clone()]);
    }
    // group.list and group.view read the binding back.
    let listed = store(&core, "group.list", &json!({})).await.unwrap().unwrap();
    assert_eq!(listed["groups"][0]["sharedFragments"].as_array().unwrap().len(), 2);
    assert_eq!(listed["groups"][0]["loadWorkspaceInstructions"], false);
    let view = store(&core, "group.view", &json!({"groupId":gid,"memberId":member}))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(view["sharedFragments"].as_array().unwrap().len(), 2);
    assert_eq!(view["loadWorkspaceInstructions"], false);
    let layers = view["promptLayers"].as_array().unwrap();
    assert_eq!(layers[0]["layer"], "L0");
    assert_eq!(layers[2]["layer"], "L2");
    // The view carries metadata only: no body text and no host path anywhere,
    // on a local read just as on a paired device.
    for layer in layers {
        assert!(layer.get("text").is_none(), "{layer}");
        if let Some(path) = layer["path"].as_str() {
            assert!(!std::path::Path::new(path).is_absolute(), "{layer}");
        }
    }
    assert_eq!(layers.iter().filter(|l| l["source"] == "group_fragment").count(), 2);
    assert_eq!(layers[2]["id"], frag1["id"]);
    assert_eq!(layers[2]["name"], "约束");
    assert_eq!(layers[2]["revision"], 1);
    assert!(layers[2]["sha256"].as_str().is_some_and(|h| h.len() == 64));
    assert_eq!(view["promptLayersHash"].as_str().unwrap().len(), 64);
    // The group switch is respected: no L1 file even though the workspace has one.
    assert!(!layers.iter().any(|l| l["layer"] == "L1" && l["status"] == "loaded"));
    // The bodies and host paths stay available where they belong: local inspection.
    let inspect = prompt_diagnostics(&core, "prompt.layers.inspect", &json!({"groupId":gid,"memberId":member}), None).unwrap();
    assert_eq!(inspect["promptLayersHash"], view["promptLayersHash"]);
    let fragments: Vec<&str> = inspect["layers"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|l| l["source"] == "group_fragment")
        .filter_map(|l| l["text"].as_str())
        .collect();
    assert_eq!(fragments, vec!["[群共享片段 · 约束 v1]\n先读代码再改", "[群共享片段 · 风格 v1]\n少写注释"]);
    // Rejections: role card, duplicate item id, unknown revision, archived item.
    for bad in [
        json!([{"sceneId":scene,"id":role["id"],"revision":1}]),
        json!([
            {"sceneId":scene,"id":frag1["id"],"revision":1},
            {"sceneId":scene,"id":frag1["id"],"revision":1}
        ]),
        json!([{"sceneId":scene,"id":frag1["id"],"revision":9}]),
        json!([{"sceneId":scene,"id":"missing","revision":1}]),
    ] {
        let error = store(&core, "group.update", &json!({"groupId":gid,"sharedFragments":bad}))
            .await
            .unwrap()
            .unwrap_err();
        assert_eq!(error.code, -32602, "{bad}");
    }
    // An archived revision is refused as well.
    {
        let db = core.db.lock().unwrap();
        prompts::rpc(&db, "prompt.archive", &json!({"sceneId":scene,"id":role["id"],"revision":1})).unwrap();
        prompts::rpc(&db, "prompt.archive", &json!({"sceneId":scene,"id":frag2["id"],"revision":1})).unwrap();
    }
    let archived = store(&core, "group.update", &json!({"groupId":gid,
            "sharedFragments":[{"sceneId":scene,"id":frag2["id"],"revision":1}]}))
        .await
        .unwrap()
        .unwrap_err();
    assert_eq!(archived.code, -32602);
    // Omitted list keeps the binding; [] clears it.
    let kept = store(&core, "group.update", &json!({"groupId":gid,"commonNotes":"公告"}))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(kept["group"]["sharedFragments"].as_array().unwrap().len(), 2);
    let cleared = store(&core, "group.update", &json!({"groupId":gid,"sharedFragments":[]}))
        .await
        .unwrap()
        .unwrap();
    assert!(cleared["group"]["sharedFragments"].as_array().unwrap().is_empty());
    // The immutable L3 snapshot never freezes L0/L1/L2/L4.
    let snapshot: String = core
        .db
        .lock()
        .unwrap()
        .query_row(
            "SELECT snapshot_json FROM prompt_snapshots WHERE session_id=? AND recipient_key=?",
            params![&gid, &member],
            |r| r.get(0),
        )
        .unwrap();
    let snapshot: Value = serde_json::from_str(&snapshot).unwrap();
    for segment in snapshot["segments"].as_array().into_iter().flatten() {
        assert!(!matches!(
            segment["source"].as_str(),
            Some("global_file" | "workspace_file" | "group_fragment" | "runtime")
        ));
    }
    assert!(!snapshot["rendered"].as_str().unwrap().contains("项目规则正文"));
    // A paired device cannot probe a draft workspace and sees no host path.
    let device = "phone";
    let free = prompt_diagnostics(&core, "prompt.layers.inspect", &json!({"groupId":gid,"memberId":member,"workspace":workspace.to_string_lossy()}), Some(device)).unwrap_err();
    assert_eq!(free.code, -32602);
    let preview_free = prompt_diagnostics(&core, "prompt.preview", &json!({"groupId":gid,"workspace":workspace.to_string_lossy()}), Some(device)).unwrap_err();
    assert_eq!(preview_free.code, -32602);
    // Re-enable the workspace rules, then check the remote path redaction.
    store(&core, "group.update", &json!({"groupId":gid,"loadWorkspaceInstructions":true}))
        .await
        .unwrap()
        .unwrap();
    let local = prompt_diagnostics(&core, "prompt.layers.inspect", &json!({"groupId":gid,"memberId":member}), None).unwrap();
    let host_path = local["layers"].as_array().unwrap().iter().find_map(|l| {
        (l["layer"] == "L1" && l["status"] == "loaded")
            .then(|| l["path"].as_str().unwrap().to_owned())
    });
    let host_path = host_path.expect("local inspection exposes the workspace file");
    assert!(host_path.ends_with("AGENTS.md") && std::path::Path::new(&host_path).is_absolute());
    let remote = prompt_diagnostics(&core, "prompt.layers.inspect", &json!({"groupId":gid,"memberId":member}), Some(device)).unwrap();
    assert_no_host_path(&remote, &dir.0);
    let remote_layer = remote["layers"].as_array().unwrap().iter().find(|l| l["layer"] == "L1").unwrap();
    assert_eq!(remote_layer["path"], "AGENTS.md");
    let remote_cwd = remote["layers"].as_array().unwrap().iter().find(|l| l["text"].as_str().is_some_and(|t| t.starts_with("当前工作目录："))).unwrap();
    assert_eq!(remote_cwd["text"], "当前工作目录：ws");
    let preview_remote = prompt_diagnostics(&core, "prompt.preview", &json!({"groupId":gid}), Some(device)).unwrap();
    assert_no_host_path(&preview_remote, &dir.0);
    // Archived groups refuse group.update entirely.
    store(&core, "group.archive", &json!({"groupId":gid})).await.unwrap().unwrap();
    let blocked = store(&core, "group.update", &json!({"groupId":gid,"commonNotes":"又改"}))
        .await
        .unwrap()
        .unwrap_err();
    assert_eq!(blocked.code, -32602);
    assert!(blocked.message.contains("已归档"));
}

/// Canonical directories differ between platforms (`\\?\C:\…` on Windows).
fn directory_prefix(root: &std::path::Path) -> String {
    let text = std::fs::canonicalize(root)
        .unwrap_or_else(|_| root.to_owned())
        .to_string_lossy()
        .into_owned();
    text.strip_prefix(r"\\?\").unwrap_or(&text).to_owned()
}

/// Inspect every unescaped string leaf so Windows backslash JSON escaping can
/// never mask a leaked host path.
fn assert_no_host_path(value: &Value, root: &std::path::Path) {
    let needles = [
        directory_prefix(root).to_lowercase(),
        root.to_string_lossy().to_lowercase(),
    ];
    fn walk(value: &Value, needles: &[String; 2]) {
        match value {
            Value::String(text) => {
                let lower = text.to_lowercase();
                for needle in needles {
                    assert!(
                        !needle.is_empty() && !lower.contains(needle),
                        "leaked host path `{needle}` in `{text}`"
                    );
                }
            }
            Value::Array(items) => items.iter().for_each(|item| walk(item, needles)),
            Value::Object(map) => map.values().for_each(|item| walk(item, needles)),
            _ => {}
        }
    }
    walk(value, &needles);
}

/// Draft preview and stored inspection share one scope: a group draft with the
/// sole member implied uses the real window budget, and `workspace: null`
/// means "not specified" for both read-only diagnostics.
#[tokio::test]
async fn prompt_preview_scope_matches_stored_inspection_and_null_workspace_is_absent() {
    use crate::native::store::{handle as store, prompt_diagnostics};
    let dir = Temp::new();
    fs::write(
        dir.0.join("config.json"),
        json!({
            "version":1,
            "providers":{"P":{"api_key":"test","base_url":"https://example.invalid/v1",
                "models":[{"id":"m","context_window":128000}]}},
            "agent_types":{"general":{"provider":"P","model":"m","system_prompt":"fixture",
                "input_modalities":["text"],"max_context_tokens":8192,"tools":["read_file"]}}
        })
        .to_string(),
    )
    .unwrap();
    let workspace = dir.0.join("ws");
    fs::create_dir_all(&workspace).unwrap();
    // Far beyond 10% of either the template or the model window.
    fs::write(workspace.join("AGENTS.md"), "x".repeat(100_000)).unwrap();
    let core = crate::native::fixture::core(&dir.0);
    let created = store(
        &core,
        "group.create",
        &json!({"title":"预览群","workspace":workspace.to_string_lossy(),
            "owner":{"name":"甲","templateName":"general"}}),
    )
    .await
    .unwrap()
    .unwrap();
    let gid = created["group"]["id"].as_str().unwrap().to_owned();
    let member = created["group"]["members"][0]["id"].as_str().unwrap().to_owned();
    let l1 = |value: &Value| {
        value["layers"]
            .as_array()
            .unwrap()
            .iter()
            .find(|l| l["layer"] == "L1")
            .unwrap()
            .clone()
    };
    let preview = prompt_diagnostics(&core, "prompt.preview", &json!({"groupId":gid}), None).unwrap();
    let inspect = prompt_diagnostics(
        &core,
        "prompt.layers.inspect",
        &json!({"groupId":gid,"memberId":member}),
        None,
    )
    .unwrap();
    let (preview_l1, inspect_l1) = (l1(&preview), l1(&inspect));
    assert_eq!(preview_l1["status"], "truncated", "{preview_l1}");
    assert_eq!(preview_l1["reason"], "window_budget_exceeded");
    assert_eq!(inspect_l1["status"], "truncated", "{inspect_l1}");
    assert_eq!(preview_l1["tokens"], inspect_l1["tokens"]);
    assert_eq!(preview_l1["sha256"], inspect_l1["sha256"]);
    // `workspace: null` is not a draft path request: both diagnostics accept it.
    let null_preview = prompt_diagnostics(
        &core,
        "prompt.preview",
        &json!({"groupId":gid,"workspace":Value::Null}),
        None,
    )
    .unwrap();
    assert_eq!(l1(&null_preview)["status"], "truncated");
    let null_inspect = prompt_diagnostics(
        &core,
        "prompt.layers.inspect",
        &json!({"groupId":gid,"memberId":member,"workspace":Value::Null}),
        None,
    )
    .unwrap();
    assert_eq!(null_inspect["promptLayersHash"], inspect["promptLayersHash"]);
    // A paired device also refuses a null workspace only when a path is asked for,
    // and never sees the host path in either diagnostic.
    let remote = prompt_diagnostics(
        &core,
        "prompt.layers.inspect",
        &json!({"groupId":gid,"memberId":member,"workspace":Value::Null}),
        Some("phone"),
    )
    .unwrap();
    assert_eq!(l1(&remote)["path"], "AGENTS.md");
    assert_no_host_path(&remote, &dir.0);
}

#[test]
fn template_delete_never_deadlocks_against_db_then_config_readers() {
    let dir = Temp::new();
    fs::write(
        dir.0.join("config.json"),
        json!({
            "version": 1,
            "providers": {"P": {"api_key": "k", "base_url": "https://example.invalid/v1"}},
            "agent_types": {
                "general": {"provider": "P", "model": "m", "tools": ["read_file"]},
                "disposable": {"provider": "P", "model": "m", "tools": ["read_file"]}
            }
        })
        .to_string(),
    )
    .unwrap();
    let core = std::sync::Arc::new(crate::native::fixture::core(&dir.0));
    let reader_core = std::sync::Arc::clone(&core);
    let writer_core = std::sync::Arc::clone(&core);
    let (done_tx, done_rx) = std::sync::mpsc::channel();
    let reader = std::thread::spawn(move || {
        for _ in 0..80 {
            let _conn = reader_core.db.lock().unwrap();
            let _ = load_config(&reader_core).unwrap();
        }
    });
    let writer = std::thread::spawn(move || {
        for _ in 0..40 {
            let _ = config::handle(&writer_core, "template.delete", &json!({"templateName": "disposable"}));
            let _ = config::handle(
                &writer_core,
                "template.save",
                &json!({"name": "disposable", "provider": "P", "model": "m", "tools": ["read_file"]}),
            );
        }
        let _ = done_tx.send(());
    });
    done_rx
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("template.delete deadlocked against db -> config_guard reader");
    reader.join().unwrap();
    writer.join().unwrap();
}

#[test]
fn peer_notes_follow_four_state_rules_never_inherit_and_never_leak() {
    let root = Temp::new();
    let core = super::super::fixture::core(&root.0);
    let data = json!({
        "providers": {"alpha": {"provider_id":"prov-a","api_key":"k","base_url":"https://a.example.test",
            "models":[{"id":"m","context_window":8000}]}},
        "agent_types": {"general": {"provider":"alpha","model":"m","tools":[]}},
    });
    config::write(&core.config, &data).unwrap();
    // 给 general 写备注（去首尾空白后存）。
    let saved = config::handle(&core, "template.patch",
        &json!({"name":"general","changes":{"peerNotes":"  general 的备注  "}})).unwrap();
    assert_eq!(saved["template"]["peer_notes"], "general 的备注");
    // 修改既有模板：省略与 null 都保留原值。
    for changes in [json!({"systemPrompt":"x"}), json!({"peerNotes":null})] {
        let kept = config::handle(&core, "template.patch", &json!({"name":"general","changes":changes})).unwrap();
        assert_eq!(kept["template"]["peer_notes"], "general 的备注", "{changes}");
    }
    // 新建与派生：省略与 null 一律留空，绝不继承 general 或源模板。
    let created = config::handle(&core, "template.save",
        &json!({"name":"alpha","provider":"alpha","model":"m","systemPrompt":"","tools":[]})).unwrap();
    assert!(created["template"]["peer_notes"].is_null(), "{created}");
    for (name, changes) in [("beta", json!({})), ("gamma", json!({"peerNotes":null}))] {
        let derived = config::handle(&core, "template.derive",
            &json!({"source":"general","name":name,"changes":changes})).unwrap();
        assert!(derived["template"]["peer_notes"].is_null(), "{derived}");
    }
    // 空串/纯空白清除键。
    let cleared = config::handle(&core, "template.patch",
        &json!({"name":"general","changes":{"peerNotes":"   "}})).unwrap();
    assert!(cleared["template"].get("peer_notes").is_none(), "{cleared}");
    // 超长、控制字符与非字符串：-32602 并点名 peerNotes，配置不变。
    let before = fs::read(&core.config).unwrap();
    for bad in [json!("字".repeat(1001)), json!("a\u{0007}b"), json!(7), json!(true), json!(["x"]), json!({"a":1})] {
        let err = config::handle(&core, "template.patch",
            &json!({"name":"general","changes":{"peerNotes":bad}})).unwrap_err();
        assert_eq!(err.code, -32602, "{}", err.message);
        assert!(err.message.contains("peerNotes"), "{}", err.message);
    }
    assert_eq!(fs::read(&core.config).unwrap(), before, "非法值不得改动配置");
    // 换行与制表符允许；template.list 透出备注与字段说明。
    config::handle(&core, "template.patch",
        &json!({"name":"general","changes":{"peerNotes":"第一行\n\t第二行"}})).unwrap();
    let list = config::handle(&core, "template.list", &json!({})).unwrap();
    assert!(list["fields"]["peerNotes"].as_str().is_some_and(|s| !s.is_empty()));
    let row = list["templates"].as_array().unwrap().iter().find(|r| r["name"] == "general").unwrap();
    assert_eq!(row["peer_notes"], "第一行\n\t第二行");
    // 严格防泄漏：caller_summary、effective 与模板回包里都不带备注字段的额外副本。
    let cfg = super::load_config(&core).unwrap();
    let general = &cfg["agent_types"]["general"];
    assert!(templates::caller_summary(&cfg, "general", general).get("peer_notes").is_none());
    let eff = templates::effective(&cfg, general, &Value::Null).unwrap();
    assert!(eff.get("peer_notes").is_none() && eff.get("peerNotes").is_none(), "{eff}");
    assert!(!eff["systemPrompt"].as_str().unwrap_or("").contains("第一行"));
    assert_eq!(templates::effective(
        &cfg, &cfg["agent_types"]["alpha"], &Value::Null).unwrap()["systemPrompt"], "");
    // 成员覆盖：非空写入、空串/纯空白不写键（清除覆盖、回退模板）、非法拒绝。
    let over = templates::overrides(&cfg, &json!({"peerNotes":" 群内覆盖 ","thinkingEffort":"high"}), general, false).unwrap().unwrap();
    assert_eq!(over["peerNotes"], "群内覆盖");
    assert_eq!(over["thinkingEffort"], "high");
    assert!(templates::overrides(&cfg, &json!({"peerNotes":"   "}), general, false).unwrap().is_none());
    assert!(templates::overrides(&cfg, &json!({"peerNotes":"字".repeat(1001)}), general, false).is_err());
    assert!(templates::overrides(&cfg, &json!({"peerNotes":5}), general, false).is_err());
    // 生效解析：覆盖优先，其次模板，均空为 None。
    let with_override = json!({"peerNotes":"群内覆盖"}).to_string();
    assert_eq!(templates::effective_peer_notes(&cfg, "general", Some(&with_override)).as_deref(), Some("群内覆盖"));
    assert_eq!(templates::effective_peer_notes(&cfg, "general", Some(&json!({"peerNotes":"  "}).to_string())).as_deref(), Some("第一行\n\t第二行"));
    assert_eq!(templates::effective_peer_notes(&cfg, "general", None).as_deref(), Some("第一行\n\t第二行"));
    assert_eq!(templates::effective_peer_notes(&cfg, "alpha", None), None);
    // config.json 加载归一化：去空白、空值移除；非字符串拒绝加载。
    let mut edited: Value = serde_json::from_slice(&fs::read(&core.config).unwrap()).unwrap();
    edited["agent_types"]["general"]["peer_notes"] = json!("  手工编辑  ");
    fs::write(&core.config, edited.to_string()).unwrap();
    *core.config_guard.lock().unwrap() = None;
    assert_eq!(super::load_config(&core).unwrap()["agent_types"]["general"]["peer_notes"], "手工编辑");
    for empty in [Value::Null, json!("   ")] {
        edited["agent_types"]["general"]["peer_notes"] = empty;
        fs::write(&core.config, edited.to_string()).unwrap();
        *core.config_guard.lock().unwrap() = None;
        assert!(super::load_config(&core).unwrap()["agent_types"]["general"].get("peer_notes").is_none());
    }
    edited["agent_types"]["general"]["peer_notes"] = json!(3);
    fs::write(&core.config, edited.to_string()).unwrap();
    *core.config_guard.lock().unwrap() = None;
    assert!(super::load_config(&core).is_err());
}

#[test]
fn peer_notes_cli_examples_reach_the_template_store() {
    let root = Temp::new();
    let core = crate::native::fixture::core(&root.0);
    config::write(&core.config, &json!({
        "providers":{"网关":{"provider_id":"example","api_key":"test",
            "base_url":"https://example.invalid","models":[{"id":"example-model","context_window":8000}]}},
        "agent_types":{"general":{"provider":"网关","model":"example-model","tools":[]}}
    })).unwrap();
    let catalog: Vec<Value> = serde_json::from_str(include_str!("../../bin/aliasagent/methods.json")).unwrap();
    let example = |method: &str| {
        let entry = catalog.iter().find(|m| m["method"] == method).unwrap();
        assert_eq!(entry["parameters"].get("peerNotes").is_some(), method == "template.save");
        entry["paramsExample"].clone()
    };
    let save = example("template.save");
    let mut patch = example("template.patch");
    let mut derive = example("template.derive");
    for (method, args, note) in [
        ("template.save", &save, &save["peerNotes"]),
        ("template.patch", &patch, &patch["changes"]["peerNotes"]),
        ("template.derive", &derive, &derive["changes"]["peerNotes"]),
    ] {
        assert!(note.as_str().is_some_and(|s| !s.trim().is_empty()));
        let out = config::handle(&core, method, args).unwrap();
        assert_eq!(&out["template"]["peer_notes"], note, "{method}");
        let cfg = config::read(&core.config).unwrap();
        assert_eq!(&cfg["agent_types"][args["name"].as_str().unwrap()]["peer_notes"], note);
    }
    derive["name"] = json!("无备注派生");
    derive["changes"].as_object_mut().unwrap().remove("peerNotes");
    let derived = config::handle(&core, "template.derive", &derive).unwrap();
    assert!(derived["template"].get("peer_notes").is_none());
    patch["changes"]["peerNotes"] = json!("");
    let cleared = config::handle(&core, "template.patch", &patch).unwrap();
    assert!(cleared["template"].get("peer_notes").is_none());
}

#[test]
fn peer_notes_legacy_correction_requires_one_step_and_one_run_across_history() {
    let root = Temp::new();
    let db = root.db();
    db.execute_batch(
        "INSERT INTO sessions(id,kind,created_at,updated_at,agent_type) VALUES('g','group',1,1,'general');
         INSERT INTO group_members(id,group_session_id,name,template_name,created_at)
            VALUES('m','g','member','general',1);
         INSERT INTO send_receipts(session_id,client_send_id,kind,fingerprint,status)
            VALUES('g','s','group','f','completed'),('g','other','group','f','completed');"
    ).unwrap();
    let step = |send: &str, id: i32| {
        db.execute("INSERT INTO group_task_evidence(group_id,client_send_id,kind,ref,detail)
                    VALUES('g',?,'steps',?,?)",
            params![send,format!("lease-{id}"),json!({"memberId":"m","status":"replied"}).to_string()]).unwrap();
    };
    let attempt = |id: &str, run: &str, purpose: &str| {
        db.execute("INSERT INTO gateway_attempts(attempt_id,session_id,member_id,client_send_id,run_id,status,record)
                    VALUES(?,'g','m','s',?,'completed',?)",
            params![id,run,json!({"purpose":purpose}).to_string()]).unwrap();
    };
    let check = |steps: i64, corrections: i64| {
        let out = templates::peer_notes_draft(&db, &json!({"agent_types":{"general":{}}}),
            &json!({"templateName":"general","groupId":"g","memberId":"m"})).unwrap();
        assert_eq!(out["sampleSteps"], steps, "{out}");
        assert_eq!(out["stats"]["correctionSteps"], corrections, "{out}");
        assert_eq!(out["stats"]["avgToolsPerStep"], 0.0, "{out}");
    };
    step("s", 0);
    attempt("a", "r", "main");
    attempt("b", "r", "correction");
    attempt("c", "r", "correction");
    check(1, 1);
    attempt("d", "another", "main");
    check(1, 0);
    db.execute("DELETE FROM gateway_attempts WHERE attempt_id='d'", []).unwrap();
    step("s", 1);
    check(2, 0);
    // 50 步窗口中 s 仅余一步，全部历史仍有两步。
    for i in 2..51 {
        step("other", i);
    }
    check(50, 0);
}

#[test]
fn peer_notes_draft_reads_real_tables_and_never_writes_config_or_db() {
    let root = Temp::new();
    let (core, mut frames) = crate::native::fixture::with_pipe(&root.0);
    core.peers.lock().unwrap().insert(
        1,
        crate::native::Peer {
            participant: None,
            workspace: None,
            compact: false,
            device: None,
            pending: std::sync::Arc::new(tokio::sync::Semaphore::new(16)),
        },
    );
    // 故意不给 provider_id：普通读取会迁移写回，只读草稿必须一个字节都不能改。
    let legacy = json!({
        "providers": {"alpha": {"api_key":"k","base_url":"https://a.example.test","models":[{"id":"m","context_window":8000}]}},
        "agent_types": {
            "general": {"provider":"alpha","model":"m","tools":[]},
            "coder": {"provider":"alpha","model":"m","tools":["read_file","group_react"]},
            "empty": {"provider":"alpha","model":"m","tools":[]},
            "longrun": {"provider":"alpha","model":"m","tools":[]},
            "noise": {"provider":"alpha","model":"m","tools":[]},
        },
    });
    config::write(&core.config, &legacy).unwrap();
    let tool = |conn: &Connection, id: &str, member: &str, run: &str, control: i64| {
        conn.execute(
            "INSERT INTO group_activities(id,group_id,member_id,run_id,process_id,call_id,tool_name,position,after_seq,status,control)
             VALUES(?1,'G1',?2,?3,'p',?1,'read_file',0,1,'done',?4)",
            params![id, member, run, control],
        )
        .unwrap();
    };
    let step = |conn: &Connection, detail: Value| {
        let n: i64 = conn
            .query_row("SELECT coalesce(max(rowid),0)+1 FROM group_task_evidence", [], |r| r.get(0))
            .unwrap();
        conn.execute(
            "INSERT INTO group_task_evidence(group_id,client_send_id,kind,ref,detail) VALUES('G1','S1','steps',?,?)",
            params![format!("step-{n}"), detail.to_string()],
        )
        .unwrap();
    };
    let summarized = |conn: &Connection, activity: &str| {
        conn.execute(
            "INSERT INTO group_task_evidence(group_id,client_send_id,kind,ref,detail) VALUES('G1','S1','toolSummaries',?,NULL)",
            [activity],
        )
        .unwrap();
    };
    {
        let conn = core.db.lock().unwrap();
        conn.execute_batch(
            "INSERT INTO sessions(id,kind,created_at,updated_at,agent_type) VALUES('G1','group',1,1,'general'),('G2','group',1,1,'general');
             INSERT INTO send_receipts(session_id,client_send_id,kind,fingerprint,status) VALUES('G1','S1','group','fp','completed'),('G2','S2','group','fp','completed');
             INSERT INTO group_members(id,group_session_id,name,template_name,created_at)
               VALUES('M1','G1','编码','coder',1),('M2','G1','同伴','coder',1),('M3','G1','其他','general',1),
                     ('M4','G1','长跑','longrun',1),('N1','G2','噪声','noise',1);",
        )
        .unwrap();
        // 旧记录（无 runId）：步骤 1（M1）3 个工具 + 1 个控制调用，失败并记过一次纠偏。
        for (id, control) in [("t1", 0), ("t2", 0), ("t3", 0), ("t4", 1)] {
            tool(&conn, id, "M1", "run-1", control);
            summarized(&conn, id);
        }
        step(&conn, json!({"memberId":"M1","status":"failed","correctionsUsed":1}));
        // 旧记录：步骤 2（M1）无工具、被人工跳过。
        step(&conn, json!({"memberId":"M1","status":"cancelled","reasonCode":"user_skipped"}));
        // 旧记录：步骤 3（M2）2 个工具，纠偏只落在网关尝试上（旧步骤没有 correctionsUsed）。
        for id in ["u1", "u2"] {
            tool(&conn, id, "M2", "run-2", 0);
            summarized(&conn, id);
        }
        conn.execute(
            "INSERT INTO gateway_attempts(attempt_id,session_id,member_id,client_send_id,run_id,status,record)
             VALUES('att-1','G1','M2','S1','run-2','completed',?)",
            [json!({"purpose":"correction","runId":"run-2"}).to_string()],
        )
        .unwrap();
        step(&conn, json!({"memberId":"M2","status":"replied"}));
        // 新记录（带 runId）：步骤 4（M2）。run-3 有 3 个工具 + 1 个控制调用，run-2 旧步的
        // 第 3 个工具也在同成员名下，必须按 run 分账；两种纠偏来源同时存在只计一次。
        for (id, run, control) in [("w1", "run-3", 0), ("w2", "run-3", 0), ("w3", "run-3", 0), ("w4", "run-3", 1), ("x1", "run-2", 0)] {
            tool(&conn, id, "M2", run, control);
        }
        conn.execute(
            "INSERT INTO gateway_attempts(attempt_id,session_id,member_id,client_send_id,run_id,status,record)
             VALUES('att-2','G1','M2','S1','run-3','completed',?)",
            [json!({"purpose":"correction","runId":"run-3"}).to_string()],
        )
        .unwrap();
        step(&conn, json!({"memberId":"M2","status":"replied","runId":"run-3","correctionsUsed":1}));
        // 其他模板成员（M3/general）的 4 个工具：不得计入 coder 的统计。
        for id in ["v1", "v2", "v3", "v4"] {
            tool(&conn, id, "M3", "run-g", 0);
        }
        step(&conn, json!({"memberId":"M3","status":"failed","correctionsUsed":3,"runId":"run-g"}));
        // 同一发送的第 51 步（边界）：每一步 2 个工具；最旧那步即使有 5 个工具也不得进入最近 50 步。
        conn.execute_batch("BEGIN").unwrap();
        for k in 0..51 {
            let run = format!("run-l{k}");
            let n = if k == 0 { 5 } else { 2 };
            for j in 0..n {
                tool(&conn, &format!("l{k}-{j}"), "M4", &run, 0);
            }
            step(
                &conn,
                json!({"memberId":"M4","status":"replied","runId":run,
                    "correctionsUsed": if k == 50 { 1 } else { 0 }}),
            );
            if k == 0 || k == 50 {
                conn.execute(
                    "INSERT INTO gateway_attempts(attempt_id,session_id,member_id,client_send_id,run_id,status,record)
                     VALUES(?,'G1','M4','S1',?,'completed',?)",
                    params![format!("att-l{k}"), run, json!({"purpose":"correction"}).to_string()],
                )
                .unwrap();
            }
        }
        // 500 条以上的其他群、其他模板噪声步（插在最后，比目标模板的样本更新）。
        for k in 0..520 {
            conn.execute(
                "INSERT INTO group_task_evidence(group_id,client_send_id,kind,ref,detail) VALUES('G2','S2','steps',?,?)",
                params![format!("noise-{k}"), json!({"memberId":"N1","status":"replied","correctionsUsed":0}).to_string()],
            )
            .unwrap();
        }
        conn.execute_batch("COMMIT").unwrap();
    }
    let drain = |frames: &mut tokio::sync::mpsc::Receiver<crate::native::output::Frame>| -> Vec<String> {
        let mut seen = vec![];
        while let Ok(frame) = frames.try_recv() {
            let bytes: &[u8] = &frame;
            let Ok(frame) = serde_json::from_slice::<Value>(bytes) else { continue };
            if frame["kind"] == "text" {
                if let Ok(message) = serde_json::from_str::<Value>(frame["text"].as_str().unwrap_or("")) {
                    seen.push(format!(
                        "{}:{}",
                        message["method"].as_str().unwrap_or(""),
                        message["params"]["type"].as_str().unwrap_or("")
                    ));
                }
            }
        }
        seen
    };
    // 种子完成后重写旧字节并清空事件，再要求草稿调用零写入、零广播。
    config::write(&core.config, &legacy).unwrap();
    *core.config_guard.lock().unwrap() = None;
    let before_config = fs::read(&core.config).unwrap();
    let before_changes = core.db.lock().unwrap().total_changes();
    let _ = drain(&mut frames);
    let out = config::handle(&core, "template.peerNotes.draft", &json!({"templateName":"coder"})).unwrap();
    assert_eq!(out["templateName"], "coder");
    assert_eq!(out["sampleSteps"], 4, "{out}");
    assert_eq!(out["stats"]["failedSteps"], 1, "{out}");
    assert_eq!(out["stats"]["skippedSteps"], 1, "{out}");
    assert_eq!(out["stats"]["correctionSteps"], 3, "{out}");
    assert_eq!(out["stats"]["avgToolsPerStep"], 2.0, "{out}");
    assert!(out["draft"].as_str().unwrap().contains("近期协作 4 步"));
    assert!(out["draft"].as_str().unwrap().contains("3 次交卷纠正"));
    assert!(out["note"].as_str().unwrap().contains("不会自动保存"));
    // 新步按 run 分账：run-3 的 3 个非控制工具计数，run-2 的 x1 不计入。
    let newest = config::handle(&core, "template.peerNotes.draft",
        &json!({"templateName":"coder","groupId":"G1","memberId":"M2"})).unwrap();
    assert_eq!(newest["sampleSteps"], 2, "{newest}");
    assert_eq!(newest["stats"]["avgToolsPerStep"], 2.5, "{newest}");
    assert_eq!(newest["stats"]["correctionSteps"], 2, "{newest}");
    // 520 条其他群噪声不得把有历史的模板挤成零样本。
    let longrun = config::handle(&core, "template.peerNotes.draft", &json!({"templateName":"longrun"})).unwrap();
    assert_eq!(longrun["sampleSteps"], 50, "{longrun}");
    assert_eq!(longrun["stats"]["avgToolsPerStep"], 2.0, "{longrun}");
    assert_eq!(longrun["stats"]["correctionSteps"], 1, "{longrun}");
    let general = config::handle(&core, "template.peerNotes.draft", &json!({"templateName":"general"})).unwrap();
    assert_eq!(general["sampleSteps"], 1, "{general}");
    assert_eq!(general["stats"]["avgToolsPerStep"], 4.0, "{general}");
    assert_eq!(general["stats"]["correctionSteps"], 1, "{general}");
    assert_eq!(general["stats"]["failedSteps"], 1, "{general}");
    // 零样本：空草稿 + 明确提示；范围外群同样零样本。
    let empty = config::handle(&core, "template.peerNotes.draft", &json!({"templateName":"empty"})).unwrap();
    assert_eq!(empty["sampleSteps"], 0, "{empty}");
    assert_eq!(empty["draft"], "", "{empty}");
    assert!(empty["note"].as_str().unwrap().contains("暂无该模板的群协作历史记录"));
    let other_group = config::handle(&core, "template.peerNotes.draft",
        &json!({"templateName":"coder","groupId":"G-none"})).unwrap();
    assert_eq!(other_group["sampleSteps"], 0, "{other_group}");
    // 严格只读：config.json 字节（含未迁移旧字段）、数据库写入计数与事件流均不得变化。
    assert_eq!(fs::read(&core.config).unwrap(), before_config, "只读草稿不得写回配置迁移");
    assert_eq!(core.db.lock().unwrap().total_changes(), before_changes, "只读草稿不得写数据库");
    let events = drain(&mut frames);
    assert!(!events.iter().any(|e| e == "agent.event:config.changed"), "{events:?}");
    let err = config::handle(&core, "template.peerNotes.draft", &json!({"templateName":"nope"})).unwrap_err();
    assert_eq!(err.code, -32602);
    // 正向对照：普通写入确实会被同一观测手段看到（说明上面的零事件断言有效）。
    config::handle(&core, "template.patch", &json!({"name":"empty","changes":{"peerNotes":"手写"}})).unwrap();
    let events = drain(&mut frames);
    assert!(events.iter().any(|e| e == "agent.event:config.changed"), "{events:?}");
    assert_ne!(fs::read(&core.config).unwrap(), before_config, "普通读取会把旧配置的 provider_id 迁移写回");
    // 同一连接上的写入确实会抬高 total_changes（说明上面的零写入断言有效）。
    core.db
        .lock()
        .unwrap()
        .execute(
            "INSERT INTO sessions(id,kind,created_at,updated_at) VALUES('probe','single',1,1)",
            [],
        )
        .unwrap();
    assert!(core.db.lock().unwrap().total_changes() > before_changes);
}
#[tokio::test]
async fn peer_notes_are_assembled_into_l4_for_layer_inspection_and_group_view() {
    use crate::native::store::handle as store;
    let dir = Temp::new();
    let core = crate::native::fixture::core(&dir.0);
    let data = json!({
        "providers": {"alpha": {"provider_id":"prov-a","api_key":"k","base_url":"https://a.example.test",
            "models":[{"id":"m","context_window":8000}]}},
        "agent_types": {
            "general": {"provider":"alpha","model":"m","tools":[],"system_prompt":"你是主编码。"},
            "reviewer": {"provider":"alpha","model":"m","tools":[],"system_prompt":"你是审查员。"},
        },
    });
    config::write(&core.config, &data).unwrap();
    *core.config_guard.lock().unwrap() = None;
    config::handle(&core, "template.patch",
        &json!({"name":"general","changes":{"peerNotes":"general 备注：长任务容易先收尾"}})).unwrap();
    config::handle(&core, "template.patch",
        &json!({"name":"reviewer","changes":{"peerNotes":"审查备注：先读代码再改"}})).unwrap();
    let gid = new_id();
    {
        let c = core.db.lock().unwrap();
        c.execute_batch(&format!(
            "INSERT INTO sessions(id,title,kind,created_at,updated_at,agent_type) VALUES('{gid}','G','group',1,1,'general');
             INSERT INTO group_members(id,group_session_id,name,template_name,created_at)
               VALUES('a','{gid}','甲','general',1),('b','{gid}','乙','reviewer',1);"
        ))
        .unwrap();
    }
    let inspect = |member: &str| {
        prompt_diagnostics(&core, "prompt.layers.inspect", &json!({"groupId":gid,"memberId":member}), None)
            .unwrap()
    };
    let text = |v: &Value| {
        v["layers"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|l| l["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n")
    };
    let a = inspect("a");
    let plain_a = text(&a);
    assert!(plain_a.contains("同伴协作备注"), "{plain_a}");
    assert!(plain_a.contains("- 乙：审查备注：先读代码再改"), "{plain_a}");
    assert!(!plain_a.contains("general 备注：长任务容易先收尾"), "甲不应看到自己的备注：{plain_a}");
    let b = inspect("b");
    let plain_b = text(&b);
    assert!(plain_b.contains("- 甲：general 备注：长任务容易先收尾"), "{plain_b}");
    assert!(!plain_b.contains("审查备注：先读代码再改"), "乙不应看到自己的备注：{plain_b}");
    // group.view 与逐层检查同源：只给元数据，但哈希一致。
    let view = store(&core, "group.view", &json!({"groupId":gid,"memberId":"a"}))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(view["promptLayersHash"], a["promptLayersHash"]);
    let l4 = |v: &Value| {
        v["layers"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|l| l["layer"] == "L4")
            .map(|l| l["sha256"].as_str().unwrap_or("").to_owned())
            .collect::<Vec<_>>()
            .join(",")
    };
    let before_l4 = l4(&a);
    assert!(!before_l4.is_empty(), "缺 L4 层");
    // 改一条同伴备注：同伴看到的内容与 L4 层摘要、整体哈希一起变化。
    config::handle(&core, "template.patch",
        &json!({"name":"reviewer","changes":{"peerNotes":"审查备注：改为先跑测试"}})).unwrap();
    let a2 = inspect("a");
    assert!(text(&a2).contains("- 乙：审查备注：改为先跑测试"));
    assert_ne!(l4(&a2), before_l4);
    assert_ne!(a2["promptLayersHash"], a["promptLayersHash"]);
    // 清掉全部备注：L4 摘要回到与未配置备注时一致的形态（不再含同伴协作备注标题）。
    config::handle(&core, "template.patch",
        &json!({"name":"reviewer","changes":{"peerNotes":""}})).unwrap();
    config::handle(&core, "template.patch",
        &json!({"name":"general","changes":{"peerNotes":""}})).unwrap();
    let a3 = inspect("a");
    assert!(!text(&a3).contains("同伴协作备注"), "{}", text(&a3));
}
