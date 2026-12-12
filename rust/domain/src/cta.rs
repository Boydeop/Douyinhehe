//! User-controlled CTA preset values, without coupling to a rasterizer.
use crate::{DomainError, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CtaStyle {
    pub position: String,
    pub background: String,
    pub foreground: String,
    pub font_size: u32,
}

impl Default for CtaStyle {
    fn default() -> Self {
        Self {
            position: "bottom".into(),
            background: "#101827".into(),
            foreground: "#FFFFFF".into(),
            font_size: 40,
        }
    }
}

impl CtaStyle {
    pub fn validate(&self) -> Result<()> {
        if !matches!(self.position.as_str(), "bottom" | "center")
            || !(18..=90).contains(&self.font_size)
        {
            return Err(DomainError::value("Vị trí/kích thước CTA không hợp lệ."));
        }
        for color in [&self.background, &self.foreground] {
            if color.len() != 7
                || !color.starts_with('#')
                || !color[1..].chars().all(|c| c.is_ascii_hexdigit())
            {
                return Err(DomainError::value("Màu CTA phải ở dạng #RRGGBB."));
            }
        }
        Ok(())
    }
}

pub fn preset_path(data_root: &Path, name: &str) -> Result<PathBuf> {
    if !crate::glossary::valid_storage_name(name, 50) {
        return Err(DomainError::value("Tên preset không hợp lệ."));
    }
    Ok(data_root.join("cta_presets").join(format!("{name}.json")))
}

pub fn preset_document(style: &CtaStyle) -> Result<String> {
    style.validate()?;
    serde_json::to_string_pretty(style).map_err(|error| DomainError::value(error.to_string()))
}

pub fn load_preset(data_root: &Path, name: &str) -> Result<CtaStyle> {
    let path = preset_path(data_root, name)?;
    let bytes = std::fs::read_to_string(path)
        .map_err(|error| DomainError::new("OSError", error.to_string()))?;
    let style: CtaStyle = serde_json::from_str(&bytes)
        .map_err(|error| DomainError::new("ValueError", error.to_string()))?;
    style.validate()?;
    Ok(style)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validates_before_serializing_and_keeps_default_contract() -> Result<()> {
        let style = CtaStyle::default();
        assert_eq!(
            serde_json::from_str::<CtaStyle>(&preset_document(&style)?)
                .map_err(|e| DomainError::value(e.to_string()))?,
            style
        );
        let bad = CtaStyle {
            font_size: 17,
            ..style
        };
        assert_eq!(
            preset_document(&bad).err().map(|e| e.message),
            Some("Vị trí/kích thước CTA không hợp lệ.".into())
        );
        Ok(())
    }
}
