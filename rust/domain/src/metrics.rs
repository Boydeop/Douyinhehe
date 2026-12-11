//! Manual affiliate metrics, preserving the Python dataclass's arithmetic.
use crate::numbers::{
    PythonNumber, compare_values, float_value, json_to_python_transport, python_type, round_float,
};
use crate::{DomainError, Result};
use serde_json::{Map, Value, json};
use std::borrow::Cow;
use std::cmp::Ordering;

const FIELDS: [&str; 4] = ["views", "clicks", "orders", "commission"];

fn constructor(value: &Value) -> Result<Cow<'_, Map<String, Value>>> {
    let fields = if let Some(pairs) = value
        .get("$dict")
        .and_then(Value::as_array)
        .filter(|_| value.as_object().is_some_and(|map| map.len() == 1))
    {
        let mut map = Map::new();
        for pair in pairs {
            let Some(parts) = pair.as_array().filter(|parts| parts.len() == 2) else {
                return Err(DomainError::new("TypeError", "keywords must be strings"));
            };
            let Some(key) = parts[0].as_str() else {
                return Err(DomainError::new("TypeError", "keywords must be strings"));
            };
            map.insert(key.to_owned(), parts[1].clone());
        }
        Cow::Owned(map)
    } else if let Some(fields) = value.as_object().filter(|_| python_type(value) == "dict") {
        Cow::Borrowed(fields)
    } else {
        return Err(DomainError::new(
            "TypeError",
            format!(
                "douyinhehe.affiliate.Metrics() argument after ** must be a mapping, not {}",
                python_type(value)
            ),
        ));
    };
    for key in fields.keys() {
        if !FIELDS.contains(&key.as_str()) {
            return Err(DomainError::new(
                "TypeError",
                format!("Metrics.__init__() got an unexpected keyword argument '{key}'"),
            ));
        }
    }
    let missing: Vec<_> = FIELDS
        .iter()
        .filter(|field| !fields.contains_key(**field))
        .map(|field| format!("'{field}'"))
        .collect();
    if !missing.is_empty() {
        let names = match missing.len() {
            1 => missing[0].clone(),
            2 => missing.join(" and "),
            _ => format!(
                "{}, and {}",
                missing[..missing.len() - 1].join(", "),
                missing[missing.len() - 1]
            ),
        };
        return Err(DomainError::new(
            "TypeError",
            format!(
                "Metrics.__init__() missing {} required positional argument{}: {names}",
                missing.len(),
                if missing.len() == 1 { "" } else { "s" }
            ),
        ));
    }
    Ok(fields)
}

/// Plain JSON API for the native app. Objects are always real dictionaries;
/// reserved marker names have no magical meaning in application data.
pub fn as_dict(value: &Value) -> Result<Value> {
    let mut result = from_python_transport(&json_to_python_transport(value))?;
    if let (Some(original), Some(output)) = (value.as_object(), result.as_object_mut()) {
        for field in FIELDS {
            if let Some(value) = original.get(field) {
                output.insert(field.to_owned(), value.clone());
            }
        }
    }
    Ok(result)
}

