//! Client-composed `dev-group` workflows for external coding agents.
use super::*;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
#[cfg(not(windows))]
use std::process::{Command, Stdio};
use uuid::Uuid;

/// Reuses the existing `task wait` 60-second default timeout.
pub(super) const DEFAULT_WAIT_TIMEOUT_MS: u64 = 60_000;
const AUTO_START_READY_BUDGET: Duration = Duration::from_secs(30);
const AUTO_START_POLL_INTERVAL: Duration = Duration::from_millis(300);
const TCP_PROBE_TIMEOUT: Duration = Duration::from_millis(250);

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct MemberSpec {
    pub name: String,
    pub template_name: String,
    pub role_preset: Option<String>,
}

/// Which member slot a resolved preset override belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PresetSlot {
    Owner,
    Member(usize),
}

const EXTERNAL_PRESET_BRIDGE_HINT: &str = "群聊中外部执行器运行于只读沙箱且禁用原生命令，所有读写/命令依赖模板勾选的 AliasAgent 工具桥；当前模板缺少以上预设工具，如为旧模板请通过模板编辑或 template.save 补勾（新建推荐模板默认已含全部基础工具）。";
const INCOMPLETE_WORKS_HINT: &str = "本轮委托已收尾，但仍有未结单工单，请通过 dev-group resume 或后续 delegate-wait 明确要求群主派工并验收结单";

/// One role preset resolved against `template.list`, ready to be embedded atomically.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct AppliedPreset {
    pub slot: PresetSlot,
    pub name: String,
    pub template_name: String,
    pub role_preset: String,
    pub provider_kind: String,
    pub tools_subset: Vec<String>,
    pub omitted_tools: Vec<String>,
    pub hint: Option<String>,
    pub overrides: Value,
}

impl AppliedPreset {
    pub(super) fn to_json(&self) -> Value {
        let mut obj = json!({
            "name": self.name,
            "templateName": self.template_name,
            "rolePreset": self.role_preset,
            "toolsSubset": self.tools_subset,
            "omittedTools": self.omitted_tools,
        });
        if let Some(hint) = &self.hint {
            obj["providerKind"] = json!(self.provider_kind);
            obj["hint"] = json!(hint);
        }
        obj
    }
}

