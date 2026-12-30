//! Static reachability of the public desktop dispatch table. Never call destructive RPCs.
use quote::ToTokens;
use std::collections::BTreeSet;
use syn::{Expr, Pat, visit::Visit};

fn function(source: &str, name: &str) -> syn::ItemFn {
    syn::parse_file(source)
        .unwrap()
        .items
        .into_iter()
        .find_map(|item| match item {
            syn::Item::Fn(f) if f.sig.ident == name => Some(f),
            _ => None,
        })
        .unwrap()
}

fn tokens(x: &impl ToTokens) -> String {
    x.to_token_stream().to_string().replace(' ', "")
}

fn literals(p: &Pat) -> Vec<String> {
    match p {
        Pat::Or(or) => or.cases.iter().flat_map(literals).collect(),
        Pat::Lit(expr) => match &expr.lit {
            syn::Lit::Str(s) => vec![s.value()],
            _ => panic!("unexpected method pattern"),
        },
        Pat::Wild(_) | Pat::Ident(_) => vec![],
        _ => panic!("unclassified pattern {}", tokens(p)),
    }
}

struct Dispatch<'a> {
    key: &'a str,
    names: BTreeSet<String>,
    fallback: String,
    work: bool,
    sessions: BTreeSet<String>,
    denied: BTreeSet<String>,
}
impl<'ast> Visit<'ast> for Dispatch<'_> {
    fn visit_expr_match(&mut self, expr: &'ast syn::ExprMatch) {
        if !matches!(&*expr.expr, Expr::Path(p) if p.path.is_ident(self.key)) {
            return syn::visit::visit_expr_match(self, expr);
        }
        // Configuration preloads also match method names, without dispatching them.
        if expr
            .arms
            .iter()
            .any(|arm| tokens(&arm.body) == "Value::Null")
        {
            return;
        }
        for arm in &expr.arms {
            let body = tokens(&arm.body);
            let guard = arm
                .guard
                .as_ref()
                .map(|(_, g)| tokens(g))
                .unwrap_or_default();
            if matches!(arm.pat, Pat::Wild(_)) {
                self.fallback = body;
                continue;
            }
            if guard == r#"name.starts_with("group.work.")"# {
                self.work = body.starts_with("work::rpc(");
                continue;
            }
            if guard == "device.is_some()" {
                continue;
            }
            for name in literals(&arm.pat) {
                if name == "workspace.paired" {
                    assert!(
                        arm.attrs
                            .iter()
                            .any(|a| tokens(a) == r#"#[cfg(feature="mobile-fixture")]"#)
                    );
                    if !cfg!(feature = "mobile-fixture") {
                        continue;
                    }
                } else {
                    assert!(arm.attrs.is_empty(), "conditional dispatch {name}");
                    if !guard.is_empty() && guard != "device.is_none()" {
                        // Conditional special cases must also have a general route.
                        assert!(
                            guard.starts_with("p.get(")
                                || guard.starts_with("workspace::is_editor("),
                            "{guard}"
                        );
                        continue;
                    }
                }
                if name == "group.workspaceDirectories" {
                    assert!(body.contains("ifdevice.is_none(){returnErr(unknown())"));
                    continue;
                }
                let value = body.trim_start_matches('{').trim_start_matches("return");
                if value == "None" || value.starts_with("Err(") || value.starts_with("Some(Err(") {
                    self.denied.insert(name);
                    continue;
                }
                if body.contains("sessions::handle(") {
                    self.sessions.insert(name.clone());
                }
                if !body.contains("store::handle(") && !body.contains("chat::handle(") {
                    self.names.insert(name);
                }
            }
        }
    }
}

