//! Shared privacy boundary for diagnostic text and the desktop's rotating log.
use std::{
    borrow::Cow,
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex, OnceLock},
    time::SystemTime,
};

use regex::Regex;
use serde_json::Value;

const LIMIT: u64 = 128 * 1024;
const ENTRY: usize = 4096;
const NESTED_JSON_DEPTH: usize = 3;
static LOG: OnceLock<Mutex<PathBuf>> = OnceLock::new();
static ACCOUNT_NAMES: OnceLock<Vec<String>> = OnceLock::new();

// Common account or folder names that would corrupt normal diagnostic prose if masked globally.
const COMMON_NAMES: [&str; 24] = [
    "admin",
    "administrator",
    "user",
    "users",
    "root",
    "home",
    "guest",
    "owner",
    "default",
    "public",
    "runner",
    "staff",
    "wheel",
    "nobody",
    "system",
    "local",
    "service",
    "test",
    "dev",
    "app",
    "mac",
    "windows",
    "linux",
    "takeworks",
];

// Drop the rest of a credential line, including nested JSON, spaces and cookie pairs.
// Ordinary usage counters like "tokens": 12 do not contain a credential.
static SECRET: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r#"(?ix)
    (?:authorization|bearer\b|basic\s+[a-z0-9+/]{6}|cookie|x-amz-|x-goog-|signature|password|passwd|private[_ -]?key|secret|credential|api[_ -]?key|access[_ -]?key|token(?:\b|[_-])|session(?:[_ -]?(?:id|key)|\b)|\b(?:key|auth|sid|jwt|pwd|passphrase|refresh|pat)\b|[?&](?:sig|auth|code|policy)=)
    |(?:sk[-_]|rk-|pk_live_|npm_|hf_|pypi-|gsk_|gh[pousr]_|github_pat_|glpat-|xox[baprs]-|AIza|AKIA|ASIA|ya29\.|eyJ)[a-z0-9_./+-]{5,}
    |[a-z0-9_+=-]{32,}"#).unwrap()
});
static PRIVATE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r#"(?ix)(?:[a-z][a-z0-9+.-]*:/{2,}|www\.)[^\s"<>]+|[^\s"<>]*@[^\s"<>]+|(?:[a-z]:)?/+(?:users|home|documents\ and\ settings|profiles)/+[^/\r\n"]+|[^\s"<>]+\?[^\s"<>]*="#).unwrap()
});
// Replace structured identifiers in place so the rest of a diagnostic line stays readable.
static ID: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b(?:[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}|tw-[0-9a-f]{32}|v-[0-9a-f]{4,})\b",
    )
    .unwrap()
});
// Mask owner and group columns in `ls -l` output regardless of which user owns the file.
static LS_LONG: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?m)(^|\s)([-bcdlps][r-][w-][xsStT-][r-][w-][xsStT-][r-][w-][xtT-][@+.]?\s+\d+\s+)\S+(\s+)\S+")
        .unwrap()
});
static ESCAPE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\\+u([0-9a-f]{4})|%([0-9a-f]{2})").unwrap());

/// Redact before storing, presenting, or sending using the current machine's account names.
pub fn hide(text: &str) -> String {
    let names = default_names();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    hide_with_names(text, &refs)
}

/// Redact before storing, presenting, or sending, also masking any supplied account names as whole words.
pub fn hide_with_names(text: &str, names: &[&str]) -> String {
    Redactor::with_names(names).clean(text)
}

fn default_names() -> &'static [String] {
    ACCOUNT_NAMES.get_or_init(|| {
        let mut raw = Vec::new();
        for key in ["USER", "USERNAME"] {
            if let Ok(value) = std::env::var(key) {
                raw.push(value);
            }
        }
        for key in ["HOME", "USERPROFILE"] {
            if let Ok(value) = std::env::var(key) {
                let trimmed = value.trim_end_matches(['/', '\\']);
                if let Some(last) = trimmed.rsplit(['/', '\\']).next() {
                    raw.push(last.to_owned());
                }
            }
        }
        filter_names(raw.iter().map(String::as_str))
    })
}

