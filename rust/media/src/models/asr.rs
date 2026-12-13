//! FasterWhisper's default Mandarin pipeline on native CTranslate2 and Silero.
//! This ports orchestration; it deliberately does not call ct2rs' higher-level
//! generate_segments, whose windowing/VAD/alignment differs from the reference.
use crate::{MediaError, Result, render::MediaContext};
use douyin_asr_math::{self as feature_math, BlasAsset, Dispatch, NativeBlas};
use douyin_ct2_engine::{
    Config, Device, Encoded, Whisper, WhisperGenerationResult, WhisperOptions,
};
use douyin_runtime::{ProcessSpec, run_process};
use flate2::{Compression, write::ZlibEncoder};
use ndarray::{Array2, Array3};
use ort::{environment::Environment, session::Session, value::Tensor};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeSet, VecDeque},
    ffi::OsString,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
    time::Duration,
};

const RATE: usize = 16000;
const HOP: usize = 160;
const FFT: usize = 400;
const WINDOW: usize = 3000;
const MAX_TOKENS: usize = 448;
const TEMPERATURES: [f32; 6] = [0.0, 0.2, 0.4, 0.6, 0.8, 1.0];

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
struct FeatureConfig {
    feature_size: usize,
    sampling_rate: usize,
    hop_length: usize,
    chunk_length: usize,
    n_fft: usize,
}
impl Default for FeatureConfig {
    fn default() -> Self {
        Self {
            feature_size: 80,
            sampling_rate: RATE,
            hop_length: HOP,
            chunk_length: 30,
            n_fft: FFT,
        }
    }
}
impl FeatureConfig {
    fn load(folder: &Path) -> Result<Self> {
        let path = folder.join("preprocessor_config.json");
        let config = if path.is_file() {
            match serde_json::from_slice::<serde_json::Value>(&std::fs::read(path)?) {
                Ok(value) => serde_json::from_value::<Self>(value).map_err(error)?,
                Err(failure) => {
                    eprintln!("Could not load preprocessor config: {failure}");
                    Self::default()
                }
            }
        } else {
            Self::default()
        };
        // The original constructor creates its mel filters here. Delegate its
        // exact dimension validation/error order, including zero-sized cases.
        feature_math::mel_filters(&config.math()).map_err(math_error)?;
        Ok(config)
    }
    fn max_frames(&self) -> usize {
        // Python integers do not overflow. Any result above usize::MAX behaves
        // identically when bounded by an actually allocated content frame count.
        let frames =
            (self.chunk_length as u128) * (self.sampling_rate as u128) / (self.hop_length as u128);
        usize::try_from(frames).unwrap_or(usize::MAX)
    }
    fn time_per_frame(&self) -> f64 {
        self.hop_length as f64 / self.sampling_rate as f64
    }
    fn math(&self) -> feature_math::FeatureConfig {
        feature_math::FeatureConfig {
            feature_size: self.feature_size,
            sampling_rate: self.sampling_rate,
            hop_length: self.hop_length,
            chunk_length: self.chunk_length,
            n_fft: self.n_fft,
        }
    }
}

fn error(value: impl std::fmt::Display) -> MediaError {
    MediaError::runtime(format!("ASR CTranslate2: {value}"))
}
fn engine_error(value: douyin_ct2_engine::EngineError) -> MediaError {
    MediaError::new(value.kind, value.message)
}
fn math_error(value: feature_math::MathError) -> MediaError {
    MediaError::new(&value.kind, value.message)
}
fn math_check(ctx: &MediaContext) -> feature_math::Result<()> {
    ctx.check().map_err(|error| feature_math::MathError {
        kind: error.kind,
        message: error.message,
    })
}

#[derive(Deserialize)]
struct MathRuntimeManifest {
    schema: String,
    numpy_version: String,
    platform: String,
    wheel_sha256: String,
    native_file: String,
    native_sha256: String,
}
struct MathRuntime {
    blas: NativeBlas,
    dispatch: Dispatch,
}
impl MathRuntime {
    fn load(check: &dyn Fn() -> feature_math::Result<()>) -> Result<Self> {
        check().map_err(math_error)?;
        let path = if let Some(path) = std::env::var_os("DOUYINHEHE_ASR_MATH_RUNTIME") {
            PathBuf::from(path)
        } else {
            std::env::current_exe()?
                .parent()
                .ok_or_else(|| error("Executable has no parent"))?
                .join("native/asr-math/asr-math-runtime.json")
        };
        let path = std::fs::canonicalize(path)?;
        let manifest: MathRuntimeManifest = serde_json::from_slice(&std::fs::read(&path)?)?;
        let pin = feature_math::platform_asset_pin().map_err(math_error)?;
        if manifest.schema != "douyinhehe/asr-math-runtime@1"
            || manifest.numpy_version != "2.5.5"
            || manifest.platform != pin.platform
            || manifest.wheel_sha256 != pin.wheel_sha256
            || manifest.native_file != pin.native_file
            || manifest.native_sha256 != pin.native_sha256
        {
            return Err(MediaError::runtime(
                "Native ASR math runtime does not match the pinned NumPy profile",
            ));
        }
        let native = std::fs::canonicalize(
            path.parent()
                .ok_or_else(|| error("Math runtime has no parent"))?
                .join(pin.native_file),
        )?;
        let blas = NativeBlas::load(
            BlasAsset {
                path: native,
                sha256: pin.native_sha256.into(),
            },
            check,
        )
        .map_err(math_error)?;
        let dispatch = Dispatch::detect().map_err(math_error)?;
        Ok(Self { blas, dispatch })
    }
    fn extract(
        &self,
        audio: &[f32],
        config: &FeatureConfig,
        ctx: &MediaContext,
    ) -> Result<Vec<f32>> {
        feature_math::extract(audio, &config.math(), &self.blas, &self.dispatch, &|| {
            math_check(ctx)
        })
        .map(|tensor| tensor.values)
        .map_err(math_error)
    }
}

