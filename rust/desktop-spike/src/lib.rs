//! Isolated feasibility spike: embedded egui frames plus callback-driven PCM audio.
//! This is not the migrated editor. It deliberately has its own Cargo workspace.
pub mod player;
pub mod view;

/// Logical UI scaling for repeatable CI. This is not an OS DPI change.
pub fn configured_scale() -> anyhow::Result<Option<f32>> {
    let raw = std::env::var("DOUYINHEHE_UI_SCALE")
        .ok()
        .or_else(|| std::env::var("SPIKE_SCALE_FACTOR").ok());
    raw.map(|value| parse_scale(&value)).transpose()
}

pub fn parse_scale(value: &str) -> anyhow::Result<f32> {
    let scale: f32 = value
        .parse()
        .map_err(|_| anyhow::anyhow!("Invalid UI scale: {value}"))?;
    if !scale.is_finite() || !(0.5..=3.0).contains(&scale) {
        anyhow::bail!("UI scale must be finite and between 0.5 and 3.0; got {value}");
    }
    Ok(scale)
}

#[cfg(test)]
mod scaling_tests {
    #[test]
    fn explicit_scale_is_finite_and_bounded() {
        for value in ["1", "1.25", "1.5"] {
            assert!(super::parse_scale(value).is_ok());
        }
        for value in ["NaN", "inf", "0", "4", "abc"] {
            assert!(super::parse_scale(value).is_err());
        }
    }
}
