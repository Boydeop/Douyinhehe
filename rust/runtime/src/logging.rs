use regex::Regex;
use std::{
    fs::{self, OpenOptions},
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex},
};

static LOG_LOCK: Mutex<()> = Mutex::new(());
static PATTERNS: LazyLock<Vec<(Regex, &'static str)>> = LazyLock::new(|| {
    [
        // CPython re includes C0 separators in whitespace and dotted/dotless I in IGNORECASE.
        (r"(?im)(?:cook[iİı]e|set-cook[iİı]e)[\s\x1c-\x1f]*:[\s\x1c-\x1f]*[^\r\n]+", "[REDACTED_COOKIE_HEADER]"),
        (r"(?i)((?:msToken|sess[iİı]on[iİı]d|s[iİı]d_tt|ttw[iİı]d|a_bogus|x-bogus)[\s\x1c-\x1f]*[:=][\s\x1c-\x1f]*)[^\s\x1c-\x1f&,;]{5,}", "${1}[REDACTED]"),
        (r"AIza[0-9A-Za-z_-]{20,}", "[REDACTED_GEMINI_KEY]"),
        (r"(?i)(bearer[\s\x1c-\x1f]+)[0-9a-zİı_.~+/-]{8,}", "${1}[REDACTED]"),
        (r#"(?i)((?:ap[iİı][_-]?key|access[_-]?token|secret|password)[\s\x1c-\x1f]*[:=][\s\x1c-\x1f]*)["']?[^\s\x1c-\x1f,;"']{5,}"#, "${1}[REDACTED]"),
        (r"(?i)([?&](?:access_token|share_token|sess[iİı]on_token|token|secret|password|s[iİı]gnature|x-bogus|a_bogus)=)[^&#\s\x1c-\x1f]+", "${1}[REDACTED]"),
    ].into_iter().map(|(source, replacement)| {
        // INFALLIBLE: all six literal expressions are validated by the log regression test.
        (Regex::new(source).expect("valid fixed redaction regex"), replacement)
    }).collect()
});

pub fn redact(message: &str, secrets: &[&str]) -> String {
    let mut value = message.to_owned();
    for secret in secrets {
        if secret.chars().count() >= 5 {
            value = value.replace(secret, "[REDACTED]");
        }
    }
    for (pattern, replacement) in PATTERNS.iter() {
        value = pattern.replace_all(&value, *replacement).into_owned();
    }
    value
}

pub struct EventLog {
    pub path: PathBuf,
}

impl EventLog {
    pub fn new(home: &Path) -> Self {
        Self {
            path: home.join("logs/events.jsonl"),
        }
    }
    pub fn write(&self, event: &str, message: &str) -> std::io::Result<()> {
        let _guard = LOG_LOCK
            .lock()
            .map_err(|_| std::io::Error::other("Log mutex poisoned"))?;
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        if self.path.exists() && self.path.metadata()?.len() > 2 * 1024 * 1024 {
            let previous = self.path.with_file_name("events.previous.jsonl");
            if previous.exists() {
                fs::remove_file(&previous)?;
            }
            fs::rename(&self.path, previous)?;
        }
        let time = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, false);
        let event: String = redact(event, &[]).chars().take(60).collect();
        let message: String = redact(message, &[]).chars().take(1200).collect();
        let mut file = OpenOptions::new()
            .append(true)
            .create(true)
            .open(&self.path)?;
        writeln!(
            file,
            "{{\"time\": {}, \"event\": {}, \"message\": {}}}",
            serde_json::json!(time),
            serde_json::json!(event),
            serde_json::json!(message)
        )
    }
    pub fn exception(&self, trace: &str) -> std::io::Result<()> {
        let id = uuid::Uuid::new_v4().simple().to_string();
        let chars: Vec<char> = redact(trace, &[]).chars().collect();
        for (part, text) in chars.chunks(1000).enumerate() {
            self.write(
                &format!("worker_exception/{id}/{part}"),
                &text.iter().collect::<String>(),
            )?;
        }
        Ok(())
    }
    pub fn export(&self, target: &Path) -> std::io::Result<PathBuf> {
        if !target
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("jsonl"))
        {
            return Err(std::io::Error::other(
                "Đường dẫn xuất log phải kết thúc bằng .jsonl",
            ));
        }
        if self
            .path
            .canonicalize()
            .ok()
            .zip(target.canonicalize().ok())
            .is_some_and(|(a, b)| a == b)
        {
            return Err(std::io::Error::other(
                "Không được ghi đè nhật ký gốc khi xuất log.",
            ));
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        let source = fs::File::open(&self.path)?;
        let mut output = fs::File::create(target)?;
        for line in BufReader::new(source).split(b'\n') {
            let line = line?;
            if !line.is_empty() {
                writeln!(output, "{}", redact(&String::from_utf8_lossy(&line), &[]))?;
            }
        }
        Ok(target.to_owned())
    }
}
