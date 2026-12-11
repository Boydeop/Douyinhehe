//! Recorded native-domain behavior comparison. See the production modules and
//! fresh original-reference runner for the complete implementation and cases.
#![forbid(unsafe_code)]
use douyin_domain::{
    DomainError, Result as DomainResult, cta, glossary, metrics, postiz, reports, subtitles,
};
use serde_json::{Value, json};
use std::collections::BTreeSet;

fn required<'a>(value: &'a Value, key: &str) -> DomainResult<&'a Value> {
    value
        .get(key)
        .ok_or_else(|| DomainError::new("KeyError", key))
}
fn string<'a>(value: &'a Value, key: &str) -> DomainResult<&'a str> {
    required(value, key)?
        .as_str()
        .ok_or_else(|| DomainError::new("TypeError", format!("{key} must be a string")))
}

fn serialize<T: serde::Serialize>(value: T) -> DomainResult<Value> {
    serde_json::to_value(value).map_err(|error| DomainError::value(error.to_string()))
}

fn native_domain(action: &str, value: &Value) -> DomainResult<Value> {
    match action {
        "metrics" => metrics::from_python_transport(value),
        "srt_parse" => {
            serialize(subtitles::parse_srt(value.as_str().ok_or_else(|| {
                DomainError::new("TypeError", "SRT must be string")
            })?)?)
        }
        "trim" => {
            let source = string(value, "text")?;
            let captions = subtitles::parse_srt(source.strip_prefix('\u{feff}').unwrap_or(source))?;
            let start = required(value, "start")?
                .as_f64()
                .ok_or_else(|| DomainError::new("TypeError", "start must be number"))?;
            let end = required(value, "end")?.as_f64();
            let result = subtitles::trim_captions(&captions, start, end)?;
            Ok(json!({"has_captions":!result.is_empty(),"text":subtitles::format_srt(&result)}))
        }
        "qc" => {
            let captions: Vec<subtitles::Caption> =
                serde_json::from_value(required(value, "captions")?.clone())
                    .map_err(|e| DomainError::value(e.to_string()))?;
            serialize(subtitles::audit_captions(
                &captions,
                required(value, "max_chars")?
                    .as_u64()
                    .ok_or_else(|| DomainError::value("invalid max_chars"))?
                    as usize,
                required(value, "max_cps")?
                    .as_f64()
                    .ok_or_else(|| DomainError::value("invalid max_cps"))?,
            )?)
        }
        "glossary" => serialize(glossary::validate_glossary(value)?),
        "report" => serialize(reports::parse_report(
            string(value, "text")?,
            required(value, "limit")?
                .as_u64()
                .ok_or_else(|| DomainError::value("invalid limit"))? as usize,
        )?),
        "cta" => {
            let style: cta::CtaStyle = serde_json::from_value(value.clone())
                .map_err(|error| DomainError::new("TypeError", error.to_string()))?;
            style.validate()?;
            serialize(style)
        }
        "postiz" => {
            let expected: BTreeSet<String> =
                serde_json::from_value(required(value, "expected")?.clone())
                    .map_err(|error| DomainError::value(error.to_string()))?;
            match postiz::parse_created_posts(required(value, "body")?, &expected) {
                Ok(posts) => serialize(posts),
                Err(error) => Ok(json!({"uncertain":error.message,"posts":error.posts})),
            }
        }
        _ => Err(DomainError::value("unknown oracle action")),
    }
}

pub fn domain(action: String, value: Value) -> Result<Value, String> {
    let result = native_domain(&action, &value).map_err(|error| {
        let kind = match error.kind.as_str() {
            "decimal.Overflow" => "domain_oracle.Overflow",
            "_csv.Error" => "domain_oracle.CsvError",
            kind => kind,
        };
        format!("{kind}: {}", error.message)
    })?;
    Ok(if action == "metrics" {
        result
    } else {
        douyin_domain::numbers::json_to_python_transport(&result)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn malformed_srt_keeps_original_error() {
        assert_eq!(
            domain("srt_parse".into(), json!("bad")),
            Err("ValueError: Sai định dạng SRT tại: bad".into())
        );
    }

    #[test]
    fn unknown_action_is_an_error() {
        assert_eq!(
            domain("unknown".into(), json!({})),
            Err("ValueError: unknown oracle action".into())
        );
    }
}
