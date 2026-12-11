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
            "ValueError" | "TypeError" => ErrorKind::Validation,
            "PermissionError" => ErrorKind::Permission,
            _ => ErrorKind::Io,
        };
        return Error::new(kind, source.message.clone());
    }
    Error::new(ErrorKind::Io, error.to_string())
}