fn filter_names<'a>(names: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for raw in names {
        let name = raw.trim();
        if name.chars().count() < 3 {
            continue;
        }
        let lower = name.to_ascii_lowercase();
        if COMMON_NAMES.contains(&lower.as_str()) {
            continue;
        }
        if !out.iter().any(|existing| existing.eq_ignore_ascii_case(name)) {
            out.push(name.to_owned());
        }
    }
    out
}

fn compile_names(names: &[&str]) -> Vec<Regex> {
    filter_names(names.iter().copied())
        .into_iter()
        .filter_map(|name| {
            let escaped = regex::escape(&name);
            let lead = if name.chars().next().is_some_and(char::is_alphanumeric) { r"\b" } else { "" };
            let tail = if name.chars().last().is_some_and(char::is_alphanumeric) { r"\b" } else { "" };
            Regex::new(&format!(r"(?i){lead}{escaped}{tail}")).ok()
        })
        .collect()
}

fn split_key_words(key: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut current = String::new();
    let chars: Vec<char> = key.chars().collect();
    for (i, &ch) in chars.iter().enumerate() {
        if !ch.is_alphanumeric() {
            if !current.is_empty() {
                words.push(std::mem::take(&mut current));
            }
            continue;
        }
        if !current.is_empty() && ch.is_uppercase() {
            let prev_lower = chars[i - 1].is_lowercase() || chars[i - 1].is_ascii_digit();
            let next_lower = chars.get(i + 1).is_some_and(|c| c.is_lowercase());
            if prev_lower || (chars[i - 1].is_uppercase() && next_lower) {
                words.push(std::mem::take(&mut current));
            }
        }
        current.extend(ch.to_lowercase());
    }
    if !current.is_empty() {
        words.push(current);
    }
    words
}

fn is_secret_key(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    if lower.starts_with("x-amz-") || lower.starts_with("x-goog-") {
        return true;
    }
    let words = split_key_words(key);
    if words.is_empty() {
        return false;
    }
    let has = |w: &str| words.iter().any(|word| word == w);
    if has("token") && !has("count") && !has("limit") && !has("delta") && !has("budget") {
        return true;
    }
    words.iter().any(|word| {
        matches!(
            word.as_str(),
            "authorization"
                | "auth"
                | "bearer"
                | "cookie"
                | "cookies"
                | "password"
                | "passwd"
                | "pwd"
                | "passphrase"
                | "secret"
                | "secrets"
                | "credential"
                | "credentials"
                | "signature"
                | "sig"
                | "jwt"
                | "pat"
                | "sid"
                | "session"
                | "key"
                | "apikey"
                | "accesskey"
                | "privatekey"
                | "refresh"
        )
    })
}

fn is_secret_name(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return false;
    }
    let candidate = trimmed
        .strip_prefix("--header")
        .or_else(|| trimmed.strip_prefix("-H"))
        .filter(|rest| rest.is_empty() || rest.starts_with([' ', '\t', '=', ':']))
        .map(|rest| rest.trim_start_matches([' ', '\t', '=', ':']))
        .unwrap_or(trimmed);
    if let Some((lhs, rhs)) = candidate.split_once(['=', ':']) {
        if !rhs.trim().is_empty() {
            return false;
        }
        return is_secret_key(lhs.trim().trim_start_matches('-'));
    }
    let stripped = candidate.trim_start_matches('-');
    !stripped.is_empty() && is_secret_key(stripped)
}

fn is_header_flag(raw: &str) -> bool {
    matches!(raw.trim(), "-H" | "--header")
}

fn is_descriptor_key(key: &str) -> bool {
    matches!(key.to_ascii_lowercase().as_str(), "name" | "key" | "header" | "field")
}

fn is_value_key(key: &str) -> bool {
    matches!(key.to_ascii_lowercase().as_str(), "value" | "val" | "content" | "data")
}

fn is_safe_header(name: &str) -> bool {
    matches!(
        name.trim().to_ascii_lowercase().as_str(),
        "accept"
            | "accept-encoding"
            | "accept-language"
            | "cache-control"
            | "content-length"
            | "content-type"
            | "host"
            | "origin"
            | "pragma"
            | "range"
            | "user-agent"
    )
}

/// Keep multi-line credential state while streaming log records.
pub(crate) struct Redactor {
    pem: bool,
    continuation: bool,
    names: Vec<Regex>,
}

