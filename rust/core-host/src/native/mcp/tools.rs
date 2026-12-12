use super::*;
use sha2::{Digest, Sha256};
use std::collections::HashSet;

const NOTICE: &str = concat!(
    "This tool is provided by an external MCP server program, not by AliasAgent. ",
    "It runs outside the workspace boundary with this app's permissions; there ",
    "is no sandbox and no approval prompt, and its effects cannot be undone. ",
    "Its name, description and parameter schema are supplied by that server and ",
    "are not verified."
);
#[derive(Debug)]
pub(super) struct Tool {
    pub public: String,
    pub raw: String,
    pub definition: Value,
}

pub(super) fn safe(c: u8) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_')
}

fn public_name(server: &str, raw: &str) -> String {
    let prefix = format!("mcp__{server}__");
    if prefix.len() + raw.len() <= 128 && raw.bytes().all(safe) {
        return format!("{prefix}{raw}");
    }
    let segment: String = raw
        .encode_utf16()
        .take(64)
        .map(|u| {
            u8::try_from(u)
                .ok()
                .filter(|v| safe(*v))
                .map(char::from)
                .unwrap_or('_')
        })
        .collect();
    let digest = format!("{:x}", Sha256::digest(format!("{server}\0{raw}")));
    format!("{prefix}{segment}__h{}", &digest[..12])
}
fn has_header(node: &Value) -> bool {
    match node {
        Value::Object(map) => map.contains_key("x-mcp-header") || map.values().any(has_header),
        Value::Array(items) => items.iter().any(has_header),
        _ => false,
    }
}

