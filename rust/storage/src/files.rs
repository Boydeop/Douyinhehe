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
    pub inode: u64,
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
        return Ok(strip_windows_verbatim(resolved));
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
    let metadata = fs::metadata(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Ok(FileIdentity {
            device: metadata.dev(),
            inode: metadata.ino(),
            size: metadata.len(),
            modified_ns: i128::from(metadata.mtime()) * 1_000_000_000
                + i128::from(metadata.mtime_nsec()),
            changed_ns: i128::from(metadata.ctime()) * 1_000_000_000
                + i128::from(metadata.ctime_nsec()),
        })
    }
    #[cfg(windows)]
    {
        use std::os::windows::{fs::MetadataExt, io::AsRawHandle};
        use windows_sys::Win32::Storage::FileSystem::{
            BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
        };
        let file = File::open(path)?;
        let mut info = std::mem::MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::uninit();
        // SAFETY: file owns a valid handle; info is writable storage of the exact
        // Win32 ABI type and is read only when the API reports success.
        let ok = unsafe { GetFileInformationByHandle(file.as_raw_handle(), info.as_mut_ptr()) };
        if ok == 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        // SAFETY: the successful API call initialized every field in info.
        let info = unsafe { info.assume_init() };
        Ok(FileIdentity {
            device: u64::from(info.dwVolumeSerialNumber),
            inode: (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow),
            size: metadata.file_size(),
            modified_ns: i128::from(metadata.last_write_time()) * 100,
            changed_ns: i128::from(metadata.creation_time()) * 100,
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
