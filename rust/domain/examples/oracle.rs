//! Deterministic test boundary for cross-language characterization (not a GUI).
use douyin_domain::{DomainError, Result, cta, glossary, metrics, postiz, reports, subtitles};
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    io::{self, BufRead},
};

fn required<'a>(value: &'a Value, key: &str) -> Result<&'a Value> {
    value
        .get(key)
        .ok_or_else(|| DomainError::new("KeyError", key))
}
fn string<'a>(value: &'a Value, key: &str) -> Result<&'a str> {
    required(value, key)?
        .as_str()
        .ok_or_else(|| DomainError::new("TypeError", format!("{key} must be a string")))
}

fn serialize<T: serde::Serialize>(value: T) -> Result<Value> {
    serde_json::to_value(value).map_err(|error| DomainError::value(error.to_string()))
}

fn run(input: &Value) -> Result<Value> {
    let action = string(input, "action")?;
    let value = required(input, "value")?;
    match action {
        "metrics" => metrics::as_dict(value),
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

fn main() -> std::result::Result<(), Box<dyn std::error::Error>> {
    for line in io::stdin().lock().lines() {
        let input: Value = serde_json::from_str(&line?)?;
        let answer = match run(&input) {
            Ok(value) => json!({"ok":value}),
            Err(error) => json!({"error":error}),
        };
        println!("{}", serde_json::to_string(&answer)?);
    }
    Ok(())
}
