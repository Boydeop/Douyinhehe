use crate::{
    DataError,
    files::{absolute_path, file_sha256_with},
};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
};
use uuid::Uuid;

fn one() -> u32 {
    1
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct AssetRef {
    pub id: String,
    pub path: PathBuf,
    pub sha256: String,
    #[serde(default = "one")]
    pub version: u32,
}
impl AssetRef {
    pub fn inspect(path: impl AsRef<Path>, version: u32) -> Result<Self> {
        Self::inspect_with(path, version, &|| Ok(()))
    }
    pub fn inspect_with(
        path: impl AsRef<Path>,
        version: u32,
        check: &dyn Fn() -> Result<()>,
    ) -> Result<Self> {
        let path = absolute_path(path.as_ref())?;
        let sha256 = file_sha256_with(&path, check, &mut |_, _| {})?;
        let name = path
            .to_str()
            .context("Asset path cannot be represented in the existing UTF-8 JSON identity")?;
        let id = format!(
            "{:x}",
            Sha256::digest(format!("{name}\0{sha256}").as_bytes())
        );
        Ok(Self {
            id,
            path,
            sha256,
            version,
        })
    }
    pub fn verify(&self) -> Result<()> {
        self.verify_with(&|| Ok(()))
    }
    pub fn verify_with(&self, check: &dyn Fn() -> Result<()>) -> Result<()> {
        if file_sha256_with(&self.path, check, &mut |_, _| {})? != self.sha256 {
            return Err(DataError::value(format!(
                "Asset đã thay đổi kể từ khi xếp hàng: {}. Nhập lại manifest.",
                self.path.file_name().unwrap_or_default().to_string_lossy()
            ))
            .into());
        }
        Ok(())
    }
    pub fn from_json(value: &serde_json::Value) -> Result<Self> {
        let mut asset: Self = serde_json::from_value(value.clone())?;
        if asset.sha256.len() != 64
            || !asset
                .sha256
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err(DataError::value("SHA-256 của asset không hợp lệ.").into());
        }
        if asset.version < 1 {
            return Err(DataError::value("Phiên bản asset không hợp lệ.").into());
        }
        asset.path = absolute_path(&asset.path)?;
        Ok(asset)
    }
    pub fn to_json(&self) -> Result<serde_json::Value> {
        Ok(serde_json::to_value(self)?)
    }
}

pub fn create_asset(
    target_hint: &Path,
    version: u32,
    create: impl FnOnce(&Path) -> Result<PathBuf>,
) -> Result<AssetRef> {
    create_asset_with(target_hint, version, create, &|| Ok(()))
}

pub fn create_asset_with(
    target_hint: &Path,
    version: u32,
    create: impl FnOnce(&Path) -> Result<PathBuf>,
    check: &dyn Fn() -> Result<()>,
) -> Result<AssetRef> {
    let hint = absolute_path(target_hint)?;
    if hint.is_dir() {
        return Err(DataError::value("Cần tên file asset đích.").into());
    }
    let parent = hint.parent().context("Asset destination has no parent")?;
    fs::create_dir_all(parent)?;
    let extension = hint.extension().and_then(|v| v.to_str()).unwrap_or("wav");
    let stem: String = hint
        .file_stem()
        .context("Asset filename missing")?
        .to_string_lossy()
        .chars()
        .take(80)
        .collect();
    let target = hint.with_file_name(format!("{stem}-{}.{}", Uuid::new_v4().simple(), extension));
    let temporary = tempfile::Builder::new()
        .prefix(".asset-")
        .tempdir_in(parent)?;
    let staged = temporary.path().join(format!("generated.{extension}"));
    check()?;
    let result = absolute_path(&create(&staged)?)?;
    if result != absolute_path(&staged)? || !staged.is_file() || fs::metadata(&staged)?.len() == 0 {
        return Err(DataError::value("Engine chưa tạo asset hợp lệ.").into());
    }
    check()?;
    fs::hard_link(&staged, &target)?;
    AssetRef::inspect_with(target, version, check)
}
