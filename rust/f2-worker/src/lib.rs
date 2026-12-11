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

/// Preserve the original public-URL boundary, including explicit port zero.
pub fn validate_source_url(source: &str, mode: Mode) -> Result<()> {
    let source: String = source
        .trim_start_matches(|c: char| c <= ' ')
        .chars()
        .filter(|c| !matches!(c, '\n' | '\r' | '\t'))
        .collect();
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
    let (host, port) = match host_port.rsplit_once(':') {
        Some((host, port)) if !host.contains(':') => (host, Some(port)),
        _ => (host_port, None),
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
    let quote = if value.contains('\'') && !value.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut output = String::from(quote);
    for c in value.chars() {
        if c == quote || c == '\\' {
            output.push('\\');
        }
        output.push(c);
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
