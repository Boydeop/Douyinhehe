//! Python numeric compatibility shared by metrics and other domain rules.
use crate::{DomainError, Result};
use num_bigint::BigInt;
use num_rational::BigRational;
use num_traits::{ToPrimitive, Zero};
use serde_json::{Value, json};
use std::cmp::Ordering;
use std::str::FromStr;

#[derive(Debug, Clone)]
pub enum PythonNumber {
    Integer(BigInt),
    Float(f64),
}

impl PythonNumber {
    pub fn from_value(value: &Value) -> Option<Self> {
        match value {
            Value::Bool(v) => Some(Self::Integer(BigInt::from(u8::from(*v)))),
            Value::Number(v) => {
                let text = v.to_string();
                if !text.contains(['.', 'e', 'E']) {
                    BigInt::from_str(&text).ok().map(Self::Integer)
                } else {
                    v.as_f64().map(Self::Float)
                }
            }
            Value::Object(v) if v.len() == 1 => {
                if let Some(raw) = v.get("$int").and_then(Value::as_str) {
                    return BigInt::from_str(raw).ok().map(Self::Integer);
                }
                match v.get("$num").and_then(Value::as_str) {
                    Some("NaN") => Some(Self::Float(f64::NAN)),
                    Some("Infinity") => Some(Self::Float(f64::INFINITY)),
                    Some("-Infinity") => Some(Self::Float(f64::NEG_INFINITY)),
                    Some("-0") => Some(Self::Float(-0.0)),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    pub fn as_float(&self) -> Result<f64> {
        match self {
            Self::Float(v) => Ok(*v),
            Self::Integer(v) => v.to_f64().filter(|v| v.is_finite()).ok_or_else(|| {
                DomainError::new("OverflowError", "int too large to convert to float")
            }),
        }
    }

    pub fn is_zero(&self) -> bool {
        match self {
            Self::Integer(v) => v.is_zero(),
            Self::Float(v) => *v == 0.0,
        }
    }

    pub fn multiplied_by_integer(&self, multiplier: i64) -> Self {
        match self {
            Self::Integer(v) => Self::Integer(v * multiplier),
            Self::Float(v) => Self::Float(v * multiplier as f64),
        }
    }

    pub fn true_divide(&self, divisor: &Self) -> Result<f64> {
        if divisor.is_zero() {
            let message = if matches!((self, divisor), (Self::Integer(_), Self::Integer(_))) {
                "division by zero"
            } else {
                "float division by zero"
            };
            return Err(DomainError::new("ZeroDivisionError", message));
        }
        match (self, divisor) {
            (Self::Integer(a), Self::Integer(b)) => BigRational::new(a.clone(), b.clone())
                .to_f64()
                .filter(|v| v.is_finite())
                .ok_or_else(|| {
                    DomainError::new(
                        "OverflowError",
                        "integer division result too large for a float",
                    )
                }),
            _ => Ok(self.as_float()? / divisor.as_float()?),
        }
    }

    pub fn compare(&self, other: &Self) -> Option<Ordering> {
        match (self, other) {
            (Self::Integer(a), Self::Integer(b)) => Some(a.cmp(b)),
            (Self::Float(a), Self::Float(b)) => a.partial_cmp(b),
            (Self::Float(a), _) if a.is_nan() => None,
            (_, Self::Float(b)) if b.is_nan() => None,
            (Self::Float(a), _) if a.is_infinite() => Some(if a.is_sign_positive() {
                Ordering::Greater
            } else {
                Ordering::Less
            }),
            (_, Self::Float(b)) if b.is_infinite() => Some(if b.is_sign_positive() {
                Ordering::Less
            } else {
                Ordering::Greater
            }),
            (Self::Integer(a), Self::Float(b)) => {
                BigRational::from_float(*b).map(|b| BigRational::from(a.clone()).cmp(&b))
            }
            (Self::Float(a), Self::Integer(b)) => {
                BigRational::from_float(*a).map(|a| a.cmp(&BigRational::from(b.clone())))
            }
        }
    }
}

pub fn python_type(value: &Value) -> &'static str {
    match value {
        Value::Null => "NoneType",
        Value::Bool(_) => "bool",
        Value::Number(n)
            if PythonNumber::from_value(value)
                .is_some_and(|n| matches!(n, PythonNumber::Integer(_))) =>
        {
            let _ = n;
            "int"
        }
        Value::Number(_) => "float",
        Value::String(_) => "str",
        Value::Array(_) => "list",
        Value::Object(v) if v.len() == 1 && v.contains_key("$int") => "int",
        Value::Object(v) if v.len() == 1 && v.contains_key("$num") => "float",
        Value::Object(v) if v.len() == 1 && v.contains_key("$tuple") => "tuple",
        Value::Object(v) if v.len() == 1 && v.contains_key("$set") => "set",
        Value::Object(v) if v.len() == 1 && v.contains_key("$bytes") => "bytes",
        Value::Object(v)
            if v.len() == 1 && (v.contains_key("$utf16") || v.contains_key("$codepoints")) =>
        {
            "str"
        }
        Value::Object(v) if v.len() == 1 && v.contains_key("$path") => {
            if cfg!(windows) {
                "WindowsPath"
            } else {
                "PosixPath"
            }
        }
        Value::Object(_) => "dict",
    }
}

/// Plain application JSON is not the Python wire format. Escape dictionaries so
/// user data such as {"$num":"NaN"} cannot turn into a number accidentally.
pub fn json_to_python_transport(value: &Value) -> Value {
    match value {
        Value::Number(number)
            if !number.is_i64()
                && !number.is_u64()
                && BigInt::from_str(&number.to_string()).is_ok() =>
        {
            json!({"$int":number.to_string()})
        }
        Value::Object(map) => {
            json!({"$dict":map.iter().map(|(key,value)| json!([key,json_to_python_transport(value)])).collect::<Vec<_>>()})
        }
        Value::Array(values) => Value::Array(values.iter().map(json_to_python_transport).collect()),
        value => value.clone(),
    }
}

pub fn compare_values(a: &Value, b: &Value, operator: &str) -> Result<Option<Ordering>> {
    match (PythonNumber::from_value(a), PythonNumber::from_value(b)) {
        (Some(a), Some(b)) => Ok(a.compare(&b)),
        _ => match (a, b) {
            (Value::String(a), Value::String(b)) => Ok(Some(a.cmp(b))),
            _ if python_type(a) == python_type(b)
                && ["list", "tuple", "bytes", "set"].contains(&python_type(a)) =>
            {
                let left = sequence_items(a);
                let right = sequence_items(b);
                if let (Some(left), Some(right)) = (left, right) {
                    if python_type(a) == "set" {
                        let subset = left
                            .iter()
                            .all(|value| right.iter().any(|other| python_equal(value, other)));
                        let superset = right
                            .iter()
                            .all(|value| left.iter().any(|other| python_equal(value, other)));
                        return Ok(match (subset, superset) {
                            (true, true) => Some(Ordering::Equal),
                            (true, false) => Some(Ordering::Less),
                            (false, true) => Some(Ordering::Greater),
                            _ => None,
                        });
                    }
                    for (left, right) in left.iter().zip(right.iter()) {
                        if !python_equal(left, right) {
                            return compare_values(left, right, operator);
                        }
                    }
                    return Ok(Some(left.len().cmp(&right.len())));
                }
                Err(comparison_error(a, b, operator))
            }
            _ => Err(DomainError::new(
                "TypeError",
                format!(
                    "'{operator}' not supported between instances of '{}' and '{}'",
                    python_type(a),
                    python_type(b)
                ),
            )),
        },
    }
}

fn comparison_error(a: &Value, b: &Value, operator: &str) -> DomainError {
    DomainError::new(
        "TypeError",
        format!(
            "'{operator}' not supported between instances of '{}' and '{}'",
            python_type(a),
            python_type(b)
        ),
    )
}

fn sequence_items(value: &Value) -> Option<&Vec<Value>> {
    if let Some(values) = value.as_array() {
        return Some(values);
    }
    for marker in ["$tuple", "$bytes", "$set"] {
        if let Some(values) = value.get(marker).and_then(Value::as_array) {
            return Some(values);
        }
    }
    None
}

fn python_equal(a: &Value, b: &Value) -> bool {
    if let (Some(a), Some(b)) = (PythonNumber::from_value(a), PythonNumber::from_value(b)) {
        return a.compare(&b) == Some(Ordering::Equal);
    }
    if python_type(a) != python_type(b) {
        return false;
    }
    if python_type(a) == "dict"
        && let (Some(a), Some(b)) = (mapping_items(a), mapping_items(b))
    {
        return a.len() == b.len()
            && a.iter().all(|(key, value)| {
                b.iter().any(|(other_key, other_value)| {
                    python_equal(key, other_key) && python_equal(value, other_value)
                })
            });
    }
    let sets = python_type(a) == "set";
    if let (Some(a), Some(b)) = (sequence_items(a), sequence_items(b)) {
        return a.len() == b.len()
            && if sets {
                a.iter()
                    .all(|value| b.iter().any(|other| python_equal(value, other)))
            } else {
                a.iter().zip(b).all(|(a, b)| python_equal(a, b))
            };
    }
    a == b
}

fn mapping_items(value: &Value) -> Option<Vec<(std::borrow::Cow<'_, Value>, &Value)>> {
    let map = value.as_object()?;
    if map.len() == 1
        && let Some(pairs) = map.get("$dict").and_then(Value::as_array)
    {
        return pairs
            .iter()
            .map(|pair| {
                let pair = pair.as_array()?;
                if pair.len() != 2 {
                    return None;
                }
                Some((std::borrow::Cow::Borrowed(&pair[0]), &pair[1]))
            })
            .collect();
    }
    Some(
        map.iter()
            .map(|(key, value)| {
                (
                    std::borrow::Cow::Owned(Value::String(key.to_owned())),
                    value,
                )
            })
            .collect(),
    )
}

/// CPython's round(x, n) rounds the exact binary float at decimal precision.
/// Rust's fixed-precision formatter uses ties-to-even on that binary value too;
/// multiplying by 10^n before rounding would change cases such as 2.675.
pub fn round_float(value: f64, places: usize) -> Result<f64> {
    if !value.is_finite() {
        return Ok(value);
    }
    format!("{value:.places$}")
        .parse()
        .map_err(|error| DomainError::new("ValueError", format!("cannot round float: {error}")))
}

pub fn float_value(value: f64) -> Value {
    if value.is_nan() {
        json!({"$num":"NaN"})
    } else if value.is_infinite() {
        json!({"$num": if value.is_sign_positive() {"Infinity"} else {"-Infinity"}})
    } else if value == 0.0 && value.is_sign_negative() {
        json!({"$num":"-0"})
    } else {
        json!(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn decimal_rounding_does_not_introduce_a_second_binary_round() -> Result<()> {
        assert_eq!(round_float(2.675, 2)?, 2.67);
        assert_eq!(round_float(2.685, 2)?, 2.69);
        assert_eq!(round_float(0.005, 2)?, 0.01);
        Ok(())
    }
    #[test]
    fn unbounded_integer_ratio_and_float_comparison() -> Result<()> {
        let big = PythonNumber::Integer(BigInt::from(1) << 2000);
        assert_eq!(big.true_divide(&big)?, 1.0);
        assert!(big.as_float().is_err());
        assert_eq!(
            PythonNumber::Integer(BigInt::from(9007199254740993u64))
                .compare(&PythonNumber::Float(9007199254740992.0)),
            Some(Ordering::Greater)
        );
        Ok(())
    }
}
