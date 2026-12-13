//! Native CTranslate24.9.1 through a separately compiled CRT-owned C ABI shim.
//! Rust keeps the transcription algorithm. No Python application/runtime is used.
use libloading::Library;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    fmt, fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock},
};

#[derive(Debug)]
pub struct EngineError {
    pub kind: &'static str,
    pub message: String,
}
impl fmt::Display for EngineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}
impl std::error::Error for EngineError {}
type Result<T> = std::result::Result<T, EngineError>;
fn failure(value: impl fmt::Display) -> EngineError {
    EngineError {
        kind: "RuntimeError",
        message: format!("Native CTranslate2: {value}"),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Device {
    CPU,
    CUDA,
}
#[derive(Clone, Debug)]
pub struct Config {
    pub device: Device,
    pub num_threads_per_replica: usize,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            device: Device::CPU,
            num_threads_per_replica: 4,
        }
    }
}
#[derive(Clone, Debug)]
pub struct WhisperOptions {
    pub beam_size: usize,
    pub patience: f32,
    pub length_penalty: f32,
    pub repetition_penalty: f32,
    pub no_repeat_ngram_size: usize,
    pub max_length: usize,
    pub sampling_topk: usize,
    pub sampling_temperature: f32,
    pub num_hypotheses: usize,
    pub return_scores: bool,
    pub return_no_speech_prob: bool,
    pub max_initial_timestamp_index: usize,
    pub suppress_blank: bool,
    pub suppress_tokens: Vec<i32>,
}
impl Default for WhisperOptions {
    fn default() -> Self {
        Self {
            beam_size: 5,
            patience: 1.,
            length_penalty: 1.,
            repetition_penalty: 1.,
            no_repeat_ngram_size: 0,
            max_length: 448,
            sampling_topk: 1,
            sampling_temperature: 1.,
            num_hypotheses: 1,
            return_scores: false,
            return_no_speech_prob: false,
            max_initial_timestamp_index: 50,
            suppress_blank: true,
            suppress_tokens: vec![-1],
        }
    }
}
#[derive(Clone, Debug)]
pub struct WhisperGenerationResult {
    pub sequences_ids: Vec<Vec<usize>>,
    pub scores: Vec<f32>,
    pub no_speech_prob: f32,
}