/// No-weights native dependency/CPU matrix probe used by clean bundle checks.
pub fn asr_math_runtime_info() -> Result<serde_json::Value> {
    let math = MathRuntime::load(&|| Ok(()))?;
    let tensor = feature_math::extract(
        &[0.; 160],
        &feature_math::FeatureConfig::default(),
        &math.blas,
        &math.dispatch,
        &|| Ok(()),
    )
    .map_err(math_error)?;
    if !tensor.values.iter().all(|value| value.is_finite()) {
        return Err(MediaError::runtime(
            "Native ASR math self-test produced non-finite values",
        ));
    }
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    for value in &tensor.values {
        hash.update(value.to_le_bytes());
    }
    let pin = feature_math::platform_asset_pin().map_err(math_error)?;
    Ok(
        serde_json::json!({"status":"ok","numpy_version":"2.5.5","platform":pin.platform,"native_file":pin.native_file,"native_sha256":pin.native_sha256,
        "native_path":math.blas.asset.path,"blas_config":math.blas.config,"blas_core":math.blas.core,"dispatch":math.dispatch,
        "selftest":{"rows":tensor.rows,"columns":tensor.columns,"sha256":hex::encode(hash.finalize()),"finite":true}}),
    )
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ASRSettings {
    /// Converted CTranslate2 model folder, including tokenizer.json.
    pub model_dir: PathBuf,
    /// Same Silero v6 model used by the pinned FasterWhisper reference.
    pub vad_model: PathBuf,
    pub device: String,
    /// Dynamic ONNX Runtime library, normally bundled beside the executable.
    pub runtime: Option<PathBuf>,
}

impl ASRSettings {
    pub fn new(model_dir: PathBuf, vad_model: PathBuf) -> Self {
        Self {
            model_dir,
            vad_model,
            device: "cpu".into(),
            runtime: None,
        }
    }
    pub fn validate(&self) -> Result<()> {
        for path in [
            self.model_dir.join("model.bin"),
            self.model_dir.join("config.json"),
            self.vad_model.clone(),
        ] {
            if !path.is_file() {
                return Err(MediaError::missing(&path));
            }
        }
        if !matches!(self.device.as_str(), "cpu" | "cuda") {
            return Err(MediaError::value("Thiết bị ASR phải là cpu hoặc cuda."));
        }
        Ok(())
    }
}

/// Same public model aliases as FasterWhisper 1.2.1; explicit Hub IDs are allowed.
pub fn model_repository(name: &str) -> Result<String> {
    let repository = match name {
        "tiny.en" => "Systran/faster-whisper-tiny.en",
        "tiny" => "Systran/faster-whisper-tiny",
        "base.en" => "Systran/faster-whisper-base.en",
        "base" => "Systran/faster-whisper-base",
        "small.en" => "Systran/faster-whisper-small.en",
        "small" => "Systran/faster-whisper-small",
        "medium.en" => "Systran/faster-whisper-medium.en",
        "medium" => "Systran/faster-whisper-medium",
        "large-v1" => "Systran/faster-whisper-large-v1",
        "large-v2" => "Systran/faster-whisper-large-v2",
        "large-v3" | "large" => "Systran/faster-whisper-large-v3",
        "distil-large-v2" => "Systran/faster-distil-whisper-large-v2",
        "distil-medium.en" => "Systran/faster-distil-whisper-medium.en",
        "distil-small.en" => "Systran/faster-distil-whisper-small.en",
        "distil-large-v3" => "Systran/faster-distil-whisper-large-v3",
        "distil-large-v3.5" => "distil-whisper/distil-large-v3.5-ct2",
        "large-v3-turbo" | "turbo" => "mobiuslabsgmbh/faster-whisper-large-v3-turbo",
        value if value.contains('/') => value,
        _ => return Err(MediaError::value(format!("Invalid model size '{name}'"))),
    };
    let parts: Vec<_> = repository.split('/').collect();
    if parts.len() != 2
        || parts.iter().any(|part| {
            part.is_empty()
                || *part == "."
                || *part == ".."
                || !part
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        })
    {
        return Err(MediaError::value("Invalid Hugging Face model repository"));
    }
    Ok(repository.into())
}

pub fn default_model_cache() -> PathBuf {
    if let Some(path) = std::env::var_os("HF_HUB_CACHE") {
        return path.into();
    }
    if let Some(path) = std::env::var_os("HF_HOME") {
        return PathBuf::from(path).join("hub");
    }
    let root = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            std::env::var_os("HOME")
                .or_else(|| std::env::var_os("USERPROFILE"))
                .map(PathBuf::from)
                .unwrap_or_default()
                .join(".cache")
        });
    root.join("huggingface/hub")
}

fn cached_model(root: &Path) -> Option<PathBuf> {
    let revision = std::fs::read_to_string(root.join("refs/main")).ok()?;
    let revision = revision.trim();
    if !valid_revision(revision) {
        return None;
    }
    let path = root.join("snapshots").join(revision);
    if path.join("model.bin").is_file() && path.join("config.json").is_file() {
        Some(path)
    } else {
        None
    }
}

fn valid_revision(revision: &str) -> bool {
    revision.len() == 40 && revision.bytes().all(|b| b.is_ascii_hexdigit())
}
fn model_file_allowed(name: &str) -> bool {
    !name.contains(['/', '\\'])
        && (matches!(
            name,
            "config.json" | "preprocessor_config.json" | "model.bin" | "tokenizer.json"
        ) || name.starts_with("vocabulary."))
}

/// Resolve a local folder, existing HF snapshot cache, or download official
/// converted weights. A single immutable Hub revision is used for every file.
/// The app never executes Python to manage models. Live Hub access is optional
/// when a complete cached snapshot is available.
pub fn resolve_model(
    ctx: &MediaContext,
    name: &str,
    cache: &Path,
    progress: Option<&mut dyn FnMut(&str)>,
) -> Result<PathBuf> {
    resolve_model_revision(ctx, name, cache, None, progress)
}

/// Explicit immutable revision is used by reproducible model acceptance runs.
pub fn resolve_model_revision(
    ctx: &MediaContext,
    name: &str,
    cache: &Path,
    pinned_revision: Option<&str>,
    mut progress: Option<&mut dyn FnMut(&str)>,
) -> Result<PathBuf> {
    use sha1::Sha1;
    use sha2::{Digest, Sha256};
    let local = Path::new(name);
    if local.is_dir() {
        return Ok(douyin_storage::files::absolute_path(local)?);
    }
    ctx.check()?;
    let repository = model_repository(name)?;
    let root = cache.join(format!("models--{}", repository.replace('/', "--")));
    if pinned_revision.is_some_and(|revision| !valid_revision(revision)) {
        return Err(MediaError::value("Invalid pinned model revision"));
    }
    let previous = if let Some(revision) = pinned_revision {
        let path = root.join("snapshots").join(revision);
        if path.join("model.bin").is_file() && path.join("config.json").is_file() {
            Some(path)
        } else {
            None
        }
    } else {
        cached_model(&root)
    };
    let offline = std::env::var("HF_HUB_OFFLINE").is_ok_and(|value| {
        matches!(
            value.to_ascii_uppercase().as_str(),
            "1" | "ON" | "YES" | "TRUE"
        )
    });
    if offline {
        return previous.ok_or_else(|| error("Model chưa có trong bộ nhớ đệm ngoại tuyến."));
    }
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(1800))
        .connect_timeout(Duration::from_secs(30))
        .build()
        .map_err(error)?;
    let auth = std::env::var("HF_TOKEN")
        .ok()
        .filter(|token| !token.trim().is_empty());
    let authorize = |request: reqwest::blocking::RequestBuilder| {
        if let Some(token) = &auth {
            request.bearer_auth(token.trim())
        } else {
            request
        }
    };
    let metadata = authorize(client.get(format!(
        "https://huggingface.co/api/models/{repository}/revision/{}?blobs=true",
        pinned_revision.unwrap_or("main")
    )))
    .send()
    .and_then(reqwest::blocking::Response::error_for_status)
    .and_then(reqwest::blocking::Response::json::<serde_json::Value>);
    let metadata = match metadata {
        Ok(value) => value,
        Err(failure) => {
            if let Some(path) = previous {
                return Ok(path);
            } else {
                return Err(error(failure));
            }
        }
    };
    ctx.check()?;
    let revision = metadata["sha"]
        .as_str()
        .filter(|revision| valid_revision(revision))
        .ok_or_else(|| error("Hub returned invalid model revision"))?;
    if pinned_revision.is_some_and(|expected| revision != expected) {
        return Err(error("Hub returned a different pinned revision"));
    }
    let files = metadata["siblings"]
        .as_array()
        .ok_or_else(|| error("Hub returned no model files"))?;
    let snapshot = root.join("snapshots").join(revision);
    std::fs::create_dir_all(&snapshot)?;
    for file in files {
        let name = file["rfilename"]
            .as_str()
            .ok_or_else(|| error("Hub model filename invalid"))?;
        if !model_file_allowed(name) {
            continue;
        }
        let expected_size = file["size"]
            .as_u64()
            .or_else(|| file["lfs"]["size"].as_u64())
            .ok_or_else(|| error("Hub model file size missing"))?;
        let lfs = file["lfs"]["sha256"]
            .as_str()
            .or_else(|| file["lfs"]["oid"].as_str());
        let git = file["blobId"].as_str();
        let destination = snapshot.join(name);
        let matches_existing =
            if destination.is_file() && std::fs::metadata(&destination)?.len() == expected_size {
                if let Some(expected) = lfs {
                    douyin_storage::files::file_sha256_with(
                        &destination,
                        &|| ctx.cancel.check().map_err(anyhow::Error::from),
                        &mut |_, _| {},
                    )? == expected
                } else {
                    false
                }
            } else {
                false
            };
        if matches_existing {
            continue;
        }
        ctx.check()?;
        if let Some(report) = progress.as_mut() {
            report(&format!("Đang tải model {repository}: {name}"));
        }
        let mut response = authorize(client.get(format!(
            "https://huggingface.co/{repository}/resolve/{revision}/{name}"
        )))
        .send()
        .and_then(reqwest::blocking::Response::error_for_status)
        .map_err(error)?;
        let mut staged = tempfile::NamedTempFile::new_in(&snapshot)?;
        let mut sha256 = Sha256::new();
        let mut sha1 = Sha1::new();
        sha1.update(format!("blob {expected_size}\0").as_bytes());
        let mut count = 0_u64;
        let mut buffer = vec![0_u8; 1024 * 1024];
        loop {
            ctx.check()?;
            let size = response.read(&mut buffer)?;
            if size == 0 {
                break;
            }
            count += size as u64;
            if count > expected_size {
                return Err(error("Model download exceeds declared size"));
            }
            sha256.update(&buffer[..size]);
            sha1.update(&buffer[..size]);
            staged.write_all(&buffer[..size])?;
        }
        if count != expected_size {
            return Err(error("Model download incomplete"));
        }
        if let Some(expected) = lfs {
            if hex::encode(sha256.finalize()) != expected {
                return Err(error("Model SHA-256 mismatch"));
            }
        } else if let Some(expected) = git {
            if hex::encode(sha1.finalize()) != expected {
                return Err(error("Model Git blob digest mismatch"));
            }
        } else {
            return Err(error("Model file has no verifiable digest"));
        }
        staged.as_file().sync_all()?;
        ctx.check()?;
        staged
            .persist(&destination)
            .map_err(|e| MediaError::from(e.error))?;
    }
    for name in ["model.bin", "config.json"] {
        if !snapshot.join(name).is_file() {
            return Err(error(format!("Downloaded model missing {name}")));
        }
    }
    if pinned_revision.is_none() {
        douyin_storage::files::atomic_write_text(&root.join("refs/main"), revision)?;
    }
    Ok(snapshot)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SpeechChunk {
    pub start: usize,
    pub end: usize,
}
#[derive(Clone, Debug, PartialEq)]
struct Segment {
    start: f64,
    end: f64,
    tokens: Vec<usize>,
}

