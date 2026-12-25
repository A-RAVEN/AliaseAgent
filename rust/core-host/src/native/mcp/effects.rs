//! Receipt adapters. These classify the original MCP envelope before text flattening.
//! A server-provided description, name or readOnlyHint alone is never proof of a read.
use super::{Value, json};

pub(super) fn standard_key(raw: &str) -> Option<&'static str> {
    match raw {
        "read_file" | "read_text_file" | "read_media_file" => Some("path"),
        "read_multiple_files" => Some("paths"),
        _ => None,
    }
}

pub(super) fn classify(filesystem: bool, item: &Value) -> Value {
    let props = &item["inputSchema"]["properties"];
    let raw = item["name"].as_str().unwrap_or("");
    if filesystem
        && item["annotations"]["readOnlyHint"] == true
        && let Some(field) = standard_key(raw)
    {
        let output = &item["outputSchema"]["properties"]["content"];
        let kind = match raw {
            "read_media_file" if output["type"] == "array" => "media",
            "read_multiple_files"
                if props[field]["items"]["type"] == "string" && output["type"] == "string" =>
            {
                "batch"
            }
            "read_text_file" | "read_file" if output["type"] == "string" => "text",
            _ => return Value::Null,
        };
        if props[field]["type"] == if kind == "batch" { "array" } else { "string" } {
            return json!({"kind":kind,"field":field});
        }
    }
    // A standard embedded resource must be bound to the requested URI.
    // Never promote an arbitrary textual return or a resource_link.
    let candidates: Vec<_> = props
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(k, v)| v["type"] == "string" && (*k == "uri" || v["format"] == "uri"))
        .map(|(k, _)| k)
        .collect();
    if let [field] = candidates.as_slice() {
        return json!({"kind":"resource","field":field});
    }
    Value::Null
}

pub(super) fn observe(contract: &Value, input: &Value, response: &Value) -> Option<Value> {
    let kind = contract["kind"].as_str()?;
    let arg = &input[contract["field"].as_str()?];
    let result = &response["structuredContent"]["content"];
    let content = &response["content"];
    let text = || {
        result.as_str().filter(|text| {
            content.as_array().is_some_and(|blocks| {
                blocks.len() == 1 && blocks[0]["type"] == "text" && blocks[0]["text"] == *text
            })
        })
    };
    let mut ok = vec![];
    let mut total = 1;
    if kind == "batch" {
        let paths = arg.as_array()?;
        total = paths.len();
        // The reference server emits one ordered record per requested path.
        // Reject ambiguous joins even if a payload happens to resemble another header.
        let chunks: Vec<_> = text()?.split("\n---\n").collect();
        if total == 0 || chunks.len() != total {
            return None;
        }
        for (path, chunk) in paths.iter().zip(chunks) {
            let path = path.as_str()?;
            if path.is_empty() {
                return None;
            }
            let rest = chunk.strip_prefix(path)?.strip_prefix(':')?;
            if rest.starts_with('\n') && rest.len() >= 2 && rest.ends_with('\n') {
                ok.push(path)
            } else if !rest.starts_with(" Error - ") {
                return None;
            }
        }
    } else {
        let path = arg.as_str().filter(|s| !s.is_empty())?;
        let success = match kind {
            "text" => text().is_some(),
            "media" => {
                use base64::{Engine, engine::general_purpose::STANDARD};
                let valid =
                    |data: &Value| data.as_str().is_some_and(|v| STANDARD.decode(v).is_ok());
                result == content
                    && content.as_array().is_some_and(|a| {
                        a.len() == 1
                            && match a[0]["type"].as_str() {
                                Some("image" | "audio") => valid(&a[0]["data"]),
                                Some("resource") => {
                                    let r = &a[0]["resource"];
                                    valid(&r["blob"])
                                        && r["uri"]
                                            .as_str()
                                            .and_then(|u| reqwest::Url::parse(u).ok())
                                            .and_then(|u| u.to_file_path().ok())
                                            .is_some_and(|p| p == std::path::Path::new(path))
                                }
                                _ => false,
                            }
                    })
            }
            "resource" => {
                reqwest::Url::parse(path).is_ok()
                    && content.as_array().is_some_and(|a| {
                        let mut matches = a
                            .iter()
                            .filter(|b| b["type"] == "resource" && b["resource"]["uri"] == path);
                        matches
                            .next()
                            .is_some_and(|b| b["resource"]["text"].is_string())
                            && matches.next().is_none()
                    })
            }
            _ => false,
        };
        if success {
            ok.push(path)
        }
    }
    Some(json!({"total":total,"paths":ok}))
}
