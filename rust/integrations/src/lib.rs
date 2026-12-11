//! Native HTTP integrations. Original Python modules are never loaded by this crate.
#![forbid(unsafe_code)]

pub mod channels;
pub mod gemini;
pub mod postiz;
pub mod recording;
pub mod submissions;
pub mod transport;

pub use douyin_runtime::CancelToken;
pub use postiz::{PostizClient, ProviderPost, ScheduleResult, parse_created_posts};
pub use transport::{
    Error, ErrorKind, HttpRequest, HttpResponse, HttpTransport, RequestBody, Result,
};

fn storage_error(error: anyhow::Error) -> Error {
    if let Some(source) = error.downcast_ref::<douyin_storage::DataError>() {
        let kind = match source.kind {
            "ValueError" => ErrorKind::Validation,
            "TypeError" => ErrorKind::Type,
            "PermissionError" => ErrorKind::Permission,
            _ => ErrorKind::Io,
        };
        return Error::new(kind, source.message.clone());
    }
    Error::new(ErrorKind::Io, error.to_string())
}

/// Preserve cancellation and I/O categories at the GUI's asset verification
/// boundary. Converting every verification failure to ValueError would make a
/// cancelled or uncertain request incorrectly safe to retry in the ledger.
pub fn classify_asset_error(error: anyhow::Error) -> Error {
    if matches!(
        error.downcast_ref::<douyin_runtime::RuntimeError>(),
        Some(douyin_runtime::RuntimeError::Cancelled { .. })
    ) {
        return Error::cancelled();
    }
    storage_error(error)
}
