use crate::{MediaError, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::f64::consts::PI;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct VideoGeometry {
    pub width: u32,
    pub height: u32,
    pub sar_num: i64,
    pub sar_den: i64,
    pub rotation_ccw: f64,
    pub warnings: Vec<String>,
}
impl VideoGeometry {
    pub fn from_metadata(meta: &Value) -> Result<Self> {
        let streams = meta
            .get("streams")
            .and_then(Value::as_array)
            .ok_or_else(|| MediaError::value("Không có luồng video để tính hình học."))?;
        let stream = streams
            .iter()
            .find(|s| s["codec_type"] == "video")
            .ok_or_else(|| MediaError::value("Không có luồng video để tính hình học."))?;
        let dimension = |name: &str| -> Result<u32> {
            let value = stream[name]
                .as_i64()
                .or_else(|| stream[name].as_str().and_then(|s| s.parse().ok()))
                .unwrap_or(0);
            if value <= 0 || value > i64::from(u32::MAX) {
                return Err(MediaError::value("Kích thước lưu trữ video không hợp lệ."));
            }
            Ok(value as u32)
        };
        let mut warnings = Vec::new();
        let sar = match stream.get("sample_aspect_ratio") {
            None | Some(Value::Null) => Some((1, 1)),
            Some(Value::String(s)) if s.is_empty() || s == "N/A" => Some((1, 1)),
            Some(Value::String(s)) => parse_ratio(s),
            Some(v) => parse_ratio(&v.to_string()),
        };
        let (sar_num, sar_den) = sar.unwrap_or_else(|| {
            warnings.push(
                "SAR không hợp lệ; đang giả định pixel vuông. Cần kiểm tra lại nguồn.".to_owned(),
            );
            (1, 1)
        });
        let raw_rotation = stream
            .get("side_data_list")
            .and_then(Value::as_array)
            .and_then(|rows| rows.iter().find_map(|r| r.get("rotation")))
            .or_else(|| stream.get("tags").and_then(|t| t.get("rotate")));
        let mut rotation_ccw = match raw_rotation {
            None => 0.0,
            Some(v) => match v
                .as_f64()
                .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
            {
                Some(n) if n.is_finite() => n.rem_euclid(360.0),
                _ => {
                    warnings.push("Rotation không hợp lệ; cần kiểm tra hướng hiển thị.".to_owned());
                    0.0
                }
            },
        };
        let nearest = (rotation_ccw / 90.0).round_ties_even() * 90.0;
        if (rotation_ccw - nearest).abs() <= 0.01 {
            rotation_ccw = nearest.rem_euclid(360.0);
        }
        Ok(Self {
            width: dimension("width")?,
            height: dimension("height")?,
            sar_num,
            sar_den,
            rotation_ccw,
            warnings,
        })
    }
    pub fn display_size(&self) -> (f64, f64) {
        let width = f64::from(self.width) * self.sar_num as f64 / self.sar_den as f64;
        let height = f64::from(self.height);
        let angle = self.rotation_ccw * PI / 180.0;
        (
            width * angle.cos().abs() + height * angle.sin().abs(),
            width * angle.sin().abs() + height * angle.cos().abs(),
        )
    }
    pub fn aspect(&self) -> f64 {
        let (w, h) = self.display_size();
        w / h
    }
    pub fn aspect_label(&self) -> String {
        let (n, d) = limit_denominator(self.aspect(), 10_000);
        if d == 1 {
            n.to_string()
        } else {
            format!("{n}:{d}")
        }
    }
    pub fn to_value(&self) -> Value {
        let (w, h) = self.display_size();
        json!({"storage_width":self.width,"storage_height":self.height,
            "sample_aspect_ratio":format!("{}:{}",self.sar_num,self.sar_den),
            "rotation_ccw_degrees":if self.rotation_ccw%90.0==0.0{json!(self.rotation_ccw as i64)}else{json!(self.rotation_ccw)},"display_width":(w*1000.0).round_ties_even()/1000.0,
            "display_height":(h*1000.0).round_ties_even()/1000.0,"display_aspect_ratio":self.aspect_label()})
    }
    pub fn normalization_filter(&self) -> String {
        let mut filters = vec!["scale=iw*sar:ih".to_owned(), "setsar=1".to_owned()];
        match self.rotation_ccw {
            90.0 => filters.push("transpose=cclock".to_owned()),
            180.0 => filters.extend(["hflip".to_owned(), "vflip".to_owned()]),
            270.0 => filters.push("transpose=clock".to_owned()),
            r if r != 0.0 => {
                let angle = format!("{}*PI/180", significant(-r, 10));
                filters.push(format!(
                    "rotate={angle}:ow=rotw({angle}):oh=roth({angle}):c=black"
                ));
            }
            _ => {}
        }
        filters.join(",")
    }
    pub fn orientation_input_options(&self) -> Vec<String> {
        if self.rotation_ccw != 0.0 {
            vec![
                "-noautorotate".into(),
                "-display_rotation".into(),
                "0".into(),
            ]
        } else {
            vec!["-noautorotate".into()]
        }
    }
}
fn parse_ratio(value: &str) -> Option<(i64, i64)> {
    let s = value.replace(':', "/");
    let (n, d) = if let Some((a, b)) = s.split_once('/') {
        (a.parse::<i64>().ok()?, b.parse::<i64>().ok()?)
    } else {
        (s.parse::<i64>().ok()?, 1)
    };
    if d == 0 || n == 0 || n.signum() != d.signum() {
        return None;
    }
    let n = n.checked_abs()?;
    let d = d.checked_abs()?;
    let g = gcd(n, d);
    Some((n / g, d / g))
}
fn gcd(mut a: i64, mut b: i64) -> i64 {
    while b != 0 {
        let t = a % b;
        a = b;
        b = t;
    }
    a
}
fn limit_denominator(value: f64, max: i64) -> (i64, i64) {
    let mut x = value;
    let (mut p0, mut q0, mut p1, mut q1) = (0_i64, 1_i64, 1_i64, 0_i64);
    loop {
        let a = x.floor() as i64;
        let Some(q2) = q0.checked_add(a.saturating_mul(q1)) else {
            break;
        };
        if q2 > max {
            break;
        }
        let Some(p2) = p0.checked_add(a.saturating_mul(p1)) else {
            break;
        };
        (p0, q0, p1, q1) = (p1, q1, p2, q2);
        let f = x - a as f64;
        if f == 0.0 {
            return (p1, q1);
        }
        x = 1.0 / f;
    }
    if q1 == 0 {
        return (value.round_ties_even() as i64, 1);
    }
    let k = (max - q0) / q1;
    let bound1 = (p0 + k * p1, q0 + k * q1);
    let bound2 = (p1, q1);
    if (bound2.0 as f64 / bound2.1 as f64 - value).abs()
        <= (bound1.0 as f64 / bound1.1 as f64 - value).abs()
    {
        bound2
    } else {
        bound1
    }
}
fn significant(value: f64, digits: usize) -> String {
    if value == 0.0 {
        return "0".into();
    }
    let decimal = (digits as i32 - 1 - value.abs().log10().floor() as i32).max(0) as usize;
    let s = format!("{value:.decimal$}");
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sar_and_cardinal_rotation() {
        for (sar, rotation, ratio) in [
            ("1:1", 0.0, "9:16"),
            ("2:1", 0.0, "9:8"),
            ("1:1", 90.0, "16:9"),
            ("2:1", 90.0, "8:9"),
            ("1:1", 270.0, "16:9"),
        ] {
            let g=VideoGeometry::from_metadata(&json!({"streams":[{"codec_type":"video","width":720,"height":1280,"sample_aspect_ratio":sar,"side_data_list":[{"rotation":rotation}]}]})).unwrap();
            assert_eq!(g.aspect_label(), ratio);
        }
    }
    #[test]
    fn invalid_metadata_is_visible() {
        let g=VideoGeometry::from_metadata(&json!({"streams":[{"codec_type":"video","width":720,"height":1280,"sample_aspect_ratio":"0:1","tags":{"rotate":"NaN"}}]})).unwrap();
        assert_eq!(g.warnings.len(), 2);
        assert_eq!(g.aspect_label(), "9:16");
    }
}
