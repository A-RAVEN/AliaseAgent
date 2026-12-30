//! Single source of truth for the five-layer system prompt (L0 → L4).
//!
//! L0 global file (`{dataRoot}/AGENTS.md`) → L1 workspace project files (Git
//! root down to the workspace, `AGENTS.md` first with a per-directory
//! `CLAUDE.md` fallback) → L2 group shared database fragments → L3 the
//! instance template/member snapshot, group notes, private notes and append →
//! L4 runtime protocol. `prompts::bind` only freezes L3; every caller that
//! renders a system prompt, a preview or a diagnostic goes through this module.
use super::*;
use std::fs;
use std::path::{Path, PathBuf};

pub(crate) const L0: &str = "L0";
pub(crate) const L1: &str = "L1";
pub(crate) const L2: &str = "L2";
pub(crate) const L3: &str = "L3";
pub(crate) const L4: &str = "L4";

pub(crate) const GLOBAL_FILE: &str = "global_file";
pub(crate) const WORKSPACE_FILE: &str = "workspace_file";
pub(crate) const GROUP_FRAGMENT: &str = "group_fragment";
pub(crate) const RUNTIME: &str = "runtime";

/// Sources that never belong to the immutable L3 instance snapshot.
pub(crate) const NON_L3: [&str; 4] = [GLOBAL_FILE, WORKSPACE_FILE, GROUP_FRAGMENT, RUNTIME];

const LOADED: &str = "loaded";
const TRUNCATED: &str = "truncated";
const SKIPPED: &str = "skipped";

/// L0 and L1 together never take more than this share of the model window.
/// The budget is derived from the window, never from a fixed token constant.
const WINDOW_SHARE: f64 = 0.10;

/// One ordered layer contribution, rendered once and described in metadata.
#[derive(Clone)]
pub(crate) struct Part {
    pub layer: &'static str,
    pub source: &'static str,
    pub status: &'static str,
    pub reason: Option<&'static str>,
    pub path: Option<String>,
    /// `(scene_id, item_id, revision, name)` for a bound database fragment.
    pub scene: Option<(String, String, i64, String)>,
    pub text: String,
}

impl Part {
    pub(crate) fn loaded(layer: &'static str, source: &'static str, text: impl Into<String>) -> Self {
        Self {
            layer,
            source,
            status: LOADED,
            reason: None,
            path: None,
            scene: None,
            text: text.into(),
        }
    }
    pub(crate) fn skipped(layer: &'static str, source: &'static str, reason: &'static str) -> Self {
        Self {
            layer,
            source,
            status: SKIPPED,
            reason: Some(reason),
            path: None,
            scene: None,
            text: String::new(),
        }
    }
    pub(crate) fn entry(&self) -> Value {
        let mut value = json!({
            "layer": self.layer,
            "source": self.source,
            "status": self.status,
            "sha256": format!("{:x}", Sha256::digest(self.text.as_bytes())),
            "tokens": if self.text.is_empty() { 0 } else { fold::tokens(&self.text) },
            "chars": self.text.chars().count(),
            "text": self.text,
        });
        if let Some(reason) = self.reason {
            value["reason"] = json!(reason);
        }
        if let Some(path) = &self.path {
            value["path"] = json!(path);
        }
        if let Some((scene, id, revision, name)) = &self.scene {
            value["sceneId"] = json!(scene);
            value["id"] = json!(id);
            value["revision"] = json!(revision);
            value["name"] = json!(name);
        }
        value
    }
}

/// Ordered metadata, rendered sections and the deterministic prefix digest.
#[derive(Clone, Default)]
pub(crate) struct Layers {
    pub entries: Vec<Value>,
    pub sections: Vec<String>,
    pub hash: String,
}

pub(crate) fn assemble(parts: &[Part]) -> Layers {
    let mut entries = Vec::with_capacity(parts.len());
    let mut sections = Vec::new();
    for part in parts {
        entries.push(part.entry());
        if !part.text.trim().is_empty() {
            sections.push(part.text.clone());
        }
    }
    // Only the ordered layer contributions decide the digest, so a skipped
    // entry that injects nothing never looks like a prefix change.
    let hash = digest(&json!(parts
        .iter()
        .map(|p| json!([p.layer, p.source, p.status, p.reason, p.path, p.scene, p.text]))
        .collect::<Vec<_>>()));
    Layers {
        entries,
        sections,
        hash,
    }
}