struct NativeModel {
    whisper: Whisper,
    tokenizer: tokenizers::Tokenizer,
    vad: Session,
    _environment: Environment,
    math: MathRuntime,
    n_mels: usize,
    features: FeatureConfig,
    eot: usize,
    timestamp_begin: usize,
    sot_prev: usize,
    sot_sequence: Vec<usize>,
    suppress_tokens: Vec<i32>,
}

fn token(tokenizer: &tokenizers::Tokenizer, name: &str) -> Result<usize> {
    tokenizer
        .token_to_id(name)
        .map(|v| v as usize)
        .ok_or_else(|| error(format!("Tokenizer thiếu {name}")))
}

fn ensure_tokenizer(ctx: &MediaContext, folder: &Path, multilingual: bool) -> Result<PathBuf> {
    use sha1::Sha1;
    use sha2::{Digest, Sha256};
    let existing = folder.join("tokenizer.json");
    if existing.is_file() {
        return Ok(existing);
    }
    let repository = if multilingual {
        "openai/whisper-tiny"
    } else {
        "openai/whisper-tiny.en"
    };
    let root = default_model_cache().join(format!("models--{}", repository.replace('/', "--")));
    let cached = std::fs::read_to_string(root.join("refs/main"))
        .ok()
        .filter(|revision| valid_revision(revision.trim()))
        .map(|revision| {
            root.join("snapshots")
                .join(revision.trim())
                .join("tokenizer.json")
        })
        .filter(|path| path.is_file());
    if std::env::var("HF_HUB_OFFLINE")
        .is_ok_and(|v| matches!(v.to_ascii_uppercase().as_str(), "1" | "ON" | "YES" | "TRUE"))
    {
        return cached
            .ok_or_else(|| error("Whisper tokenizer chưa có trong bộ nhớ đệm ngoại tuyến."));
    }
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(120))
        .build()
        .map_err(error)?;
    let token = std::env::var("HF_TOKEN")
        .ok()
        .filter(|v| !v.trim().is_empty());
    let authorize = |request: reqwest::blocking::RequestBuilder| {
        if let Some(token) = &token {
            request.bearer_auth(token.trim())
        } else {
            request
        }
    };
    ctx.check()?;
    let metadata = authorize(client.get(format!(
        "https://huggingface.co/api/models/{repository}/revision/main?blobs=true"
    )))
    .send()
    .and_then(reqwest::blocking::Response::error_for_status)
    .and_then(reqwest::blocking::Response::json::<serde_json::Value>);
    let metadata = match metadata {
        Ok(value) => value,
        Err(failure) => return cached.ok_or_else(|| error(failure)),
    };
    let revision = metadata["sha"]
        .as_str()
        .filter(|v| valid_revision(v))
        .ok_or_else(|| error("Tokenizer revision invalid"))?;
    let file = metadata["siblings"]
        .as_array()
        .and_then(|files| {
            files
                .iter()
                .find(|file| file["rfilename"] == "tokenizer.json")
        })
        .ok_or_else(|| error("Fallback tokenizer missing"))?;
    let size = file["size"]
        .as_u64()
        .or_else(|| file["lfs"]["size"].as_u64())
        .ok_or_else(|| error("Tokenizer size missing"))?;
    let snapshot = root.join("snapshots").join(revision);
    std::fs::create_dir_all(&snapshot)?;
    let target = snapshot.join("tokenizer.json");
    if target.is_file() && std::fs::metadata(&target)?.len() == size {
        return Ok(target);
    }
    let mut response = authorize(client.get(format!(
        "https://huggingface.co/{repository}/resolve/{revision}/tokenizer.json"
    )))
    .send()
    .and_then(reqwest::blocking::Response::error_for_status)
    .map_err(error)?;
    let mut staged = tempfile::NamedTempFile::new_in(&snapshot)?;
    let mut sha256 = Sha256::new();
    let mut sha1 = Sha1::new();
    sha1.update(format!("blob {size}\0").as_bytes());
    let mut count = 0_u64;
    let mut buffer = vec![0_u8; 65536];
    loop {
        ctx.check()?;
        let n = response.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        count += n as u64;
        if count > size {
            return Err(error("Tokenizer exceeds declared size"));
        }
        sha256.update(&buffer[..n]);
        sha1.update(&buffer[..n]);
        staged.write_all(&buffer[..n])?;
    }
    if count != size {
        return Err(error("Tokenizer download incomplete"));
    }
    if let Some(expected) = file["lfs"]["sha256"]
        .as_str()
        .or_else(|| file["lfs"]["oid"].as_str())
    {
        if hex::encode(sha256.finalize()) != expected {
            return Err(error("Tokenizer SHA-256 mismatch"));
        }
    } else if let Some(expected) = file["blobId"].as_str() {
        if hex::encode(sha1.finalize()) != expected {
            return Err(error("Tokenizer Git blob digest mismatch"));
        }
    } else {
        return Err(error("Tokenizer has no verifiable digest"));
    }
    staged.as_file().sync_all()?;
    ctx.check()?;
    staged
        .persist(&target)
        .map_err(|e| MediaError::from(e.error))?;
    douyin_storage::files::atomic_write_text(&root.join("refs/main"), revision)?;
    Ok(target)
}

