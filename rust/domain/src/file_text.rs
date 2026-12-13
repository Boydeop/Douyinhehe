//! Python-compatible UTF-8 text reading for the existing glossary file boundary.
#![forbid(unsafe_code)]
use crate::{DomainError, Result};
use std::io;
use std::path::Path;
use unicode_general_category::{GeneralCategory, get_general_category};

// Same Python string repr algorithm as reports::repr; kept private to this boundary.
fn path_repr(value: &str) -> String {
    let quote = if value.contains('\'') && !value.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut out = String::from(quote);
    for c in value.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            c if c != ' '
                && matches!(
                    get_general_category(c),
                    GeneralCategory::Control
                        | GeneralCategory::Format
                        | GeneralCategory::Surrogate
                        | GeneralCategory::PrivateUse
                        | GeneralCategory::Unassigned
                        | GeneralCategory::LineSeparator
                        | GeneralCategory::ParagraphSeparator
                        | GeneralCategory::SpaceSeparator
                ) =>
            {
                let point = c as u32;
                if point <= 0xff {
                    out.push_str(&format!("\\x{point:02x}"));
                } else if point <= 0xffff {
                    out.push_str(&format!("\\u{point:04x}"));
                } else {
                    out.push_str(&format!("\\U{point:08x}"));
                }
            }
            c => out.push(c),
        }
    }
    out.push(quote);
    out
}

/// Native read errors in the independently scoped directory/access-denied cases.
/// Other I/O errors retain the existing application's diagnostics for now.
fn read_error(path: &Path, error: io::Error) -> DomainError {
    #[cfg(unix)]
    if error.kind() == io::ErrorKind::IsADirectory {
        return DomainError::new(
            "IsADirectoryError",
            format!(
                "[Errno 21] Is a directory: {}",
                path_repr(&path.to_string_lossy())
            ),
        );
    }
    // CPython's Windows file opener reports EACCES for an access-denied CreateFile,
    // including opening a directory for file reading. It displays errno, not a
    // WinError suffix, for open()/Path.read_text(). Windows execution must verify
    // this branch against unchanged Python on that platform before acceptance.
    #[cfg(windows)]
    if error.kind() == io::ErrorKind::PermissionDenied {
        return DomainError::new(
            "PermissionError",
            format!(
                "[Errno 13] Permission denied: {}",
                path_repr(&path.to_string_lossy())
            ),
        );
    }
    let _ = path;
    DomainError::new("OSError", error.to_string())
}

/// Strict UTF-8 decoding with the original Python error position and reason.
/// `Utf8Error` describes the same first invalid sequence: its error_len excludes
/// the invalid continuation byte, and None denotes an incomplete final sequence.
pub(crate) fn decode_utf8(bytes: &[u8]) -> Result<&str> {
    std::str::from_utf8(bytes).map_err(|error| {
        let start = error.valid_up_to();
        let length = error.error_len().unwrap_or(bytes.len() - start);
        let reason = if error.error_len().is_none() {
            "unexpected end of data"
        } else if matches!(bytes[start], 0xc2..=0xf4) {
            "invalid continuation byte"
        } else {
            "invalid start byte"
        };
        let location = if length == 1 {
            format!("byte 0x{:02x} in position {start}", bytes[start])
        } else {
            format!("bytes in position {start}-{}", start + length - 1)
        };
        DomainError::new(
            "UnicodeDecodeError",
            format!("'utf-8' codec can't decode {location}: {reason}"),
        )
    })
}

/// TextIO's newline=None recognizes only CR, CRLF and LF, not all splitlines chars.
pub(crate) fn universal_newlines(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\r' {
            if chars.peek() == Some(&'\n') {
                chars.next();
            }
            output.push('\n');
        } else {
            output.push(c);
        }
    }
    output
}

pub(crate) fn read_utf8_text(path: &Path) -> Result<String> {
    let bytes = std::fs::read(path).map_err(|error| read_error(path, error))?;
    Ok(universal_newlines(decode_utf8(&bytes)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn invalid_start_and_invalid_continuation_are_distinct() {
        assert_eq!(
            decode_utf8(&[0xff]).unwrap_err().to_string(),
            "UnicodeDecodeError: 'utf-8' codec can't decode byte 0xff in position 0: invalid start byte"
        );
        assert_eq!(
            decode_utf8(&[0xe2, 0x82, b'x']).unwrap_err().to_string(),
            "UnicodeDecodeError: 'utf-8' codec can't decode bytes in position 0-1: invalid continuation byte"
        );
    }
    #[test]
    fn truncated_sequences_report_actual_range() {
        assert_eq!(
            decode_utf8(&[b'a', 0xf0, 0x90, 0x80])
                .unwrap_err()
                .to_string(),
            "UnicodeDecodeError: 'utf-8' codec can't decode bytes in position 1-3: unexpected end of data"
        );
    }
    #[test]
    fn restricted_second_bytes_are_invalid_continuations() {
        for bytes in [
            &[0xe0, 0x80, 0x80][..],
            &[0xed, 0xa0, 0x80],
            &[0xf4, 0x90, 0x80, 0x80],
        ] {
            assert!(
                decode_utf8(bytes)
                    .unwrap_err()
                    .message
                    .ends_with("invalid continuation byte")
            );
        }
    }
    #[test]
    fn successful_utf8_has_no_byte_or_text_changes() {
        let bytes = "中😀\0\u{feff}\u{2028}".as_bytes();
        assert_eq!(decode_utf8(bytes).unwrap().as_bytes(), bytes);
    }
    #[test]
    fn universal_newlines_does_not_apply_splitlines_unicode_rules() {
        assert_eq!(
            universal_newlines("a\r\nb\rc\nd\r\r\ne\u{85}\u{2028}"),
            "a\nb\nc\nd\n\ne\u{85}\u{2028}"
        );
    }
    #[test]
    fn path_repr_uses_python_quoting() {
        assert_eq!(path_repr("a'b"), "\"a'b\"");
        assert_eq!(path_repr("C:\\a\u{200b}"), "'C:\\\\a\\u200b'");
    }
}