/// Everything the file layers need to resolve their allowed roots and budget.
pub(crate) struct Scope<'a> {
    pub data_root: &'a Path,
    pub workspace: Option<&'a Path>,
    pub external: bool,
    pub load_workspace: bool,
    pub window: i64,
}

/// `budget = floor(window * 10%)`, at least one token. An unknown window
/// (`window <= 0`, e.g. an external harness without a catalog) imposes no cap.
pub(crate) fn file_budget(window: i64) -> i64 {
    if window > 0 {
        ((window as f64) * WINDOW_SHARE).floor().max(1.0) as i64
    } else {
        i64::MAX
    }
}

pub(crate) fn file_parts(scope: &Scope<'_>) -> Vec<Part> {
    let mut used = 0i64;
    let budget = file_budget(scope.window);
    let mut parts = vec![file_part(
        L0,
        GLOBAL_FILE,
        "全局规则",
        scope.data_root,
        &scope.data_root.join("AGENTS.md"),
        &mut used,
        budget,
    )];
    parts.extend(workspace_parts(scope, &mut used, budget));
    parts
}

fn workspace_parts(scope: &Scope<'_>, used: &mut i64, budget: i64) -> Vec<Part> {
    if scope.external {
        return vec![Part::skipped(
            L1,
            WORKSPACE_FILE,
            "external_harness_native_discovery",
        )];
    }
    if !scope.load_workspace {
        return vec![Part::skipped(
            L1,
            WORKSPACE_FILE,
            "workspace_instructions_disabled",
        )];
    }
    let Some(workspace) = scope.workspace else {
        return vec![Part::skipped(L1, WORKSPACE_FILE, "workspace_unavailable")];
    };
    let Ok(workspace) = fs::canonicalize(workspace) else {
        return vec![Part::skipped(L1, WORKSPACE_FILE, "workspace_unavailable")];
    };
    // A Git repository (directory or worktree/submodule file) bounds the walk:
    // load from the repository root down to the workspace, outermost first.
    let root = repo_root(&workspace);
    let allowed = root.clone().unwrap_or_else(|| workspace.clone());
    let directories = match &root {
        Some(root) => {
            let mut chain = Vec::new();
            let mut cursor = workspace.clone();
            loop {
                chain.push(cursor.clone());
                if &cursor == root {
                    break;
                }
                match cursor.parent() {
                    Some(parent) => cursor = parent.to_path_buf(),
                    None => break,
                }
            }
            chain.reverse();
            chain
        }
        None => vec![workspace.clone()],
    };
    let mut parts = Vec::new();
    let mut hit = false;
    for directory in directories {
        // Same level: `AGENTS.md` wins, `CLAUDE.md` is only the fallback.
        let agents = directory.join("AGENTS.md");
        let claude = directory.join("CLAUDE.md");
        let candidate = if present(&agents) {
            agents
        } else if present(&claude) {
            claude
        } else {
            continue;
        };
        hit = true;
        parts.push(file_part(
            L1,
            WORKSPACE_FILE,
            "项目规则",
            &allowed,
            &candidate,
            used,
            budget,
        ));
    }
    if !hit {
        parts.push(Part::skipped(L1, WORKSPACE_FILE, "not_found"));
    }
    parts
}

