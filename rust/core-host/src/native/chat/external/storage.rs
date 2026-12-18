//! Codex writes rollouts under CODEX_HOME even with a separate SQLite home.
use super::*;
use std::{fs, io, path::Path};

pub(super) fn child(base: &Path, name: &str) -> Result<PathBuf, RpcError> {
    if name.is_empty()
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    {
        return Err(invalid("Codex 存储标识无效"));
    }
    let path = base.join(name);
    match fs::create_dir(&path) {
        Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e.into()),
        _ => {}
    }
    if !path.is_dir()
        || path.canonicalize()? != base.canonicalize()?.join(name)
        || redirected(&path)?
    {
        return Err(invalid("Codex 存储目录被重定向"));
    }
    Ok(path)
}

pub(super) fn redirected(path: &Path) -> io::Result<bool> {
    let m = path.symlink_metadata()?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        Ok(m.file_attributes() & 0x400 != 0)
    }
    #[cfg(not(windows))]
    {
        Ok(m.is_symlink())
    }
}

pub(super) fn member(root: &Path, key: &str) -> Result<PathBuf, RpcError> {
    child(&child(root, "external")?, key)
}

pub(super) fn layout(core: &Core, key: Option<&str>) -> Result<(PathBuf, PathBuf), RpcError> {
    let folder = key.map(|k| member(&core.root, k)).transpose()?;
    let home = match folder.as_ref() {
        Some(dir) if core.profile == "test" => dir.clone(),
        _ => child(&core.root, "codex")?,
    };
    let state = match folder {
        Some(dir) if core.profile == "test" => dir,
        Some(dir) => child(&dir, "codex-state")?,
        None => child(&home, "catalog")?,
    };
    for path in [&home, &state] {
        for item in fs::read_dir(path)? {
            let item = item?;
            if redirected(&item.path())? {
                return Err(invalid("Codex 存储包含重定向路径"));
            }
            if item.file_type()?.is_file()
                && (item.file_name().to_string_lossy().contains(".sqlite")
                    || matches!(
                        item.file_name().to_str(),
                        Some("auth.json" | "config.toml" | "models_cache.json")
                    ))
            {
                let path = item.path();
                crate::native::isolation::single_link(&fs::File::open(&path)?, &path)?;
            }
        }
    }
    Ok((home, state))
}
