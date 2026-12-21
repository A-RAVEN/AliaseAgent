use super::*;
fn decode(s: &str) -> std::borrow::Cow<'_, str> {
    percent_encoding::percent_decode_str(s)
        .decode_utf8()
        .unwrap_or_else(|_| s.into())
}
fn references(body: &str, target: &str) -> bool {
    let target = decode(target);
    if target.is_empty() || target.chars().any(char::is_control) {
        return false;
    }
    let mut fence = None;
    for line in body.lines() {
        let line = line.trim_start();
        if let Some(kind) = fence {
            if line.starts_with(kind) {
                fence = None;
            }
            continue;
        }
        if line.starts_with("~~~") || line.starts_with("```") {
            fence = Some(if line.starts_with("~~~") {
                "~~~"
            } else {
                "```"
            });
            continue;
        }
        for (i, seg) in line.split('`').enumerate() {
            if i % 2 == 1 {
                continue;
            }
            let line = decode(seg);
            for (pos, _) in line.match_indices(target.as_ref()) {
                let start = &line[..pos];
                let end = &line[pos + target.len()..];
                if start.ends_with("](") || start.ends_with("](<") {
                    if start.rfind('[').is_some_and(|n| !start[..n].ends_with('!'))
                        && (end.starts_with(')') || end.starts_with(">)"))
                    {
                        return true;
                    }
                    continue;
                }
                if start
                    .chars()
                    .last()
                    .is_some_and(|c| c.is_alphanumeric() || "_:/\\.&%~-".contains(c))
                {
                    continue;
                }
                let delimiter = |s: &str| {
                    s.chars()
                        .next()
                        .is_none_or(|c| c.is_whitespace() || ",;!?，。；！？、)）】".contains(c))
                };
                if delimiter(end) || end.strip_prefix('.').is_some_and(delimiter) {
                    return true;
                }
            }
        }
    }
    false
}
fn path_line(path: &str) -> (&str, Option<u64>) {
    for sep in ["#L", ":"] {
        if let Some((start, n)) = path.rsplit_once(sep) {
            if !n.starts_with('0') && n.bytes().all(|c| c.is_ascii_digit()) {
                if let Ok(line) = n.parse() {
                    return (start, Some(line));
                }
            }
        }
    }
    (path, None)
}
fn resolve(core: &Core, p: &Value) -> Result<(PathBuf, Option<u64>), RpcError> {
    let id = field(p, "sessionId")?;
    let target = field(p, "target")?;
    let (group, ws) = scope(core, id)?;
    let denied = || RpcError::invalid("找不到当前视图中的文件引用");
    let seq = p["seq"].as_i64().filter(|n| *n > 0).ok_or_else(denied)?;
    let member = p["memberId"].as_str();
    if !p["memberId"].is_null() && (!group || member.is_none()) {
        return Err(denied());
    }
    let (content, parts, links) = {
        let db = core.db.lock().unwrap();
        db.query_row(
            "SELECT content,display_parts,attachments FROM messages WHERE session_id=?1 AND seq=?2
          AND ((?3 IS NULL AND visibility='public') OR (role='assistant' AND author=?3 AND EXISTS
          (SELECT 1 FROM group_members WHERE group_session_id=?1 AND id=?3 AND removed_at IS NULL AND messages.seq>coalesce(history_after_seq,-1))))",
            params![id, seq, member],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    parse_json(r.get(1)?),
                    parse_json(r.get(2)?),
                ))
            },
        )
        .optional()?
        .ok_or_else(denied)?
    };
    if !references(&content, target)
        && !parts.as_array().is_some_and(|a| {
            a.iter().any(|part| {
                part["kind"] == "text"
                    && part["text"].as_str().is_some_and(|s| references(s, target))
            })
        })
    {
        return Err(denied());
    }
    let decoded = decode(target);
    let (name, line) = path_line(&decoded);
    if !local_name(name) || name.is_empty() {
        return Err(RpcError::invalid("仅支持本地文件路径"));
    }
    let path = std::path::absolute(ws.join(name))?;
    let attachments = core.root.join("attachments");
    let bound = path.starts_with(&attachments) && attached(&links, &path.to_string_lossy());
    let deny = || RpcError::invalid("文件在会话可预览范围之外");
    if path.starts_with(&attachments) && !bound
        || path.starts_with(core.root.join("generated-images"))
    {
        return Err(deny());
    }
    let file = local_file(&path).map_err(|_| RpcError::invalid("文件不存在或不是普通文件"))?;
    if within(&attachments, &file) != bound || within(&core.root.join("generated-images"), &file) {
        return Err(deny());
    }
    Ok((file, line))
}