impl NativeModel {
    fn new(ctx: &MediaContext, settings: &ASRSettings) -> Result<Self> {
        settings.validate()?;
        ctx.check()?;
        let config = Config {
            device: if settings.device == "cpu" {
                Device::CPU
            } else {
                Device::CUDA
            },
            num_threads_per_replica: ctx.threads,
        };
        let whisper = Whisper::new(&settings.model_dir, config).map_err(engine_error)?;
        let tokenizer_path = ensure_tokenizer(ctx, &settings.model_dir, whisper.is_multilingual())?;
        let tokenizer = tokenizers::Tokenizer::from_file(tokenizer_path).map_err(error)?;
        let eot = token(&tokenizer, "<|endoftext|>")?;
        let timestamp_begin = token(&tokenizer, "<|notimestamps|>")? + 1;
        let sot_prev = token(&tokenizer, "<|startofprev|>")?;
        let mut sot_sequence = vec![token(&tokenizer, "<|startoftranscript|>")?];
        if whisper.is_multilingual() {
            sot_sequence.push(token(&tokenizer, "<|zh|>")?);
            sot_sequence.push(token(&tokenizer, "<|transcribe|>")?);
        }
        let suppress_tokens = suppressed_tokens(&tokenizer)?;
        let (environment, vad) = vad_session(&settings.vad_model, settings.runtime.as_deref())?;
        let features = FeatureConfig::load(&settings.model_dir)?;
        let n_mels = features.feature_size;
        Ok(Self {
            whisper,
            tokenizer,
            vad,
            _environment: environment,
            math: MathRuntime::load(&|| math_check(ctx))?,
            n_mels,
            features,
            eot,
            timestamp_begin,
            sot_prev,
            sot_sequence,
            suppress_tokens,
        })
    }

    fn text(&self, tokens: &[usize]) -> Result<String> {
        let ids: Vec<u32> = tokens
            .iter()
            .filter(|&&t| t < self.eot)
            .map(|&t| u32::try_from(t).map_err(error))
            .collect::<Result<_>>()?;
        self.tokenizer.decode(&ids, true).map_err(error)
    }

    fn speech_probabilities(&mut self, ctx: &MediaContext, audio: &[f32]) -> Result<Vec<f32>> {
        Self::speech_probabilities_for(&mut self.vad, ctx, audio)
    }

    fn speech_probabilities_for(
        vad: &mut Session,
        ctx: &MediaContext,
        audio: &[f32],
    ) -> Result<Vec<f32>> {
        // Reference pads a full 512-sample block even when already divisible.
        let padded = audio.len() + 512 - audio.len() % 512;
        let blocks = padded / 512;
        let mut h = Array3::<f32>::zeros((1, 1, 128));
        let mut c = h.clone();
        let mut probabilities = Vec::with_capacity(blocks);
        for first in (0..blocks).step_by(10000) {
            ctx.check()?;
            let count = (blocks - first).min(10000);
            let input = Array2::from_shape_fn((count, 576), |(row, column)| {
                let block = first + row;
                if column < 64 {
                    if block == 0 {
                        0.0
                    } else {
                        audio.get(block * 512 - 64 + column).copied().unwrap_or(0.0)
                    }
                } else {
                    audio.get(block * 512 + column - 64).copied().unwrap_or(0.0)
                }
            });
            let input = Tensor::from_array(input).map_err(error)?;
            let hv = Tensor::from_array(h.clone()).map_err(error)?;
            let cv = Tensor::from_array(c.clone()).map_err(error)?;
            let outputs = vad
                .run(ort::inputs!["input"=>input,"h"=>hv,"c"=>cv])
                .map_err(error)?;
            let (_, output) = outputs[0].try_extract_tensor::<f32>().map_err(error)?;
            probabilities.extend_from_slice(output);
            let (_, next_h) = outputs[1].try_extract_tensor::<f32>().map_err(error)?;
            let (_, next_c) = outputs[2].try_extract_tensor::<f32>().map_err(error)?;
            h = Array3::from_shape_vec((1, 1, 128), next_h.to_vec()).map_err(error)?;
            c = Array3::from_shape_vec((1, 1, 128), next_c.to_vec()).map_err(error)?;
        }
        if probabilities.len() != blocks {
            return Err(error("Silero VAD output shape mismatch"));
        }
        Ok(probabilities)
    }

    fn transcribe(
        &mut self,
        ctx: &MediaContext,
        audio: &[f32],
        injected_features: Option<&[f32]>,
        progress: &mut Option<&mut dyn FnMut(&str)>,
    ) -> Result<Vec<(f64, f64, String)>> {
        let duration = audio.len() as f64 / self.features.sampling_rate as f64;
        let probabilities = self.speech_probabilities(ctx, audio)?;
        let chunks = speech_chunks(&probabilities, audio.len());
        let speech: Vec<f32> = chunks
            .iter()
            .flat_map(|chunk| audio[chunk.start..chunk.end].iter().copied())
            .collect();
        let generated_features;
        let features = if let Some(features) = injected_features {
            if features.is_empty()
                || !features.len().is_multiple_of(self.n_mels)
                || features.iter().any(|value| !value.is_finite())
            {
                return Err(MediaError::value("Invalid diagnostic feature tensor"));
            }
            features
        } else {
            generated_features = self.math.extract(&speech, &self.features, ctx)?;
            &generated_features
        };
        let content_frames = (features.len() / self.n_mels).saturating_sub(1);
        let mut seek = 0;
        let mut previous_tokens = Vec::new();
        let mut prompt_reset_since = 0;
        let mut captions = Vec::new();
        while seek < content_frames {
            ctx.check()?;
            let segment_size = self.features.max_frames().min(content_frames - seek);
            if segment_size == 0 {
                return Err(error("Whisper timestamp sequence did not advance"));
            }
            let mut segment = vec![0.0_f32; self.n_mels * WINDOW];
            let frame_count = features.len() / self.n_mels;
            for mel in 0..self.n_mels {
                let copied = segment_size.min(WINDOW);
                segment[mel * WINDOW..mel * WINDOW + copied].copy_from_slice(
                    &features[mel * frame_count + seek..mel * frame_count + seek + copied],
                );
            }
            if std::env::var_os("DOUYIN_ASR_DIAGNOSTIC_TRACE").is_some() {
                use sha2::{Digest, Sha256};
                let mut digest = Sha256::new();
                for value in &segment {
                    digest.update(value.to_le_bytes());
                }
                diagnostic_trace(
                    &serde_json::json!({"stage":"encoder_input","shape":[self.n_mels,WINDOW],"sha256":hex::encode(digest.finalize()),"seek":seek}),
                );
            }
            let encoded = self
                .whisper
                .encode(&segment, self.n_mels, WINDOW)
                .map_err(engine_error)?;
            let mut prompt = Vec::new();
            let previous = &previous_tokens[prompt_reset_since..];
            if !previous.is_empty() {
                prompt.push(self.sot_prev);
                prompt.extend_from_slice(
                    &previous[previous.len().saturating_sub(MAX_TOKENS / 2 - 1)..],
                );
            }
            prompt.extend_from_slice(&self.sot_sequence);
            let (result, avg_logprob, temperature) =
                self.generate_fallback(ctx, &encoded, &prompt)?;
            diagnostic_trace(
                &serde_json::json!({"stage":"window","seek":seek,"segment_size":segment_size,"prompt":prompt,"tokens":result.sequences_ids.first(),"avg_logprob":avg_logprob,"temperature":temperature,"no_speech_prob":result.no_speech_prob}),
            );
            if result.no_speech_prob > 0.6 && avg_logprob <= -1.0 {
                seek += segment_size;
                continue;
            }
            let tokens = result
                .sequences_ids
                .first()
                .ok_or_else(|| error("Whisper returned no hypothesis"))?;
            let (segments, next_seek) = split_timestamps_at(
                tokens,
                self.timestamp_begin,
                seek,
                segment_size,
                self.features.time_per_frame(),
            );
            if next_seek <= seek {
                return Err(error("Whisper timestamp sequence did not advance"));
            }
            seek = next_seek;
            for segment in segments {
                let text = self.text(&segment.tokens)?;
                if segment.start == segment.end || text.trim().is_empty() {
                    continue;
                }
                previous_tokens.extend_from_slice(&segment.tokens);
                let (start, end) = if chunks.is_empty() {
                    (segment.start, segment.end)
                } else {
                    (
                        original_time_at(
                            segment.start,
                            &chunks,
                            false,
                            self.features.sampling_rate,
                        )?,
                        original_time_at(segment.end, &chunks, true, self.features.sampling_rate)?,
                    )
                };
                ctx.check()?;
                if let Some(report) = progress.as_mut() {
                    report(&if duration != 0.0 {
                        format!(
                            "{}% · nhận dạng",
                            ((end * 100.0 / duration) as i64).min(100)
                        )
                    } else {
                        format!("Đã nhận dạng đến {end:.1}s")
                    });
                }
                captions.push((start, end, text.trim().to_owned()));
            }
            if temperature > 0.5 {
                prompt_reset_since = previous_tokens.len();
            }
        }
        Ok(captions)
    }