/// `symlink_metadata` so a broken link is still reported instead of hidden.
fn present(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

fn repo_root(workspace: &Path) -> Option<PathBuf> {
    let mut cursor = Some(workspace.to_path_buf());
    while let Some(directory) = cursor {
        if present(&directory.join(".git")) {
            return Some(directory);
        }
        cursor = directory.parent().map(Path::to_path_buf);
    }
    None
}

fn file_part(
    layer: &'static str,
    source: &'static str,
    title: &str,
    root: &Path,
    candidate: &Path,
    used: &mut i64,
    budget: i64,
) -> Part {
    let display = plain(candidate).to_string_lossy().into_owned();
    let skip = |reason: &'static str| Part {
        layer,
        source,
        status: SKIPPED,
        reason: Some(reason),
        path: Some(display.clone()),
        scene: None,
        text: String::new(),
    };
    let Ok(root) = fs::canonicalize(root) else {
        return skip("root_unavailable");
    };
    let canonical = match fs::canonicalize(candidate) {
        Ok(path) => path,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return match fs::symlink_metadata(candidate) {
                Ok(_) => skip("unreadable"),
                Err(_) => skip("not_found"),
            };
        }
        Err(_) => return skip("unreadable"),
    };
    // Symbolic links may not escape the allowed root, at any path component.
    if !within(&root, &canonical) {
        return skip("outside_allowed_root");
    }
    if !canonical.is_file() {
        return skip("not_a_file");
    }
    let Ok(bytes) = fs::read(&canonical) else {
        return skip("unreadable");
    };
    let Ok(raw) = String::from_utf8(bytes) else {
        return skip("not_utf8");
    };
    let body = raw.strip_prefix('\u{feff}').unwrap_or(&raw);
    if body.trim().is_empty() {
        return skip("empty");
    }
    let name = candidate
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| display.clone());
    let header = format!("[{title} · {name}]");
    let cost = fold::tokens(body);
    let left = budget.saturating_sub(*used);
    if cost <= left {
        *used += cost;
        return Part {
            layer,
            source,
            status: LOADED,
            reason: None,
            path: Some(display),
            scene: None,
            text: format!("{header}\n{body}"),
        };
    }
    if left <= 0 {
        return skip("window_budget_exceeded");
    }
    // Keep the head on a UTF-8 character boundary and point at the full file.
    let cut = truncate_units(body, (left as i128 * 4).min(usize::MAX as i128) as usize);
    *used = budget;
    Part {
        layer,
        source,
        status: TRUNCATED,
        reason: Some("window_budget_exceeded"),
        path: Some(display.clone()),
        scene: None,
        text: format!(
            "{header}\n{cut}\n[规则文件已按窗口比例截断，完整内容位于 {display}，需要时可用 read_file 查看]"
        ),
    }
}

/// Longest head whose UTF-16 length (the estimator's unit) fits `units`.
fn truncate_units(text: &str, units: usize) -> &str {
    let mut consumed = 0usize;
    let mut end = 0usize;
    for (index, ch) in text.char_indices() {
        let width = ch.len_utf16();
        if consumed + width > units {
            break;
        }
        consumed += width;
        end = index + ch.len_utf8();
    }
    &text[..end]
}

/// L2: ordered group-level shared fragments, tolerating rows that became
/// unavailable after binding instead of failing the whole load.
pub(crate) fn group_fragment_parts(db: &Connection, session: &str) -> Vec<Part> {
    let mut parts = Vec::new();
    let Ok(mut query) = db.prepare(
        "SELECT g.scene_id,g.item_id,g.revision,i.kind,i.archived,r.content_json
         FROM prompt_group_fragments g
         LEFT JOIN prompt_items i ON i.id=g.item_id
         LEFT JOIN prompt_revisions r ON r.item_id=g.item_id AND r.revision=g.revision
         WHERE g.session_id=?1 ORDER BY g.position",
    ) else {
        return parts;
    };
    let Ok(rows) = query.query_map([session], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, i64>(2)?,
            r.get::<_, Option<String>>(3)?,
            r.get::<_, Option<bool>>(4)?,
            r.get::<_, Option<String>>(5)?,
        ))
    }) else {
        return parts;
    };
    for row in rows.flatten() {
        let (scene, item, revision, kind, archived, content) = row;
        let unavailable = |reason: &'static str| Part {
            layer: L2,
            source: GROUP_FRAGMENT,
            status: SKIPPED,
            reason: Some(reason),
            path: None,
            scene: Some((scene.clone(), item.clone(), revision, String::new())),
            text: String::new(),
        };
        if kind.as_deref() != Some("fragment") || archived != Some(false) {
            parts.push(unavailable("unavailable"));
            continue;
        }
        let Ok(document) = serde_json::from_str::<Value>(content.as_deref().unwrap_or("")) else {
            parts.push(unavailable("unavailable"));
            continue;
        };
        let name = document["name"].as_str().unwrap_or_default().trim().to_owned();
        let body = document["body"].as_str().unwrap_or_default();
        if body.trim().is_empty() {
            parts.push(unavailable("empty"));
            continue;
        }
        let name = if name.is_empty() { item.clone() } else { name };
        parts.push(Part {
            layer: L2,
            source: GROUP_FRAGMENT,
            status: LOADED,
            reason: None,
            path: None,
            scene: Some((scene, item, revision, name.clone())),
            text: format!("[群共享片段 · {name} v{revision}]\n{body}"),
        });
    }
    parts
}

