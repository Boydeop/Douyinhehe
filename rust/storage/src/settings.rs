//! Preserve known preferences; Qt geometry remains opaque until native placement.
use crate::{DataError, files::atomic_write_text, user_data_dir};
use anyhow::Result;
use serde::{Deserialize, Serialize};
#[cfg(not(windows))]
use std::path::PathBuf;
use std::{collections::BTreeMap, fs, path::Path};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Preferences {
    pub appearance: Option<String>,
    pub cpu_threads: Option<usize>,
    #[serde(default)]
    pub legacy: BTreeMap<String, String>,
}

impl Preferences {
    pub fn load() -> Result<Self> {
        let native = user_data_dir().join("preferences.json");
        if native.exists() {
            return Ok(serde_json::from_slice(&fs::read(native)?)?);
        }
        Self::import_qsettings()
    }
    pub fn save(&self) -> Result<()> {
        atomic_write_text(
            &user_data_dir().join("preferences.json"),
            &serde_json::to_string_pretty(self)?,
        )?;
        Ok(())
    }
    pub fn import_qsettings() -> Result<Self> {
        #[cfg(windows)]
        {
            use winreg::{RegKey, enums::HKEY_CURRENT_USER};
            let root = RegKey::predef(HKEY_CURRENT_USER);
            let key = match root.open_subkey("Software\\Douyinhehe\\Studio") {
                Ok(value) => value,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    return Ok(Self::default());
                }
                Err(error) => return Err(error.into()),
            };
            let appearance = key.get_value::<String, _>("appearance").ok();
            let cpu_threads = key
                .get_value::<u32, _>("cpu_threads")
                .ok()
                .map(|v| v as usize);
            let mut legacy = BTreeMap::new();
            if let Ok(value) = key.get_raw_value("window_geometry") {
                legacy.insert("window_geometry_raw".into(), format!("{:?}", value));
            }
            Ok(Self {
                appearance,
                cpu_threads,
                legacy,
            })
        }
        #[cfg(not(windows))]
        {
            let config = std::env::var_os("XDG_CONFIG_HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| {
                    std::env::var_os("HOME")
                        .map(PathBuf::from)
                        .unwrap_or_default()
                        .join(".config")
                });
            Self::from_qsettings_ini(&config.join("Douyinhehe/Studio.conf"))
        }
    }
    pub fn from_qsettings_ini(path: &Path) -> Result<Self> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let mut output = Self::default();
        let mut general = true;
        for line in fs::read_to_string(path)?.lines() {
            let line = line.trim();
            if line.starts_with('[') {
                general = line == "[General]";
                continue;
            }
            if !general || line.is_empty() || line.starts_with(['#', ';']) {
                continue;
            }
            if let Some((key, value)) = line.split_once('=') {
                match key.trim() {
                    "appearance" => output.appearance = Some(value.trim().to_owned()),
                    "cpu_threads" => {
                        output.cpu_threads = Some(
                            value
                                .trim()
                                .parse()
                                .map_err(|_| DataError::value("Invalid saved CPU thread count"))?,
                        )
                    }
                    key => {
                        output.legacy.insert(key.into(), value.into());
                    }
                }
            }
        }
        Ok(output)
    }
}
