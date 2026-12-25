//! Read launch metadata only. Never execute a command to guess its type.
use super::{Value, stdio};
use std::path::{Path, PathBuf};

#[cfg(windows)]
fn node_image(path: &Path) -> bool {
    use std::{os::windows::ffi::OsStrExt, ptr, slice};
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
    };
    let wide: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: the version query keeps all buffers alive for the entire read.
    // VerQueryValueW returns a pointer into the version block, with lengths in
    // bytes for translations and UTF-16 code units for the individual strings.
    unsafe {
        let size = GetFileVersionInfoSizeW(wide.as_ptr(), ptr::null_mut());
        if size == 0 {
            return false;
        }
        let mut data = vec![0u32; (size as usize).div_ceil(4)];
        if GetFileVersionInfoW(wide.as_ptr(), 0, size, data.as_mut_ptr().cast()) == 0 {
            return false;
        }
        let query = |key: &str| {
            let key: Vec<_> = key.encode_utf16().chain([0]).collect();
            let mut p = ptr::null_mut();
            let mut len = 0;
            let ok = VerQueryValueW(data.as_ptr().cast(), key.as_ptr(), &mut p, &mut len);
            (ok != 0 && !p.is_null()).then_some((p.cast::<u16>(), len as usize))
        };
        let Some((table, n)) = query(r"\VarFileInfo\Translation") else {
            return false;
        };
        slice::from_raw_parts(table, n / 2)
            .chunks_exact(2)
            .any(|pair| {
                let field = |name| {
                    query(&format!(
                        r"\StringFileInfo\{:04x}{:04x}\{name}",
                        pair[0], pair[1]
                    ))
                    .map(|(p, n)| {
                        String::from_utf16_lossy(slice::from_raw_parts(p, n))
                            .trim_end_matches('\0')
                            .to_owned()
                    })
                };
                field("ProductName").as_deref() == Some("Node.js")
                    && field("InternalName").as_deref() == Some("node")
                    && field("OriginalFilename").is_some_and(|f| f.eq_ignore_ascii_case("node.exe"))
            })
    }
}

#[cfg(not(windows))]
fn node_image(path: &Path) -> bool {
    // Use package-installed interpreter contents rather than the spelling of an arbitrary command.
    ["/usr/bin/node", "/usr/local/bin/node"]
        .iter()
        .any(|installed| {
            let Ok(meta) = std::fs::metadata(installed) else {
                return false;
            };
            path.metadata().is_ok_and(|file| file.len() == meta.len())
                && std::fs::read(installed)
                    .is_ok_and(|bytes| std::fs::read(path).is_ok_and(|b| bytes == b))
        })
}

fn options(config: &Value) -> String {
    config["env"]
        .as_object()
        .and_then(|o| {
            o.iter().find(|(k, _)| {
                *k == "NODE_OPTIONS" || cfg!(windows) && k.eq_ignore_ascii_case("NODE_OPTIONS")
            })
        })
        .and_then(|(_, v)| v.as_str().map(str::to_owned))
        .unwrap_or_else(|| std::env::var("NODE_OPTIONS").unwrap_or_default())
}

enum Entry<'a> {
    Exit,
    Empty,
    Module,
    Script(&'a str),
}