/// Explicit temporary Python recording transport, including BigInt/NaN markers.
pub fn from_python_transport(value: &Value) -> Result<Value> {
    let fields = constructor(value)?;
    let commission = PythonNumber::from_value(&fields["commission"]).ok_or_else(|| {
        DomainError::new(
            "TypeError",
            format!(
                "must be real number, not {}",
                python_type(&fields["commission"])
            ),
        )
    })?;
    if !commission.as_float()?.is_finite() {
        return Err(DomainError::value("Thống kê affiliate không hợp lệ."));
    }
    let mut minimum = &fields["views"];
    for field in &FIELDS[1..] {
        if compare_values(&fields[*field], minimum, "<")? == Some(Ordering::Less) {
            minimum = &fields[*field];
        }
    }
    if compare_values(minimum, &json!(0), "<")? == Some(Ordering::Less)
        || compare_values(&fields["orders"], &fields["clicks"], ">")? == Some(Ordering::Greater)
    {
        return Err(DomainError::value("Thống kê affiliate không hợp lệ."));
    }
    let number = |field: &str| {
        PythonNumber::from_value(&fields[field]).ok_or_else(|| {
            DomainError::new(
                "TypeError",
                format!("unsupported numeric value for {field}"),
            )
        })
    };
    let views = number("views")?;
    let clicks = number("clicks")?;
    let orders = number("orders")?;
    let ratio = |numerator: PythonNumber, denominator: &PythonNumber| -> Result<Value> {
        if denominator.is_zero() {
            return Ok(json!(0));
        }
        Ok(float_value(round_float(
            numerator.true_divide(denominator)?,
            2,
        )?))
    };
    let mut result = Map::new();
    for field in FIELDS {
        result.insert(field.to_string(), fields[field].clone());
    }
    result.insert(
        "ctr_percent".into(),
        ratio(clicks.multiplied_by_integer(100), &views)?,
    );
    result.insert(
        "conversion_percent".into(),
        ratio(orders.multiplied_by_integer(100), &clicks)?,
    );
    result.insert(
        "revenue_per_1000_views".into(),
        ratio(commission.multiplied_by_integer(1000), &views)?,
    );
    Ok(Value::Object(result))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserves_bools_zero_and_rejects_extra_keys() -> Result<()> {
        let report =
            as_dict(&json!({"views":true,"clicks":false,"orders":false,"commission":false}))?;
        assert_eq!(report["views"], json!(true));
        assert_eq!(report["conversion_percent"], json!(0));
        assert_eq!(as_dict(&json!({})).err().map(|e| e.message),Some("Metrics.__init__() missing 4 required positional arguments: 'views', 'clicks', 'orders', and 'commission'".into()));
        Ok(())
    }
    #[test]
    fn validates_non_finite_before_other_fields() {
        let error = from_python_transport(
            &json!({"views":"wrong","clicks":0,"orders":0,"commission":{"$num":"NaN"}}),
        )
        .err();
        assert_eq!(error.map(|e| e.kind), Some("ValueError".into()));
    }

    #[test]
    fn literal_markers_in_native_json_remain_dictionaries() {
        let result = as_dict(&json!({"views":1,"clicks":1,"orders":0,"commission":{"$int":"1"}}));
        assert_eq!(
            result.err().map(|e| e.to_string()),
            Some("TypeError: must be real number, not dict".into())
        );
        let result = as_dict(&json!({"$tuple":[]}));
        assert_eq!(
            result.err().map(|e| e.to_string()),
            Some(
                "TypeError: Metrics.__init__() got an unexpected keyword argument '$tuple'".into()
            )
        );
    }

    #[test]
    fn non_string_constructor_keys_and_bytes_retain_type_errors() {
        assert_eq!(
            from_python_transport(&json!({"$dict":[[1,1]]}))
                .err()
                .map(|e| e.message),
            Some("keywords must be strings".into())
        );
        let value = json!({"views":1,"clicks":1,"orders":0,"commission":{"$bytes":[]}});
        assert_eq!(
            from_python_transport(&value).err().map(|e| e.message),
            Some("must be real number, not bytes".into())
        );
    }

    #[test]
    fn compares_same_typed_containers_before_commission_like_python_min() {
        for value in [
            json!([]),
            json!({"$tuple":[]}),
            json!({"$set":[]}),
            json!({"$bytes":[97]}),
        ] {
            let input = json!({"views":value,"clicks":value,"orders":value,"commission":1.0});
            let kind = python_type(&value);
            assert_eq!(
                from_python_transport(&input).err().map(|e| e.message),
                Some(format!(
                    "'<' not supported between instances of 'float' and '{kind}'"
                ))
            );
        }
    }
}
