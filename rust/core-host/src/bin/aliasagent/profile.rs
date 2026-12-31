use super::{Error, Result, connection, positive_integer};
use serde_json::Value;
use std::{
    env, fs,
    path::{Component, Path, PathBuf},
};

#[derive(Default, Debug)]
pub(super) struct Options {
    pub help: bool,
    profile: Option<String>,
    port: Option<u16>,
    config: Option<PathBuf>,
}

pub(super) struct Endpoint {
    pub profile: String,
    pub port: u16,
    pub root: Option<PathBuf>,
    pub explicit_port: Option<u16>,
    pub explicit_config: Option<PathBuf>,
}

fn profile_name(value: &str) -> Result<String> {
    match value {
        "dev" | "daily" | "test" => Ok(value.to_owned()),
        _ => Err(Error::Input(format!("Unknown profile: {value}"))),
    }
}

impl Options {
    pub fn parse(args: &[String]) -> Result<Self> {
        let mut result = Self::default();
        let mut iter = args.iter();
        let mut unsupported = false;
        while let Some(arg) = iter.next() {
            let mut next = || {
                iter.next().ok_or_else(|| {
                    Error::Input(format!("{arg} 需要一个参数（收到的命令里它是最后一个）"))
                })
            };
            match arg.as_str() {
                "-h" | "--help" => result.help = true,
                "--profile" if result.profile.is_some() => {
                    return Err(Error::Input("Duplicate --profile".into()));
                }
                "--profile" => result.profile = Some(profile_name(next()?)?),
                "--config" => result.config = Some(PathBuf::from(next()?)),
                "--port" => {
                    let raw = next()?;
                    result.port = Some(
                        positive_integer(raw)
                            .and_then(|v| u16::try_from(v).ok())
                            .ok_or_else(|| {
                                Error::Input(format!(
                                    "--port 必须是 0–65535 的整数，收到 \"{raw}\""
                                ))
                            })?,
                    );
                }
                "--data-root" | "--lock" | "--web-root" => {
                    next()?;
                    unsupported = true;
                }
                _ => return Err(Error::Input(format!("未知参数：{arg}"))),
            }
        }
        if unsupported && !result.help {
            return Err(Error::Input(super::usage()));
        }
        Ok(result)
    }

    pub fn offline_profile(&self) -> Result<String> {
        let env_profile = env::var("ALIASAGENT_PROFILE").ok();
        profile_name(
            self.profile
                .as_deref()
                .or(env_profile.as_deref())
                .unwrap_or("daily"),
        )
    }

    pub fn endpoint(self) -> Result<Endpoint> {
        let env_profile = env::var("ALIASAGENT_PROFILE").ok();
        let profile = profile_name(
            self.profile
                .as_deref()
                .or(env_profile.as_deref())
                .unwrap_or("daily"),
        )?;
        let home = env::home_dir().ok_or_else(|| Error::Input("无法定位用户目录".into()))?;
        let daily = canonical(&home.join(".aliasagent"))?;
        let dev = canonical(&home.join(".aliasagent-dev"))?;
        let program = env::var_os("ALIASAGENT_PROGRAM_ROOT")
            .map(|p| canonical(Path::new(&p)))
            .transpose()?;
        let inherited = if self.profile.is_none() || env_profile.as_ref() == Some(&profile) {
            env::var_os("ALIASAGENT_DATA_ROOT")
                .map(|p| canonical(Path::new(&p)))
                .transpose()?
        } else {
            None
        };
        // A manually targeted test port may have no inherited disposable data
        // root. Never infer a persistent root or create a directory for the CLI.
        let check_root =
            profile != "test" || (env_profile.as_deref() == Some("test") && inherited.is_some());
        let root = inherited.or_else(|| match profile.as_str() {
            "dev" => Some(dev.clone()),
            "daily" => Some(daily.clone()),
            _ => None,
        });
        if let Some(root) = &root {
            if profile != "daily" {
                isolated(root, &daily)?;
            }
            if profile == "test" {
                isolated(root, &dev)?;
            }
            if let Some(program) = &program {
                isolated(root, program)?;
            }
        }
        let explicit_port = self.port;
        let explicit_config_supplied = self.config.is_some();
        let config = match self.config {
            Some(path) if profile == "daily" => {
                let path = std::path::absolute(path).map_err(connection)?;
                Some(canonical(&path)?)
            }
            Some(path) => Some(canonical(&path)?),
            None => root
                .as_ref()
                .map(|r| canonical(&r.join("config.json")))
                .transpose()?,
        };
        if let Some(path) = &config {
            if profile != "daily" {
                if !root
                    .as_ref()
                    .is_some_and(|r| contains(r, path) && !equal(r, path))
                {
                    return Err(Error::Input(
                        "Override must be inside the profile data root".into(),
                    ));
                }
                if path.is_file() && shared_file(path)? {
                    return Err(Error::Input(
                        "Profile path aliases a persistent data file".into(),
                    ));
                }
            }
            if program.as_ref().is_some_and(|p| contains(p, path)) {
                return Err(Error::Input(
                    "Override conflicts with the program root".into(),
                ));
            }
        }
        // The worker is the only configuration writer. Port discovery never
        // applies defaults or rewrites old provider records on disk.
        let port = self
            .port
            .or_else(|| config.as_deref().and_then(configured_port))
            .unwrap_or(match profile.as_str() {
                "daily" => 16705,
                "dev" => 16706,
                _ => 0,
            });
        if port == 0 {
            return Err(Error::Input(
                "连接需要实际监听端口，请用 --port 指定".into(),
            ));
        }
        Ok(Endpoint {
            profile,
            port,
            root: if check_root { root } else { None },
            explicit_port,
            explicit_config: if explicit_config_supplied { config } else { None },
        })
    }
}