#[repr(C)]
struct RawOptions {
    beam_size: usize,
    patience: f32,
    length_penalty: f32,
    repetition_penalty: f32,
    no_repeat_ngram_size: usize,
    max_length: usize,
    sampling_topk: usize,
    sampling_temperature: f32,
    num_hypotheses: usize,
    return_scores: u32,
    return_no_speech_prob: u32,
    max_initial_timestamp_index: usize,
    suppress_blank: u32,
    suppress_tokens: *const i32,
    suppress_count: usize,
}
#[repr(C)]
#[derive(Default)]
struct ModelInfo {
    n_mels: usize,
    num_languages: usize,
    multilingual: u32,
}
#[repr(C)]
#[derive(Default)]
struct ResultInfo {
    hypotheses: usize,
    scores: usize,
    no_speech_prob: f32,
}
#[repr(C)]
struct ErrorInfo {
    kind: u32,
    message_bytes: usize,
}
struct Api {
    seed: unsafe extern "C" fn(u32) -> u64,
    vocabulary_inspect: unsafe extern "C" fn(*const u8, usize, *mut u8, usize, *mut usize) -> u64,
    create: unsafe extern "C" fn(*const u8, usize, u32, usize, *mut u64, *mut ModelInfo) -> u64,
    model_free: unsafe extern "C" fn(u64),
    encode: unsafe extern "C" fn(u64, *const f32, usize, usize, usize, *mut u64) -> u64,
    encoded_free: unsafe extern "C" fn(u64),
    generate: unsafe extern "C" fn(
        u64,
        u64,
        *const usize,
        usize,
        *const RawOptions,
        *mut u64,
        *mut ResultInfo,
    ) -> u64,
    tokens_size: unsafe extern "C" fn(u64, usize, *mut usize) -> u64,
    tokens_copy: unsafe extern "C" fn(u64, usize, *mut usize, usize) -> u64,
    scores_copy: unsafe extern "C" fn(u64, *mut f32, usize) -> u64,
    result_free: unsafe extern "C" fn(u64),
    error_info: unsafe extern "C" fn(u64) -> ErrorInfo,
    error_copy: unsafe extern "C" fn(u64, *mut u8, usize) -> u32,
}
struct Bridge {
    api: Api,
    _library: Library,
    // Dropped after the shim, keeping native engine/dependencies alive while
    // its registry destructors release objects in their own CRT domain.
    _dependencies: Vec<Library>,
}
impl Bridge {
    fn check(&self, status: u64) -> Result<()> {
        if status == 0 {
            return Ok(());
        }
        // SAFETY: status is an owned native error-registry handle returned by this
        // same loaded ABI. The shim copies into our exact caller-owned allocation.
        let info = unsafe { (self.api.error_info)(status) };
        let mut bytes = vec![0; info.message_bytes];
        let copied = unsafe { (self.api.error_copy)(status, bytes.as_mut_ptr(), bytes.len()) };
        if copied != 1 {
            return Err(failure("Invalid native error handle"));
        }
        let message = String::from_utf8(bytes).map_err(failure)?;
        let kind = match info.kind {
            2 => "ValueError",
            3 => "IndexError",
            4 => "MemoryError",
            5 => "OverflowError",
            6 => "TypeError",
            _ => "RuntimeError",
        };
        Err(EngineError { kind, message })
    }
    fn open(path: &Path) -> Result<Arc<Self>> {
        let path = fs::canonicalize(path).map_err(failure)?;
        verify_runtime(&path)?;
        // SAFETY: verified native runtime is an explicitly selected application
        // engine. Its lifetime is retained in Bridge until all owned handles drop.
        #[cfg(not(windows))]
        let library = unsafe { Library::new(&path) }.map_err(failure)?;
        #[cfg(not(windows))]
        let dependencies = Vec::new();
        #[cfg(windows)]
        let (library, dependencies) = {
            // Resolve dependencies beside the shim plus normal system locations, without
            // changing process-global PATH/DLL directories. No /MT C++ value crosses ABI.
            let load = |target: &Path| -> Result<Library> {
                let native = unsafe {
                    libloading::os::windows::Library::load_with_flags(target, 0x100 | 0x1000)
                }
                .map_err(failure)?;
                Ok(Library::from(native))
            };
            let parent = path
                .parent()
                .ok_or_else(|| failure("Runtime has no parent"))?;
            let mut dependencies = Vec::new();
            // Original Windows package preloads these native DLLs. Retain the
            // cudnn dispatcher too for later explicit CUDA jobs; never replace
            // a requested GPU operation with CPU inference.
            for name in ["ctranslate2.dll", "libiomp5md.dll", "cudnn64_9.dll"] {
                dependencies.push(load(&parent.join(name))?);
            }
            (load(&path)?, dependencies)
        };
        // SAFETY: names and function signatures are fixed in native/ct2_bridge.h.
        // ABI version and POD sizes are checked before accepting the client.
        unsafe {
            let version = *library
                .get::<unsafe extern "C" fn() -> u32>(b"ct2_bridge_abi_version\0")
                .map_err(failure)?;
            if version() != 2 {
                return Err(failure("Unsupported bridge ABI"));
            }
            for (name, size) in [
                (
                    b"ct2_bridge_options_size\0".as_slice(),
                    std::mem::size_of::<RawOptions>(),
                ),
                (
                    b"ct2_bridge_model_info_size\0",
                    std::mem::size_of::<ModelInfo>(),
                ),
                (
                    b"ct2_bridge_result_info_size\0",
                    std::mem::size_of::<ResultInfo>(),
                ),
                (
                    b"ct2_bridge_error_info_size\0",
                    std::mem::size_of::<ErrorInfo>(),
                ),
            ] {
                let actual = *library
                    .get::<unsafe extern "C" fn() -> usize>(name)
                    .map_err(failure)?;
                if actual() != size {
                    return Err(failure("Native POD layout does not match Rust ABI"));
                }
            }
            macro_rules! symbol {
                ($name:literal) => {
                    *library
                        .get(concat!($name, "\0").as_bytes())
                        .map_err(failure)?
                };
            }
            let api = Api {
                seed: symbol!("ct2_bridge_seed"),
                vocabulary_inspect: symbol!("ct2_bridge_vocabulary_inspect"),
                create: symbol!("ct2_bridge_model_create"),
                model_free: symbol!("ct2_bridge_model_free"),
                encode: symbol!("ct2_bridge_encode"),
                encoded_free: symbol!("ct2_bridge_encoded_free"),
                generate: symbol!("ct2_bridge_generate"),
                tokens_size: symbol!("ct2_bridge_tokens_size"),
                tokens_copy: symbol!("ct2_bridge_tokens_copy"),
                scores_copy: symbol!("ct2_bridge_scores_copy"),
                result_free: symbol!("ct2_bridge_result_free"),
                error_info: symbol!("ct2_bridge_error_info"),
                error_copy: symbol!("ct2_bridge_error_copy"),
            };
            Ok(Arc::new(Self {
                api,
                _library: library,
                _dependencies: dependencies,
            }))
        }
    }
}

