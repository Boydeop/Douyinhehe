//! Build-time checked extraction of native NumPy math assets; never runs Python.
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    time::Duration,
};

fn digest(path: &Path) -> Result<String> {
    let mut file = fs::File::open(path)?;
    let mut hash = Sha256::new();
    let mut buffer = [0; 65536];
    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        hash.update(&buffer[..count]);
    }
    Ok(format!("{:x}", hash.finalize()))
}
fn required<'a>(value: &'a Value, key: &str) -> Result<&'a str> {
    value[key]
        .as_str()
        .with_context(|| format!("Missing asset field {key}"))
}
fn selection() -> Result<(&'static str, &'static str)> {
    if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Ok(("linux_x86_64", "linux-x86_64"))
    } else if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        Ok(("windows_x86_64", "windows-x86_64"))
    } else {
        bail!("Native ASR math asset is not pinned for this platform");
    }
}
fn wheel(pin: &Value, cache: &Path) -> Result<PathBuf> {
    fs::create_dir_all(cache)?;
    let name = required(pin, "wheel")?;
    ensure!(
        Path::new(name).file_name().and_then(|n| n.to_str()) == Some(name),
        "Invalid wheel basename"
    );
    let path = cache.join(name);
    let expected = required(pin, "wheel_sha256")?;
    if path.is_file() && digest(&path)? == expected {
        return Ok(path);
    }
    let client = reqwest::blocking::Client::builder()
        .https_only(true)
        .timeout(Duration::from_secs(240))
        .build()?;
    let mut response = client
        .get(required(pin, "url")?)
        .send()?
        .error_for_status()?;
    let mut staged = tempfile::NamedTempFile::new_in(cache)?;
    std::io::copy(&mut response, staged.as_file_mut())?;
    staged.flush()?;
    staged.as_file().sync_all()?;
    ensure!(
        digest(staged.path())? == expected,
        "Pinned NumPy wheel digest mismatch"
    );
    staged.persist(&path).map_err(|e| e.error)?;
    Ok(path)
}
fn extract(archive: &mut zip::ZipArchive<fs::File>, member: &str, output: &Path) -> Result<()> {
    let mut file = archive
        .by_name(member)
        .with_context(|| format!("Missing pinned wheel member {member}"))?;
    let parent = output.parent().context("Output has no parent")?;
    fs::create_dir_all(parent)?;
    let mut staged = tempfile::NamedTempFile::new_in(parent)?;
    std::io::copy(&mut file, staged.as_file_mut())?;
    staged.flush()?;
    staged.as_file().sync_all()?;
    staged.persist(output).map_err(|e| e.error)?;
    Ok(())
}
fn prepare(output: &Path, cache: &Path, root: &Path) -> Result<Value> {
    let assets: Value = serde_json::from_slice(&fs::read(root.join("ASSETS.json"))?)?;
    ensure!(
        assets["numpy_version"] == "2.5.5",
        "Unreviewed NumPy version"
    );
    let (key, platform) = selection()?;
    let pin = &assets[key];
    let archive = wheel(pin, cache)?;
    fs::create_dir_all(output)?;
    let output = fs::canonicalize(output)?;
    let member = required(pin, "native_member")?;
    let basename = Path::new(member)
        .file_name()
        .and_then(|v| v.to_str())
        .context("Invalid native member basename")?;
    let native = output.join(basename);
    let mut zipped = zip::ZipArchive::new(fs::File::open(&archive)?)?;
    extract(&mut zipped, member, &native)?;
    ensure!(
        digest(&native)? == required(pin, "native_sha256")?,
        "Pinned native OpenBLAS digest mismatch"
    );
    let notices = output.join("notices");
    let wheel_notice = notices.join("NUMPY-2.5.5-WHEEL-LICENSE.txt");
    extract(
        &mut zipped,
        "numpy-2.5.5.dist-info/licenses/LICENSE.txt",
        &wheel_notice,
    )?;
    let svml_notice = notices.join("SVML-BSD-3-Clause.txt");
    fs::copy(root.join("licenses/SVML-BSD-3-Clause.txt"), &svml_notice)?;
    let license_files = [&wheel_notice,&svml_notice].into_iter().map(|path|->Result<Value>{
        Ok(json!({"path":format!("notices/{}",path.file_name().and_then(|v|v.to_str()).context("Invalid notice basename")?),"sha256":digest(path)?,"bytes":fs::metadata(path)?.len()}))
    }).collect::<Result<Vec<_>>>()?;
    let manifest = json!({"schema":"douyinhehe/asr-math-runtime@1","numpy_version":"2.5.5","platform":platform,"wheel_filename":required(pin,"wheel")?,"wheel_url":required(pin,"url")?,"wheel_sha256":required(pin,"wheel_sha256")?,"native_file":basename,"native_member":member,"native_sha256":required(pin,"native_sha256")?,"native_bytes":fs::metadata(&native)?.len(),"abi":required(pin,"abi")?,"openblas_version":required(pin,"openblas_version")?,"python_runtime_required":false,"notices":license_files});
    let manifest_path = output.join("asr-math-runtime.json");
    let mut staged = tempfile::NamedTempFile::new_in(&output)?;
    staged.write_all(&serde_json::to_vec_pretty(&manifest)?)?;
    staged.flush()?;
    staged.as_file().sync_all()?;
    staged.persist(&manifest_path).map_err(|e| e.error)?;
    Ok(
        json!({"runtime_manifest":manifest_path,"blas":native,"native_sha256":required(pin,"native_sha256")?,"platform":platform}),
    )
}
fn main() -> Result<()> {
    let mut args = env::args_os().skip(1);
    let mut output = None;
    let mut cache = None;
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--output") => output = args.next().map(PathBuf::from),
            Some("--cache") => cache = args.next().map(PathBuf::from),
            _ => bail!("Usage: douyin_asr_math_prepare --output DIR [--cache DIR]"),
        }
    }
    let output = output.context("Missing --output")?;
    let cache = cache.unwrap_or_else(|| output.join("download-cache"));
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .context("Missing math crate root")?;
    println!("{}", prepare(&output, &cache, root)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn extracts_only_named_member_and_rejects_absent_member() -> Result<()> {
        let root = tempfile::tempdir()?;
        let archive = root.path().join("fixture.zip");
        let mut writer = zip::ZipWriter::new(fs::File::create(&archive)?);
        writer.start_file("numpy.libs/exact.dll", zip::write::FileOptions::default())?;
        writer.write_all(b"native bytes")?;
        writer.start_file("ignored.py", zip::write::FileOptions::default())?;
        writer.write_all(b"not a runtime asset")?;
        writer.finish()?;
        let mut zipped = zip::ZipArchive::new(fs::File::open(archive)?)?;
        let target = root.path().join("output/exact.dll");
        extract(&mut zipped, "numpy.libs/exact.dll", &target)?;
        assert_eq!(fs::read(&target)?, b"native bytes");
        assert!(!root.path().join("output/ignored.py").exists());
        assert!(extract(&mut zipped, "missing", &target).is_err());
        assert_eq!(fs::read(target)?, b"native bytes");
        Ok(())
    }
    #[test]
    fn pinned_wheel_cache_requires_exact_bytes() -> Result<()> {
        let root = tempfile::tempdir()?;
        let cached = root.path().join("fixture.whl");
        fs::write(&cached, b"verified bytes")?;
        let expected = digest(&cached)?;
        let pin = json!({"wheel":"fixture.whl","wheel_sha256":expected,"url":"http://must-not-fetch.invalid/fixture"});
        assert_eq!(wheel(&pin, root.path())?, cached);
        fs::write(&cached, b"changed")?;
        assert!(wheel(&pin, root.path()).is_err());
        assert!(wheel(&json!({"wheel":"../fixture.whl"}), root.path()).is_err());
        Ok(())
    }
}