pub(super) fn translate(server: &str, http: bool, items: &[Value]) -> Result<Vec<Tool>, String> {
    let mut names = HashSet::new();
    let mut tools = vec![];
    for item in items {
        let Some(raw) = item["name"].as_str().filter(|s| !s.is_empty()) else {
            eprintln!("[MCP] {server} missing tool name");
            continue;
        };
        let schema = &item["inputSchema"];
        if !schema.is_object() || http && has_header(schema) {
            eprintln!("[MCP] {server} skipping unsupported schema for {raw:?}");
            continue;
        }
        let public = public_name(server, raw);
        if !names.insert(public.clone()) {
            return Err(format!("工具名重复或冲突 {public}"));
        }
        let mut description = format!("MCP tool \"{raw}\" from server \"{server}\"\n\n{NOTICE}");
        if let Some(d) = item["description"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            description.push_str("\n\n");
            description.push_str(d);
        }
        let definition = json!({"name":public,"description":description,"input_schema":schema});
        tools.push(Tool {
            public,
            raw: raw.to_owned(),
            definition,
        });
    }
    tools.sort_by(|a, b| a.raw.encode_utf16().cmp(b.raw.encode_utf16()));
    Ok(tools)
}
fn mime(v: &Value) -> &str {
    v["mimeType"]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or("unknown type")
}
fn bytes(v: &Value) -> usize {
    v.as_str().map(|s| s.encode_utf16().count()).unwrap_or(0)
}
fn block(v: &Value) -> String {
    if !v.is_object() {
        let kind = match v {
            Value::Array(_) => "List",
            Value::String(_) => "String",
            Value::Null => "Null",
            Value::Bool(_) => "bool",
            _ if v.is_f64() => "double",
            _ => "int",
        };
        return format!("[unsupported content block: not an object ({kind}) ignored]");
    }
    match v["type"].as_str().unwrap_or("null") {
        "text" => v["text"].as_str().unwrap_or_default().into(),
        "image" => format!(
            "[image omitted: {}, {} base64 bytes — this build does not forward MCP images to the model]",
            mime(v),
            bytes(&v["data"])
        ),
        "audio" => format!(
            "[audio omitted: {}, {} base64 bytes]",
            mime(v),
            bytes(&v["data"])
        ),
        "resource_link" => {
            let uri = v["uri"].as_str().unwrap_or_default();
            let label = v["name"].as_str().filter(|s| !s.is_empty()).unwrap_or(uri);
            let suffix = v["mimeType"]
                .as_str()
                .filter(|s| !s.is_empty())
                .map(|s| format!(" ({s})"))
                .unwrap_or_default();
            format!("[resource link: {label} {uri}{suffix}]")
        }
        "resource" => {
            let r = &v["resource"];
            if !r.is_object() {
                return "[embedded resource: malformed (resource is not an object)]".into();
            }
            let uri = r["uri"].as_str().unwrap_or_default();
            if let Some(text) = r["text"].as_str() {
                return format!("[embedded resource {uri}]\n{text}");
            }
            if !r["blob"].is_null() {
                return format!(
                    "[embedded resource omitted: {}, {} base64 bytes]",
                    mime(r),
                    bytes(&r["blob"])
                );
            }
            format!("[embedded resource {uri}]")
        }
        kind => format!("[unsupported content type \"{kind}\" ignored]"),
    }
}
pub(super) fn result(server: &str, raw: &str, value: &Value) -> Value {
    let rt = &value["resultType"];
    if rt == "input_required" {
        return error(format!(
            "MCP {server}: tool \"{raw}\" requires client input (MRTR), unsupported"
        ));
    }
    if !rt.is_null() && rt != "complete" {
        return error(format!(
            "MCP {server}: tool \"{raw}\" returned unsupported resultType {rt} (this build only understands \"complete\")"
        ));
    }
    let mut text = value["content"]
        .as_array()
        .into_iter()
        .flatten()
        .map(block)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n");
    if text.is_empty() && !value["structuredContent"].is_null() {
        text = value["structuredContent"].to_string()
    }
    if value["isError"] == true {
        if text.is_empty() {
            text = format!("MCP {server}: tool \"{raw}\" failed (isError=true) with no content")
        }
        return error(text);
    }
    json!({"ok":true,"content":text})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn translation_is_deterministic_lossless_and_atomic() {
        let raw = json!({"name":"🐟 a?","description":"   desc ","inputSchema":{"type":"object","properties":{}}});
        let guarded = json!({"name":"header","inputSchema":{"items":[{"x-mcp-header":true}]}});
        let list = translate(
            "ok",
            true,
            &[raw.clone(), guarded.clone(), json!({"name":"bad"})],
        )
        .unwrap();
        assert_eq!(list.len(), 1);
        let t = &list[0];
        assert!(t.public.starts_with("mcp__ok_____a___h"));
        assert_eq!(t.raw, "🐟 a?");
        assert_eq!(t.definition["input_schema"], raw["inputSchema"]);
        assert!(
            t.definition["description"]
                .as_str()
                .unwrap()
                .ends_with("\n\ndesc")
        );
        assert_eq!(translate("ok", false, &[guarded]).unwrap().len(), 1);
        assert!(translate("ok", false, &[raw.clone(), raw]).is_err());
        assert_ne!(public_name("ok", "a#"), public_name("ok", "a?"));
        assert!(public_name(&"x".repeat(32), &"t".repeat(200)).len() <= 128);
    }
    #[test]
    fn result_text_omits_binary_and_preserves_errors() {
        let mapped = result(
            "s",
            "r",
            &json!({"content":[{"type":"text","text":"hi"},{"type":"image","data":"deadbeef"}],"structuredContent":{"ignored":true}}),
        );
        let s = mapped["content"].as_str().unwrap();
        assert!(s.starts_with("hi\n\n[image omitted: unknown type, 8"));
        assert!(!s.contains("deadbeef"));
        assert_eq!(
            result("s", "r", &json!({"structuredContent":{"x":1}}))["content"],
            r#"{"x":1}"#
        );
        assert_eq!(
            result("s", "r", &json!({"resultType":"input_required"}))["ok"],
            false
        );
        assert_eq!(
            result(
                "s",
                "r",
                &json!({"content":[{"type":"text","text":"reason"}],"isError":true})
            )["error"],
            "reason"
        );
    }
}
