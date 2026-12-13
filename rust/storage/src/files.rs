use crate::DataError;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::VecDeque,
    env,
    fs::{self, File},
    io::{Read, Write},
    path::{Component, Path, PathBuf},
    sync::{Mutex, OnceLock},
    time::UNIX_EPOCH,
};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub struct FileIdentity {
    pub device: u64,
    pub inode: u128,
    pub size: u64,
    pub modified_ns: i128,
    pub changed_ns: i128,
}

pub fn absolute_path(path: &Path) -> Result<PathBuf> {
    resolve_path(path, true)
}

/// pathlib.Path.resolve without expanduser, used by existing asset identities.
pub fn canonical_path(path: &Path) -> Result<PathBuf> {
    resolve_path(path, false)
}

fn resolve_path(path: &Path, expand_user: bool) -> Result<PathBuf> {
    let expanded = if let Some(value) = path.to_str().filter(|_| expand_user) {
        if value == "~" || value.starts_with("~/") || value.starts_with("~\\") {
            let home = env::var_os("HOME")
                .or_else(|| env::var_os("USERPROFILE"))
                .context("Home directory unavailable")?;
            PathBuf::from(home).join(value.get(2..).unwrap_or(""))
        } else {
            path.to_owned()
        }
    } else {
        path.to_owned()
    };
    let input = if expanded.is_absolute() {
        expanded
    } else {
        env::current_dir()?.join(expanded)
    };
    // Resolve existing symlink ancestors while accepting a not-yet-created tail,
    // as pathlib.Path.resolve(strict=False) does for destination names.
    let mut resolved = PathBuf::new();
    for part in input.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                resolved.pop();
            }
            _ => {
                resolved.push(part.as_os_str());
                if resolved.exists() {
                    resolved = fs::canonicalize(&resolved)?;
                }
            }
        }
    }
    #[cfg(windows)]
    {
        Ok(strip_windows_verbatim(resolved))
    }
    #[cfg(not(windows))]
    Ok(resolved)
}

#[cfg(windows)]
fn strip_windows_verbatim(path: PathBuf) -> PathBuf {
    let Some(value) = path.to_str() else {
        return path;
    };
    if let Some(rest) = value.strip_prefix("\\\\?\\UNC\\") {
        PathBuf::from(format!("\\\\{rest}"))
    } else if let Some(rest) = value.strip_prefix("\\\\?\\") {
        PathBuf::from(rest)
    } else {
        path
    }
}

