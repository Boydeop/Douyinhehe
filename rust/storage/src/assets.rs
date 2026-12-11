use crate::{
    DataError,
    files::{absolute_path, canonical_path, file_sha256_with},
};
use anyhow::{Context, Result};
use num_bigint::BigInt;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
};
use uuid::Uuid;

fn serialize_version<S: serde::Serializer>(
    value: &BigInt,
    serializer: S,
) -> std::result::Result<S::Ok, S::Error> {
    value
        .to_string()
        .parse::<serde_json::Number>()
        .map_err(serde::ser::Error::custom)?
        .serialize(serializer)
}
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct AssetRef {
    pub id: String,
    pub path: PathBuf,
    pub sha256: String,
    #[serde(serialize_with = "serialize_version")]
    pub version: BigInt,
}
impl<'de> Deserialize<'de> for AssetRef {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(deserializer)?;
        Self::from_json(&value).map_err(serde::de::Error::custom)
    }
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
        let path = canonical_path(path.as_ref())?;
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
            version: BigInt::from(version),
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
        let field = |key: &str| crate::python_values::required(value, key);
        let digest = crate::python_values::string(field("sha256")?)?;
        if digest.len() != 64
            || !digest
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err(DataError::value("SHA-256 của asset không hợp lệ.").into());
        }
        let version = crate::python_values::integer(
            value.get("version").unwrap_or(&serde_json::Value::from(1)),
        )?;
        if version < BigInt::from(1) {
            return Err(DataError::value("Phiên bản asset không hợp lệ.").into());
        }
        let id = crate::python_values::string(field("id")?)?;
        let raw = field("path")?;
        let path = raw.as_str().ok_or_else(|| DataError {
            kind: "TypeError",
            message: format!(
                "argument should be a str or an os.PathLike object where __fspath__ returns a str, not '{}'",
                crate::python_values::type_name(raw)
            ),
        })?;
        Ok(Self {
            id,
            path: canonical_path(Path::new(path))?,
            sha256: digest,
            version,
        })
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
