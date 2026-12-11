//! Thin comparison boundary; implementation lives in the native application crate.
#![forbid(unsafe_code)]

pub fn contract(value: serde_json::Value) -> Result<serde_json::Value, String> {
    Ok(douyin_integrations::recording::contract(value))
}

#[cfg(test)]
mod tests {
    #[test]
    fn partial_receipt_evidence_is_preserved() {
        let input = serde_json::json!({"op":"receipt","expected":["a","b"],"body":[{"postId":"p","integration":"a"}]});
        let result = super::contract(input)
            .expect("JSON comparison boundary returns errors as explicit DTOs");
        assert_eq!(result["ok"], false);
        assert_eq!(result["posts"][0]["post_id"], "p");
    }
}
