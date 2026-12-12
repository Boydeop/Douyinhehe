//! The Rust port of `src/douyinhehe/logging_support.py`.
//!
//! Replace each `unimplemented!` with the port of the source function. Return `Err` where
//! the source throws or raises: the caller gets an error there too. After changing a
//! signature, run `rust-anything refresh` to regenerate the bindings. `rust-anything diff` checks
//! behavior against what the source recorded.

#![forbid(unsafe_code)]

/// Port of `redact` (`src/douyinhehe/logging_support.py:26`).
///
/// `secrets` defaults to `()` in the source.
pub fn redact(message: String, secrets: Option<serde_json::Value>) -> Result<String, String> {
    use serde_json::Value;
    let values = match secrets {
        None => Vec::new(),
        Some(Value::Array(values)) => values,
        Some(Value::String(value)) => value
            .chars()
            .map(|c| Value::String(c.to_string()))
            .collect(),
        Some(Value::Object(mut value)) if value.len() == 1 && value.contains_key("$tuple") => {
            match value.remove("$tuple") {
                Some(Value::Array(values)) => values,
                _ => return Err("TypeError: Invalid tuple codec".into()),
            }
        }
        Some(Value::Object(value)) => value.keys().map(|s| Value::String(s.clone())).collect(),
        Some(value) => {
            return Err(format!(
                "TypeError: '{}' object is not iterable",
                kind(&value)
            ));
        }
    };
    let mut explicit = message;
    for secret in values {
        match secret {
            Value::String(secret) if secret.chars().count() >= 5 => {
                explicit = explicit.replace(&secret, "[REDACTED]")
            }
            Value::String(_) => {}
            Value::Array(ref v) if v.len() < 5 => {}
            Value::Object(ref v) if v.len() < 5 => {}
            Value::Array(_) | Value::Object(_) => {
                return Err(format!(
                    "TypeError: replace() argument 1 must be str, not {}",
                    kind(&secret)
                ));
            }
            _ => {
                return Err(format!(
                    "TypeError: object of type '{}' has no len()",
                    kind(&secret)
                ));
            }
        }
    }
    Ok(douyin_redaction::redact(&explicit, &[]))
}

fn kind(value: &serde_json::Value) -> &'static str {
    use serde_json::Value;
    match value {
        Value::Null => "NoneType",
        Value::Bool(_) => "bool",
        Value::String(_) => "str",
        Value::Array(_) => "list",
        Value::Object(_) => "dict",
        Value::Number(number) if number.is_f64() => "float",
        Value::Number(_) => "int",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserves_context_and_unicode_secret_bounds() {
        let result = redact(
            "秘秘密密密 / file.mp4?share_token=sensitive".into(),
            Some(serde_json::json!({"$tuple":["秘秘密密密"]})),
        )
        .expect("valid redaction");
        assert_eq!(result, "[REDACTED] / file.mp4?share_token=[REDACTED]");
    }
}
