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
            ASRSettings, default_model_cache, resolve_model_revision, transcribe_to_srt,
            vad_for_file,
        },
        render::MediaContext,
    };
    use std::{collections::HashMap, path::PathBuf};
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() % 2 != 0 {
        return Err("Expected named argument/value pairs".into());
    }
    let args: HashMap<_, _> = args
        .chunks_exact(2)
        .map(|pair| (pair[0].as_str(), pair[1].as_str()))
        .collect();
    let required = |key: &str| -> Result<&str, Box<dyn std::error::Error>> {
        args.get(key)
            .copied()
            .ok_or_else(|| format!("Missing {key}").into())
    };
    let mut ctx = MediaContext::discover()?;
    ctx.threads = args.get("--threads").copied().unwrap_or("2").parse()?;
    ct2rs_sys::set_random_seed(args.get("--seed").copied().unwrap_or("42").parse()?);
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
    let result = transcribe_to_srt(
        &ctx,
        &PathBuf::from(required("--audio")?),
        &target,
        &settings,
        Some(&mut |message| eprintln!("{message}")),
    );
    match result {
        Ok(path) => println!(
            "{}",
            serde_json::json!({"status":"ok","output":path,"native_ctranslate2":"4.9.2"})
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
