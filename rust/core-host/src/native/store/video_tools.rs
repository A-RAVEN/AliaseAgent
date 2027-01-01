//! Resolve video and group tool choices without rewriting legacy templates on read.
use super::*;
use crate::native::video;
const NAMES: [&str; 3] = ["video_overview", "read_video_frames", "read_video"];

const AUDIO: [&str; 13] = ["audio_overview", "read_audio_section", "read_audio","music_overview","read_music_section","compare_music","music_notes","music_parts","music_midi","music_compose_midi","audio_edit","audio_preview","audio_export"];
const CROSS: [&str; 4] = [
    "group_create_child",
    "group_external_send",
    "group_external_read",
    "group_external_decide",
];

// Only exact, known legacy presets can acquire new tools without an explicit choice.
fn cross_default(t: &Value) -> bool {
    if let Some(v) = t["cross_default"].as_bool() {
        return v;
    }
    if t["tools_explicit"] == true || CROSS.iter().any(|n| has(t, n)) {
        return false;
    }
    let Some(tools) = t["tools"].as_array() else {
        return false;
    };
    let base = [
        "read_file",
        "write_file",
        "edit_file",
        "list_dir",
        "get_current_time",
        "glob_file",
        "grep_file",
        "read_image",
        "run_command",
        "read_spill",
        "spawn_subagent",
        "generate_image",
        "browser_navigate",
        "browser_click",
        "browser_type",
        "browser_snapshot",
    ];
    let ordinary = |n: &&str| !AUDIO.contains(n) && !NAMES.contains(n) && !CROSS.contains(n);
    let actual = tools
        .iter()
        .filter_map(Value::as_str)
        .filter(ordinary)
        .collect::<std::collections::BTreeSet<_>>();
    actual == base.into_iter().collect()
        || actual == templates::DEFAULTS.into_iter().filter(ordinary).collect()
}

fn has(t: &Value, name: &str) -> bool {
    t["tools"]
        .as_array()
        .is_some_and(|a| a.iter().any(|v| v == name))
}

