//! SRT file I/O around the shared, Python-compatible domain parser.
use crate::Result;
use std::{fs, path::Path};
pub fn trim_srt(source: &Path, target: &Path, start: f64, end: Option<f64>) -> Result<bool> {
    let raw = fs::read_to_string(source)?;
    let raw = raw.strip_prefix('\u{feff}').unwrap_or(&raw);
    let captions = douyin_domain::subtitles::parse_srt(raw)
        .map_err(|e| crate::MediaError::new(&e.kind, e.message))?;
    let clipped = douyin_domain::subtitles::trim_captions(&captions, start, end)
        .map_err(|e| crate::MediaError::new(&e.kind, e.message))?;
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?
    }
    let mut file =
        tempfile::NamedTempFile::new_in(target.parent().unwrap_or_else(|| Path::new(".")))?;
    use std::io::Write;
    file.write_all(douyin_domain::subtitles::format_srt(&clipped).as_bytes())?;
    file.as_file().sync_all()?;
    file.persist(target)
        .map_err(|e| crate::MediaError::from(e.error))?;
    Ok(!clipped.is_empty())
}
