//! User-supplied manifests and recoverable local rendering; no remote posting.
#![forbid(unsafe_code)]

use anyhow::{Context, Result, bail};
use douyin_media::{
    EditPreset, MediaContext, downloader::parse_douyin_urls, masks::parse_regions, probe_video,
    render::safe_source_metadata, render_video,
};
use douyin_runtime::{CancelToken, RuntimeError};
use douyin_storage::{
    DataError, LicenseGrant, Store,
    assets::AssetRef,
    canonical_json,
    files::{absolute_path, atomic_write_text, file_sha256_with},
    now_utc,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    thread,
    time::Duration,
};

pub const ALLOWED_EXTENSIONS: [&str; 4] = ["mp4", "mov", "mkv", "webm"];

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BatchItem {
    pub file: PathBuf,
    pub original_url: String,
    #[serde(default)]
    pub creator: String,
    #[serde(default)]
    pub evidence: String,
    pub commercial: bool,
    pub derivative: bool,
    pub platforms: String,
    pub niche: String,
    pub fit: String,
    pub cta: String,
    pub subtitle: Option<PathBuf>,
    pub brightness: f64,
    pub contrast: f64,
    pub saturation: f64,
    pub expires_on: String,
    pub evidence_file: Option<PathBuf>,
    pub evidence_sha256: String,
    pub masks: String,
    pub trim_start: f64,
    pub trim_end: Option<f64>,
}

impl BatchItem {
    pub fn grant(&self) -> LicenseGrant {
        LicenseGrant {
            original_url: self.original_url.clone(),
            creator: self.creator.clone(),
            evidence: self.evidence.clone(),
            commercial: self.commercial,
            derivative: self.derivative,
            platforms: self.platforms.clone(),
            expires_on: self.expires_on.clone(),
            evidence_file: self
                .evidence_file
                .as_ref()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default(),
            evidence_sha256: self.evidence_sha256.clone(),
        }
    }
    pub fn validate(&self) -> Result<()> {
        self.grant().validate()?;
        if !self.original_url.starts_with("local://")
            && parse_douyin_urls(&self.original_url)? != [self.original_url.clone()]
        {
            return Err(DataError::value(
                "Nguồn phải là URL Douyin HTTPS hoặc local:// cho video tự quay.",
            )
            .into());
        }
        if !self.file.is_file() || !supported(&self.file) {
            return Err(DataError::value(format!(
                "File video không tồn tại hoặc không hỗ trợ: {}",
                self.file.display()
            ))
            .into());
        }
        self.preset()?.validate()?;
        Ok(())
    }
    pub fn preset(&self) -> Result<EditPreset> {
        Ok(EditPreset {
            original_url: self.original_url.clone(),
            creator: String::new(),
            fit: self.fit.clone(),
            cta: self.cta.clone(),
            subtitle: self.subtitle.clone(),
            brightness: self.brightness,
            contrast: self.contrast,
            saturation: self.saturation,
            masks: parse_regions(&self.masks)?,
            trim_start: self.trim_start,
            trim_end: self.trim_end,
            ..EditPreset::default()
        })
    }
    pub fn payload(&self) -> Result<Value> {
        let mut value = serde_json::to_value(self)?;
        let object = value
            .as_object_mut()
            .context("Batch item must serialize to object")?;
        for key in ["creator", "evidence", "evidence_file", "evidence_sha256"] {
            object.remove(key);
        }
        object.insert("creator".into(), json!(""));
        object.insert("evidence".into(), json!(""));
        Ok(value)
    }
    pub fn from_payload(value: &Value) -> Result<Self> {
        let mut row = value
            .as_object()
            .context("Render payload must be an object")?
            .clone();
        row.remove("assets");
        row.entry("creator").or_insert(json!(""));
        row.entry("evidence").or_insert(json!(""));
        // Dataclass defaults also apply to historical payloads which predate these fields.
        for (key, value) in [
            (
                "platforms",
                json!("facebook,tiktok,youtube,instagram,threads"),
            ),
            ("niche", json!("")),
            ("fit", json!("crop")),
            ("cta", json!("")),
            ("subtitle", Value::Null),
            ("brightness", json!(0)),
            ("contrast", json!(1)),
            ("saturation", json!(1)),
            ("expires_on", json!("")),
            ("evidence_file", Value::Null),
            ("evidence_sha256", json!("")),
            ("masks", json!("")),
            ("trim_start", json!(0.0)),
            ("trim_end", Value::Null),
        ] {
            row.entry(key).or_insert(value);
        }
        Ok(serde_json::from_value(Value::Object(row))?)
    }
}

