//! The Rust port of `storage_identity_oracle.py`.
//!
//! Replace each `unimplemented!` with the port of the source function. Return `Err` where
//! the source throws or raises: the caller gets an error there too. After changing a
//! signature, run `rust-anything refresh` to regenerate the bindings. `rust-anything diff` checks
//! behavior against what the source recorded.

#![forbid(unsafe_code)]

/// Port of `identity` (`storage_identity_oracle.py:10`).
pub fn identity(value: serde_json::Value) -> Result<serde_json::Value, String> {
    fn revive(value: serde_json::Value) -> Result<serde_json::Value, String> {
        match value {
            serde_json::Value::Object(mut values) => {
                if values.len() == 1 {
                    if let Some(serde_json::Value::String(digits)) = values.get("$int") {
                        return serde_json::from_str(digits)
                            .map_err(|e| format!("ValueError: {e}"));
                    }
                    if values.get("$num").and_then(serde_json::Value::as_str) == Some("-0") {
                        return Ok(serde_json::json!(-0.0));
                    }
                }
                for field in values.values_mut() {
                    *field = revive(field.take())?;
                }
                Ok(serde_json::Value::Object(values))
            }
            serde_json::Value::Array(values) => Ok(serde_json::Value::Array(
                values.into_iter().map(revive).collect::<Result<_, _>>()?,
            )),
            value => Ok(value),
        }
    }
    let value = revive(value)?;
    let serialized =
        douyin_storage::canonical_json(&value).map_err(|e| format!("ValueError: {e}"))?;
    let sha256 =
        douyin_storage::canonical_sha256(&value).map_err(|e| format!("ValueError: {e}"))?;
    Ok(serde_json::json!({"serialized": serialized, "sha256": sha256}))
}

#[cfg(test)]
mod tests {
    #[test]
    fn unicode_hash_serialization_keeps_python_separators() -> Result<(), String> {
        let output = super::identity(serde_json::json!({"b":1.0,"a":"一"}))?;
        assert_eq!(output["serialized"], "{\"a\": \"一\", \"b\": 1.0}");
        Ok(())
    }

    #[test]
    fn bridge_negative_zero_marker_remains_a_float() -> Result<(), String> {
        assert_eq!(
            super::identity(serde_json::json!({"x":{"$num":"-0"}}))?["serialized"],
            "{\"x\": -0.0}"
        );
        Ok(())
    }
}
