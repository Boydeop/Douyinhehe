//! Native model adapters and immutable bundle checks.
use crate::{MediaError, Result, masks::MaskRegion, render::MediaContext};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
};
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OCRModels {
    pub detector: PathBuf,
    pub classifier: PathBuf,
    pub recognizer: PathBuf,
    pub dictionary: PathBuf,
    pub runtime: Option<PathBuf>,
}
impl OCRModels {
    pub fn in_folder(folder: &Path) -> Self {
        Self {
            detector: folder.join("PP-OCRv6_det_small.onnx"),
            classifier: folder.join("ch_ppocr_mobile_v2.0_cls_mobile.onnx"),
            recognizer: folder.join("PP-OCRv6_rec_small.onnx"),
            dictionary: folder.join("ppocrv6_keys.txt"),
            runtime: None,
        }
    }
    pub fn verify(&self, ctx: &MediaContext) -> Result<()> {
        for (path, hash) in [
            (
                &self.detector,
                "090f04abcd9d9a7498bc4ebf677e4cb9bdce1fe4197ddb7e529f1ef44e1ff94f",
            ),
            (
                &self.classifier,
                "e47acedf663230f8863ff1ab0e64dd2d82b838fceb5957146dab185a89d6215c",
            ),
            (
                &self.recognizer,
                "6f327246b50388f3c176ae304bd95767ea6dc0c9ae92153ef8cbe210b3c14884",
            ),
        ] {
            if !path.is_file() {
                return Err(MediaError::runtime(
                    "Thiếu model OCR offline (detection/classification/recognition).",
                ));
            }
            let mut f = fs::File::open(path)?;
            let mut digest = Sha256::new();
            let mut b = [0; 65536];
            loop {
                ctx.check()?;
                let n = f.read(&mut b)?;
                if n == 0 {
                    break;
                }
                digest.update(&b[..n])
            }
            if hex::encode(digest.finalize()) != hash {
                return Err(MediaError::runtime(format!(
                    "Model OCR không khớp bản đóng gói: {}",
                    path.display()
                )));
            }
        }
        Ok(())
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OCRDetection {
    pub corners: [[f64; 2]; 4],
    pub text: String,
    pub confidence: f64,
}
pub fn chinese_regions(
    detections: &[OCRDetection],
    width: u32,
    height: u32,
    min_confidence: f64,
) -> Result<Vec<MaskRegion>> {
    if !(0.0..=1.0).contains(&min_confidence) {
        return Err(MediaError::value(
            "Ngưỡng tin cậy OCR phải nằm trong khoảng 0..1.",
        ));
    }
    if width == 0 || height == 0 {
        return Err(MediaError::value("Kích thước ảnh OCR không hợp lệ."));
    }
    let mut found = Vec::new();
    for d in detections {
        if !d.text.chars().any(
            |c| matches!(c,'\u{3400}'..='\u{4dbf}'|'\u{4e00}'..='\u{9fff}'|'\u{f900}'..='\u{faff}'),
        ) || !d.confidence.is_finite()
            || d.confidence < min_confidence
            || d.corners.iter().flatten().any(|v| !v.is_finite())
        {
            continue;
        }
        let left = (d.corners.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min)
            / f64::from(width)
            - 10.0 / f64::from(width))
        .max(0.0);
        let right = (d
            .corners
            .iter()
            .map(|p| p[0])
            .fold(f64::NEG_INFINITY, f64::max)
            / f64::from(width)
            + 10.0 / f64::from(width))
        .min(1.0);
        let top = (d.corners.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min)
            / f64::from(height)
            - 7.0 / f64::from(height))
        .max(0.0);
        let bottom = (d
            .corners
            .iter()
            .map(|p| p[1])
            .fold(f64::NEG_INFINITY, f64::max)
            / f64::from(height)
            + 7.0 / f64::from(height))
        .min(1.0);
        if right - left >= 0.005 && bottom - top >= 0.005 {
            found.push(MaskRegion {
                x: left,
                y: top,
                width: right - left,
                height: bottom - top,
                mode: "blur".into(),
            });
            if found.len() == 12 {
                break;
            }
        }
    }
    Ok(found)
}
#[cfg(feature = "native-ocr")]
mod ocr;
#[cfg(feature = "native-ocr")]
pub use ocr::NativeOCR;
#[cfg(feature = "native-asr")]
mod asr;
#[cfg(feature = "native-asr")]
pub use asr::{
    ASRSettings, SpeechChunk, asr_math_runtime_info, default_model_cache, features_for_file,
    model_repository, resolve_model, resolve_model_revision, transcribe_to_srt,
    transcribe_to_srt_from_features, vad_for_file,
};

