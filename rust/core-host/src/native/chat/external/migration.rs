//! Import only one thread named by the live member binding. Never enumerate
//! desktop conversations or write directly to a Codex database.
use super::*;
use crate::native::isolation::single_link;
use std::{
    env,
    fs::{self, File},
    io::{self, BufRead, BufReader, Read},
    path::Path,
};

fn previous_home() -> Option<PathBuf> {
    env::var_os("CODEX_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| env::home_dir().map(|h| h.join(".codex")))
}

fn indexed(dir: &Path, id: &str) -> Result<Option<PathBuf>, RpcError> {
    // Only the known schema is supported. Do not guess the layout of later versions.
    let path = dir.join("state_5.sqlite");
    if !path.try_exists()? {
        return Ok(None);
    }
    if !path.is_file() || path.canonicalize()? != dir.canonicalize()?.join("state_5.sqlite") {
        return Err(invalid("旧 Codex 索引被重定向"));
    }
    single_link(&File::open(&path)?, &path)?;
    let db = Connection::open_with_flags(&path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let row: Option<String> = db
        .query_row(
            "SELECT rollout_path FROM threads WHERE id=?1 AND archived=0",
            [id],
            |r| r.get(0),
        )
        .optional()?;
    Ok(row.map(PathBuf::from))
}

fn checked(path: &Path, id: &str) -> Result<File, RpcError> {
    let file = File::open(path)?;
    if !file.metadata()?.is_file() {
        return Err(invalid("Codex 旧记录不是普通文件"));
    }
    single_link(&file, path)?;
    let mut first = String::new();
    let mut input = BufReader::new(file.take(4 * 1024 * 1024));
    input.read_line(&mut first)?;
    let meta: Value =
        serde_json::from_str(&first).map_err(|_| invalid("Codex 旧记录缺少有效元数据"))?;
    if meta["type"] != "session_meta"
        || meta["payload"]["id"] != id
        || meta["payload"]["originator"] != "aliasagent"
    {
        return Err(invalid("无法核对旧 Codex 线程归属"));
    }
    let mut file = input.into_inner().into_inner();
    std::io::Seek::rewind(&mut file)?;
    Ok(file)
}

fn digest(mut file: impl Read) -> io::Result<[u8; 32]> {
    let mut hash = Sha256::new();
    io::copy(&mut file, &mut hash)?;
    Ok(hash.finalize().into())
}

// A new rollout can be materialized lazily by Codex on first input.
pub(super) fn verify_location(home: &Path, thread: &Value, fresh: bool) -> Result<(), RpcError> {
    let id = required(thread, "id")?;
    let path = Path::new(required(thread, "path")?);
    let err = || invalid("Codex 线程路径或身份不可信");
    let root = home.canonicalize()?;
    let relative = path
        .strip_prefix(home)
        .or_else(|_| path.strip_prefix(&root))
        .map_err(|_| err())?;
    let parts = relative
        .iter()
        .map(|v| v.to_str().ok_or_else(err))
        .collect::<Result<Vec<_>, _>>()?;
    let ["sessions", year, month, day, name] = parts.as_slice() else {
        return Err(err());
    };
    if uuid::Uuid::parse_str(id).is_err()
        || !name.starts_with("rollout-")
        || !name.ends_with(&format!("-{id}.jsonl"))
        || [(*year, 4), (*month, 2), (*day, 2)]
            .iter()
            .any(|(s, n)| s.len() != *n || !s.bytes().all(|b| b.is_ascii_digit()))
    {
        return Err(err());
    }
    let mut dir = root.clone();
    for component in &parts {
        dir.push(component);
        match fs::symlink_metadata(&dir) {
            Ok(_) if storage::redirected(&dir)? || dir.canonicalize()? != dir => return Err(err()),
            Err(e) if fresh && e.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e.into()),
            _ => {}
        }
    }
    if fresh && dir.metadata()?.len() == 0 {
        single_link(&File::open(&dir)?, &dir)?;
    } else {
        checked(&dir, id)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;

pub(super) struct Migration {
    pub(super) id: String,
    pub(super) target: PathBuf,
    pub(super) desktop: PathBuf,
    pub(super) index: PathBuf,
    current_index: PathBuf,
    source: PathBuf,
    original: [u8; 32],
}

impl Migration {
    pub(super) async fn prepare(
        core: &Core,
        key: &str,
        sid: &str,
        id: &str,
    ) -> Result<Option<Self>, RpcError> {
        if core.profile == "test" || uuid::Uuid::parse_str(id).is_err() {
            return Ok(None);
        }
        let Some(desktop) = previous_home() else {
            return Ok(None);
        };
        let index = storage::member(&core.root, key)?;
        let home = storage::child(&core.root, "codex")?;
        let id = id.to_owned();
        let legacy = (key == crate::native::resources::key(json!(["v26-owner", sid])))
            .then(|| storage::member(&core.root, &format!("session-{sid}")))
            .transpose()?;
        tokio::task::spawn_blocking(move || {
            Self::resolve(&desktop, &index, legacy.as_deref(), &home, &id)
        })
        .await
        .map_err(|_| failed("Codex 线程导入任务中断"))?
    }

    fn resolve(
        desktop: &Path,
        index: &Path,
        legacy: Option<&Path>,
        home: &Path,
        id: &str,
    ) -> Result<Option<Self>, RpcError> {
        let current = indexed(&index.join("codex-state"), id)?;
        if let Some(path) = &current {
            // Allow only an actually absent path under our own verified tree to
            // proceed to official resume. Only a confirmed missing thread can reset.
            verify_location(home, &json!({"path":path,"id":id}), !path.try_exists()?)?;
        }
        let mut old = index;
        if let Some(dir) = legacy
            && indexed(dir, id)?.is_some()
        {
            if indexed(index, id)?.is_some() {
                return Err(invalid("Codex 旧单聊与成员索引冲突"));
            }
            old = dir;
        }
        if let Some(path) = indexed(old, id)? {
            if let Some(new) = &current
                && path.file_name() != new.file_name()
            {
                return Err(invalid("Codex 同 ID 的历史路径冲突"));
            }
            if current.is_none() {
                let relative = path
                    .strip_prefix(desktop)
                    .map_err(|_| invalid("旧线程来源路径不可信"))?;
                let target = home.join(relative);
                if target.try_exists()? && target.metadata()?.len() != path.metadata()?.len() {
                    return Err(invalid("未登记的 Codex 副本长度与旧记录不符"));
                }
            }
            let mut import = Self::copy(desktop, old, home, id)?
                .ok_or_else(|| invalid("无法验证 Codex 旧线程来源，已停止恢复"))?;
            import.current_index = index.into();
            if let Some(new) = current
                && new.canonicalize()? != import.target.canonicalize()?
            {
                return Err(invalid("Codex 已有副本与旧索引冲突"));
            }
            return Ok(Some(import));
        }
        if current.is_none() {
            return Err(invalid("缺少成员索引，无法核对 Codex 线程归属"));
        }
        Ok(None)
    }

    fn copy(desktop: &Path, index: &Path, home: &Path, id: &str) -> Result<Option<Self>, RpcError> {
        let Some(path) = indexed(index, id)? else {
            return Ok(None);
        };
        if !desktop.is_dir() || !path.is_file() || !path.is_absolute() {
            return Ok(None);
        }
        let original_home = desktop;
        let desktop = desktop.canonicalize()?;
        if desktop == home.canonicalize()? {
            return Ok(None);
        }
        let source = path.canonicalize()?;
        let Ok(relative) = source.strip_prefix(desktop.join("sessions")) else {
            return Ok(None);
        };
        let parts: Vec<_> = relative.iter().filter_map(|s| s.to_str()).collect();
        let [year, month, day, name] = parts.as_slice() else {
            return Ok(None);
        };
        if ![(*year, 4), (*month, 2), (*day, 2)]
            .into_iter()
            .all(|(s, n)| s.len() == n && s.bytes().all(|b| b.is_ascii_digit()))
            || !name.starts_with("rollout-")
            || !name.ends_with(&format!("-{id}.jsonl"))
        {
            return Ok(None);
        }
        verify_location(original_home, &json!({"id":id,"path":path}), false)?;
        let mut src = checked(&source, id)?;
        let mut dest = home.to_path_buf();
        for dir in ["sessions", year, month, day] {
            dest = storage::child(&dest, dir)?;
        }
        let target = dest.join(name);
        let size = src.metadata()?.len();
        let original = digest(&mut src)?;
        if !target.try_exists()? {
            std::io::Seek::rewind(&mut src)?;
            let tmp = dest.join(format!(".import-{}", new_id()));
            let mut out = File::create_new(&tmp)?;
            let result = (|| -> Result<(), RpcError> {
                if io::copy(&mut src, &mut out)? != size {
                    return Err(failed("Codex 源记录长度已变化"));
                }
                out.sync_all()?;
                drop(out);
                if digest(File::open(&tmp)?)? != original {
                    return Err(failed("Codex 源记录内容已变化"));
                }
                // Link within this directory gives atomic create-if-absent on Windows and Unix.
                fs::hard_link(&tmp, &target)?;
                Ok(())
            })();
            fs::remove_file(&tmp)?;
            result?;
        }
        if target.canonicalize()? != dest.canonicalize()?.join(name)
            || digest(checked(&target, id)?.take(size))? != original
        {
            return Err(failed("Codex 旧记录与已有副本冲突，保留两份记录"));
        }
        Ok(Some(Self {
            id: id.into(),
            desktop,
            index: index.into(),
            current_index: index.into(),
            source,
            target,
            original,
        }))
    }

    pub(super) fn verify(&self, thread: &Value, original: bool) -> Result<(), RpcError> {
        let expected = if original { &self.source } else { &self.target };
        if thread["id"] != self.id
            || Path::new(required(thread, "path")?).canonicalize()? != expected.canonicalize()?
        {
            return Err(failed("Codex 返回的线程 ID 或存储位置不匹配"));
        }
        Ok(())
    }

    fn can_archive(&self) -> Result<bool, RpcError> {
        verify_location(
            &self.desktop,
            &json!({"id":self.id,"path":self.source}),
            false,
        )?;
        let root = self
            .current_index
            .parent()
            .and_then(Path::parent)
            .ok_or_else(|| invalid("成员目录无效"))?;
        verify_location(
            &root.join("codex"),
            &json!({"id":self.id,"path":self.target}),
            false,
        )?;
        let old = indexed(&self.index, &self.id)?;
        let new = indexed(&self.current_index.join("codex-state"), &self.id)?;
        let (Some(old), Some(new)) = (old, new) else {
            return Ok(false);
        };
        let src = checked(&self.source, &self.id)?;
        let dst = checked(&self.target, &self.id)?;
        let len = src.metadata()?.len();
        Ok(old.canonicalize()? == self.source
            && new.canonicalize()? == self.target.canonicalize()?
            && self.target.canonicalize()?.starts_with(
                self.index
                    .parent()
                    .and_then(Path::parent)
                    .ok_or_else(|| invalid("Codex 成员目录缺失"))?
                    .join("codex/sessions")
                    .canonicalize()?,
            )
            && dst.metadata()?.len() > len
            && digest(src)? == self.original
            && digest(dst.take(len))? == self.original)
    }

    pub(super) async fn archive(self, turn: &Turn, provider: &Value) -> Result<(), RpcError> {
        let server = Server::archive_reader(&turn.core, provider, &self).await?;
        self.archive_with(turn, server).await
    }

    async fn archive_with(self, turn: &Turn, mut server: Server) -> Result<(), RpcError> {
        let result = async {
            let params = json!({"threadId":self.id});
            let read = server.request("thread/read", params.clone()).await?;
            self.verify(&read["thread"], true)?;
            let allowed = tokio::task::spawn_blocking(move || self.can_archive())
                .await
                .map_err(|_| failed("Codex 归档核对中断"))??;
            if !allowed {
                return Err(failed("Codex 旧记录或副本已变化，保留原件"));
            }
            // Cancellation during process startup, thread/read or the file
            // checks must keep the source in the original user's list.
            turn.check()?;
            server.request("thread/archive", params).await?;
            Ok(())
        }
        .await;
        server.close(false).await;
        result
    }
}