    fn generate_fallback(
        &self,
        ctx: &MediaContext,
        encoded: &Encoded,
        prompt: &[usize],
    ) -> Result<(WhisperGenerationResult, f64, f32)> {
        let mut attempts = Vec::new();
        for temperature in TEMPERATURES {
            ctx.check()?;
            let options = WhisperOptions {
                beam_size: if temperature > 0.0 { 1 } else { 5 },
                num_hypotheses: if temperature > 0.0 { 5 } else { 1 },
                sampling_topk: if temperature > 0.0 { 0 } else { 1 },
                sampling_temperature: if temperature > 0.0 { temperature } else { 1.0 },
                return_scores: true,
                return_no_speech_prob: true,
                suppress_tokens: self.suppress_tokens.clone(),
                ..WhisperOptions::default()
            };
            let result = self
                .whisper
                .generate(encoded, prompt, &options)
                .map_err(engine_error)?;
            let tokens = result
                .sequences_ids
                .first()
                .ok_or_else(|| error("Whisper returned no hypothesis"))?;
            let score = *result
                .scores
                .first()
                .ok_or_else(|| error("Whisper returned no score"))?;
            let avg = f64::from(score) * tokens.len() as f64 / (tokens.len() + 1) as f64;
            let ratio = compression_ratio(self.text(tokens)?.trim())?;
            diagnostic_trace(
                &serde_json::json!({"stage":"attempt","temperature":temperature,"tokens":tokens,"score":score,"avg_logprob":avg,"compression_ratio":ratio,"no_speech_prob":result.no_speech_prob}),
            );
            let fallback =
                (ratio > 2.4 || avg < -1.0) && !(result.no_speech_prob > 0.6 && avg < -1.0);
            if !fallback {
                return Ok((result, avg, temperature));
            }
            attempts.push((result, avg, ratio));
        }
        // After every temperature fails, prefer hypotheses under compression
        // threshold, then choose the highest average log probability; report the
        // last attempted temperature for previous-text prompt reset.
        let below = attempts.iter().any(|(_, _, ratio)| *ratio <= 2.4);
        let best = attempts
            .iter()
            .enumerate()
            .filter(|(_, (_, _, ratio))| !below || *ratio <= 2.4)
            .max_by(|a, b| a.1.1.total_cmp(&b.1.1).then_with(|| b.0.cmp(&a.0)))
            .map(|(i, _)| i)
            .ok_or_else(|| error("Whisper fallback produced no candidates"))?;
        let (result, avg, _) = attempts.swap_remove(best);
        Ok((result, avg, 1.0))
    }
}

fn diagnostic_trace(value: &serde_json::Value) {
    if std::env::var_os("DOUYIN_ASR_DIAGNOSTIC_TRACE").is_some() {
        eprintln!("ASR_DIAGNOSTIC {value}");
    }
}

fn vad_session(model: &Path, runtime: Option<&Path>) -> Result<(Environment, Session)> {
    let environment = super::onnx_environment(runtime)?;
    let session = Session::builder(&environment)
        .map_err(error)?
        .with_intra_threads(1)
        .map_err(error)?
        .with_inter_threads(1)
        .map_err(error)?
        .with_execution_providers([ort::ep::CPU::default().with_arena_allocator(false).build()])
        .map_err(error)?
        .with_log_level(ort::logging::LogLevel::Fatal)
        .map_err(error)?
        .commit_from_file(model)
        .map_err(error)?;
    Ok((environment, session))
}

/// Observable VAD boundary for exact native/original model acceptance before
/// downloading the much larger Whisper weights; it shares the production path.
pub fn vad_for_file(
    ctx: &MediaContext,
    source: &Path,
    model: &Path,
    runtime: Option<&Path>,
) -> Result<Vec<SpeechChunk>> {
    let (_environment, mut session) = vad_session(model, runtime)?;
    let audio = decode_audio(ctx, source)?;
    let probabilities = NativeModel::speech_probabilities_for(&mut session, ctx, &audio)?;
    Ok(speech_chunks(&probabilities, audio.len()))
}

/// Diagnostic boundary for the exact pre-encoder tensor; production PCM/VAD/
/// feature code is shared, and no Whisper weights are required.
pub fn features_for_file(
    ctx: &MediaContext,
    source: &Path,
    model_dir: Option<&Path>,
    vad_model: &Path,
    runtime: Option<&Path>,
) -> Result<(usize, usize, Vec<f32>)> {
    let config = if let Some(folder) = model_dir {
        FeatureConfig::load(folder)?
    } else {
        FeatureConfig::default()
    };
    let (_environment, mut vad) = vad_session(vad_model, runtime)?;
    let audio = decode_audio_at(ctx, source, config.sampling_rate)?;
    let probabilities = NativeModel::speech_probabilities_for(&mut vad, ctx, &audio)?;
    let chunks = speech_chunks(&probabilities, audio.len());
    let speech: Vec<f32> = chunks
        .iter()
        .flat_map(|chunk| audio[chunk.start..chunk.end].iter().copied())
        .collect();
    let output = MathRuntime::load(&|| math_check(ctx))?.extract(&speech, &config, ctx)?;
    Ok((
        config.feature_size,
        output.len() / config.feature_size,
        output,
    ))
}

type ModelCache = VecDeque<((ASRSettings, usize), NativeModel)>;
static MODELS: OnceLock<Mutex<ModelCache>> = OnceLock::new();

/// Transcribes into a completely generated, atomically published SRT. No Python
/// application or third-party Python ASR executable is invoked.
pub fn transcribe_to_srt(
    ctx: &MediaContext,
    source: &Path,
    target: &Path,
    settings: &ASRSettings,
    progress: Option<&mut dyn FnMut(&str)>,
) -> Result<PathBuf> {
    transcribe_to_srt_inner(ctx, source, target, settings, None, progress)
}

/// Diagnostic acceptance boundary only: encode a caller-supplied pre-encoder
/// tensor while preserving production VAD, decoding and timestamp restoration.
/// This isolates feature arithmetic from CTranslate2 backend differences. The
/// application never invokes this function; ordinary parity still tests features.
pub fn transcribe_to_srt_from_features(
    ctx: &MediaContext,
    source: &Path,
    target: &Path,
    settings: &ASRSettings,
    features: &[f32],
    progress: Option<&mut dyn FnMut(&str)>,
) -> Result<PathBuf> {
    transcribe_to_srt_inner(ctx, source, target, settings, Some(features), progress)
}

