use crate::CancelToken;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fmt::{Display, Formatter};
use std::path::PathBuf;
use std::time::Duration;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ErrorKind {
    Validation,
    Type,
    Permission,
    Http,
    Network,
    Io,
    Json,
    Cancelled,
    ReceiptUncertain,
    Reconciliation,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Error {
    pub kind: ErrorKind,
    pub message: String,
    pub status: Option<u16>,
    pub partial_posts: Vec<crate::postiz::ProviderPost>,
}
impl Error {
    pub fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            status: None,
            partial_posts: Vec::new(),
        }
    }
    pub fn validation(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Validation, message)
    }
    pub fn cancelled() -> Self {
        Self::new(ErrorKind::Cancelled, "Đã hủy tác vụ.")
    }
    pub fn definitive(&self) -> bool {
        matches!(self.kind, ErrorKind::Validation | ErrorKind::Json)
            || self.status.is_some_and(|s| (400..500).contains(&s))
    }
}
impl Display for Error {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for Error {}
impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Self::new(ErrorKind::Io, e.to_string())
    }
}
impl From<serde_json::Error> for Error {
    fn from(e: serde_json::Error) -> Self {
        Self::new(ErrorKind::Json, e.to_string())
    }
}

pub fn check_cancelled(cancel: &CancelToken) -> Result<()> {
    cancel.check().map_err(|_| Error::cancelled())
}

#[derive(Clone, Debug)]
pub enum RequestBody {
    Empty,
    Json(Value),
    Upload { path: PathBuf, filename: String },
}
#[derive(Clone, Debug)]
pub struct HttpRequest {
    pub method: &'static str,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub query: Vec<(String, String)>,
    pub body: RequestBody,
    pub timeout: Duration,
}
#[derive(Clone, Debug)]
pub struct HttpResponse {
    pub status: u16,
    pub body: Vec<u8>,
}
impl HttpResponse {
    pub fn json(&self) -> Result<Value> {
        Ok(serde_json::from_slice(&self.body)?)
    }
    pub fn ensure_success(self) -> Result<Self> {
        if !(200..300).contains(&self.status) {
            let mut error = Error::new(ErrorKind::Http, format!("HTTP {}", self.status));
            error.status = Some(self.status);
            return Err(error);
        }
        Ok(self)
    }
}

/// Replaceable for deterministic local tests. Production uses the real HTTPS client.
pub trait HttpTransport: Send + Sync {
    fn send(&self, request: HttpRequest) -> Result<HttpResponse>;
}

pub struct ReqwestTransport {
    client: reqwest::blocking::Client,
}
impl ReqwestTransport {
    pub fn new() -> Result<Self> {
        let client = reqwest::blocking::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(120))
            .build()
            .map_err(|e| Error::new(ErrorKind::Network, e.to_string()))?;
        Ok(Self { client })
    }
}
impl HttpTransport for ReqwestTransport {
    fn send(&self, request: HttpRequest) -> Result<HttpResponse> {
        let method = reqwest::Method::from_bytes(request.method.as_bytes())
            .map_err(|e| Error::validation(e.to_string()))?;
        let mut call = self
            .client
            .request(method, &request.url)
            .timeout(request.timeout)
            .query(&request.query);
        for (key, value) in request.headers {
            call = call.header(key, value);
        }
        call = match request.body {
            RequestBody::Empty => call,
            RequestBody::Json(value) => call.json(&value),
            RequestBody::Upload { path, filename } => {
                let file = std::fs::File::open(path)?;
                let part = reqwest::blocking::multipart::Part::reader(file)
                    .file_name(filename)
                    .mime_str("video/mp4")
                    .map_err(|e| Error::validation(e.to_string()))?;
                call.multipart(reqwest::blocking::multipart::Form::new().part("file", part))
            }
        };
        let response = call
            .send()
            .map_err(|e| Error::new(ErrorKind::Network, e.to_string()))?;
        let status = response.status().as_u16();
        let bytes = response
            .bytes()
            .map_err(|e| Error::new(ErrorKind::Network, e.to_string()))?;
        Ok(HttpResponse {
            status,
            body: bytes.to_vec(),
        })
    }
}