pub(super) fn read(core: &Core, p: &Value) -> RpcResult {
    let (file, line) = resolve(core, p)?;
    let ext = file
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let kind = match ext.as_str() {
        "md" | "markdown" => "markdown",
        "html" | "htm" => "html",
        "txt" | "log" | "csv" | "tsv" | "" => "text",
        "ts" | "js" | "jsx" | "tsx" | "json" | "css" | "py" | "rs" | "go" | "c" | "cc" | "h"
        | "cpp" | "cs" | "java" | "kt" | "sh" | "ps1" | "bat" | "yaml" | "yml" | "toml" | "xml"
        | "ini" | "sql" | "vue" => "code",
        _ => return Err(RpcError::invalid("暂不支持预览此文件类型")),
    };
    let mut result = window(&file, p, line)?;
    // A scan may take time. Do not deliver bytes if the original view has
    // disappeared or the link now resolves to a different file.
    if resolve(core, p)?.0 != file {
        return Err(RpcError::invalid("文件路径已改变，请重新打开引用"));
    }
    let full = file.to_string_lossy();
    result["path"] = json!(full.strip_prefix(r"\\?\").unwrap_or(&full));
    result["kind"] = json!(kind);
    Ok(result)
}

// Deterministic boundaries allow both directions without keeping an unbounded
// line index. Hash the complete source, including BOM and original separators.
fn window(path: &Path, p: &Value, line: Option<u64>) -> RpcResult {
    use std::io::Seek;
    let invalid = || RpcError::invalid("续读位置无效，请重新打开引用");
    let changed = || RpcError::invalid("文件或引用已改变，请重新打开引用");
    let encoding = || RpcError::invalid("不支持二进制内容或此文本编码");
    let cursor = match (p.get("page"), p.get("cursor")) {
        (None, None) => None,
        (Some(page), Some(cursor)) => {
            let mut parts = cursor.as_str().ok_or_else(invalid)?.splitn(3, '.');
            if !matches!(page.as_str(), Some("next" | "previous")) || parts.next() != page.as_str()
            {
                return Err(invalid());
            }
            let index: u64 = parts
                .next()
                .and_then(|n| n.parse().ok())
                .ok_or_else(invalid)?;
            Some((index, parts.next().ok_or_else(invalid)?))
        }
        _ => return Err(invalid()),
    };
    let mut options = File::options();
    options.read(true);
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::share_mode(&mut options, 1); // FILE_SHARE_READ
    let mut input = options.open(path)?;
    let before = input.metadata()?;
    let length = before.len();
    // Preserve complete small files, in particular interactive HTML reports.
    let large = length > 2 * 1024 * 1024;
    let cap = if large { 64 * 1024 } else { length as usize };
    let mut buf = vec![0; cap + 1];
    let mut hash = sha2::Sha256::new();
    hash.update(json!([path, p["sessionId"], p["seq"], p["memberId"], p["target"]]).to_string());
    let (mut offset, mut first, mut index) = (0u64, 1u64, 0u64);
    let mut selected = None;
    loop {
        let available = (length - offset).min(buf.len() as u64) as usize;
        input.read_exact(&mut buf[..available])?;
        let mut size = available.min(cap);
        if size < available {
            while size > 0 && buf[size] & 0xc0 == 0x80 {
                size -= 1;
            }
            if size > 0 && buf[size - 1] == b'\r' && buf[size] == b'\n' {
                size -= 1;
            }
            if size == 0 {
                return Err(encoding());
            }
        }
        let mut breaks = 0;
        let mut last = 0;
        for i in 0..size {
            if buf[i] == b'\n'
                || (buf[i] == b'\r' && buf.get(i + 1).filter(|_| i + 1 < size) != Some(&b'\n'))
            {
                breaks += 1;
                last = i + 1;
                if large && breaks == 256 {
                    break;
                }
            }
        }
        // Split a single very long line only when no whole line fits.
        if last > 0 && (size < available || large && breaks == 256) {
            size = last;
        }
        let text = std::str::from_utf8(&buf[..size]).map_err(|_| encoding())?;
        if text.contains('\0') {
            return Err(encoding());
        }
        hash.update(&buf[..size]);
        let next_offset = offset + size as u64;
        let end = first + breaks - u64::from(breaks > 0 && size == last);
        if selected.is_none() && cursor.map_or(line.unwrap_or(1) <= end, |(i, _)| i == index) {
            let text = if offset == 0 {
                text.strip_prefix('\u{feff}').unwrap_or(text)
            } else {
                text
            };
            selected = Some((
                index,
                json!({"line":line,"content":text,"startLine":first,"endLine":end,
                "startByte":offset,"endByte":next_offset,"truncated":offset!=0 || next_offset<length}),
            ));
        }
        if next_offset == length {
            break;
        }
        input.seek_relative(size as i64 - available as i64)?;
        first += breaks;
        index += 1;
        offset = next_offset;
    }
    let after = input.metadata()?;
    let version = format!("{:x}", hash.finalize());
    if before.len() != after.len()
        || before.modified()? != after.modified()?
        || cursor.is_some_and(|(_, v)| v != version)
    {
        return Err(changed());
    }
    let (i, mut result) = selected.ok_or_else(|| {
        if cursor.is_some() {
            invalid()
        } else {
            RpcError::invalid("引用行号超出当前文件范围，请检查文件版本")
        }
    })?;
    result["version"] = json!(version);
    if i > 0 {
        result["previous"] = json!(format!("previous.{}.{version}", i - 1));
    }
    if i < index {
        result["next"] = json!(format!("next.{}.{version}", i + 1));
    }
    Ok(result)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preview_large_files_keep_original_lines_and_reject_changed_sources() {
        let root = std::env::temp_dir().join(format!("alias-preview-{}", new_id()));
        fs::create_dir_all(root.join("workspace")).unwrap();
        let core = crate::native::fixture::core(&root);
        let files = [
            ("txt", "text"),
            ("rs", "code"),
            ("md", "markdown"),
            ("html", "html"),
        ];
        let body = files
            .map(|(ext, _)| format!("sample.{ext}:36001"))
            .join(" ");
        {
            let db = core.db.lock().unwrap();
            db.execute_batch(
                "INSERT INTO sessions(id,kind,created_at,updated_at) VALUES('g','group',1,1);
                INSERT INTO group_members(id,group_session_id,name,template_name,created_at)
                    VALUES('m','g','m','general',1);",
            )
            .unwrap();
            db.execute(
                "INSERT INTO messages(id,seq,session_id,author,role,content,created_at,visibility)
                VALUES('a',1,'g','m','assistant',?,1,'private-to-author')",
                [body],
            )
            .unwrap();
        }
        let prefix = format!(
            "{}\r\n{}\n{}\r",
            "文".repeat(21),
            "a".repeat(63),
            "字".repeat(22)
        )
        .repeat(12000);
        let text = format!(
            "\u{feff}{prefix}<script>target()</script>\nA{}",
            "🙂".repeat(33000)
        );
        let mut last = Value::Null;
        for (ext, kind) in files {
            let target = format!("sample.{ext}:36001");
            let path = root.join("workspace").join(format!("sample.{ext}"));
            fs::write(&path, &text).unwrap();
            let mut p = json!({"sessionId":"g","memberId":"m","seq":1,"target":target});
            let here = read(&core, &p).unwrap();
            assert_eq!(here["kind"], kind);
            assert_eq!(here["truncated"], true);
            assert!(here["startByte"].as_u64().unwrap() > 2 * 1024 * 1024);
            assert!(here["content"].as_str().unwrap().contains("target()"));
            assert_eq!(here["endLine"], 36001);
            let mut pages = vec![];
            for direction in ["previous", "next"] {
                p["page"] = json!(direction);
                p["cursor"] = here[direction].clone();
                let page = read(&core, &p).unwrap();
                let range = page["startByte"].as_u64().unwrap() as usize
                    ..page["endByte"].as_u64().unwrap() as usize;
                assert_eq!(page["content"], text[range].to_owned());
                pages.push(page);
            }
            assert_eq!(pages[0]["endByte"], here["startByte"]);
            assert_eq!(pages[1]["startByte"], here["endByte"]);
            assert_eq!(pages[1]["startLine"], 36002);
            assert_eq!(pages[1]["endLine"], 36002);
            let mut tail = pages.pop().unwrap();
            let mut assembled = tail["content"].as_str().unwrap().to_owned();
            while tail["next"].is_string() {
                p["cursor"] = tail["next"].clone();
                let next = read(&core, &p).unwrap();
                assert_eq!(next["startLine"], 36002);
                assert_eq!(next["startByte"], tail["endByte"]);
                assert!(next["endByte"].as_u64() > tail["endByte"].as_u64());
                assembled.push_str(next["content"].as_str().unwrap());
                tail = next;
            }
            assert_eq!(assembled.len(), 132001);
            assert!(assembled == format!("A{}", "🙂".repeat(33000)));
            if ext == "txt" {
                fs::write(&path, text.replacen("aaa", "bbb", 1)).unwrap();
                assert!(read(&core, &p).unwrap_err().message.contains("已改变"));
                fs::write(&path, b"\xff").unwrap();
                assert!(read(&core, &p).unwrap_err().message.contains("编码"));
            }
            last = p;
        }
        core.db
            .lock()
            .unwrap()
            .execute("UPDATE group_members SET removed_at=2", [])
            .unwrap();
        assert!(read(&core, &last).is_err());
        drop(core);
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn external_file_references_require_the_visible_message() {
        let root = std::env::temp_dir().join(format!("alias-preview-{}", new_id()));
        fs::create_dir_all(root.join("workspace")).unwrap();
        let core = crate::native::fixture::core(&root);
        fs::write(root.join("shared.md"), "outside").unwrap();
        for dir in ["generated-images", "attachments"] {
            fs::create_dir_all(root.join(dir)).unwrap();
            fs::write(root.join(dir).join("private.md"), "private").unwrap();
        }
        let picture = root.join("tiny.png");
        fs::write(
            &picture,
            include_bytes!("../../../../../../sidecar/test/fixtures/images/tiny.png"),
        )
        .unwrap();
        let calls = json!([{"id":"image","name":"read_image","image":{"path":picture}}]);
        {
            let db = core.db.lock().unwrap();
            db.execute_batch(
                "INSERT INTO sessions(id,kind,created_at,updated_at) VALUES('g','group',1,1);
                INSERT INTO group_members(id,group_session_id,name,template_name,created_at)
                    VALUES('m','g','m','general',1);",
            )
            .unwrap();
            db.execute("INSERT INTO messages(id,seq,session_id,author,role,content,created_at,visibility,tool_calls)
                VALUES('a',1,'g','m','assistant','../shared.md ../attachments/private.md ../generated-images/private.md',1,'private-to-author',?)",
                [calls.to_string()]).unwrap();
        }
        let preview = |target: &str, member: Option<&str>| {
            read(
                &core,
                &json!({"sessionId":"g","memberId":member,"seq":1,"target":target}),
            )
        };
        assert_eq!(
            preview("../shared.md", Some("m")).unwrap()["content"],
            "outside"
        );
        assert!(preview("../shared.md", None).is_err());
        assert!(preview("../shared.md", Some("other")).is_err());
        for target in [
            "shared.md",
            "../attachments/private.md",
            "../generated-images/private.md",
        ] {
            assert!(preview(target, Some("m")).is_err());
        }
        let image = || {
            handle(
                &core,
                None,
                "attachment.read",
                &json!({"sessionId":"g","memberId":"m","toolCallId":"image"}),
            )
        };
        assert_eq!(image().unwrap()["width"], 4);
        core.db
            .lock()
            .unwrap()
            .execute("UPDATE group_members SET removed_at=2", [])
            .unwrap();
        assert!(image().is_err());
        assert!(preview("../shared.md", Some("m")).is_err());
        drop(core);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn exact_reference() {
        assert!(references("见 [文件](src/%E6%96%87.rs#L2)", "src/文.rs#L2"));
        assert!(!references("见 [文件](src/a.rs)", "a.rs"));
        assert!(!references("![截图](a.md) 或 `a.md`", "a.md"));
        assert!(!references("~~~\na.md\n~~~", "a.md"));
        assert!(!references("a.md.bak", "a.md"));
        assert_eq!(path_line("C:/a.rs:24"), ("C:/a.rs", Some(24)));
        assert!(!local_name(r"\\server\share\a"));
        assert!(!local_name("C:/a.txt:secret"));
    }
}
