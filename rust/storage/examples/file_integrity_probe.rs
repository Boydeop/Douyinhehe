//! Offline diagnostic for the same-length queued-asset rewrite contract.
//! No sleeps or metadata reads intervene between the rewrite and verification.
use anyhow::Result;
use douyin_storage::{assets::AssetRef, files::file_identity};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{fs, path::Path};

fn metadata_diagnostic(path: &Path) -> Result<Value> {
    #[cfg(windows)]
    {
        use std::os::windows::{
            fs::{MetadataExt, OpenOptionsExt},
            io::AsRawHandle,
        };
        use windows_sys::Win32::Storage::FileSystem::{
            BY_HANDLE_FILE_INFORMATION, FILE_BASIC_INFO, FILE_FLAG_BACKUP_SEMANTICS,
            FILE_READ_ATTRIBUTES, FileBasicInfo, GetFileInformationByHandle,
            GetFileInformationByHandleEx,
        };
        let path_metadata = fs::metadata(path)?;
        let file = fs::OpenOptions::new()
            .access_mode(FILE_READ_ATTRIBUTES)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
            .open(path)?;
        let handle_metadata = file.metadata()?;
        let mut info = std::mem::MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::uninit();
        let mut basic = std::mem::MaybeUninit::<FILE_BASIC_INFO>::uninit();
        // SAFETY: the open file owns a valid HANDLE and each buffer matches its API ABI.
        let ok = unsafe { GetFileInformationByHandle(file.as_raw_handle(), info.as_mut_ptr()) };
        if ok == 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        // SAFETY: the successful call initialized the entire buffer.
        let info = unsafe { info.assume_init() };
        // SAFETY: the open handle and correctly sized FILE_BASIC_INFO buffer are valid.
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
        // SAFETY: the successful call initialized the entire buffer.
        let basic = unsafe { basic.assume_init() };
        let ticks = |value: windows_sys::Win32::Foundation::FILETIME| {
            (u64::from(value.dwHighDateTime) << 32) | u64::from(value.dwLowDateTime)
        };
        let identity = file_identity(path)?;
        Ok(json!({"identity":identity,
            "path_last_write_ticks":path_metadata.last_write_time(),
            "path_creation_ticks":path_metadata.creation_time(),
            "handle_metadata_last_write_ticks":handle_metadata.last_write_time(),
            "handle_metadata_creation_ticks":handle_metadata.creation_time(),
            "by_handle_last_write_ticks":ticks(info.ftLastWriteTime),
            "by_handle_creation_ticks":ticks(info.ftCreationTime),
            "basic_last_write_ticks":basic.LastWriteTime,"basic_change_ticks":basic.ChangeTime,
            "basic_creation_ticks":basic.CreationTime}))
    }
    #[cfg(not(windows))]
    Ok(json!({"identity":file_identity(path)?}))
}

fn main() -> Result<()> {
    let arguments: Vec<_> = std::env::args_os().skip(1).collect();
    if arguments.len() == 2 && arguments[0] == "--identity" {
        println!(
            "{}",
            serde_json::to_string(&metadata_diagnostic(Path::new(&arguments[1]))?)?
        );
        return Ok(());
    }
    let folder = tempfile::tempdir()?;
    let mut cases = Vec::new();
    for index in 0..256 {
        let path = folder.path().join(format!("same-length-{index}.mp4"));
        fs::write(&path, b"original")?;
        let asset = AssetRef::inspect(&path, 1)?;
        // Intentionally identical to the Windows integration failure: no sleep,
        // flush workaround, metadata query or changed length between these calls.
        fs::write(&path, b"changed!")?;
        let verification = asset.verify();
        let diagnostic = metadata_diagnostic(&path)?;
        let actual = format!("{:x}", Sha256::digest(fs::read(&path)?));
        cases.push(json!({"index":index,"captured_sha256":asset.sha256,
            "actual_sha256":actual,"rejected":verification.is_err(),
            "error":verification.err().map(|error|error.to_string()),"after":diagnostic}));
    }
    let accepted_changes = cases
        .iter()
        .filter(|case| case["rejected"] == false)
        .count();
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({"implementation":"native",
        "os":std::env::consts::OS,"same_length_rewrites":cases.len(),
        "accepted_changes":accepted_changes,"cases":cases}))?
    );
    Ok(())
}
