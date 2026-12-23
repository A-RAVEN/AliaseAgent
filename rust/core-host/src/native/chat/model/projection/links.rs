use super::*;

/// Keep explicit link destinations separate from example code and escaped
/// brackets. The offsets always index ASCII delimiters, even for UTF-8 text.
pub(crate) fn rewrite(text: &str, mut resolve: impl FnMut(&str) -> Option<String>) -> String {
    if !text.contains("](") {
        return text.into();
    }
    let mut out = String::new();
    let mut written = 0;
    let mut fence: Option<(u8, usize)> = None;
    let mut ticks = 0;
    let mut pos = 0;
    for line in text.split_inclusive('\n') {
        let offset = pos;
        pos += line.len();
        let trim = line.trim_start_matches(' ');
        if line.len() - trim.len() <= 3
            && let Some(&c @ (b'~' | 96)) = trim.as_bytes().first()
        {
            let n = trim.bytes().take_while(|v| *v == c).count();
            if n >= 3 {
                match fence {
                    None if ticks == 0 => {
                        fence = Some((c, n));
                        continue;
                    }
                    Some((f, k)) if f == c && n >= k && trim[n..].trim().is_empty() => {
                        fence = None;
                        continue;
                    }
                    _ => {}
                }
            }
        }
        if fence.is_some() {
            continue;
        }
        let b = line.as_bytes();
        let mut i = 0;
        while i < b.len() {
            if b[i] == 96 {
                let n = b[i..].iter().take_while(|c| **c == 96).count();
                if ticks == 0 {
                    ticks = n
                } else if ticks == n {
                    ticks = 0
                }
                i += n;
                continue;
            }
            if ticks != 0 {
                i += 1;
                continue;
            }
            if b[i] == b'\\' {
                i += if b.get(i + 1) == Some(&b'!') && b.get(i + 2) == Some(&b'[') {
                    3
                } else {
                    2
                };
                continue;
            }
            let start = i;
            if b[i] == b'!' && b.get(i + 1) == Some(&b'[') {
                i += 1
            }
            if b[i] != b'[' {
                i += 1;
                continue;
            }
            i += 1;
            let Some(len) = line[i..].find(']') else {
                break;
            };
            let caption = &line[i..i + len];
            i += len + 1;
            if b.get(i) != Some(&b'(') {
                continue;
            }
            i += 1;
            while matches!(b.get(i), Some(b' ' | b'\t')) {
                i += 1
            }
            let raw = if b.get(i) == Some(&b'<') {
                i += 1;
                let Some(n) = line[i..].find('>') else { break };
                let raw = &line[i..i + n];
                i += n + 1;
                while matches!(b.get(i), Some(b' ' | b'\t')) {
                    i += 1
                }
                raw
            } else {
                let from = i;
                let mut depth = 0;
                while i < b.len() {
                    match b[i] {
                        b'(' => depth += 1,
                        b')' if depth == 0 => break,
                        b')' => depth -= 1,
                        _ => {}
                    }
                    i += 1;
                }
                &line[from..i]
            };
            if b.get(i) != Some(&b')') {
                continue;
            }
            i += 1;
            if let Some(id) = resolve(raw.trim()) {
                out.push_str(&text[written..offset + start]);
                out.push_str(&format!("![{caption}](attachment:{id})"));
                written = offset + i;
            }
        }
    }
    out.push_str(&text[written..]);
    out
}

pub(crate) fn image_path(workspace: &Path, raw: &str) -> Option<PathBuf> {
    let raw = if let Some(uri) = raw.strip_prefix("file://") {
        let path = uri
            .strip_prefix("localhost/")
            .or_else(|| uri.strip_prefix('/'))?;
        if cfg!(windows) {
            path.to_owned()
        } else {
            format!("/{path}")
        }
    } else {
        raw.to_owned()
    };
    let raw = percent_encoding::percent_decode_str(&raw)
        .decode_utf8()
        .ok()?;
    if raw.starts_with("//") || raw.starts_with(r"\\") || raw.chars().any(char::is_control) {
        return None;
    }
    let path = Path::new(raw.as_ref());
    if !path.is_absolute() && raw.contains(':') {
        return None;
    }
    match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" => Some(workspace.join(path)),
        _ => None,
    }
}

pub(in crate::native::chat::model) fn link_images(turn: &Turn, cfg: &Config, reply: &mut Reply) {
    if reply.pass
        || (!reply.text.contains("](")
            && !reply.parts.iter().any(|part| {
                part["kind"] == "text"
                    && part["text"]
                        .as_str()
                        .is_some_and(|text| text.contains("]("))
            }))
    {
        return;
    }
    let local = cfg.external()
        || cfg
            .names
            .iter()
            .any(|n| matches!(n.as_str(), "read_image" | "read_file" | "run_command"));
    let mut imported = HashMap::<PathBuf, String>::new();
    let mut resolve = |raw: &str| {
        let id = if let Some(id) = raw.strip_prefix("attachment:") {
            // Media products require an explicit attachment_ids selection.
            if id.starts_with("vid_") || !resources::owns(&turn.core, &turn.sid, turn.member(), id) {
                return None;
            }
            id.to_owned()
        } else {
            if !local {
                return None;
            }
            let path = image_path(&cfg.workspace, raw)?;
            if let Some(id) = imported.get(&path) {
                id.clone()
            } else {
                let id =
                    resources::import_local(&turn.core, &turn.sid, turn.member(), &path).ok()?;
                imported.insert(path, id.clone());
                id
            }
        };
        if !reply.attachments.contains(&id) {
            reply.attachments.push(id.clone())
        }
        Some(id)
    };
    reply.text = rewrite(&reply.text, &mut resolve);
    for part in &mut reply.parts {
        if part["kind"] == "text"
            && let Value::String(text) = &mut part["text"]
            && text.contains("](")
        {
            *text = rewrite(text, &mut resolve);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn excludes_code_remote_and_escaped_links() {
        let text = "~~~rs\n[file](private.png)\n~~~\n\x60![x](secret.png)\x60 \\![literal](skip.png)\n[图](<目录/新 图(2).png>) ![b](other%20name.JPEG)";
        let mut paths = vec![];
        let body = rewrite(text, |raw| {
            paths.push(image_path(Path::new("root"), raw)?);
            Some(format!("img_{}", paths.len()))
        });
        assert_eq!(
            paths,
            [
                Path::new("root").join("目录/新 图(2).png"),
                Path::new("root").join("other name.JPEG")
            ]
        );
        assert!(body.ends_with("![图](attachment:img_1) ![b](attachment:img_2)"));
        for path in [
            "http://a/file.png",
            "file://server/x.jpg",
            "//host/x.png",
            r"\\host\x.png",
            "%2f%2fhost/upload.webp",
            "test.svg",
        ] {
            assert!(image_path(Path::new("root"), path).is_none());
        }
    }
}
