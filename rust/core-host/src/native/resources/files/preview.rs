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
pub(super) fn read(core: &Core, p: &Value) -> RpcResult {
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
          (SELECT 1 FROM group_members WHERE session_id=?1 AND id=?3 AND removed_at IS NULL)))",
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
    if path.starts_with(&attachments) && !bound || !bound && !path.starts_with(&ws) {
        return Err(deny());
    }
    let file =
        fs::canonicalize(&path).map_err(|_| RpcError::invalid("文件不存在或不是普通文件"))?;
    if !file.is_file() || within(&attachments, &file) != bound || !bound && !within(&ws, &file) {
        return Err(deny());
    }
    let ext = file
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let kind = match ext.as_str() {
        "md" | "markdown" => "markdown",
        "html" | "htm" => "html",
        "txt" | "log" | "csv" | "tsv" | "" => "text",
        "dart" | "ts" | "js" | "jsx" | "tsx" | "json" | "css" | "py" | "rs" | "go" | "c" | "cc"
        | "h" | "cpp" | "cs" | "java" | "kt" | "sh" | "ps1" | "bat" | "yaml" | "yml" | "toml"
        | "xml" | "ini" | "sql" | "vue" => "code",
        _ => return Err(RpcError::invalid("暂不支持预览此文件类型")),
    };
    const MAX: usize = 2 * 1024 * 1024;
    let mut bytes = vec![];
    File::open(&file)?
        .take(MAX as u64 + 1)
        .read_to_end(&mut bytes)?;
    let truncated = bytes.len() > MAX;
    let mut size = bytes.len().min(MAX);
    if truncated {
        while size > 0 && bytes[size] & 0xc0 == 0x80 {
            size -= 1;
        }
    }
    let text = std::str::from_utf8(&bytes[..size])
        .ok()
        .filter(|s| !s.contains('\0'))
        .ok_or_else(|| RpcError::invalid("不支持二进制内容或此文本编码"))?;
    let full = file.to_string_lossy();
    Ok(
        json!({"path":full.strip_prefix(r"\\?\").unwrap_or(&full),"kind":kind,"line":line,
        "content":text.trim_start_matches('\u{feff}'),"truncated":truncated}),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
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
