//! JSON-lines behavior boundary used by migration fixtures and external acceptance tests.
use douyin_media::{EditPreset, MediaContext, VideoGeometry, downloader, masks, overlay, render};
use serde_json::{Value, json};
use std::{
    io::{self, BufRead},
    path::Path,
};
fn handle(value: &Value) -> douyin_media::Result<Value> {
    let op = value["op"].as_str().unwrap_or("");
    match op {
        "geometry" => Ok(VideoGeometry::from_metadata(&value["metadata"])?.to_value()),
        "geometry-filter" => Ok(json!(
            VideoGeometry::from_metadata(&value["metadata"])?.normalization_filter()
        )),
        "masks" => {
            let regions: Vec<douyin_media::MaskRegion> =
                serde_json::from_value(value["regions"].clone())?;
            let (chain, last) = masks::mask_filter_chain(
                value["start"].as_str().unwrap_or("v1"),
                &regions,
                value["width"].as_u64().unwrap_or(1080) as u32,
                value["height"].as_u64().unwrap_or(1920) as u32,
            )?;
            Ok(json!([chain, last]))
        }
        "layout" => Ok(serde_json::to_value(overlay::layout_cta(
            value["text"].as_str().unwrap_or(""),
            value["width"].as_u64().unwrap_or(1080) as u32,
            value["height"].as_u64().unwrap_or(1920) as u32,
            value["font_size"].as_u64().unwrap_or(40) as u32,
            value["position"].as_str().unwrap_or("bottom"),
        )?)?),
        "bounds" => Ok(json!(overlay::text_bounds(
            value["text"].as_str().unwrap_or(""),
            value["font_size"].as_u64().unwrap_or(40) as u32
        )?)),
        "safe-source" => Ok(json!(render::safe_source_metadata(
            value["url"].as_str().unwrap_or("")
        ))),
        "urls" => Ok(json!(downloader::parse_douyin_urls(
            value["text"].as_str().unwrap_or("")
        )?)),
        "command" => {
            let preset = EditPreset::from_json(&value["preset"])?;
            let mut ctx = MediaContext::discover()?;
            ctx.ffmpeg = "ffmpeg".into();
            ctx.threads = value["threads"].as_u64().unwrap_or(2) as usize;
            let geometry = if value["metadata"].is_object() {
                Some(VideoGeometry::from_metadata(&value["metadata"])?)
            } else {
                None
            };
            let args = render::build_edit_command(
                &ctx,
                Path::new(value["source"].as_str().unwrap_or("source.mp4")),
                Path::new("output.mp4"),
                Path::new("overlay.png"),
                &preset,
                geometry.as_ref(),
            )?;
            Ok(json!(
                args.iter()
                    .map(|a| a.to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
            ))
        }
        #[cfg(feature = "native-ocr")]
        "ocr" => {
            let ctx = MediaContext::discover()?;
            let mut models = douyin_media::models::OCRModels::in_folder(Path::new(
                value["models"].as_str().unwrap_or("models"),
            ));
            models.runtime = value["runtime"].as_str().map(Into::into);
            let engine = douyin_media::models::NativeOCR::new(&ctx, &models)?;
            let image = image::open(Path::new(value["frame"].as_str().unwrap_or("")))?.to_rgb8();
            Ok(json!(if let Some(trace) = value["trace"].as_str() {
                engine.recognize_with_trace(&ctx, &image, Path::new(trace))?
            } else {
                engine.recognize(&ctx, &image)?
            }))
        }
        _ => Err(douyin_media::MediaError::value(
            "Unknown media oracle operation",
        )),
    }
}
fn main() {
    for line in io::stdin().lock().lines() {
        let result = line
            .map_err(douyin_media::MediaError::from)
            .and_then(|s| serde_json::from_str::<Value>(&s).map_err(Into::into))
            .and_then(|v| handle(&v));
        let out = match result {
            Ok(value) => json!({"ok":value}),
            Err(e) => json!({"error":{"kind":e.kind,"message":e.message}}),
        };
        println!("{out}");
    }
}