/// Windows canonical paths carry a verbatim prefix (`\\?\C:\…`,
/// `\\?\UNC\server\share\…`). Strip it so stored, displayed and compared paths
/// all read the same way.
pub(crate) fn plain(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    if !cfg!(windows) {
        return PathBuf::from(text.as_ref());
    }
    if let Some(share) = text.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{share}"));
    }
    PathBuf::from(text.strip_prefix(r"\\?\").unwrap_or(&text))
}

fn components(path: &Path) -> Vec<String> {
    plain(path)
        .to_string_lossy()
        .split(['\\', '/'])
        .filter(|part| !part.is_empty() && *part != ".")
        .map(|part| if cfg!(windows) { part.to_lowercase() } else { part.to_owned() })
        .collect()
}

/// Component-level, case-insensitive containment: `Repo2` never matches `Repo`.
pub(crate) fn within(root: &Path, path: &Path) -> bool {
    let root = components(root);
    let path = components(path);
    !root.is_empty() && path.len() >= root.len() && path[..root.len()] == root[..]
}

/// `group.view` only reports layer metadata: the body text and the host path
/// never travel with it, and `path` is reduced to the file name on every
/// platform so a local and a paired device see the same shape.
pub(crate) fn summary_layers(entries: &mut [Value]) {
    for entry in entries.iter_mut() {
        if let Some(object) = entry.as_object_mut() {
            object.remove("text");
        }
        if let Some(path) = entry["path"].as_str().map(str::to_owned) {
            let name = Path::new(&path)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned());
            match name {
                Some(name) => entry["path"] = json!(name),
                None => {
                    if let Some(object) = entry.as_object_mut() {
                        object.remove("path");
                    }
                }
            }
        }
    }
}

