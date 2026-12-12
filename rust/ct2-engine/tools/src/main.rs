//! Build-time preparation only. This executable is not part of product runtime.
use anyhow::{Context, Result, bail, ensure};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    io::Read,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

fn sha(path: &Path) -> Result<String> {
    let mut file = fs::File::open(path)?;
    let mut hash = Sha256::new();
    // Keep the original 1 MiB streaming chunk on the heap: Windows main
    // threads have a 1 MiB stack, before any caller frames or SHA state.
    let mut data = vec![0_u8; 1024 * 1024];
    loop {
        let count = file.read(&mut data)?;
        if count == 0 {
            break;
        }
        hash.update(&data[..count]);
    }
    Ok(format!("{:x}", hash.finalize()))
}
struct Pin {
    wheel: &'static str,
    sha: &'static str,
    files: Vec<&'static str>,
}
fn pin() -> Result<Pin> {
    if cfg!(all(windows, target_arch = "x86_64")) {
        Ok(Pin {
            wheel: "ctranslate2-4.9.1-cp312-cp312-win_amd64.whl",
            sha: "627aeb62a3a5a27266f9ebae820189c12eea8db713c8c202ea331c9ec47effcf",
            files: vec![
                "ctranslate2/ctranslate2.dll",
                "ctranslate2/libiomp5md.dll",
                "ctranslate2/cudnn64_9.dll",
            ],
        })
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Ok(Pin {
            wheel: "ctranslate2-4.9.1-cp312-cp312-manylinux_2_27_x86_64.manylinux_2_28_x86_64.whl",
            sha: "18fe1f6a241265b1269ad087f613d7b0fc0d8aac44b3e6eeb36285339918e336",
            files: vec![
                "ctranslate2.libs/libctranslate2-5cf58fc0.so.4.9.1",
                "ctranslate2.libs/libgomp-e985bcbb.so.1.0.0",
            ],
        })
    } else {
        bail!("Unpinned native engine platform")
    }
}
fn bounded_output(bytes: &[u8], budget: usize) -> String {
    let text = String::from_utf8_lossy(bytes);
    if text.len() <= budget {
        return text.into_owned();
    }
    let mut head = budget / 2;
    while !text.is_char_boundary(head) {
        head -= 1;
    }
    let mut tail = text.len() - budget / 2;
    while !text.is_char_boundary(tail) {
        tail += 1;
    }
    format!(
        "{}\n[... output shortened; full bytes retained in log ...]\n{}",
        &text[..head],
        &text[tail..]
    )
}
fn run(command: &mut Command, name: &str, out: &Path) -> Result<()> {
    let invocation = json!({
        "program": command.get_program().to_string_lossy(),
        "args": command.get_args().map(|v|v.to_string_lossy().into_owned()).collect::<Vec<_>>(),
        "cwd": command.get_current_dir().map(|v|v.to_string_lossy().into_owned()),
        "environment_overrides": command.get_envs().map(|(k,v)|
            (k.to_string_lossy().into_owned(),v.map(|v|v.to_string_lossy().into_owned())))
            .collect::<std::collections::BTreeMap<_,_>>(),
    });
    fs::write(
        out.join(format!("{name}.command.json")),
        serde_json::to_vec_pretty(&invocation)?,
    )?;
    let output = command
        .output()
        .with_context(|| format!("Start {name}: {invocation}"))?;
    fs::write(out.join(format!("{name}.stdout.txt")), &output.stdout)?;
    fs::write(out.join(format!("{name}.stderr.txt")), &output.stderr)?;
    ensure!(
        output.status.success(),
        "{name} failed (status {}); see {}\nCommand: {}\nstdout (bounded):\n{}\nstderr (bounded):\n{}",
        output.status,
        out.display(),
        bounded_output(invocation.to_string().as_bytes(), 2048),
        bounded_output(&output.stdout, 4096),
        bounded_output(&output.stderr, 4096)
    );
    Ok(())
}
fn verify_headers(root: &Path) -> Result<serde_json::Value> {
    let folder = root.join("vendor/ctranslate2-4.9.1");
    let manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(folder.join("provenance.json"))?)?;
    ensure!(
        manifest["revision"] == "88e735ac42a2a97c7c10daec4e7ce9db49edf562",
        "Unpinned header revision"
    );
    for (name, expected) in manifest["files"]
        .as_object()
        .context("Missing header hash manifest")?
    {
        ensure!(
            sha(&folder.join(name))? == expected.as_str().context("Invalid header digest")?,
            "Header changed: {name}"
        );
    }
    Ok(manifest)
}
fn wheel(pin: &Pin, cache: &Path) -> Result<PathBuf> {
    fs::create_dir_all(cache)?;
    let path = cache.join(pin.wheel);
    if path.is_file() && sha(&path)? == pin.sha {
        return Ok(path);
    }
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(300))
        .build()?;
    let metadata: serde_json::Value = client
        .get("https://pypi.org/pypi/ctranslate2/4.9.1/json")
        .send()?
        .error_for_status()?
        .json()?;
    let item = metadata["urls"]
        .as_array()
        .context("PyPI file list missing")?
        .iter()
        .find(|item| item["filename"] == pin.wheel)
        .context("Pinned wheel missing")?;
    ensure!(
        item["digests"]["sha256"] == pin.sha,
        "PyPI metadata changed pinned wheel digest"
    );
    let url = item["url"].as_str().context("Missing wheel URL")?;
    ensure!(
        url.starts_with("https://files.pythonhosted.org/"),
        "Unexpected wheel host"
    );
    let mut response = client.get(url).send()?.error_for_status()?;
    let staged = cache.join(format!("{}.part", pin.wheel));
    let mut target = fs::File::create(&staged)?;
    std::io::copy(&mut response, &mut target)?;
    target.sync_all()?;
    ensure!(sha(&staged)? == pin.sha, "Downloaded wheel digest mismatch");
    if path.exists() {
        fs::remove_file(&path)?;
    }
    fs::rename(staged, &path)?;
    Ok(path)
}