fn configured_port(path: &Path) -> Option<u16> {
    let raw = fs::read_to_string(path).ok()?;
    let config: Value = serde_json::from_str(raw.trim_start_matches('\u{feff}')).ok()?;
    u16::try_from(config["core"]["port"].as_u64()?)
        .ok()
        .filter(|p| *p > 0)
}

#[cfg(windows)]
fn shared_file(path: &Path) -> Result<bool> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
    };
    let file = fs::File::open(path).map_err(connection)?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the file outlives this call and info is writable.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(connection(std::io::Error::last_os_error()));
    }
    Ok(info.nNumberOfLinks > 1)
}

#[cfg(not(windows))]
fn shared_file(path: &Path) -> Result<bool> {
    use std::os::unix::fs::MetadataExt;
    Ok(fs::metadata(path).map_err(connection)?.nlink() > 1)
}

// Resolve the deepest existing ancestor. This handles junctions and profiles
// whose first launch has not yet created the data or configuration directory.
fn canonical(input: &Path) -> Result<PathBuf> {
    let invalid = || Error::Input(format!("Invalid absolute path: {}", input.display()));
    if !input.is_absolute() {
        return Err(invalid());
    }
    let mut path = PathBuf::new();
    for component in input.components() {
        match component {
            Component::ParentDir => {
                path.pop();
            }
            Component::CurDir => (),
            Component::Normal(name)
                if cfg!(windows) && {
                    let s = name.to_string_lossy();
                    s.contains(':') || s.ends_with([' ', '.'])
                } =>
            {
                return Err(invalid());
            }
            part => path.push(part),
        }
    }
    let mut missing = Vec::new();
    loop {
        match path.symlink_metadata() {
            Ok(_) => break,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                missing.push(path.file_name().ok_or_else(invalid)?.to_owned());
                if !path.pop() {
                    return Err(invalid());
                }
            }
            Err(_) => return Err(invalid()),
        }
    }
    let mut resolved = fs::canonicalize(path).map_err(|_| invalid())?;
    for name in missing.into_iter().rev() {
        resolved.push(name);
    }
    Ok(resolved)
}

fn normalized(path: &Path) -> PathBuf {
    if cfg!(windows) {
        let s = path.to_string_lossy().replace('/', "\\").to_lowercase();
        if let Some(share) = s.strip_prefix(r"\\?\unc\") {
            return PathBuf::from(format!(r"\\{share}"));
        }
        PathBuf::from(s.strip_prefix(r"\\?\").unwrap_or(&s))
    } else {
        path.to_owned()
    }
}

fn contains(root: &Path, path: &Path) -> bool {
    normalized(path).starts_with(normalized(root))
}

fn equal(root: &Path, other: &Path) -> bool {
    normalized(root) == normalized(other)
}

fn isolated(path: &Path, protected: &Path) -> Result<()> {
    if contains(path, protected) || contains(protected, path) {
        return Err(Error::Input(format!(
            "profile data root overlaps protected directory: {}",
            path.display()
        )));
    }
    Ok(())
}

impl Endpoint {
    pub fn url(&self) -> String {
        format!("ws://127.0.0.1:{}/ws", self.port)
    }

    pub fn verify(&self, ping: &Value) -> Result<()> {
        if ping["ok"] != true
            || ping["service"] != "alias-agent-headless-core"
            || ping["protocolVersion"] != 1
            || ping["profile"] != self.profile.as_str()
        {
            return Err(connection("核心身份不匹配"));
        }
        if let Some(expected) = &self.root
            && !ping["dataRoot"]
                .as_str()
                .is_some_and(|root| equal(expected, Path::new(root)))
        {
            return Err(connection(format!(
                "核心数据根不匹配：期望 {}",
                expected.display()
            )));
        }
        Ok(())
    }
}