fn supported(path: &Path) -> bool {
    path.extension()
        .and_then(|s| s.to_str())
        .is_some_and(|s| ALLOWED_EXTENSIONS.contains(&s.to_lowercase().as_str()))
}

fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(v) => !v.is_empty(),
        Value::Object(v) => !v.is_empty(),
    }
}

fn string(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Null => "None".into(),
        Value::Bool(true) => "True".into(),
        Value::Bool(false) => "False".into(),
        _ => value.to_string(),
    }
}

fn text(row: &Value, key: &str, default: &str) -> String {
    row.get(key)
        .filter(|v| truthy(v))
        .map(string)
        .unwrap_or_else(|| default.into())
}

fn boolean(value: Option<&Value>, key: &str) -> Result<bool> {
    let absent = Value::Bool(false);
    let value = value.unwrap_or(&absent);
    if let Some(result) = value.as_bool() {
        return Ok(result);
    }
    match string(value).trim().to_lowercase().as_str() {
        "true" | "yes" | "1" | "có" => Ok(true),
        "false" | "no" | "0" | "không" | "" => Ok(false),
        _ => Err(DataError::value(format!("{key} phải là true/false")).into()),
    }
}

fn number(value: Option<&Value>, key: &str, default: f64) -> Result<f64> {
    fn representation(value: &str) -> String {
        use unicode_general_category::{GeneralCategory as G, get_general_category};
        let quote = if value.contains('\'') && !value.contains('"') {
            '"'
        } else {
            '\''
        };
        let mut output = String::from(quote);
        for c in value.chars() {
            match c {
                '\\' => output.push_str("\\\\"),
                '\n' => output.push_str("\\n"),
                '\r' => output.push_str("\\r"),
                '\t' => output.push_str("\\t"),
                _ if c == quote => {
                    output.push('\\');
                    output.push(c);
                }
                _ if c != ' '
                    && matches!(
                        get_general_category(c),
                        G::Control
                            | G::Format
                            | G::Surrogate
                            | G::PrivateUse
                            | G::Unassigned
                            | G::LineSeparator
                            | G::ParagraphSeparator
                            | G::SpaceSeparator
                    ) =>
                {
                    let n = c as u32;
                    if n <= 0xff {
                        output.push_str(&format!("\\x{n:02x}"));
                    } else if n <= 0xffff {
                        output.push_str(&format!("\\u{n:04x}"));
                    } else {
                        output.push_str(&format!("\\U{n:08x}"));
                    }
                }
                _ => output.push(c),
            }
        }
        output.push(quote);
        output
    }
    let Some(value) = value else {
        return Ok(default);
    };
    let result = match value {
        Value::Null => default,
        // _number's blank check uses str.strip, which additionally recognizes
        // U+001C–U+001F. float(nonblank_text) does NOT strip those C0 controls.
        Value::String(s) if douyin_domain::text::strip(s).is_empty() => default,
        Value::String(s) => {
            let error = || {
                DataError::value(format!(
                    "could not convert string to float: {}",
                    representation(s)
                ))
            };
            let digits: Vec<char> = s
                .trim()
                .chars()
                .map(|c| {
                    douyin_domain::text::decimal_digit(c)
                        .map(|digit| char::from(b'0' + digit))
                        .unwrap_or(c)
                })
                .collect();
            let mut normalized = String::with_capacity(s.len());
            for (index, c) in digits.iter().copied().enumerate() {
                if c == '_' {
                    if index == 0
                        || !digits[index - 1].is_ascii_digit()
                        || !digits.get(index + 1).is_some_and(char::is_ascii_digit)
                    {
                        return Err(error().into());
                    }
                } else {
                    normalized.push(c);
                }
            }
            normalized.parse::<f64>().map_err(|_| error())?
        }
        Value::Number(n) => {
            let result = n.as_f64().ok_or_else(|| DataError {
                kind: "OverflowError",
                message: "int too large to convert to float".into(),
            })?;
            if !n.to_string().contains(['.', 'e', 'E']) && !result.is_finite() {
                return Err(DataError {
                    kind: "OverflowError",
                    message: "int too large to convert to float".into(),
                }
                .into());
            }
            result
        }
        _ => return Err(DataError::value(format!("{key} cần là số.")).into()),
    };
    if !result.is_finite() {
        return Err(DataError::value(format!("{key} cần là số hữu hạn.")).into());
    }
    Ok(result)
}

