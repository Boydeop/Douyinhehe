//! SRT syntax, timeline rebasing and readability checks.
use crate::{DomainError, Result, text};
use num_bigint::BigInt;
use num_traits::{FromPrimitive, Zero};
use regex::Regex;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Caption {
    pub start_end: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaptionIssue {
    pub item: usize,
    pub kind: String,
    pub detail: String,
    pub severity: String,
}

fn timestamp_parts(value: &str) -> Option<[u32; 4]> {
    let points: Vec<char> = value.chars().collect();
    if points.len() != 12 || points[2] != ':' || points[5] != ':' || points[8] != ',' {
        return None;
    }
    let mut digits = Vec::new();
    for (index, c) in points.into_iter().enumerate() {
        if ![2, 5, 8].contains(&index) {
            digits.push(u32::from(text::decimal_digit(c)?));
        }
    }
    Some([
        digits[0] * 10 + digits[1],
        digits[2] * 10 + digits[3],
        digits[4] * 10 + digits[5],
        digits[6] * 100 + digits[7] * 10 + digits[8],
    ])
}

fn timing_parts(value: &str) -> Option<(&str, &str)> {
    let mut pieces = value.split("-->");
    let first = text::strip(pieces.next()?);
    let second = text::strip(pieces.next()?);
    if pieces.next().is_some()
        || timestamp_parts(first).is_none()
        || timestamp_parts(second).is_none()
    {
        return None;
    }
    Some((first, second))
}

pub fn parse_srt(value: &str) -> Result<Vec<Caption>> {
    let value = text::strip(value).replace("\r\n", "\n");
    let blocks = Regex::new(r"\n[\s\x1c-\x1f]*\n")
        .map_err(|error| DomainError::new("RuntimeError", error.to_string()))?;
    let mut entries = Vec::new();
    for block in blocks.split(&value) {
        let mut lines: Vec<_> = block
            .split('\n')
            .filter(|line| !text::strip(line).is_empty())
            .collect();
        if lines
            .first()
            .is_some_and(|line| text::strip(line).chars().all(text::is_digit))
        {
            lines.remove(0);
        }
        if lines.len() < 2 || timing_parts(text::strip(lines[0])).is_none() {
            return Err(DomainError::value(format!(
                "Sai định dạng SRT tại: {}",
                block.chars().take(80).collect::<String>()
            )));
        }
        entries.push(Caption {
            start_end: text::strip(lines[0]).to_owned(),
            text: text::strip(&lines[1..].join("\n")).to_owned(),
        });
    }
    Ok(entries)
}

pub fn format_srt(captions: &[Caption]) -> String {
    captions
        .iter()
        .enumerate()
        .map(|(index, caption)| format!("{}\n{}\n{}", index + 1, caption.start_end, caption.text))
        .collect::<Vec<_>>()
        .join("\n\n")
        + "\n"
}

/// The original UTF-8-sig file reader uses Python universal-newline mode. Keep
/// that file boundary distinct from parse_srt's direct-text behavior.
pub fn parse_srt_file_text(value: &str) -> Result<Vec<Caption>> {
    let value = value.strip_prefix('\u{feff}').unwrap_or(value);
    parse_srt(&value.replace("\r\n", "\n").replace('\r', "\n"))
}

pub fn read_srt(path: &std::path::Path) -> Result<Vec<Caption>> {
    let value = std::fs::read_to_string(path)
        .map_err(|error| DomainError::new("OSError", error.to_string()))?;
    parse_srt_file_text(&value)
}

pub fn audit_srt(
    path: &std::path::Path,
    max_chars: usize,
    max_cps: f64,
) -> Result<Vec<CaptionIssue>> {
    audit_captions(&read_srt(path)?, max_chars, max_cps)
}

fn milliseconds(stamp: &str, validate: bool) -> Result<BigInt> {
    let Some([hours, minutes, seconds, millis]) = timestamp_parts(stamp) else {
        return Err(DomainError::value(
            "Mốc thời gian phụ đề không đúng định dạng SRT.",
        ));
    };
    if validate && (minutes >= 60 || seconds >= 60) {
        return Err(DomainError::value("Phụ đề có thời gian ngoài giới hạn."));
    }
    Ok(BigInt::from(
        ((hours * 60 + minutes) * 60 + seconds) * 1000 + millis,
    ))
}

fn rounded_milliseconds(seconds: f64) -> Result<BigInt> {
    let milliseconds = seconds * 1000.0;
    if milliseconds.is_nan() {
        return Err(DomainError::value("cannot convert float NaN to integer"));
    }
    if milliseconds.is_infinite() {
        return Err(DomainError::new(
            "OverflowError",
            "cannot convert float infinity to integer",
        ));
    }
    BigInt::from_f64(milliseconds.round_ties_even()).ok_or_else(|| {
        DomainError::new("OverflowError", "cannot convert float infinity to integer")
    })
}

fn timestamp(milliseconds: &BigInt) -> String {
    let seconds = milliseconds / 1000;
    let millis = milliseconds % 1000;
    let minutes = &seconds / 60;
    let seconds = &seconds % 60;
    let hours = &minutes / 60;
    let minutes = &minutes % 60;
    format!("{hours:02}:{minutes:02}:{seconds:02},{millis:03}")
}

pub fn trim_captions(captions: &[Caption], start: f64, end: Option<f64>) -> Result<Vec<Caption>> {
    let offset = rounded_milliseconds(start)?;
    let limit = end.map(rounded_milliseconds).transpose()?;
    let mut clipped = Vec::new();
    for caption in captions {
        let Some((begin, finish)) = timing_parts(&caption.start_end) else {
            return Err(DomainError::value("Phụ đề thiếu khoảng thời gian."));
        };
        let begin = milliseconds(begin, false)?.max(offset.clone());
        let mut finish = milliseconds(finish, false)?;
        if let Some(limit) = &limit {
            finish = finish.min(limit.clone());
        }
        if begin < finish {
            clipped.push(Caption {
                start_end: format!(
                    "{} --> {}",
                    timestamp(&(begin - &offset)),
                    timestamp(&(finish - &offset))
                ),
                text: caption.text.clone(),
            });
        }
    }
    Ok(clipped)
}

fn general_float(value: f64) -> Result<String> {
    if value.is_nan() {
        return Ok("nan".into());
    }
    if value.is_infinite() {
        return Ok(if value.is_sign_positive() {
            "inf"
        } else {
            "-inf"
        }
        .into());
    }
    let scientific = format!("{value:.5e}");
    let Some((mantissa, exponent)) = scientific.split_once('e') else {
        return Err(DomainError::new("RuntimeError", "float formatting failed"));
    };
    let exponent: i32 = exponent.parse().map_err(|error| {
        DomainError::new("RuntimeError", format!("float formatting failed: {error}"))
    })?;
    let output = if !(-4..6).contains(&exponent) {
        format!(
            "{}e{:+03}",
            mantissa.trim_end_matches('0').trim_end_matches('.'),
            exponent
        )
    } else {
        let precision = (5 - exponent).max(0) as usize;
        let fixed = format!("{value:.precision$}");
        if fixed.contains('.') {
            fixed.trim_end_matches('0').trim_end_matches('.').to_owned()
        } else {
            fixed
        }
    };
    Ok(output)
}

pub fn audit_captions(
    captions: &[Caption],
    max_chars: usize,
    max_cps: f64,
) -> Result<Vec<CaptionIssue>> {
    if !(10..=100).contains(&max_chars) || !(5.0..=50.0).contains(&max_cps) {
        return Err(DomainError::value("Giới hạn phụ đề không hợp lệ."));
    }
    let mut issues = Vec::new();
    let mut previous_end = BigInt::zero();
    for (index, caption) in captions.iter().enumerate() {
        let item = index + 1;
        let mut add = |kind: &str, detail: String, severity: &str| {
            issues.push(CaptionIssue {
                item,
                kind: kind.into(),
                detail,
                severity: severity.into(),
            })
        };
        let pieces: Vec<_> = caption.start_end.split("-->").collect();
        if pieces.len() != 2 {
            return Err(DomainError::value("Phụ đề thiếu khoảng thời gian."));
        }
        let start = milliseconds(pieces[0].trim_end_matches(text::is_python_whitespace), true)?;
        let end = milliseconds(
            pieces[1].trim_start_matches(text::is_python_whitespace),
            true,
        )?;
        if end <= start {
            add(
                "time",
                "Thời gian kết thúc phải lớn hơn bắt đầu.".into(),
                "error",
            );
            continue;
        }
        if start < previous_end {
            add("overlap", "Phụ đề trùng khoảng thời gian.".into(), "error");
        }
        previous_end = previous_end.max(end.clone());
        let lines = text::split_lines(&caption.text);
        if lines.len() > 2 {
            add(
                "lines",
                "Nên dùng tối đa 2 dòng mỗi caption.".into(),
                "warning",
            );
        }
        for (line_index, line) in lines.iter().enumerate() {
            let length = text::strip(line).chars().count();
            if length > max_chars {
                add(
                    "length",
                    format!(
                        "Dòng {} dài {length} ký tự (giới hạn {max_chars}).",
                        line_index + 1
                    ),
                    "warning",
                );
            }
        }
        let count: usize = lines
            .iter()
            .map(|line| text::strip(line).chars().count())
            .sum();
        // SRT stamps are bounded at 99 hours, so this conversion is exact.
        let elapsed = (end - start)
            .to_string()
            .parse::<f64>()
            .map_err(|error| DomainError::new("ValueError", error.to_string()))?
            / 1000.0;
        let cps = count as f64 / elapsed;
        if cps > max_cps {
            add(
                "reading_speed",
                format!(
                    "Tốc độ đọc {cps:.1} ký tự/giây (giới hạn {}).",
                    general_float(max_cps)?
                ),
                "warning",
            );
        }
    }
    Ok(issues)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserves_unicode_crlf_and_clips_to_new_timeline() -> Result<()> {
        let source = "1\r\n00:00:01,000 --> 00:00:03,000\r\n Tiếng Việt 中文 \r\n\r\n2\r\n00:00:04,000 --> 00:00:05,000\r\nCuối\r\n";
        let captions = parse_srt(source)?;
        assert_eq!(captions[0].text, "Tiếng Việt 中文");
        let clipped = trim_captions(&captions, 2.0, Some(4.5))?;
        assert_eq!(clipped[0].start_end, "00:00:00,000 --> 00:00:01,000");
        assert_eq!(clipped[1].start_end, "00:00:02,000 --> 00:00:02,500");
        assert_eq!(format_srt(&[]), "\n");
        Ok(())
    }

    #[test]
    fn file_reader_normalizes_cr_only_without_changing_direct_text_parser() -> Result<()> {
        let source = "\u{feff}1\r00:00:00,000 --> 00:00:01,000\rTiếng Việt\r中文\r";
        let captions = parse_srt_file_text(source)?;
        assert_eq!(captions[0].text, "Tiếng Việt\n中文");
        assert!(parse_srt(source).is_err());
        assert!(parse_srt_file_text(&("\u{feff}".to_owned() + source)).is_err());
        Ok(())
    }

    #[test]
    fn reads_actual_cr_only_file_and_rejects_double_bom()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("Phụ đề.srt");
        let text = "\u{feff}1\r00:00:00,000 --> 00:00:01,000\rTiếng Việt\r中文\r";
        std::fs::write(&path, text)?;
        assert_eq!(read_srt(&path)?[0].text, "Tiếng Việt\n中文");
        std::fs::write(&path, "\u{feff}".to_owned() + text)?;
        assert!(read_srt(&path).is_err());
        Ok(())
    }
    #[test]
    fn parser_keeps_permissive_minutes_but_qc_rejects_them() -> Result<()> {
        let captions = parse_srt("1\n00:99:00,000 --> 01:00:00,000\nx")?;
        assert_eq!(
            audit_captions(&captions, 42, 20.0).err().map(|e| e.message),
            Some("Phụ đề có thời gian ngoài giới hạn.".into())
        );
        assert!(parse_srt("").is_err());
        Ok(())
    }
    #[test]
    fn python_rounding_and_non_ascii_index_digits() -> Result<()> {
        let source = "²\n٠٠:٠٠:٠٠,٠٠٠ --> ٠٠:٠٠:٠١,٠٠٠\nabc";
        let captions = parse_srt(source)?;
        let clipped = trim_captions(&captions, 0.0005, None)?;
        assert_eq!(clipped[0].start_end, "00:00:00,000 --> 00:00:01,000");
        assert!(trim_captions(&captions, f64::INFINITY, None).is_err());
        Ok(())
    }
    #[test]
    fn qc_preserves_issue_order_and_python_line_splitting() -> Result<()> {
        let captions = vec![Caption {
            start_end: "00:00:00,000 --> 00:00:00,100".into(),
            text: "abcdefghijkl\u{2028}second\u{85}third".into(),
        }];
        let issues = audit_captions(&captions, 10, 20.0)?;
        assert_eq!(
            issues.iter().map(|i| i.kind.as_str()).collect::<Vec<_>>(),
            vec!["lines", "length", "reading_speed"]
        );
        assert_eq!(
            issues[2].detail,
            "Tốc độ đọc 230.0 ký tự/giây (giới hạn 20)."
        );
        Ok(())
    }
}
