//! Application-owned F2 protocol in Rust; the separately packaged provider is upstream F2.
use anyhow::{Context, Result, bail};
use clap::{Parser, ValueEnum};
use std::{
    ffi::OsString,
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

const SOURCE_ERROR: &str = "Chỉ hỗ trợ URL Douyin HTTPS hoặc link chia sẻ chính thức";
const REQUEST_ERROR: &str = "Cần URL, thư mục và số lượng video từ 0 đến 5000";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ValueEnum)]
pub enum Mode {
    One,
    #[default]
    Post,
}
impl Mode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::One => "one",
            Self::Post => "post",
        }
    }
}

#[derive(Debug, Parser)]
#[command(name = "DouyinF2Worker", about = "Douyinhehe channel downloader")]
pub struct Args {
    #[arg(long)]
    pub doctor: bool,
    #[arg(long, value_enum, default_value = "post")]
    pub mode: Mode,
    #[arg(long)]
    pub url: Option<String>,
    #[arg(long)]
    pub path: Option<PathBuf>,
    #[arg(long, default_value = "50", allow_hyphen_values = true, value_parser = parse_counts)]
    pub max_counts: num_bigint::BigInt,
    #[arg(long)]
    pub result_file: Option<PathBuf>,
}

/// argparse's int conversion accepts Python decimal digits and separators and
/// arbitrary precision, even when --doctor later ignores this option.
pub fn parse_counts(source: &str) -> std::result::Result<num_bigint::BigInt, String> {
    let fail = || format!("invalid int value: {}", python_repr(source));
    let text =
        source.trim_matches(|c: char| c.is_whitespace() && !('\u{1c}'..='\u{1f}').contains(&c));
    let (sign, digits) = text.strip_prefix('+').map_or_else(
        || {
            text.strip_prefix('-')
                .map_or(("", text), |text| ("-", text))
        },
        |text| ("", text),
    );
    let mut output = String::from(sign);
    let mut digit = false;
    for ch in digits.chars() {
        if let Some(value) = douyin_domain::text::decimal_digit(ch) {
            output.push(char::from(b'0' + value));
            digit = true;
        } else if ch == '_' && digit {
            digit = false;
        } else {
            return Err(fail());
        }
    }
    if !digit {
        return Err(fail());
    }
    output.parse().map_err(|_| fail())
}

fn split_authority(source: &str) -> Option<&str> {
    let rest = source
        .split_once(':')
        .filter(|(scheme, _)| {
            let mut chars = scheme.chars();
            chars.next().is_some_and(|c| c.is_ascii_alphabetic())
                && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
        })
        .map_or(source, |(_, rest)| rest);
    rest.strip_prefix("//")
        .map(|rest| rest.split(['/', '?', '#']).next().unwrap_or(""))
}

fn validate_normalized_authority(source: &str) -> Result<()> {
    use unicode_normalization::UnicodeNormalization;
    let Some(authority) = split_authority(source) else {
        return Ok(());
    };
    if authority.is_ascii() {
        return Ok(());
    }
    let clean: String = authority
        .chars()
        .filter(|c| !matches!(c, '@' | ':' | '#' | '?'))
        .collect();
    let normalized: String = clean.nfkc().collect();
    if clean != normalized && normalized.contains(['/', '?', '#', '@', ':']) {
        bail!("netloc '{authority}' contains invalid characters under NFKC normalization");
    }
    Ok(())
}