fn choices(t: &Value) -> Value {
    let mut overrides = t.get("tool_overrides").cloned().unwrap_or(json!({}));
    // A legacy positive selection must survive stripping managed tool names on save.
    for name in AUDIO {
        if has(t, name) && overrides.get(name).is_none()
            && !matches!(name, "audio_edit" | "audio_export" | "music_midi" | "music_compose_midi") {
            overrides[name] = json!(true);
        }
    }
    if t["tool_policy_version"] != 1
        && (t["tools"].as_array().is_none_or(Vec::is_empty)
            || t["tools_explicit"] == true
            || NAMES.iter().any(|name| has(t, name)))
    {
        for name in NAMES {
            overrides[name] = json!(has(t, name));
        }
    }
    if CROSS.iter().any(|n| has(t, n)) {
        for name in CROSS {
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
        if (!AUDIO.contains(&name.as_str())
            && !NAMES.contains(&name.as_str())
            && !CROSS.contains(&name.as_str()))
            || !(value.is_boolean() || patch && value.is_null())
        {
            return Err(invalid(
                "仅可对音视频或跨群工具指定 true、false 或 null 恢复默认",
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
    full_save: bool,
) -> Result<(), RpcError> {
    let mut selected = if source.is_null() { json!({}) } else { choices(source) };
    let provided = changed.get("tools").is_some();
    let managed = || NAMES.iter().chain(AUDIO.iter()).chain(CROSS.iter());
    let contains_managed = managed().any(|name| has(t, name));
    let empty = t["tools"].as_array().is_some_and(Vec::is_empty);
    // Editors send ordinary tools separately from per-tool overrides. A mixed
    // list, or an explicit clear without overrides, replaces the entire set.
    if provided && (contains_managed || (empty && changed.get("toolOverrides").is_none())) {
        for &name in managed() {
            selected[name] = json!(has(t, name));
        }
    }
    let ordinary = |v: &Value| {
        v["tools"].as_array().into_iter().flatten().filter_map(Value::as_str)
            .filter(|n| !managed().any(|m| n == m)).map(str::to_owned)
            .collect::<std::collections::BTreeSet<_>>()
    };
    let unchanged = full_save && !source.is_null() && !contains_managed
        && changed.get("toolOverrides").is_some() && ordinary(t) == ordinary(source);
    let inherit = if provided && !unchanged {
        cross_default(t)
    } else {
        source.is_null() || cross_default(source)
    };
    t["cross_default"] = json!(inherit);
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
    t["tools"].as_array_mut().unwrap().retain(|n| {
        !AUDIO.contains(&n.as_str().unwrap_or(""))
            && !NAMES.contains(&n.as_str().unwrap_or(""))
            && !CROSS.contains(&n.as_str().unwrap_or(""))
    });
    t["tool_policy_version"] = json!(1);
    t["tool_overrides"] = selected;
    Ok(())
}

/// Read-only `toolStates.web_search` shared by `template.list` and `member_info`.
/// Availability comes from the dynamic catalog, so a template choice never
/// exposes `web_search` while no search backend is configured.
pub(super) fn web_search_state(template_tools: &Value, search_available: bool) -> Value {
    let selected = template_tools
        .as_array()
        .is_some_and(|items| items.iter().any(|item| item == "web_search"));
    if !search_available {
        return json!({"available":false,"defaultEnabled":false,"enabled":false,
            "source":"default","reason":"未配置可用搜索后端（支持 deepseek、zhipuai、kimi）"});
    }
    if selected {
        json!({"available":true,"defaultEnabled":false,"enabled":true,
            "source":"explicit","reason":"已启用"})
    } else {
        json!({"available":true,"defaultEnabled":false,"enabled":false,
            "source":"default","reason":"模板未启用"})
    }
}

pub(in crate::native) fn resolve(cfg: &Value, t: &Value) -> Value {
    let mut result = t["tools"].as_array().cloned().unwrap_or_default();
    result.retain(|v| {
        !AUDIO.contains(&v.as_str().unwrap_or(""))
            && !NAMES.contains(&v.as_str().unwrap_or(""))
            && !CROSS.contains(&v.as_str().unwrap_or(""))
    });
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
    // Resolve against the stored tool selection, before adding any global tools.
    // Do not broaden the original upload / editing policy with local analysis.
    let local_default = t["tools_explicit"] != true
        && t["tools"].as_array().is_some_and(|items| !items.is_empty());
    let prior_default = local_default && (cross_default(t)
        || (has(t, "read_image") && !NAMES.iter().any(|k| has(t, k))));
    let analysis = std::env::var_os("ALIASAGENT_DISABLE_AUDIO_ANALYSIS").is_none();
    for name in AUDIO {
        let native_audio = kind.is_none() && video::audio_route(p, entry);
        let local_reader = matches!(name, "audio_overview" | "read_audio_section");
        let available = (!local_reader || analysis) && (name != "read_audio" || native_audio);
        let available=available && (!matches!(name,"audio_edit"|"audio_preview"|"audio_export") || crate::native::editing::enabled());
        let available=available && (!matches!(name,"music_notes"|"music_parts"|"music_midi"|"music_compose_midi") || crate::native::transcription::enabled());
        let available=available && (!matches!(name,"music_overview"|"read_music_section"|"compare_music") || crate::native::music::enabled());
        let default = available && !matches!(name,"music_midi"|"music_compose_midi"|"audio_edit"|"audio_export")
            && (has(t, name)
                || (local_default && (local_reader || matches!(name, "music_overview" | "read_music_section"
                    | "compare_music" | "music_notes" | "music_parts")))
                || prior_default);
        let choice = settings[name].as_bool();
        let enabled = available && choice.unwrap_or(default);
        if enabled {
            result.push(json!(name));
        }
        states[name] = json!({"source":if choice.is_some(){"explicit"}else{"default"},"enabled":enabled,"available":available,"defaultEnabled":default,
        "reason":if enabled{""}else if !available && local_reader{"本地音频分析已停用"}else if !available && name!="read_audio"{"音乐模块未启用"}else if !available{"接口未声明原生音频"}else if choice.is_some(){"已关闭"}else{"沿用原工具限制"}});
    }
    let default = cross_default(t);
    for name in CROSS {
        let choice = settings[name].as_bool();
        let enabled = choice.unwrap_or(default);
        if enabled {
            result.push(json!(name));
        }
        states[name] = json!({"source":if choice.is_some() {"explicit"} else {"default"},
            "enabled":enabled,"available":true,"defaultEnabled":default,
            "reason":if enabled {""} else if choice.is_some() {"已关闭"} else {"沿用原工具限制"}});
    }
    // Read-only diagnostic: never part of NAMES/AUDIO/CROSS, toolOverrides or
    // the resolved tool list, so saved template choices stay untouched.
    states["web_search"] =
        web_search_state(&t["tools"], crate::native::tools::available("web_search"));
    json!({"tools":result,"toolOverrides":settings,"toolStates":states})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cross_legacy_selection_and_member_cap() {
        let cfg = json!({});
        let mut t = json!({"tools":["read_file","write_file","edit_file","list_dir","get_current_time","glob_file","grep_file","read_image","run_command","read_spill","spawn_subagent","generate_image","browser_navigate","browser_click","browser_type","browser_snapshot"],"tool_policy_version":1,"tool_overrides":{"read_video":false}});
        assert!(CROSS.iter().all(|k| has(&resolve(&cfg, &t), k)));
        let mut x = t.clone();
        save(
            &mut x,
            &t,
            &json!({"toolOverrides":{"group_external_read":false}}),
            &json!({}),
            false,
        )
        .unwrap();
        assert!(!has(&resolve(&cfg, &x), "group_external_read"));
        assert_eq!(x["tool_overrides"]["read_video"], false);
        let before = x.clone();
        save(
            &mut x,
            &before,
            &json!({"toolOverrides":{"group_external_read":null}}),
            &json!({}),
            false,
        )
        .unwrap();
        assert!(has(&resolve(&cfg, &x), "group_external_read"));
        assert!(
            templates::effective_tools(&resolve(&cfg, &x), &json!({"toolsSubset":[]})).is_empty()
        );
        t["tools_explicit"] = json!(true);
        assert!(!cross_default(&t));
        for tools in [
            json!([]),
            json!(["read_file"]),
            json!(["group_external_send"]),
        ] {
            assert!(!has(
                &resolve(&cfg, &json!({"tools":tools})),
                "group_external_read"
            ));
        }
        let legacy = json!({"tools":["group_external_send"],"tool_policy_version":1});
        assert!(has(&resolve(&cfg, &legacy), "group_external_send"));
        assert!(!has(&resolve(&cfg, &legacy), "group_create_child"));
    }
}