fn path_field(row: &Value, key: &str, base: &Path) -> Result<Option<PathBuf>> {
    let Some(value) = row.get(key).filter(|v| truthy(v)) else {
        return Ok(None);
    };
    let path = Path::new(value.as_str().context("Path must be a string")?);
    Ok(Some(absolute_path(&if path.is_absolute() {
        path.to_owned()
    } else {
        base.join(path)
    })?))
}

pub fn parse_manifest_row(row: &Value, base: &Path) -> Result<BatchItem> {
    if !row.get("file").is_some_and(truthy) || !row.get("original_url").is_some_and(truthy) {
        return Err(DataError::value("Thiếu file hoặc URL nguồn.").into());
    }
    let masks = if row.get("masks").is_some_and(Value::is_array) {
        douyin_storage::identity::json_dumps(&row["masks"], false)?
    } else {
        text(row, "masks", "")
    };
    let end = number(row.get("trim_end"), "trim_end", 0.0)?;
    Ok(BatchItem {
        file: path_field(row, "file", base)?.context("file missing")?,
        original_url: string(&row["original_url"]).trim().into(),
        creator: String::new(),
        evidence: String::new(),
        commercial: boolean(row.get("commercial"), "commercial")?,
        derivative: boolean(row.get("derivative"), "derivative")?,
        platforms: text(
            row,
            "platforms",
            "facebook,tiktok,youtube,instagram,threads",
        ),
        niche: text(row, "niche", ""),
        fit: text(row, "fit", "crop"),
        cta: text(row, "cta", ""),
        // pathlib only resolves the main video here. A relative subtitle retains
        // its lexical '..' segments in persisted payloads and deduplication keys.
        subtitle: row
            .get("subtitle")
            .filter(|v| truthy(v))
            .map(|v| -> Result<PathBuf> {
                let value = Path::new(v.as_str().context("Path must be a string")?);
                Ok(if value.is_absolute() {
                    value.to_owned()
                } else {
                    base.join(value)
                })
            })
            .transpose()?,
        brightness: number(row.get("brightness"), "brightness", 0.0)?,
        contrast: number(row.get("contrast"), "contrast", 1.0)?,
        saturation: number(row.get("saturation"), "saturation", 1.0)?,
        expires_on: text(row, "expires_on", "").trim().into(),
        evidence_file: None,
        evidence_sha256: String::new(),
        masks,
        trim_start: number(row.get("trim_start"), "trim_start", 0.0)?,
        trim_end: if end == 0.0 { None } else { Some(end) },
    })
}

pub fn read_manifest(path: &Path, limit: usize) -> Result<Vec<BatchItem>> {
    let manifest = absolute_path(path)?;
    let extension = manifest
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_lowercase();
    if !manifest.is_file() || !["csv", "json"].contains(&extension.as_str()) {
        return Err(DataError::value("Cần file danh sách CSV hoặc JSON có thật.").into());
    }
    if manifest.metadata()?.len() > 3_000_000 {
        return Err(DataError::value("Manifest lớn hơn giới hạn 3 MB.").into());
    }
    let bytes = fs::read(&manifest)?;
    let source = std::str::from_utf8(&bytes)?.trim_start_matches('\u{feff}');
    let rows: Vec<Value> = if extension == "csv" {
        let mut reader = csv::ReaderBuilder::new()
            .flexible(true)
            .from_reader(source.as_bytes());
        let headers = reader.headers()?.clone();
        if !["file", "original_url"]
            .iter()
            .all(|key| headers.iter().any(|column| column == *key))
        {
            return Err(DataError::value("CSV thiếu các cột: file, original_url").into());
        }
        reader
            .records()
            .map(|record| {
                let record = record?;
                let mut value = serde_json::Map::new();
                for (index, key) in headers.iter().enumerate() {
                    value.insert(
                        key.into(),
                        record.get(index).map(|s| json!(s)).unwrap_or(Value::Null),
                    );
                }
                Ok(Value::Object(value))
            })
            .collect::<Result<Vec<_>>>()?
    } else {
        let value: Value =
            serde_json::from_str(source).map_err(|error| DataError::value(error.to_string()))?;
        value
            .as_array()
            .cloned()
            .ok_or_else(|| DataError::value(format!("Cần 1 đến {limit} dòng dữ liệu.")))?
    };
    if rows.is_empty() || rows.len() > limit {
        return Err(DataError::value(format!("Cần 1 đến {limit} dòng dữ liệu.")).into());
    }
    let base = manifest.parent().context("Manifest parent missing")?;
    rows.iter()
        .enumerate()
        .map(|(index, row)| {
            if !row.is_object() {
                return Err(
                    DataError::value(format!("Dòng {} phải là một object.", index + 1)).into(),
                );
            }
            let item = parse_manifest_row(row, base).and_then(|item| {
                item.validate()?;
                Ok(item)
            });
            item.map_err(|error| DataError::value(format!("Dòng {}: {}", index + 1, error)).into())
        })
        .collect()
}