/// Paired devices only ever see relative names: the metadata path, every
/// absolute path inside the truncation hint, and the L4 workspace directory
/// line are reduced to a directory/file name without exposing host paths.
pub(crate) fn redact_layers(entries: &mut [Value]) {
    for entry in entries.iter_mut() {
        if let Some(path) = entry["path"]
            .as_str()
            .filter(|value| Path::new(value).is_absolute())
            .map(str::to_owned)
        {
            let name = Path::new(&path)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            if let Some(text) = entry["text"].as_str() {
                entry["text"] = json!(text.replace(&path, &name));
            }
            entry["path"] = json!(name);
        }
        if let Some(text) = entry["text"].as_str()
            && let Some(raw) = text.strip_prefix("当前工作目录：")
            && Path::new(raw.trim()).is_absolute()
        {
            let label = Path::new(raw.trim())
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| "工作区".into());
            entry["text"] = json!(format!("当前工作目录：{label}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("aliasagent-layers-{name}-{}", new_id()));
        fs::create_dir_all(&root).unwrap();
        root
    }

    #[test]
    fn repo_root_to_workspace_order_prefers_agents_and_falls_back_to_claude() {
        let root = temp("order");
        fs::create_dir_all(root.join(".git")).unwrap();
        fs::write(root.join("AGENTS.md"), "仓库规则").unwrap();
        fs::write(root.join("CLAUDE.md"), "仓库备用").unwrap();
        let sub = root.join("sub");
        fs::create_dir_all(&sub).unwrap();
        fs::write(sub.join("CLAUDE.md"), "子目录备用").unwrap();
        let scope = Scope {
            data_root: &root.join("data"),
            workspace: Some(&sub),
            external: false,
            load_workspace: true,
            window: 0,
        };
        let parts = file_parts(&scope);
        let texts: Vec<_> = parts
            .iter()
            .filter(|p| !p.text.is_empty())
            .map(|p| p.text.clone())
            .collect();
        assert_eq!(texts.len(), 2, "{texts:?}");
        assert!(texts[0].starts_with("[项目规则 · AGENTS.md]\n仓库规则"), "{texts:?}");
        assert_eq!(texts[1], "[项目规则 · CLAUDE.md]\n子目录备用");
        // A same-level AGENTS.md always wins over CLAUDE.md.
        fs::write(sub.join("AGENTS.md"), "子目录优先").unwrap();
        let parts = file_parts(&scope);
        assert!(parts.iter().any(|p| p.text == "[项目规则 · AGENTS.md]\n子目录优先"));
        assert!(!parts.iter().any(|p| p.text.contains("子目录备用")));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn global_layer_loads_inside_data_root_and_reports_missing_files() {
        let root = temp("global");
        fs::write(root.join("AGENTS.md"), "全局规则").unwrap();
        let workspace = root.join("workspace");
        fs::create_dir_all(&workspace).unwrap();
        let scope = Scope {
            data_root: &root,
            workspace: Some(&workspace),
            external: false,
            load_workspace: true,
            window: 0,
        };
        let parts = file_parts(&scope);
        assert_eq!(parts[0].layer, L0);
        assert_eq!(parts[0].status, "loaded");
        assert_eq!(parts[0].text, "[全局规则 · AGENTS.md]\n全局规则");
        assert_eq!(parts[1].status, "skipped");
        assert_eq!(parts[1].reason, Some("not_found"));
        fs::remove_file(root.join("AGENTS.md")).unwrap();
        let parts = file_parts(&scope);
        assert_eq!(parts[0].status, "skipped");
        assert_eq!(parts[0].reason, Some("not_found"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn external_harness_and_switch_skip_l1_without_touching_l0() {
        let root = temp("external");
        fs::write(root.join("AGENTS.md"), "全局规则").unwrap();
        let workspace = root.join("workspace");
        fs::create_dir_all(&workspace).unwrap();
        fs::write(workspace.join("AGENTS.md"), "项目规则").unwrap();
        let external = Scope {
            data_root: &root,
            workspace: Some(&workspace),
            external: true,
            load_workspace: true,
            window: 0,
        };
        let parts = file_parts(&external);
        assert_eq!(parts[0].status, "loaded");
        assert_eq!(parts[1].status, "skipped");
        assert_eq!(parts[1].reason, Some("external_harness_native_discovery"));
        let off = Scope {
            data_root: &root,
            workspace: Some(&workspace),
            external: false,
            load_workspace: false,
            window: 0,
        };
        let parts = file_parts(&off);
        assert_eq!(parts[1].reason, Some("workspace_instructions_disabled"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn symlink_escape_and_verbatim_prefix_are_rejected_by_component() {
        let root = temp("escape");
        let outside = temp("outside");
        fs::write(outside.join("AGENTS.md"), "越界规则").unwrap();
        let data = root.join("data");
        let workspace = root.join("workspace");
        fs::create_dir_all(&data).unwrap();
        fs::create_dir_all(&workspace).unwrap();
        let link = workspace.join("AGENTS.md");
        #[cfg(windows)]
        std::os::windows::fs::symlink_file(outside.join("AGENTS.md"), &link).ok();
        #[cfg(unix)]
        std::os::unix::fs::symlink(outside.join("AGENTS.md"), &link).ok();
        if present(&link) {
            let scope = Scope {
                data_root: &data,
                workspace: Some(&workspace),
                external: false,
                load_workspace: true,
                window: 0,
            };
            let parts = file_parts(&scope);
            assert_eq!(parts[1].status, "skipped");
            assert_eq!(parts[1].reason, Some("outside_allowed_root"));
        }
        // Component comparison never matches a prefix-sharing sibling.
        assert!(within(Path::new(r"C:\work\Repo"), Path::new(r"C:\work\Repo\a.md")));
        assert!(!within(Path::new(r"C:\work\Repo"), Path::new(r"C:\work\Repo2\a.md")));
        assert!(!within(Path::new(r"C:\work\Repo"), Path::new(r"C:\work\..\other\a.md")));
        assert_eq!(plain(Path::new(r"\\?\C:\work\Repo")).to_string_lossy(), if cfg!(windows) { r"C:\work\Repo" } else { r"\\?\C:\work\Repo" });
        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&outside);
    }

    #[test]
    fn window_share_budget_truncates_on_a_character_boundary_with_a_file_hint() {
        let root = temp("budget");
        let data = root.join("data");
        let workspace = root.join("workspace");
        fs::create_dir_all(&data).unwrap();
        fs::create_dir_all(&workspace).unwrap();
        fs::write(data.join("AGENTS.md"), "😀".repeat(200)).unwrap();
        // window 100 → budget 10 tokens → 40 UTF-16 units → 20 emoji.
        assert_eq!(file_budget(100), 10);
        assert_eq!(file_budget(0), i64::MAX);
        let scope = Scope {
            data_root: &data,
            workspace: Some(&workspace),
            external: false,
            load_workspace: true,
            window: 100,
        };
        let parts = file_parts(&scope);
        assert_eq!(parts[0].status, "truncated");
        assert_eq!(parts[0].reason, Some("window_budget_exceeded"));
        assert!(parts[0].text.starts_with("[全局规则 · AGENTS.md]\n"));
        assert!(parts[0].text.contains("规则文件已按窗口比例截断"));
        assert!(parts[0].text.contains("AGENTS.md，需要时可用 read_file 查看"));
        let head = parts[0].text.split('\n').nth(1).unwrap();
        assert_eq!(head.chars().count(), 20);
        assert!(fold::tokens(head) <= 10);
        // A second file after the exhausted budget is skipped, never injected.
        fs::write(workspace.join("AGENTS.md"), "项目规则").unwrap();
        let parts = file_parts(&scope);
        assert_eq!(parts[1].status, "skipped");
        assert_eq!(parts[1].reason, Some("window_budget_exceeded"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn unreadable_or_non_utf8_files_are_skipped_never_an_error() {
        let root = temp("binary");
        let data = root.join("data");
        let workspace = root.join("workspace");
        fs::create_dir_all(&data).unwrap();
        fs::create_dir_all(&workspace).unwrap();
        fs::write(data.join("AGENTS.md"), [0xff, 0xfe, 0xfd]).unwrap();
        let scope = Scope {
            data_root: &data,
            workspace: Some(&workspace),
            external: false,
            load_workspace: true,
            window: 0,
        };
        let parts = file_parts(&scope);
        assert_eq!(parts[0].status, "skipped");
        assert_eq!(parts[0].reason, Some("not_utf8"));
        // A directory named AGENTS.md is not a rule file either.
        fs::remove_file(data.join("AGENTS.md")).unwrap();
        fs::create_dir_all(data.join("AGENTS.md")).unwrap();
        let parts = file_parts(&scope);
        assert_eq!(parts[0].status, "skipped");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn mobile_redaction_removes_absolute_paths_from_metadata_and_hint_text() {
        let mut entries = vec![json!({
            "layer": "L0", "source": "global_file", "status": "truncated",
            "path": r"C:\Users\demo\.aliasagent-dev\AGENTS.md",
            "text": r"[全局规则 · AGENTS.md]\nhead\n[规则文件已按窗口比例截断，完整内容位于 C:\Users\demo\.aliasagent-dev\AGENTS.md，需要时可用 read_file 查看]",
        })];
        redact_layers(&mut entries);
        assert_eq!(entries[0]["path"], "AGENTS.md");
        assert!(!entries[0]["text"].as_str().unwrap().contains("C:\\Users"));
        assert!(entries[0]["text"].as_str().unwrap().contains("位于 AGENTS.md"));
    }

    #[test]
    fn assemble_orders_sections_and_ignores_skipped_entries() {
        let parts = vec![
            Part::loaded(L0, GLOBAL_FILE, "01"),
            Part::skipped(L1, WORKSPACE_FILE, "not_found"),
            Part::loaded(L2, GROUP_FRAGMENT, "02"),
        ];
        let layers = assemble(&parts);
        assert_eq!(layers.sections, vec!["01".to_owned(), "02".to_owned()]);
        assert_eq!(layers.entries.len(), 3);
        assert_eq!(layers.entries[1]["status"], "skipped");
        assert_eq!(layers.hash.len(), 64);
        let empty = assemble(&[Part::skipped(L1, WORKSPACE_FILE, "not_found")]);
        assert!(empty.sections.is_empty());
        assert_ne!(empty.hash, layers.hash);
    }
}