impl Default for Redactor {
    fn default() -> Self {
        let names = default_names();
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        Self::with_names(&refs)
    }
}

impl Redactor {
    pub(crate) fn with_names(names: &[&str]) -> Self {
        Self { pem: false, continuation: false, names: compile_names(names) }
    }

    pub(crate) fn clean(&mut self, text: &str) -> String {
        text.split('\n')
            .map(|line| {
                if !self.pem
                    && !self.continuation
                    && let Some(cleaned) = self.clean_json_line(line)
                {
                    return cleaned;
                }
                self.clean_plain_line(line)
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn clean_json_line(&self, line: &str) -> Option<String> {
        let trimmed = line.trim();
        if !(trimmed.starts_with('{') || trimmed.starts_with('[')) {
            return None;
        }
        let mut value: Value = serde_json::from_str(trimmed).ok()?;
        self.clean_json_value(&mut value, 0);
        serde_json::to_string(&value).ok()
    }

    fn clean_json_value(&self, value: &mut Value, depth: usize) {
        match value {
            Value::Object(map) => {
                let hide_values =
                    map.iter().any(|(k, v)| is_descriptor_key(k) && v.as_str().is_some_and(is_secret_name));
                let entries = std::mem::take(map);
                for (key, mut val) in entries {
                    let secret = is_secret_key(&key) || (hide_values && is_value_key(&key));
                    let clean_key = self.mask_non_secret_parts(&key);
                    if secret {
                        map.insert(clean_key, Value::String("[hidden]".to_owned()));
                    } else {
                        self.clean_json_value(&mut val, depth);
                        map.insert(clean_key, val);
                    }
                }
            }
            Value::Array(items) => {
                let mut hide_next = false;
                let mut after_header_flag = false;
                for item in items {
                    if hide_next {
                        hide_next = false;
                        after_header_flag = false;
                        *item = Value::String("[hidden]".to_owned());
                        continue;
                    }
                    if after_header_flag {
                        after_header_flag = false;
                        if let Value::String(s) = item {
                            if is_secret_name(s) {
                                hide_next = true;
                                *s = "[hidden]".to_owned();
                                continue;
                            }
                            if let Some((lhs, _)) = s.split_once(':') {
                                if is_secret_key(lhs.trim()) {
                                    *s = "[hidden]".to_owned();
                                    continue;
                                }
                                if !is_safe_header(lhs) {
                                    *s = format!("{}: [hidden]", self.mask_non_secret_parts(lhs.trim()));
                                    continue;
                                }
                            } else {
                                *s = "[hidden]".to_owned();
                                continue;
                            }
                        } else {
                            *item = Value::String("[hidden]".to_owned());
                            continue;
                        }
                    }
                    if let Value::String(s) = item {
                        if is_header_flag(s) {
                            after_header_flag = true;
                            continue;
                        }
                        if is_secret_name(s) {
                            hide_next = true;
                        }
                    }
                    self.clean_json_value(item, depth);
                }
            }
            Value::String(s) => {
                let trimmed = s.trim();
                if depth < NESTED_JSON_DEPTH
                    && (trimmed.starts_with('{') || trimmed.starts_with('['))
                    && let Ok(mut nested) = serde_json::from_str::<Value>(trimmed)
                {
                    self.clean_json_value(&mut nested, depth + 1);
                    if let Ok(encoded) = serde_json::to_string(&nested) {
                        *s = encoded;
                        return;
                    }
                }
                let mut inner = Redactor { pem: false, continuation: false, names: self.names.clone() };
                *s = s.split('\n').map(|part| inner.clean_plain_line(part)).collect::<Vec<_>>().join("\n");
            }
            _ => {}
        }
    }

    fn mask_non_secret_parts(&self, text: &str) -> String {
        self.mask_decoded(&decode_escapes(text))
    }

    fn mask_decoded(&self, clean: &str) -> String {
        let line = LS_LONG.replace_all(clean, "${1}${2}[private]${3}[private]");
        let line = PRIVATE.replace_all(&line, "[private]");
        let mut line = ID.replace_all(&line, "[id]").into_owned();
        for pattern in &self.names {
            if let Cow::Owned(replaced) = pattern.replace_all(&line, "[private]") {
                line = replaced;
            }
        }
        line
    }

    fn clean_plain_line(&mut self, raw: &str) -> String {
        let clean = decode_escapes(raw);
        if clean.contains("-----BEGIN ") {
            self.pem = true;
        }
        if self.pem {
            if clean.contains("-----END ") {
                self.pem = false;
            }
            return "[hidden]".to_owned();
        }
        if self.continuation {
            self.continuation = clean.trim().is_empty();
            return "[hidden]".to_owned();
        }
        let line = self.mask_decoded(&clean);
        if let Some(found) = SECRET.find(&line) {
            self.continuation = found.as_str().len() < 32
                && line[found.end()..].trim_matches([' ', '\t', '\r', ':', '=', '"', '\'']).is_empty();
            format!("{}[hidden]", &line[..found.start()])
        } else {
            line
        }
    }
}

fn decode_escapes(text: &str) -> String {
    let mut clean = text.to_owned();
    for _ in 0..3 {
        let decoded = ESCAPE.replace_all(&clean, |c: &regex::Captures<'_>| {
            let hex = c.get(1).or_else(|| c.get(2)).unwrap().as_str();
            let ch = u32::from_str_radix(hex, 16).ok().and_then(char::from_u32).unwrap_or(' ');
            (if ch.is_control() { ' ' } else { ch }).to_string()
        });
        if matches!(decoded, Cow::Borrowed(_)) {
            break;
        }
        clean = decoded.into_owned();
    }
    clean.replace("\\\"", "\"").replace('\\', "/").replace(['\u{200b}', '\u{feff}'], "")
}

/// Start logging once the desktop knows its data directory.
pub fn start(folder: PathBuf) {
    let _ = LOG.set(Mutex::new(folder));
}

/// Write only sanitized diagnostics, even when no desktop has started.
pub fn record(message: &str) {
    let clean = hide(message);
    eprintln!("{clean}");
    if let Some(log) = LOG.get()
        && let Ok(folder) = log.lock()
    {
        let _ = append(&folder, &clean);
    }
}

/// Format Unix epoch seconds as readable UTC (`YYYY-MM-DD HH:MM:SSZ`).
pub(crate) fn utc(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let hour = rem / 3600;
    let min = (rem % 3600) / 60;
    let sec = rem % 60;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    format!("{year:04}-{m:02}-{d:02} {hour:02}:{min:02}:{sec:02}Z")
}

fn append(folder: &Path, clean: &str) -> io::Result<()> {
    fs::create_dir_all(folder)?;
    let path = folder.join("app.log");
    let now = utc(SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_secs());
    let line = format!("{now} {}\n", clean.chars().take(ENTRY).collect::<String>());
    if path.symlink_metadata().is_ok_and(|m| !m.is_file()) {
        return Ok(());
    }
    if path.metadata().is_ok_and(|m| m.len() + line.len() as u64 > LIMIT) {
        let previous = folder.join("app.previous.log");
        if previous.exists() {
            fs::remove_file(&previous)?;
        }
        fs::rename(&path, previous)?;
    }
    let mut options = OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)?.write_all(line.as_bytes())
}

/// Desktop diagnostic with a source reference.
#[macro_export]
macro_rules! diagnostic {
    ($($arg:tt)*) => {
        $crate::diagnostics::record(&format!("{}:{} {}", file!(), line!(), format_args!($($arg)*)))
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn covers_escaped_and_plain_secrets() {
        for example in [
            r"C:\Users\Sensitive Name\Video\demo.mp4",
            r"C:\\Users\\Sensitive\\demo",
            r"\/Users\/Sensitive\/work",
            r"\\u0043:\\u005cUsers\\u005cSensitive\\u005cvideo",
            "/home/Sensitive/one",
            "Sensitive@example.com",
            "user%40Sensitive.net",
            "https://cdn.site/clip?sig=Sensitive",
            r"https:\/\/host\/Sensitive?x=1",
            r#"{\"accessToken\":\"Sensitive\"}"#,
            "X-API-Key: Sensitive",
            "auth=Sensitive",
            "session=Sensitive",
            "access_token_value=Sensitive",
            "password:\nSensitive",
            "sid: Sensitive",
            "api_key: \n\nSensitive",
            "Token:\tSensitive",
            "Authorization:\n  Sensitive",
            "token\\u003dSensitive",
            "https%253A%252F%252Fcdn.test%252FSensitive",
            "C:/Users/Sensitive Name/Desktop",
            "file:///C:/Users/Sensitive/f.mp4",
            "path=\\\\?\\C:\\Users\\Sensitive\\name",
            "https://Sensitive:pw@example.com/a?auth=abc",
            "api_key = Sensitive",
            "Authorization: Basic Sensitive",
            "Bearer Sensitive",
            "Cookie: sid=Sensitive; x=1",
            "Set-Cookie: jwt=Sensitive",
            "secretAccessKey=Sensitive",
            "password: Sensitive",
            "sk-proj-Sensitive",
            "ghp_Sensitive",
            "github_pat_Sensitive",
            "AIzaSensitive",
            "eyJSensitive.abc.def",
            "token%3DSensitive",
            "-----BEGIN PRIVATE KEY-----\nSensitive\n-----END PRIVATE KEY-----",
        ] {
            assert!(!hide(example).contains("Sensitive"), "{example}");
        }
        let evidence = "crates/takeworks-pipeline/src/maker/check.rs:432 error while checking";
        assert_eq!(hide(evidence), evidence);
        assert_eq!(hide("sources failed\nảnh lỗi"), "sources failed\nảnh lỗi");
    }

    #[test]
    fn hides_account_names_and_ls_long_columns() {
        let ls = "-rw-r--r--@ 1 Alice  staff 105K Jan  1 clip.mp4\ndrwxr-xr-x@ 7 Bob  wheel 224 Jan  1 work";
        let masked = hide_with_names(ls, &[]);
        assert!(!masked.contains("Alice") && !masked.contains("staff"));
        assert!(!masked.contains("Bob") && !masked.contains("wheel"));
        assert!(masked.contains("clip.mp4") && masked.contains("105K"));

        let named = hide_with_names("owner is HowzNguyen, uppercase HOWZNGUYEN, partial xhowznguyenx", &["howznguyen"]);
        assert!(!named.contains("HowzNguyen") && !named.contains("HOWZNGUYEN"));
        assert!(named.contains("xhowznguyenx"));

        // Short or common names stay intact so normal logs are not corrupted.
        let untouched = hide_with_names("admin user root home ab failed", &["admin", "user", "root", "home", "ab"]);
        assert_eq!(untouched, "admin user root home ab failed");
    }

    #[test]
    fn json_lines_preserve_structure_and_ids_stay_local() {
        // Real-style JSONL with UUIDs, command, usage delta, and a secret key.
        let event = r#"{"conversation_id":"01a2cd2f-ad5d-7281-b6c7-d67a0d3fd1f9","thread_id":"01a2cd2f-ad5d-7281-b6c7-d67a0d3fd1f9","command":"/bin/zsh -lc 'echo ok'","input_tokens_delta":100,"session_id":"SensitiveSession","status":"failed"}"#;
        let clean = hide_with_names(event, &["alice"]);
        assert!(!clean.contains("SensitiveSession") && !clean.contains("01a2cd2f"));
        let parsed: Value = serde_json::from_str(&clean).unwrap();
        assert_eq!(parsed["conversation_id"], "[id]");
        assert_eq!(parsed["thread_id"], "[id]");
        assert_eq!(parsed["command"], "/bin/zsh -lc 'echo ok'");
        assert_eq!(parsed["input_tokens_delta"], 100);
        assert_eq!(parsed["session_id"], "[hidden]");
        assert_eq!(parsed["status"], "failed");

        // Secret inside a plain string value does not cut sibling keys.
        let in_value = r#"{"message":"Bearer SensitiveValue","step":"pick_shots","ok":false}"#;
        let clean = hide_with_names(in_value, &[]);
        assert!(!clean.contains("SensitiveValue"));
        let parsed: Value = serde_json::from_str(&clean).unwrap();
        assert_eq!(parsed["step"], "pick_shots");
        assert_eq!(parsed["ok"], false);

        // Secret inside an escaped JSON string value.
        let nested = r#"{"output":"{\"accessToken\":\"SensitiveNested\",\"kept\":\"yes\",\"note\":\"owner Alice\"}","step":"check"}"#;
        let clean = hide_with_names(nested, &["alice"]);
        assert!(!clean.contains("SensitiveNested") && !clean.contains("Alice"));
        let parsed: Value = serde_json::from_str(&clean).unwrap();
        assert_eq!(parsed["step"], "check");
        let inner: Value = serde_json::from_str(parsed["output"].as_str().unwrap()).unwrap();
        assert_eq!(inner["accessToken"], "[hidden]");
        assert_eq!(inner["kept"], "yes");

        // Secret under a secret key with nested structure hides the entire value.
        let under_key = r#"{"credentials":{"a":"SensitiveA","b":"SensitiveB"},"step":"sources"}"#;
        let clean = hide_with_names(under_key, &[]);
        assert!(!clean.contains("SensitiveA") && !clean.contains("SensitiveB"));
        let parsed: Value = serde_json::from_str(&clean).unwrap();
        assert_eq!(parsed["credentials"], "[hidden]");
        assert_eq!(parsed["step"], "sources");

        // Array flags/names and header/value objects hide neutral values, including inside escaped JSON strings.
        for sample in [
            r#"{"args":["--token","Zebra42","--format","json"]}"#,
            r#"{"args":["password","Zebra42"]}"#,
            r#"{"args":["api_key=","Zebra42"]}"#,
            r#"{"args":["-H","Authorization: Zebra42"]}"#,
            r#"{"args":["-H","X-Custom-Header: Zebra42"]}"#,
            r#"{"args":["-H","Authorization","Zebra42"]}"#,
            r#"{"args":["-H Authorization","Zebra42"]}"#,
            r#"{"pair":["Authorization","Zebra42"]}"#,
            r#"{"headers":[{"name":"Authorization","value":"Zebra42"},{"name":"Content-Type","value":"application/json"}]}"#,
            r#"{"headers":[{"header":"X-API-Key","val":"Zebra42"},{"field":"password","content":"Zebra42","data":"Zebra42"}]}"#,
            r#"{"meta":[{"key":"session_id","value":"Zebra42"}]}"#,
            r#"{"nested":"{\"args\":[\"--token\",\"Zebra42\"],\"headers\":[{\"name\":\"Authorization\",\"value\":\"Zebra42\"}]}"}"#,
        ] {
            let clean = hide_with_names(sample, &[]);
            assert!(!clean.contains("Zebra42"), "{sample} -> {clean}");
            let parsed: Value = serde_json::from_str(&clean).unwrap();
            if sample.contains("--format") {
                assert_eq!(parsed["args"][2], "--format");
                assert_eq!(parsed["args"][3], "json");
            }
            if sample.contains("Content-Type") {
                assert_eq!(parsed["headers"][1]["value"], "application/json");
            }
        }

        // Plain line: UUID and video id are replaced alone; unknown 32+ char token still cuts as secret.
        let plain = "video v-4bb4a9 thread 01a2cd2f-ad5d-7281-b6c7-d67a0d3fd1f9 failed at cut";
        assert_eq!(hide_with_names(plain, &[]), "video [id] thread [id] failed at cut");
        let opaque = "value=abcdefghijklmnopqrstuvwxyz0123456789 trailing";
        let masked = hide_with_names(opaque, &[]);
        assert!(!masked.contains("abcdefghijklmnopqrstuvwxyz") && !masked.contains("trailing"));
    }

    #[test]
    fn rotates_once_and_caps_large_records() {
        assert_eq!(utc(0), "1970-01-01 00:00:00Z");
        assert_eq!(utc(1_700_000_000), "2023-11-14 22:13:20Z");
        let dir = tempfile::tempdir().unwrap();
        for _ in 0..50 {
            append(dir.path(), &"ảnh".repeat(ENTRY)).unwrap();
        }
        for name in ["app.log", "app.previous.log"] {
            assert!(dir.path().join(name).metadata().unwrap().len() <= LIMIT);
        }
        let log_text = fs::read_to_string(dir.path().join("app.log")).unwrap();
        let first_ts = log_text.lines().next().unwrap().get(..20).unwrap();
        assert!(
            first_ts.ends_with('Z') && first_ts.chars().nth(4) == Some('-') && first_ts.chars().nth(10) == Some(' ')
        );
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
    }
}
