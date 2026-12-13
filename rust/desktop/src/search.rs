use anyhow::Result;
use unicode_casefold::UnicodeCaseFold;

/// Port of MainWindow._navigate_from_search: normalized Python word categories,
/// full case folding, exact/contained/prefix ranking and page-index tie break.
pub fn navigate(raw: &str) -> Result<(String, Option<usize>)> {
    let folded = raw.case_fold().collect::<String>();
    let normalized = regex::Regex::new(r"[^\p{L}\p{N}_]+")?
        .replace_all(&folded, " ")
        .trim()
        .to_owned();
    if normalized.is_empty() {
        return Ok((normalized, None));
    }
    let aliases: [&[&str]; 9] = [
        &["khám phá", "từ khóa", "ngách", "nghiên cứu"],
        &["tải douyin", "douyin", "tải", "download", "cookie"],
        &[
            "studio chỉnh sửa",
            "studio",
            "biên tập",
            "chỉnh sửa",
            "editor",
            "cắt",
            "video",
        ],
        &[
            "phụ đề dịch",
            "phụ đề",
            "dịch",
            "srt",
            "subtitle",
            "gemini",
            "giọng đọc",
            "tts",
            "voice",
        ],
        &["affiliate", "hoa hồng", "sản phẩm"],
        &["lên lịch", "đăng bài", "postiz", "publish"],
        &["cài đặt", "api", "khóa", "settings"],
        &[
            "hàng đợi batch",
            "batch video",
            "batch",
            "hàng đợi",
            "hàng loạt",
        ],
        &["kiểm tra video", "kiểm tra", "qc", "chất lượng"],
    ];
    let padded = format!(" {normalized} ");
    let mut best = None;
    for (index, terms) in aliases.into_iter().enumerate() {
        for term in terms {
            let exact = normalized == *term;
            let contained = padded.contains(&format!(" {term} "));
            let prefix = normalized.chars().count() >= 2 && term.starts_with(&normalized);
            if exact || contained || prefix {
                let score = (if exact {
                    10000
                } else if contained {
                    1000
                } else {
                    0
                }) + term.chars().count();
                let candidate = (score, index);
                if best.is_none_or(|previous| candidate > previous) {
                    best = Some(candidate);
                }
            }
        }
    }
    Ok((normalized, best.map(|(_, index)| index)))
}

#[cfg(test)]
mod tests {
    #[test]
    fn matches_35_actual_original_alias_ranking_cases() -> anyhow::Result<()> {
        let cases: Vec<serde_json::Value> =
            serde_json::from_str(include_str!("../tests/fixtures/search-cases.json"))?;
        for case in cases {
            let query = case["query"]
                .as_str()
                .ok_or_else(|| anyhow::anyhow!("Missing query"))?;
            let (normalized, page) = super::navigate(query)?;
            assert_eq!(serde_json::json!(page), case["page"], "query={query:?}");
            let logs = if page.is_none() && !normalized.is_empty() {
                vec![format!("Không tìm thấy chức năng: {normalized}")]
            } else {
                vec![]
            };
            assert_eq!(serde_json::json!(logs), case["logs"], "query={query:?}");
        }
        Ok(())
    }
}
