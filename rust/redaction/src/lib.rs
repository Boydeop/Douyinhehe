//! Pure text redaction shared by native logging and its behavior-comparison unit.
#![forbid(unsafe_code)]
use regex::Regex;
use std::sync::LazyLock;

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
