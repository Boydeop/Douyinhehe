//! Temporary PyO3 contract delegates the production Rust media implementation.
#![forbid(unsafe_code)]
use douyin_media::{EditPreset, MediaContext, VideoGeometry, downloader, masks, overlay, render};
use serde_json::{Value, json};
use std::path::Path;
fn required<'a>(value: &'a Value, key: &str) -> Result<&'a Value, String> {
    value.get(key).ok_or_else(|| format!("KeyError: '{key}'"))
}
fn string<'a>(value: &'a Value, key: &str, default: &'a str) -> Result<&'a str, String> {
    match value.get(key) {
        None => Ok(default),
        Some(Value::String(s)) => Ok(s),
        _ => Err(format!("TypeError: {key} must be a string")),
    }
}
fn integer(value: &Value, key: &str, default: u32) -> Result<u32, String> {
    match value.get(key) {
        None => Ok(default),
        Some(n) => n
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .ok_or_else(|| format!("TypeError: {key} must be an integer")),
    }
}
fn native<T>(value: douyin_media::Result<T>) -> Result<T, String> {
    value.map_err(|e| format!("{}: {}", e.kind, e.message))
}
/// Port of the JSON-safe, unchanged media behavior boundary.
pub fn media_contract(payload: Value) -> Result<Value, String> {
    if !payload.is_object() {
        let kind = match &payload {
            Value::Null => "NoneType",
            Value::Bool(_) => "bool",
            Value::Number(n) if n.is_f64() => "float",
            Value::Number(_) => "int",
            Value::String(_) => "str",
            Value::Array(_) => "list",
            Value::Object(_) => "dict",
        };
        return Err(format!(
            "AttributeError: '{kind}' object has no attribute 'get'"
        ));
    }
    let op = payload.get("op").and_then(Value::as_str).unwrap_or("");
    match op {
        "geometry" => Ok(native(VideoGeometry::from_metadata(required(
            &payload, "metadata",
        )?))?
        .to_value()),
        "geometry-filter" => Ok(json!(
            native(VideoGeometry::from_metadata(required(
                &payload, "metadata"
            )?))?
            .normalization_filter()
        )),
        "bounds" => Ok(json!(native(overlay::text_bounds(
            string(&payload, "text", "")?,
            integer(&payload, "font_size", 40)?
        ))?)),
        "layout" => serde_json::to_value(native(overlay::layout_cta(
            string(&payload, "text", "")?,
            integer(&payload, "width", 1080)?,
            integer(&payload, "height", 1920)?,
            integer(&payload, "font_size", 40)?,
            string(&payload, "position", "bottom")?,
        ))?)
        .map_err(|e| format!("ValueError: {e}")),
        "safe-source" => Ok(json!(render::safe_source_metadata(string(
            &payload, "url", ""
        )?))),
        "urls" => Ok(json!(native(downloader::parse_douyin_urls(string(
            &payload, "text", ""
        )?))?)),
        "masks" => {
            let values = required(&payload, "regions")?;
            let regions: Vec<douyin_media::MaskRegion> =
                serde_json::from_value(values.clone()).map_err(|e| format!("TypeError: {e}"))?;
            let (chain, last) = native(masks::mask_filter_chain(
                string(&payload, "start", "v1")?,
                &regions,
                integer(&payload, "width", 1080)?,
                integer(&payload, "height", 1920)?,
            ))?;
            Ok(json!([chain, last]))
        }
        "command" => {
            let preset = native(EditPreset::from_json(required(&payload, "preset")?))?;
            let mut ctx = native(MediaContext::discover())?;
            ctx.ffmpeg = "ffmpeg".into();
            ctx.threads = integer(&payload, "threads", 2)? as usize;
            let geometry = payload
                .get("metadata")
                .filter(|m| m.is_object())
                .map(VideoGeometry::from_metadata)
                .transpose()
                .map_err(|e| format!("{}: {}", e.kind, e.message))?;
            let args = native(render::build_edit_command(
                &ctx,
                Path::new(string(&payload, "source", "source.mp4")?),
                Path::new("output.mp4"),
                Path::new("overlay.png"),
                &preset,
                geometry.as_ref(),
            ))?;
            Ok(json!(
                args.iter()
                    .map(|a| a.to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
            ))
        }
        _ => Err("ValueError: Unknown media oracle operation".into()),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sar2_is_not_a_portrait_9_16() {
        let value=media_contract(json!({"op":"geometry","metadata":{"streams":[{"codec_type":"video","width":720,"height":1280,"sample_aspect_ratio":"2:1"}]}})).unwrap();
        assert_eq!(value["display_aspect_ratio"], "9:8");
    }
    #[test]
    fn invalid_url_and_text_overflow_remain_errors() {
        assert!(
            media_contract(json!({"op":"urls","text":"https://evil.com/video/1"}))
                .unwrap_err()
                .starts_with("ValueError:")
        );
        assert!(
            media_contract(json!({"op":"layout","text":"a".repeat(141)}))
                .unwrap_err()
                .contains("140")
        );
    }
}
