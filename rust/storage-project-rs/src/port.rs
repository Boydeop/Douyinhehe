//! The Rust port of `storage_project_oracle.py`.
//!
//! Replace each `unimplemented!` with the port of the source function. Return `Err` where
//! the source throws or raises: the caller gets an error there too. After changing a
//! signature, run `rust-anything refresh` to regenerate the bindings. `rust-anything diff` checks
//! behavior against what the source recorded.

#![forbid(unsafe_code)]

/// Port of `normalize` (`storage_project_oracle.py:6`).
pub fn normalize(value: serde_json::Value) -> Result<serde_json::Value, String> {
    let mut output = douyin_storage::projects::normalize_clip_state(&value).map_err(|error| {
        if let Some(error) = error.downcast_ref::<douyin_storage::DataError>() {
            format!("{}: {}", error.kind, error.message)
        } else {
            format!("RuntimeError: {error}")
        }
    })?;
    // Dataclass asdict retains these two source tuples. Production documents
    // use JSON arrays; only this Python comparison boundary restores tuples.
    for key in ["output_size", "masks"] {
        let values = output[key].take();
        output[key] = serde_json::json!({"$tuple":values});
    }
    Ok(output)
}
