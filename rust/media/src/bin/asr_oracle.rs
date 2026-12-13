//! CI boundary for comparing native ASR with the preserved Python application.
//! Usage: asr_oracle --model-dir DIR --vad-model FILE --runtime LIB --audio FILE --output FILE
#[cfg(not(feature = "native-asr"))]
fn main() {
    eprintln!("Build asr_oracle with --features native-asr");
    std::process::exit(2);
}

#[cfg(feature = "native-asr")]
fn main() {
    if let Err(error) = run() {
        eprintln!("{error}");
        std::process::exit(1);
    }
}

#[cfg(feature = "native-asr")]
fn run() -> Result<(), Box<dyn std::error::Error>> {
    use douyin_media::{
        MediaError,
        models::{
            ASRSettings, asr_math_runtime_info, default_model_cache, features_for_file,
            resolve_model_revision, transcribe_to_srt, transcribe_to_srt_from_features,
            vad_for_file,
        },
        render::MediaContext,
    };
    use std::{collections::HashMap, path::PathBuf};
    let args: Vec<String> = std::env::args().skip(1).collect();
    if !args.len().is_multiple_of(2) {
        return Err("Expected named argument/value pairs".into());
    }
    let args: HashMap<_, _> = args
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| (pair[0].as_str(), pair[1].as_str()))
        .collect();
    let required = |key: &str| -> Result<&str, Box<dyn std::error::Error>> {
        args.get(key)
            .copied()
            .ok_or_else(|| format!("Missing {key}").into())
    };
    douyin_ct2_engine::set_random_seed(args.get("--seed").copied().unwrap_or("42").parse()?)?;
    if args.get("--mode").copied() == Some("runtime") {
        let native_math = asr_math_runtime_info()?;
        println!(
            "{}",
            serde_json::json!({"status":"ok","native_ctranslate2":douyin_ct2_engine::VERSION,"bridge_abi_version":2,"runtime_path":douyin_ct2_engine::default_library_path()?,"weights_loaded":false,"native_seed_call_succeeded":true,"native_math":native_math})
        );
        return Ok(());
    }
    let mut ctx = MediaContext::discover()?;
    ctx.threads = args.get("--threads").copied().unwrap_or("2").parse()?;
    if args.get("--mode").copied() == Some("features") {
        use std::io::Write;
        let runtime = args.get("--runtime").map(PathBuf::from);
        let model = args.get("--model-dir").map(PathBuf::from);
        let (rows, columns, data) = features_for_file(
            &ctx,
            &PathBuf::from(required("--audio")?),
            model.as_deref(),
            &PathBuf::from(required("--vad-model")?),
            runtime.as_deref(),
        )?;
        let mut output = std::fs::File::create(required("--output")?)?;
        for value in data {
            output.write_all(&value.to_le_bytes())?;
        }
        println!(
            "{}",
            serde_json::json!({"status":"ok","rows":rows,"columns":columns})
        );
        return Ok(());
    }
    if args.get("--mode").copied() == Some("vad") {
        let runtime = args.get("--runtime").map(PathBuf::from);
        let chunks = vad_for_file(
            &ctx,
            &PathBuf::from(required("--audio")?),
            &PathBuf::from(required("--vad-model")?),
            runtime.as_deref(),
        )?;
        println!("{}", serde_json::json!({"status":"ok","chunks":chunks}));
        return Ok(());
    }
    let model = if let Some(path) = args.get("--model-dir") {
        PathBuf::from(path)
    } else {
        let cache = args
            .get("--cache")
            .map(PathBuf::from)
            .unwrap_or_else(default_model_cache);
        resolve_model_revision(
            &ctx,
            args.get("--model").copied().unwrap_or("small"),
            &cache,
            args.get("--revision").copied(),
            Some(&mut |message| eprintln!("{message}")),
        )?
    };
    if args.get("--mode").copied() == Some("download") {
        println!(
            "{}",
            serde_json::json!({"status":"ok","model_dir":model,"revision":args.get("--revision")})
        );
        return Ok(());
    }
    let mut settings = ASRSettings::new(model, PathBuf::from(required("--vad-model")?));
    settings.device = args.get("--device").copied().unwrap_or("cpu").into();
    settings.runtime = args.get("--runtime").map(PathBuf::from);
    let target = PathBuf::from(required("--output")?);
    let source = PathBuf::from(required("--audio")?);
    let mut progress = |message: &str| eprintln!("{message}");
    let result = if let Some(path) = args.get("--features-input") {
        let bytes = std::fs::read(path)?;
        if !bytes.len().is_multiple_of(4) {
            return Err("Diagnostic float32 tensor byte length is not divisible by four".into());
        }
        let features: Vec<f32> = bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|value| f32::from_le_bytes(*value))
            .collect();
        transcribe_to_srt_from_features(
            &ctx,
            &source,
            &target,
            &settings,
            &features,
            Some(&mut progress),
        )
    } else {
        transcribe_to_srt(&ctx, &source, &target, &settings, Some(&mut progress))
    };
    match result {
        Ok(path) => println!(
            "{}",
            serde_json::json!({"status":"ok","output":path,"native_ctranslate2":douyin_ct2_engine::VERSION})
        ),
        Err(MediaError { kind, message }) => {
            println!(
                "{}",
                serde_json::json!({"status":"error","kind":kind,"message":message})
            );
            return Err("Native ASR failed".into());
        }
    }
    Ok(())
}
