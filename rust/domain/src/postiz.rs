//! Documented Postiz receipt shape and uncertain-write evidence.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeSet;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderPost {
    pub post_id: String,
    pub integration_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReceiptUncertain {
    pub message: String,
    pub posts: Vec<ProviderPost>,
}

impl std::fmt::Display for ReceiptUncertain {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for ReceiptUncertain {}

pub fn parse_created_posts(
    body: &Value,
    expected: &BTreeSet<String>,
) -> std::result::Result<Vec<ProviderPost>, ReceiptUncertain> {
    let mut posts = Vec::new();
    let mut valid = body.as_array().is_some_and(|items| !items.is_empty());
    if let Some(rows) = body.as_array() {
        for row in rows {
            let post = row.get("postId").and_then(Value::as_str);
            let integration = row.get("integration").and_then(Value::as_str);
            if let (Some(post), Some(integration)) = (post, integration)
                && !post
                    .trim_matches(crate::text::is_python_whitespace)
                    .is_empty()
                && !integration
                    .trim_matches(crate::text::is_python_whitespace)
                    .is_empty()
            {
                posts.push(ProviderPost {
                    post_id: post.into(),
                    integration_id: integration.into(),
                });
            } else {
                valid = false;
            }
        }
    }
    let actual: BTreeSet<_> = posts
        .iter()
        .map(|post| post.integration_id.clone())
        .collect();
    let ids: BTreeSet<_> = posts.iter().map(|post| &post.post_id).collect();
    if !valid || actual != *expected || posts.len() != expected.len() || ids.len() != posts.len() {
        return Err(ReceiptUncertain {
            message: "Postiz đã nhận lượt gửi nhưng receipt thiếu/trùng kênh hoặc sai cấu trúc. Cần đối soát trước khi gửi lại.".into(),
            posts,
        });
    }
    Ok(posts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn malformed_success_keeps_the_valid_partial_receipts() {
        let expected = BTreeSet::from(["a".into(), "b".into()]);
        let result = parse_created_posts(
            &json!([{"postId":"post-a","integration":"a"},{"bad":true}]),
            &expected,
        );
        assert_eq!(
            result.err().map(|e| e.posts),
            Some(vec![ProviderPost {
                post_id: "post-a".into(),
                integration_id: "a".into()
            }])
        );
    }
    #[test]
    fn valid_receipts_keep_provider_order_and_original_strings()
    -> std::result::Result<(), ReceiptUncertain> {
        let expected = BTreeSet::from(["b".into(), " a ".into()]);
        let posts = parse_created_posts(
            &json!([{"postId":" p ","integration":" a "},{"postId":"q","integration":"b"}]),
            &expected,
        )?;
        assert_eq!(posts[0].post_id, " p ");
        assert_eq!(posts[1].integration_id, "b");
        Ok(())
    }
}