pub fn job_key(
    item: &BatchItem,
    cancel: &CancelToken,
    progress: &mut dyn FnMut(&str),
) -> Result<String> {
    job_key_version(item, 4, cancel, progress)
}

fn hash(path: &Path, cancel: &CancelToken, progress: &mut dyn FnMut(&str)) -> Result<String> {
    let name = path
        .file_name()
        .context("File name missing")?
        .to_string_lossy();
    let mut previous = None;
    file_sha256_with(
        path,
        &|| {
            cancel.check()?;
            Ok(())
        },
        &mut |done, total| {
            let percent = done.saturating_mul(100) / total.max(1);
            if previous != Some(percent) {
                progress(&format!("{percent}% · {name}"));
                previous = Some(percent);
            }
        },
    )
}

fn job_key_version(
    item: &BatchItem,
    version: u32,
    cancel: &CancelToken,
    progress: &mut dyn FnMut(&str),
) -> Result<String> {
    let mut payload = item.payload()?;
    let file = hash(&item.file, cancel, progress)?;
    let subtitle = item
        .subtitle
        .as_deref()
        .map(|path| hash(path, cancel, progress))
        .transpose()?;
    payload["input_sha256"] = json!({"file":file,"subtitle":subtitle});
    let text = canonical_json(&payload)?;
    let mut digest = Sha256::new();
    digest.update(format!("douyinhehe-v{version}-render\0").as_bytes());
    digest.update(text.as_bytes());
    Ok(format!("{:x}", digest.finalize()))
}

pub fn enqueue_manifest(
    store: &Store,
    path: &Path,
    cancel: &CancelToken,
    progress: &mut dyn FnMut(&str),
) -> Result<(usize, usize)> {
    let items = read_manifest(path, 500)?;
    let mut jobs = Vec::new();
    for item in items {
        let key = job_key(&item, cancel, progress)?;
        let mut assets = serde_json::Map::new();
        assets.insert(
            "file".into(),
            AssetRef::inspect_with(&item.file, 1, &|| {
                cancel.check()?;
                Ok(())
            })?
            .to_json()?,
        );
        if let Some(subtitle) = &item.subtitle {
            assets.insert(
                "subtitle".into(),
                AssetRef::inspect_with(subtitle, 1, &|| {
                    cancel.check()?;
                    Ok(())
                })?
                .to_json()?,
            );
        }
        let mut payload = item.payload()?;
        payload["assets"] = Value::Object(assets);
        if key != job_key(&item, cancel, &mut |_| {})? {
            return Err(DataError::value(
                "Đầu vào thay đổi trong khi xếp hàng. Nhập lại manifest.",
            )
            .into());
        }
        jobs.push((key, payload));
    }
    cancel.check()?;
    store.enqueue_renders(&jobs)
}

pub fn safe_output_path(
    folder: &Path,
    source: &Path,
    reserved: &mut HashSet<PathBuf>,
) -> Result<PathBuf> {
    let folder = absolute_path(folder)?;
    let source = absolute_path(source)?;
    let stem = source
        .file_stem()
        .context("Output stem missing")?
        .to_string_lossy();
    for index in 1..=10000 {
        let suffix = if index == 1 {
            "_edited".into()
        } else {
            format!("_edited_{index}")
        };
        let target = folder.join(format!("{stem}{suffix}.mp4"));
        if target != source && !reserved.contains(&target) && !target.exists() {
            reserved.insert(target.clone());
            return Ok(target);
        }
    }
    Err(DataError::runtime("Thư mục xuất đã có quá nhiều tên trùng.").into())
}

