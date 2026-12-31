use super::*;
use rusqlite::{OptionalExtension, params};
use sha2::Digest;
use std::io::Read;
mod preview;

pub(crate) fn key(parts: Value) -> String {
    let mut state = sha1::Sha1::new();
    state.update(uuid::Uuid::NAMESPACE_URL.as_bytes());
    state.update(parts.to_string());
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&state.finalize()[..16]);
    bytes[6] = bytes[6] & 15 | 0x50;
    bytes[8] = bytes[8] & 63 | 0x80;
    uuid::Uuid::from_bytes(bytes).to_string()
}
pub(crate) fn owner_dir(core: &Core, session: &str, member: Option<&str>) -> PathBuf {
    // Only the migrated instance inherits the original directory, even after a transfer.
    let member = member.filter(|id| *id != key(json!(["v26-owner", session])));
    core.root
        .join("generated-images")
        .join(key(json!([session, member])))
}
pub(crate) fn path_for(
    core: &Core,
    session: &str,
    member: Option<&str>,
    id: &str,
) -> Option<PathBuf> {
    let parsed = uuid::Uuid::parse_str(id.strip_prefix("img_")?).ok()?;
    if format!("img_{parsed}") != id {
        return None;
    }
    let dir = owner_dir(core, session, member);
    let file = dir.join(id);
    if file.is_file() && within(&dir, &file) && within(&core.root, &file) {
        Some(file)
    } else {
        None
    }
}
pub(crate) fn owns(core: &Core, session: &str, member: Option<&str>, id: &str) -> bool {
    if id.starts_with("vid_"){
        let db=core.db.lock().unwrap();
        return member.is_some_and(|m|crate::native::video_jobs::shareable(&db,id,session,m)
            || crate::native::audio_outputs::shareable(&db,id,session,m));
    }
    path_for(core, session, member, id).is_some()
}
fn within(dir: &Path, file: &Path) -> bool {
    fs::canonicalize(dir)
        .ok()
        .zip(fs::canonicalize(file).ok())
        .is_some_and(|(d, f)| f != d && f.starts_with(d))
}
// Managed images are accessed by attachment ID through the visibility checks,
// never by a raw path (including a link from another directory).
pub(crate) fn ordinary_image(root: &Path, path: &Path) -> Result<PathBuf, RpcError> {
    let file = local_file(path)?;
    let absolute = std::path::absolute(path)?;
    for name in ["generated-images", "attachments"] {
        let dir = root.join(name);
        if absolute.starts_with(&dir) || within(&dir, &file) {
            return Err(RpcError::invalid("请使用当前会话可见的 attachment:ID 读取图片"));
        }
    }
    Ok(file)
}

