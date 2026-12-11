use axum::{
    body::Body,
    extract::Request,
    http::{Method, StatusCode, header},
    response::Response,
};
use futures_util::stream;
use percent_encoding::percent_decode_str;
use std::{
    fs::{self, File},
    io,
    path::{Path, PathBuf},
};
use tokio::io::AsyncReadExt;

const CHUNK: usize = 64 * 1024;

struct Asset {
    file: File,
    mime: &'static str,
    length: u64,
}

type Failure = (StatusCode, &'static str);
const FORBIDDEN: Failure = (StatusCode::FORBIDDEN, "拒绝访问 web 根之外的文件");
const MISSING: Failure = (StatusCode::NOT_FOUND, "静态文件不存在");
const NO_ROOT: Failure = (
    StatusCode::SERVICE_UNAVAILABLE,
    "web 客户端产物不存在，请先构建 web 界面",
);

pub async fn serve(root: Option<PathBuf>, request: Request) -> Response {
    let head = request.method() == Method::HEAD;
    if !head && request.method() != Method::GET {
        return failure(
            (StatusCode::METHOD_NOT_ALLOWED, "静态文件仅支持 GET 或 HEAD"),
            false,
        );
    }
    let path = request.uri().path().to_owned();
    let asset = tokio::task::spawn_blocking(move || open_asset(root.as_deref(), &path)).await;
    let asset = match asset {
        Ok(Ok(asset)) => asset,
        Ok(Err(error)) => return failure(error, head),
        Err(_) => {
            return failure(
                (StatusCode::INTERNAL_SERVER_ERROR, "无法读取静态文件"),
                head,
            );
        }
    };
    let body = if head {
        Body::empty()
    } else {
        let file = tokio::fs::File::from_std(asset.file);
        Body::from_stream(stream::try_unfold(file, |mut file| async move {
            let mut bytes = vec![0; CHUNK];
            let n = file.read(&mut bytes).await?;
            bytes.truncate(n);
            Ok::<_, io::Error>((n != 0).then_some((bytes, file)))
        }))
    };
    Response::builder()
        .header(header::CONTENT_TYPE, asset.mime)
        .header(header::CACHE_CONTROL, "no-store")
        .header(header::CONTENT_LENGTH, asset.length)
        .body(body)
        .expect("static asset headers are valid")
}

fn failure((status, message): Failure, head: bool) -> Response {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .body(if head {
            Body::empty()
        } else {
            Body::from(message)
        })
        .expect("static error headers are valid")
}

fn relative_path(url_path: &str) -> Result<PathBuf, Failure> {
    let mut path = PathBuf::new();
    for segment in url_path.split('/').filter(|s| !s.is_empty()) {
        let segment = percent_decode_str(segment)
            .decode_utf8()
            .map_err(|_| FORBIDDEN)?;
        if segment == "." {
            continue;
        }
        if segment.ends_with(['.', ' '])
            || segment.contains(['/', '\\', ':', '\0'])
            || segment.chars().any(char::is_control)
            || reserved_name(&segment)
        {
            return Err(FORBIDDEN);
        }
        path.push(&*segment);
    }
    if path.as_os_str().is_empty() {
        path.push("index.html");
    }
    Ok(path)
}

fn reserved_name(segment: &str) -> bool {
    let stem = segment
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end_matches(' ')
        .to_ascii_uppercase();
    if matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) {
        return true;
    }
    let port = stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"));
    matches!(
        port,
        Some("0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³")
    )
}

fn open_asset(root: Option<&Path>, url_path: &str) -> Result<Asset, Failure> {
    let root = fs::canonicalize(root.ok_or(NO_ROOT)?).map_err(|_| NO_ROOT)?;
    if !root.is_dir() {
        return Err(NO_ROOT);
    }
    let relative = relative_path(url_path)?;
    match open_file(&root, &relative) {
        Err(MISSING) if relative.extension().is_none() => open_file(&root, Path::new("index.html")),
        result => result,
    }
}

fn file_error(err: io::Error) -> Failure {
    if err.kind() == io::ErrorKind::NotFound {
        MISSING
    } else {
        FORBIDDEN
    }
}

