//! Private reads are never registered as attachments. Only the current turn
//! keeps the file locator and index, and every use rechecks the bytes and grant.
use super::*;
use crate::native::resources;
use std::path::PathBuf;

#[derive(Clone)]
pub(super) struct Snapshot {
    sid: String,
    member: String,
    run: String,
    path: PathBuf,
    sha: String,
    index: video::Index,
    tool: String,
}
fn bytes(turn: &Turn, path: &Path) -> Result<Vec<u8>, RpcError> {
    let file = resources::ordinary_image(&turn.core.root, path)
        .map_err(|_| invalid("视频路径不可读，请选择本地普通文件"))?;
    resources::bounded_read(&file, video::MAX_BYTES).map_err(|_| invalid("文件不可读或超过 32 MiB"))
}
fn allowed(turn: &Turn, cfg: &Config, tool: &str) -> Result<(), RpcError> {
    turn.check()?;
    for name in ["read_file", tool] {
        if !cfg.names.iter().any(|n| n == name) {
            return Err(invalid("当前成员没有文件或视频读取权限"));
        }
        work::recheck(turn, name)?;
    }
    Ok(())
}
pub(super) fn load(turn: &Turn, id: &str) -> Result<video::Video, RpcError> {
    let s = turn
        .video
        .lock()
        .unwrap()
        .files
        .get(id)
        .cloned()
        .filter(|s| {
            s.sid == turn.sid && Some(s.member.as_str()) == turn.member() && s.run == turn.run_id
        })
        .ok_or_else(|| invalid("私有视频不属于当前成员或已过期，请重新指定 path"))?;
    allowed(
        turn,
        &Config::load(&turn.core, &turn.sid, turn.member())?,
        &s.tool,
    )?;
    let data = bytes(turn, &s.path)?;
    if video::digest(&data) != s.sha {
        return Err(invalid("原文件已改变，请重新指定 path 开始读取"));
    }
    Ok(video::Video {
        id: id.to_owned(),
        sha: s.sha,
        index: s.index,
        bytes: data,
    })
}
pub(super) async fn open(
    turn: &Turn,
    cfg: &Config,
    tool: &str,
    raw: &str,
) -> Result<video::Video, RpcError> {
    allowed(turn, cfg, tool)?;
    let current = Config::load(&turn.core, &turn.sid, turn.member())?;
    allowed(turn, &current, tool)?;
    if !resources::local_name(raw) {
        return Err(invalid("仅支持本地视频文件"));
    }
    let path = cfg.workspace.join(raw);
    let data = bytes(turn, &path)?;
    let sha = video::digest(&data);
    let member = turn
        .member()
        .ok_or_else(|| invalid("需要群成员身份"))?
        .to_owned();
    let scope = json!([turn.sid, member, turn.run_id, path, sha, tool]).to_string();
    let id = format!("private_{}", video::digest(scope.as_bytes()));
    let cached = turn
        .video
        .lock()
        .unwrap()
        .files
        .get(&id)
        .map(|s| s.index.clone());
    let index = match cached {
        Some(index) => index,
        None => {
            let mut stop = turn.stop.clone();
            tokio::select! {_=stop.changed()=>return Err(failed("cancelled")),r=video::probe(&turn.core,&data)=>r?}
        }
    };
    let mut state = turn.video.lock().unwrap();
    if state.files.len() >= 16 && !state.files.contains_key(&id) {
        return Err(invalid("本轮私有视频数量已达上限"));
    }
    state.files.insert(
        id.clone(),
        Snapshot {
            sid: turn.sid.clone(),
            member,
            run: turn.run_id.clone(),
            path,
            sha: sha.clone(),
            index: index.clone(),
            tool: tool.to_owned(),
        },
    );
    Ok(video::Video {
        id,
        sha,
        index,
        bytes: data,
    })
}
