use super::*;

fn invalid() -> Error {
    Error::Input("请提供当前群、草稿版本和含一个本机 MP4 绝对路径的原句".into())
}

// Never open a path returned by a peer. Accept only the unique absolute
// drive path from the operator's own input, including its entire filename.
fn local_path(text: &str, range: &Value) -> Result<String> {
    let units: Vec<_> = text.encode_utf16().collect();
    let index = |k: &str| {
        range[k]
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .ok_or_else(invalid)
    };
    let slice = units
        .get(index("start")?..index("end")?)
        .ok_or_else(invalid)?;
    let token = String::from_utf16(slice).map_err(|_| invalid())?;
    let path = match token.chars().next() {
        Some(c @ ('"' | '\'' | '“')) => token
            .strip_prefix(c)
            .and_then(|s| s.strip_suffix(if c == '“' { '”' } else { c }))
            .ok_or_else(invalid)?,
        _ => token.as_str(),
    };
    let drive = |w: &[u8]| {
        w.len() == 3 && w[0].is_ascii_alphabetic() && w[1] == b':' && matches!(w[2], b'/' | b'\\')
    };
    if range["matched"] != true
        || text.chars().any(char::is_control)
        || !drive(path.as_bytes().get(..3).unwrap_or_default())
        || text.as_bytes().windows(3).filter(|w| drive(w)).count() != 1
        || ![".mp4",".wav",".mp3",".flac"].iter().any(|s|path.to_ascii_lowercase().ends_with(s))
        || [".mp4",".mp3",".wav",".flac"].iter().map(|s|text.to_ascii_lowercase().matches(s).count()).sum::<usize>() != 1
        || path[3..].split(['/', '\\']).any(|part| {
            let stem = part.split('.').next().unwrap().trim().to_ascii_uppercase();
            part.is_empty()
                || part.ends_with([' ', '.'])
                || part.contains([':', '"', '?', '*', '<', '>', '|'])
                || matches!(
                    stem.as_str(),
                    "CON" | "NUL" | "AUX" | "PRN" | "CONIN$" | "CONOUT$"
                )
                || (stem.starts_with("COM") || stem.starts_with("LPT"))
                    && stem[3..].chars().count() == 1
                    && stem[3..].chars().all(char::is_numeric)
        })
    {
        return Err(invalid());
    }
    Ok(path.to_owned())
}

#[cfg(windows)]
fn check_disk(path: &str) -> Result<()> {
    use std::os::windows::fs::MetadataExt;
    use windows_sys::Win32::Storage::FileSystem::*;
    let drive = [path.as_bytes()[0] as u16, 58, 92, 0];
    // DRIVE_REMOVABLE or DRIVE_FIXED, as in LocalVideoInput.
    if !matches!(unsafe { GetDriveTypeW(drive.as_ptr()) }, 2 | 3) {
        return Err(invalid());
    }
    let mut full = std::path::PathBuf::from(&path[..3]);
    for part in path[3..].split(['/', '\\']) {
        full.push(part);
        let attr = full
            .symlink_metadata()
            .map_err(|_| invalid())?
            .file_attributes();
        if attr & (FILE_ATTRIBUTE_DEVICE | FILE_ATTRIBUTE_OFFLINE | FILE_ATTRIBUTE_REPARSE_POINT)
            != 0
        {
            return Err(invalid());
        }
    }
    Ok(())
}
#[cfg(not(windows))]
fn check_disk(_: &str) -> Result<()> {
    Err(invalid())
}

pub(super) async fn import(socket: &mut Socket, p: &Value) -> Result<Value> {
    if !p.as_object().is_some_and(|o| o.len() == 3)
        || ["groupId", "draftVersion", "text"]
            .iter()
            .any(|k| p[*k].as_str().is_none_or(|s| s.trim().is_empty()))
    {
        return Err(invalid());
    }
    let mut draft = p.clone();
    draft["action"] = json!("parse");
    let method = "group.draft.attachVideo";
    let range = request(socket, 2, method, &draft).await?;
    let path = local_path(p["text"].as_str().unwrap(), &range)?;
    check_disk(&path)?;
    let video = upload_video(socket, &json!({"groupId":p["groupId"],"path":path})).await?;
    draft["action"] = json!("attach");
    draft["videoId"] = video["videoId"].clone();
    draft["start"] = range["start"].clone();
    draft["end"] = range["end"].clone();
    request(socket, 102, method, &draft).await
}

#[test]
fn import_uses_original_utf16_span_only() {
    let check = |s: &str, start: usize| {
        local_path(
            s,
            &json!({"matched":true,"path":"C:/unrelated.mp4","start":start,"end":s.encode_utf16().count()}),
        )
    };
    assert_eq!(check("请😀看“D:/演示 1.MP4”", 4).unwrap(), "D:/演示 1.MP4");
    assert_eq!(
        check("看E:\\资料\\演示.mp4", 1).unwrap(),
        "E:\\资料\\演示.mp4"
    );
    for s in [
        "../片段.mp4",
        "//host/x.mp4",
        "D:/NUL.mp4",
        "E:/../a.mp4",
        "E:/a.mp4 D:/b.mp4",
        "E:/x:secret.mp4",
        "D:/a.mp4.tmp",
    ] {
        assert!(check(s, 0).is_err());
    }
    assert!(check("😀C:/a.mp4", 1).is_err());
    assert!(check("C:/a.mp4", 9).is_err());
}