fn dispatch(source: &str, name: &str, key: &'static str) -> Dispatch<'static> {
    let mut d = Dispatch {
        key,
        names: BTreeSet::new(),
        fallback: String::new(),
        work: false,
        sessions: BTreeSet::new(),
        denied: BTreeSet::new(),
    };
    d.visit_block(&function(source, name).block);
    assert!(!d.names.is_empty());
    d
}

const RPC: &str = include_str!("../../native/rpc.rs");
const STORE: &str = include_str!("../../native/store.rs");
const SESSIONS: &str = include_str!("../../native/store/sessions.rs");
fn desktop(rpc: &str, store: &str, sessions: &str) -> BTreeSet<String> {
    let entry = dispatch(rpc, "route", "method");
    let chat = dispatch(include_str!("../../native/chat.rs"), "handle", "method");
    let mut names = entry.names;
    assert!(entry.fallback.contains("store::handle(") && entry.fallback.contains("chat::handle("));
    let stored = dispatch(store, "handle", "method");
    let reached = dispatch(sessions, "handle", "method");
    names.extend(
        stored
            .names
            .into_iter()
            .filter(|m| !stored.sessions.contains(m) || reached.names.contains(m)),
    );
    assert!(chat.work);
    names.extend(chat.names);
    names.extend(dispatch(include_str!("../../native/chat/work.rs"), "rpc", "name").names);
    names.retain(|name| !entry.denied.contains(name) && !stored.denied.contains(name));
    names
}

#[test]
fn desktop_catalog_covers_routed_and_client_composed_operations() {
    let mut names = desktop(RPC, STORE, SESSIONS);
    let cli = include_str!("../aliasagent.rs");
    let call = tokens(&function(cli, "call"));
    let upload = tokens(&function(cli, "upload_video"));
    let draft = tokens(&function(include_str!("draft_video.rs"), "import"));
    for op in [
        "video.upload.begin",
        "video.upload.part",
        "video.upload.finish",
        "video.upload.abort",
    ] {
        assert!(names.contains(op) && upload.contains(&format!(r#","{op}","#)));
    }
    assert!(
        draft.contains(r#"letmethod="group.draft.attachVideo""#)
            && names.contains("group.draft.attachVideo")
    );
    assert!(draft.contains("upload_video(") && draft.matches("request(socket,").count() >= 2);
    assert!(call.contains(r#"method=="group.draft.importVideo"&&!is_mobile{draft_video::import("#));
    names.insert("group.draft.importVideo".into());
    assert!(call.contains(r#"method=="video.upload"||method=="audio.import"{upload_video("#));
    names.extend(["video.upload".to_owned(), "audio.import".to_owned()]);
    for op in ["audio.play", "music.play"] {
        let branch = call
            .split_once(&format!(r#"method=="{op}"&&!is_mobile"#))
            .unwrap()
            .1
            .split("}else")
            .next()
            .unwrap();
        assert!(
            names.contains("workspace.show")
                && branch.contains(r#"request(&mutsocket,2,"workspace.show","#)
        );
        names.insert(op.to_owned());
    }
    let actual: BTreeSet<_> = super::super::methods()
        .iter()
        .map(|v| v["method"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(names, actual);
}

#[test]
fn catalog_mentions_and_device_only_branches_are_not_dispatch() {
    let shadow = RPC.replace(
        "match method {",
        r#"match method {
        "group.list" if device.is_none() => Err(unknown()),"#,
    );
    assert!(!desktop(&shadow, STORE, SESSIONS).contains("group.list"));
    let denied = RPC.replace("workspace::editor(core, method, p).await", "Err(unknown())");
    assert!(!desktop(&denied, STORE, SESSIONS).contains("workspace.inspect"));
    let partial = SESSIONS.replace(
        r#""session.list" | "group.list" =>"#,
        r#""session.list" =>"#,
    );
    assert!(!desktop(RPC, STORE, &partial).contains("group.list"));
    let missing = STORE.replace(r#"| "group.list""#, "");
    assert!(!desktop(RPC, &missing, SESSIONS).contains("group.list"));
    let mobile = RPC.replace(
        r#""workspace.inspect" =>"#,
        r#""workspace.inspect" if device.is_some() =>"#,
    );
    assert!(!desktop(&mobile, STORE, SESSIONS).contains("workspace.inspect"));
}

#[test]
fn peer_notes_draft_stays_catalogued_mobile_visible_and_read_only() {
    // 1) 公共目录里只出现一次，由 store 分发，移动端白名单放行。
    let catalog = super::super::methods();
    let entries: Vec<_> = catalog
        .iter()
        .filter(|v| v["method"] == "template.peerNotes.draft")
        .collect();
    assert_eq!(entries.len(), 1, "template.peerNotes.draft 必须在公共目录中唯一出现");
    let store = dispatch(STORE, "handle", "method");
    assert!(store.names.contains("template.peerNotes.draft"));
    let allowed = tokens(&function(RPC, "check_mobile"));
    assert!(
        allowed.contains(r#""template.peerNotes.draft""#),
        "移动端白名单缺少 template.peerNotes.draft"
    );
    // 2) 只读分流必须在 change() 的 match method 内、位于 read_live 之前，并显式 return，
    // 同时列入 needs_db，保证跑在配置+数据库锁下。
    let change = tokens(&function(include_str!("../../native/store/config.rs"), "change"));
    let arm = change
        .split_once(r#""template.peerNotes.draft"=>{"#)
        .expect("change() 缺少 template.peerNotes.draft 分支")
        .1;
    let arm_body = arm.split("}_=>read_live(").next().unwrap();
    assert!(arm_body.contains("read_only("), "{arm_body}");
    assert!(arm_body.contains("return"), "只读分支必须在 match 内显式 return：{arm_body}");
    assert!(
        !arm_body.contains("read_live("),
        "只读分支不得调用会写回迁移的 read_live：{arm_body}"
    );
    assert!(
        change.contains(
            r#""template.delete"|"template.save"|"template.patch"|"template.derive"|"template.peerNotes.draft""#
        ),
        "needs_db 未包含草稿方法：{change}"
    );
    // 3) 任何写回配置或广播事件的调用都不能出现在只读分支里。
    for forbidden in ["write(", "config.changed", "notify(", "save("] {
        assert!(!arm_body.contains(forbidden), "只读分支出现禁用调用 {forbidden}：{arm_body}");
    }
}
