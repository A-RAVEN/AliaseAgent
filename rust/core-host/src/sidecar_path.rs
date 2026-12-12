//! Resolve development DLLs once per launch. Release layouts never consult a checkout.
use std::{
    fs, io,
    path::{Path, PathBuf},
};

pub fn resolve(root: &Path) -> io::Result<PathBuf> {
    if root.join("release-manifest.json").try_exists()?
        || !root.join("rust/core-host/Cargo.toml").is_file()
    {
        return Ok(root.join("native/sidecar.dll"));
    }
    let base = root.join("build/dev-native");
    let pointer = base.join("current.txt");
    let version = fs::read_to_string(&pointer).map_err(|err| {
        io::Error::new(
            err.kind(),
            format!(
                "{}: {err}; run scripts/rebuild_sidecar.ps1",
                pointer.display()
            ),
        )
    })?;
    let version = version.trim();
    if version.len() != 64 || !version.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("Invalid sidecar version: {}", pointer.display()),
        ));
    }
    let library = base.join(version).join("sidecar.dll");
    let resolved = library
        .canonicalize()
        .map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", library.display())))?;
    if !resolved.starts_with(root.canonicalize()?.join("build/dev-native").join(version)) {
        return Err(io::Error::other(
            "Development sidecar must stay in its version directory",
        ));
    }
    Ok(resolved)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn development_pointer_is_checked_and_cannot_override_a_release() {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let base = root.join("build/dev-native");
        let version = "a".repeat(64);
        fs::create_dir_all(base.join(&version)).unwrap();
        fs::create_dir_all(root.join("rust/core-host")).unwrap();
        fs::write(root.join("rust/core-host/Cargo.toml"), "").unwrap();
        assert!(resolve(&root).is_err());
        fs::write(base.join("current.txt"), "../../native").unwrap();
        assert!(resolve(&root).is_err());
        fs::write(base.join("current.txt"), &version).unwrap();
        assert!(resolve(&root).is_err());
        let dll = base.join(&version).join("sidecar.dll");
        fs::write(&dll, []).unwrap();
        assert_eq!(resolve(&root).unwrap(), dll.canonicalize().unwrap());
        fs::write(root.join("release-manifest.json"), "{}").unwrap();
        assert_eq!(resolve(&root).unwrap(), root.join("native/sidecar.dll"));
        fs::remove_dir_all(root).unwrap();
    }
}
