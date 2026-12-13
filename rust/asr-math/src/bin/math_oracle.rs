use douyin_asr_math::{BlasAsset, Dispatch, FeatureConfig, NativeBlas, platform_asset_pin};
use std::{collections::BTreeMap, path::Path};
fn read(path: &str) -> Result<Vec<f32>, Box<dyn std::error::Error>> {
    let bytes = std::fs::read(path)?;
    if !bytes.len().is_multiple_of(4) {
        return Err("float32 byte count is invalid".into());
    }
    Ok(bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|v| f32::from_le_bytes(*v))
        .collect())
}
fn execute() -> Result<(), Box<dyn std::error::Error>> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    if !args.len().is_multiple_of(2) {
        return Err("expected flag/value pairs".into());
    }
    let args = args
        .as_chunks::<2>()
        .0
        .iter()
        .map(|v| (v[0].as_str(), v[1].as_str()))
        .collect::<BTreeMap<_, _>>();
    let config: FeatureConfig = if let Some(path) = args.get("--config") {
        serde_json::from_slice(&std::fs::read(path)?)?
    } else {
        FeatureConfig::default()
    };
    let dispatch = Dispatch::detect()?;
    let mode = args.get("--mode").copied().unwrap_or("features");
    let mut extra = serde_json::json!({});
    let (rows, columns, values) = match mode {
        "filters" => {
            let values = douyin_asr_math::mel_filters(&config)?;
            (
                config.feature_size,
                douyin_asr_math::rfftfreq_bins(config.n_fft)?,
                values,
            )
        }
        "hann" => (1, config.n_fft, douyin_asr_math::hann(&config)?),
        "features" => {
            let asset = BlasAsset {
                path: args.get("--blas").ok_or("--blas required")?.into(),
                sha256: args
                    .get("--blas-sha")
                    .copied()
                    .unwrap_or(platform_asset_pin()?.native_sha256)
                    .into(),
            };
            let blas = NativeBlas::load(asset, &|| Ok(()))?;
            extra = serde_json::json!({"blas_config":blas.config,"blas_core":blas.core,"blas_asset":blas.asset});
            let audio = read(args.get("--input").ok_or("--input required")?)?;
            let tensor = douyin_asr_math::extract(&audio, &config, &blas, &dispatch, &|| Ok(()))?;
            (tensor.rows, tensor.columns, tensor.values)
        }
        "log" | "abs" => {
            let input = read(args.get("--input").ok_or("--input required")?)?;
            let offset = args.get("--offset").unwrap_or(&"0").parse()?;
            let stride = args.get("--stride").unwrap_or(&"1").parse()?;
            let length = if mode == "abs" {
                input.len() / 2
            } else {
                input.len()
            };
            let count = args
                .get("--count")
                .map(|s| s.parse())
                .transpose()?
                .unwrap_or(length);
            let out = if mode == "log" {
                douyin_asr_math::logarithm(&input, offset, stride, count, &dispatch)?
            } else {
                if !input.len().is_multiple_of(2) {
                    return Err("complex input requires pairs".into());
                }
                let values = input.as_chunks::<2>().0;
                douyin_asr_math::complex_absolute(values, offset, stride, count, &dispatch)?
            };
            (1, count, out)
        }
        _ => return Err("unknown mode".into()),
    };
    let output = Path::new(args.get("--output").ok_or("--output required")?);
    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let bytes = values
        .iter()
        .flat_map(|v| v.to_le_bytes())
        .collect::<Vec<_>>();
    std::fs::write(output, bytes)?;
    println!(
        "{}",
        serde_json::json!({"rows":rows,"columns":columns,"dispatch":dispatch,"runtime":extra})
    );
    Ok(())
}

fn main() {
    if let Err(error) = execute() {
        let (kind, message) = if let Some(math) = error.downcast_ref::<douyin_asr_math::MathError>()
        {
            (math.kind.as_str(), math.message.as_str())
        } else {
            ("RuntimeError", "Native math oracle failed")
        };
        println!(
            "{}",
            serde_json::json!({"error":{"kind":kind,"message":message}})
        );
        eprintln!("{error}");
        std::process::exit(1);
    }
}
