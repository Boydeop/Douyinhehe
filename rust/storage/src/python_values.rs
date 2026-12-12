//! Python conversions used by existing project documents, without codec markers.
use crate::DataError;
use anyhow::Result;
use serde_json::Value;
use unicode_general_category::{GeneralCategory, get_general_category};

pub fn type_name(value: &Value) -> &'static str {
    match value {
        Value::Null => "NoneType",
        Value::Bool(_) => "bool",
        Value::Number(n) => {
            if n.is_f64() {
                "float"
            } else {
                "int"
            }
        }
        Value::String(_) => "str",
        Value::Array(_) => "list",
        Value::Object(_) => "dict",
    }
}
pub fn required<'a>(value: &'a Value, key: &str) -> Result<&'a Value> {
    let object = value.as_object().ok_or_else(|| DataError {
        kind: "TypeError",
        message: match value {
            Value::Array(_) => "list indices must be integers or slices, not str".into(),
            Value::String(_) => "string indices must be integers, not 'str'".into(),
            _ => format!("'{}' object is not subscriptable", type_name(value)),
        },
    })?;
    object.get(key).ok_or_else(|| {
        DataError {
            kind: "KeyError",
            message: format!("'{key}'"),
        }
        .into()
    })
}
pub fn truth(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(v) => *v,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(v) => !v.is_empty(),
        Value::Array(v) => !v.is_empty(),
        Value::Object(v) => !v.is_empty(),
    }
}

fn quote(value: &str) -> String {
    let delimiter = if value.contains('\'') && !value.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut output = String::from(delimiter);
    for c in value.chars() {
        match c {
            '\\' => output.push_str("\\\\"),
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            '\t' => output.push_str("\\t"),
            c if c == delimiter => {
                output.push('\\');
                output.push(c);
            }
            c => {
                let category = get_general_category(c);
                let nonprintable = matches!(
                    category,
                    GeneralCategory::Control
                        | GeneralCategory::Format
                        | GeneralCategory::LineSeparator
                        | GeneralCategory::ParagraphSeparator
                        | GeneralCategory::PrivateUse
                        | GeneralCategory::Surrogate
                        | GeneralCategory::Unassigned
                ) || category == GeneralCategory::SpaceSeparator && c != ' ';
                if nonprintable {
                    let code = u32::from(c);
                    if code < 256 {
                        output.push_str(&format!("\\x{code:02x}"));
                    } else if code <= 0xffff {
                        output.push_str(&format!("\\u{code:04x}"));
                    } else {
                        output.push_str(&format!("\\U{code:08x}"));
                    }
                } else {
                    output.push(c);
                }
            }
        }
    }
    output.push(delimiter);
    output
}

pub fn representation(value: &Value) -> Result<String> {
    Ok(match value {
        Value::Null => "None".into(),
        Value::Bool(v) => {
            if *v {
                "True".into()
            } else {
                "False".into()
            }
        }
        Value::String(v) => quote(v),
        Value::Number(_) => crate::canonical_json(value)?,
        Value::Array(values) => format!(
            "[{}]",
            values
                .iter()
                .map(representation)
                .collect::<Result<Vec<_>>>()?
                .join(", ")
        ),
        Value::Object(values) => format!(
            "{{{}}}",
            values
                .iter()
                .map(|(key, value)| Ok(format!("{}: {}", quote(key), representation(value)?)))
                .collect::<Result<Vec<_>>>()?
                .join(", ")
        ),
    })
}

pub fn string(value: &Value) -> Result<String> {
    if let Value::String(value) = value {
        Ok(value.clone())
    } else {
        representation(value)
    }
}

pub fn float(value: &Value) -> Result<f64> {
    match value {
        Value::Bool(value) => Ok(f64::from(u8::from(*value))),
        Value::Number(value) => {
            let text = value.to_string();
            let number = text.parse::<f64>().map_err(|_| DataError {
                kind: "OverflowError",
                message: "int too large to convert to float".into(),
            })?;
            if !text.contains(['.', 'e', 'E']) && !number.is_finite() {
                return Err(DataError {
                    kind: "OverflowError",
                    message: "int too large to convert to float".into(),
                }
                .into());
            }
            Ok(number)
        }
        Value::String(text) => {
            let failure = || {
                DataError::value(format!(
                    "could not convert string to float: {}",
                    quote(text)
                ))
            };
            let digits: Vec<char> = text
                .trim()
                .chars()
                .map(|c| {
                    douyin_domain::text::decimal_digit(c)
                        .map(|n| char::from(b'0' + n))
                        .unwrap_or(c)
                })
                .collect();
            let mut normalized = String::new();
            for (i, c) in digits.iter().copied().enumerate() {
                if c == '_' {
                    if i == 0
                        || !digits[i - 1].is_ascii_digit()
                        || !digits.get(i + 1).is_some_and(char::is_ascii_digit)
                    {
                        return Err(failure().into());
                    }
                } else {
                    normalized.push(c);
                }
            }
            normalized.parse::<f64>().map_err(|_| failure().into())
        }
        value => Err(DataError {
            kind: "TypeError",
            message: format!(
                "float() argument must be a string or a real number, not '{}'",
                type_name(value)
            ),
        }
        .into()),
    }
}

pub fn integer(value: &Value) -> Result<num_bigint::BigInt> {
    use num_bigint::BigInt;
    match value {
        Value::Bool(value) => Ok(BigInt::from(u8::from(*value))),
        Value::Number(value) => {
            let text = value.to_string();
            if !text.contains(['.', 'e', 'E']) {
                return Ok(text.parse()?);
            }
            let number: f64 = text.parse()?;
            if number.is_infinite() {
                return Err(DataError {
                    kind: "OverflowError",
                    message: "cannot convert float infinity to integer".into(),
                }
                .into());
            }
            if number.is_nan() {
                return Err(DataError::value("cannot convert float NaN to integer").into());
            }
            Ok(format!("{:.0}", number.trunc()).parse()?)
        }
        Value::String(value) => {
            let failure = || {
                DataError::value(format!(
                    "invalid literal for int() with base 10: {}",
                    quote(value)
                ))
            };
            let digits: Vec<char> = value
                .trim()
                .chars()
                .map(|c| {
                    douyin_domain::text::decimal_digit(c)
                        .map(|n| char::from(b'0' + n))
                        .unwrap_or(c)
                })
                .collect();
            let mut normalized = String::new();
            for (i, c) in digits.iter().copied().enumerate() {
                if c == '_' {
                    if i == 0
                        || !digits[i - 1].is_ascii_digit()
                        || !digits.get(i + 1).is_some_and(char::is_ascii_digit)
                    {
                        return Err(failure().into());
                    }
                } else {
                    normalized.push(c);
                }
            }
            normalized.parse::<BigInt>().map_err(|_| failure().into())
        }
        value => Err(DataError {
            kind: "TypeError",
            message: format!(
                "int() argument must be a string, a bytes-like object or a real number, not '{}'",
                type_name(value)
            ),
        }
        .into()),
    }
}