// urllib validates bracketed authorities while splitting, before checking the
// allowed scheme/host. Preserve that order even for a rejected HTTP/relative URL.
fn validate_bracketed_authority(source: &str) -> Result<()> {
    let Some(authority) = split_authority(source) else {
        return Ok(());
    };
    let open = authority.contains('[');
    let close = authority.contains(']');
    if open != close {
        bail!("Invalid IPv6 URL");
    }
    if !open {
        return Ok(());
    }
    let host_port = authority.rsplit('@').next().unwrap_or("");
    let host = if let Some((before, bracketed)) = host_port.split_once('[') {
        if !before.is_empty() {
            bail!("Invalid IPv6 URL");
        }
        let (host, port) = bracketed.split_once(']').unwrap_or((bracketed, ""));
        if !port.is_empty() && !port.starts_with(':') {
            bail!("Invalid IPv6 URL");
        }
        host
    } else {
        host_port.split(':').next().unwrap_or("")
    };
    if let Some(future) = host.strip_prefix('v') {
        let valid = future.split_once('.').is_some_and(|(version, tail)| {
            !version.is_empty()
                && version.bytes().all(|c| c.is_ascii_hexdigit())
                && !tail.is_empty()
        });
        if !valid {
            bail!("IPvFuture address is invalid");
        }
        return Ok(());
    }
    let (address, scope) = host
        .split_once('%')
        .map_or((host, None), |(a, s)| (a, Some(s)));
    match address.parse::<std::net::IpAddr>() {
        Ok(std::net::IpAddr::V6(_)) if scope.is_none_or(|s| !s.is_empty() && !s.contains('%')) => {
            Ok(())
        }
        Ok(std::net::IpAddr::V4(_)) if scope.is_none() => {
            anyhow::bail!("An IPv4 address cannot be in brackets")
        }
        _ => anyhow::bail!(
            "{} does not appear to be an IPv4 or IPv6 address",
            python_repr(host)
        ),
    }
}

