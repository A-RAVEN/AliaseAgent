//! Separate process home for group agents. The host MCP binding keeps the real
//! workspace, current member, and per-operation work authorization.
use super::*;
use std::fs;

pub(super) struct Role {
    pub dir: PathBuf,
    pub group: bool,
    name: String,
    file: PathBuf,
}
impl Role {
    pub fn create(turn: &Turn, system: &str) -> Result<Self, RpcError> {
        let key = format!(
            "{:x}",
            Sha256::digest(json!([turn.sid, turn.member()]).to_string().as_bytes())
        );
        let dir = turn.core.root.join("external").join(&key);
        let group = turn.member().is_some();
        let name = format!("aliasagent-{}", &key[..16]);
        let agents = dir.join(".agents/agents");
        fs::create_dir_all(&agents)?;
        if group {
            fs::create_dir_all(dir.join("home"))?;
        }
        let file = agents.join(format!("{name}.md"));
        let role = Self {
            dir,
            group,
            name,
            file,
        };
        let limits = if group {
            "excludeDefaultComponents: true\ntools: []\ncommandExecutionPolicy: off\n"
        } else {
            ""
        };
        let context = if group {
            "\n\n仅通过 aliasagent MCP 使用本轮工具。群公告和本轮角色以当前轮状态为准。"
        } else {
            ""
        };
        fs::write(
            &role.file,
            format!(
                "---\nname: {}\ndescription: AliasAgent session\nmainAgent: true\nsubagent: false\n{limits}---\n{system}{context}\n",
                role.name
            ),
        )?;
        Ok(role)
    }
    pub fn configure(&self, args: &mut Vec<String>, envs: &mut HashMap<String, String>) {
        args.extend(["--agent".into(), self.name.clone()]);
        if self.group {
            let home = self.dir.join("home").to_string_lossy().into_owned();
            envs.retain(|key, _| {
                !matches!(
                    key.to_ascii_uppercase().as_str(),
                    "HOME" | "USERPROFILE" | "XDG_CONFIG_HOME" | "GEMINI_HOME" | "GEMINI_CLI_HOME"
                )
            });
            envs.insert("HOME".into(), home.clone());
            envs.insert("USERPROFILE".into(), home);
        }
    }
}
impl Drop for Role {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.file);
    }
}
pub(super) fn bridge_request(call: &Value) -> bool {
    // agy 1.5.30 classifies even MCP reads as execute. Require a structured
    // server/tool pair instead of interpreting a tool's display title.
    let raw = &call["rawInput"];
    ["ServerName", "serverName", "server_name", "server"]
        .iter()
        .any(|key| raw[*key] == "aliasagent")
        && raw.get("command").is_none()
        && raw.get("Command").is_none()
        && acp_events::bridge_tool(call).is_some()
}
