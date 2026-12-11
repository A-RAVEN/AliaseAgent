use std::{ffi::OsString, path::PathBuf};

pub const USAGE: &str = "Usage: aliasagent-core --worker <exe> [--worker-arg=<value>] --profile test [--port <n>] [Dart core options]";

#[derive(Debug)]
pub struct Options {
    pub worker: PathBuf,
    pub args: Vec<OsString>,
    pub port: u16,
    pub web_root: Option<PathBuf>,
}

pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Options, &'static str> {
    let mut args = args.into_iter();
    let mut worker = None;
    let mut worker_args = Vec::new();
    let mut forwarded = Vec::new();
    let mut profile = None;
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
                if value != "test" {
                    return Err("The Rust listener requires --profile test");
                }
                profile = Some(());
                forwarded.extend([arg, value]);
            }
            Some("--web-root") => {
                let value = args.next().ok_or("--web-root requires a path")?;
                web_root = Some(PathBuf::from(&value));
                forwarded.extend([arg, value]);
            }
            Some("--data-root" | "--config" | "--lock") => {
                let value = args
                    .next()
                    .ok_or("A Dart core option is missing its value")?;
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
    if profile.is_none() {
        return Err("The Rust listener requires --profile test");
    }
    let worker = worker
        .filter(|path| !path.as_os_str().is_empty())
        .ok_or("--worker requires an executable")?;
    worker_args.extend(forwarded);
    Ok(Options {
        worker,
        args: worker_args,
        port: port.unwrap_or(0),
        web_root,
    })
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
            "C:/worker dir/dart.exe",
            "--worker-arg=C:/worker dir/core.dill",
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
        assert_eq!(parsed.worker, PathBuf::from("C:/worker dir/dart.exe"));
        assert_eq!(parsed.port, 0);
        assert_eq!(
            parsed.args,
            [
                "C:/worker dir/core.dill",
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
            ("--profile", "daily"),
            ("--profile", "test"),
        ] {
            assert!(
                options(&["--worker", "dart.exe", "--profile", "test", option, value]).is_err()
            );
        }
        assert!(options(&["--worker", "dart.exe"]).is_err());
    }
}
