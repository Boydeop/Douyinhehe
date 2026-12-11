//! Owned, cancellable background operations. No GUI event executes filesystem,
//! SQL, HTTP, model inference, media probing or native dialogs directly.
use crate::model::{Clip, ClipEdit, Forms};
use anyhow::{Context, Result, bail};
use base64::Engine;
use douyin_media::{EditPreset, MediaContext};
use douyin_runtime::TaskContext;
use douyin_storage::{
    LicenseGrant, Store, assets::AssetRef, credentials, projects, settings::Preferences,
};
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::Arc,
};

pub(crate) const GEMINI_SECRET: &str = "gemini";
pub(crate) const POSTIZ_SECRET: &str = "postiz";

fn store() -> Result<Store> {
    Store::open_default()
}
pub fn context(task: &TaskContext) -> Result<MediaContext> {
    let mut c = MediaContext::discover()?;
    c.cancel = task.cancel.clone();
    c.threads = douyin_runtime::resources::cpu_threads()?;
    Ok(c)
}
fn result_image(path: &Path) -> Result<Value> {
    let image = image::open(path)?.to_rgba8();
    Ok(
        json!({"width":image.width(),"height":image.height(),"rgba":base64::engine::general_purpose::STANDARD.encode(image.as_raw()),"path":path}),
    )
}
fn path(forms: &Forms, key: &str) -> PathBuf {
    PathBuf::from(forms.text(key))
}
fn selected_clip(payload: &Value) -> Result<Clip> {
    Ok(serde_json::from_value(payload["clip"].clone())?)
}
fn postiz(forms: &Forms) -> Result<douyin_integrations::PostizClient> {
    let key = credentials::get_secret(POSTIZ_SECRET)?;
    Ok(douyin_integrations::PostizClient::new(
        &key,
        forms.text("postiz.url"),
    )?)
}

