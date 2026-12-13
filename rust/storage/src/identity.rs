//! Existing identities use Python json.dumps(sort_keys=True, ensure_ascii=False).
use anyhow::{Result, bail};
use serde_json::Value;
use sha2::{Digest, Sha256};

/// Python's default separators, Unicode and f64 repr, with recursively sorted keys.
pub fn canonical_json(value: &Value) -> Result<String> {
    json_dumps(value, true)
}

/// Existing JSON persistence uses the default Python separators; identity uses
/// sorted keys while manifest cell serialization preserves insertion order.
pub fn json_dumps(value: &Value, sort_keys: bool) -> Result<String> {
    fn emit(value: &Value, out: &mut String, sort_keys: bool) -> Result<()> {
        match value {
            Value::Null => out.push_str("null"),
            Value::Bool(v) => out.push_str(if *v { "true" } else { "false" }),
            Value::String(v) => out.push_str(&serde_json::to_string(v)?),
            Value::Number(v) => {
                if v.is_f64() {
                    let Some(number) = v.as_f64() else {
                        bail!("Invalid floating number")
                    };
                    if !number.is_finite() {
                        bail!("Non-finite JSON identity")
                    }
                    // Rust Debug and CPython repr both choose shortest roundtrip digits.
                    // Python always signs/pads decimal exponents.
                    let text = format!("{number:?}");
                    if let Some((mantissa, exponent)) = text.split_once('e') {
                        let exponent: i32 = exponent.parse()?;
                        out.push_str(mantissa);
                        out.push('e');
                        out.push(if exponent < 0 { '-' } else { '+' });
                        out.push_str(&format!("{:02}", exponent.unsigned_abs()));
                    } else {
                        out.push_str(&text);
                    }
                } else {
                    out.push_str(&v.to_string());
                }
            }
            Value::Array(values) => {
                out.push('[');
                for (i, v) in values.iter().enumerate() {
                    if i != 0 {
                        out.push_str(", ");
                    }
                    emit(v, out, sort_keys)?;
                }
                out.push(']');
            }
            Value::Object(values) => {
                out.push('{');
                let mut keys: Vec<_> = values.keys().collect();
                if sort_keys {
                    keys.sort();
                }
                for (i, key) in keys.into_iter().enumerate() {
                    if i != 0 {
                        out.push_str(", ");
                    }
                    out.push_str(&serde_json::to_string(key)?);
                    out.push_str(": ");
                    emit(&values[key], out, sort_keys)?;
                }
                out.push('}');
            }
        }
        Ok(())
    }
    let mut out = String::new();
    emit(value, &mut out, sort_keys)?;
    Ok(out)
}

pub fn canonical_sha256(value: &Value) -> Result<String> {
    Ok(format!(
        "{:x}",
        Sha256::digest(canonical_json(value)?.as_bytes())
    ))
}

/// Python dictionary equality considers integral floats and bools equal to ints.
/// Compare a float's exact binary rational to arbitrary integers, avoiding a
/// lossy `as_f64()` comparison which would alias neighbors beyond 2^53.
pub fn python_value_equal(a: &Value, b: &Value) -> bool {
    use num_bigint::BigInt;
    fn integer(v: &Value) -> Option<BigInt> {
        match v {
            Value::Bool(v) => Some(BigInt::from(u8::from(*v))),
            Value::Number(v) if !v.is_f64() => v.to_string().parse().ok(),
            _ => None,
        }
    }
    fn float_equals_integer(float: f64, integer: &BigInt) -> bool {
        if !float.is_finite() || float.fract() != 0.0 {
            return false;
        }
        let bits = float.to_bits();
        let exponent = ((bits >> 52) & 0x7ff) as i32 - 1023 - 52;
        let mut mantissa = BigInt::from((bits & ((1_u64 << 52) - 1)) | (1_u64 << 52));
        if exponent >= 0 {
            mantissa <<= exponent as usize;
        } else {
            mantissa >>= (-exponent) as usize;
        }
        if bits >> 63 != 0 {
            mantissa = -mantissa;
        }
        &mantissa == integer
    }
    match (a, b) {
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| python_value_equal(a, b))
        }
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len()
                && a.iter()
                    .all(|(key, a)| b.get(key).is_some_and(|b| python_value_equal(a, b)))
        }
        _ => {
            if let (Value::Number(a), Value::Number(b)) = (a, b)
                && a.is_f64()
                && b.is_f64()
            {
                return a.as_f64() == b.as_f64();
            }
            match (integer(a), integer(b)) {
                (Some(a), Some(b)) => return a == b,
                (Some(a), None) => return b.as_f64().is_some_and(|b| float_equals_integer(b, &a)),
                (None, Some(b)) => return a.as_f64().is_some_and(|a| float_equals_integer(a, &b)),
                _ => {}
            }
            a == b
        }
    }
}
