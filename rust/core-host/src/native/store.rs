//! Native store and management handlers. File mutations and SQLite writes have
//! separate owners. Never hold the database mutex while awaiting a provider.
use super::{Core, RpcError, RpcResult, new_id, now_ms};
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde_json::{Value, json};
use std::path::Path;

pub(super) mod compaction;
mod compaction_styles;
mod config;
pub(crate) use config::grace;
pub(super) use config::edit_mcp;
pub(super) mod cross;
mod database;
mod legacy_images;
mod members;
mod messages;
mod prompts;
mod providers;
mod sessions;
mod templates;
mod video_tools;
pub(super) use video_tools::resolve as resolved_tools;
pub(super) mod workspace_isolation;
// Shared with the restricted caller channel (`participant templates`/`create`/`archive`).
pub(crate) use sessions::{archive_ready, archive_write, archived_at, create_in, group_view};
pub(crate) use templates::{
    caller_summary, effective_peer_notes, preset_required_tools, role_presets,
};
pub(crate) use workspace_isolation::{
    check_writable_path,
    merge_into_source as merge_group_workspace,
    parent_source_root as group_parent_source_root,
    reclaim as reclaim_group_workspace,
    record_for as group_workspace_record,
    redact_mobile_value as redact_mobile_workspace_isolation,
    require_not_reclaimed as require_workspace_not_reclaimed,
    resolve_source_root as resolve_git_source_root,
    status as group_workspace_status,
    validate_writable_paths,
};

pub use database::open;
pub use legacy_images::native_image_candidates;
pub use messages::compact;
pub use prompts::prompt_tool;

/// Layered prompt diagnostics (`prompt.layers.inspect` / `prompt.preview`).
/// The paired device boundary is enforced here with the device in hand, so
/// the local preview keeps its draft workspace while a device never probes host
/// paths and never receives them.
pub(crate) fn prompt_diagnostics(core: &Core, method: &str, params: &Value, device: Option<&str>) -> RpcResult {
    prompts::inspect(core, method, params, device)
}

fn internal(msg: impl Into<String>) -> RpcError {
    RpcError::new(-32603, msg)
}
fn invalid(msg: impl Into<String>) -> RpcError {
    RpcError::invalid(msg)
}
/// A soft-archived session keeps every message, summary and work original. It
/// only leaves the active list and rejects new writes until it is restored.
pub(crate) const ARCHIVED: &str = "该群已归档，恢复后方可继续操作";
pub(crate) fn archived(db: &Connection, id: &str) -> Result<bool, RpcError> {
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM session_archives WHERE session_id=?)",
        [id],
        |r| r.get(0),
    )?)
}
pub(crate) fn require_active(db: &Connection, id: &str) -> Result<(), RpcError> {
    if archived(db, id)? {
        return Err(invalid(ARCHIVED));
    }
    Ok(())
}
fn text<'a>(p: &'a Value, key: &str) -> Result<&'a str, RpcError> {
    p[key]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| invalid(format!("{key} 必须是非空字符串")))
}
fn optional<'a>(p: &'a Value, key: &str) -> Result<Option<&'a str>, RpcError> {
    match &p[key] {
        Value::Null => Ok(None),
        Value::String(s) => Ok(Some(s)),
        _ => Err(invalid(format!("{key} 必须是字符串"))),
    }
}
fn boolean(p: &Value, key: &str, default: bool) -> Result<bool, RpcError> {
    if p[key].is_null() {
        return Ok(default);
    }
    p[key]
        .as_bool()
        .ok_or_else(|| invalid(format!("{key} 必须是布尔值")))
}
fn strings(v: &Value, key: &str) -> Result<Vec<String>, RpcError> {
    let fail = || invalid(format!("{key} 必须是字符串数组"));
    v.as_array()
        .ok_or_else(fail)?
        .iter()
        .map(|e| e.as_str().map(str::to_owned).ok_or_else(fail))
        .collect()
}
fn field<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or_default()
}
fn event(core: &Core, id: &str, kind: &str, data: Value) {
    let mut env = json!({"sessionId":id,"type":kind,"data":data});
    if kind.starts_with("group.") {
        env["groupId"] = json!(id);
    }
    core.notify("agent.event", env);
}

pub fn load_config(core: &Core) -> RpcResult {
    let mut current = core
        .config_guard
        .lock()
        .map_err(|_| internal("配置锁不可用"))?;
    config::read_live(&core.config, &mut current)
}

pub async fn save_mobile_config(core: &Core, params: &Value) -> RpcResult {
    providers::save_and_refresh(core, params, true).await
}

pub fn load_template(core: &Core, name: &str) -> RpcResult {
    let cfg = load_config(core)?;
    cfg["agent_types"]
        .get(name)
        .cloned()
        .ok_or_else(|| invalid(format!("Agent 模板 \"{name}\" 不存在")))
}

pub async fn handle(core: &Core, method: &str, params: &Value) -> Option<RpcResult> {
    match method {
        "provider.probe" | "provider.probeFetch" => {
            Some(providers::probe(core, method, params).await)
        }
        "config.save" => Some(providers::save_and_refresh(core, params, false).await),
        "config.get"
        | "command.setGrace"
        | "profile.save"
        | "videoAnalysis.setDefault"
        | "videoGeneration.setDefault"
        | "imageGeneration.setDefault"
        | "compactionStyle.save"
        | "compactionStyle.delete"
        | "template.list"
        | "template.save"
        | "template.patch"
        | "template.derive"
        | "template.delete"
        | "template.peerNotes.draft" => Some(config::handle(core, method, params)),
        "group.child.create"
        | "group.parent.set"
        | "group.participant.grant"
        | "group.participant.revoke"
        | "group.owner.transfer"
        | "group.delegation.get" => Some(cross::handle(core, method, params)),
        "session.delete" | "group.delete" => Some(sessions::delete(core, method, params).await),
        "group.member.update" | "group.member.remove" => {
            Some(sessions::edit_member(core, method, params).await)
        }
        "session.switchTemplate" => Some(sessions::switch_template(core, params).await),
        "session.list"
        | "session.create"
        | "session.rename"
        | "session.imageCapability"
        | "session.setWorkspace"
        | "message.query"
        | "tool.detail"
        | "group.create"
        | "group.create.status"
        | "group.update"
        | "group.list"
        | "group.archive"
        | "group.restore"
        | "group.setWorkspace"
        | "group.member.add"
        | "group.view" => Some(sessions::handle(core, method, params)),
        "scene.list" | "scene.create" | "prompt.search" | "prompt.read" | "prompt.save"
        | "prompt.archive" | "prompt.publish" | "prompt.preview" | "prompt.snapshot" => {
            Some(prompts::handle(core, method, params))
        }
        "videoGeneration.list" | "videoGeneration.get" | "videoGeneration.cancel"
        | "videoGeneration.resume" => Some(super::video_jobs::manage(core, method, params).await),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