pub fn execute(name: &str, forms: &Forms, payload: &Value, task: &TaskContext) -> Result<Value> {
    task.check()?;
    match name {
        "smoke_seed" => crate::smoke_seed::create(
            Path::new(payload["root"].as_str().context("Missing smoke root")?),
            task,
        ),
        "save_screenshot" => crate::smoke_seed::save_screenshot(payload),
        "ffmpeg_check" => {
            let context = context(task)?;
            let mut versions = serde_json::Map::new();
            for (name, program) in [("ffmpeg", context.ffmpeg), ("ffprobe", context.ffprobe)] {
                let mut spec = douyin_runtime::process::ProcessSpec::new(program);
                spec.args.push("-version".into());
                spec.timeout = std::time::Duration::from_secs(15);
                let output = douyin_runtime::process::run_process(&spec, &task.cancel, None)?;
                if output.status != 0 {
                    bail!("{name}: {}", String::from_utf8_lossy(&output.stderr));
                }
                versions.insert(
                    name.into(),
                    json!(
                        String::from_utf8_lossy(&output.stdout)
                            .lines()
                            .next()
                            .unwrap_or("")
                    ),
                );
            }
            Ok(Value::Object(versions))
        }
        "initialize" => {
            let _ = store()?;
            let mut preferences = Preferences::load()?;
            if let Some(threads) = preferences.cpu_threads {
                let threads = threads.clamp(1, douyin_runtime::resources::available_cpus());
                douyin_runtime::resources::configure_threads(threads)?;
                preferences.cpu_threads = Some(threads);
            }
            let root = douyin_storage::user_data_dir();
            let mut result = json!({"preferences":preferences,"root":root});
            if let Some(font) = crate::smoke_seed::font_bytes()? {
                result["font"] = json!(base64::engine::general_purpose::STANDARD.encode(font));
            }
            Ok(result)
        }
        "import" => {
            let paths: Vec<PathBuf> = serde_json::from_value(payload["files"].clone())?;
            let ctx = context(task)?;
            let mut result = Vec::new();
            for path in paths {
                task.check()?;
                let path = std::fs::canonicalize(path)?;
                douyin_media::probe_video(&ctx, &path)?;
                result.push(path);
            }
            Ok(json!({"files":result}))
        }
        "dialog" => {
            let key = payload["key"].as_str().unwrap_or("");
            let mut dialog =
                rfd::FileDialog::new().set_title(payload["title"].as_str().unwrap_or("Chọn tệp"));
            let kind = payload["kind"].as_str().unwrap_or("file");
            dialog = match key {
                "open_project" | "save_project" => dialog
                    .add_filter("Douyinhehe project", &["json"])
                    .set_file_name("project.dhproject.json"),
                "translate.dest" => dialog
                    .add_filter("SubRip subtitles", &["srt"])
                    .set_file_name("translated.vi.srt"),
                "voice.dest" => dialog
                    .add_filter("WAV audio", &["wav"])
                    .set_file_name("narration.wav"),
                "logs.dest" => dialog
                    .add_filter("JSON lines log", &["jsonl"])
                    .set_file_name("douyinhehe-log.jsonl"),
                "batch.manifest" => dialog
                    .add_filter("Manifest CSV / JSON", &["csv", "json"])
                    .set_file_name("manifest.csv"),
                "import" => {
                    dialog.add_filter("Video", &["mp4", "mov", "mkv", "avi", "webm", "m4v"])
                }
                _ => dialog,
            };
            let current = forms.text(key);
            if !current.is_empty() {
                let current = Path::new(current);
                if kind == "folder" {
                    dialog = dialog.set_directory(current);
                } else {
                    if let Some(parent) = current.parent().filter(|p| !p.as_os_str().is_empty()) {
                        dialog = dialog.set_directory(parent);
                    }
                    if kind == "save"
                        && let Some(name) = current.file_name()
                    {
                        dialog = dialog.set_file_name(name.to_string_lossy());
                    }
                }
            }
            let files = match kind {
                "folder" => dialog.pick_folder().into_iter().collect::<Vec<_>>(),
                "save" => dialog.save_file().into_iter().collect(),
                "files" => dialog.pick_files().unwrap_or_default(),
                _ => dialog.pick_file().into_iter().collect(),
            };
            Ok(json!({"files":files,"key":payload["key"]}))
        }
        "rows" => {
            let store = store()?;
            let table = payload["table"].as_str().context("Missing table")?;
            let offset = payload["page"].as_i64().unwrap_or(0) * 50;
            let mut rows = match table {
                "sources" => store.sources(false, Some(51), offset)?,
                "downloads" => store.sources(true, Some(51), offset)?,
                "products" => store.products(51, offset)?,
                "queue" => store.render_jobs(51, offset, forms.text("batch.status"))?,
                "receipts" => store.submissions(
                    51,
                    offset,
                    forms.text("receipts.status"),
                    forms.text("receipts.search"),
                )?,
                _ => bail!("Unknown SQL table"),
            };
            for row in &mut rows {
                if table == "queue" {
                    let body: Value =
                        serde_json::from_str(row["payload"].as_str().unwrap_or("{}"))?;
                    row["source_file"] = json!(
                        Path::new(body["file"].as_str().unwrap_or(""))
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                    );
                }
                if table == "receipts" {
                    let receipt: Value =
                        serde_json::from_str(row["receipt_json"].as_str().unwrap_or("{}"))?;
                    row["provider_ids"] = receipt["provider_ids"].clone();
                    row["scheduled_at"] = receipt["scheduled_at"].clone();
                }
            }
            let next = rows.len() > 50;
            rows.truncate(50);
            let counts = if table == "queue" && payload["counts"] != false {
                store.render_counts()?
            } else {
                Value::Null
            };
            Ok(json!({"rows":rows,"next":next,"table":table,"counts":counts}))
        }
        "save_source" => {
            let grant = LicenseGrant {
                original_url: forms.text("source.url").into(),
                creator: forms.text("source.creator").into(),
                evidence: forms.text("source.evidence").into(),
                commercial: forms.flag("source.commercial"),
                derivative: forms.flag("source.derivative"),
                platforms: forms.text("source.platforms").into(),
                expires_on: forms.text("source.expires").into(),
                evidence_file: forms.text("source.evidence_file").into(),
                evidence_sha256: String::new(),
            };
            let labels = ["visual", "engagement", "product", "legibility", "freshness"];
            let weights = [0.30, 0.25, 0.20, 0.15, 0.10];
            let mut score = 0.0;
            for (k, w) in labels.into_iter().zip(weights) {
                let v = forms.number(&format!("research.{k}"));
                if !(0.0..=100.0).contains(&v) {
                    bail!("Mỗi tiêu chí phải nằm trong khoảng 0–100.");
                }
                score += v * w;
            }
            let score = douyin_domain::numbers::round_float(score, 1)?;
            let id = store()?.save_source(
                &grant,
                Some(forms.text("research.niche")),
                Some(score),
                false,
            )?;
            Ok(json!({"id":id,"score":score}))
        }
        "download" => {
            let ctx = context(task)?;
            let engines =
                douyin_media::downloader::DownloadEngines::discover(&writable_tools_dir());
            let urls = douyin_media::downloader::parse_douyin_urls(forms.text("download.urls"))?;
            let store = store()?;
            let mut files = Vec::new();
            let mut failures = Vec::new();
            for url in urls {
                if task.cancel.is_cancelled() {
                    return Ok(json!({"files":files,"cancelled":true}));
                }
                let grant = LicenseGrant {
                    original_url: url.clone(),
                    creator: forms.text("download.creator").into(),
                    evidence: forms.text("download.evidence").into(),
                    commercial: forms.flag("download.commercial"),
                    derivative: forms.flag("download.derivative"),
                    platforms: forms.text("download.platforms").into(),
                    expires_on: forms.text("download.expires").into(),
                    evidence_file: forms.text("download.evidence_file").into(),
                    evidence_sha256: String::new(),
                };
                grant.validate()?;
                store.register_download_source(&grant, forms.text("research.niche"))?;
                let request = douyin_media::downloader::DownloadRequest {
                    url: url.clone(),
                    folder: path(forms, "download.folder"),
                    mode: forms.text("download.mode").into(),
                    max_items: forms.number("download.max") as u32,
                };
                let result = douyin_media::downloader::download_authorized(
                    &ctx,
                    &engines,
                    &request,
                    &url,
                    Some(&mut |s| task.report(s)),
                );
                match result {
                    Ok(paths) => {
                        for p in paths {
                            store.update_download(&url, &p)?;
                            files.push(p);
                        }
                    }
                    Err(error) if task.cancel.is_cancelled() => {
                        return Ok(json!({"files":files,"cancelled":true,"detail":error.message}));
                    }
                    Err(error) => {
                        task.report(format!("Không thành công nguồn: {}", error.message));
                        failures.push(error.message);
                    }
                }
            }
            if files.is_empty() && !failures.is_empty() {
                bail!(
                    "Không tải được video. Chi tiết từ engine:\n{}",
                    failures
                        .iter()
                        .take(4)
                        .cloned()
                        .collect::<Vec<_>>()
                        .join("\n")
                );
            }
            Ok(json!({"files":files,"failures":failures}))
        }
        "download_health" => {
            let ctx = context(task)?;
            Ok(douyin_media::downloader::health(
                &ctx,
                &douyin_media::downloader::DownloadEngines::discover(&writable_tools_dir()),
            ))
        }
        "save_project" => {
            projects::save_project(
                Path::new(
                    payload["path"]
                        .as_str()
                        .context("Missing project filename")?,
                ),
                &payload["snapshot"],
            )?;
            Ok(payload.clone())
        }
        "load_project" => {
            let path = Path::new(
                payload["path"]
                    .as_str()
                    .context("Missing project filename")?,
            );
            let document = projects::load_project_with_validator(path, |value| {
                let state = ClipEdit::from_project_value(value)?;
                state.preset().validate()?;
                Ok(())
            })?;
            Ok(json!({"path":path,"document":document}))
        }
        "mask_frame" => {
            let clip = selected_clip(payload)?;
            let ctx = context(task)?;
            let file = douyin_storage::user_data_dir()
                .join("previews")
                .join(format!("frame-{}.png", uuid::Uuid::new_v4()));
            let target = douyin_media::extract_preview_frame(
                &ctx,
                &clip.path,
                &file,
                payload["seconds"].as_f64().unwrap_or(0.0),
                &clip.edit.fit_mode,
                clip.edit.output_size[0],
                clip.edit.output_size[1],
            )?;
            let mut image = result_image(&target)?;
            image["clip_id"] = json!(clip.id);
            image["revision"] = json!(clip.revision);
            Ok(image)
        }
        "prepare_export" => {
            if !payload["rights"].as_bool().unwrap_or(false) {
                bail!("Hãy xác nhận bạn có quyền chỉnh sửa và sử dụng các video.");
            }
            let clips: Vec<Clip> = serde_json::from_value(payload["clips"].clone())?;
            let output = payload["output"]
                .as_str()
                .filter(|p| !p.trim().is_empty())
                .context("Chưa chọn thư mục xuất.")?;
            let mut warnings = 0;
            for clip in &clips {
                task.check()?;
                let preset = clip.edit.preset();
                preset.validate()?;
                if let Some(subtitle) = &preset.subtitle {
                    let captions = douyin_domain::subtitles::parse_srt_file_text(
                        &std::fs::read_to_string(subtitle)?,
                    )?;
                    let issues = douyin_domain::subtitles::audit_captions(&captions, 42, 17.0)?;
                    if issues.iter().any(|issue| issue.severity == "error") {
                        bail!("SRT có timecode không hợp lệ. Sửa phụ đề trước khi xuất.");
                    }
                    warnings += issues.len();
                }
            }
            Ok(
                json!({"clips":clips,"output":output,"rights":true,"operation":payload["operation"],"warnings":warnings,"batch":payload["batch"]}),
            )
        }
        "render_preview" | "export" => {
            if !payload["rights"].as_bool().unwrap_or(false) {
                bail!("Hãy xác nhận bạn có quyền chỉnh sửa và sử dụng các video.");
            }
            let clips: Vec<Clip> = serde_json::from_value(payload["clips"].clone())?;
            let ctx = context(task)?;
            let folder = PathBuf::from(
                payload["output"]
                    .as_str()
                    .context("Missing output folder")?,
            );
            std::fs::create_dir_all(&folder)?;
            let mut reserved = HashSet::new();
            let mut outputs = Vec::new();
            let mut failures = Vec::new();
            let mut jobs = Vec::new();
            for clip in clips {
                let mut preset = clip.edit.preset();
                preset.validate()?;
                if name == "render_preview" {
                    let metadata = douyin_media::probe_video(&ctx, &clip.path)?;
                    let duration = metadata["format"]["duration"]
                        .as_str()
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(0.0);
                    preset = douyin_media::render::preview_preset(&preset, duration)?;
                }
                let target =
                    douyin_media::render::safe_output_path(&folder, &clip.path, &mut reserved)?;
                jobs.push((clip.path, target, preset));
            }
            let count = jobs.len();
            for (index, (source, target, preset)) in jobs.into_iter().enumerate() {
                if task.cancel.is_cancelled() {
                    return Ok(json!({"files":outputs,"failures":failures,"cancelled":true}));
                }
                task.report(format!(
                    "[{}/{}] Render video: {}",
                    index + 1,
                    count,
                    source.display()
                ));
                match douyin_media::render_video(&ctx,&source,&target,&preset,Some(&mut|s|task.report(s))){Ok(p)=>outputs.push(p),Err(error)if task.cancel.is_cancelled()=>return Ok(json!({"files":outputs,"failures":failures,"cancelled":true,"detail":error.message})),Err(error)=>failures.push(json!({"source":source,"error":error.message.chars().take(350).collect::<String>()}))};
            }
            if outputs.is_empty() {
                bail!(
                    "Không xuất được MP4 nào.\n{}",
                    failures
                        .iter()
                        .take(4)
                        .map(|v| v["error"].as_str().unwrap_or(""))
                        .collect::<Vec<_>>()
                        .join("\n")
                );
            }
            Ok(json!({"files":outputs,"failures":failures}))
        }
        "cta_preview" => {
            let preset: EditPreset = serde_json::from_value(payload.clone())?;
            let layout = douyin_media::overlay::layout_cta(
                &preset.cta,
                preset.width,
                preset.height,
                preset.cta_font_size,
                &preset.cta_position,
            )?;
            let image = douyin_media::overlay::overlay_image(&preset)?;
            let image = if let Some((left, top, right, bottom)) = layout.background {
                let x = left.max(0) as u32;
                let y = top.max(0) as u32;
                let width = (right - left).max(1) as u32;
                let height = (bottom - top).max(1) as u32;
                image::imageops::crop_imm(
                    &image,
                    x,
                    y,
                    width.min(image.width() - x),
                    height.min(image.height() - y),
                )
                .to_image()
            } else {
                image::RgbaImage::new(1, 1)
            };
            Ok(
                json!({"width":image.width(),"height":image.height(),"rgba":base64::engine::general_purpose::STANDARD.encode(image.as_raw()),"lines":layout.lines.len(),"font_size":layout.font_size,"reduced":layout.reduced}),
            )
        }
        "save_product" => Ok(
            json!({"id":store()?.save_product(forms.text("product.name"),forms.text("product.niche"),forms.text("product.url"),forms.text("product.campaign"))?}),
        ),
        "metrics" => {
            let metric = douyin_domain::metrics::as_dict(
                &json!({"views":forms.number("metrics.views")as i64,"clicks":forms.number("metrics.clicks")as i64,"orders":forms.number("metrics.orders")as i64,"commission":forms.number("metrics.commission")}),
            )?;
            let id = forms.number("metrics.product") as i64;
            if id > 0 {
                store()?.record_results(
                    id,
                    forms.number("metrics.clicks") as i64,
                    forms.number("metrics.orders") as i64,
                    forms.number("metrics.commission"),
                )?;
            }
            Ok(metric)
        }
        "report" => Ok(serde_json::to_value(
            douyin_domain::reports::prepare_report(&path(forms, "report.path"))?,
        )?),
        "srt_qc" => {
            let contents = std::fs::read_to_string(path(forms, "translate.src"))?;
            let captions = douyin_domain::subtitles::parse_srt_file_text(&contents)?;
            let issues = douyin_domain::subtitles::audit_captions(&captions, 42, 17.0)?;
            Ok(
                json!({"captions":captions,"issues":issues,"text":douyin_domain::subtitles::format_srt(&captions)}),
            )
        }
        "glossary_load" => Ok(Value::Object(douyin_domain::glossary::load_glossary(
            &douyin_storage::user_data_dir(),
            forms.text("translate.niche"),
        )?)),
        "glossary_save" => {
            let value: Value = serde_json::from_str(forms.text("glossary"))?;
            let body = douyin_domain::glossary::glossary_document(&value)?;
            let file = douyin_domain::glossary::glossary_path(
                &douyin_storage::user_data_dir(),
                forms.text("translate.niche"),
            )?;
            douyin_storage::files::atomic_write_text(&file, &body)?;
            Ok(json!({"path":file}))
        }
        "translate" => {
            validate_target(forms, "translate.dest", "srt", "Cần chọn file SRT đích.")?;
            if douyin_storage::files::absolute_path(&path(forms, "translate.src"))?
                == douyin_storage::files::absolute_path(&path(forms, "translate.dest"))?
            {
                bail!("Phải dùng file SRT đích khác file nguồn.");
            }
            let source = std::fs::read_to_string(path(forms, "translate.src"))?;
            let captions = douyin_domain::subtitles::parse_srt_file_text(&source)?;
            let captions: Vec<_> = captions
                .into_iter()
                .map(|c| douyin_integrations::gemini::Caption {
                    start_end: c.start_end,
                    text: c.text,
                })
                .collect();
            let key = credentials::get_secret(GEMINI_SECRET)?;
            let client = douyin_integrations::gemini::GeminiClient::new(&key)?;
            let options = douyin_integrations::gemini::TranslationOptions {
                model: forms.text("translate.model").into(),
                confirmed_free_tier: forms.flag("translate.free"),
                glossary: serde_json::from_str(forms.text("glossary"))?,
                context: forms.text("translate.context").into(),
                review: forms.flag("translate.review"),
            };
            let result = client.translate(&captions, &store()?, &options, &task.cancel)?;
            let captions: Vec<_> = result
                .into_iter()
                .map(|c| douyin_domain::subtitles::Caption {
                    start_end: c.start_end,
                    text: c.text,
                })
                .collect();
            let body = douyin_domain::subtitles::format_srt(&captions);
            let asset = douyin_storage::assets::create_asset_with(
                &path(forms, "translate.dest"),
                payload["version"].as_u64().unwrap_or(1) as u32,
                |staged| {
                    douyin_storage::files::atomic_write_text(staged, &body)?;
                    Ok(staged.to_owned())
                },
                &|| {
                    task.check()?;
                    Ok(())
                },
            )?;
            Ok(json!({"asset":asset,"kind":"subtitle","text":body}))
        }
        "voice" => {
            validate_target(forms, "voice.dest", "wav", "Cần chọn file WAV đích.")?;
            let ctx = context(task)?;
            let asset = douyin_storage::assets::create_asset_with(
                &path(forms, "voice.dest"),
                payload["version"].as_u64().unwrap_or(1) as u32,
                |staged| {
                    Ok(if forms.text("voice.engine") == "piper" {
                        douyin_media::tts::piper_voice(
                            &ctx,
                            forms.text("voice.text"),
                            staged,
                            &path(forms, "voice.piper"),
                            &path(forms, "voice.model"),
                        )?
                    } else {
                        douyin_media::tts::system_voice(
                            &ctx,
                            forms.text("voice.text"),
                            staged,
                            forms.text("voice.id"),
                        )?
                    })
                },
                &|| {
                    task.check()?;
                    Ok(())
                },
            )?;
            Ok(json!({"asset":asset,"kind":"voice"}))
        }
        "transcribe" => {
            #[cfg(feature = "native-models")]
            {
                let ctx = context(task)?;
                let source = path(forms, "subtitle.file");
                if !source.is_file() {
                    bail!("Hãy chọn video nguồn có thật.");
                }
                let model_name = if forms.text("subtitle.model_dir").is_empty() {
                    forms.text("subtitle.model")
                } else {
                    forms.text("subtitle.model_dir")
                };
                let model = douyin_media::models::resolve_model(
                    &ctx,
                    model_name,
                    &douyin_media::models::default_model_cache(),
                    Some(&mut |message| task.report(message)),
                )?;
                let configured_vad = path(forms, "subtitle.vad");
                let vad = douyin_media::models::discover_vad_model(
                    (!forms.text("subtitle.vad").is_empty()).then_some(configured_vad.as_path()),
                )?;
                let mut settings = douyin_media::models::ASRSettings::new(model, vad);
                settings.runtime = douyin_media::models::discover_onnx_runtime();
                let asset = douyin_storage::assets::create_asset_with(
                    &source.with_extension("zh.srt"),
                    payload["version"].as_u64().unwrap_or(1) as u32,
                    |staged| {
                        Ok(douyin_media::models::transcribe_to_srt(
                            &ctx,
                            &source,
                            staged,
                            &settings,
                            Some(&mut |s| task.report(s)),
                        )?)
                    },
                    &|| {
                        task.check()?;
                        Ok(())
                    },
                )?;
                Ok(json!({"asset":asset,"kind":"subtitle"}))
            }
            #[cfg(not(feature = "native-models"))]
            {
                bail!("Bản build này chưa bật native-models; cần bản portable đầy đủ OCR/ASR.")
            }
        }
        "download_update" => Ok(douyin_media::downloader_update::update_ytdlp(
            &context(task)?,
            &writable_tools_dir(),
            payload["confirmed"] == true,
        )?),
        "voices" => Ok(serde_json::to_value(douyin_media::tts::system_voices()?)?),
        "ocr_check" => {
            let ctx = context(task)?;
            let configured = path(forms, "models.folder");
            let models = douyin_media::models::discover_ocr_models(
                (!forms.text("models.folder").is_empty()).then_some(configured.as_path()),
            );
            let status = douyin_media::models::check_ocr_assets(&models);
            if status.ready {
                models.verify(&ctx)?;
            }
            Ok(serde_json::to_value(status)?)
        }
        "ocr" => {
            #[cfg(feature = "native-models")]
            {
                let ctx = context(task)?;
                let configured = path(forms, "models.folder");
                let models = douyin_media::models::discover_ocr_models(
                    (!forms.text("models.folder").is_empty()).then_some(configured.as_path()),
                );
                let engine = douyin_media::models::NativeOCR::new(&ctx, &models)?;
                let regions = engine.detect(
                    &ctx,
                    Path::new(
                        payload["path"]
                            .as_str()
                            .context("Capture a mask frame first")?,
                    ),
                    0.55,
                )?;
                Ok(json!({"regions":regions}))
            }
            #[cfg(not(feature = "native-models"))]
            {
                bail!("Bản build này chưa bật native-models; cần bản portable đầy đủ OCR/ASR.")
            }
        }
        "channels" => Ok(serde_json::to_value(postiz(forms)?.load_channel_schemas(
            payload["refresh"] == true,
            4,
            &task.cancel,
        )?)?),
        "prepare_publish" => {
            if !forms.flag("publish.review") {
                bail!("Cần đánh dấu duyệt quyền và kiểm tra trước khi đăng.");
            }
            let caption = forms.text("publish.caption").trim();
            if !caption.to_lowercase().contains("nguồn")
                && !caption.to_lowercase().contains("source")
            {
                bail!("Mô tả phải ghi nguồn rõ ràng trước khi xuất bản.");
            }
            let file = path(forms, "publish.file");
            let identity = douyin_storage::files::file_identity(&file)?;
            let scheduled = chrono::DateTime::parse_from_rfc3339(forms.text("publish.when"))?
                .with_timezone(&chrono::Utc);
            let targets: Vec<Value> = serde_json::from_value(payload["targets"].clone())?;
            let request = douyin_integrations::submissions::PublishRequest::capture_file(
                &file,
                scheduled,
                &targets,
                caption,
                forms.text("postiz.url"),
                Some(&identity),
                &task.cancel,
            )?;
            let secret = credentials::get_secret(POSTIZ_SECRET)?;
            let review_details = serde_json::to_string_pretty(&request.integrations)?;
            Ok(json!({"request":request,"key":secret,"review_details":review_details}))
        }
        "publish" => {
            let request: douyin_integrations::submissions::PublishRequest =
                serde_json::from_value(payload["request"].clone())?;
            let secret = payload["key"]
                .as_str()
                .context("Missing captured credential")?;
            let client = douyin_integrations::PostizClient::new(secret, &request.base_url)?;
            let asset = AssetRef::from_json(&request.asset)?;
            let result = douyin_integrations::submissions::submit_request(
                Arc::new(store()?),
                &client,
                &request,
                &task.cancel,
                &mut || verify_publish_asset(&asset, &task.cancel),
            )?;
            Ok(result)
        }
        "reconcile" => {
            validate_reconcile(payload)?;
            let request: Value = serde_json::from_str(
                payload["request_json"]
                    .as_str()
                    .context("Missing request")?,
            )?;
            if douyin_integrations::postiz::validate_postiz_url(forms.text("postiz.url"))?
                != request["base_url"].as_str().unwrap_or("")
            {
                bail!("API URL hiện tại khác server của receipt.");
            }
            let candidates = douyin_integrations::submissions::reconciliation_candidates(
                &postiz(forms)?,
                payload,
            )?;
            Ok(json!({"submission":payload,"candidates":candidates}))
        }
        "mark_not_sent" | "accept_reconciliation" => {
            let row = if name == "mark_not_sent" {
                payload
            } else {
                &payload["submission"]
            };
            validate_reconcile(row)?;
            let id = row["id"]
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| row["id"].to_string());
            let mut receipt: Value =
                serde_json::from_str(row["receipt_json"].as_str().unwrap_or("{}"))?;
            let status = if name == "mark_not_sent" {
                "not_sent"
            } else {
                "accepted"
            };
            receipt["status"] = json!(status);
            if name == "mark_not_sent" {
                receipt["reconciliation"] = json!("user_confirmed_no_posts");
            } else {
                let candidates = payload["candidates"]
                    .as_array()
                    .context("Missing candidates")?;
                receipt["provider_ids"] = json!(
                    candidates
                        .iter()
                        .map(|r| r["id"].clone())
                        .collect::<Vec<_>>()
                );
                receipt["provider_posts"] = json!(
                    candidates
                        .iter()
                        .map(|r| json!({"post_id":r["id"],"integration_id":r["integration_id"]}))
                        .collect::<Vec<_>>()
                );
                receipt["reconciliation"] = json!("user_confirmed");
            }
            store()?.update_submission(&id, status, &receipt, "", None)?;
            Ok(json!({"id":id,"status":status}))
        }
        "save_secret" => {
            credentials::save_secret(
                payload["name"].as_str().context("Missing secret name")?,
                forms.text(payload["field"].as_str().context("Missing field")?),
            )?;
            Ok(json!({"saved":true}))
        }
        "delete_secret" => {
            credentials::delete_secret(payload["name"].as_str().context("Missing secret name")?)?;
            Ok(json!({"deleted":true}))
        }
        "load_secrets" => {
            let mut values = serde_json::Map::new();
            for (k, field) in [("gemini", "secret.gemini"), ("postiz", "secret.postiz")] {
                values.insert(field.into(), json!(credentials::get_secret(k)?));
            }
            Ok(Value::Object(values))
        }
        "preferences" => {
            let mut prefs = Preferences::load()?;
            prefs.appearance = Some(
                if forms.flag("appearance.light") {
                    "light"
                } else {
                    "dark"
                }
                .into(),
            );
            prefs.cpu_threads = Some(forms.number("cpu.threads") as usize);
            prefs
                .legacy
                .insert("postiz_url".into(), forms.text("postiz.url").into());
            if !forms.text("window.geometry").is_empty() {
                prefs.legacy.insert(
                    "native_window_geometry".into(),
                    forms.text("window.geometry").into(),
                );
            }
            prefs.save()?;
            douyin_runtime::resources::configure_threads(forms.number("cpu.threads") as usize)?;
            Ok(json!({"saved":true}))
        }
        "privacy_scrub" => {
            store()?.scrub_private_metadata()?;
            Ok(json!({"scrubbed":true}))
        }
        "preflight" => Ok(douyin_media::render::delivery_preflight(
            &context(task)?,
            &path(forms, "delivery.file"),
            forms.text("delivery.credit"),
            forms.text("delivery.platform"),
        )?),
        "enqueue" => {
            let (a, b) = douyin_batch::enqueue_manifest(
                &store()?,
                &path(forms, "batch.manifest"),
                &task.cancel,
                &mut |s| task.report(s),
            )?;
            Ok(json!({"added":a,"duplicates":b}))
        }
        "local_manifest" => {
            let result = douyin_batch::create_local_manifest(
                &path(forms, "batch.source"),
                &path(forms, "batch.manifest"),
                forms.flag("batch.rights"),
                forms.text("batch.expires"),
                &task.cancel,
                &mut |s| task.report(s),
            )?;
            Ok(json!({"path":result}))
        }
        "run_queue" => Ok(douyin_batch::run_queue(
            &store()?,
            &context(task)?,
            &path(forms, "batch.output"),
            1,
            &mut |s| task.report(s),
        )?),
        "retry_failed" => Ok(json!({"retried":store()?.retry_failed_renders()?})),
        "retry_selected" => Ok(
            json!({"retried":store()?.retry_render(payload["id"].as_i64().context("Select a failed job")?)?}),
        ),
        "recover_queue" => Ok(json!({"recovered":store()?.recover_interrupted_renders()?})),
        "export_logs" => {
            let target = douyin_runtime::logging::EventLog::new(&douyin_storage::user_data_dir())
                .export(&path(forms, "logs.dest"))?;
            Ok(json!({"path":target}))
        }
        "open_path" => {
            let target = payload["path"].as_str().context("Missing path")?;
            #[cfg(windows)]
            {
                std::process::Command::new("explorer").arg(target).spawn()?;
            }
            #[cfg(not(windows))]
            {
                std::process::Command::new("xdg-open").arg(target).spawn()?;
            }
            Ok(Value::Null)
        }
        _ => bail!("Unsupported desktop operation: {name}"),
    }
}
pub fn tools_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|p| p.join("bin")))
        .unwrap_or_else(|| PathBuf::from("bin"))
}