fn transcribe_to_srt_inner(
    ctx: &MediaContext,
    source: &Path,
    target: &Path,
    settings: &ASRSettings,
    features: Option<&[f32]>,
    mut progress: Option<&mut dyn FnMut(&str)>,
) -> Result<PathBuf> {
    let models = MODELS.get_or_init(|| Mutex::new(VecDeque::new()));
    let mut models = models
        .lock()
        .map_err(|_| error("ASR model lock poisoned"))?;
    ctx.check()?;
    let key = (settings.clone(), ctx.threads);
    let index = if let Some(index) = models.iter().position(|(cached, _)| cached == &key) {
        index
    } else {
        let model = NativeModel::new(ctx, settings)?;
        models.push_back((key, model));
        models.len() - 1
    };
    let Some(entry) = models.remove(index) else {
        return Err(error("ASR cache entry disappeared"));
    };
    models.push_back(entry);
    while models.len() > 1 {
        models.pop_front();
    }
    let (_, model) = models
        .back_mut()
        .ok_or_else(|| error("ASR model cache empty"))?;
    let audio = decode_audio_at(ctx, source, model.features.sampling_rate)?;
    let captions = model.transcribe(ctx, &audio, features, &mut progress)?;
    drop(models);
    ctx.check()?;
    if captions.is_empty() {
        return Err(MediaError::value(
            "Không nhận dạng được lời nói tiếng Trung.",
        ));
    }
    let mut srt = String::new();
    for (i, (start, end, text)) in captions.into_iter().enumerate() {
        if i != 0 {
            srt.push('\n');
        }
        srt.push_str(&format!(
            "{}\n{} --> {}\n{}\n",
            i + 1,
            timestamp(start)?,
            timestamp(end)?,
            text
        ));
    }
    douyin_storage::files::atomic_write_text(target, &srt)?;
    if let Some(report) = progress {
        report("100% · đã ghi phụ đề");
    }
    Ok(target.to_owned())
}

fn decode_audio(ctx: &MediaContext, source: &Path) -> Result<Vec<f32>> {
    decode_audio_at(ctx, source, RATE)
}
fn decode_audio_at(ctx: &MediaContext, source: &Path, rate: usize) -> Result<Vec<f32>> {
    if !source.is_file() {
        return Err(MediaError::missing(source));
    }
    let directory = tempfile::tempdir()?;
    let output = directory.path().join("audio.wav");
    let mut args: Vec<OsString> = [
        "-hide_banner",
        "-loglevel",
        "error",
        "-nostdin",
        "-y",
        "-threads",
    ]
    .into_iter()
    .map(OsString::from)
    .collect();
    args.push(ctx.threads.to_string().into());
    args.push("-i".into());
    args.push(source.as_os_str().to_owned());
    args.extend(
        [
            "-map",
            "0:a:0",
            "-ac",
            "1",
            "-ar",
            &rate.to_string(),
            "-c:a",
            "pcm_s16le",
        ]
        .into_iter()
        .map(OsString::from),
    );
    args.push(output.clone().into_os_string());
    let result = run_process(
        &ProcessSpec {
            program: ctx.ffmpeg.clone(),
            args,
            stdin: None,
            timeout: Duration::from_secs(3600),
            max_capture: 1024 * 1024,
        },
        &ctx.cancel,
        None,
    )?;
    if result.status != 0 {
        return Err(error(String::from_utf8_lossy(&result.stderr)));
    }
    ctx.check()?;
    let reader = hound::WavReader::open(output).map_err(error)?;
    reader
        .into_samples::<i16>()
        .map(|sample| {
            sample
                .map(|sample| f32::from(sample) / 32768.0)
                .map_err(error)
        })
        .collect()
}

fn suppressed_tokens(tokenizer: &tokenizers::Tokenizer) -> Result<Vec<i32>> {
    let encode = |text: &str| -> Result<Vec<u32>> {
        Ok(tokenizer
            .encode(text, false)
            .map_err(error)?
            .get_ids()
            .to_vec())
    };
    let mut output = BTreeSet::new();
    for text in [" -", " '"] {
        output.insert(
            *encode(text)?
                .first()
                .ok_or_else(|| error("Empty suppress token"))? as i32,
        );
    }
    let mut symbols: Vec<String> = "\"#()*+/:;<=>@[\\]^_`{|}~「」『』"
        .chars()
        .map(|c| c.to_string())
        .collect();
    symbols.extend(
        "<< >> <<< >>> -- --- -( -[ (' (\" (( )) ((( ))) [[ ]] {{ }} ♪♪ ♪♪♪"
            .split_whitespace()
            .map(str::to_owned),
    );
    for ch in "♩♪♫♬♭♮♯".chars() {
        symbols.push(ch.to_string());
    }
    for symbol in symbols {
        for form in [symbol.clone(), format!(" {symbol}")] {
            let tokens = encode(&form)?;
            if tokens.len() == 1 || "♩♪♫♬♭♮♯".contains(symbol.as_str()) {
                output.insert(
                    *tokens
                        .first()
                        .ok_or_else(|| error("Empty suppress token"))? as i32,
                );
            }
        }
    }
    for name in [
        "<|transcribe|>",
        "<|translate|>",
        "<|startoftranscript|>",
        "<|startofprev|>",
        "<|startoflm|>",
    ] {
        output.insert(token(tokenizer, name)? as i32);
    }
    let no_speech = tokenizer
        .token_to_id("<|nospeech|>")
        .or_else(|| tokenizer.token_to_id("<|nocaptions|>"))
        .ok_or_else(|| error("Tokenizer thiếu nospeech"))?;
    output.insert(no_speech as i32);
    Ok(output.into_iter().collect())
}

fn compression_ratio(text: &str) -> Result<f64> {
    let bytes = text.as_bytes();
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(bytes)?;
    let compressed = encoder.finish()?;
    Ok(bytes.len() as f64 / compressed.len() as f64)
}

fn timestamp(seconds: f64) -> Result<String> {
    let milliseconds =
        douyin_domain::numbers::round_float(seconds * 1000.0, 0).map_err(error)? as i64;
    let hours = milliseconds.div_euclid(3600000);
    let remain = milliseconds.rem_euclid(3600000);
    let minutes = remain / 60000;
    let remain = remain % 60000;
    Ok(format!(
        "{hours:02}:{minutes:02}:{:02},{:03}",
        remain / 1000,
        remain % 1000
    ))
}

#[cfg(test)]
fn split_timestamps(
    tokens: &[usize],
    begin: usize,
    seek: usize,
    size: usize,
) -> (Vec<Segment>, usize) {
    split_timestamps_at(tokens, begin, seek, size, 0.01)
}
fn split_timestamps_at(
    tokens: &[usize],
    begin: usize,
    seek: usize,
    size: usize,
    time_per_frame: f64,
) -> (Vec<Segment>, usize) {
    let offset = seek as f64 * time_per_frame;
    let single =
        tokens.len() >= 2 && tokens[tokens.len() - 2] < begin && tokens[tokens.len() - 1] >= begin;
    let mut boundaries: Vec<usize> = (1..tokens.len())
        .filter(|&i| tokens[i] >= begin && tokens[i - 1] >= begin)
        .collect();
    if !boundaries.is_empty() {
        if single {
            boundaries.push(tokens.len());
        }
        let mut last = 0;
        let mut segments = Vec::new();
        for end in boundaries {
            let slice = &tokens[last..end];
            if let (Some(first), Some(final_token)) = (slice.first(), slice.last()) {
                segments.push(Segment {
                    start: offset + (*first as f64 - begin as f64) * 0.02,
                    end: offset + (*final_token as f64 - begin as f64) * 0.02,
                    tokens: slice.to_vec(),
                });
            }
            last = end;
        }
        let next = if single {
            seek + size
        } else {
            seek + tokens[last - 1].saturating_sub(begin) * 2
        };
        (segments, next)
    } else {
        let duration = tokens
            .iter()
            .rev()
            .find(|&&token| token >= begin)
            .filter(|&&token| token != begin)
            .map(|&token| (token - begin) as f64 * 0.02)
            .unwrap_or(size as f64 * time_per_frame);
        (
            vec![Segment {
                start: offset,
                end: offset + duration,
                tokens: tokens.to_vec(),
            }],
            seek + size,
        )
    }
}

