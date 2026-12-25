use super::{protocol::Failure, *};
use crate::codex_execution::OwnedJob;
use std::{env, process::Stdio};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin, ChildStdout, Command},
};

pub(super) struct Pipe {
    child: Child,
    job: OwnedJob,
    name: String,
    pid: u32,
    output: BufReader<ChildStdout>,
    input: ChildStdin,
    line: Vec<u8>,
}
fn inherit(key: &str, daily: bool) -> bool {
    let upper = key.to_ascii_uppercase();
    !["KEY", "TOKEN", "SECRET", "PASSWORD"]
        .iter()
        .any(|s| upper.contains(s))
        && (daily
            || (!upper.starts_with("GIT_CONFIG_")
                && !["CREDENTIAL", "CODEX_HOME", "ALIASAGENT_LIVE"]
                    .iter()
                    .any(|s| upper.contains(s))))
}
pub(super) fn executable(config: &Value) -> std::path::PathBuf {
    // Resolve npm-style .cmd shims without concatenating untrusted arguments into a shell command.
    use std::path::{Path, PathBuf};
    let command = config["command"].as_str().unwrap();
    let path = Path::new(command);
    if path.components().count() == 1 {
        let supplied = config["env"]
            .as_object()
            .and_then(|m| m.iter().find(|(k, _)| k.eq_ignore_ascii_case("PATH")))
            .and_then(|(_, v)| v.as_str());
        let paths = supplied
            .map(std::ffi::OsString::from)
            .or_else(|| env::var_os("PATH"))
            .unwrap_or_default();
        for dir in env::split_paths(&paths).filter(|p| p.is_absolute()) {
            let joined = dir.join(command);
            if !cfg!(windows) || path.extension().is_some() {
                if joined.is_file() { return joined; }
                continue;
            }
            for ext in ["exe", "com", "cmd", "bat"] {
                let candidate = joined.with_extension(ext);
                if candidate.is_file() {
                    return candidate;
                }
            }
        }
    }
    if cfg!(windows) && path.extension().is_none() && path.with_extension("exe").is_file() {
        return path.with_extension("exe");
    }
    PathBuf::from(command)
}
impl Pipe {
    pub fn spawn(core: &Core, name: &str, s: &Value) -> Result<Self, String> {
        #[cfg(windows)]
        let mut cmd = Command::new(executable(s));
        #[cfg(not(windows))]
        let mut cmd = Command::new(s["command"].as_str().unwrap());
        cmd.kill_on_drop(true)
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for (key, value) in env::vars_os() {
            if inherit(&key.to_string_lossy(), core.profile == "daily") {
                cmd.env(key, value);
            }
        }
        if core.profile != "daily" {
            cmd.env("CODEX_HOME", core.root.join("codex"));
        }
        if let Some(env) = s["env"].as_object() {
            for (k, v) in env {
                if k.is_empty() || k.contains(['=', '\0']) {
                    return Err("无效的环境变量名称".into());
                }
                cmd.env(k, v.as_str().unwrap());
            }
        }
        if let Some(args) = s["args"].as_array() {
            cmd.args(args.iter().map(|v| v.as_str().unwrap()));
        }
        if let Some(cwd) = s["cwd"].as_str() {
            cmd.current_dir(cwd);
        }
        cmd.env("ALIASAGENT_PROFILE", &core.profile)
            .env("ALIASAGENT_DATA_ROOT", &core.root)
            .env("ALIASAGENT_PROGRAM_ROOT", &core.program)
            .env_remove("ALIASAGENT_PIPE_WORKER")
            .env_remove("ALIASAGENT_PIPE_PORT")
            .env_remove("ALIASAGENT_EXECUTION_VERSION")
            .env_remove("ALIASAGENT_LAUNCH_ID");
        #[cfg(windows)]
        cmd.creation_flags(
            windows_sys::Win32::System::Threading::CREATE_NO_WINDOW
                | windows_sys::Win32::System::Threading::CREATE_SUSPENDED,
        );
        #[cfg(unix)]
        cmd.process_group(0);
        let mut child = cmd.spawn().map_err(|e| format!("无法启动命令: {e}"))?;
        let pid = child.id().ok_or("子进程标识不可用")?;
        let job =
            OwnedJob::attach(&child, pid).map_err(|e| format!("无法管理进程树 pid={pid} {e}"))?;
        // A service can reflect the entire environment on stderr. Count lines
        // without decoding, buffering unbounded lines or trusting alert text.
        let stderr=child.stderr.take().ok_or("缺少 stderr")?;
        let service=name.to_owned();
        tokio::spawn(async move{
            let mut stream=BufReader::new(stderr);
            let mut partial=false;
            while let Ok(buf)=stream.fill_buf().await{
                if buf.is_empty(){break;}
                let len=buf.len();
                for _ in buf.iter().filter(|b|**b==b'\n'){
                    eprintln!("[MCP] {service} stderr: [redacted]");
                }
                partial=buf.last()!=Some(&b'\n');
                stream.consume(len);
            }
            if partial{eprintln!("[MCP] {service} stderr: [redacted]");}
        });
        let input = child.stdin.take().ok_or("缺少 stdin")?;
        let output = BufReader::new(child.stdout.take().ok_or("缺少 stdout")?);
        eprintln!("[MCP] {name} started pid={pid}");
        Ok(Self {
            child,
            job,
            pid,
            name: name.into(),
            input,
            output,
            line: vec![],
        })
    }
    async fn read(&mut self) -> Result<Value, String> {
        loop {
            let buf = self
                .output
                .fill_buf()
                .await
                .map_err(|e| format!("读取 stdout 失败 {e}"))?;
            if buf.is_empty() {
                let status = self.child.try_wait().ok().flatten();
                return Err(match status {
                    Some(s) => format!("子进程已退出 pid={} {s}", self.pid),
                    None => format!("子进程 stdout 已关闭 pid={}", self.pid),
                });
            }
            let end = buf.iter().position(|&b| b == b'\n');
            let count = end.map_or(buf.len(), |n| n + 1);
            if self.line.len() + count > 256 * 1024 * 1024 {
                return Err("stdio 消息超出大小限制".into());
            }
            self.line.extend_from_slice(&buf[..count]);
            self.output.consume(count);
            if end.is_none() {
                continue;
            }
            let v = serde_json::from_slice::<Value>(&self.line);
            self.line.clear();
            if let Ok(v) = v
                && v.is_object()
            {
                return Ok(v);
            }
        }
    }
    pub async fn disconnected(&mut self) -> String {
        loop {
            if let Err(reason) = self.read().await {
                return reason;
            }
        }
    }
    pub async fn send(&mut self, request: &Value) -> Result<Value, Failure> {
        let mut line = request.to_string().into_bytes();
        line.push(b'\n');
        self.input
            .write_all(&line)
            .await
            .map_err(|e| Failure::new(format!("写入 stdin 失败 {e}")))?;
        self.input
            .flush()
            .await
            .map_err(|e| Failure::new(format!("刷新 stdin 失败 {e}")))?;
        if request.get("id").is_none() {
            return Ok(Value::Null);
        }
        loop {
            let response = self.read().await.map_err(Failure::new)?;
            if response["id"] == request["id"] && response["method"].is_null() {
                return Ok(response);
            }
        }
    }
    pub async fn close(mut self, shutdown: Duration) {
        let name = &self.name;
        let pid = self.pid;
        drop(self.input);
        drop(self.output);
        match tokio::time::timeout(shutdown, self.child.wait()).await {
            Ok(Ok(status)) => eprintln!("[MCP] {name} exited pid={pid} {status}"),
            Ok(Err(e)) => eprintln!("[MCP] {name} wait error pid={pid} {e}"),
            Err(_) => eprintln!("[MCP] {name} shutdown timed out pid={pid}"),
        }
        if let Err(e) = self.job.terminate_and_wait().await {
            eprintln!("[MCP] {name} reap error pid={pid} {e}");
            let _ = self.child.start_kill();
        }
        if let Ok(Ok(status)) =
            tokio::time::timeout(Duration::from_secs(10), self.child.wait()).await
        {
            eprintln!("[MCP] {name} reaped pid={pid} {status}");
        } else {
            eprintln!("[MCP] {name} could not confirm child exit pid={pid}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inherited_secrets_do_not_reach_the_stdio_server() {
        assert!(inherit("PATH", false));
        assert!(!inherit("ServiceKey", true));
        assert!(!inherit("secret_token", true));
        assert!(!inherit("Git_Config_Value_0", false));
        assert!(!inherit("codeX_home", false));
        assert!(inherit("codeX_home", true));
    }
}
