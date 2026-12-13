use anyhow::Result;
use douyin_storage::{DataError, projects::normalize_clip_state};
use serde_json::Value;

#[test]
fn project_values_match_recorded_original_conversions_and_errors() -> Result<()> {
    let cases: Vec<Value> =
        serde_json::from_str(include_str!("fixtures/project-normalization.json"))?;
    for (index, case) in cases.into_iter().enumerate() {
        let actual = match normalize_clip_state(&case["input"]) {
            Ok(value) => serde_json::json!({"ok":value}),
            Err(error) => {
                let error = error
                    .downcast_ref::<DataError>()
                    .ok_or_else(|| anyhow::anyhow!("Unexpected error category: {error}"))?;
                serde_json::json!({"error":{"kind":error.kind,"message":error.message}})
            }
        };
        assert_eq!(
            actual, case["expected"],
            "original project conversion case {index}: {}",
            case["input"]
        );
    }
    Ok(())
}