#[cfg(test)]
fn original_time(time: f64, chunks: &[SpeechChunk], is_end: bool) -> Result<f64> {
    original_time_at(time, chunks, is_end, RATE)
}
fn original_time_at(time: f64, chunks: &[SpeechChunk], is_end: bool, rate: usize) -> Result<f64> {
    let sample = (time * rate as f64) as usize;
    let mut previous_end = 0;
    let mut silence = 0;
    let mut index = chunks.len().saturating_sub(1);
    let mut offsets = Vec::new();
    for (i, chunk) in chunks.iter().enumerate() {
        silence += chunk.start - previous_end;
        previous_end = chunk.end;
        let end = chunk.end - silence;
        offsets.push(silence);
        if sample < end || (is_end && sample == end) {
            index = i;
            break;
        }
    }
    let silence = offsets
        .get(index)
        .ok_or_else(|| error("No speech timestamp map"))?;
    douyin_domain::numbers::round_float(*silence as f64 / rate as f64 + time, 2).map_err(error)
}

/// Silero's default 0.5/0.35 hysteresis, 2s silence and 400ms padding.
fn speech_chunks(probabilities: &[f32], samples: usize) -> Vec<SpeechChunk> {
    let mut chunks = Vec::new();
    let mut start = None;
    let mut temporary_end = 0;
    for (i, &probability) in probabilities.iter().enumerate() {
        let position = i * 512;
        if probability >= 0.5 && temporary_end != 0 {
            temporary_end = 0;
        }
        if probability >= 0.5 && start.is_none() {
            start = Some(position);
            continue;
        }
        if probability < 0.35
            && let Some(begin) = start
        {
            if temporary_end == 0 {
                temporary_end = position;
            }
            if position - temporary_end < 32000 {
                continue;
            }
            if temporary_end > begin {
                chunks.push(SpeechChunk {
                    start: begin,
                    end: temporary_end,
                });
            }
            start = None;
            temporary_end = 0;
        }
    }
    if let Some(begin) = start
        && samples > begin
    {
        chunks.push(SpeechChunk {
            start: begin,
            end: samples,
        });
    }
    for i in 0..chunks.len() {
        if i == 0 {
            chunks[i].start = chunks[i].start.saturating_sub(6400);
        }
        if i + 1 < chunks.len() {
            let silence = chunks[i + 1].start.saturating_sub(chunks[i].end);
            if silence < 12800 {
                chunks[i].end += silence / 2;
                chunks[i + 1].start = chunks[i + 1].start.saturating_sub(silence / 2);
            } else {
                chunks[i].end = (chunks[i].end + 6400).min(samples);
                chunks[i + 1].start = chunks[i + 1].start.saturating_sub(6400);
            }
        } else {
            chunks[i].end = (chunks[i].end + 6400).min(samples);
        }
    }
    chunks
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn timestamp_split_keeps_seek_and_last_unfinished_window() {
        let (s, next) = split_timestamps(&[100, 1, 150, 150, 2, 200], 100, 0, 3000);
        assert_eq!(next, 3000);
        assert_eq!(s.len(), 2);
        assert_eq!((s[0].start, s[0].end), (0.0, 1.0));
        assert_eq!((s[1].start, s[1].end), (1.0, 2.0));
    }
    #[test]
    fn speech_hysteresis_pads_and_skips_short_gaps() {
        let mut probs = vec![0.0; 10];
        probs.extend(vec![0.9; 20]);
        probs.extend(vec![0.0; 70]);
        let chunks = speech_chunks(&probs, probs.len() * 512);
        assert_eq!(
            chunks,
            vec![SpeechChunk {
                start: 0,
                end: 30 * 512 + 6400
            }]
        );
    }
    #[test]
    fn boundary_timestamp_restores_end_to_prior_chunk() -> Result<()> {
        let chunks = [
            SpeechChunk {
                start: 16000,
                end: 32000,
            },
            SpeechChunk {
                start: 64000,
                end: 80000,
            },
        ];
        assert_eq!(original_time(1.0, &chunks, true)?, 2.0);
        assert_eq!(original_time(1.0, &chunks, false)?, 4.0);
        Ok(())
    }
    #[test]
    fn srt_timestamps_use_python_round_to_even() -> Result<()> {
        assert_eq!(timestamp(0.0005)?, "00:00:00,000");
        assert_eq!(timestamp(0.0015)?, "00:00:00,002");
        assert_eq!(timestamp(3601.234)?, "01:00:01,234");
        Ok(())
    }

    #[test]
    fn feature_config_uses_defaults_and_preserves_supported_overrides() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let defaults = FeatureConfig::load(dir.path())?;
        assert_eq!((defaults.feature_size, defaults.max_frames()), (80, 3000));
        std::fs::write(
            dir.path().join("preprocessor_config.json"),
            r#"{"feature_size":128,"sampling_rate":16000,"hop_length":200,"chunk_length":20,"n_fft":512,"irrelevant":"retained by source"}"#,
        )?;
        let config = FeatureConfig::load(dir.path())?;
        assert_eq!(config.max_frames(), 1600);
        assert_eq!(config.time_per_frame(), 0.0125);
        let filters = feature_math::mel_filters(&config.math()).map_err(math_error)?;
        assert_eq!(filters.len(), 128 * 257);
        let ctx = MediaContext {
            ffmpeg: PathBuf::new(),
            ffprobe: PathBuf::new(),
            threads: 1,
            cancel: douyin_runtime::CancelToken::new(),
        };
        let features =
            MathRuntime::load(&|| math_check(&ctx))?.extract(&vec![0.0; 16000], &config, &ctx)?;
        assert_eq!(features.len(), 128 * 80);
        assert!(features.iter().all(|value| value.is_finite()));
        std::fs::write(
            dir.path().join("preprocessor_config.json"),
            r#"{"feature_size":18446744073709551615}"#,
        )?;
        let failure = FeatureConfig::load(dir.path())
            .expect_err("oversized filter dimension must fail before allocation");
        assert_eq!(failure.kind, "ValueError");
        assert_eq!(failure.message, "Maximum allowed size exceeded");
        // Fresh unchanged FeatureExtractor accepts these metadata values. Its
        // Python integer product must not turn into a Rust arithmetic panic.
        std::fs::write(
            dir.path().join("preprocessor_config.json"),
            r#"{"sampling_rate":18446744073709551615}"#,
        )?;
        assert_eq!(
            FeatureConfig::load(dir.path())?.max_frames(),
            3458764513820540927
        );
        std::fs::write(
            dir.path().join("preprocessor_config.json"),
            r#"{"chunk_length":18446744073709551615}"#,
        )?;
        assert_eq!(
            FeatureConfig::load(dir.path())?.max_frames().min(1_000_000),
            1_000_000
        );
        std::fs::write(
            dir.path().join("preprocessor_config.json"),
            r#"{"n_fft":18446744073709551615}"#,
        )?;
        let config = FeatureConfig::load(dir.path())?;
        let failure = MathRuntime::load(&|| math_check(&ctx))?
            .extract(&[0.0], &config, &ctx)
            .expect_err("original empty-filter constructor fails when creating Hann window");
        assert_eq!(failure.kind, "ValueError");
        assert_eq!(failure.message, "Maximum allowed size exceeded");
        Ok(())
    }

    #[test]
    fn frontend_config_errors_and_zero_metadata_match_original() -> Result<()> {
        let dir = tempfile::tempdir()?;
        for (field, message) in [
            ("hop_length", "integer division or modulo by zero"),
            ("sampling_rate", "division by zero"),
            ("n_fft", "float division by zero"),
        ] {
            std::fs::write(
                dir.path().join("preprocessor_config.json"),
                format!("{{\"{field}\":0}}"),
            )?;
            let failure = FeatureConfig::load(dir.path())
                .expect_err("original constructor rejects zero division");
            assert_eq!(failure.kind, "ZeroDivisionError");
            assert_eq!(failure.message, message);
        }
        for field in ["feature_size", "chunk_length"] {
            std::fs::write(
                dir.path().join("preprocessor_config.json"),
                format!("{{\"{field}\":0}}"),
            )?;
            let config = FeatureConfig::load(dir.path())?;
            if field == "chunk_length" {
                assert_eq!(config.max_frames(), 0);
            } else {
                assert_eq!(config.feature_size, 0);
            }
        }
        Ok(())
    }

    #[test]
    fn frontend_cancel_keeps_typed_error_before_runtime_io() -> Result<()> {
        let ctx = MediaContext {
            ffmpeg: PathBuf::new(),
            ffprobe: PathBuf::new(),
            threads: 1,
            cancel: douyin_runtime::CancelToken::new(),
        };
        ctx.cancel.cancel();
        let original = ctx.check().expect_err("cancellation should be visible");
        let failure = match MathRuntime::load(&|| math_check(&ctx)) {
            Ok(_) => return Err(error("Cancelled math loader succeeded")),
            Err(error) => error,
        };
        assert_eq!(failure.kind, original.kind);
        assert_eq!(failure.message, original.message);
        Ok(())
    }

    #[test]
    fn model_aliases_and_cached_revision_do_not_escape_cache() -> Result<()> {
        assert_eq!(model_repository("small")?, "Systran/faster-whisper-small");
        assert_eq!(model_repository("large")?, model_repository("large-v3")?);
        assert_eq!(
            model_repository("custom-org/whisper")?,
            "custom-org/whisper"
        );
        assert!(model_repository("../escape").is_err());
        assert!(model_repository("unknown").is_err());
        let dir = tempfile::tempdir()?;
        std::fs::create_dir_all(dir.path().join("refs"))?;
        std::fs::write(dir.path().join("refs/main"), "../../escape")?;
        assert!(cached_model(dir.path()).is_none());
        let revision = "a".repeat(40);
        let snapshot = dir.path().join("snapshots").join(&revision);
        std::fs::create_dir_all(&snapshot)?;
        std::fs::write(snapshot.join("model.bin"), b"fixture")?;
        std::fs::write(snapshot.join("config.json"), b"{}")?;
        std::fs::write(dir.path().join("refs/main"), revision)?;
        assert_eq!(cached_model(dir.path()), Some(snapshot));
        Ok(())
    }

    #[test]
    fn model_vocabulary_preserves_timestamp_prompt_ids_and_text_file_conventions() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let tokens = vec![
            "<|endoftext|>",
            "<|startoftranscript|>",
            "<|notimestamps|>",
            "<|0.00|>",
            "<|0.02|>",
        ];
        std::fs::write(
            folder.path().join("vocabulary.json"),
            serde_json::to_vec(&tokens)?,
        )?;
        std::fs::write(folder.path().join("vocabulary.txt"), "ignored\n")?;
        let vocabulary = douyin_ct2_engine::inspect_vocabulary(folder.path())
            .map_err(engine_error)?
            .tokens;
        assert_eq!(vocabulary, tokens);
        // Exercise the actual SDK reader, including names absent from the text
        // tokenizer. Production generation now sends IDs directly to the SDK.
        assert_eq!(vocabulary[3], "<|0.00|>");
        assert_eq!(vocabulary[4], "<|0.02|>");
        let mut bom_json = vec![0xef, 0xbb, 0xbf];
        bom_json.extend(serde_json::to_vec(&tokens)?);
        std::fs::write(folder.path().join("vocabulary.json"), bom_json)?;
        assert_eq!(
            douyin_ct2_engine::inspect_vocabulary(folder.path())
                .map_err(engine_error)?
                .tokens,
            tokens
        );
        std::fs::write(
            folder.path().join("vocabulary.json"),
            r#"["a","a","<|endoftext|>"]"#,
        )?;
        let duplicated =
            douyin_ct2_engine::inspect_vocabulary(folder.path()).map_err(engine_error)?;
        assert_eq!(duplicated.tokens, ["a", "a", "<|endoftext|>"]);
        assert_eq!(duplicated.roundtrip_ids, [0, 0, 2]);
        std::fs::write(folder.path().join("vocabulary.json"), b"[\"a\"]\x1agarbage")?;
        if cfg!(windows) {
            assert_eq!(
                douyin_ct2_engine::inspect_vocabulary(folder.path())
                    .map_err(engine_error)?
                    .tokens,
                ["a", "<|endoftext|>"]
            );
        } else {
            assert!(douyin_ct2_engine::inspect_vocabulary(folder.path()).is_err());
        }
        std::fs::remove_file(folder.path().join("vocabulary.json"))?;
        std::fs::write(folder.path().join("vocabulary.txt"), "a\r\nb\r\n")?;
        assert_eq!(
            douyin_ct2_engine::inspect_vocabulary(folder.path())
                .map_err(engine_error)?
                .tokens,
            ["a", "b", "<|endoftext|>"]
        );
        std::fs::write(folder.path().join("vocabulary.txt"), "a\r\nb\n\n")?;
        assert_eq!(
            douyin_ct2_engine::inspect_vocabulary(folder.path())
                .map_err(engine_error)?
                .tokens,
            if cfg!(windows) {
                vec!["a", "b", "", "<|endoftext|>"]
            } else {
                vec!["a\r", "b", "", "<|endoftext|>"]
            }
        );
        for (input, windows, unix) in [
            (
                "a\r\nb\n",
                vec!["a", "b", "<|endoftext|>"],
                vec!["a\r", "b", "<|endoftext|>"],
            ),
            (
                "a\r\nb\r",
                vec!["a", "b\r", "<|endoftext|>"],
                vec!["a", "b", "<|endoftext|>"],
            ),
            (
                "a\r\r\nb\r\n",
                vec!["a\r", "b", "<|endoftext|>"],
                vec!["a\r", "b", "<|endoftext|>"],
            ),
            (
                "a\r\n\u{1a}z\n",
                vec!["a", "<|endoftext|>"],
                vec!["a\r", "\u{1a}z", "<|endoftext|>"],
            ),
        ] {
            std::fs::write(folder.path().join("vocabulary.txt"), input)?;
            assert_eq!(
                douyin_ct2_engine::inspect_vocabulary(folder.path())
                    .map_err(engine_error)?
                    .tokens,
                if cfg!(windows) { windows } else { unix }
            );
        }
        Ok(())
    }

    #[test]
    fn cancellation_before_inference_preserves_chosen_srt() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let target = dir.path().join("prior.srt");
        std::fs::write(&target, "prior caption")?;
        let ctx = MediaContext {
            ffmpeg: PathBuf::new(),
            ffprobe: PathBuf::new(),
            threads: 1,
            cancel: douyin_runtime::CancelToken::new(),
        };
        ctx.cancel.cancel();
        let settings = ASRSettings::new(
            dir.path().join("missing-model"),
            dir.path().join("missing-vad"),
        );
        let failure = transcribe_to_srt(
            &ctx,
            &dir.path().join("missing-video"),
            &target,
            &settings,
            None,
        )
        .err()
        .ok_or_else(|| error("Cancelled ASR returned success"))?;
        assert_eq!(failure.kind, "CancelledError");
        assert_eq!(std::fs::read_to_string(target)?, "prior caption");
        Ok(())
    }
}
