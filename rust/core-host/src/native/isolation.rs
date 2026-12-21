//! Validate the physical paths before opening a writable lock or SQLite file.
//! Independent locks on two directory names do not isolate hard-linked data.
use std::{
    fs::{self, File},
    io,
    path::{Component, Path, PathBuf},
};

const STATE_FILES: &[&str] = &[
    "core.lock",
    "config.json",
    "core.heartbeat",
    "aliasagent.db",
    "aliasagent.db-shm",
    "aliasagent.db-wal",
    "aliasagent.db-journal",
    "core.desktop.json",
    "mobile-access/devices.json",
    "mobile-access/settings.json",
];
const DIRECTORIES: &[&str] = &[
    "workspace",
    "logs",
    "attachments",
    "skills",
    "spill",
    "external",
    "codex",
    "crashes",
    "backups",
    "generated-images",
    "mobile-access",
];

fn invalid(path: &Path, reason: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        format!("Invalid runtime path {}: {reason}", path.display()),
    )
}

fn existing(path: &Path) -> io::Result<Option<fs::Metadata>> {
    match path.symlink_metadata() {
        Ok(meta) => Ok(Some(meta)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(io::Error::new(
            e.kind(),
            format!("Cannot inspect {}: {e}", path.display()),
        )),
    }
}

// Resolve the first existing ancestor, including junctions. A dangling link
// is an error and must not be mistaken for a file that has yet to be created.
fn resolved(path: &Path) -> io::Result<PathBuf> {
    if !path.is_absolute() {
        return Err(invalid(path, "expected absolute path"));
    }
    for component in path.components() {
        match component {
            Component::ParentDir => return Err(invalid(path, "ambiguous parent component")),
            Component::Normal(name) if cfg!(windows) => {
                let name = name.to_string_lossy();
                if name.contains(':') || name.ends_with([' ', '.']) {
                    return Err(invalid(path, "ambiguous Windows component"));
                }
            }
            _ => {}
        }
    }
    let mut ancestor = path;
    let mut rest = vec![];
    while existing(ancestor)?.is_none() {
        rest.push(
            ancestor
                .file_name()
                .ok_or_else(|| invalid(path, "missing root"))?,
        );
        ancestor = ancestor
            .parent()
            .ok_or_else(|| invalid(path, "missing ancestor"))?;
    }
    let mut real = fs::canonicalize(ancestor).map_err(|e| {
        io::Error::new(
            e.kind(),
            format!("Cannot resolve {}: {e}", ancestor.display()),
        )
    })?;
    for name in rest.into_iter().rev() {
        real.push(name);
    }
    #[cfg(windows)]
    {
        real = PathBuf::from(real.to_string_lossy().to_lowercase());
    }
    Ok(real)
}

fn separate(root: &Path, protected: &Path) -> io::Result<()> {
    if root.starts_with(protected) || protected.starts_with(root) {
        return Err(invalid(
            root,
            &format!("overlaps protected directory {}", protected.display()),
        ));
    }
    Ok(())
}

pub(super) fn single_link(file: &File, path: &Path) -> io::Result<()> {
    #[cfg(windows)]
    let count = {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Storage::FileSystem::{
            BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
        };
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        // SAFETY: file owns the handle until the call returns and info is valid writable memory.
        if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
            return Err(io::Error::last_os_error());
        }
        info.nNumberOfLinks
    };
    #[cfg(unix)]
    let count = {
        use std::os::unix::fs::MetadataExt;
        file.metadata()?.nlink()
    };
    if count != 1 {
        return Err(invalid(path, "profile file has multiple hard links"));
    }
    Ok(())
}

fn state_file(path: &Path, isolated: bool) -> io::Result<()> {
    let Some(meta) = existing(path)? else {
        return Ok(());
    };
    if !meta.is_file() {
        return Err(invalid(path, "expected a regular file"));
    }
    if isolated {
        let mut opts = File::options();
        opts.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            opts.access_mode(0); // metadata only, including a preexisting lock file
        }
        let file = opts.open(path).map_err(|e| {
            io::Error::new(e.kind(), format!("Cannot inspect {}: {e}", path.display()))
        })?;
        single_link(&file, path)?;
    }
    Ok(())
}

