//! Validated Chinese/Vietnamese glossaries and their existing local format.
use crate::{DomainError, Result, text};
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};
use unicode_general_category::{GeneralCategory, get_general_category};

pub fn validate_glossary(value: &Value) -> Result<Map<String, Value>> {
    let Some(entries) = value.as_object().filter(|entries| entries.len() <= 100) else {
        return Err(DomainError::value(
            "Glossary phải là JSON object, tối đa 100 thuật ngữ.",
        ));
    };
    let mut output = std::collections::BTreeMap::new();
    for (source, target) in entries {
        let Some(target) = target.as_str() else {
            return Err(DomainError::value(
                "Mỗi thuật ngữ phải có cặp văn bản Trung - Việt hợp lệ.",
            ));
        };
        let source = text::strip(source);
        let target = text::strip(target);
        if !(1..=80).contains(&source.chars().count())
            || !(1..=120).contains(&target.chars().count())
        {
            return Err(DomainError::value(
                "Mỗi thuật ngữ phải có cặp văn bản Trung - Việt hợp lệ.",
            ));
        }
        output.insert(source.to_owned(), Value::String(target.to_owned()));
    }
    Ok(output.into_iter().collect())
}

pub fn valid_storage_name(name: &str, maximum: usize) -> bool {
    (1..=maximum).contains(&name.chars().count())
        && name.chars().all(|c| {
            matches!(c, '_' | ' ' | '-')
                || ('À'..='ỹ').contains(&c)
                || matches!(
                    get_general_category(c),
                    GeneralCategory::UppercaseLetter
                        | GeneralCategory::LowercaseLetter
                        | GeneralCategory::TitlecaseLetter
                        | GeneralCategory::ModifierLetter
                        | GeneralCategory::OtherLetter
                        | GeneralCategory::DecimalNumber
                        | GeneralCategory::LetterNumber
                        | GeneralCategory::OtherNumber
                )
        })
}

pub fn glossary_path(data_root: &Path, niche: &str) -> Result<PathBuf> {
    if !valid_storage_name(niche, 60) {
        return Err(DomainError::value("Tên ngách không hợp lệ."));
    }
    Ok(data_root.join("glossaries").join(format!("{niche}.json")))
}

pub fn default_glossary(niche: &str) -> Map<String, Value> {
    let entries: &[(&str, &str)] = match niche {
        "Gia dụng" => &[
            ("收纳", "sắp xếp và lưu trữ"),
            ("折叠", "gấp gọn"),
            ("防滑", "chống trượt"),
            ("厨房", "nhà bếp"),
        ],
        "Mỹ phẩm" => &[
            ("遮瑕", "che khuyết điểm"),
            ("保湿", "dưỡng ẩm"),
            ("防晒", "chống nắng"),
            ("卸妆", "tẩy trang"),
        ],
        "Nhà bếp" => &[
            ("保鲜", "bảo quản tươi"),
            ("沥水", "để ráo nước"),
            ("砧板", "thớt"),
        ],
        _ => &[],
    };
    entries
        .iter()
        .map(|(a, b)| (a.to_string(), Value::String(b.to_string())))
        .collect::<std::collections::BTreeMap<_, _>>()
        .into_iter()
        .collect()
}

pub fn load_glossary(data_root: &Path, niche: &str) -> Result<Map<String, Value>> {
    let path = glossary_path(data_root, niche)?;
    if path.exists() {
        let bytes = std::fs::read_to_string(&path)
            .map_err(|error| DomainError::new("OSError", error.to_string()))?;
        let value = serde_json::from_str(&bytes)
            .map_err(|error| DomainError::new("json.decoder.JSONDecodeError", error.to_string()))?;
        validate_glossary(&value)
    } else {
        Ok(default_glossary(niche))
    }
}

/// The caller publishes this document through the shared atomic file writer.
pub fn glossary_document(value: &Value) -> Result<String> {
    serde_json::to_string_pretty(&validate_glossary(value)?)
        .map_err(|error| DomainError::new("ValueError", error.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn trims_then_collapses_duplicate_terms_and_sorts_output() -> Result<()> {
        let output = validate_glossary(&json!({" 中 ":" đầu ","中":"cuối","A":"anh"}))?;
        assert_eq!(
            output.keys().map(String::as_str).collect::<Vec<_>>(),
            vec!["A", "中"]
        );
        assert_eq!(output["中"], json!("cuối"));
        Ok(())
    }
    #[test]
    fn name_matches_python_word_characters_not_rust_regex_marks() {
        assert!(valid_storage_name("Mỹ phẩm 中文 Ⅷ", 60));
        assert!(!valid_storage_name("a\u{200d}", 60));
        assert!(!valid_storage_name("../file", 60));
        assert!(!valid_storage_name("a\u{302a}", 60));
    }
}