struct RenderLease {
    stop: crossbeam_channel::Sender<()>,
    worker: Option<thread::JoinHandle<()>>,
}
impl RenderLease {
    fn new(store: &Store, id: i64, owner: String) -> Self {
        let (stop, receiver) = crossbeam_channel::bounded(1);
        let store = Store {
            path: store.path.clone(),
        };
        let worker = thread::spawn(move || {
            while receiver.recv_timeout(Duration::from_secs(10)).is_err() {
                match store.heartbeat_render(id, &owner) {
                    Ok(true) | Err(_) => {}
                    Ok(false) => break,
                }
            }
        });
        Self {
            stop,
            worker: Some(worker),
        }
    }
}
impl Drop for RenderLease {
    fn drop(&mut self) {
        let _ = self.stop.send(());
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn filename(stem: &str) -> String {
    use unicode_general_category::{GeneralCategory as G, get_general_category};
    stem.chars()
        .take(64)
        .map(|c| {
            if matches!(c, '_' | '.' | '-')
                || matches!(
                    get_general_category(c),
                    G::UppercaseLetter
                        | G::LowercaseLetter
                        | G::TitlecaseLetter
                        | G::ModifierLetter
                        | G::OtherLetter
                        | G::DecimalNumber
                        | G::LetterNumber
                        | G::OtherNumber
                )
            {
                c
            } else {
                '_'
            }
        })
        .collect()
}

fn render_job(
    store: &Store,
    context: &MediaContext,
    job: &Value,
    outdir: &Path,
    progress: &mut dyn FnMut(&str),
) -> Result<PathBuf> {
    let id = job["id"].as_i64().context("Render ID missing")?;
    let owner = job["owner_token"]
        .as_str()
        .context("Render owner missing")?;
    let key = job["job_key"].as_str().context("Render key missing")?;
    let mut payload: Value =
        serde_json::from_str(job["payload"].as_str().context("Render payload missing")?)?;
    let item = BatchItem::from_payload(&payload)?;
    item.validate()?;
    if !payload.get("assets").is_some_and(truthy) {
        if job_key_version(&item, 3, &context.cancel, &mut |_| {})? != key {
            bail!("Job cũ có đầu vào không khớp. Nhập lại manifest để xác nhận.");
        }
        let mut assets = serde_json::Map::new();
        assets.insert("file".into(), AssetRef::inspect(&item.file, 1)?.to_json()?);
        if let Some(subtitle) = &item.subtitle {
            assets.insert(
                "subtitle".into(),
                AssetRef::inspect(subtitle, 1)?.to_json()?,
            );
        }
        if job_key_version(&item, 3, &context.cancel, &mut |_| {})? != key {
            bail!("Đầu vào thay đổi khi nâng cấp job.");
        }
        payload["assets"] = Value::Object(assets);
        store.bind_render_assets(id, owner, &payload)?;
    }
    let assets = payload["assets"]
        .as_object()
        .context("Job assets invalid")?;
    let mut required = HashMap::from([("file", &item.file)]);
    if let Some(subtitle) = &item.subtitle {
        required.insert("subtitle", subtitle);
    }
    if assets.len() != required.len() || !required.keys().all(|key| assets.contains_key(*key)) {
        bail!("Job thiếu tham chiếu asset kỳ vọng.");
    }
    for (key, path) in &required {
        let asset = AssetRef::from_json(&assets[*key])?;
        if asset.path != absolute_path(path)? {
            bail!("Đường dẫn asset không khớp job.");
        }
        asset.verify_with(&|| {
            context.cancel.check()?;
            Ok(())
        })?;
    }
    let source_name = item
        .file
        .file_stem()
        .context("Source filename missing")?
        .to_string_lossy();
    let mut destination = outdir.join(format!(
        "{}_{}.mp4",
        filename(&source_name),
        key.chars().take(10).collect::<String>()
    ));
    if destination.exists() {
        destination = safe_output_path(outdir, &destination, &mut HashSet::new())?;
    }
    progress(&format!(
        "#{id} Render {}",
        item.file
            .file_name()
            .context("Source filename missing")?
            .to_string_lossy()
    ));
    let temporary = tempfile::Builder::new()
        .prefix(".batch-")
        .tempdir_in(outdir)?;
    let staged = temporary
        .path()
        .join(destination.file_name().context("Output filename missing")?);
    render_video(
        context,
        &item.file,
        &staged,
        &item.preset()?,
        Some(progress),
    )?;
    for asset in assets.values() {
        AssetRef::from_json(asset)?.verify_with(&|| {
            context.cancel.check()?;
            Ok(())
        })?;
    }
    context.cancel.check()?;
    if !store.heartbeat_render(id, owner)? {
        bail!("Render job lease was lost");
    }
    fs::hard_link(&staged, &destination)?;
    let metadata = probe_video(context, &destination)?;
    let streams: Vec<Value> = metadata["streams"].as_array().context("No output streams")?.iter().map(|s| json!({"codec_type":s.get("codec_type"),"codec_name":s.get("codec_name"),"width":s.get("width"),"height":s.get("height")})).collect();
    let sidecar = json!({"schema":"douyinhehe.provenance.v2","created_at":now_utc(),"source_url":safe_source_metadata(&item.original_url),"commercial":item.commercial,"derivative":item.derivative,"platforms":item.platforms,"niche":item.niche,"source_sha256":assets["file"]["sha256"],"output_sha256":hash(&destination,&context.cancel,&mut |_|{})?,"streams":streams});
    atomic_write_text(
        &destination.with_extension("provenance.json"),
        &serde_json::to_string_pretty(&sidecar)?,
    )?;
    store.finish_render(id, &destination.to_string_lossy(), "", owner)?;
    Ok(destination)
}

pub fn run_queue(
    store: &Store,
    context: &MediaContext,
    outdir: &Path,
    max_jobs: usize,
    progress: &mut dyn FnMut(&str),
) -> Result<Value> {
    let outdir = absolute_path(outdir)?;
    fs::create_dir_all(&outdir)?;
    let (mut done, mut failed) = (0, 0);
    for _ in 0..max_jobs {
        context.cancel.check()?;
        let Some(job) = store.claim_next_render()? else {
            break;
        };
        let id = job["id"].as_i64().context("Render ID missing")?;
        let owner = job["owner_token"]
            .as_str()
            .context("Render owner missing")?;
        let _lease = RenderLease::new(store, id, owner.into());
        match render_job(store, context, &job, &outdir, progress) {
            Ok(_) => done += 1,
            Err(error) => {
                let cancelled = context.cancel.is_cancelled()
                    || error
                        .downcast_ref::<RuntimeError>()
                        .is_some_and(|error| matches!(error, RuntimeError::Cancelled { .. }));
                if cancelled {
                    store.release_render(id, owner)?;
                    return Err(error);
                }
                if store.heartbeat_render(id, owner)? {
                    store.finish_render(
                        id,
                        "",
                        &format!("{error:#}").chars().take(800).collect::<String>(),
                        owner,
                    )?;
                }
                failed += 1;
                progress(&format!("#{id} lỗi: {error:#}"));
            }
        }
    }
    Ok(json!({"done":done,"failed":failed,"pending":store.pending_render_count()?}))
}

pub fn create_local_manifest(
    folder: &Path,
    manifest: &Path,
    rights_confirmed: bool,
    expires_on: &str,
    cancel: &CancelToken,
    progress: &mut dyn FnMut(&str),
) -> Result<PathBuf> {
    if !rights_confirmed {
        return Err(DataError::permission(
            "Phải xác nhận quyền dùng thương mại và biên tập video nguồn.",
        )
        .into());
    }
    let folder = absolute_path(folder)?;
    if !folder.is_dir() {
        return Err(DataError::value("Cần thư mục video hợp lệ.").into());
    }
    let mut files = fs::read_dir(&folder)?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<std::io::Result<Vec<_>>>()?;
    files.retain(|path| path.is_file() && supported(path));
    files.sort();
    if files.is_empty() || files.len() > 500 {
        return Err(DataError::value("Chỉ hỗ trợ từ 1 đến 500 video hợp lệ mỗi lần nhập.").into());
    }
    let mut rows = Vec::new();
    for (index, path) in files.iter().enumerate() {
        progress(&format!(
            "[{}/{}] {}",
            index + 1,
            files.len(),
            path.file_name()
                .context("Filename missing")?
                .to_string_lossy()
        ));
        let digest = hash(path, cancel, progress)?;
        rows.push(json!({"file":path,"original_url":format!("local://{digest}"),"commercial":true,"derivative":true,"expires_on":expires_on}));
    }
    let target = absolute_path(manifest)?;
    if !target
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("json"))
    {
        return Err(DataError::value("Manifest xuất cần đuôi .json.").into());
    }
    for row in &rows {
        serde_json::from_value::<LicenseGrant>(row.clone())?.validate()?;
    }
    cancel.check()?;
    atomic_write_text(&target, &serde_json::to_string_pretty(&rows)?)
}
