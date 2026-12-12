//! Read legacy Codex messages that predate attachment IDs. Only a file whose
//! bytes match the member's own native output in the same round can be restored.
use super::super::{chat, resources};
use super::*;
use sha2::{Digest, Sha256};
use std::{collections::HashSet, env, fs, io::Read, path::PathBuf};

fn component(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

pub fn native_image_candidates(
    core: &Core,
    thread: &str,
    item: &str,
    member: Option<&str>,
) -> Vec<PathBuf> {
    if !component(thread) || !component(item) {
        return vec![];
    }
    let mut homes = Vec::new();
    if core.profile != "test" {
        let home = env::var_os("CODEX_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| {
                env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
                    .map(|h| Path::new(&h).join(".codex"))
            });
        if let Some(h) = home {
            homes.push(h)
        }
    }
    if core.profile != "daily" {
        homes.push(core.root.join("codex"))
    }
    if let Some(m) = member.filter(|s| component(s)) {
        homes.push(core.root.join("external").join(m));
    }
    homes.dedup();
    homes
        .into_iter()
        .map(|p| {
            p.join("generated_images")
                .join(thread)
                .join(format!("{item}.png"))
        })
        .collect()
}

fn local_bytes(path: &Path) -> Option<Vec<u8>> {
    const LIMIT: u64 = 32 * 1024 * 1024;
    let s = path.to_str()?;
    if !path.is_absolute() || s.starts_with("//") || s.starts_with(r"\\") || s.contains('\0') {
        return None;
    }
    #[cfg(windows)]
    if s.get(2..).is_none_or(|p| p.contains(':'))
        || fs::canonicalize(path)
            .ok()?
            .to_string_lossy()
            .starts_with(r"\\?\UNC\")
    {
        return None;
    }
    let f = fs::File::open(path).ok()?;
    let meta = f.metadata().ok()?;
    if !meta.is_file() || meta.len() > LIMIT {
        return None;
    }
    let mut data = vec![];
    f.take(LIMIT + 1).read_to_end(&mut data).ok()?;
    if data.len() as u64 > LIMIT {
        return None;
    }
    resources::probe(&data).ok()?;
    Some(data)
}

fn events(
    db: &Connection,
    id: &str,
    member: &str,
    seq: i64,
) -> rusqlite::Result<Vec<(String, String)>> {
    let mut q=db.prepare_cached("SELECT m.content, g.external_thread_id FROM messages m
        JOIN group_members g ON g.id=m.author AND g.group_session_id=m.session_id
        WHERE m.session_id=?1 AND m.author=?2 AND m.visibility='private-to-author'
          AND m.seq<?3 AND g.external_thread_id IS NOT NULL AND m.content LIKE '[外部事件] imageGeneration%'
          AND m.seq>COALESCE((SELECT MAX(seq) FROM messages WHERE session_id=m.session_id
            AND seq<?3 AND visibility='public' AND (role='user' OR author=m.author)),0)")?;
    let mut entries = vec![];
    for row in q.query_map(params![id, member, seq], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
    })? {
        let (content, thread) = row?;
        if let Some((_, rest)) = content.split_once("（id=")
            && let Some((item, _)) = rest.split_once('）')
            && component(item)
        {
            entries.push((thread, item.to_owned()))
        }
    }
    Ok(entries)
}

pub(super) fn restore(
    core: &Core,
    id: &str,
    workspace: Option<&str>,
    page: &mut Value,
) -> Result<(), RpcError> {
    let root = workspace.map(PathBuf::from).or_else(|| {
        if core.profile == "daily" {
            env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from)
        } else {
            Some(core.root.join("workspace"))
        }
    });
    let Some(root) = root else { return Ok(()) };
    for row in page["messages"].as_array_mut().into_iter().flatten() {
        if row["role"] != "assistant"
            || row["visibility"] != "public"
            || !row["attachment_ids"].is_null()
        {
            continue;
        }
        let (Some(member), Some(seq), Some(content)) = (
            row["author"].as_str(),
            row["seq"].as_i64(),
            row["content"].as_str().filter(|s| s.contains("](")),
        ) else {
            continue;
        };
        let sources = {
            let db = core.db.lock().map_err(|_| internal("数据库锁不可用"))?;
            events(&db, id, member, seq)?
        };
        let mut verified = HashSet::new();
        for (thread, item) in sources {
            for candidate in native_image_candidates(core, &thread, &item, Some(member)) {
                if let Some(data) = local_bytes(&candidate) {
                    verified.insert(Sha256::digest(data));
                    break;
                }
            }
        }
        if verified.is_empty() {
            continue;
        }
        let mut ids = vec![];
        let updated = chat::rewrite_links(content, |raw| {
            let file = chat::link_path(raw, &root)?;
            let bytes = local_bytes(&file)?;
            if !verified.contains(&Sha256::digest(&bytes)) {
                return None;
            }
            let link = resources::import_bytes(core, id, Some(member), &bytes).ok()?;
            if !ids.contains(&link) {
                ids.push(link.clone());
            }
            Some(link)
        });
        if ids.is_empty() {
            continue;
        }
        let links = ids.iter().map(|v| json!({"id":v})).collect::<Vec<_>>();
        let db = core.db.lock().map_err(|_| internal("数据库锁不可用"))?;
        let changed=db.execute("UPDATE messages SET content=?,attachments=? WHERE session_id=? AND id=? AND author=? AND content=? AND visibility='public'",
            params![updated,json!(links).to_string(),id,field(row,"id"),member,content])?;
        if changed == 1 {
            row["content"] = json!(updated);
            row["attachment_ids"] = json!(ids);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn matches_only_private_generation_in_the_same_round_and_scope() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(include_str!("schema.sql")).unwrap();
        db.execute_batch("INSERT INTO sessions(id,kind,created_at,updated_at) VALUES('g','group',1,1);
            INSERT INTO group_members(id,group_session_id,name,template_name,created_at,external_thread_id) VALUES('m','g','A','t',1,'thread');
            INSERT INTO messages(id,seq,session_id,role,content,created_at,visibility,author) VALUES
                ('a',1,'g','assistant','[外部事件] imageGeneration（id=old）',1,'private-to-author','m'),
                ('b',2,'g','user','question',2,'public',NULL),
                ('c',3,'g','assistant','[外部事件] imageGeneration（id=img_1）',3,'private-to-author','m'),
                ('d',4,'g','assistant','[外部事件] imageGeneration（id=../bad）',4,'private-to-author','m'),
                ('e',5,'g','assistant','[link](out.png)',5,'public','m');").unwrap();
        assert_eq!(
            events(&db, "g", "m", 5).unwrap(),
            vec![("thread".to_owned(), "img_1".to_owned())]
        );
        assert!(events(&db, "g", "m", 6).unwrap().is_empty());
        assert!(events(&db, "g", "x", 5).unwrap().is_empty());
    }
}