#[derive(Deserialize)]
struct RuntimeManifest {
    bridge_abi_version: u32,
    ctranslate2_version: String,
    wheel_sha256: String,
    shim_sha256: String,
}
pub const VERSION: &str = "4.9.1";
pub fn library_name() -> &'static str {
    if cfg!(windows) {
        "douyin_ct2_bridge.dll"
    } else {
        "libdouyin_ct2_bridge.so"
    }
}
pub fn default_library_path() -> Result<PathBuf> {
    if let Some(path) = std::env::var_os("DOUYINHEHE_CT2_BRIDGE") {
        return Ok(PathBuf::from(path));
    }
    let executable = std::env::current_exe().map_err(failure)?;
    Ok(executable
        .parent()
        .ok_or_else(|| failure("Executable has no parent"))?
        .join("native/ctranslate2")
        .join(library_name()))
}
fn pinned_files() -> Result<(&'static str, Vec<(&'static str, &'static str)>)> {
    if cfg!(all(windows, target_arch = "x86_64")) {
        Ok((
            "627aeb62a3a5a27266f9ebae820189c12eea8db713c8c202ea331c9ec47effcf",
            vec![
                (
                    "ctranslate2.dll",
                    "00d677b8eec690ee20fb9415c148f97f13398ca80d29a73ee3f18fa7b7bf04e0",
                ),
                (
                    "libiomp5md.dll",
                    "982233366b0afcda1e0f55a0b134097e35b779613f54ddb69e685e6cd06b755f",
                ),
                (
                    "cudnn64_9.dll",
                    "9edbcdff73b0af070eb160b2ce66e59feca04aa017351d8eedcc5e8e149967d2",
                ),
            ],
        ))
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Ok((
            "18fe1f6a241265b1269ad087f613d7b0fc0d8aac44b3e6eeb36285339918e336",
            vec![
                (
                    "libctranslate2-5cf58fc0.so.4.9.1",
                    "affabfb12e133b0e466f5168463169b444992500fec8529bf6ef79617c320623",
                ),
                (
                    "libgomp-e985bcbb.so.1.0.0",
                    "25b19bcd491ab3a317c65c9b6a44b3075f8ab25a57b901cfa1ee6c0d6ea206ac",
                ),
            ],
        ))
    } else {
        Err(failure(
            "This platform's CTranslate2 native runtime has not been pinned",
        ))
    }
}
fn hash(path: &Path) -> Result<String> {
    use std::io::Read;
    let mut source = fs::File::open(path).map_err(failure)?;
    let mut hash = Sha256::new();
    // Keep the original 1 MiB streaming chunk on the heap: Windows main
    // threads have a 1 MiB stack, before any caller frames or SHA state.
    let mut buffer = vec![0_u8; 1024 * 1024];
    loop {
        let count = source.read(&mut buffer).map_err(failure)?;
        if count == 0 {
            break;
        }
        hash.update(&buffer[..count]);
    }
    Ok(format!("{:x}", hash.finalize()))
}
pub fn verify_runtime(path: &Path) -> Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| failure("Runtime path has no parent"))?;
    let manifest: RuntimeManifest =
        serde_json::from_slice(&fs::read(parent.join("ct2-runtime.json")).map_err(failure)?)
            .map_err(failure)?;
    let (wheel, files) = pinned_files()?;
    if manifest.bridge_abi_version != 2
        || manifest.ctranslate2_version != VERSION
        || manifest.wheel_sha256 != wheel
    {
        return Err(failure("Native runtime is not the pinned4.9.1 engine"));
    }
    for (name, expected) in files {
        if hash(&parent.join(name))? != expected {
            return Err(failure(format!("Native engine digest mismatch: {name}")));
        }
    }
    if hash(path)? != manifest.shim_sha256 {
        return Err(failure("Native marshalling shim digest mismatch"));
    }
    Ok(())
}
type BridgeCache = Vec<(PathBuf, Arc<Bridge>)>;
fn default_bridge() -> Result<Arc<Bridge>> {
    static CACHE: OnceLock<Mutex<BridgeCache>> = OnceLock::new();
    let path = default_library_path()?;
    let mut cache = CACHE
        .get_or_init(|| Mutex::new(Vec::new()))
        .lock()
        .map_err(|_| failure("Bridge cache poisoned"))?;
    if let Some((_, bridge)) = cache.iter().find(|(cached, _)| *cached == path) {
        return Ok(bridge.clone());
    }
    let bridge = Bridge::open(&path)?;
    cache.push((path, bridge.clone()));
    Ok(bridge)
}
pub fn set_random_seed(seed: u32) -> Result<()> {
    let bridge = default_bridge()?;
    let status = unsafe { (bridge.api.seed)(seed) };
    bridge.check(status)
}