fn open_file(root: &Path, relative: &Path) -> Result<Asset, Failure> {
    let resolved = fs::canonicalize(root.join(relative)).map_err(file_error)?;
    if !resolved.starts_with(root) {
        return Err(FORBIDDEN);
    }
    if !resolved.is_file() {
        return Err(MISSING);
    }
    let file = File::open(&resolved).map_err(file_error)?;
    #[cfg(windows)]
    if !opened_path(&file).map_err(file_error)?.starts_with(root) {
        return Err(FORBIDDEN);
    }
    let info = file.metadata().map_err(file_error)?;
    if !info.is_file() {
        return Err(MISSING);
    }
    Ok(Asset {
        file,
        mime: content_type(relative),
        length: info.len(),
    })
}

#[cfg(windows)]
fn opened_path(file: &File) -> io::Result<PathBuf> {
    use std::{
        ffi::OsString,
        os::windows::{ffi::OsStringExt, io::AsRawHandle},
    };
    use windows_sys::Win32::Storage::FileSystem::GetFinalPathNameByHandleW;
    // Recheck the open handle so replacing a junction after canonicalization
    // cannot switch the bytes subsequently served to the client.
    let mut utf16 = vec![0u16; 260];
    loop {
        // SAFETY: the live File owns the handle; the buffer is writable for the stated length.
        let used = unsafe {
            GetFinalPathNameByHandleW(
                file.as_raw_handle(),
                utf16.as_mut_ptr(),
                utf16.len() as u32,
                0,
            )
        };
        if used == 0 {
            return Err(io::Error::last_os_error());
        }
        if (used as usize) < utf16.len() {
            return Ok(PathBuf::from(OsString::from_wide(&utf16[..used as usize])));
        }
        utf16.resize(used as usize + 1, 0);
    }
}

fn content_type(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" | "map" => "application/json; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "woff2" => "font/woff2",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn fixture() -> PathBuf {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("aliasagent-static-{}-{stamp}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        dir
    }

    #[test]
    fn serves_named_unicode_assets_and_only_falls_back_for_client_routes() {
        let root = fixture();
        fs::write(root.join("脚本.js"), "const ready = true;").unwrap();
        fs::write(root.join("index.html"), "<title>AliasAgent</title>").unwrap();
        let script = open_asset(Some(&root), "/%E8%84%9A%E6%9C%AC.js").unwrap();
        assert_eq!(script.mime, "text/javascript; charset=utf-8");
        assert_eq!(script.length, 19);
        drop(script);
        assert_eq!(
            open_asset(Some(&root), "/groups/alpha").unwrap().mime,
            "text/html; charset=utf-8"
        );
        assert!(matches!(
            open_asset(Some(&root), "/missing.css"),
            Err(MISSING)
        ));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn accepts_ordinary_windows_names_and_rejects_ambiguous_resource_names() {
        assert!(relative_path("/assets/compare.js").is_ok());
        for name in [
            "/a%2Fb",
            "/a%5Cb",
            "/C%3A/x",
            "/NUL.css",
            "/com1.txt",
            "/name.",
            "/a%00",
        ] {
            assert!(matches!(relative_path(name), Err(FORBIDDEN)));
        }
    }

    #[cfg(windows)]
    #[test]
    fn rejects_files_reached_via_an_outside_junction() {
        use std::os::windows::process::CommandExt;
        let fixture = fixture();
        let root = fixture.join("web");
        let outside = fixture.join("other");
        let link = root.join("linked");
        fs::create_dir(&root).unwrap();
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("example.txt"), "outside fixture").unwrap();
        let status = std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command",
                "New-Item -ErrorAction Stop -ItemType Junction -Path $env:AA_FIXTURE_LINK -Target $env:AA_FIXTURE_TARGET | Out-Null"])
            .env("AA_FIXTURE_LINK", &link).env("AA_FIXTURE_TARGET", &outside)
            .creation_flags(0x0800_0000)
            .status().unwrap();
        assert!(status.success());
        let denied = matches!(
            open_asset(Some(&root), "/linked/example.txt"),
            Err(FORBIDDEN)
        );
        fs::remove_dir(&link).unwrap();
        fs::remove_dir_all(fixture).unwrap();
        assert!(denied);
    }
}