/// One shared ONNX Runtime environment for both OCR and ASR in the desktop process.
#[cfg(any(feature = "native-ocr", feature = "native-asr"))]
pub fn onnx_environment(runtime: Option<&Path>) -> Result<ort::environment::Environment> {
    type LoadedEnvironment = Option<(Option<PathBuf>, ort::environment::Environment)>;
    static ENV: std::sync::OnceLock<std::sync::Mutex<LoadedEnvironment>> =
        std::sync::OnceLock::new();
    let mut state = ENV
        .get_or_init(|| std::sync::Mutex::new(None))
        .lock()
        .map_err(|_| MediaError::runtime("ONNX Runtime environment lock poisoned"))?;
    if let Some((path, environment)) = state.as_ref() {
        if let (Some(requested), Some(loaded)) = (runtime, path.as_deref())
            && requested != loaded
        {
            return Err(MediaError::runtime(
                "ONNX Runtime đã khởi tạo bằng thư viện khác; khởi động lại ứng dụng để đổi runtime.",
            ));
        }
        return Ok(environment.clone());
    }
    let environment = if let Some(path) = runtime {
        ort::init_from(path)
            .map_err(|e| MediaError::runtime(e.to_string()))?
            .with_telemetry(false)
            .build()
            .map_err(|e| MediaError::runtime(e.to_string()))?
    } else {
        ort::init()
            .with_telemetry(false)
            .build()
            .map_err(|e| MediaError::runtime(e.to_string()))?
    };
    *state = Some((runtime.map(Path::to_owned), environment.clone()));
    Ok(environment)
}

#[cfg(feature = "native-ocr")]
pub fn detect_chinese_regions(
    ctx: &MediaContext,
    models: &OCRModels,
    frame: &Path,
    min_confidence: f64,
) -> Result<Vec<MaskRegion>> {
    type CachedOCR = Option<(String, std::sync::Arc<NativeOCR>)>;
    static CACHE: std::sync::OnceLock<std::sync::Mutex<CachedOCR>> = std::sync::OnceLock::new();
    let key = format!("{}:{}", serde_json::to_string(models)?, ctx.threads);
    let mut cached = CACHE
        .get_or_init(|| std::sync::Mutex::new(None))
        .lock()
        .map_err(|_| MediaError::runtime("OCR cache lock poisoned"))?;
    let engine = if let Some((loaded, engine)) = cached.as_ref() {
        if *loaded == key {
            engine.clone()
        } else {
            let engine = std::sync::Arc::new(NativeOCR::new(ctx, models)?);
            *cached = Some((key, engine.clone()));
            engine
        }
    } else {
        let engine = std::sync::Arc::new(NativeOCR::new(ctx, models)?);
        *cached = Some((key, engine.clone()));
        engine
    };
    drop(cached);
    ctx.check()?;
    engine.detect(ctx, frame, min_confidence)
}
#[cfg(feature = "native-ocr")]
pub fn offline_ocr_smoke_test(ctx: &MediaContext, models: &OCRModels) -> Result<serde_json::Value> {
    let font = [
        "C:/Windows/Fonts/msyh.ttc",
        "C:/Windows/Fonts/simhei.ttf",
        "C:/Windows/Fonts/simsun.ttc",
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Bold.ttc",
    ]
    .into_iter()
    .map(PathBuf::from)
    .find(|p| p.is_file())
    .or_else(crate::overlay::bundled_cjk_font)
    .ok_or_else(|| {
        MediaError::runtime("Không tìm thấy font CJK để kiểm tra OCR trên hệ thống build.")
    })?;
    let mut canvas = image::RgbaImage::from_pixel(960, 240, image::Rgba([255, 255, 255, 255]));
    crate::overlay::draw_text_with_font(
        &mut canvas,
        "厨房收纳 家居好物",
        30,
        46,
        98,
        image::Rgba([0, 0, 0, 255]),
        &font,
    )?;
    let image = image::DynamicImage::ImageRgba8(canvas).to_rgb8();
    let engine = NativeOCR::new(ctx, models)?;
    let recognized = engine.recognize(ctx, &image)?;
    if recognized.is_empty() {
        return Err(MediaError::runtime(
            "Model OCR đã chạy nhưng không nhận diện được ảnh chữ Trung thử nghiệm.",
        ));
    }
    Ok(
        serde_json::json!({"models":3,"recognized_lines":recognized.len(),"status":"offline-inference-ok"}),
    )
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OCRStatus {
    pub ready: bool,
    pub models: usize,
    pub message: String,
}

/// Locate the native model bundle; an explicit configured directory is never silently replaced.
pub fn discover_ocr_models(configured: Option<&Path>) -> OCRModels {
    let app = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_owned));
    let home = douyin_storage::user_data_dir();
    let mut candidates = Vec::new();
    if let Some(path) = configured {
        candidates.push(path.to_owned());
    } else {
        if let Some(app) = &app {
            candidates.extend([
                app.join("models"),
                app.join("models/ocr"),
                app.join("assets/models/ocr"),
                app.join("assets/ocr"),
            ]);
        }
        candidates.extend([home.join("models"), home.join("models/ocr")]);
    }
    let folder = candidates
        .iter()
        .find(|p| p.join("PP-OCRv6_det_small.onnx").is_file())
        .cloned()
        .or_else(|| candidates.into_iter().next())
        .unwrap_or_else(|| home.join("models"));
    let mut models = OCRModels::in_folder(&folder);
    models.runtime = discover_onnx_runtime();
    models
}