/// Diagnostic view of the actual SDK reader; production decoding passes integer
/// IDs directly and does not use this token-to-string round trip.
#[derive(Debug, Deserialize)]
pub struct VocabularyInspection {
    pub tokens: Vec<String>,
    pub roundtrip_ids: Vec<usize>,
}
pub fn inspect_vocabulary(path: &Path) -> Result<VocabularyInspection> {
    let bridge = default_bridge()?;
    let path = path
        .to_str()
        .ok_or_else(|| failure("Vocabulary path is not UTF8"))?;
    let mut required = 0;
    // SAFETY: both synchronous calls borrow the UTF8 path; the first reports a
    // size without writing, the second writes only our caller-owned byte buffer.
    bridge.check(unsafe {
        (bridge.api.vocabulary_inspect)(
            path.as_ptr(),
            path.len(),
            std::ptr::null_mut(),
            0,
            &mut required,
        )
    })?;
    let mut output = vec![0; required];
    bridge.check(unsafe {
        (bridge.api.vocabulary_inspect)(
            path.as_ptr(),
            path.len(),
            output.as_mut_ptr(),
            output.len(),
            &mut required,
        )
    })?;
    serde_json::from_slice(&output).map_err(failure)
}

struct Model {
    bridge: Arc<Bridge>,
    handle: u64,
    info: ModelInfo,
}
impl Drop for Model {
    fn drop(&mut self) {
        unsafe { (self.bridge.api.model_free)(self.handle) }
    }
}
pub struct Whisper {
    model: Arc<Model>,
}
pub struct Encoded {
    model: Arc<Model>,
    handle: u64,
}
impl Drop for Encoded {
    fn drop(&mut self) {
        unsafe { (self.model.bridge.api.encoded_free)(self.handle) }
    }
}
struct Generated {
    bridge: Arc<Bridge>,
    handle: u64,
}
impl Drop for Generated {
    fn drop(&mut self) {
        unsafe { (self.bridge.api.result_free)(self.handle) }
    }
}
impl Whisper {
    pub fn new(path: &Path, config: Config) -> Result<Self> {
        let bridge = default_bridge()?;
        let text = path
            .to_str()
            .ok_or_else(|| failure("Model path is not UTF8"))?;
        let mut handle = 0;
        let mut info = ModelInfo::default();
        // SAFETY: native reads borrowed UTF8 bytes during this call, and writes only
        // our provided POD outputs. Returned registry handle owns its native model.
        let status = unsafe {
            (bridge.api.create)(
                text.as_ptr(),
                text.len(),
                u32::from(config.device == Device::CUDA),
                config.num_threads_per_replica,
                &mut handle,
                &mut info,
            )
        };
        bridge.check(status)?;
        Ok(Self {
            model: Arc::new(Model {
                bridge,
                handle,
                info,
            }),
        })
    }
    pub fn is_multilingual(&self) -> bool {
        self.model.info.multilingual != 0
    }
    pub fn n_mels(&self) -> usize {
        self.model.info.n_mels
    }
    pub fn num_languages(&self) -> usize {
        self.model.info.num_languages
    }
    pub fn encode(&self, features: &[f32], mels: usize, frames: usize) -> Result<Encoded> {
        if mels.checked_mul(frames) != Some(features.len()) || mels == 0 || frames == 0 {
            return Err(EngineError {
                kind: "ValueError",
                message: "Invalid encoder input dimensions".into(),
            });
        }
        let mut handle = 0;
        // SAFETY: validated borrowed f32 slice is copied into native-owned storage
        // before this function returns. Its encoded handle retains the model owner.
        let status = unsafe {
            (self.model.bridge.api.encode)(
                self.model.handle,
                features.as_ptr(),
                features.len(),
                mels,
                frames,
                &mut handle,
            )
        };
        self.model.bridge.check(status)?;
        Ok(Encoded {
            model: self.model.clone(),
            handle,
        })
    }
    pub fn generate(
        &self,
        encoded: &Encoded,
        prompt: &[usize],
        options: &WhisperOptions,
    ) -> Result<WhisperGenerationResult> {
        if !Arc::ptr_eq(&self.model, &encoded.model) {
            return Err(EngineError {
                kind: "ValueError",
                message: "Encoder belongs to another model".into(),
            });
        }
        let source = RawOptions {
            beam_size: options.beam_size,
            patience: options.patience,
            length_penalty: options.length_penalty,
            repetition_penalty: options.repetition_penalty,
            no_repeat_ngram_size: options.no_repeat_ngram_size,
            max_length: options.max_length,
            sampling_topk: options.sampling_topk,
            sampling_temperature: options.sampling_temperature,
            num_hypotheses: options.num_hypotheses,
            return_scores: u32::from(options.return_scores),
            return_no_speech_prob: u32::from(options.return_no_speech_prob),
            max_initial_timestamp_index: options.max_initial_timestamp_index,
            suppress_blank: u32::from(options.suppress_blank),
            suppress_tokens: options.suppress_tokens.as_ptr(),
            suppress_count: options.suppress_tokens.len(),
        };
        let bridge = &self.model.bridge;
        let mut handle = 0;
        let mut info = ResultInfo::default();
        // SAFETY: all borrowed POD buffers stay valid through the synchronous call;
        // the shim uses the public integer prompt API and retains its result by handle.
        let status = unsafe {
            (bridge.api.generate)(
                self.model.handle,
                encoded.handle,
                prompt.as_ptr(),
                prompt.len(),
                &source,
                &mut handle,
                &mut info,
            )
        };
        bridge.check(status)?;
        let generated = Generated {
            bridge: bridge.clone(),
            handle,
        };
        let mut sequences_ids = Vec::with_capacity(info.hypotheses);
        for hypothesis in 0..info.hypotheses {
            let mut count = 0;
            bridge.check(unsafe {
                (bridge.api.tokens_size)(generated.handle, hypothesis, &mut count)
            })?;
            let mut tokens = vec![0; count];
            bridge.check(unsafe {
                (bridge.api.tokens_copy)(
                    generated.handle,
                    hypothesis,
                    tokens.as_mut_ptr(),
                    tokens.len(),
                )
            })?;
            sequences_ids.push(tokens);
        }
        let mut scores = vec![0.; info.scores];
        bridge.check(unsafe {
            (bridge.api.scores_copy)(generated.handle, scores.as_mut_ptr(), scores.len())
        })?;
        Ok(WhisperGenerationResult {
            sequences_ids,
            scores,
            no_speech_prob: info.no_speech_prob,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn runtime_hash_matches_reference_on_windows_sized_stack() -> Result<()> {
        const CHILD: &str = "DOUYINHEHE_CT2_RUNTIME_HASH_STACK_PROBE_CHILD";
        if std::env::var_os(CHILD).is_some() {
            let bytes = vec![0x5a_u8; 3 * 1024 * 1024 + 17];
            let expected = format!("{:x}", Sha256::digest(&bytes));
            let root = tempfile::tempdir().map_err(failure)?;
            let path = root.path().join("multi-chunk.bin");
            fs::write(&path, bytes).map_err(failure)?;
            let actual = std::thread::Builder::new()
                .name("windows-default-stack".into())
                .stack_size(1024 * 1024)
                .spawn(move || hash(&path))
                .map_err(failure)?
                .join()
                .map_err(|_| failure("Hash thread panicked"))??;
            assert_eq!(actual, expected);
            return Ok(());
        }
        let output = std::process::Command::new(std::env::current_exe().map_err(failure)?)
            .args([
                "--exact",
                "tests::runtime_hash_matches_reference_on_windows_sized_stack",
                "--nocapture",
            ])
            .env(CHILD, "1")
            .output()
            .map_err(failure)?;
        assert!(
            output.status.success(),
            "Bounded-stack child failed: {:?}\n{}\n{}",
            output.status,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        Ok(())
    }
    fn runtime() -> Result<Arc<Bridge>> {
        Bridge::open(&default_library_path()?)
    }
    #[test]
    fn actual_native_abi_roundtrips_full_errors_and_checks_dimensions() -> Result<()> {
        let bridge = runtime()?;
        bridge.check(unsafe { (bridge.api.seed)(42) })?;
        let path = "missing-native-model-".repeat(400);
        let mut handle = 0;
        let mut info = ModelInfo::default();
        let status =
            unsafe { (bridge.api.create)(path.as_ptr(), path.len(), 0, 2, &mut handle, &mut info) };
        let error = bridge
            .check(status)
            .expect_err("nonexistent native model must fail");
        assert!(
            error.message.contains(&path),
            "full native error must not be truncated: {error}"
        );
        assert_eq!(handle, 0);
        let data = [1.];
        let mut encoded = 0;
        let error = bridge
            .check(unsafe {
                (bridge.api.encode)(
                    u64::MAX,
                    data.as_ptr(),
                    data.len(),
                    usize::MAX,
                    2,
                    &mut encoded,
                )
            })
            .expect_err("overflowing dimensions must fail before pointer arithmetic");
        assert_eq!(error.kind, "ValueError");
        assert_eq!(error.message, "Invalid encoder input dimensions");
        Ok(())
    }
    #[test]
    fn native_registry_error_ownership_survives_concurrent_callers() -> Result<()> {
        let bridge = runtime()?;
        std::thread::scope(|scope| -> Result<()> {
            let mut threads = Vec::new();
            for _ in 0..8 {
                let bridge = bridge.clone();
                threads.push(scope.spawn(move || -> Result<()> {
                    for _ in 0..20 {
                        let mut count = 0;
                        let error = bridge
                            .check(unsafe { (bridge.api.tokens_size)(u64::MAX, 0, &mut count) })
                            .expect_err("unknown handle must fail");
                        assert_eq!(error.kind, "ValueError");
                        assert_eq!(error.message, "Unknown generation handle");
                    }
                    Ok(())
                }));
            }
            for thread in threads {
                thread.join().expect("native call panicked")?;
            }
            Ok(())
        })
    }
    #[test]
    fn forged_runtime_is_rejected_before_loading() -> Result<()> {
        let dir = tempfile::tempdir().map_err(failure)?;
        fs::write(dir.path().join("ct2-runtime.json"),r#"{"bridge_abi_version":2,"ctranslate2_version":"4.9.2","wheel_sha256":"untrusted","shim_sha256":"untrusted"}"#).map_err(failure)?;
        let error = verify_runtime(&dir.path().join(library_name()))
            .expect_err("wrong engine must not load");
        assert!(error.message.contains("pinned4.9.1"));
        Ok(())
    }
}