fn validate_reconcile(row: &Value) -> Result<()> {
    if row["status"] != "unknown" && row["status"] != "sending" {
        bail!("Chọn lượt gửi đang chờ đối soát.");
    }
    if row["status"] == "sending"
        && row["lease_expires"].as_f64().unwrap_or(0.0) > chrono::Utc::now().timestamp() as f64
    {
        bail!("Lượt gửi đang hoạt động. Chờ kết quả trước khi đối soát.");
    }
    Ok(())
}

fn validate_target(forms: &Forms, key: &str, extension: &str, message: &str) -> Result<()> {
    let raw = forms.text(key);
    if raw.trim().is_empty()
        || Path::new(raw)
            .extension()
            .and_then(|e| e.to_str())
            .is_none_or(|e| !e.eq_ignore_ascii_case(extension))
    {
        bail!("{message}");
    }
    Ok(())
}

pub(crate) fn writable_tools_dir() -> PathBuf {
    douyin_storage::user_data_dir().join("tools")
}
pub(crate) fn verify_publish_asset(
    asset: &AssetRef,
    cancel: &douyin_runtime::CancelToken,
) -> douyin_integrations::Result<()> {
    asset
        .verify_with(&|| {
            cancel.check()?;
            Ok(())
        })
        .map_err(douyin_integrations::classify_asset_error)
}

#[cfg(test)]
mod tests {
    #[test]
    fn credential_names_preserve_existing_keyring_entries() {
        assert_eq!(super::GEMINI_SECRET, "gemini");
        assert_eq!(super::POSTIZ_SECRET, "postiz");
    }
}
