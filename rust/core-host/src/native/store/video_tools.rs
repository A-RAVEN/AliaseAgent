//! Resolve video choices without rewriting legacy templates on read.
use super::*;
use crate::native::video;
const NAMES: [&str; 3] = ["video_overview", "read_video_frames", "read_video"];

fn has(t: &Value, name: &str) -> bool {
    t["tools"]
        .as_array()
        .is_some_and(|a| a.iter().any(|v| v == name))
}

fn choices(t: &Value) -> Value {
    if t["tool_policy_version"] == 1 {
        return t.get("tool_overrides").cloned().unwrap_or(json!({}));
    }
    let mut overrides = json!({});
    if t["tools"].as_array().is_none_or(Vec::is_empty)
        || t["tools_explicit"] == true
        || NAMES.iter().any(|name| has(t, name))
    {
        for name in NAMES {
            overrides[name] = json!(has(t, name));
        }
    }
    overrides
}

pub(super) fn validate(input: &Value, patch: bool) -> Result<(), RpcError> {
    let entries = input
        .as_object()
        .ok_or_else(|| invalid("toolOverrides 必须是对象"))?;
    for (name, value) in entries {
        if !NAMES.contains(&name.as_str()) || !(value.is_boolean() || patch && value.is_null()) {
            return Err(invalid(
                "仅可对三个视频工具指定 true、false 或 null 恢复默认",
            ));
        }
    }
    Ok(())
}

pub(super) fn save(
    t: &mut Value,
    source: &Value,
    draft: &Value,
    changed: &Value,
) -> Result<(), RpcError> {
    let mut selected = if !source.is_null() {
        choices(source)
    } else if draft.get("toolOverrides").is_some() {
        json!({})
    } else {
        choices(t)
    };
    if t["tools"].as_array().is_some_and(Vec::is_empty)
        && draft.get("toolOverrides").is_none()
        && changed.get("tools").is_some()
    {
        selected = choices(&json!({"tools":[]}));
    }
    if let Some(delta) = draft.get("toolOverrides") {
        validate(delta, true)?;
        for (name, value) in delta.as_object().unwrap() {
            if value.is_null() {
                selected.as_object_mut().unwrap().remove(name);
            } else {
                selected[name] = value.clone();
            }
        }
    }
    t["tools"]
        .as_array_mut()
        .unwrap()
        .retain(|n| !NAMES.contains(&n.as_str().unwrap_or("")));
    t["tool_policy_version"] = json!(1);
    t["tool_overrides"] = selected;
    Ok(())
}

pub(in crate::native) fn resolve(cfg: &Value, t: &Value) -> Value {
    let mut result = t["tools"].as_array().cloned().unwrap_or_default();
    result.retain(|v| !NAMES.contains(&v.as_str().unwrap_or("")));
    let settings = choices(t);
    let kind = templates::external_kind(cfg, t);
    let p = &cfg["providers"][field(t, "provider")];
    let entry = p["models"]
        .as_array()
        .and_then(|a| a.iter().find(|m| m["id"] == t["model"]))
        .unwrap_or(&Value::Null);
    let native = kind.is_none()
        && video::messages_route(p)
        && video::declaration(entry) == "declared"
        && entry["kind"] != "video";
    let image = matches!(kind, None | Some("codex"))
        && t["input_modalities"]
            .as_array()
            .is_some_and(|a| a.iter().any(|m| m == "image"));
    let proxy = video::analysis_target(cfg, &cfg["video_analysis_default"]).is_ok();
    let mut states = json!({});
    for name in NAMES {
        let explicit = settings[name].as_bool();
        let available = if name == "read_video" {
            native
        } else {
            image || proxy
        };
        let default = if name == "read_video" {
            native
        } else {
            image && has(t, "read_image") || proxy
        };
        let enabled = available && explicit.unwrap_or(default);
        let reason = if explicit == Some(false) {
            "已关闭"
        } else if !available && name == "read_video" {
            "模型或接口未提供原生视频输入"
        } else if !available {
            "没有图片输入通道或已配置的视觉委托"
        } else if !enabled {
            "未授权读图，默认关闭"
        } else {
            ""
        };
        states[name] = json!({"source":if explicit.is_some() {"explicit"} else {"default"},
            "enabled":enabled, "available":available, "defaultEnabled":default, "reason":reason});
        if enabled {
            result.push(json!(name));
        }
    }
    json!({"tools":result,"toolOverrides":settings,"toolStates":states})
}
