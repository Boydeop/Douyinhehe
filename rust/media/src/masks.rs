use crate::{MediaError, Result};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MaskRegion {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    #[serde(default = "blur")]
    pub mode: String,
}
fn blur() -> String {
    "blur".into()
}
impl MaskRegion {
    pub fn validate(&self) -> Result<()> {
        if [self.x, self.y, self.width, self.height]
            .iter()
            .any(|v| !v.is_finite() || !(0.0..=1.0).contains(v))
        {
            return Err(MediaError::value("Tọa độ vùng che cần nằm trong [0,1]."));
        }
        if self.width < 0.005
            || self.height < 0.005
            || self.x + self.width > 1.00001
            || self.y + self.height > 1.00001
        {
            return Err(MediaError::value("Vùng che quá nhỏ hoặc nằm ngoài khung."));
        }
        if self.mode != "blur" && self.mode != "solid" {
            return Err(MediaError::value("Kiểu che phải là blur hoặc solid."));
        }
        Ok(())
    }
}
pub fn parse_regions(value: &str) -> Result<Vec<MaskRegion>> {
    if value.is_empty() {
        return Ok(Vec::new());
    }
    let payload: serde_json::Value = serde_json::from_str(value)
        .map_err(|e| MediaError::new("JSONDecodeError", e.to_string()))?;
    let values = payload
        .as_array()
        .filter(|rows| rows.len() <= 12)
        .ok_or_else(|| MediaError::value("Mỗi video chỉ hỗ trợ tối đa 12 vùng che."))?;
    let mut regions = Vec::new();
    for value in values {
        let mut value = value.clone();
        if let Some(object) = value.as_object_mut() {
            for key in ["x", "y", "width", "height"] {
                if let Some(serde_json::Value::Bool(b)) = object.get(key) {
                    let n = if *b { 1 } else { 0 };
                    object.insert(key.to_owned(), serde_json::Value::from(n));
                }
            }
        }
        let region: MaskRegion = serde_json::from_value(value)
            .map_err(|e| MediaError::new("TypeError", e.to_string()))?;
        region.validate()?;
        regions.push(region);
    }
    Ok(regions)
}
pub fn validate_regions(regions: &[MaskRegion]) -> Result<()> {
    if regions.len() > 12 {
        return Err(MediaError::value(
            "Mỗi video chỉ hỗ trợ tối đa 12 vùng che.",
        ));
    }
    for r in regions {
        r.validate()?
    }
    Ok(())
}
pub fn mask_filter_chain(
    start: &str,
    regions: &[MaskRegion],
    width: u32,
    height: u32,
) -> Result<(String, String)> {
    if width < 32 || height < 32 || !width.is_multiple_of(2) || !height.is_multiple_of(2) {
        return Err(MediaError::value("Khung video phải có kích thước chẵn."));
    }
    validate_regions(regions)?;
    let mut chain = Vec::new();
    let mut previous = start.to_owned();
    for (i, r) in regions.iter().enumerate() {
        let x = ((r.x * f64::from(width)) as u32 / 2 * 2).min(width - 4);
        let y = ((r.y * f64::from(height)) as u32 / 2 * 2).min(height - 4);
        let w = ((r.width * f64::from(width)) as u32 / 2 * 2)
            .min(width - x)
            .max(4);
        let h = ((r.height * f64::from(height)) as u32 / 2 * 2)
            .min(height - y)
            .max(4);
        let next = format!("mask{i}");
        if r.mode == "solid" {
            chain.push(format!(
                "[{previous}]drawbox=x={x}:y={y}:w={w}:h={h}:color=black@0.92:t=fill[{next}]"
            ))
        } else {
            let radius = ((w - 2) / 2).min((h - 2) / 2).clamp(1, 12);
            chain.push(format!("[{previous}]split=2[base{i}][crop{i}]"));
            chain.push(format!(
                "[crop{i}]crop={w}:{h}:{x}:{y},boxblur={radius}:1[patch{i}]"
            ));
            chain.push(format!(
                "[base{i}][patch{i}]overlay={x}:{y}:shortest=1[{next}]"
            ));
        }
        previous = next;
    }
    Ok((chain.join(";"), previous))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn minimum_valid_masks_keep_even_geometry() {
        let r = MaskRegion {
            x: 0.999,
            y: 0.99,
            width: 0.005,
            height: 0.005,
            mode: "blur".into(),
        };
        assert!(r.validate().is_err());
        let r = MaskRegion {
            x: 0.99,
            y: 0.99,
            width: 0.01,
            height: 0.01,
            mode: "blur".into(),
        };
        let (s, last) = mask_filter_chain("v1", &[r], 256, 256).unwrap();
        assert!(s.contains("crop=4:4:252:252"));
        assert_eq!(last, "mask0");
    }
}