pub fn file_identity(path: &Path) -> Result<FileIdentity> {
    #[cfg(not(windows))]
    let metadata = fs::metadata(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Ok(FileIdentity {
            device: metadata.dev(),
            inode: u128::from(metadata.ino()),
            size: metadata.len(),
            modified_ns: i128::from(metadata.mtime()) * 1_000_000_000
                + i128::from(metadata.mtime_nsec()),
            changed_ns: i128::from(metadata.ctime()) * 1_000_000_000
                + i128::from(metadata.ctime_nsec()),
        })
    }
    #[cfg(windows)]
    {
        use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
        use windows_sys::Win32::Storage::FileSystem::{
            BY_HANDLE_FILE_INFORMATION, FILE_BASIC_INFO, FILE_FLAG_BACKUP_SEMANTICS, FILE_ID_INFO,
            FILE_READ_ATTRIBUTES, FileBasicInfo, FileIdInfo, GetFileInformationByHandle,
            GetFileInformationByHandleEx,
        };
        // Match CPython3.12's stat handle path: metadata access suffices, and
        // BACKUP_SEMANTICS permits directories while following ordinary links.
        let file = fs::OpenOptions::new()
            .access_mode(FILE_READ_ATTRIBUTES)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
            .open(path)?;
        let mut info = std::mem::MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::uninit();
        // SAFETY: file owns a valid handle and info is the exact writable Win32
        // ABI buffer. A successful call initializes every field.
        let ok = unsafe { GetFileInformationByHandle(file.as_raw_handle(), info.as_mut_ptr()) };
        if ok == 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        // SAFETY: the successful API call initialized the buffer.
        let info = unsafe { info.assume_init() };
        let mut basic = std::mem::MaybeUninit::<FILE_BASIC_INFO>::uninit();
        // SAFETY: this valid handle and correctly sized buffer match FileBasicInfo.
        let ok = unsafe {
            GetFileInformationByHandleEx(
                file.as_raw_handle(),
                FileBasicInfo,
                basic.as_mut_ptr().cast(),
                std::mem::size_of::<FILE_BASIC_INFO>() as u32,
            )
        };
        if ok == 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        // SAFETY: the successful API call initialized the buffer.
        let basic = unsafe { basic.assume_init() };
        let mut extended = std::mem::MaybeUninit::<FILE_ID_INFO>::uninit();
        // SAFETY: this valid handle and correctly sized buffer match FileIdInfo.
        let has_extended = unsafe {
            GetFileInformationByHandleEx(
                file.as_raw_handle(),
                FileIdInfo,
                extended.as_mut_ptr().cast(),
                std::mem::size_of::<FILE_ID_INFO>() as u32,
            )
        } != 0;
        // CPython treats FileIdInfo as optional on older/unsupported filesystems.
        let extended = if has_extended {
            // SAFETY: the successful optional API call initialized the buffer.
            let value = unsafe { extended.assume_init() };
            Some((value.VolumeSerialNumber, value.FileId.Identifier))
        } else {
            None
        };
        let legacy_index = (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow);
        let (device, inode) = windows_file_id(info.dwVolumeSerialNumber, legacy_index, extended);
        Ok(FileIdentity {
            device,
            inode,
            size: (u64::from(info.nFileSizeHigh) << 32) | u64::from(info.nFileSizeLow),
            modified_ns: windows_filetime_unix_ns(basic.LastWriteTime),
            // CPython3.12 preserves the deprecated st_ctime as birth time.
            changed_ns: windows_filetime_unix_ns(basic.CreationTime),
        })
    }
    #[cfg(not(any(unix, windows)))]
    {
        Ok(FileIdentity {
            device: 0,
            inode: 0,
            size: metadata.len(),
            modified_ns: metadata.modified()?.duration_since(UNIX_EPOCH)?.as_nanos() as i128,
            changed_ns: metadata.created()?.duration_since(UNIX_EPOCH)?.as_nanos() as i128,
        })
    }
}

#[cfg(any(windows, test))]
fn windows_filetime_unix_ns(ticks: i64) -> i128 {
    // FILETIME counts 100ns from1601; Python stat nanoseconds count from1970.
    i128::from(ticks) * 100 - 11_644_473_600_000_000_000
}

#[cfg(any(windows, test))]
fn windows_file_id(
    legacy_volume: u32,
    legacy_index: u64,
    extended: Option<(u64, [u8; 16])>,
) -> (u64, u128) {
    let Some((volume, bytes)) = extended else {
        return (u64::from(legacy_volume), u128::from(legacy_index));
    };
    let inode = u128::from_le_bytes(bytes);
    (
        volume,
        if inode == 0 {
            u128::from(legacy_index)
        } else {
            inode
        },
    )
}

type HashCache = VecDeque<((PathBuf, FileIdentity), String)>;
static HASH_CACHE: OnceLock<Mutex<HashCache>> = OnceLock::new();
static WRITE_LOCK: Mutex<()> = Mutex::new(());

pub fn file_sha256(path: &Path) -> Result<String> {
    file_sha256_with(path, &|| Ok(()), &mut |_, _| {})
}

