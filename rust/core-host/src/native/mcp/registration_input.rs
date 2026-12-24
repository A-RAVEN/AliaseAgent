//! The persisted capability remains mcp_register. Only provider-facing schemas
//! are expanded. No user-provided map keys or field values enter diagnostics.
use super::*;

const COMMON: &[&str] = &["name", "enabled"];
const LOCAL: &[&str] = &["command", "args", "cwd", "env"];
const HTTP: &[&str] = &["url", "headers"];
const STDIO_NAME: &str = "mcp_register_stdio";
const HTTP_NAME: &str = "mcp_register_http";

pub(in crate::native) fn capability(name: &str) -> &str {
    match name {
        STDIO_NAME | HTTP_NAME => "mcp_register",
        _ => name,
    }
}

pub(in crate::native) fn registration_name(name: &str) -> bool {
    capability(name.strip_prefix("mcp:aliasagent/").unwrap_or(name)) == "mcp_register"
}

pub(in crate::native) fn expand(defs: &mut Value) {
    let Some(items) = defs.as_array_mut() else {
        return;
    };
    let Some(at) = items.iter().position(|t| t["name"] == "mcp_register") else {
        return;
    };
    let original = items.remove(at);
    for (offset, (name, required, keys, method)) in [
        (STDIO_NAME, "command", LOCAL, "本机 stdio 进程"),
        (HTTP_NAME, "url", HTTP, "HTTP 服务"),
    ]
    .into_iter()
    .enumerate()
    {
        let mut item = original.clone();
        item["name"] = json!(name);
        item["description"] = json!(format!(
            "注册或替换 MCP {method}。修改持久应用配置 config.json，重启后仍生效。stdio 以本机用户权限启动进程，没有沙箱或审批提示，外部操作不可撤销。发现的工具从下一次模型请求起可用。"
        ));
        let schema = &mut item["input_schema"];
        if name == STDIO_NAME {
            schema["required"] = json!(["name", "command", "args"]);
            schema["properties"]["args"]["description"] = json!(
                "逐项填写全部启动参数，包括程序要运行的脚本和服务目录；独立无参程序填空数组。"
            );
        } else {
            schema["required"] = json!(["name", required]);
        }
        schema["properties"]
            .as_object_mut()
            .unwrap()
            .retain(|k, _| COMMON.contains(&k.as_str()) || keys.contains(&k.as_str()));
        schema["properties"][required]["minLength"] = json!(1);
        items.insert(at + offset, item);
    }
}

fn shape(v: &Value) -> &'static str {
    match v {
        Value::String(s) if s.trim().is_empty() => "empty",
        Value::String(_) => "string",
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::Array(a) if a.iter().all(Value::is_string) => "string[]",
        Value::Array(_) => "array",
        Value::Object(o) if o.values().all(Value::is_string) => "string-map",
        Value::Object(_) => "object",
    }
}
pub(super) fn fields(p: &Value) -> Value {
    let mut out = json!({});
    for &k in COMMON.iter().chain(LOCAL).chain(HTTP) {
        if let Some(v) = p.get(k) {
            out[k] = json!(shape(v));
        }
    }
    out
}
fn invalid_input(p: &Value, code: &str, reason: &str) -> Value {
    json!({"ok":false,"code":code,"error":reason,"fields":fields(p),"saved":false})
}

pub(super) fn check(method: &str, p: &Value) -> Result<(), Value> {
    let err = |code, reason| Err(invalid_input(p, code, reason));
    let Some(map) = p.as_object() else {
        return err("type", "参数必须是对象");
    };
    if !map.contains_key("name") {
        return err("missing", "缺少 name，请填写服务名");
    }
    let cmd = map.contains_key("command");
    let url = map.contains_key("url");
    if cmd && url {
        return err(
            "conflict",
            "command 与 url 不能同时提供。请只保留本次传输的字段。",
        );
    }
    let local = match method {
        STDIO_NAME => true,
        HTTP_NAME => false,
        "mcp_register" if !cmd && !url => {
            return err("missing", "缺少传输入口，请填写 command 或 url 其中一项");
        }
        _ => cmd,
    };
    for k in map.keys().map(String::as_str) {
        if !COMMON.contains(&k) && !LOCAL.contains(&k) && !HTTP.contains(&k) {
            return err("unknown_field", "含未支持的字段，请仅保留工具定义中的字段");
        }
        if (local && HTTP.contains(&k)) || (!local && LOCAL.contains(&k)) {
            return err(
                "transport",
                if local {
                    "本机 stdio 需要 command，请移除 url、headers"
                } else {
                    "HTTP 需要 url，请移除 command、args、cwd、env"
                },
            );
        }
    }
    if local && !cmd {
        return err("missing", "缺少 command，请填写本机程序路径");
    }
    if !local && !url {
        return err("missing", "缺少 url，请填写 HTTP 地址");
    }
    for (k, v) in map {
        let expected = match k.as_str() {
            "enabled" => "boolean",
            "args" => "string[]",
            "headers" | "env" => "string-map",
            _ => "string",
        };
        if shape(v) == "empty" || v.is_null() {
            return err(
                "empty",
                &format!("{k} 不能留空或传 null，可选字段可直接省略"),
            );
        }
        if shape(v) != expected {
            return err("type", &format!("{k} 类型错误，请使用 {expected}"));
        }
    }
    if method == STDIO_NAME
        && p["enabled"] != false
        && p["command"]
            .as_str()
            .and_then(|s| s.rsplit(['/', '\\']).next())
            .is_some_and(|s| s.eq_ignore_ascii_case("node") || s.eq_ignore_ascii_case("node.exe"))
        && p["args"].as_array().is_none_or(|a| {
            a.iter()
                .all(|v| v.as_str().is_none_or(|s| s.trim().is_empty()))
        })
        && !p["env"].as_object().is_some_and(|m| {
            m.iter().any(|(k, v)| {
                k.eq_ignore_ascii_case("NODE_OPTIONS")
                    && v.as_str().is_some_and(|s| !s.trim().is_empty())
            })
        })
        && std::env::var_os("NODE_OPTIONS").is_none()
    {
        return err(
            "missing",
            "Node 缺少服务启动参数。请在 args 中依次填写服务脚本和服务需要的参数。尚未写入或启动。",
        );
    }
    Ok(())
}

