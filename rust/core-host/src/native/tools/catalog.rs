//! One business process owns one sidecar and one tool catalog. The sidecar
//! initializes search once per process. Neither discovery export requires
//! a chat context, a browser session, or a model request.
use super::*;
use std::sync::LazyLock;
use tokio::sync::watch;

static BASE: LazyLock<Value> = LazyLock::new(|| build(false, &Value::Null));
static ACTIVE: OnceLock<Value> = OnceLock::new();
static PENDING: OnceLock<watch::Receiver<bool>> = OnceLock::new();

#[cfg(test)]
mod tests;

pub(super) fn current() -> &'static Value {
    ACTIVE.get().unwrap_or_else(|| &BASE)
}

pub(in crate::native) fn available(name: &str) -> bool {
    current().get(name).is_some()
}

pub(in crate::native) fn names() -> Vec<String> {
    let mut names: Vec<_> = current().as_object().unwrap().keys().cloned().collect();
    names.sort();
    names
}

fn search_config(config: &Value) -> Value {
    let mut search = config["search"].as_object().cloned().unwrap_or_default();
    search.remove("session_model");
    if let Some(name) = config["agent_types"]["general"]["provider"].as_str() {
        let provider = &config["providers"][name];
        if provider["kind"].as_str().is_none_or(str::is_empty)
            && let Some(key) = provider["api_key"].as_str()
        {
            let base = provider["base_url"]
                .as_str()
                .filter(|s| !s.is_empty())
                .unwrap_or("https://api.anthropic.com");
            search.insert(
                "session_model".into(),
                json!({"base_url":base,"api_key":key}),
            );
        }
    }
    Value::Object(search)
}

fn build(browser: bool, providers: &Value) -> Value {
    let mut catalog: Value = serde_json::from_str(include_str!("../tool_definitions.json"))
        .expect("invalid bundled tool definitions");
    catalog["group_external_send"]["input_schema"]["properties"]["tasks"]["items"]["properties"]["requiredResults"] = super::result_schema();
    if !browser {
        catalog
            .as_object_mut()
            .unwrap()
            .retain(|name, _| !name.starts_with("browser_"));
    }
    let mut names = vec![];
    let mut description = String::from("Search the web using available providers.\n\nAvailable: ");
    for provider in providers.as_array().into_iter().flatten() {
        let Some(name) = provider["name"].as_str().filter(|s| !s.trim().is_empty()) else {
            continue;
        };
        if names.contains(&name) {
            continue;
        }
        names.push(name);
        description.push_str(&format!(
            "\n- {name}: {}",
            provider["description"].as_str().unwrap_or("")
        ));
    }
    if names.is_empty() {
        catalog.as_object_mut().unwrap().remove("web_search");
        catalog.as_object_mut().unwrap().remove("web_fetch");
    } else {
        let tool = &mut catalog["web_search"];
        tool["description"] = json!(description);
        let field = &mut tool["input_schema"]["properties"]["providers"];
        field["items"]["enum"] = json!(names);
        field["description"] = json!(format!(
            "Which search providers to use. Empty = use all configured providers ({}).",
            names.join(", ")
        ));
    }
    catalog
}

fn discover(cfg: &Value, mut invoke: impl FnMut(&str, &Value) -> RpcResult) -> Value {
    // Optional runtimes fail independently. Never log provider configuration,
    // search keys or the sidecar's raw reply on a parse/initialization error.
    let mut probe = |method: &str, input: &Value| {
        invoke(method, input).unwrap_or_else(|err| {
            eprintln!("[rust-worker] tool probe {method} failed code={}", err.code);
            Value::Null
        })
    };
    let search = probe("ensure_search_infra", &search_config(cfg));
    let providers = if search["ok"] == true {
        probe("get_search_providers", &Value::Null)
    } else {
        eprintln!("[rust-worker] search initialization unavailable");
        Value::Null
    };
    let browser = probe("browser_available", &Value::Null);
    let enabled = browser["ok"] == true && browser["available"] == true;
    let catalog = build(enabled, &providers);
    eprintln!(
        "[rust-worker] tool discovery complete browser={enabled} search={}",
        catalog.get("web_search").is_some()
    );
    catalog
}

pub(in crate::native) fn start(core: &Core) {
    let (tx, rx) = watch::channel(false);
    if PENDING.set(rx).is_err() {
        return;
    }
    let path = core.sidecar.clone();
    let config = settings(core);
    // A cold browser probe can take longer than the shell startup deadline.
    // This thread owns no Core, DB, output pipe or data-root lock. In particular
    // it must not hold up Tokio runtime shutdown while an optional probe runs.
    let started = std::thread::Builder::new()
        .name("tool-discovery".into())
        .spawn(move || {
            match path.canonicalize() {
                Ok(library) => {
                    let catalog = discover(&config, |name, input| {
                        native_call(&library, Path::new(""), "", name, input, None)
                    });
                    let _ = ACTIVE.set(catalog);
                }
                Err(err) => eprintln!("[rust-worker] unable to probe {}: {err}", path.display()),
            }
            tx.send_replace(true);
        });
    if let Err(err) = started {
        eprintln!("[rust-worker] failed to start tool discovery: {err}");
    }
}

fn requires_catalog(method: &str, p: &Value) -> bool {
    match method {
        "agent.send"
        | "group.send"
        | "group.step.retry"
        | "session.imageCapability"
        | "template.list"
        | "template.save"
        | "template.derive"
        | "template.patch"
        | "config.get" => true,
        "session.create" | "group.member.update" | "group.member.add" => {
            p["overrides"]["toolsSubset"].is_array()
        }
        _ => false,
    }
}

pub(in crate::native) async fn ready(method: &str, p: &Value) {
    if requires_catalog(method, p)
        && let Some(rx) = PENDING.get()
    {
        let mut rx = rx.clone();
        // A failed discovery thread closes its sender; the base tools remain.
        let _ = rx.wait_for(|ready| *ready).await;
    }
}