pub fn discover_onnx_runtime() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("ORT_DYLIB_PATH")
        .map(PathBuf::from)
        .filter(|p| p.is_file())
    {
        return Some(path);
    }
    let app = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_owned));
    let mut roots = Vec::new();
    if let Some(app) = app {
        roots.extend([app.join("bin"), app.join("lib"), app]);
    }
    roots.push(douyin_storage::user_data_dir().join("tools"));
    let name = if cfg!(windows) {
        "onnxruntime.dll"
    } else if cfg!(target_os = "macos") {
        "libonnxruntime.dylib"
    } else {
        "libonnxruntime.so"
    };
    for root in roots {
        let file = root.join(name);
        if file.is_file() {
            return Some(file);
        }
        if !cfg!(windows)
            && let Ok(files) = std::fs::read_dir(&root)
        {
            let mut versions = files
                .flatten()
                .map(|entry| entry.path())
                .filter(|p| {
                    p.is_file()
                        && p.file_name()
                            .is_some_and(|n| n.to_string_lossy().starts_with("libonnxruntime.so."))
                })
                .collect::<Vec<_>>();
            versions.sort();
            if let Some(path) = versions.pop() {
                return Some(path);
            }
        }
    }
    None
}

/// Cheap asset presence check, separate from the real offline inference smoke test.
pub fn check_ocr_assets(models: &OCRModels) -> OCRStatus {
    let runtime = models
        .runtime
        .as_ref()
        .filter(|p| p.is_file())
        .cloned()
        .or_else(discover_onnx_runtime);
    if !cfg!(feature = "native-ocr") || runtime.is_none() {
        return OCRStatus {
            ready: false,
            models: 0,
            message: "Thiếu RapidOCR/ONNX Runtime. Hãy dùng bản EXE đóng kèm OCR.".into(),
        };
    }
    let count = [&models.detector, &models.classifier, &models.recognizer]
        .into_iter()
        .filter(|p| p.is_file())
        .count();
    if count < 3 {
        return OCRStatus {
            ready: false,
            models: count,
            message: "Thiếu model OCR offline (detection/classification/recognition).".into(),
        };
    }
    OCRStatus {
        ready: true,
        models: count,
        message: format!("OCR offline sẵn sàng: {count} model ONNX đóng kèm."),
    }
}

/// Locate the bundled Silero v6 asset independently of the OCR model folder.
pub fn discover_vad_model(configured: Option<&Path>) -> Result<PathBuf> {
    if let Some(path) = configured {
        return if path.is_file() {
            Ok(path.to_owned())
        } else {
            Err(MediaError::missing(path))
        };
    }
    let mut roots = Vec::new();
    if let Ok(exe) = std::env::current_exe()
        && let Some(app) = exe.parent()
    {
        roots.extend([
            app.join("models/asr"),
            app.join("models"),
            app.join("assets/models/asr"),
            app.join("assets/models"),
            app.join("assets/asr"),
        ]);
    }
    let home = douyin_storage::user_data_dir();
    roots.extend([
        home.join("models/asr"),
        home.join("models"),
        home.join("tools"),
    ]);
    for root in roots {
        let path = root.join("silero_vad_v6.onnx");
        if path.is_file() {
            return Ok(path);
        }
    }
    Err(MediaError::new(
        "FileNotFoundError",
        "Thiếu model Silero VAD v6 đóng kèm; cần silero_vad_v6.onnx trong models/asr hoặc chọn đường dẫn model VAD.",
    ))
}