/// The narrow-only override derived from one `rolePresets` entry.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct PresetOverrides {
    pub provider_kind: String,
    pub tools_subset: Vec<String>,
    pub omitted_tools: Vec<String>,
    pub hint: Option<String>,
    pub overrides: Value,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct OpenArgs {
    pub title: String,
    pub workspace: Option<String>,
    pub isolate: Option<String>,
    pub base_ref: Option<String>,
    pub branch: Option<String>,
    pub owner: MemberSpec,
    pub members: Vec<MemberSpec>,
    pub caller_id: Option<String>,
    pub client_request_id: String,
    pub common_notes: Option<String>,
    pub group_fragments: Vec<FragmentSpec>,
    pub load_workspace_instructions: bool,
    pub allow_worktree_children: bool,
    pub member_writable_paths: Vec<(String, Vec<String>)>,
    pub auto_start_background: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct WorkspaceStatusArgs {
    pub group: String,
    pub auto_start_background: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct WorkspaceMergeArgs {
    pub group: String,
    pub message: Option<String>,
    pub auto_start_background: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct WorkspaceReclaimArgs {
    pub group: String,
    pub force: bool,
    pub delete_branch: bool,
    pub archive: bool,
    pub auto_start_background: bool,
}

/// One group-level shared database fragment `<sceneId>:<itemId>:<revision>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct FragmentSpec {
    pub scene_id: String,
    pub item_id: String,
    pub revision: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum DelegateTextSource {
    Inline(String),
    Stdin,
    File(PathBuf),
}

/// Loads the delegated requirement text from an inline value, stdin (`--text -`)
/// or a UTF-8 file (`--text-file`). Every failure is an input error (exit 2).
pub(super) fn resolve_delegate_text(source: &DelegateTextSource) -> Result<String> {
    match source {
        DelegateTextSource::Inline(text) => normalize_delegate_text(text),
        DelegateTextSource::Stdin => {
            let mut raw = Vec::new();
            std::io::stdin()
                .read_to_end(&mut raw)
                .map_err(|e| Error::Input(format!("读取标准输入失败：{e}")))?;
            let text = std::str::from_utf8(&raw)
                .map_err(|_| Error::Input("标准输入不是有效的 UTF-8 文本".into()))?;
            normalize_delegate_text(text)
        }
        DelegateTextSource::File(path) => {
            let text = std::fs::read_to_string(path)
                .map_err(|e| Error::Input(format!("读取 --text-file 文件失败：{e}")))?;
            normalize_delegate_text(&text)
        }
    }
}

/// Strips one optional leading UTF-8 BOM, then rejects blank bodies (keeps the rest verbatim).
fn normalize_delegate_text(raw: &str) -> Result<String> {
    let text = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    if text.trim().is_empty() {
        return Err(Error::Input(
            "委托正文不能为空（仅 BOM 或空白也不允许）".into(),
        ));
    }
    Ok(text.to_owned())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct DelegateWaitArgs {
    pub group: String,
    pub text: DelegateTextSource,
    pub client_request_id: String,
    pub previous_request_id: Option<String>,
    pub caller_id: Option<String>,
    pub timeout_ms: u64,
    pub auto_start_background: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ListArgs {
    pub workspace: Option<String>,
    pub limit: usize,
    pub auto_start_background: bool,
}

/// How a receipt lookup is addressed. CLI `--request-id <K>` is ambiguous (it may
/// be either id), so it probes `clientRequestId` first and only falls back to the
/// server `requestId` on a precise not-found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ReceiptKey {
    Probe(String),
    Explicit {
        client_request_id: Option<String>,
        request_id: Option<String>,
    },
}

impl ReceiptKey {
    fn describe(&self) -> String {
        match self {
            ReceiptKey::Probe(id) => id.clone(),
            ReceiptKey::Explicit {
                client_request_id,
                request_id,
            } => client_request_id
                .clone()
                .or_else(|| request_id.clone())
                .unwrap_or_default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct WaitArgs {
    pub group: String,
    pub key: ReceiptKey,
    pub caller_id: Option<String>,
    pub timeout_ms: u64,
    pub auto_start_background: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct StatusArgs {
    pub group: String,
    pub request_id: Option<String>,
    pub send_id: Option<String>,
    pub auto_start_background: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct SummaryArgs {
    pub group: String,
    pub request_id: Option<String>,
    pub send_id: Option<String>,
    pub limit: u64,
    pub auto_start_background: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ResumeArgs {
    pub group: String,
    pub caller_id: Option<String>,
    pub client_request_id: String,
    pub previous_request_id: Option<String>,
    pub note: Option<String>,
    pub timeout_ms: u64,
    pub dry_run: bool,
    pub auto_start_background: bool,
}

const TERMINAL_WORK_STATES: [&str; 5] = ["done", "cancelled", "withdrawn", "rejected", "failed"];

#[derive(Debug, Clone, PartialEq)]
pub(super) enum ResumePlan {
    NothingToResume {
        group: String,
        chain_status: Value,
    },
    Ready {
        group: String,
        prompt: String,
        pending_works: Vec<Value>,
        chain_status: Value,
        chain_error: Value,
    },
}

/// Backwards compatible `<名称>:<模板>[:<角色预设>]` member spec parser.
fn parse_member_spec(raw: &str, flag: &str) -> Result<MemberSpec> {
    const FORMAT: &str = "<名称>:<模板>[:<角色预设>]";
    let parts = raw.split(':').collect::<Vec<_>>();
    if !(2..=3).contains(&parts.len()) {
        return Err(Error::Input(format!("{flag} 需要 {FORMAT} 格式")));
    }
    let segments = parts.iter().map(|s| s.trim()).collect::<Vec<_>>();
    if segments.iter().any(|s| s.is_empty()) {
        return Err(Error::Input(format!(
            "{flag} 的 {FORMAT} 各段均不能为空"
        )));
    }
    Ok(MemberSpec {
        name: segments[0].to_owned(),
        template_name: segments[1].to_owned(),
        role_preset: segments.get(2).map(|s| (*s).to_owned()),
    })
}

/// `<sceneId>:<itemId>:<revision>` — three non-empty segments and a positive
/// integer revision.
fn parse_fragment_spec(raw: &str, flag: &str) -> Result<FragmentSpec> {
    const FORMAT: &str = "<sceneId>:<itemId>:<revision>";
    let parts = raw.split(':').collect::<Vec<_>>();
    if parts.len() != 3 {
        return Err(Error::Input(format!("{flag} 需要 {FORMAT} 格式")));
    }
    let segments = parts.iter().map(|s| s.trim()).collect::<Vec<_>>();
    if segments.iter().any(|s| s.is_empty()) {
        return Err(Error::Input(format!(
            "{flag} 的 {FORMAT} 各段均不能为空"
        )));
    }
    let revision = segments[2]
        .parse::<i64>()
        .ok()
        .filter(|n| *n > 0)
        .ok_or_else(|| Error::Input(format!("{flag} 的修订号必须是正整数")))?;
    Ok(FragmentSpec {
        scene_id: segments[0].to_owned(),
        item_id: segments[1].to_owned(),
        revision,
    })
}

pub(super) fn parse_open_args(args: &[String]) -> Result<OpenArgs> {
    let mut title = None;
    let mut workspace = None;
    let mut isolate = None;
    let mut base_ref = None;
    let mut branch = None;
    let mut owner = None;
    let mut members = Vec::new();
    let mut caller_id = None;
    let mut client_request_id = None;
    let mut common_notes = None;
    let mut group_fragments = Vec::new();
    let mut no_workspace_instructions = false;
    let mut allow_worktree_children = false;
    let mut member_writable_paths: Vec<(String, Vec<String>)> = Vec::new();
    let mut auto_start_background = false;
    let mut i = 0;
    while i < args.len() {
        let key = args[i].as_str();
        if key == "--auto-start-background" {
            if auto_start_background {
                return Err(Error::Input("重复选项 --auto-start-background".into()));
            }
            auto_start_background = true;
            i += 1;
            continue;
        }
        // Value-less switches are parsed before the value-taking branch below.
        if key == "--no-workspace-instructions" {
            if no_workspace_instructions {
                return Err(Error::Input("重复选项 --no-workspace-instructions".into()));
            }
            no_workspace_instructions = true;
            i += 1;
            continue;
        }
        if key == "--allow-worktree-children" {
            if allow_worktree_children {
                return Err(Error::Input("重复选项 --allow-worktree-children".into()));
            }
            allow_worktree_children = true;
            i += 1;
            continue;
        }
        let val = args
            .get(i + 1)
            .ok_or_else(|| Error::Input(format!("选项 {key} 缺少参数")))?;
        if val.trim().is_empty() {
            return Err(Error::Input(format!("选项 {key} 参数不能为空")));
        }
        match key {
            "--title" => {
                if title.replace(val.clone()).is_some() {
                    return Err(Error::Input("重复选项 --title".into()));
                }
            }
            "--workspace" => {
                if workspace.replace(val.clone()).is_some() {
                    return Err(Error::Input("重复选项 --workspace".into()));
                }
            }
            "--isolate" => {
                let normalized = match val.trim() {
                    "git-worktree" | "git_worktree" => "git_worktree".to_owned(),
                    other => {
                        return Err(Error::Input(format!(
                            "不支持的 --isolate 模式：{other}（当前支持 git-worktree）"
                        )));
                    }
                };
                if isolate.replace(normalized).is_some() {
                    return Err(Error::Input("重复选项 --isolate".into()));
                }
            }
            "--base-ref" => {
                if base_ref.replace(val.trim().to_owned()).is_some() {
                    return Err(Error::Input("重复选项 --base-ref".into()));
                }
            }
            "--branch" => {
                if branch.replace(val.trim().to_owned()).is_some() {
                    return Err(Error::Input("重复选项 --branch".into()));
                }
            }
            "--owner" => {
                if owner.replace(parse_member_spec(val, "--owner")?).is_some() {
                    return Err(Error::Input("重复选项 --owner".into()));
                }
            }
            "--member" => members.push(parse_member_spec(val, "--member")?),
            "--caller-id" => {
                if caller_id.replace(val.clone()).is_some() {
                    return Err(Error::Input("重复选项 --caller-id".into()));
                }
            }
            "--client-request-id" => {
                if client_request_id.replace(val.clone()).is_some() {
                    return Err(Error::Input("重复选项 --client-request-id".into()));
                }
            }
            "--common-notes" => {
                if common_notes.replace(val.clone()).is_some() {
                    return Err(Error::Input("重复选项 --common-notes".into()));
                }
            }
            "--group-fragment" => group_fragments.push(parse_fragment_spec(
                val,
                "--group-fragment",
            )?),
            "--member-writable-paths" => {
                let (member_name, raw_list) = val.split_once(':').ok_or_else(|| {
                    Error::Input(
                        "--member-writable-paths 需要 <成员名>:<模式1,模式2> 格式（留空模式列表如 成员名: 表示零可写路径）"
                            .into(),
                    )
                })?;
                let member_name = member_name.trim();
                if member_name.is_empty() {
                    return Err(Error::Input("--member-writable-paths 的成员名不能为空".into()));
                }
                let patterns = if raw_list.trim().is_empty() {
                    Vec::new()
                } else {
                    let mut list = Vec::new();
                    for part in raw_list.split(',') {
                        let p = part.trim();
                        if p.is_empty() {
                            return Err(Error::Input(
                                "--member-writable-paths 不能包含空的路径模式项".into(),
                            ));
                        }
                        if !list.iter().any(|existing: &String| existing == p) {
                            list.push(p.to_owned());
                        }
                    }
                    list
                };
                if member_writable_paths.iter().any(|(n, _)| n == member_name) {
                    return Err(Error::Input(format!(
                        "重复为成员 \"{member_name}\" 指定 --member-writable-paths"
                    )));
                }
                member_writable_paths.push((member_name.to_owned(), patterns));
            }
            _ => return Err(Error::Input(format!("未知选项：{key}"))),
        }
        i += 2;
    }
    if (base_ref.is_some() || branch.is_some()) && isolate.is_none() {
        return Err(Error::Input("--base-ref / --branch 必须与 --isolate git-worktree 同时使用".into()));
    }
    if isolate.is_some() && workspace.is_none() {
        return Err(Error::Input("--isolate git-worktree 必须同时提供 --workspace <源仓库目录>".into()));
    }
    if allow_worktree_children && workspace.is_none() {
        return Err(Error::Input("--allow-worktree-children 必须同时提供 --workspace <源仓库目录>".into()));
    }
    let owner = owner
        .ok_or_else(|| Error::Input("dev-group open 需要 --owner <名称>:<模板>[:<角色预设>]".into()))?;
    for (target_name, _) in &member_writable_paths {
        let matched = owner.name == *target_name || members.iter().any(|m| m.name == *target_name);
        if !matched {
            return Err(Error::Input(format!(
                "--member-writable-paths 指定的成员 \"{target_name}\" 不在 --owner 或 --member 列表中"
            )));
        }
    }
    Ok(OpenArgs {
        title: title.ok_or_else(|| Error::Input("dev-group open 需要 --title".into()))?,
        workspace,
        isolate,
        base_ref,
        branch,
        owner,
        members,
        caller_id: caller_id.or_else(|| env::var("ALIASAGENT_CALLER").ok().filter(|s| !s.trim().is_empty())),
        client_request_id: client_request_id.unwrap_or_else(|| Uuid::new_v4().to_string()),
        common_notes,
        group_fragments,
        load_workspace_instructions: !no_workspace_instructions,
        allow_worktree_children,
        member_writable_paths,
        auto_start_background,
    })
}

pub(super) fn parse_workspace_merge_args(args: &[String]) -> Result<WorkspaceMergeArgs> {
    let mut group = None;
    let mut message = None;
    let mut auto_start_background = false;
    let mut i = 0;
    while i < args.len() {
        let key = args[i].as_str();
        if key == "--auto-start-background" {
            if auto_start_background {
                return Err(Error::Input("重复选项 --auto-start-background".into()));
            }
            auto_start_background = true;
            i += 1;
            continue;
        }
        let val = args
            .get(i + 1)
            .ok_or_else(|| Error::Input(format!("选项 {key} 缺少参数")))?;
        if val.trim().is_empty() {
            return Err(Error::Input(format!("选项 {key} 参数不能为空")));
        }
        match key {
            "--group" => {
                if group.replace(val.clone()).is_some() {
                    return Err(Error::Input("重复选项 --group".into()));
                }
            }
            "--message" => {
                if message.replace(val.clone()).is_some() {
                    return Err(Error::Input("重复选项 --message".into()));
                }
            }
            _ => return Err(Error::Input(format!("未知选项：{key}"))),
        }
        i += 2;
    }
    Ok(WorkspaceMergeArgs {
        group: group.ok_or_else(|| Error::Input("dev-group workspace-merge 需要 --group <groupId>".into()))?,
        message,
        auto_start_background,
    })
}

pub(super) fn parse_workspace_status_args(args: &[String]) -> Result<WorkspaceStatusArgs> {
    let mut group = None;
    let mut auto_start_background = false;
    let mut i = 0;
    while i < args.len() {
        let key = args[i].as_str();
        if key == "--auto-start-background" {
            if auto_start_background {
                return Err(Error::Input("重复选项 --auto-start-background".into()));
            }
            auto_start_background = true;
            i += 1;
            continue;
        }
        let val = args
            .get(i + 1)
            .ok_or_else(|| Error::Input(format!("选项 {key} 缺少参数")))?;
        if val.trim().is_empty() {
            return Err(Error::Input(format!("选项 {key} 参数不能为空")));
        }
        match key {
            "--group" => {
                if group.replace(val.clone()).is_some() {
                    return Err(Error::Input("重复选项 --group".into()));
                }
            }
            _ => return Err(Error::Input(format!("未知选项：{key}"))),
        }
        i += 2;
    }
    Ok(WorkspaceStatusArgs {
        group: group.ok_or_else(|| Error::Input("dev-group workspace-status 需要 --group <groupId>".into()))?,
        auto_start_background,
    })
}

pub(super) fn parse_workspace_reclaim_args(args: &[String]) -> Result<WorkspaceReclaimArgs> {
    let mut group = None;
    let mut force = false;
    let mut delete_branch = false;
    let mut archive = false;
    let mut auto_start_background = false;
    let mut i = 0;
    while i < args.len() {
        let key = args[i].as_str();
        match key {
            "--force" => {
                if force {
                    return Err(Error::Input("重复选项 --force".into()));
                }
                force = true;
                i += 1;
                continue;
            }
            "--delete-branch" => {
                if delete_branch {
                    return Err(Error::Input("重复选项 --delete-branch".into()));
                }
                delete_branch = true;
                i += 1;
                continue;
            }
            "--archive" => {
                if archive {
                    return Err(Error::Input("重复选项 --archive".into()));
                }
                archive = true;
                i += 1;
                continue;
            }
            "--auto-start-background" => {
                if auto_start_background {
                    return Err(Error::Input("重复选项 --auto-start-background".into()));
                }
                auto_start_background = true;
                i += 1;
                continue;
            }
            "--group" => {
                let val = args
                    .get(i + 1)
                    .ok_or_else(|| Error::Input("选项 --group 缺少参数".into()))?;
                if val.trim().is_empty() {
                    return Err(Error::Input("选项 --group 参数不能为空".into()));
                }
                if group.replace(val.clone()).is_some() {
                    return Err(Error::Input("重复选项 --group".into()));
                }
                i += 2;
            }
            _ => return Err(Error::Input(format!("未知选项：{key}"))),
        }
    }
    Ok(WorkspaceReclaimArgs {
        group: group.ok_or_else(|| Error::Input("dev-group workspace-reclaim 需要 --group <groupId>".into()))?,
        force,
        delete_branch,
        archive,
        auto_start_background,
    })
}

pub(super) fn parse_delegate_wait_args(args: &[String]) -> Result<DelegateWaitArgs> {
    let mut group = None;
    let mut text: Option<DelegateTextSource> = None;
    let mut text_flag: Option<&'static str> = None;
    let mut client_request_id = None;
    let mut previous_request_id = None;
    let mut caller_id = None;
    let mut timeout_ms = None;
    let mut auto_start_background = false;
    let mut i = 0;
    while i < args.len() {
        let key = args[i].as_str();
        if key == "--auto-start-background" {
            if auto_start_background {
                return Err(Error::Input("重复选项 --auto-start-background".into()));
            }
            auto_start_background = true;
            i += 1;
            continue;
        }
        let val = args
            .get(i + 1)
            .ok_or_else(|| Error::Input(format!("选项 {key} 缺少参数")))?;
        if val.trim().is_empty() {
            return Err(Error::Input(format!("选项 {key} 参数不能为空")));
        }
        match key {
            "--group" => {
                if group.replace(val.clone()).is_some() {
                    return Err(Error::Input("重复选项 --group".into()));
                }
            }
            "--text" | "--text-file" => {
                if let Some(previous) = text_flag {
                    return Err(Error::Input(if previous == key {
                        format!("重复选项 {key}")
                    } else {
                        "--text 与 --text-file 不能同时使用".into()
                    }));
                }
                text_flag = Some(if key == "--text" { "--text" } else { "--text-file" });
                text = Some(if key == "--text-file" {
                    DelegateTextSource::File(PathBuf::from(val))
                } else if val == "-" {
                    DelegateTextSource::Stdin
                } else {
                    DelegateTextSource::Inline(val.clone())
                });
            }
            "--request-id" | "--client-request-id" => {
                if client_request_id.replace(val.clone()).is_some() {
                    return Err(Error::Input("重复选项 --request-id".into()));
                }
            }
            "--previous-request-id" => {
                if previous_request_id.replace(val.clone()).is_some() {
                    return Err(Error::Input("重复选项 --previous-request-id".into()));
                }
            }
            "--caller-id" => {
                if caller_id.replace(val.clone()).is_some() {
                    return Err(Error::Input("重复选项 --caller-id".into()));
                }
            }
            "--timeout-ms" => {
                let parsed = val
                    .trim()
                    .parse::<u64>()
                    .ok()
                    .filter(|n| *n > 0 && *n <= i64::MAX as u64 / 1000)
                    .ok_or_else(|| Error::Input("--timeout-ms 必须是正整数毫秒".into()))?;
                if timeout_ms.replace(parsed).is_some() {
                    return Err(Error::Input("重复选项 --timeout-ms".into()));
                }
            }
            _ => return Err(Error::Input(format!("未知选项：{key}"))),
        }
        i += 2;
    }
    Ok(DelegateWaitArgs {
        group: group.ok_or_else(|| Error::Input("dev-group delegate-wait 需要 --group".into()))?,
        text: text.ok_or_else(|| {
            Error::Input(
                "dev-group delegate-wait 需要 --text <内容>、--text - 或 --text-file <路径>".into(),
            )
        })?,
        client_request_id: client_request_id.unwrap_or_else(|| Uuid::new_v4().to_string()),
        previous_request_id,
        caller_id: caller_id.or_else(|| env::var("ALIASAGENT_CALLER").ok().filter(|s| !s.trim().is_empty())),
        timeout_ms: timeout_ms.unwrap_or(DEFAULT_WAIT_TIMEOUT_MS),
        auto_start_background,
    })
}

pub(super) fn parse_list_args(args: &[String]) -> Result<ListArgs> {
    let mut workspace = None;
    let mut limit = None;
    let mut auto_start_background = false;
    let mut i = 0;
    while i < args.len() {
        let key = args[i].as_str();
        if key == "--auto-start-background" {
            if auto_start_background {
                return Err(Error::Input("重复选项 --auto-start-background".into()));
            }
            auto_start_background = true;
            i += 1;
            continue;
        }
        let val = args
            .get(i + 1)
            .ok_or_else(|| Error::Input(format!("选项 {key} 缺少参数")))?;
        if val.trim().is_empty() {
            return Err(Error::Input(format!("选项 {key} 参数不能为空")));
        }
        match key {
            "--workspace" => {
                if workspace.replace(val.clone()).is_some() {
                    return Err(Error::Input("重复选项 --workspace".into()));
                }
            }
            "--limit" => {
                let parsed = val
                    .trim()
                    .parse::<usize>()
                    .ok()
                    .filter(|n| *n > 0 && *n <= 200)
                    .ok_or_else(|| Error::Input("--limit 必须是 1..=200 的正整数".into()))?;
                if limit.replace(parsed).is_some() {
                    return Err(Error::Input("重复选项 --limit".into()));
                }
            }
            _ => return Err(Error::Input(format!("未知选项：{key}"))),
        }
        i += 2;
    }
    Ok(ListArgs {
        workspace,
        limit: limit.unwrap_or(20),
        auto_start_background,
    })
}

pub(super) fn parse_wait_args(args: &[String]) -> Result<WaitArgs> {
    let mut group = None;
    let mut request_id = None;
    let mut caller_id = None;
    let mut timeout_ms = None;
    let mut auto_start_background = false;
    let mut i = 0;
    while i < args.len() {
        let key = args[i].as_str();
        if key == "--auto-start-background" {
            if auto_start_background {
                return Err(Error::Input("重复选项 --auto-start-background".into()));
            }
            auto_start_background = true;
            i += 1;
            continue;
        }
        let val = args
            .get(i + 1)
            .ok_or_else(|| Error::Input(format!("选项 {key} 缺少参数")))?;
        if val.trim().is_empty() {
            return Err(Error::Input(format!("选项 {key} 参数不能为空")));
        }
        match key {
            "--group" => {
                if group.replace(val.clone()).is_some() {
                    return Err(Error::Input("重复选项 --group".into()));
                }
            }
            "--request-id" | "--client-request-id" => {
                if request_id.replace(val.clone()).is_some() {
                    return Err(Error::Input("重复选项 --request-id".into()));
                }
            }
            "--caller-id" => {
                if caller_id.replace(val.clone()).is_some() {
                    return Err(Error::Input("重复选项 --caller-id".into()));
                }
            }
            "--timeout-ms" => {
                let parsed = val
                    .trim()
                    .parse::<u64>()
                    .ok()
                    .filter(|n| *n > 0 && *n <= i64::MAX as u64 / 1000)
                    .ok_or_else(|| Error::Input("--timeout-ms 必须是正整数毫秒".into()))?;
                if timeout_ms.replace(parsed).is_some() {
                    return Err(Error::Input("重复选项 --timeout-ms".into()));
                }
            }
            _ => return Err(Error::Input(format!("未知选项：{key}"))),
        }
        i += 2;
    }
    Ok(WaitArgs {
        group: group.ok_or_else(|| Error::Input("dev-group wait 需要 --group".into()))?,
        key: ReceiptKey::Probe(request_id.ok_or_else(|| {
            Error::Input(
                "dev-group wait 需要 --request-id <clientRequestId 或 requestId>".into(),
            )
        })?),
        caller_id: caller_id
            .or_else(|| env::var("ALIASAGENT_CALLER").ok().filter(|s| !s.trim().is_empty())),
        timeout_ms: timeout_ms.unwrap_or(DEFAULT_WAIT_TIMEOUT_MS),
        auto_start_background,
    })
}

pub(super) fn parse_status_args(args: &[String]) -> Result<StatusArgs> {
    let mut group = None;
    let mut request_id = None;
    let mut send_id = None;
    let mut auto_start_background = false;
    let mut i = 0;
    while i < args.len() {
        let key = args[i].as_str();
        if key == "--auto-start-background" {
            if auto_start_background {
                return Err(Error::Input("重复选项 --auto-start-background".into()));
            }
            auto_start_background = true;
            i += 1;
            continue;
        }
        let val = args
            .get(i + 1)
            .ok_or_else(|| Error::Input(format!("选项 {key} 缺少参数")))?;
        if val.trim().is_empty() {
            return Err(Error::Input(format!("选项 {key} 参数不能为空")));
        }
        match key {
            "--group" => {
                if group.replace(val.clone()).is_some() {
                    return Err(Error::Input("重复选项 --group".into()));
                }
            }
            "--request-id" => {
                if request_id.replace(val.clone()).is_some() {
                    return Err(Error::Input("重复选项 --request-id".into()));
                }
            }
            "--send-id" => {
                if send_id.replace(val.clone()).is_some() {
                    return Err(Error::Input("重复选项 --send-id".into()));
                }
            }
            _ => return Err(Error::Input(format!("未知选项：{key}"))),
        }
        i += 2;
    }
    Ok(StatusArgs {
        group: group.ok_or_else(|| Error::Input("dev-group status 需要 --group".into()))?,
        request_id,
        send_id,
        auto_start_background,
    })
}

/// Strictly resolves the same-origin `AliasAgent.Desktop.exe` for `profile`.
/// Never falls back across packaged release and dev source layouts.
pub(super) fn locate_desktop_exe(current_exe: &Path, profile: &str) -> Result<PathBuf> {
    if profile == "test" {
        return Err(Error::Input(
            "--auto-start-background 不支持 --profile test，请使用 daily 或 dev".into(),
        ));
    }
    let exe_dir = current_exe
        .parent()
        .ok_or_else(|| Error::Connection("无法确定当前 aliasagent 可执行文件目录".into()))?;
    let packaged_desktop = exe_dir.join("AliasAgent.Desktop.exe");
    let packaged_manifest = exe_dir.join("release-manifest.json");
    if packaged_desktop.is_file() && packaged_manifest.is_file() {
        return Ok(packaged_desktop);
    }
    if profile == "dev" {
        for ancestor in exe_dir.ancestors() {
            let candidate = ancestor
                .join("shell")
                .join("dist")
                .join("AliasAgent.Desktop.exe");
            let repo_marker = ancestor.join("rust").join("Cargo.toml");
            if candidate.is_file() && repo_marker.is_file() {
                return Ok(candidate);
            }
        }
    }
    Err(Error::Connection(format!(
        "无法为 --profile {profile} 定位同源 AliasAgent.Desktop.exe（当前 CLI：{}）；请先构建或从对应发布目录运行",
        current_exe.display()
    )))
}

/// Builds the detached desktop shell arguments, forwarding explicit `--port`/`--config` only.
pub(super) fn build_background_launch_args(endpoint: &Endpoint) -> Vec<OsString> {
    let mut args = vec![
        OsString::from("--profile"),
        OsString::from(&endpoint.profile),
        OsString::from("--background"),
    ];
    if let Some(port) = endpoint.explicit_port {
        args.push(OsString::from("--port"));
        args.push(OsString::from(port.to_string()));
    }
    if let Some(cfg) = &endpoint.explicit_config {
        args.push(OsString::from("--config"));
        args.push(cfg.as_os_str().to_os_string());
    }
    args
}

async fn tcp_port_listening(port: u16) -> bool {
    timeout(TCP_PROBE_TIMEOUT, TcpStream::connect(("127.0.0.1", port)))
        .await
        .is_ok_and(|res| res.is_ok())
}

/// Ensures the target background desktop shell is running when explicitly opted in.
/// If anything is already listening on `endpoint.port`, never spawns a new process so
/// existing identity/profile/data-root checks preserve exit code 3.
pub(super) async fn ensure_background_ready(
    endpoint: &Endpoint,
    auto_start_background: bool,
) -> Result<()> {
    if !auto_start_background {
        return Ok(());
    }
    if endpoint.profile == "test" {
        return Err(Error::Input(
            "--auto-start-background 不支持 --profile test，请使用 daily 或 dev".into(),
        ));
    }
    if tcp_port_listening(endpoint.port).await {
        return Ok(());
    }

    let current_exe = env::current_exe().map_err(connection)?;
    let desktop_exe = locate_desktop_exe(&current_exe, &endpoint.profile)?;
    let launch_args = build_background_launch_args(endpoint);
    spawn_detached_desktop(&desktop_exe, &launch_args)?;

    let started = Instant::now();
    while started.elapsed() < AUTO_START_READY_BUDGET {
        if call(endpoint, "core.ping", &json!({}), false).await.is_ok() {
            return Ok(());
        }
        let remaining = AUTO_START_READY_BUDGET.saturating_sub(started.elapsed());
        if remaining.is_zero() {
            break;
        }
        sleep(remaining.min(AUTO_START_POLL_INTERVAL)).await;
    }

    let log_hint = endpoint
        .root
        .as_ref()
        .map(|r| r.join("logs").join("desktop-shell.log").display().to_string())
        .unwrap_or_else(|| "desktop-shell.log".to_owned());
    Err(Error::Connection(format!(
        "后台拉起桌面壳后在 30 秒内未就绪（{}）；请查看日志 {}",
        endpoint.url(),
        log_hint
    )))
}

#[cfg(windows)]
pub(super) fn quote_windows_arg(arg: &str) -> String {
    if !arg.is_empty() && !arg.chars().any(|c| matches!(c, ' ' | '\t' | '\n' | '\x0b' | '"')) {
        return arg.to_owned();
    }
    let mut out = String::with_capacity(arg.len() + 2);
    out.push('"');
    let mut backslashes = 0usize;
    for ch in arg.chars() {
        if ch == '\\' {
            backslashes += 1;
        } else if ch == '"' {
            for _ in 0..(backslashes * 2 + 1) {
                out.push('\\');
            }
            out.push('"');
            backslashes = 0;
        } else {
            for _ in 0..backslashes {
                out.push('\\');
            }
            backslashes = 0;
            out.push(ch);
        }
    }
    for _ in 0..(backslashes * 2) {
        out.push('\\');
    }
    out.push('"');
    out
}

#[cfg(windows)]
pub(super) fn spawn_windows_process<F>(
    exe: &Path,
    launch_args: &[OsString],
    on_breakaway_fallback: F,
) -> Result<u32>
where
    F: FnOnce(),
{
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{CloseHandle, ERROR_ACCESS_DENIED};
    use windows_sys::Win32::System::Threading::{
        CREATE_BREAKAWAY_FROM_JOB, CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW, CreateProcessW,
        DETACHED_PROCESS, PROCESS_INFORMATION, STARTUPINFOW,
    };

    const BASE_FLAGS: u32 = CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW | DETACHED_PROCESS;

    let exe_str = exe.to_string_lossy();
    let mut cmdline = quote_windows_arg(&exe_str);
    for arg in launch_args {
        cmdline.push(' ');
        cmdline.push_str(&quote_windows_arg(&arg.to_string_lossy()));
    }
    let app_wide: Vec<u16> = exe
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let cmd_template: Vec<u16> = OsString::from(cmdline)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    let mut si: STARTUPINFOW = unsafe { std::mem::zeroed() };
    si.cb = std::mem::size_of::<STARTUPINFOW>() as u32;

    // bInheritHandles = 0 (FALSE): never inherit parent stdout/stderr pipes, so shells
    // capturing `aliasagent dev-group ... --auto-start-background` receive EOF immediately
    // when the CLI exits while the desktop shell keeps running in the tray.
    // Prefer CREATE_BREAKAWAY_FROM_JOB so a parent runner's KILL_ON_JOB_CLOSE Job Object
    // does not terminate the background core when the CLI exits (e.g., on timeout exit 5).
    let mut cmd_wide = cmd_template.clone();
    let mut pi: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
    let ok = unsafe {
        CreateProcessW(
            app_wide.as_ptr(),
            cmd_wide.as_mut_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            0,
            BASE_FLAGS | CREATE_BREAKAWAY_FROM_JOB,
            std::ptr::null(),
            std::ptr::null(),
            &si,
            &mut pi,
        )
    };
    let (ok, err, fell_back) = if ok != 0 {
        (ok, None, false)
    } else {
        let first_err = std::io::Error::last_os_error();
        if first_err.raw_os_error() == Some(ERROR_ACCESS_DENIED as i32) {
            // Fresh command buffer and PROCESS_INFORMATION: Win32 may mutate lpCommandLine in place.
            let mut retry_cmd = cmd_template.clone();
            pi = unsafe { std::mem::zeroed() };
            let retry_ok = unsafe {
                CreateProcessW(
                    app_wide.as_ptr(),
                    retry_cmd.as_mut_ptr(),
                    std::ptr::null(),
                    std::ptr::null(),
                    0,
                    BASE_FLAGS,
                    std::ptr::null(),
                    std::ptr::null(),
                    &si,
                    &mut pi,
                )
            };
            if retry_ok != 0 {
                (retry_ok, None, true)
            } else {
                (0, Some(std::io::Error::last_os_error()), false)
            }
        } else {
            (0, Some(first_err), false)
        }
    };
    if ok == 0 {
        let err = err.unwrap_or_else(std::io::Error::last_os_error);
        return Err(connection(format!(
            "后台启动桌面壳失败（{}）：{err}",
            exe.display()
        )));
    }
    let pid = pi.dwProcessId;
    unsafe {
        let _ = CloseHandle(pi.hThread);
        let _ = CloseHandle(pi.hProcess);
    }
    if fell_back {
        on_breakaway_fallback();
    }
    Ok(pid)
}

#[cfg(windows)]
fn spawn_detached_desktop(desktop_exe: &Path, launch_args: &[OsString]) -> Result<()> {
    let _ = spawn_windows_process(desktop_exe, launch_args, || {
        eprintln!(
            "提示：当前父环境禁止子进程脱离作业控制（Job Object），已回退常规后台启动；若本命令提前退出，后台核心可能随之终止，建议先独立启动桌面端。"
        );
    })?;
    Ok(())
}

#[cfg(not(windows))]
fn spawn_detached_desktop(desktop_exe: &Path, launch_args: &[OsString]) -> Result<()> {
    let mut cmd = Command::new(desktop_exe);
    cmd.args(launch_args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    cmd.spawn()
        .map_err(|e| connection(format!("后台启动桌面壳失败（{}）：{e}", desktop_exe.display())))?;
    Ok(())
}

pub(super) fn normalize_workspace_path(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let replaced = trimmed.replace('\\', "/");
    let mut collapsed = String::with_capacity(replaced.len());
    let mut prev_slash = false;
    for ch in replaced.chars() {
        if ch == '/' {
            if !prev_slash {
                collapsed.push('/');
            }
            prev_slash = true;
        } else {
            collapsed.push(ch);
            prev_slash = false;
        }
    }
    let bytes = collapsed.as_bytes();
    let is_win_drive = bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':';
    let normalized = if is_win_drive {
        if collapsed.len() == 2 {
            format!("{collapsed}/")
        } else if collapsed.len() == 3 && collapsed.ends_with('/') {
            collapsed
        } else {
            collapsed.trim_end_matches('/').to_owned()
        }
    } else if collapsed == "/" {
        collapsed
    } else {
        collapsed.trim_end_matches('/').to_owned()
    };
    if cfg!(windows) || is_win_drive {
        normalized.to_ascii_lowercase()
    } else {
        normalized
    }
}

pub(super) fn filter_and_sort_groups(
    listing: &Value,
    workspace: Option<&str>,
    limit: usize,
) -> Value {
    let filter_norm = workspace
        .map(normalize_workspace_path)
        .filter(|s| !s.is_empty());
    let mut matched = listing
        .get("groups")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|g| match &filter_norm {
            None => true,
            Some(target) => g["workspace"]
                .as_str()
                .map(normalize_workspace_path)
                .filter(|s| !s.is_empty())
                .is_some_and(|ws| ws == *target),
        })
        .collect::<Vec<_>>();

    matched.sort_by(|a, b| {
        let ta = a["updatedAt"].as_i64().unwrap_or(0);
        let tb = b["updatedAt"].as_i64().unwrap_or(0);
        tb.cmp(&ta)
    });

    let total_matched = matched.len();
    let items = matched
        .into_iter()
        .take(limit)
        .map(|g| {
            let member_count = g
                .get("members")
                .and_then(Value::as_array)
                .map(|arr| arr.iter().filter(|m| m["removedAt"].is_null()).count())
                .unwrap_or(0);
            json!({
                "groupId": g["id"],
                "title": g["title"],
                "workspace": g["workspace"],
                "ownerMemberId": g["ownerMemberId"],
                "memberCount": member_count,
                "updatedAt": g["updatedAt"],
            })
        })
        .collect::<Vec<_>>();

    json!({
        "groups": items,
        "totalMatched": total_matched,
    })
}

pub(super) async fn run_list(endpoint: &Endpoint, args: ListArgs) -> Result<Value> {
    ensure_background_ready(endpoint, args.auto_start_background).await?;
    let listing = call(endpoint, "group.list", &json!({}), false).await?;
    Ok(filter_and_sort_groups(
        &listing,
        args.workspace.as_deref(),
        args.limit,
    ))
}

pub(super) fn parse_summary_args(args: &[String]) -> Result<SummaryArgs> {
    let mut group = None;
    let mut request_id = None;
    let mut send_id = None;
    let mut limit = None;
    let mut auto_start_background = false;
    let mut i = 0;
    while i < args.len() {
        let key = args[i].as_str();
        if key == "--auto-start-background" {
            if auto_start_background {
                return Err(Error::Input("重复选项 --auto-start-background".into()));
            }
            auto_start_background = true;
            i += 1;
            continue;
        }
        let val = args
            .get(i + 1)
            .ok_or_else(|| Error::Input(format!("选项 {key} 缺少参数")))?;
        if val.trim().is_empty() {
            return Err(Error::Input(format!("选项 {key} 参数不能为空")));
        }
        match key {
            "--group" => {
                if group.replace(val.clone()).is_some() {
                    return Err(Error::Input("重复选项 --group".into()));
                }
            }
            "--request-id" => {
                if request_id.replace(val.clone()).is_some() {
                    return Err(Error::Input("重复选项 --request-id".into()));
                }
            }
            "--send-id" => {
                if send_id.replace(val.clone()).is_some() {
                    return Err(Error::Input("重复选项 --send-id".into()));
                }
            }
            "--limit" => {
                let parsed = val
                    .trim()
                    .parse::<u64>()
                    .ok()
                    .filter(|n| *n > 0 && *n <= 200)
                    .ok_or_else(|| Error::Input("--limit 必须是 1..=200 的正整数".into()))?;
                if limit.replace(parsed).is_some() {
                    return Err(Error::Input("重复选项 --limit".into()));
                }
            }
            _ => return Err(Error::Input(format!("未知选项：{key}"))),
        }
        i += 2;
    }
    Ok(SummaryArgs {
        group: group.ok_or_else(|| Error::Input("dev-group summary 需要 --group".into()))?,
        request_id,
        send_id,
        limit: limit.unwrap_or(20),
        auto_start_background,
    })
}

/// Validated string array from a `template.list` object field (missing or non-array is an error).
fn tool_names(value: &Value, label: &str) -> Result<Vec<String>> {
    let items = value
        .as_array()
        .ok_or_else(|| Error::Input(format!("{label} 必须是字符串数组")))?;
    let mut names = Vec::with_capacity(items.len());
    for item in items {
        let name = item
            .as_str()
            .ok_or_else(|| Error::Input(format!("{label} 必须是字符串数组")))?;
        names.push(name.to_owned());
    }
    Ok(names)
}

/// Resolves one role preset against a `template.list` response: narrow only, never expand.
pub(super) fn resolve_preset_overrides(
    listing: &Value,
    template_name: &str,
    role_preset: &str,
) -> Result<PresetOverrides> {
    let presets = listing
        .get("rolePresets")
        .and_then(Value::as_array)
        .filter(|rows| !rows.is_empty())
        .ok_or_else(|| Error::Input("核心未提供模板角色预设 rolePresets，请升级核心".into()))?;
    let available = presets
        .iter()
        .filter_map(|row| row["name"].as_str())
        .collect::<Vec<_>>();
    let preset = presets
        .iter()
        .find(|row| row["name"].as_str() == Some(role_preset))
        .ok_or_else(|| {
            Error::Input(format!(
                "未知角色预设 {role_preset}，可用预设：{}",
                if available.is_empty() {
                    "（无）".to_owned()
                } else {
                    available.join("、")
                }
            ))
        })?;
    let preset_tools = tool_names(&preset["tools"], &format!("角色预设 {role_preset} 的 tools"))?;
    let templates = listing
        .get("templates")
        .and_then(Value::as_array)
        .ok_or_else(|| Error::Input("核心 template.list 未返回 templates 数组".into()))?;
    let template = templates
        .iter()
        .find(|row| row["name"].as_str() == Some(template_name))
        .ok_or_else(|| Error::Input(format!("模板 {template_name} 不存在")))?;
    let provider_kind = template["providerKind"]
        .as_str()
        .unwrap_or("gateway")
        .to_owned();
    let template_tools = tool_names(&template["tools"], &format!("模板 {template_name} 的 tools"))?;
    let mut tools_subset = Vec::new();
    let mut omitted_tools = Vec::new();
    for tool in preset_tools {
        if template_tools.contains(&tool) {
            if !tools_subset.contains(&tool) {
                tools_subset.push(tool);
            }
        } else if !omitted_tools.contains(&tool) {
            omitted_tools.push(tool);
        }
    }
    let mut overrides = json!({ "toolsSubset": tools_subset });
    if let Some(prompt) = preset["systemPrompt"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
        overrides["systemPromptAppend"] = json!(prompt);
    }
    if preset["writablePaths"].is_array() {
        overrides["writablePaths"] = preset["writablePaths"].clone();
    }
    let hint = if matches!(provider_kind.as_str(), "codex" | "antigravity") && !omitted_tools.is_empty() {
        Some(EXTERNAL_PRESET_BRIDGE_HINT.to_owned())
    } else {
        None
    };
    Ok(PresetOverrides {
        provider_kind,
        tools_subset,
        omitted_tools,
        hint,
        overrides,
    })
}

/// Resolves every member that asked for a preset, owner first then `members` order.
pub(super) fn resolve_open_presets(args: &OpenArgs, listing: &Value) -> Result<Vec<AppliedPreset>> {
    let mut applied = Vec::new();
    let mut slots = vec![(PresetSlot::Owner, &args.owner)];
    slots.extend(
        args.members
            .iter()
            .enumerate()
            .map(|(index, member)| (PresetSlot::Member(index), member)),
    );
    for (slot, member) in slots {
        let Some(role_preset) = member.role_preset.as_deref() else {
            continue;
        };
        let resolved = resolve_preset_overrides(listing, &member.template_name, role_preset)?;
        applied.push(AppliedPreset {
            slot,
            name: member.name.clone(),
            template_name: member.template_name.clone(),
            role_preset: role_preset.to_owned(),
            provider_kind: resolved.provider_kind,
            tools_subset: resolved.tools_subset,
            omitted_tools: resolved.omitted_tools,
            hint: resolved.hint,
            overrides: resolved.overrides,
        });
    }
    Ok(applied)
}

pub(super) fn build_create_params(args: &OpenArgs) -> Value {
    build_create_params_with_presets(args, &[])
}

pub(super) fn build_create_params_with_presets(args: &OpenArgs, applied: &[AppliedPreset]) -> Value {
    let mut params = json!({
        "title": args.title,
        "clientRequestId": args.client_request_id,
        "reactionsEnabled": true,
        "parallelEnabled": true,
        "owner": {
            "name": args.owner.name,
            "templateName": args.owner.template_name,
        }
    });
    if let Some(ws) = &args.workspace {
        params["workspace"] = json!(ws);
    }
    if let Some(mode) = &args.isolate {
        let mut iso = json!({"mode": mode});
        if let Some(base) = &args.base_ref {
            iso["baseRef"] = json!(base);
        }
        if let Some(branch) = &args.branch {
            iso["branch"] = json!(branch);
        }
        params["workspaceIsolation"] = iso;
    }
    if let Some(notes) = &args.common_notes {
        params["commonNotes"] = json!(notes);
    }
    if !args.group_fragments.is_empty() {
        params["sharedFragments"] = json!(args
            .group_fragments
            .iter()
            .map(|f| json!({"sceneId": f.scene_id, "id": f.item_id, "revision": f.revision}))
            .collect::<Vec<_>>());
    }
    if !args.load_workspace_instructions {
        params["loadWorkspaceInstructions"] = json!(false);
    }
    if args.allow_worktree_children {
        params["workspaceIsolationEnabled"] = json!(true);
    }
    if !args.members.is_empty() {
        params["members"] = json!(
            args.members
                .iter()
                .map(|m| json!({"name": m.name, "templateName": m.template_name}))
                .collect::<Vec<_>>()
        );
    }
    for preset in applied {
        match preset.slot {
            PresetSlot::Owner => params["owner"]["overrides"] = preset.overrides.clone(),
            PresetSlot::Member(index) => {
                if let Some(member) = params["members"].get_mut(index) {
                    member["overrides"] = preset.overrides.clone();
                }
            }
        }
    }
    for (member_name, patterns) in &args.member_writable_paths {
        if args.owner.name == *member_name {
            if !params["owner"]["overrides"].is_object() {
                params["owner"]["overrides"] = json!({});
            }
            params["owner"]["overrides"]["writablePaths"] = json!(patterns);
        } else if let Some(index) = args.members.iter().position(|m| m.name == *member_name)
            && let Some(member) = params["members"].get_mut(index)
        {
            if !member["overrides"].is_object() {
                member["overrides"] = json!({});
            }
            member["overrides"]["writablePaths"] = json!(patterns);
        }
    }
    params
}

pub(super) fn build_grant_params(group_id: &str, caller_id: &str) -> Value {
    json!({
        "groupId": group_id,
        "callerId": caller_id,
        "read": true,
        "send": true,
        "delegate": true,
    })
}

pub(super) async fn run_open(endpoint: &Endpoint, args: OpenArgs) -> Result<Value> {
    ensure_background_ready(endpoint, args.auto_start_background).await?;
    // Zero presets keeps the legacy path: no extra `template.list` RPC at all.
    let applied = if args.owner.role_preset.is_some()
        || args.members.iter().any(|m| m.role_preset.is_some())
    {
        let listing = call(endpoint, "template.list", &json!({}), false).await?;
        resolve_open_presets(&args, &listing)?
    } else {
        Vec::new()
    };
    let create_params = if applied.is_empty() {
        build_create_params(&args)
    } else {
        build_create_params_with_presets(&args, &applied)
    };
    let created = call(endpoint, "group.create", &create_params, false).await?;
    let group_id = created["group"]["id"]
        .as_str()
        .ok_or_else(|| Error::Method(json!("group.create 未返回 group.id")))?
        .to_owned();
    let mut resolved_caller_id = args.caller_id.clone();
    let mut caller_ensured = false;
    if resolved_caller_id.is_none() {
        let ensure_ws = created["group"]["workspaceIsolation"]["sourceRoot"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                created["group"]["workspace"]
                    .as_str()
                    .filter(|s| !s.trim().is_empty())
            })
            .or(args.workspace.as_deref());
        if let Some(ws) = ensure_ws {
            let ensured = call(endpoint, "caller.ensure", &json!({"workspace": ws}), false).await?;
            let cid = ensured["callerId"]
                .as_str()
                .ok_or_else(|| Error::Method(json!("caller.ensure 未返回 callerId")))?
                .to_owned();
            resolved_caller_id = Some(cid);
            caller_ensured = true;
        }
    }
    let mut participant_id = Value::Null;
    if let Some(caller_id) = &resolved_caller_id {
        let grant_params = build_grant_params(&group_id, caller_id);
        let granted = call(endpoint, "group.participant.grant", &grant_params, false).await?;
        participant_id = granted["participantId"].clone();
    }
    let members = created["group"]
        .get("members")
        .or_else(|| created.get("members"))
        .cloned()
        .unwrap_or_else(|| json!([]));
    let mut out = json!({
        "groupId": group_id,
        "title": created["group"]["title"],
        "workspace": created["group"]["workspace"],
        "ownerMemberId": created["group"]["ownerMemberId"],
        "members": members,
        "callerId": resolved_caller_id,
        "participantId": participant_id,
        "clientRequestId": args.client_request_id,
    });
    if caller_ensured {
        out["callerEnsured"] = json!(true);
    }
    if let Some(iso) = created["group"].get("workspaceIsolation")
        && !iso.is_null()
    {
        out["workspaceIsolation"] = iso.clone();
    }
    if !applied.is_empty() {
        for preset in &applied {
            if preset.hint.is_some() {
                eprintln!(
                    "提示：成员「{}」使用的外部执行器模板「{}」（{}）未勾选预设工具 {}；{}",
                    preset.name,
                    preset.template_name,
                    preset.provider_kind,
                    preset.omitted_tools.join("、"),
                    EXTERNAL_PRESET_BRIDGE_HINT
                );
            }
        }
        out["appliedPresets"] = json!(
            applied
                .iter()
                .map(AppliedPreset::to_json)
                .collect::<Vec<_>>()
        );
    }
    Ok(out)
}

fn extract_unfinished_works(works: &Value) -> Vec<Value> {
    works
        .as_array()
        .into_iter()
        .flatten()
        .filter(|work| {
            work["state"]
                .as_str()
                .is_some_and(|state| !TERMINAL_WORK_STATES.contains(&state))
        })
        .cloned()
        .collect()
}

fn apply_incomplete_works(out: &mut Value, unfinished: Vec<Value>) {
    if let Some(obj) = out.as_object_mut() {
        obj.insert("incompleteWorks".into(), json!(true));
        obj.insert("unfinishedWorks".into(), json!(unfinished));
        obj.insert("hint".into(), json!(INCOMPLETE_WORKS_HINT));
    }
}

fn emit_incomplete_works_stderr(out: &Value) {
    let works = out["unfinishedWorks"].as_array();
    let count = works.map(Vec::len).unwrap_or(0);
    let states = works
        .into_iter()
        .flatten()
        .filter_map(|w| w["state"].as_str())
        .collect::<Vec<_>>()
        .join("/");
    eprintln!(
        "本轮委托已收尾，但仍有 {count} 个未结单工单（{}），退出码 7；可运行 dev-group resume 继续推进",
        if states.is_empty() { "unfinished" } else { &states }
    );
}

fn delegation_exit_code(status: &str) -> Option<u8> {
    match status {
        "completed" => Some(0),
        "failed" | "cancelled" | "interrupted" | "superseded" | "indeterminate" | "unavailable" => {
            Some(6)
        }
        _ => None,
    }
}

fn receipt_not_found(err: &Error) -> bool {
    match err {
        Error::Method(v) => {
            v["code"] == -32602
                && v["message"]
                    .as_str()
                    .is_some_and(|message| message.contains("找不到这条回执"))
        }
        _ => false,
    }
}

/// Resolves the receipt lookup once and returns the exact query to reuse for polling.
async fn resolve_receipt<F, Fut>(
    group: &str,
    key: &ReceiptKey,
    invoke: &mut F,
) -> Result<(Value, Value)>
where
    F: FnMut(&'static str, Value) -> Fut,
    Fut: std::future::Future<Output = Result<Value>>,
{
    match key {
        ReceiptKey::Explicit {
            client_request_id,
            request_id,
        } => {
            let mut query = json!({"groupId": group});
            if let Some(client) = client_request_id {
                query["clientRequestId"] = json!(client);
            }
            if let Some(request) = request_id {
                query["requestId"] = json!(request);
            }
            let value = invoke("receipt", query.clone()).await?;
            Ok((query, value))
        }
        ReceiptKey::Probe(id) => {
            let probe = json!({"groupId": group, "clientRequestId": id});
            match invoke("receipt", probe.clone()).await {
                Ok(value) => Ok((probe, value)),
                // Only a precise "receipt not found" switches to the server id;
                // permission denials and other -32602 stay untouched.
                Err(err) if receipt_not_found(&err) => {
                    let fallback = json!({"groupId": group, "requestId": id});
                    let value = invoke("receipt", fallback.clone()).await?;
                    Ok((fallback, value))
                }
                Err(err) => Err(err),
            }
        }
    }
}

pub(super) async fn wait_for_delegation_with<F, Fut, N>(
    group: &str,
    caller_id: &str,
    key: &ReceiptKey,
    initial_request_id: Option<String>,
    timeout_ms: u64,
    mut on_wait_notice: N,
    mut invoke: F,
) -> Result<(u8, Value)>
where
    F: FnMut(&'static str, Value) -> Fut,
    Fut: std::future::Future<Output = Result<Value>>,
    N: FnMut(),
{
    let started = Instant::now();
    let budget = Duration::from_millis(timeout_ms);
    let mut cursor: Option<String> = None;
    let mut notice_emitted = false;

    let initial_remaining = budget.saturating_sub(started.elapsed());
    let (query, mut latest) = if initial_remaining.is_zero() {
        return Ok((
            5,
            json!({
                "groupId": group,
                "callerId": caller_id,
                "clientRequestId": match key {
                    ReceiptKey::Explicit { client_request_id: Some(cid), .. } => json!(cid),
                    _ => Value::Null,
                },
                "requestId": initial_request_id.as_deref().map(|id| json!(id)).unwrap_or(Value::Null),
                "clientSendId": Value::Null,
                "status": "running",
                "timedOut": true,
                "receipt": Value::Null,
            }),
        ));
    } else {
        match tokio::time::timeout(initial_remaining, resolve_receipt(group, key, &mut invoke)).await
        {
            Ok(res) => res?,
            Err(_) => {
                return Ok((
                    5,
                    json!({
                        "groupId": group,
                        "callerId": caller_id,
                        "clientRequestId": match key {
                            ReceiptKey::Explicit { client_request_id: Some(cid), .. } => json!(cid),
                            _ => Value::Null,
                        },
                        "requestId": initial_request_id.as_deref().map(|id| json!(id)).unwrap_or(Value::Null),
                        "clientSendId": Value::Null,
                        "status": "running",
                        "timedOut": true,
                        "receipt": Value::Null,
                    }),
                ));
            }
        }
    };

    let mut request_id = latest["requestId"]
        .as_str()
        .map(str::to_owned)
        .or(initial_request_id);

    if request_id.is_none() && latest["status"].as_str() == Some("published") {
        return Err(Error::Input(format!(
            "请求 {} 属于普通发言（published）而非委托，无法等待执行终态",
            key.describe()
        )));
    }

    let mut terminal_code = latest["status"].as_str().and_then(delegation_exit_code);
    while terminal_code.is_none() {
        let remaining = budget.saturating_sub(started.elapsed());
        if remaining.is_zero() {
            break;
        }
        if !notice_emitted {
            on_wait_notice();
            notice_emitted = true;
        }
        let mut ev_input = json!({
            "groupId": group,
            "waitMs": remaining.min(Duration::from_millis(2000)).as_millis() as u64,
        });
        if let Some(c) = &cursor {
            ev_input["cursor"] = json!(c);
        }
        let ev_res = match tokio::time::timeout(remaining, invoke("events", ev_input)).await {
            Ok(res) => res?,
            Err(_) => break,
        };
        if let Some(next_c) = ev_res["cursor"].as_str() {
            cursor = Some(next_c.to_owned());
        }
        let matched_event_code = ev_res["events"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|ev| {
                ev["event"] == "result"
                    && request_id
                        .as_deref()
                        .is_some_and(|req| ev["requestId"].as_str() == Some(req))
            })
            .filter_map(|ev| ev["status"].as_str().and_then(delegation_exit_code))
            .next_back();

        let receipt_remaining = budget.saturating_sub(started.elapsed());
        if receipt_remaining.is_zero() {
            break;
        }
        latest = match tokio::time::timeout(receipt_remaining, invoke("receipt", query.clone())).await
        {
            Ok(res) => res?,
            Err(_) => break,
        };
        if let Some(req) = latest["requestId"].as_str() {
            request_id = Some(req.to_owned());
        }
        if request_id.is_none() && latest["status"].as_str() == Some("published") {
            return Err(Error::Input(format!(
                "请求 {} 属于普通发言（published）而非委托，无法等待执行终态",
                key.describe()
            )));
        }
        terminal_code = latest["status"]
            .as_str()
            .and_then(delegation_exit_code)
            .or(matched_event_code);
    }

    // Canonical ids always come from the latest receipt, never from the input echo.
    let canonical_client = latest.get("clientRequestId").cloned().unwrap_or(Value::Null);
    let canonical_request = latest
        .get("requestId")
        .cloned()
        .filter(|value| !value.is_null())
        .or_else(|| request_id.as_deref().map(|id| json!(id)))
        .unwrap_or(Value::Null);

    let Some(code) = terminal_code else {
        return Ok((
            5,
            json!({
                "groupId": group,
                "callerId": caller_id,
                "clientRequestId": canonical_client,
                "requestId": canonical_request,
                "clientSendId": latest["clientSendId"],
                "status": latest["status"],
                "timedOut": true,
                "receipt": latest,
            }),
        ));
    };

    let messages = if let Some(req) = &request_id {
        match invoke("read", json!({"groupId": group, "requestId": req})).await {
            Ok(v) => v["messages"].clone(),
            Err(_) => Value::Null,
        }
    } else {
        Value::Null
    };

    let mut out = json!({
        "groupId": group,
        "callerId": caller_id,
        "clientRequestId": canonical_client,
        "requestId": canonical_request,
        "clientSendId": latest["clientSendId"],
        "status": latest["status"],
        "receipt": latest,
    });
    if let Some(delivery) = latest.get("delivery") {
        out["delivery"] = delivery.clone();
    }
    if !messages.is_null() {
        out["messages"] = messages;
    }
    let final_code = if code == 0 {
        let unfinished = extract_unfinished_works(&latest["delivery"]["works"]);
        if unfinished.is_empty() {
            0
        } else {
            apply_incomplete_works(&mut out, unfinished);
            7
        }
    } else {
        code
    };
    Ok((final_code, out))
}

fn normalize_path_segments_for_match(raw: &str) -> Vec<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let canonical = std::fs::canonicalize(trimmed)
        .ok()
        .map(|p| {
            let s = p.to_string_lossy().into_owned();
            if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
                format!(r"\\{rest}")
            } else {
                s.strip_prefix(r"\\?\").map(str::to_owned).unwrap_or(s)
            }
        })
        .unwrap_or_else(|| trimmed.to_owned());
    canonical
        .split(['\\', '/'])
        .filter(|part| !part.is_empty())
        .map(str::to_lowercase)
        .collect()
}

fn workspace_contains_for_match(base: &str, candidate: &str) -> bool {
    let base_parts = normalize_path_segments_for_match(base);
    let cand_parts = normalize_path_segments_for_match(candidate);
    !base_parts.is_empty()
        && cand_parts.len() >= base_parts.len()
        && cand_parts[..base_parts.len()] == base_parts[..]
}

pub(super) async fn resolve_group_caller_id_with<F, Fut>(
    command_label: &str,
    group_id: &str,
    explicit: Option<&str>,
    include_archived_fallback: bool,
    mut rpc_invoke: F,
) -> Result<String>
where
    F: FnMut(&'static str, Value) -> Fut,
    Fut: std::future::Future<Output = Result<Value>>,
{
    if let Some(id) = explicit.map(str::trim).filter(|s| !s.is_empty()) {
        return Ok(id.to_owned());
    }
    let listed = rpc_invoke("group.list", json!({})).await?;
    let mut target_group = listed["groups"]
        .as_array()
        .and_then(|arr| arr.iter().find(|g| g["id"].as_str() == Some(group_id)))
        .cloned();
    if target_group.is_none() && include_archived_fallback {
        let archived = rpc_invoke("group.list", json!({"includeArchived": true})).await?;
        target_group = archived["groups"]
            .as_array()
            .and_then(|arr| arr.iter().find(|g| g["id"].as_str() == Some(group_id)))
            .cloned();
    }
    let Some(group) = target_group else {
        return Err(Error::Input(format!(
            "{command_label} 无法在当前群列表中定位目标群 {group_id}，请显式传入 --caller-id 或设置 ALIASAGENT_CALLER"
        )));
    };
    let delegators: Vec<(String, String)> = group["externalParticipants"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|ep| {
            ep["revokedAt"].is_null()
                && ep["sourceKind"].as_str() == Some("independent")
                && ep["delegate"] == true
        })
        .filter_map(|ep| {
            let cid = ep["callerId"].as_str()?.trim();
            if cid.is_empty() {
                return None;
            }
            let name = ep["name"].as_str().unwrap_or("").to_owned();
            Some((cid.to_owned(), name))
        })
        .collect();
    if delegators.is_empty() {
        return Err(Error::Input(format!(
            "{command_label} 未在群 {group_id} 找到已授权的外部委托方，请先授予外部调用者权限并传入 --caller-id 或设置 ALIASAGENT_CALLER"
        )));
    }
    if delegators.len() == 1 {
        return Ok(delegators[0].0.clone());
    }
    let group_paths: Vec<&str> = [
        group["workspaceIsolation"]["sourceRoot"].as_str(),
        group["workspace"].as_str(),
    ]
    .into_iter()
    .flatten()
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .collect();
    if !group_paths.is_empty() {
        let callers = rpc_invoke("caller.list", json!({})).await?;
        let mut bound_map: std::collections::HashMap<String, String> =
            std::collections::HashMap::new();
        for row in callers["callers"].as_array().into_iter().flatten() {
            if let (Some(cid), Some(ws)) = (
                row["callerId"].as_str(),
                row["boundWorkspace"].as_str().filter(|s| !s.trim().is_empty()),
            ) {
                bound_map.insert(cid.to_owned(), ws.to_owned());
            }
        }
        let matched: Vec<&(String, String)> = delegators
            .iter()
            .filter(|(cid, _)| {
                bound_map.get(cid).is_some_and(|bound| {
                    group_paths
                        .iter()
                        .any(|gp| workspace_contains_for_match(bound, gp))
                })
            })
            .collect();
        if matched.len() == 1 {
            return Ok(matched[0].0.clone());
        }
    }
    let candidates = delegators
        .iter()
        .map(|(cid, name)| {
            if name.is_empty() {
                cid.clone()
            } else {
                format!("{name} ({cid})")
            }
        })
        .collect::<Vec<_>>()
        .join("、");
    Err(Error::Input(format!(
        "{command_label} 在群 {group_id} 中发现多位外部委托方且无法按工作区唯一消歧，请显式传入 --caller-id：{candidates}"
    )))
}

async fn run_delegate_wait(
    endpoint: &Endpoint,
    args: DelegateWaitArgs,
) -> Result<(u8, Value)> {
    // Resolve text (file/stdin/BOM/blank checks) before connecting to the core.
    let text = resolve_delegate_text(&args.text)?;
    ensure_background_ready(endpoint, args.auto_start_background).await?;
    let caller_id = resolve_group_caller_id_with(
        "dev-group delegate-wait",
        &args.group,
        args.caller_id.as_deref(),
        false,
        |method: &'static str, params: Value| async move {
            call(endpoint, method, &params, false).await
        },
    )
    .await?;
    let mut delegate_input = json!({
        "groupId": args.group,
        "clientRequestId": args.client_request_id,
        "text": text,
    });
    if let Some(prev) = &args.previous_request_id {
        delegate_input["previousRequestId"] = json!(prev);
    }
    let initial =
        participant::invoke_action_quiet(endpoint, &caller_id, "delegate", delegate_input).await?;
    let request_id = initial["requestId"].as_str().map(str::to_owned);
    let caller_owned = caller_id.clone();
    let key = ReceiptKey::Explicit {
        client_request_id: Some(args.client_request_id.clone()),
        request_id: None,
    };
    let (code, out) = wait_for_delegation_with(
        &args.group,
        &caller_id,
        &key,
        request_id,
        args.timeout_ms,
        || {
            if std::io::IsTerminal::is_terminal(&std::io::stderr()) {
                eprintln!("正在等待委托完成，按 Ctrl+C 可停止等待");
            }
        },
        move |action, input| {
            let caller = caller_owned.clone();
            async move { participant::invoke_action_quiet(endpoint, &caller, action, input).await }
        },
    )
    .await?;
    if code == 7 {
        emit_incomplete_works_stderr(&out);
    }
    Ok((code, out))
}

pub(super) async fn run_wait(endpoint: &Endpoint, args: WaitArgs) -> Result<(u8, Value)> {
    ensure_background_ready(endpoint, args.auto_start_background).await?;
    let caller_id = resolve_group_caller_id_with(
        "dev-group wait",
        &args.group,
        args.caller_id.as_deref(),
        true,
        |method: &'static str, params: Value| async move {
            call(endpoint, method, &params, false).await
        },
    )
    .await?;
    let caller_owned = caller_id.clone();
    let (code, out) = wait_for_delegation_with(
        &args.group,
        &caller_id,
        &args.key,
        None,
        args.timeout_ms,
        || {
            if std::io::IsTerminal::is_terminal(&std::io::stderr()) {
                eprintln!("正在等待委托完成，按 Ctrl+C 可停止等待");
            }
        },
        move |action, input| {
            let caller = caller_owned.clone();
            async move { participant::invoke_action_quiet(endpoint, &caller, action, input).await }
        },
    )
    .await?;
    if code == 7 {
        emit_incomplete_works_stderr(&out);
    }
    Ok((code, out))
}

pub(super) const STATUS_TASK_PAGE_SIZE: u64 = 100;
pub(super) const STATUS_TASK_PAGE_LIMIT: usize = 20;

fn array_len(value: &Value, key: &str) -> u64 {
    value
        .get(key)
        .and_then(Value::as_array)
        .map(|rows| rows.len() as u64)
        .unwrap_or(0)
}

/// Fetches every `group.task.get` page (`pageSize: 100`, at most 20 pages) and
/// aggregates counts; reaching the page limit with more pages sets `truncated`.
pub(super) async fn fetch_task_summary_with<F, Fut>(
    group: &str,
    send_id: &str,
    mut invoke: F,
) -> Result<Value>
where
    F: FnMut(&'static str, Value) -> Fut,
    Fut: std::future::Future<Output = Result<Value>>,
{
    let mut cursor: Option<i64> = None;
    let mut pages = 0usize;
    let mut status = Value::Null;
    let mut stop_reason = Value::Null;
    let mut receipt_result = Value::Null;
    let mut latest_steps: Vec<(String, Value)> = Vec::new();
    let mut metering = Value::Null;
    let mut public_messages = 0u64;
    let mut tool_summaries = 0u64;
    let mut work_events = 0u64;
    let mut truncated = false;
    let next_cursor;
    loop {
        let mut params = json!({
            "groupId": group,
            "clientSendId": send_id,
            "pageSize": STATUS_TASK_PAGE_SIZE,
        });
        if let Some(c) = cursor {
            params["cursor"] = json!(c);
        }
        let page = invoke("group.task.get", params).await?;
        pages += 1;
        if status.is_null() {
            status = page["status"].clone();
        }
        if stop_reason.is_null()
            && let Some(sr) = page.get("stopReason")
            && !sr.is_null()
        {
            stop_reason = sr.clone();
        }
        if receipt_result.is_null()
            && let Some(res) = page.get("receipt").and_then(|r| r.get("result"))
            && res.is_object()
        {
            receipt_result = res.clone();
        }
        for step in page["steps"].as_array().into_iter().flatten() {
            let sid_key = step["stepId"].as_str().unwrap_or("").to_owned();
            if sid_key.is_empty() {
                latest_steps.push((String::new(), step.clone()));
            } else {
                latest_steps.retain(|(k, _)| k != &sid_key);
                latest_steps.push((sid_key, step.clone()));
            }
        }
        if metering.is_null()
            && let Some(m) = page.get("metering")
            && !m.is_null()
        {
            metering = m.clone();
        }
        public_messages += array_len(&page, "publicMessages");
        tool_summaries += array_len(&page, "toolSummaries");
        work_events += array_len(&page, "workEvents");
        let page_next = page.get("nextCursor").cloned().unwrap_or(Value::Null);
        match page_next.as_i64() {
            Some(next) if pages < STATUS_TASK_PAGE_LIMIT => cursor = Some(next),
            Some(_) => {
                truncated = true;
                next_cursor = page_next;
                break;
            }
            None => {
                next_cursor = page_next;
                break;
            }
        }
    }
    let failed_step = latest_steps
        .iter()
        .rev()
        .map(|(_, s)| s)
        .find(|s| s["status"].as_str() == Some("failed"));
    let mut out = json!({
        "clientSendId": send_id,
        "status": status,
        "pages": pages,
        "publicMessageCount": public_messages,
        "toolSummaryCount": tool_summaries,
        "workEventCount": work_events,
        "nextCursor": next_cursor,
        "truncated": truncated,
    });
    if !stop_reason.is_null() {
        out["stopReason"] = stop_reason;
    }
    let failure_source = failed_step.or_else(|| {
        (status.as_str() == Some("failed") || receipt_result["error"].as_str().is_some_and(|s| !s.trim().is_empty()))
            .then_some(&receipt_result)
    });
    if let Some(src) = failure_source {
        if let Some(err) = src["error"].as_str().filter(|s| !s.trim().is_empty()) {
            out["error"] = json!(err);
        } else if let Some(err) = receipt_result["error"].as_str().filter(|s| !s.trim().is_empty()) {
            out["error"] = json!(err);
        }
        if let Some(rc) = src["reasonCode"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| receipt_result["reasonCode"].as_str().filter(|s| !s.trim().is_empty()))
        {
            out["reasonCode"] = json!(rc);
            out["errorCode"] = json!(rc);
        }
        if let Some(retryable) = src["retryable"]
            .as_bool()
            .or_else(|| receipt_result["retryable"].as_bool())
        {
            out["retryable"] = json!(retryable);
        }
        if let Some(p) = src["provider"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| receipt_result["provider"].as_str().filter(|s| !s.trim().is_empty()))
        {
            out["provider"] = json!(p);
        }
        if let Some(m) = src["model"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| receipt_result["model"].as_str().filter(|s| !s.trim().is_empty()))
        {
            out["model"] = json!(m);
        }
    }
    if !metering.is_null() {
        if metering["cacheAnomaly"].is_object() {
            out["cacheAnomaly"] = metering["cacheAnomaly"].clone();
        }
        out["metering"] = metering;
    }
    Ok(out)
}

fn pick_delegation<'a>(lookup: &'a Value, group: &str, caller_id: Option<&str>) -> Option<&'a Value> {
    let rows = lookup["requests"].as_array()?;
    let in_group = rows
        .iter()
        .filter(|row| row["groupId"].as_str() == Some(group))
        .collect::<Vec<_>>();
    if let Some(caller) = caller_id
        && let Some(found) = in_group.iter().find(|row| {
            row["callerId"].as_str() == Some(caller)
                || row["sourceMemberId"].as_str() == Some(caller)
        })
    {
        return Some(found);
    }
    in_group.first().copied()
}

/// Resolves a delegation by `requestId` first, then by the `@caller` client key.
pub(super) async fn find_delegation_with<F, Fut>(
    group: &str,
    request_id: &str,
    caller_id: Option<&str>,
    mut invoke: F,
) -> Result<Option<Value>>
where
    F: FnMut(&'static str, Value) -> Fut,
    Fut: std::future::Future<Output = Result<Value>>,
{
    let direct = invoke("group.delegation.get", json!({"requestId": request_id})).await?;
    if let Some(found) = pick_delegation(&direct, group, caller_id) {
        return Ok(Some(found.clone()));
    }
    let fallback = invoke(
        "group.delegation.get",
        json!({"sourceGroupId": "@caller", "clientRequestId": request_id}),
    )
    .await?;
    Ok(pick_delegation(&fallback, group, caller_id).cloned())
}

fn needs_work_detail(work: &Value) -> bool {
    let count = |decision: &str| {
        work.get("operations")
            .and_then(|operations| operations.get(decision))
            .and_then(Value::as_i64)
            .unwrap_or(0)
            > 0
    };
    count("started") || count("unknown")
}

pub(super) struct StatusReportInput<'a> {
    pub group: &'a str,
    pub chain: &'a Value,
    pub work_list: &'a Value,
    pub work_details: &'a [Value],
    pub requested_request_id: Option<&'a str>,
    pub delegation: Option<&'a Value>,
    pub task: Option<&'a Value>,
}

/// Pure aggregation of the read-only status report (no network, no writes).
pub(super) fn build_status_report(input: &StatusReportInput<'_>) -> Value {
    let works = input
        .work_list
        .get("work")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut work_rows = Vec::with_capacity(works.len());
    for work in &works {
        let id = work["id"].as_str().unwrap_or_default();
        let executions = input
            .work_details
            .iter()
            .find(|detail| detail["id"].as_str() == Some(id))
            .and_then(|detail| detail.get("executions"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let mut restart_blocked = false;
        let mut has_unknown_operation = false;
        let mut execution_ids: Vec<Value> = Vec::new();
        for execution in &executions {
            let decision = execution["decision"].as_str();
            // Evaluate both predicates within ONE executions[] row to avoid cross-row false positives.
            let blocked = decision == Some("started")
                && execution["live"] == false
                && execution["endReason"].as_str() == Some("core_restarted");
            let unknown = decision == Some("unknown");
            restart_blocked |= blocked;
            has_unknown_operation |= unknown;
            if (blocked || unknown)
                && let Some(execution_id) = execution["executionId"].as_str()
                && !execution_ids
                    .iter()
                    .any(|seen| seen.as_str() == Some(execution_id))
            {
                execution_ids.push(json!(execution_id));
            }
        }
        let mut row = json!({
            "id": work["id"],
            "title": work["title"],
            "state": work["state"],
            "runner": work["runner"],
            "executionId": work["executionId"],
            "updatedAt": work["updatedAt"],
            "restartBlocked": restart_blocked,
            "hasUnknownOperation": has_unknown_operation,
        });
        if let Some(operations) = work.get("operations") {
            row["operations"] = operations.clone();
        }
        if restart_blocked || has_unknown_operation {
            row["executionIds"] = json!(execution_ids);
            row["resolveHint"] = json!({
                "method": "group.work.resolve",
                "params": {
                    "groupId": input.group,
                    "id": work["id"],
                    "requestId": "<new-idempotency-key>",
                },
                "executionIds": execution_ids,
            });
        }
        work_rows.push(row);
    }

    let running_steps = input
        .chain
        .get("runningSteps")
        .cloned()
        .unwrap_or_else(|| json!([]));
    let mut chain = json!({
        "status": input.chain["status"],
        "rounds": input.chain["rounds"],
        "triggerSeq": input.chain["triggerSeq"],
        "stopReason": input.chain["stopReason"],
        "error": input.chain["error"],
        "runningMemberIds": input.chain["runningMemberIds"],
        "stepCount": input.chain["steps"].as_array().map(Vec::len).unwrap_or(0),
    });
    for key in ["reasonCode", "retryable", "provider", "model"] {
        if let Some(v) = input.chain.get(key)
            && !v.is_null()
        {
            chain[key] = v.clone();
            if key == "reasonCode" {
                chain["errorCode"] = v.clone();
            }
        }
    }
    let chain_error_empty = chain["error"]
        .as_str()
        .is_none_or(|s| s.trim().is_empty());
    if chain_error_empty
        && let Some(task) = input.task
        && (task["status"].as_str() == Some("failed")
            || task["error"].as_str().is_some_and(|s| !s.trim().is_empty())
            || task["reasonCode"].as_str().is_some_and(|s| !s.trim().is_empty()))
    {
        if let Some(err) = task["error"].as_str().filter(|s| !s.trim().is_empty()) {
            chain["error"] = json!(err);
        }
        if let Some(rc) = task["reasonCode"].as_str().filter(|s| !s.trim().is_empty()) {
            chain["reasonCode"] = json!(rc);
            chain["errorCode"] = json!(rc);
        }
        if let Some(retryable) = task["retryable"].as_bool() {
            chain["retryable"] = json!(retryable);
        }
        if let Some(p) = task["provider"].as_str().filter(|s| !s.trim().is_empty()) {
            chain["provider"] = json!(p);
        }
        if let Some(m) = task["model"].as_str().filter(|s| !s.trim().is_empty()) {
            chain["model"] = json!(m);
        }
    }
    let delegation = input
        .delegation
        .map(|d| {
            json!({
                "requestId": d["requestId"],
                "clientRequestId": d["clientRequestId"],
                "clientSendId": d["clientSendId"],
                "groupId": d["groupId"],
                "participantId": d["participantId"],
                "status": d["status"],
                "operation": d["operation"],
                "callerId": d.get("callerId").cloned().unwrap_or(Value::Null),
                "sourceKind": d.get("sourceKind").cloned().unwrap_or(Value::Null),
                "createdAt": d["createdAt"],
            })
        })
        .unwrap_or(Value::Null);
    let mut report = json!({
        "groupId": input.group,
        "chain": chain,
        "runningSteps": running_steps,
        "backgroundJobs": input.chain.get("backgroundJobs").and_then(Value::as_array).cloned().unwrap_or_default(),
        "works": work_rows,
        "pendingDirectOperations": input
            .work_list
            .get("pendingDirectOperations")
            .cloned()
            .unwrap_or_else(|| json!([])),
        "delegation": delegation,
        "task": input.task.cloned().unwrap_or(Value::Null),
    });
    if let Some(request_id) = input.requested_request_id {
        report["requestedRequestId"] = json!(request_id);
    }
    report
}

/// Collects the read-only status inputs and folds them into the report.
pub(super) async fn collect_status_with<F, Fut>(
    group: &str,
    request_id: Option<&str>,
    send_id: Option<&str>,
    caller_id: Option<&str>,
    mut invoke: F,
) -> Result<Value>
where
    F: FnMut(&'static str, Value) -> Fut,
    Fut: std::future::Future<Output = Result<Value>>,
{
    let chain = invoke("group.chain", json!({"groupId": group})).await?;
    let work_list = invoke("group.work.list", json!({"groupId": group})).await?;
    let mut work_details = Vec::new();
    for work in work_list["work"].as_array().into_iter().flatten() {
        if !needs_work_detail(work) {
            continue;
        }
        let Some(id) = work["id"].as_str() else {
            continue;
        };
        work_details.push(
            invoke("group.work.get", json!({"groupId": group, "id": id})).await?,
        );
    }
    let delegation = match request_id {
        Some(key) => find_delegation_with(group, key, caller_id, &mut invoke).await?,
        None => None,
    };
    let resolved_send = send_id.map(str::to_owned).or_else(|| {
        delegation
            .as_ref()
            .and_then(|d| d["clientSendId"].as_str())
            .map(str::to_owned)
    });
    let task = match resolved_send.as_deref() {
        Some(send) => Some(fetch_task_summary_with(group, send, &mut invoke).await?),
        None => None,
    };
    Ok(build_status_report(&StatusReportInput {
        group,
        chain: &chain,
        work_list: &work_list,
        work_details: &work_details,
        requested_request_id: request_id,
        delegation: delegation.as_ref(),
        task: task.as_ref(),
    }))
}

pub(super) async fn run_status(endpoint: &Endpoint, args: StatusArgs) -> Result<Value> {
    ensure_background_ready(endpoint, args.auto_start_background).await?;
    let caller_id = env::var("ALIASAGENT_CALLER")
        .ok()
        .filter(|s| !s.trim().is_empty());
    collect_status_with(
        &args.group,
        args.request_id.as_deref(),
        args.send_id.as_deref(),
        caller_id.as_deref(),
        |method: &'static str, params: Value| async move {
            call(endpoint, method, &params, false).await
        },
    )
    .await
}

pub(super) async fn run_summary(endpoint: &Endpoint, args: SummaryArgs) -> Result<Value> {
    ensure_background_ready(endpoint, args.auto_start_background).await?;
    let mut resolved_send_id = args.send_id.clone();
    let mut delegation_status = Value::Null;
    if resolved_send_id.is_none()
        && let Some(req_id) = &args.request_id
    {
        if let Ok(found) = call(
            endpoint,
            "group.delegation.get",
            &json!({"requestId": req_id}),
            false,
        )
        .await
            && let Some(first) = found["requests"].as_array().and_then(|arr| {
                arr.iter()
                    .find(|item| item["groupId"].as_str() == Some(args.group.as_str()))
                    .or_else(|| arr.first())
            })
        {
            resolved_send_id = first["clientSendId"].as_str().map(str::to_owned);
            delegation_status = first["status"].clone();
        }
        if resolved_send_id.is_none()
            && let Ok(caller_id) = env::var("ALIASAGENT_CALLER")
            && !caller_id.trim().is_empty()
            && let Ok(rec) = participant::invoke_action(
                endpoint,
                &caller_id,
                "receipt",
                json!({"groupId": args.group, "clientRequestId": req_id}),
            )
            .await
        {
            resolved_send_id = rec["clientSendId"].as_str().map(str::to_owned);
            delegation_status = rec["status"].clone();
        }
    }

    let mut work_params = json!({"groupId": args.group});
    if let Some(send_id) = &resolved_send_id {
        work_params["clientSendId"] = json!(send_id);
    }
    let work_resp = call(endpoint, "group.work.list", &work_params, false).await?;
    let works = work_resp
        .get("work")
        .cloned()
        .unwrap_or_else(|| json!([]));

    let (status, public_messages, metering) = if let Some(send_id) = &resolved_send_id {
        let task_resp = call(
            endpoint,
            "group.task.get",
            &json!({"groupId": args.group, "clientSendId": send_id}),
            false,
        )
        .await?;
        let st = if !delegation_status.is_null() {
            delegation_status
        } else {
            task_resp["status"].clone()
        };
        (
            st,
            task_resp["publicMessages"].clone(),
            task_resp.get("metering").cloned().unwrap_or(Value::Null),
        )
    } else {
        let query_resp = call(
            endpoint,
            "message.query",
            &json!({"sessionId": args.group, "publicOnly": true, "pageSize": args.limit}),
            false,
        )
        .await?;
        (delegation_status, query_resp["messages"].clone(), Value::Null)
    };

    let mut out = json!({
        "groupId": args.group,
        "requestId": args.request_id,
        "clientSendId": resolved_send_id,
        "status": status,
        "works": works,
        "publicMessages": public_messages,
    });
    if !metering.is_null() {
        if metering["cacheAnomaly"].is_object() {
            out["cacheAnomaly"] = metering["cacheAnomaly"].clone();
        }
        out["metering"] = metering;
    }
    Ok(out)
}

pub(super) fn parse_resume_args(args: &[String]) -> Result<ResumeArgs> {
    let mut group = None;
    let mut caller_id = None;
    let mut client_request_id = None;
    let mut previous_request_id = None;
    let mut note = None;
    let mut timeout_ms = None;
    let mut dry_run = false;
    let mut auto_start_background = false;
    let mut i = 0;
    while i < args.len() {
        let key = args[i].as_str();
        if key == "--dry-run" {
            if dry_run {
                return Err(Error::Input("重复选项 --dry-run".into()));
            }
            dry_run = true;
            i += 1;
            continue;
        }
        if key == "--auto-start-background" {
            if auto_start_background {
                return Err(Error::Input("重复选项 --auto-start-background".into()));
            }
            auto_start_background = true;
            i += 1;
            continue;
        }
        let val = args
            .get(i + 1)
            .ok_or_else(|| Error::Input(format!("选项 {key} 缺少参数")))?;
        if val.trim().is_empty() {
            return Err(Error::Input(format!("选项 {key} 参数不能为空")));
        }
        match key {
            "--group" => {
                if group.replace(val.clone()).is_some() {
                    return Err(Error::Input("重复选项 --group".into()));
                }
            }
            "--caller-id" => {
                if caller_id.replace(val.clone()).is_some() {
                    return Err(Error::Input("重复选项 --caller-id".into()));
                }
            }
            "--request-id" | "--client-request-id" => {
                if client_request_id.replace(val.clone()).is_some() {
                    return Err(Error::Input("重复选项 --request-id".into()));
                }
            }
            "--previous-request-id" => {
                if previous_request_id.replace(val.clone()).is_some() {
                    return Err(Error::Input("重复选项 --previous-request-id".into()));
                }
            }
            "--note" => {
                if note.replace(val.trim().to_owned()).is_some() {
                    return Err(Error::Input("重复选项 --note".into()));
                }
            }
            "--timeout-ms" => {
                let parsed = val
                    .trim()
                    .parse::<u64>()
                    .ok()
                    .filter(|n| *n > 0 && *n <= i64::MAX as u64 / 1000)
                    .ok_or_else(|| Error::Input("--timeout-ms 必须是正整数毫秒".into()))?;
                if timeout_ms.replace(parsed).is_some() {
                    return Err(Error::Input("重复选项 --timeout-ms".into()));
                }
            }
            _ => return Err(Error::Input(format!("未知选项：{key}"))),
        }
        i += 2;
    }
    Ok(ResumeArgs {
        group: group.ok_or_else(|| Error::Input("dev-group resume 需要 --group".into()))?,
        caller_id: caller_id
            .or_else(|| env::var("ALIASAGENT_CALLER").ok().filter(|s| !s.trim().is_empty())),
        client_request_id: client_request_id.unwrap_or_else(|| Uuid::new_v4().to_string()),
        previous_request_id,
        note,
        timeout_ms: timeout_ms.unwrap_or(DEFAULT_WAIT_TIMEOUT_MS),
        dry_run,
        auto_start_background,
    })
}

pub(super) fn build_resume_prompt(
    pending_works: &[Value],
    chain_status: &Value,
    chain_error: Option<&str>,
    note: Option<&str>,
) -> String {
    let mut lines = vec![
        "请群主继续推进本群未结单工作（由 dev-group resume 触发，请复用以下既有未结单工单，勿重复新建相同工单）："
            .to_owned(),
    ];
    if let Some(status) = chain_status.as_str().filter(|s| !s.is_empty()) {
        lines.push(format!("- 上次群链状态：{status}"));
    }
    if let Some(err) = chain_error {
        lines.push(format!("- 上次中断/失败原因：{err}"));
    }
    if !pending_works.is_empty() {
        lines.push("- 未结单工作清单：".to_owned());
        for w in pending_works {
            let id = w["id"].as_str().unwrap_or("?");
            let title = w["title"].as_str().unwrap_or("（无标题）");
            let state = w["state"].as_str().unwrap_or("unknown");
            let runner = w["runner"].as_str().unwrap_or("未认领");
            lines.push(format!("  * [{id}] {title}（状态：{state}，负责人：{runner}）"));
        }
    }
    if let Some(extra) = note {
        lines.push(format!("- 补充说明：{extra}"));
    }
    lines.push("请核对上述未结单工作进展，按需安排对应负责人继续完成并验收结单。".to_owned());
    lines.join("\n")
}

/// Evaluates status report guards in strict safety order before any delegation.
pub(super) fn evaluate_resume_plan(report: &Value, note: Option<&str>) -> Result<ResumePlan> {
    let group = report["groupId"].as_str().unwrap_or_default().to_owned();
    let chain = &report["chain"];
    let chain_status = chain["status"].clone();
    let running_steps = report["runningSteps"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let running_members = chain["runningMemberIds"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let background_jobs = report["backgroundJobs"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[]);

    // Guard 1: never stack a new delegation onto a running chain or live background job.
    if chain_status.as_str() == Some("running")
        || !running_steps.is_empty()
        || !running_members.is_empty()
        || !background_jobs.is_empty()
    {
        return Err(Error::Method(json!({
            "code": "group_still_running",
            "groupId": group,
            "chainStatus": chain_status,
            "runningStepCount": running_steps.len(),
            "runningMemberCount": running_members.len(),
            "backgroundJobCount": background_jobs.len(),
            "message": "群链仍在运行中或存在在途后台作业，请改用 dev-group wait、dev-group status 或按需 group.job.kill，勿叠发续跑",
        })));
    }

    // Guard 2: inspect EVERY work and pendingDirectOperations BEFORE terminal filtering.
    let all_works = report["works"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let blocked_works = all_works
        .iter()
        .filter(|w| w["restartBlocked"] == true || w["hasUnknownOperation"] == true)
        .cloned()
        .collect::<Vec<_>>();
    let pending_direct = report["pendingDirectOperations"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    if !blocked_works.is_empty() || !pending_direct.is_empty() {
        return Err(Error::Method(json!({
            "code": "restart_blocked",
            "groupId": group,
            "restartBlockedWorks": blocked_works,
            "pendingDirectOperations": pending_direct,
            "message": "存在核心重启阻塞工单或待决直做操作，请先核实并按 resolveHint 调用 group.work.resolve 核销，禁止自动绕过续跑",
        })));
    }

    // Filter unfinished works matching core `work.rs` terminal states.
    let pending_works = all_works
        .iter()
        .filter(|w| {
            let state = w["state"].as_str().unwrap_or("");
            !TERMINAL_WORK_STATES.contains(&state)
        })
        .cloned()
        .collect::<Vec<_>>();
    let chain_error = chain["error"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let clean_note = note.map(str::trim).filter(|s| !s.is_empty());

    // Guard 3: idempotent no-op when everything is already settled.
    if pending_works.is_empty() && chain_error.is_none() && clean_note.is_none() {
        return Ok(ResumePlan::NothingToResume {
            group,
            chain_status,
        });
    }

    let prompt = build_resume_prompt(&pending_works, &chain_status, chain_error, clean_note);
    Ok(ResumePlan::Ready {
        group,
        prompt,
        pending_works,
        chain_status,
        chain_error: chain_error.map(|s| json!(s)).unwrap_or(Value::Null),
    })
}

pub(super) async fn run_resume_with<FRpc, FutRpc, FPart, FutPart, N>(
    args: &ResumeArgs,
    mut rpc_invoke: FRpc,
    mut part_invoke: FPart,
    on_wait_notice: N,
) -> Result<(u8, Value)>
where
    FRpc: FnMut(&'static str, Value) -> FutRpc,
    FutRpc: std::future::Future<Output = Result<Value>>,
    FPart: FnMut(&'static str, Value) -> FutPart,
    FutPart: std::future::Future<Output = Result<Value>>,
    N: FnMut(),
{
    if !args.dry_run && args.caller_id.is_none() {
        return Err(Error::Input(
            "dev-group resume 需要 --caller-id 或设置 ALIASAGENT_CALLER（仅预览可传 --dry-run）"
                .into(),
        ));
    }
    let report = collect_status_with(
        &args.group,
        args.previous_request_id.as_deref(),
        None,
        args.caller_id.as_deref(),
        &mut rpc_invoke,
    )
    .await?;
    match evaluate_resume_plan(&report, args.note.as_deref())? {
        ResumePlan::NothingToResume {
            group,
            chain_status,
        } => Ok((
            0,
            json!({
                "groupId": group,
                "resumed": false,
                "reason": "nothing_to_resume",
                "chainStatus": chain_status,
                "pendingWorks": [],
            }),
        )),
        ResumePlan::Ready {
            group,
            prompt,
            pending_works,
            chain_status,
            chain_error,
        } => {
            if args.dry_run {
                return Ok((
                    0,
                    json!({
                        "groupId": group,
                        "resumed": false,
                        "dryRun": true,
                        "prompt": prompt,
                        "pendingWorks": pending_works,
                        "chainStatus": chain_status,
                        "chainError": chain_error,
                    }),
                ));
            }
            let caller_id = args.caller_id.as_deref().unwrap_or_default();
            let mut delegate_input = json!({
                "groupId": group,
                "clientRequestId": args.client_request_id,
                "text": prompt,
            });
            if let Some(prev) = &args.previous_request_id {
                delegate_input["previousRequestId"] = json!(prev);
            }
            let initial = part_invoke("delegate", delegate_input).await?;
            let request_id = initial["requestId"].as_str().map(str::to_owned);
            let key = ReceiptKey::Explicit {
                client_request_id: Some(args.client_request_id.clone()),
                request_id: None,
            };
            let (mut code, mut out) = wait_for_delegation_with(
                &group,
                caller_id,
                &key,
                request_id,
                args.timeout_ms,
                on_wait_notice,
                &mut part_invoke,
            )
            .await?;
            // Cross-round guard: when the resumed delegation completes with an empty
            // delivery.works (e.g. nobody claimed the prior round's open work item),
            // re-check the original pending work IDs via read-only group.work.list.
            if code == 0 && !pending_works.is_empty() {
                let target_ids: std::collections::HashSet<&str> = pending_works
                    .iter()
                    .filter_map(|w| w["id"].as_str())
                    .collect();
                if !target_ids.is_empty() {
                    let latest_works = rpc_invoke("group.work.list", json!({"groupId": group})).await?;
                    let work_rows = latest_works
                        .get("work")
                        .or_else(|| latest_works.get("works"))
                        .and_then(Value::as_array);
                    let remaining: Vec<Value> = work_rows
                        .into_iter()
                        .flatten()
                        .filter(|w| {
                            w["id"]
                                .as_str()
                                .is_some_and(|id| target_ids.contains(id))
                                && w["state"]
                                    .as_str()
                                    .is_some_and(|s| !TERMINAL_WORK_STATES.contains(&s))
                        })
                        .map(|w| {
                            json!({
                                "id": w["id"],
                                "state": w["state"],
                                "title": w["title"],
                            })
                        })
                        .collect();
                    if !remaining.is_empty() {
                        apply_incomplete_works(&mut out, remaining);
                        code = 7;
                    }
                }
            }
            if let Some(obj) = out.as_object_mut() {
                obj.insert("resumed".into(), json!(true));
                obj.insert("resumePrompt".into(), json!(prompt));
                obj.insert("pendingWorkCount".into(), json!(pending_works.len()));
            }
            Ok((code, out))
        }
    }
}

pub(super) async fn run_resume(endpoint: &Endpoint, mut args: ResumeArgs) -> Result<(u8, Value)> {
    ensure_background_ready(endpoint, args.auto_start_background).await?;
    if !args.dry_run && args.caller_id.is_none() {
        let resolved = resolve_group_caller_id_with(
            "dev-group resume",
            &args.group,
            None,
            false,
            |method: &'static str, params: Value| async move {
                call(endpoint, method, &params, false).await
            },
        )
        .await?;
        args.caller_id = Some(resolved);
    }
    let caller_owned = args.caller_id.clone().unwrap_or_default();
    let (code, out) = run_resume_with(
        &args,
        |method: &'static str, params: Value| async move {
            call(endpoint, method, &params, false).await
        },
        move |action: &'static str, input: Value| {
            let caller = caller_owned.clone();
            async move { participant::invoke_action_quiet(endpoint, &caller, action, input).await }
        },
        || {
            if std::io::IsTerminal::is_terminal(&std::io::stderr()) {
                eprintln!("正在等待续跑委托完成，按 Ctrl+C 可停止等待");
            }
        },
    )
    .await?;
    if code == 7 {
        emit_incomplete_works_stderr(&out);
    }
    Ok((code, out))
}

pub(super) async fn run_workspace_status(
    endpoint: &Endpoint,
    args: WorkspaceStatusArgs,
) -> Result<Value> {
    ensure_background_ready(endpoint, args.auto_start_background).await?;
    call(
        endpoint,
        "group.workspace.status",
        &json!({"groupId": args.group}),
        false,
    )
    .await
}

pub(super) async fn run_workspace_merge(
    endpoint: &Endpoint,
    args: WorkspaceMergeArgs,
) -> Result<Value> {
    ensure_background_ready(endpoint, args.auto_start_background).await?;
    let mut payload = json!({"groupId": args.group});
    if let Some(msg) = args.message {
        payload["commitMessage"] = json!(msg);
    }
    call(endpoint, "group.workspace.merge", &payload, false).await
}

pub(super) async fn run_workspace_reclaim(
    endpoint: &Endpoint,
    args: WorkspaceReclaimArgs,
) -> Result<Value> {
    ensure_background_ready(endpoint, args.auto_start_background).await?;
    call(
        endpoint,
        "group.workspace.reclaim",
        &json!({
            "groupId": args.group,
            "force": args.force,
            "deleteBranch": args.delete_branch,
            "archiveGroup": args.archive,
        }),
        false,
    )
    .await
}

pub(super) async fn execute(endpoint: &Endpoint, args: &[String]) -> Result<u8> {
    let sub = args.first().map(String::as_str).unwrap_or("");
    let rest = args.get(1..).unwrap_or(&[]);
    match sub {
        "open" => {
            let parsed = parse_open_args(rest)?;
            let value = run_open(endpoint, parsed).await?;
            println!("{value}");
            Ok(0)
        }
        "list" => {
            let parsed = parse_list_args(rest)?;
            let value = run_list(endpoint, parsed).await?;
            println!("{value}");
            Ok(0)
        }
        "delegate-wait" => {
            let parsed = parse_delegate_wait_args(rest)?;
            let (code, value) = run_delegate_wait(endpoint, parsed).await?;
            println!("{value}");
            Ok(code)
        }
        "wait" => {
            let parsed = parse_wait_args(rest)?;
            let (code, value) = run_wait(endpoint, parsed).await?;
            println!("{value}");
            Ok(code)
        }
        "status" => {
            let parsed = parse_status_args(rest)?;
            let value = run_status(endpoint, parsed).await?;
            println!("{value}");
            Ok(0)
        }
        "summary" => {
            let parsed = parse_summary_args(rest)?;
            let value = run_summary(endpoint, parsed).await?;
            println!("{value}");
            Ok(0)
        }
        "resume" => {
            let parsed = parse_resume_args(rest)?;
            let (code, value) = run_resume(endpoint, parsed).await?;
            println!("{value}");
            Ok(code)
        }
        "workspace-status" => {
            let parsed = parse_workspace_status_args(rest)?;
            let value = run_workspace_status(endpoint, parsed).await?;
            println!("{value}");
            Ok(0)
        }
        "workspace-merge" => {
            let parsed = parse_workspace_merge_args(rest)?;
            let value = run_workspace_merge(endpoint, parsed).await?;
            println!("{value}");
            Ok(0)
        }
        "workspace-reclaim" => {
            let parsed = parse_workspace_reclaim_args(rest)?;
            let value = run_workspace_reclaim(endpoint, parsed).await?;
            println!("{value}");
            Ok(0)
        }
        _ => Err(Error::Input(
            "dev-group open | list | delegate-wait | wait | status | summary | resume | workspace-status | workspace-merge | workspace-reclaim。详见 --help。"
                .into(),
        )),
    }
}

#[cfg(test)]
mod caller_resolution_tests {
    use super::*;

    #[tokio::test]
    async fn resolve_group_caller_picks_unique_or_bound_workspace_and_rejects_ambiguity() {
        // 1. Unique active independent delegator resolves directly without caller.list
        let mut calls = Vec::new();
        let resolved = resolve_group_caller_id_with(
            "dev-group delegate-wait",
            "g1",
            None,
            false,
            |method, _params| {
                calls.push(method);
                async move {
                    Ok(json!({
                        "groups": [{
                            "id": "g1",
                            "workspace": "E:\\Projects\\RepoA",
                            "externalParticipants": [
                                {"callerId": "c1", "name": "Agent-RepoA", "sourceKind": "independent", "delegate": true, "revokedAt": null},
                                {"callerId": "c2", "name": "ReadOnly", "sourceKind": "independent", "delegate": false, "revokedAt": null}
                            ]
                        }]
                    }))
                }
            },
        )
        .await
        .unwrap();
        assert_eq!(resolved, "c1");
        assert_eq!(calls, vec!["group.list"]);

        // 2. Multiple delegators on a git_worktree group disambiguate via caller.list boundWorkspace vs sourceRoot
        let resolved_wt = resolve_group_caller_id_with(
            "dev-group wait",
            "g-wt",
            None,
            true,
            |method, params| async move {
                match method {
                    "group.list" if params.get("includeArchived").is_none() => {
                        Ok(json!({"groups": []}))
                    }
                    "group.list" => Ok(json!({
                        "groups": [{
                            "id": "g-wt",
                            "workspace": "E:\\Projects\\RepoA-worktrees\\slug",
                            "workspaceIsolation": {"mode": "git_worktree", "sourceRoot": "E:\\Projects\\RepoA"},
                            "externalParticipants": [
                                {"callerId": "c-other", "name": "Agent-RepoB", "sourceKind": "independent", "delegate": true, "revokedAt": null},
                                {"callerId": "c-repoa", "name": "Agent-RepoA", "sourceKind": "independent", "delegate": true, "revokedAt": null}
                            ]
                        }]
                    })),
                    "caller.list" => Ok(json!({
                        "callers": [
                            {"callerId": "c-other", "boundWorkspace": "E:\\Projects\\RepoB"},
                            {"callerId": "c-repoa", "boundWorkspace": "E:\\Projects\\RepoA"}
                        ]
                    })),
                    other => panic!("unexpected rpc {other}"),
                }
            },
        )
        .await
        .unwrap();
        assert_eq!(resolved_wt, "c-repoa");

        // 3. Ambiguous delegators with no unique boundWorkspace match fail cleanly with exit-2 Input error listing candidates
        let err = resolve_group_caller_id_with(
            "dev-group resume",
            "g-amb",
            None,
            false,
            |method, _params| async move {
                match method {
                    "group.list" => Ok(json!({
                        "groups": [{
                            "id": "g-amb",
                            "workspace": "E:\\Projects\\RepoC",
                            "externalParticipants": [
                                {"callerId": "c1", "name": "Alpha", "sourceKind": "independent", "delegate": true, "revokedAt": null},
                                {"callerId": "c2", "name": "Beta", "sourceKind": "independent", "delegate": true, "revokedAt": null}
                            ]
                        }]
                    })),
                    "caller.list" => Ok(json!({"callers": []})),
                    other => panic!("unexpected rpc {other}"),
                }
            },
        )
        .await
        .unwrap_err();
        let msg = format!("{err:?}");
        assert!(msg.contains("Alpha (c1)") && msg.contains("Beta (c2)"), "{msg}");
    }

    #[test]
    fn participant_listen_parses_takeover_flag_and_rejects_duplicate() {
        let parsed = participant::parse_listen_args(&[
            "--caller-id".into(),
            "cid-1".into(),
            "--takeover".into(),
        ])
        .unwrap();
        assert!(parsed.takeover);
        assert_eq!(parsed.to_input()["takeover"], json!(true));
        let dup = participant::parse_listen_args(&["--takeover".into(), "--takeover".into()]);
        assert!(dup.is_err());
    }
}
