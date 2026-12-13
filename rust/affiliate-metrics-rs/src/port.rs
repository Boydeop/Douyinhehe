//! Temporary comparison boundary for the native domain implementation.
//! Review `douyin_domain::metrics` and its exact integer/float helpers as well as
//! this bridge: the adapter's source-line count is not full-class coverage.

#![forbid(unsafe_code)]

/// Port of `metrics` (`rust/reference/metrics_oracle.py:9`).
pub fn metrics(value: serde_json::Value) -> Result<serde_json::Value, String> {
    douyin_domain::metrics::from_python_transport(&value).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn new_edits_do_not_change_rounding_or_zero_denominators() -> Result<(), String> {
        let result = metrics(json!({"views":1000,"clicks":0,"orders":0,"commission":2.675}))?;
        assert_eq!(result["revenue_per_1000_views"], json!(2.67));
        assert_eq!(result["conversion_percent"], json!(0));
        Ok(())
    }

    #[test]
    fn invalid_counts_retain_the_vietnamese_error() {
        assert_eq!(
            metrics(json!({"views":1,"clicks":1,"orders":2,"commission":1})),
            Err("ValueError: Thống kê affiliate không hợp lệ.".into())
        );
    }
}
