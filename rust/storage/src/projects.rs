use crate::identity::python_value_equal;
use crate::{
    DataError,
    assets::AssetRef,
    files::{absolute_path, atomic_write_text},
};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

pub fn save_project(path: &Path, payload: &Value) -> Result<()> {
    let mut value = json!({"version": 1});
    let object = payload
        .as_object()
        .context("Project payload must be object")?;
    for (key, field) in object {
        value[key] = field.clone();
    }
    atomic_write_text(path, &serde_json::to_string_pretty(&value)?)?;
    Ok(())
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ProjectDocument {
    pub clips: Vec<(PathBuf, Value)>,
    pub output_folder: String,
}

pub fn load_project(path: &Path) -> Result<ProjectDocument> {
    load_project_with_validator(path, validate_clip_state)
}

/// The final editor supplies its media preset/layout validator here, so project
/// application is atomic even when a document has an invalid CTA/mask/engine path.
pub fn load_project_with_validator(
    path: &Path,
    validate: impl Fn(&Value) -> Result<()>,
) -> Result<ProjectDocument> {
    if fs::metadata(path)?.len() > 10_000_000 {
        return Err(DataError::value("Project vượt giới hạn 10 MB.").into());
    }
    let value: Value = serde_json::from_slice(&fs::read(path)?)?;
    if !value.is_object() || !python_value_equal(&value["version"], &json!(1)) {
        return Err(DataError::value("Phiên bản project không được hỗ trợ.").into());
    }
    let clips = value
        .get("clips")
        .and_then(Value::as_array)
        .ok_or_else(|| DataError::value("Danh sách clip trong project không hợp lệ."))?;
    if clips.len() > 500 {
        return Err(DataError::value("Danh sách clip trong project không hợp lệ.").into());
    }
    let mut result = Vec::new();
    let mut seen = HashSet::new();
    for clip in clips {
        let source = absolute_path(Path::new(
            clip["path"].as_str().context("Project clip path missing")?,
        ))?;
        if !source.is_file() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("Thiếu video của project: {}", source.display()),
            )
            .into());
        }
        #[cfg(windows)]
        let identity = source.to_string_lossy().to_lowercase();
        #[cfg(not(windows))]
        let identity = source.clone();
        if !seen.insert(identity) {
            return Err(DataError::value("Project chứa video trùng.").into());
        }
        let mut state = normalize_clip_state(&clip["state"])?;
        for name in ["voice_asset", "subtitle_asset"] {
            if !state[name].is_null() {
                let asset = AssetRef::from_json(&state[name])?;
                asset.verify()?;
                state[name] = asset.to_json()?;
            }
        }
        validate(&state)?;
        result.push((source, state));
    }
    let output_folder = match value.get("output_folder") {
        None => String::new(),
        Some(Value::String(v)) => v.clone(),
        Some(v) => crate::python_values::string(v)?,
    };
    Ok(ProjectDocument {
        clips: result,
        output_folder,
    })
}

