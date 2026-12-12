#![cfg(feature = "native-ocr")]
use douyin_media::{
    MediaContext,
    models::{NativeOCR, OCRModels, chinese_regions},
};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
};
fn bundle(root: &Path) -> (PathBuf, PathBuf) {
    let models=std::env::var_os("DOUYINHEHE_TEST_OCR_MODELS").map(PathBuf::from).or_else(||[root.join("../assets/models"),root.join("../assets/ocr"),root.join("../assets/models/ocr"),root.join("../../.venv/lib/python3.12/site-packages/rapidocr/models")].into_iter().find(|p|p.join("PP-OCRv6_det_small.onnx").is_file())).expect("native OCR acceptance requires the pinned bundled model assets; set DOUYINHEHE_TEST_OCR_MODELS");
    let runtime=std::env::var_os("ORT_DYLIB_PATH").map(PathBuf::from).or_else(douyin_media::models::discover_onnx_runtime).or_else(||Some(root.join("../../.venv/lib/python3.12/site-packages/onnxruntime/capi/libonnxruntime.so.1.32.0")).filter(|p|p.is_file())).expect("native OCR acceptance requires the actual bundled ONNX Runtime library; set ORT_DYLIB_PATH");
    (models, runtime)
}
#[test]
fn same_native_engines_match_all_recorded_rapidocr_detections_and_masks() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let (models, runtime) = bundle(&root);
    let mut ctx = MediaContext::discover().unwrap();
    ctx.threads = 2;
    let mut models = OCRModels::in_folder(&models);
    models.runtime = Some(runtime);
    let engine = NativeOCR::new(&ctx, &models).unwrap();
    let corpus = root.join("../reference/media/ocr");
    let cases: Vec<Value> =
        serde_json::from_str(&fs::read_to_string(corpus.join("cases.json")).unwrap()).unwrap();
    assert_eq!(cases.len(), 10);
    for case in cases {
        let frame = corpus.join(case["file"].as_str().unwrap());
        let image = image::open(&frame).unwrap().to_rgb8();
        let actual = engine.recognize(&ctx, &image).unwrap();
        assert_eq!(
            serde_json::to_value(&actual).unwrap(),
            case["detections"],
            "raw recognition differs for {}",
            frame.display()
        );
        let regions = chinese_regions(&actual, image.width(), image.height(), 0.55).unwrap();
        let actual_regions = regions
            .into_iter()
            .map(|r| [r.x, r.y, r.width, r.height])
            .collect::<Vec<_>>();
        assert_eq!(
            json!(actual_regions),
            case["regions"],
            "mask proposals differ for {}",
            frame.display()
        );
        let repeated = engine.recognize(&ctx, &image).unwrap();
        assert_eq!(serde_json::to_value(repeated).unwrap(), case["detections"]);
    }
    // OCR and ASR jobs share an environment; opening another engine must remain valid.
    let second = NativeOCR::new(&ctx, &models).unwrap();
    assert!(
        second
            .recognize(
                &ctx,
                &image::RgbImage::from_pixel(640, 360, image::Rgb([255; 3]))
            )
            .unwrap()
            .is_empty()
    );
    ctx.cancel.cancel();
    assert_eq!(
        engine
            .recognize(&ctx, &image::RgbImage::new(10, 10))
            .unwrap_err()
            .kind,
        "CancelledError"
    );
}