fn entry<'a>(args: impl Iterator<Item = &'a str>, env: bool) -> Entry<'a> {
    let mut it = args.peekable();
    let mut result = Entry::Empty;
    while let Some(arg) = it.next() {
        if arg.trim().is_empty() {
            continue;
        }
        let (flag, value) = arg
            .split_once('=')
            .map_or((arg, None), |(k, v)| (k, Some(v)));
        match flag {
            "--version" | "-v" | "--help" | "-h" | "-p" | "--print" | "--check" | "-c"
            | "--v8-options" => return Entry::Exit,
            "-e" | "--eval" if env => return Entry::Exit,
            "-r"
            | "--require"
            | "--import"
            | "--loader"
            | "--experimental-loader"
            | "-e"
            | "--eval" => {
                if value
                    .or_else(|| it.next())
                    .is_none_or(|s| s.trim().trim_matches('"').is_empty())
                {
                    return Entry::Exit;
                }
                result = Entry::Module;
            }
            "--" if matches!(result, Entry::Module) => return result,
            "--" if !env => {
                return it
                    .next()
                    .filter(|s| !s.trim().is_empty() && *s != "-")
                    .map(Entry::Script)
                    .unwrap_or(result);
            }
            "--title"
            | "--conditions"
            | "-C"
            | "--env-file"
            | "--env-file-if-exists"
            | "--max-old-space-size"
            | "--redirect-warnings"
            | "--diagnostic-dir"
            | "--report-dir"
            | "--report-directory"
            | "--report-filename"
            | "--openssl-config"
            | "--icu-data-dir"
            | "--input-type"
            | "--inspect-port"
            | "--trace-event-categories"
            | "--trace-event-file-pattern"
            | "--max-http-header-size"
            | "--stack-trace-limit"
            | "--heapsnapshot-signal"
            | "--dns-result-order"
            | "--unhandled-rejections"
                if value.is_none() =>
            {
                it.next();
            }
            _ if !env && !arg.starts_with('-') => {
                return if matches!(result, Entry::Module) {
                    result
                } else {
                    Entry::Script(arg)
                };
            }
            _ => {}
        }
    }
    result
}

// NODE_OPTIONS uses double-quoted spans, with escaping inside a span.
// Keep an empty quoted argument so it cannot consume the following flag.
fn option_words(source: &str) -> Option<Vec<String>> {
    let mut chars = source.chars();
    let mut quoted = false;
    let mut args = Vec::new();
    let mut word = None;
    while let Some(ch) = chars.next() {
        if ch == ' ' && !quoted {
            if let Some(value) = word.take() {
                args.push(value);
            }
            continue;
        }
        let part = word.get_or_insert_with(String::new);
        match ch {
            '"' => quoted = !quoted,
            '\\' if quoted => part.push(chars.next()?),
            c => part.push(c),
        }
    }
    if quoted {
        return None;
    }
    args.extend(word);
    Some(args)
}

fn launch_entry(config: &Value) -> Entry<'_> {
    let argv = entry(
        config["args"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str),
        false,
    );
    if matches!(argv, Entry::Exit) {
        return argv;
    }
    let Some(words) = option_words(&options(config)) else {
        return Entry::Exit;
    };
    match entry(words.iter().map(String::as_str), true) {
        Entry::Module => Entry::Module,
        Entry::Exit => Entry::Exit,
        _ => argv,
    }
}
pub(super) fn bare_node(config: &Value) -> bool {
    matches!(launch_entry(config), Entry::Empty | Entry::Exit)
        && node_image(&stdio::executable(config))
}

// Match the actual installed bin contract rather than the alias selected by the caller.
pub(super) fn filesystem(config: &Value) -> bool {
    if !config["command"].is_string() || !node_image(&stdio::executable(config)) {
        return false;
    }
    let Entry::Script(script) = launch_entry(config) else {
        return false;
    };
    let script = PathBuf::from(config["cwd"].as_str().unwrap_or(".")).join(script);
    let Ok(bin) = script.canonicalize() else {
        return false;
    };
    for dir in bin.ancestors().skip(1) {
        let Ok(data) = std::fs::read(dir.join("package.json")) else {
            continue;
        };
        let Ok(package) = serde_json::from_slice::<Value>(&data) else {
            return false;
        };
        return package["name"] == "@modelcontextprotocol/server-filesystem"
            && package["bin"]["mcp-server-filesystem"]
                .as_str()
                .is_some_and(|path| {
                    dir.join(path)
                        .canonicalize()
                        .is_ok_and(|p| p == bin && p.starts_with(dir))
                });
    }
    false
}

#[test]
fn eval_options_are_not_preloads_or_script_paths() {
    assert!(matches!(
        entry(["--eval=cmd"].into_iter(), true),
        Entry::Exit
    ));
    assert!(matches!(
        entry(["-e", "f()", "--", "index.js"].into_iter(), false),
        Entry::Module
    ));
    assert!(matches!(
        entry(["--require", "pre.js", "--", "index.js"].into_iter(), false),
        Entry::Module
    ));
}