fn local_file(path: &Path) -> Result<PathBuf, RpcError> {
    let deny = || RpcError::invalid("仅支持本地普通文件");
    if !path.is_absolute() || !local_name(&path.to_string_lossy()) {
        return Err(deny());
    }
    let file = path.canonicalize()?;
    let text = file.to_string_lossy();
    if !file.is_file() || !local_name(text.strip_prefix(r"\\?\").unwrap_or(&text))
        || text.starts_with(r"\\?\UNC\") {
        return Err(deny());
    }
    Ok(file)
}

pub(crate) fn local_name(s: &str) -> bool {
    let local = s
        .strip_prefix(|c: char| c.is_ascii_alphabetic())
        .and_then(|s| s.strip_prefix(':'))
        .filter(|s| s.starts_with(['\\', '/']))
        .unwrap_or(s);
    !s.chars().any(char::is_control) && !local.contains(':') && !s.starts_with(['\\', '/'])
        || (!cfg!(windows)
            && s.starts_with('/')
            && !s.starts_with("//")
            && !s.contains([':', '\0']))
}
pub(crate) fn read_file(path: &Path, max: usize) -> Result<Vec<u8>, RpcError> {
    if !path.is_file() || path.metadata()?.len() > max as u64 {
        return Err(RpcError::invalid("文件不可用或过大"));
    }
    let mut bytes = Vec::new();
    File::open(path)?
        .take(max as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > max {
        return Err(RpcError::invalid("文件过大"));
    }
    Ok(bytes)
}
pub(crate) fn import_local(
    core: &Core,
    session: &str,
    member: Option<&str>,
    path: &Path,
) -> Result<String, RpcError> {
    if !path.is_absolute()
        || !local_name(&path.to_string_lossy())
        || fs::canonicalize(path)?
            .to_string_lossy()
            .starts_with(r"\\?\UNC\")
    {
        return Err(RpcError::invalid("仅支持本机图片"));
    }
    let data = read_file(path, MAX_IMAGE)?;
    import_bytes(core, session, member, &data)
}
pub(crate) fn import_bytes(
    core: &Core,
    session: &str,
    member: Option<&str>,
    data: &[u8],
) -> Result<String, RpcError> {
    probe(&data)?;
    let hash = format!("{:x}", sha2::Sha256::digest(&data));
    let id = format!("img_{}", key(json!([session, member, hash])));
    let dir = owner_dir(core, session, member);
    fs::create_dir_all(&dir)?;
    if !within(&core.root, &dir) {
        return Err(RpcError::invalid("无效图片目录"));
    }
    if !owns(core, session, member, &id) {
        let tmp = dir.join(format!("{}.partial", new_id()));
        let mut file = File::create_new(&tmp)?;
        file.write_all(&data)?;
        file.sync_data()?;
        drop(file);
        if let Err(e) = fs::rename(&tmp, dir.join(&id)) {
            let _ = fs::remove_file(tmp);
            if !owns(core, session, member, &id) {
                return Err(e.into());
            }
        }
    }
    Ok(id)
}

fn jpeg(data: &[u8]) -> Option<(u32, u32)> {
    let mut i = 2;
    while data.get(i) == Some(&255) {
        while data.get(i) == Some(&255) {
            i += 1;
        }
        let marker = *data.get(i)?;
        i += 1;
        if matches!(marker, 0xda | 0xd9) {
            return None;
        }
        if matches!(marker, 0x01 | 0xd0..=0xd8) {
            continue;
        }
        let size = u16::from_be_bytes(data.get(i..i + 2)?.try_into().ok()?) as usize;
        if size < 2 || i + size > data.len() {
            return None;
        }
        if matches!(marker,0xc0..=0xc3|0xc5..=0xc7|0xc9..=0xcb|0xcd..=0xcf) && size >= 7 {
            return Some((
                u16::from_be_bytes([data[i + 5], data[i + 6]]) as u32,
                u16::from_be_bytes([data[i + 3], data[i + 4]]) as u32,
            ));
        }
        i += size;
    }
    None
}
pub(crate) fn probe(b: &[u8]) -> RpcResult {
    let fail = || RpcError::invalid("图片格式损坏或超出尺寸限制");
    let le = |i: usize| u16::from_le_bytes([b[i], b[i + 1]]) as u32;
    let le24 = |i: usize| le(i) + (b[i + 2] as u32) * 65536;
    let (fmt, w, h) =
        if b.len() >= 24 && b.starts_with(b"\x89PNG\r\n\x1a\n") && &b[12..16] == b"IHDR" {
            (
                "png",
                u32::from_be_bytes(b[16..20].try_into().unwrap()),
                u32::from_be_bytes(b[20..24].try_into().unwrap()),
            )
        } else if b.len() >= 10 && (b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a")) {
            ("gif", le(6), le(8))
        } else if b.starts_with(b"\xff\xd8") {
            let (w, h) = jpeg(b).ok_or_else(fail)?;
            ("jpeg", w, h)
        } else if b.len() >= 25 && b.starts_with(b"RIFF") && &b[8..12] == b"WEBP" {
            match &b[12..16] {
                b"VP8X" if b.len() >= 30 => ("webp", 1 + le24(24), 1 + le24(27)),
                b"VP8 " if b.len() >= 30 && b[23..26] == [157, 1, 42] => {
                    ("webp", le(26) & 0x3fff, le(28) & 0x3fff)
                }
                b"VP8L" if b[20] == 47 => (
                    "webp",
                    1 + (le(21) & 0x3fff),
                    1 + ((le24(22) >> 6) & 0x3fff),
                ),
                _ => return Err(fail()),
            }
        } else {
            return Err(fail());
        };
    if w == 0 || h == 0 || w > 8192 || h > 8192 || b.len() > MAX_IMAGE {
        return Err(fail());
    }
    Ok(
        json!({"format":fmt,"mediaType":format!("image/{fmt}"),"bytes":b.len(),"width":w,"height":h}),
    )
}
fn field<'a>(p: &'a Value, name: &str) -> Result<&'a str, RpcError> {
    p[name]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| RpcError::invalid(format!("缺少 {name}")))
}
fn scope(core: &Core, id: &str) -> Result<(bool, PathBuf), RpcError> {
    let (kind, workspace) = core
        .db
        .lock()
        .unwrap()
        .query_row(
            "SELECT kind,workspace FROM sessions WHERE id=?",
            [id],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?)),
        )
        .optional()?
        .ok_or_else(|| RpcError::invalid("会话不存在"))?;
    Ok((
        kind == "group",
        match workspace.filter(|s| !s.is_empty()) {
            Some(path) => PathBuf::from(path),
            None if core.profile == "daily" => PathBuf::from(
                std::env::var_os("USERPROFILE").ok_or_else(|| RpcError::invalid("USERPROFILE 不可用"))?,
            ),
            None => core.root.join("workspace"),
        },
    ))
}
fn parse_json(s: Option<String>) -> Value {
    s.and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or(Value::Null)
}
pub(super) fn generated(core: &Core, p: &Value) -> Result<(Value, Vec<u8>), RpcError> {
    let session = field(p, "sessionId")?;
    let id = field(p, "attachmentId")?;
    let (group, _) = scope(core, session)?;
    let deny = || RpcError::invalid("图片不存在或不属于当前视图");
    let member = if !p["publicSeq"].is_null() {
        if !group || !p["memberId"].is_null() {
            return Err(deny());
        }
        let seq = p["publicSeq"].as_i64().ok_or_else(deny)?;
        let (author,links)=core.db.lock().unwrap().query_row(
            "SELECT author, attachments FROM messages WHERE session_id=?1 AND seq=?2 AND role='assistant' AND visibility='public' AND author IS NOT NULL",
            params![session,seq],|r|Ok((r.get::<_,String>(0)?,parse_json(r.get(1)?)))).optional()?.ok_or_else(deny)?;
        if !links
            .as_array()
            .is_some_and(|a| a.iter().any(|v| v["id"] == id))
        {
            return Err(deny());
        }
        Some(author)
    } else {
        if group != p["memberId"].is_string() || (!group && !p["memberId"].is_null()) {
            return Err(deny());
        }
        p["memberId"].as_str().map(str::to_owned)
    };
    let path = path_for(core, session, member.as_deref(), id).ok_or_else(deny)?;
    let data = read_file(&path, MAX_IMAGE).map_err(|_| deny())?;
    Ok((probe(&data)?, data))
}
fn attached(items: &Value, path: &str) -> bool {
    items
        .as_array()
        .is_some_and(|a| a.iter().any(|x| x == path || x["path"] == path))
}
pub(crate) fn allow_attachment(core: &Core, device: &str, path: &str) -> Result<(), RpcError> {
    let file = Path::new(path);
    let deny = || RpcError::invalid("附件不可用");
    if !local_name(path)
        || !file.starts_with(core.root.join("attachments"))
        || !within(&core.root.join("attachments"), file)
        || !file.is_file()
        || file.metadata()?.len() > MAX_IMAGE as u64
    {
        return Err(deny());
    }
    if core
        .resources
        .uploads
        .lock()
        .unwrap()
        .get(file)
        .is_some_and(|(d, t)| d == device && *t > now_ms())
    {
        return Ok(());
    }
    let cfg = store::load_config(core)?;
    if cfg["profile"]["avatar_path"] == path
        || cfg["agent_types"]
            .as_object()
            .is_some_and(|a| a.values().any(|v| v["avatar_path"] == path))
    {
        return Ok(());
    }
    let db = core.db.lock().unwrap();
    let mut stmt = db.prepare("SELECT attachments FROM messages WHERE attachments IS NOT NULL AND instr(attachments,?)>0")?;
    let mut rows = stmt.query([json!(path).to_string()])?;
    while let Some(row) = rows.next()? {
        if attached(&parse_json(row.get(0)?), path) {
            return Ok(());
        }
    }
    Err(deny())
}

