//! Lightweight pure-Rust code symbol definition & file outline lookup (`find_symbol`).
//! Zero external crates and zero C++ sidecar ABI changes.
use super::failure;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::UNIX_EPOCH;

const DEFAULT_MAX_RESULTS: usize = 50;
const HARD_MAX_RESULTS: usize = 200;
const MAX_FILE_BYTES: u64 = 2 * 1024 * 1024;
const CACHE_CAPACITY: usize = 4096;
const SIGNATURE_MAX_CHARS: usize = 160;

const SKIP_DIRS: &[&str] = &[
    ".git",
    ".hg",
    ".svn",
    "target",
    "node_modules",
    "build",
    "dist",
    "bin",
    "obj",
    ".vs",
    ".vscode",
    ".idea",
    "__pycache__",
    ".venv",
    "venv",
    "vendor",
    ".next",
    ".nuxt",
    "out",
    "coverage",
    ".cache",
    ".gradle",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lang {
    Rust,
    Cpp,
    CSharp,
    JsTs,
    Python,
    Go,
    PowerShell,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct RawSymbol {
    line: usize,
    kind: &'static str,
    name: String,
    signature: String,
}

#[derive(Debug, Clone)]
struct CachedFile {
    mtime_ns: u128,
    len: u64,
    symbols: Vec<RawSymbol>,
}

static CACHE: OnceLock<Mutex<HashMap<PathBuf, CachedFile>>> = OnceLock::new();

fn detect_lang(path: &Path) -> Option<Lang> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    match ext.as_str() {
        "rs" => Some(Lang::Rust),
        "c" | "cc" | "cpp" | "cxx" | "h" | "hh" | "hpp" | "hxx" | "inl" => Some(Lang::Cpp),
        "cs" => Some(Lang::CSharp),
        "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" => Some(Lang::JsTs),
        "py" | "pyi" => Some(Lang::Python),
        "go" => Some(Lang::Go),
        "ps1" | "psm1" | "psd1" => Some(Lang::PowerShell),
        _ => None,
    }
}

fn should_skip_dir(name: &str) -> bool {
    SKIP_DIRS.iter().any(|skip| skip.eq_ignore_ascii_case(name))
}

fn truncate_signature(line: &str) -> String {
    let trimmed = line.trim();
    if trimmed.chars().count() <= SIGNATURE_MAX_CHARS {
        return trimmed.to_owned();
    }
    let prefix: String = trimmed.chars().take(SIGNATURE_MAX_CHARS - 3).collect();
    format!("{prefix}...")
}

fn is_ident_start(ch: char) -> bool {
    ch.is_ascii_alphabetic() || ch == '_' || ch == '$'
}

fn is_ident_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '_' || ch == '$'
}

fn is_ps_ident_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | ':' | '.')
}

fn take_ident(s: &str) -> Option<&str> {
    let mut chars = s.char_indices();
    let (_, first) = chars.next()?;
    if !is_ident_start(first) {
        return None;
    }
    let mut end = first.len_utf8();
    for (idx, ch) in chars {
        if is_ident_char(ch) {
            end = idx + ch.len_utf8();
        } else {
            break;
        }
    }
    Some(&s[..end])
}

fn take_dotted_ident(s: &str) -> Option<&str> {
    let mut chars = s.char_indices();
    let (_, first) = chars.next()?;
    if !is_ident_start(first) {
        return None;
    }
    let mut end = first.len_utf8();
    for (idx, ch) in chars {
        if is_ident_char(ch) || matches!(ch, '.' | ':') {
            end = idx + ch.len_utf8();
        } else {
            break;
        }
    }
    let result = s[..end].trim_end_matches(['.', ':']);
    (!result.is_empty()).then_some(result)
}

fn strip_word<'a>(s: &'a str, word: &str) -> Option<&'a str> {
    let rest = s.strip_prefix(word)?;
    match rest.chars().next() {
        None => Some(""),
        Some(ch) if ch.is_whitespace() || matches!(ch, '(' | '<' | '{' | ':') => {
            Some(rest.trim_start())
        }
        _ => None,
    }
}

