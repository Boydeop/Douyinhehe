//! Windows SAPI automation through native COM; scoped to the owning worker thread.
use super::SystemVoice;
use crate::{MediaError, Result, render::MediaContext};
use std::{
    fs,
    path::{Path, PathBuf},
};
use windows::{
    Win32::{
        Foundation::VARIANT_FALSE,
        Media::Speech::{
            ISpeechBaseStream, ISpeechFileStream, ISpeechObjectToken, ISpeechVoice,
            SSFMCreateForWrite, SVSFPurgeBeforeSpeak, SVSFlagsAsync, SpFileStream, SpVoice,
        },
        System::Com::{
            CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
        },
    },
    core::{BSTR, Interface},
};
fn error(e: windows::core::Error) -> MediaError {
    MediaError::runtime(format!("Windows SAPI: {e}"))
}
struct Apartment;
impl Apartment {
    fn new() -> Result<Self> {
        // SAFETY: every public operation owns this initialization and all COM objects remain on this thread until before the matching uninitialize.
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED)
                .ok()
                .map_err(error)?
        };
        Ok(Self)
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: Apartment is created only after successful CoInitializeEx and is never moved to another thread.
        unsafe { CoUninitialize() }
    }
}
fn enumerate(voice: &ISpeechVoice) -> Result<Vec<(ISpeechObjectToken, SystemVoice)>> {
    // SAFETY: voice is a live COM object in this worker's initialized apartment; BSTR parameters and returned interfaces are owned for the call duration.
    unsafe {
        let tokens = voice.GetVoices(&BSTR::new(), &BSTR::new()).map_err(error)?;
        let count = tokens.Count().map_err(error)?;
        let mut result = Vec::new();
        for i in 0..count {
            let token = tokens.Item(i).map_err(error)?;
            let id = token.Id().map_err(error)?.to_string();
            let name = token.GetDescription(0).map_err(error)?.to_string();
            let languages = token
                .GetAttribute(&BSTR::from("Language"))
                .map_err(error)?
                .to_string()
                .split(';')
                .map(|code| {
                    if code.eq_ignore_ascii_case("42a") {
                        "vi-VN".to_owned()
                    } else {
                        code.to_owned()
                    }
                })
                .collect();
            result.push((
                token,
                SystemVoice {
                    id,
                    name,
                    languages,
                },
            ));
        }
        Ok(result)
    }
}
pub fn system_voices() -> Result<Vec<SystemVoice>> {
    let _apartment = Apartment::new()?;
    // SAFETY: CoInitializeEx succeeded, SpVoice is the documented SAPI class and the typed interface owns its COM reference.
    let voice: ISpeechVoice =
        unsafe { CoCreateInstance(&SpVoice, None, CLSCTX_ALL).map_err(error)? };
    Ok(enumerate(&voice)?.into_iter().map(|(_, v)| v).collect())
}
pub fn system_voice(
    ctx: &MediaContext,
    text: &str,
    target: &Path,
    voice_id: &str,
) -> Result<PathBuf> {
    if text.trim().is_empty() {
        return Err(MediaError::value("Không có nội dung để đọc."));
    }
    ctx.check()?;
    let _apartment = Apartment::new()?;
    // SAFETY: all SAPI interfaces are used only in this initialized owning apartment; the class GUID selects the interface required by CoCreateInstance.
    let voice: ISpeechVoice =
        unsafe { CoCreateInstance(&SpVoice, None, CLSCTX_ALL).map_err(error)? };
    let voices = enumerate(&voice)?;
    let selected = if voice_id.is_empty() {
        voices
            .iter()
            .find(|(_, v)| {
                v.languages.iter().any(|l| l.to_lowercase().contains("vi"))
                    || v.name.to_lowercase().contains("vietnam")
            })
            .map(|(token, _)| token)
            .ok_or_else(|| {
                MediaError::runtime(
                    "Windows chưa cài giọng đọc tiếng Việt. Không tự chọn giọng sai ngôn ngữ.",
                )
            })?
    } else {
        voices
            .iter()
            .find(|(_, v)| v.id == voice_id)
            .map(|(token, _)| token)
            .ok_or_else(|| MediaError::value("Không tìm thấy giọng đã chọn."))?
    };
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?
    }
    let filename = target
        .to_str()
        .ok_or_else(|| MediaError::value("Đường dẫn TTS không hợp lệ."))?;
    // SAFETY: selected is a live enumerated token; file stream remains owned through synthesis and is closed before returning. Calls use native SAPI automation signatures.
    unsafe {
        voice.putref_Voice(selected).map_err(error)?;
        let id = selected.Id().map_err(error)?.to_string();
        let coefficient = if id.ends_with("\\MSSam") {
            137.89_f64
        } else if id.ends_with("\\MSMike") {
            154.37_f64
        } else {
            156.63_f64
        };
        voice
            .SetRate((200.0_f64 / coefficient).log(1.11_f64) as i32)
            .map_err(error)?;
        let stream: ISpeechFileStream =
            CoCreateInstance(&SpFileStream, None, CLSCTX_ALL).map_err(error)?;
        stream
            .Open(&BSTR::from(filename), SSFMCreateForWrite, VARIANT_FALSE)
            .map_err(error)?;
        let result = (|| -> Result<()> {
            let output: ISpeechBaseStream = stream.cast().map_err(error)?;
            voice.putref_AudioOutputStream(&output).map_err(error)?;
            voice
                .Speak(&BSTR::from(text), SVSFlagsAsync)
                .map_err(error)?;
            loop {
                if ctx.cancel.is_cancelled() {
                    let _ = voice.Speak(&BSTR::new(), SVSFPurgeBeforeSpeak);
                    return ctx.check();
                }
                if voice.WaitUntilDone(100).map_err(error)?.as_bool() {
                    break;
                }
            }
            Ok(())
        })();
        let close = stream.Close().map_err(error);
        result?;
        close?;
    }
    if fs::metadata(target).map(|m| m.len()).unwrap_or(0) == 0 {
        return Err(MediaError::runtime("TTS không tạo được file âm thanh."));
    }
    Ok(target.to_owned())
}