/// Normalize the original ClipEditState.from_mapping conversions before a typed
/// GUI decode. Required fields do not gain serde defaults; unknown fields are
/// omitted as the source dataclass constructor did. Media preset/layout validation
/// remains the caller's final check after immutable asset verification.
pub fn normalize_clip_state(state: &Value) -> Result<Value> {
    use crate::python_values;
    let required = |key: &str| -> Result<&Value> {
        let object = state.as_object().ok_or_else(|| DataError {
            kind: "TypeError",
            message: match state {
                Value::Array(_) => "list indices must be integers or slices, not str".into(),
                Value::String(_) => "string indices must be integers, not 'str'".into(),
                _ => format!(
                    "'{}' object is not subscriptable",
                    python_values::type_name(state)
                ),
            },
        })?;
        object.get(key).ok_or_else(|| {
            DataError {
                kind: "KeyError",
                message: format!("'{key}'"),
            }
            .into()
        })
    };
    let size = required("output_size")?;
    if !size.as_array().is_some_and(|size|size.len()==2&&size.iter().all(|number|matches!(number,Value::Number(n) if !n.to_string().contains(['.','e','E'])))){
        return Err(DataError::value("Khung hình video không hợp lệ.").into());
    }
    let mut output = json!({"output_size":size,"fit_mode":required("fit_mode")?,"mask_mode":required("mask_mode")?});
    let mut numeric = Vec::new();
    for key in [
        "brightness",
        "contrast",
        "saturation",
        "trim_start",
        "trim_end",
    ] {
        numeric.push((key, python_values::float(required(key)?)?));
    }
    let raw = required("masks")?;
    let parsed = if !python_values::truth(raw) {
        json!([])
    } else if let Some(value) = raw.as_str() {
        serde_json::from_str::<Value>(value).map_err(|error| DataError {
            kind: "JSONDecodeError",
            message: error.to_string(),
        })?
    } else {
        raw.clone()
    };
    let masks = parsed
        .as_array()
        .filter(|masks| masks.len() <= 12)
        .ok_or_else(|| DataError::value("Mỗi video chỉ hỗ trợ tối đa 12 vùng che."))?;
    let mut normalized = Vec::new();
    for mask in masks {
        let object = mask.as_object().ok_or_else(|| DataError {
            kind: "TypeError",
            message: format!(
                "douyinhehe.studio_engine.MaskRegion() argument after ** must be a mapping, not {}",
                python_values::type_name(mask)
            ),
        })?;
        if let Some(key) = object
            .keys()
            .find(|key| !matches!(key.as_str(), "x" | "y" | "width" | "height" | "mode"))
        {
            return Err(DataError {
                kind: "TypeError",
                message: format!(
                    "MaskRegion.__init__() got an unexpected keyword argument '{key}'"
                ),
            }
            .into());
        }
        let missing: Vec<_> = ["x", "y", "width", "height"]
            .into_iter()
            .filter(|key| !object.contains_key(*key))
            .map(|key| format!("'{key}'"))
            .collect();
        if !missing.is_empty() {
            let detail = match missing.len() {
                1 => missing[0].clone(),
                2 => missing.join(" and "),
                _ => format!(
                    "{}, and {}",
                    missing[..missing.len() - 1].join(", "),
                    missing[missing.len() - 1]
                ),
            };
            return Err(DataError {
                kind: "TypeError",
                message: format!(
                    "MaskRegion.__init__() missing {} required positional argument{}: {}",
                    missing.len(),
                    if missing.len() == 1 { "" } else { "s" },
                    detail
                ),
            }
            .into());
        }
        let mut region = json!({});
        let mut values = Vec::new();
        for key in ["x", "y", "width", "height"] {
            let value = object.get(key).ok_or_else(|| DataError {
                kind: "TypeError",
                message: format!("MaskRegion.__init__() missing required argument: '{key}'"),
            })?;
            if !matches!(value, Value::Number(_) | Value::Bool(_)) {
                return Err(DataError::value("Tọa độ vùng che cần nằm trong [0,1].").into());
            }
            let number = python_values::float(value)?;
            if !(0.0..=1.0).contains(&number) {
                return Err(DataError::value("Tọa độ vùng che cần nằm trong [0,1].").into());
            }
            values.push(number);
            region[key] = value.clone();
        }
        if values[2] < 0.005
            || values[3] < 0.005
            || values[0] + values[2] > 1.00001
            || values[1] + values[3] > 1.00001
        {
            return Err(DataError::value("Vùng che quá nhỏ hoặc nằm ngoài khung.").into());
        }
        let mode = object.get("mode").cloned().unwrap_or_else(|| json!("blur"));
        if !matches!(mode.as_str(), Some("blur" | "solid")) {
            return Err(DataError::value("Kiểu che phải là blur hoặc solid.").into());
        }
        region["mode"] = mode;
        normalized.push(region);
    }
    output["masks"] = Value::Array(normalized);
    for key in ["cta", "source_url", "subtitle", "voice"] {
        output[key] = Value::String(python_values::string(required(key)?)?);
    }
    for (key, number) in numeric {
        let message = match key {
            "brightness" | "contrast" => "Thông số sáng/tương phản vượt giới hạn.",
            "saturation" => "Độ bão hòa màu vượt giới hạn.",
            "trim_start" => "Mốc bắt đầu phải trong 0 đến 36000 giây.",
            _ => "Mốc kết thúc cần lớn hơn mốc bắt đầu.",
        };
        let number =
            serde_json::Number::from_f64(number).ok_or_else(|| DataError::value(message))?;
        output[key] = Value::Number(number);
    }
    for key in ["subtitle_asset", "voice_asset"] {
        output[key] = state
            .get(key)
            .filter(|value| python_values::truth(value))
            .cloned()
            .unwrap_or(Value::Null);
    }
    let mut ordered = serde_json::Map::new();
    for key in [
        "output_size",
        "fit_mode",
        "mask_mode",
        "brightness",
        "contrast",
        "saturation",
        "trim_start",
        "trim_end",
        "masks",
        "cta",
        "source_url",
        "subtitle",
        "voice",
        "subtitle_asset",
        "voice_asset",
    ] {
        ordered.insert(key.into(), output[key].take());
    }
    Ok(Value::Object(ordered))
}