#[derive(Debug)]
struct Export {
    name: String,
    data: bool,
}
fn u16_at(bytes: &[u8], at: usize) -> Result<u16> {
    Ok(u16::from_le_bytes(
        bytes
            .get(at..at + 2)
            .context("Truncated PE u16")?
            .try_into()?,
    ))
}
fn u32_at(bytes: &[u8], at: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(
        bytes
            .get(at..at + 4)
            .context("Truncated PE u32")?
            .try_into()?,
    ))
}
fn pe_exports(bytes: &[u8]) -> Result<Vec<Export>> {
    ensure!(bytes.get(..2) == Some(b"MZ"), "Missing DOS header");
    let pe = u32_at(bytes, 0x3c)? as usize;
    ensure!(
        bytes.get(pe..pe + 4) == Some(b"PE\0\0"),
        "Missing PE header"
    );
    let sections = usize::from(u16_at(bytes, pe + 6)?);
    let optional = pe + 24;
    ensure!(u16_at(bytes, optional)? == 0x20b, "Expected PE32+ x64 DLL");
    let section_table = optional + usize::from(u16_at(bytes, pe + 20)?);
    let map = |rva: u32| -> Result<(usize, bool)> {
        for index in 0..sections {
            let section = section_table + index * 40;
            let start = u32_at(bytes, section + 12)?;
            let size = u32_at(bytes, section + 8)?.max(u32_at(bytes, section + 16)?);
            if rva >= start && rva - start < size {
                return Ok((
                    (u32_at(bytes, section + 20)? + rva - start) as usize,
                    u32_at(bytes, section + 36)? & 0x20000000 != 0,
                ));
            }
        }
        bail!("RVA outside PE sections")
    };
    let export_rva = u32_at(bytes, optional + 112)?;
    let export_size = u32_at(bytes, optional + 116)?;
    let (directory, _) = map(export_rva)?;
    let names = u32_at(bytes, directory + 24)?;
    let (name_table, _) = map(u32_at(bytes, directory + 32)?)?;
    let (ordinals, _) = map(u32_at(bytes, directory + 36)?)?;
    let (functions, _) = map(u32_at(bytes, directory + 28)?)?;
    let mut exports = Vec::new();
    for index in 0..names as usize {
        let (name_at, _) = map(u32_at(bytes, name_table + index * 4)?)?;
        let tail = bytes.get(name_at..).context("Truncated symbol")?;
        let length = tail
            .iter()
            .position(|byte| *byte == 0)
            .context("Unterminated symbol")?;
        let name = std::str::from_utf8(&tail[..length])?.to_owned();
        ensure!(
            !name.is_empty() && !name.contains(['\n', '\r', '"', ';', ' ']),
            "Invalid .def symbol"
        );
        let ordinal = usize::from(u16_at(bytes, ordinals + index * 2)?);
        let address = u32_at(bytes, functions + ordinal * 4)?;
        let forwarded = address >= export_rva && address - export_rva < export_size;
        let executable = if forwarded { true } else { map(address)?.1 };
        exports.push(Export {
            name,
            data: !executable,
        });
    }
    exports.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(exports)
}
fn archive_symbols(bytes: &[u8]) -> Result<std::collections::BTreeSet<String>> {
    ensure!(
        bytes.starts_with(b"!<arch>\n"),
        "Invalid COFF archive header"
    );
    let mut at = 8_usize;
    while at < bytes.len() {
        let header = bytes
            .get(at..at + 60)
            .context("Truncated COFF archive member")?;
        ensure!(
            &header[58..] == b"`\n",
            "Invalid COFF archive member trailer"
        );
        let size = std::str::from_utf8(&header[48..58])?
            .trim()
            .parse::<usize>()?;
        let body_at = at.checked_add(60).context("COFF archive offset overflow")?;
        let end = body_at
            .checked_add(size)
            .context("COFF archive size overflow")?;
        let body = bytes
            .get(body_at..end)
            .context("Truncated COFF archive body")?;
        if std::str::from_utf8(&header[..16])?.trim() == "/" {
            let count = u32::from_be_bytes(
                body.get(..4)
                    .context("Missing linker symbol count")?
                    .try_into()?,
            ) as usize;
            let names_at = 4_usize
                .checked_add(count.checked_mul(4).context("COFF symbol count overflow")?)
                .context("COFF names offset overflow")?;
            let mut names = body
                .get(names_at..)
                .context("Truncated COFF linker symbol offsets")?;
            let mut symbols = std::collections::BTreeSet::new();
            for _ in 0..count {
                let end = names
                    .iter()
                    .position(|value| *value == 0)
                    .context("Unterminated COFF linker symbol")?;
                symbols.insert(std::str::from_utf8(&names[..end])?.to_owned());
                names = &names[end + 1..];
            }
            return Ok(symbols);
        }
        at = end
            .checked_add(size % 2)
            .context("COFF member alignment overflow")?;
    }
    bail!("COFF archive has no linker symbol index")
}
fn verify_import_library(path: &Path, exports: &[Export]) -> Result<serde_json::Value> {
    let symbols = archive_symbols(&fs::read(path)?)?;
    let mut missing = Vec::new();
    for export in exports {
        if !symbols.contains(&format!("__imp_{}", export.name)) {
            missing.push(format!("__imp_{}", export.name));
        }
        if !export.data && !symbols.contains(&export.name) {
            missing.push(export.name.clone());
        }
    }
    ensure!(
        missing.is_empty(),
        "Import library lacks {} exact DLL symbols; first missing: {:?}",
        missing.len(),
        missing.iter().take(6).collect::<Vec<_>>()
    );
    Ok(
        json!({"code_exports":exports.iter().filter(|e|!e.data).count(),"data_exports":exports.iter().filter(|e|e.data).count(),"archive_symbols":symbols.len(),"all_exact_imports_verified":true,"sha256":sha(path)?}),
    )
}
fn windows_shim_command(source: &Path, include: &Path, out: &Path) -> Command {
    let mut command = Command::new("cl.exe");
    command
        .env_remove("CL")
        .env_remove("_CL_")
        .current_dir(out)
        .args([
            "/nologo",
            "/std:c++17",
            "/EHsc",
            "/O2",
            "/MD",
            "/utf-8",
            "/D_ITERATOR_DEBUG_LEVEL=0",
            "/LD",
        ])
        .arg(format!("/I{}", include.display()))
        .arg(source)
        // cl/link misparse the bare verbatim import-library path. All build
        // outputs live in cwd, so pass their unambiguous local basenames.
        .args([
            "/Fobridge.obj",
            "/link",
            "/OUT:douyin_ct2_bridge.dll",
            "/IMPLIB:douyin_ct2_bridge.lib",
            "ctranslate2.lib",
        ]);
    command
}
fn build(root: &Path, out: &Path) -> Result<()> {
    let source = root.join("native/bridge.cpp");
    let include = root.join("vendor/ctranslate2-4.9.1/include");
    if cfg!(windows) {
        let exports = pe_exports(&fs::read(out.join("ctranslate2.dll"))?)?;
        ensure!(
            exports
                .iter()
                .any(|item| item.name.contains("?generate@Whisper@models")
                    && item.name.contains("vector@_K")),
            "Integer Whisper API not exported"
        );
        let mut definition = String::from("LIBRARY ctranslate2.dll\nEXPORTS\n");
        for export in &exports {
            definition.push_str(&format!(
                " \"{}\"{}\n",
                export.name,
                if export.data { " DATA" } else { "" }
            ));
        }
        let def = out.join("ctranslate2.def");
        fs::write(&def, definition)?;
        // Use the librarian shipped with the selected Rust toolchain, not a
        // different application linker. MSVC still builds/links the /MD shim.
        run(
            Command::new("rustc").args(["--print", "sysroot"]),
            "rust-sysroot",
            out,
        )?;
        let sysroot = fs::read_to_string(out.join("rust-sysroot.stdout.txt"))?;
        let librarian =
            Path::new(sysroot.trim()).join("lib/rustlib/x86_64-pc-windows-msvc/bin/rust-lld.exe");
        ensure!(
            librarian.is_file(),
            "Missing Rust-bundled LLVM librarian: {}",
            librarian.display()
        );
        run(
            Command::new(&librarian).current_dir(out).args([
                "-flavor",
                "link",
                "/lib",
                "/machine:x64",
                "/def:ctranslate2.def",
                "/out:ctranslate2.lib",
            ]),
            "import-library",
            out,
        )?;
        let mut verified = verify_import_library(&out.join("ctranslate2.lib"), &exports)?;
        verified["librarian"] = json!({"path":librarian,"sha256":sha(&librarian)?});
        fs::write(
            out.join("import-library-verification.json"),
            serde_json::to_vec_pretty(&verified)?,
        )?;
        let mut compile = windows_shim_command(&source, &include, out);
        run(&mut compile, "shim-compile", out)?;
        run(
            Command::new("dumpbin.exe")
                .current_dir(out)
                .args(["/DIRECTIVES", "bridge.obj"]),
            "crt-directives",
            out,
        )?;
        let directives =
            fs::read_to_string(out.join("crt-directives.stdout.txt"))?.to_ascii_uppercase();
        ensure!(
            directives.contains("MSVCRT") && !directives.contains("LIBCMT"),
            "Shim must use /MD with the native DLL, without CRT suppression"
        );
        run(
            Command::new("dumpbin.exe")
                .current_dir(out)
                .args(["/DEPENDENTS", "douyin_ct2_bridge.dll"]),
            "shim-imports",
            out,
        )?;
        ensure!(
            !fs::read_to_string(out.join("shim-imports.stdout.txt"))?
                .to_ascii_lowercase()
                .contains("python"),
            "Shim must not import Python"
        );
    } else {
        let compiler = env::var_os("CXX").unwrap_or_else(|| "c++".into());
        let mut compile = Command::new(compiler);
        compile
            .args([
                "-std=c++17",
                "-O2",
                "-fPIC",
                "-shared",
                "-pthread",
                "-Wl,-z,noexecstack",
            ])
            .arg("-I")
            .arg(include)
            .arg(source)
            .arg("-L")
            .arg(out)
            .arg("-Wl,-rpath,$ORIGIN")
            .arg("-l:libctranslate2-5cf58fc0.so.4.9.1")
            .arg("-o")
            .arg(out.join(douyin_ct2_engine::library_name()));
        run(&mut compile, "shim-compile", out)?;
        run(
            Command::new("ldd").arg(out.join(douyin_ct2_engine::library_name())),
            "shim-imports",
            out,
        )?;
        ensure!(
            !fs::read_to_string(out.join("shim-imports.stdout.txt"))?.contains("libpython"),
            "Shim must not depend on Python"
        );
    }
    Ok(())
}

