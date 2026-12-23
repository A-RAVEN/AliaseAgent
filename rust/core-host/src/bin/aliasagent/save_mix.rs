//! Save from an authorized, immutable version. Do not forward a local destination.
use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};
struct Partial(PathBuf);
impl Drop for Partial {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}
fn fail(e: std::io::Error) -> Error {
    Error::Input(if e.kind() == std::io::ErrorKind::AlreadyExists {
        "文件已存在，已保留原文件和版本，请换个名字另存".into()
    } else {
        format!("另存未完成，已保留原件，请另选位置。{e}")
    })
}
pub async fn save(socket: &mut Socket, method: &str, params: &Value) -> Result<Value> {
    let mut q = params.clone();
    let dest = q.as_object_mut().unwrap().remove("dest").unwrap();
    let path = Path::new(
        dest.as_str()
            .ok_or_else(|| Error::Input("请选择新文件".into()))?,
    );
    if path.file_name().is_none() {
        return Err(Error::Input("请指定新文件名".into()));
    }
    let temp = path.with_file_name(format!(".mix-{}.tmp", uuid::Uuid::new_v4()));
    let file = fs::File::create_new(&temp).map_err(fail)?;
    let partial = Partial(temp);
    let mut output = file;
    let download = method == "video.read";
    let info = if download {
        request(socket, 2, "video.inspect", &q).await?
    } else {
        Value::Null
    };
    let mut offset = 0;
    let mut seq = 3;
    let mut hash = Sha256::new();
    loop {
        q["offset"] = json!(offset);
        let mut r = request(socket, seq, method, &q).await?;
        let data = r
            .as_object_mut()
            .and_then(|m| m.remove(if download { "data" } else { "wav" }))
            .ok_or_else(|| Error::Input("未取得文件".into()))?;
        let b = STANDARD
            .decode(data.as_str().unwrap_or_default())
            .map_err(|e| Error::Input(e.to_string()))?;
        if b.is_empty()
            || if download {
                r["nextOffset"] != offset + b.len()
            } else {
                r["version"] != q["version"] || r["offset"] != offset
            }
        {
            return Err(Error::Input("文件分页校验失败".into()));
        }
        output.write_all(&b).map_err(fail)?;
        hash.update(&b);
        offset += b.len();
        seq += 1;
        if (download && r["eof"] == true) || (!download && r.get("nextOffset").is_none()) {
            if download {
                r = info.clone();
            }
            if r["bytes"] != offset || r["sha256"] != format!("{:x}", hash.finalize()) {
                return Err(Error::Input("文件校验未通过，请重新另存".into()));
            }
            output.sync_all().map_err(fail)?;
            drop(output);
            fs::hard_link(&partial.0, path).map_err(fail)?;
            r["dest"] = dest;
            return Ok(r);
        }
    }
}