/// Format-level validation independent of rendering; complete CTA font/layout
/// validation remains the media validator used by the application loader.
pub fn validate_clip_state(state: &Value) -> Result<()> {
    let size = state["output_size"]
        .as_array()
        .filter(|s| s.len() == 2)
        .ok_or_else(|| DataError::value("Khung hình video không hợp lệ."))?;
    let width = size[0]
        .as_i64()
        .ok_or_else(|| DataError::value("Khung hình video không hợp lệ."))?;
    let height = size[1]
        .as_i64()
        .ok_or_else(|| DataError::value("Khung hình video không hợp lệ."))?;
    if width < 256
        || height < 256
        || width % 2 != 0
        || height % 2 != 0
        || width.checked_mul(height).is_none_or(|p| p > 3840 * 2160)
    {
        return Err(DataError::value(
            "Kích thước video phải là số chẵn, từ 256px và không vượt quá 4K UHD.",
        )
        .into());
    }
    if !matches!(state["fit_mode"].as_str(), Some("crop" | "pad" | "blur")) {
        return Err(DataError::value("Kiểu căn khung không hợp lệ.").into());
    }
    let number = |key: &str| -> Result<f64> {
        let value = &state[key];
        if let Some(n) = value.as_f64() {
            Ok(n)
        } else if let Some(s) = value.as_str() {
            Ok(s.parse()?)
        } else {
            Err(DataError::value(format!("Invalid numeric field {key}")).into())
        }
    };
    if !(-0.5..=0.5).contains(&number("brightness")?) || !(0.5..=2.0).contains(&number("contrast")?)
    {
        return Err(DataError::value("Thông số sáng/tương phản vượt giới hạn.").into());
    }
    if !(0.0..=2.0).contains(&number("saturation")?) {
        return Err(DataError::value("Độ bão hòa màu vượt giới hạn.").into());
    }
    if state["cta"]
        .as_str()
        .context("CTA must be string")?
        .trim()
        .chars()
        .count()
        > 140
    {
        return Err(DataError::value("CTA/tên tác giả quá dài.").into());
    }
    let start = number("trim_start")?;
    let end = number("trim_end")?;
    if !(0.0..=36000.0).contains(&start) {
        return Err(DataError::value("Mốc bắt đầu phải trong 0 đến 36000 giây.").into());
    }
    if end != 0.0 && !(end > start && end <= 36000.0) {
        return Err(DataError::value("Mốc kết thúc cần lớn hơn mốc bắt đầu.").into());
    }
    let masks = state["masks"].as_array().context("Masks must be array")?;
    if masks.len() > 12 {
        return Err(DataError::value("Mỗi video chỉ hỗ trợ tối đa 12 vùng che.").into());
    }
    for mask in masks {
        let mut coordinates = Vec::new();
        for key in ["x", "y", "width", "height"] {
            let coordinate = mask[key]
                .as_f64()
                .ok_or_else(|| DataError::value("Tọa độ vùng che cần nằm trong [0,1]."))?;
            if !(0.0..=1.0).contains(&coordinate) {
                return Err(DataError::value("Tọa độ vùng che cần nằm trong [0,1].").into());
            }
            coordinates.push(coordinate);
        }
        if coordinates[2] < 0.005
            || coordinates[3] < 0.005
            || coordinates[0] + coordinates[2] > 1.00001
            || coordinates[1] + coordinates[3] > 1.00001
        {
            return Err(DataError::value("Vùng che quá nhỏ hoặc nằm ngoài khung.").into());
        }
        if !matches!(
            mask.get("mode").and_then(Value::as_str).unwrap_or("blur"),
            "blur" | "solid"
        ) {
            return Err(DataError::value("Kiểu che phải là blur hoặc solid.").into());
        }
    }
    if !masks.is_empty() && !matches!(state["mask_mode"].as_str(), Some("blur" | "solid")) {
        return Err(DataError::value("Kiểu che phải là blur hoặc solid.").into());
    }
    for (field, asset_field) in [("subtitle", "subtitle_asset"), ("voice", "voice_asset")] {
        let value = state[field].as_str().context("Media path must be string")?;
        let path = if value.trim().is_empty() {
            None
        } else {
            Some(absolute_path(Path::new(value))?)
        };
        if !state[asset_field].is_null() {
            let asset = AssetRef::from_json(&state[asset_field])?;
            if path.as_ref() != Some(&asset.path) {
                return Err(DataError::value("Tham chiếu asset không khớp đường dẫn.").into());
            }
        }
        if let Some(path) = path
            && !path.is_file()
        {
            return Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                path.display().to_string(),
            )
            .into());
        }
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProjectSnapshot {
    pub revision: u64,
    pub payload: Value,
}
#[derive(Clone, Debug)]
pub struct ProjectVersions {
    pub current: ProjectSnapshot,
    pub saved: ProjectSnapshot,
    pub saving: Option<ProjectSnapshot>,
}
impl ProjectVersions {
    pub fn new(payload: Value) -> Self {
        let snapshot = ProjectSnapshot {
            revision: 0,
            payload,
        };
        Self {
            current: snapshot.clone(),
            saved: snapshot,
            saving: None,
        }
    }
    pub fn capture(&mut self, payload: Value) -> ProjectSnapshot {
        if !python_value_equal(&payload, &self.current.payload) {
            self.current = ProjectSnapshot {
                revision: self.current.revision + 1,
                payload,
            };
        }
        self.current.clone()
    }
    pub fn begin_save(&mut self, payload: Value) -> ProjectSnapshot {
        let snapshot = self.capture(payload);
        self.saving = Some(snapshot.clone());
        snapshot
    }
    pub fn finish_save(&mut self, snapshot: &ProjectSnapshot) {
        self.saved = snapshot.clone();
        if self.saving.as_ref() == Some(snapshot) {
            self.saving = None;
        }
    }
    pub fn abort_save(&mut self, snapshot: &ProjectSnapshot) {
        if self.saving.as_ref() == Some(snapshot) {
            self.saving = None;
        }
    }
    pub fn is_dirty(&mut self, payload: Value) -> bool {
        !python_value_equal(&self.capture(payload).payload, &self.saved.payload)
    }
}
