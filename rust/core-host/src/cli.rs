use std::{
    ffi::{OsStr, OsString},
    path::PathBuf,
};

pub const USAGE: &str = "Usage: aliasagent-core --worker <exe> [--worker-arg=<value>] --profile <daily|dev|test> [--port <n>] [--config <path>] [--lock <path>] [--web-root <path>]";

#[derive(Debug)]
pub struct Options {
    pub worker: PathBuf,
    pub args: Vec<OsString>,
    pub profile: OsString,
    pub wait_for_shell: bool,
    pub port: u16,
    pub web_root: Option<PathBuf>,
}

pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Options, &'static str> {
    let mut args = args.into_iter();
    let mut worker = None;
    let mut worker_args = Vec::new();
    let mut forwarded = Vec::new();
    let mut profile = None;
    let mut wait_for_shell = false;
    let mut port = None;
    let mut web_root = None;

    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--worker") => {
                if worker.is_some() {
                    return Err("Duplicate --worker");
                }
                worker = Some(PathBuf::from(
                    args.next().ok_or("--worker requires an executable")?,
                ));
            }
            Some("--wait-for-shell") => {
                if wait_for_shell {
                    return Err("Duplicate --wait-for-shell");
                }
                wait_for_shell = true;
            }
            Some("--port") => {
                if port.is_some() {
                    return Err("Duplicate --port");
                }
                let value = args.next().ok_or("--port requires a value")?;
                port = Some(
                    value
                        .to_str()
                        .and_then(|value| value.parse().ok())
                        .ok_or("--port must be an integer in 0..=65535")?,
                );
                forwarded.extend([arg, value]);
            }
            Some("--profile") => {
                if profile.is_some() {
                    return Err("Duplicate --profile");
                }
                let value = args.next().ok_or("--profile requires a value")?;
                if value != "test" && value != "daily" && value != "dev" {
                    return Err("--profile must be daily, dev, or test");
                }
                profile = Some(value.clone());
                forwarded.extend([arg, value]);
            }
            Some("--web-root") => {
                let value = args.next().ok_or("--web-root requires a path")?;
                web_root = Some(PathBuf::from(&value));
                forwarded.extend([arg, value]);
            }
            Some("--data-root" | "--config" | "--lock") => {
                let value = args.next().ok_or("A core option is missing its value")?;
                forwarded.extend([arg, value]);
            }
            Some("--worker-arg") => return Err("Use --worker-arg=<value>"),
            _ => {
                let bytes = arg.as_encoded_bytes();
                if let Some(value) = bytes.strip_prefix(b"--worker-arg=") {
                    // An ASCII delimiter is a valid boundary in OsString's encoding.
                    worker_args
                        .push(unsafe { OsString::from_encoded_bytes_unchecked(value.to_vec()) });
                } else {
                    forwarded.push(arg);
                }
            }
        }
    }
    let profile = profile.ok_or("The Rust listener requires --profile")?;
    let worker = worker
        .filter(|path| !path.as_os_str().is_empty())
        .ok_or("--worker requires an executable")?;
    worker_args.extend(forwarded);
    Ok(Options {
        worker,
        args: worker_args,
        profile,
        wait_for_shell,
        port: port.unwrap_or(0),
        web_root,
    })
}

/// Packaged runs inherit the desktop's runtime identity. Source runs remain test-only.
pub fn validate_context(
    options: &Options,
    program_root: Option<&OsStr>,
    profile: Option<&OsStr>,
    data_root: Option<&OsStr>,
    launch_id: Option<&OsStr>,
) -> Result<(), &'static str> {
    if profile.is_some_and(|value| value != options.profile) {
        return Err("Core profile differs from the inherited desktop profile");
    }
    if let Some(program_root) = program_root.filter(|value| !value.is_empty()) {
        if !std::path::Path::new(program_root).is_absolute()
            || !data_root.is_some_and(|path| std::path::Path::new(path).is_absolute())
            || !launch_id.is_some_and(|id| !id.is_empty())
            || profile.is_none()
            || options.port == 0
            || !options
                .web_root
                .as_ref()
                .is_some_and(|path| path.is_absolute())
        {
            return Err(
                "Packaged Rust launch requires the desktop runtime context, an explicit port and an absolute Web root",
            );
        }
    } else if options.profile != "test" {
        return Err("The unpackaged Rust listener requires --profile test");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options(args: &[&str]) -> Result<Options, &'static str> {
        parse(args.iter().map(OsString::from))
    }

    #[test]
    fn preserves_worker_argument_boundaries_and_forwarded_order() {
        let parsed = options(&[
            "--worker",
            "C:/worker dir/aliasagent-core.exe",
            "--worker-arg=--native-worker",
            "--config",
            "C:/data dir/config.json",
            "--port",
            "0",
            "--profile",
            "test",
            "--worker-arg=",
            "--future-worker-option",
        ])
        .unwrap();
        assert_eq!(
            parsed.worker,
            PathBuf::from("C:/worker dir/aliasagent-core.exe")
        );
        assert_eq!(parsed.port, 0);
        assert_eq!(
            parsed.args,
            [
                "--native-worker",
                "",
                "--config",
                "C:/data dir/config.json",
                "--port",
                "0",
                "--profile",
                "test",
                "--future-worker-option"
            ]
        );
    }

    #[test]
    fn rejects_invalid_ports_and_profiles() {
        for (option, value) in [
            ("--port", "65536"),
            ("--port", "-1"),
            ("--profile", "bogus"),
            ("--profile", "test"),
        ] {
            assert!(
                options(&[
                    "--worker",
                    "aliasagent-core.exe",
                    "--profile",
                    "test",
                    option,
                    value
                ])
                .is_err()
            );
        }
        assert!(options(&["--worker", "aliasagent-core.exe"]).is_err());
    }

    #[test]
    fn packaged_profiles_require_the_matching_desktop_context() {
        let root = std::env::current_dir().unwrap();
        for profile in ["daily", "dev", "test"] {
            let mut parsed = options(&[
                "--worker",
                "aliasagent-core.exe",
                "--profile",
                profile,
                "--port",
                "1234",
            ])
            .unwrap();
            parsed.web_root = Some(root.join("web/dist"));
            let context = |selected: &str| {
                validate_context(
                    &parsed,
                    Some(root.as_os_str()),
                    Some(OsStr::new(selected)),
                    Some(root.as_os_str()),
                    Some(OsStr::new("launch")),
                )
            };
            assert!(context(profile).is_ok());
            assert!(context("other").is_err());
            assert_eq!(
                validate_context(&parsed, None, None, None, None).is_ok(),
                profile == "test"
            );
        }
    }
}