/// Strip comments on a single line while tracking multi-line block comments.
fn strip_c_like_comments(line: &str, in_block: &mut bool) -> String {
    let bytes = line.as_bytes();
    let mut out = String::with_capacity(line.len());
    let mut i = 0;
    let mut quote: Option<u8> = None;
    while i < bytes.len() {
        if *in_block {
            if i + 1 < bytes.len() && bytes[i] == b'*' && bytes[i + 1] == b'/' {
                *in_block = false;
                i += 2;
                out.push(' ');
            } else {
                i += 1;
            }
            continue;
        }
        if let Some(q) = quote {
            if bytes[i] == b'\\' && i + 1 < bytes.len() {
                i += 2;
                continue;
            }
            if bytes[i] == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        if bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            break;
        }
        if bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            *in_block = true;
            i += 2;
            out.push(' ');
            continue;
        }
        if bytes[i] == b'"' || bytes[i] == b'\'' {
            quote = Some(bytes[i]);
            out.push(bytes[i] as char);
            i += 1;
            continue;
        }
        let ch = line[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn strip_ps_comments(line: &str, in_block: &mut bool) -> String {
    let bytes = line.as_bytes();
    let mut out = String::with_capacity(line.len());
    let mut i = 0;
    let mut quote: Option<u8> = None;
    while i < bytes.len() {
        if *in_block {
            if i + 1 < bytes.len() && bytes[i] == b'#' && bytes[i + 1] == b'>' {
                *in_block = false;
                i += 2;
                out.push(' ');
            } else {
                i += 1;
            }
            continue;
        }
        if let Some(q) = quote {
            if bytes[i] == b'`' && i + 1 < bytes.len() {
                i += 2;
                continue;
            }
            if bytes[i] == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        if bytes[i] == b'<' && i + 1 < bytes.len() && bytes[i + 1] == b'#' {
            *in_block = true;
            i += 2;
            out.push(' ');
            continue;
        }
        if bytes[i] == b'#' {
            break;
        }
        if bytes[i] == b'"' || bytes[i] == b'\'' {
            quote = Some(bytes[i]);
            out.push(bytes[i] as char);
            i += 1;
            continue;
        }
        let ch = line[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn strip_py_comment(line: &str, in_triple: &mut Option<&'static str>) -> String {
    if let Some(delim) = *in_triple {
        if let Some(pos) = line.find(delim) {
            *in_triple = None;
            return strip_py_comment(&line[pos + 3..], in_triple);
        }
        return String::new();
    }
    let trimmed = line.trim_start();
    for delim in ["\"\"\"", "'''"] {
        if let Some(rest) = trimmed.strip_prefix(delim) {
            if !rest.contains(delim) {
                *in_triple = Some(delim);
            }
            return String::new();
        }
    }
    let mut out = String::with_capacity(line.len());
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for ch in line.chars() {
        if let Some(q) = quote {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == q {
                quote = None;
            }
            out.push(ch);
            continue;
        }
        if ch == '#' {
            break;
        }
        if ch == '"' || ch == '\'' {
            quote = Some(ch);
        }
        out.push(ch);
    }
    out
}

fn extract_rust(code: &str) -> Option<(&'static str, String)> {
    let mut s = code.trim_start();
    if s.is_empty() || s.starts_with("#[") || s.starts_with("#![") {
        return None;
    }
    // Strip leading visibility and qualifiers.
    loop {
        if let Some(rest) = s.strip_prefix("pub") {
            let after_pub = rest.trim_start();
            if let Some(paren) = after_pub.strip_prefix('(') {
                if let Some(close) = paren.find(')') {
                    s = paren[close + 1..].trim_start();
                    continue;
                }
            } else if rest.chars().next().is_some_and(char::is_whitespace) {
                s = after_pub;
                continue;
            }
        }
        if let Some(rest) = strip_word(s, "default")
            .or_else(|| strip_word(s, "async"))
            .or_else(|| strip_word(s, "unsafe"))
        {
            s = rest;
            continue;
        }
        if let Some(rest) = strip_word(s, "extern") {
            let rest = rest.trim_start();
            if let Some(after_quote) = rest.strip_prefix('"') {
                if let Some(end) = after_quote.find('"') {
                    s = after_quote[end + 1..].trim_start();
                    continue;
                }
            } else if rest.starts_with("fn ") || rest.starts_with("crate ") {
                s = rest;
                continue;
            }
        }
        // `const fn` / `const unsafe fn`
        if let Some(rest) = strip_word(s, "const")
            && (rest.starts_with("fn ") || rest.starts_with("unsafe "))
        {
            s = rest;
            continue;
        }
        break;
    }

    if let Some(rest) = strip_word(s, "fn") {
        return take_ident(rest).map(|n| ("fn", n.to_owned()));
    }
    for kw in ["struct", "enum", "trait", "type", "union"] {
        if let Some(rest) = strip_word(s, kw) {
            return take_ident(rest).map(|n| ("type", n.to_owned()));
        }
    }
    for kw in ["const", "static"] {
        if let Some(rest) = strip_word(s, kw) {
            let rest = strip_word(rest, "mut").unwrap_or(rest);
            return take_ident(rest).map(|n| ("const", n.to_owned()));
        }
    }
    if let Some(rest) = strip_word(s, "mod") {
        return take_ident(rest).map(|n| ("module", n.to_owned()));
    }
    if let Some(rest) = strip_word(s, "macro_rules!") {
        return take_ident(rest).map(|n| ("fn", n.to_owned()));
    }
    None
}

fn is_control_kw(word: &str) -> bool {
    matches!(
        word,
        "if" | "else"
            | "for"
            | "while"
            | "switch"
            | "catch"
            | "return"
            | "sizeof"
            | "alignof"
            | "decltype"
            | "static_assert"
            | "delete"
            | "new"
            | "throw"
            | "case"
            | "do"
            | "try"
            | "lock"
            | "using"
            | "foreach"
            | "fixed"
            | "checked"
            | "unchecked"
            | "nameof"
            | "typeof"
            | "await"
            | "super"
            | "this"
    )
}

fn extract_cpp(code: &str) -> Option<(&'static str, String)> {
    let s = code.trim();
    if s.is_empty() {
        return None;
    }
    if let Some(rest) = s.strip_prefix("#define")
        && rest.chars().next().is_some_and(char::is_whitespace)
    {
        return take_ident(rest.trim_start()).map(|n| ("const", n.to_owned()));
    }
    if s.starts_with('#') {
        return None;
    }
    if let Some(rest) = strip_word(s, "namespace") {
        if rest.starts_with('{') {
            return None;
        }
        return take_dotted_ident(rest).map(|n| ("module", n.to_owned()));
    }
    if let Some(rest) = strip_word(s, "using")
        && let Some(ident) = take_ident(rest)
        && rest[ident.len()..].trim_start().starts_with('=')
    {
        return Some(("type", ident.to_owned()));
    }
    if let Some(rest) = strip_word(s, "typedef")
        && let Some(before_semi) = rest.strip_suffix(';')
    {
        let last = before_semi
            .split(|c: char| !is_ident_char(c))
            .rfind(|t| !t.is_empty());
        if let Some(name) = last {
            return Some(("type", name.to_owned()));
        }
    }
    // class / struct / enum / union definitions (skip bare forward declarations ending in `;`).
    let mut scan = s;
    for prefix in ["template", "static", "inline", "constexpr", "extern"] {
        if prefix == "template" && scan.starts_with("template") {
            if let Some(lt) = scan.find('<')
                && let Some(gt) = scan[lt..].find('>')
            {
                scan = scan[lt + gt + 1..].trim_start();
            }
        } else if let Some(rest) = strip_word(scan, prefix) {
            scan = rest;
        }
    }
    for kw in ["class", "struct", "union", "enum"] {
        if let Some(mut rest) = strip_word(scan, kw) {
            if kw == "enum" {
                rest = strip_word(rest, "class")
                    .or_else(|| strip_word(rest, "struct"))
                    .unwrap_or(rest);
            }
            if let Some(name) = take_ident(rest) {
                let tail = rest[name.len()..].trim();
                // Skip pure forward declarations like `struct Foo;`
                if tail == ";" {
                    return None;
                }
                if tail.is_empty()
                    || tail.starts_with('{')
                    || tail.starts_with(':')
                    || tail.starts_with("final")
                    || tail.starts_with("alignas")
                {
                    return Some(("type", name.to_owned()));
                }
            }
        }
    }
    // Function definitions / declarations: must have `(` and some prefix (return type, qualifier, or `Class::`).
    if let Some(open) = s.find('(') {
        let before = s[..open].trim_end();
        if before.is_empty() || before.contains('=') || before.contains("->") {
            return None;
        }
        // Extract trailing qualified identifier (e.g. `ModelGateway::execute`, `~Foo`, `foo`).
        let name_start = before
            .rfind(|c: char| !(is_ident_char(c) || c == ':' || c == '~'))
            .map_or(0, |idx| idx + 1);
        let candidate = before[name_start..].trim();
        let leaf = candidate.rsplit("::").next().unwrap_or(candidate);
        let leaf_clean = leaf.trim_start_matches('~');
        if candidate.is_empty() || leaf_clean.is_empty() || !is_ident_start(leaf_clean.chars().next()?) {
            return None;
        }
        if is_control_kw(leaf_clean) {
            return None;
        }
        let prefix_before_name = before[..name_start].trim();
        let has_return_or_qual = !prefix_before_name.is_empty() || candidate.contains("::");
        if !has_return_or_qual {
            return None;
        }
        // Avoid matching macro calls or `return foo(`.
        if prefix_before_name
            .split_whitespace()
            .next()
            .is_some_and(is_control_kw)
        {
            return None;
        }
        let after_open = &s[open..];
        let looks_like_def_or_decl = after_open.contains('{')
            || s.ends_with(')')
            || s.ends_with("const")
            || s.ends_with("override")
            || s.ends_with("noexcept")
            || s.ends_with("= 0;")
            || s.ends_with("= default;")
            || s.ends_with("= delete;")
            || s.ends_with(';');
        if looks_like_def_or_decl {
            return Some(("fn", candidate.to_owned()));
        }
    }
    None
}

fn extract_csharp(code: &str) -> Option<(&'static str, String)> {
    let mut s = code.trim();
    if s.is_empty() || s.starts_with('[') || s.starts_with('#') {
        return None;
    }
    if let Some(rest) = strip_word(s, "namespace") {
        return take_dotted_ident(rest).map(|n| ("module", n.to_owned()));
    }
    loop {
        let mut advanced = false;
        for kw in [
            "public", "private", "protected", "internal", "static", "readonly", "sealed",
            "abstract", "partial", "virtual", "override", "async", "extern", "unsafe", "new",
            "ref", "file", "required",
        ] {
            if let Some(rest) = strip_word(s, kw) {
                s = rest;
                advanced = true;
                break;
            }
        }
        if !advanced {
            break;
        }
    }
    for kw in ["class", "struct", "interface", "enum", "record"] {
        if let Some(mut rest) = strip_word(s, kw) {
            if kw == "record" {
                rest = strip_word(rest, "class")
                    .or_else(|| strip_word(rest, "struct"))
                    .unwrap_or(rest);
            }
            return take_ident(rest).map(|n| ("type", n.to_owned()));
        }
    }
    if let Some(rest) = strip_word(s, "delegate") {
        // delegate ReturnType Name(...)
        if let Some(open) = rest.find('(') {
            let before = rest[..open].trim_end();
            let last = before
                .split(|c: char| !is_ident_char(c))
                .rfind(|t| !t.is_empty());
            if let Some(name) = last {
                return Some(("type", name.to_owned()));
            }
        }
    }
    if let Some(rest) = strip_word(s, "const") {
        // const Type Name = ...
        let before_eq = rest.split('=').next().unwrap_or(rest).trim();
        let last = before_eq
            .split(|c: char| !is_ident_char(c))
            .rfind(|t| !t.is_empty());
        if let Some(name) = last {
            return Some(("const", name.to_owned()));
        }
    }
    if let Some(open) = s.find('(') {
        let before = s[..open].trim_end();
        if before.is_empty() || before.contains('=') || before.contains("=>") {
            return None;
        }
        // Strip trailing generic `<T>` on method name.
        let before_no_gen = if before.ends_with('>') {
            before.rfind('<').map_or(before, |lt| before[..lt].trim_end())
        } else {
            before
        };
        let name_start = before_no_gen
            .rfind(|c: char| !is_ident_char(c))
            .map_or(0, |idx| idx + 1);
        let name = &before_no_gen[name_start..];
        let prefix = before_no_gen[..name_start].trim();
        if !name.is_empty()
            && is_ident_start(name.chars().next()?)
            && !is_control_kw(name)
            && !prefix.is_empty()
            && !prefix
                .split_whitespace()
                .next()
                .is_some_and(is_control_kw)
        {
            return Some(("fn", name.to_owned()));
        }
    }
    None
}

fn extract_js_ts(code: &str) -> Option<(&'static str, String)> {
    let mut s = code.trim();
    if s.is_empty() || s.starts_with("import ") || s.starts_with("return ") {
        return None;
    }
    let had_export = strip_word(s, "export").is_some();
    loop {
        let mut advanced = false;
        for kw in [
            "export",
            "default",
            "declare",
            "async",
            "abstract",
            "public",
            "private",
            "protected",
            "static",
            "readonly",
            "override",
        ] {
            if let Some(rest) = strip_word(s, kw) {
                s = rest;
                advanced = true;
                break;
            }
        }
        if !advanced {
            break;
        }
    }
    if let Some(rest) = strip_word(s, "function") {
        let rest = rest.trim_start_matches('*').trim_start();
        return take_ident(rest).map(|n| ("fn", n.to_owned()));
    }
    for kw in ["class", "interface", "type", "enum"] {
        if let Some(rest) = strip_word(s, kw) {
            return take_ident(rest).map(|n| ("type", n.to_owned()));
        }
    }
    for kw in ["namespace", "module"] {
        if let Some(rest) = strip_word(s, kw) {
            return take_ident(rest).map(|n| ("module", n.to_owned()));
        }
    }
    for kw in ["const", "let", "var"] {
        if let Some(rest) = strip_word(s, kw)
            && let Some(name) = take_ident(rest)
        {
            let tail = &rest[name.len()..];
            if let Some(eq_idx) = tail.find('=') {
                let rhs = tail[eq_idx + 1..].trim_start();
                if rhs.starts_with("function")
                    || rhs.starts_with("async function")
                    || rhs.contains("=>")
                {
                    return Some(("fn", name.to_owned()));
                }
                if kw == "const"
                    && (had_export
                        || name
                            .chars()
                            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_'))
                {
                    return Some(("const", name.to_owned()));
                }
            }
            return None;
        }
    }
    // Class / object method shorthand: `name(args) {` or `name(args): Ret {`
    if let Some(ident) = take_ident(s)
        && !is_control_kw(ident)
    {
        let rest = s[ident.len()..].trim_start();
        let after_gen = if let Some(after_lt) = rest.strip_prefix('<') {
            after_lt
                .find('>')
                .map(|gt| after_lt[gt + 1..].trim_start())
                .unwrap_or(rest)
        } else {
            rest
        };
        if after_gen.starts_with('(')
            && let Some(close) = after_gen.rfind(')')
        {
            let tail = after_gen[close + 1..].trim();
            if tail.starts_with('{') || tail.starts_with(':') {
                return Some(("fn", ident.to_owned()));
            }
        }
    }
    None
}

fn extract_python(raw_line: &str, code: &str) -> Option<(&'static str, String)> {
    let s = code.trim();
    if s.is_empty() {
        return None;
    }
    let after_async = strip_word(s, "async").unwrap_or(s);
    if let Some(rest) = strip_word(after_async, "def") {
        return take_ident(rest).map(|n| ("fn", n.to_owned()));
    }
    if let Some(rest) = strip_word(s, "class") {
        return take_ident(rest).map(|n| ("type", n.to_owned()));
    }
    // Module-level UPPER_CASE constant assignment
    let indent = raw_line.len() - raw_line.trim_start().len();
    if indent == 0
        && let Some(name) = take_ident(s)
        && name.len() >= 2
        && name
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
        && name.chars().any(|c| c.is_ascii_uppercase())
    {
        let tail = s[name.len()..].trim_start();
        if (tail.starts_with('=') && !tail.starts_with("==")) || tail.starts_with(':') {
            return Some(("const", name.to_owned()));
        }
    }
    None
}

fn extract_go(code: &str) -> Option<(&'static str, String)> {
    let s = code.trim();
    if s.is_empty() {
        return None;
    }
    if let Some(rest) = strip_word(s, "package") {
        return take_ident(rest).map(|n| ("module", n.to_owned()));
    }
    if let Some(mut rest) = strip_word(s, "func") {
        if rest.starts_with('(')
            && let Some(close) = rest.find(')')
        {
            rest = rest[close + 1..].trim_start();
        }
        return take_ident(rest).map(|n| ("fn", n.to_owned()));
    }
    if let Some(rest) = strip_word(s, "type") {
        return take_ident(rest).map(|n| ("type", n.to_owned()));
    }
    for kw in ["const", "var"] {
        if let Some(rest) = strip_word(s, kw)
            && !rest.starts_with('(')
        {
            return take_ident(rest).map(|n| ("const", n.to_owned()));
        }
    }
    None
}

fn extract_powershell(code: &str) -> Option<(&'static str, String)> {
    let s = code.trim();
    if s.is_empty() {
        return None;
    }
    for kw in ["function", "filter"] {
        if s.len() > kw.len()
            && s[..kw.len()].eq_ignore_ascii_case(kw)
            && s[kw.len()..].chars().next().is_some_and(char::is_whitespace)
        {
            let rest = s[kw.len()..].trim_start();
            let end = rest
                .find(|c: char| !is_ps_ident_char(c))
                .unwrap_or(rest.len());
            let name = rest[..end].trim_end_matches(':');
            if !name.is_empty() {
                return Some(("fn", name.to_owned()));
            }
        }
    }
    for kw in ["class", "enum"] {
        if s.len() > kw.len()
            && s[..kw.len()].eq_ignore_ascii_case(kw)
            && s[kw.len()..].chars().next().is_some_and(char::is_whitespace)
        {
            let rest = s[kw.len()..].trim_start();
            return take_ident(rest).map(|n| ("type", n.to_owned()));
        }
    }
    None
}

fn parse_symbols(lang: Lang, text: &str) -> Vec<RawSymbol> {
    let mut out = Vec::new();
    let mut in_block = false;
    let mut py_triple: Option<&'static str> = None;
    for (idx, raw_line) in text.lines().enumerate() {
        let cleaned = match lang {
            Lang::Python => strip_py_comment(raw_line, &mut py_triple),
            Lang::PowerShell => strip_ps_comments(raw_line, &mut in_block),
            Lang::Rust | Lang::Cpp | Lang::CSharp | Lang::JsTs | Lang::Go => {
                strip_c_like_comments(raw_line, &mut in_block)
            }
        };
        let found = match lang {
            Lang::Rust => extract_rust(&cleaned),
            Lang::Cpp => extract_cpp(&cleaned),
            Lang::CSharp => extract_csharp(&cleaned),
            Lang::JsTs => extract_js_ts(&cleaned),
            Lang::Python => extract_python(raw_line, &cleaned),
            Lang::Go => extract_go(&cleaned),
            Lang::PowerShell => extract_powershell(&cleaned),
        };
        if let Some((kind, name)) = found {
            out.push(RawSymbol {
                line: idx + 1,
                kind,
                name,
                signature: truncate_signature(raw_line),
            });
        }
    }
    out
}

fn scan_file_cached(path: &Path, lang: Lang) -> Vec<RawSymbol> {
    let Ok(meta) = fs::metadata(path) else {
        return Vec::new();
    };
    if !meta.is_file() || meta.len() > MAX_FILE_BYTES {
        return Vec::new();
    }
    let mtime_ns = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos());
    let len = meta.len();
    let key = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(hit) = cache
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .get(&key)
        .filter(|entry| entry.mtime_ns == mtime_ns && entry.len == len)
    {
        return hit.symbols.clone();
    }
    let Ok(bytes) = fs::read(path) else {
        return Vec::new();
    };
    let probe = bytes.len().min(4096);
    if bytes[..probe].contains(&0) {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&bytes);
    let symbols = parse_symbols(lang, &text);
    let mut guard = cache.lock().unwrap_or_else(|p| p.into_inner());
    if guard.len() >= CACHE_CAPACITY {
        guard.clear();
    }
    guard.insert(
        key,
        CachedFile {
            mtime_ns,
            len,
            symbols: symbols.clone(),
        },
    );
    symbols
}

fn rel_display(base: &Path, file: &Path) -> String {
    let rel = file.strip_prefix(base).unwrap_or(file);
    let text = rel.to_string_lossy().replace('\\', "/");
    if text.is_empty() {
        file.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| ".".to_owned())
    } else {
        text
    }
}

fn collect_files(dir: &Path, base: &Path, out: &mut Vec<(String, PathBuf, Lang)>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut subdirs = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_symlink() {
            continue;
        }
        if ft.is_dir() {
            if let Some(name) = entry.file_name().to_str()
                && should_skip_dir(name)
            {
                continue;
            }
            subdirs.push(path);
        } else if ft.is_file()
            && let Some(lang) = detect_lang(&path)
        {
            out.push((rel_display(base, &path), path, lang));
        }
    }
    for sub in subdirs {
        collect_files(&sub, base, out);
    }
}

fn matches_query(name: &str, query: &str, exact: bool) -> bool {
    if exact {
        name == query || name.rsplit("::").next().is_some_and(|leaf| leaf == query)
    } else {
        name.to_ascii_lowercase()
            .contains(&query.to_ascii_lowercase())
    }
}

pub(super) fn run(workspace: &Path, input: &Value) -> Value {
    let query = match input.get("query") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => {
            let trimmed = s.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_owned())
        }
        Some(_) => return failure("query 必须是字符串"),
    };
    let path_arg = match input.get("path") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => {
            let trimmed = s.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_owned())
        }
        Some(_) => return failure("path 必须是字符串"),
    };
    let root_arg = match input.get("root") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => {
            let trimmed = s.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_owned())
        }
        Some(_) => return failure("root 必须是字符串"),
    };
    if path_arg.is_some() && root_arg.is_some() {
        return failure("path 与 root 互斥，请仅指定其中一个");
    }
    let kind_filter = match input.get("kind") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) if s.trim().is_empty() => None,
        Some(Value::String(s)) => match s.trim() {
            k @ ("fn" | "type" | "const" | "module") => Some(k),
            other => {
                return failure(format!(
                    "不支持的 kind \"{other}\"，仅支持 fn / type / const / module"
                ));
            }
        },
        Some(_) => return failure("kind 必须是字符串（fn / type / const / module）"),
    };
    let exact = match input.get("exact") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(_) => return failure("exact 必须是布尔值"),
    };
    let max_results = match input.get("max_results") {
        None | Some(Value::Null) => DEFAULT_MAX_RESULTS,
        Some(v) => match v.as_u64() {
            Some(n) if (1..=HARD_MAX_RESULTS as u64).contains(&n) => n as usize,
            _ => {
                return failure(format!(
                    "max_results 必须是 1..={HARD_MAX_RESULTS} 的正整数"
                ));
            }
        },
    };

    let outline_mode = query.is_none();
    if outline_mode && path_arg.is_none() {
        return failure("query 与 path 不能同时为空；省略 query 时请传入 path 以获取单文件符号大纲");
    }

    let resolve = |raw: &str| {
        let p = Path::new(raw);
        if p.is_absolute() {
            p.to_path_buf()
        } else {
            workspace.join(p)
        }
    };

    let (target, display_base, scope_label) = if let Some(ref p) = path_arg {
        let full = resolve(p);
        let base = if full.is_dir() {
            full.clone()
        } else {
            workspace.to_path_buf()
        };
        (full, base, p.clone())
    } else if let Some(ref r) = root_arg {
        let full = resolve(r);
        (full.clone(), full, r.clone())
    } else {
        (workspace.to_path_buf(), workspace.to_path_buf(), ".".to_owned())
    };

    if !target.exists() {
        return failure(format!("目标路径不存在：{scope_label}"));
    }
    if outline_mode && !target.is_file() {
        return failure(format!(
            "单文件大纲模式要求 path 指向普通文件，但目标是目录：{scope_label}"
        ));
    }

    let mut files = Vec::new();
    if target.is_file() {
        if let Some(lang) = detect_lang(&target) {
            let label = path_arg
                .as_deref()
                .map(|p| p.replace('\\', "/"))
                .unwrap_or_else(|| rel_display(&display_base, &target));
            files.push((label, target.clone(), lang));
        }
    } else {
        collect_files(&target, &display_base, &mut files);
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));

    let mut matched = Vec::new();
    let mut truncated = false;
    'outer: for (rel, full_path, lang) in files {
        let symbols = scan_file_cached(&full_path, lang);
        for sym in symbols {
            if let Some(k) = kind_filter
                && sym.kind != k
            {
                continue;
            }
            if let Some(ref q) = query
                && !matches_query(&sym.name, q, exact)
            {
                continue;
            }
            if matched.len() >= max_results {
                truncated = true;
                break 'outer;
            }
            matched.push(json!({
                "path": rel,
                "line": sym.line,
                "kind": sym.kind,
                "name": sym.name,
                "signature": sym.signature,
            }));
        }
    }

    let mode = if outline_mode { "outline" } else { "search" };
    let mut lines = Vec::with_capacity(matched.len() + 2);
    for item in &matched {
        lines.push(format!(
            "{}:{} [{}] {} — {}",
            item["path"].as_str().unwrap_or(""),
            item["line"].as_u64().unwrap_or(0),
            item["kind"].as_str().unwrap_or(""),
            item["name"].as_str().unwrap_or(""),
            item["signature"].as_str().unwrap_or(""),
        ));
    }
    if lines.is_empty() {
        lines.push(if outline_mode {
            format!("未在 {scope_label} 中识别到符号定义")
        } else {
            format!("未找到匹配 \"{}\" 的符号定义", query.as_deref().unwrap_or(""))
        });
    } else if truncated {
        let next_limit = (max_results * 2).min(HARD_MAX_RESULTS);
        let hint = if let Some(ref q) = query {
            format!(
                "已截断：本次返回 {} 条结果；可限定 path/kind 或增大 max_results（上限 {}），例如 {{\"query\":\"{}\",\"max_results\":{}}}",
                matched.len(),
                HARD_MAX_RESULTS,
                q.replace('"', "\\\""),
                next_limit
            )
        } else {
            format!(
                "已截断：本次返回 {} 条结果；可指定 kind 或增大 max_results（上限 {}），例如 {{\"path\":\"{}\",\"max_results\":{}}}",
                matched.len(),
                HARD_MAX_RESULTS,
                scope_label.replace('"', "\\\""),
                next_limit
            )
        };
        lines.push(hint);
    }

    json!({
        "ok": true,
        "mode": mode,
        "root": scope_label,
        "count": matched.len(),
        "truncated": truncated,
        "symbols": matched,
        "content": lines.join("\n"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "aliasagent-symbols-{tag}-{}",
            uuid::Uuid::new_v4()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn finds_definitions_across_seven_languages_and_skips_comments_and_build_dirs() {
        let root = temp_dir("langs");
        fs::create_dir_all(root.join("src")).unwrap();
        fs::create_dir_all(root.join("target")).unwrap();
        fs::create_dir_all(root.join("node_modules")).unwrap();

        fs::write(
            root.join("src/a.rs"),
            "// fn fake_in_line_comment() {}\n/* struct FakeBlock {} */\npub async fn resolve_output(x: i32) -> i32 { x }\npub struct SymbolEngine;\npub const MAX_ITEMS: usize = 8;\npub mod inner_mod;\n",
        )
        .unwrap();
        fs::write(
            root.join("src/b.cpp"),
            "#define ENGINE_FLAG 1\nnamespace engine {\nstruct ForwardOnly;\nclass ModelGateway {\npublic:\n    int execute(int n);\n};\nint ModelGateway::execute(int n) { return n; }\n}\n",
        )
        .unwrap();
        fs::write(
            root.join("src/c.cs"),
            "namespace App.Core;\npublic sealed class ShellRunner {\n    public const int Port = 16705;\n    public async Task RunAsync() {}\n}\n",
        )
        .unwrap();
        fs::write(
            root.join("src/d.ts"),
            "export interface PanelProps { id: string }\nexport const buildSummary = (n: number) => n;\nexport function renderCard() {}\nexport const MAX_CARDS = 10;\n",
        )
        .unwrap();
        fs::write(
            root.join("src/e.py"),
            "\"\"\"\ndef doc_ignored():\n    pass\n\"\"\"\nDEFAULT_LIMIT = 50\nclass WorkerPool:\n    async def run_job(self):\n        pass\n",
        )
        .unwrap();
        fs::write(
            root.join("src/f.go"),
            "package gateway\ntype Router struct{}\nfunc (r *Router) Handle() {}\nconst MaxRetries = 3\n",
        )
        .unwrap();
        fs::write(
            root.join("src/g.ps1"),
            "<#\nfunction Ignored-Block {}\n#>\nfunction Invoke-ReleaseInstall {\n    param($Path)\n}\nclass ReleasePlan {}\n",
        )
        .unwrap();
        // Ignored build artifacts & binary file
        fs::write(
            root.join("target/generated.rs"),
            "pub fn resolve_output() {}\n",
        )
        .unwrap();
        fs::write(
            root.join("node_modules/lib.ts"),
            "export function renderCard() {}\n",
        )
        .unwrap();
        fs::write(root.join("src/bin.rs"), b"pub fn bin_fn() {}\0\x01\x02").unwrap();

        let rust_fn = run(&root, &json!({"query": "resolve_output", "kind": "fn"}));
        assert_eq!(rust_fn["ok"], true);
        assert_eq!(rust_fn["count"], 1);
        assert_eq!(rust_fn["symbols"][0]["path"], "src/a.rs");
        assert_eq!(rust_fn["symbols"][0]["line"], 3);
        assert_eq!(rust_fn["symbols"][0]["name"], "resolve_output");

        let commented = run(&root, &json!({"query": "fake_in_line_comment"}));
        assert_eq!(commented["count"], 0);
        let block_commented = run(&root, &json!({"query": "FakeBlock"}));
        assert_eq!(block_commented["count"], 0);
        let py_doc = run(&root, &json!({"query": "doc_ignored"}));
        assert_eq!(py_doc["count"], 0);
        let ps_block = run(&root, &json!({"query": "Ignored-Block"}));
        assert_eq!(ps_block["count"], 0);
        let bin_hit = run(&root, &json!({"query": "bin_fn"}));
        assert_eq!(bin_hit["count"], 0);

        // C++ forward decl skipped, class + method found
        assert_eq!(run(&root, &json!({"query": "ForwardOnly"}))["count"], 0);
        assert_eq!(
            run(&root, &json!({"query": "ModelGateway", "kind": "type"}))["count"],
            1
        );
        assert_eq!(
            run(&root, &json!({"query": "execute", "kind": "fn", "exact": true}))["count"],
            2
        );
        assert_eq!(
            run(&root, &json!({"query": "ENGINE_FLAG", "kind": "const"}))["count"],
            1
        );

        // C#, TS, Python, Go, PowerShell
        assert_eq!(run(&root, &json!({"query": "ShellRunner"}))["count"], 1);
        assert_eq!(run(&root, &json!({"query": "RunAsync", "kind": "fn"}))["count"], 1);
        assert_eq!(run(&root, &json!({"query": "PanelProps", "kind": "type"}))["count"], 1);
        assert_eq!(run(&root, &json!({"query": "buildSummary", "kind": "fn"}))["count"], 1);
        assert_eq!(run(&root, &json!({"query": "renderCard", "kind": "fn"}))["count"], 1);
        assert_eq!(run(&root, &json!({"query": "WorkerPool", "kind": "type"}))["count"], 1);
        assert_eq!(run(&root, &json!({"query": "run_job", "kind": "fn"}))["count"], 1);
        assert_eq!(run(&root, &json!({"query": "DEFAULT_LIMIT", "kind": "const"}))["count"], 1);
        assert_eq!(run(&root, &json!({"query": "Router", "kind": "type"}))["count"], 1);
        assert_eq!(run(&root, &json!({"query": "Handle", "kind": "fn"}))["count"], 1);
        assert_eq!(
            run(&root, &json!({"query": "Invoke-ReleaseInstall", "kind": "fn"}))["count"],
            1
        );
        assert_eq!(run(&root, &json!({"query": "ReleasePlan", "kind": "type"}))["count"], 1);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn outline_mode_truncation_and_validation_work() {
        let root = temp_dir("outline");
        let file = root.join("mod.rs");
        fs::write(
            &file,
            "pub mod sub;\npub struct Alpha;\npub fn beta() {}\npub fn gamma() {}\n",
        )
        .unwrap();

        let outline = run(&root, &json!({"path": "mod.rs"}));
        assert_eq!(outline["ok"], true);
        assert_eq!(outline["mode"], "outline");
        assert_eq!(outline["count"], 4);
        assert_eq!(outline["truncated"], false);
        assert_eq!(outline["symbols"][0]["line"], 1);
        assert_eq!(outline["symbols"][3]["name"], "gamma");

        let truncated = run(&root, &json!({"path": "mod.rs", "max_results": 2}));
        assert_eq!(truncated["ok"], true);
        assert_eq!(truncated["count"], 2);
        assert_eq!(truncated["truncated"], true);
        assert!(
            truncated["content"]
                .as_str()
                .unwrap()
                .contains("本次返回 2 条结果")
        );
        assert!(
            truncated["content"]
                .as_str()
                .unwrap()
                .contains("\"max_results\":4")
        );

        // Validation errors
        assert_eq!(run(&root, &json!({}))["ok"], false);
        assert_eq!(
            run(&root, &json!({"query": "beta", "path": "mod.rs", "root": "."}))["ok"],
            false
        );
        assert_eq!(run(&root, &json!({"query": "beta", "kind": "invalid"}))["ok"], false);
        assert_eq!(run(&root, &json!({"query": "beta", "max_results": 0}))["ok"], false);
        assert_eq!(run(&root, &json!({"query": "beta", "max_results": 201}))["ok"], false);
        assert_eq!(run(&root, &json!({"path": "."}))["ok"], false);
        assert_eq!(run(&root, &json!({"path": "missing.rs"}))["ok"], false);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn cache_invalidates_when_file_changes() {
        let root = temp_dir("cache");
        let file = root.join("live.rs");
        fs::write(&file, "pub fn first_name() {}\n").unwrap();
        let before = run(&root, &json!({"query": "first_name"}));
        assert_eq!(before["count"], 1);

        std::thread::sleep(Duration::from_millis(20));
        fs::write(&file, "pub fn first_name_changed_longer() {}\n").unwrap();
        let after = run(&root, &json!({"query": "first_name_changed_longer"}));
        assert_eq!(after["count"], 1);
        assert_eq!(
            run(&root, &json!({"query": "first_name", "exact": true}))["count"],
            0
        );

        let _ = fs::remove_dir_all(&root);
    }
}