/// Preserve the original public-URL boundary, including explicit port zero.
pub fn validate_source_url(source: &str, mode: Mode) -> Result<()> {
    let source: String = source
        .trim_start_matches(|c: char| c <= ' ')
        .chars()
        .filter(|c| !matches!(c, '\n' | '\r' | '\t'))
        .collect();
    validate_bracketed_authority(&source)?;
    validate_normalized_authority(&source)?;
    let Some((scheme, rest)) = source.split_once(':') else {
        bail!(SOURCE_ERROR);
    };
    if !scheme.eq_ignore_ascii_case("https") {
        bail!(SOURCE_ERROR);
    }
    let Some(rest) = rest.strip_prefix("//") else {
        bail!(SOURCE_ERROR);
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host_port = if let Some((credentials, host)) = authority.rsplit_once('@') {
        // Python's username/password truthiness allows an empty userinfo section.
        if !credentials.is_empty() && credentials != ":" {
            bail!(SOURCE_ERROR);
        }
        host
    } else {
        authority
    };
    let (host, port) = if let Some(bracketed) = host_port.strip_prefix('[') {
        let (host, suffix) = bracketed.split_once(']').unwrap_or((bracketed, ""));
        (host, suffix.strip_prefix(':'))
    } else {
        host_port
            .split_once(':')
            .map_or((host_port, None), |(host, port)| (host, Some(port)))
    };
    if let Some(port) = port.filter(|port| !port.is_empty()) {
        if !port.bytes().all(|c| c.is_ascii_digit()) {
            bail!(
                "Port could not be cast to integer value as {}",
                python_repr(port)
            );
        }
        let port = port.parse::<u64>().context("Port out of range 0-65535")?;
        if port > 65535 {
            bail!("Port out of range 0-65535");
        }
        if port != 0 {
            bail!(SOURCE_ERROR);
        }
    }
    if !matches!(
        host.to_lowercase().as_str(),
        "douyin.com" | "www.douyin.com" | "v.douyin.com" | "v.iesdouyin.com"
    ) {
        bail!(SOURCE_ERROR);
    }
    // Use the standard URL parser for syntax; preserve raw authority checks above,
    // since its default-port/IDNA normalization differs from Python urlsplit.
    let _parsed = url::Url::parse(&source).map_err(|_| anyhow::anyhow!(SOURCE_ERROR))?;
    let path = rest.strip_prefix(authority).unwrap_or("");
    if mode == Mode::Post && !path.starts_with("/user/") {
        bail!("Chế độ post yêu cầu URL hồ sơ Douyin");
    }
    Ok(())
}
fn python_repr(value: &str) -> String {
    use unicode_general_category::{GeneralCategory, get_general_category};
    let quote = if value.contains('\'') && !value.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut output = String::from(quote);
    for ch in value.chars() {
        match ch {
            '\\' => output.push_str("\\\\"),
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            '\t' => output.push_str("\\t"),
            ch if ch == quote => {
                output.push('\\');
                output.push(ch);
            }
            ch if ch != ' '
                && matches!(
                    get_general_category(ch),
                    GeneralCategory::Control
                        | GeneralCategory::Format
                        | GeneralCategory::PrivateUse
                        | GeneralCategory::Unassigned
                        | GeneralCategory::LineSeparator
                        | GeneralCategory::ParagraphSeparator
                        | GeneralCategory::SpaceSeparator
                ) =>
            {
                let code = u32::from(ch);
                if code <= 0xff {
                    output.push_str(&format!("\\x{code:02x}"));
                } else if code <= 0xffff {
                    output.push_str(&format!("\\u{code:04x}"));
                } else {
                    output.push_str(&format!("\\U{code:08x}"));
                }
            }
            ch => output.push(ch),
        }
    }
    output.push(quote);
    output
}

/// The app passes a fresh, private session directory for each invocation.
/// Symlink files must resolve inside it; symlink directories are never traversed.
pub fn write_results(folder: &Path, result_file: &Path) -> Result<()> {
    let root = if folder.exists() {
        dunce::canonicalize(folder)?
    } else {
        folder.to_owned()
    };
    let mut files = Vec::new();
    for entry in walkdir::WalkDir::new(folder)
        .follow_links(false)
        .min_depth(1)
    {
        // Path.rglob silently skips directories that cannot be scanned.
        let entry = match entry {
            Ok(entry) => entry,
            Err(error)
                if error.io_error().is_some_and(|e| {
                    matches!(
                        e.kind(),
                        std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::NotFound
                    )
                }) =>
            {
                continue;
            }
            Err(error) => return Err(error.into()),
        };
        let path = entry.path();
        let extension = path.extension().and_then(|v| v.to_str());
        let mp4 = if cfg!(windows) {
            extension.is_some_and(|v| v.eq_ignore_ascii_case("mp4"))
        } else {
            extension == Some("mp4")
        };
        if !mp4 || !path.is_file() {
            continue;
        }
        if path.metadata()?.len() >= 1024 {
            let resolved = dunce::canonicalize(path)?;
            if let Ok(relative) = resolved.strip_prefix(&root) {
                let text = relative
                    .to_str()
                    .ok_or_else(|| anyhow::anyhow!("F2 result path is not UTF-8"))?;
                files.push(text.to_owned());
            }
        }
        if files.len() > 5000 {
            bail!("F2 result exceeds 5000 videos");
        }
    }
    files.sort();
    let values: Vec<String> = files
        .iter()
        .map(serde_json::to_string)
        .collect::<std::result::Result<_, _>>()?;
    let payload = format!("{{\"version\": 1, \"files\": [{}]}}", values.join(", "));
    let parent = result_file
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;
    let mut temporary = tempfile::Builder::new()
        .suffix(".tmp")
        .tempfile_in(parent)?;
    temporary.write_all(payload.as_bytes())?;
    temporary.flush()?;
    temporary.as_file().sync_all()?;
    temporary.persist(result_file)?;
    Ok(())
}

/// Bundle-generated version metadata is used only when its hash matches the
/// actual upstream provider executable. A stale or malformed metafile is an error.
pub fn provider_version(engine: &Path) -> Result<String> {
    use sha2::{Digest, Sha256};
    use std::io::Read;
    let metadata = engine.with_extension("version.json");
    let bytes = match fs::read(&metadata) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok("unknown".into()),
        Err(error) => return Err(error.into()),
    };
    let value: serde_json::Value = serde_json::from_slice(&bytes)?;
    let version = value["version"]
        .as_str()
        .filter(|v| !v.is_empty())
        .ok_or_else(|| anyhow::anyhow!("F2 provider version metadata is invalid"))?;
    let expected = value["sha256"]
        .as_str()
        .ok_or_else(|| anyhow::anyhow!("F2 provider version metadata has no hash"))?;
    let mut file = fs::File::open(engine)?;
    let mut hash = Sha256::new();
    let mut buffer = [0; 65536];
    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        hash.update(&buffer[..count]);
    }
    if format!("{:x}", hash.finalize()) != expected {
        bail!("F2 provider version metadata does not match executable");
    }
    Ok(version.into())
}