pub fn file_sha256_with(
    path: &Path,
    check: &dyn Fn() -> Result<()>,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<String> {
    check()?;
    let path = canonical_path(path)?;
    let before = file_identity(&path)?;
    let key = (path.clone(), before.clone());
    let cache = HASH_CACHE.get_or_init(|| Mutex::new(VecDeque::new()));
    {
        let mut cached = cache
            .lock()
            .map_err(|_| DataError::runtime("Hash cache lock poisoned"))?;
        if let Some(index) = cached.iter().position(|(k, _)| *k == key) {
            let Some(entry) = cached.remove(index) else {
                return Err(DataError::runtime("Hash cache entry disappeared").into());
            };
            let result = entry.1.clone();
            cached.push_back(entry);
            progress(before.size, before.size);
            return Ok(result);
        }
    }
    let mut file = File::open(&path)?;
    let mut buffer = vec![0_u8; 1024 * 1024];
    let mut completed = 0;
    let mut digest = Sha256::new();
    loop {
        check()?;
        let size = file.read(&mut buffer)?;
        if size == 0 {
            break;
        }
        digest.update(&buffer[..size]);
        completed += size as u64;
        progress(completed, before.size);
    }
    if file_identity(&path)? != before {
        return Err(DataError::value(format!(
            "File thay đổi trong khi đọc: {}",
            path.file_name().unwrap_or_default().to_string_lossy()
        ))
        .into());
    }
    let result = format!("{:x}", digest.finalize());
    let mut cache = cache
        .lock()
        .map_err(|_| DataError::runtime("Hash cache lock poisoned"))?;
    cache.push_back((key, result.clone()));
    while cache.len() > 2048 {
        cache.pop_front();
    }
    Ok(result)
}

pub fn atomic_write_text(path: &Path, content: &str) -> Result<PathBuf> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent)?;
    let mut staged = tempfile::Builder::new()
        .prefix(".douyin-text-")
        .suffix(".tmp")
        .tempfile_in(parent)?;
    staged.write_all(content.as_bytes())?;
    staged.flush()?;
    staged.as_file().sync_all()?;
    let _guard = WRITE_LOCK
        .lock()
        .map_err(|_| DataError::runtime("Text write lock poisoned"))?;
    let mut pending = staged;
    for attempt in 0..6 {
        match pending.persist(path) {
            Ok(_) => return Ok(path.to_owned()),
            Err(error) => {
                #[cfg(windows)]
                let retryable = matches!(error.error.raw_os_error(), Some(5 | 32 | 33));
                #[cfg(not(windows))]
                let retryable = false;
                if !retryable || attempt == 5 {
                    return Err(error.error.into());
                }
                pending = error.file;
                std::thread::sleep(std::time::Duration::from_millis(20 * (1 << attempt)));
            }
        }
    }
    Err(DataError::runtime("Atomic text publication failed").into())
}

pub fn modified_epoch(path: &Path) -> Result<f64> {
    Ok(fs::metadata(path)?
        .modified()?
        .duration_since(UNIX_EPOCH)?
        .as_secs_f64())
}

#[cfg(test)]
mod windows_identity_tests {
    use super::*;

    #[test]
    fn windows_filetime_uses_unix_epoch_and_retains_pre_epoch_values() {
        assert_eq!(windows_filetime_unix_ns(116_444_736_000_000_000), 0);
        assert_eq!(windows_filetime_unix_ns(116_444_735_999_999_999), -100);
        assert_eq!(
            windows_filetime_unix_ns(116_444_735_990_000_000),
            -1_000_000_000
        );
        assert_eq!(windows_filetime_unix_ns(0), -11_644_473_600_000_000_000);
        // Actual Windows probe timestamp, independently reported by os.stat.
        assert_eq!(
            windows_filetime_unix_ns(134_415_853_435_974_518),
            1_797_111_743_597_451_800
        );
    }

    #[test]
    fn extended_volume_and_inode_match_cpython_with_legacy_fallbacks() {
        let volume = 333_453_060_169_384_722;
        let legacy_volume = 2_695_480_082;
        let legacy_index = 2_251_799_814_365_900;
        assert_eq!(
            windows_file_id(legacy_volume, legacy_index, None),
            (u64::from(legacy_volume), u128::from(legacy_index))
        );
        assert_eq!(
            windows_file_id(legacy_volume, legacy_index, Some((volume, [0; 16]))),
            (volume, u128::from(legacy_index))
        );
        // CPython composes high/low64-bit limbs, preserving full128-bit IDs.
        let id = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15];
        assert_eq!(
            windows_file_id(legacy_volume, legacy_index, Some((volume, id))),
            (volume, 0x0f0e0d0c0b0a09080706050403020100)
        );
    }

    #[test]
    fn file_identity_json_keeps_full_128_bit_inode_as_an_integer() -> Result<()> {
        let identity = FileIdentity {
            device: u64::MAX,
            inode: u128::MAX,
            size: 7,
            modified_ns: -100,
            changed_ns: 0,
        };
        let encoded = serde_json::to_string(&identity)?;
        assert!(encoded.contains("340282366920938463463374607431768211455"));
        assert_eq!(serde_json::from_str::<FileIdentity>(&encoded)?, identity);
        let value = serde_json::to_value(&identity)?;
        assert_eq!(value["inode"].to_string(), u128::MAX.to_string());
        assert_eq!(serde_json::from_value::<FileIdentity>(value)?, identity);
        Ok(())
    }
}