fn tool_image(core: &Core, p: &Value) -> Result<PathBuf, RpcError> {
    let session = field(p, "sessionId")?;
    let call = field(p, "toolCallId")?;
    let (group, ws) = scope(core, session)?;
    let deny = || RpcError::invalid("当前会话没有可读取的工具图片");
    if !p["path"].is_null()
        || group != p["memberId"].is_string()
        || (!group && !p["memberId"].is_null())
    {
        return Err(deny());
    }
    let db = core.db.lock().unwrap();
    let mut stmt=db.prepare("SELECT tool_calls FROM messages WHERE session_id=?1 AND author IS ?2 AND role='assistant' AND tool_calls IS NOT NULL
        AND (?2 IS NULL OR EXISTS (SELECT 1 FROM group_members gm WHERE gm.group_session_id=?1
        AND gm.id=?2 AND gm.removed_at IS NULL AND messages.seq>coalesce(gm.history_after_seq,-1)))")?;
    let mut rows = stmt.query(params![session, p["memberId"].as_str()])?;
    while let Some(row) = rows.next()? {
        let entries = parse_json(row.get(0)?);
        for v in entries.as_array().into_iter().flatten() {
            if v["id"] != call
                || !matches!(
                    v["name"].as_str(),
                    Some(
                        "read_image" | "mcp:aliasagent/read_image" | "mcp__aliasagent__read_image"
                    )
                )
            {
                continue;
            }
            let Some(s) = v["image"]["path"].as_str().filter(|s| local_name(s)) else {
                continue;
            };
            let path = ws.join(s);
            ordinary_image(&core.root, &path).map_err(|_| deny())?;
            // Only the exact stored tool result is addressable, never a caller path.
            return Ok(path);
        }
    }
    Err(deny())
}
pub(crate) fn handle(core: &Core, device: Option<&str>, method: &str, p: &Value) -> RpcResult {
    let dir = core.root.join("attachments");
    match method {
        "reference.preview" => preview::read(core, p),
        "generatedImage.read" => {
            let (info, data) = generated(core, p)?;
            Ok(json!({"mediaType":info["mediaType"],"base64":STANDARD.encode(data)}))
        }
        "attachment.upload" => {
            let allow_any = p.get("allowAnyFile").and_then(Value::as_bool).unwrap_or(false);
            let name = field(p, "filename")?
                .rsplit(['\\', '/'])
                .next()
                .unwrap_or("image");
            let safe: String = name
                .chars()
                .take(120)
                .map(|c| {
                    if c.is_ascii_alphanumeric() || "._-".contains(c) {
                        c
                    } else {
                        '_'
                    }
                })
                .collect();
            let data = STANDARD
                .decode(field(p, "base64")?)
                .map_err(|_| RpcError::invalid(if allow_any { "无效附件编码" } else { "无效图片编码" }))?;
            let mut info = if allow_any {
                if data.is_empty() || data.len() > MAX_IMAGE {
                    return Err(RpcError::invalid("附件为空或超过 32 MB 上限"));
                }
                match probe(&data) {
                    Ok(mut img) => {
                        img["kind"] = json!("image");
                        img["name"] = json!(safe);
                        img["size"] = json!(data.len());
                        img
                    }
                    Err(_) => json!({
                        "kind": "file",
                        "mediaType": guess_mime_from_name(&safe),
                        "name": safe,
                        "size": data.len(),
                    }),
                }
            } else {
                probe(&data)?
            };
            fs::create_dir_all(&dir)?;
            if !within(&core.root, &dir) {
                return Err(RpcError::invalid("无效附件目录"));
            }
            let path = dir.join(format!("{}_{safe}", new_id()));
            let mut file = File::create_new(&path)?;
            file.write_all(&data)?;
            file.sync_data()?;
            info["path"] = json!(path);
            if let Some(device) = device {
                let mut entries = core.resources.uploads.lock().unwrap();
                entries.retain(|_, (_, expiry)| *expiry > now_ms());
                entries.insert(path, (device.to_string(), now_ms() + 3600000));
            }
            Ok(info)
        }
        "attachment.read" => {
            let path = if !p["sessionId"].is_null() || !p["toolCallId"].is_null() {
                tool_image(core, p)?
            } else {
                let s = field(p, "path")?;
                let path = PathBuf::from(s);
                if !local_name(s) || !path.starts_with(&dir) || !within(&dir, &path) {
                    return Err(RpcError::invalid("附件超出范围"));
                }
                path
            };
            let data = read_file(&path, MAX_IMAGE)?;
            let mut info = probe(&data)?;
            info["path"] = json!(path);
            info["base64"] = json!(STANDARD.encode(data));
            Ok(info)
        }
        _ => Err(RpcError::new(-32601, "Method not found")),
    }
}

pub(crate) fn guess_mime_from_name(name: &str) -> &'static str {
    let ext = Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "pdf" => "application/pdf",
        "json" => "application/json",
        "md" | "markdown" => "text/markdown",
        "txt" | "log" => "text/plain",
        "csv" => "text/csv",
        "html" | "htm" => "text/html",
        "xml" => "application/xml",
        "zip" => "application/zip",
        _ => "application/octet-stream",
    }
}

pub(crate) fn validate_direct_attachment(core: &Core, raw: &str) -> Result<(), RpcError> {
    let dir = core.root.join("attachments");
    let path = PathBuf::from(raw);
    if !local_name(raw) || !path.starts_with(&dir) || !within(&dir, &path) {
        return Err(RpcError::invalid("附件路径超出允许的附件目录"));
    }
    let meta = fs::metadata(&path).map_err(|_| RpcError::invalid("附件文件不存在或无法读取"))?;
    if !meta.is_file() || meta.len() as usize > MAX_IMAGE {
        return Err(RpcError::invalid("附件不是有效文件或超出大小限制"));
    }
    Ok(())
}
