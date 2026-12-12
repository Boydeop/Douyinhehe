//! Small text primitives whose Python semantics are part of the file formats.

pub fn is_python_whitespace(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

pub fn strip(value: &str) -> &str {
    value.trim_matches(is_python_whitespace)
}

pub fn split_lines(value: &str) -> Vec<&str> {
    let mut result = Vec::new();
    let mut start = 0;
    let mut positions = value.char_indices().peekable();
    while let Some((index, c)) = positions.next() {
        if matches!(
            c,
            '\n' | '\r'
                | '\u{b}'
                | '\u{c}'
                | '\u{1c}'
                | '\u{1d}'
                | '\u{1e}'
                | '\u{85}'
                | '\u{2028}'
                | '\u{2029}'
        ) {
            result.push(&value[start..index]);
            start = index + c.len_utf8();
            if c == '\r'
                && let Some(&(next, '\n')) = positions.peek()
            {
                positions.next();
                start = next + 1;
            }
        }
    }
    if start < value.len() {
        result.push(&value[start..]);
    }
    result
}

/// Unicode 15.0 Digit property from the Python 3.12 reference standard library.
pub fn is_digit(c: char) -> bool {
    matches!(c as u32,
        0x30..=0x39 |
        0xb2..=0xb3 |
        0xb9..=0xb9 |
        0x660..=0x669 |
        0x6f0..=0x6f9 |
        0x7c0..=0x7c9 |
        0x966..=0x96f |
        0x9e6..=0x9ef |
        0xa66..=0xa6f |
        0xae6..=0xaef |
        0xb66..=0xb6f |
        0xbe6..=0xbef |
        0xc66..=0xc6f |
        0xce6..=0xcef |
        0xd66..=0xd6f |
        0xde6..=0xdef |
        0xe50..=0xe59 |
        0xed0..=0xed9 |
        0xf20..=0xf29 |
        0x1040..=0x1049 |
        0x1090..=0x1099 |
        0x1369..=0x1371 |
        0x17e0..=0x17e9 |
        0x1810..=0x1819 |
        0x1946..=0x194f |
        0x19d0..=0x19da |
        0x1a80..=0x1a89 |
        0x1a90..=0x1a99 |
        0x1b50..=0x1b59 |
        0x1bb0..=0x1bb9 |
        0x1c40..=0x1c49 |
        0x1c50..=0x1c59 |
        0x2070..=0x2070 |
        0x2074..=0x2079 |
        0x2080..=0x2089 |
        0x2460..=0x2468 |
        0x2474..=0x247c |
        0x2488..=0x2490 |
        0x24ea..=0x24ea |
        0x24f5..=0x24fd |
        0x24ff..=0x24ff |
        0x2776..=0x277e |
        0x2780..=0x2788 |
        0x278a..=0x2792 |
        0xa620..=0xa629 |
        0xa8d0..=0xa8d9 |
        0xa900..=0xa909 |
        0xa9d0..=0xa9d9 |
        0xa9f0..=0xa9f9 |
        0xaa50..=0xaa59 |
        0xabf0..=0xabf9 |
        0xff10..=0xff19 |
        0x104a0..=0x104a9 |
        0x10a40..=0x10a43 |
        0x10d30..=0x10d39 |
        0x10e60..=0x10e68 |
        0x11052..=0x1105a |
        0x11066..=0x1106f |
        0x110f0..=0x110f9 |
        0x11136..=0x1113f |
        0x111d0..=0x111d9 |
        0x112f0..=0x112f9 |
        0x11450..=0x11459 |
        0x114d0..=0x114d9 |
        0x11650..=0x11659 |
        0x116c0..=0x116c9 |
        0x11730..=0x11739 |
        0x118e0..=0x118e9 |
        0x11950..=0x11959 |
        0x11c50..=0x11c59 |
        0x11d50..=0x11d59 |
        0x11da0..=0x11da9 |
        0x11f50..=0x11f59 |
        0x16a60..=0x16a69 |
        0x16ac0..=0x16ac9 |
        0x16b50..=0x16b59 |
        0x1d7ce..=0x1d7ff |
        0x1e140..=0x1e149 |
        0x1e2f0..=0x1e2f9 |
        0x1e4f0..=0x1e4f9 |
        0x1e950..=0x1e959 |
        0x1f100..=0x1f10a |
        0x1fbf0..=0x1fbf9
    )
}

/// Unicode 15.0 Nd value, including non-ASCII decimal digits.
pub fn decimal_digit(c: char) -> Option<u8> {
    match c as u32 {
        0x30..=0x39 => Some(((c as u32 - 0x30) % 10) as u8),
        0x660..=0x669 => Some(((c as u32 - 0x660) % 10) as u8),
        0x6f0..=0x6f9 => Some(((c as u32 - 0x6f0) % 10) as u8),
        0x7c0..=0x7c9 => Some(((c as u32 - 0x7c0) % 10) as u8),
        0x966..=0x96f => Some(((c as u32 - 0x966) % 10) as u8),
        0x9e6..=0x9ef => Some(((c as u32 - 0x9e6) % 10) as u8),
        0xa66..=0xa6f => Some(((c as u32 - 0xa66) % 10) as u8),
        0xae6..=0xaef => Some(((c as u32 - 0xae6) % 10) as u8),
        0xb66..=0xb6f => Some(((c as u32 - 0xb66) % 10) as u8),
        0xbe6..=0xbef => Some(((c as u32 - 0xbe6) % 10) as u8),
        0xc66..=0xc6f => Some(((c as u32 - 0xc66) % 10) as u8),
        0xce6..=0xcef => Some(((c as u32 - 0xce6) % 10) as u8),
        0xd66..=0xd6f => Some(((c as u32 - 0xd66) % 10) as u8),
        0xde6..=0xdef => Some(((c as u32 - 0xde6) % 10) as u8),
        0xe50..=0xe59 => Some(((c as u32 - 0xe50) % 10) as u8),
        0xed0..=0xed9 => Some(((c as u32 - 0xed0) % 10) as u8),
        0xf20..=0xf29 => Some(((c as u32 - 0xf20) % 10) as u8),
        0x1040..=0x1049 => Some(((c as u32 - 0x1040) % 10) as u8),
        0x1090..=0x1099 => Some(((c as u32 - 0x1090) % 10) as u8),
        0x17e0..=0x17e9 => Some(((c as u32 - 0x17e0) % 10) as u8),
        0x1810..=0x1819 => Some(((c as u32 - 0x1810) % 10) as u8),
        0x1946..=0x194f => Some(((c as u32 - 0x1946) % 10) as u8),
        0x19d0..=0x19d9 => Some(((c as u32 - 0x19d0) % 10) as u8),
        0x1a80..=0x1a89 => Some(((c as u32 - 0x1a80) % 10) as u8),
        0x1a90..=0x1a99 => Some(((c as u32 - 0x1a90) % 10) as u8),
        0x1b50..=0x1b59 => Some(((c as u32 - 0x1b50) % 10) as u8),
        0x1bb0..=0x1bb9 => Some(((c as u32 - 0x1bb0) % 10) as u8),
        0x1c40..=0x1c49 => Some(((c as u32 - 0x1c40) % 10) as u8),
        0x1c50..=0x1c59 => Some(((c as u32 - 0x1c50) % 10) as u8),
        0xa620..=0xa629 => Some(((c as u32 - 0xa620) % 10) as u8),
        0xa8d0..=0xa8d9 => Some(((c as u32 - 0xa8d0) % 10) as u8),
        0xa900..=0xa909 => Some(((c as u32 - 0xa900) % 10) as u8),
        0xa9d0..=0xa9d9 => Some(((c as u32 - 0xa9d0) % 10) as u8),
        0xa9f0..=0xa9f9 => Some(((c as u32 - 0xa9f0) % 10) as u8),
        0xaa50..=0xaa59 => Some(((c as u32 - 0xaa50) % 10) as u8),
        0xabf0..=0xabf9 => Some(((c as u32 - 0xabf0) % 10) as u8),
        0xff10..=0xff19 => Some(((c as u32 - 0xff10) % 10) as u8),
        0x104a0..=0x104a9 => Some(((c as u32 - 0x104a0) % 10) as u8),
        0x10d30..=0x10d39 => Some(((c as u32 - 0x10d30) % 10) as u8),
        0x11066..=0x1106f => Some(((c as u32 - 0x11066) % 10) as u8),
        0x110f0..=0x110f9 => Some(((c as u32 - 0x110f0) % 10) as u8),
        0x11136..=0x1113f => Some(((c as u32 - 0x11136) % 10) as u8),
        0x111d0..=0x111d9 => Some(((c as u32 - 0x111d0) % 10) as u8),
        0x112f0..=0x112f9 => Some(((c as u32 - 0x112f0) % 10) as u8),
        0x11450..=0x11459 => Some(((c as u32 - 0x11450) % 10) as u8),
        0x114d0..=0x114d9 => Some(((c as u32 - 0x114d0) % 10) as u8),
        0x11650..=0x11659 => Some(((c as u32 - 0x11650) % 10) as u8),
        0x116c0..=0x116c9 => Some(((c as u32 - 0x116c0) % 10) as u8),
        0x11730..=0x11739 => Some(((c as u32 - 0x11730) % 10) as u8),
        0x118e0..=0x118e9 => Some(((c as u32 - 0x118e0) % 10) as u8),
        0x11950..=0x11959 => Some(((c as u32 - 0x11950) % 10) as u8),
        0x11c50..=0x11c59 => Some(((c as u32 - 0x11c50) % 10) as u8),
        0x11d50..=0x11d59 => Some(((c as u32 - 0x11d50) % 10) as u8),
        0x11da0..=0x11da9 => Some(((c as u32 - 0x11da0) % 10) as u8),
        0x11f50..=0x11f59 => Some(((c as u32 - 0x11f50) % 10) as u8),
        0x16a60..=0x16a69 => Some(((c as u32 - 0x16a60) % 10) as u8),
        0x16ac0..=0x16ac9 => Some(((c as u32 - 0x16ac0) % 10) as u8),
        0x16b50..=0x16b59 => Some(((c as u32 - 0x16b50) % 10) as u8),
        0x1d7ce..=0x1d7ff => Some(((c as u32 - 0x1d7ce) % 10) as u8),
        0x1e140..=0x1e149 => Some(((c as u32 - 0x1e140) % 10) as u8),
        0x1e2f0..=0x1e2f9 => Some(((c as u32 - 0x1e2f0) % 10) as u8),
        0x1e4f0..=0x1e4f9 => Some(((c as u32 - 0x1e4f0) % 10) as u8),
        0x1e950..=0x1e959 => Some(((c as u32 - 0x1e950) % 10) as u8),
        0x1fbf0..=0x1fbf9 => Some(((c as u32 - 0x1fbf0) % 10) as u8),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn matches_python_line_boundaries_and_c0_space() {
        assert_eq!(strip("\u{1c}Việt\u{1f}"), "Việt");
        assert_eq!(split_lines("a\r\nb\u{2028}c\u{85}"), vec!["a", "b", "c"]);
        assert!(split_lines("").is_empty());
        assert_eq!(split_lines("\n"), vec![""]);
    }
}