fn copy_notices(root: &Path, out: &Path) -> Result<()> {
    fn copy_tree(source: &Path, target: &Path) -> Result<()> {
        fs::create_dir_all(target)?;
        for entry in fs::read_dir(source)? {
            let entry = entry?;
            let kind = entry.file_type()?;
            if kind.is_dir() {
                copy_tree(&entry.path(), &target.join(entry.file_name()))?;
            } else if kind.is_file() {
                fs::copy(entry.path(), target.join(entry.file_name()))?;
            } else {
                bail!("Unexpected notice file type");
            }
        }
        Ok(())
    }
    let target = out.join("notices");
    copy_tree(&root.join("notices"), &target)?;
    fs::copy(
        root.join("vendor/ctranslate2-4.9.1/LICENSE"),
        target.join("CTranslate2-LICENSE.txt"),
    )?;
    let half =
        fs::read_to_string(root.join("vendor/ctranslate2-4.9.1/include/half_float/half.hpp"))?;
    let end = half
        .find("// Version")
        .context("Missing half header license boundary")?;
    fs::write(target.join("half-2.2.0-LICENSE.txt"), &half[..end])?;
    Ok(())
}
fn main() -> Result<()> {
    let mut args = env::args_os().skip(1);
    let mut out = None;
    let mut cache = None;
    while let Some(argument) = args.next() {
        match argument.to_str() {
            Some("--output") => out = args.next().map(PathBuf::from),
            Some("--cache") => cache = args.next().map(PathBuf::from),
            _ => bail!("Usage: douyin_ct2_prepare --output DIR [--cache DIR]"),
        }
    }
    let out = out.context("Missing --output")?;
    fs::create_dir_all(&out)?;
    let out = fs::canonicalize(out)?;
    let cache = cache.unwrap_or_else(|| out.join("download-cache"));
    let pin = pin()?;
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .context("Missing engine crate root")?;
    let headers = verify_headers(root)?;
    let downloaded = wheel(&pin, &cache)?;
    let mut archive = zip::ZipArchive::new(fs::File::open(&downloaded)?)?;
    for name in &pin.files {
        let mut file = archive.by_name(name)?;
        let base = Path::new(name)
            .file_name()
            .context("Missing wheel filename")?;
        let mut target = fs::File::create(out.join(base))?;
        std::io::copy(&mut file, &mut target)?;
        target.sync_all()?;
    }
    build(root, &out)?;
    copy_notices(root, &out)?;
    let mut components = serde_json::Map::new();
    for name in &pin.files {
        let base = Path::new(name)
            .file_name()
            .context("Missing wheel filename")?;
        components.insert(
            base.to_string_lossy().into_owned(),
            json!({"sha256":sha(&out.join(base))?,"bytes":fs::metadata(out.join(base))?.len()}),
        );
    }
    let manifest = json!({"schema":"douyinhehe/ct2-runtime@1","bridge_abi_version":2,"ctranslate2_version":"4.9.1","wheel_filename":pin.wheel,"wheel_sha256":pin.sha,"engine_files":components,"headers":headers,"shim_sha256":sha(&out.join(douyin_ct2_engine::library_name()))?,"shim_cpp_sha256":sha(&root.join("native/bridge.cpp"))?,"shim_header_sha256":sha(&root.join("native/ct2_bridge.h"))?,"crt_domain":if cfg!(windows){"separate shared /MD shim; caller buffers and numeric registry handles only"}else{"native ELF engine/libstdc++"},"python_runtime_required":false});
    fs::write(
        out.join("ct2-runtime.json"),
        serde_json::to_vec_pretty(&manifest)?,
    )?;
    douyin_ct2_engine::verify_runtime(&out.join(douyin_ct2_engine::library_name()))?;
    println!(
        "{}",
        json!({"bridge":out.join(douyin_ct2_engine::library_name()),"manifest":out.join("ct2-runtime.json")})
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn coff_index_requires_every_exact_code_and_data_import() -> Result<()> {
        let names = b"?function@@YAXXZ\0__imp_?function@@YAXXZ\0__imp_?data@@3HA\0";
        let mut body = 3_u32.to_be_bytes().to_vec();
        body.extend_from_slice(&[0; 12]);
        body.extend_from_slice(names);
        let header = format!(
            "{:<16}{:<12}{:<6}{:<6}{:<8}{:<10}`\n",
            "/",
            0,
            0,
            0,
            0,
            body.len()
        );
        let mut archive = b"!<arch>\n".to_vec();
        archive.extend_from_slice(header.as_bytes());
        archive.extend_from_slice(&body);
        let symbols = archive_symbols(&archive)?;
        ensure!(
            symbols.len() == 3 && symbols.contains("?function@@YAXXZ"),
            "COFF names differ"
        );
        ensure!(
            !symbols.contains("?data@@3HA"),
            "Data must not require a callable thunk"
        );
        let root =
            std::env::temp_dir().join(format!("ct2-import-index-probe-{}", std::process::id()));
        fs::create_dir_all(&root)?;
        let path = root.join("fixture.lib");
        fs::write(&path, &archive)?;
        let mut exports = vec![
            Export {
                name: "?function@@YAXXZ".into(),
                data: false,
            },
            Export {
                name: "?data@@3HA".into(),
                data: true,
            },
        ];
        verify_import_library(&path, &exports)?;
        exports.push(Export {
            name: "?missing@@YAXXZ".into(),
            data: false,
        });
        ensure!(
            verify_import_library(&path, &exports).is_err(),
            "Missing exact import symbols accepted"
        );
        fs::remove_dir_all(root)?;
        ensure!(
            archive_symbols(b"bad archive").is_err(),
            "Invalid archive accepted"
        );
        archive.pop();
        ensure!(
            archive_symbols(&archive).is_err(),
            "Truncated archive accepted"
        );
        Ok(())
    }
    #[test]
    fn windows_linkage_uses_local_basenames_with_verbatim_space_cwd() {
        let source = Path::new(r"D:\source folder\native\bridge.cpp");
        let include = Path::new(r"D:\source folder\vendor\include");
        let out = Path::new(r"\\?\D:\build folder\native runtime");
        let command = windows_shim_command(source, include, out);
        assert_eq!(command.get_current_dir(), Some(out));
        let args = command
            .get_args()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect::<Vec<_>>();
        assert!(args.contains(&source.to_string_lossy().into_owned()));
        assert!(args.contains(&format!("/I{}", include.display())));
        for expected in [
            "/Fobridge.obj",
            "/OUT:douyin_ct2_bridge.dll",
            "/IMPLIB:douyin_ct2_bridge.lib",
            "ctranslate2.lib",
            "/MD",
            "/utf-8",
        ] {
            assert!(args.iter().any(|arg| arg == expected), "Missing {expected}");
        }
        assert!(
            !args
                .iter()
                .any(|arg| arg.contains(r"\\?\") || arg.contains("NODEFAULTLIB") || arg == "/MT")
        );
    }
    #[test]
    fn failed_native_command_retains_raw_logs_and_bounded_diagnostics() -> Result<()> {
        const CHILD: &str = "DOUYINHEHE_CT2_COMMAND_FAILURE_PROBE_CHILD";
        if std::env::var_os(CHILD).is_some() {
            use std::io::Write;
            let stdout = format!("stdout-head:{}:stdout-tail\n", "测试%".repeat(5000));
            let stderr = format!("stderr-head:{}:stderr-tail\n", "诊断%".repeat(5000));
            std::io::stdout().write_all(stdout.as_bytes())?;
            std::io::stderr().write_all(stderr.as_bytes())?;
            std::process::exit(23);
        }
        let root = std::env::temp_dir().join(format!("ct2-command-probe-{}", std::process::id()));
        fs::create_dir_all(&root)?;
        let mut command = Command::new(std::env::current_exe()?);
        command
            .args([
                "--exact",
                "tests::failed_native_command_retains_raw_logs_and_bounded_diagnostics",
                "--nocapture",
            ])
            .env(CHILD, "1")
            .env_remove("CL")
            .current_dir(&root);
        let error = run(&mut command, "fixture-compiler", &root)
            .expect_err("Native exit23 must fail")
            .to_string();
        ensure!(
            error.contains("23")
                && error.contains("stdout-head:")
                && error.contains("stdout-tail")
                && error.contains("stderr-head:")
                && error.contains("stderr-tail"),
            "Missing bounded diagnostic context: {error}"
        );
        ensure!(error.len() < 12000, "Diagnostic exceeded byte budget");
        for stream in ["stdout", "stderr"] {
            let raw = fs::read(root.join(format!("fixture-compiler.{stream}.txt")))?;
            ensure!(
                raw.len() > 30000 && raw.ends_with(format!("{stream}-tail\n").as_bytes()),
                "Raw native stream was shortened"
            );
        }
        let metadata: serde_json::Value =
            serde_json::from_slice(&fs::read(root.join("fixture-compiler.command.json"))?)?;
        ensure!(
            metadata["environment_overrides"]["CL"].is_null()
                && metadata["cwd"] == root.to_string_lossy().as_ref(),
            "Invocation metadata differs"
        );
        fs::remove_dir_all(root)?;
        Ok(())
    }
    #[test]
    fn sha_matches_reference_on_windows_sized_stack() -> Result<()> {
        const CHILD: &str = "DOUYINHEHE_CT2_SHA_STACK_PROBE_CHILD";
        if std::env::var_os(CHILD).is_some() {
            // Allocate fixture/reference input directly on the heap, then exercise
            // the real file hashing path on the Windows default 1 MiB stack.
            let bytes = vec![0x5a_u8; 3 * 1024 * 1024 + 17];
            let expected = format!("{:x}", Sha256::digest(&bytes));
            let root = std::env::temp_dir().join(format!("ct2-sha-stack-{}", std::process::id()));
            fs::create_dir_all(&root)?;
            let path = root.join("multi-chunk.bin");
            fs::write(&path, bytes)?;
            let hashed = std::thread::Builder::new()
                .name("windows-default-stack".into())
                .stack_size(1024 * 1024)
                .spawn(move || sha(&path))?
                .join()
                .map_err(|_| anyhow::anyhow!("Hash thread panicked"))??;
            fs::remove_dir_all(root)?;
            ensure!(hashed == expected, "Bounded-stack streaming hash differs");
            return Ok(());
        }
        // A stack overflow aborts a process, so isolate the regression probe.
        let output = Command::new(std::env::current_exe()?)
            .args([
                "--exact",
                "tests::sha_matches_reference_on_windows_sized_stack",
                "--nocapture",
            ])
            .env(CHILD, "1")
            .output()?;
        ensure!(
            output.status.success(),
            "Bounded-stack child failed: {:?}\n{}\n{}",
            output.status,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        Ok(())
    }
    #[test]
    fn actual_full_import_library_matches_every_pinned_dll_export() -> Result<()> {
        let dll = std::env::var_os("DOUYINHEHE_CT2_WINDOWS_DLL")
            .context("Set DOUYINHEHE_CT2_WINDOWS_DLL to the pinned research DLL")?;
        let library = std::env::var_os("DOUYINHEHE_CT2_WINDOWS_IMPORT_LIB").context(
            "Set DOUYINHEHE_CT2_WINDOWS_IMPORT_LIB to the full LLVM-generated import library",
        )?;
        let exports = pe_exports(&fs::read(dll)?)?;
        let report = verify_import_library(Path::new(&library), &exports)?;
        ensure!(
            report["all_exact_imports_verified"] == true,
            "Full import library did not verify"
        );
        println!("{report}");
        Ok(())
    }
    #[test]
    fn actual_pinned_windows_wheel_exports_integer_api() -> Result<()> {
        let path=std::env::var_os("DOUYINHEHE_CT2_WINDOWS_DLL").context("Set DOUYINHEHE_CT2_WINDOWS_DLL to the pinned research DLL for this PE acceptance probe")?;
        let exports = pe_exports(&fs::read(path)?)?;
        ensure!(
            exports
                .iter()
                .any(|item| item.name.contains("?generate@Whisper@models")
                    && item.name.contains("vector@_K")),
            "Missing integer overload"
        );
        Ok(())
    }
}