pub(in crate::native) fn redact_call(call: &mut Value) {
    let Some(name) = call["name"].as_str().or_else(|| call["toolName"].as_str()) else {
        return;
    };
    if !registration_name(name) {
        return;
    }
    for key in ["input", "arguments"] {
        if let Some(input) = call.get(key) {
            let mut known = fields(input);
            if input["redacted"] == true && known == json!({}) {
                for &field in COMMON.iter().chain(LOCAL).chain(HTTP) {
                    if matches!(
                        input["fields"][field].as_str(),
                        Some(
                            "empty"
                                | "string"
                                | "boolean"
                                | "number"
                                | "string[]"
                                | "array"
                                | "object"
                                | "string-map"
                                | "null"
                        )
                    ) {
                        known[field] = input["fields"][field].clone();
                    }
                }
            }
            call[key] = json!({"redacted":true,"fields":known});
        }
    }
}

// Returned token exists only in Recovery for one member step. Invalid fields
// cannot mint new attempts simply by varying an unrelated argument or secret.
pub(in crate::native) fn operation(name: &str, input: &Value) -> Value {
    if !registration_name(name) {
        return input.clone();
    }
    if let Err(e) = check(name, input) {
        return json!([e["code"], e["error"]]);
    }
    if let Err(e) = super::registration::parse(name, input) {
        return json!(e);
    }
    let mut normalized = input.clone();
    if normalized["enabled"] == true {
        normalized.as_object_mut().unwrap().remove("enabled");
    }
    for k in ["env", "args", "headers"] {
        if normalized[k] == json!({}) || normalized[k] == json!([]) {
            normalized.as_object_mut().unwrap().remove(k);
        }
    }
    use sha2::{Digest, Sha256};
    json!(format!("{:x}", Sha256::digest(normalized.to_string())))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn separate_transports_and_safe_feedback() {
        let mut defs = crate::native::tools::definitions(&["mcp_register".into()]);
        expand(&mut defs);
        assert_eq!(defs.as_array().unwrap().len(), 2);
        for (i, method, key, other) in [
            (0, STDIO_NAME, "command", "url"),
            (1, HTTP_NAME, "url", "command"),
        ] {
            assert_eq!(defs[i]["name"], method);
            assert_eq!(
                defs[i]["input_schema"]["required"],
                if i == 0 {
                    json!(["name", key, "args"])
                } else {
                    json!(["name", key])
                }
            );
            assert!(defs[i]["input_schema"]["properties"].get(other).is_none());
            assert_eq!(capability(method), "mcp_register");
            assert!(check(method, &json!({"name":"s",key:"p"})).is_ok());
            for (p, code) in [
                (json!({"name":"s"}), "missing"),
                (json!({"name":"s",key:"p",other:"hidden"}), "conflict"),
                (json!({"name":"s",other:"hidden"}), "transport"),
                (json!({"name":"s",key:null}), "empty"),
                (json!({"name":"s",key:" "}), "empty"),
                (json!({"name":"s",key:42}), "type"),
                (json!({"name":"s",key:"p","hidden":1}), "unknown_field"),
            ] {
                let error = check(method, &p).unwrap_err();
                assert_eq!(error["code"], code);
                assert!(!error.to_string().contains("hidden"));
            }
        }
        for name in ["mcp_register", STDIO_NAME, HTTP_NAME] {
            let mut c = json!({"name":format!("mcp:aliasagent/{name}"),"input":{"command":"private","env":{"hidden":"private"}},"arguments":{"url":"private"}});
            redact_call(&mut c);
            let old = c.clone();
            redact_call(&mut c);
            assert_eq!(c, old);
            assert!(!c.to_string().contains("private") && !c.to_string().contains("hidden"));
        }
    }
}