pub fn discover_engine() -> Result<PathBuf> {
    if let Some(path) = std::env::var_os("DOUYINHEHE_F2_ENGINE") {
        return Ok(path.into());
    }
    let executable = std::env::current_exe()?;
    let directory = executable
        .parent()
        .ok_or_else(|| anyhow::anyhow!("Worker path has no parent"))?;
    Ok(directory.join(if cfg!(windows) {
        "F2Engine.exe"
    } else {
        "F2Engine"
    }))
}

pub fn provider_args(args: &Args, folder: &Path) -> Result<Vec<OsString>> {
    let url = args
        .url
        .as_ref()
        .filter(|v| !v.is_empty())
        .ok_or_else(|| anyhow::anyhow!(REQUEST_ERROR))?;
    let mut cli = vec![
        "dy".into(),
        "--mode".into(),
        args.mode.as_str().into(),
        "--url".into(),
        url.into(),
        "--path".into(),
        folder.into(),
    ];
    if args.mode == Mode::Post && args.max_counts != num_bigint::BigInt::from(0) {
        cli.extend(["--max-counts".into(), args.max_counts.to_string().into()]);
    }
    Ok(cli)
}

pub fn validate_request(args: &Args) -> Result<()> {
    if args.doctor {
        return Ok(());
    }
    let url = args
        .url
        .as_ref()
        .filter(|v| !v.is_empty())
        .ok_or_else(|| anyhow::anyhow!(REQUEST_ERROR))?;
    if args.path.as_ref().is_none_or(|v| v.as_os_str().is_empty())
        || args
            .result_file
            .as_ref()
            .is_none_or(|v| v.as_os_str().is_empty())
        || (args.max_counts < num_bigint::BigInt::from(0)
            || args.max_counts > num_bigint::BigInt::from(5000))
    {
        bail!(REQUEST_ERROR);
    }
    validate_source_url(url, args.mode)
}

pub fn run(args: Args, engine: &Path) -> Result<i32> {
    validate_request(&args)?;
    if args.doctor {
        let version = provider_version(engine)?;
        let status = Command::new(engine)
            .env("PYTHONIOENCODING", "utf-8:replace")
            .args(["dy", "--help"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .with_context(|| format!("Cannot run F2 provider: {}", engine.display()))?;
        if !status.success() {
            bail!("Thiếu lệnh Douyin trong bản đóng gói F2.");
        }
        println!("F2/Douyin command ready: {version}");
        return Ok(0);
    }
    let folder = args
        .path
        .as_ref()
        .filter(|v| !v.as_os_str().is_empty())
        .ok_or_else(|| anyhow::anyhow!(REQUEST_ERROR))?;
    let result = args
        .result_file
        .as_ref()
        .filter(|v| !v.as_os_str().is_empty())
        .ok_or_else(|| anyhow::anyhow!(REQUEST_ERROR))?;
    fs::create_dir_all(folder)?;
    let folder = dunce::canonicalize(folder)?;
    let cli = provider_args(&args, &folder)?;
    // Inherit the parent's process group/job and all provider output. The native
    // app's process-tree cancellation owns both wrapper and provider; never detach.
    let status = Command::new(engine)
        .env("PYTHONIOENCODING", "utf-8:replace")
        .args(cli)
        .status()
        .with_context(|| format!("Cannot run F2 provider: {}", engine.display()))?;
    if !status.success() {
        return Ok(status.code().unwrap_or(1));
    }
    write_results(&folder, result)?;
    Ok(0)
}
