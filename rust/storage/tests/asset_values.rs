use anyhow::Result;
use douyin_storage::{DataError, assets::AssetRef};
use serde_json::Value;

#[test]
fn asset_values_match_original_python_coercions() -> Result<()> {
    let cases: Vec<Value> = serde_json::from_str(include_str!("fixtures/asset-values.json"))?;
    for (index, case) in cases.into_iter().enumerate() {
        let actual = match AssetRef::from_json(&case["input"]) {
            Ok(value) => serde_json::json!({"ok":value.to_json()?}),
            Err(error) => {
                let error = error
                    .downcast_ref::<DataError>()
                    .ok_or_else(|| anyhow::anyhow!("Unexpected error category: {error}"))?;
                serde_json::json!({"error":{"kind":error.kind,"message":error.message}})
            }
        };
        let mut expected = case["expected"].clone();
        // Relative Path.resolve results differ only by test-process cwd. Keep
        // the original input and path suffix, rebasing the captured cwd prefix.
        if let (Some(original), Some(path)) = (
            case["working_directory"].as_str(),
            expected["ok"]["path"].as_str(),
        ) && case["input"]["path"]
            .as_str()
            .is_some_and(|path| !std::path::Path::new(path).is_absolute())
        {
            if let Ok(suffix) = std::path::Path::new(path).strip_prefix(original) {
                expected["ok"]["path"] = serde_json::json!(std::env::current_dir()?.join(suffix));
            } else if case["input"]["path"] == "../relative.wav" {
                expected["ok"]["path"] = serde_json::json!(
                    std::env::current_dir()?
                        .parent()
                        .unwrap()
                        .join("relative.wav")
                );
            }
        }
        assert_eq!(
            actual, expected,
            "original asset conversion case {index}: {}",
            case["input"]
        );
    }
    Ok(())
}