pub(super) fn prepare(
    root: &Path,
    program: &Path,
    config: &Path,
    profile: &str,
    home: &Path,
) -> io::Result<()> {
    let isolated = profile != "daily";
    let r = resolved(root)?;
    let p = resolved(program)?;
    if !program.is_dir() {
        return Err(invalid(program, "missing program directory"));
    }
    separate(&r, &p)?;
    if isolated {
        let daily = resolved(&home.join(".aliasagent"))?;
        separate(&r, &daily)?;
        if profile == "test" {
            separate(&r, &resolved(&home.join(".aliasagent-dev"))?)?;
        }
        let web = resolved(&program.join("web/dist"))?;
        if !web.starts_with(&p) {
            return Err(invalid(&web, "web root outside program directory"));
        }
        separate(&web, &daily)?;
    }
    let cfg = resolved(config)?;
    if config.file_name().is_none()
        || cfg.starts_with(&p)
        || (isolated && (!cfg.starts_with(&r) || cfg == r))
    {
        return Err(invalid(
            config,
            "configuration outside allowed profile paths",
        ));
    }
    if isolated {
        for dir in DIRECTORIES {
            let entry = root.join(dir);
            let target = resolved(&entry)?;
            if target == r
                || !target.starts_with(&r)
                || (existing(&entry)?.is_some() && !entry.is_dir())
            {
                return Err(invalid(&entry, "expected a directory inside the profile"));
            }
        }
    }
    for name in STATE_FILES {
        let path = root.join(name);
        let target = resolved(&path)?;
        if !target.starts_with(&r) || target == r {
            return Err(invalid(&path, "state file outside profile"));
        }
        state_file(&path, isolated)?;
        if target == cfg && *name != "config.json" {
            return Err(invalid(
                config,
                "configuration conflicts with another state file",
            ));
        }
    }
    state_file(config, isolated)?;
    fs::create_dir_all(root)?;
    if resolved(root)? != r {
        return Err(invalid(root, "data root changed during startup"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native::{fixture, new_id};
    use serde_json::{Value, json};
    struct Scratch {
        base: PathBuf,
        home: PathBuf,
        program: PathBuf,
        root: PathBuf,
    }
    impl Scratch {
        fn new() -> Self {
            let base = std::env::temp_dir().join(format!("隔离检查 {}", new_id()));
            let home = base.join("user");
            let program = base.join("program");
            let root = base.join("test");
            fs::create_dir(&base).unwrap();
            fs::create_dir(&home).unwrap();
            fs::create_dir_all(program.join("web/dist")).unwrap();
            Self {
                base,
                home,
                program,
                root,
            }
        }
        fn check(&self, profile: &str, root: &Path) -> io::Result<()> {
            prepare(
                root,
                &self.program,
                &root.join("config.json"),
                profile,
                &self.home,
            )
        }
    }
    impl Drop for Scratch {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.base).unwrap();
        }
    }

    #[test]
    fn rc3_protected_roots_checked_before_creation_and_without_prefix_false_positives() {
        let env = Scratch::new();
        let daily = env.home.join(".aliasagent");
        let dev = env.home.join(".aliasagent-dev");
        for protected in [&daily, &dev, &env.program] {
            let candidate = protected.join("missing child");
            assert!(env.check("test", &candidate).is_err());
            assert!(!candidate.exists());
        }
        assert!(env.check("dev", &env.home).is_err());
        assert!(env.check("dev", &daily).is_err());
        env.check("dev", &dev).unwrap();
        env.check("daily", &daily).unwrap();
        env.check("test", &env.root).unwrap();
        let config = daily.join("custom.json");
        assert!(prepare(&env.root, &env.program, &config, "test", &env.home).is_err());
        assert!(
            prepare(
                &env.root,
                &env.program,
                &env.root.join("aliasagent.db"),
                "test",
                &env.home
            )
            .is_err()
        );
        prepare(
            &daily,
            &env.program,
            &env.base.join("custom.json"),
            "daily",
            &env.home,
        )
        .unwrap();
    }

    #[test]
    fn rc3_rejects_hardlinked_database_lock_wal_mobile_and_config_before_mutation() {
        let env = Scratch::new();
        env.check("test", &env.root).unwrap();
        let original = env.home.join(".aliasagent/aliasagent.db");
        fs::create_dir_all(original.parent().unwrap()).unwrap();
        fs::write(&original, b"untouched").unwrap();
        for name in STATE_FILES {
            let linked = env.root.join(name);
            fs::create_dir_all(linked.parent().unwrap()).unwrap();
            fs::hard_link(&original, &linked).unwrap();
            let e = env.check("test", &env.root).unwrap_err();
            assert!(e.to_string().contains("hard links"), "{e}");
            assert!(env.check("dev", &env.root).is_err());
            if *name == "core.lock" {
                assert!(crate::native::lock_root(&env.root, "test").is_err());
            }
            assert_eq!(fs::read(&original).unwrap(), b"untouched");
            fs::remove_file(linked).unwrap();
        }
        let custom = env.root.join("custom.json");
        fs::hard_link(&original, &custom).unwrap();
        assert!(prepare(&env.root, &env.program, &custom, "test", &env.home).is_err());
        assert_eq!(fs::read(original).unwrap(), b"untouched");
    }

    #[cfg(unix)]
    #[test]
    fn rc3_rejects_indirect_backup_path_and_dangling_sidecar() {
        use std::os::unix::fs::symlink;
        let env = Scratch::new();
        env.check("test", &env.root).unwrap();
        symlink(&env.home, env.root.join("backups")).unwrap();
        assert!(env.check("test", &env.root).is_err());
        fs::remove_file(env.root.join("backups")).unwrap();
        symlink(
            env.home.join("not-found"),
            env.root.join("aliasagent.db-wal"),
        )
        .unwrap();
        assert!(env.check("test", &env.root).is_err());
    }

    #[tokio::test]
    async fn rc3_oversize_reply_preserves_request_id_and_keeps_peer_available() {
        let env = Scratch::new();
        let (core, mut receiver) = fixture::with_pipe(&env.root);
        let request = json!("请求-91");
        let accepted = json!({"jsonrpc":"2.0","id":92,"result":{"ok":true}});
        let big = json!({"jsonrpc":"2.0","id":request,"result":"大".repeat(100)});
        core.reply_bounded(7, &request, &big.to_string(), 200);
        core.reply(7, &json!(92), &accepted.to_string(),false).await;
        let mut next = || {
            let v: Value = serde_json::from_slice(&receiver.try_recv().unwrap()).unwrap();
            assert_eq!(v["kind"], "text");
            assert_eq!(v["id"], 7);
            serde_json::from_str::<Value>(v["text"].as_str().unwrap()).unwrap()
        };
        let first = next();
        assert_eq!(first["id"], request);
        assert_eq!(first["error"]["code"], -32603);
        assert_eq!(first["error"]["data"]["reason"], "response_too_large");
        assert_eq!(first["error"]["data"]["maxBytes"], 200);
        assert_eq!(next(), accepted);
        assert!(!core.failing.load(std::sync::atomic::Ordering::Acquire));
    }
}
