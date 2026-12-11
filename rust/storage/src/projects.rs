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
        let mut state = clip["state"].clone();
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
        Some(v) => v.to_string(),
    };
    Ok(ProjectDocument {
        clips: result,
        output_folder,
    })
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
