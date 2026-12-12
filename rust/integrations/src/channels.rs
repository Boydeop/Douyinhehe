//! UI-independent schema form state. No provider settings are guessed.
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::HashSet;

pub fn field_label(name: &str) -> &str {
    match name {
        "title" => "Tiêu đề",
        "type" => "Chế độ",
        "privacy_level" => "Quyền riêng tư",
        "post_type" => "Loại bài",
        "duet" => "Cho phép Duet",
        "stitch" => "Cho phép Stitch",
        "comment" => "Cho phép bình luận",
        "made_with_ai" => "Nội dung AI",
        "video_made_with_ai" => "Video AI",
        "selfDeclaredMadeForKids" => "Dành cho trẻ em",
        other => other,
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum FieldKind {
    Enum,
    Boolean,
    Integer,
    Number,
    Json,
    String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SettingField {
    pub name: String,
    pub label: String,
    pub kind: FieldKind,
    pub required: bool,
    pub definition: Value,
    pub initial: Value,
}
pub fn setting_fields(schema: &Value) -> Vec<SettingField> {
    let required: HashSet<&str> = schema
        .get("required")
        .and_then(Value::as_array)
        .map(|v| v.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    schema
        .get("properties")
        .and_then(Value::as_object)
        .map(|properties| {
            properties
                .iter()
                .filter(|(name, _)| name.as_str() != "__type")
                .map(|(name, definition)| {
                    let raw = definition.get("type");
                    let kind = raw
                        .and_then(Value::as_str)
                        .or_else(|| {
                            raw.and_then(Value::as_array).and_then(|a| {
                                a.iter().filter_map(Value::as_str).find(|v| *v != "null")
                            })
                        })
                        .unwrap_or("string");
                    let enumeration = definition
                        .get("enum")
                        .and_then(Value::as_array)
                        .is_some_and(|v| !v.is_empty());
                    let field_kind = if enumeration {
                        FieldKind::Enum
                    } else {
                        match kind {
                            "boolean" => FieldKind::Boolean,
                            "integer" => FieldKind::Integer,
                            "number" => FieldKind::Number,
                            "array" | "object" => FieldKind::Json,
                            _ if definition.get("$ref").is_some() => FieldKind::Json,
                            _ => FieldKind::String,
                        }
                    };
                    let initial = match field_kind {
                        FieldKind::Enum => Value::Null,
                        FieldKind::Boolean => json!(false),
                        FieldKind::Integer | FieldKind::Number => {
                            let low = definition
                                .get("minimum")
                                .and_then(Value::as_f64)
                                .unwrap_or(-1e9);
                            let high = definition
                                .get("maximum")
                                .and_then(Value::as_f64)
                                .unwrap_or(1e9);
                            let value = 0f64.max(low).min(high.max(low));
                            if field_kind == FieldKind::Integer {
                                json!(value.round() as i64)
                            } else {
                                json!(value)
                            }
                        }
                        _ => json!(""),
                    };
                    let label = if field_label(name) != name {
                        field_label(name).to_owned()
                    } else {
                        definition
                            .get("title")
                            .and_then(Value::as_str)
                            .unwrap_or(name)
                            .to_owned()
                    };
                    SettingField {
                        name: name.clone(),
                        label,
                        kind: field_kind,
                        required: required.contains(name.as_str()),
                        definition: definition.clone(),
                        initial,
                    }
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn form_values(
    fields: &[SettingField],
    values: &Map<String, Value>,
    enabled: &HashSet<String>,
    schema_error: &str,
) -> Result<Value> {
    if !schema_error.is_empty() {
        return Err(Error::validation(format!(
            "{schema_error} Có thể nhập cấu hình đã xác minh trong phần nâng cao."
        )));
    }
    let mut output = Map::new();
    for field in fields {
        if !field.required && !enabled.contains(&field.name) {
            continue;
        }
        let raw_input = values.get(&field.name).unwrap_or(&field.initial);
        let input_value = normalize_control_value(field, raw_input)?;
        let input = &input_value;
        let value = match field.kind {
            FieldKind::Enum => {
                if input.is_null() {
                    return Err(Error::validation(format!(
                        "Hãy chọn giá trị cho {}.",
                        field_label(&field.name)
                    )));
                }
                input.clone()
            }
            FieldKind::Boolean => json!(input.as_bool().unwrap_or(false)),
            FieldKind::Integer => {
                if let Some(i) = input.as_i64() {
                    json!(i)
                } else if let Some(f) = input.as_f64() {
                    json!(f as i64)
                } else {
                    return Err(Error::validation("Giá trị số nguyên không hợp lệ."));
                }
            }
            FieldKind::Number => {
                if !input.is_number() {
                    return Err(Error::validation("Giá trị số không hợp lệ."));
                }
                input.clone()
            }
            FieldKind::Json => {
                if let Some(text) = input.as_str() {
                    serde_json::from_str(text)?
                } else {
                    input.clone()
                }
            }
            FieldKind::String => {
                let text = input
                    .as_str()
                    .unwrap_or("")
                    .trim_matches(douyin_domain::text::is_python_whitespace);
                let min = field
                    .definition
                    .get("minLength")
                    .and_then(Value::as_u64)
                    .unwrap_or(0)
                    .max(1) as usize;
                if text.chars().count() < min {
                    return Err(Error::validation(format!(
                        "Cần điền {}.",
                        field_label(&field.name)
                    )));
                }
                json!(text)
            }
        };
        output.insert(field.name.clone(), value);
    }
    Ok(Value::Object(output))
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ChannelSelection {
    pub selected: bool,
    pub enabled: HashSet<String>,
    pub values: Map<String, Value>,
}
pub fn selected_channels(
    channels: &[Value],
    selections: &[ChannelSelection],
) -> Result<Vec<Value>> {
    let mut output = Vec::new();
    for (channel, selection) in channels.iter().zip(selections) {
        if !selection.selected {
            continue;
        }
        let provider = channel
            .get("identifier")
            .filter(|v| super::postiz::json_truthy(v))
            .or_else(|| {
                channel
                    .get("provider")
                    .filter(|v| super::postiz::json_truthy(v))
            })
            .or_else(|| channel.get("type"))
            .cloned()
            .unwrap_or(json!(""));
        let schema = channel.get("schema").cloned().unwrap_or(json!({}));
        let fields = setting_fields(&schema);
        let values = form_values(
            &fields,
            &selection.values,
            &selection.enabled,
            channel
                .get("schema_error")
                .and_then(Value::as_str)
                .unwrap_or(""),
        )?;
        let mut settings = Map::new();
        settings.insert("__type".to_owned(), provider.clone());
        if let Some(values) = values.as_object() {
            settings.extend(values.clone());
        }
        output.push(json!({"id":channel.get("id").cloned().ok_or_else(||Error::validation("Thiếu integration id hoặc provider."))?,"provider":provider,"settings":settings}));
    }
    if output.is_empty() {
        return Err(Error::validation("Hãy chọn ít nhất một kênh."));
    }
    Ok(output)
}

/// Mirror the value constraints enforced by the original Qt controls. Views
/// should call this while editing too, so the user sees the value that is sent.
pub fn normalize_control_value(field: &SettingField, input: &Value) -> Result<Value> {
    Ok(match field.kind {
        FieldKind::Enum => {
            if field
                .definition
                .get("enum")
                .and_then(Value::as_array)
                .is_some_and(|rows| rows.contains(input))
            {
                input.clone()
            } else {
                Value::Null
            }
        }
        FieldKind::Boolean => match input {
            Value::Bool(value) => json!(value),
            Value::Number(value) => json!(value.as_f64() != Some(0.0)),
            _ => return Err(Error::validation("Giá trị boolean không hợp lệ.")),
        },
        FieldKind::Integer | FieldKind::Number => {
            let number = input
                .as_f64()
                .ok_or_else(|| Error::validation("Giá trị số không hợp lệ."))?;
            let low = field
                .definition
                .get("minimum")
                .and_then(Value::as_f64)
                .unwrap_or(-1e9);
            let high = field
                .definition
                .get("maximum")
                .and_then(Value::as_f64)
                .unwrap_or(1e9)
                .max(low);
            let scale = if field.kind == FieldKind::Integer {
                1.0
            } else {
                1000.0
            };
            let number = (number.clamp(low, high) * scale).round() / scale;
            if field.kind == FieldKind::Integer {
                json!(number as i64)
            } else {
                json!(number)
            }
        }
        FieldKind::String => {
            let text = input
                .as_str()
                .ok_or_else(|| Error::validation("Giá trị văn bản không hợp lệ."))?;
            if let Some(max) = field.definition.get("maxLength").and_then(Value::as_u64) {
                let mut units = 0;
                json!(
                    text.chars()
                        .take_while(|character| {
                            units += character.len_utf16() as u64;
                            units <= max
                        })
                        .collect::<String>()
                )
            } else {
                json!(text)
            }
        }
        FieldKind::Json => input.clone(),
    })
}
