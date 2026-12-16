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

#[cfg(test)]
mod tests;

pub(super) struct Migration {
    pub(super) id: String,
    pub(super) target: PathBuf,
    pub(super) desktop: PathBuf,
    pub(super) index: PathBuf,
    source: PathBuf,
    original: [u8; 32],
}

impl Migration {
    pub(super) async fn prepare(
        core: &Core,
        key: &str,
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
        tokio::task::spawn_blocking(move || Self::copy(&desktop, &index, &home, &id))
            .await
            .map_err(|_| failed("Codex 线程导入任务中断"))?
    }

    fn copy(desktop: &Path, index: &Path, home: &Path, id: &str) -> Result<Option<Self>, RpcError> {
        let Some(path) = indexed(index, id)? else {
            return Ok(None);
        };
        if !desktop.is_dir() || !path.is_file() || !path.is_absolute() {
            return Ok(None);
        }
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
        let old = indexed(&self.index, &self.id)?;
        let new = indexed(&self.index.join("codex-state"), &self.id)?;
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

    pub(super) async fn archive(self, core: &Core, provider: &Value) -> Result<(), RpcError> {
        let mut server = Server::archive_reader(core, provider, &self).await?;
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
            server.request("thread/archive", params).await?;
            Ok(())
        }
        .await;
        server.close().await;
        result
    }
}
